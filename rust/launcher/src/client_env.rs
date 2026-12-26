//! Transfer only client settings and the selected credential reference.
//! Never transfer private supervisor/Broker variables or loader overrides.
use super::*;
fn option(args: &[String], key: &str) -> Option<String> {
    for (i, word) in args.iter().enumerate() {
        let Some(name) = word.strip_prefix('-') else {
            continue;
        };
        let flag = name.trim_start_matches('-');
        if flag == key {
            return args.get(i + 1).cloned();
        }
        if let Some(("", v)) = flag.strip_prefix(key).and_then(|s| s.split_once('=')) {
            return Some(v.into());
        }
    }
    None
}
fn token_key(args: &[String]) -> Option<String> {
    if let Some(key) =
        option(args, "token-env").or_else(|| env::var("SERVICE_LASSO_API_TOKEN_ENV").ok())
    {
        return Some(key);
    }
    let config = option(args, "connections")
        .or_else(|| env::var("SERVICE_LASSO_CONNECTIONS_CONFIG").ok())?;
    let m = fs::symlink_metadata(&config).ok()?;
    if !m.is_file() || m.len() > 1_048_576 {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(config)
        .ok()?
        .take(1_048_577)
        .read_to_end(&mut bytes)
        .ok()?;
    let v = lasso_state::decode_bounded_json(&bytes).ok()?;
    let selected = option(args, "profile")
        .or_else(|| env::var("SERVICE_LASSO_API_PROFILE").ok())
        .or_else(|| v["defaultProfile"].as_str().map(String::from))?;
    v["profiles"][selected]["tokenEnv"]
        .as_str()
        .map(String::from)
}
pub fn credentials(child: &mut Command, args: &[String], client: &str) {
    if let Some(reference) = env::var_os("SERVICE_LASSO_API_TOKEN_ENV") {
        child.env("SERVICE_LASSO_API_TOKEN_ENV", reference);
    }
    let name = token_key(args);
    for key in [
        "SERVICE_LASSO_API_TOKEN",
        "SERVICE_LASSO_CLI_LOCAL_ADMIN_TOKEN",
        "SERVICE_LASSO_CORE_TOKEN",
    ] {
        if (client == "cli" || key == "SERVICE_LASSO_API_TOKEN")
            && let Some(value) = env::var_os(key)
        {
            child.env(key, value);
        }
    }
    if let Some(k) = name {
        let upper = k.to_ascii_uppercase();
        if k.len() <= 128
            && !k.is_empty()
            && k.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
            && ![
                "LASSO_",
                "SECRETSBROKER_",
                "SERVICE_LASSO_",
                "LD_",
                "DYLD_",
                "RUST_",
                "GIT_",
                "NODE_",
            ]
            .iter()
            .any(|s| upper.starts_with(s))
            && let Some(value) = env::var_os(&k)
        {
            child.env(k, value);
        }
    }
}
