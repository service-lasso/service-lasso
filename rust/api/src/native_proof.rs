//! Server possession of the existing API credential; never another authority.
use lasso_state::NativeInstance;
use ring::hmac;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
pub const PATH: &str = "/api/runtime/native-proof";
pub type Slot = Arc<Mutex<Option<NativeInstance>>>;
pub fn reply(
    method: &str,
    target: &str,
    body: &[u8],
    has_credential: bool,
    current: Option<NativeInstance>,
    admin: &[u8; 32],
    observer: &[u8; 32],
) -> (u16, Value) {
    let invalid = || (400, json!({"error":"invalid_native_proof"}));
    if method != "GET" || !body.is_empty() || has_credential {
        return invalid();
    }
    let Some(query) = target.strip_prefix("/api/runtime/native-proof?nonce=") else {
        return invalid();
    };
    let Some((nonce, role)) = query.split_once("&role=") else {
        return invalid();
    };
    let Some(current) = current else {
        return (503, json!({"error":"native_binding_unavailable"}));
    };
    let Ok(message) = lasso_state::native_possession_message(&current, role, nonce) else {
        return invalid();
    };
    let key = match role {
        "admin" => admin,
        "observer" => observer,
        _ => return invalid(),
    };
    let proof = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), &message)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    (
        200,
        json!({"protocol":1,"binding":current,"nonce":nonce,"role":role,"proof":proof}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proof_binds_existing_key_role_nonce_and_native_instance() {
        let record = NativeInstance {
            schema_version: 1,
            artifact_tag: None,
            workspace_id: "a".repeat(64),
            services_id: "b".repeat(64),
            instance_id: format!("native-owner-{}", "c".repeat(32)),
            api: "http://127.0.0.1:12345".into(),
        };
        let nonce = "d".repeat(64);
        let target = format!("{PATH}?nonce={nonce}&role=admin");
        let (status, value) = reply(
            "GET",
            &target,
            &[],
            false,
            Some(record.clone()),
            &[1; 32],
            &[2; 32],
        );
        assert_eq!(status, 200);
        assert_eq!(value["binding"], serde_json::to_value(&record).unwrap());
        let proof = value["proof"].as_str().unwrap();
        let signature = (0..proof.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&proof[i..i + 2], 16).unwrap())
            .collect::<Vec<_>>();
        let message = lasso_state::native_possession_message(&record, "admin", &nonce).unwrap();
        assert!(
            hmac::verify(
                &hmac::Key::new(hmac::HMAC_SHA256, &[1; 32]),
                &message,
                &signature
            )
            .is_ok()
        );
        assert!(
            hmac::verify(
                &hmac::Key::new(hmac::HMAC_SHA256, &[2; 32]),
                &message,
                &signature
            )
            .is_err()
        );
        let other = lasso_state::native_possession_message(&record, "observer", &nonce).unwrap();
        assert!(
            hmac::verify(
                &hmac::Key::new(hmac::HMAC_SHA256, &[1; 32]),
                &other,
                &signature
            )
            .is_err()
        );
        for bad in [
            format!("{PATH}?nonce={nonce}&role=other"),
            format!("{target}&extra=1"),
            format!("{PATH}?nonce=bad&role=admin"),
        ] {
            assert_ne!(
                reply(
                    "GET",
                    &bad,
                    &[],
                    false,
                    Some(record.clone()),
                    &[1; 32],
                    &[2; 32]
                )
                .0,
                200
            );
        }
        assert_ne!(
            reply(
                "GET",
                &target,
                &[],
                true,
                Some(record.clone()),
                &[1; 32],
                &[2; 32]
            )
            .0,
            200
        );
        assert_ne!(
            reply(
                "POST",
                &target,
                &[],
                false,
                Some(record),
                &[1; 32],
                &[2; 32]
            )
            .0,
            200
        );
    }
}
