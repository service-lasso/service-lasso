//! Closed terminal errors, including handler and extractor denials.
use axum::{
    body::{Body, to_bytes},
    http::{StatusCode, header},
    response::Response,
};
use chrono::{SecondsFormat, Utc};
use serde_json::{Value, json};
pub fn envelope(request: &str, data: Value) -> Value {
    json!({"contractVersion":"service-lasso-operator.v2","requestId":request,
        "generatedAt":Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true),"data":data})
}
fn policy(status: u16, code: &str) -> (u16, &'static str, &'static str) {
    match (status, code) {
        (400, "duplicate_key") => (400, "duplicate_key", "never"),
        (400, "invalid_utf8") => (400, "invalid_utf8", "never"),
        (409, "confirmation_required") => (409, "confirmation_required", "new_preview"),
        (409, "confirmation_expired") => (409, "confirmation_expired", "new_preview"),
        (409, "binding_stale") => (409, "binding_stale", "new_preview"),
        (422, "unsupported_capability") => (422, "unsupported_capability", "never"),
        (422, "dependency_blocked") | (409, _) => (422, "dependency_blocked", "new_preview"),
        (429, _) => (429, "limit_exceeded", "read_retry"),
        (413, _) | (400, "limit_exceeded") => (400, "limit_exceeded", "never"),
        (400 | 405 | 415, _) => (400, "invalid_request", "never"),
        (401, _) => (401, "authentication_required", "never"),
        (403, _) => (403, "permission_denied", "never"),
        (404, _) => (404, "not_found", "never"),
        (422, _) => (422, "dependency_blocked", "new_preview"),
        _ => (503, "source_unavailable", "read_retry"),
    }
}
pub fn failure(request: &str, status: u16, code: &str) -> (u16, Value) {
    let (status, code, retryability) = policy(status, code);
    (
        status,
        json!({"contractVersion":"service-lasso-operator.v2","requestId":request,
        "generatedAt":Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true),
        "error":{"code":code,"messageKey":format!("operator.error.{code}"),"retryability":retryability,"fieldErrors":[]}}),
    )
}
/// Applied outside the extractor limit, only to claimed terminal routes.
pub async fn normalize(response: Response) -> Response {
    if response.status() == StatusCode::OK {
        return response;
    }
    let (mut parts, body) = response.into_parts();
    let value = to_bytes(body, 96 * 1024)
        .await
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
    let code = value
        .as_ref()
        .and_then(|v| v["error"]["code"].as_str().or_else(|| v["error"].as_str()))
        .unwrap_or("");
    let mut bytes = [0; 16];
    let (status, value) = if getrandom::fill(&mut bytes).is_ok() {
        failure(
            &format!("{:032x}", u128::from_be_bytes(bytes)),
            parts.status.as_u16(),
            code,
        )
    } else {
        failure("terminal-error", 503, "source_unavailable")
    };
    parts.status = StatusCode::from_u16(status).unwrap();
    parts.headers.remove(header::CONTENT_LENGTH);
    parts
        .headers
        .insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
    Response::from_parts(parts, Body::from(serde_json::to_vec(&value).unwrap()))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn early_denials_are_closed_bounded_and_never_reflect_raw_details() {
        for (status, code, expected) in [
            (413, "private-parser-detail", 400),
            (403, "invalid_origin", 403),
            (409, "operation_busy", 422),
            (503, "private-owner-detail", 503),
        ] {
            let response = Response::builder()
                .status(status)
                .header("cache-control", "no-store")
                .body(Body::from(json!({"error":code}).to_string()))
                .unwrap();
            let response = normalize(response).await;
            assert_eq!(response.status().as_u16(), expected);
            assert_eq!(response.headers()["cache-control"], "no-store");
            let bytes = to_bytes(response.into_body(), 96 * 1024).await.unwrap();
            let value: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(value["contractVersion"], "service-lasso-operator.v2");
            assert!(!String::from_utf8_lossy(&bytes).contains(code));
            assert_eq!(value.as_object().unwrap().len(), 4);
            assert_eq!(value["error"].as_object().unwrap().len(), 4);
        }
    }
}
