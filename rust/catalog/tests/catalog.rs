//! SPEC-2202 R2: real checked-in manifests, untouched by installation.
use lasso_catalog::{Catalog, Host, Installer, resolve};
use std::{path::Path, process::Command};
#[test]
fn real_catalog_projection_preserves_metadata_and_exact_host() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../services");
    let c = Catalog::load(&root).unwrap();
    assert!(c.entries.len() >= 17);
    for m in &c.entries {
        let source: serde_json::Value = serde_json::from_slice(
            &std::fs::read(root.join(m["id"].as_str().unwrap()).join("service.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(m, &source);
    }
    let cli = c.entries.iter().find(|m| m["id"] == "@cli").unwrap();
    assert_eq!(
        resolve(
            cli,
            &Host {
                platform: "linux".into(),
                arch: "x64".into()
            }
        )
        .unwrap()
        .platform_key,
        "linux-x64"
    );
    assert!(
        resolve(
            cli,
            &Host {
                platform: "linux".into(),
                arch: "riscv64".into()
            }
        )
        .is_err()
    );
}
#[test]
#[ignore = "explicit real public pinned download, run in native CI"]
fn real_echo_cold_warm_offline_and_corruption() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../services");
    let c = Catalog::load(&root).unwrap();
    let echo = c
        .entries
        .iter()
        .find(|m| m["id"] == "echo-service")
        .unwrap();
    let mut s = resolve(echo, &Host::current()).unwrap();
    // Independent immutable release pins strengthen the legacy manifest.
    s.sha256 = Some(
        match s.host.platform.as_str() {
            "linux" => "f113b0fcfcd6d8474906c4ca2e7b57eae9563f0f1353b6c6a9fee6a348b29445",
            "win32" => "13d762e98aca4d1822e922cb5184b4ad85e5faf4b388694ad26c34518d35d93b",
            _ => panic!("native gate supports Linux/Windows"),
        }
        .into(),
    );
    let cache = tempfile::tempdir().unwrap();
    let i = Installer::new(cache.path()).unwrap();
    let cold = i.acquire(&s, true, false).unwrap();
    assert!(!cold.reused);
    assert!(cold.size > 8_000_000);
    assert_eq!(cold.sha256, s.sha256.clone().unwrap());
    let output = Command::new(&cold.command).arg("--help").output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let warm = i.acquire(&s, true, false).unwrap();
    assert!(warm.reused);
    let offline = i.acquire(&s, true, true).unwrap();
    assert!(offline.reused);
    assert_eq!(cold.command, offline.command);
    let mut bad = s.clone();
    bad.tag = "missing-pinned-version".into();
    assert!(i.acquire(&bad, true, true).is_err());
    assert_eq!(i.acquire(&s, true, true).unwrap().files, cold.files);
    std::fs::write(&cold.command, b"corrupt").unwrap();
    assert!(i.acquire(&s, true, true).is_err());
    let repaired = i.acquire(&s, true, false).unwrap();
    assert!(!repaired.reused);
    assert_eq!(repaired.files, cold.files);
    assert!(!std::fs::read_dir(cache.path()).unwrap().any(|p| {
        p.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".catalog-staging")
    }));
    println!(
        "native {}-{} pinned {} bytes {} sha256 {}; cold/warm/offline/repair verified",
        s.host.platform, s.host.arch, s.tag, cold.size, cold.sha256
    );
}
