#![cfg(target_os = "linux")]
//! Generated-only directory no-replace observation; interruption unproven.
use std::{ffi::CString, fs::{self, File, OpenOptions}, io, os::unix::{fs::{MetadataExt, OpenOptionsExt}, io::AsRawFd}, path::Path};

fn dir(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC).open(path)?;
    if !file.metadata()?.is_dir() { return Err(io::Error::other("type")); }
    Ok(file)
}
fn id(file: &File) -> io::Result<(u64, u64)> {
    let meta = file.metadata()?;
    if !meta.is_dir() || meta.ino() == 0 { return Err(io::Error::other("identity")); }
    Ok((meta.dev(), meta.ino()))
}
fn same(path: &Path, held: &File) -> io::Result<()> {
    if id(&dir(path)?)? != id(held)? { return Err(io::Error::other("identity")); }
    Ok(())
}
fn names(path: &Path, expected: &[&str]) -> io::Result<()> {
    let mut actual = fs::read_dir(path)?.map(|entry| entry.map(|x| x.file_name())).collect::<io::Result<Vec<_>>>()?;
    actual.sort();
    let mut expected = expected.iter().map(std::ffi::OsString::from).collect::<Vec<_>>(); expected.sort();
    if actual != expected { return Err(io::Error::other("namespace")); }
    Ok(())
}
fn payload(path: &Path, expected: &[u8]) -> io::Result<(u64, u64, u32, u32, u32)> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.file_type().is_symlink() || meta.nlink() != 1 || fs::read(path)? != expected {
        return Err(io::Error::other("content"));
    }
    Ok((meta.dev(), meta.ino(), meta.mode(), meta.uid(), meta.gid()))
}
fn security(file: &File) -> io::Result<(u32, u32, u32)> {
    let meta = file.metadata()?;
    Ok((meta.mode(), meta.uid(), meta.gid()))
}
fn publish(source_parent: &File, source: &str, dest_parent: &File, dest: &str) -> io::Result<()> {
    let source = CString::new(source).map_err(io::Error::other)?;
    let dest = CString::new(dest).map_err(io::Error::other)?;
    let status = unsafe { libc::renameat2(source_parent.as_raw_fd(), source.as_ptr(), dest_parent.as_raw_fd(), dest.as_ptr(), libc::RENAME_NOREPLACE) };
    if status == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}
fn absent(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        _ => Err(io::Error::other("present")),
    }
}

#[test]
fn generated_nonempty_directory_publication() -> io::Result<()> {
    let root = tempfile::tempdir()?.keep(); // retain any uncertain fixture
    let source_parent = root.join("source-parent"); let dest_parent = root.join("dest-parent");
    fs::create_dir(&source_parent)?; fs::create_dir(&dest_parent)?;
    let retained = source_parent.join("collision"); let candidate = source_parent.join("candidate");
    let target = dest_parent.join("occupied"); let published = dest_parent.join("published");
    for child in [&retained, &candidate, &target] { fs::create_dir(child)?; }
    fs::write(retained.join("payload"), b"collision")?;
    fs::write(candidate.join("payload"), b"candidate")?;
    fs::write(target.join("payload"), b"target")?;
    let root_handle = dir(&root)?; let source_handle = dir(&source_parent)?;
    let dest_handle = dir(&dest_parent)?; let collision_handle = dir(&retained)?;
    let candidate_handle = dir(&candidate)?; let target_handle = dir(&target)?;
    let device = id(&source_handle)?.0;
    if [id(&root_handle)?.0, id(&dest_handle)?.0, id(&candidate_handle)?.0,
        id(&collision_handle)?.0, id(&target_handle)?.0].iter().any(|value| *value != device) {
        return Err(io::Error::other("volume"));
    }
    same(&root, &root_handle)?; same(&source_parent, &source_handle)?; same(&dest_parent, &dest_handle)?;
    same(&retained, &collision_handle)?; same(&candidate, &candidate_handle)?; same(&target, &target_handle)?;
    names(&source_parent, &["candidate", "collision"])?; names(&dest_parent, &["occupied"])?;
    for child in [&retained, &candidate, &target] { names(child, &["payload"])?; }
    let collision_file = payload(&retained.join("payload"), b"collision")?;
    let candidate_file = payload(&candidate.join("payload"), b"candidate")?;
    let target_file = payload(&target.join("payload"), b"target")?;
    let security_before = [security(&root_handle)?, security(&source_handle)?, security(&dest_handle)?,
        security(&collision_handle)?, security(&candidate_handle)?, security(&target_handle)?];
    match publish(&source_handle, "collision", &dest_handle, "occupied") {
        Err(error) if error.raw_os_error() == Some(libc::EEXIST) => (),
        _ => return Err(io::Error::other("collision")),
    }
    same(&retained, &collision_handle)?; same(&target, &target_handle)?;
    payload(&retained.join("payload"), b"collision")?; payload(&target.join("payload"), b"target")?;
    names(&source_parent, &["candidate", "collision"])?; names(&dest_parent, &["occupied"])?;
    publish(&source_handle, "candidate", &dest_handle, "published")?;
    absent(&candidate)?; same(&published, &candidate_handle)?;
    same(&root, &root_handle)?; same(&source_parent, &source_handle)?; same(&dest_parent, &dest_handle)?;
    same(&retained, &collision_handle)?; same(&target, &target_handle)?;
    names(&root, &["dest-parent", "source-parent"])?; names(&source_parent, &["collision"])?;
    names(&dest_parent, &["occupied", "published"])?;
    for child in [&retained, &published, &target] { names(child, &["payload"])?; }
    if payload(&retained.join("payload"), b"collision")? != collision_file
        || payload(&published.join("payload"), b"candidate")? != candidate_file
        || payload(&target.join("payload"), b"target")? != target_file
        || security_before != [security(&root_handle)?, security(&source_handle)?, security(&dest_handle)?,
            security(&collision_handle)?, security(&candidate_handle)?, security(&target_handle)?] {
        return Err(io::Error::other("changed"));
    }
    // Remove only this verified, generated tree after all identity/content checks.
    for child in [&retained, &published, &target] { fs::remove_file(child.join("payload"))?; fs::remove_dir(child)?; }
    fs::remove_dir(&source_parent)?; fs::remove_dir(&dest_parent)?; fs::remove_dir(&root)?;
    println!("\nDIRECTORY_PUBLICATION=observed;interruption=unavailable");
    Ok(())
}
