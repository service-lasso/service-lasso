//! Closed native Core bundle authority. API-image releases cannot admit bundles.
use crate::{Envelope, Trust};
use anyhow::{Result, ensure};
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod archive;
mod authority;
mod files;
mod materialize;
mod runtime_custody;
mod selection;
mod staging;
pub use archive::{Contents, inspect_archive};
pub use authority::{Enrollment, Store};
pub use materialize::{Materialization, MaterializePhase};
pub use runtime_custody::{RetirePhase, Retired};
pub use selection::{Selected, SelectionPhase};
pub use staging::StagePhase;

const MAX_ARCHIVE: u64 = 256 * 1024 * 1024;
const MAX_PAYLOAD: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FileIdentity {
    pub size: u64,
    pub sha256: String,
    pub executable: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Release {
    pub schema_version: u32,
    pub product: String,
    pub repository: String,
    pub channel: String,
    pub sequence: u64,
    pub version: String,
    pub source_commit: String,
    pub host: String,
    pub target: String,
    pub triple: String,
    pub issued: u64,
    pub expires: u64,
    pub archive_name: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
    pub component_manifest_sha256: String,
    pub files: BTreeMap<String, FileIdentity>,
}
/// Constructible only after signature, authority and closed identity validation.
#[derive(Clone)]
pub struct Verified {
    release: Release,
    envelope: Envelope,
}
impl Verified {
    pub fn release(&self) -> &Release {
        &self.release
    }
    pub fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}
pub fn platform() -> Result<(&'static str, &'static str)> {
    Ok(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => ("linux-x64", "x86_64-unknown-linux-gnu"),
        ("linux", "aarch64") => ("linux-arm64", "aarch64-unknown-linux-gnu"),
        ("windows", "x86_64") => ("win32-x64", "x86_64-pc-windows-msvc"),
        ("windows", "aarch64") => ("win32-arm64", "aarch64-pc-windows-msvc"),
        ("macos", "x86_64") => ("darwin-x64", "x86_64-apple-darwin"),
        ("macos", "aarch64") => ("darwin-arm64", "aarch64-apple-darwin"),
        _ => anyhow::bail!("unsupported bundle host"),
    })
}
fn validate(r: &Release, trust: &Trust) -> Result<()> {
    let (target, triple) = platform()?;
    ensure!(
        r.schema_version == 1
            && r.product == "service-lasso-core-bundle"
            && r.repository == "service-lasso/service-lasso"
            && !trust.channel.is_empty()
            && r.channel == trust.channel,
        "wrong bundle authority"
    );
    ensure!(
        r.host == crate::host() && r.target == target && r.triple == triple,
        "incompatible bundle host"
    );
    ensure!(
        r.sequence > 0
            && crate::hex(&r.source_commit, 40)
            && crate::hex(&r.sha256, 64)
            && crate::hex(&r.component_manifest_sha256, 64)
            && r.size > 0
            && r.size <= MAX_ARCHIVE,
        "invalid bundle provenance"
    );
    ensure!(
        !r.version.is_empty()
            && r.version.len() <= 96
            && r.version.starts_with(|c: char| c.is_ascii_digit())
            && r.version
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".+-".contains(&c)),
        "invalid bundle version"
    );
    ensure!(
        r.archive_name == format!("service-lasso-{}-{target}.tar.gz", r.version)
            && r.url
                == format!(
                    "https://github.com/{}/releases/download/{}/{}",
                    r.repository, r.version, r.archive_name
                ),
        "invalid bundle source"
    );
    let mut expected = BTreeMap::new();
    for name in [
        "service-lasso",
        "lasso-gateway",
        "lasso-api",
        "lasso-process-custodian",
    ] {
        expected.insert(format!("{name}{}", std::env::consts::EXE_SUFFIX), true);
    }
    expected.insert("core-components.json".into(), false);
    expected.insert("core-provenance.json".into(), false);
    ensure!(r.files.len() == expected.len(), "invalid bundle inventory");
    let mut total = 0u64;
    for (name, executable) in expected {
        let file = r
            .files
            .get(&name)
            .ok_or_else(|| anyhow::anyhow!("missing bundle file"))?;
        let bound = if executable { MAX_ARCHIVE } else { 32 * 1024 };
        ensure!(
            file.executable == executable
                && file.size > 0
                && file.size <= bound
                && crate::hex(&file.sha256, 64),
            "invalid bundle file identity"
        );
        total = total
            .checked_add(file.size)
            .ok_or_else(|| anyhow::anyhow!("bundle size overflow"))?;
    }
    ensure!(
        total <= MAX_PAYLOAD
            && r.files["core-components.json"].sha256 == r.component_manifest_sha256,
        "invalid bundle manifest binding"
    );
    ensure!(
        r.issued < r.expires && r.expires - r.issued <= 7 * 86400,
        "invalid bundle release lifetime"
    );
    Ok(())
}
/// Admission uses the pre-enrolled Core release policy. No runtime key input or
/// API-image envelope is translated into bundle authority.
pub fn verify_offer(trust: &Trust, envelope: &Envelope) -> Result<Verified> {
    verify(trust, envelope, true)
}
pub(super) fn verify(trust: &Trust, envelope: &Envelope, fresh: bool) -> Result<Verified> {
    ensure!(
        envelope.payload.len() <= 16 * 1024
            && envelope.signature.len() == 64
            && !trust.revoked.contains(&envelope.key),
        "untrusted bundle release"
    );
    let key = trust
        .keys
        .get(&envelope.key)
        .ok_or_else(|| anyhow::anyhow!("unknown bundle signer"))?;
    UnparsedPublicKey::new(&ED25519, key)
        .verify(envelope.payload.as_bytes(), &envelope.signature)
        .map_err(|_| anyhow::anyhow!("invalid bundle signature"))?;
    let release: Release = serde_json::from_value(lasso_state::decode_bounded_json(
        envelope.payload.as_bytes(),
    )?)?;
    validate(&release, trust)?;
    if fresh {
        let now = crate::now()?;
        ensure!(
            release.issued <= now && now < release.expires,
            "stale bundle release"
        );
    }
    Ok(Verified {
        release,
        envelope: envelope.clone(),
    })
}
