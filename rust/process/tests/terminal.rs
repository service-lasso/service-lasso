#![cfg(target_os = "linux")]
use lasso_process::{read_frame, terminal::OwnedTerminal, write_frame, LaunchSpec, Reply, Request};
use std::{
    io::BufReader,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
fn custodian() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_lasso-process-custodian"))
}
fn spec() -> LaunchSpec {
    LaunchSpec {
        program: env!("CARGO_BIN_EXE_lasso-process-fixture").into(),
        lease_path: None,
        args: vec!["pty".into()],
        cwd: std::env::current_dir().unwrap(),
        env: Default::default(),
        ports: vec![],
        health: None,
        log_capacity: 1024,
        startup_timeout_ms: 3000,
    }
}
fn until(owner: &mut OwnedTerminal, marker: &str) -> u64 {
    let deadline = Instant::now() + Duration::from_secs(4);
    let mut output = Vec::new();
    let mut lost = 0;
    while Instant::now() < deadline {
        let frame = owner.read().unwrap();
        assert!(frame.running && frame.bytes.len() <= 1024);
        lost += frame.dropped;
        output.extend(frame.bytes);
        if String::from_utf8_lossy(&output).contains(marker) {
            return lost;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("terminal marker deadline");
}
#[test]
fn real_terminal_dimensions_input_capture_and_teardown() {
    assert!(OwnedTerminal::start(custodian(), spec(), 0, 100).is_err());
    let mut owner = OwnedTerminal::start(custodian(), spec(), 30, 100).unwrap();
    until(&mut owner, "size=30x100");
    assert!(owner.input(&[]).is_err());
    assert!(owner.input(&[0; 4097]).is_err());
    assert!(owner.resize(1001, 10).is_err());
    owner.resize(43, 121).unwrap();
    owner.input(b"hello\n").unwrap();
    until(&mut owner, "size=43x121");
    owner.input(b"burst\n").unwrap();
    thread::sleep(Duration::from_millis(150));
    assert!(until(&mut owner, "end-burst") > 0);
    owner.stop().unwrap();
    assert!(owner.read().is_err());
}
#[test]
fn v2_final_capture_waits_for_real_pty_eof_after_stop_and_natural_exit() {
    for natural in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let ready = root.path().join("tail-ready");
        let mut launch = spec();
        launch.log_capacity = 8192;
        launch
            .env
            .insert("PTY_TAIL_READY".into(), ready.to_str().unwrap().into());
        let mut owner = OwnedTerminal::start(custodian(), launch, 33, 99).unwrap();
        assert!(owner.finish_v2().is_err());
        assert!(owner.status().unwrap().running);
        owner.read_v2().unwrap();
        assert!(owner.v2_admitted());
        owner
            .input_v2(if natural { b"finish\n" } else { b"tail\n" })
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(4);
        while !ready.exists() || (natural && owner.status().unwrap().running) {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
        // No intervening Screen read: the final capture owns the actual tail.
        let (ordinary, final_screen) = owner.finish_v2_accounted().unwrap();
        assert!(
            ordinary.stdout.is_empty() && ordinary.stderr.is_empty() && ordinary.terminal.is_none()
        );
        let counters = ordinary.output.unwrap().counts.unwrap();
        assert!(counters.stdout.eof && counters.stderr.eof);
        assert!(!final_screen.running && final_screen.dropped == 0);
        assert_eq!((final_screen.rows, final_screen.cols), (33, 99));
        assert!(String::from_utf8_lossy(&final_screen.bytes).contains("private-final-tail-witness"));
        assert!(owner.finish_v2().is_err());
        assert!(owner.read().is_err());
    }
}
#[test]
fn terminal_bytes_are_private_and_owner_eof_reaps_session() {
    let mut child = Command::new(custodian())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut request = |msg| {
        write_frame(&mut input, &msg).unwrap();
        let reply: Reply = serde_json::from_slice(&read_frame(&mut output).unwrap()).unwrap();
        reply.snapshot.unwrap()
    };
    let pid = request(Request::LaunchTerminal(Box::new(spec()), 30, 100)).pid;
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        let status = request(Request::Status);
        assert!(status.stdout.is_empty() && status.stderr.is_empty());
        assert!(!serde_json::to_string(&status.output)
            .unwrap()
            .contains("size="));
        if !request(Request::Screen).stdout.is_empty() {
            break;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(10));
    }
    drop(input);
    while child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(10));
    }
    assert!(child.wait().unwrap().success());
    assert!(!Path::new(&format!("/proc/{pid}")).exists());
}

#[test]
fn undrained_input_cannot_wedge_teardown() {
    let mut owner = OwnedTerminal::start(custodian(), spec(), 24, 80).unwrap();
    until(&mut owner, "size=24x80");
    owner.input(b"pause\n").unwrap();
    until(&mut owner, "paused");
    let start = Instant::now();
    let mut refused = false;
    for _ in 0..64 {
        if owner.input(&[b'x'; 4096]).is_err() {
            refused = true;
            break;
        }
    }
    assert!(refused);
    assert!(owner.stop().is_err());
    assert!(start.elapsed() < Duration::from_secs(6));
}

#[test]
fn v2_single_native_request_preserves_all_bytes_and_legacy_bound() {
    let root = tempfile::tempdir().unwrap();
    let mut launch = spec();
    launch.cwd = root.path().into();
    launch.args = vec!["pty-v2".into()];
    let mut owner = OwnedTerminal::start(custodian(), launch, 24, 80).unwrap();
    until(&mut owner, "v2-ready");
    assert!(owner.input(&[0; 4097]).is_err());
    assert!(owner.input_v2(&[]).is_err());
    assert!(owner.input_v2(&vec![0; 48_001]).is_err());
    let bytes: Vec<u8> = (0..48_000).map(|n| (n % 251) as u8).collect();
    owner.input_v2(&bytes).unwrap();
    until(&mut owner, "v2-received");
    assert_eq!(
        std::fs::read(root.path().join("v2-input-receipt")).unwrap(),
        bytes
    );
    let status = owner.status().unwrap();
    assert!(status.running && status.stdout.is_empty() && status.stderr.is_empty());
    owner.stop().unwrap();
}
#[test]
fn v2_backpressure_refusal_retains_custody_for_read_resize_and_stop() {
    let mut owner = OwnedTerminal::start(custodian(), spec(), 24, 80).unwrap();
    until(&mut owner, "size=24x80");
    owner.input(b"pause\n").unwrap();
    until(&mut owner, "paused");
    let start = Instant::now();
    assert!(owner.input_v2(&vec![b'x'; 48_000]).is_err());
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(owner.status().unwrap().running);
    owner.resize(30, 90).unwrap();
    owner.read().unwrap();
    owner.stop().unwrap();
}

#[test]
fn contradictory_unknown_missing_or_unrecognized_v2_replies_poison_before_another_input() {
    for mode in ["contradictory", "unknown", "missing", "other"] {
        let root = tempfile::tempdir().unwrap();
        let mut launch = spec();
        launch.cwd = root.path().into();
        launch.args = vec![mode.into()];
        let mut owner = OwnedTerminal::start(
            Path::new(env!("CARGO_BIN_EXE_lasso-process-v2-reply-fixture")),
            launch,
            24,
            80,
        )
        .unwrap();
        assert!(owner.input_v2(b"private").is_err());
        assert!(owner
            .input_v2(b"never resend")
            .unwrap_err()
            .to_string()
            .contains("poisoned"));
        assert!(owner.status().unwrap_err().to_string().contains("poisoned"));
        assert_eq!(
            std::fs::read_to_string(root.path().join("v2-requests")).unwrap(),
            "input\n"
        );
        assert!(owner.stop().is_err());
    }
}
#[test]
fn known_v2_refusal_does_not_exempt_legacy_input_from_poisoning() {
    let root = tempfile::tempdir().unwrap();
    let mut launch = spec();
    launch.cwd = root.path().into();
    launch.args = vec!["closed".into()];
    let mut owner = OwnedTerminal::start(
        Path::new(env!("CARGO_BIN_EXE_lasso-process-v2-reply-fixture")),
        launch,
        24,
        80,
    )
    .unwrap();
    assert!(owner.input(b"private").is_err());
    assert!(owner
        .input_v2(b"never resend")
        .unwrap_err()
        .to_string()
        .contains("poisoned"));
    assert_eq!(
        std::fs::read_to_string(root.path().join("v2-requests")).unwrap(),
        "input\n"
    );
    assert!(owner.stop().is_err());
}

#[test]
fn v2_screen_reports_kernel_geometry_and_activity_without_ordinary_status_fields() {
    let mut owner = OwnedTerminal::start(custodian(), spec(), 30, 100).unwrap();
    until(&mut owner, "size=30x100");
    let before = owner.read_v2().unwrap();
    assert_eq!((before.rows, before.cols), (30, 100));
    assert!(before.age >= before.idle);
    thread::sleep(Duration::from_millis(30));
    owner.resize_v2(43, 121).unwrap();
    owner.input_v2(b"size\n").unwrap();
    until(&mut owner, "size=43x121");
    let after = owner.read_v2().unwrap();
    assert_eq!((after.rows, after.cols), (43, 121));
    assert!(after.age - after.idle > before.age - before.idle);
    let ordinary = owner.status().unwrap();
    assert!(ordinary.terminal.is_none());
    assert!(serde_json::to_value(&ordinary)
        .unwrap()
        .get("terminal")
        .is_none());
    owner.stop().unwrap();
}
#[test]
fn v2_missing_metadata_refuses_without_implicit_legacy_fallback_or_new_input() {
    let root = tempfile::tempdir().unwrap();
    let mut launch = spec();
    launch.cwd = root.path().into();
    launch.args = vec!["closed".into()];
    let mut owner = OwnedTerminal::start(
        Path::new(env!("CARGO_BIN_EXE_lasso-process-v2-reply-fixture")),
        launch,
        24,
        80,
    )
    .unwrap();
    assert!(owner.read_v2().is_err());
    assert!(!root.path().join("v2-requests").exists());
    assert!(owner.status().unwrap().running);
    owner.read().unwrap();
    owner.stop().unwrap();
}

#[test]
fn contradictory_or_missing_private_timing_never_exposes_a_v2_frame() {
    for mode in ["v2-size", "v2-time", "v2-field"] {
        let root = tempfile::tempdir().unwrap();
        let mut launch = spec();
        launch.cwd = root.path().into();
        launch.args = vec![mode.into()];
        let mut owner = OwnedTerminal::start(
            Path::new(env!("CARGO_BIN_EXE_lasso-process-v2-reply-fixture")),
            launch,
            24,
            80,
        )
        .unwrap();
        let error = match owner.read_v2() {
            Ok(_) => panic!("invalid timing admitted"),
            Err(error) => error,
        };
        assert!(!error.to_string().contains("private-rejected-v2-frame"));
        assert!(!root.path().join("v2-requests").exists());
        if mode == "v2-field" {
            assert!(owner.status().is_err());
            assert!(owner.stop().is_err());
        } else {
            assert!(owner.status().unwrap().running);
            owner.stop().unwrap();
        }
    }
}
