//! Event pages are finite Broker JSON, not an open subscription.
use super::Role;
use chrono::DateTime;
use lasso_broker::EventPage;

pub fn route(target: &str) -> bool {
    matches!(
        target.split('?').next(),
        Some(
            "/api/services/%40secretsbroker/operations/events"
                | "/api/services/@secretsbroker/operations/events"
        )
    )
}
pub fn allowed(role: Role) -> bool {
    matches!(role, Role::Admin | Role::Observer)
}
pub fn parse(target: &str) -> Option<EventPage> {
    if !route(target) || target.len() > 4096 {
        return None;
    }
    let query = target.split_once('?').map_or("", |(_, q)| q);
    let mut fields = std::collections::BTreeMap::new();
    for (key, value) in form_urlencoded::parse(query.as_bytes()) {
        if fields
            .insert(key.into_owned(), value.into_owned())
            .is_some()
        {
            return None;
        }
    }
    let time = |key: &str| {
        fields
            .get(key)
            .map(|v| DateTime::parse_from_rfc3339(v))
            .transpose()
            .ok()
    };
    if let (Some(start), Some(end)) = (time("since")?, time("until")?)
        && start > end
    {
        return None;
    }
    EventPage::new(fields)
}
