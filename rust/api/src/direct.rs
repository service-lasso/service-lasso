use super::*;

pub fn claimed(target: &str) -> bool {
    let path = target.split('?').next().unwrap_or("");
    path == "/api/services/log-info"
        || (path.starts_with("/api/services/") && path.ends_with("/stdin"))
}

pub enum Route {
    Write(String),
    Info(String, String),
}
pub fn route(method: &str, target: &str) -> Option<Route> {
    if method == "POST" {
        let id = target
            .strip_prefix("/api/services/")?
            .strip_suffix("/stdin")?
            .replace("%40", "@");
        return (!id.contains('/') && !id.contains('?') && !id.is_empty())
            .then_some(Route::Write(id));
    }
    if method != "GET" {
        return None;
    }
    let parts = target.strip_prefix("/api/services/log-info?")?;
    let (mut service, mut stream) = (None, None);
    for (k, v) in form_urlencoded::parse(parts.as_bytes()) {
        match k.as_ref() {
            "service" if service.is_none() && !v.is_empty() => service = Some(v.into_owned()),
            "type" if stream.is_none() && matches!(v.as_ref(), "default" | "stdout" | "stderr") => {
                stream = Some(v.into_owned())
            }
            _ => return None,
        }
    }
    Some(Route::Info(
        service?,
        stream.unwrap_or_else(|| "default".into()),
    ))
}
pub fn policy(q: &Query) -> Decision {
    match route(&q.method, &q.target) {
        Some(Route::Write(_)) if q.role == Role::Admin => {
            q.response(200, json!({"directInput":true}))
        }
        Some(Route::Info(_, _)) if matches!(q.role, Role::Admin | Role::Observer) => {
            q.response(200, json!({"inputInfo":true}))
        }
        Some(_) => q.reject(403, "permission_denied"),
        None => q.reject(400, "invalid_request"),
    }
}
