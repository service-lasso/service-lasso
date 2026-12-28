#![cfg(target_os = "macos")]
// Real ordinary group owner. No PTY backend or HTTP admission is involved.
#[allow(dead_code)]
mod custody {
    include!("../src/custody.rs");
    pub fn alone(tree: &Tree) -> bool {
        tree.darwin_original
            .as_ref()
            .is_some_and(|v| v.dead_original_alone(&tree.child))
    }
    pub fn mismatches(tree: &Tree) -> bool {
        tree.darwin_original
            .as_ref()
            .is_some_and(|v| v.mismatches_refused(&tree.child))
    }
    pub fn foreign(first: &Tree, other: &Tree) -> bool {
        first
            .darwin_original
            .as_ref()
            .is_some_and(|v| !v.dead_original_alone(&other.child))
    }
}
use custody::Tree;
use lasso_process::LaunchSpec;
use std::{
    collections::BTreeMap,
    fs::File,
    os::fd::{AsRawFd, FromRawFd},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
fn root() -> PathBuf {
    let p = tempfile::Builder::new()
        .prefix("darwin2673-")
        .tempdir()
        .unwrap()
        .keep()
        .canonicalize()
        .unwrap();
    std::fs::write(p.join("generated"), b"ordinary-custody2673\n").unwrap();
    p
}
fn wait_file(p: &Path) {
    let end = Instant::now() + Duration::from_secs(5);
    while !p.is_file() {
        assert!(Instant::now() < end, "generated marker missing");
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn spec(root: &Path, leaf: bool) -> LaunchSpec {
    LaunchSpec {
        program: std::env::current_exe().unwrap().canonicalize().unwrap(),
        args: vec![
            "--exact".into(),
            "child_original".into(),
            "--nocapture".into(),
            "--test-threads=1".into(),
        ],
        cwd: root.into(),
        env: BTreeMap::from([
            ("PATH".into(), "".into()),
            ("D2673_ROOT".into(), root.display().to_string()),
            ("D2673_ROLE".into(), "original".into()),
            ("D2673_LEAF".into(), if leaf { "1" } else { "0" }.into()),
        ]),
        lease_path: None,
        ports: vec![],
        health: None,
        log_capacity: 4096,
        startup_timeout_ms: 5000,
    }
}
#[test]
fn child_original() {
    if std::env::var("D2673_ROLE").as_deref() != Ok("original") {
        return;
    }
    let root = PathBuf::from(std::env::var_os("D2673_ROOT").unwrap());
    let _leaf = if std::env::var("D2673_LEAF").as_deref() == Ok("1") {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "child_leaf", "--nocapture", "--test-threads=1"])
            .env("D2673_ROLE", "leaf")
            .stdin(Stdio::null())
            .spawn()
            .unwrap();
        // Original owner retains its Child; Tree retains group teardown authority.
        let pid = child.id();
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Some(pid)
    } else {
        None
    };
    std::fs::write(root.join("original-ready"), b"ready").unwrap();
    wait_file(&root.join("finish"));
}
#[test]
fn child_leaf() {
    if std::env::var("D2673_ROLE").as_deref() != Ok("leaf") {
        return;
    }
    let root = PathBuf::from(std::env::var_os("D2673_ROOT").unwrap());
    std::fs::write(root.join("leaf-ready"), std::process::id().to_string()).unwrap();
    loop {
        std::thread::sleep(Duration::from_secs(1));
    }
}
fn info(pid: u32) -> libc::proc_bsdinfo {
    let mut value: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of_val(&value) as i32;
    assert_eq!(
        unsafe {
            libc::proc_pidinfo(
                pid as i32,
                libc::PROC_PIDTBSDINFO,
                0,
                (&mut value as *mut libc::proc_bsdinfo).cast(),
                size,
            )
        },
        size
    );
    assert_eq!(value.pbi_pid, pid);
    assert_eq!(value.pbi_uid, unsafe { libc::geteuid() });
    value
}
struct Witness {
    queue: File,
    pid: u32,
}
impl Witness {
    fn hold(pid: u32, parent: u32, group: u32) -> Self {
        let before = info(pid);
        assert_eq!(before.pbi_ppid, parent);
        assert_eq!(before.pbi_pgid, group);
        let mut path = [0u8; 4096];
        let n =
            unsafe { libc::proc_pidpath(pid as i32, path.as_mut_ptr().cast(), path.len() as u32) };
        assert!(n > 0);
        let nul = path.iter().position(|b| *b == 0).unwrap();
        assert_eq!(
            Path::new(std::str::from_utf8(&path[..nul]).unwrap())
                .canonicalize()
                .unwrap(),
            std::env::current_exe().unwrap().canonicalize().unwrap()
        );
        let descriptor = unsafe { libc::kqueue() };
        assert!(descriptor >= 0);
        let queue = unsafe { File::from_raw_fd(descriptor) };
        assert_eq!(
            unsafe { libc::fcntl(descriptor, libc::F_SETFD, libc::FD_CLOEXEC) },
            0
        );
        let event = libc::kevent {
            ident: pid as libc::uintptr_t,
            filter: libc::EVFILT_PROC,
            flags: libc::EV_ADD | libc::EV_ONESHOT,
            fflags: libc::NOTE_EXIT,
            data: 0,
            udata: std::ptr::null_mut(),
        };
        assert_eq!(
            unsafe {
                libc::kevent(
                    queue.as_raw_fd(),
                    &event,
                    1,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null(),
                )
            },
            0
        );
        let after = info(pid);
        assert_eq!(
            (
                before.pbi_ppid,
                before.pbi_pgid,
                before.pbi_start_tvsec,
                before.pbi_start_tvusec
            ),
            (
                after.pbi_ppid,
                after.pbi_pgid,
                after.pbi_start_tvsec,
                after.pbi_start_tvusec
            )
        );
        Self { queue, pid }
    }
    fn alive(&self) {
        let mut event: libc::kevent = unsafe { std::mem::zeroed() };
        let timeout = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        assert_eq!(
            unsafe {
                libc::kevent(
                    self.queue.as_raw_fd(),
                    std::ptr::null(),
                    0,
                    &mut event,
                    1,
                    &timeout,
                )
            },
            0,
            "original process exited before control boundary"
        );
    }
    fn exited(self) {
        let mut event: libc::kevent = unsafe { std::mem::zeroed() };
        let timeout = libc::timespec {
            tv_sec: 5,
            tv_nsec: 0,
        };
        assert_eq!(
            unsafe {
                libc::kevent(
                    self.queue.as_raw_fd(),
                    std::ptr::null(),
                    0,
                    &mut event,
                    1,
                    &timeout,
                )
            },
            1
        );
        let (ident, filter) = (event.ident, event.filter);
        assert_eq!(ident, self.pid as libc::uintptr_t);
        assert_eq!(filter, libc::EVFILT_PROC);
        assert_eq!(event.flags & libc::EV_ERROR, 0);
        assert_ne!(event.fflags & libc::NOTE_EXIT, 0);
    }
}

#[test]
fn exited_original_only_has_positive_identity_and_foreign_controls() {
    let a = root();
    let b = root();
    let mut first = Tree::spawn(&spec(&a, false)).unwrap();
    let mut other = Tree::spawn(&spec(&b, false)).unwrap();
    wait_file(&a.join("original-ready"));
    wait_file(&b.join("original-ready"));
    let one = Witness::hold(first.child().id(), std::process::id(), first.child().id());
    let two = Witness::hold(other.child().id(), std::process::id(), other.child().id());
    assert!(!custody::alone(&first));
    assert!(!custody::alone(&other));
    std::fs::write(a.join("finish"), b"finish").unwrap();
    std::fs::write(b.join("finish"), b"finish").unwrap();
    one.exited();
    two.exited();
    assert!(custody::alone(&first));
    assert!(custody::alone(&other));
    assert!(custody::mismatches(&first));
    assert!(custody::mismatches(&other));
    assert!(custody::foreign(&first, &other));
    assert!(custody::foreign(&other, &first));
    first.stop().unwrap();
    other.stop().unwrap();
    first.stop().unwrap();
    other.stop().unwrap();
    assert!(!custody::alone(&first));
    assert!(!custody::alone(&other));
    std::fs::remove_dir_all(a).unwrap();
    std::fs::remove_dir_all(b).unwrap();
}
#[test]
fn exited_original_never_clears_a_live_group_member() {
    let r = root();
    let mut tree = Tree::spawn(&spec(&r, true)).unwrap();
    wait_file(&r.join("original-ready"));
    wait_file(&r.join("leaf-ready"));
    let pid = tree.child().id();
    let leaf = std::fs::read_to_string(r.join("leaf-ready"))
        .unwrap()
        .parse::<u32>()
        .unwrap();
    let original = Witness::hold(pid, std::process::id(), pid);
    let descendant = Witness::hold(leaf, pid, pid);
    assert!(!custody::alone(&tree));
    std::fs::write(r.join("finish"), b"finish").unwrap();
    original.exited();
    descendant.alive();
    assert!(!custody::alone(&tree));
    assert!(custody::mismatches(&tree));
    tree.stop().unwrap();
    descendant.exited();
    tree.stop().unwrap();
    std::fs::remove_dir_all(r).unwrap();
}
