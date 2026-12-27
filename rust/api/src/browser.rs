//! Loopback local-token browser sessions. No cookies, provider identity or raw
//! credential is persisted or passed to the policy child.
use lasso_api::Role;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

pub struct Sessions {
    entries: Mutex<HashMap<[u8; 32], (Role, Instant)>>,
    ttl: Duration,
}
impl Sessions {
    pub fn new(ttl: Duration) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            ttl,
        }
    }
    pub fn issue(&self, role: Role) -> Option<String> {
        let mut entries = self.entries.lock().ok()?;
        entries.retain(|_, (_, until)| *until > Instant::now());
        if entries.len() >= 64 {
            return None;
        }
        let mut bytes = [0; 32];
        getrandom::fill(&mut bytes).ok()?;
        let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        entries.insert(
            Sha256::digest(token.as_bytes()).into(),
            (role, Instant::now() + self.ttl),
        );
        Some(token)
    }
    pub fn role(&self, digest: &[u8; 32]) -> Option<Role> {
        let mut entries = self.entries.lock().ok()?;
        entries.retain(|_, (_, until)| *until > Instant::now());
        entries.get(digest).map(|(role, _)| *role)
    }
    /// Resolve a supervisor-only binding without exposing session digests to the worker.
    pub fn any_active(&self, role: Role, matches: impl Fn(&[u8; 32]) -> bool) -> bool {
        let Ok(mut entries) = self.entries.lock() else {
            return false;
        };
        entries.retain(|_, (_, until)| *until > Instant::now());
        entries
            .iter()
            .any(|(actor, (r, _))| *r == role && matches(actor))
    }
    pub fn revoke(&self, digest: &[u8; 32]) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.remove(digest);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_expiring_revocable_roles() {
        let sessions = Sessions::new(Duration::from_secs(43200));
        let token = sessions.issue(Role::Observer).unwrap();
        let digest = Sha256::digest(token.as_bytes()).into();
        assert_eq!(sessions.role(&digest), Some(Role::Observer));
        sessions.revoke(&digest);
        assert_eq!(sessions.role(&digest), None);
        for _ in 0..64 {
            assert!(sessions.issue(Role::Admin).is_some());
        }
        assert!(sessions.issue(Role::Admin).is_none());
        let expired = Sessions::new(Duration::ZERO);
        let token = expired.issue(Role::Admin).unwrap();
        assert_eq!(expired.role(&Sha256::digest(token.as_bytes()).into()), None);
    }
}
