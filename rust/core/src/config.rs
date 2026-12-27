//! Expand only manifest-owned values. Ambient environment and secrets are never selectors.
use crate::manifest::{part, plain};
use anyhow::{Context, Result, bail, ensure};
use regex::Regex;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    sync::LazyLock,
    time::{Duration, Instant},
};
static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\$\{([A-Za-z_][A-Za-z_0-9]*|endpoint\.[A-Za-z0-9_-]+\.[a-z]+)\}").unwrap()
});
fn expand(text: &str, vars: &BTreeMap<String, String>) -> Result<String> {
    let mut result = String::new();
    let mut pos = 0;
    for cap in TOKEN.captures_iter(text) {
        let m = cap.get(0).unwrap();
        result.push_str(&text[pos..m.start()]);
        result.push_str(vars.get(&cap[1]).context("unresolved variable")?);
        ensure!(result.len() <= 1024 * 1024, "expanded value too large");
        pos = m.end()
    }
    result.push_str(&text[pos..]);
    ensure!(
        result.len() <= 1024 * 1024 && !result.contains("${") && !result.contains('\0'),
        "unsupported selector or size"
    );
    Ok(result)
}
fn local(addr: &str) -> Result<SocketAddr> {
    let address = addr.parse::<SocketAddr>()?;
    ensure!(
        address.ip().is_loopback() && address.port() > 0,
        "non-loopback health address"
    );
    Ok(address)
}
mod datagram;
mod readiness;
use readiness::Check;
const MAX_CHECKS: usize = 16;

/// Admit the same process checks as startup before any diagnostic probes.
pub fn process_health_profile(items: &[Value]) -> bool {
    items.len() <= MAX_CHECKS
        && items
            .iter()
            .all(|item| item["type"] == "process" && Check::parse(item, None).is_ok())
}
/// Parse only fixed port and health declarations. No endpoint allocation,
/// service files, environment expansion from the workspace or network probes.
pub fn fixed_http_profile(m: &Value) -> bool {
    Config::with_root(
        &serde_json::json!({"id":m["id"],"ports":m["ports"],"healthchecks":m["healthchecks"]}),
        None,
    )
    .is_ok()
}
pub enum Health {
    Variable(bool),
    Tcp(SocketAddr),
    Udp(SocketAddr, Vec<u8>, Vec<u8>),
    Http(SocketAddr, String, u16),
    File(PathBuf, String),
}
impl Health {
    fn begin(&self, end: Instant) -> Result<Option<Pending>> {
        let request_end = end.min(Instant::now() + Duration::from_millis(400));
        let remaining = |until: Instant| {
            until
                .checked_duration_since(Instant::now())
                .filter(|d| !d.is_zero())
                .context("health deadline")
        };
        let addr = match self {
            Self::Variable(present) => {
                remaining(request_end)?;
                ensure!(*present, "variable unavailable");
                return Ok(None);
            }
            Self::File(root, name) => {
                remaining(request_end)?;
                ensure!(
                    lasso_state::service_file_present(root, name),
                    "file unavailable"
                );
                remaining(request_end)?;
                return Ok(None);
            }
            Self::Udp(a, send, expected) => {
                return Ok(Some(Pending::Udp(datagram::Reply::begin(
                    *a, send, expected, end,
                )?)));
            }
            Self::Tcp(a) | Self::Http(a, ..) => a,
        };
        let mut conn = TcpStream::connect_timeout(addr, remaining(request_end)?)?;
        if let Self::Http(_, path, status) = self {
            let request =
                format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
            let mut pending = request.as_bytes();
            while !pending.is_empty() {
                conn.set_write_timeout(Some(remaining(request_end)?))?;
                let n = conn.write(pending)?;
                ensure!(n > 0, "short health request");
                pending = &pending[n..];
            }
            return Ok(Some(Pending::Http(ResponseHead {
                conn,
                status: *status,
                buf: [0; 13],
                offset: 0,
                end,
            })));
        }
        Ok(None)
    }
    fn test(&self, end: Instant, observed: &mut Option<(u16, u16)>) -> Result<()> {
        if let Some(mut response) = self.begin(end)? {
            while !response.advance(observed, false)? {}
        }
        Ok(())
    }
}

enum Pending {
    Http(ResponseHead),
    Udp(datagram::Reply),
}
impl Pending {
    fn end(&self) -> Instant {
        match self {
            Self::Http(h) => h.end,
            Self::Udp(u) => u.end,
        }
    }
    fn nonblocking(&self) -> std::io::Result<()> {
        match self {
            Self::Http(h) => h.conn.set_nonblocking(true),
            Self::Udp(_) => Ok(()),
        }
    }
    fn advance(&mut self, observed: &mut Option<(u16, u16)>, nonblocking: bool) -> Result<bool> {
        match self {
            Self::Http(h) => h.advance(observed, nonblocking),
            Self::Udp(u) => u.advance(nonblocking),
        }
    }
}

struct ResponseHead {
    conn: TcpStream,
    status: u16,
    buf: [u8; 13],
    offset: usize,
    end: Instant,
}

impl ResponseHead {
    // One read per turn. The owner retains the stream and its original deadline.
    fn advance(&mut self, observed: &mut Option<(u16, u16)>, nonblocking: bool) -> Result<bool> {
        let now = Instant::now();
        ensure!(now < self.end, "health deadline");
        if !nonblocking {
            self.conn.set_read_timeout(Some(self.end - now))?;
        }
        match self.conn.read(&mut self.buf[self.offset..]) {
            Ok(0) => bail!("short health response"),
            Ok(n) => self.offset += n,
            Err(e) if nonblocking && e.kind() == std::io::ErrorKind::WouldBlock => {
                return Ok(false);
            }
            Err(e) => return Err(e.into()),
        }
        ensure!(Instant::now() < self.end, "health deadline");
        if self.offset < self.buf.len() {
            return Ok(false);
        }
        let buf = &self.buf;
        ensure!(
            (&buf[..9] == b"HTTP/1.1 " || &buf[..9] == b"HTTP/1.0 ")
                && matches!(buf[12], b' ' | b'\r')
                && buf[9..12].iter().all(u8::is_ascii_digit),
            "unexpected HTTP response"
        );
        let actual = std::str::from_utf8(&buf[9..12])?.parse::<u16>()?;
        if (200..=599).contains(&actual) && !(300..400).contains(&actual) {
            *observed = Some((self.status, actual));
        }
        ensure!(actual == self.status, "unexpected HTTP response");
        Ok(true)
    }
}
pub struct Config {
    pub env: BTreeMap<String, String>,
    selectors: BTreeMap<String, String>,
    pub ports: Vec<SocketAddr>,
    checks: Vec<Check>,
    files: BTreeMap<PathBuf, String>,
    declarations: Vec<String>,
}
impl Config {
    #[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
    pub(crate) fn generated_files(&self) -> impl Iterator<Item = (&Path, &str)> {
        self.files
            .iter()
            .map(|(path, value)| (path.as_path(), value.as_str()))
    }
    #[cfg(test)]
    pub fn parse(v: &Value) -> Result<Self> {
        Self::with_root(v, None)
    }
    pub(crate) fn with_root(v: &Value, root: Option<&Path>) -> Result<Self> {
        let id = v["id"].as_str().context("id")?;
        let mut env = BTreeMap::from([("SERVICE_ID".to_string(), id.to_owned())]);
        if let Some(root) = root {
            ensure!(root.is_absolute(), "absolute run directory required");
            for (key, path) in [
                ("SERVICE_ROOT", root.to_owned()),
                ("SERVICE_PATH", root.to_owned()),
                ("SERVICE_DATA_PATH", root.join("data")),
                ("SERVICE_STATE_ROOT", root.join(".state")),
            ] {
                env.insert(
                    key.into(),
                    path.to_str()
                        .context("non-Unicode service root")?
                        .to_owned(),
                );
            }
        }
        // Windows requires SystemRoot for ordinary nested child creation.
        // Never inherit the caller's entire environment or search path.
        #[cfg(windows)]
        {
            let root = std::env::var("SystemRoot").context("missing Windows SystemRoot")?;
            ensure!(Path::new(&root).is_absolute(), "invalid Windows SystemRoot");
            env.insert("SystemRoot".into(), root);
        }
        let allocation = crate::endpoints::allocate(v)?;
        let mut ports = allocation.ports;
        env.extend(allocation.variables);
        if let Some(p) = v.get("ports") {
            for (key, value) in p.as_object().context("invalid ports")? {
                ensure!(
                    key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
                    "port name"
                );
                let port = value
                    .as_u64()
                    .filter(|&n| n > 0 && n <= 65535)
                    .context("invalid explicit port")?;
                let name = format!("{}_PORT", key.to_ascii_uppercase());
                let addr = local(&format!("127.0.0.1:{port}"))?;
                ensure!(
                    env.insert(name, port.to_string()).is_none() && !ports.contains(&addr),
                    "duplicate port"
                );
                ports.push(addr);
            }
        }
        if let Some(e) = v.get("env") {
            let mut pending = e.as_object().context("invalid env")?.clone();
            ensure!(pending.len() <= 256, "too many variables");
            while !pending.is_empty() {
                let n = pending.len();
                for (k, val) in pending.clone() {
                    ensure!(
                        !k.is_empty()
                            && !k.contains(['=', '\0'])
                            && !k.to_ascii_lowercase().starts_with("endpoint.")
                            && !env.keys().any(|name| if cfg!(windows) {
                                name.eq_ignore_ascii_case(&k)
                            } else {
                                name == &k
                            }),
                        "invalid or reserved variable"
                    );
                    if let Ok(value) = expand(val.as_str().context("non-string variable")?, &env) {
                        ensure!(value.len() <= 32768, "variable too large");
                        env.insert(k.clone(), value);
                        pending.remove(&k);
                    }
                }
                ensure!(
                    pending.len() < n,
                    "unknown, cyclic or unsupported variables"
                )
            }
        }
        let mut checks = Vec::new();
        if let Some(items) = v.get("healthchecks") {
            let items = items.as_array().context("healthchecks")?;
            ensure!(items.len() <= MAX_CHECKS, "too many checks");
            for check in items {
                let probe = match check["type"].as_str() {
                    Some("process") => None,
                    Some("variable") => Some(readiness::variable(check, &env, &v["env"])?),
                    Some("file") => Some(readiness::file(check, root)?),
                    Some("http") => {
                        let url =
                            expand(check["url"].as_str().context("missing health URL")?, &env)?;
                        let host = url
                            .strip_prefix("http://")
                            .context("unsupported health scheme")?;
                        let (address, path) = host.split_once('/').unwrap_or((host, ""));
                        let addr = local(address)?;
                        ensure!(
                            ports.contains(&addr)
                                && path.len() <= 4096
                                && path.bytes().all(|c| c.is_ascii_graphic()),
                            "unreserved health endpoint"
                        );
                        let status = match check.get("expected_status") {
                            Some(v) => v
                                .as_u64()
                                .filter(|s| (100..600).contains(s))
                                .context("invalid status")?,
                            None => 200,
                        };
                        Some(Health::Http(addr, format!("/{path}"), status as u16))
                    }
                    Some("udp") => Some(datagram::parse(check, v)?),
                    Some("tcp") => {
                        let port = expand(
                            &check["port"]
                                .as_str()
                                .map(String::from)
                                .unwrap_or_else(|| check["port"].to_string()),
                            &env,
                        )?;
                        let addr = local(&format!("127.0.0.1:{port}"))?;
                        ensure!(
                            ports.contains(&addr)
                                && check.get("host").is_none_or(|h| h == "127.0.0.1"),
                            "invalid TCP endpoint"
                        );
                        Some(Health::Tcp(addr))
                    }
                    _ => bail!("unsupported health check"),
                };
                checks.push(Check::parse(check, probe)?);
            }
        }
        let mut files = BTreeMap::new();
        let mut declarations = Vec::new();
        let mut seen = BTreeSet::new();
        let mut total = 0;
        for group in ["install", "config"] {
            if let Some(spec) = v.get(group) {
                let obj = spec.as_object().context("invalid setup section")?;
                ensure!(
                    obj.keys().all(|s| s == "files"),
                    "unsupported setup operation"
                );
                if let Some(items) = obj.get("files") {
                    for file in items.as_array().context("invalid files")? {
                        let path = file["path"].as_str().context("missing file path")?;
                        let path = path.strip_prefix("./").unwrap_or(path);
                        for piece in path.split('/') {
                            part(piece)?;
                        }
                        ensure!(
                            seen.insert(path.to_ascii_lowercase()),
                            "conflicting file destination"
                        );
                        let value =
                            expand(file["content"].as_str().context("file content")?, &env)?;
                        total += value.len();
                        ensure!(
                            total <= 4 * 1024 * 1024 && seen.len() <= 256,
                            "configuration too large"
                        );
                        if group == "config" {
                            declarations.push(path.to_owned());
                        }
                        files.insert(PathBuf::from(path), value);
                    }
                }
            }
        }
        let selectors = env.clone();
        env.retain(|k, _| !k.starts_with("endpoint."));
        Ok(Self {
            selectors,
            env,
            ports,
            checks,
            declarations,
            files,
        })
    }
    pub fn commandline(&self, line: &str) -> Result<Vec<String>> {
        // A variable may supply argument data but never additional quote syntax.
        for cap in TOKEN.captures_iter(line) {
            let name = &cap[1];
            let value = self
                .selectors
                .get(name)
                .context("unresolved commandline variable")?;
            ensure!(
                !value.contains(['\'', '"', '\n', '\r']) && !value.ends_with('\\'),
                "ambiguous commandline variable"
            );
        }
        let expanded = expand(line, &self.selectors)?;
        let args = crate::commandline::parse(&expanded)?;
        // Reject unquoted substitutions that would change argument boundaries.
        ensure!(
            self.args(&crate::commandline::parse(line)?)? == args,
            "ambiguous argument boundaries"
        );
        Ok(args)
    }
    pub fn args(&self, raw: &[String]) -> Result<Vec<String>> {
        raw.iter().map(|arg| expand(arg, &self.selectors)).collect()
    }
    /// Only declared config files are inspected. Install inputs are separate.
    pub(crate) fn drift(
        &self,
        workspace: &Path,
        root: &Path,
        id: &str,
        details: bool,
    ) -> Result<Value> {
        use serde_json::json;
        use sha2::{Digest, Sha256};
        let mut summary = json!({"total":self.declarations.len(),"unchanged":0,"missing":0,"changed":0,"unmanaged":0,"drifted":0});
        let mut artifacts = Vec::new();
        let mut files = Vec::new();
        for name in &self.declarations {
            let expected = &self.files[Path::new(name)];
            let path = root.join(name);
            let mut current = workspace.to_owned();
            plain(workspace, true)?;
            let mut status = "missing";
            let mut observed = None;
            for part in path.strip_prefix(workspace)?.components() {
                current.push(part);
                match fs::symlink_metadata(&current) {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                    other => {
                        other?;
                    }
                }
                plain(&current, current != path)?;
                if current == path {
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::MetadataExt;
                        ensure!(
                            fs::symlink_metadata(&current)?.nlink() == 1,
                            "linked configuration"
                        );
                    }
                    let mut bytes = Vec::new();
                    fs::File::open(&current)?
                        .take(if details {
                            1_048_577
                        } else {
                            expected.len() as u64 + 1
                        })
                        .read_to_end(&mut bytes)?;
                    if details {
                        ensure!(bytes.len() <= 1_048_576, "configuration exceeds read limit");
                        observed = Some((format!("{:x}", Sha256::digest(&bytes)), bytes.len()));
                    }
                    status = if bytes == expected.as_bytes() {
                        "unchanged"
                    } else {
                        "changed"
                    };
                }
            }
            if details {
                ensure!(
                    name.chars().count() <= 512 && !name.chars().any(char::is_control),
                    "invalid display path"
                );
                files.push(json!({"path":name,"status":status,"desiredHash":format!("{:x}",Sha256::digest(expected.as_bytes())),"desiredSize":expected.len(),"currentHash":observed.as_ref().map(|(hash,_)|hash),"currentSize":observed.as_ref().map(|(_,size)|size),"desiredPreview":null,"currentPreview":null}));
            }
            let digest = format!("{:x}", Sha256::digest(format!("{id}\0{name}")));
            artifacts
                .push(json!({"artifactId":format!("config-{}",&digest[..16]),"status":status}));
            summary[status] = json!(summary[status].as_u64().unwrap() + 1);
        }
        summary["drifted"] =
            json!(artifacts.len() - summary["unchanged"].as_u64().unwrap() as usize);
        if details {
            Ok(
                json!({"serviceId":id,"checkedAt":chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true),"files":files,"summary":summary}),
            )
        } else {
            Ok(json!({"summary":summary,"artifacts":artifacts}))
        }
    }
    pub fn verify(&self, root: &Path) -> Result<()> {
        plain(root, true)?;
        for (relative, expected) in &self.files {
            let mut dir = root.to_owned();
            for segment in relative.parent().context("missing parent")?.components() {
                dir.push(segment);
                plain(&dir, true)?;
            }
            let path = root.join(relative);
            plain(&path, false)?;
            let mut contents = Vec::new();
            fs::File::open(&path)?
                .take(expected.len() as u64 + 1)
                .read_to_end(&mut contents)?;
            ensure!(
                contents == expected.as_bytes(),
                "generated configuration changed; explicit reconciliation required"
            );
        }
        Ok(())
    }
    /// Only write into a newly allocated private stage, never into service sources.
    pub fn materialize(&self, root: &Path) -> Result<()> {
        plain(root, true)?;
        for (path, text) in &self.files {
            let dest = root.join(path);
            fs::create_dir_all(dest.parent().context("missing parent")?)?;
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(dest)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_http_status_does_not_extend_probe_deadline() {
        use std::{net::TcpListener, thread};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let check = Health::Http(listener.local_addr().unwrap(), "/".into(), 200);
        let peer = thread::spawn(move || {
            for _ in 0..100 {
                if let Ok((mut stream, _)) = listener.accept() {
                    for b in b"HTTP/1.1 200 OK\r\n" {
                        if stream.write_all(&[*b]).is_err() {
                            break;
                        }
                        thread::sleep(Duration::from_millis(25));
                    }
                    return;
                }
                thread::sleep(Duration::from_millis(5));
            }
            panic!("probe never connected");
        });
        let before = Instant::now();
        let healthy = check
            .test(before + Duration::from_millis(80), &mut None)
            .is_ok();
        let elapsed = before.elapsed();
        peer.join().unwrap();
        assert!(!healthy);
        assert!(elapsed < Duration::from_millis(275));
    }
    use serde_json::json;
    #[test]
    fn resolves_only_explicit_selectors() {
        let c=Config::parse(&json!({"id":"svc","ports":{"service":4123},"env":{"A":"${B}","B":"${SERVICE_ID}-${SERVICE_PORT}"},"config":{"files":[{"path":"./runtime/test","content":"${A}"}]}})).unwrap();
        let d = tempfile::tempdir().unwrap();
        c.materialize(d.path()).unwrap();
        assert_eq!(
            fs::read_to_string(d.path().join("runtime/test")).unwrap(),
            "svc-4123"
        );
        assert!(c.materialize(d.path()).is_err());
        for bad in [
            json!({"id":"svc","env":{"A":"${HOME}"}}),
            json!({"id":"svc","env":{"A":"${B}","B":"${A}"}}),
            json!({"id":"svc","config":{"files":[{"path":"../escape","content":"a"}]}}),
            json!({"id":"svc","healthchecks":[{"type":"http","url":"http://127.0.0.1:1234/"}]}),
        ] {
            assert!(Config::parse(&bad).is_err());
        }
    }
}
