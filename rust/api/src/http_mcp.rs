//! Stateless MCP HTTP method negotiation precedes application dispatch.
use super::{Json, Method, Response, Role, json};
use axum::response::IntoResponse;
#[derive(Clone, Copy)]
pub(super) enum Mode {
    Scoped,
    ReadOnly,
    Disabled,
    Invalid,
}
// Match the reference ECMAScript String.trim on both transports.
pub(super) fn normalized(raw: &str) -> &str {
    raw.trim_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
}
impl Mode {
    pub(super) fn configured() -> Self {
        match std::env::var("SERVICE_LASSO_MCP_MODE") {
            Err(std::env::VarError::NotPresent) => Self::Scoped,
            Ok(s) if normalized(&s).eq_ignore_ascii_case("guarded") => Self::Scoped,
            Ok(s) if normalized(&s).eq_ignore_ascii_case("disabled") => Self::Disabled,
            Ok(s)
                if normalized(&s).is_empty()
                    || normalized(&s).eq_ignore_ascii_case("read-only") =>
            {
                Self::ReadOnly
            }
            _ => Self::Invalid,
        }
    }
    pub(super) fn unavailable(self) -> Option<Response> {
        let policy = |status: StatusCode, code: &str| {
            (
                status,
                Json(json!({"error":code,"statusCode":status.as_u16()})),
            )
                .into_response()
        };
        use axum::http::StatusCode;
        match self {
            Self::Disabled => Some(policy(StatusCode::NOT_FOUND, "mcp_disabled")),
            Self::Invalid => Some(policy(StatusCode::SERVICE_UNAVAILABLE, "invalid_mcp_mode")),
            _ => None,
        }
    }
    pub(super) fn early(self, method: &Method) -> Option<Response> {
        use axum::http::StatusCode;
        if let Some(reply) = self.unavailable() {
            return Some(reply);
        }
        if !matches!(*method, Method::GET | Method::DELETE) {
            return None;
        }
        Some((StatusCode::METHOD_NOT_ALLOWED,[("allow","POST")],Json(json!({
    "error":"method_not_allowed","message":"Use POST /api/mcp for MCP Streamable HTTP requests. Use GET /api/mcp/info for discovery metadata.","statusCode":405
  }))).into_response())
    }
    pub(super) fn permits(self, role: Role) -> bool {
        match self {
            Self::ReadOnly => matches!(role, Role::McpReader | Role::LogReader | Role::AuditReader),
            Self::Scoped => true,
            _ => false,
        }
    }
}
