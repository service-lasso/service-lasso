//! Fixed, private reference-compatible files for generated operator profiles.
//! No access to operator plaintext through a state read API.
use crate::{BrokerSetupState, Error, Result, Workspace, io, json};
use cap_std::fs::Dir;
use serde::{Deserialize, Serialize};
use serde_json::json;
const AUTH: &str = "local-operator-auth.json";
const FIRST: &str = "local-operator-first-run.json";
const NEXT: &str = "local-operator-auth.pending";
#[derive(Serialize, Deserialize, PartialEq, Eq, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperatorHashes {
    pub version: u8,
    pub token_salt: String,
    pub token_hash: String,
    pub password_salt: String,
    pub password_hash: String,
    pub force_sso: bool,
    pub seeded_at: String,
    pub credentials_acknowledged: bool,
}
fn read(dir: &Dir, name: &str) -> Result<Option<OperatorHashes>> {
    let Some(bytes) = io::read_private(dir, name)? else {
        return Ok(None);
    };
    let row: OperatorHashes =
        serde_json::from_value(json::parse(&bytes, 4096, 4)?).map_err(|_| Error::Corrupt)?;
    let encoded = |s: &str, n: usize| {
        s.len() == n
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    };
    if row.version != 1
        || !encoded(&row.token_salt, 22)
        || !encoded(&row.password_salt, 22)
        || !encoded(&row.token_hash, 43)
        || !encoded(&row.password_hash, 43)
        || row.token_salt == row.password_salt
        || row.seeded_at.is_empty()
        || row.seeded_at.len() > 64
    {
        return Err(Error::Corrupt);
    }
    Ok(Some(row))
}
pub(crate) fn validate_files(dir: &Dir, enrolled: bool) -> Result<()> {
    let current = read(dir, AUTH)?;
    let candidate = read(dir, NEXT)?;
    let first = io::read_private(dir, FIRST)?;
    if current.is_none() {
        return if candidate.is_none() && first.is_none() {
            Ok(())
        } else {
            Err(Error::Corrupt)
        };
    }
    if !enrolled {
        return Err(Error::Corrupt);
    }
    if let Some(next) = candidate {
        let mut expected = current.ok_or(Error::Corrupt)?;
        if expected.credentials_acknowledged {
            return Err(Error::Corrupt);
        }
        expected.credentials_acknowledged = true;
        if expected != next {
            return Err(Error::Corrupt);
        }
    }
    if let Some(mut bytes) = first {
        let parsed = json::parse(&bytes, 16384, 4);
        bytes.fill(0);
        let value = parsed?;
        if value.as_object().map(|m| m.len()) != Some(3)
            || value["version"] != 1
            || ["token", "password"]
                .iter()
                .any(|key| value[key].as_str().is_none_or(str::is_empty))
        {
            return Err(Error::Corrupt);
        }
    }
    Ok(())
}
impl Workspace {
    fn operator_directory(&self) -> Result<Dir> {
        if self.broker_setup_state()? != BrokerSetupState::Initialized {
            return Err(Error::Corrupt);
        }
        io::child(&self.root, ".service-lasso", false)
    }
    pub fn operator_hashes(&self) -> Result<Option<OperatorHashes>> {
        read(&self.operator_directory()?, AUTH)
    }
    /// Explicit supervisor-only onboarding after readback and hash verification.
    pub fn publish_operator(
        &self,
        row: &OperatorHashes,
        token: &str,
        password: &str,
    ) -> Result<()> {
        let dir = self.operator_directory()?;
        match read(&dir, AUTH)? {
            None if !row.credentials_acknowledged => {
                io::write_new(
                    &dir,
                    AUTH,
                    &serde_json::to_vec(row).map_err(|_| Error::Corrupt)?,
                )?;
                if read(&dir, AUTH)?.as_ref() != Some(row) {
                    return Err(Error::Corrupt);
                }
            }
            Some(existing) if existing == *row => (),
            _ => return Err(Error::Corrupt),
        }
        self.finish_operator(&dir, row, token, password, false)
    }
    pub fn acknowledge_operator(
        &self,
        row: &OperatorHashes,
        token: &str,
        password: &str,
    ) -> Result<()> {
        let dir = self.operator_directory()?;
        if read(&dir, AUTH)?.as_ref() != Some(row) {
            return Err(Error::Corrupt);
        }
        self.finish_operator(&dir, row, token, password, true)
    }
    fn finish_operator(
        &self,
        dir: &Dir,
        row: &OperatorHashes,
        token: &str,
        password: &str,
        ack: bool,
    ) -> Result<()> {
        let expected = json!({"version":1,"token":token,"password":password});
        let first = io::read_private(dir, FIRST)?;
        if let Some(mut bytes) = first {
            let parsed = json::parse(&bytes, 16384, 4);
            bytes.fill(0);
            if parsed? != expected {
                return Err(Error::Corrupt);
            }
        } else if !row.credentials_acknowledged {
            if ack || read(dir, NEXT)?.is_some() {
                return Err(Error::Corrupt);
            }
            let mut bytes = serde_json::to_vec(&expected).map_err(|_| Error::Corrupt)?;
            let write = io::write_new(dir, FIRST, &bytes);
            bytes.fill(0);
            write?;
        }
        let pending = read(dir, NEXT)?;
        if !row.credentials_acknowledged && (ack || pending.is_some()) {
            let mut confirmed = row.clone();
            confirmed.credentials_acknowledged = true;
            if pending.is_none() {
                io::write_new(
                    dir,
                    NEXT,
                    &serde_json::to_vec(&confirmed).map_err(|_| Error::Corrupt)?,
                )?;
            }
            if read(dir, NEXT)?.as_ref() != Some(&confirmed)
                || read(dir, AUTH)?.as_ref() != Some(row)
            {
                return Err(Error::Corrupt);
            }
            dir.rename(NEXT, dir, AUTH)?;
            io::sync_dir(dir)?;
        }
        if read(dir, AUTH)?
            .ok_or(Error::Corrupt)?
            .credentials_acknowledged
        {
            io::remove(dir, FIRST)?;
        }
        self.verify()
    }
}

pub(crate) fn settled_profile(dir: &Dir) -> Result<OperatorHashes> {
    let row = read(dir, AUTH)?.ok_or(Error::Corrupt)?;
    if !row.credentials_acknowledged
        || read(dir, NEXT)?.is_some()
        || io::read_private(dir, FIRST)?.is_some()
    {
        return Err(Error::Corrupt);
    }
    Ok(row)
}
