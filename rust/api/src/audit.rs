//! Read-only projection of the native runtime's bounded durable lifecycle receipts.
//! No receipt key, arbitrary payload, filesystem path or asserted chain validation.
use super::{Query, V, json};
use chrono::{DateTime, SecondsFormat, Utc};
pub const TOOL: &str = "service_lasso_audit_search";
const BAD: &str = "invalid_request";
const UNAVAILABLE: &str = "source_unavailable";
fn time(value: &V) -> Result<DateTime<Utc>, &'static str> {
    DateTime::parse_from_rfc3339(value.as_str().ok_or(BAD)?)
        .map(|d| d.with_timezone(&Utc))
        .map_err(|_| BAD)
}
pub fn search(q: &Query, args: &V) -> Result<V, &'static str> {
    let fields = args.as_object().ok_or(BAD)?;
    for (k, v) in fields {
        match k.as_str() {
            "limit" | "cursor" => (),
            "since" | "until" => {
                time(v)?;
            }
            "outcome" if v == "success" || v == "failure" => (),
            "serviceId" | "actor" | "action" | "source" | "query"
                if v.as_str()
                    .is_some_and(|s| s.len() <= 256 && !s.chars().any(char::is_control)) => {}
            _ => return Err(BAD),
        }
    }
    if let Some(service) = fields.get("serviceId")
        && !q.services.iter().any(|s| s["id"] == *service)
    {
        return Err("unknown_service");
    }
    let limit = match fields.get("limit") {
        None => 50,
        Some(n) => n.as_u64().filter(|n| (1..=100).contains(n)).ok_or(BAD)? as usize,
    };
    let cursor = match fields.get("cursor") {
        None => 0,
        Some(v) => {
            let s = v.as_str().ok_or("invalid_cursor")?;
            s.parse::<usize>()
                .ok()
                .filter(|n| n.to_string() == s)
                .ok_or("invalid_cursor")?
        }
    };
    let since = fields.get("since").map(time).transpose()?;
    let until = fields.get("until").map(time).transpose()?;
    if matches!((since,until),(Some(a),Some(b)) if a>b) {
        return Err(BAD);
    }
    let needle = args["query"].as_str().unwrap_or("").to_lowercase();
    let mut events = Vec::new();
    for row in &q.audit {
        let stamp = time(&row["at"]).map_err(|_| UNAVAILABLE)?;
        let rev = row["revision"].as_u64().ok_or(UNAVAILABLE)?;
        let action = row["action"]
            .as_str()
            .filter(|a| {
                matches!(
                    *a,
                    "start" | "stop" | "restart" | "install" | "update" | "configure"
                )
            })
            .ok_or(UNAVAILABLE)?;
        let service = row["serviceId"]
            .as_str()
            .filter(|s| {
                !s.is_empty()
                    && s.len() <= 256
                    && s.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"@._-".contains(&c))
            })
            .ok_or(UNAVAILABLE)?;
        let ok = row["ok"].as_bool().ok_or(UNAVAILABLE)?;
        let outcome = if ok { "success" } else { "failure" };
        let id = format!("native-effect-{rev}");
        let event = json!({"id":id,"timestamp":stamp.to_rfc3339_opts(SecondsFormat::Millis,true),"source":"native-runtime","action":action,"actor":"native-owner","subject":service,"serviceId":service,"method":null,"routeTemplate":null,"outcome":outcome,"statusCode":if ok{200}else{409},"summary":format!("{action} {outcome}"),"reason":null,"correlationId":id,"relatedRevisionId":rev.to_string(),"chainStatus":if row["verified"]==true {"verified"}else{"unavailable"}});
        if since.is_some_and(|start| stamp < start)
            || until.is_some_and(|end| stamp > end)
            || ["serviceId", "actor", "action", "outcome", "source"]
                .iter()
                .any(|k| fields.get(*k).is_some_and(|v| *v != event[*k]))
        {
            continue;
        }
        let text = [
            "id",
            "source",
            "action",
            "actor",
            "subject",
            "serviceId",
            "summary",
            "relatedRevisionId",
        ]
        .iter()
        .filter_map(|k| event[*k].as_str())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
        if text.contains(&needle) {
            events.push((stamp, rev, event));
        }
    }
    events.sort_by_key(|(at, rev, _)| std::cmp::Reverse((*at, *rev)));
    let total = events.len();
    if cursor > total {
        return Err("invalid_cursor");
    }
    let page: Vec<_> = events
        .into_iter()
        .skip(cursor)
        .take(limit)
        .map(|(_, _, event)| event)
        .collect();
    let next = cursor + page.len();
    Ok(
        json!({"contractVersion":"service-lasso-mcp.v1","generatedAt":Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true),"chainStatus":if !q.audit.is_empty() && q.audit.iter().all(|row|row["verified"]==true) {"verified"}else{"unavailable"},"events":page,"pagination":{"limit":limit,"total":total,"nextCursor":(next<total).then(||next.to_string())},"safety":{"redacted":true,"mutating":false,"omittedSensitiveFields":["receipt keys","process arguments","service paths"]}}),
    )
}
