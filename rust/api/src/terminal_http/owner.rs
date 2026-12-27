//! Private serial owner. No generic request observation or durable state.
use super::{Body, Keys, Kind, Output, Selection};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{SecondsFormat, Utc};
use lasso_native::runtime::{
    Runtime,
    terminal::{Attachment, TerminalAuditRequest, TerminalInputAttempted},
};
use lasso_process::terminal::SourceBinding;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::PathBuf,
};
use subtle::ConstantTimeEq;

const VIEWER_MS: u64 = 15 * 60_000;
const CONTROL_MS: u64 = 5 * 60_000;
const PREVIEW_MS: u64 = 60_000;
const SESSION_MS: u64 = 8 * 60 * 60_000;
type Result<T> = std::result::Result<T, Refusal>;
pub struct Refusal {
    pub status: u16,
    pub code: &'static str,
}
pub struct Authority<'a> {
    pub actor: [u8; 32],
    pub current: &'a dyn Fn() -> bool,
    pub active_actor: &'a dyn Fn(&[u8; 32]) -> bool,
}
fn refuse(status: u16, code: &'static str) -> Refusal {
    Refusal { status, code }
}
#[derive(Clone, Copy)]
struct Clock {
    mono: u64,
    utc: i64,
}
impl Clock {
    fn read() -> Result<Self> {
        let mut clock: libc::timespec = unsafe { std::mem::zeroed() };
        if unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut clock) } < 0
            || clock.tv_sec < 0
            || !(0..1_000_000_000).contains(&clock.tv_nsec)
        {
            return Err(refuse(503, "source_unavailable"));
        }
        let mono = (clock.tv_sec as u64)
            .checked_mul(1000)
            .and_then(|n| n.checked_add(clock.tv_nsec as u64 / 1_000_000))
            .ok_or_else(|| refuse(503, "source_unavailable"))?;
        Ok(Self {
            mono,
            utc: Utc::now().timestamp_millis(),
        })
    }
}
#[derive(Clone, Copy)]
struct Deadline {
    mono: u64,
    utc: i64,
}
impl Deadline {
    fn after(now: Clock, milliseconds: u64) -> Result<Self> {
        Ok(Self {
            mono: now
                .mono
                .checked_add(milliseconds)
                .ok_or_else(|| refuse(503, "source_unavailable"))?,
            utc: now
                .utc
                .checked_add(
                    milliseconds
                        .try_into()
                        .map_err(|_| refuse(503, "source_unavailable"))?,
                )
                .ok_or_else(|| refuse(503, "source_unavailable"))?,
        })
    }
    fn limit(self, other: Self) -> Self {
        Self {
            mono: self.mono.min(other.mono),
            utc: self.utc.min(other.utc),
        }
    }
    fn active(self, now: Clock) -> bool {
        now.mono < self.mono && now.utc < self.utc
    }
    fn iso(self) -> Result<String> {
        chrono::DateTime::from_timestamp_millis(self.utc)
            .map(|v| v.to_rfc3339_opts(SecondsFormat::Millis, true))
            .ok_or_else(|| refuse(503, "source_unavailable"))
    }
}
struct Root {
    path: PathBuf,
    held: File,
    broken: std::cell::Cell<bool>,
}
impl Root {
    fn new(rt: &Runtime) -> Result<Self> {
        let path = rt.physical_root().to_owned();
        let held = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&path)
            .map_err(|_| refuse(503, "source_unavailable"))?;
        let root = Self {
            path,
            held,
            broken: std::cell::Cell::new(false),
        };
        root.verify()?;
        Ok(root)
    }
    fn verify(&self) -> Result<()> {
        if self.broken.get() {
            return Err(refuse(503, "source_unavailable"));
        }
        let check = || -> std::io::Result<bool> {
            let named = fs::symlink_metadata(&self.path)?;
            let held = self.held.metadata()?;
            Ok(named.is_dir()
                && !named.file_type().is_symlink()
                && named.dev() == held.dev()
                && named.ino() == held.ino()
                && fs::canonicalize(&self.path)? == self.path)
        };
        if check().unwrap_or(false) {
            Ok(())
        } else {
            self.broken.set(true);
            Err(refuse(503, "source_unavailable"))
        }
    }
}
struct Session {
    attachment: Attachment,
    id: String,
    output: Output,
    rows: u16,
    cols: u16,
    closed: bool,
    invalid: bool,
    expired: bool,
    expires: Deadline,
    input_uncertain: bool,
}
struct Preview {
    plan: String,
    confirmation: String,
    phrase: [u8; 32],
    expires: Deadline,
}
struct Control {
    hash: [u8; 32],
    expires: Deadline,
}
struct Viewer {
    actor: [u8; 32],
    service: String,
    session: String,
    expires: Deadline,
    preview: Option<Preview>,
    control: Option<Control>,
}
pub struct Owner {
    root: Root,
    generation: String,
    sessions: BTreeMap<String, Session>,
    viewers: BTreeMap<[u8; 32], Viewer>,
}
fn secret<const N: usize>() -> Result<String> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| refuse(503, "source_unavailable"))?;
    let result = URL_SAFE_NO_PAD.encode(bytes.as_slice());
    bytes.fill(0);
    Ok(result)
}
fn hash(value: &str) -> [u8; 32] {
    Sha256::digest(value.as_bytes()).into()
}
fn current(authorize: &dyn Fn() -> bool) -> Result<()> {
    if authorize() {
        Ok(())
    } else {
        Err(refuse(401, "authentication_required"))
    }
}
fn require(allowed: &dyn Fn() -> bool, authorize: &dyn Fn() -> bool, root: &Root) -> Result<()> {
    current(authorize)?;
    root.verify()?;
    if allowed() {
        Ok(())
    } else {
        Err(refuse(409, "binding_stale"))
    }
}

impl Owner {
    pub fn new(rt: &Runtime, generation: String) -> Result<Self> {
        Ok(Self {
            root: Root::new(rt)?,
            generation,
            sessions: BTreeMap::new(),
            viewers: BTreeMap::new(),
        })
    }
    fn revoke(&mut self, service: &str) {
        self.viewers.retain(|_, v| v.service != service);
    }
    fn prune(&mut self, now: Clock, actor_current: &dyn Fn(&[u8; 32]) -> bool) {
        let sessions = &self.sessions;
        self.viewers.retain(|_, v| {
            actor_current(&v.actor)
                && v.expires.active(now)
                && sessions.get(&v.service).is_some_and(|s| {
                    !s.invalid && !s.expired && s.id == v.session && s.expires.active(now)
                })
        });
        for viewer in self.viewers.values_mut() {
            if viewer
                .preview
                .as_ref()
                .is_some_and(|p| !p.expires.active(now))
            {
                viewer.preview = None;
            }
            if viewer
                .control
                .as_ref()
                .is_some_and(|c| !c.expires.active(now))
            {
                viewer.control = None;
            }
        }
    }
    fn source(&mut self, rt: &Runtime, id: &str) -> Result<bool> {
        if let Err(error) = self.root.verify() {
            self.viewers.clear();
            for session in self.sessions.values_mut() {
                session.invalid = true;
                session.output = Output::default();
            }
            return Err(error);
        }
        let manifest = rt
            .inventory
            .services
            .get(id)
            .ok_or_else(|| refuse(404, "not_found"))?;
        let result =
            SourceBinding::capture(&rt.inventory.root.join(id), manifest).and_then(|s| s.verify());
        if result.is_err() {
            self.revoke(id);
            if let Some(session) = self.sessions.get_mut(id) {
                session.invalid = true;
                session.output = Output::default();
            }
            return Err(refuse(503, "source_unavailable"));
        }
        Ok(manifest["terminal"]["enabled"] == true)
    }
    /// Fresh native Screen, with an opaque tombstone after source/custody loss.
    fn refresh(&mut self, rt: &mut Runtime, id: &str, create: bool) -> Result<bool> {
        let started = Clock::read()?;
        let previous = self.sessions.remove(id);
        let mut session = match previous {
            Some(mut previous) => {
                let frame = if previous.invalid {
                    None
                } else {
                    rt.read_terminal_v2(&previous.attachment).ok()
                };
                if let Some(frame) = frame {
                    previous.rows = frame.rows;
                    previous.cols = frame.cols;
                    previous.closed = !frame.running;
                    if let Err(code) = previous.output.append(&frame.bytes, frame.dropped != 0) {
                        previous.invalid = true;
                        previous.output = Output::default();
                        self.revoke(id);
                        self.sessions.insert(id.to_owned(), previous);
                        return Err(refuse(422, code));
                    }
                    let remaining = SESSION_MS
                        .saturating_sub(frame.age.as_millis().try_into().unwrap_or(u64::MAX));
                    previous.expires = previous
                        .expires
                        .limit(Deadline::after(started, remaining.saturating_sub(1))?);
                    previous
                } else {
                    self.revoke(id);
                    previous.invalid = true;
                    previous.output = Output::default();
                    let fresh = if create {
                        rt.attach_terminal(id)
                            .ok()
                            .filter(|h| !h.same_launch(&previous.attachment))
                    } else {
                        None
                    };
                    match fresh {
                        Some(handle) => self.capture(rt, handle, started)?,
                        None => {
                            self.sessions.insert(id.to_owned(), previous);
                            return Err(refuse(409, "binding_stale"));
                        }
                    }
                }
            }
            None if create => {
                if self.sessions.len() >= 256 {
                    return Err(refuse(429, "limit_exceeded"));
                }
                let Ok(handle) = rt.attach_terminal(id) else {
                    return Ok(false);
                };
                self.capture(rt, handle, started)?
            }
            None => return Err(refuse(409, "binding_stale")),
        };
        if !session.expires.active(Clock::read()?) {
            session.expired = true;
            session.input_uncertain = true;
            self.revoke(id);
        }
        self.sessions.insert(id.to_owned(), session);
        Ok(true)
    }
    fn capture(&self, rt: &mut Runtime, attachment: Attachment, started: Clock) -> Result<Session> {
        let frame = rt
            .read_terminal_v2(&attachment)
            .map_err(|_| refuse(503, "source_unavailable"))?;
        let mut output = Output::default();
        output
            .append(&frame.bytes, frame.dropped != 0)
            .map_err(|c| refuse(422, c))?;
        let remaining =
            SESSION_MS.saturating_sub(frame.age.as_millis().try_into().unwrap_or(u64::MAX));
        Ok(Session {
            attachment,
            id: secret::<24>()?,
            output,
            rows: frame.rows,
            cols: frame.cols,
            closed: !frame.running,
            invalid: false,
            expired: false,
            expires: Deadline::after(started, remaining.saturating_sub(1))?,
            input_uncertain: false,
        })
    }
    pub fn dispatch(
        &mut self,
        rt: &mut Runtime,
        selection: Selection,
        body: Body,
        keys: Keys,
        authority: Authority<'_>,
    ) -> Result<Value> {
        let Authority {
            actor,
            current: authorize,
            active_actor: actor_current,
        } = authority;
        current(authorize)?;
        let id = &selection.service;
        let configured = self.source(rt, id)?;
        if !configured && selection.kind != Kind::Metadata {
            return Err(
                if matches!(
                    selection.kind,
                    Kind::Preview | Kind::Enable | Kind::Input | Kind::Resize
                ) {
                    refuse(403, "permission_denied")
                } else {
                    refuse(422, "unsupported_capability")
                },
            );
        }
        if configured {
            self.refresh(
                rt,
                id,
                matches!(selection.kind, Kind::Metadata | Kind::Attach),
            )?;
        }
        current(authorize)?;
        let now = Clock::read()?;
        self.prune(now, actor_current);
        if selection.kind == Kind::Metadata {
            let session = self.sessions.get(id).filter(|_| configured);
            let available = session
                .is_some_and(|s| !s.closed && !s.invalid && !s.expired && s.expires.active(now));
            let data = json!({"serviceId":id,"sessionId":session.map(|s| &s.id),"generation":self.generation,
                "availability":{"supported":configured,"available":available,"reasonCode":if available {None} else if configured {Some("dependency_blocked")} else {Some("unsupported_capability")}},
                "rows":session.map_or(24,|s|s.rows),"cols":session.map_or(80,|s|s.cols),
                "sequence":session.map_or(0,|s|s.output.latest()),"closed":session.is_none_or(|s|s.closed),
                "readOnly":true,"inputAllowed":available && session.is_some_and(|s|!s.input_uncertain)});
            if let Some(session) = session {
                rt.verify_terminal_source_v2(&session.attachment)
                    .map_err(|_| refuse(409, "binding_stale"))?;
            }
            self.root.verify()?;
            current(authorize)?;
            return Ok(data);
        }
        if selection.kind == Kind::Attach {
            if self.viewers.len() >= 256 {
                return Err(refuse(429, "limit_exceeded"));
            }
            let session = self
                .sessions
                .get(id)
                .ok_or_else(|| refuse(422, "dependency_blocked"))?;
            if session.closed || session.invalid || session.expired || !session.expires.active(now)
            {
                return Err(refuse(422, "dependency_blocked"));
            }
            let expires = Deadline::after(now, VIEWER_MS)?.limit(session.expires);
            let allowed = || {
                authorize()
                    && self.root.verify().is_ok()
                    && Clock::read().is_ok_and(|n| expires.active(n))
            };
            audit(
                rt,
                &session.attachment,
                TerminalAuditRequest::Attach,
                &allowed,
            )?;
            rt.verify_terminal_source(&session.attachment)
                .map_err(|_| refuse(409, "binding_stale"))?;
            require(&allowed, authorize, &self.root)?;
            let token = secret::<32>()?;
            let key = hash(&token);
            if self.viewers.contains_key(&key)
                || self.viewers.values().any(|v| {
                    v.control
                        .as_ref()
                        .is_some_and(|c| bool::from(c.hash.ct_eq(&key)))
                })
            {
                return Err(refuse(503, "source_unavailable"));
            }
            let data = json!({"serviceId":id,"sessionId":session.id,"generation":self.generation,
                "leaseToken":token,"readOnly":true,"expiresAt":expires.iso()?,"rows":session.rows,"cols":session.cols});
            rt.verify_terminal_source_v2(&session.attachment)
                .map_err(|_| refuse(409, "binding_stale"))?;
            require(&allowed, authorize, &self.root)?;
            self.viewers.insert(
                key,
                Viewer {
                    actor,
                    service: id.clone(),
                    session: session.id.clone(),
                    expires,
                    preview: None,
                    control: None,
                },
            );
            return Ok(data);
        }
        let key = keys
            .viewer()
            .ok_or_else(|| refuse(401, "authentication_required"))?;
        let mut viewer = self
            .viewers
            .remove(&key)
            .ok_or_else(|| refuse(403, "permission_denied"))?;
        let outcome = (|| {
            if !bool::from(viewer.actor.ct_eq(&actor)) || viewer.service != *id {
                return Err(refuse(403, "permission_denied"));
            }
            let session = self
                .sessions
                .get_mut(id)
                .ok_or_else(|| refuse(409, "binding_stale"))?;
            if session.invalid
                || session.expired
                || viewer.session != session.id
                || !session.expires.active(now)
                || !viewer.expires.active(now)
            {
                return Err(refuse(409, "binding_stale"));
            }
            let has_controller = self
                .viewers
                .values()
                .any(|v| v.service == *id && v.session == session.id && v.control.is_some())
                || viewer.control.is_some();
            let common = || {
                authorize()
                    && self.root.verify().is_ok()
                    && Clock::read()
                        .is_ok_and(|n| session.expires.active(n) && viewer.expires.active(n))
            };
            match (selection.kind, body) {
                (Kind::Output(after), Body::Empty) => {
                    let mut data = session.output.page(after).map_err(|c| refuse(400, c))?;
                    require(&common, authorize, &self.root)?;
                    let object = data.as_object_mut().unwrap();
                    object.insert("serviceId".into(), json!(id));
                    object.insert("sessionId".into(), json!(session.id));
                    object.insert("generation".into(), json!(self.generation));
                    object.insert("closed".into(), json!(session.closed));
                    object.insert("rows".into(), json!(session.rows));
                    object.insert("cols".into(), json!(session.cols));
                    rt.verify_terminal_source_v2(&session.attachment)
                        .map_err(|_| refuse(409, "binding_stale"))?;
                    require(&common, authorize, &self.root)?;
                    Ok(data)
                }
                (Kind::Preview, Body::Empty) => {
                    if session.closed || session.input_uncertain {
                        return Err(refuse(403, "permission_denied"));
                    }
                    if has_controller {
                        return Err(refuse(422, "dependency_blocked"));
                    }
                    rt.terminal_control_ready(&session.attachment)
                        .map_err(|_| refuse(422, "dependency_blocked"))?;
                    require(&common, authorize, &self.root)?;
                    let expires = Deadline::after(Clock::read()?, PREVIEW_MS)?
                        .limit(viewer.expires)
                        .limit(session.expires);
                    let plan = format!("terminal-plan-{}", secret::<32>()?);
                    let confirmation = format!("terminal-confirm-{}", secret::<32>()?);
                    let phrase = format!("ENABLE TERMINAL INPUT {}", hex_secret()?);
                    let data = json!({"serviceId":id,"sessionId":session.id,"generation":self.generation,
                        "actionId":"terminal_input_enable","planId":plan,"effects":["enable_terminal_input"],"expiresAt":expires.iso()?,
                        "confirmation":{"required":true,"id":confirmation,"phraseKey":phrase,"expiresAt":expires.iso()?}});
                    rt.verify_terminal_source_v2(&session.attachment)
                        .map_err(|_| refuse(409, "binding_stale"))?;
                    require(&common, authorize, &self.root)?;
                    if !expires.active(Clock::read()?) {
                        return Err(refuse(409, "confirmation_expired"));
                    }
                    viewer.preview = Some(Preview {
                        plan,
                        confirmation,
                        phrase: hash(&phrase),
                        expires,
                    });
                    Ok(data)
                }
                (
                    Kind::Enable,
                    Body::Enable {
                        plan,
                        confirmation,
                        response,
                    },
                ) => {
                    let preview = viewer
                        .preview
                        .as_ref()
                        .ok_or_else(|| refuse(409, "confirmation_required"))?;
                    if !preview.expires.active(now)
                        || preview.plan != plan
                        || preview.confirmation != confirmation
                        || !bool::from(preview.phrase.ct_eq(&hash(&response)))
                    {
                        return Err(refuse(409, "confirmation_required"));
                    }
                    if session.closed || session.input_uncertain {
                        return Err(refuse(403, "permission_denied"));
                    }
                    if has_controller {
                        return Err(refuse(422, "dependency_blocked"));
                    }
                    let preview_deadline = preview.expires;
                    let allowed =
                        || common() && Clock::read().is_ok_and(|n| preview_deadline.active(n));
                    rt.terminal_control_ready(&session.attachment)
                        .map_err(|_| refuse(422, "dependency_blocked"))?;
                    audit(
                        rt,
                        &session.attachment,
                        TerminalAuditRequest::Enable,
                        &allowed,
                    )?;
                    rt.terminal_control_ready(&session.attachment)
                        .map_err(|_| refuse(422, "dependency_blocked"))?;
                    require(&allowed, authorize, &self.root)?;
                    let token = secret::<32>()?;
                    let expires = Deadline::after(Clock::read()?, CONTROL_MS)?
                        .limit(viewer.expires)
                        .limit(session.expires);
                    let control = hash(&token);
                    if bool::from(control.ct_eq(&key))
                        || self.viewers.iter().any(|(token, v)| {
                            bool::from(control.ct_eq(token))
                                || v.control
                                    .as_ref()
                                    .is_some_and(|c| bool::from(c.hash.ct_eq(&control)))
                        })
                    {
                        return Err(refuse(503, "source_unavailable"));
                    }
                    rt.verify_terminal_source_v2(&session.attachment)
                        .map_err(|_| refuse(409, "binding_stale"))?;
                    require(&allowed, authorize, &self.root)?;
                    viewer.preview = None;
                    viewer.control = Some(Control {
                        hash: control,
                        expires,
                    });
                    Ok(
                        json!({"serviceId":id,"sessionId":session.id,"generation":self.generation,
                        "controllerToken":token,"readOnly":false,"expiresAt":expires.iso()?}),
                    )
                }
                (kind @ (Kind::Input | Kind::Resize), body) => {
                    let supplied = keys
                        .controller()
                        .ok_or_else(|| refuse(403, "permission_denied"))?;
                    let control = viewer
                        .control
                        .as_ref()
                        .ok_or_else(|| refuse(403, "permission_denied"))?;
                    if session.closed
                        || session.input_uncertain
                        || !control.expires.active(now)
                        || !bool::from(control.hash.ct_eq(&supplied))
                    {
                        return Err(refuse(403, "permission_denied"));
                    }
                    let control_deadline = control.expires;
                    let allowed =
                        || common() && Clock::read().is_ok_and(|n| control_deadline.active(n));
                    match (kind, body) {
                        (Kind::Input, Body::Input(bytes)) => {
                            audit(
                                rt,
                                &session.attachment,
                                TerminalAuditRequest::Input(bytes.bytes().len()),
                                &allowed,
                            )?;
                            if let Err(error) = rt.input_terminal_v2_checked(
                                &session.attachment,
                                bytes.bytes(),
                                &allowed,
                            ) {
                                if error.is::<TerminalInputAttempted>() {
                                    session.input_uncertain = true;
                                    viewer.control = None;
                                    viewer.preview = None;
                                }
                                return Err(refuse(422, "dependency_blocked"));
                            }
                            require(&allowed, authorize, &self.root)?;
                            Ok(
                                json!({"serviceId":id,"accepted":true,"byteLength":bytes.bytes().len()}),
                            )
                        }
                        (Kind::Resize, Body::Resize(rows, cols)) => {
                            audit(
                                rt,
                                &session.attachment,
                                TerminalAuditRequest::Resize(rows, cols),
                                &allowed,
                            )?;
                            if rt
                                .resize_terminal_v2_checked(
                                    &session.attachment,
                                    rows,
                                    cols,
                                    &allowed,
                                )
                                .is_err()
                            {
                                viewer.control = None;
                                viewer.preview = None;
                                return Err(refuse(422, "dependency_blocked"));
                            }
                            require(&allowed, authorize, &self.root)?;
                            session.rows = rows;
                            session.cols = cols;
                            Ok(json!({"serviceId":id,"resized":true,"rows":rows,"cols":cols}))
                        }
                        _ => Err(refuse(400, "invalid_request")),
                    }
                }
                (Kind::Disable, Body::Empty) => {
                    require(&common, authorize, &self.root)?;
                    viewer.control = None;
                    viewer.preview = None;
                    Ok(json!({"serviceId":id,"readOnly":true}))
                }
                (Kind::Detach, Body::Empty) => {
                    require(&common, authorize, &self.root)?;
                    viewer.control = None;
                    viewer.preview = None;
                    Ok(json!({"serviceId":id,"detached":true}))
                }
                _ => Err(refuse(400, "invalid_request")),
            }
        })();
        if outcome
            .as_ref()
            .err()
            .is_some_and(|e| matches!(e.code, "binding_stale" | "source_unavailable"))
        {
            self.revoke(id);
            if let Some(session) = self.sessions.get_mut(id) {
                session.invalid = true;
                session.output = Output::default();
            }
        } else if selection.kind != Kind::Detach || outcome.is_err() {
            self.viewers.insert(key, viewer);
        }
        outcome
    }
    /// Issued grants are retired when the owner cannot deliver their response.
    pub fn delivery_failed(&mut self, data: &Value) {
        if let Some(token) = data.get("leaseToken").and_then(Value::as_str) {
            self.viewers.remove(&hash(token));
        }
        if let Some(token) = data.get("controllerToken").and_then(Value::as_str) {
            let failed = hash(token);
            for viewer in self.viewers.values_mut() {
                if viewer
                    .control
                    .as_ref()
                    .is_some_and(|c| bool::from(c.hash.ct_eq(&failed)))
                {
                    viewer.control = None;
                    viewer.preview = None;
                }
            }
        }
    }
}
fn audit(
    rt: &mut Runtime,
    attachment: &Attachment,
    event: TerminalAuditRequest,
    authorize: &dyn Fn() -> bool,
) -> Result<()> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| refuse(503, "source_unavailable"))?;
    let identity = format!("{:032x}", u128::from_be_bytes(bytes));
    rt.record_terminal_request_checked(attachment, &identity, event, authorize)
        .map_err(|_| refuse(422, "dependency_blocked"))
}
fn hex_secret() -> Result<String> {
    let mut bytes = [0; 8];
    getrandom::fill(&mut bytes).map_err(|_| refuse(503, "source_unavailable"))?;
    Ok(format!("{:016x}", u64::from_be_bytes(bytes)))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn authority_deadline_uses_both_clocks_without_extension_or_overflow() {
        let now = Clock {
            mono: 1000,
            utc: 10000,
        };
        let expires = Deadline::after(now, 5000).unwrap_or_else(|_| panic!("valid deadline"));
        assert!(expires.active(Clock {
            mono: 5999,
            utc: 14999
        }));
        assert!(!expires.active(Clock {
            mono: 6000,
            utc: 10000
        }));
        assert!(!expires.active(Clock {
            mono: 1001,
            utc: 15000
        }));
        let limited = Deadline::after(now, 10000)
            .unwrap_or_else(|_| panic!("valid deadline"))
            .limit(expires);
        assert_eq!((limited.mono, limited.utc), (6000, 15000));
        assert!(
            !Deadline::after(now, 0)
                .unwrap_or_else(|_| panic!("zero deadline"))
                .active(now)
        );
        assert!(
            Deadline::after(
                Clock {
                    mono: u64::MAX,
                    utc: 0
                },
                1
            )
            .is_err()
        );
        assert!(
            Deadline::after(
                Clock {
                    mono: 0,
                    utc: i64::MAX
                },
                1
            )
            .is_err()
        );
    }
}
