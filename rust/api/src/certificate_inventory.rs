//! Public-only SPEC-2366 certificate projection.
use lasso_api::{Query, Role};
use serde_json::{Value, json};
use std::path::Path;
use x509_parser::prelude::*;

pub fn route(q: &Query) -> bool {
    q.target.split('?').next() == Some("/api/operator/v2/certificates")
}

pub fn read(q: &Query, services_root: &Path, provider_exists: bool) -> (u16, Value) {
    if q.role == Role::Anonymous {
        return (401, json!({"error":"authentication_required"}));
    }
    if !matches!(q.role, Role::Admin | Role::Observer) {
        return (403, json!({"error":"permission_denied"}));
    }
    if q.method != "GET" {
        return (405, json!({"error":"method_not_allowed"}));
    }
    if q.target.contains('?') {
        return (400, json!({"error":"invalid_request"}));
    }
    let now = chrono::Utc::now();
    let rows = if provider_exists {
        [("leaf", "mkcert.pem"), ("authority", "rootCA.pem")]
            .into_iter()
            .map(|(kind, name)| {
                project(
                    kind,
                    read_cert(services_root, name).as_deref(),
                    now.timestamp_millis(),
                )
            })
            .collect::<Vec<_>>()
    } else {
        vec![]
    };
    (
        200,
        json!({"contractVersion":"service-lasso-operator.v2", "requestId":q.request_id,
        "generatedAt":now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true), "data":{"rows":rows}}),
    )
}

fn project(kind: &str, bytes: Option<&[u8]>, now: i64) -> Value {
    let missing = || json!({"kind":kind,"status":"unavailable","days":null,"algorithm":null});
    let Some(bytes) = bytes else { return missing() };
    let Ok((_, pem)) = parse_x509_pem(bytes) else {
        return missing();
    };
    if pem.label != "CERTIFICATE" {
        return missing();
    }
    let Ok((remaining, cert)) = parse_x509_certificate(&pem.contents) else {
        return missing();
    };
    if !remaining.is_empty() {
        return missing();
    }
    let start = cert.validity().not_before.timestamp().saturating_mul(1000);
    let end = cert.validity().not_after.timestamp().saturating_mul(1000);
    if end < start {
        return missing();
    }
    let days = end.saturating_sub(now).max(0).saturating_add(86_399_999) / 86_400_000;
    let status = if now < start {
        "pending"
    } else if now >= end {
        "expired"
    } else if days <= 30 {
        "expiring"
    } else {
        "valid"
    };
    let algorithm = match cert
        .public_key()
        .algorithm
        .algorithm
        .to_id_string()
        .as_str()
    {
        "1.2.840.113549.1.1.1" => "RSA",
        "1.2.840.10045.2.1" => "ECDSA",
        _ => "other",
    };
    json!({"kind":kind,"status":status,"days":days,"algorithm":algorithm})
}

fn read_cert(services_root: &Path, name: &str) -> Option<Vec<u8>> {
    use cap_fs_ext::{DirExt, FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
    use cap_std::{
        ambient_authority,
        fs::{Dir, OpenOptions},
    };
    use std::io::Read;
    let root = Dir::open_ambient_dir(services_root, ambient_authority()).ok()?;
    let provider = root.open_dir_nofollow("@localcert").ok()?;
    let data = provider.open_dir_nofollow("data").ok()?;
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let mut file = data.open_with(name, &options).ok()?;
    let stat = file.metadata().ok()?;
    if !stat.is_file() || stat.nlink() != 1 || stat.len() > 32768 {
        return None;
    }
    let mut bytes = Vec::new();
    file.by_ref().take(32769).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 != stat.len() || bytes.len() > 32768 {
        return None;
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    // Public test certificate from x509-parser 0.18.1 (MIT/Apache-2.0).
    const CERT: &[u8] = include_bytes!("../tests/fixtures/operator-certificate.pem");
    fn query(role: Role, method: &str, target: &str) -> Query {
        Query {
            epoch: 1,
            revision: 1,
            request_id: "fixture".into(),
            role,
            method: method.into(),
            target: target.into(),
            body: Value::Null,
            services: vec![],
            audit: vec![],
            digest: "fixture".into(),
            binding: "fixture".into(),
        }
    }
    #[test]
    fn public_inventory_auth_and_no_parameters() {
        let tmp = tempfile::tempdir().unwrap();
        let mut q = query(Role::Admin, "GET", "/api/operator/v2/certificates");
        let (status, empty) = read(&q, tmp.path(), false);
        assert_eq!(status, 200);
        assert_eq!(empty["contractVersion"], "service-lasso-operator.v2");
        assert_eq!(empty["data"]["rows"], json!([]));
        q.target.push_str("?bad=1");
        assert_eq!(read(&q, tmp.path(), true).0, 400);
        q.target.truncate(q.target.find('?').unwrap());
        q.role = Role::Anonymous;
        assert_eq!(read(&q, tmp.path(), true).0, 401);
        q.role = Role::McpReader;
        assert_eq!(read(&q, tmp.path(), true).0, 403);
        q.role = Role::Observer;
        let (_, missing) = read(&q, tmp.path(), true);
        assert_eq!(
            missing["data"]["rows"],
            json!([{"kind":"leaf","status":"unavailable","days":null,"algorithm":null},{"kind":"authority","status":"unavailable","days":null,"algorithm":null}])
        );
    }
    #[test]
    fn lifetime_projection_matches_boundary_statuses() {
        let (_, pem) = parse_x509_pem(CERT).unwrap();
        let (_, cert) = parse_x509_certificate(&pem.contents).unwrap();
        let start = cert.validity().not_before.timestamp() * 1000;
        let end = cert.validity().not_after.timestamp() * 1000;
        assert_eq!(project("leaf", Some(CERT), start - 1)["status"], "pending");
        assert_eq!(project("leaf", Some(CERT), end - 1)["status"], "expiring");
        assert_eq!(project("leaf", Some(CERT), end)["status"], "expired");
        assert_eq!(project("leaf", Some(CERT), end)["days"], 0);
        if end - start > 31 * 86_400_000 {
            assert_eq!(
                project("leaf", Some(CERT), end - 31 * 86_400_000)["status"],
                "valid"
            );
        }
    }
    #[test]
    fn fixed_public_files_are_bounded_and_projected() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("@localcert/data");
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join("mkcert.pem"), CERT).unwrap();
        fs::write(data.join("rootCA.pem"), b"not a certificate").unwrap();
        let q = query(Role::Admin, "GET", "/api/operator/v2/certificates");
        let (_, result) = read(&q, tmp.path(), true);
        let rows = result["data"]["rows"].as_array().unwrap();
        assert_ne!(rows[0]["status"], "unavailable");
        assert_eq!(rows[0].as_object().unwrap().len(), 4);
        assert_eq!(rows[1]["status"], "unavailable");
        fs::write(data.join("mkcert.pem"), vec![b'x'; 32769]).unwrap();
        assert_eq!(
            read(&q, tmp.path(), true).1["data"]["rows"][0]["status"],
            "unavailable"
        );
        fs::remove_file(data.join("mkcert.pem")).unwrap();
        fs::hard_link(data.join("rootCA.pem"), data.join("mkcert.pem")).unwrap();
        assert!(read_cert(tmp.path(), "mkcert.pem").is_none());
    }
    #[cfg(unix)]
    #[test]
    fn refuses_symlinked_file_and_directory() {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir().unwrap();
        let provider = tmp.path().join("@localcert");
        fs::create_dir_all(provider.join("data")).unwrap();
        fs::write(tmp.path().join("outside"), CERT).unwrap();
        symlink(tmp.path().join("outside"), provider.join("data/mkcert.pem")).unwrap();
        assert!(read_cert(tmp.path(), "mkcert.pem").is_none());
        fs::remove_file(provider.join("data/mkcert.pem")).unwrap();
        fs::remove_dir(provider.join("data")).unwrap();
        symlink(tmp.path(), provider.join("data")).unwrap();
        assert!(read_cert(tmp.path(), "mkcert.pem").is_none());
    }
}
