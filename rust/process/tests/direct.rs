#![cfg(target_os = "linux")]
use lasso_process::{DirectStatus::*, LaunchSpec, OwnedService};
use std::{
    path::Path,
    time::{Duration, Instant},
};

fn custodian() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_lasso-process-custodian"))
}

fn spec(mode: &str) -> LaunchSpec {
    LaunchSpec {
        program: env!("CARGO_BIN_EXE_lasso-process-fixture").into(),
        lease_path: None,
        args: vec![mode.into()],
        cwd: std::env::current_dir().unwrap(),
        env: Default::default(),
        ports: vec![],
        health: None,
        log_capacity: 1024,
        startup_timeout_ms: 3000,
    }
}
fn wait(owner: &mut OwnedService, needle: &str) {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let s = owner.status().unwrap();
        assert!(!String::from_utf8_lossy(&s.stdout).contains("private"));
        if String::from_utf8_lossy(&s.stdout).contains(needle) {
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn opt_in_delivery_and_replacement() {
    let mut normal = OwnedService::start(custodian(), spec("direct-idle")).unwrap();
    assert_eq!(normal.direct(Some("private")).unwrap(), Unavailable);
    assert!(normal.status().unwrap().running);
    normal.stop().unwrap();
    let mut owner = OwnedService::start_direct(custodian(), spec("direct-read")).unwrap();
    assert_eq!(owner.direct(None).unwrap(), Available);
    assert!(lasso_process::valid_direct_input("\u{85}"));
    for bad in ["", "\u{feff}", " \t\n", "a\0b", &"🌐".repeat(1025)] {
        assert!(owner.direct(Some(bad)).is_err());
    }
    assert_eq!(
        owner.direct(Some("private🌐")).unwrap(),
        Accepted {
            bytes: 12,
            appended: true
        }
    );
    wait(&mut owner, "length=12");
    assert_eq!(
        owner.direct(Some("ok\n")).unwrap(),
        Accepted {
            bytes: 3,
            appended: false
        }
    );
    wait(&mut owner, "length=3");
    owner.stop().unwrap();
    assert!(owner.direct(Some("private")).is_err());
    let mut next = OwnedService::start_direct(custodian(), spec("direct-read")).unwrap();
    assert!(next.status().unwrap().stdout.is_empty());
    next.stop().unwrap();
}

#[test]
fn pressure_and_closed_reader_preserve_stop() {
    let mut owner = OwnedService::start_direct(custodian(), spec("direct-idle")).unwrap();
    let line = "x".repeat(2048);
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        assert!(Instant::now() < deadline);
        match owner.direct(Some(&line)).unwrap() {
            Busy => break,
            Accepted {
                bytes: 2049,
                appended: true,
            } => (),
            _ => panic!("unexpected delivery status"),
        }
    }
    assert!(owner.status().unwrap().running);
    owner.stop().unwrap();
    let mut owner = OwnedService::start_direct(custodian(), spec("direct-close")).unwrap();
    wait(&mut owner, "closed");
    assert_eq!(owner.direct(Some("private")).unwrap(), Unavailable);
    assert!(owner.status().unwrap().running);
    owner.stop().unwrap();
}
