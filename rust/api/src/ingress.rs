//! Explicit, read-only ServiceAdmin ingress. Never infer identity from loopback.
use anyhow::{Result, ensure};
use axum::http::HeaderMap;
use ring::signature::{ED25519, UnparsedPublicKey};
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Default)]
struct Replay {
    high_water: u64,
    entries: HashMap<[u8; 16], u64>,
}
pub struct Viewer {
    key: [u8; 32],
    workspace: String,
    pub challenge: String,
    seen: Mutex<Replay>,
}
fn hex<const N: usize>(v: &str) -> Option<[u8; N]> {
    if v.len() != 2 * N
        || !v
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    {
        return None;
    }
    let mut bytes = [0; N];
    for (i, b) in bytes.iter_mut().enumerate() {
        *b = u8::from_str_radix(&v[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(bytes)
}
fn valid(v: &str) -> bool {
    (1..=128).contains(&v.len())
        && v.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-@".contains(&c))
}
fn one<'a>(headers: &'a HeaderMap, key: &str) -> Option<&'a str> {
    let mut fields = headers.get_all(key).iter();
    let v = fields.next()?.to_str().ok()?;
    fields.next().is_none().then_some(v)
}
pub fn claimed(headers: &HeaderMap) -> bool {
    headers.keys().any(|k| {
        matches!(
            k.as_str(),
            "x-service-lasso-trusted-ingress"
                | "x-service-lasso-user"
                | "x-service-lasso-actor"
                | "x-service-lasso-user-id"
                | "x-service-lasso-roles"
                | "x-service-lasso-workspace"
                | "x-service-lasso-workspace-id"
                | "x-service-lasso-client-address"
        ) || k.as_str().starts_with("x-service-lasso-ingress-")
            || k.as_str().starts_with("x-service-lasso-zitadel-")
    })
}
impl Viewer {
    pub fn configured() -> Result<Option<Self>> {
        let key = std::env::var_os("LASSO_VIEWER_INGRESS_PUBLIC_KEY");
        let workspace = std::env::var_os("LASSO_VIEWER_INGRESS_WORKSPACE");
        if key.is_none() && workspace.is_none() {
            return Ok(None);
        }
        let invalid = || anyhow::anyhow!("invalid viewer ingress enrollment");
        let workspace = workspace
            .and_then(|v| v.into_string().ok())
            .ok_or_else(invalid)?;
        ensure!(valid(&workspace), "invalid ingress workspace");
        let key = key.and_then(|v| hex(v.to_str()?)).ok_or_else(invalid)?;
        let mut random = [0; 32];
        getrandom::fill(&mut random).map_err(|_| invalid())?;
        Ok(Some(Self {
            key,
            workspace,
            challenge: random.iter().map(|b| format!("{b:02x}")).collect(),
            seen: Mutex::default(),
        }))
    }
    pub fn verify(&self, h: &HeaderMap, host: &str) -> Option<[u8; 32]> {
        let get = |suffix: &str| one(h, &format!("x-service-lasso-{suffix}"));
        let user = get("user")?;
        let client = get("client-address")?;
        let _: std::net::IpAddr = client.parse().ok()?;
        if !valid(user)
            || get("internal-proxy")? != "serviceadmin"
            || get("proxy")? != "serviceadmin"
            || get("trusted-ingress")? != "serviceadmin-loopback"
            || get("actor")? != user
            || get("zitadel-user-id")? != user
            || get("workspace")? != self.workspace
            || get("workspace-id")? != self.workspace
            || get("roles")? != "viewer"
            || get("zitadel-roles")? != "viewer"
            || [
                "x-service-lasso-user-id",
                "x-service-lasso-zitadel-groups",
                "x-forwarded-for",
                "forwarded",
                "cookie",
                "idempotency-key",
            ]
            .iter()
            .any(|k| h.contains_key(*k))
        {
            return None;
        }
        let nonce = get("ingress-nonce")?;
        let id = hex::<16>(nonce)?;
        let expiry = get("ingress-expires")?;
        let until = expiry.parse::<u64>().ok()?;
        let signature = hex::<64>(get("ingress-signature")?)?;
        let message = [
            "service-lasso.viewer.v1",
            &self.challenge,
            host,
            "GET",
            "/api/services",
            user,
            &self.workspace,
            client,
            "viewer",
            nonce,
            expiry,
        ]
        .join("\n");
        UnparsedPublicKey::new(&ED25519, self.key)
            .verify(message.as_bytes(), &signature)
            .ok()?;
        let mut replay = self.seen.lock().ok()?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
        // A backwards clock must not make evicted assertions valid again.
        if now < replay.high_water {
            return None;
        }
        replay.high_water = now;
        let seen = &mut replay.entries;
        if until <= now || until > now.checked_add(30)? || expiry != until.to_string() {
            return None;
        }
        seen.retain(|_, end| *end > now);
        if seen.len() >= 4096 || seen.contains_key(&id) {
            return None;
        }
        seen.insert(id, until);
        Some(super::hash(
            format!("viewer\n{}\n{user}", self.workspace).as_bytes(),
        ))
    }
}
