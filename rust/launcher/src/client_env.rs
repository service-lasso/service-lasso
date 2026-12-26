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

fn safe_origin(raw: &str) -> bool {
    let Some(authority) = raw
        .strip_prefix("http://")
        .or_else(|| raw.strip_prefix("https://"))
    else {
        return false;
    };
    if authority
        .strip_suffix('/')
        .unwrap_or(authority)
        .bytes()
        .any(|b| b.is_ascii_control() || b.is_ascii_whitespace() || b"/\\?#@".contains(&b))
    {
        return false;
    }
    let Ok(u) = url::Url::parse(raw) else {
        return false;
    };
    let Some(host) = u.host() else { return false };
    u.port() != Some(0)
        && (u.scheme() == "https"
            || match host {
                url::Host::Domain(s) => s == "localhost",
                url::Host::Ipv4(ip) => ip.is_loopback(),
                url::Host::Ipv6(ip) => {
                    ip.is_loopback() || ip.to_ipv4_mapped().is_some_and(|v| v.is_loopback())
                }
            })
}
pub fn validate_origin(client: &str, args: &[String]) -> Result<()> {
    let (flags, key): (&[&str], _) = if client == "cli" {
        (&["--core-url"], "SERVICE_LASSO_CORE_URL")
    } else {
        (&["--api", "-api"], "SERVICE_LASSO_API_URL")
    };
    let mut supplied = None;
    for (i, s) in args.iter().enumerate() {
        let (flag, inline) = s
            .split_once('=')
            .map_or((s.as_str(), None), |(k, v)| (k, Some(v)));
        if flags.contains(&flag) {
            if supplied.is_some() {
                return Err("repeated origin".into());
            }
            supplied = Some(
                inline
                    .or_else(|| args.get(i + 1).map(String::as_str))
                    .ok_or("missing origin")?,
            );
        }
    }
    let fallback = env::var(key).ok();
    if supplied
        .or(fallback.as_deref())
        .is_some_and(|s| !safe_origin(s))
    {
        return Err("invalid client origin".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn direct_origin_must_be_private_or_tls() {
        for s in [
            "http://localhost:123",
            "http://[::1]",
            "https://example.invalid/",
            "http://127.0.0.1:123",
        ] {
            assert!(safe_origin(s));
        }
        for s in [
            "http://remote.invalid",
            "http://localhost:0",
            "https://u@example.invalid",
            "file:///tmp",
            "https://a/../",
            "https://a?token=1",
            "http://127.0.0.1#x",
            "http://",
        ] {
            assert!(!safe_origin(s));
        }
    }
}
