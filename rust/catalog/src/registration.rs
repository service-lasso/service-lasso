//! Registration accepts identities, never a caller-supplied URL or credential.
use super::*;
use reqwest::{Url, blocking::Client};
use std::time::Duration;
pub const APPROVED: &[&str] = &[
    "service-lasso/lasso-archive",
    "service-lasso/lasso-bpmn-server",
    "service-lasso/lasso-cacao-roaster",
    "service-lasso/lasso-dagu",
    "service-lasso/lasso-fastapi",
    "service-lasso/lasso-filebeat",
    "service-lasso/lasso-files",
    "service-lasso/lasso-java",
    "service-lasso/lasso-jupyterlab",
    "service-lasso/lasso-keycloak",
    "service-lasso/lasso-localcert",
    "service-lasso/lasso-mongo",
    "service-lasso/lasso-node",
    "service-lasso/lasso-openobserve",
    "service-lasso/lasso-pgadmin4",
    "service-lasso/lasso-postgres",
    "service-lasso/lasso-python",
    "service-lasso/lasso-secretsbroker",
    "service-lasso/lasso-soarca",
    "service-lasso/lasso-totaljs-flow",
    "service-lasso/lasso-totaljs-messageservice",
    "service-lasso/lasso-typedb",
    "service-lasso/lasso-websight-cms",
    "service-lasso/lasso-zitadel",
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Selection {
    pub repo: String,
    pub tag: String,
    pub expected_commit: String,
    pub expected_manifest_sha256: String,
}

fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn atom(s: &str) -> bool {
    !s.is_empty()
        && !matches!(s, "." | "..")
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
}
fn asset(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && url
            .host_str()
            .is_some_and(|h| h == "github.com" || h.ends_with(".githubusercontent.com"))
}

impl Selection {
    pub fn valid(&self) -> bool {
        self.repo.len() <= 200
            && self.repo.split('/').count() == 2
            && self.repo.split('/').all(atom)
            && self.tag.len() <= 128
            && self
                .tag
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
            && self.tag.split('/').all(atom)
            && hex(&self.expected_commit, 40)
            && hex(&self.expected_manifest_sha256, 64)
    }
    pub fn approved(&self) -> bool {
        self.valid() && APPROVED.contains(&self.repo.as_str())
    }
    pub fn verify(&self, bytes: &[u8]) -> Result<Value> {
        if !self.approved()
            || bytes.len() > 1048576
            || digest(bytes) != self.expected_manifest_sha256
        {
            return Err(invalid("release manifest mismatch"));
        }
        let v: Value = serde_json::from_slice(bytes)?;
        let a = &v["artifact"];
        let src = &a["source"];
        if a["kind"] != "archive"
            || src["type"] != "github-release"
            || src["repo"] != self.repo
            || src["tag"] != self.tag
            || src
                .get("api_base_url")
                .is_some_and(|v| v != "https://api.github.com")
        {
            return Err(invalid("release identity mismatch"));
        }
        let platforms = a["platforms"]
            .as_object()
            .filter(|o| !o.is_empty())
            .ok_or_else(|| invalid("missing platforms"))?;
        for p in platforms.values() {
            let c = &p["checksum"];
            if c["algorithm"] != "sha256"
                || (c.get("value").is_none() && c.get("assetName").is_none())
            {
                return Err(invalid("platform checksum required"));
            }
            if let Some(val) = c.get("value") {
                let expected = pin(val.as_str().unwrap_or_default())?;
                if let Some(explicit) = p.get("sha256")
                    && pin(explicit.as_str().unwrap_or_default())? != expected
                {
                    return Err(invalid("conflicting platform checksum"));
                }
            }
            if let Some(name) = c.get("assetName")
                && !name.as_str().is_some_and(atom)
            {
                return Err(invalid("unsafe checksum asset"));
            }
            if let Some(raw) = p.get("assetUrl") {
                let url = Url::parse(raw.as_str().unwrap_or_default())?;
                let mut expected = Url::parse(&format!(
                    "https://github.com/{}/releases/download",
                    self.repo
                ))?;
                expected
                    .path_segments_mut()
                    .unwrap()
                    .extend([&self.tag, text(p, "assetName")?]);
                if !asset(&url) || url != expected {
                    return Err(invalid("invalid asset authority"));
                }
            }
        }
        Ok(v)
    }
    pub fn fetch(&self) -> Result<Vec<u8>> {
        if !self.approved() {
            return Err(invalid("unapproved release"));
        }
        let client = Client::builder()
            .user_agent("service-lasso-native-registration")
            .https_only(true)
            .retry(reqwest::retry::never())
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(5))
            .build()?;
        let deadline = std::time::Instant::now() + Duration::from_secs(7);
        self.resolve(|mut url, limit| {
            let redirect = asset(&url);
            for _ in 0..=4 {
                let remaining = deadline
                    .checked_duration_since(std::time::Instant::now())
                    .ok_or_else(|| invalid("registration deadline"))?;
                let response = client
                    .get(url.clone())
                    .timeout(remaining)
                    .send()
                    .map_err(|_| invalid("release source unavailable"))?;
                if response.status().is_redirection() && redirect {
                    let location = response
                        .headers()
                        .get("location")
                        .and_then(|v| v.to_str().ok())
                        .ok_or_else(|| invalid("invalid release redirect"))?;
                    url = url.join(location)?;
                    if !asset(&url) {
                        return Err(invalid("unapproved redirect"));
                    }
                    continue;
                }
                if response.status() != reqwest::StatusCode::OK {
                    return Err(invalid("release source unavailable"));
                }
                let mut bytes = vec![];
                response.take(limit + 1).read_to_end(&mut bytes)?;
                if bytes.len() as u64 > limit {
                    return Err(invalid("release response too large"));
                }
                return Ok(bytes);
            }
            Err(invalid("release redirect limit"))
        })
    }
    fn resolve(&self, mut get: impl FnMut(Url, u64) -> Result<Vec<u8>>) -> Result<Vec<u8>> {
        if !self.approved() {
            return Err(invalid("unapproved release"));
        }
        let api = |route: &str| -> Result<Url> {
            let mut url = Url::parse(&format!(
                "https://api.github.com/repos/{}/{route}",
                self.repo
            ))?;
            url.path_segments_mut().unwrap().push(&self.tag);
            Ok(url)
        };
        let reference: Value = serde_json::from_slice(&get(api("git/ref/tags")?, 65536)?)?;
        if reference["object"]["type"] != "commit"
            || reference["object"]["sha"] != self.expected_commit
        {
            return Err(invalid("commit mismatch"));
        }
        let release: Value = serde_json::from_slice(&get(api("releases/tags")?, 4194304)?)?;
        if release["tag_name"] != self.tag || release["draft"] == true {
            return Err(invalid("release mismatch"));
        }
        let mut assets = release["assets"]
            .as_array()
            .ok_or_else(|| invalid("missing assets"))?
            .iter()
            .filter(|v| v["name"] == "service.json");
        let entry = assets.next().ok_or_else(|| invalid("manifest missing"))?;
        let url = Url::parse(text(entry, "browser_download_url")?)?;
        if assets.next().is_some() || !asset(&url) {
            return Err(invalid("untrusted manifest asset"));
        }
        let bytes = get(url, 1048576)?;
        self.verify(&bytes)?;
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn fixture() -> (Selection, Value) {
        let mut key = Selection {
            repo: "service-lasso/lasso-node".into(),
            tag: "r/1.0".into(),
            expected_commit: "b".repeat(40),
            expected_manifest_sha256: String::new(),
        };
        let v = json!({"id":"node","name":"Node","artifact":{"kind":"archive","source":{"type":"github-release","repo":key.repo,"tag":key.tag},"platforms":{"default":{"assetName":"node.zip","archiveType":"zip","command":"node","checksum":{"algorithm":"sha256","value":"c".repeat(64)}}}}});
        key.expected_manifest_sha256 = digest(&serde_json::to_vec(&v).unwrap());
        (key, v)
    }
    #[test]
    fn release_ref_is_one_segment_and_metadata_cannot_redirect_the_download() {
        let (key, manifest) = fixture();
        for fault in [
            "none",
            "commit",
            "annotated",
            "release",
            "draft",
            "duplicate",
            "foreign",
            "digest",
        ] {
            let mut calls = 0;
            let result=key.resolve(|url,_|{
                calls+=1;
                Ok(serde_json::to_vec(&match calls{
                    1=>{
                        assert_eq!(url.as_str(),"https://api.github.com/repos/service-lasso/lasso-node/git/ref/tags/r%2F1.0");
                        json!({"object":{"type":if fault=="annotated" {"tag"}else{"commit"},"sha":if fault=="commit" {"a".repeat(40)}else{key.expected_commit.clone()}}})
                    },
                    2=>{
                        assert_eq!(url.as_str(),"https://api.github.com/repos/service-lasso/lasso-node/releases/tags/r%2F1.0");
                        let item=json!({"name":"service.json","browser_download_url":if fault=="foreign" {"https://github.com.invalid/file"} else {"https://github.com/service-lasso/lasso-node/releases/download/r%2F1.0/service.json"}});
                        json!({"tag_name":if fault=="release" {"other"}else{&key.tag},"draft":fault=="draft","assets":vec![item;if fault=="duplicate" {2}else{1}]})
                    },
                    3 if fault=="digest"=>json!({}),
                    3=>manifest.clone(),
                    _=>panic!()
                })?)
            });
            assert_eq!(result.is_ok(), fault == "none", "{fault}");
            assert_eq!(
                calls,
                match fault {
                    "commit" | "annotated" => 1,
                    "none" | "digest" => 3,
                    _ => 2,
                }
            );
        }
    }
    #[test]
    fn every_platform_and_caller_pin_is_required() {
        let (key, v) = fixture();
        for field in ["repo", "tag", "sha", "digest", "path"] {
            let mut invalid = key.clone();
            match field {
                "repo" => invalid.repo = "service-lasso/not-approved".into(),
                "tag" => invalid.tag = "v1/../tags".into(),
                "sha" => invalid.expected_commit = "a".repeat(39),
                "digest" => invalid.expected_manifest_sha256 = "Z".repeat(64),
                _ => invalid.tag = "v1%2Fother".into(),
            }
            assert!(
                invalid
                    .resolve(|_, _| panic!("unexpected network access"))
                    .is_err()
            );
        }
        for (field, value) in [
            ("/artifact/source/tag", json!("v2")),
            ("/artifact/source/repo", json!("service-lasso/lasso-java")),
            (
                "/artifact/platforms/default/checksum/algorithm",
                json!("md5"),
            ),
            ("/artifact/platforms/default/checksum/value", json!("a")),
            (
                "/artifact/platforms/default/checksum",
                json!({"algorithm":"sha256","assetName":"../file"}),
            ),
        ] {
            let mut bad = v.clone();
            *bad.pointer_mut(field).unwrap() = value;
            let data = serde_json::to_vec(&bad).unwrap();
            let mut next = key.clone();
            next.expected_manifest_sha256 = digest(&data);
            assert!(next.verify(&data).is_err(), "{field}");
        }
        for raw in [
            "http://github.com/",
            "https://github.com:4000/",
            "https://user@github.com/x",
            "https://github.com.invalid/",
            "https://githubusercontent.com/",
            "https://unrelated.test/",
        ] {
            assert!(!asset(&Url::parse(raw).unwrap()));
        }
        assert!(asset(
            &Url::parse("https://release-assets.githubusercontent.com/release").unwrap()
        ));
    }
    #[test]
    fn slash_tag_is_one_encoded_asset_segment() {
        let (mut key, mut v) = fixture();
        for (suffix, allowed) in [
            ("r%2F1.0/node.zip", true),
            ("r/1.0/node.zip", false),
            ("r%2F1.0/foreign.zip", false),
        ] {
            v["artifact"]["platforms"]["default"]["assetUrl"] = json!(format!(
                "https://github.com/service-lasso/lasso-node/releases/download/{suffix}"
            ));
            let data = serde_json::to_vec(&v).unwrap();
            key.expected_manifest_sha256 = digest(&data);
            assert_eq!(key.verify(&data).is_ok(), allowed);
        }
    }
    #[test]
    fn matches_the_reference_allowlist() {
        let source = include_str!("../../../src/runtime/operator/remote-service-registration.ts");
        let list = source
            .split_once("const APPROVED_RELEASE_REPOSITORIES = new Set([")
            .unwrap()
            .1
            .split_once("]);")
            .unwrap()
            .0;
        let expected: Vec<&str> = list
            .lines()
            .filter_map(|l| l.trim().strip_prefix('"')?.strip_suffix("\","))
            .collect();
        assert_eq!(APPROVED, expected);
    }
}
