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

pub(super) fn select_operator(manifest: &Value, id: &str) -> Result<Selection> {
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
    Ok(s)
}

impl Installer {
    /// Invoke only on a caller-selected trusted catalog and explicit operator request.
    /// Informational requests must pass offline=true. Use a dedicated private cache.
    pub fn operator_command(&self, manifest: &Value, id: &str, offline: bool) -> Result<PathBuf> {
        let s = select_operator(manifest, id)?;
        let suffix = std::env::consts::EXE_SUFFIX;
        let receipt = self.acquire_inner(&s, true, offline, Acquisition::Operator)?;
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
        native_client(&command, &s.host)?;
        #[cfg(unix)]
        prepare_command(&command)?;
        Ok(command)
    }
}

fn native_client(command: &Path, host: &Host) -> Result<()> {
    let mut header = [0u8; 64];
    File::open(command)?.read_exact(&mut header)?;
    match (host.platform.as_str(), &header[..4]) {
        ("linux", b"\x7fELF") if header[4] == 2 && matches!(&header[16..18], [2 | 3, 0]) => {
            verify_architecture(command, host)
        }
        ("win32", [b'M', b'Z', _, _]) => verify_architecture(command, host),
        ("darwin", [0xcf, 0xfa, 0xed, 0xfe]) => {
            let word = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());
            let cpu = word(4);
            let commands = word(16);
            let bytes = word(20);
            if !matches!(
                (host.arch.as_str(), cpu),
                ("x64", 0x01000007) | ("arm64", 0x0100000c)
            ) || word(12) != 2
                || commands == 0
                || commands > bytes / 8
                || 32 + u64::from(bytes) > command.metadata()?.len()
            {
                return Err(invalid("invalid macOS client image"));
            }
            Ok(())
        }
        _ => Err(invalid("unsupported native client format")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn macos_clients_require_exact_thin_executable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("client");
        for (arch, cpu) in [("arm64", 0x0100000cu32), ("x64", 0x01000007u32)] {
            let host = Host {
                platform: "darwin".into(),
                arch: arch.into(),
            };
            let mut image = [0u8; 64];
            for (at, word) in [(0, 0xfeedfacf), (4, cpu), (12, 2), (16, 1), (20, 32)] {
                image[at..at + 4].copy_from_slice(&word.to_le_bytes());
            }
            fs::write(&path, image).unwrap();
            native_client(&path, &host).unwrap();
            for (at, word) in [
                (0, 0xcafebabeu32),
                (4, cpu ^ 11),
                (12, 6),
                (16, 0),
                (16, 5),
                (20, 33),
            ] {
                let mut bad = image;
                bad[at..at + 4].copy_from_slice(&word.to_le_bytes());
                fs::write(&path, bad).unwrap();
                assert!(native_client(&path, &host).is_err());
            }
            fs::write(&path, &image[..28]).unwrap();
            assert!(native_client(&path, &host).is_err());
        }
    }
}
