//! Explicit operator catalog source. No credentials or arbitrary caller URLs.
//! Discovery and component self-update do not call this reader.
use super::*;
use reqwest::{Url, blocking::Client, redirect::Policy};
use std::time::Duration;
const INDEX: &str =
    "https://raw.githubusercontent.com/service-lasso/service-catalog/develop/catalog.json";
const MAX: u64 = 64 * 1024 * 1024;
const EXPANDED: u64 = 256 * 1024 * 1024;
fn github_asset(u: &Url) -> bool {
    u.scheme() == "https"
        && u.username().is_empty()
        && u.password().is_none()
        && u.port().is_none()
        && u.fragment().is_none()
        && u.host_str()
            .is_some_and(|h| h.ends_with(".githubusercontent.com"))
}
fn atom(s: &str) -> bool {
    s.len() <= 128
        && s.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
}
fn get(url: Url, limit: u64, asset: bool) -> Result<Vec<u8>> {
    let redirects = if asset {
        Policy::custom(|attempt| {
            if attempt.previous().len() < 5 && github_asset(attempt.url()) {
                attempt.follow()
            } else {
                attempt.error("unapproved redirect")
            }
        })
    } else {
        Policy::none()
    };
    let response = Client::builder()
        .user_agent("service-lasso-native-packages")
        .retry(reqwest::retry::never())
        .https_only(true)
        .timeout(Duration::from_secs(7))
        .redirect(redirects)
        .build()?
        .get(url)
        .send()
        .map_err(|_| invalid("catalog unavailable"))?;
    if response.status() != reqwest::StatusCode::OK
        || response.content_length().is_some_and(|n| n > limit)
    {
        return Err(invalid("catalog response unavailable"));
    }
    let mut bytes = Vec::new();
    response.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(invalid("catalog response limit"));
    }
    Ok(bytes)
}
pub fn index() -> Result<Vec<u8>> {
    get(Url::parse(INDEX)?, 4 * 1024 * 1024, false)
}
pub fn releases(repo: &str) -> Result<Vec<u8>> {
    if !repo.strip_prefix("service-lasso/").is_some_and(atom) {
        return Err(invalid("unsupported publisher"));
    }
    get(
        Url::parse(&format!(
            "https://api.github.com/repos/{repo}/releases?per_page=30"
        ))?,
        4 * 1024 * 1024,
        false,
    )
}
pub fn archive(repo: &str, tag: &str, name: &str) -> Result<Vec<u8>> {
    if !repo.strip_prefix("service-lasso/").is_some_and(atom)
        || !atom(tag)
        || !atom(name)
        || !name.to_ascii_lowercase().ends_with(".zip")
    {
        return Err(invalid("unsupported package asset"));
    }
    get(
        Url::parse(&format!(
            "https://github.com/{repo}/releases/download/{tag}/{name}"
        ))?,
        MAX,
        true,
    )
}

/// All paths are relative to the directory containing the unique service.json.
/// Own the private extraction directory until publication finishes.
pub struct Package {
    _stage: tempfile::TempDir,
    root: PathBuf,
    sha256: String,
    files: BTreeMap<String, String>,
}
impl Package {
    pub fn inspect(bytes: &[u8]) -> Result<Self> {
        if bytes.len() as u64 > MAX {
            return Err(invalid("package size limit"));
        }
        let stage = tempfile::tempdir()?;
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))?;
        if zip.len() > 4096 {
            return Err(invalid("package entry limit"));
        }
        let mut total = 0_u64;
        let mut root = None;
        for i in 0..zip.len() {
            let entry = zip.by_index_with_options(
                i,
                zip::read::ZipReadOptions::new().enforce_header_consistency(true),
            )?;
            total = total
                .checked_add(entry.size())
                .filter(|v| *v <= EXPANDED)
                .ok_or_else(|| invalid("expanded package size limit"))?;
            let path = safe_path(&entry.name()?)?;
            if path.components().any(|c| {
                c.as_os_str().to_str().is_none_or(|n| {
                    n.starts_with('.')
                        && matches!(
                            n.to_ascii_lowercase().as_str(),
                            ".service-lasso" | ".state" | ".git"
                        )
                })
            }) {
                return Err(invalid("reserved package path"));
            }
            if path
                .file_name()
                .is_some_and(|f| f.eq_ignore_ascii_case("service.json"))
            {
                if root.is_some()
                    || entry.is_dir()
                    || path.file_name().unwrap() != "service.json"
                    || entry.size() > 1048576
                {
                    return Err(invalid("ambiguous service manifest"));
                }
                root = Some(stage.path().join(path.parent().unwrap()));
            }
        }
        let root = root.ok_or_else(|| invalid("service manifest missing"))?;
        extract(bytes, "zip", stage.path())?;
        let files = inventory(&root)?;
        if !files.contains_key("service.json") {
            return Err(invalid("invalid service manifest"));
        }
        Ok(Self {
            _stage: stage,
            root,
            sha256: digest(bytes),
            files,
        })
    }
    pub fn digest(&self) -> &str {
        &self.sha256
    }
    pub fn files(&self) -> impl Iterator<Item = &str> {
        self.files.keys().map(String::as_str)
    }
    pub fn read(&self, name: &str) -> Result<Vec<u8>> {
        let expected = self
            .files
            .get(name)
            .ok_or_else(|| invalid("not a package member"))?;
        let path = self.root.join(safe_path(name)?);
        checked_directories(path.parent().unwrap())?;
        if !fs::symlink_metadata(&path)?.is_file() {
            return Err(invalid("package member changed"));
        }
        let mut bytes = vec![];
        File::open(path)?
            .take(EXPANDED + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > EXPANDED || &digest(&bytes) != expected {
            return Err(invalid("package member changed"));
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn archive(names: &[&str]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for name in names {
            w.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(name.as_bytes()).unwrap();
        }
        w.finish().unwrap().into_inner()
    }
    #[test]
    fn single_service_tree_only_and_recheck_each_member() {
        let data = archive(&["package/service.json", "package/sub/data.txt", "other.md"]);
        let p = Package::inspect(&data).unwrap();
        assert_eq!(
            p.files().collect::<Vec<_>>(),
            ["service.json", "sub/data.txt"]
        );
        assert_eq!(p.read("sub/data.txt").unwrap(), b"package/sub/data.txt");
        assert!(p.read("../other.md").is_err());
        fs::write(p.root.join("sub/data.txt"), "changed").unwrap();
        assert!(p.read("sub/data.txt").is_err());
    }
    #[test]
    fn reject_ambiguous_or_reserved_service_trees() {
        for path in [
            "another/service.json",
            "Service.JSON",
            "../escape",
            ".state/foreign",
            ".service-lasso/native-state/state.json",
            "NUL.txt",
            "a/../b",
        ] {
            assert!(
                Package::inspect(&archive(&["service.json", path])).is_err(),
                "{path}"
            );
        }
        assert!(Package::inspect(&archive(&["binary-only.exe"])).is_err());
    }
}
