//! Resolve approved catalog entries against the publisher release feed. Selection
//! carries no server URL. Consumers compare the complete selection before execution.
use anyhow::{Context, Result, ensure};
use lasso_catalog::packages as source;
pub use lasso_catalog::packages::Package;
use regex::Regex;
use serde_json::{Value as V, json};
use std::{cmp::Ordering, collections::BTreeSet};

#[derive(Debug)]
pub struct Entry {
    pub package: String,
    pub repo: String,
    pub name: String,
    pub category: String,
    latest: bool,
    allow_preview: bool,
    pattern: Regex,
}
fn text<'a>(v: &'a V, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| !s.trim().is_empty() && !s.chars().any(char::is_control))
        .context("invalid catalog text")
}
pub fn index() -> Result<Vec<Entry>> {
    parse(&source::index().map_err(|_| anyhow::anyhow!("catalog unavailable"))?)
}
pub fn parse(data: &[u8]) -> Result<Vec<Entry>> {
    let v = lasso_state::decode_bounded_json(data)?;
    for field in ["catalogId", "schemaVersion", "updatedAt"] {
        text(&v, field)?;
    }
    let defaults = &v["defaults"];
    let entries = v["entries"]
        .as_array()
        .filter(|a| a.len() <= 1000)
        .context("invalid package index")?;
    let mut seen = BTreeSet::new();
    let mut out = vec![];
    for item in entries {
        if item
            .get("trustStatus")
            .or_else(|| defaults.get("trustStatus"))
            .is_none_or(|v| v != "approved")
        {
            continue;
        }
        let package = text(item, "packageId")?;
        crate::manifest::part(package)?;
        ensure!(
            seen.insert(package.to_ascii_lowercase()),
            "duplicate catalog id"
        );
        let repo = &item["repository"];
        let name = text(repo, "name")?;
        crate::manifest::part(name)?;
        ensure!(
            repo["owner"] == "service-lasso" && !name.starts_with('@'),
            "unknown catalog publisher"
        );
        let selection = &item["defaultVersionPolicy"];
        let fallback = &defaults["versionPolicy"];
        let pattern = item
            .get("releaseAsset")
            .or_else(|| defaults.get("releaseAsset"))
            .and_then(|r| r["namePattern"].as_str())
            .unwrap_or(r"^.+\.zip$");
        ensure!(pattern.len() <= 512, "asset expression too long");
        out.push(Entry {
            package: package.into(),
            name: text(item, "displayName")?.into(),
            category: text(item, "category")?.into(),
            repo: format!("service-lasso/{name}"),
            latest: selection["selector"] == "latest-release"
                || fallback["selector"] == "latest-release",
            allow_preview: selection["allowPrerelease"]
                .as_bool()
                .unwrap_or(fallback["allowPrerelease"] == true),
            pattern: regex::RegexBuilder::new(pattern)
                .size_limit(65536)
                .build()?,
        });
    }
    Ok(out)
}

fn compare(a: &str, b: &str) -> Ordering {
    let tokens = |s: &str| {
        s.strip_prefix(['v', 'V'])
            .unwrap_or(s)
            .split(['.', '-'])
            .map(|s| s.to_ascii_lowercase())
            .collect::<Vec<_>>()
    };
    let (a, b) = (tokens(a), tokens(b));
    for i in 0..a.len().max(b.len()) {
        let lhs = a.get(i).map_or("0", String::as_str);
        let rhs = b.get(i).map_or("0", String::as_str);
        let cmp = match (lhs.parse::<u64>(), rhs.parse::<u64>()) {
            (Ok(a), Ok(b)) => a.cmp(&b),
            _ => lhs.cmp(rhs),
        };
        if !cmp.is_eq() {
            return cmp;
        }
    }
    Ordering::Equal
}
pub struct Resolved {
    pub selection: V,
    pub package: Package,
}
impl Entry {
    pub fn select(&self, data: &[u8]) -> Result<(String, String, Option<String>)> {
        let feed: V = serde_json::from_slice(data)?;
        let releases = feed
            .as_array()
            .filter(|a| a.len() <= 30)
            .context("release feed")?;
        let stamp = |v: &V| {
            v["published_at"]
                .as_str()
                .or_else(|| v["created_at"].as_str())
                .unwrap_or_default()
                .to_owned()
        };
        // Match selectDefaultRelease: when there are no stable versions, consider
        // non-draft previews. Drafts never qualify as public release sources.
        let previews = self.allow_preview
            || !releases.iter().any(|v| {
                v["draft"] != true && v["prerelease"] != true && v["tag_name"].is_string()
            });
        let chosen = releases
            .iter()
            .filter(|v| {
                v["draft"] != true
                    && (previews || v["prerelease"] != true)
                    && v["tag_name"].is_string()
            })
            .rev()
            .max_by(|a, b| {
                let rank = if self.latest {
                    Ordering::Equal
                } else {
                    compare(
                        a["tag_name"].as_str().unwrap(),
                        b["tag_name"].as_str().unwrap(),
                    )
                };
                rank.then_with(|| stamp(a).cmp(&stamp(b)))
            })
            .context("release unavailable")?;
        let tag = text(chosen, "tag_name")?;
        crate::manifest::part(tag)?;
        let asset = chosen["assets"]
            .as_array()
            .context("asset list")?
            .iter()
            .find(|a| a["name"].as_str().is_some_and(|s| self.pattern.is_match(s)))
            .context("matching release asset unavailable")?;
        let name = text(asset, "name")?;
        crate::manifest::part(name)?;
        ensure!(
            name.to_ascii_lowercase().ends_with(".zip")
                && name.as_bytes()[0].is_ascii_alphanumeric()
                && asset["browser_download_url"]
                    == format!(
                        "https://github.com/{}/releases/download/{tag}/{name}",
                        self.repo
                    ),
            "unapproved release asset"
        );
        let digest = match asset.get("digest") {
            None | Some(V::Null) => None,
            Some(v) => Some(
                v.as_str()
                    .and_then(|s| s.strip_prefix("sha256:"))
                    .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                    .context("invalid asset digest")?
                    .to_ascii_lowercase(),
            ),
        };
        Ok((tag.into(), name.into(), digest))
    }
    pub fn resolve(&self) -> Result<Resolved> {
        let data = source::releases(&self.repo)
            .map_err(|_| anyhow::anyhow!("release feed unavailable"))?;
        let (tag, name, pin) = self.select(&data)?;
        let bytes = source::archive(&self.repo, &tag, &name)
            .map_err(|_| anyhow::anyhow!("release archive unavailable"))?;
        self.inspect(&tag, &name, pin.as_deref(), &bytes)
    }
    pub fn inspect(
        &self,
        tag: &str,
        name: &str,
        pin: Option<&str>,
        bytes: &[u8],
    ) -> Result<Resolved> {
        let package = Package::inspect(bytes).map_err(|e| match e.to_string().as_str() {
            "service manifest missing" => anyhow::anyhow!("service manifest missing"),
            "ambiguous service manifest" => anyhow::anyhow!("ambiguous service manifest"),
            "package entry limit" | "expanded package size limit" | "package size limit" => {
                anyhow::anyhow!("package size limit")
            }
            "reserved package path" => anyhow::anyhow!("reserved package path"),
            _ => anyhow::anyhow!("invalid package archive"),
        })?;
        ensure!(
            pin.is_none_or(|sha| sha == package.digest()),
            "asset bytes changed"
        );
        let data = package
            .read("service.json")
            .map_err(|_| anyhow::anyhow!("manifest unavailable"))?;
        let v = lasso_state::decode_bounded_json(&data)?;
        let id = text(&v, "id")?;
        crate::manifest::part(id)?;
        let version = text(&v, "version")?;
        ensure!(version.len() <= 128, "version too long");
        Ok(Resolved {
            selection: json!({"packageId":self.package,"source":self.repo,"version":tag,"assetName":name,"sha256":package.digest(),"serviceId":id,"serviceVersion":version}),
            package,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn index_data() -> V {
        json!({"catalogId":"catalog","schemaVersion":"1","updatedAt":"2026-12-26",
            "defaults":{"trustStatus":"approved","releaseAsset":{"namePattern":"^pkg-.+\\.zip$"}},
            "entries":[{"packageId":"pkg","displayName":"Example","category":"infra","repository":{"owner":"service-lasso","name":"lasso-test"}},{"packageId":"blocked","trustStatus":"denied"}]})
    }
    fn feed(tag: &str) -> V {
        json!({"tag_name":tag,"draft":false,"prerelease":false,"assets":[{"name":"other.zip"},{"name":"pkg-1.zip","browser_download_url":format!("https://github.com/service-lasso/lasso-test/releases/download/{tag}/pkg-1.zip")}]})
    }
    #[test]
    fn approved_stable_latest_then_exact_release_asset() {
        let entries = parse(&serde_json::to_vec(&index_data()).unwrap()).unwrap();
        assert_eq!(entries.len(), 1);
        let mut draft = feed("v30");
        draft["draft"] = json!(true);
        let mut pre = feed("v20");
        pre["prerelease"] = json!(true);
        let mut data = json!([draft, pre, feed("v2.1"), feed("v10.3")]);
        let select = |data: &V| entries[0].select(&serde_json::to_vec(data).unwrap());
        assert_eq!(
            select(&data).unwrap(),
            ("v10.3".into(), "pkg-1.zip".into(), None)
        );
        data[3]["assets"][1]["browser_download_url"] =
            json!("https://github.com/other/repo/releases/download/v10.3/pkg-1.zip");
        assert!(select(&data).is_err());
    }
    #[test]
    fn selection_inherits_reference_defaults_and_falls_back_to_public_previews() {
        let mut data = index_data();
        data["defaults"]["versionPolicy"] =
            json!({"selector":"latest-release","allowPrerelease":true});
        let mut pre = feed("v1");
        pre["prerelease"] = json!(true);
        pre["published_at"] = json!("2026-12-25T00:00:00Z");
        let mut stable = feed("v3");
        stable["published_at"] = json!("2026-11-25T00:00:00Z");
        for selector in ["latest-semver", "other"] {
            data["entries"][0]["defaultVersionPolicy"] =
                json!({"selector":selector,"allowPrerelease":0});
            let entries = parse(&serde_json::to_vec(&data).unwrap()).unwrap();
            assert_eq!(
                entries[0]
                    .select(&serde_json::to_vec(&[&stable, &pre]).unwrap())
                    .unwrap()
                    .0,
                "v1"
            );
        }
        data["entries"][0]["defaultVersionPolicy"]["allowPrerelease"] = json!(false);
        let entries = parse(&serde_json::to_vec(&data).unwrap()).unwrap();
        assert_eq!(
            entries[0]
                .select(&serde_json::to_vec(&[&stable, &pre]).unwrap())
                .unwrap()
                .0,
            "v3"
        );
        assert_eq!(
            entries[0]
                .select(&serde_json::to_vec(&[&pre]).unwrap())
                .unwrap()
                .0,
            "v1"
        );
        pre["draft"] = json!(true);
        assert!(
            entries[0]
                .select(&serde_json::to_vec(&[&pre]).unwrap())
                .is_err()
        );
    }
    #[test]
    fn ambiguous_and_foreign_entries_refused() {
        let mut data = index_data();
        data["entries"][1] = data["entries"][0].clone();
        assert!(parse(&serde_json::to_vec(&data).unwrap()).is_err());
        let mut data = index_data();
        data["entries"][0]["repository"]["owner"] = json!("foreign");
        assert!(parse(&serde_json::to_vec(&data).unwrap()).is_err());
    }
}
