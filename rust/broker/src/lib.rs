//! Core-owned bounded Broker operations. No URL, arbitrary method, filesystem reader or proxy.
mod events;
mod inventory;
mod lifecycle;
pub use events::EventPage;
pub use inventory::Metadata;
#[cfg(target_os = "linux")]
mod operator;
#[cfg(target_os = "linux")]
pub use operator::LocalOperator;
mod materialize;
mod telemetry;
pub use materialize::{IssuedLease, LaunchValues, LeaseIssuer};
pub mod policy;
use http_body_util::{BodyExt, Full};
use hyper::{Request, body::Bytes, client::conn::http1, header::HeaderValue};
use hyper_util::rt::TokioIo;
pub use lifecycle::{
    Decision, Identity, LeaseRequest, ProvisionRequest, ResolveRequest, Secret, TransportBinding,
    WritePolicy, WritebackRequest,
};
use serde::{Deserialize, Serialize};
use std::{net::Ipv4Addr, time::Duration};
use tokio::io::{AsyncRead, AsyncWrite};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidConfiguration,
    Unavailable,
    Timeout,
    Denied,
    InvalidResponse,
    TooLarge,
}
use Error::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    LoopbackHttp,
    UnixSocket,
    WindowsNamedPipe,
}
pub enum Ipc<'a> {
    Loopback,
    Unix(&'a str),
    Pipe(&'a str),
}
#[derive(Default)]
pub struct Options<'a> {
    pub pipe: Option<&'a str>,
    pub socket: Option<&'a str>,
    pub operator: Option<Ipc<'a>>,
    pub running: bool,
    pub runtime_port: Option<u16>,
    pub manifest_port: Option<u16>,
}
enum Endpoint {
    Tcp(u16),
    Unix(String),
    Pipe(String),
}
pub struct Target(Endpoint);
impl Target {
    pub fn kind(&self) -> Kind {
        match self.0 {
            Endpoint::Tcp(_) => Kind::LoopbackHttp,
            Endpoint::Unix(_) => Kind::UnixSocket,
            Endpoint::Pipe(_) => Kind::WindowsNamedPipe,
        }
    }
}
pub fn resolve(o: Options<'_>) -> Result<Target, Error> {
    let explicit = |s: &&str| !s.trim().is_empty();
    let pref = o
        .pipe
        .filter(explicit)
        .map(|s| Ipc::Pipe(s.trim()))
        .or_else(|| o.socket.filter(explicit).map(|s| Ipc::Unix(s.trim())))
        .or(o.operator)
        .unwrap_or(Ipc::Loopback);
    Ok(Target(match pref {
        Ipc::Loopback => {
            let configured = o.manifest_port.filter(|p| *p > 0);
            let live = o.runtime_port.filter(|p| *p > 0);
            Endpoint::Tcp(
                (if o.running {
                    live.or(configured)
                } else {
                    configured.or(live)
                })
                .ok_or(InvalidConfiguration)?,
            )
        }
        Ipc::Unix(s) => {
            if !s.starts_with('/')
                || s.starts_with("//")
                || s.len() < 2
                || s.chars().any(char::is_control)
                || s.split('/').any(|p| p == ".." || p == ".")
            {
                return Err(InvalidConfiguration);
            }
            Endpoint::Unix(s.to_owned())
        }
        Ipc::Pipe(s) => {
            let name = s
                .strip_prefix(r"\\.\pipe\")
                .or_else(|| s.strip_prefix("//./pipe/"))
                .ok_or(InvalidConfiguration)?;
            if name.is_empty()
                || name.len() > 240
                || name
                    .split(['\\', '/'])
                    .any(|p| p.is_empty() || p == "." || p == "..")
                || name.chars().any(|c| c.is_control() || c == ':')
            {
                return Err(InvalidConfiguration);
            }
            Endpoint::Pipe(format!(r"\\.\pipe\{}", name.replace('/', "\\")))
        }
    }))
}

pub enum Auth {
    TokenHeader,
    Bearer,
}
pub struct Client {
    #[cfg(target_os = "linux")]
    required_pid: Option<u32>,
    target: Target,
    header: HeaderValue,
    auth: Auth,
    deadline: Duration,
}
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub ready: bool,
    pub key_available: bool,
    pub secret_count: u64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reply {
    service_id: String,
    outcome: String,
    key: Key,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Key {
    available: bool,
    secret_count: u64,
}
impl Client {
    pub fn new(target: Target, auth: Auth, token: &str, deadline: Duration) -> Result<Self, Error> {
        let token = token.trim();
        if !(16..=4096).contains(&token.len())
            || !token.bytes().all(|b| b.is_ascii_graphic())
            || !(Duration::from_millis(100)..=Duration::from_secs(30)).contains(&deadline)
        {
            return Err(InvalidConfiguration);
        }
        let mut header = match auth {
            Auth::TokenHeader => HeaderValue::from_str(token),
            Auth::Bearer => HeaderValue::from_str(&format!("Bearer {token}")),
        }
        .map_err(|_| InvalidConfiguration)?;
        header.set_sensitive(true);
        Ok(Self {
            target,
            auth,
            header,
            #[cfg(target_os = "linux")]
            required_pid: None,
            deadline,
        })
    }
    #[cfg(target_os = "linux")]
    pub fn require_unix_pid(mut self, pid: u32) -> Result<Self, Error> {
        if pid == 0 || !matches!(self.target.0, Endpoint::Unix(_)) {
            return Err(InvalidConfiguration);
        }
        self.required_pid = Some(pid);
        Ok(self)
    }
    pub async fn status(&self) -> Result<Status, Error> {
        let value = tokio::time::timeout(
            self.deadline,
            self.connect(lifecycle::Operation::Status, Vec::new()),
        )
        .await
        .map_err(|_| Timeout)??;
        let r: Reply = serde_json::from_value(value).map_err(|_| InvalidResponse)?;
        if r.service_id != "@secretsbroker"
            || !matches!(r.outcome.as_str(), "ready" | "unavailable")
            || r.key.secret_count > 9_007_199_254_740_991
        {
            return Err(InvalidResponse);
        }
        Ok(Status {
            ready: r.outcome == "ready",
            key_available: r.key.available,
            secret_count: r.key.secret_count,
        })
    }
    async fn connect(
        &self,
        operation: lifecycle::Operation<'_>,
        payload: Vec<u8>,
    ) -> Result<serde_json::Value, Error> {
        match &self.target.0 {
            Endpoint::Tcp(port) => {
                self.exchange(
                    tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, *port))
                        .await
                        .map_err(|_| Unavailable)?,
                    operation,
                    payload,
                )
                .await
            }
            Endpoint::Unix(path) => {
                #[cfg(unix)]
                {
                    let stream = tokio::net::UnixStream::connect(path)
                        .await
                        .map_err(|_| Unavailable)?;
                    #[cfg(target_os = "linux")]
                    if let Some(pid) = self.required_pid
                        && stream
                            .peer_cred()
                            .map_err(|_| Unavailable)?
                            .pid()
                            .and_then(|p| u32::try_from(p).ok())
                            != Some(pid)
                    {
                        return Err(Unavailable);
                    }
                    return self.exchange(stream, operation, payload).await;
                }
                #[cfg(not(unix))]
                {
                    let _ = path;
                    Err(InvalidConfiguration)
                }
            }
            Endpoint::Pipe(path) => {
                #[cfg(windows)]
                return self
                    .exchange(
                        tokio::net::windows::named_pipe::ClientOptions::new()
                            .open(path)
                            .map_err(|_| Unavailable)?,
                        operation,
                        payload,
                    )
                    .await;
                #[cfg(not(windows))]
                {
                    let _ = path;
                    Err(InvalidConfiguration)
                }
            }
        }
    }
    async fn exchange<T: AsyncRead + AsyncWrite + Unpin>(
        &self,
        io: T,
        operation: lifecycle::Operation<'_>,
        payload: Vec<u8>,
    ) -> Result<serde_json::Value, Error> {
        let (mut sender, connection) = http1::Builder::new()
            .max_buf_size(32768)
            .handshake(TokioIo::new(io))
            .await
            .map_err(|_| Unavailable)?;
        let request = Request::builder()
            .method(operation.method())
            .uri(operation.path())
            .header("host", "127.0.0.1")
            .header("connection", "close")
            .header("accept", "application/json")
            .header(
                match self.auth {
                    Auth::TokenHeader => "x-secretsbroker-token",
                    Auth::Bearer => "authorization",
                },
                self.header.clone(),
            )
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from(payload)))
            .map_err(|_| InvalidConfiguration)?;
        let receive = async move {
            let response = sender
                .send_request(request)
                .await
                .map_err(|_| Unavailable)?;
            #[cfg(not(target_os = "linux"))]
            let (kv_read, kv_create) = (false, false);
            #[cfg(target_os = "linux")]
            use lifecycle::Operation::*;
            #[cfg(target_os = "linux")]
            let kv_read = matches!(operation, ReadAuthPolicy | ReadOperator);
            #[cfg(target_os = "linux")]
            let kv_create = matches!(operation, CreateAuthPolicy | CreateOperator);
            match response.status().as_u16() {
                404 if kv_read => return Ok(serde_json::Value::Null),
                200 | 201 | 204 if kv_create => return Ok(serde_json::Value::Null),
                200 => (),
                401 | 403 => return Err(Denied),
                _ => return Err(InvalidResponse),
            }
            let mut data = Vec::new();
            let mut body = response.into_body();
            while let Some(frame) = body.frame().await {
                let chunk = frame
                    .map_err(|_| InvalidResponse)?
                    .into_data()
                    .map_err(|_| InvalidResponse)?;
                if data.len() + chunk.len() > 1_048_576 {
                    return Err(TooLarge);
                }
                data.extend_from_slice(&chunk);
            }
            // Reject duplicate keys as the status decoder did; typed operations
            // correlate every response field before exposing private values.
            let value = lifecycle::decode(&data)?;
            if kv_read && !value.is_object() {
                return Err(InvalidResponse);
            }
            Ok(value)
        };
        tokio::pin!(receive);
        // One deadline owns both futures. Cancellation drops the physical connection.
        tokio::select! {out=&mut receive=>out,_=connection=>receive.await}
    }
}
