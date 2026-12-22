use super::*;
#[test]
fn real_timestamped_mixed_output() {
    let _guard = fixture_scope();
    let mut owner = OwnedService::start(&custodian(), spec("capture", None)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let window = loop {
        let w = owner.status().unwrap().output.unwrap();
        if w.events.len() >= 3 {
            break w;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(10));
    };
    assert!(window
        .events
        .iter()
        .any(|e| e.text == "split output" && e.stream == lasso_process::output::Stream::Stdout));
    assert!(window
        .events
        .iter()
        .any(|e| e.text == "diagnostic" && e.stream == lasso_process::output::Stream::Stderr));
    assert!(window.events.iter().all(|event| event.observed_ms > 0));
    assert_eq!(
        window.source,
        owner.status().unwrap().output.unwrap().source
    );
    assert!(window.events.iter().map(|e| e.sequence).eq(1..=3));
    owner.stop().unwrap();
}
