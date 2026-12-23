//! Shared selector parsing. Only the supervisor reads private process output.
use serde_json::{Value as V, json};
pub const TOOL: &str = "service_lasso_logs_summary";

pub struct Selection<'a> {
    pub service: &'a str,
    pub cursor: Option<usize>,
    pub limit: usize,
}
pub fn select(args: &V) -> Result<Selection<'_>, &'static str> {
    let invalid = "invalid_request";
    if args
        .as_object()
        .ok_or(invalid)?
        .keys()
        .any(|k| !matches!(k.as_str(), "serviceId" | "cursor" | "limit"))
    {
        return Err(invalid);
    }
    let service = args["serviceId"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(invalid)?;
    let limit = match args.get("limit") {
        None => 20,
        Some(n) => n.as_u64().filter(|n| (1..=50).contains(n)).ok_or(invalid)? as usize,
    };
    let cursor = match args.get("cursor") {
        None => None,
        Some(v) => {
            let s = v.as_str().ok_or("invalid_cursor")?;
            Some(
                s.parse::<usize>()
                    .ok()
                    .filter(|n| n.to_string() == s)
                    .ok_or("invalid_cursor")?,
            )
        }
    };
    Ok(Selection {
        service,
        cursor,
        limit,
    })
}
pub fn payload(q: &super::Query, args: &V) -> Result<V, &'static str> {
    let selection = select(args)?;
    let service = q
        .services
        .iter()
        .find(|s| s["id"] == selection.service)
        .ok_or("unknown_service")?;
    let log = service.get("log").ok_or("source_unavailable")?;
    if log.is_null() {
        return Err("invalid_cursor");
    }
    Ok(
        json!({"contractVersion":"service-lasso-mcp.v1","generatedAt":chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true),"serviceId":selection.service,"log":log,
        "safety":{"redacted":true,"mutating":false,"omittedSensitiveFields":["log.path","log.source.path","raw secret-like log text"]}}),
    )
}
