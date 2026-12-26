//! Only the supervisor's process-bound private client can use these fixed records.
//! No caller-selected selector and no Debug or serialization of operator material.
use super::{Client, Error, lifecycle::Operation};
use serde_json::{Value, json};

pub struct LocalOperator {
    token: String,
    password: String,
    force_sso: bool,
}
impl LocalOperator {
    pub fn force_sso(&self) -> bool {
        self.force_sso
    }
    /// Only for the protected supervisor hash writer and first-run acknowledgement.
    pub fn private_material(&self) -> (&str, &str) {
        (&self.token, &self.password)
    }
}
fn fields(value: &Value) -> Result<&Value, Error> {
    let data = &value["data"];
    if !data["metadata"]["version"]
        .as_u64()
        .is_some_and(|v| (1..=9_007_199_254_740_991).contains(&v))
        || !data["data"].is_object()
    {
        return Err(Error::InvalidResponse);
    }
    Ok(&data["data"])
}
fn policy(value: &Value) -> Result<bool, Error> {
    match fields(value)?["FORCE_SSO"].as_str() {
        Some(s) if s.eq_ignore_ascii_case("true") || s == "1" => Ok(true),
        Some(s) if s.eq_ignore_ascii_case("false") || s == "0" => Ok(false),
        _ => Err(Error::InvalidResponse),
    }
}
fn parse(value: &Value, force_sso: bool) -> Result<LocalOperator, Error> {
    let data = fields(value)?;
    let get = |key: &str| {
        data[key]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 4096 && !s.chars().any(char::is_control))
            .map(String::from)
            .ok_or(Error::InvalidResponse)
    };
    let token = get("LOCAL_ADMIN_TOKEN")?;
    let password = get("LOCAL_OPERATOR_PASSWORD")?;
    if data["LOCAL_OPERATOR_USERNAME"] != "local-operator" || token == password {
        return Err(Error::InvalidResponse);
    }
    Ok(LocalOperator {
        token,
        password,
        force_sso,
    })
}
impl Client {
    async fn operator_read(&self, op: Operation<'_>) -> Result<Option<Value>, Error> {
        if self.required_pid.is_none() {
            return Err(Error::Denied);
        }
        let data = tokio::time::timeout(self.deadline, self.connect(op, Vec::new()))
            .await
            .map_err(|_| Error::Timeout)??;
        if data.is_null() {
            return Ok(None);
        }
        fields(&data)?;
        Ok(Some(data))
    }
    async fn operator_create(
        &self,
        op: Operation<'_>,
        read: Operation<'_>,
        data: Value,
    ) -> Result<Value, Error> {
        if self.required_pid.is_none() {
            return Err(Error::Denied);
        }
        let payload = serde_json::to_vec(&json!({"data":data,"options":{"cas":0}}))
            .map_err(|_| Error::InvalidConfiguration)?;
        tokio::time::timeout(self.deadline, self.connect(op, payload))
            .await
            .map_err(|_| Error::Timeout)??;
        let confirmed = self
            .operator_read(read)
            .await?
            .ok_or(Error::InvalidResponse)?;
        if fields(&confirmed)? != &data || confirmed["data"]["metadata"]["version"] != 1 {
            return Err(Error::InvalidResponse);
        }
        Ok(confirmed)
    }
    /// Read-only; never repair, initialize, or fall back when authority is absent.
    pub async fn local_operator(&self) -> Result<LocalOperator, Error> {
        let row = self
            .operator_read(Operation::ReadAuthPolicy)
            .await?
            .ok_or(Error::Denied)?;
        let forced = policy(&row)?;
        let record = self
            .operator_read(Operation::ReadOperator)
            .await?
            .ok_or(Error::Denied)?;
        parse(&record, forced)
    }
    /// Explicit initial onboarding only. Existing records win, including after
    /// uncertain write completion. Never patch a partially populated identity.
    pub async fn onboard_local_operator(
        &self,
        token: &str,
        password: &str,
    ) -> Result<LocalOperator, Error> {
        if token == password
            || [token, password].iter().any(|s| {
                s.len() != 43
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
            })
        {
            return Err(Error::InvalidConfiguration);
        }
        let auth = self.operator_read(Operation::ReadAuthPolicy).await?;
        let operator = self.operator_read(Operation::ReadOperator).await?;
        if let Some(record) = operator {
            return parse(&record, policy(&auth.ok_or(Error::Denied)?)?);
        }
        let auth = match auth {
            Some(v) => v,
            None => {
                self.operator_create(
                    Operation::CreateAuthPolicy,
                    Operation::ReadAuthPolicy,
                    json!({"FORCE_SSO":"false"}),
                )
                .await?
            }
        };
        let forced = policy(&auth)?;
        let row=self.operator_create(Operation::CreateOperator,Operation::ReadOperator,json!({"LOCAL_OPERATOR_USERNAME":"local-operator","LOCAL_ADMIN_TOKEN":token,"LOCAL_OPERATOR_PASSWORD":password})).await?;
        parse(&row, forced)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn record() -> Value {
        json!({"data":{"metadata":{"version":1},"data":{"FORCE_SSO":"true","LOCAL_OPERATOR_USERNAME":"local-operator","LOCAL_ADMIN_TOKEN":"test-token","LOCAL_OPERATOR_PASSWORD":"test-password"}}})
    }
    #[test]
    fn strict_identity_and_policy() {
        let valid = record();
        assert!(policy(&valid).unwrap());
        assert!(parse(&valid, true).unwrap().force_sso());
        for key in [
            "LOCAL_OPERATOR_USERNAME",
            "LOCAL_ADMIN_TOKEN",
            "LOCAL_OPERATOR_PASSWORD",
        ] {
            for bad in [Value::Null, json!(""), json!(false), json!("bad\nfield")] {
                let mut data = record();
                data["data"]["data"][key] = bad;
                assert!(parse(&data, false).is_err());
            }
        }
        for bad in [json!("unknown"), json!(false), Value::Null, json!("")] {
            let mut data = record();
            data["data"]["data"]["FORCE_SSO"] = bad;
            assert!(policy(&data).is_err());
        }
        for bad in [Value::Null, json!(0), json!(true), json!(1.1), json!(-1)] {
            let mut data = record();
            data["data"]["metadata"]["version"] = bad;
            assert!(parse(&data, false).is_err());
        }
    }
}
