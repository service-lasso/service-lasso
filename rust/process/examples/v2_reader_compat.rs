//! Explicit previous-producer probe; no API lease/control is minted here.
use lasso_process::{terminal::OwnedTerminal, LaunchSpec};
use std::{
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    assert_eq!(args.len(), 4);
    let launch = LaunchSpec {
        program: PathBuf::from(&args[2]),
        lease_path: None,
        args: vec!["pty".into()],
        cwd: PathBuf::from(&args[3]),
        env: Default::default(),
        ports: vec![],
        health: None,
        log_capacity: 4096,
        startup_timeout_ms: 3000,
    };
    let mut owner = OwnedTerminal::start(&PathBuf::from(&args[1]), launch, 30, 100).unwrap();
    let error = match owner.read_v2() {
        Ok(_) => panic!("missing metadata admitted"),
        Err(error) => error,
    };
    assert_eq!(error.to_string(), "terminal v2 metadata unavailable");
    assert!(owner.finish_v2().is_err());
    assert!(owner.status().unwrap().running);
    // Deliberate legacy compatibility call, never an API fallback.
    owner.input(b"legacy-explicit\n").unwrap();
    let mut seen = Vec::new();
    let end = Instant::now() + Duration::from_secs(4);
    while !String::from_utf8_lossy(&seen).contains("accepted=legacy-explicit") {
        seen.extend(owner.read().unwrap().bytes);
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(5));
    }
    owner.stop().unwrap();
    println!("{{\"v2MissingMetadataRefused\":true,\"legacyExplicitlyAvailable\":true,\"childOwned\":true}}");
}
