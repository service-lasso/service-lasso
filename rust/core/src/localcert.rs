//! Isolated Linux generation. No host trust or renewal.
use anyhow::{Result, ensure};
use lasso_catalog::{Host, Installer, resolve};
use lasso_process::{
    LaunchSpec,
    task::{Completion, OwnedTask, TaskState},
};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    time::Duration,
};
const MANIFEST: &[u8] = include_bytes!("../../../services/@localcert/service.json");
const POLICY: &str = "010996740f5a8705df1ac4c1aa44076a5a625439313714e526b03a62b667d113";
pub(crate) const ARCHIVE: &str = "08c9cd0ac2565721c5e4cc1fa4e6397adcc2205a1807c3c4ba0f7e14c9605e46";
pub(crate) const TOOL: &str = "6d31c65b03972c6dc4a14ab429f2928300518b26503f58723e532d1b0a3bbb52";
const FILES: [&str; 5] = [
    "rootCA.pem",
    "rootCA-key.pem",
    "mkcert.pfx",
    "mkcert.key",
    "mkcert.pem",
];
fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
pub(crate) fn admit(manifest: &[u8], step: &str) -> Result<usize> {
    ensure!(hash(manifest) == POLICY, "unreviewed localcert declaration");
    match step {
        "generate-pfx" => Ok(3),
        "generate-key-cert" => Ok(5),
        _ => anyhow::bail!("unsupported localcert step"),
    }
}
pub struct IsolatedStore {
    root: PathBuf,
    data: PathBuf,
    identity: (u64, u64, u32),
    inventory: BTreeMap<String, String>,
    acquired: bool,
    blocked: bool,
}
impl IsolatedStore {
    pub fn create(manifest: &[u8], step: &str) -> Result<Self> {
        admit(manifest, step)?;
        let dir = tempfile::Builder::new()
            .prefix("lasso-localcert-")
            .tempdir()?;
        Self::init(dir)
    }
    fn init(dir: tempfile::TempDir) -> Result<Self> {
        let root = dir.path().canonicalize()?;
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
        let data = root.join("data");
        fs::create_dir(&data)?;
        fs::set_permissions(&data, fs::Permissions::from_mode(0o700))?;
        let m = fs::symlink_metadata(&data)?;
        let _ = dir.keep();
        Ok(Self {
            root,
            data,
            identity: (m.dev(), m.ino(), m.uid()),
            inventory: BTreeMap::new(),
            acquired: false,
            blocked: false,
        })
    }
    pub fn data(&self) -> &Path {
        &self.data
    }
    fn snapshot(&self, generated: &[&str]) -> Result<BTreeMap<String, String>> {
        let m = fs::symlink_metadata(&self.data)?;
        ensure!(
            self.data.canonicalize()? == self.data
                && m.is_dir()
                && m.mode() & 0o077 == 0
                && (m.dev(), m.ino(), m.uid()) == self.identity,
            "store changed"
        );
        let mut rows = BTreeMap::new();
        for entry in fs::read_dir(&self.data)? {
            let p = entry?.path();
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            let m = fs::symlink_metadata(&p)?;
            ensure!(
                FILES.contains(&name)
                    && m.is_file()
                    && m.nlink() == 1
                    && m.uid() == self.identity.2
                    && (m.mode() & 0o077 == 0 || generated.contains(&name))
                    && (1..=65536).contains(&m.len()),
                "foreign store member"
            );
            use std::io::Read;
            let file = fs::File::open(&p)?;
            let opened = file.metadata()?;
            ensure!(
                (m.dev(), m.ino(), 1) == (opened.dev(), opened.ino(), opened.nlink()),
                "store member replaced"
            );
            // mkcert obeys the process umask. Tighten only the newly generated
            // members of this private 0700 directory, never an adopted file.
            if generated.contains(&name) {
                file.set_permissions(fs::Permissions::from_mode(m.mode() & 0o600))?;
            }
            let mut bytes = Vec::new();
            if generated.contains(&name) {
                file.sync_all()?;
            }
            file.take(65537).read_to_end(&mut bytes)?;
            ensure!(bytes.len() as u64 == m.len(), "store size changed");
            rows.insert(name.into(), hash(&bytes));
        }
        Ok(rows)
    }
    fn program(&mut self) -> Result<PathBuf> {
        let mut s = resolve(&serde_json::from_slice(MANIFEST)?, &Host::current())
            .map_err(anyhow::Error::from_boxed)?;
        s.sha256 = Some(ARCHIVE.into());
        let installer =
            Installer::new(&self.root.join("cache")).map_err(anyhow::Error::from_boxed)?;
        if !self.acquired {
            let cold = installer
                .acquire(&s, true, false)
                .map_err(anyhow::Error::from_boxed)?;
            ensure!(
                !cold.reused && cold.sha256 == ARCHIVE,
                "unexpected acquisition"
            );
            self.acquired = true;
        }
        let r = installer
            .acquire(&s, true, true)
            .map_err(anyhow::Error::from_boxed)?;
        let tool = r.command.with_file_name("mkcert");
        ensure!(
            r.reused
                && r.sha256 == ARCHIVE
                && tool.canonicalize()? == tool
                && tool.starts_with(self.root.join("cache"))
                && r.files.get("mkcert") == Some(&hash(&fs::read(&tool)?)),
            "unverified tool"
        );
        Ok(tool)
    }
    pub fn generate(&mut self, manifest: &[u8], step: &str, custodian: &Path) -> Result<usize> {
        self.generate_using(manifest, step, custodian, Self::program)
    }
    pub(crate) fn installed(
        stage: &Path,
        dest: &Path,
        custodian: &Path,
        mut verify: impl FnMut() -> Result<PathBuf>,
    ) -> Result<()> {
        let mut store = Self::init(
            tempfile::Builder::new()
                .prefix("localcert-")
                .tempdir_in(stage)?,
        )?;
        let count = store.generate_using(MANIFEST, "generate-key-cert", custodian, |_| verify())?;
        ensure!(
            count == 2 && store.snapshot(&[])? == store.inventory,
            "unconfirmed private store"
        );
        verify()?;
        ensure!(
            dest.canonicalize()? == dest && fs::read_dir(dest)?.next().is_none(),
            "occupied destination"
        );
        fs::File::open(&store.data)?.sync_all()?;
        // A directory rename cannot replace a nonempty directory. Never merge files.
        fs::rename(&store.data, dest)?;
        fs::File::open(dest.parent().unwrap())?.sync_all()?;
        // Leave unexpected evidence intact, including any foreign members.
        fs::remove_file(store.root.join("setup.lock"))?;
        fs::remove_dir(store.root)?;
        fs::File::open(stage)?.sync_all()?;
        Ok(())
    }
    fn generate_using(
        &mut self,
        manifest: &[u8],
        step: &str,
        custodian: &Path,
        mut source: impl FnMut(&mut Self) -> Result<PathBuf>,
    ) -> Result<usize> {
        let wanted = admit(manifest, step)?;
        ensure!(
            !self.blocked && self.snapshot(&[])? == self.inventory,
            "store drift or unsettled task"
        );
        self.blocked = true;
        let mut effects = 0;
        loop {
            let program = source(self)?;
            ensure!(self.snapshot(&[])? == self.inventory, "store changed");
            if self.inventory.len() >= wanted {
                break;
            }
            let (mut args, count) = if self.inventory.is_empty() {
                (vec!["-pkcs12", "-p12-file", "mkcert.pfx"], 3)
            } else {
                (
                    vec!["-key-file", "mkcert.key", "-cert-file", "mkcert.pem"],
                    5,
                )
            };
            args.extend(["-client", "*.typerefinery.localhost", "*.localhost"]);
            let home = self
                .data
                .to_str()
                .ok_or_else(|| anyhow::anyhow!("invalid private home"))?
                .to_owned();
            let spec = LaunchSpec {
                program,
                args: args.into_iter().map(String::from).collect(),
                cwd: self.data.clone(),
                env: BTreeMap::from([
                    ("CAROOT".into(), home.clone()),
                    ("HOME".into(), home.clone()),
                    ("TMPDIR".into(), home),
                    ("PATH".into(), String::new()),
                ]),
                lease_path: Some(self.root.join("setup.lock")),
                ports: vec![],
                health: None,
                log_capacity: 1024,
                startup_timeout_ms: 5000,
            };
            let mut job = OwnedTask::start(custodian, spec, Duration::from_secs(120))?;
            loop {
                match job.poll()? {
                    TaskState::Running => std::thread::sleep(Duration::from_millis(20)),
                    TaskState::Terminal(out) => {
                        ensure!(
                            out.completion() == Completion::Exited && out.exit_code() == Some(0),
                            "provider generation failed"
                        );
                        break;
                    }
                }
            }
            let rows = self.snapshot(&FILES[self.inventory.len()..count])?;
            ensure!(
                rows.len() == count
                    && FILES[..count].iter().all(|n| rows.contains_key(*n))
                    && self.inventory.iter().all(|(k, v)| rows.get(k) == Some(v)),
                "incomplete or replaced output"
            );
            self.inventory = rows;
            effects += 1;
        }
        self.blocked = false;
        Ok(effects)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restricted() {
        for key in [
            "install-root-ca",
            "renew",
            "-install",
            "",
            "generate-pfx --install",
        ] {
            assert!(admit(MANIFEST, key).is_err());
        }
        assert!(admit(b"{}", "generate-pfx").is_err());
        assert_eq!(admit(MANIFEST, "generate-key-cert").unwrap(), 5);
    }
}
