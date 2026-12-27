//! A setup request chooses a manifest step, never a program or environment.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod localcert;
mod selected;
use super::*;
pub(super) use selected::SelectedSetup;
pub use selected::SetupState;
use sha2::{Digest, Sha256};
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Step {
    #[serde(rename = "description")]
    _description: Option<String>,
    #[serde(default)]
    #[serde(rename = "depend_on")]
    dependencies: Vec<String>,
    executable: String,
    #[serde(default)]
    args: Vec<String>,
    timeout_seconds: Option<u64>,
    rerun: Option<String>,
    #[serde(default)]
    creates: Vec<String>,
    #[serde(default)]
    outputs: Vec<String>,
}
struct Prepared {
    spec: LaunchSpec,
    timeout: Duration,
    outputs: Vec<String>,
    optional: bool,
}
fn visit(
    steps: &serde_json::Map<String, V>,
    id: &str,
    ordered: &mut Vec<String>,
    active: &mut BTreeSet<String>,
) -> Result<()> {
    part(id)?;
    if ordered.iter().any(|key| key == id) {
        return Ok(());
    }
    ensure!(
        active.len() + ordered.len() < 32 && active.insert(id.into()),
        "invalid setup dependency graph"
    );
    let step: Step =
        serde_json::from_value(steps.get(id).context("missing declared step")?.clone())?;
    ensure!(step.dependencies.len() <= 32, "too many setup dependencies");
    for dep in &step.dependencies {
        visit(steps, dep, ordered, active)?;
    }
    active.remove(id);
    ordered.push(id.into());
    Ok(())
}
pub(super) fn native_program(path: &Path) -> Result<()> {
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .context("invalid program")?
        .to_ascii_lowercase();
    ensure!(
        ![
            "java",
            "node",
            "python",
            "ruby",
            "perl",
            "deno",
            "bun",
            "php",
            "powershell",
            "pwsh",
            "cmd",
            "sh",
            "bash",
            "cscript",
            "wscript"
        ]
        .iter()
        .any(|prefix| name.starts_with(prefix)),
        "interpreter setup requires input binding"
    );
    Ok(())
}
pub(super) fn literal_arguments(spec: &LaunchSpec) -> Result<()> {
    ensure!(spec.args.len() <= 32, "too many setup arguments");
    for arg in &spec.args {
        ensure!(
            arg.len() <= 128
                && arg
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && arg
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b)),
            "setup argument requires file or interpreter binding"
        );
        match fs::symlink_metadata(spec.cwd.join(arg)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            _ => bail!("unbound setup input"),
        }
    }
    Ok(())
}
fn outputs_present(cwd: &Path, outputs: &[String]) -> Result<bool> {
    let mut present = true;
    for path in outputs {
        let mut p = cwd.to_owned();
        let mut pieces = path.split('/').peekable();
        while let Some(piece) = pieces.next() {
            part(piece)?;
            p.push(piece);
            match fs::symlink_metadata(&p) {
                Ok(m) => {
                    plain(&p, pieces.peek().is_some())?;
                    ensure!(
                        m.is_dir() || pieces.peek().is_none(),
                        "invalid setup output ancestor"
                    );
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    present = false;
                    break;
                }
                Err(e) => return Err(e.into()),
            }
        }
    }
    Ok(present)
}
impl Runtime {
    fn prepare_setup(&self, id: &str, name: &str) -> Result<(Vec<Prepared>, String)> {
        ensure!(
            !self.blocked
                && !self.running(id)
                && !self.retry.contains_key(id)
                && !self.saved.desired.contains(id),
            "stop service before setup"
        );
        self.validate_current()?;
        let mut m = self
            .inventory
            .services
            .get(id)
            .context("unknown service")?
            .clone();
        let setup = m
            .as_object_mut()
            .context("invalid manifest")?
            .remove("setup")
            .context("missing setup policy")?;
        ensure!(
            setup
                .as_object()
                .is_some_and(|o| o.len() == 2 && o.contains_key("nativeSubcommandsSha256")),
            "unsupported setup policy"
        );
        validate_policy(&m)?;
        let mut order = Vec::new();
        let steps = setup["steps"].as_object().context("missing setup steps")?;
        visit(steps, name, &mut order, &mut BTreeSet::new())?;
        let cfg = self.config_for_run(id)?;
        let cwd = self.run_path(id);
        let (program, _) = self.command(id)?;
        ensure!(
            m["executable"].is_string() && m.get("execservice").is_none(),
            "explicit setup program required"
        );
        native_program(&program)?;
        let mut file = fs::File::open(&program)?;
        ensure!(
            file.metadata()?.len() <= 512 * 1024 * 1024,
            "oversize setup executable"
        );
        let mut hash = Sha256::new();
        std::io::copy(&mut file, &mut hash)?;
        ensure!(
            setup["nativeSubcommandsSha256"] == format!("{:x}", hash.clone().finalize()),
            "native program not approved"
        );
        hash.update(serde_json::to_vec(&(
            &self.inventory.digest,
            id,
            name,
            &order,
        ))?);
        let mut tasks = Vec::new();
        let mut total = 0;
        for step in order {
            let s: Step = serde_json::from_value(steps[&step].clone())?;
            ensure!(
                Path::new(&s.executable) == program
                    || (m.get("executable").is_some() && m["executable"] == s.executable),
                "setup requires service executable"
            );
            let seconds = s.timeout_seconds.unwrap_or(30);
            total += seconds.min(301);
            ensure!(seconds > 0 && total <= 300, "setup timeout limit");
            let optional = match s.rerun.as_deref().unwrap_or("manual") {
                "manual" | "always" => false,
                "ifMissing" => true,
                _ => bail!("unsupported rerun policy"),
            };
            let outputs: Vec<_> = s.creates.into_iter().chain(s.outputs).collect();
            ensure!(
                outputs.len() <= 64 && (!optional || !outputs.is_empty()),
                "invalid setup outputs"
            );
            for path in &outputs {
                ensure!(
                    path.starts_with("data/"),
                    "setup outputs must be private service data"
                );
                for piece in path.split('/') {
                    part(piece)?;
                }
            }
            let spec = LaunchSpec {
                program: program.clone(),
                args: cfg.args(&s.args)?,
                cwd: cwd.clone(),
                env: cfg.env.clone(),
                ports: vec![],
                health: None,
                log_capacity: 1024,
                startup_timeout_ms: 5000,
                lease_path: Some(self.base.join("run").join(id).join("custody.lock")),
            };
            literal_arguments(&spec)?;
            tasks.push(Prepared {
                spec,
                timeout: Duration::from_secs(seconds),
                outputs,
                optional,
            });
        }
        Ok((tasks, format!("{:x}", hash.finalize())))
    }
    pub fn mcp_setup_binding(&self, id: &str, name: &str) -> Result<String> {
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        if id == "@localcert" {
            return self.certificate_binding(name);
        }
        self.setup_binding(id, name)
    }
    pub fn setup_binding(&self, id: &str, name: &str) -> Result<String> {
        Ok(self.prepare_setup(id, name)?.1)
    }
    pub fn apply_setup(
        &mut self,
        revision: u64,
        id: &str,
        name: &str,
        binding: &str,
    ) -> Result<()> {
        self.broker_effect_allowed()?;
        ensure!(
            self.setup_task.is_none() && revision == self.revision,
            "busy or stale setup request"
        );
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        if id == "@localcert" {
            return self.apply_certificate(name, binding);
        }
        let (tasks, actual) = self.prepare_setup(id, name)?;
        ensure!(binding == actual, "setup definition changed");
        let cfg = self.config_for_run(id)?;
        let cwd = self.materialize(id, &cfg)?;
        for task in &tasks {
            task.spec.validate()?;
            literal_arguments(&task.spec)?;
            outputs_present(&cwd, &task.outputs)?;
        }
        self.persist("setup_reserved", Some(id))?;
        for task in tasks {
            self.verify_run(id, &cfg)?;
            if outputs_present(&cwd, &task.outputs)? && task.optional {
                continue;
            }
            literal_arguments(&task.spec)?;
            ensure!(
                self.setup_binding(id, name)? == binding,
                "changed setup inputs"
            );
            self.broker_effect_allowed()?;
            OwnedService::run_task(&self.custodian, task.spec, task.timeout)?;
            self.verify_run(id, &cfg)?;
            ensure!(
                outputs_present(&cwd, &task.outputs)?,
                "missing declared setup output"
            );
        }
        self.persist("setup_completed", Some(id))
    }
}

#[test]
fn interpreter_entry_points_require_separate_input_binding() {
    for path in ["java", "java.exe", "Node.EXE", "nodejs", "python3"] {
        assert!(native_program(Path::new(path)).is_err());
    }
}
