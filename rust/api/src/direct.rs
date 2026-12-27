use super::*;

pub fn claimed(target: &str) -> bool {
    let path = target.split('?').next().unwrap_or("");
    path.starts_with("/api/services/") && path.ends_with("/stdin")
}

pub enum Route {
    Write(String),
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
    None
}
pub fn policy(q: &Query) -> Decision {
    match route(&q.method, &q.target) {
        Some(Route::Write(_)) if q.role == Role::Admin => {
            q.response(200, json!({"directInput":true}))
        }
        Some(_) => q.reject(403, "permission_denied"),
        None => q.reject(400, "invalid_request"),
    }
}
