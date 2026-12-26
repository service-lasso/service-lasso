//! Stopped generated owners only. No import, execution, or write to source files.
use super::*;
use std::{
    collections::BTreeSet,
    ffi::CString,
    fs::File,
    os::unix::{
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawFd, FromRawFd},
    },
};
type Members = serde_json::Map<String, Value>;
const LOCK: &str = "workspace/.service-lasso/mcp/operations.json.lock";
const STAGE: &str = "return-staged";
const READY: &str = "return-protected";

fn private(dir: &File) -> Result<()> {
    let m = dir.metadata()?;
    ensure!(
        m.is_dir() && m.uid() == unsafe { libc::geteuid() } && m.mode() & 0o7777 == 0o700,
        "private directory required"
    );
    Ok(())
}

fn lock(root: &Path) -> Result<Vec<u8>> {
    let raw = read(root, LOCK)?;
    let owner = lasso_state::decode_bounded_json(&raw)?;
    ensure!(
        owner["pid"].as_i64() == Some(unsafe { libc::getppid() } as i64)
            && owner["nonce"]
                .as_str()
                .is_some_and(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())),
        "reference lock required"
    );
    Ok(raw)
}

fn child(parent: &File, name: &str, create: bool) -> Result<File> {
    let name = CString::new(name)?;
    if create {
        // SAFETY: parent remains held and name is one validated, terminated component.
        let rc = unsafe { libc::mkdirat(parent.as_raw_fd(), name.as_ptr(), 0o700) };
        if rc != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        parent.sync_all()?;
    }
    // SAFETY: valid held directory and a single, nonredirecting name.
    let fd = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            libc::O_DIRECTORY | libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW,
        )
    };
    if fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    // SAFETY: success above transferred this fresh descriptor to the caller.
    let dir = unsafe { File::from_raw_fd(fd) };
    private(&dir)?;
    Ok(dir)
}

fn write_member(
    stage: &File,
    name: &str,
    data: &[u8],
    created: &mut BTreeSet<PathBuf>,
) -> Result<()> {
    let mut parts = name.split('/').peekable();
    let mut folder = PathBuf::new();
    let mut parent = stage.try_clone()?;
    while let Some(part) = parts.next() {
        if parts.peek().is_some() {
            folder.push(part);
            parent = child(&parent, part, created.insert(folder.clone()))?;
            continue;
        }
        let leaf = CString::new(part)?;
        // SAFETY: held parent, validated single-component name, exclusive new file.
        let fd = unsafe {
            libc::openat(
                parent.as_raw_fd(),
                leaf.as_ptr(),
                libc::O_WRONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_CREAT | libc::O_EXCL,
                0o600,
            )
        };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        // SAFETY: fresh descriptor from openat above.
        let mut file = unsafe { File::from_raw_fd(fd) };
        file.write_all(data)?;
        file.sync_all()?;
        parent.sync_all()?;
    }
    Ok(())
}

fn closed(dir: &Path, prefix: &Path, expected: &mut BTreeSet<PathBuf>) -> Result<()> {
    for item in fs::read_dir(dir.join(prefix))? {
        let item = item?;
        let relative = prefix.join(item.file_name());
        ensure!(expected.remove(&relative), "extra snapshot entry");
        let m = fs::symlink_metadata(item.path())?;
        safe(&item.path(), m.is_dir())?;
        ensure!(
            m.mode() & 0o7777 == if m.is_dir() { 0o700 } else { 0o600 },
            "snapshot mode changed"
        );
        if m.is_dir() {
            closed(dir, &relative, expected)?
        }
    }
    Ok(())
}

fn missing_members(dir: &Path, entries: &Members) -> Result<BTreeSet<PathBuf>> {
    let mut expected = BTreeSet::new();
    for name in entries.keys().map(String::as_str).chain(["INVENTORY.json"]) {
        expected.extend(
            Path::new(name)
                .ancestors()
                .filter(|p| !p.as_os_str().is_empty())
                .map(Path::to_path_buf),
        );
    }
    closed(dir, Path::new(""), &mut expected)?;
    Ok(expected)
}

fn verify(
    root: &Path,
    dir: &Path,
    held: &File,
    entries: &Members,
    original: &[u8],
    guard: &[u8],
) -> Result<()> {
    let check_name = || -> Result<()> {
        private(held)?;
        let m = fs::symlink_metadata(dir)?;
        let actual = held.metadata()?;
        ensure!(
            m.dev() == actual.dev() && m.ino() == actual.ino(),
            "snapshot replaced"
        );
        Ok(())
    };
    check_name()?;
    let expected = missing_members(dir, entries)?;
    ensure!(expected.is_empty(), "snapshot incomplete");
    for (name, pin) in entries {
        let raw = read(root, name)?;
        ensure!(
            hash(&raw) == *pin && read(dir, name)? == raw,
            "snapshot content changed"
        );
    }
    ensure!(
        read(dir, "INVENTORY.json")? == original
            && read(root, "INVENTORY.json")? == original
            && lock(root)? == guard,
        "inventory or owner changed"
    );
    check_name()
}

pub(super) fn capture(
    root: &Path,
    mode: &str,
    entries: &Members,
    original: &[u8],
    guard: &[u8],
) -> Result<()> {
    let owner = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(root)?;
    private(&owner)?;
    ensure!(lock(root)? == guard, "previous owner changed");
    if matches!(
        mode,
        "pause-operator" | "restore-operator" | "resume-operator"
    ) {
        return restore_operator(&owner, root, mode, entries, original, guard);
    }
    let inspect = mode == "verify-return";
    let name = if inspect { READY } else { STAGE };
    let other = if inspect { STAGE } else { READY };
    ensure!(
        matches!(fs::symlink_metadata(root.join(other)),Err(e) if e.kind()==std::io::ErrorKind::NotFound),
        "conflicting snapshot"
    );
    let create = matches!(mode, "snapshot" | "pause-snapshot" | "pause-prefix");
    let stage = child(&owner, name, create)?;
    let resume = matches!(mode, "resume-prefix" | "pause-resumed");
    if create || resume {
        let mut created = BTreeSet::new();
        let mut copied = 0;
        let mut ordered: Vec<_> = entries.iter().collect();
        ordered.sort_unstable_by(|a, b| a.0.cmp(b.0));
        if create {
            write_member(&stage, "INVENTORY.json", original, &mut created)?;
        } else {
            // Count only complete, contiguous members. verify() independently
            // checks closure, all bytes, held directory, original inventory and lock.
            let dir = root.join(STAGE);
            let missing = missing_members(&dir, entries)?;
            let mut prefix = Members::new();
            for &(member, pin) in &ordered {
                let path = Path::new(member);
                if missing.contains(path) {
                    break;
                }
                prefix.insert(member.clone(), pin.clone());
                created.extend(
                    path.ancestors()
                        .skip(1)
                        .filter(|p| !p.as_os_str().is_empty())
                        .map(Path::to_path_buf),
                );
            }
            ensure!(
                !prefix.is_empty() && prefix.len() < entries.len(),
                "partial snapshot required"
            );
            verify(root, &dir, &stage, &prefix, original, guard)?;
            copied = prefix.len();
        }
        for (index, (member, pin)) in ordered.into_iter().enumerate().skip(copied) {
            let bytes = read(root, member)?;
            ensure!(hash(&bytes) == *pin, "source changed");
            write_member(&stage, member, &bytes, &mut created)?;
            if mode == "pause-prefix" && index == 1 {
                stage.sync_all()?;
                println!("PREFIX");
                std::io::stdout().flush()?;
                loop {
                    std::thread::park();
                }
            }
        }
        stage.sync_all()?;
    }
    verify(root, &root.join(name), &stage, entries, original, guard)?;
    if matches!(mode, "pause-snapshot" | "pause-resumed") {
        println!("STAGED");
        std::io::stdout().flush()?;
        loop {
            std::thread::park()
        }
    }
    if !inspect {
        publish(&owner, STAGE, READY)?;
        verify(root, &root.join(READY), &stage, entries, original, guard)?;
    }
    println!(
        "{}",
        json!({"snapshot":"verified","members":entries.len(),"adoption":false})
    );
    Ok(())
}
pub(super) fn guard(root: &Path) -> Result<Vec<u8>> {
    lock(root)
}

fn publish(owner: &File, source: &str, destination: &str) -> Result<()> {
    let from = CString::new(source)?;
    let to = CString::new(destination)?;
    // SAFETY: both fixed names are relative to the same held private root.
    let result = unsafe {
        libc::renameat2(
            owner.as_raw_fd(),
            from.as_ptr(),
            owner.as_raw_fd(),
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    owner.sync_all()?;
    Ok(())
}

fn restore_operator(
    owner: &File,
    root: &Path,
    mode: &str,
    entries: &Members,
    original: &[u8],
    guard: &[u8],
) -> Result<()> {
    const STAGED: &str = "writer-staged";
    const TARGET: &str = "writer-trial";
    let base = root.join(READY);
    let source = child(owner, READY, false)?;
    let check_source = || -> Result<()> {
        ensure!(
            matches!(fs::symlink_metadata(root.join(STAGE)), Err(e) if e.kind()==std::io::ErrorKind::NotFound),
            "conflicting snapshot"
        );
        verify(root, &base, &source, entries, original, guard)
    };
    check_source()?;
    ensure!(
        matches!(fs::symlink_metadata(root.join(TARGET)), Err(e) if e.kind()==std::io::ErrorKind::NotFound),
        "previous operator destination exists"
    );
    // The complete source inventory was validated by the stopped reader.
    // Path-bound Broker records are never portable operator state.
    let selected: Members = entries
        .iter()
        .filter(|(name, _)| !name.starts_with("workspace/.service-lasso/secretsbroker/"))
        .map(|(name, pin)| (name.clone(), pin.clone()))
        .collect();
    ensure!(
        !selected.is_empty() && selected.len() < entries.len(),
        "invalid operator selection"
    );
    let create = mode != "resume-operator";
    let stage = child(owner, STAGED, create)?;
    if create {
        let mut created = BTreeSet::new();
        for (member, pin) in &selected {
            let bytes = read(&base, member)?;
            ensure!(hash(&bytes) == *pin, "operator input changed");
            write_member(&stage, member, &bytes, &mut created)?;
        }
        stage.sync_all()?;
    }
    let check_copy = |name: &str| -> Result<()> {
        let dir = root.join(name);
        let identity = || -> Result<()> {
            private(&stage)?;
            let named = fs::symlink_metadata(&dir)?;
            let held = stage.metadata()?;
            ensure!(
                named.dev() == held.dev() && named.ino() == held.ino(),
                "operator root replaced"
            );
            Ok(())
        };
        identity()?;
        let mut expected = BTreeSet::new();
        for member in selected.keys() {
            expected.extend(
                Path::new(member)
                    .ancestors()
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(Path::to_owned),
            );
        }
        closed(&dir, Path::new(""), &mut expected)?;
        ensure!(expected.is_empty(), "operator tree incomplete");
        for (member, pin) in &selected {
            ensure!(
                hash(&read(&dir, member)?) == *pin,
                "operator content changed"
            );
        }
        check_source()?;
        identity()
    };
    check_copy(STAGED)?;
    if mode == "pause-operator" {
        println!("OPERATOR");
        std::io::stdout().flush()?;
        loop {
            std::thread::park();
        }
    }
    // A complete stage may have lost its writer before the last fsync.
    // Confirm data and bottom-up directory durability before publication.
    if !create {
        for (member, pin) in &selected {
            ensure!(
                hash(&read_member(&root.join(STAGED), member, true)?) == *pin,
                "resumed member changed"
            );
        }
        owner.sync_all()?;
        check_copy(STAGED)?;
    }
    publish(owner, STAGED, TARGET)?;
    check_copy(TARGET)?;
    println!(
        "{}",
        json!({"operator":"restored","members":selected.len(),"adoption":false})
    );
    Ok(())
}
