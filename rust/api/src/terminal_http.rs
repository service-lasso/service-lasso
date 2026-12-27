//! Closed route policy. Private leases, input and screens never enter Query.
use crate::http;
use crate::{Decision, Query, Role};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value as V, json};
pub const MAX_SEQUENCE: u64 = 9_007_199_254_740_991;
mod output;
pub use output::Output;
mod response;
pub use response::{envelope, failure, normalize};
#[cfg(target_os = "linux")]
pub mod owner;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Metadata,
    Attach,
    Output(u64),
    Preview,
    Enable,
    Input,
    Resize,
    Disable,
    Detach,
}
/// Only a static route template enters worker authorization.
pub fn policy_target(kind: Kind) -> &'static str {
    match kind {
        Kind::Metadata => "/api/operator/v2/services/terminal-owner/terminal",
        Kind::Attach => "/api/operator/v2/services/terminal-owner/terminal/attach",
        Kind::Output(_) => "/api/operator/v2/services/terminal-owner/terminal/output",
        Kind::Preview => "/api/operator/v2/services/terminal-owner/terminal/input/preview",
        Kind::Enable => "/api/operator/v2/services/terminal-owner/terminal/input/enable",
        Kind::Input => "/api/operator/v2/services/terminal-owner/terminal/input",
        Kind::Resize => "/api/operator/v2/services/terminal-owner/terminal/resize",
        Kind::Disable => "/api/operator/v2/services/terminal-owner/terminal/input/disable",
        Kind::Detach => "/api/operator/v2/services/terminal-owner/terminal/detach",
    }
}
pub struct Selection {
    pub service: String,
    pub kind: Kind,
}
pub fn claimed(target: &str) -> bool {
    target
        .split('?')
        .next()
        .and_then(|p| p.strip_prefix("/api/operator/v2/services/"))
        .and_then(|s| s.split_once('/'))
        .is_some_and(|(_, rest)| rest.starts_with("terminal"))
}
pub fn select(method: &str, target: &str) -> Result<Selection, &'static str> {
    let (path, raw) = target.split_once('?').unwrap_or((target, ""));
    let tail = path
        .strip_prefix("/api/operator/v2/services/")
        .ok_or("invalid_request")?;
    let (raw_id, rest) = tail.split_once('/').ok_or("invalid_request")?;
    let service = http::service_id(raw_id).ok_or("invalid_request")?;
    lasso_native::manifest::part(&service).map_err(|_| "invalid_request")?;
    let operation = rest.strip_prefix("terminal").ok_or("invalid_request")?;
    let kind = match (method, operation) {
        ("GET", "") if raw.is_empty() => Kind::Metadata,
        ("GET", "/output") => {
            let mut after = None;
            for (key, value) in form_urlencoded::parse(raw.as_bytes()) {
                if key != "after"
                    || after.is_some()
                    || value.is_empty()
                    || value.len() > 16
                    || !value.bytes().all(|b| b.is_ascii_digit())
                    || (value.len() > 1 && value.starts_with('0'))
                {
                    return Err("invalid_request");
                }
                let n = value.parse::<u64>().map_err(|_| "invalid_request")?;
                if n > MAX_SEQUENCE {
                    return Err("invalid_request");
                }
                after = Some(n);
            }
            Kind::Output(after.unwrap_or(0))
        }
        ("POST", verb) if !target.contains('?') => match verb {
            "/attach" => Kind::Attach,
            "/input/preview" => Kind::Preview,
            "/input/enable" => Kind::Enable,
            "/input" => Kind::Input,
            "/resize" => Kind::Resize,
            "/input/disable" => Kind::Disable,
            "/detach" => Kind::Detach,
            _ => return Err("invalid_request"),
        },
        _ => return Err("invalid_request"),
    };
    Ok(Selection { service, kind })
}
pub fn policy(q: &Query) -> Decision {
    if q.role == Role::Anonymous {
        return q.reject(401, "authentication_required");
    }
    if q.role != Role::Admin {
        return q.reject(403, "permission_denied");
    }
    if !select(&q.method, &q.target).is_ok_and(|route| q.target == policy_target(route.kind))
        || !q.body.is_null()
        || !q.services.is_empty()
        || !q.audit.is_empty()
    {
        return q.reject(400, "invalid_request");
    }
    q.response(200, json!({"terminalRoute": true}))
}
pub struct InputBytes(Vec<u8>);
impl InputBytes {
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
}
impl Drop for InputBytes {
    fn drop(&mut self) {
        self.0.fill(0);
    }
}
pub enum Body {
    Empty,
    Enable {
        plan: String,
        confirmation: String,
        response: String,
    },
    Input(InputBytes),
    Resize(u16, u16),
}
fn fields<'a>(body: &'a V, names: &[&str]) -> Result<&'a serde_json::Map<String, V>, &'static str> {
    let object = body.as_object().ok_or("invalid_request")?;
    if object.len() != names.len() || object.keys().any(|key| !names.contains(&key.as_str())) {
        return Err("invalid_request");
    }
    Ok(object)
}
pub fn body(kind: Kind, value: &V) -> Result<Body, &'static str> {
    match kind {
        Kind::Metadata | Kind::Output(_) => {
            if !value.is_null() {
                return Err("invalid_request");
            }
            Ok(Body::Empty)
        }
        Kind::Enable => {
            let o = fields(value, &["planId", "confirmationId", "confirmationResponse"])?;
            let plan = o["planId"].as_str().ok_or("invalid_request")?;
            let confirmation = o["confirmationId"].as_str().ok_or("invalid_request")?;
            let response = o["confirmationResponse"]
                .as_str()
                .ok_or("invalid_request")?;
            if response.encode_utf16().count() > 128 {
                return Err("invalid_request");
            }
            Ok(Body::Enable {
                plan: plan.into(),
                confirmation: confirmation.into(),
                response: response.into(),
            })
        }
        Kind::Input => {
            let o = fields(value, &["dataBase64"])?;
            let encoded = o["dataBase64"].as_str().ok_or("invalid_request")?;
            if encoded.is_empty() || encoded.len() > 64_000 {
                return Err("invalid_request");
            }
            let decoded = STANDARD.decode(encoded).map_err(|_| "invalid_request")?;
            if decoded.is_empty() || decoded.len() > 48_000 || STANDARD.encode(&decoded) != encoded
            {
                return Err("invalid_request");
            }
            Ok(Body::Input(InputBytes(decoded)))
        }
        Kind::Resize => {
            let o = fields(value, &["rows", "cols"])?;
            let size = |key: &str| {
                o[key]
                    .as_f64()
                    .filter(|n| n.fract() == 0.0 && (1.0..=1000.0).contains(n))
                    .map(|n| n as u16)
                    .ok_or("invalid_request")
            };
            Ok(Body::Resize(size("rows")?, size("cols")?))
        }
        _ => {
            fields(value, &[])?;
            Ok(Body::Empty)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn path(suffix: &str) -> String {
        format!("/api/operator/v2/services/%40demo/terminal{suffix}")
    }
    #[test]
    fn nine_routes_are_closed_and_cursor_is_canonical_safe_integer() {
        for (method, suffix) in [
            ("GET", ""),
            ("GET", "/output"),
            ("POST", "/attach"),
            ("POST", "/input/preview"),
            ("POST", "/input/enable"),
            ("POST", "/input"),
            ("POST", "/resize"),
            ("POST", "/input/disable"),
            ("POST", "/detach"),
        ] {
            assert!(claimed(&path(suffix)));
            assert_eq!(select(method, &path(suffix)).unwrap().service, "@demo");
        }
        for query in [
            "after=00",
            "after=-1",
            "after=1.0",
            "after=9007199254740992",
            "after=0&after=0",
            "after=",
            "other=0",
        ] {
            assert!(select("GET", &path(&format!("/output?{query}"))).is_err());
        }
        assert!(matches!(
            select("GET", &path("/output?after=9007199254740991"))
                .unwrap()
                .kind,
            Kind::Output(MAX_SEQUENCE)
        ));
        for (method, suffix) in [
            ("POST", "/input?"),
            ("PATCH", "/resize"),
            ("GET", "/attach"),
            ("GET", "/extra"),
            ("GET", "?after=0"),
        ] {
            assert!(select(method, &path(suffix)).is_err());
        }
        assert!(select("GET", "/api/operator/v2/services/%2F/terminal").is_err());
    }
    #[test]
    fn input_is_canonical_nonempty_and_48000_only_in_v2() {
        for n in [1, 4096, 4097, 48_000] {
            let bytes = vec![b'x'; n];
            let parsed = body(Kind::Input, &json!({"dataBase64":STANDARD.encode(&bytes)})).unwrap();
            let Body::Input(input) = parsed else {
                panic!("input expected")
            };
            assert_eq!(input.bytes(), bytes);
        }
        for encoded in ["", "eA", "eB==", "eA==\n", "_w=="] {
            assert!(body(Kind::Input, &json!({"dataBase64":encoded})).is_err());
        }
        assert!(
            body(
                Kind::Input,
                &json!({"dataBase64":STANDARD.encode(vec![0;48_001])})
            )
            .is_err()
        );
        assert!(body(Kind::Input, &json!({"dataBase64":"eA==","extra":true})).is_err());
    }
    #[test]
    fn only_exact_empty_confirmation_and_geometry_shapes_are_admitted() {
        assert!(body(Kind::Attach, &json!({})).is_ok());
        assert!(body(Kind::Attach, &V::Null).is_err());
        assert!(body(Kind::Metadata, &json!({})).is_err());
        assert!(
            body(
                Kind::Enable,
                &json!({"planId":"p","confirmationId":"c","confirmationResponse":"r"})
            )
            .is_ok()
        );
        assert!(
            body(
                Kind::Enable,
                &json!({"planId":"p","confirmationResponse":"r"})
            )
            .is_err()
        );
        for value in [json!(0), json!(1001), json!(1.5), json!("24"), json!(true)] {
            assert!(body(Kind::Resize, &json!({"rows":value,"cols":80})).is_err());
        }
        assert!(body(Kind::Resize, &json!({"rows":24.0,"cols":80})).is_ok());
    }
    #[test]
    fn worker_gets_route_authority_only_and_cannot_admit_private_payloads() {
        let mut q: Query = serde_json::from_value(json!({"epoch":1,"revision":1,"request_id":"terminal-policy",
            "role":"Admin","method":"POST","target":policy_target(Kind::Input),"body":null,"services":[],"audit":[],"digest":"d","binding":"b"})).unwrap();
        let target = q.target.clone();
        q.target = path("/input");
        assert_eq!(q.decide().unwrap().status, 400);
        q.target = target;
        let decision = q.decide().unwrap();
        assert_eq!(decision.status, 200);
        assert_eq!(decision.result, json!({"terminalRoute":true}));
        assert!(decision.effect.is_none());
        q.body = json!({"dataBase64":"cHJpdmF0ZQ=="});
        assert_eq!(q.decide().unwrap().status, 400);
        q.body = V::Null;
        q.services = vec![json!({"id":"demo"})];
        assert_eq!(q.decide().unwrap().status, 400);
        q.services.clear();
        q.audit = vec![json!({"input":"private"})];
        assert_eq!(q.decide().unwrap().status, 400);
        q.audit.clear();
        for role in [
            Role::Observer,
            Role::McpReader,
            Role::AuditReader,
            Role::LogReader,
            Role::Lifecycle,
            Role::Configuration,
            Role::RuntimeAdmin,
            Role::Updates,
        ] {
            q.role = role;
            assert_eq!(q.decide().unwrap().status, 403);
        }
        q.role = Role::Anonymous;
        assert_eq!(q.decide().unwrap().status, 401);
    }
}

/// Only credential hashes cross the native actor channel; never a policy query.
#[derive(Clone, Default)]
pub struct Keys {
    viewer: Option<[u8; 32]>,
    controller: Option<[u8; 32]>,
}
impl Keys {
    pub fn viewer(&self) -> Option<[u8; 32]> {
        self.viewer
    }
    pub fn controller(&self) -> Option<[u8; 32]> {
        self.controller
    }
}
fn token_hash(value: Option<&axum::http::HeaderValue>) -> Option<[u8; 32]> {
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use sha2::{Digest, Sha256};
    let raw = value?.to_str().ok()?;
    if raw.len() != 43 {
        return None;
    }
    let mut decoded = URL_SAFE_NO_PAD.decode(raw).ok()?;
    let valid = decoded.len() == 32 && URL_SAFE_NO_PAD.encode(&decoded) == raw;
    decoded.fill(0);
    valid.then(|| Sha256::digest(raw.as_bytes()).into())
}
pub fn transport(
    method: &str,
    target: &str,
    headers: &axum::http::HeaderMap,
    body_len: usize,
) -> Result<Keys, &'static str> {
    let selection = select(method, target)?;
    const VIEWER: &str = "x-service-lasso-terminal-viewer";
    const CONTROLLER: &str = "x-service-lasso-terminal-controller";
    if headers.get_all("host").iter().count() != 1
        || headers.get_all("origin").iter().count() > 1
        || headers.get_all("sec-fetch-site").iter().count() > 1
        || headers
            .get("sec-fetch-site")
            .is_some_and(|v| v != "same-origin" && v != "none")
        || headers.keys().any(|key| {
            let name = key.as_str();
            name == "forwarded"
                || name == "x-real-ip"
                || name.starts_with("x-forwarded-")
                || (name.starts_with("x-service-lasso-")
                    && !["x-service-lasso-admin-token", VIEWER, CONTROLLER].contains(&name))
        })
    {
        return Err("permission_denied");
    }
    let viewer_allowed = !matches!(selection.kind, Kind::Metadata | Kind::Attach);
    let controller_allowed = matches!(selection.kind, Kind::Input | Kind::Resize);
    for (name, allowed) in [(VIEWER, viewer_allowed), (CONTROLLER, controller_allowed)] {
        let count = headers.get_all(name).iter().count();
        if count > 1 || (!allowed && count != 0) {
            return Err("invalid_request");
        }
    }
    if headers.contains_key("idempotency-key") {
        return Err("invalid_request");
    }
    if method == "GET" {
        if body_len != 0
            || headers.contains_key("transfer-encoding")
            || headers.get_all("content-length").iter().count() > 1
            || headers
                .get("content-length")
                .is_some_and(|v| v.to_str().ok().and_then(|s| s.parse::<u64>().ok()) != Some(0))
        {
            return Err("invalid_request");
        }
    } else if headers.get_all("content-type").iter().count() != 1
        || !headers
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| {
                v.split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .eq_ignore_ascii_case("application/json")
            })
    {
        return Err("invalid_request");
    }
    if body_len > 65_536 {
        return Err("limit_exceeded");
    }
    Ok(Keys {
        viewer: token_hash(headers.get(VIEWER)),
        controller: token_hash(headers.get(CONTROLLER)),
    })
}
#[cfg(test)]
mod transport_tests {
    use super::*;
    use axum::http::{HeaderMap, HeaderValue};
    fn headers() -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert("host", HeaderValue::from_static("127.0.0.1:9999"));
        h.insert("content-type", HeaderValue::from_static("application/json"));
        h
    }
    fn target(op: &str) -> String {
        format!("/api/operator/v2/services/demo/terminal{op}")
    }
    #[test]
    fn hashed_credentials_are_route_scoped_and_duplicate_or_proxy_claims_refuse() {
        let token = "A".repeat(43);
        let mut h = headers();
        h.insert("x-service-lasso-terminal-viewer", token.parse().unwrap());
        let parsed = transport("GET", &target("/output"), &h, 0).unwrap();
        assert!(parsed.viewer().is_some());
        assert!(parsed.controller().is_none());
        assert!(transport("GET", &target(""), &h, 0).is_err());
        h.append("x-service-lasso-terminal-viewer", token.parse().unwrap());
        assert!(transport("GET", &target("/output"), &h, 0).is_err());
        for key in [
            "forwarded",
            "x-real-ip",
            "x-forwarded-for",
            "x-service-lasso-actor",
        ] {
            let mut h = headers();
            h.insert(key, HeaderValue::from_static("foreign"));
            assert!(transport("POST", &target("/attach"), &h, 2).is_err());
        }
    }
    #[test]
    fn body_and_credential_shapes_never_create_an_implicit_grant() {
        let mut h = headers();
        assert!(
            transport("POST", &target("/input"), &h, 2)
                .unwrap()
                .viewer()
                .is_none()
        );
        h.insert(
            "x-service-lasso-terminal-viewer",
            HeaderValue::from_static("invalid"),
        );
        assert!(
            transport("POST", &target("/input"), &h, 2)
                .unwrap()
                .viewer()
                .is_none()
        );
        assert!(transport("GET", &target("/output"), &h, 1).is_err());
        h.insert("transfer-encoding", HeaderValue::from_static("chunked"));
        assert!(transport("GET", &target("/output"), &h, 0).is_err());
        assert!(transport("POST", &target("/input"), &headers(), 65_537).is_err());
        let mut h = headers();
        h.insert("idempotency-key", HeaderValue::from_static("never-replay"));
        assert!(transport("POST", &target("/attach"), &h, 2).is_err());
    }
}
