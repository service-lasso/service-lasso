//! Bounded native HTTP/1.1 on one socket. No redirects, pooling or reconnection.
use lasso_catalog::Result;
use lasso_state::NativeInstance;
use ring::{
    hmac,
    rand::{SecureRandom, SystemRandom},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
const MAX_BODY: usize = 1024 * 1024;
const BUDGET: Duration = Duration::from_secs(5);
fn require(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err("native owner exchange refused".into())
    }
}
fn remaining(deadline: Instant) -> Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or_else(|| "native owner deadline exceeded".into())
}
fn line(
    reader: &mut BufReader<TcpStream>,
    deadline: Instant,
    budget: &mut usize,
) -> Result<Vec<u8>> {
    let mut line = Vec::new();
    loop {
        require(*budget > 0)?;
        *budget -= 1;
        reader
            .get_ref()
            .set_read_timeout(Some(remaining(deadline)?))?;
        let mut byte = [0];
        reader.read_exact(&mut byte)?;
        line.push(byte[0]);
        if byte[0] == b'\n' {
            require(line.ends_with(b"\r\n"))?;
            line.truncate(line.len() - 2);
            require(!line.contains(&b'\r'))?;
            return Ok(line);
        }
        require(
            byte[0] == b'\r' || byte[0] == b'\t' || byte[0].is_ascii_graphic() || byte[0] == b' ',
        )?;
    }
}
fn exchange(
    reader: &mut BufReader<TcpStream>,
    host: &str,
    method: &str,
    path: &str,
    credential: Option<&str>,
    body: Option<&Value>,
) -> Result<(u16, Value, bool)> {
    require(
        reader.buffer().is_empty()
            && matches!(method, "GET" | "POST")
            && path.starts_with('/')
            && path.bytes().all(|b| b.is_ascii_graphic()),
    )?;
    let payload = body
        .map(serde_json::to_vec)
        .transpose()?
        .unwrap_or_default();
    require(payload.len() <= 65536)?;
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nAccept: application/json\r\nConnection: keep-alive\r\n"
    );
    if let Some(token) = credential {
        require((32..=512).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_graphic()))?;
        request.push_str("Authorization: Bearer ");
        request.push_str(token);
        request.push_str("\r\n");
    }
    if body.is_some() {
        request.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            payload.len()
        ));
    }
    request.push_str("\r\n");
    let mut bytes = request.into_bytes();
    bytes.extend_from_slice(&payload);
    let deadline = Instant::now() + BUDGET;
    let mut offset = 0;
    while offset < bytes.len() {
        reader
            .get_ref()
            .set_write_timeout(Some(remaining(deadline)?))?;
        let end = bytes.len().min(offset + 4096);
        let count = reader.get_mut().write(&bytes[offset..end])?;
        require(count > 0)?;
        offset += count;
    }
    let mut budget = 16384;
    let status = line(reader, deadline, &mut budget)?;
    let status = std::str::from_utf8(&status)?;
    let parts = status.splitn(3, ' ').collect::<Vec<_>>();
    require(
        parts.len() == 3
            && parts[0] == "HTTP/1.1"
            && parts[1].len() == 3
            && parts[1].bytes().all(|b| b.is_ascii_digit()),
    )?;
    let status = parts[1].parse::<u16>()?;
    let mut headers = BTreeMap::new();
    loop {
        let header = line(reader, deadline, &mut budget)?;
        if header.is_empty() {
            break;
        }
        let header = std::str::from_utf8(&header)?;
        let (key, value) = header
            .split_once(':')
            .ok_or("invalid native response header")?;
        require(!key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))?;
        require(
            headers
                .insert(key.to_ascii_lowercase(), value.trim().to_string())
                .is_none(),
        )?;
    }
    require(!headers.contains_key("transfer-encoding"))?;
    let length = headers
        .get("content-length")
        .ok_or("native response length required")?;
    require(!length.is_empty() && length.bytes().all(|b| b.is_ascii_digit()))?;
    let length = length.parse::<usize>()?;
    require(length <= MAX_BODY)?;
    require(
        headers
            .get("content-type")
            .is_some_and(|v| v.split(';').next() == Some("application/json")),
    )?;
    let mut data = vec![0; length];
    let mut offset = 0;
    while offset < length {
        reader
            .get_ref()
            .set_read_timeout(Some(remaining(deadline)?))?;
        let end = length.min(offset + 4096);
        let count = reader.read(&mut data[offset..end])?;
        require(count > 0)?;
        offset += count;
    }
    let close = headers.get("connection").is_some_and(|v| {
        v.split(',')
            .any(|part| part.trim().eq_ignore_ascii_case("close"))
    });
    Ok((status, lasso_state::decode_bounded_json(&data)?, close))
}
pub struct Verified {
    reader: BufReader<TcpStream>,
    record: NativeInstance,
    workspace: PathBuf,
    services: PathBuf,
    token: String,
    host: String,
}
/// Opaque owner association obtained only after authenticated same-socket readback.
/// This is neither runtime selection authority nor a previous-reader permit.
#[derive(Clone)]
pub struct Captured {
    record: NativeInstance,
    workspace: PathBuf,
    services: PathBuf,
}
impl Captured {
    pub fn binding(&self) -> &NativeInstance {
        &self.record
    }
    /// Requires the captured physical lane, a real stopped lifecycle document
    /// and its exclusive workspace lease. Never accepts an empty replacement.
    pub fn bound_stopped(&self) -> Result<bool> {
        Ok(crate::runtime::native_bound_stopped(
            &self.workspace,
            &self.services,
            &self.record,
        )?)
    }
}
impl Verified {
    fn locator(&self, busy: bool) -> Result<()> {
        require(
            lasso_state::read_native_instance(&self.workspace)?.as_ref() == Some(&self.record)
                && lasso_state::native_catalog_id(&self.services)? == self.record.services_id,
        )?;
        if busy {
            require(!lasso_state::native_lease_available(&self.workspace)?)?;
        }
        Ok(())
    }
    pub fn connect(
        workspace: &Path,
        services: &Path,
        record: NativeInstance,
        token: String,
        role: &str,
    ) -> Result<Self> {
        record.validate()?;
        require(matches!(role, "admin" | "observer"))?;
        require((32..=512).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_graphic()))?;
        require(
            !lasso_state::native_lease_available(workspace)?
                && lasso_state::read_native_instance(workspace)?.as_ref() == Some(&record)
                && lasso_state::native_catalog_id(services)? == record.services_id,
        )?;
        let host = record
            .api
            .strip_prefix("http://")
            .ok_or("invalid native origin")?
            .to_string();
        let address: SocketAddr = host.parse()?;
        require(address.ip().is_loopback())?;
        let stream = TcpStream::connect_timeout(&address, BUDGET)?;
        stream.set_nodelay(true)?;
        let mut reader = BufReader::new(stream);
        let mut nonce = [0; 32];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| "native nonce unavailable")?;
        let nonce = nonce.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let (status, value, close) = exchange(
            &mut reader,
            &host,
            "GET",
            &format!("/api/runtime/native-proof?nonce={nonce}&role={role}"),
            None,
            None,
        )?;
        require(
            status == 200
                && !close
                && value.as_object().is_some_and(|v| v.len() == 5)
                && value["protocol"] == 1
                && value["nonce"] == nonce
                && value["role"] == role,
        )?;
        let observed: NativeInstance = serde_json::from_value(value["binding"].clone())?;
        require(observed == record)?;
        let proof = value["proof"].as_str().ok_or("native proof missing")?;
        require(
            proof.len() == 64
                && proof
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        )?;
        let signature = (0..64)
            .step_by(2)
            .map(|i| u8::from_str_radix(&proof[i..i + 2], 16))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let key = hmac::Key::new(hmac::HMAC_SHA256, &Sha256::digest(token.as_bytes()));
        let message = lasso_state::native_possession_message(&record, role, &nonce)?;
        hmac::verify(&key, &message, &signature)
            .map_err(|_| "native server possession mismatch")?;
        let selected = Self {
            reader,
            record,
            workspace: workspace.into(),
            services: services.into(),
            token,
            host,
        };
        selected.locator(true)?;
        Ok(selected)
    }
    pub fn get(&mut self, path: &str) -> Result<Value> {
        self.locator(true)?;
        let (status, value, close) = exchange(
            &mut self.reader,
            &self.host,
            "GET",
            path,
            Some(&self.token),
            None,
        )?;
        require(status == 200 && !close)?;
        self.locator(true)?;
        Ok(value)
    }
    /// Associate exact lifetime custody with an actual authenticated owner.
    /// The expected tag comes from the caller's independently verified profile.
    pub fn capture(&mut self, expected_tag: &str) -> Result<Captured> {
        require(
            expected_tag.len() == 64
                && expected_tag
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                && self.record.artifact_tag.as_deref() == Some(expected_tag),
        )?;
        let view = self.get("/api/runtime/instance")?;
        let observed: NativeInstance = serde_json::from_value(view["nativeBinding"].clone())?;
        require(
            observed == self.record
                && view["instance"]["instanceId"] == self.record.instance_id
                && view["instance"]["generationId"] == self.record.instance_id
                && view["instance"]["apiUrl"] == self.record.api,
        )?;
        self.locator(true)?;
        Ok(Captured {
            record: self.record.clone(),
            workspace: self.workspace.clone(),
            services: self.services.clone(),
        })
    }
    pub fn shutdown(&mut self) -> Result<()> {
        self.locator(true)?;
        let body = json!({"confirm":true,"instanceId":self.record.instance_id,"workspaceId":self.record.workspace_id,"servicesId":self.record.services_id});
        let (status, value, _) = exchange(
            &mut self.reader,
            &self.host,
            "POST",
            "/api/runtime/actions/shutdown",
            Some(&self.token),
            Some(&body),
        )?;
        require(status == 202 && value == json!({"ok":true,"action":"shutdown","accepted":true}))?;
        match lasso_state::read_native_instance(&self.workspace)? {
            Some(_) => self.locator(false),
            None => {
                require(
                    lasso_state::native_catalog_id(&self.services)? == self.record.services_id,
                )?;
                require(lasso_state::native_lease_available(&self.workspace)?)?;
                require(crate::runtime::native_bound_stopped(
                    &self.workspace,
                    &self.services,
                    &self.record,
                )?)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::BufRead, net::TcpListener, thread};
    const TOKEN: &str = "isolated-native-proof-owner-00000000000000000000";
    fn fixture() -> (
        tempfile::TempDir,
        lasso_state::Workspace,
        PathBuf,
        PathBuf,
        NativeInstance,
        TcpListener,
    ) {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().join("workspace");
        let state = lasso_state::create_private_workspace(&workspace).unwrap();
        let services = root.path().join("services");
        std::fs::create_dir(&services).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let record = NativeInstance {
            schema_version: 1,
            artifact_tag: Some("a".repeat(64)),
            workspace_id: state.native_workspace_id().unwrap(),
            services_id: lasso_state::native_catalog_id(&services).unwrap(),
            instance_id: format!("native-owner-{}", "e".repeat(32)),
            api: format!("http://{}", listener.local_addr().unwrap()),
        };
        state.publish_native_instance(&record).unwrap();
        (root, state, workspace, services, record, listener)
    }
    fn request(reader: &mut BufReader<TcpStream>) -> String {
        let mut raw = String::new();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert!(!line.is_empty());
            raw.push_str(&line);
            assert!(raw.len() < 16384);
            if line == "\r\n" {
                return raw;
            }
        }
    }
    fn proof(record: &NativeInstance, request: &str, valid: bool) -> Value {
        let path = request
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap();
        let nonce = path
            .split_once("?nonce=")
            .unwrap()
            .1
            .split_once("&role=")
            .unwrap()
            .0;
        let message = lasso_state::native_possession_message(record, "admin", nonce).unwrap();
        let key = hmac::Key::new(hmac::HMAC_SHA256, &Sha256::digest(TOKEN.as_bytes()));
        let signature = if valid {
            hmac::sign(&key, &message)
                .as_ref()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        } else {
            "0".repeat(64)
        };
        json!({"protocol":1,"binding":record,"nonce":nonce,"role":"admin","proof":signature})
    }
    fn response(reader: &mut BufReader<TcpStream>, value: &Value) {
        let body = value.to_string();
        write!(reader.get_mut(),"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{body}",body.len()).unwrap();
    }
    #[test]
    fn valid_possession_and_credential_use_share_one_socket() {
        let (_root, _lease, workspace, services, record, listener) = fixture();
        let server_record = record.clone();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(BUDGET)).unwrap();
            let mut reader = BufReader::new(stream);
            let first = request(&mut reader);
            assert!(!first.contains("Authorization:"));
            response(&mut reader, &proof(&server_record, &first, true));
            let second = request(&mut reader);
            assert!(second.contains(&format!("Authorization: Bearer {TOKEN}")));
            assert!(second.starts_with("GET /api/runtime/instance "));
            response(&mut reader, &json!({"ok":true}));
        });
        let mut selected =
            Verified::connect(&workspace, &services, record, TOKEN.into(), "admin").unwrap();
        assert_eq!(
            selected.get("/api/runtime/instance").unwrap(),
            json!({"ok":true})
        );
        server.join().unwrap();
    }
    #[test]
    fn invalid_or_foreign_proofs_receive_no_credential() {
        for foreign in [false, true] {
            let (_root, _lease, workspace, services, record, listener) = fixture();
            let mut server_record = record.clone();
            if foreign {
                server_record.instance_id = format!("native-owner-{}", "f".repeat(32));
            }
            let server = thread::spawn(move || {
                let (stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(BUDGET)).unwrap();
                let mut reader = BufReader::new(stream);
                let first = request(&mut reader);
                assert!(!first.contains("Authorization:"));
                response(&mut reader, &proof(&server_record, &first, foreign));
                let mut extra = [0];
                assert_eq!(reader.read(&mut extra).unwrap(), 0);
            });
            assert!(
                Verified::connect(&workspace, &services, record, TOKEN.into(), "admin").is_err()
            );
            server.join().unwrap();
        }
    }
    #[test]
    fn capture_requires_exact_tag_and_authenticated_instance_readback() {
        for valid in [false, true] {
            let (_root, _lease, workspace, services, record, listener) = fixture();
            let server_record = record.clone();
            let server = thread::spawn(move || {
                let (stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream);
                let first = request(&mut reader);
                assert!(!first.contains("Authorization:"));
                response(&mut reader, &proof(&server_record, &first, true));
                let second = request(&mut reader);
                assert!(second.contains(&format!("Authorization: Bearer {TOKEN}")));
                let mut view = json!({"nativeBinding":server_record,"instance":{
                    "instanceId":server_record.instance_id,
                    "generationId":server_record.instance_id,"apiUrl":server_record.api}});
                if !valid {
                    view["instance"]["generationId"] = json!("swapped");
                }
                response(&mut reader, &view);
            });
            let mut owner =
                Verified::connect(&workspace, &services, record.clone(), TOKEN.into(), "admin")
                    .unwrap();
            // A mismatching custody tag refuses before any credentialed request.
            assert!(owner.capture(&"b".repeat(64)).is_err());
            let captured = owner.capture(&"a".repeat(64));
            if valid {
                let captured = captured.unwrap();
                assert_eq!(captured.binding(), &record);
                assert!(captured.bound_stopped().is_err()); // owner lease is live
            } else {
                assert!(captured.is_err());
            }
            server.join().unwrap();
        }
    }
    #[test]
    fn lost_verified_connection_never_reconnects() {
        let (_root, _lease, workspace, services, record, listener) = fixture();
        let accepting = listener.try_clone().unwrap();
        let server_record = record.clone();
        let server = thread::spawn(move || {
            let (stream, _) = accepting.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let first = request(&mut reader);
            response(&mut reader, &proof(&server_record, &first, true));
        });
        let mut selected =
            Verified::connect(&workspace, &services, record, TOKEN.into(), "admin").unwrap();
        server.join().unwrap();
        assert!(selected.get("/api/runtime/instance").is_err());
        listener.set_nonblocking(true).unwrap();
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}
