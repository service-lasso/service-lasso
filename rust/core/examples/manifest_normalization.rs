//! Bounded metadata-only qualification process, not manifest/discovery admission.
#[path = "manifest_normalization/composed.rs"]
mod composed;
use anyhow::{Result, ensure};
use std::io::Read;
fn run() -> Result<()> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(4 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 4 * 1024 * 1024, "input limit");
    let value = lasso_native::manifest_normalization::decode_manifest(&bytes)?;
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    ensure!(
        args.is_empty()
            || args == ["artifact"]
            || args == ["execution"]
            || args == ["declarations"]
            || args == ["interactive"]
            || args == ["logs"]
            || args == ["files"]
            || args == ["ingress"]
            || args == ["endpoints"]
            || args == ["policies"]
            || args == ["hooks"]
            || args == ["isolation"]
            || args == ["health"]
            || args == ["network"]
            || args == ["updates"]
            || args == ["setup"]
            || args == ["broker"]
            || args == ["actions"]
            || args == ["captures"]
            || args == ["composed"],
        "unknown primitive mode"
    );
    if args.is_empty() {
        let header = lasso_native::manifest_normalization::header(&value)?;
        println!("{}", serde_json::to_string(&header)?);
    } else if args == ["composed"] {
        println!("{}", composed::projection(&value)?);
    } else if args == ["captures"] {
        println!(
            "{}",
            serde_json::to_string(&lasso_native::manifest_normalization::captures(&value)?)?
        );
    } else if args == ["actions"] {
        println!(
            "{}",
            serde_json::to_string(&lasso_native::manifest_normalization::actions(&value)?)?
        );
    } else if args == ["broker"] {
        println!(
            "{}",
            serde_json::to_string(&lasso_native::manifest_normalization::broker(&value)?)?
        );
    } else if args == ["setup"] {
        println!(
            "{}",
            serde_json::to_string(&lasso_native::manifest_normalization::setup(&value)?)?
        );
    } else if args == ["updates"] {
        println!(
            "{}",
            serde_json::to_string(&lasso_native::manifest_normalization::updates(&value)?)?
        );
    } else if args == ["network"] {
        println!(
            "{}",
            serde_json::to_string(&lasso_native::manifest_normalization::network(&value)?)?
        );
    } else if args == ["health"] {
        println!(
            "{}",
            serde_json::to_string(&lasso_native::manifest_normalization::health(&value)?)?
        );
    } else if args == ["isolation"] {
        println!(
            "{}",
            serde_json::to_string(&lasso_native::manifest_normalization::isolation(&value)?)?
        );
    } else if args == ["hooks"] {
        println!(
            "{}",
            serde_json::to_string(&lasso_native::manifest_normalization::hooks(&value)?)?
        );
    } else if args == ["policies"] {
        println!(
            "{}",
            serde_json::to_string(&lasso_native::manifest_normalization::policies(&value)?)?
        );
    } else if args == ["endpoints"] {
        println!(
            "{}",
            serde_json::to_string(&lasso_native::manifest_normalization::endpoints(&value)?)?
        );
    } else if args == ["ingress"] {
        println!(
            "{}",
            serde_json::to_string(&lasso_native::manifest_normalization::ingress(&value)?)?
        );
    } else if args == ["files"] {
        println!(
            "{}",
            serde_json::to_string(&lasso_native::manifest_normalization::files(&value)?)?
        );
    } else if args == ["logs"] {
        println!(
            "{}",
            serde_json::to_string(&lasso_native::manifest_normalization::logs(&value)?)?
        );
    } else if args == ["interactive"] {
        println!(
            "{}",
            serde_json::to_string(&lasso_native::manifest_normalization::interactive(&value)?)?
        );
    } else if args == ["declarations"] {
        println!(
            "{}",
            serde_json::to_string(&lasso_native::manifest_normalization::declarations(&value)?)?
        );
    } else if args == ["execution"] {
        println!(
            "{}",
            serde_json::to_string(&lasso_native::manifest_normalization::execution(&value)?)?
        );
    } else {
        ensure!(value.is_object(), "metadata object required");
        let artifact = lasso_native::manifest_normalization::artifact(value.get("artifact"))?;
        let mut output = serde_json::json!({});
        if let Some(artifact) = artifact {
            output["artifact"] = serde_json::to_value(artifact)?;
        }
        println!("{output}");
    }
    Ok(())
}
fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(_) => {
            eprintln!("metadata normalization refused");
            std::process::ExitCode::FAILURE
        }
    }
}
