//! Explicit network qualification, never part of discovery or normal startup.
use lasso_catalog::registration::{APPROVED, Selection};
use reqwest::{Url, blocking::Client, redirect::Policy};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{io::Read, time::Duration};
type Verdict<T> = Result<T, &'static str>;
fn read(url: &str, limit: u64, asset: bool) -> Verdict<Vec<u8>> {
    let redirects = if asset {
        Policy::custom(|p| {
            let u = p.url();
            if p.previous().len() <= 4
                && u.scheme() == "https"
                && u.username().is_empty()
                && u.password().is_none()
                && u.port().is_none()
                && u.fragment().is_none()
                && u.host_str()
                    .is_some_and(|h| h.ends_with(".githubusercontent.com"))
            {
                p.follow()
            } else {
                p.stop()
            }
        })
    } else {
        Policy::none()
    };
    let response = Client::builder()
        .user_agent("service-lasso-publisher-audit")
        .https_only(true)
        .redirect(redirects)
        .timeout(Duration::from_secs(10))
        .retry(reqwest::retry::never())
        .build()
        .map_err(|_| "client")?
        .get(url)
        .send()
        .map_err(|_| "network")?;
    match response.status().as_u16() {
        200 => (),
        429 | 403 => return Err("throttled_or_denied"),
        _ => return Err("unavailable"),
    }
    let mut data = Vec::new();
    response
        .take(limit + 1)
        .read_to_end(&mut data)
        .map_err(|_| "read")?;
    if data.len() as u64 > limit {
        return Err("oversized");
    }
    Ok(data)
}
fn selection(repo: &str, release: &V, reference: &V) -> Verdict<Selection> {
    let tag = release["tag_name"].as_str().ok_or("release_tag")?;
    let mut assets = release["assets"]
        .as_array()
        .ok_or("assets")?
        .iter()
        .filter(|v| v["name"] == "service.json");
    let a = assets.next().ok_or("manifest_missing")?;
    let mut expected = Url::parse(&format!("https://github.com/{repo}/releases/download"))
        .map_err(|_| "publisher")?;
    expected
        .path_segments_mut()
        .map_err(|_| "publisher")?
        .extend([tag, "service.json"]);
    if assets.next().is_some()
        || a["browser_download_url"] != expected.as_str()
        || release["draft"] != false
        || release["prerelease"] != false
    {
        return Err("release_identity");
    }
    if reference["object"]["type"] != "commit" || reference["ref"] != format!("refs/tags/{tag}") {
        return Err("commit_reference");
    }
    let s = Selection {
        repo: repo.to_string(),
        tag: tag.to_string(),
        expected_commit: reference["object"]["sha"]
            .as_str()
            .ok_or("commit")?
            .to_string(),
        expected_manifest_sha256: a["digest"]
            .as_str()
            .and_then(|s| s.strip_prefix("sha256:"))
            .ok_or("missing_digest")?
            .to_string(),
    };
    if !s.approved() {
        return Err("unapproved_identity");
    }
    Ok(s)
}
fn classify(s: &Selection, bytes: &[u8]) -> Verdict<V> {
    if format!("{:x}", Sha256::digest(bytes)) != s.expected_manifest_sha256 {
        return Err("digest_mismatch");
    }
    let m: V = serde_json::from_slice(bytes).map_err(|_| "invalid_manifest")?;
    let a = &m["artifact"];
    let src = &a["source"];
    let source = src["type"] == "github-release"
        && src["repo"] == s.repo
        && src["tag"] == s.tag
        && a["kind"] == "archive";
    let checksums = a["platforms"].as_object().is_some_and(|o| {
        !o.is_empty()
            && o.values().all(|v| {
                let c = &v["checksum"];
                c["algorithm"] == "sha256"
                    && (c["value"]
                        .as_str()
                        .is_some_and(|v| v.len() == 64 && v.bytes().all(|c| c.is_ascii_hexdigit()))
                        || c["assetName"].as_str().is_some_and(|s| !s.is_empty()))
            })
    });
    Ok(
        json!({"selection":s,"manifestDigestMatched":true,"immutableSource":source,"checksumDeclarations":checksums,"verified":source&&checksums&&s.verify(bytes).is_ok()}),
    )
}
fn audit(repo: &str) -> Verdict<V> {
    let api = format!("https://api.github.com/repos/{repo}");
    let release: V =
        serde_json::from_slice(&read(&format!("{api}/releases/latest"), 4194304, false)?)
            .map_err(|_| "release")?;
    let tag = release["tag_name"]
        .as_str()
        .filter(|t| {
            !t.is_empty()
                && t.len() <= 128
                && t.as_bytes()[0].is_ascii_alphanumeric()
                && t.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        })
        .ok_or("unsupported_tag")?;
    let reference: V =
        serde_json::from_slice(&read(&format!("{api}/git/ref/tags/{tag}"), 65536, false)?)
            .map_err(|_| "ref")?;
    let s = selection(repo, &release, &reference)?;
    let bytes = read(
        &format!("https://github.com/{repo}/releases/download/{tag}/service.json"),
        1048576,
        true,
    )?;
    classify(&s, &bytes)
}
fn main() -> std::process::ExitCode {
    let rows: Vec<_> = APPROVED
        .iter()
        .map(|repo| {
            audit(repo)
                .unwrap_or_else(|reason| json!({"repo":repo,"verified":false,"reason":reason}))
        })
        .collect();
    let verified = rows.iter().filter(|r| r["verified"] == true).count();
    println!(
        "{}",
        json!({"scope":"manifest_only","registered":false,"verified":verified,"total":rows.len(),"publishers":rows})
    );
    if verified == rows.len() && verified > 0 {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn immutable_publication_and_malformed_neighbors() {
        let repo = APPROVED[0];
        let m = json!({"id":"test","name":"test","artifact":{"kind":"archive","source":{"type":"github-release","repo":repo,"tag":"v1"},"platforms":{"default":{"assetName":"demo.zip","checksum":{"algorithm":"sha256","value":"b".repeat(64)}}}}});
        let bytes = serde_json::to_vec(&m).unwrap();
        let r = json!({"tag_name":"v1","draft":false,"prerelease":false,"assets":[{"name":"service.json","browser_download_url":format!("https://github.com/{repo}/releases/download/v1/service.json"),"digest":format!("sha256:{:x}",Sha256::digest(&bytes))}]});
        let reference =
            json!({"ref":"refs/tags/v1","object":{"type":"commit","sha":"a".repeat(40)}});
        let mut s = selection(repo, &r, &reference).unwrap();
        assert_eq!(classify(&s, &bytes).unwrap()["verified"], true);
        assert!(classify(&s, b"{}").is_err());
        for field in ["source", "platforms"] {
            let mut bad = m.clone();
            bad["artifact"][field] = V::Null;
            let changed = serde_json::to_vec(&bad).unwrap();
            s.expected_manifest_sha256 = format!("{:x}", Sha256::digest(&changed));
            assert_eq!(classify(&s, &changed).unwrap()["verified"], false);
        }
        let mut duplicate = r.clone();
        duplicate["assets"]
            .as_array_mut()
            .unwrap()
            .push(r["assets"][0].clone());
        assert!(selection(repo, &duplicate, &reference).is_err());
        assert!(selection(repo, &r, &V::Null).is_err());
    }
}
