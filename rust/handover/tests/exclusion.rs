#![cfg(target_os = "linux")]
use lasso_handover::Rehearsal;
use std::{fs, os::unix::fs::symlink};
#[test]
fn replaced_or_changed_lock_is_preserved() {
    let mut r = Rehearsal::create().unwrap();
    r.acquire().unwrap();
    assert!(r.acquire().is_err());
    let state = r.path().join(".service-lasso");
    let lock = state.join("workspace-lifecycle.lock");
    let saved = state.join("held");
    fs::rename(&lock, &saved).unwrap();
    fs::copy(&saved, &lock).unwrap();
    assert!(r.release().is_err());
    assert_eq!(fs::read(&lock).unwrap(), fs::read(&saved).unwrap());
    fs::remove_file(&lock).unwrap();
    fs::rename(&saved, &lock).unwrap();
    fs::write(&lock, "changed").unwrap();
    assert!(r.release().is_err());
    assert_eq!(fs::read_to_string(&lock).unwrap(), "changed");
    fs::remove_file(&lock).unwrap();
    fs::remove_dir(state).unwrap();
    fs::remove_dir(r.path()).unwrap();
}
#[test]
fn redirected_directory_and_existing_file_refuse_admission() {
    let mut r = Rehearsal::create().unwrap();
    let state = r.path().join(".service-lasso");
    let old = r.path().join("original");
    fs::rename(&state, &old).unwrap();
    symlink(&old, &state).unwrap();
    assert!(r.acquire().is_err());
    fs::remove_file(&state).unwrap();
    fs::rename(&old, &state).unwrap();
    let lock = state.join("workspace-lifecycle.lock");
    symlink("missing", &lock).unwrap();
    assert!(r.acquire().is_err());
    assert_eq!(fs::read_link(&lock).unwrap().to_str(), Some("missing"));
    fs::remove_file(&lock).unwrap();
    fs::write(&lock, "foreign").unwrap();
    assert!(r.acquire().is_err());
    assert_eq!(fs::read_to_string(&lock).unwrap(), "foreign");
    fs::remove_file(&lock).unwrap();
    fs::remove_dir(state).unwrap();
    fs::remove_dir(r.path()).unwrap();
}
