//! Build-bound native components. No runtime digest/key/path override exists.
use crate::information;
use lasso_catalog::Result;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
const NAMES: [&str; 3] = ["lasso-gateway", "lasso-api", "lasso-process-custodian"];
const LIMIT: u64 = 256 * 1024 * 1024;
fn require(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err("native distribution identity unavailable".into())
    }
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn plain(path: &Path) -> Result<()> {
    for part in path.ancestors() {
        let m = fs::symlink_metadata(part)?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            require(m.file_attributes() & 0x400 == 0)?;
        }
        require(!m.file_type().is_symlink())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            require(
                m.mode() & 0o022 == 0 && (m.uid() == unsafe { libc::geteuid() } || m.uid() == 0),
            )?;
        }
    }
    Ok(())
}
fn open(path: &Path, directory: bool) -> Result<File> {
    let m = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        require(m.file_attributes() & 0x400 == 0)?;
    }
    require(!m.file_type().is_symlink() && if directory { m.is_dir() } else { m.is_file() })?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(if directory { 3 } else { 1 });
        options.custom_flags(0x00200000);
        if directory {
            options.custom_flags(0x02200000);
        }
    }
    let file = options.open(path)?;
    let m = file.metadata()?;
    require(if directory {
        m.is_dir()
    } else {
        m.is_file() && m.len() <= LIMIT
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        require(directory || m.nlink() == 1)?;
    }
    Ok(file)
}
fn identity(file: &File) -> Result<Vec<u64>> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let m = file.metadata()?;
        Ok(vec![m.dev(), m.ino()])
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
        };
        let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
        require(
            unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } != 0,
        )?;
        let info = unsafe { info.assume_init() };
        Ok(vec![
            u64::from(info.dwVolumeSerialNumber),
            u64::from(info.nFileIndexHigh),
            u64::from(info.nFileIndexLow),
        ])
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = file;
        Err("native platform unavailable".into())
    }
}
fn bytes(file: &mut File, limit: u64) -> Result<Vec<u8>> {
    file.seek(SeekFrom::Start(0))?;
    let mut out = Vec::new();
    file.take(limit + 1).read_to_end(&mut out)?;
    require(out.len() as u64 <= limit)?;
    Ok(out)
}
struct Held {
    path: PathBuf,
    file: File,
    digest: String,
}
impl Held {
    fn check(&mut self) -> Result<()> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let m = self.file.metadata()?;
            require(
                m.uid() == unsafe { libc::geteuid() }
                    && m.mode() & 0o077 == 0
                    && m.mode() & 0o100 != 0,
            )?;
        }
        let named = open(&self.path, false)?;
        require(identity(&named)? == identity(&self.file)?)?;
        require(hash(&bytes(&mut self.file, LIMIT)?) == self.digest)
    }
}
pub struct Components {
    private: lasso_state::Workspace,
    root: File,
    root_path: PathBuf,
    held: Vec<Held>,
    // Windows denies deletion while held files/directories are open. Drop the
    // temporary tree only after every component, directory and lease handle.
    _temporary: tempfile::TempDir,
}
impl Components {
    pub fn load() -> Result<Self> {
        require(!information::SOURCE.is_empty() && !information::COMPONENT_DIGEST.is_empty())?;
        let executable = std::env::current_exe()?;
        let source = executable.parent().ok_or("distribution root missing")?;
        plain(source)?;
        let root = open(source, true)?;
        let mut manifest = open(&source.join("core-components.json"), false)?;
        let raw = bytes(&mut manifest, 65536)?;
        require(hash(&raw) == information::COMPONENT_DIGEST)?;
        let value = lasso_state::decode_bounded_json(&raw)?;
        require(
            value.as_object().is_some_and(|o| o.len() == 5)
                && value["schemaVersion"] == 1
                && value["version"] == information::VERSION
                && value["sourceRevision"] == information::SOURCE
                && value["host"] == information::HOST,
        )?;
        let entries = value["components"]
            .as_object()
            .ok_or("components missing")?;
        require(entries.len() == NAMES.len())?;
        let temporary = tempfile::Builder::new()
            .prefix("service-lasso-components-")
            .tempdir()?;
        #[cfg(not(windows))]
        let root_path = temporary.path().canonicalize()?.join("bundle");
        // Preserve the native workspace's refusal of verbatim Windows paths.
        // Descriptor traversal still rejects every reparse alias in the temp root.
        #[cfg(windows)]
        let root_path = std::path::absolute(temporary.path())?.join("bundle");
        let private = lasso_state::create_private_workspace(&root_path)?;
        // The OS temp parent may be sticky world-writable; the exclusively created
        // child is private and held. No untrusted name is appended to this root.
        let destination = open(&root_path, true)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let m = destination.metadata()?;
            require(m.uid() == unsafe { libc::geteuid() } && m.mode() & 0o077 == 0)?;
        }
        let mut held = Vec::new();
        for name in NAMES {
            let digest = entries
                .get(name)
                .and_then(|s| s.as_str())
                .ok_or("component digest missing")?;
            require(
                digest.len() == 64
                    && digest
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            )?;
            let basename = format!("{name}{}", std::env::consts::EXE_SUFFIX);
            let path = source.join(&basename);
            let mut original = open(&path, false)?;
            let content = bytes(&mut original, LIMIT)?;
            require(hash(&content) == digest)?;
            require(identity(&open(&path, false)?)? == identity(&original)?)?;
            let copied = root_path.join(basename);
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o500);
            }
            let mut output = options.open(&copied)?;
            output.write_all(&content)?;
            output.sync_all()?;
            drop(output);
            let file = open(&copied, false)?;
            let mut component = Held {
                path: copied,
                file,
                digest: digest.into(),
            };
            component.check()?;
            held.push(component);
        }
        require(identity(&open(source, true)?)? == identity(&root)?)?;
        require(hash(&bytes(&mut manifest, 65536)?) == information::COMPONENT_DIGEST)?;
        let mut selected = Self {
            _temporary: temporary,
            private,
            root: destination,
            root_path,
            held,
        };
        selected.check()?;
        Ok(selected)
    }
    pub fn check(&mut self) -> Result<()> {
        self.private.generation()?;
        require(identity(&open(&self.root_path, true)?)? == identity(&self.root)?)?;
        for component in &mut self.held {
            component.check()?;
        }
        Ok(())
    }
    pub fn retain(self) {
        let Self { _temporary, .. } = self;
        let _ = _temporary.keep();
    }
    pub fn gateway(&self) -> &Path {
        &self.held[0].path
    }
    pub fn policy(&self) -> &Path {
        &self.held[1].path
    }
    pub fn custodian(&self) -> &Path {
        &self.held[2].path
    }
}
