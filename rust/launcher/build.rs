use std::{env, fs, path::PathBuf};
fn main() {
    for name in [
        "SERVICE_LASSO_CANDIDATE_VERSION",
        "SERVICE_LASSO_SOURCE_REVISION",
        "SERVICE_LASSO_COMPONENT_MANIFEST_SHA256",
    ] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    let version = env::var("SERVICE_LASSO_CANDIDATE_VERSION")
        .unwrap_or_else(|_| env::var("CARGO_PKG_VERSION").unwrap());
    assert!(
        !version.is_empty()
            && version.len() <= 128
            && version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b)),
        "invalid candidate version"
    );
    let source = env::var("SERVICE_LASSO_SOURCE_REVISION").unwrap_or_default();
    let digest = env::var("SERVICE_LASSO_COMPONENT_MANIFEST_SHA256").unwrap_or_default();
    for (text, size) in [(&source, 40), (&digest, 64)] {
        assert!(
            text.is_empty()
                || (text.len() == size
                    && text
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))),
            "invalid build identity"
        );
    }
    let host = format!(
        "{}-{}",
        env::var("CARGO_CFG_TARGET_OS").unwrap(),
        env::var("CARGO_CFG_TARGET_ARCH").unwrap()
    );
    let code = format!(
        "pub const VERSION: &str = {version:?};\npub const SOURCE: &str = {source:?};\npub const COMPONENT_DIGEST: &str = {digest:?};\npub const HOST: &str = {host:?};\n"
    );
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("identity.rs"),
        code,
    )
    .unwrap();
}
