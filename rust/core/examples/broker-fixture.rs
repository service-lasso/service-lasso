//! Private generated consumer: observes an environment value without writing it.
use sha2::{Digest, Sha256};
fn inspect_native_state(path: &std::path::Path, token: &[u8], count: &mut usize) {
    for entry in std::fs::read_dir(path).unwrap() {
        let entry = entry.unwrap();
        let meta = entry.file_type().unwrap();
        assert!(!meta.is_symlink());
        if meta.is_dir() {
            inspect_native_state(&entry.path(), token, count);
        } else if meta.is_file() {
            *count += 1;
            assert!(*count <= 256);
            match std::fs::read(entry.path()) {
                Ok(bytes) => {
                    assert!(bytes.len() <= 4 * 1024 * 1024);
                    assert!(
                        !bytes.windows(token.len()).any(|w| w == token),
                        "private native value persisted"
                    );
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(_) => panic!("private state scan unavailable"),
            }
        }
    }
}
fn main() {
    assert!(std::env::var_os("PATH").is_none());
    assert!(std::env::var_os("SECRETSBROKER_API_TOKEN").is_none());
    assert!(std::env::var_os("SECRETSBROKER_LAUNCH_IDENTITY_SIGNING_KEY").is_none());
    if std::env::args().nth(1).as_deref() == Some("consumer") {
        let token = std::env::var("TOKEN").unwrap();
        assert!((16..=4096).contains(&token.len()));
        let cwd = std::env::current_dir().unwrap();
        let native = cwd
            .ancestors()
            .find(|p| p.file_name().is_some_and(|n| n == "native-state"))
            .unwrap();
        inspect_native_state(native, token.as_bytes(), &mut 0);
        let value = serde_json::json!({"digest":format!("{:x}",Sha256::digest(token.as_bytes())),"pid":std::process::id(),"optionalAbsent":std::env::var_os("OPTIONAL").is_none(),"nativeStatePrivate":true});
        std::fs::write("observed.json", value.to_string()).unwrap();
    } else {
        assert!(std::env::var_os("TOKEN").is_none());
        std::fs::write("ordinary-ready", b"owned").unwrap();
    }
    loop {
        std::thread::park();
    }
}
