use lasso_native::trust_ca::{
    TrustCaAction, TrustPlatform, TrustStore, hooks_for_store, install_with, plan_trust_ca, status,
    status_with, uninstall_with, validate_public_ca_pem, validate_public_root_ca_path,
};
use std::fs;

const CERT_PEM: &str = "-----BEGIN CERTIFICATE-----
MIIBlDCCATugAwIBAgIUWb/wa5RTlnl7vLm0cQPrdnH6NtwwCgYIKoZIzj0EAwIw
IDEeMBwGA1UEAwwVU2VydmljZSBMYXNzbyBUZXN0IENBMB4XDTI2MTIzMDIzMTEw
MloXDTM2MTIyNzIzMTEwMlowIDEeMBwGA1UEAwwVU2VydmljZSBMYXNzbyBUZXN0
IENBMFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEruaGiSP/VC7d8mdC3l0QVjYu
YoDlrUg2q1MRgE2lEWBrVGWgzBa7WytfvFITqQVL/YOmwX0+5hUNV1nAEwyr96NT
MFEwHQYDVR0OBBYEFO9PLAQH8PZXxUqJn2d7AS2xuOHSMB8GA1UdIwQYMBaAFO9P
LAQH8PZXxUqJn2d7AS2xuOHSMA8GA1UdEwEB/wQFMAMBAf8wCgYIKoZIzj0EAwID
RwAwRAIgWaSC96fhFm/MvAaQqjl+zvTOcxVicdEDjX92PHLcSOcCIDlsq6meE/AH
bRYHrNZn8yQLGY3Arzu+ZsDgdcAZGqQE
-----END CERTIFICATE-----
";
const CERT_FINGERPRINT: &str = "48d691093a10543cf9cb8a5bc6aef7a9b50fcf6290b12e3fd333fc217c4901f6";
const PRIVATE_KEY_PEM: &str = "-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgZ+9xOs99uAj2RB8V
-----END PRIVATE KEY-----
";

#[test]
fn accepts_public_certificate_and_computes_der_fingerprint() {
    let cert = validate_public_ca_pem(CERT_PEM).unwrap();
    assert_eq!(cert.fingerprint_sha256(), CERT_FINGERPRINT);
    assert_eq!(cert.fingerprints_sha256.len(), 1);
    assert!(cert.pem.starts_with("-----BEGIN CERTIFICATE-----"));
    let bundle = validate_public_ca_pem(&format!("{CERT_PEM}\n{CERT_PEM}")).unwrap();
    assert_eq!(bundle.fingerprints_sha256.len(), 2);
    assert!(
        bundle
            .fingerprints_sha256
            .iter()
            .all(|fingerprint| fingerprint == CERT_FINGERPRINT)
    );
}

#[test]
fn rejects_private_key_alongside_certificate_and_invalid_pem() {
    for bad in [
        String::new(),
        "not a certificate".into(),
        "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n".into(),
        format!("{CERT_PEM}\n{PRIVATE_KEY_PEM}"),
        format!("{PRIVATE_KEY_PEM}\n{CERT_PEM}"),
        format!("{CERT_PEM}\nextra trailing text"),
        format!("{CERT_PEM}-----BEGIN CERTIFICATE-----\n"),
        "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n".into(),
        "-----BEGIN CERTIFICATE REQUEST-----\nAAAA\n-----END CERTIFICATE REQUEST-----\n".into(),
        "-----BEGIN CERTIFICATE-----\n!!!!\n-----END CERTIFICATE-----\n".into(),
    ] {
        assert!(validate_public_ca_pem(&bad).is_err(), "{bad:?}");
    }
}

#[test]
fn refuses_non_public_root_ca_paths() {
    let dir = tempfile::tempdir().unwrap();
    let public = dir.path().join("rootCA.pem");
    let private = dir.path().join("rootCA-key.pem");
    fs::write(&public, CERT_PEM).unwrap();
    fs::write(&private, CERT_PEM).unwrap();
    assert!(validate_public_root_ca_path(&public).is_ok());
    assert!(validate_public_root_ca_path(&private).is_err());
    assert!(status(&private, TrustPlatform::Linux).is_err());
    assert!(install_with(&private, TrustPlatform::Linux, |_| Ok(())).is_err());
    assert!(uninstall_with(&private, TrustPlatform::Linux, |_| Ok(())).is_err());
}

#[test]
fn status_plan_and_executor_hooks_cover_all_supported_stores() {
    let dir = tempfile::tempdir().unwrap();
    let ca_path = dir.path().join("rootCA.pem");
    fs::write(&ca_path, CERT_PEM).unwrap();
    let cert = validate_public_ca_pem(CERT_PEM).unwrap();
    for store in [
        TrustStore::LinuxCaCertificates,
        TrustStore::MacOsKeychain,
        TrustStore::WindowsCertStore,
        TrustStore::Nss,
    ] {
        for action in [
            TrustCaAction::Install,
            TrustCaAction::Uninstall,
            TrustCaAction::Status,
        ] {
            let hooks = hooks_for_store(action, store, &ca_path, &cert);
            assert!(!hooks.is_empty(), "{store:?} {action:?}");
            assert!(hooks.iter().all(|hook| hook.store == store));
            assert!(hooks.iter().all(|hook| {
                !hook
                    .args
                    .iter()
                    .any(|arg| arg.contains("rootCA-key") || arg.contains("PRIVATE KEY"))
            }));
        }
    }
    for (platform, native_store) in [
        (TrustPlatform::Linux, TrustStore::LinuxCaCertificates),
        (TrustPlatform::MacOs, TrustStore::MacOsKeychain),
        (TrustPlatform::Windows, TrustStore::WindowsCertStore),
    ] {
        let plan = plan_trust_ca(TrustCaAction::Install, platform, &ca_path, &cert).unwrap();
        assert_eq!(plan.fingerprint_sha256, CERT_FINGERPRINT);
        assert!(plan.hooks.iter().any(|hook| hook.store == native_store));
        assert!(plan.hooks.iter().any(|hook| hook.store == TrustStore::Nss));
    }
    let status = status(&ca_path, TrustPlatform::Linux).unwrap();
    assert!(status.public_only);
    assert_eq!(status.fingerprint_sha256, CERT_FINGERPRINT);
    assert!(
        status
            .hooks
            .iter()
            .any(|hook| hook.store == TrustStore::Nss)
    );
    let mut probed = 0usize;
    let checked = status_with(&ca_path, TrustPlatform::Linux, |_| {
        probed += 1;
        Ok(())
    })
    .unwrap();
    assert_eq!(probed, checked.hooks.len());

    let mut seen = Vec::new();
    let report = install_with(&ca_path, TrustPlatform::Linux, |hook| {
        seen.push(hook.clone());
        Ok(())
    })
    .unwrap();
    assert_eq!(report.action, TrustCaAction::Install);
    assert!(report.public_only);
    assert_eq!(report.fingerprint_sha256, CERT_FINGERPRINT);
    assert_eq!(report.executed_hooks.len(), seen.len());
    assert_eq!(seen, report.executed_hooks);

    let mut removed = Vec::new();
    let report = uninstall_with(&ca_path, TrustPlatform::MacOs, |hook| {
        removed.push(hook.clone());
        Ok(())
    })
    .unwrap();
    assert_eq!(report.action, TrustCaAction::Uninstall);
    assert_eq!(report.executed_hooks.len(), removed.len());
    assert!(
        removed.iter().any(|hook| hook.program == "security"
            && hook.args.iter().any(|arg| arg == CERT_FINGERPRINT))
    );
}
