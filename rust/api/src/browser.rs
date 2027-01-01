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
    pub fn with_admin<T>(&self, digest: &[u8; 32], f: impl FnOnce() -> T) -> Option<T> {
        self.with_role(digest, Role::Admin, f)
    }
    pub fn with_role<T>(&self, digest: &[u8; 32], role: Role, f: impl FnOnce() -> T) -> Option<T> {
        let mut entries = self.entries.lock().ok()?;
        entries.retain(|_, (_, until)| *until > Instant::now());
        if entries.get(digest).map(|(role, _)| *role) != Some(role) {
            return None;
        }
        Some(f())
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
    fn admin_admission_serializes_with_revocation() {
        use std::sync::{Arc, mpsc};
        let sessions = Arc::new(Sessions::new(Duration::from_secs(60)));
        let token = sessions.issue(Role::Admin).unwrap();
        let digest = Sha256::digest(token.as_bytes()).into();
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let admitted = Arc::clone(&sessions);
        let worker = std::thread::spawn(move || {
            admitted.with_admin(&digest, || {
                entered_tx.send(()).unwrap();
                release_rx.recv().unwrap();
            })
        });
        entered_rx.recv().unwrap();
        let revoked = Arc::clone(&sessions);
        let (done_tx, done_rx) = mpsc::channel();
        let revoker = std::thread::spawn(move || {
            revoked.revoke(&digest);
            done_tx.send(()).unwrap();
        });
        assert!(done_rx.recv_timeout(Duration::from_millis(50)).is_err());
        release_tx.send(()).unwrap();
        assert_eq!(worker.join().unwrap(), Some(()));
        done_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        revoker.join().unwrap();
        assert_eq!(sessions.with_admin(&digest, || ()), None);
    }
    #[test]
    fn observer_admission_serializes_with_revocation() {
        use std::sync::{Arc, mpsc};
        let sessions = Arc::new(Sessions::new(Duration::from_secs(60)));
        let token = sessions.issue(Role::Observer).unwrap();
        let digest = Sha256::digest(token.as_bytes()).into();
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let admitted = Arc::clone(&sessions);
        let worker = std::thread::spawn(move || {
            admitted.with_role(&digest, Role::Observer, || {
                entered_tx.send(()).unwrap();
                release_rx.recv().unwrap();
            })
        });
        entered_rx.recv().unwrap();
        let revoked = Arc::clone(&sessions);
        let (done_tx, done_rx) = mpsc::channel();
        let revoker = std::thread::spawn(move || {
            revoked.revoke(&digest);
            done_tx.send(()).unwrap();
        });
        assert!(done_rx.recv_timeout(Duration::from_millis(50)).is_err());
        release_tx.send(()).unwrap();
        assert_eq!(worker.join().unwrap(), Some(()));
        done_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        revoker.join().unwrap();
        assert_eq!(sessions.with_role(&digest, Role::Observer, || ()), None);
    }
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
