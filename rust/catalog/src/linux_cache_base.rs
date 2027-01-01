//! Lexical XDG cache-base selection; no filesystem authority is implied.
use super::*;
use std::{ffi::OsStr, os::unix::ffi::OsStrExt, path::Component};

fn selected_path(value: &OsStr) -> Result<PathBuf> {
    if value.as_bytes().contains(&0) {
        return Err(invalid("invalid cache path"));
    }
    let path = Path::new(value);
    if !path.is_absolute() {
        return Err(invalid("absolute cache path required"));
    }
    let mut result = PathBuf::new();
    for part in path.components() {
        match part {
            Component::RootDir | Component::Normal(_) => result.push(part.as_os_str()),
            _ => return Err(invalid("unsupported cache path component")),
        }
    }
    Ok(result)
}

/// Select an XDG candidate without opening, creating or authorizing any path.
/// Security failure after selecting an absolute XDG path must not fall back.
pub fn linux_cache_base(xdg: Option<&OsStr>, home: Option<&OsStr>) -> Result<PathBuf> {
    if let Some(value) = xdg.filter(|value| !value.is_empty())
        && Path::new(value).is_absolute()
    {
        return selected_path(value);
    }
    let home = home
        .filter(|value| !value.is_empty())
        .ok_or_else(|| invalid("home unavailable"))?;
    Ok(selected_path(home)?.join(".cache"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStringExt;

    #[test]
    fn xdg_priority_and_standard_fallback_are_lexical() {
        assert_eq!(
            linux_cache_base(Some(OsStr::new("/safe/cache")), None).unwrap(),
            PathBuf::from("/safe/cache")
        );
        for value in [
            None,
            Some(OsStr::new("")),
            Some(OsStr::new("relative")),
            Some(OsStr::new("../ignored")),
        ] {
            assert_eq!(
                linux_cache_base(value, Some(OsStr::new("/home/user"))).unwrap(),
                PathBuf::from("/home/user/.cache")
            );
        }
        assert!(linux_cache_base(None, None).is_err());
        assert!(linux_cache_base(None, Some(OsStr::new("relative"))).is_err());
        assert!(
            linux_cache_base(
                Some(OsStr::new("/safe/../other")),
                Some(OsStr::new("/home/user"))
            )
            .is_err()
        );
        assert!(linux_cache_base(None, Some(OsStr::new("/home/../other"))).is_err());
    }

    #[test]
    fn non_utf8_is_preserved_and_nul_is_refused() {
        let path = std::ffi::OsString::from_vec(b"/home/\xff/cache".to_vec());
        assert_eq!(
            linux_cache_base(Some(&path), None).unwrap().as_os_str(),
            path
        );
        let nul = std::ffi::OsString::from_vec(b"/home/\0/cache".to_vec());
        assert!(linux_cache_base(Some(&nul), Some(OsStr::new("/home/user"))).is_err());
    }
}
