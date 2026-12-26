use lasso_operator_logs::*;
fn selection<'a>(query: &'a [(String, String)]) -> Selection<'a> {
    Selection {
        service_id: "demo",
        run_id: Some("run"),
        generation_id: "gen",
        service_root: "/private/service",
        workspace_root: Some("/private"),
        query,
        now_ms: 1_800_000_000_000,
    }
}
fn capture(bytes: &[u8]) -> CapturedWindow<'_> {
    CapturedWindow {
        bytes,
        file_size: bytes.len() as u64,
        offset: 0,
        source_identity: "1:2",
    }
}
fn records(n: usize) -> Vec<u8> {
    (0..n).map(|i|format!("{{\"capturedAt\":\"2026-12-23T00:00:00.000Z\",\"level\":\"{}\",\"message\":\"line {i}\"}}\n",if i%2==0 {"stdout"} else {"stderr"})).collect::<String>().into_bytes()
}
#[test]
fn pages_stale_and_expired() {
    let bytes = records(60);
    let s = selection(&[]);
    let p = build_page(&s, &capture(&bytes)).unwrap();
    assert_eq!(p.rows.len(), 25);
    assert_eq!(p.rows[0].text, "line 35");
    let q = vec![("cursor".into(), p.next_cursor.unwrap())];
    let s = selection(&q);
    let p = build_page(&s, &capture(&bytes)).unwrap();
    assert_eq!(p.rows[0].text, "line 10");
    assert_eq!(
        build_page(&s, &capture(&records(61))).unwrap_err().code,
        "snapshot_expired"
    );
    let mut s = selection(&q);
    s.now_ms += 60001;
    assert_eq!(
        build_page(&s, &capture(&bytes)).unwrap_err().code,
        "snapshot_expired"
    );
}
#[test]
fn invalid_queries_and_path_free_errors() {
    for q in [
        vec![("path", "/private/password")],
        vec![("limit", "0")],
        vec![("limit", "51")],
        vec![("limit", "01")],
        vec![("stream", "file")],
        vec![("search", "\n")],
        vec![("cursor", "%%%")],
        vec![("stream", "stdout"), ("stream", "stderr")],
    ] {
        let q = q
            .into_iter()
            .map(|(a, b)| (a.into(), b.into()))
            .collect::<Vec<_>>();
        let e = build_page(&selection(&q), &capture(&[])).unwrap_err();
        assert_eq!(e.code, "invalid_request");
        assert!(!serde_json::to_string(&e).unwrap().contains("/private"));
    }
    let q = vec![("stream".into(), "declared".into())];
    assert_eq!(
        build_page(&selection(&q), &capture(&[]))
            .unwrap_err()
            .status,
        409
    );
}
#[test]
fn redaction_precedes_search_and_utf8_truncation() {
    let message = format!(
        "/private/service /private/file token=hidden Bearer abcdefghijklmnop \u{1b}[31mred\u{1b}[0m\u{0} {}",
        "🦀".repeat(2000)
    );
    let bytes=format!("{}\n",serde_json::json!({"capturedAt":"2026-12-23T00:00:00.000Z","level":"stdout","message":message})).into_bytes();
    let p = build_page(&selection(&[]), &capture(&bytes)).unwrap();
    let r = &p.rows[0];
    assert!(r.truncated);
    assert!(r.text.len() <= 4096);
    assert!(!r.text.contains("hidden"));
    assert!(!r.text.contains("abcdefghijklmnop"));
    assert!(!r.text.contains("/private"));
    assert!(!r.text.contains('\u{1b}'));
    let q = vec![("search".into(), "hidden".into())];
    assert!(
        build_page(&selection(&q), &capture(&bytes))
            .unwrap()
            .rows
            .is_empty()
    );
}
#[test]
fn malformed_and_split_records() {
    assert!(
        build_page(&selection(&[]), &capture(b"{"))
            .unwrap()
            .truncated
    );
    assert_eq!(
        build_page(&selection(&[]), &capture(b"bad\n"))
            .unwrap_err()
            .code,
        "source_unavailable"
    );
    let mut bytes = records(1);
    bytes.extend(b"bad\n{\"split");
    let p = build_page(&selection(&[]), &capture(&bytes)).unwrap();
    assert!(p.truncated);
    assert_eq!(p.rows.len(), 1);
    let bytes =
        b"{\"capturedAt\":\"2026-02-30T00:00:00.000Z\",\"level\":\"stdout\",\"message\":\"bad\"}\n";
    assert!(build_page(&selection(&[]), &capture(bytes)).is_err());
    let bytes = vec![0; MAX_WINDOW_BYTES + 1];
    assert_eq!(
        build_page(&selection(&[]), &capture(&bytes))
            .unwrap_err()
            .code,
        "invalid_request"
    );
}
#[test]
fn real_child_rings_have_no_fabricated_events() {
    let output = if cfg!(windows) {
        std::process::Command::new("cmd")
            .args(["/C", "echo token=realchild& echo password=stderr 1>&2"])
            .output()
            .unwrap()
    } else {
        std::process::Command::new("sh")
            .args([
                "-c",
                "printf 'token=realchild\\n'; printf 'password=stderr\\n' >&2",
            ])
            .output()
            .unwrap()
    };
    assert!(output.status.success());
    let p = project_rings(&selection(&[]), &output.stdout, 0, &output.stderr, 0).unwrap();
    assert!(p.stdout.contains("[REDACTED]"));
    assert!(!p.stdout.contains("realchild"));
    assert!(!p.stderr.contains("password=stderr"));
    assert!(!p.captured_times_available);
    assert_eq!(
        rings_page(&selection(&[]), &output.stdout, 0, &output.stderr, 0)
            .unwrap_err()
            .code,
        "source_unavailable"
    );
    let p = project_rings(&selection(&[]), b"credential tail", 10, b"x", 0).unwrap();
    assert!(p.stdout.is_empty());
    assert!(p.stdout_truncated);
}

#[test]
fn controls_and_private_blocks_fail_closed() {
    let messages = [
        "Bearer abcdef\u{1b}[31mghijklmnop",
        "SERVICE_LASSO_FAKE_SECRET_SENTINEL_TEST_\u{0}DO_NOT_USE",
        "-----BEGIN PRIVATE KEY-----",
        "fakebodyNeverExpose",
        "-----END PRIVATE KEY-----",
        "ordinary",
    ];
    let bytes=messages.iter().map(|message| format!("{}\n",serde_json::json!({"capturedAt":"2026-12-23T00:00:00.000Z","level":"stdout","message":message}))).collect::<String>().into_bytes();
    let page = build_page(&selection(&[]), &capture(&bytes)).unwrap();
    assert_eq!(page.rows[0].text, "[REDACTED]");
    assert_eq!(page.rows[1].text, "[REDACTED]");
    assert_eq!(page.rows[3].text, "[REDACTED]");
    assert_eq!(page.rows[5].text, "ordinary");
    let ring = project_rings(
        &selection(&[]),
        b"-----BEGIN PRIVATE KEY-----\nfakebodyNeverExpose\n",
        0,
        b"",
        0,
    )
    .unwrap();
    assert!(!ring.stdout.contains("fakebody"));
    let partial = project_rings(&selection(&[]), b"Bearer abcdef", 0, b"", 0).unwrap();
    assert!(partial.stdout.is_empty());
    assert!(partial.stdout_truncated);
    let truncated = CapturedWindow {
        bytes: &bytes,
        file_size: MAX_WINDOW_BYTES as u64 + 1,
        offset: 1,
        source_identity: "1:2",
    };
    assert_eq!(
        build_page(&selection(&[]), &truncated).unwrap_err().code,
        "source_unavailable"
    );
}

#[test]
fn per_stream_ordered_private_markers_and_many_rows() {
    let messages = [
        ("stdout", "-----BEGIN PRIVATE KEY-----"),
        ("stderr", "-----BEGIN PRIVATE KEY-----"),
        ("stdout", "-----END PRIVATE KEY-----"),
        ("stderr", "neverExposeB"),
        (
            "stderr",
            "-----END PRIVATE KEY----- -----BEGIN PRIVATE KEY-----",
        ),
        ("stderr", "neverExposeC"),
        ("stderr", "-----END PRIVATE KEY-----"),
        ("stdout", "safe"),
    ];
    let bytes=messages.iter().map(|(level,message)| format!("{}\n",serde_json::json!({"capturedAt":"2026-12-23T00:00:00.000Z","level":level,"message":message}))).collect::<String>().into_bytes();
    let p = build_page(&selection(&[]), &capture(&bytes)).unwrap();
    assert_eq!(p.rows[3].text, "[REDACTED]");
    assert_eq!(p.rows[5].text, "[REDACTED]");
    assert_eq!(p.rows[7].text, "safe");
    let bytes = records(10_000);
    let p = build_page(&selection(&[]), &capture(&bytes)).unwrap();
    assert_eq!(p.rows.len(), 25);
    assert_eq!(p.rows[24].text, "line 9999");
}

#[test]
fn leap_seconds_are_not_javascript_captured_times() {
    let bytes=b"{\"capturedAt\":\"2026-12-31T23:59:60.000Z\",\"level\":\"stdout\",\"message\":\"malformed time\"}\n";
    assert_eq!(
        build_page(&selection(&[]), &capture(bytes))
            .unwrap_err()
            .code,
        "source_unavailable"
    );
}

#[test]
fn blank_record_detection_uses_javascript_whitespace() {
    let bom = "\u{feff}\n".as_bytes();
    let page = build_page(&selection(&[]), &capture(bom)).unwrap();
    assert!(page.rows.is_empty());
    assert!(!page.truncated);
    let nel = "\u{0085}\n".as_bytes();
    assert_eq!(
        build_page(&selection(&[]), &capture(nel)).unwrap_err().code,
        "source_unavailable"
    );
}

#[test]
fn bearer_normalization_scheme_and_padding_fail_closed() {
    for message in [
        "Bearer\tSYNTHETIC_TOKEN_123456==",
        "bearer SYNTHETIC_TOKEN_123456==",
        "bEaReRSYNTHETIC_TOKEN_123456==",
        "BEARER short==",
        "Bea\u{0}rer SYNTHETIC_TOKEN_123456==",
        "Bearer SYNTHETIC_\u{0}TOKEN_123456==",
    ] {
        let bytes=format!("{}\n",serde_json::json!({"capturedAt":"2026-12-23T00:00:00.000Z","level":"stdout","message":message})).into_bytes();
        let page = build_page(&selection(&[]), &capture(&bytes)).unwrap();
        assert_eq!(
            page.rows[0].text, "[REDACTED]",
            "scheme/control/padding must be withheld together"
        );
        let query = vec![("search".into(), "SYNTHETIC".into())];
        assert!(
            build_page(&selection(&query), &capture(&bytes))
                .unwrap()
                .rows
                .is_empty()
        );
        let raw = format!("{message}\n");
        assert_eq!(
            project_rings(&selection(&[]), raw.as_bytes(), 0, b"", 0)
                .unwrap()
                .stdout,
            "[REDACTED]"
        );
    }
}
