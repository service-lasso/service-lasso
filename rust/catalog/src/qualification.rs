//! Explicitly authorized metadata for cold operator qualification. The client
//! carrying this header exists for exactly one tag lookup, never an asset.
use super::*;
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue};

fn route(s: &Selection) -> Result<String> {
    if !matches!(
        (s.service_id.as_str(), s.repo.as_str()),
        ("@cli", "service-lasso/service-lasso-cli") | ("@tui", "service-lasso/service-lasso-tui")
    ) || s.tag != s.version
        || s.tag.is_empty()
        || s.tag.len() > 128
        || s.tag.starts_with('.')
        || !s
            .tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
        || !s
            .sha256
            .as_deref()
            .is_some_and(|p| p.len() == 64 && p.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err(invalid("unapproved operator metadata selection"));
    }
    Ok(format!(
        "https://api.github.com/repos/{}/releases/tags/{}",
        s.repo, s.tag
    ))
}
fn headers(token: &str) -> Result<HeaderMap> {
    if token.is_empty() || token.len() > 4096 || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(invalid("invalid qualification credential"));
    }
    let mut value = HeaderValue::from_str(&format!("Bearer {token}"))
        .map_err(|_| invalid("invalid qualification credential"))?;
    value.set_sensitive(true);
    let mut headers = HeaderMap::new();
    headers.insert(AUTHORIZATION, value);
    Ok(headers)
}
pub(super) fn metadata(s: &Selection, url: &str, token: &str) -> Result<Vec<u8>> {
    if url != route(s)? {
        return Err(invalid("incorrect metadata route"));
    }
    transport::Transport::operator_metadata(url, headers(token)?)
}
impl Installer {
    /// Cold acquisition only. This does not consult environment credentials,
    /// change normal acquisition, or authorize unpinned and third-party sources.
    pub fn qualify_operator(&self, s: &Selection, approved: bool, token: &str) -> Result<Receipt> {
        route(s)?;
        headers(token)?;
        self.acquire_inner(s, approved, false, Acquisition::Qualification(token))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_exact_pinned_public_operator_tag_routes_receive_sensitive_headers() {
        let catalog =
            Catalog::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../services")).unwrap();
        for id in ["@cli", "@tui"] {
            let m = catalog.entries.iter().find(|m| m["id"] == id).unwrap();
            let s = resolve(m, &Host::current()).unwrap();
            let exact = route(&s).unwrap();
            for bad in [
                exact.replace("https:", "http:"),
                exact.replace("api.github.com", "api.github.com.invalid"),
                exact.replace("api.github.com", "user@api.github.com"),
                format!("{exact}?extra"),
                format!("{exact}#fragment"),
                format!("{exact}/asset"),
                exact.replace("tags/", "download/"),
            ] {
                assert!(metadata(&s, &bad, "unused-fixture").is_err());
            }
            for tag in [
                "..",
                "../other",
                "release/asset",
                "release%2fother",
                "x?token",
                "x#bad",
                "",
            ] {
                let mut changed = s.clone();
                changed.tag = tag.into();
                changed.version = tag.into();
                assert!(route(&changed).is_err());
            }
            let mut changed = s.clone();
            changed.repo.push_str("-other");
            assert!(route(&changed).is_err());
            changed = s.clone();
            changed.sha256 = None;
            assert!(route(&changed).is_err());
            changed = s.clone();
            changed.service_id = "another".into();
            assert!(route(&changed).is_err());
        }
        let header = headers("private-fixture").unwrap();
        assert!(header[AUTHORIZATION].is_sensitive());
        assert!(!format!("{header:?}").contains("private-fixture"));
        for bad in ["", "has space", "fixture\nextra"] {
            assert!(headers(bad).is_err());
        }
    }
}
