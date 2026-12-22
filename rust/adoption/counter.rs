//! Disposable compatibility peer. A successful start commits one counter increment.
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::Write,
    path::PathBuf,
    time::Duration,
};
fn main() {
    let root = PathBuf::from(env::var_os("SERVICE_DATA_PATH").expect("service data path"));
    let record = root.join("counter");
    let value = fs::read_to_string(&record).unwrap();
    let count: u32 = value
        .strip_prefix("v1:")
        .unwrap()
        .trim_end()
        .parse()
        .unwrap();
    assert_eq!(value, format!("v1:{count}\n"));
    let pending = root.join("pending");
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&pending)
        .unwrap();
    writeln!(file, "v1:{}", count.checked_add(1).unwrap()).unwrap();
    file.sync_all().unwrap();
    drop(file);
    fs::rename(pending, record).unwrap();
    File::open(root).unwrap().sync_all().unwrap();
    std::thread::sleep(Duration::from_secs(120));
}
