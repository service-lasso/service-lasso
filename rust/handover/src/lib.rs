//! Linux-only interoperability proof. No API accepts an existing workspace.
#![cfg(target_os = "linux")]
use anyhow::{Context, Result, ensure};
use chrono::{DateTime, SecondsFormat, Utc};
use rustix::fs::{AtFlags, Mode, OFlags, open, openat, unlinkat};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};

const LOCK: &str = "workspace-lifecycle.lock";
const STATE: &str = ".service-lasso";
const DIRECTORY: OFlags = OFlags::DIRECTORY
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC)
    .union(OFlags::RDONLY);

fn identity() -> Result<serde_json::Value> {
    let stat = fs::read_to_string("/proc/self/stat")?;
    let ticks = stat
        .rsplit_once(')')
        .context("invalid stat")?
        .1
        .split_ascii_whitespace()
        .nth(19)
        .context("missing start time")?
        .parse::<u64>()?;
    let system = fs::read_to_string("/proc/stat")?;
    let boot = system
        .lines()
        .find_map(|line| line.strip_prefix("btime "))
        .context("missing boot time")?
        .parse::<u64>()?;
    let frequency = rustix::param::clock_ticks_per_second();
    ensure!(frequency > 0 && boot > 0, "missing clock identity");
    // Match JavaScript Date TimeClip, including its millisecond truncation.
    let ms = ((boot as f64 + ticks as f64 / frequency as f64) * 1000.) as i64;
    let created = DateTime::<Utc>::from_timestamp_millis(ms).context("invalid creation time")?;
    let executable = fs::read_link("/proc/self/exe")?;
    let executable = executable.to_str().context("ambiguous executable")?;
    ensure!(
        executable.len() <= 4096 && !executable.ends_with(" (deleted)"),
        "unusable executable"
    );
    let args = fs::read_to_string("/proc/self/cmdline")?;
    let command = args
        .split(|c: char| c == '\0' || c.is_whitespace() || c == '\u{feff}')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    ensure!(
        !command.is_empty() && !args.contains('\u{85}'),
        "ambiguous command"
    );
    Ok(
        json!({"pid":std::process::id(),"createdAt":created.to_rfc3339_opts(SecondsFormat::Millis,true),
        "executablePath":executable,"commandHash":format!("{:x}",Sha256::digest(command.as_bytes()))}),
    )
}

fn same(a: &File, b: &File) -> Result<bool> {
    let a = a.metadata()?;
    let b = b.metadata()?;
    Ok(a.dev() == b.dev() && a.ino() == b.ino())
}
fn private(f: &File) -> Result<()> {
    let m = f.metadata()?;
    ensure!(
        m.uid() == rustix::process::geteuid().as_raw() && m.mode() & 0o077 == 0,
        "private ownership required"
    );
    Ok(())
}
/// The caller decides when to remove the disposable tree after both owners
/// have stopped. Never automatically delete a replaced or disputed lock.
pub struct Rehearsal {
    path: PathBuf,
    root: File,
    state: File,
    held: Option<(File, Vec<u8>)>,
}
impl Rehearsal {
    pub fn create() -> Result<Self> {
        let temp = tempfile::Builder::new()
            .prefix("lasso-handover-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")?;
        let path = temp.keep();
        fs::DirBuilder::new().mode(0o700).create(path.join(STATE))?;
        let root = File::from(open(&path, DIRECTORY, Mode::empty())?);
        let state = File::from(openat(&root, STATE, DIRECTORY, Mode::empty())?);
        let r = Self {
            path,
            root,
            state,
            held: None,
        };
        r.verify()?;
        Ok(r)
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    fn verify(&self) -> Result<()> {
        private(&self.root)?;
        private(&self.state)?;
        let current = File::from(open(&self.path, DIRECTORY, Mode::empty())?);
        let sub = File::from(openat(&current, STATE, DIRECTORY, Mode::empty())?);
        ensure!(
            same(&current, &self.root)? && same(&sub, &self.state)?,
            "workspace replaced"
        );
        Ok(())
    }
    pub fn acquire(&mut self) -> Result<()> {
        ensure!(self.held.is_none(), "already held");
        self.verify()?;
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|_| anyhow::anyhow!("entropy unavailable"))?;
        let bytes = serde_json::to_vec(
            &json!({"version":1,"token":format!("{:032x}",u128::from_be_bytes(random)),
            "pid":std::process::id(),"identity":identity()?,"acquiredAt":Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true)}),
        )?;
        let mut file = File::from(openat(
            &self.state,
            LOCK,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )?);
        private(&file)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        self.state.sync_all()?;
        self.held = Some((file, bytes));
        self.check()
    }
    pub fn check(&self) -> Result<()> {
        self.verify()?;
        let (held, bytes) = self.held.as_ref().context("no lock")?;
        let current = File::from(openat(
            &self.state,
            LOCK,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )?);
        private(&current)?;
        ensure!(
            same(held, &current)? && current.metadata()?.nlink() == 1,
            "lock replaced"
        );
        let mut observed = Vec::new();
        current
            .take(bytes.len() as u64 + 1)
            .read_to_end(&mut observed)?;
        ensure!(&observed == bytes, "owner record changed");
        Ok(())
    }
    pub fn release(&mut self) -> Result<()> {
        self.check()?;
        unlinkat(&self.state, LOCK, AtFlags::empty())?;
        self.held = None;
        self.state.sync_all()?;
        Ok(())
    }
}
