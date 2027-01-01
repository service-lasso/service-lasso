//! Unwired, deterministic lookup key; the full record is not authority.
use super::*;

const MAGIC: &[u8] = b"service-lasso.operator-selection\0\x01";
const LIMIT: usize = 8192;

pub struct SelectedOperatorKey {
    record: Vec<u8>,
    lookup: String,
}

impl SelectedOperatorKey {
    pub fn record(&self) -> &[u8] {
        &self.record
    }
    pub fn lookup(&self) -> &str {
        &self.lookup
    }
}

fn encode(selection: &Selection) -> Result<Vec<u8>> {
    fn append(out: &mut Vec<u8>, bytes: &[u8]) -> Result<()> {
        if out.len().checked_add(bytes.len()).is_none_or(|n| n > LIMIT) {
            return Err(invalid("operator selection record too large"));
        }
        out.extend_from_slice(bytes);
        Ok(())
    }
    fn text(out: &mut Vec<u8>, value: &str) -> Result<()> {
        let length = u32::try_from(value.len())
            .map_err(|_| invalid("operator selection field too large"))?;
        append(out, &length.to_be_bytes())?;
        append(out, value.as_bytes())
    }
    fn optional(out: &mut Vec<u8>, value: &Option<String>) -> Result<()> {
        match value {
            None => append(out, &[0]),
            Some(value) => {
                append(out, &[1])?;
                text(out, value)
            }
        }
    }
    // Exhaustive destructuring requires an explicit encoding decision if a
    // future Selection or Host gains a field.
    let Selection {
        service_id,
        version,
        host: Host { platform, arch },
        platform_key,
        repo,
        tag,
        asset_name,
        archive_type,
        asset_url,
        sha256,
        checksum_asset,
        command,
        args,
    } = selection;
    let mut record = Vec::new();
    append(&mut record, MAGIC)?;
    for value in [
        service_id,
        version,
        platform,
        arch,
        platform_key,
        repo,
        tag,
        asset_name,
        archive_type,
    ] {
        text(&mut record, value)?;
    }
    optional(&mut record, asset_url)?;
    optional(&mut record, sha256)?;
    optional(&mut record, checksum_asset)?;
    text(&mut record, command)?;
    let count = u32::try_from(args.len()).map_err(|_| invalid("too many operator arguments"))?;
    append(&mut record, &count.to_be_bytes())?;
    for argument in args {
        text(&mut record, argument)?;
    }
    Ok(record)
}

/// Validate a selected operator and derive its bounded exact lookup record.
/// Slot admission must compare the complete record; the digest is not authority.
pub fn selected_operator_key(manifest: &Value, id: &str) -> Result<SelectedOperatorKey> {
    let selection = operator::select_operator(manifest, id)?;
    let record = encode(&selection)?;
    let lookup = digest(&record);
    Ok(SelectedOperatorKey { record, lookup })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Selection {
        Selection {
            service_id: "a".into(),
            version: "b".into(),
            host: Host {
                platform: "c".into(),
                arch: "d".into(),
            },
            platform_key: "e".into(),
            repo: "f".into(),
            tag: "g".into(),
            asset_name: "h".into(),
            archive_type: "i".into(),
            asset_url: None,
            sha256: Some("j".into()),
            checksum_asset: Some(String::new()),
            command: "k".into(),
            args: vec!["l".into(), String::new()],
        }
    }

    #[test]
    fn encoding_matches_fixed_golden_and_distinguishes_fields() {
        let selection = sample();
        let record = encode(&selection).unwrap();
        let expected = "736572766963652d6c6173736f2e6f70657261746f722d73656c656374696f6e00010000000161000000016200000001630000000164000000016500000001660000000167000000016800000001690001000000016a0100000000000000016b00000002000000016c00000000";
        assert_eq!(
            record
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>(),
            expected
        );
        assert_eq!(
            digest(&record),
            "76b1d7504be62d6e6d628569e2dbd6f63e0318890d37d6d69964a533e455354d"
        );
        assert_eq!(encode(&selection).unwrap(), record);
        let mut alternatives = Vec::new();
        let mut role = selection.clone();
        role.service_id = "z".into();
        alternatives.push(role);
        let mut host = selection.clone();
        host.host.arch = "z".into();
        alternatives.push(host);
        let mut pin = selection.clone();
        pin.sha256 = Some("z".into());
        alternatives.push(pin);
        let mut option = selection.clone();
        option.checksum_asset = None;
        alternatives.push(option);
        let mut vector = selection.clone();
        vector.args = vec!["l".into()];
        alternatives.push(vector);
        for value in alternatives {
            assert_ne!(encode(&value).unwrap(), record);
        }
    }

    #[test]
    fn record_bound_is_exact() {
        let mut selection = sample();
        let initial = encode(&selection).unwrap().len();
        selection.service_id.push_str(&"x".repeat(LIMIT - initial));
        assert_eq!(encode(&selection).unwrap().len(), LIMIT);
        selection.service_id.push('x');
        assert!(encode(&selection).is_err());
    }
}
