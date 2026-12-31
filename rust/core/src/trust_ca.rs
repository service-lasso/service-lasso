//! Public-CA-only OS/browser trust-store helper for the Vault TLS CA.
//! Operates strictly on the public `rootCA.pem`; private key material is never
//! accepted or passed to any trust hook.
use anyhow::{Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const PUBLIC_ROOT_CA_FILE: &str = "rootCA.pem";
const MAX_PEM_BYTES: usize = 1_048_576;
const LINUX_TRUST_PATH: &str = "/usr/local/share/ca-certificates/service-lasso-rootCA.crt";
const MACOS_KEYCHAIN: &str = "/Library/Keychains/System.keychain";
const NSS_DATABASE: &str = "sql:$HOME/.pki/nssdb";
const NSS_NICKNAME: &str = "Service Lasso Local CA";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrustCaAction {
    Install,
    Uninstall,
    Status,
}

impl TrustCaAction {
    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "install" => Ok(Self::Install),
            "uninstall" => Ok(Self::Uninstall),
            "status" => Ok(Self::Status),
            _ => bail!("expected trust ca action install, uninstall, or status"),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Uninstall => "uninstall",
            Self::Status => "status",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrustPlatform {
    Linux,
    MacOs,
    Windows,
}

impl TrustPlatform {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "linux" => Ok(Self::Linux),
            "macos" | "darwin" => Ok(Self::MacOs),
            "windows" | "win32" => Ok(Self::Windows),
            _ => bail!("expected platform linux, macos, or windows"),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Linux => "linux",
            Self::MacOs => "macos",
            Self::Windows => "windows",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrustStore {
    LinuxCaCertificates,
    MacOsKeychain,
    WindowsCertStore,
    Nss,
}

impl TrustStore {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LinuxCaCertificates => "linux-ca-certificates",
            Self::MacOsKeychain => "macos-keychain",
            Self::WindowsCertStore => "windows-cert-store",
            Self::Nss => "nss",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicCaCertificate {
    pub pem: String,
    pub fingerprints_sha256: Vec<String>,
}

impl PublicCaCertificate {
    pub fn fingerprint_sha256(&self) -> &str {
        &self.fingerprints_sha256[0]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustCaHook {
    pub store: TrustStore,
    pub program: String,
    pub args: Vec<String>,
    pub requires_elevation: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustCaPlan {
    pub action: TrustCaAction,
    pub platform: TrustPlatform,
    pub ca_pem_path: PathBuf,
    pub fingerprint_sha256: String,
    pub hooks: Vec<TrustCaHook>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustCaStatus {
    pub platform: TrustPlatform,
    pub ca_pem_path: PathBuf,
    pub fingerprint_sha256: String,
    pub fingerprints_sha256: Vec<String>,
    pub public_only: bool,
    pub hooks: Vec<TrustCaHook>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustCaReport {
    pub action: TrustCaAction,
    pub platform: TrustPlatform,
    pub ca_pem_path: PathBuf,
    pub fingerprint_sha256: String,
    pub public_only: bool,
    pub executed_hooks: Vec<TrustCaHook>,
}

pub fn root_ca_path(data_dir: &Path) -> PathBuf {
    data_dir.join(PUBLIC_ROOT_CA_FILE)
}

/// Reject any path that is not explicitly the public `rootCA.pem` member.
pub fn validate_public_root_ca_path(path: &Path) -> Result<()> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| anyhow::anyhow!("invalid public rootCA.pem path"))?;
    ensure!(
        name == PUBLIC_ROOT_CA_FILE,
        "host trust helper only accepts public rootCA.pem"
    );
    Ok(())
}

fn load_public_root_ca(path: &Path) -> Result<PublicCaCertificate> {
    validate_public_root_ca_path(path)?;
    let metadata = fs::symlink_metadata(path)?;
    ensure!(
        metadata.file_type().is_file() && !metadata.file_type().is_symlink(),
        "rootCA.pem must be a regular file"
    );
    ensure!(
        metadata.len() <= MAX_PEM_BYTES as u64,
        "rootCA.pem exceeds size bound"
    );
    let contents = fs::read_to_string(path)?;
    validate_public_ca_pem(&contents)
}

/// Accept only public X.509 CERTIFICATE PEM blocks and compute DER SHA-256
/// fingerprints. Any PRIVATE KEY block or non-certificate content is rejected.
pub fn validate_public_ca_pem(input: &str) -> Result<PublicCaCertificate> {
    ensure!(!input.is_empty(), "empty public CA PEM");
    ensure!(
        input.len() <= MAX_PEM_BYTES,
        "public CA PEM exceeds size bound"
    );
    ensure!(input.is_ascii(), "public CA PEM must be ASCII");
    ensure!(
        !input.to_ascii_uppercase().contains("PRIVATE KEY"),
        "private key material is forbidden in public CA PEM"
    );
    let mut certificates = Vec::new();
    let mut in_block = false;
    let mut body = String::new();
    for raw_line in input.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if !in_block {
            ensure!(
                line == "-----BEGIN CERTIFICATE-----",
                "only public CERTIFICATE PEM blocks are accepted"
            );
            in_block = true;
            body.clear();
            continue;
        }
        if line == "-----END CERTIFICATE-----" {
            let der = decode_base64(&body)?;
            validate_der_certificate(&der)?;
            let fingerprint = format!("{:x}", Sha256::digest(&der));
            certificates.push(fingerprint);
            in_block = false;
            body.clear();
            continue;
        }
        ensure!(
            !line.starts_with("-----"),
            "unexpected PEM marker in public CA PEM"
        );
        ensure!(
            line.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"+//=".contains(&b)),
            "invalid base64 content in public CA PEM"
        );
        body.push_str(line);
    }
    ensure!(!in_block, "unterminated CERTIFICATE PEM block");
    ensure!(!certificates.is_empty(), "no public CERTIFICATE PEM block");
    Ok(PublicCaCertificate {
        pem: input.trim().to_owned(),
        fingerprints_sha256: certificates,
    })
}

fn decode_base64(input: &str) -> Result<Vec<u8>> {
    let bytes = input.as_bytes();
    ensure!(!bytes.is_empty(), "empty certificate body");
    ensure!(bytes.len().is_multiple_of(4), "invalid base64 length");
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
    let chunks = bytes.len() / 4;
    for (index, chunk) in bytes.as_chunks::<4>().0.iter().enumerate() {
        let last = index + 1 == chunks;
        let a = value(chunk[0]).ok_or_else(|| anyhow::anyhow!("invalid base64"))?;
        let b = value(chunk[1]).ok_or_else(|| anyhow::anyhow!("invalid base64"))?;
        let pad2 = chunk[2] == b'=';
        let pad3 = chunk[3] == b'=';
        ensure!(!((pad2 || pad3) && !last), "invalid base64 padding");
        ensure!(!(pad2 && !pad3), "invalid base64 padding");
        let c = if pad2 {
            0
        } else {
            value(chunk[2]).ok_or_else(|| anyhow::anyhow!("invalid base64"))?
        };
        let d = if pad3 {
            0
        } else {
            value(chunk[3]).ok_or_else(|| anyhow::anyhow!("invalid base64"))?
        };
        output.push((a << 2) | (b >> 4));
        if !pad2 {
            output.push((b << 4) | (c >> 2));
        }
        if !pad3 {
            output.push((c << 6) | d);
        }
    }
    ensure!(!output.is_empty(), "empty certificate body");
    Ok(output)
}

fn parse_der_length(bytes: &[u8]) -> Result<(usize, usize)> {
    ensure!(bytes.len() >= 2, "truncated DER length");
    let first = bytes[1];
    if first & 0x80 == 0 {
        return Ok((first as usize, 2));
    }
    let count = (first & 0x7f) as usize;
    ensure!((1..=4).contains(&count), "invalid DER length encoding");
    ensure!(bytes.len() >= 2 + count, "truncated DER length");
    ensure!(bytes[2] != 0, "non-minimal DER length");
    let mut length = 0usize;
    for &byte in &bytes[2..2 + count] {
        length = length
            .checked_mul(256)
            .and_then(|value| value.checked_add(byte as usize))
            .ok_or_else(|| anyhow::anyhow!("DER length overflow"))?;
    }
    ensure!(length >= 0x80, "non-minimal DER length");
    Ok((length, 2 + count))
}

fn validate_der_certificate(der: &[u8]) -> Result<()> {
    ensure!(
        der.len() >= 2 && der[0] == 0x30,
        "certificate body is not a DER sequence"
    );
    let (length, header) = parse_der_length(der)?;
    ensure!(
        header.checked_add(length) == Some(der.len()),
        "invalid DER certificate length"
    );
    ensure!(
        length >= 2 && der.get(header) == Some(&0x30),
        "certificate body is not an X.509 certificate"
    );
    let inner = &der[header..];
    let (inner_length, inner_header) = parse_der_length(inner)?;
    ensure!(
        inner_header
            .checked_add(inner_length)
            .is_some_and(|end| end <= inner.len()),
        "invalid X.509 TBSCertificate structure"
    );
    Ok(())
}

fn hook(store: TrustStore, program: &str, args: &[&str], requires_elevation: bool) -> TrustCaHook {
    TrustCaHook {
        store,
        program: program.to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        requires_elevation,
    }
}

/// Install/uninstall/status hooks for each supported trust store.
pub fn hooks_for_store(
    action: TrustCaAction,
    store: TrustStore,
    ca_path: &Path,
    cert: &PublicCaCertificate,
) -> Vec<TrustCaHook> {
    let ca = ca_path.to_string_lossy().to_string();
    let fingerprint = cert.fingerprint_sha256().to_owned();
    match store {
        TrustStore::LinuxCaCertificates => match action {
            TrustCaAction::Install => vec![
                hook(
                    store,
                    "install",
                    &["-m", "0644", &ca, LINUX_TRUST_PATH],
                    true,
                ),
                hook(store, "update-ca-certificates", &[], true),
            ],
            TrustCaAction::Uninstall => vec![
                hook(store, "rm", &["-f", LINUX_TRUST_PATH], true),
                hook(store, "update-ca-certificates", &["--fresh"], true),
            ],
            TrustCaAction::Status => vec![hook(store, "test", &["-f", LINUX_TRUST_PATH], false)],
        },
        TrustStore::MacOsKeychain => match action {
            TrustCaAction::Install => vec![hook(
                store,
                "security",
                &[
                    "add-trusted-cert",
                    "-d",
                    "-r",
                    "trustRoot",
                    "-k",
                    MACOS_KEYCHAIN,
                    &ca,
                ],
                true,
            )],
            TrustCaAction::Uninstall => vec![hook(
                store,
                "security",
                &["delete-certificate", "-Z", &fingerprint, MACOS_KEYCHAIN],
                true,
            )],
            TrustCaAction::Status => vec![hook(
                store,
                "security",
                &["find-certificate", "-a", "-Z", MACOS_KEYCHAIN],
                false,
            )],
        },
        TrustStore::WindowsCertStore => match action {
            TrustCaAction::Install => {
                vec![hook(
                    store,
                    "certutil",
                    &["-addstore", "-f", "Root", &ca],
                    true,
                )]
            }
            TrustCaAction::Uninstall => vec![hook(
                store,
                "certutil",
                &["-delstore", "Root", &fingerprint],
                true,
            )],
            TrustCaAction::Status => {
                vec![hook(
                    store,
                    "certutil",
                    &["-store", "Root", &fingerprint],
                    false,
                )]
            }
        },
        TrustStore::Nss => match action {
            TrustCaAction::Install => vec![hook(
                store,
                "certutil",
                &[
                    "-A",
                    "-n",
                    NSS_NICKNAME,
                    "-t",
                    "C,,",
                    "-i",
                    &ca,
                    "-d",
                    NSS_DATABASE,
                ],
                false,
            )],
            TrustCaAction::Uninstall => vec![hook(
                store,
                "certutil",
                &["-D", "-n", NSS_NICKNAME, "-d", NSS_DATABASE],
                false,
            )],
            TrustCaAction::Status => vec![hook(
                store,
                "certutil",
                &["-L", "-n", NSS_NICKNAME, "-d", NSS_DATABASE],
                false,
            )],
        },
    }
}

/// Build a plan for the platform's native store plus NSS browser databases.
pub fn plan_trust_ca(
    action: TrustCaAction,
    platform: TrustPlatform,
    ca_path: &Path,
    cert: &PublicCaCertificate,
) -> Result<TrustCaPlan> {
    validate_public_root_ca_path(ca_path)?;
    let stores: &[TrustStore] = match platform {
        TrustPlatform::Linux => &[TrustStore::LinuxCaCertificates, TrustStore::Nss],
        TrustPlatform::MacOs => &[TrustStore::MacOsKeychain, TrustStore::Nss],
        TrustPlatform::Windows => &[TrustStore::WindowsCertStore, TrustStore::Nss],
    };
    let mut hooks = Vec::new();
    for &store in stores {
        hooks.extend(hooks_for_store(action, store, ca_path, cert));
    }
    Ok(TrustCaPlan {
        action,
        platform,
        ca_pem_path: ca_path.to_path_buf(),
        fingerprint_sha256: cert.fingerprint_sha256().to_owned(),
        hooks,
    })
}

/// Validate public rootCA.pem and describe status/probe hooks without mutation.
pub fn status(ca_path: &Path, platform: TrustPlatform) -> Result<TrustCaStatus> {
    let cert = load_public_root_ca(ca_path)?;
    let plan = plan_trust_ca(TrustCaAction::Status, platform, ca_path, &cert)?;
    Ok(TrustCaStatus {
        platform,
        ca_pem_path: ca_path.to_path_buf(),
        fingerprint_sha256: cert.fingerprint_sha256().to_owned(),
        fingerprints_sha256: cert.fingerprints_sha256.clone(),
        public_only: true,
        hooks: plan.hooks,
    })
}

pub fn execute_plan<F>(plan: &TrustCaPlan, mut executor: F) -> Result<TrustCaReport>
where
    F: FnMut(&TrustCaHook) -> Result<()>,
{
    let mut executed = Vec::new();
    for hook in &plan.hooks {
        executor(hook)?;
        executed.push(hook.clone());
    }
    Ok(TrustCaReport {
        action: plan.action,
        platform: plan.platform,
        ca_pem_path: plan.ca_pem_path.clone(),
        fingerprint_sha256: plan.fingerprint_sha256.clone(),
        public_only: true,
        executed_hooks: executed,
    })
}

pub fn install_with<F>(
    ca_path: &Path,
    platform: TrustPlatform,
    executor: F,
) -> Result<TrustCaReport>
where
    F: FnMut(&TrustCaHook) -> Result<()>,
{
    let cert = load_public_root_ca(ca_path)?;
    let plan = plan_trust_ca(TrustCaAction::Install, platform, ca_path, &cert)?;
    execute_plan(&plan, executor)
}

pub fn uninstall_with<F>(
    ca_path: &Path,
    platform: TrustPlatform,
    executor: F,
) -> Result<TrustCaReport>
where
    F: FnMut(&TrustCaHook) -> Result<()>,
{
    let cert = load_public_root_ca(ca_path)?;
    let plan = plan_trust_ca(TrustCaAction::Uninstall, platform, ca_path, &cert)?;
    execute_plan(&plan, executor)
}

pub fn status_with<F>(
    ca_path: &Path,
    platform: TrustPlatform,
    mut executor: F,
) -> Result<TrustCaStatus>
where
    F: FnMut(&TrustCaHook) -> Result<()>,
{
    let status = status(ca_path, platform)?;
    for hook in &status.hooks {
        executor(hook)?;
    }
    Ok(status)
}

fn run_system_hook(hook: &TrustCaHook) -> Result<()> {
    let status = std::process::Command::new(&hook.program)
        .args(&hook.args)
        .status()?;
    ensure!(
        status.success(),
        "trust store hook failed: {}",
        hook.program
    );
    Ok(())
}

/// Install the public rootCA.pem using the current platform's trust hooks.
pub fn install(ca_path: &Path, platform: TrustPlatform) -> Result<TrustCaReport> {
    install_with(ca_path, platform, run_system_hook)
}

/// Uninstall the public rootCA.pem using the current platform's trust hooks.
pub fn uninstall(ca_path: &Path, platform: TrustPlatform) -> Result<TrustCaReport> {
    uninstall_with(ca_path, platform, run_system_hook)
}
