//! Isolated Windows feasibility control. This is not a launcher implementation.
#![cfg(windows)]
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    process::Command,
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
};

fn identity(file: &File) -> (u32, u32, u32) {
    let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    assert_ne!(
        unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) },
        0
    );
    let info = unsafe { info.assume_init() };
    (
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    )
}

#[test]
fn private_image_loader_control() {
    if std::env::var_os("LASSO_PRIVATE_IMAGE_CHILD").is_some() {
        let file = File::open(std::env::current_exe().unwrap()).unwrap();
        let (volume, high, low) = identity(&file);
        println!("PRIVATE_IMAGE_ID={volume}:{high}:{low}");
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let private = temp.path().join("private");
    let owner = lasso_state::create_private_workspace(&private).unwrap();
    let image = private.join("isolated-test.exe");
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .share_mode(1)
        .open(&image)
        .unwrap();
    let mut source = File::open(std::env::current_exe().unwrap()).unwrap();
    let mut bytes = Vec::new();
    source.read_to_end(&mut bytes).unwrap();
    file.write_all(&bytes).unwrap();
    file.sync_all().unwrap();
    let expected = identity(&file);
    // Conflicting writes and deletion must be refused while the creation handle is held.
    assert!(OpenOptions::new().write(true).open(&image).is_err());
    assert!(fs::remove_file(&image).is_err());
    let result = Command::new(&image)
        .args(["--exact", "private_image_loader_control", "--nocapture"])
        .env("LASSO_PRIVATE_IMAGE_CHILD", "1")
        .output()
        .unwrap();
    assert!(result.status.success());
    let marker = format!(
        "PRIVATE_IMAGE_ID={}:{}:{}",
        expected.0, expected.1, expected.2
    );
    assert!(String::from_utf8(result.stdout).unwrap().contains(&marker));
    drop(file);
    drop(owner);
}
