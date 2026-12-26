//! Operator releases are executable authority. A mutable receipt alone cannot
//! authenticate a locally replaced executable, even if its inventory agrees.
use super::*;

pub(super) fn verify_archive(active: &Path, receipt: &Receipt) -> Result<()> {
    let file = active.join("source.archive");
    let meta = file.symlink_metadata()?;
    if !meta.is_file()
        || meta.file_type().is_symlink()
        || meta.len() != receipt.size
        || meta.len() > MAX_DOWNLOAD
    {
        return Err(invalid("invalid client archive"));
    }
    let mut bytes = Vec::new();
    File::open(file)?
        .take(receipt.size + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 != receipt.size || digest(&bytes) != receipt.sha256 {
        return Err(invalid("client archive digest changed"));
    }
    let staging = tempfile::tempdir_in(active)?;
    extract(&bytes, &receipt.selection.archive_type, staging.path())?;
    if inventory(staging.path())? != receipt.files {
        return Err(invalid("client payload differs from pinned archive"));
    }
    staging.close()?;
    Ok(())
}

impl Installer {
    /// Invoke only on a caller-selected trusted catalog and explicit operator request.
    /// Informational requests must pass offline=true. Use a dedicated private cache.
    pub fn operator_command(&self, manifest: &Value, id: &str, offline: bool) -> Result<PathBuf> {
        let (repo, command) = match id {
            "@cli" => ("service-lasso/service-lasso-cli", "service-lassoctl"),
            "@tui" => ("service-lasso/service-lasso-tui", "service-lasso-tui"),
            _ => return Err(invalid("unknown client")),
        };
        let s = resolve(manifest, &Host::current())?;
        let suffix = std::env::consts::EXE_SUFFIX;
        let name = format!("{command}{suffix}");
        if manifest["role"] != "provider"
            || manifest.get("enabled").is_some_and(|e| e != true)
            || manifest["artifact"]["source"].get("channel").is_some()
            || s.service_id != id
            || s.repo != repo
            || s.sha256.is_none()
            || s.version != s.tag
            || matches!(s.tag.to_ascii_lowercase().as_str(), "latest" | "stable")
            || !s.args.is_empty()
            || safe_path(&s.command)? != Path::new(&name)
            || s.asset_url.as_deref()
                != Some(&format!(
                    "https://github.com/{repo}/releases/download/{}/{}",
                    s.tag, s.asset_name
                ))
        {
            return Err(invalid("invalid client release binding"));
        }
        let receipt = self.acquire_inner(&s, true, offline, true)?;
        let command = if id == "@tui" {
            let companion = format!("service-lasso-tui-rs{suffix}");
            if receipt.files.contains_key(&companion) {
                receipt.root.join(companion)
            } else if s.version == "2026.12.25-378f5e4" {
                return Err(invalid("missing Rust terminal client"));
            } else {
                receipt.command
            }
        } else {
            receipt.command
        };
        let mut magic = [0u8; 4];
        File::open(&command)?.read_exact(&mut magic)?;
        if !matches!(
            (s.host.platform.as_str(), magic),
            ("linux", [127, 69, 76, 70]) | ("win32", [77, 90, _, _])
        ) {
            return Err(invalid("unsupported native client format"));
        }
        verify_architecture(&command, &s.host)?;
        #[cfg(unix)]
        prepare_command(&command)?;
        Ok(command)
    }
}
