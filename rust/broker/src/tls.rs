//! Built-in Vault TLS CA transport, ref/scope guards and ephemeral projection.
//! Private root key material is never accepted, requested or projected here.
use crate::{Client, Error, lifecycle};
use serde::Serialize;
use serde_json::Value;
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const MAX_PEM_LEN: usize = 1_048_576;
const MAX_PFX_LEN: usize = 4 * 1024 * 1024;
const MAX_ID_LEN: usize = 128;
const MAX_REF_LEN: usize = 1024;
const LEAF_CERT_FILE: &str = "leaf-cert.pem";
const LEAF_KEY_FILE: &str = "leaf-key.pem";
const LEAF_PFX_FILE: &str = "leaf.pfx";

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Strict Vault TLS namespace guard. Allows only non-CA-key `trust/tls/*` refs.
pub fn validate_tls_ref(reference: &str) -> Result<(), Error> {
    if reference.is_empty()
        || reference.len() > MAX_REF_LEN
        || reference.contains('\0')
        || reference.contains('\\')
        || reference.contains("..")
        || reference
            .bytes()
            .any(|b| b.is_ascii_control() || b == b' ' || b == b'%')
    {
        return Err(Error::InvalidConfiguration);
    }
    if reference.starts_with("trust/publishers/") || !reference.starts_with("trust/tls/") {
        return Err(Error::Denied);
    }
    let segments: Vec<&str> = reference.split('/').collect();
    if segments.len() < 3
        || segments
            .iter()
            .any(|segment| segment.is_empty() || *segment == "." || *segment == "..")
    {
        return Err(Error::InvalidConfiguration);
    }
    for segment in segments {
        if !segment
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@._-".contains(&b))
        {
            return Err(Error::InvalidConfiguration);
        }
        let lower = segment.to_ascii_lowercase();
        if lower == "root-ca-key" || lower.contains("ca-key") {
            return Err(Error::Denied);
        }
    }
    Ok(())
}

fn valid_scope_id(value: &str, limit: usize) -> bool {
    !value.is_empty()
        && value.len() <= limit
        && !value.contains("..")
        && value != "."
        && value != ".."
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@._-".contains(&b))
}

fn valid_domain(value: &str) -> bool {
    if value.is_empty() || value.len() > 253 || value.contains("..") || value.contains(' ') {
        return false;
    }
    let host = value.strip_prefix("*.").unwrap_or(value);
    if host.is_empty() || host.starts_with('.') || host.ends_with('.') {
        return false;
    }
    host.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}

/// Scoped leaf request sent to `POST /v1/trust/tls/issue-leaf`.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub struct LeafIssuanceRequest {
    pub service_id: String,
    pub domains: Vec<String>,
    pub ips: Vec<String>,
    pub validity_days: u32,
    pub include_pkcs12: bool,
    pub include_client_auth: bool,
}

impl LeafIssuanceRequest {
    fn validate(&self) -> Result<(), Error> {
        if !valid_scope_id(&self.service_id, MAX_ID_LEN)
            || self.domains.len() > 64
            || self.ips.len() > 64
            || (self.domains.is_empty() && self.ips.is_empty())
            || self.domains.iter().any(|domain| !valid_domain(domain))
            || self
                .ips
                .iter()
                .any(|ip| ip.parse::<std::net::IpAddr>().is_err())
            || self.validity_days > 397
        {
            return Err(Error::InvalidConfiguration);
        }
        Ok(())
    }
}

/// Issued leaf material. Never derives `Debug`; private key bytes stay private.
#[derive(Clone)]
pub struct TlsLeafMaterial {
    pub cert_pem: String,
    pub key_pem: String,
    pub pfx: Option<Vec<u8>>,
    pub pkcs12_password_ref: Option<String>,
    pub pfx_password: Option<String>,
}

impl TlsLeafMaterial {
    pub fn validate(&self, include_pfx: bool) -> Result<(), Error> {
        if !valid_cert_pem(&self.cert_pem) || !valid_key_pem(&self.key_pem) {
            return Err(Error::InvalidResponse);
        }
        if let Some(reference) = self.pkcs12_password_ref.as_deref() {
            validate_tls_ref(reference)?;
        }
        if include_pfx {
            let pfx = self
                .pfx
                .as_ref()
                .filter(|bytes| !bytes.is_empty() && bytes.len() <= MAX_PFX_LEN)
                .ok_or(Error::InvalidResponse)?;
            let _ = pfx;
            let has_password = self.pfx_password.as_deref().is_some_and(valid_passphrase);
            if !has_password && self.pkcs12_password_ref.is_none() {
                return Err(Error::InvalidResponse);
            }
        }
        Ok(())
    }
}

fn valid_cert_pem(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_PEM_LEN
        && !value.contains('\0')
        && !value.contains("PRIVATE KEY")
        && value.contains("-----BEGIN CERTIFICATE-----")
        && value.contains("-----END CERTIFICATE-----")
}

fn valid_key_pem(value: &str) -> bool {
    if value.is_empty() || value.len() > MAX_PEM_LEN || value.contains('\0') {
        return false;
    }
    let mut in_key = false;
    let mut blocks = 0usize;
    for line in value.lines().map(str::trim) {
        if line.starts_with("-----BEGIN ") && line.ends_with("PRIVATE KEY-----") {
            if in_key {
                return false;
            }
            in_key = true;
            blocks += 1;
        } else if line.starts_with("-----END ") && line.ends_with("PRIVATE KEY-----") {
            if !in_key {
                return false;
            }
            in_key = false;
        }
    }
    blocks > 0 && !in_key
}

fn valid_passphrase(value: &str) -> bool {
    !value.is_empty() && value.len() <= 512 && value.bytes().all(|b| b.is_ascii_graphic())
}

/// Projected runtime file paths for one lease.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectedTlsFiles {
    pub lease_dir: PathBuf,
    pub cert_file: PathBuf,
    pub key_file: PathBuf,
    pub pfx_file: Option<PathBuf>,
}

impl ProjectedTlsFiles {
    /// Atomic refresh of projected cert/key (and optional PFX) files.
    pub fn refresh(&self, material: &TlsLeafMaterial, include_pfx: bool) -> Result<(), Error> {
        material.validate(include_pfx)?;
        create_private_dir(&self.lease_dir)?;
        write_atomic(&self.cert_file, material.cert_pem.as_bytes())?;
        write_atomic(&self.key_file, material.key_pem.as_bytes())?;
        let pfx_path = self
            .pfx_file
            .clone()
            .unwrap_or_else(|| self.lease_dir.join(LEAF_PFX_FILE));
        if include_pfx {
            write_atomic(
                &pfx_path,
                material.pfx.as_ref().ok_or(Error::InvalidResponse)?,
            )?;
        } else {
            remove_if_exists(&pfx_path)?;
        }
        Ok(())
    }
}

/// Lease-scoped projector for leaf cert/key and optional PFX files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TlsSecretProjector {
    root: PathBuf,
}

impl TlsSecretProjector {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn lease_directory(&self, service_id: &str, lease_id: &str) -> Result<PathBuf, Error> {
        if !valid_scope_id(service_id, MAX_ID_LEN) || !valid_scope_id(lease_id, MAX_ID_LEN) {
            return Err(Error::InvalidConfiguration);
        }
        Ok(self.root.join(service_id).join(lease_id))
    }

    /// Materialize only leaf-cert.pem, leaf-key.pem and optional leaf.pfx.
    pub fn project(
        &self,
        service_id: &str,
        lease_id: &str,
        leaf_ref: &str,
        material: &TlsLeafMaterial,
        include_pfx: bool,
    ) -> Result<ProjectedTlsFiles, Error> {
        validate_tls_ref(leaf_ref)?;
        material.validate(include_pfx)?;
        let lease_dir = self.lease_directory(service_id, lease_id)?;
        let service_dir = self.root.join(service_id);
        create_private_dir(&self.root)?;
        create_private_dir(&service_dir)?;
        create_private_dir(&lease_dir)?;
        let files = ProjectedTlsFiles {
            cert_file: lease_dir.join(LEAF_CERT_FILE),
            key_file: lease_dir.join(LEAF_KEY_FILE),
            pfx_file: include_pfx.then(|| lease_dir.join(LEAF_PFX_FILE)),
            lease_dir,
        };
        files.refresh(material, include_pfx)?;
        Ok(files)
    }

    /// Atomic refresh of an existing projection after renewal.
    pub fn refresh(
        &self,
        files: &ProjectedTlsFiles,
        material: &TlsLeafMaterial,
        include_pfx: bool,
    ) -> Result<(), Error> {
        if !files.lease_dir.starts_with(&self.root) || files.lease_dir == self.root {
            return Err(Error::Denied);
        }
        files.refresh(material, include_pfx)
    }

    /// Idempotent stop cleanup of projected files and the lease directory.
    pub fn cleanup(&self, files: &ProjectedTlsFiles) -> Result<(), Error> {
        if !files.lease_dir.starts_with(&self.root) || files.lease_dir == self.root {
            return Err(Error::Denied);
        }
        remove_directory_if_exists(&files.lease_dir)
    }

    /// Idempotent cleanup by scope identifiers without holding prior handles.
    pub fn cleanup_lease(&self, service_id: &str, lease_id: &str) -> Result<(), Error> {
        let lease_dir = self.lease_directory(service_id, lease_id)?;
        remove_directory_if_exists(&lease_dir)
    }
}

/// Render Traefik dynamic file-provider TLS configuration for projected paths.
pub fn render_traefik_tls_config(files: &ProjectedTlsFiles) -> String {
    format!(
        "tls:\n  certificates:\n    - certFile: {}\n      keyFile: {}\n",
        yaml_quote(&files.cert_file.to_string_lossy()),
        yaml_quote(&files.key_file.to_string_lossy())
    )
}

fn yaml_quote(value: &str) -> String {
    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('"');
    for ch in value.chars() {
        match ch {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            c if c.is_control() => quoted.push_str(&format!("\\u{:04x}", c as u32)),
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

fn create_private_dir(path: &Path) -> Result<(), Error> {
    fs::create_dir_all(path).map_err(|_| Error::Unavailable)?;
    set_private_mode(path, 0o700)
}

fn remove_if_exists(path: &Path) -> Result<(), Error> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(_) => Err(Error::Unavailable),
    }
}

fn remove_directory_if_exists(path: &Path) -> Result<(), Error> {
    match fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(_) => Err(Error::Unavailable),
    }
}

#[cfg(unix)]
fn set_private_mode(path: &Path, mode: u32) -> Result<(), Error> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).map_err(|_| Error::Unavailable)
}

#[cfg(not(unix))]
fn set_private_mode(_path: &Path, _mode: u32) -> Result<(), Error> {
    Ok(())
}

fn write_atomic(target: &Path, bytes: &[u8]) -> Result<(), Error> {
    let directory = target.parent().ok_or(Error::InvalidConfiguration)?;
    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(Error::InvalidConfiguration)?;
    for _ in 0..8 {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temporary = directory.join(format!(
            ".{file_name}.tmp-{}-{sequence}",
            std::process::id()
        ));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = match options.open(&temporary) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(_) => return Err(Error::Unavailable),
        };
        let write_result = (|| -> std::io::Result<()> {
            file.write_all(bytes)?;
            file.sync_all()
        })();
        drop(file);
        if write_result.is_err() {
            let _ = fs::remove_file(&temporary);
            return Err(Error::Unavailable);
        }
        if set_private_mode(&temporary, 0o600).is_err() || fs::rename(&temporary, target).is_err() {
            let _ = fs::remove_file(&temporary);
            return Err(Error::Unavailable);
        }
        if let Ok(handle) = File::open(directory) {
            let _ = handle.sync_all();
        }
        return Ok(());
    }
    Err(Error::Unavailable)
}

fn decode_base64(input: &str) -> Result<Vec<u8>, Error> {
    let bytes = input.as_bytes();
    if bytes.is_empty() || bytes.len() % 4 != 0 {
        return Err(Error::InvalidResponse);
    }
    let value = |byte: u8| -> Option<u8> {
        match byte {
            b'A'..=b'Z' => Some(byte - b'A'),
            b'a'..=b'z' => Some(byte - b'a' + 26),
            b'0'..=b'9' => Some(byte - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut output = Vec::with_capacity(bytes.len() / 4 * 3);
    for (index, chunk) in bytes.chunks_exact(4).enumerate() {
        let last = index + 1 == bytes.len() / 4;
        let a = value(chunk[0]).ok_or(Error::InvalidResponse)?;
        let b = value(chunk[1]).ok_or(Error::InvalidResponse)?;
        let pad2 = chunk[2] == b'=';
        let pad3 = chunk[3] == b'=';
        if (pad2 || pad3) && !last || pad2 && !pad3 {
            return Err(Error::InvalidResponse);
        }
        let c = if pad2 {
            0
        } else {
            value(chunk[2]).ok_or(Error::InvalidResponse)?
        };
        let d = if pad3 {
            0
        } else {
            value(chunk[3]).ok_or(Error::InvalidResponse)?
        };
        output.push((a << 2) | (b >> 4));
        if !pad2 {
            output.push((b << 4) | (c >> 2));
        }
        if !pad3 {
            output.push((c << 6) | d);
        }
    }
    Ok(output)
}

impl Client {
    /// Fetch the public Vault TLS Root CA from `GET /v1/trust/tls/root-ca`.
    pub async fn fetch_root_ca(&self) -> Result<String, Error> {
        let value = tokio::time::timeout(
            self.deadline,
            self.connect(lifecycle::Operation::RootCa, Vec::new()),
        )
        .await
        .map_err(|_| Error::Timeout)??;
        if let Some(service_id) = value.get("serviceId") {
            if service_id.as_str() != Some("@secretsbroker") {
                return Err(Error::InvalidResponse);
            }
        }
        let pem = value
            .get("root_ca_pem")
            .and_then(Value::as_str)
            .ok_or(Error::InvalidResponse)?;
        if pem.is_empty()
            || pem.len() > MAX_PEM_LEN
            || pem.contains('\0')
            || pem.contains("PRIVATE KEY")
            || !pem.contains("-----BEGIN CERTIFICATE-----")
            || !pem.contains("-----END CERTIFICATE-----")
        {
            return Err(Error::InvalidResponse);
        }
        Ok(pem.to_owned())
    }

    /// Issue or renew a SAN leaf certificate via `POST /v1/trust/tls/issue-leaf`.
    pub async fn issue_leaf_cert(
        &self,
        request: &LeafIssuanceRequest,
    ) -> Result<TlsLeafMaterial, Error> {
        request.validate()?;
        let payload = serde_json::to_vec(request).map_err(|_| Error::InvalidConfiguration)?;
        if payload.len() > MAX_PEM_LEN {
            return Err(Error::TooLarge);
        }
        let value = tokio::time::timeout(
            self.deadline,
            self.connect(lifecycle::Operation::IssueLeaf, payload),
        )
        .await
        .map_err(|_| Error::Timeout)??;
        if let Some(service_id) = value.get("serviceId") {
            if service_id.as_str() != Some("@secretsbroker") {
                return Err(Error::InvalidResponse);
            }
        }
        if let Some(leaf_ref) = value.get("leafRef").and_then(Value::as_str) {
            validate_tls_ref(leaf_ref)?;
        }
        let cert_pem = value
            .get("leaf_cert_pem")
            .and_then(Value::as_str)
            .ok_or(Error::InvalidResponse)?
            .to_owned();
        let key_pem = value
            .get("leaf_key_pem")
            .and_then(Value::as_str)
            .ok_or(Error::InvalidResponse)?
            .to_owned();
        let pfx = match value.get("pkcs12_base64") {
            None | Some(Value::Null) => None,
            Some(Value::String(encoded)) => Some(decode_base64(encoded)?),
            Some(_) => return Err(Error::InvalidResponse),
        };
        let pkcs12_password_ref = match value.get("pkcs12_password_ref") {
            None | Some(Value::Null) => None,
            Some(Value::String(reference)) => {
                validate_tls_ref(reference)?;
                Some(reference.clone())
            }
            Some(_) => return Err(Error::InvalidResponse),
        };
        let material = TlsLeafMaterial {
            cert_pem,
            key_pem,
            pfx,
            pkcs12_password_ref,
            pfx_password: None,
        };
        material.validate(request.include_pkcs12)?;
        Ok(material)
    }
}
