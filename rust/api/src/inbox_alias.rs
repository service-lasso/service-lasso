//! Compatibility projections of operator-owned closed Inbox observations.
use serde_json::{Value as V, json};
use std::collections::HashMap;

pub const OPERATOR: &str = "/api/operator/inbox";
pub const ADMIN: &str = "/api/inbox";
pub fn claimed(target: &str) -> bool {
    matches!(target.split('?').next(), Some(OPERATOR | ADMIN))
}
const ENUMS: [(&str, &[&str]); 6] = [
    (
        "filter",
        &[
            "all", "unread", "updates", "system", "workflow", "service", "errors", "hidden",
        ],
    ),
    (
        "type",
        &[
            "system", "workflow", "service", "update", "security", "help", "error",
        ],
    ),
    ("state", &["read", "unread"]),
    ("visibility", &["visible", "hidden"]),
    (
        "severity",
        &["info", "success", "warning", "error", "critical"],
    ),
    (
        "source",
        &[
            "runtime", "service", "workflow", "updater", "broker", "admin-ui", "system",
        ],
    ),
];

pub struct Selection {
    admin: bool,
    args: HashMap<String, String>,
    limit: usize,
    offset: usize,
}
fn js_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}
fn numeric(s: &str) -> Option<f64> {
    let s = s.trim_matches(js_space);
    if s.is_empty() {
        return None;
    }
    for (prefix, base) in [
        ("0x", 16),
        ("0X", 16),
        ("0o", 8),
        ("0O", 8),
        ("0b", 2),
        ("0B", 2),
    ] {
        if let Some(tail) = s.strip_prefix(prefix) {
            if tail.is_empty() {
                return None;
            }
            return tail.chars().try_fold(0.0_f64, |acc, digit| {
                let next = acc * f64::from(base) + f64::from(digit.to_digit(base)?);
                next.is_finite().then_some(next)
            });
        }
    }
    s.parse::<f64>().ok().filter(|n| n.is_finite())
}
pub fn select(target: &str) -> Result<Selection, &'static str> {
    if !claimed(target) {
        return Err("invalid_request");
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut args = HashMap::new();
    for (key, value) in form_urlencoded::parse(query.as_bytes()) {
        args.entry(key.into_owned())
            .or_insert_with(|| value.into_owned());
    }
    let limit = args
        .get("limit")
        .and_then(|s| numeric(s))
        .unwrap_or(50.0)
        .trunc();
    if limit < 1.0 {
        return Err("invalid_request");
    }
    let mut offset = 0usize;
    if let Some(cursor) = args.get("cursor") {
        let raw = cursor.trim_start_matches(js_space);
        for digit in raw
            .strip_prefix('+')
            .unwrap_or(raw)
            .bytes()
            .take_while(u8::is_ascii_digit)
        {
            offset = offset
                .saturating_mul(10)
                .saturating_add((digit - b'0') as usize);
        }
    }
    args.retain(|_, v| !v.is_empty());
    for (key, allowed) in ENUMS {
        if args
            .get(key)
            .is_some_and(|v| !allowed.contains(&v.as_str()))
        {
            return Err("invalid_body");
        }
    }
    Ok(Selection {
        admin: path == ADMIN,
        args,
        limit: limit.min(200.0) as usize,
        offset,
    })
}

impl Selection {
    fn matches(&self, item: &V) -> bool {
        let filter = self.args.get("filter").map(String::as_str).unwrap_or("all");
        if (item["visibility"] == "hidden") != (filter == "hidden") {
            return false;
        }
        let selected = match filter {
            "all" | "hidden" => true,
            "unread" => item["state"] == "unread",
            "updates" => item["type"] == "update",
            "errors" => {
                item["type"] == "error"
                    || matches!(item["severity"].as_str(), Some("error" | "critical"))
            }
            other => item["type"] == other,
        };
        selected
            && ENUMS[1..]
                .iter()
                .all(|(k, _)| self.args.get(*k).is_none_or(|v| item[*k] == v.as_str()))
    }
    /// Input is the validated newest-first native projection, never a request body.
    pub fn project(&self, items: &[V], updated: &str) -> V {
        let matching: Vec<_> = items.iter().filter(|v| self.matches(v)).collect();
        let page: Vec<_> = matching
            .iter()
            .copied()
            .skip(self.offset)
            .take(self.limit)
            .collect();
        if !self.admin {
            let next = self.offset.saturating_add(page.len());
            return json!({"inbox":{"items":page,"pagination":{"limit":self.limit,
                "nextCursor":(next<matching.len()).then(||next.to_string()),"total":matching.len()}}});
        }
        let visible: Vec<_> = items
            .iter()
            .filter(|i| i["visibility"] == "visible")
            .collect();
        let count = |kind: &str| visible.iter().filter(|v| v["type"] == kind).count();
        let messages:Vec<_>=page.iter().map(|v|json!({
            "id":v["id"],"title":v["title"],"summary":v["summary"],"details":null,
            "category":v["type"],"severity":v["severity"],"createdAt":v["createdAt"],
            "read":v["state"]=="read","hidden":v["visibility"]=="hidden","target":null,"actions":[]
        })).collect();
        json!({"inbox":{"messages":messages,"counts":{"total":visible.len(),
            "unread":visible.iter().filter(|v|v["state"]=="unread").count(),
            "updates":count("update"),"system":count("system"),"workflow":count("workflow"),
            "errors":count("error"),"hidden":items.len()-visible.len()},"updatedAt":updated}})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn items() -> Vec<V> {
        vec![
            json!({"id":"x","visibility":"visible","type":"service","state":"unread","severity":"error","source":"service"}),
            json!({"id":"y","visibility":"hidden","type":"error","state":"read","severity":"critical","source":"runtime"}),
            json!({"id":"z","visibility":"visible","type":"update","state":"read","severity":"success","source":"updater"}),
        ]
    }
    #[test]
    fn filters_and_totals_are_independent() {
        for (filter, total) in [
            ("all", 2),
            ("hidden", 1),
            ("errors", 1),
            ("unread", 1),
            ("updates", 1),
            ("service", 1),
            ("workflow", 0),
            ("system", 0),
        ] {
            let result = select(&format!("{ADMIN}?filter={filter}"))
                .unwrap()
                .project(&items(), "stamp");
            let view = &result["inbox"];
            assert_eq!(view["messages"].as_array().unwrap().len(), total);
            assert_eq!(
                view["counts"],
                json!({"total":2,"unread":1,"updates":1,"system":0,"workflow":0,"errors":0,"hidden":1})
            );
        }
    }
    #[test]
    fn query_limits_and_enum_validation() {
        for field in [
            "filter",
            "type",
            "severity",
            "visibility",
            "state",
            "source",
        ] {
            assert_eq!(
                select(&format!("{ADMIN}?{field}=invalid")).err(),
                Some("invalid_body")
            );
        }
        assert!(select("/api/inbox/another").is_err());
        assert!(select("/api/inbox?limit=0.5").is_err());
        let view = |q: &str| {
            select(&format!("{OPERATOR}?{q}"))
                .unwrap()
                .project(&items(), "stamp")["inbox"]
                .clone()
        };
        assert_eq!(
            view("limit=1&limit=0")["pagination"],
            json!({"limit":1,"total":2,"nextCursor":"1"})
        );
        for input in [
            "0x10000000000000000".into(),
            format!("0b1{}", "0".repeat(64)),
        ] {
            assert_eq!(view(&format!("limit={input}"))["pagination"]["limit"], 200);
        }
        for (raw, expected) in [
            ("%EF%BB%BF1", 1),
            ("%C2%851", 50),
            ("0x%2B1", 50),
            ("0x", 50),
        ] {
            assert_eq!(
                view(&format!("limit={raw}"))["pagination"]["limit"],
                expected
            );
        }
        assert_eq!(view("cursor=%EF%BB%BF1")["items"][0]["id"], "z");
        assert_eq!(view("cursor=%C2%851")["items"][0]["id"], "x");
        assert_eq!(view("limit=0x100&cursor=1tail")["items"][0]["id"], "z");
        assert_eq!(view("cursor=999999999999999999999999")["items"], json!([]));
        assert_eq!(view("type=update&severity=error")["items"], json!([]));
        assert_eq!(
            view("filter=hidden&visibility=hidden&state=read&severity=critical&source=runtime")["items"]
                [0]["id"],
            "y"
        );
        assert_eq!(view("visibility=hidden")["items"], json!([]));
    }
}
