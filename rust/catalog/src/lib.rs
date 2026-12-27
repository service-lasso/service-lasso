//! Native, explicit catalog acquisition. SPEC-2202 R2.
//! Browsing never contacts the network. Only an explicitly approved Selection
//! may be installed, into a caller-selected private cache (never a service root).
#[cfg(test)]
mod cold;
mod operator;
pub mod packages;
mod qualification;
pub mod registration;
mod transport;
mod update;
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};
pub use transport::{FetchFailure, FetchFailureKind};
pub use update::Candidate;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const MAX_DOWNLOAD: u64 = 512 * 1024 * 1024;
const MAX_EXPANDED: u64 = 2 * 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 16384;
fn invalid(s: &str) -> Box<dyn std::error::Error + Send + Sync> {
    s.to_owned().into()
}
fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| invalid(&format!("missing {key}")))
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn hash_file(path: &Path) -> Result<String> {
    let mut f = File::open(path)?;
    let mut hash = Sha256::new();
    let mut b = [0; 65536];
    loop {
        let n = f.read(&mut b)?;
        if n == 0 {
            break;
        }
        hash.update(&b[..n]);
    }
    Ok(format!("{:x}", hash.finalize()))
}
fn pin(s: &str) -> Result<String> {
    if s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid("invalid sha256 pin"));
    }
    Ok(s.to_ascii_lowercase())
}
fn safe_path(s: &str) -> Result<PathBuf> {
    let s = s.replace('\\', "/");
    let s = s.strip_prefix("./").unwrap_or(&s).trim_end_matches('/');
    if s.is_empty() || s.starts_with('/') || s.len() > 1024 {
        return Err(invalid("unsafe archive path"));
    }
    for c in s.split('/') {
        let stem = c.split('.').next().unwrap_or("").to_ascii_uppercase();
        if c.is_empty()
            || c == "."
            || c == ".."
            || c.ends_with([' ', '.'])
            || c.chars().any(|x| x.is_control() || ":<>\"|?*".contains(x))
            || matches!(
                stem.as_str(),
                "CON"
                    | "CONIN$"
                    | "CONOUT$"
                    | "COM¹"
                    | "COM²"
                    | "COM³"
                    | "LPT¹"
                    | "LPT²"
                    | "LPT³"
                    | "PRN"
                    | "AUX"
                    | "NUL"
                    | "COM1"
                    | "COM2"
                    | "COM3"
                    | "COM4"
                    | "COM5"
                    | "COM6"
                    | "COM7"
                    | "COM8"
                    | "COM9"
                    | "LPT1"
                    | "LPT2"
                    | "LPT3"
                    | "LPT4"
                    | "LPT5"
                    | "LPT6"
                    | "LPT7"
                    | "LPT8"
                    | "LPT9"
            )
        {
            return Err(invalid("unsafe portable path"));
        }
    }
    Ok(PathBuf::from(s))
}
fn real_dir(path: &Path) -> Result<()> {
    let m = fs::symlink_metadata(path)?;
    if !m.is_dir() || m.file_type().is_symlink() {
        return Err(invalid("cache path must be a real directory"));
    }
    Ok(())
}
fn checked_directories(path: &Path) -> Result<()> {
    let full = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    for p in full.ancestors() {
        match fs::symlink_metadata(p) {
            Ok(m) if !m.is_dir() || m.file_type().is_symlink() => {
                return Err(invalid("redirected cache ancestor"));
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Host {
    pub platform: String,
    pub arch: String,
}
impl Host {
    pub fn current() -> Self {
        Self {
            platform: match std::env::consts::OS {
                "windows" => "win32",
                "macos" => "darwin",
                s => s,
            }
            .into(),
            arch: match std::env::consts::ARCH {
                "x86_64" => "x64",
                "aarch64" => "arm64",
                s => s,
            }
            .into(),
        }
    }
}
#[derive(Debug, Clone)]
pub struct Catalog {
    pub entries: Vec<Value>,
}
impl Catalog {
    pub fn load(root: &Path) -> Result<Self> {
        let mut paths = fs::read_dir(root)?.collect::<std::io::Result<Vec<_>>>()?;
        paths.sort_by_key(|p| p.file_name());
        let mut entries = Vec::new();
        for p in paths {
            if p.file_type()?.is_dir() {
                let m = p.path().join("service.json");
                if m.is_file() {
                    entries.push(serde_json::from_slice(&fs::read(m)?)?);
                }
            }
        }
        Ok(Self { entries })
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Selection {
    pub service_id: String,
    pub version: String,
    pub host: Host,
    pub platform_key: String,
    pub repo: String,
    pub tag: String,
    pub asset_name: String,
    pub archive_type: String,
    pub asset_url: Option<String>,
    pub sha256: Option<String>,
    pub checksum_asset: Option<String>,
    pub command: String,
    pub args: Vec<String>,
}
/// Exact process architecture, legacy OS, then default: reference artifact-platform.ts.
/// Callers must separately approve the returned selection before acquisition.
pub fn resolve(manifest: &Value, host: &Host) -> Result<Selection> {
    let a = &manifest["artifact"];
    if text(a, "kind")? != "archive" || text(&a["source"], "type")? != "github-release" {
        return Err(invalid("unsupported artifact source"));
    }
    let platforms = a["platforms"]
        .as_object()
        .ok_or_else(|| invalid("missing platforms"))?;
    let keys = [
        format!("{}-{}", host.platform, host.arch),
        host.platform.clone(),
        "default".into(),
    ];
    let (key, d) = keys
        .iter()
        .find_map(|k| platforms.get(k).map(|d| (k, d)))
        .ok_or_else(|| invalid("artifact_platform_unsupported"))?;
    let repo = text(&a["source"], "repo")?;
    if repo.split('/').count() != 2
        || repo.split('/').any(|c| {
            c.is_empty()
                || !c
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        })
    {
        return Err(invalid("invalid repository"));
    }
    let tag = text(&a["source"], "tag")?;
    if matches!(tag, "latest" | "stable") {
        return Err(invalid("release must be pinned"));
    }
    let name = text(d, "assetName")?;
    if safe_path(name)?.components().count() != 1 {
        return Err(invalid("unsafe asset name"));
    }
    let archive = text(d, "archiveType")?;
    if !matches!(archive, "zip" | "tar.gz" | "tgz") {
        return Err(invalid("unsupported archive"));
    }
    if d["checksum"].is_object() && d["checksum"]["algorithm"].as_str() != Some("sha256") {
        return Err(invalid("unsupported checksum algorithm"));
    }
    if a["source"]["api_base_url"]
        .as_str()
        .is_some_and(|v| v != "https://api.github.com")
    {
        return Err(invalid("unsupported release API authority"));
    }
    let command = text(d, "command")?;
    safe_path(command)?;
    let explicit = d["sha256"].as_str().map(pin).transpose()?;
    let checksum = d["checksum"]["value"].as_str().map(pin).transpose()?;
    if explicit.is_some() && checksum.is_some() && explicit != checksum {
        return Err(invalid("conflicting manifest pins"));
    }
    let args = d
        .get("args")
        .map(|a| {
            a.as_array()
                .ok_or_else(|| invalid("invalid args"))?
                .iter()
                .map(|v| {
                    v.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| invalid("invalid argument"))
                })
                .collect::<Result<Vec<_>>>()
        })
        .transpose()?
        .unwrap_or_default();
    Ok(Selection {
        service_id: text(manifest, "id")?.into(),
        version: text(manifest, "version")?.into(),
        host: host.clone(),
        platform_key: key.clone(),
        repo: repo.into(),
        tag: tag.into(),
        asset_name: name.into(),
        archive_type: archive.into(),
        asset_url: d["assetUrl"].as_str().map(str::to_owned),
        sha256: explicit.or(checksum),
        checksum_asset: d["checksum"]["assetName"].as_str().map(str::to_owned),
        command: command.into(),
        args,
    })
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Receipt {
    pub selection: Selection,
    pub sha256: String,
    pub size: u64,
    pub root: PathBuf,
    pub command: PathBuf,
    pub args: Vec<String>,
    pub reused: bool,
    pub files: BTreeMap<String, String>,
}
pub struct Installer {
    #[cfg(test)]
    responses: Option<cold::Responses>,
    root: PathBuf,
    transport: transport::Transport,
}
enum Acquisition<'a> {
    Standard,
    Operator,
    Qualification(&'a str),
}
impl Installer {
    pub fn new(root: &Path) -> Result<Self> {
        checked_directories(root)?;
        fs::create_dir_all(root)?;
        real_dir(root)?;
        let root = fs::canonicalize(root)?;
        let transport = transport::Transport::new()?;
        Ok(Self {
            root,
            transport,
            #[cfg(test)]
            responses: None,
        })
    }
    /// Verify an existing immutable receipt without creating locks, preparing a
    /// command, cleaning staging directories or contacting any transport.
    pub fn verify_cached(root: &Path, selection: &Selection) -> Result<Receipt> {
        checked_directories(root)?;
        real_dir(root)?;
        if selection.host != Host::current() {
            return Err(invalid("artifact host differs"));
        }
        let id = digest(&serde_json::to_vec(selection)?);
        inspect_receipt(&fs::canonicalize(root)?.join(id), selection, false)
    }
    fn get(&self, url: &str, max: u64) -> Result<Vec<u8>> {
        #[cfg(test)]
        if let Some(local) = &self.responses {
            return local.get(url, max);
        }
        self.transport.get(url, max).map_err(|e| Box::new(e) as _)
    }
    /// `approved` is an explicit policy decision, never inferred from browsing.
    pub fn acquire(&self, s: &Selection, approved: bool, offline: bool) -> Result<Receipt> {
        self.acquire_inner(s, approved, offline, Acquisition::Standard)
    }
    fn acquire_inner(
        &self,
        s: &Selection,
        approved: bool,
        offline: bool,
        mode: Acquisition<'_>,
    ) -> Result<Receipt> {
        if !approved {
            return Err(invalid("artifact not approved"));
        }
        if s.host != Host::current() {
            return Err(invalid("artifact host differs from current process"));
        }
        safe_path(&s.command)?;
        if s.repo.split('/').count() != 2
            || s.tag.is_empty()
            || !matches!(s.archive_type.as_str(), "zip" | "tar.gz" | "tgz")
        {
            return Err(invalid("invalid acquisition selection"));
        }
        if let Some(p) = &s.sha256 {
            pin(p)?;
        }
        let id = digest(&serde_json::to_vec(s)?);
        let active = self.root.join(&id);
        let lock_path = self.root.join(format!("{id}.lock"));
        if lock_path
            .symlink_metadata()
            .is_ok_and(|m| !m.is_file() || m.file_type().is_symlink())
        {
            return Err(invalid("unsafe cache lock"));
        }
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(lock_path)?;
        lock.try_lock_exclusive()?;
        let old = self.root.join(format!("{id}.corrupt"));
        // Recover a process death between the two renames before any network I/O.
        if old.exists() && !active.exists() {
            real_dir(&old)?;
            fs::rename(&old, &active)?;
            sync_directory(&self.root)?;
        }
        let prefix = format!(".catalog-staging-{id}-");
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            if entry.file_name().to_string_lossy().starts_with(&prefix) {
                real_dir(&entry.path())?;
                fs::remove_dir_all(entry.path())?;
            }
        }
        if active.exists() {
            match read_receipt(&active, s).and_then(|r| {
                if matches!(mode, Acquisition::Operator) {
                    operator::verify_archive(&active, &r)?;
                }
                Ok(r)
            }) {
                Ok(mut r) => {
                    r.reused = true;
                    if old.exists() {
                        real_dir(&old)?;
                        fs::remove_dir_all(&old)?;
                        sync_directory(&self.root)?;
                    }
                    return Ok(r);
                }
                Err(e) if offline => return Err(e),
                Err(_) => {}
            }
        }
        if offline {
            return Err(invalid("verified artifact unavailable offline"));
        }
        let mut api = reqwest::Url::parse("https://api.github.com/repos/")?;
        {
            let mut p = api
                .path_segments_mut()
                .map_err(|_| invalid("invalid API URL"))?;
            p.pop_if_empty();
            for c in s.repo.split('/') {
                p.push(c);
            }
            p.extend(["releases", "tags", &s.tag]);
        }
        let metadata = match mode {
            Acquisition::Qualification(token) => qualification::metadata(s, api.as_str(), token)?,
            Acquisition::Standard | Acquisition::Operator => {
                self.get(api.as_str(), 4 * 1024 * 1024)?
            }
        };
        let release: Value = serde_json::from_slice(&metadata)?;
        if release["tag_name"].as_str() != Some(s.tag.as_str()) || release["draft"] == true {
            return Err(invalid("release identity mismatch"));
        }
        let assets = release["assets"]
            .as_array()
            .ok_or_else(|| invalid("missing release assets"))?;
        let matching: Vec<_> = assets
            .iter()
            .filter(|a| a["name"] == s.asset_name)
            .collect();
        if matching.len() != 1 {
            return Err(invalid("asset unavailable or ambiguous"));
        }
        let asset = matching[0];
        let size = asset["size"]
            .as_u64()
            .filter(|n| *n > 0 && *n <= MAX_DOWNLOAD)
            .ok_or_else(|| invalid("invalid asset size"))?;
        let url = text(asset, "browser_download_url")?;
        if s.asset_url.as_deref().is_some_and(|u| u != url) {
            return Err(invalid("asset URL pin mismatch"));
        }
        let api_pin = asset["digest"]
            .as_str()
            .map(|s| {
                s.strip_prefix("sha256:")
                    .ok_or_else(|| invalid("unsupported asset digest"))
                    .and_then(pin)
            })
            .transpose()?;
        let mut expected = s.sha256.clone().or(api_pin.clone());
        if s.sha256.is_some() && api_pin.is_some() && s.sha256 != api_pin {
            return Err(invalid("release digest conflicts with manifest pin"));
        }
        if let Some(name) = &s.checksum_asset {
            let checksum = assets
                .iter()
                .find(|a| a["name"] == *name)
                .ok_or_else(|| invalid("checksum asset missing"))?;
            let bytes = self.get(text(checksum, "browser_download_url")?, 1024 * 1024)?;
            let content = std::str::from_utf8(&bytes)?;
            let matches: Vec<_> = content
                .lines()
                .filter_map(|line| {
                    let mut fields = line.split_whitespace();
                    let hash = fields.next()?;
                    let file = fields.next()?.trim_start_matches('*');
                    (file == s.asset_name).then_some(hash)
                })
                .collect();
            if matches.len() != 1 {
                return Err(invalid("missing or ambiguous checksum"));
            }
            let p = pin(matches[0])?;
            if expected.as_ref().is_some_and(|v| *v != p) {
                return Err(invalid("checksum pin mismatch"));
            }
            expected = Some(p);
        }
        let expected = expected.ok_or_else(|| invalid("no trusted checksum available"))?;
        let bytes = self.get(url, size)?;
        if bytes.len() as u64 != size || digest(&bytes) != expected {
            return Err(invalid("archive size or checksum mismatch"));
        }
        let staging = tempfile::Builder::new()
            .prefix(&prefix)
            .tempdir_in(&self.root)?;
        let payload = staging.path().join("payload");
        fs::create_dir(&payload)?;
        extract(&bytes, &s.archive_type, &payload)?;
        let command = payload.join(safe_path(&s.command)?);
        if !command.is_file() {
            return Err(invalid("artifact command missing"));
        }
        verify_architecture(&command, &s.host)?;
        #[cfg(unix)]
        prepare_command(&command)?;
        let files = inventory(&payload)?;
        let receipt = Receipt {
            selection: s.clone(),
            sha256: expected,
            size,
            root: active.join("payload"),
            command: active.join("payload").join(safe_path(&s.command)?),
            args: s.args.clone(),
            reused: false,
            files,
        };
        if matches!(mode, Acquisition::Operator) {
            let mut archive = File::create_new(staging.path().join("source.archive"))?;
            archive.write_all(&bytes)?;
            archive.sync_all()?;
        }
        let mut f = File::create(staging.path().join("receipt.json"))?;
        f.write_all(&serde_json::to_vec_pretty(&receipt)?)?;
        f.sync_all()?;
        drop(f);
        sync_tree(staging.path())?;
        // Content-addressed publication preserves all other accepted versions. A corrupt
        // identity is quarantined only after its replacement has fully validated.
        if old.exists() {
            return Err(invalid("prior quarantine requires operator inspection"));
        }
        if active.exists() {
            fs::rename(&active, &old)?;
            sync_directory(&self.root)?;
        }
        if let Err(e) = fs::rename(staging.path(), &active) {
            if old.exists() {
                fs::rename(&old, &active)?;
            }
            return Err(e.into());
        }
        sync_directory(&self.root)?;
        if old.exists() {
            fs::remove_dir_all(old)?;
            sync_directory(&self.root)?;
        }
        read_receipt(&active, s)
    }
}
fn sync_directory(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        File::open(path)?.sync_all()?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}
fn sync_tree(root: &Path) -> Result<()> {
    for e in fs::read_dir(root)? {
        let e = e?;
        if e.file_type()?.is_dir() {
            sync_tree(&e.path())?;
        }
    }
    sync_directory(root)
}
fn inventory(root: &Path) -> Result<BTreeMap<String, String>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, String>) -> Result<()> {
        for entry in fs::read_dir(dir)? {
            let p = entry?.path();
            let m = fs::symlink_metadata(&p)?;
            if m.file_type().is_symlink() {
                return Err(invalid("installed symlink"));
            }
            if m.is_dir() {
                walk(root, &p, out)?
            } else if m.is_file() {
                let name = p
                    .strip_prefix(root)?
                    .to_str()
                    .ok_or_else(|| invalid("invalid filename"))?
                    .replace('\\', "/");
                if out.len() >= MAX_ENTRIES || m.len() > MAX_EXPANDED {
                    return Err(invalid("installed inventory exceeds limits"));
                }
                out.insert(name, hash_file(&p)?);
            } else {
                return Err(invalid("unsupported installed file"));
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out)?;
    Ok(out)
}
fn read_receipt(active: &Path, s: &Selection) -> Result<Receipt> {
    inspect_receipt(active, s, true)
}
fn inspect_receipt(active: &Path, s: &Selection, prepare: bool) -> Result<Receipt> {
    real_dir(active)?;
    let receipt_path = active.join("receipt.json");
    let m = fs::symlink_metadata(&receipt_path)?;
    if !m.is_file() || m.file_type().is_symlink() || m.len() > 4 * 1024 * 1024 {
        return Err(invalid("invalid receipt file"));
    }
    let r: Receipt = serde_json::from_slice(&fs::read(receipt_path)?)?;
    let root = active.join("payload");
    real_dir(&root)?;
    if r.size == 0
        || r.size > MAX_DOWNLOAD
        || r.files.len() > MAX_ENTRIES
        || &r.selection != s
        || r.root != root
        || r.command != root.join(safe_path(&s.command)?)
        || r.args != s.args
        || s.sha256.as_ref().is_some_and(|p| *p != r.sha256)
        || inventory(&root)? != r.files
    {
        return Err(invalid("installed artifact or receipt changed"));
    }
    pin(&r.sha256)?;
    verify_architecture(&r.command, &s.host)?;
    #[cfg(unix)]
    if prepare {
        prepare_command(&r.command)?;
    }
    #[cfg(not(unix))]
    let _ = prepare;
    Ok(r)
}
// Some release archives encode the declared command as a data file (#1363).
// Only change the verified command, never the rest of the payload.
#[cfg(unix)]
fn prepare_command(path: &Path) -> Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let before = fs::symlink_metadata(path)?;
    if !before.is_file() || before.nlink() != 1 || before.mode() & 0o7022 != 0 {
        return Err(invalid("unsafe catalog command"));
    }
    if before.mode() & 0o100 == 0 {
        let file = File::open(path)?;
        let opened = file.metadata()?;
        if (before.dev(), before.ino(), before.mode(), before.nlink())
            != (opened.dev(), opened.ino(), opened.mode(), opened.nlink())
        {
            return Err(invalid("catalog command changed"));
        }
        file.set_permissions(fs::Permissions::from_mode((opened.mode() & 0o777) | 0o100))?;
        file.sync_all()?;
    }
    Ok(())
}
fn verify_architecture(command: &Path, host: &Host) -> Result<()> {
    let mut file = File::open(command)?;
    let mut b = [0; 4096];
    let n = file.read(&mut b)?;
    let machine = if n >= 20 && &b[..4] == b"\x7fELF" {
        if host.platform != "linux" {
            return Err(invalid("ELF artifact on non-Linux host"));
        }
        if b[5] != 1 {
            return Err(invalid("unsupported executable byte order"));
        }
        Some(u16::from_le_bytes([b[18], b[19]]))
    } else if n >= 64 && &b[..2] == b"MZ" {
        if host.platform != "win32" {
            return Err(invalid("PE artifact on non-Windows host"));
        }
        let offset = u32::from_le_bytes(b[60..64].try_into()?) as usize;
        if offset + 6 > n || &b[offset..offset + 4] != b"PE\0\0" {
            return Err(invalid("invalid PE header"));
        }
        Some(match u16::from_le_bytes([b[offset + 4], b[offset + 5]]) {
            0x8664 => 62,
            0xaa64 => 183,
            _ => 0,
        })
    } else {
        None
    };
    if let Some(m) = machine
        && !matches!(
            (host.arch.as_str(), m),
            ("x64", 62) | ("arm64", 183) | ("ia32", 3)
        )
    {
        return Err(invalid("artifact executable architecture mismatch"));
    }
    Ok(())
}
fn extract(bytes: &[u8], kind: &str, root: &Path) -> Result<()> {
    let mut names = std::collections::HashSet::new();
    let mut total = 0u64;
    let mut count = 0usize;
    let mut member =
        |name: &str, size: u64, directory: bool, reader: &mut dyn Read, mode: u32| -> Result<()> {
            count += 1;
            if count > MAX_ENTRIES {
                return Err(invalid("too many archive entries"));
            }
            if directory && size != 0 {
                return Err(invalid("directory with payload"));
            }
            if directory && matches!(name, "." | "./") {
                return Ok(());
            }
            let relative = safe_path(name)?;
            let key = relative.to_string_lossy().to_ascii_lowercase();
            if !names.insert(key) {
                return Err(invalid("duplicate archive member"));
            }
            total = total
                .checked_add(size)
                .ok_or_else(|| invalid("archive size overflow"))?;
            if total > MAX_EXPANDED {
                return Err(invalid("expanded archive too large"));
            }
            let p = root.join(relative);
            if directory {
                fs::create_dir_all(&p)?;
            } else {
                fs::create_dir_all(p.parent().ok_or_else(|| invalid("invalid member parent"))?)?;
                let mut f = OpenOptions::new().write(true).create_new(true).open(&p)?;
                let copied = std::io::copy(&mut reader.take(size + 1), &mut f)?;
                if copied != size {
                    return Err(invalid("archive entry size mismatch"));
                }
                f.sync_all()?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(
                        &p,
                        fs::Permissions::from_mode(if mode & 0o111 != 0 { 0o755 } else { 0o644 }),
                    )?;
                }
                #[cfg(not(unix))]
                let _ = mode;
            }
            Ok(())
        };
    if kind == "zip" {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))?;
        if archive.len() > MAX_ENTRIES {
            return Err(invalid("too many entries"));
        }
        for i in 0..archive.len() {
            let mut entry = archive.by_index_with_options(
                i,
                zip::read::ZipReadOptions::new().enforce_header_consistency(true),
            )?;
            let mode = entry.unix_mode().unwrap_or(0o100644);
            let ty = mode & 0o170000;
            if ty != 0 && ty != 0o100000 && ty != 0o040000 {
                return Err(invalid("unsupported zip member type"));
            }
            let name = entry.name()?.into_owned();
            let size = entry.size();
            let dir = entry.is_dir();
            member(&name, size, dir, &mut entry, mode)?;
        }
    } else {
        let decoder = flate2::read::GzDecoder::new(bytes);
        let mut archive = tar::Archive::new(decoder);
        for entry in archive.entries()?.raw(true) {
            let mut entry = entry?;
            let ty = entry.header().entry_type();
            if !ty.is_file() && !ty.is_dir() {
                return Err(invalid("unsupported tar member type"));
            }
            let name = entry
                .path()?
                .to_str()
                .ok_or_else(|| invalid("invalid member name"))?
                .to_owned();
            let size = entry.size();
            let mode = entry.header().mode()?;
            member(&name, size, ty.is_dir(), &mut entry, mode)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Value {
        serde_json::json!({"id":"test","version":"1","artifact":{"kind":"archive","source":{"type":"github-release","repo":"owner/repo","tag":"v1"},"platforms":{"default":{"assetName":"test.zip","archiveType":"zip","command":"bin/tool"},"linux-x64":{"assetName":"linux.zip","archiveType":"zip","command":"bin/tool"}}}})
    }
    #[test]
    fn exact_host_and_no_other_architecture_guessing() {
        let mut m = fixture();
        let h = Host {
            platform: "linux".into(),
            arch: "x64".into(),
        };
        assert_eq!(resolve(&m, &h).unwrap().asset_name, "linux.zip");
        m["artifact"]["platforms"]
            .as_object_mut()
            .unwrap()
            .remove("default");
        assert!(
            resolve(
                &m,
                &Host {
                    platform: "linux".into(),
                    arch: "arm64".into()
                }
            )
            .is_err()
        );
    }
    #[test]
    fn conflicting_pins_and_unpinned_tags_fail() {
        let mut m = fixture();
        let d = &mut m["artifact"]["platforms"]["linux-x64"];
        d["sha256"] = Value::String("a".repeat(64));
        d["checksum"] = serde_json::json!({"value":"b".repeat(64)});
        assert!(
            resolve(
                &m,
                &Host {
                    platform: "linux".into(),
                    arch: "x64".into()
                }
            )
            .is_err()
        );
        m["artifact"]["source"]["tag"] = Value::String("latest".into());
        assert!(
            resolve(
                &m,
                &Host {
                    platform: "linux".into(),
                    arch: "x64".into()
                }
            )
            .is_err()
        );
    }
    #[test]
    fn portable_paths_reject_escape_and_windows_aliases() {
        for p in [
            "../escape",
            "/tmp/escape",
            "C:\\escape",
            "x/../escape",
            "x\\..\\escape",
            "x:stream",
            "CON.txt",
            "x/COM1",
            "trailing.",
            "x//y",
        ] {
            assert!(safe_path(p).is_err(), "{p}");
        }
    }
    fn zip_bytes(name: &str, bytes: &[u8]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        w.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        w.write_all(bytes).unwrap();
        w.finish().unwrap().into_inner()
    }
    #[test]
    fn zip_traversal_invalid_archive_and_cleanup() {
        let root = tempfile::tempdir().unwrap();
        assert!(extract(&zip_bytes("../escape", b"bad"), "zip", root.path()).is_err());
        assert!(!root.path().parent().unwrap().join("escape").exists());
        assert!(extract(b"invalid", "zip", root.path()).is_err());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
    }
    #[test]
    fn zip_duplicate_casefold_and_symlinks_rejected() {
        let root = tempfile::tempdir().unwrap();
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for name in ["Tool", "tool"] {
            w.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(b"x").unwrap();
        }
        let bytes = w.finish().unwrap().into_inner();
        assert!(extract(&bytes, "zip", root.path()).is_err());
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        w.add_symlink("link", "target", zip::write::SimpleFileOptions::default())
            .unwrap();
        let bytes = w.finish().unwrap().into_inner();
        assert!(extract(&bytes, "zip", root.path()).is_err());
    }
    #[test]
    fn tar_links_rejected() {
        let root = tempfile::tempdir().unwrap();
        let gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        let mut builder = tar::Builder::new(gzip);
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(tar::EntryType::Symlink);
        header.set_size(0);
        header.set_mode(0o777);
        header.set_cksum();
        builder
            .append_link(&mut header, "link", "../../outside")
            .unwrap();
        let bytes = builder.into_inner().unwrap().finish().unwrap();
        assert!(extract(&bytes, "tar.gz", root.path()).is_err());
    }
    #[test]
    fn approval_and_offline_do_not_download() {
        let root = tempfile::tempdir().unwrap();
        let i = Installer::new(root.path()).unwrap();
        let s = resolve(&fixture(), &Host::current()).unwrap();
        assert!(
            i.acquire(&s, false, false)
                .unwrap_err()
                .to_string()
                .contains("not approved")
        );
        assert!(
            i.acquire(&s, true, true)
                .unwrap_err()
                .to_string()
                .contains("offline")
        );
        assert!(!fs::read_dir(root.path()).unwrap().any(|p| {
            p.unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".catalog-staging")
        }));
    }
    #[cfg(unix)]
    #[test]
    fn command_mode_is_owner_only_and_refuses_links_or_unsafe_modes() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let d = tempfile::tempdir().unwrap();
        let tool = d.path().join("tool");
        let data = d.path().join("data");
        for path in [&tool, &data] {
            fs::write(path, b"payload").unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
        }
        prepare_command(&tool).unwrap();
        prepare_command(&tool).unwrap();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&tool), 0o700);
        let link = d.path().join("link");
        symlink(&data, &link).unwrap();
        assert!(prepare_command(&link).is_err());
        fs::hard_link(&data, d.path().join("shared")).unwrap();
        assert!(prepare_command(&data).is_err());
        assert_eq!(mode(&data), 0o600);
        for bits in [0o666, 0o4755, 0o2755] {
            fs::set_permissions(&tool, fs::Permissions::from_mode(bits)).unwrap();
            assert!(prepare_command(&tool).is_err());
        }
    }
    #[test]
    fn offline_receipt_rechecks_files_and_preserves_failed_replacement() {
        let root = tempfile::tempdir().unwrap();
        let s = resolve(&fixture(), &Host::current()).unwrap();
        let id = digest(&serde_json::to_vec(&s).unwrap());
        // Match production publication paths, including Windows extended-path prefix.
        let active = fs::canonicalize(root.path()).unwrap().join(id);
        fs::create_dir_all(active.join("payload/bin")).unwrap();
        fs::write(active.join("payload/bin/tool"), b"known good").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(
                active.join("payload/bin/tool"),
                fs::Permissions::from_mode(0o644),
            )
            .unwrap();
        }
        let r = Receipt {
            selection: s.clone(),
            sha256: "a".repeat(64),
            size: 42,
            root: active.join("payload"),
            command: active.join("payload/bin/tool"),
            args: vec![],
            reused: false,
            files: inventory(&active.join("payload")).unwrap(),
        };
        fs::write(active.join("receipt.json"), serde_json::to_vec(&r).unwrap()).unwrap();
        let i = Installer::new(root.path()).unwrap();
        let stage = root.path().join(format!(
            ".catalog-staging-{}-interrupted",
            digest(&serde_json::to_vec(&s).unwrap())
        ));
        fs::create_dir(&stage).unwrap();
        fs::write(stage.join("partial"), b"interrupted").unwrap();
        assert!(i.acquire(&s, true, true).unwrap().reused);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = || fs::metadata(&r.command).unwrap().permissions().mode() & 0o100;
            assert_ne!(mode(), 0);
            fs::set_permissions(&r.command, fs::Permissions::from_mode(0o600)).unwrap();
            fs::write(&r.command, b"changed").unwrap();
            assert!(i.acquire(&s, true, true).is_err());
            assert_eq!(mode(), 0);
            fs::write(&r.command, b"known good").unwrap();
            assert!(i.acquire(&s, true, true).unwrap().reused);
            assert_ne!(mode(), 0);
        }
        assert!(!stage.exists());
        let old = active.with_file_name(format!(
            "{}.corrupt",
            active.file_name().unwrap().to_string_lossy()
        ));
        fs::rename(&active, &old).unwrap();
        assert!(i.acquire(&s, true, true).unwrap().reused);
        assert!(active.exists());
        assert!(!old.exists());
        let mut replacement = s.clone();
        replacement.tag = "v2".into();
        assert!(i.acquire(&replacement, true, true).is_err());
        assert_eq!(fs::read(&r.command).unwrap(), b"known good");
        fs::write(&r.command, b"corrupt").unwrap();
        assert!(i.acquire(&s, true, true).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn redirected_cache_and_receipt_rejected() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();
        symlink(dest.path(), root.path().join("link")).unwrap();
        assert!(Installer::new(&root.path().join("link/cache")).is_err());
    }
    #[test]
    fn mismatched_native_machine_fails() {
        let root = tempfile::tempdir().unwrap();
        let p = root.path().join("tool");
        let mut bytes = vec![0u8; 32];
        bytes[..4].copy_from_slice(b"\x7fELF");
        bytes[5] = 1;
        bytes[18..20].copy_from_slice(&183u16.to_le_bytes());
        fs::write(&p, bytes).unwrap();
        assert!(
            verify_architecture(
                &p,
                &Host {
                    platform: "linux".into(),
                    arch: "x64".into()
                }
            )
            .is_err()
        );
    }
    #[test]
    fn simultaneous_writer_fails_before_mutation() {
        let root = tempfile::tempdir().unwrap();
        let s = resolve(&fixture(), &Host::current()).unwrap();
        let id = digest(&serde_json::to_vec(&s).unwrap());
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .read(true)
            .open(root.path().join(format!("{id}.lock")))
            .unwrap();
        lock.try_lock_exclusive().unwrap();
        let i = Installer::new(root.path()).unwrap();
        assert!(i.acquire(&s, true, true).is_err());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }
    #[test]
    fn tar_extension_header_fails_without_consuming_payload() {
        let root = tempfile::tempdir().unwrap();
        let gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        let mut builder = tar::Builder::new(gzip);
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(tar::EntryType::XHeader);
        header.set_path("metadata").unwrap();
        header.set_size(4);
        header.set_mode(0o644);
        header.set_cksum();
        builder.append(&header, &b"junk"[..]).unwrap();
        let bytes = builder.into_inner().unwrap().finish().unwrap();
        assert!(extract(&bytes, "tar.gz", root.path()).is_err());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
    }
    #[test]
    fn repeated_root_entries_obey_raw_count_limit() {
        let root = tempfile::tempdir().unwrap();
        let gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut builder = tar::Builder::new(gzip);
        for _ in 0..=MAX_ENTRIES {
            let mut h = tar::Header::new_gnu();
            h.set_entry_type(tar::EntryType::Directory);
            h.set_size(0);
            h.set_mode(0o755);
            h.set_cksum();
            builder.append_data(&mut h, "./", std::io::empty()).unwrap();
        }
        let bytes = builder.into_inner().unwrap().finish().unwrap();
        assert!(extract(&bytes, "tar.gz", root.path()).is_err());
    }
    #[test]
    fn zip_inconsistent_local_and_central_names_rejected() {
        let root = tempfile::tempdir().unwrap();
        let mut bytes = zip_bytes("safe/file", b"payload");
        assert_eq!(&bytes[30..39], b"safe/file");
        bytes[30..39].copy_from_slice(b"../escape");
        assert!(extract(&bytes, "zip", root.path()).is_err());
        assert!(!root.path().parent().unwrap().join("escape").exists());
    }
}
