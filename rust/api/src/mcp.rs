//! Closed read routes on the separate MCP identity. Only implemented tools are advertised.
use super::Query;
use serde_json::{Value as V, json};
use std::sync::LazyLock;
static CONTRACT: LazyLock<V> = LazyLock::new(|| {
    serde_json::from_str(include_str!("mcp-contracts.json")).expect("checked-in MCP descriptor")
});
static GUARDED: LazyLock<V> = LazyLock::new(|| {
    serde_json::from_str(include_str!("mcp-guarded.json")).expect("guarded descriptor")
});
const TOOLS: [&str; 11] = [
    "service_lasso_list_services",
    "service_lasso_get_service",
    "service_lasso_get_health",
    "service_lasso_dependency_status",
    "service_lasso_config_drift",
    "service_lasso_list_routes",
    "service_lasso_secret_metadata",
    "service_lasso_diagnostics_summary",
    "service_lasso_update_status",
    "service_lasso_recovery_status",
    "service_lasso_runtime_status",
];
const RESOURCES: [&str; 7] = [
    "servicelasso://services",
    "servicelasso://health",
    "servicelasso://dependencies",
    "servicelasso://routes",
    "servicelasso://secret-metadata",
    "servicelasso://diagnostics",
    "servicelasso://runtime",
];
const TEMPLATES: [&str; 7] = [
    "servicelasso://services/{serviceId}",
    "servicelasso://services/{serviceId}/health",
    "servicelasso://services/{serviceId}/dependencies",
    "servicelasso://services/{serviceId}/drift",
    "servicelasso://services/{serviceId}/routes",
    "servicelasso://services/{serviceId}/updates",
    "servicelasso://services/{serviceId}/recovery",
];

fn supported(group: &str, key: &str, names: &[&str]) -> V {
    V::Array(
        CONTRACT[group]
            .as_array()
            .unwrap()
            .iter()
            .filter(|t| names.contains(&t[key].as_str().unwrap_or("")))
            .cloned()
            .collect(),
    )
}
fn detail(q: &Query, s: &V) -> V {
    let mut dependents: Vec<_> = q
        .services
        .iter()
        .filter(|item| {
            item["dependencies"]
                .as_array()
                .is_some_and(|v| v.contains(&s["id"]))
        })
        .filter_map(|item| item["id"].as_str())
        .collect();
    dependents.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    let state = &s["lifecycle"];
    json!({"id":s["id"],"name":s["name"],"description":s["description"].as_str().filter(|v|!v.is_empty()),"version":s["version"],"role":s["role"],"enabled":s["enabled"],"lifecycle":{"installed":state["installed"],"configured":state["configured"],"running":state["running"]},"dependencies":s["dependencies"],"dependents":dependents,"providerRequirements":s["providerRequirements"],"ports":s["ports"]})
}
fn payload(q: &Query, name: &str, args: &V) -> Result<V, &'static str> {
    if q.role == super::Role::LogReader {
        return if name == super::mcp_logs::TOOL {
            super::mcp_logs::payload(q, args)
        } else {
            Err("unsupported_tool")
        };
    }
    if q.role == super::Role::AuditReader {
        return if name == super::audit::TOOL {
            super::audit::search(q, args)
        } else {
            Err("unsupported_tool")
        };
    }
    // Every detail includes reverse edges, so a partial graph is not a valid page.
    if [TOOLS[0], TOOLS[1], TOOLS[3]].contains(&name)
        && q.services
            .iter()
            .any(|row| row.get("providerRequirements").is_some_and(V::is_null))
    {
        return Err("invalid_request");
    }
    let Some(obj) = args.as_object() else {
        return Err("invalid_request");
    };
    let mut result = json!({"contractVersion":"service-lasso-mcp.v1","generatedAt":chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true),"safety":{"redacted":true,"mutating":false}});
    if name == TOOLS[10] {
        if !obj.is_empty() {
            return Err("invalid_request");
        }
        let mut degraded = false;
        for row in &q.services {
            degraded |= row["failedLaunch"].as_bool().ok_or("source_unavailable")?;
        }
        result["runtime"] = json!({"version":env!("SERVICE_LASSO_BUILD_VERSION"),"serviceCount":q.services.len(),"status":if degraded{"degraded"}else{"ready"}});
        result["capabilities"] = json!({"services":true,"health":true,"routes":true,"dependencies":true,"redactedLogs":true,"durableAudit":true,"updates":true,"configDrift":true,"recovery":true,"guardedActions":false,"durableOperations":true});
        result["safety"]["omittedSensitiveFields"] = json!([
            "runtime paths",
            "process command lines",
            "environment and config values"
        ]);
    } else if name == TOOLS[8] || name == TOOLS[9] {
        super::history::project(q, args, &mut result, name == TOOLS[9])?;
    } else if name == TOOLS[0] {
        if obj
            .keys()
            .any(|k| !matches!(k.as_str(), "cursor" | "limit"))
        {
            return Err("invalid_request");
        }
        let cursor = match obj.get("cursor") {
            None => 0,
            Some(v) => {
                let s = v.as_str().ok_or("invalid_cursor")?;
                let n = s.parse::<usize>().map_err(|_| "invalid_cursor")?;
                if n.to_string() != s || n > q.services.len() {
                    return Err("invalid_cursor");
                }
                n
            }
        };
        let limit = match obj.get("limit") {
            None => 50,
            Some(v) => v
                .as_u64()
                .filter(|l| (1..=100).contains(l))
                .ok_or("invalid_request")? as usize,
        };
        let end = (cursor + limit).min(q.services.len());
        result["services"] = V::Array(
            q.services[cursor..end]
                .iter()
                .map(|s| detail(q, s))
                .collect(),
        );
        result["pagination"] = json!({"limit":limit,"total":q.services.len(),"nextCursor":(end<q.services.len()).then(||end.to_string())});
        result["safety"]["omittedSensitiveFields"] = json!([
            "manifest and service paths",
            "manifest.env",
            "manifest.globalenv",
            "manifest.broker secret payloads"
        ]);
    } else {
        if obj.keys().any(|k| k != "serviceId") {
            return Err("invalid_request");
        }
        let one = if let Some(id) = obj.get("serviceId") {
            Some(
                q.services
                    .iter()
                    .find(|s| s["id"] == *id)
                    .ok_or("unknown_service")?,
            )
        } else {
            None
        };
        if name == TOOLS[6] || name == TOOLS[7] {
            super::diagnostics::project(q, one, &mut result, name == TOOLS[7])?;
        } else if name == TOOLS[5] {
            let mut rows = vec![];
            for service in q
                .services
                .iter()
                .filter(|s| one.is_none_or(|v| v["id"] == s["id"]))
            {
                let routes = service.get("routes").ok_or("read_unavailable")?;
                rows.push(
                    json!({"serviceId":service["id"],"ports":service["ports"],"routes":routes}),
                );
            }
            result["services"] = V::Array(rows);
            result["safety"]["omittedSensitiveFields"] = json!([
                "route URL credentials, query strings, and fragments",
                "manifest and service paths",
                "raw generated proxy configuration"
            ]);
        } else if name == TOOLS[4] {
            let service = one.ok_or("invalid_request")?;
            let drift = service.get("drift").ok_or("read_unavailable")?;
            result["serviceId"] = service["id"].clone();
            result["checkedAt"] = result["generatedAt"].clone();
            result["configured"] = drift["configured"].clone();
            result["summary"] = drift["summary"].clone();
            result["artifacts"] = drift["artifacts"].clone();
            result["safety"]["omittedSensitiveFields"] = json!([
                "relative and absolute config paths",
                "desired and current hashes, sizes, previews, and values"
            ]);
        } else if name == TOOLS[3] {
            super::dependencies::project(q, one, &mut result);
        } else if name == TOOLS[1] {
            result["service"] = detail(q, one.ok_or("invalid_request")?);
            result["safety"]["omittedSensitiveFields"] = json!([
                "manifest and service paths",
                "environment and config values",
                "process command lines"
            ]);
        } else if name == TOOLS[2] {
            let rows:Vec<_>=q.services.iter().filter(|s|one.is_none_or(|v|v["id"]==s["id"])).map(|s|{
    let state=&s["lifecycle"];
    json!({"serviceId":s["id"],"running":state["running"],"health":{"type":"aggregate","healthy":state["healthy"],"detail":if state["healthy"]==true{"ready"}else{"not ready"},"checks":[]}})
   }).collect();
            let healthy = rows
                .iter()
                .filter(|s| s["health"]["healthy"] == true)
                .count();
            result["summary"] =
                json!({"total":rows.len(),"healthy":healthy,"unhealthy":rows.len()-healthy});
            result["services"] = V::Array(rows);
        } else {
            return Err("unsupported_tool");
        }
    }
    Ok(result)
}
fn resource(q: &Query, uri: &str) -> Result<V, &'static str> {
    if uri == RESOURCES[0] {
        return payload(q, TOOLS[0], &json!({}));
    }
    if uri == RESOURCES[1] {
        return payload(q, TOOLS[2], &json!({}));
    }
    if uri == RESOURCES[2] {
        return payload(q, TOOLS[3], &json!({}));
    }
    if uri == RESOURCES[3] {
        return payload(q, TOOLS[5], &json!({}));
    }
    if uri == RESOURCES[4] {
        return payload(q, TOOLS[6], &json!({}));
    }
    if uri == RESOURCES[5] {
        return payload(q, TOOLS[7], &json!({}));
    }
    if uri == RESOURCES[6] {
        return payload(q, TOOLS[10], &json!({}));
    }
    let rest = uri
        .strip_prefix("servicelasso://services/")
        .ok_or("unsupported_resource")?;
    let (id, name) = if let Some(id) = rest.strip_suffix("/health") {
        (id, TOOLS[2])
    } else if let Some(id) = rest.strip_suffix("/dependencies") {
        (id, TOOLS[3])
    } else if let Some(id) = rest.strip_suffix("/drift") {
        (id, TOOLS[4])
    } else if let Some(id) = rest.strip_suffix("/routes") {
        (id, TOOLS[5])
    } else if let Some(id) = rest.strip_suffix("/updates") {
        (id, TOOLS[8])
    } else if let Some(id) = rest.strip_suffix("/recovery") {
        (id, TOOLS[9])
    } else {
        (rest, TOOLS[1])
    };
    payload(q, name, &json!({"serviceId":id.replace("%40","@")}))
}
/// Describe the union of admitted HTTP profiles, never an authorization grant.
pub fn http_info(profiles: &[super::Role], count: usize) -> V {
    use super::Role;
    let permits = |name: &str| {
        profiles.iter().any(|role| match role {
            Role::McpReader => TOOLS.contains(&name),
            Role::LogReader => name == super::mcp_logs::TOOL,
            Role::AuditReader => name == super::audit::TOOL,
            _ => super::guarded_tool(*role, name),
        })
    };
    let guarded = GUARDED
        .as_array()
        .unwrap()
        .iter()
        .any(|t| permits(t["name"].as_str().unwrap()));
    let tools: Vec<_> = CONTRACT["tools"]
        .as_array()
        .unwrap()
        .iter()
        .chain(GUARDED.as_array().unwrap())
        .filter(|t| permits(t["name"].as_str().unwrap()))
        .collect();
    let reads = profiles.contains(&Role::McpReader);
    let init = &CONTRACT["init"];
    json!({
        "contractVersion":"service-lasso-mcp.v1",
        "protocolVersion":init["protocolVersion"],
        "supportedProtocolVersions":CONTRACT["versions"],
        "sdk":{"packageName":"@modelcontextprotocol/sdk","version":"1.32.1",
            "streamableHttp":"stateless","stdio":"opt-in thin active-runtime adapter"},
        "serverInfo":{"name":init["serverInfo"]["name"],"version":env!("SERVICE_LASSO_BUILD_VERSION")},
        "policy":{"operatingMode":if guarded{"guarded"}else{"read-only"},
            "guardedToolsAvailable":guarded,"durableOperationsAvailable":!profiles.is_empty()},
        "scope":{"mutatingOperations":if guarded{"guarded"}else{"omitted"},
            "tools":if guarded{"read and guarded actions"}else{"read-only"},
            "resources":"read-only","redaction":{"value":"[REDACTED]","rules":[
                "raw manifest env/globalenv values are not returned",
                "runtime log text is pattern-redacted before MCP responses",
                "route URLs strip username, password, query string, and fragment",
                "secret metadata returns refs, assignment, and rotation state only",
                "guarded action output contains allowlisted targets, effects, status, and correlation metadata only",
                "durable operation output contains allowlisted state, progress, targets, timestamps, and safe summaries only"
            ]}},
        "tools":tools,
        "resources":if reads{supported("resources","uri",&RESOURCES)}else{json!([])},
        "resourceTemplates":if reads{supported("templates","uriTemplate",&TEMPLATES)}else{json!([])},
        "runtime":{"serviceCount":count},
    })
}

pub fn respond(q: &Query) -> (u16, V) {
    let b = &q.body;
    let id = &b["id"];
    let failure = |code: i32, message: &str| {
        (
            200,
            json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}}),
        )
    };
    if b["jsonrpc"] != "2.0"
        || !b["method"].is_string()
        || !(id.is_null() || id.is_string() || id.is_i64())
    {
        return failure(-32600, "Invalid JSON-RPC request");
    }
    let p = &b["params"];
    let focused = match q.role {
        super::Role::AuditReader => Some(super::audit::TOOL),
        super::Role::LogReader => Some(super::mcp_logs::TOOL),
        _ => None,
    };
    if matches!(
        q.role,
        super::Role::Lifecycle
            | super::Role::Configuration
            | super::Role::RuntimeAdmin
            | super::Role::Updates
    ) {
        match b["method"].as_str().unwrap() {
            "tools/call" => {
                let name = p["name"].as_str().unwrap_or("");
                if !super::guarded_tool(q.role, name) {
                    return failure(-32602, "Unsupported tool");
                }
                return (200, json!({"guardedTool":name}));
            }
            "tools/list" => {
                let tools: Vec<_> = CONTRACT["tools"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .chain(GUARDED.as_array().unwrap())
                    .filter(|v| super::guarded_tool(q.role, v["name"].as_str().unwrap_or("")))
                    .collect();
                return (
                    200,
                    json!({"id":id,"jsonrpc":"2.0","result":{"tools":tools}}),
                );
            }
            "resources/list" => {
                return (
                    200,
                    json!({"id":id,"jsonrpc":"2.0","result":{"resources":[]}}),
                );
            }
            "resources/templates/list" => {
                return (
                    200,
                    json!({"id":id,"jsonrpc":"2.0","result":{"resourceTemplates":[]}}),
                );
            }
            "resources/read" => return failure(-32000, "Resource unavailable"),
            _ => (),
        }
    }
    let result = match b["method"].as_str().unwrap() {
        "initialize" => {
            let mut init = CONTRACT["init"].clone();
            if CONTRACT["versions"]
                .as_array()
                .unwrap()
                .contains(&p["protocolVersion"])
            {
                init["protocolVersion"] = p["protocolVersion"].clone()
            }
            init
        }
        "notifications/initialized" => return (202, V::Null),
        "ping" => json!({}),
        "tools/list" if let Some(name) = focused => {
            json!({"tools":supported("tools","name",&[name])})
        }
        "resources/list" if focused.is_some() => json!({"resources":[]}),
        "resources/templates/list" if focused.is_some() => json!({"resourceTemplates":[]}),
        "resources/read" if focused.is_some() => return failure(-32000, "Resource unavailable"),
        "tools/list" => json!({"tools":supported("tools","name",&TOOLS)}),
        "resources/list" => json!({"resources":supported("resources","uri",&RESOURCES)}),
        "resources/templates/list" => {
            json!({"resourceTemplates":supported("templates","uriTemplate",&TEMPLATES)})
        }
        "tools/call" => match payload(
            q,
            p["name"].as_str().unwrap_or(""),
            p.get("arguments").unwrap_or(&json!({})),
        ) {
            Ok(v) => {
                json!({"content":[{"type":"text","text":v.to_string()}],"structuredContent":v})
            }
            Err(code) => {
                json!({"isError":true,"content":[{"type":"text","text":json!({"contractVersion":"service-lasso-mcp.v1","error":{"code":code,"message":"Read unavailable"},"safety":{"mutating":false,"redacted":true}}).to_string()}]})
            }
        },
        "resources/read" => {
            let uri = p["uri"].as_str().unwrap_or("");
            match resource(q, uri) {
                Ok(v) => {
                    json!({"contents":[{"uri":uri,"mimeType":"application/json","text":v.to_string()}]})
                }
                Err(_) => return failure(-32000, "Resource unavailable"),
            }
        }
        _ => return failure(-32601, "Unsupported MCP method"),
    };
    (200, json!({"jsonrpc":"2.0","id":id,"result":result}))
}
