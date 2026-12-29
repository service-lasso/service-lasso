//! Shape and settlement checks only. Credentials remain under the existing peer.
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as URL};
use serde_json::Value;
use std::{fs, io::ErrorKind, path::Path};

fn encoded(value: &Value, len: usize) -> bool {
    value.as_str().is_some_and(|text| {
        text.len() == (len * 8).div_ceil(6)
            && URL
                .decode(text)
                .is_ok_and(|bytes| bytes.len() == len && URL.encode(bytes) == text)
    })
}
fn settled(value: &Value) -> bool {
    value.as_object().is_some_and(|map| map.len() == 8)
        && value["version"].as_u64() == Some(1)
        && value["credentialsAcknowledged"] == true
        && value["forceSso"].is_boolean()
        && value["seededAt"].as_str().is_some_and(|s| {
            s.len() == 24
                && chrono::DateTime::parse_from_rfc3339(s).is_ok_and(|stamp| {
                    stamp.timestamp_subsec_nanos() < 1_000_000_000
                        && stamp.to_rfc3339_opts(chrono::SecondsFormat::Millis, true) == s
                })
        })
        && encoded(&value["tokenSalt"], 16)
        && encoded(&value["passwordSalt"], 16)
        && value["tokenSalt"] != value["passwordSalt"]
        && encoded(&value["tokenHash"], 32)
        && encoded(&value["passwordHash"], 32)
}
pub(super) fn check(root: &Path, value: &Value) -> Result<()> {
    ensure!(settled(value), "unsupported previous profile");
    // The caller already checked the containing directories and the selected file.
    let directory = root.join("workspace/.service-lasso");
    for sibling in [
        "local-operator-first-run.json",
        "local-operator-auth.pending",
    ] {
        ensure!(
            matches!(fs::symlink_metadata(directory.join(sibling)),Err(e) if e.kind()==ErrorKind::NotFound),
            "unsettled previous profile"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn closed_previous_shape() {
        let original = json!({"version":1,"credentialsAcknowledged":true,"forceSso":false,
            "seededAt":"2026-12-27T01:02:03.004Z","tokenSalt":URL.encode([0;16]),
            "passwordSalt":URL.encode([1;16]),"tokenHash":URL.encode([2;32]),"passwordHash":URL.encode([3;32])});
        assert!(settled(&original));
        for key in original.as_object().unwrap().keys() {
            let mut row = original.clone();
            row.as_object_mut().unwrap().remove(key);
            assert!(!settled(&row));
        }
        for (key, bad) in [
            ("unknown", json!(false)),
            ("credentialsAcknowledged", json!(false)),
            ("forceSso", json!(0)),
            ("seededAt", json!("2026-02-29T01:02:03.004Z")),
            ("seededAt", json!("2026-12-27T01:02:60.004Z")),
            ("tokenHash", json!(URL.encode([0; 31]))),
            ("tokenSalt", json!("AAAAAAAAAAAAAAAAAAAAAB")),
            ("passwordSalt", original["tokenSalt"].clone()),
            ("passwordHash", json!("x".repeat(44))),
        ] {
            let mut row = original.clone();
            row[key] = bad;
            assert!(!settled(&row));
        }
        let mut forced = original;
        forced["forceSso"] = json!(true);
        assert!(settled(&forced));
    }
}
