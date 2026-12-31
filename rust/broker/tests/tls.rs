use lasso_broker::tls::{
    LeafIssuanceRequest, TlsLeafMaterial, TlsSecretProjector, render_traefik_tls_config,
    validate_tls_ref,
};
use lasso_broker::{Auth, Client, Options, resolve};
use serde_json::{Value, json};
use std::{fs, path::Path, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

const CERT_ONE: &str = "-----BEGIN CERTIFICATE-----\nCERT-ONE\n-----END CERTIFICATE-----\n";
const CERT_TWO: &str = "-----BEGIN CERTIFICATE-----\nCERT-TWO\n-----END CERTIFICATE-----\n";
const KEY_ONE: &str = "-----BEGIN PRIVATE KEY-----\nKEY-ONE\n-----END PRIVATE KEY-----\n";
const KEY_TWO: &str = "-----BEGIN PRIVATE KEY-----\nKEY-TWO\n-----END PRIVATE KEY-----\n";

fn material() -> TlsLeafMaterial {
    TlsLeafMaterial {
        cert_pem: CERT_ONE.into(),
        key_pem: KEY_ONE.into(),
        pfx: Some(b"pfx-bytes".to_vec()),
        pkcs12_password_ref: None,
        pfx_password: Some("random-passphrase-123".into()),
    }
}

fn renewed_material() -> TlsLeafMaterial {
    TlsLeafMaterial {
        cert_pem: CERT_TWO.into(),
        key_pem: KEY_TWO.into(),
        pfx: Some(b"new-pfx-bytes".to_vec()),
        pkcs12_password_ref: None,
        pfx_password: Some("another-random-passphrase".into()),
    }
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn ref_guard_enforces_tls_namespace_and_denies_ca_keys() {
    for good in [
        "trust/tls/localcert/leaf-cert",
        "trust/tls/localcert/leaf-key",
        "trust/tls/localcert/root-ca",
    ] {
        assert!(validate_tls_ref(good).is_ok(), "{good}");
    }
    for bad in [
        "trust/tls/localcert/root-ca-key",
        "trust/tls/localcert/vendor-ca-key",
        "trust/tls/localcert/rootCA-key.pem",
        "trust/publishers/official/key-1",
        "services/sample/token",
        "trust/tls/../publishers/official/key-1",
        "trust/tls/localcert/../../x",
        "trust/tls/localcert\\key",
        "trust/tls/",
        "",
    ] {
        assert!(validate_tls_ref(bad).is_err(), "{bad}");
    }
}

#[test]
fn projects_only_leaf_files_with_private_modes() {
    let dir = tempfile::tempdir().unwrap();
    let projector = TlsSecretProjector::new(dir.path().join("tls"));
    let files = projector
        .project(
            "@traefik",
            "lease-1",
            "trust/tls/localcert/leaf-cert",
            &material(),
            false,
        )
        .unwrap();
    assert_eq!(fs::read_to_string(&files.cert_file).unwrap(), CERT_ONE);
    assert_eq!(fs::read_to_string(&files.key_file).unwrap(), KEY_ONE);
    assert!(files.pfx_file.is_none());
    let mut names: Vec<_> = fs::read_dir(&files.lease_dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    assert_eq!(names, ["leaf-cert.pem", "leaf-key.pem"]);
    #[cfg(unix)]
    {
        assert_eq!(mode(&files.lease_dir), 0o700);
        assert_eq!(mode(&files.cert_file), 0o600);
        assert_eq!(mode(&files.key_file), 0o600);
    }
}

#[test]
fn projects_optional_pkcs12_with_mode_0600() {
    let dir = tempfile::tempdir().unwrap();
    let projector = TlsSecretProjector::new(dir.path());
    let files = projector
        .project(
            "@java",
            "lease-pfx",
            "trust/tls/localcert/leaf-cert",
            &material(),
            true,
        )
        .unwrap();
    let pfx = files.pfx_file.as_ref().unwrap();
    assert_eq!(fs::read(pfx).unwrap(), b"pfx-bytes");
    #[cfg(unix)]
    {
        assert_eq!(mode(&files.lease_dir), 0o700);
        assert_eq!(mode(&files.cert_file), 0o600);
        assert_eq!(mode(&files.key_file), 0o600);
        assert_eq!(mode(pfx), 0o600);
    }
}

#[test]
fn refresh_is_atomic_and_preserves_private_modes_without_temp_files() {
    let dir = tempfile::tempdir().unwrap();
    let projector = TlsSecretProjector::new(dir.path());
    let files = projector
        .project(
            "@traefik",
            "lease-renew",
            "trust/tls/localcert/leaf-cert",
            &material(),
            true,
        )
        .unwrap();
    files.refresh(&renewed_material(), true).unwrap();
    assert_eq!(fs::read_to_string(&files.cert_file).unwrap(), CERT_TWO);
    assert_eq!(fs::read_to_string(&files.key_file).unwrap(), KEY_TWO);
    assert_eq!(
        fs::read(files.pfx_file.as_ref().unwrap()).unwrap(),
        b"new-pfx-bytes"
    );
    let names: Vec<_> = fs::read_dir(&files.lease_dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(names.len(), 3);
    assert!(
        names
            .iter()
            .all(|name| matches!(name.as_str(), "leaf-cert.pem" | "leaf-key.pem" | "leaf.pfx"))
    );
    #[cfg(unix)]
    {
        assert_eq!(mode(&files.lease_dir), 0o700);
        assert_eq!(mode(&files.cert_file), 0o600);
        assert_eq!(mode(&files.key_file), 0o600);
        assert_eq!(mode(files.pfx_file.as_ref().unwrap()), 0o600);
    }
    files.refresh(&renewed_material(), false).unwrap();
    assert!(!files.lease_dir.join("leaf.pfx").exists());
}

#[test]
fn cleanup_removes_projected_files_and_is_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let projector = TlsSecretProjector::new(dir.path());
    let files = projector
        .project(
            "@nginx",
            "lease-stop",
            "trust/tls/localcert/leaf-cert",
            &material(),
            true,
        )
        .unwrap();
    projector.cleanup(&files).unwrap();
    assert!(!files.lease_dir.exists());
    assert!(!files.cert_file.exists());
    assert!(!files.key_file.exists());
    projector.cleanup(&files).unwrap();
    projector.cleanup_lease("@nginx", "lease-stop").unwrap();
}

#[test]
fn renders_traefik_dynamic_tls_file_provider_config() {
    let dir = tempfile::tempdir().unwrap();
    let projector = TlsSecretProjector::new(dir.path());
    let files = projector
        .project(
            "@traefik",
            "lease-yaml",
            "trust/tls/localcert/leaf-cert",
            &material(),
            false,
        )
        .unwrap();
    let yaml = render_traefik_tls_config(&files);
    assert!(yaml.starts_with("tls:\n  certificates:\n    - certFile: \""));
    let yaml_path = |path: &std::path::Path| path.display().to_string().replace('\\', "\\\\");
    assert!(yaml.contains(&format!(
        "    - certFile: \"{}\"\n",
        yaml_path(&files.cert_file)
    )));
    assert!(yaml.contains(&format!(
        "      keyFile: \"{}\"\n",
        yaml_path(&files.key_file)
    )));
}

#[test]
fn projection_refuses_ca_key_cross_namespace_and_traversal_identifiers() {
    let dir = tempfile::tempdir().unwrap();
    let projector = TlsSecretProjector::new(dir.path().join("tls"));
    for bad_ref in [
        "trust/tls/localcert/root-ca-key",
        "trust/tls/localcert/vendor-ca-key",
        "trust/publishers/official/key-1",
        "trust/tls/../publishers/official/key-1",
        "services/sample/token",
    ] {
        assert!(
            projector
                .project("@traefik", "lease-1", bad_ref, &material(), false)
                .is_err(),
            "{bad_ref}"
        );
    }
    assert!(!projector.root().exists());
    for bad_id in [
        "../escape",
        "a/b",
        ".",
        "..",
        "",
        "bad id",
        "bad\\id",
        "bad\0id",
    ] {
        assert!(
            projector
                .project(
                    bad_id,
                    "lease-1",
                    "trust/tls/localcert/leaf-cert",
                    &material(),
                    false
                )
                .is_err(),
            "service {bad_id:?}"
        );
        assert!(
            projector
                .project(
                    "@traefik",
                    bad_id,
                    "trust/tls/localcert/leaf-cert",
                    &material(),
                    false
                )
                .is_err(),
            "lease {bad_id:?}"
        );
    }
    assert!(!projector.root().exists());
}

#[test]
fn projection_rejects_empty_or_private_key_less_payloads() {
    let dir = tempfile::tempdir().unwrap();
    let projector = TlsSecretProjector::new(dir.path().join("tls"));
    let good = material();
    let cases = [
        TlsLeafMaterial {
            cert_pem: String::new(),
            ..good.clone()
        },
        TlsLeafMaterial {
            key_pem: String::new(),
            ..good.clone()
        },
        TlsLeafMaterial {
            key_pem: CERT_ONE.into(),
            ..good.clone()
        },
        TlsLeafMaterial {
            key_pem: "not a private key".into(),
            ..good.clone()
        },
    ];
    for case in &cases {
        assert!(
            projector
                .project(
                    "@traefik",
                    "lease-empty",
                    "trust/tls/localcert/leaf-cert",
                    case,
                    false
                )
                .is_err()
        );
    }
    assert!(
        projector
            .project(
                "@traefik",
                "lease-pfx",
                "trust/tls/localcert/leaf-cert",
                &TlsLeafMaterial {
                    pfx: None,
                    pfx_password: None,
                    ..good
                },
                true
            )
            .is_err()
    );
    assert!(!projector.root().exists());
}

async fn read_request(stream: &mut tokio::net::TcpStream) -> (String, Vec<u8>) {
    let mut header = Vec::new();
    while !header.ends_with(b"\r\n\r\n") {
        header.push(stream.read_u8().await.unwrap());
        assert!(header.len() < 8192);
    }
    let text = String::from_utf8(header).unwrap();
    let size = text
        .to_ascii_lowercase()
        .lines()
        .find_map(|line| line.strip_prefix("content-length: ").map(str::to_owned))
        .map(|value| value.trim().parse::<usize>().unwrap())
        .unwrap_or(0);
    let mut body = vec![0; size];
    if size > 0 {
        stream.read_exact(&mut body).await.unwrap();
    }
    (text, body)
}

fn reply(body: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

#[tokio::test]
async fn fetches_root_ca_over_fixed_http_route() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = Client::new(
        resolve(Options {
            runtime_port: Some(listener.local_addr().unwrap().port()),
            ..Default::default()
        })
        .unwrap(),
        Auth::TokenHeader,
        "synthetic-test-only-credential",
        Duration::from_secs(3),
    )
    .unwrap();
    let body = json!({
        "root_ca_pem": CERT_ONE,
        "sha256_fingerprint": "fingerprint",
        "subject": "CN=Local Root",
        "not_before": "2026-01-01T00:00:00Z",
        "not_after": "2036-01-01T00:00:00Z",
    })
    .to_string();
    let response = reply(&body);
    let (_, result) = tokio::join!(
        async {
            let (mut stream, _) = listener.accept().await.unwrap();
            let (header, _) = read_request(&mut stream).await;
            let header = header.to_ascii_lowercase();
            assert!(header.starts_with("get /v1/trust/tls/root-ca http/1.1\r\n"));
            stream.write_all(response.as_bytes()).await.unwrap();
        },
        client.fetch_root_ca()
    );
    assert_eq!(result.unwrap(), CERT_ONE);
}

#[tokio::test]
async fn issues_leaf_cert_over_fixed_http_route_with_scoped_pkcs12() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = Client::new(
        resolve(Options {
            runtime_port: Some(listener.local_addr().unwrap().port()),
            ..Default::default()
        })
        .unwrap(),
        Auth::TokenHeader,
        "synthetic-test-only-credential",
        Duration::from_secs(3),
    )
    .unwrap();
    let body = json!({
        "leaf_cert_pem": CERT_TWO,
        "leaf_key_pem": KEY_TWO,
        "root_ca_pem": CERT_ONE,
        "serial_number": "1",
        "sha256_fingerprint": "fingerprint",
        "not_before": "2026-01-01T00:00:00Z",
        "not_after": "2026-04-01T00:00:00Z",
        "domains": ["*.localhost", "app.localhost"],
        "ips": ["127.0.0.1", "::1"],
        "pkcs12_base64": "cGZ4LWJ5dGVz",
        "pkcs12_password_ref": "trust/tls/localcert/pkcs12-password",
    })
    .to_string();
    let response = reply(&body);
    let request = LeafIssuanceRequest {
        service_id: "@java".into(),
        domains: vec!["*.localhost".into(), "app.localhost".into()],
        ips: vec!["127.0.0.1".into(), "::1".into()],
        validity_days: 90,
        include_pkcs12: true,
        include_client_auth: false,
    };
    let (_, result) = tokio::join!(
        async {
            let (mut stream, _) = listener.accept().await.unwrap();
            let (header, payload) = read_request(&mut stream).await;
            let header = header.to_ascii_lowercase();
            assert!(header.starts_with("post /v1/trust/tls/issue-leaf http/1.1\r\n"));
            let input: Value = serde_json::from_slice(&payload).unwrap();
            assert_eq!(input["service_id"], "@java");
            assert_eq!(input["domains"], json!(["*.localhost", "app.localhost"]));
            assert_eq!(input["ips"], json!(["127.0.0.1", "::1"]));
            assert_eq!(input["validity_days"], 90);
            assert_eq!(input["include_pkcs12"], true);
            assert_eq!(input["include_client_auth"], false);
            assert!(input.get("serviceId").is_none());
            assert!(input.get("leaseId").is_none());
            stream.write_all(response.as_bytes()).await.unwrap();
        },
        client.issue_leaf_cert(&request)
    );
    let material = result.unwrap();
    assert_eq!(material.cert_pem, CERT_TWO);
    assert_eq!(material.key_pem, KEY_TWO);
    assert_eq!(material.pfx, Some(b"pfx-bytes".to_vec()));
    assert_eq!(
        material.pkcs12_password_ref.as_deref(),
        Some("trust/tls/localcert/pkcs12-password")
    );
    assert!(material.pfx_password.is_none());
}

async fn issue_leaf_against(
    body: Value,
    request: &LeafIssuanceRequest,
) -> Result<TlsLeafMaterial, lasso_broker::Error> {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = Client::new(
        resolve(Options {
            runtime_port: Some(listener.local_addr().unwrap().port()),
            ..Default::default()
        })
        .unwrap(),
        Auth::TokenHeader,
        "synthetic-test-only-credential",
        Duration::from_secs(3),
    )
    .unwrap();
    let response = reply(&body.to_string());
    let (_, result) = tokio::join!(
        async {
            let (mut stream, _) = listener.accept().await.unwrap();
            let _ = read_request(&mut stream).await;
            stream.write_all(response.as_bytes()).await.unwrap();
        },
        client.issue_leaf_cert(request)
    );
    result
}

#[tokio::test]
async fn rejects_invalid_pkcs12_password_ref_from_leaf_response() {
    let request = LeafIssuanceRequest {
        service_id: "@java".into(),
        domains: vec!["localhost".into()],
        ips: Vec::new(),
        validity_days: 90,
        include_pkcs12: false,
        include_client_auth: false,
    };
    let body = json!({
        "leaf_cert_pem": CERT_TWO,
        "leaf_key_pem": KEY_TWO,
        "pkcs12_password_ref": "trust/publishers/official/key-1",
    });
    assert!(issue_leaf_against(body, &request).await.is_err());
}

#[tokio::test]
async fn requires_pkcs12_material_and_password_ref_when_requested() {
    let request = LeafIssuanceRequest {
        service_id: "@java".into(),
        domains: vec!["localhost".into()],
        ips: Vec::new(),
        validity_days: 90,
        include_pkcs12: true,
        include_client_auth: false,
    };
    let missing_pfx = json!({
        "leaf_cert_pem": CERT_TWO,
        "leaf_key_pem": KEY_TWO,
        "pkcs12_password_ref": "trust/tls/localcert/pkcs12-password",
    });
    assert!(issue_leaf_against(missing_pfx, &request).await.is_err());
    let missing_password = json!({
        "leaf_cert_pem": CERT_TWO,
        "leaf_key_pem": KEY_TWO,
        "pkcs12_base64": "cGZ4LWJ5dGVz",
    });
    assert!(
        issue_leaf_against(missing_password, &request)
            .await
            .is_err()
    );
}
