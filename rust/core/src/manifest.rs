//! Local operator-selected manifest roots. No implicit install, network or environment lookup.
use anyhow::{Context, Result, bail, ensure};
use lasso_engine_prototype::Request;
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};

pub fn part(s: &str) -> Result<()> {
    let name = s.strip_prefix('@').unwrap_or(s);
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    ensure!(
        name.as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
            && s.len() <= 128
            && !s.ends_with('.')
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            && !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            && !(stem.len() == 4
                && (stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.as_bytes()[3].is_ascii_digit()),
        "nonportable path component"
    );
    Ok(())
}
pub fn plain(p: &Path, dir: bool) -> Result<()> {
    let m = fs::symlink_metadata(p)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(m.file_attributes() & 0x400 == 0, "redirected path");
    }
    ensure!(
        if dir { m.is_dir() } else { m.is_file() },
        "unexpected path type"
    );
    Ok(())
}
pub fn json_file(p: &Path) -> Result<V> {
    plain(p, false)?;
    let mut data = Vec::new();
    fs::File::open(p)?.take(4194305).read_to_end(&mut data)?;
    ensure!(data.len() <= 4194304, "oversized document");
    lasso_state::decode_bounded_json(&data).context("invalid JSON document")
}
pub fn host() -> (&'static str, &'static str) {
    (
        match std::env::consts::OS {
            "windows" => "win32",
            "macos" => "darwin",
            s => s,
        },
        match std::env::consts::ARCH {
            "x86_64" => "x64",
            "aarch64" => "arm64",
            "x86" => "ia32",
            s => s,
        },
    )
}
pub struct Inventory {
    pub root: PathBuf,
    pub services: BTreeMap<String, V>,
    pub graph: Request,
    pub digest: String,
}
impl Inventory {
    pub fn load(root: &Path) -> Result<Self> {
        plain(root, true)?;
        let root = root.canonicalize()?;
        let mut services = BTreeMap::new();
        let mut folded = BTreeSet::new();
        let mut total = 0;
        for e in fs::read_dir(&root)? {
            let e = e?;
            let p = e.path();
            if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            ensure!(!e.file_type()?.is_symlink(), "redirected service root");
            if !e.file_type()?.is_dir() {
                continue;
            }
            plain(&p, true)?;
            let file = p.join("service.json");
            if !file.try_exists()? {
                continue;
            }
            let value = json_file(&file)?;
            let id = value["id"]
                .as_str()
                .context("missing service identity")?
                .to_owned();
            part(&id)?;
            ensure!(
                e.file_name() == id.as_str() && folded.insert(id.to_ascii_lowercase()),
                "directory identity mismatch or alias"
            );
            ensure!(
                value["name"].is_string() && value.get("enabled").is_none_or(V::is_boolean),
                "invalid name or enabled"
            );
            total += value.to_string().len();
            ensure!(
                total <= 4 * 1024 * 1024 && services.len() < 1000,
                "catalog exceeds limits"
            );
            services.insert(id, value);
        }
        let (platform, arch) = host();
        let digest = format!("{:x}", Sha256::digest(serde_json::to_vec(&services)?));
        let graph: Request = serde_json::from_value(
            json!({"schemaVersion":"service-lasso-rust-snapshot.v1","platform":platform,"arch":arch,"services":services.values().collect::<Vec<_>>()}),
        )?;
        graph.validate().map_err(anyhow::Error::msg)?;
        Ok(Self {
            root,
            services,
            graph,
            digest,
        })
    }
    pub fn order(&self, id: &str) -> Result<Vec<String>> {
        let mut order = self.graph.startup(id).map_err(anyhow::Error::msg)?;
        order.push(id.to_owned());
        for key in &order {
            ensure!(
                self.services[key]["enabled"] != false,
                "disabled service in launch plan"
            )
        }
        Ok(order)
    }
    pub fn lock(&self) -> Result<V> {
        let mut rows = Vec::new();
        let plan = self.graph.plan();
        for row in plan["platforms"]["ok"]
            .as_array()
            .context("platform selection failed")?
        {
            let id = row["id"].as_str().unwrap();
            let service = &self.services[id];
            let src = &service["artifact"]["source"];
            let def = &row["selection"]["definition"];
            if def.is_null() {
                continue;
            }
            let trim = |v: &V| {
                v.as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
            };
            let Some(tag) = trim(&src["tag"]).or_else(|| trim(&src["channel"])) else {
                continue;
            };
            if tag == "latest" {
                continue;
            }
            let Some(asset) = trim(&def["assetName"]).or_else(|| {
                trim(&def["assetUrl"]).and_then(|s| {
                    s.split(['?', '#'])
                        .next()?
                        .rsplit('/')
                        .next()
                        .map(String::from)
                })
            }) else {
                continue;
            };
            let mut deps = service["depend_on"].as_array().cloned().unwrap_or_default();
            deps.sort_by(|a, b| {
                a.as_str()
                    .unwrap()
                    .encode_utf16()
                    .cmp(b.as_str().unwrap().encode_utf16())
            });
            rows.push(json!({"serviceId":id,"sourceType":src["type"],"sourceRepo":src["repo"],"releaseTag":tag,
   "channel":trim(&src["channel"]),"platform":row["selection"]["platformKey"],"assetName":asset,"assetUrl":trim(&def["assetUrl"]),
   "archiveType":def["archiveType"],"checksumSha256":trim(&def["sha256"]).or_else(||trim(&def["checksum"]["value"])),"dependencies":deps}));
        }
        rows.sort_by(|a, b| {
            lasso_engine_prototype::locale(
                a["serviceId"].as_str().unwrap(),
                b["serviceId"].as_str().unwrap(),
            )
        });
        Ok(json!({"lockfileVersion":1,"generatedBy":"service-lasso","services":rows}))
    }
    pub fn verify_lock(&self) -> Result<()> {
        let path = self.root.join("service-lasso.lock.json");
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
            _ => {}
        }
        let mut actual = json_file(&path)?;
        let Some(stamp) = actual
            .as_object_mut()
            .and_then(|obj| obj.remove("generatedAt"))
        else {
            bail!("lockfile timestamp missing")
        };
        ensure!(
            stamp.as_str().is_some_and(|s| !s.is_empty()) && actual == self.lock()?,
            "lockfile drift"
        );
        Ok(())
    }
}
