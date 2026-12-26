//! Read-only live index qualification. A verified package is not an installation.
use lasso_catalog::packages::{archive, releases};
use lasso_native::packages::{Entry, index};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
type Check<T> = Result<T, &'static str>;
fn select(e: &Entry, data: &[u8]) -> Check<(String, String, String)> {
    let (tag, name, pin) = e
        .select(data)
        .map_err(|err| match err.to_string().as_str() {
            "matching release asset unavailable" => "asset_pattern_mismatch",
            "release unavailable" => "release_missing",
            _ => "invalid_selection",
        })?;
    let feed: V = serde_json::from_slice(data).map_err(|_| "invalid_feed")?;
    let mut matched = feed
        .as_array()
        .ok_or("invalid_feed")?
        .iter()
        .filter(|r| r["tag_name"] == tag)
        .flat_map(|r| r["assets"].as_array().into_iter().flatten())
        .filter(|a| a["name"] == name);
    let asset = matched.next().ok_or("asset_missing")?;
    if matched.next().is_some() {
        return Err("ambiguous_asset");
    }
    if asset["size"].as_u64().ok_or("asset_size_missing")? > 64 * 1024 * 1024 {
        return Err("archive_size_limit");
    }
    Ok((tag, name, pin.ok_or("asset_digest_missing")?))
}
fn inspect(e: &Entry, tag: &str, name: &str, pin: &str, bytes: &[u8]) -> Check<V> {
    if format!("{:x}", Sha256::digest(bytes)) != pin {
        return Err("asset_digest_mismatch");
    }
    let r =
        e.inspect(tag, name, Some(pin), bytes)
            .map_err(|err| match err.to_string().as_str() {
                "service manifest missing" => "manifest_missing",
                "ambiguous service manifest" => "manifest_ambiguous",
                "package size limit" => "package_size_limit",
                "reserved package path" => "reserved_path",
                _ => "invalid_package",
            })?;
    Ok(
        json!({"packageId":e.package,"tag":tag,"asset":name,"sha256":pin,"members":r.package.files().count(),"readable":true}),
    )
}
fn audit(e: &Entry) -> Check<V> {
    let data = releases(&e.repo).map_err(|_| "release_feed_unavailable")?;
    let (tag, name, pin) = select(e, &data)?;
    let bytes = archive(&e.repo, &tag, &name).map_err(|_| "asset_unavailable")?;
    inspect(e, &tag, &name, &pin, &bytes)
}
fn main() -> std::process::ExitCode {
    let Ok(entries) = index() else {
        println!(
            "{}",
            json!({"scope":"archive_only","readable":0,"error":"index_unavailable"})
        );
        return std::process::ExitCode::FAILURE;
    };
    let rows: Vec<_> = entries
        .iter()
        .map(|e| {
            audit(e).unwrap_or_else(
                |reason| json!({"packageId":e.package,"reason":reason,"readable":false}),
            )
        })
        .collect();
    let readable = rows.iter().filter(|v| v["readable"] == true).count();
    println!(
        "{}",
        json!({"scope":"archive_only","installed":false,"executed":false,"readable":readable,"total":rows.len(),"packages":rows})
    );
    if readable > 0 && readable == rows.len() {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn check_size_and_digests_before_archive_processing() {
        let v = json!({"catalogId":"sample","schemaVersion":"1","updatedAt":"2026-12-26","entries":[{"packageId":"example","trustStatus":"approved","category":"test","displayName":"Example","repository":{"owner":"service-lasso","name":"lasso-example"}}]});
        let entries = lasso_native::packages::parse(&serde_json::to_vec(&v).unwrap()).unwrap();
        let e = &entries[0];
        let mut feed = json!([{"tag_name":"v1","assets":[{"name":"a.zip","browser_download_url":"https://github.com/service-lasso/lasso-example/releases/download/v1/a.zip","size":100}]}]);
        let check = |v: &V| select(e, &serde_json::to_vec(v).unwrap());
        assert_eq!(check(&feed), Err("asset_digest_missing"));
        feed[0]["assets"][0]["digest"] = json!(format!("sha256:{}", "a".repeat(64)));
        let (tag, name, pin) = check(&feed).unwrap();
        assert_eq!(
            inspect(e, &tag, &name, &pin, b""),
            Err("asset_digest_mismatch")
        );
        feed[0]["assets"][0]["size"] = json!(67108865);
        assert_eq!(check(&feed), Err("archive_size_limit"));
        feed[0]["assets"] = json!([]);
        assert_eq!(check(&feed), Err("asset_pattern_mismatch"));
    }
}
