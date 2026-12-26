//! The product builder emits a closed USTAR stream in one gzip member.
use super::*;
use std::io::{Cursor, Read};

pub struct Contents {
    files: BTreeMap<String, Vec<u8>>,
    runtime_qualified: bool,
}
impl Contents {
    /// Build provenance for this closed inventory; not selection authority.
    pub fn runtime_qualified(&self) -> bool {
        self.runtime_qualified
    }
    pub fn files(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.files
    }
}
fn octal(raw: &[u8]) -> Result<u64> {
    let text = std::str::from_utf8(raw)?.trim_matches(['\0', ' ']);
    ensure!(
        !text.is_empty() && text.bytes().all(|b| (b'0'..=b'7').contains(&b)),
        "invalid tar number"
    );
    Ok(u64::from_str_radix(text, 8)?)
}
fn name(raw: &[u8]) -> Result<&str> {
    let end = raw.iter().position(|b| *b == 0).unwrap_or(raw.len());
    ensure!(raw[end..].iter().all(|b| *b == 0), "invalid tar name");
    Ok(std::str::from_utf8(&raw[..end])?)
}
fn native(bytes: &[u8], target: &str) -> Result<()> {
    ensure!(bytes.len() >= 64, "truncated native bundle image");
    let arm = target.ends_with("arm64");
    let word = |at| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let valid = if target.starts_with("linux-") {
        bytes[..6] == *b"\x7fELF\x02\x01"
            && matches!(u16::from_le_bytes(bytes[16..18].try_into().unwrap()), 2 | 3)
            && u16::from_le_bytes(bytes[18..20].try_into().unwrap()) == if arm { 183 } else { 62 }
    } else if target.starts_with("darwin-") {
        word(0) == 0xfeedfacf
            && word(4) == if arm { 0x0100000c } else { 0x01000007 }
            && word(12) == 2
            && word(16) > 0
            && word(16) <= word(20) / 8
            && u64::from(word(20)) + 32 <= bytes.len() as u64
    } else {
        let offset = word(60) as usize;
        if bytes[..2] != *b"MZ" || offset < 64 || offset > bytes.len().saturating_sub(136) {
            false
        } else {
            let half = |at| u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap());
            bytes[offset..offset + 4] == *b"PE\0\0"
                && half(offset + 4) == if arm { 0xaa64 } else { 0x8664 }
                && half(offset + 22) & 2 != 0
                && half(offset + 22) & 0x2000 == 0
                && half(offset + 20) >= 112
                && half(offset + 24) == 0x020b
        }
    };
    ensure!(valid, "foreign native bundle image");
    Ok(())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Components {
    schema_version: u32,
    version: String,
    source_revision: String,
    host: String,
    components: BTreeMap<String, String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Provenance {
    schema_version: u32,
    classification: String,
    production_admission: bool,
    version: String,
    source_revision: String,
    target: String,
    host: String,
    triple: String,
    component_manifest_sha256: String,
    files: BTreeMap<String, String>,
    language_runtimes: Vec<String>,
    #[serde(default)]
    artifact_custody: Option<ArtifactCustody>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArtifactCustody {
    protocol: u32,
    required: bool,
}
fn metadata(release: &Release, files: &BTreeMap<String, Vec<u8>>) -> Result<bool> {
    let components: Components = serde_json::from_value(lasso_state::decode_bounded_json(
        &files["core-components.json"],
    )?)?;
    let expected = ["lasso-gateway", "lasso-api", "lasso-process-custodian"]
        .into_iter()
        .map(|base| {
            (
                base.to_owned(),
                release.files[&format!("{base}{}", std::env::consts::EXE_SUFFIX)]
                    .sha256
                    .clone(),
            )
        })
        .collect::<BTreeMap<_, _>>();
    ensure!(
        components.schema_version == 1
            && components.version == release.version
            && components.source_revision == release.source_commit
            && components.host == release.host
            && components.components == expected,
        "bundle component metadata mismatch"
    );
    let provenance: Provenance = serde_json::from_value(lasso_state::decode_bounded_json(
        &files["core-provenance.json"],
    )?)?;
    let expected = release
        .files
        .iter()
        .filter(|(name, _)| name.as_str() != "core-provenance.json")
        .map(|(name, file)| (name.clone(), file.sha256.clone()))
        .collect::<BTreeMap<_, _>>();
    ensure!(
        provenance.schema_version == 1
            && provenance.classification == "source-built-native-core-distribution"
            && !provenance.production_admission
            && provenance.version == release.version
            && provenance.source_revision == release.source_commit
            && provenance.target == release.target
            && provenance.host == release.host
            && provenance.triple == release.triple
            && provenance.component_manifest_sha256 == release.component_manifest_sha256
            && provenance.files == expected
            && provenance.language_runtimes.is_empty(),
        "bundle provenance mismatch"
    );
    if let Some(custody) = &provenance.artifact_custody {
        ensure!(
            custody.protocol == 1 && custody.required,
            "unsupported bundle lifetime protocol"
        );
    }
    Ok(provenance.artifact_custody.is_some())
}
/// Pure bounded archive admission, before installation paths or processes exist.
pub fn inspect_archive(verified: &Verified, archive: &[u8]) -> Result<Contents> {
    let release = verified.release();
    ensure!(
        archive.len() as u64 == release.size && crate::digest(archive) == release.sha256,
        "bundle archive identity mismatch"
    );
    let mut decoder = flate2::bufread::GzDecoder::new(Cursor::new(archive));
    let mut tar = Vec::new();
    decoder
        .by_ref()
        .take(MAX_PAYLOAD + 65537)
        .read_to_end(&mut tar)?;
    ensure!(
        tar.len() as u64 <= MAX_PAYLOAD + 65536
            && decoder.get_ref().position() == archive.len() as u64,
        "oversized or trailing bundle archive"
    );
    ensure!(tar.len().is_multiple_of(512), "truncated bundle tar");
    let mut files = BTreeMap::new();
    let mut offset = 0usize;
    loop {
        ensure!(offset + 512 <= tar.len(), "missing tar terminator");
        let header = &tar[offset..offset + 512];
        if header.iter().all(|b| *b == 0) {
            ensure!(
                tar.len() - offset >= 1024 && tar[offset..].iter().all(|b| *b == 0),
                "trailing tar content"
            );
            break;
        }
        ensure!(
            files.len() < 6
                && &header[257..265] == b"ustar\x0000"
                && header[156] == b'0'
                && header[157..257].iter().all(|b| *b == 0)
                && header[345..512].iter().all(|b| *b == 0),
            "unsupported bundle tar header"
        );
        let checksum: u64 = header
            .iter()
            .enumerate()
            .map(|(i, b)| {
                if (148..156).contains(&i) {
                    32
                } else {
                    u64::from(*b)
                }
            })
            .sum();
        ensure!(
            octal(&header[148..156])? == checksum,
            "invalid tar checksum"
        );
        let name = name(&header[..100])?;
        let identity = release
            .files
            .get(name)
            .ok_or_else(|| anyhow::anyhow!("unknown bundle member"))?;
        ensure!(
            !files.contains_key(name)
                && octal(&header[124..136])? == identity.size
                && octal(&header[100..108])? == if identity.executable { 0o755 } else { 0o644 },
            "invalid bundle member"
        );
        let size = usize::try_from(identity.size)?;
        offset += 512;
        let end = offset
            .checked_add(size)
            .ok_or_else(|| anyhow::anyhow!("bundle size overflow"))?;
        let padded = end
            .checked_add(511)
            .ok_or_else(|| anyhow::anyhow!("bundle size overflow"))?
            / 512
            * 512;
        ensure!(
            padded <= tar.len() && tar[end..padded].iter().all(|b| *b == 0),
            "invalid bundle file padding"
        );
        let bytes = &tar[offset..end];
        ensure!(
            crate::digest(bytes) == identity.sha256,
            "bundle member digest mismatch"
        );
        if identity.executable {
            native(bytes, &release.target)?;
        }
        files.insert(name.to_owned(), bytes.to_vec());
        offset = padded;
    }
    ensure!(
        files.len() == release.files.len(),
        "incomplete bundle archive"
    );
    let runtime_qualified = metadata(release, &files)?;
    Ok(Contents {
        files,
        runtime_qualified,
    })
}
