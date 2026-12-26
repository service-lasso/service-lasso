use std::env;
fn main() {
    println!("cargo:rerun-if-env-changed=SERVICE_LASSO_CANDIDATE_VERSION");
    let version = env::var("SERVICE_LASSO_CANDIDATE_VERSION")
        .unwrap_or_else(|_| env::var("CARGO_PKG_VERSION").unwrap());
    assert!(
        !version.is_empty()
            && version.len() <= 128
            && version.as_bytes()[0].is_ascii_alphanumeric()
            && version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b)),
        "invalid candidate version"
    );
    println!("cargo:rustc-env=SERVICE_LASSO_BUILD_VERSION={version}");
}
