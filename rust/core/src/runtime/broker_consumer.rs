//! Private supervisor construction only; no saved credentials or HTTP injection.
use super::*;
use chrono::Utc;
use lasso_broker::{
    Auth, Client, IssuedLease, LeaseIssuer, Options, TransportBinding, policy::Policy,
};
use std::{io::Read, time::Duration};

fn denied<T>(_: T) -> lasso_broker::Error {
    lasso_broker::Error::Denied
}
fn unavailable<T>(_: T) -> anyhow::Error {
    anyhow::anyhow!("Broker consumer unavailable")
}
fn verified_program(program: &Path, expected: &str) -> Result<()> {
    use sha2::{Digest, Sha256};
    ensure!(
        program.is_absolute()
            && expected.len() == 64
            && expected.bytes().all(|b| b.is_ascii_hexdigit()),
        "Broker CLI declaration unavailable"
    );
    plain(program, false).map_err(unavailable)?;
    let mut file = fs::File::open(program).map_err(unavailable)?;
    ensure!(
        file.metadata().map_err(unavailable)?.len() <= 64 * 1024 * 1024,
        "Broker CLI bound"
    );
    let mut hash = Sha256::new();
    let mut bytes = [0u8; 16384];
    let mut total = 0;
    loop {
        let n = file.read(&mut bytes).map_err(unavailable)?;
        if n == 0 {
            break;
        }
        total += n;
        ensure!(total <= 64 * 1024 * 1024, "Broker CLI bound");
        hash.update(&bytes[..n]);
    }
    ensure!(
        format!("{:x}", hash.finalize()).eq_ignore_ascii_case(expected),
        "Broker CLI changed"
    );
    Ok(())
}
struct CliIssuer {
    program: PathBuf,
    hash: String,
    signing_key: String,
    binding: TransportBinding,
    cwd: PathBuf,
    custodian: PathBuf,
}
impl LeaseIssuer for CliIssuer {
    fn issue(&mut self, policy: &Policy) -> std::result::Result<IssuedLease, lasso_broker::Error> {
        verified_program(&self.program, &self.hash).map_err(denied)?;
        let mut random = [0u8; 32];
        getrandom::fill(&mut random).map_err(denied)?;
        let jti = random
            .iter()
            .map(|v| format!("{v:02x}"))
            .collect::<String>();
        let issued = (Utc::now() - chrono::Duration::seconds(1))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let expires = (Utc::now() + chrono::Duration::seconds(30))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let mut request = policy.lease(jti.clone(), issued, expires.clone());
        request.transport_binding = Some(TransportBinding {
            kind: self.binding.kind.clone(),
            subject: self.binding.subject.clone(),
        });
        let mut env = BTreeMap::from([
            ("SECRETSBROKER_MODE".into(), "production".into()),
            (
                "SECRETSBROKER_LAUNCH_IDENTITY_SIGNING_KEY".into(),
                self.signing_key.clone(),
            ),
            (
                "HOME".into(),
                self.cwd
                    .join(".service-lasso/native-state")
                    .to_string_lossy()
                    .into_owned(),
            ),
            (
                "XDG_CONFIG_HOME".into(),
                self.cwd
                    .join(".service-lasso/native-state")
                    .to_string_lossy()
                    .into_owned(),
            ),
        ]);
        #[cfg(windows)]
        env.insert(
            "SystemRoot".into(),
            std::env::var("SystemRoot").map_err(denied)?,
        );
        #[cfg(not(windows))]
        let _ = &mut env;
        let output = OwnedService::run_task_output(
            &self.custodian,
            LaunchSpec {
                program: self.program.clone(),
                lease_path: None,
                args: request.arguments()?,
                cwd: self.cwd.clone(),
                env,
                ports: vec![],
                health: None,
                log_capacity: 65536,
                startup_timeout_ms: 5000,
            },
            Duration::from_secs(5),
        )
        .map_err(denied)?;
        Ok(IssuedLease {
            lease: lasso_broker::LeaseRequest::parse_output(output.stdout())?,
            request_id: format!("native-{jti}"),
            expires_at: expires,
        })
    }
}
/// An explicit private capability supplied by a trusted native supervisor.
/// It cannot be serialized, formatted or loaded from policy/HTTP requests.
pub struct BrokerConnector {
    target: String,
    token: String,
    client: Client,
    runtime: tokio::runtime::Runtime,
    issuer: CliIssuer,
    workspace: String,
}
impl BrokerConnector {
    pub fn new(
        target: String,
        token: String,
        program: PathBuf,
        sha256: String,
        signing_key: String,
        binding: TransportBinding,
    ) -> Result<Self> {
        ensure!(
            (32..=4096).contains(&signing_key.len())
                && signing_key.bytes().all(|b| b.is_ascii_graphic()),
            "Broker signing context unavailable"
        );
        verified_program(&program, &sha256)?;
        let endpoint = if let Some(socket) = target.strip_prefix("unix:") {
            lasso_broker::resolve(Options {
                socket: Some(socket),
                ..Default::default()
            })
        } else if let Some(pipe) = target.strip_prefix("pipe:") {
            lasso_broker::resolve(Options {
                pipe: Some(pipe),
                ..Default::default()
            })
        } else {
            bail!("private Broker transport required")
        }
        .map_err(unavailable)?;
        let client = Client::new(endpoint, Auth::TokenHeader, &token, Duration::from_secs(3))
            .map_err(unavailable)?;
        Ok(Self {
            target,
            token,
            client,
            runtime: tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(unavailable)?,
            issuer: CliIssuer {
                program,
                hash: sha256,
                signing_key,
                binding,
                cwd: PathBuf::new(),
                custodian: PathBuf::new(),
            },
            workspace: String::new(),
        })
    }
    pub(super) fn bind(
        &mut self,
        workspace: &Workspace,
        root: &Path,
        custodian: &Path,
    ) -> Result<()> {
        use sha2::{Digest, Sha256};
        self.workspace = format!(
            "slw_{}",
            &format!(
                "{:x}",
                Sha256::digest(
                    root.to_str()
                        .context("workspace path")?
                        .to_lowercase()
                        .as_bytes()
                )
            )[..24]
        );
        self.issuer.cwd = root.to_owned();
        self.issuer.custodian = custodian.to_owned();
        self.verify(workspace)
    }
    fn verify(&self, workspace: &Workspace) -> Result<()> {
        workspace
            .verify_broker_runtime_probe(&self.target, &self.token)
            .map_err(unavailable)?;
        verified_program(&self.issuer.program, &self.issuer.hash)?;
        let status = self
            .runtime
            .block_on(self.client.status())
            .map_err(unavailable)?;
        ensure!(
            status.ready && status.key_available,
            "Broker consumer unavailable"
        );
        Ok(())
    }
    fn policy(&self, manifest: &V) -> Result<Option<Policy>> {
        Policy::parse(manifest, &self.workspace).map_err(unavailable)
    }
}
fn aliases(policy: &Policy) -> Result<()> {
    for import in policy.imports() {
        if let Some(key) = &import.alias {
            ensure!(
                key.bytes().next().is_some_and(|v| v.is_ascii_uppercase())
                    && key
                        .bytes()
                        .all(|v| v.is_ascii_uppercase() || v.is_ascii_digit() || v == b'_'),
                "unsupported Broker alias"
            );
            ensure!(
                !key.starts_with("SERVICE_")
                    && !key.starts_with("SECRETSBROKER_")
                    && !key.starts_with("LD_")
                    && !key.starts_with("DYLD_")
                    && !matches!(
                        key.as_str(),
                        "PATH"
                            | "HOME"
                            | "SHELL"
                            | "ENV"
                            | "BASH_ENV"
                            | "COMSPEC"
                            | "SYSTEMROOT"
                            | "NODE_OPTIONS"
                            | "PYTHONPATH"
                            | "PYTHONSTARTUP"
                            | "JAVA_TOOL_OPTIONS"
                            | "JDK_JAVA_OPTIONS"
                            | "CLASSPATH"
                    ),
                "reserved Broker alias"
            );
        }
    }
    Ok(())
}
fn public_manifest(manifest: &V, policy: &Policy) -> Result<V> {
    aliases(policy)?;
    let mut public = manifest.clone();
    if let Some(env) = public.get_mut("env") {
        let env = env.as_object_mut().context("invalid env")?;
        for import in policy.imports() {
            if let Some(key) = &import.alias
                && let Some(value) = env.remove(key)
            {
                ensure!(
                    value == format!("${{{}}}", import.reference) || value == format!("${{{key}}}"),
                    "Broker alias must use its declared reference"
                );
            }
        }
    }
    Ok(public)
}
pub(super) fn validate(manifest: &V) -> Result<()> {
    if manifest.get("broker").is_some() {
        let scope = manifest["broker"]["accessPolicy"]["workspace"]
            .as_str()
            .unwrap_or("unbound");
        let policy = Policy::parse(manifest, scope)
            .map_err(unavailable)?
            .context("Broker declaration unavailable")?;
        public_manifest(manifest, &policy)?;
    }
    Ok(())
}
impl Runtime {
    /// Only a trusted local supervisor can supply this private connector. Ordinary
    /// API construction never calls this and cannot obtain credentials from it.
    pub fn open_broker_consumer(
        root: &Path,
        services: &Path,
        custodian: &Path,
        connector: BrokerConnector,
    ) -> Result<Self> {
        Self::open_profile(root, services, custodian, true, Some(connector))
    }
    pub(super) fn broker_public_manifest(&self, id: &str) -> Result<V> {
        let manifest = &self.inventory.services[id];
        if manifest.get("broker").is_none() {
            return Ok(manifest.clone());
        }
        self.validate_current()?;
        let owner = self
            .broker
            .as_ref()
            .context("Broker consumer unavailable")?
            .borrow();
        owner.verify(&self.workspace)?;
        let policy = owner
            .policy(manifest)?
            .context("Broker declaration unavailable")?;
        public_manifest(manifest, &policy)
    }
    pub(super) fn broker_preflight(&self, plan: &[String]) -> Result<()> {
        if !plan
            .iter()
            .any(|id| self.inventory.services[id].get("broker").is_some())
        {
            return Ok(());
        }
        self.validate_current()?;
        let mut owner = self
            .broker
            .as_ref()
            .context("Broker consumer unavailable")?
            .borrow_mut();
        owner.verify(&self.workspace)?;
        for id in plan {
            if let Some(policy) = owner.policy(&self.inventory.services[id])? {
                aliases(&policy)?;
                let BrokerConnector {
                    client,
                    runtime,
                    issuer,
                    ..
                } = &mut *owner;
                runtime
                    .block_on(client.preflight_inputs(&policy, issuer))
                    .map_err(unavailable)?;
            }
        }
        Ok(())
    }
    pub(super) fn broker_environment(
        &self,
        id: &str,
        base: &BTreeMap<String, String>,
    ) -> Result<BTreeMap<String, String>> {
        let mut env = base.clone();
        if self.inventory.services[id].get("broker").is_none() {
            return Ok(env);
        }
        self.validate_current()?;
        let mut owner = self
            .broker
            .as_ref()
            .context("Broker consumer unavailable")?
            .borrow_mut();
        owner.verify(&self.workspace)?;
        let policy = owner
            .policy(&self.inventory.services[id])?
            .context("Broker declaration unavailable")?;
        aliases(&policy)?;
        let BrokerConnector {
            client,
            runtime,
            issuer,
            ..
        } = &mut *owner;
        let values = runtime
            .block_on(client.materialize(&policy, issuer))
            .map_err(unavailable)?;
        for (key, value) in values.aliases(&policy) {
            ensure!(
                !env.keys().any(|old| old.eq_ignore_ascii_case(&key)),
                "ambiguous Broker alias"
            );
            env.insert(key, value);
        }
        Ok(env)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn manifest(alias: &str) -> V {
        json!({"id":"consumer","broker":{"imports":[{"namespace":"services/consumer","ref":"token","as":alias,"required":true}]},"env":{alias:"${token}","PUBLIC":"nonsecret"}})
    }
    #[test]
    fn secret_aliases_never_enter_public_configuration() {
        let value = manifest("TOKEN");
        let policy = Policy::parse(&value, "fixture").unwrap().unwrap();
        let public = public_manifest(&value, &policy).unwrap();
        assert!(public["env"].get("TOKEN").is_none());
        let cfg = Config::with_root(&public, None).unwrap();
        assert!(!cfg.env.contains_key("TOKEN"));
        assert_eq!(cfg.env["PUBLIC"], "nonsecret");
        let mut file = public.clone();
        file["config"] = json!({"files":[{"path":"./secret","content":"${TOKEN}"}]});
        assert!(Config::with_root(&file, None).is_err());
        let mut override_value = value;
        override_value["env"]["TOKEN"] = json!("arbitrary");
        assert!(public_manifest(&override_value, &policy).is_err());
    }
    #[test]
    fn imported_loader_and_identity_controls_are_refused() {
        for alias in [
            "HOME",
            "PATH",
            "LD_PRELOAD",
            "DYLD_INSERT_LIBRARIES",
            "NODE_OPTIONS",
            "SERVICE_ID",
            "SECRETSBROKER_API_TOKEN",
            "mixedCase",
        ] {
            let value = manifest(alias);
            let policy = Policy::parse(&value, "fixture").unwrap().unwrap();
            assert!(public_manifest(&value, &policy).is_err());
        }
    }
}
