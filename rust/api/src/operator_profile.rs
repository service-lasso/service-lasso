//! Private local-operator verifier. Keep password derivation off the HTTP reactor.
use anyhow::{Result, anyhow, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as URL};
use lasso_broker::LocalOperator;
use lasso_state::{OperatorHashes, Workspace};
use subtle::ConstantTimeEq;

fn salt() -> Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| anyhow!("salt unavailable"))?;
    Ok(URL.encode(bytes))
}
fn derive(value: &str, salt: &str) -> Result<String> {
    ensure!(
        !value.is_empty() && value.len() <= 4096,
        "invalid operator input"
    );
    let salt = URL.decode(salt)?;
    ensure!(salt.len() == 16, "invalid salt");
    let mut output = [0; 32];
    let params = scrypt::Params::new(14, 8, 1).map_err(|_| anyhow!("unsupported parameters"))?;
    scrypt::scrypt(value.as_bytes(), &salt, &params, &mut output)
        .map_err(|_| anyhow!("hash unavailable"))?;
    let encoded = URL.encode(output);
    output.fill(0);
    Ok(encoded)
}
fn verify(value: &str, salt: &str, expected: &str) -> bool {
    derive(value, salt).is_ok_and(|hash| bool::from(hash.as_bytes().ct_eq(expected.as_bytes())))
}
pub struct Profile(OperatorHashes);
impl Profile {
    /// Only after checking the actual private enrolled peer.
    pub fn onboard(w: &Workspace, live: &LocalOperator) -> Result<Self> {
        let (token, password) = live.private_material();
        let row = if let Some(row) = w.operator_hashes()? {
            Self::checked(row, live)?.0
        } else {
            let token_salt = salt()?;
            let password_salt = salt()?;
            OperatorHashes {
                version: 1,
                token_hash: derive(token, &token_salt)?,
                password_hash: derive(password, &password_salt)?,
                token_salt,
                password_salt,
                force_sso: live.force_sso(),
                credentials_acknowledged: false,
                seeded_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            }
        };
        w.publish_operator(&row, token, password)?;
        Ok(Self(
            w.operator_hashes()?
                .ok_or_else(|| anyhow!("profile missing"))?,
        ))
    }
    fn checked(row: OperatorHashes, live: &LocalOperator) -> Result<Self> {
        let (token, password) = live.private_material();
        ensure!(
            row.force_sso == live.force_sso()
                && (verify(token, &row.token_salt, &row.token_hash)
                    & verify(password, &row.password_salt, &row.password_hash)),
            "operator authority changed"
        );
        Ok(Self(row))
    }
    pub fn open(w: &Workspace, live: &LocalOperator) -> Result<Self> {
        Self::checked(
            w.operator_hashes()?
                .ok_or_else(|| anyhow!("profile missing"))?,
            live,
        )
    }
    pub fn acknowledge(self, w: &Workspace, live: &LocalOperator) -> Result<()> {
        let profile = Self::checked(self.0, live)?;
        let (token, password) = live.private_material();
        w.acknowledge_operator(&profile.0, token, password)?;
        Ok(())
    }
    pub fn into_hashes(self) -> OperatorHashes {
        self.0
    }
    pub fn pending(&self) -> bool {
        !self.0.credentials_acknowledged
    }
    pub fn verify_token(&self, input: &str) -> bool {
        verify(input, &self.0.token_salt, &self.0.token_hash)
    }
    pub fn verify_password(&self, input: &str) -> bool {
        verify(input, &self.0.password_salt, &self.0.password_hash)
    }
    pub fn force_sso(&self) -> bool {
        self.0.force_sso
    }
}
