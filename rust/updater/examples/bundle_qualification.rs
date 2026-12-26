//! Ephemeral generated qualification only. This verifier is not a product entrypoint.
use anyhow::{Result, ensure};
use lasso_updater::{Envelope, Trust, bundle};
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
};
fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    ensure!(
        args.len() == 4 || args.len() == 5 && args[4] == "stage",
        "release, archive, expected source and version required"
    );
    let bytes = fs::read(&args[0])?;
    ensure!(bytes.len() <= 16384, "bounded fixture identity required");
    let release: bundle::Release =
        serde_json::from_value(lasso_state::decode_bounded_json(&bytes)?)?;
    ensure!(
        release.source_commit == args[2] && release.version == args[3],
        "fixture source/version mismatch"
    );
    let pkcs = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
        .map_err(|_| anyhow::anyhow!("fixture entropy unavailable"))?;
    let signer = Ed25519KeyPair::from_pkcs8(pkcs.as_ref())
        .map_err(|_| anyhow::anyhow!("fixture signer unavailable"))?;
    let trust = Trust {
        keys: BTreeMap::from([(
            "generated-qualification-only".into(),
            signer.public_key().as_ref().try_into()?,
        )]),
        revoked: BTreeSet::new(),
        channel: release.channel.clone(),
    };
    let payload = serde_json::to_string(&release)?;
    let envelope = Envelope {
        key: "generated-qualification-only".into(),
        signature: signer.sign(payload.as_bytes()).as_ref().to_vec(),
        payload,
    };
    let verified = bundle::verify_offer(&trust, &envelope)?;
    let archive = fs::read(&args[1])?;
    let contents = bundle::inspect_archive(&verified, &archive)?;
    if args.len() == 5 {
        let directory = tempfile::tempdir()?;
        let root = directory.path().join("installation");
        drop(lasso_state::create_private_workspace(&root)?);
        let enrollment = bundle::Enrollment {
            schema_version: 1,
            product: "service-lasso-core-bundle".into(),
            bundle_enabled: true,
            policy: lasso_updater::Policy::default(),
        };
        let mut store = bundle::Store::open_pre_enrolled(&root, trust.clone(), enrollment.clone())?;
        let staged = store.stage_archive(&envelope, archive.as_slice())?;
        ensure!(
            store.inspect_staged(&staged)?.files().len() == 6,
            "staged inventory refused"
        );
        drop(store);
        let mut store = bundle::Store::open_pre_enrolled(&root, trust, enrollment)?;
        let restored = store.stage_archive(&envelope, std::io::empty())?;
        ensure!(
            store.inspect_staged(&restored)?.files().len() == 6,
            "offline archive reuse refused"
        );
        let (retained, contents) = store.retained_archive(&release.sha256)?;
        ensure!(
            retained.release() == &release && contents.files().len() == 6,
            "retained archive changed"
        );
        drop(store);
    }
    println!(
        "{}",
        serde_json::json!({"classification":"generated-native-bundle-archive-admission","productionAdmission":false,"ephemeralVerifier":true,"sourceRevision":release.source_commit,"version":release.version,"target":release.target,"files":contents.files().len(),"archiveSha256":release.sha256,"installedEffectsVerified":false,"archiveCustodyVerified":args.len()==5,"runtimeQualified":contents.runtime_qualified()})
    );
    Ok(())
}
