//! Replace only the catalog and GitHub byte sources in an isolated process.
#[allow(dead_code)]
#[path = "../src/bin/lasso-gateway.rs"]
mod gateway;
use anyhow::{Result, ensure};
use lasso_native::packages::{Entry, Resolved, parse};
use serde_json::json;
fn source(id: &str) -> Result<(Vec<Entry>, Option<Resolved>)> {
    let index = json!({"schemaVersion":"1","catalogId":"isolated","updatedAt":"2026-12-26","defaults":{"trustStatus":"approved"},"entries":[{"packageId":"different-package","displayName":"Catalog service","category":"example","repository":{"owner":"service-lasso","name":"lasso-fixture"}},{"packageId":"second","displayName":"token=PRIVATE_CANARY","category":"example","repository":{"owner":"service-lasso","name":"lasso-next"}}]});
    let entries = parse(&serde_json::to_vec(&index)?)?;
    if id.is_empty() {
        return Ok((entries, None));
    }
    ensure!(entries[0].package == id, "fixture unavailable");
    let feed = json!([{"tag_name":"v1","assets":[{"name":"service.zip","browser_download_url":"https://github.com/service-lasso/lasso-fixture/releases/download/v1/service.zip"}]}]);
    let (tag, name, pin) = entries[0].select(&serde_json::to_vec(&feed)?)?;
    let work = std::path::PathBuf::from(std::env::args_os().nth(1).unwrap());
    let bytes = std::fs::read(work.parent().unwrap().join("fixture.zip"))?;
    let selected = entries[0].inspect(&tag, &name, pin.as_deref(), &bytes)?;
    Ok((entries, Some(selected)))
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os()
        .skip(1)
        .map(std::path::PathBuf::from)
        .collect();
    ensure!(
        args.len() == 4 && args[0].is_absolute(),
        "fixture workspace required"
    );
    let parent = args[0].parent().unwrap();
    ensure!(
        args[0] == parent.join("work")
            && args[1] == parent.join("catalog")
            && std::fs::read(parent.join("CATALOG-HTTP-FIXTURE"))? == b"fixture-v1\n",
        "isolated fixture required"
    );
    gateway::serve(|_| Err("unavailable".into()), source)
}
