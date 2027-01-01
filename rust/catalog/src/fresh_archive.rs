//! Pure archive verification for the opt-in fresh operator cache.
use super::*;
use std::{
    cell::Cell,
    collections::{BTreeMap, HashSet},
};
fn add_expanded(current: u64, size: u64) -> Result<u64> {
    let next = current
        .checked_add(size)
        .ok_or_else(|| invalid("archive size overflow"))?;
    if next > MAX_EXPANDED {
        return Err(invalid("expanded archive too large"));
    }
    Ok(next)
}

fn add_capture(current: u64, size: u64) -> Result<u64> {
    let next = current
        .checked_add(size)
        .ok_or_else(|| invalid("operator executable too large"))?;
    if next > MAX_DOWNLOAD {
        return Err(invalid("operator executable too large"));
    }
    Ok(next)
}

pub struct VerifiedOperatorArchive {
    selection: Selection,
    inventory: BTreeMap<String, String>,
    command_name: String,
    command: Vec<u8>,
}
impl VerifiedOperatorArchive {
    pub fn selection(&self) -> &Selection {
        &self.selection
    }
    pub fn inventory(&self) -> &BTreeMap<String, String> {
        &self.inventory
    }
    pub fn command_name(&self) -> &str {
        &self.command_name
    }
    pub fn command(&self) -> &[u8] {
        &self.command
    }
}
/// Verify against a caller-selected trusted catalog; never publishes or executes.
pub fn verify_fresh_operator_archive(
    manifest: &Value,
    id: &str,
    bytes: &[u8],
) -> Result<VerifiedOperatorArchive> {
    if !cfg!(target_os = "linux") {
        return Err(invalid("fresh operator cache unavailable"));
    }
    let selection = operator::select_operator(manifest, id)?;
    if bytes.is_empty()
        || bytes.len() as u64 > MAX_DOWNLOAD
        || selection.sha256.as_deref() != Some(digest(bytes).as_str())
    {
        return Err(invalid("operator archive digest or size invalid"));
    }
    let main = safe_path(&selection.command)?
        .to_str()
        .ok_or_else(|| invalid("invalid command"))?
        .replace('\\', "/");
    let companion = if id == "@tui" {
        Some(format!(
            "service-lasso-tui-rs{}",
            std::env::consts::EXE_SUFFIX
        ))
    } else {
        None
    };
    let mut names = HashSet::new();
    let mut files = HashSet::new();
    let mut dirs = HashSet::new();
    let mut inventory = BTreeMap::new();
    let mut chosen = BTreeMap::new();
    let mut count = 0usize;
    let total = Cell::new(0u64);
    let mut captured = 0u64;
    let mut member =
        |name: &str, size: u64, directory: bool, reader: &mut dyn Read| -> Result<()> {
            count += 1;
            if count > MAX_ENTRIES || directory && size != 0 {
                return Err(invalid("invalid archive entry"));
            }
            if directory && matches!(name, "." | "./") {
                return Ok(());
            }
            let path = safe_path(name)?;
            let relative = path
                .to_str()
                .ok_or_else(|| invalid("invalid archive path"))?
                .replace('\\', "/");
            let key = relative.to_ascii_lowercase();
            if !names.insert(key.clone()) {
                return Err(invalid("duplicate archive member"));
            }
            let parts: Vec<_> = key.split('/').collect();
            for i in 1..parts.len() {
                let prefix = parts[..i].join("/");
                if files.contains(&prefix) {
                    return Err(invalid("archive path collision"));
                }
                dirs.insert(prefix);
            }
            if directory {
                if files.contains(&key) {
                    return Err(invalid("archive path collision"));
                }
                dirs.insert(key);
                return Ok(());
            }
            if dirs.contains(&key) {
                return Err(invalid("archive path collision"));
            }
            files.insert(key);
            total.set(add_expanded(total.get(), size)?);
            let capture = relative == main || companion.as_deref() == Some(relative.as_str());
            if capture {
                captured = add_capture(captured, size)?;
            }
            let mut body = Vec::new();
            let mut hash = Sha256::new();
            let mut consumed = 0u64;
            let mut chunk = [0u8; 65536];
            loop {
                let n = reader.read(&mut chunk)?;
                if n == 0 {
                    break;
                }
                consumed = consumed
                    .checked_add(n as u64)
                    .ok_or_else(|| invalid("archive size overflow"))?;
                if consumed > size {
                    return Err(invalid("archive entry size mismatch"));
                }
                hash.update(&chunk[..n]);
                if capture {
                    body.extend_from_slice(&chunk[..n]);
                }
            }
            if consumed != size {
                return Err(invalid("archive entry size mismatch"));
            }
            inventory.insert(relative.clone(), format!("{:x}", hash.finalize()));
            if capture {
                chosen.insert(relative, body);
            }
            Ok(())
        };
    if selection.archive_type == "zip" {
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
            let directory = entry.is_dir();
            member(&name, size, directory, &mut entry)?;
        }
    } else {
        let mut decoder = flate2::bufread::GzDecoder::new(std::io::Cursor::new(bytes));
        {
            let mut archive = tar::Archive::new(&mut decoder);
            for entry in archive.entries()?.raw(true) {
                let mut entry = entry?;
                let ty = entry.header().entry_type();
                if !ty.is_file() && !ty.is_dir() {
                    return Err(invalid("unsupported tar member type"));
                }
                let name = entry
                    .path()?
                    .to_str()
                    .ok_or_else(|| invalid("invalid tar path"))?
                    .to_owned();
                let size = entry.size();
                member(&name, size, ty.is_dir(), &mut entry)?;
            }
        }
        // Consume the gzip trailer and reject hidden non-padding tar data,
        // additional gzip members, and unbounded post-archive expansion.
        let mut tail = 0u64;
        let mut buffer = [0u8; 65536];
        loop {
            let n = decoder.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            tail = tail
                .checked_add(n as u64)
                .ok_or_else(|| invalid("archive size overflow"))?;
            add_expanded(total.get(), tail)?;
            if buffer[..n].iter().any(|byte| *byte != 0) {
                return Err(invalid("invalid tar trailing data"));
            }
        }
        if decoder.get_ref().position() != bytes.len() as u64 {
            return Err(invalid("invalid gzip trailing data"));
        }
    }
    drop(member);
    let command_name = if companion
        .as_ref()
        .is_some_and(|name| chosen.contains_key(name))
    {
        companion.unwrap()
    } else if id == "@tui" && selection.version == "2026.12.25-378f5e4" {
        return Err(invalid("missing Rust terminal client"));
    } else {
        main
    };
    let command = chosen
        .remove(&command_name)
        .ok_or_else(|| invalid("operator executable missing"))?;
    if command.len() < 64
        || &command[..4] != b"\x7fELF"
        || command[4] != 2
        || command[5] != 1
        || !matches!(&command[16..18], [2 | 3, 0])
    {
        return Err(invalid("invalid native client"));
    }
    let machine = u16::from_le_bytes([command[18], command[19]]);
    if !matches!(
        (selection.host.arch.as_str(), machine),
        ("x64", 62) | ("arm64", 183)
    ) {
        return Err(invalid("client architecture mismatch"));
    }
    Ok(VerifiedOperatorArchive {
        selection,
        inventory,
        command_name,
        command,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn image() -> Vec<u8> {
        let mut b = vec![0u8; 64];
        b[..4].copy_from_slice(b"\x7fELF");
        b[4] = 2;
        b[5] = 1;
        b[16] = 2;
        let machine = if Host::current().arch == "arm64" {
            183u16
        } else {
            62u16
        };
        b[18..20].copy_from_slice(&machine.to_le_bytes());
        b
    }
    fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, bytes) in entries {
            w.start_file(
                *name,
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            w.write_all(bytes).unwrap();
        }
        w.finish().unwrap().into_inner()
    }
    fn manifest(bytes: &[u8]) -> Value {
        let repo = "service-lasso/service-lasso-cli";
        let tag = "v1";
        let asset = "client.zip";
        serde_json::json!({"id":"@cli","role":"provider","version":tag,"artifact":{"kind":"archive","source":{"type":"github-release","repo":repo,"tag":tag},"platforms":{"default":{"assetName":asset,"assetUrl":format!("https://github.com/{repo}/releases/download/{tag}/{asset}"),"archiveType":"zip","command":"service-lassoctl","sha256":digest(bytes)}}}})
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn validates_catalog_pin_and_complete_inventory() {
        let image = image();
        let bytes = archive(&[
            ("service-lassoctl", &image),
            ("resources/help.txt", b"help"),
        ]);
        let m = manifest(&bytes);
        let value = verify_fresh_operator_archive(&m, "@cli", &bytes).unwrap();
        assert_eq!(value.command(), image);
        assert_eq!(value.command_name(), "service-lassoctl");
        assert_eq!(value.inventory()["resources/help.txt"], digest(b"help"));
        let mut changed = bytes.clone();
        changed[20] ^= 1;
        assert!(verify_fresh_operator_archive(&m, "@cli", &changed).is_err());
        let mut untrusted = m;
        untrusted["artifact"]["source"]["repo"] = Value::String("attacker/repo".into());
        assert!(verify_fresh_operator_archive(&untrusted, "@cli", &bytes).is_err());
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn refuses_ambiguous_paths_and_invalid_executable() {
        let image = image();
        for entries in [
            vec![("service-lassoctl", image.as_slice()), ("../escape", b"x")],
            vec![
                ("service-lassoctl", image.as_slice()),
                ("Service-Lassoctl", image.as_slice()),
            ],
            vec![
                ("service-lassoctl", image.as_slice()),
                ("x", b"x"),
                ("x/y", b"y"),
            ],
            vec![("service-lassoctl", b"not elf".as_slice())],
        ] {
            let bytes = archive(&entries);
            assert!(verify_fresh_operator_archive(&manifest(&bytes), "@cli", &bytes).is_err());
        }
    }
    fn tar_manifest(bytes: &[u8]) -> Value {
        let mut m = manifest(bytes);
        let d = &mut m["artifact"]["platforms"]["default"];
        d["archiveType"] = Value::String("tar.gz".into());
        d["assetName"] = Value::String("client.tar.gz".into());
        d["assetUrl"] = Value::String(
            "https://github.com/service-lasso/service-lasso-cli/releases/download/v1/client.tar.gz"
                .into(),
        );
        m
    }
    fn tar_archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(gzip);
        for (name, bytes) in entries {
            let mut h = tar::Header::new_gnu();
            h.set_size(bytes.len() as u64);
            h.set_mode(0o755);
            h.set_cksum();
            tar.append_data(&mut h, *name, *bytes).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn tar_inventory_and_integrity_controls() {
        let image = image();
        let bytes = tar_archive(&[("service-lassoctl", &image), ("resources/help", b"help")]);
        assert_eq!(
            verify_fresh_operator_archive(&tar_manifest(&bytes), "@cli", &bytes)
                .unwrap()
                .command(),
            image
        );
        let duplicate = tar_archive(&[("service-lassoctl", &image), ("Service-Lassoctl", &image)]);
        assert!(
            verify_fresh_operator_archive(&tar_manifest(&duplicate), "@cli", &duplicate).is_err()
        );
        let collision = tar_archive(&[("service-lassoctl", &image), ("x", b"x"), ("x/y", b"y")]);
        assert!(
            verify_fresh_operator_archive(&tar_manifest(&collision), "@cli", &collision).is_err()
        );
        let mut bad_crc = bytes.clone();
        let i = bad_crc.len() - 8;
        bad_crc[i] ^= 1;
        assert!(verify_fresh_operator_archive(&tar_manifest(&bad_crc), "@cli", &bad_crc).is_err());
        let truncated = bytes[..bytes.len() - 4].to_vec();
        assert!(
            verify_fresh_operator_archive(&tar_manifest(&truncated), "@cli", &truncated).is_err()
        );
        let mut trailing = bytes.clone();
        trailing.extend_from_slice(b"extra");
        assert!(
            verify_fresh_operator_archive(&tar_manifest(&trailing), "@cli", &trailing).is_err()
        );
        assert_eq!(add_capture(MAX_DOWNLOAD - 1, 1).unwrap(), MAX_DOWNLOAD);
        assert!(add_capture(MAX_DOWNLOAD, 1).is_err());
        assert_eq!(add_expanded(MAX_EXPANDED - 1, 1).unwrap(), MAX_EXPANDED);
        assert!(add_expanded(MAX_EXPANDED, 1).is_err());
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn tar_link_traversal_and_expansion_refuse() {
        fn gzip(raw: &[u8]) -> Vec<u8> {
            let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            e.write_all(raw).unwrap();
            e.finish().unwrap()
        }
        let image = image();
        let gzip_writer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(gzip_writer);
        let mut h = tar::Header::new_gnu();
        h.set_entry_type(tar::EntryType::Symlink);
        h.set_size(0);
        h.set_mode(0o777);
        h.set_link_name("target").unwrap();
        h.set_cksum();
        tar.append_data(&mut h, "link", std::io::empty()).unwrap();
        let link = tar.into_inner().unwrap().finish().unwrap();
        assert!(verify_fresh_operator_archive(&tar_manifest(&link), "@cli", &link).is_err());
        let gzip_writer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(gzip_writer);
        let mut h = tar::Header::new_gnu();
        h.set_size(image.len() as u64);
        h.set_mode(0o755);
        h.set_path("safe").unwrap();
        h.as_mut_bytes()[..100].fill(0);
        h.as_mut_bytes()[..9].copy_from_slice(b"../escape");
        h.set_cksum();
        tar.append(&h, image.as_slice()).unwrap();
        let traversal = tar.into_inner().unwrap().finish().unwrap();
        assert!(
            verify_fresh_operator_archive(&tar_manifest(&traversal), "@cli", &traversal).is_err()
        );
        let mut h = tar::Header::new_gnu();
        h.set_path("service-lassoctl").unwrap();
        h.set_size(MAX_EXPANDED + 1);
        h.set_mode(0o755);
        h.set_cksum();
        let oversized = gzip(h.as_bytes());
        let error =
            match verify_fresh_operator_archive(&tar_manifest(&oversized), "@cli", &oversized) {
                Ok(_) => panic!("oversized accepted"),
                Err(error) => error,
            };
        assert_eq!(error.to_string(), "expanded archive too large");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn zip_crc_header_and_link_controls() {
        let image = image();
        let bytes = archive(&[
            ("service-lassoctl", &image),
            ("resources/help", b"unique-content"),
        ]);
        let mut bad_crc = bytes.clone();
        let at = bad_crc
            .windows(b"unique-content".len())
            .position(|w| w == b"unique-content")
            .unwrap();
        bad_crc[at] ^= 1;
        assert!(verify_fresh_operator_archive(&manifest(&bad_crc), "@cli", &bad_crc).is_err());
        let mut bad_header = bytes.clone();
        let at = bad_header
            .windows(b"service-lassoctl".len())
            .position(|w| w == b"service-lassoctl")
            .unwrap();
        bad_header[at] ^= 1;
        assert!(
            verify_fresh_operator_archive(&manifest(&bad_header), "@cli", &bad_header).is_err()
        );
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        writer
            .start_file("service-lassoctl", zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(&image).unwrap();
        writer
            .add_symlink("link", "target", zip::write::SimpleFileOptions::default())
            .unwrap();
        let link = writer.finish().unwrap().into_inner();
        assert!(verify_fresh_operator_archive(&manifest(&link), "@cli", &link).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires generated private pinned operator archive"]
    fn generated_pinned_archive() {
        let home = PathBuf::from(std::env::var_os("LASSO_COLD_HOME").unwrap());
        let role = std::env::var("LASSO_COLD_OPERATOR").unwrap();
        let dir = home.join("services").join(&role);
        let m: Value =
            serde_json::from_slice(&fs::read(dir.join("service.json")).unwrap()).unwrap();
        let bytes = fs::read(dir.join("candidate.archive")).unwrap();
        let value = verify_fresh_operator_archive(&m, &role, &bytes).unwrap();
        assert_eq!(
            digest(value.command()),
            std::env::var("LASSO_EXPECTED_IMAGE_SHA256").unwrap()
        );
    }
}
