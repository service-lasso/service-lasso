//! Select a release, without installing it or accepting any caller-controlled URL.
use super::*;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Candidate {
    pub tag: String,
    pub sha256: String,
}

fn tag(s: &str) -> Result<()> {
    if s.is_empty()
        || s.len() > 128
        || !s.as_bytes()[0].is_ascii_alphanumeric()
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))
        || matches!(s, "latest" | "stable" | "pinned")
    {
        return Err(invalid("invalid release tag"));
    }
    Ok(())
}
impl Candidate {
    /// Check journal fields only, without selecting a release or resolving a source.
    pub fn validate_record(&self) -> Result<()> {
        tag(&self.tag)?;
        pin(&self.sha256)?;
        Ok(())
    }
    pub fn selection(&self, base: &Selection) -> Result<Selection> {
        tag(&self.tag)?;
        if base.asset_url.is_some() {
            return Err(invalid("fixed asset URL cannot follow a release"));
        }
        let mut next = base.clone();
        next.tag.clone_from(&self.tag);
        next.sha256 = Some(pin(&self.sha256)?);
        Ok(next)
    }
}
fn release(doc: &Value, base: &Selection, track: &str) -> Result<Candidate> {
    let name = text(doc, "tag_name")?;
    if doc["draft"] != false
        || (track != "latest" && name != track)
        || (track == "latest" && doc["prerelease"] != false)
    {
        return Err(invalid("unexpected release"));
    }
    let mut assets = doc["assets"]
        .as_array()
        .ok_or_else(|| invalid("missing assets"))?
        .iter()
        .filter(|a| a["name"] == base.asset_name);
    let asset = assets.next().ok_or_else(|| invalid("missing host asset"))?;
    if assets.next().is_some() {
        return Err(invalid("ambiguous asset"));
    }
    let sha = text(asset, "digest")?
        .strip_prefix("sha256:")
        .ok_or_else(|| invalid("missing release digest"))?;
    let result = Candidate {
        tag: name.to_owned(),
        sha256: pin(sha)?,
    };
    result.selection(base)?;
    Ok(result)
}
impl Installer {
    pub fn check_update(&self, manifest: &Value) -> Result<Option<Candidate>> {
        let policy = &manifest["updates"];
        if manifest.get("artifact").is_none()
            || policy["enabled"] == false
            || !matches!(
                policy["mode"].as_str(),
                Some("notify" | "download" | "install")
            )
        {
            return Ok(None);
        }
        let Some(track) = policy["track"]
            .as_str()
            .filter(|t| *t != "pinned" && !t.is_empty())
        else {
            return Ok(None);
        };
        if track != "latest" {
            tag(track)?;
        }
        let base = resolve(manifest, &Host::current())?;
        if let Some(value) = policy.get("candidate") {
            let mut fixed: Candidate = serde_json::from_value(value.clone())?;
            fixed.sha256 = pin(&fixed.sha256)?;
            if fixed.tag != track {
                return Err(invalid("fixed candidate requires exact catalog track"));
            }
            fixed.selection(&base)?;
            return Ok(Some(fixed));
        }
        let mut url = reqwest::Url::parse("https://api.github.com/repos/")?;
        {
            let mut segments = url
                .path_segments_mut()
                .map_err(|_| invalid("invalid release authority"))?;
            segments.pop_if_empty();
            segments.extend(base.repo.split('/'));
            segments.push("releases");
            if track != "latest" {
                segments.push("tags");
            }
            segments.push(track);
        }
        let doc: Value = serde_json::from_slice(&self.get(url.as_str(), 4 * 1024 * 1024)?)?;
        release(&doc, &base, track).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_a_unique_pinned_host_asset_can_move() {
        let mut m = json!({"id":"test","version":"1","artifact":{"kind":"archive","source":{"type":"github-release","repo":"owner/repo","tag":"v1"},"platforms":{"default":{"assetName":"test.zip","archiveType":"zip","command":"bin/tool"}}}});
        let tmp = tempfile::tempdir().unwrap();
        let i = Installer::new(tmp.path()).unwrap();
        assert_eq!(i.check_update(&m).unwrap(), None);
        let base = resolve(&m, &Host::current()).unwrap();
        let asset = json!({"name":"test.zip","digest":format!("sha256:{}","a".repeat(64))});
        let mut data = json!({"tag_name":"v2","draft":false,"prerelease":false,"assets":[asset]});
        let candidate = release(&data, &base, "latest").unwrap();
        let next = candidate.selection(&base).unwrap();
        assert_eq!(next.repo, base.repo);
        assert_eq!(next.command, base.command);
        assert_eq!(next.tag, "v2");
        assert!(release(&data, &base, "v3").is_err());
        data["assets"] = json!([asset, asset]);
        assert!(release(&data, &base, "latest").is_err());
        data["assets"] = json!([{"name":"test.zip"}]);
        assert!(release(&data, &base, "latest").is_err());
        m["updates"] = json!({"mode":"notify","track":"v2","candidate":candidate});
        assert_eq!(i.check_update(&m).unwrap(), Some(candidate));
        m["updates"]["candidate"]["url"] = json!("https://example.invalid");
        assert!(i.check_update(&m).is_err());
        m["updates"]["enabled"] = json!(false);
        assert_eq!(i.check_update(&m).unwrap(), None);
    }
}
