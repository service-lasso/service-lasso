//! Gateway supervisor only. Never pass operator input to the policy subprocess.
use super::hash;
use super::{App, Call, Role, Runtime, V, error, os_identity, setup_http};
use anyhow::{Result, anyhow, ensure};
use axum::{
    Json,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lasso_api::{
    broker_bootstrap::{self, Peer},
    operator_profile::Profile,
};
use lasso_broker::LocalOperator;
use lasso_native::runtime::ManagedBroker;
use lasso_state::{BrokerSetupState, Workspace};
use serde_json::json;
use std::path::PathBuf;
use subtle::ConstantTimeEq;

// Pin only digests and the checked local projection. Re-read both authorities
// on every request without repeating two scrypt operations on the supervisor.
struct Binding {
    row: lasso_state::OperatorHashes,
    token: [u8; 32],
    password: [u8; 32],
}
impl Binding {
    fn new(profile: Profile, live: &LocalOperator) -> Result<Self> {
        ensure!(!profile.force_sso(), "local authentication disabled");
        let (token, password) = live.private_material();
        Ok(Self {
            row: profile.into_hashes(),
            token: hash(token.as_bytes()),
            password: hash(password.as_bytes()),
        })
    }
    fn check(&self, w: &Workspace, live: &LocalOperator) -> Result<()> {
        let (token, password) = live.private_material();
        ensure!(
            !live.force_sso()
                && w.operator_hashes()?.as_ref() == Some(&self.row)
                && bool::from(
                    self.token.ct_eq(&hash(token.as_bytes()))
                        & self.password.ct_eq(&hash(password.as_bytes()))
                ),
            "operator authority changed"
        );
        Ok(())
    }
}
use tokio::{runtime::Handle, sync::oneshot};

pub struct Host {
    root: PathBuf,
    catalog: PathBuf,
    cache: PathBuf,
    custodian: PathBuf,
    peer: Option<Peer>,
    binding: Option<Binding>,
}
fn random() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| anyhow!("entropy unavailable"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}
impl Host {
    pub fn configured(args: &[PathBuf], broker_profile: bool) -> Result<Option<Self>> {
        let catalog = std::env::var_os("LASSO_OWNED_BROKER_CATALOG");
        let cache = std::env::var_os("LASSO_OWNED_BROKER_CACHE");
        if catalog.is_none() && cache.is_none() {
            return Ok(None);
        }
        ensure!(
            broker_profile
                && args.len() == 4
                && std::env::var_os("LASSO_BROKER_STATUS_TARGET").is_none()
                && std::env::var_os("LASSO_BROKER_STATUS_TOKEN").is_none(),
            "conflicting Broker profile"
        );
        let catalog = PathBuf::from(catalog.ok_or_else(|| anyhow!("missing owned catalog"))?);
        let cache = PathBuf::from(cache.ok_or_else(|| anyhow!("missing owned cache"))?);
        ensure!(
            catalog.is_absolute()
                && cache.is_absolute()
                && !cache.starts_with(&args[0])
                && !cache.starts_with(&catalog)
                && !cache.starts_with(&args[1]),
            "invalid private cache"
        );
        Ok(Some(Self {
            root: args[0].clone(),
            catalog,
            cache,
            custodian: args[2].clone(),
            peer: None,
            binding: None,
        }))
    }
    pub fn attach(&mut self, w: &mut Workspace, fresh: bool) -> Result<ManagedBroker> {
        ensure!(self.peer.is_none(), "Broker already running");
        let probe = Handle::current().block_on(async {
            let mut peer = if fresh {
                broker_bootstrap::provision(w, &self.catalog, &self.cache, &self.custodian).await?
            } else {
                broker_bootstrap::restart(
                    w,
                    &self.root,
                    &self.catalog,
                    &self.cache,
                    &self.custodian,
                )
                .await?
            };
            let client = peer.operator_client(w).await?;
            let live = if fresh {
                client.onboard_local_operator(&random()?, &random()?).await
            } else {
                client.local_operator().await
            }
            .map_err(|_| anyhow!("operator authority unavailable"))?;
            if !fresh {
                self.binding = Some(Binding::new(Profile::open(w, &live)?, &live)?);
            }
            let probe = peer.supervisor_probe()?;
            self.peer = Some(peer);
            Ok::<_, anyhow::Error>(probe)
        })?;
        let connector = self
            .peer
            .as_mut()
            .ok_or_else(|| anyhow!("unavailable"))?
            .take_connector()?;
        Ok((probe, connector))
    }
    fn current(&mut self, w: &Workspace) -> Result<LocalOperator> {
        let peer = self.peer.as_mut().ok_or_else(|| anyhow!("peer missing"))?;
        let live = Handle::current().block_on(async {
            peer.operator_client(w)
                .await?
                .local_operator()
                .await
                .map_err(|_| anyhow!("operator unavailable"))
        })?;
        self.binding
            .as_ref()
            .ok_or_else(|| anyhow!("binding missing"))?
            .check(w, &live)?;
        Ok(live)
    }
    pub(super) fn login_profile(&mut self, rt: &Runtime) -> Result<super::LoginProfile> {
        rt.with_enrolled_operator(|w| {
            self.current(w)?;
            let binding = self
                .binding
                .as_ref()
                .ok_or_else(|| anyhow!("binding missing"))?;
            Ok(super::LoginProfile {
                acknowledged: Some(binding.row.credentials_acknowledged),
            })
        })
    }
    fn status(&mut self, rt: &Runtime, role: Role) -> Result<V> {
        let initialized = rt.broker_setup_state()? == BrokerSetupState::Initialized;
        let mut value = setup_http::status(
            initialized,
            lasso_api::discovery::security(role)["auth"].take(),
            os_identity::username()?,
        );
        let setup = &mut value["setup"];
        if initialized {
            let (pending, forced) = rt.with_enrolled_operator(|w| {
                self.current(w)?;
                let profile = w
                    .operator_hashes()?
                    .ok_or_else(|| anyhow!("profile missing"))?;
                Ok((!profile.credentials_acknowledged, profile.force_sso))
            })?;
            setup["auth"]["policy"]["localOperatorConfigured"] = json!(true);
            setup["auth"]["policy"]["credentialsAcknowledged"] = json!(!pending);
            setup["auth"]["policy"]["firstRunPending"] = json!(pending);
            setup["auth"]["policy"]["forceSso"] = json!(forced);
        } else {
            setup["trustBoundary"]["localhostBootstrapAllowed"] = json!(true);
            setup["trustBoundary"]["blockers"] = json!([]);
        }
        Ok(value)
    }
    pub fn dispatch(&mut self, rt: &mut Runtime, call: &Call) -> Result<(u16, V)> {
        let path = call.target.as_str();
        if path == "/api/setup/bootstrap" {
            if rt.broker_setup_state()? != BrokerSetupState::Fresh {
                return Ok((409, json!({"error":"setup_not_required"})));
            }
            if !matches!(&call.body,V::Object(map) if map.is_empty()) {
                return Ok((400, json!({"error":"invalid_request"})));
            }
            let count = rt.initialize_managed(|w| {
                let authority = self.attach(w, true)?;
                let host = &mut *self;
                Ok((authority, move |w: &Workspace| {
                    // An interrupted provisioning pass has no local profile and
                    // therefore cannot be admitted by the warm startup path.
                    let peer = host.peer.as_mut().ok_or_else(|| anyhow!("missing peer"))?;
                    let live = Handle::current().block_on(async {
                        peer.operator_client(w)
                            .await?
                            .local_operator()
                            .await
                            .map_err(|_| anyhow!("operator unavailable"))
                    })?;
                    host.binding = Some(Binding::new(Profile::onboard(w, &live)?, &live)?);
                    Ok(())
                }))
            })?;
            rt.apply_startup()?;
            let mut value = self.status(rt, call.role)?;
            value["bootstrap"] =
                json!({"ok":true,"state":"setup_complete","provisionedSecretCount":count});
            return Ok((201, value));
        }
        if path == "/api/setup/status" {
            return Ok((200, self.status(rt, call.role)?));
        }
        if matches!(path, "/api/runtime/security" | "/api/security") {
            let mut security = lasso_api::discovery::security(call.role);
            security["auth"] = self.status(rt, call.role)?["setup"]["auth"].take();
            return Ok((
                200,
                if path == "/api/security" {
                    json!({"security":security})
                } else {
                    security
                },
            ));
        }
        let result=rt.with_enrolled_operator(|w|{
            let live=self.current(w)?;
            let binding=self.binding.as_mut().ok_or_else(||anyhow!("binding missing"))?;
            let (token,password)=live.private_material();
            let b=&call.body;
            match path {
                "validate"=>Ok((200,V::Null)),
                "login"=>{
                    let accepted=match b["method"].as_str(){
                        Some("password") => {
                            let Some(password)=password_form(b) else{return Ok((400,json!({"error":"invalid_request"})))};
                            bool::from(binding.password.ct_eq(&hash(password.as_bytes())))
                        },
                        Some("token") if b.as_object().is_some_and(|o|o.len()==2) && b["token"].as_str().is_some_and(|s|!s.trim().is_empty())=>bool::from(binding.token.ct_eq(&hash(b["token"].as_str().unwrap().as_bytes()))),
                        _=>return Ok((400,json!({"error":"invalid_request"})))
                    };
                    Ok(if accepted{
                        let profile=super::LoginProfile{acknowledged:Some(binding.row.credentials_acknowledged)};
                        (200,profile.auth(Role::Admin))
                    }else{(401,json!({"error":"local_auth_rejected"}))})
                }
                "reveal"|"ack" if binding.row.credentials_acknowledged=>Ok((404,json!({"error":"first_run_not_pending"}))),
                "reveal"=>Ok((200,json!({"firstRun":{"pending":true,"username":"local-operator","token":token,"password":password,"vaultPath":"runtime/local-operator","vaultFieldNames":["LOCAL_OPERATOR_USERNAME","LOCAL_ADMIN_TOKEN","LOCAL_OPERATOR_PASSWORD"]}}))),
                "ack"=>{Profile::open(w,&live)?.acknowledge(w,&live)?;binding.row.credentials_acknowledged=true;Ok((200,json!({"firstRun":{"pending":false,"credentialsAcknowledged":true}})))}
                _=>Ok((404,json!({"error":"unknown_operation"})))
            }
        })?;
        if path == "login" && matches!(result.0, 200 | 401) {
            use lasso_native::runtime::LoginMethod;
            let method = match call.body["method"].as_str() {
                Some("token") => LoginMethod::Token,
                Some("password") => LoginMethod::Password,
                _ => anyhow::bail!("invalid login method"),
            };
            rt.record_login_method(result.0 == 200, method)?;
        }
        Ok(result)
    }
}

/// Parse the public form before scheduling any Broker work. The owner checks
/// the same shape again before consulting the enrolled password binding.
pub(super) fn password_form(body: &V) -> Option<&str> {
    if body["method"] != "password"
        || body.as_object()?.len() != 3
        || body["username"].as_str()?.trim() != "local-operator"
    {
        return None;
    }
    body["password"].as_str().filter(|s| !s.is_empty())
}

pub fn direct(headers: &HeaderMap) -> bool {
    headers.get_all("sec-fetch-site").iter().count() <= 1
        && !headers.keys().any(|name| {
            let key = name.as_str();
            key == "forwarded"
                || key == "x-real-ip"
                || key.starts_with("x-forwarded-")
                || key.starts_with("x-service-lasso-") && key != "x-service-lasso-admin-token"
        })
        && headers
            .get("sec-fetch-site")
            .is_none_or(|v| v == "same-origin" || v == "none")
}

pub async fn dispatch(app: &App, path: &str, body: V, role: Role) -> Response {
    let (reply, rx) = oneshot::channel();
    let call = Call {
        terminal: None,
        browser: false,
        stdio: false,
        catalog: None,
        manifest: None,
        inventory: None,
        method: "@private".into(),
        target: path.into(),
        body,
        role,
        key: None,
        actor: [0; 32],
        reply,
    };
    if app
        .sender
        .try_send(super::Work::Request(Box::new(call)))
        .is_err()
    {
        return error(503, "busy");
    }
    let Ok((status, mut result)) = rx.await else {
        return error(503, "operator_unavailable");
    };
    if status == 200 && path == "login" {
        let Some(token) = app.sessions.issue(Role::Admin) else {
            return error(503, "session_limit");
        };
        result = json!({"auth":result,"session":{"kind":"local-token","token":token}});
    }
    let mut response = (
        StatusCode::from_u16(status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
        Json(result),
    )
        .into_response();
    response
        .headers_mut()
        .insert("cache-control", "no-store".parse().unwrap());
    response
}
