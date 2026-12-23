//! Both the supervisor and isolated worker classify the same narrow route.
use super::{Query, Role};
pub fn route(q: &Query) -> Option<Option<String>> {
    if q.method == "GET"
        && q.target == "/api/services/meta"
        && matches!(q.role, Role::Admin | Role::Observer)
    {
        return Some(None);
    }
    if q.method != "PATCH" || q.role != Role::Admin {
        return None;
    }
    let id = q
        .target
        .strip_prefix("/api/services/")?
        .strip_suffix("/meta")?;
    (!id.is_empty() && !id.contains('/')).then(|| Some(id.replace("%40", "@")))
}
