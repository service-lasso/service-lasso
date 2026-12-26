fn main() {
    println!("cargo:rerun-if-env-changed=SERVICE_LASSO_ARTIFACT_CUSTODY_REQUIRED");
    let required = match std::env::var("SERVICE_LASSO_ARTIFACT_CUSTODY_REQUIRED") {
        Err(std::env::VarError::NotPresent) => "0",
        Ok(value) if value == "1" => "1",
        _ => panic!("invalid artifact custody build mode"),
    };
    println!("cargo:rustc-env=LASSO_ARTIFACT_CUSTODY_REQUIRED={required}");
}
