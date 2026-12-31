//! Real installer, local bytes. This module never enters the shipped transport.
use super::*;
use serde_json::json;
use std::sync::Mutex;

pub(super) struct Responses(pub(super) Mutex<BTreeMap<String, Vec<u8>>>);

impl Responses {
    pub(super) fn get(&self, url: &str, max: u64) -> Result<Vec<u8>> {
        let bytes = self
            .0
            .lock()
            .unwrap()
            .remove(url)
            .ok_or_else(|| invalid("unexpected or repeated fetch"))?;
        if bytes.len() as u64 > max {
            return Err(invalid("test response limit"));
        }
        Ok(bytes)
    }
}

#[test]
#[ignore = "requires generated private workspace and independently pinned archive"]
fn install_operator() -> Result<()> {
    let home = PathBuf::from(std::env::var("LASSO_COLD_HOME")?);
    assert!(home.is_absolute() && fs::canonicalize(&home)? == home);
    assert!(
        home.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("installed-routes-")
    );
    let role = std::env::var("LASSO_COLD_OPERATOR")?;
    assert!(matches!(role.as_str(), "@cli" | "@tui"));
    let dir = home.join("services").join(&role);
    let manifest: Value = serde_json::from_slice(&fs::read(dir.join("service.json"))?)?;
    let s = resolve(&manifest, &Host::current())?;
    let bytes = fs::read(dir.join("candidate.archive"))?;
    assert_eq!(s.sha256.as_deref(), Some(digest(&bytes).as_str()));
    let url = s.asset_url.clone().unwrap();
    let metadata = format!(
        "https://api.github.com/repos/{}/releases/tags/{}",
        s.repo, s.tag
    );
    let sums = s.checksum_asset.clone().unwrap();
    let sum_url = format!(
        "https://github.com/{}/releases/download/{}/{}",
        s.repo, s.tag, sums
    );
    let release = json!({"tag_name":s.tag,"draft":false,"assets":[
 {"name":s.asset_name,"browser_download_url":url,"size":bytes.len(),"digest":format!("sha256:{}",digest(&bytes))},
 {"name":sums,"browser_download_url":sum_url}]});
    let checksum = format!("{}  {}\n", digest(&bytes), s.asset_name);
    let cache = home.join("workspace/.service-lasso-operators");
    let mut installer = Installer::new(&cache)?;
    let active = cache.join(digest(&serde_json::to_vec(&s)?));
    assert!(!active.try_exists()?);
    installer.responses = Some(Responses(Mutex::new(BTreeMap::from([
        (metadata, serde_json::to_vec(&release)?),
        (sum_url, checksum.into_bytes()),
        (url, bytes),
    ]))));
    assert!(installer.operator_command(&manifest, &role, true).is_err());
    let command = installer.operator_command(&manifest, &role, false)?;
    assert!(
        installer
            .responses
            .as_ref()
            .unwrap()
            .0
            .lock()
            .unwrap()
            .is_empty()
    );
    assert_eq!(command, installer.operator_command(&manifest, &role, true)?);
    let receipt = Installer::verify_cached(&cache, &s)?;
    assert_eq!(command, receipt.command);
    assert_eq!(receipt.root, active.join("payload"));
    File::create_new(dir.join("installed-path"))?
        .write_all(command.to_str().unwrap().as_bytes())?;
    Ok(())
}
