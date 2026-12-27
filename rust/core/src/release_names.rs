//! Report-name projection only. URL parsing grants no network or artifact authority.
use super::release_projection::host_basename;
use anyhow::{Result, ensure};
fn trim(value: &str) -> &str {
    value.trim_matches(|c: char| c == '\u{feff}' || c.is_whitespace() && c != '\u{85}')
}
pub fn report_name(explicit: Option<&str>, location: Option<&str>) -> Result<Option<String>> {
    ensure!(
        [explicit, location]
            .into_iter()
            .flatten()
            .all(|s| s.len() <= 4096),
        "release name input limit"
    );
    if let Some(name) = explicit.map(trim).filter(|s| !s.is_empty()) {
        return Ok(Some(name.into()));
    }
    let Some(location) = location.filter(|s| !trim(s).is_empty()) else {
        return Ok(None);
    };
    let name = match url::Url::parse(location) {
        Ok(parsed) => host_basename(parsed.path()).to_owned(),
        Err(_) => host_basename(location).to_owned(),
    };
    ensure!(name.len() <= 4096, "release name output limit");
    Ok((!name.is_empty()).then_some(name))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_name_priority_and_encoded_path_are_metadata_only() {
        assert_eq!(
            report_name(
                Some(" \u{feff}named.zip\u{feff}"),
                Some("https://example.invalid/other")
            )
            .unwrap(),
            Some("named.zip".into())
        );
        assert_eq!(
            report_name(
                None,
                Some("https://example.invalid/dir/payload%20x.zip?private=not-reflected#fragment")
            )
            .unwrap(),
            Some("payload%20x.zip".into())
        );
        assert_eq!(
            report_name(None, Some("relative/path.zip?query")).unwrap(),
            Some("path.zip?query".into())
        );
        assert_eq!(
            report_name(None, Some("https://example.invalid/")).unwrap(),
            None
        );
        assert_eq!(report_name(None, Some("\u{feff} ")).unwrap(), None);
    }
    #[test]
    fn finite_limits_precede_url_parsing_and_bound_escaped_output() {
        assert!(report_name(None, Some(&"x".repeat(4097))).is_err());
        let long = format!("https://example.invalid/{}", "é".repeat(1500));
        assert!(long.len() < 4096);
        assert!(report_name(None, Some(&long)).is_err());
    }
}
