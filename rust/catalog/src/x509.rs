//! Bounded, dependency-light X.509 v3 certificate parsing and code-signing chain
//! verification built on `ring` and `sha2`. SPEC-2767.
use crate::{Result, invalid};
use ring::signature::{
    ECDSA_P256_SHA256_ASN1, ECDSA_P256_SHA256_FIXED, ECDSA_P384_SHA384_ASN1,
    ECDSA_P384_SHA384_FIXED, ED25519, RSA_PKCS1_2048_8192_SHA256, RSA_PKCS1_2048_8192_SHA384,
    RSA_PKCS1_2048_8192_SHA512, UnparsedPublicKey,
};
use sha2::{Digest, Sha256};

pub const OID_COMMON_NAME: &str = "2.5.4.3";
pub const OID_EXTENDED_KEY_USAGE: &str = "2.5.29.37";
pub const OID_BASIC_CONSTRAINTS: &str = "2.5.29.19";
pub const OID_KEY_USAGE: &str = "2.5.29.15";
pub const OID_EKU_CODE_SIGNING: &str = "1.3.6.1.5.5.7.3.3";
pub const OID_EKU_SERVER_AUTH: &str = "1.3.6.1.5.5.7.3.1";
pub const OID_EKU_CLIENT_AUTH: &str = "1.3.6.1.5.5.7.3.2";
pub const OID_EKU_EMAIL_PROTECTION: &str = "1.3.6.1.5.5.7.3.4";
pub const OID_EKU_TIME_STAMPING: &str = "1.3.6.1.5.5.7.3.8";
pub const OID_ED25519: &str = "1.3.101.112";
pub const OID_EC_PUBLIC_KEY: &str = "1.2.840.10045.2.1";
pub const OID_EC_P256: &str = "1.2.840.10045.3.1.7";
pub const OID_EC_P384: &str = "1.3.132.0.34";
pub const OID_RSA_ENCRYPTION: &str = "1.2.840.113549.1.1.1";
pub const OID_SHA256_WITH_RSA: &str = "1.2.840.113549.1.1.11";
pub const OID_SHA384_WITH_RSA: &str = "1.2.840.113549.1.1.12";
pub const OID_SHA512_WITH_RSA: &str = "1.2.840.113549.1.1.13";
pub const OID_ECDSA_WITH_SHA256: &str = "1.2.840.10045.4.3.2";
pub const OID_ECDSA_WITH_SHA384: &str = "1.2.840.10045.4.3.3";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct X509Certificate {
    pub der: Vec<u8>,
    pub tbs_der: Vec<u8>,
    pub version: u8,
    pub serial: String,
    pub signature_algorithm: String,
    pub signature: Vec<u8>,
    pub issuer: String,
    pub issuer_der: Vec<u8>,
    pub subject: String,
    pub subject_der: Vec<u8>,
    pub not_before: u64,
    pub not_after: u64,
    pub spki_der: Vec<u8>,
    pub spki_algorithm: String,
    pub spki_algorithm_name: String,
    pub public_key: Vec<u8>,
    pub eku: Vec<String>,
    pub is_ca: bool,
    pub key_usage: Vec<String>,
    pub fingerprint: String,
    pub spki_fingerprint: String,
}

impl X509Certificate {
    pub fn eku_names(&self) -> Vec<String> {
        self.eku
            .iter()
            .map(|oid| eku_name(oid).to_owned())
            .collect()
    }

    pub fn has_code_signing_eku(&self) -> bool {
        self.eku.iter().any(|oid| oid == OID_EKU_CODE_SIGNING)
    }

    pub fn is_valid_at(&self, now_unix: u64) -> bool {
        self.not_before <= now_unix && now_unix <= self.not_after
    }

    pub fn is_self_issued(&self) -> bool {
        self.issuer_der == self.subject_der
    }

    pub fn has_key_cert_sign(&self) -> bool {
        self.key_usage.is_empty() || self.key_usage.iter().any(|usage| usage == "keyCertSign")
    }
}

pub fn eku_name(oid: &str) -> &'static str {
    match oid {
        OID_EKU_CODE_SIGNING => "codeSigning",
        OID_EKU_SERVER_AUTH => "serverAuth",
        OID_EKU_CLIENT_AUTH => "clientAuth",
        OID_EKU_EMAIL_PROTECTION => "emailProtection",
        OID_EKU_TIME_STAMPING => "timeStamping",
        _ => "unknown",
    }
}

#[derive(Debug, Clone, Copy)]
struct Tlv<'a> {
    tag: u8,
    content: &'a [u8],
    full: &'a [u8],
}

fn read_tlv(input: &[u8]) -> Result<(Tlv<'_>, &[u8])> {
    let (&tag, rest) = input
        .split_first()
        .ok_or_else(|| invalid("truncated DER value"))?;
    let (&first, mut rest) = rest
        .split_first()
        .ok_or_else(|| invalid("truncated DER length"))?;
    let length = if first & 0x80 == 0 {
        usize::from(first)
    } else {
        let count = usize::from(first & 0x7f);
        if count == 0 || count > 4 || count > rest.len() {
            return Err(invalid("invalid DER length"));
        }
        let mut length = 0usize;
        for byte in &rest[..count] {
            length = (length << 8) | usize::from(*byte);
        }
        rest = &rest[count..];
        length
    };
    if length > rest.len() {
        return Err(invalid("DER value exceeds input"));
    }
    let content = &rest[..length];
    let consumed = input.len() - rest.len() + length;
    Ok((
        Tlv {
            tag,
            content,
            full: &input[..consumed],
        },
        &rest[length..],
    ))
}

fn expect_single<'a>(input: &'a [u8], tag: u8, what: &str) -> Result<Tlv<'a>> {
    let (tlv, rest) = read_tlv(input)?;
    if tlv.tag != tag || !rest.is_empty() {
        return Err(invalid(what));
    }
    Ok(tlv)
}

fn parse_uint(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut value = bytes;
    while value.len() > 1 && value[0] == 0 {
        value = &value[1..];
    }
    if value.is_empty() {
        return Err(invalid("empty DER integer"));
    }
    Ok(value.to_vec())
}

fn parse_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn parse_oid(bytes: &[u8]) -> Result<String> {
    let (&first, mut rest) = bytes
        .split_first()
        .ok_or_else(|| invalid("empty DER OID"))?;
    let mut parts = Vec::new();
    let first_arc = u64::from(first);
    if first_arc < 40 {
        parts.push(0);
        parts.push(first_arc);
    } else if first_arc < 80 {
        parts.push(1);
        parts.push(first_arc - 40);
    } else {
        parts.push(2);
        parts.push(first_arc - 80);
    }
    while !rest.is_empty() {
        let mut value = 0u64;
        let mut count = 0usize;
        loop {
            let (&byte, remaining) = rest
                .split_first()
                .ok_or_else(|| invalid("truncated DER OID"))?;
            rest = remaining;
            count += 1;
            if count > 9 {
                return Err(invalid("oversized DER OID arc"));
            }
            value = value
                .checked_shl(7)
                .ok_or_else(|| invalid("oversized DER OID arc"))?
                | u64::from(byte & 0x7f);
            if byte & 0x80 == 0 {
                break;
            }
        }
        parts.push(value);
    }
    Ok(parts
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join("."))
}

fn parse_directory_string(tag: u8, bytes: &[u8]) -> Result<String> {
    match tag {
        0x0c | 0x12 | 0x13 | 0x14 | 0x16 | 0x1a => {
            let text = std::str::from_utf8(bytes)
                .map_err(|_| invalid("invalid certificate directory string"))?;
            if text.chars().any(char::is_control) {
                return Err(invalid("invalid certificate directory string"));
            }
            Ok(text.to_owned())
        }
        0x1e => {
            let mut units = Vec::new();
            if !bytes.len().is_multiple_of(2) {
                return Err(invalid("invalid BMPString"));
            }
            for pair in bytes.chunks(2) {
                units.push(u16::from_be_bytes([pair[0], pair[1]]));
            }
            String::from_utf16(&units).map_err(|_| invalid("invalid BMPString"))
        }
        _ => Err(invalid("unsupported certificate name attribute type")),
    }
}

fn attribute_name(oid: &str) -> &str {
    match oid {
        "2.5.4.3" => "CN",
        "2.5.4.6" => "C",
        "2.5.4.7" => "L",
        "2.5.4.8" => "ST",
        "2.5.4.10" => "O",
        "2.5.4.11" => "OU",
        "2.5.4.5" => "serialNumber",
        "1.2.840.113549.1.9.1" => "emailAddress",
        "0.9.2342.19200300.100.1.25" => "DC",
        _ => "OID",
    }
}

fn parse_name(tlv: &Tlv<'_>) -> Result<String> {
    if tlv.tag != 0x30 {
        return Err(invalid("invalid certificate name"));
    }
    let mut rdns = Vec::new();
    let mut rest = tlv.content;
    while !rest.is_empty() {
        let (set, next) = read_tlv(rest)?;
        if set.tag != 0x31 {
            return Err(invalid("invalid certificate RDN"));
        }
        rest = next;
        let mut attributes = Vec::new();
        let mut values = set.content;
        while !values.is_empty() {
            let (seq, next) = read_tlv(values)?;
            if seq.tag != 0x30 {
                return Err(invalid("invalid certificate attribute"));
            }
            values = next;
            let (oid, after_oid) = read_tlv(seq.content)?;
            if oid.tag != 0x06 {
                return Err(invalid("invalid certificate attribute OID"));
            }
            let oid = parse_oid(oid.content)?;
            let (value_tlv, trailing) = read_tlv(after_oid)?;
            if !trailing.is_empty() {
                return Err(invalid("invalid certificate attribute value"));
            }
            let value = parse_directory_string(value_tlv.tag, value_tlv.content)?;
            attributes.push(format!("{}={value}", attribute_name(&oid)));
        }
        if attributes.is_empty() {
            return Err(invalid("empty certificate RDN"));
        }
        rdns.push(attributes.join("+"));
    }
    if rdns.is_empty() {
        return Err(invalid("empty certificate name"));
    }
    Ok(rdns.join(","))
}

fn parse_algorithm_identifier<'a>(tlv: &'a Tlv<'a>) -> Result<(String, Option<Tlv<'a>>)> {
    if tlv.tag != 0x30 {
        return Err(invalid("invalid algorithm identifier"));
    }
    let (oid, rest) = read_tlv(tlv.content)?;
    if oid.tag != 0x06 {
        return Err(invalid("invalid algorithm identifier OID"));
    }
    let oid = parse_oid(oid.content)?;
    let parameters = if rest.is_empty() {
        None
    } else {
        let (param, trailing) = read_tlv(rest)?;
        if !trailing.is_empty() {
            return Err(invalid("invalid algorithm identifier parameters"));
        }
        Some(param)
    };
    Ok((oid, parameters))
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let month_index = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * month_index + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn parse_asn1_time(tag: u8, bytes: &[u8]) -> Result<u64> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| invalid("invalid certificate time"))?
        .trim_end_matches('Z');
    let (year, rest) = match tag {
        0x17 if text.len() == 12 => {
            let yy: i64 = text[..2]
                .parse()
                .map_err(|_| invalid("invalid UTCTime year"))?;
            (if yy >= 50 { 1900 + yy } else { 2000 + yy }, &text[2..])
        }
        0x18 if text.len() == 14 => {
            let year: i64 = text[..4]
                .parse()
                .map_err(|_| invalid("invalid GeneralizedTime year"))?;
            (year, &text[4..])
        }
        _ => return Err(invalid("unsupported certificate time encoding")),
    };
    if rest.len() != 10 || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid("invalid certificate time"));
    }
    let month: i64 = rest[0..2].parse().map_err(|_| invalid("invalid month"))?;
    let day: i64 = rest[2..4].parse().map_err(|_| invalid("invalid day"))?;
    let hour: i64 = rest[4..6].parse().map_err(|_| invalid("invalid hour"))?;
    let minute: i64 = rest[6..8].parse().map_err(|_| invalid("invalid minute"))?;
    let second: i64 = rest[8..10].parse().map_err(|_| invalid("invalid second"))?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&minute)
        || !(0..=60).contains(&second)
    {
        return Err(invalid("invalid certificate time range"));
    }
    let days = days_from_civil(year, month, day);
    let seconds = days
        .checked_mul(86_400)
        .and_then(|v| v.checked_add(hour * 3600 + minute * 60 + second))
        .ok_or_else(|| invalid("certificate time overflow"))?;
    u64::try_from(seconds).map_err(|_| invalid("negative certificate time"))
}

fn parse_key_usage(bytes: &[u8]) -> Vec<String> {
    let Some((&unused, bits)) = bytes.split_first() else {
        return Vec::new();
    };
    if unused > 7 || bits.is_empty() {
        return Vec::new();
    }
    let names = [
        "digitalSignature",
        "nonRepudiation",
        "keyEncipherment",
        "dataEncipherment",
        "keyAgreement",
        "keyCertSign",
        "cRLSign",
        "encipherOnly",
        "decipherOnly",
    ];
    let total_bits = bits.len() * 8 - usize::from(unused);
    let mut out = Vec::new();
    for (index, name) in names.iter().enumerate() {
        if index < total_bits {
            let byte = bits[index / 8];
            if byte & (0x80 >> (index % 8)) != 0 {
                out.push((*name).to_owned());
            }
        }
    }
    out
}

fn parse_spki(tlv: &Tlv<'_>) -> Result<(Vec<u8>, String, String, Vec<u8>)> {
    if tlv.tag != 0x30 {
        return Err(invalid("invalid SubjectPublicKeyInfo"));
    }
    let (algorithm_tlv, rest) = read_tlv(tlv.content)?;
    let (algorithm_oid, parameters) = parse_algorithm_identifier(&algorithm_tlv)?;
    let (key_bits, trailing) = read_tlv(rest)?;
    if key_bits.tag != 0x03 || !trailing.is_empty() {
        return Err(invalid("invalid SubjectPublicKeyInfo bit string"));
    }
    let (&unused, key) = key_bits
        .content
        .split_first()
        .ok_or_else(|| invalid("empty SubjectPublicKeyInfo bit string"))?;
    if unused != 0 || key.is_empty() {
        return Err(invalid("unsupported SubjectPublicKeyInfo bit string"));
    }
    let algorithm_name = match algorithm_oid.as_str() {
        OID_ED25519 => "Ed25519".to_owned(),
        OID_EC_PUBLIC_KEY => {
            let curve = parameters
                .as_ref()
                .ok_or_else(|| invalid("missing EC parameters"))?;
            if curve.tag != 0x06 {
                return Err(invalid("unsupported EC parameters"));
            }
            match parse_oid(curve.content)?.as_str() {
                OID_EC_P256 => "ECDSA-P256".to_owned(),
                OID_EC_P384 => "ECDSA-P384".to_owned(),
                _ => return Err(invalid("unsupported EC curve")),
            }
        }
        OID_RSA_ENCRYPTION => "RSA".to_owned(),
        _ => return Err(invalid("unsupported public key algorithm")),
    };
    Ok((
        tlv.full.to_vec(),
        algorithm_oid,
        algorithm_name,
        key.to_vec(),
    ))
}

fn parse_extensions(tlv: &Tlv<'_>) -> Result<(Vec<String>, bool, Vec<String>)> {
    if tlv.tag != 0xa3 {
        return Err(invalid("invalid certificate extensions wrapper"));
    }
    let sequence = expect_single(tlv.content, 0x30, "invalid certificate extensions")?;
    let mut eku = Vec::new();
    let mut is_ca = false;
    let mut key_usage = Vec::new();
    let mut rest = sequence.content;
    while !rest.is_empty() {
        let (extension, next) = read_tlv(rest)?;
        rest = next;
        if extension.tag != 0x30 {
            return Err(invalid("invalid certificate extension"));
        }
        let (oid, after_oid) = read_tlv(extension.content)?;
        if oid.tag != 0x06 {
            return Err(invalid("invalid certificate extension OID"));
        }
        let oid = parse_oid(oid.content)?;
        let (critical, after_critical) = {
            let (candidate, remaining) = read_tlv(after_oid)?;
            if candidate.tag == 0x01 {
                (Some(candidate), remaining)
            } else {
                (None, after_oid)
            }
        };
        if let Some(critical) = critical
            && critical.content.len() != 1
        {
            return Err(invalid("invalid certificate extension critical flag"));
        }
        let (value, trailing) = read_tlv(after_critical)?;
        if value.tag != 0x04 || !trailing.is_empty() {
            return Err(invalid("invalid certificate extension value"));
        }
        match oid.as_str() {
            OID_EXTENDED_KEY_USAGE => {
                let sequence = expect_single(value.content, 0x30, "invalid EKU extension")?;
                let mut cursor = sequence.content;
                while !cursor.is_empty() {
                    let (entry, remaining) = read_tlv(cursor)?;
                    cursor = remaining;
                    if entry.tag != 0x06 {
                        return Err(invalid("invalid EKU OID"));
                    }
                    let entry = parse_oid(entry.content)?;
                    if !eku.contains(&entry) {
                        eku.push(entry);
                    }
                }
            }
            OID_BASIC_CONSTRAINTS => {
                let sequence = expect_single(value.content, 0x30, "invalid basic constraints")?;
                let mut cursor = sequence.content;
                if !cursor.is_empty() {
                    let (maybe_bool, remaining) = read_tlv(cursor)?;
                    if maybe_bool.tag == 0x01 {
                        if maybe_bool.content.len() != 1 {
                            return Err(invalid("invalid basic constraints CA flag"));
                        }
                        is_ca = maybe_bool.content[0] != 0;
                        cursor = remaining;
                    }
                    if !cursor.is_empty() {
                        let (path_len, remaining) = read_tlv(cursor)?;
                        if path_len.tag != 0x02 || !remaining.is_empty() {
                            return Err(invalid("invalid basic constraints path length"));
                        }
                    }
                }
            }
            OID_KEY_USAGE => {
                let bits = expect_single(value.content, 0x03, "invalid key usage")?;
                key_usage = parse_key_usage(bits.content);
            }
            _ => {}
        }
    }
    Ok((eku, is_ca, key_usage))
}

pub fn parse_x509_der(der: &[u8]) -> Result<X509Certificate> {
    if der.is_empty() || der.len() > 256 * 1024 {
        return Err(invalid("invalid X.509 certificate length"));
    }
    let outer = expect_single(der, 0x30, "invalid X.509 certificate")?;
    let (tbs_tlv, after_tbs) = read_tlv(outer.content)?;
    if tbs_tlv.tag != 0x30 {
        return Err(invalid("invalid X.509 tbsCertificate"));
    }
    let (signature_algorithm_tlv, after_algorithm) = read_tlv(after_tbs)?;
    let (signature_algorithm, _) = parse_algorithm_identifier(&signature_algorithm_tlv)?;
    let signature_bits = expect_single(after_algorithm, 0x03, "invalid X.509 signatureValue")?;
    let (&unused, signature) = signature_bits
        .content
        .split_first()
        .ok_or_else(|| invalid("empty X.509 signatureValue"))?;
    if unused != 0 || signature.is_empty() {
        return Err(invalid("invalid X.509 signatureValue"));
    }

    let mut cursor = tbs_tlv.content;
    let (first, first_rest) = read_tlv(cursor)?;
    let (version, cursor_after_version) = if first.tag == 0xa0 {
        let version_tlv = expect_single(first.content, 0x02, "invalid X.509 version")?;
        let encoded = parse_uint(version_tlv.content)?;
        if encoded.len() != 1 {
            return Err(invalid("invalid X.509 version"));
        }
        let version = encoded[0]
            .checked_add(1)
            .ok_or_else(|| invalid("invalid X.509 version"))?;
        if version != 3 {
            return Err(invalid("X.509 v3 certificate required"));
        }
        (version, first_rest)
    } else {
        // X.509 v1 certificates cannot carry extensions or EKU; reject for code signing.
        return Err(invalid("X.509 v3 certificate required"));
    };
    let (serial_tlv, after_serial) = read_tlv(cursor_after_version)?;
    if serial_tlv.tag != 0x02 {
        return Err(invalid("invalid X.509 serial number"));
    }
    let serial = parse_hex(&parse_uint(serial_tlv.content)?);
    let (tbs_algorithm_tlv, after_tbs_algorithm) = read_tlv(after_serial)?;
    let (tbs_algorithm, _) = parse_algorithm_identifier(&tbs_algorithm_tlv)?;
    if tbs_algorithm != signature_algorithm {
        return Err(invalid("certificate signature algorithm mismatch"));
    }
    let (issuer_tlv, after_issuer) = read_tlv(after_tbs_algorithm)?;
    let issuer = parse_name(&issuer_tlv)?;
    let (validity_tlv, after_validity) = read_tlv(after_issuer)?;
    if validity_tlv.tag != 0x30 {
        return Err(invalid("invalid X.509 validity"));
    }
    let (not_before_tlv, after_not_before) = read_tlv(validity_tlv.content)?;
    let (not_after_tlv, trailing_validity) = read_tlv(after_not_before)?;
    if !trailing_validity.is_empty() {
        return Err(invalid("invalid X.509 validity"));
    }
    let not_before = parse_asn1_time(not_before_tlv.tag, not_before_tlv.content)?;
    let not_after = parse_asn1_time(not_after_tlv.tag, not_after_tlv.content)?;
    if not_after < not_before {
        return Err(invalid("invalid X.509 validity window"));
    }
    let (subject_tlv, after_subject) = read_tlv(after_validity)?;
    let subject = parse_name(&subject_tlv)?;
    let (spki_tlv, after_spki) = read_tlv(after_subject)?;
    let (spki_der, spki_algorithm, spki_algorithm_name, public_key) = parse_spki(&spki_tlv)?;
    cursor = after_spki;
    let mut extensions = None;
    while !cursor.is_empty() {
        let (optional, remaining) = read_tlv(cursor)?;
        cursor = remaining;
        match optional.tag {
            0x81 | 0x82 => {}
            0xa3 => {
                if extensions.is_some() {
                    return Err(invalid("duplicate X.509 extensions"));
                }
                extensions = Some(optional);
            }
            _ => return Err(invalid("unexpected X.509 tbsCertificate field")),
        }
    }
    let (eku, is_ca, key_usage) = match extensions {
        Some(extension) => parse_extensions(&extension)?,
        None => (Vec::new(), false, Vec::new()),
    };
    let _ = after_spki;
    let mut hasher = Sha256::new();
    hasher.update(der);
    let fingerprint = format!("{:x}", hasher.finalize());
    let mut spki_hasher = Sha256::new();
    spki_hasher.update(&spki_der);
    let spki_fingerprint = format!("{:x}", spki_hasher.finalize());
    Ok(X509Certificate {
        der: der.to_vec(),
        tbs_der: tbs_tlv.full.to_vec(),
        version,
        serial,
        signature_algorithm,
        signature: signature.to_vec(),
        issuer,
        issuer_der: issuer_tlv.full.to_vec(),
        subject,
        subject_der: subject_tlv.full.to_vec(),
        not_before,
        not_after,
        spki_der,
        spki_algorithm,
        spki_algorithm_name,
        public_key,
        eku,
        is_ca,
        key_usage,
        fingerprint,
        spki_fingerprint,
    })
}

fn base64_decode_pem(input: &str) -> Result<Vec<u8>> {
    let mut values = Vec::new();
    for byte in input.bytes() {
        if byte.is_ascii_whitespace() {
            continue;
        }
        if byte == b'=' {
            values.push(64u8);
            continue;
        }
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err(invalid("invalid PEM base64")),
        };
        values.push(value);
    }
    if values.is_empty() || !values.len().is_multiple_of(4) {
        return Err(invalid("invalid PEM base64 length"));
    }
    let mut out = Vec::new();
    let chunks = values.chunks(4);
    let total_chunks = chunks.len();
    for (index, chunk) in chunks.enumerate() {
        let last = index + 1 == total_chunks;
        let a = chunk[0];
        let b = chunk[1];
        if a == 64 || b == 64 {
            return Err(invalid("invalid PEM base64 padding"));
        }
        let c = chunk[2];
        let d = chunk[3];
        out.push((a << 2) | (b >> 4));
        if c == 64 {
            if !last || d != 64 {
                return Err(invalid("invalid PEM base64 padding"));
            }
            break;
        }
        out.push((b << 4) | (c >> 2));
        if d == 64 {
            if !last {
                return Err(invalid("invalid PEM base64 padding"));
            }
            break;
        }
        out.push((c << 6) | d);
    }
    Ok(out)
}

pub fn parse_pem_certificates(pem: &str) -> Result<Vec<Vec<u8>>> {
    if pem.contains("PRIVATE KEY") {
        return Err(invalid(
            "private key material is not accepted as a certificate",
        ));
    }
    let mut certificates = Vec::new();
    let mut rest = pem;
    while let Some(start) = rest.find("-----BEGIN CERTIFICATE-----") {
        let after_begin = &rest[start + "-----BEGIN CERTIFICATE-----".len()..];
        let end = after_begin
            .find("-----END CERTIFICATE-----")
            .ok_or_else(|| invalid("unterminated PEM certificate"))?;
        let body = &after_begin[..end];
        certificates.push(base64_decode_pem(body)?);
        rest = &after_begin[end + "-----END CERTIFICATE-----".len()..];
    }
    if certificates.is_empty() {
        return Err(invalid("missing PEM certificate"));
    }
    Ok(certificates)
}

pub fn parse_pem_certificate(pem: &str) -> Result<X509Certificate> {
    let ders = parse_pem_certificates(pem)?;
    if ders.len() != 1 {
        return Err(invalid("expected exactly one PEM certificate"));
    }
    parse_x509_der(&ders[0])
}

pub fn parse_certificate_bundle(bytes: &[u8]) -> Result<Vec<X509Certificate>> {
    if bytes.is_empty() || bytes.len() > 1024 * 1024 {
        return Err(invalid("invalid certificate bundle length"));
    }
    let ders = if let Ok(text) = std::str::from_utf8(bytes)
        && text.contains("-----BEGIN CERTIFICATE-----")
    {
        parse_pem_certificates(text)?
    } else {
        let mut out = Vec::new();
        let mut rest = bytes;
        while !rest.is_empty() {
            let (tlv, remaining) = read_tlv(rest)?;
            if tlv.tag != 0x30 {
                return Err(invalid("invalid DER certificate bundle"));
            }
            out.push(tlv.full.to_vec());
            rest = remaining;
        }
        out
    };
    let mut certificates = Vec::new();
    for der in ders {
        certificates.push(parse_x509_der(&der)?);
    }
    if certificates.is_empty() {
        return Err(invalid("empty certificate bundle"));
    }
    Ok(certificates)
}

fn verify_with_algorithm(
    algorithm: &'static dyn ring::signature::VerificationAlgorithm,
    public_key: &[u8],
    message: &[u8],
    signature: &[u8],
) -> Result<()> {
    UnparsedPublicKey::new(algorithm, public_key)
        .verify(message, signature)
        .map_err(|_| invalid("invalid X.509 signature"))
}

pub fn verify_certificate_signature(
    certificate: &X509Certificate,
    issuer: &X509Certificate,
) -> Result<()> {
    let key = issuer.public_key.as_slice();
    match certificate.signature_algorithm.as_str() {
        OID_ED25519 => {
            verify_with_algorithm(&ED25519, key, &certificate.tbs_der, &certificate.signature)
        }
        OID_ECDSA_WITH_SHA256 => verify_with_algorithm(
            &ECDSA_P256_SHA256_ASN1,
            key,
            &certificate.tbs_der,
            &certificate.signature,
        )
        .or_else(|_| {
            verify_with_algorithm(
                &ECDSA_P256_SHA256_FIXED,
                key,
                &certificate.tbs_der,
                &certificate.signature,
            )
        }),
        OID_ECDSA_WITH_SHA384 => verify_with_algorithm(
            &ECDSA_P384_SHA384_ASN1,
            key,
            &certificate.tbs_der,
            &certificate.signature,
        )
        .or_else(|_| {
            verify_with_algorithm(
                &ECDSA_P384_SHA384_FIXED,
                key,
                &certificate.tbs_der,
                &certificate.signature,
            )
        }),
        OID_SHA256_WITH_RSA => verify_with_algorithm(
            &RSA_PKCS1_2048_8192_SHA256,
            key,
            &certificate.tbs_der,
            &certificate.signature,
        ),
        OID_SHA384_WITH_RSA => verify_with_algorithm(
            &RSA_PKCS1_2048_8192_SHA384,
            key,
            &certificate.tbs_der,
            &certificate.signature,
        ),
        OID_SHA512_WITH_RSA => verify_with_algorithm(
            &RSA_PKCS1_2048_8192_SHA512,
            key,
            &certificate.tbs_der,
            &certificate.signature,
        ),
        _ => Err(invalid("unsupported X.509 signature algorithm")),
    }
}

/// Verify a signature made by the certificate's subject public key. Used for detached
/// release and ELF manifest signatures signed by an approved code-signing leaf.
pub fn verify_message_with_certificate(
    certificate: &X509Certificate,
    message: &[u8],
    signature: &[u8],
) -> Result<()> {
    let key = certificate.public_key.as_slice();
    match certificate.spki_algorithm_name.as_str() {
        "Ed25519" => verify_with_algorithm(&ED25519, key, message, signature),
        "ECDSA-P256" => verify_with_algorithm(&ECDSA_P256_SHA256_ASN1, key, message, signature)
            .or_else(|_| verify_with_algorithm(&ECDSA_P256_SHA256_FIXED, key, message, signature)),
        "ECDSA-P384" => verify_with_algorithm(&ECDSA_P384_SHA384_ASN1, key, message, signature)
            .or_else(|_| verify_with_algorithm(&ECDSA_P384_SHA384_FIXED, key, message, signature)),
        "RSA" => verify_with_algorithm(&RSA_PKCS1_2048_8192_SHA256, key, message, signature)
            .or_else(|_| {
                verify_with_algorithm(&RSA_PKCS1_2048_8192_SHA384, key, message, signature)
            })
            .or_else(|_| {
                verify_with_algorithm(&RSA_PKCS1_2048_8192_SHA512, key, message, signature)
            }),
        _ => Err(invalid("unsupported certificate public key algorithm")),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedChain {
    pub leaf_fingerprint: String,
    pub spki_fingerprint: String,
    pub chain_fingerprints: Vec<String>,
}

/// Verify an X.509 code-signing chain: leaf -> intermediate(s) -> trusted root.
/// Enforces codeSigning EKU, validity windows, CA basic constraints, and every
/// cryptographic signature along the path.
pub fn verify_x509_chain(
    leaf: &X509Certificate,
    intermediates: &[X509Certificate],
    roots: &[X509Certificate],
    now_unix: u64,
) -> Result<VerifiedChain> {
    if !leaf.has_code_signing_eku() {
        return Err(invalid(
            "leaf certificate missing codeSigning extended key usage",
        ));
    }
    if !leaf.is_valid_at(now_unix) {
        return Err(invalid("leaf certificate is expired or not yet valid"));
    }
    let mut path = vec![leaf.clone()];
    let mut candidates: Vec<&X509Certificate> = intermediates.iter().collect();
    candidates.extend(roots.iter());
    let mut current = leaf.clone();
    for _ in 0..8 {
        if roots.iter().any(|root| root.der == current.der) {
            if current.is_self_issued() {
                verify_certificate_signature(&current, &current)?;
            }
            return Ok(VerifiedChain {
                leaf_fingerprint: leaf.fingerprint.clone(),
                spki_fingerprint: leaf.spki_fingerprint.clone(),
                chain_fingerprints: path.iter().map(|c| c.fingerprint.clone()).collect(),
            });
        }
        let issuer = candidates
            .iter()
            .copied()
            .find(|candidate| {
                candidate.der != current.der
                    && candidate.subject_der == current.issuer_der
                    && candidate.is_ca
                    && candidate.has_key_cert_sign()
                    && verify_certificate_signature(&current, candidate).is_ok()
            })
            .ok_or_else(|| invalid("certificate chain is untrusted or broken"))?;
        if !issuer.is_ca {
            return Err(invalid("issuer certificate is not a CA"));
        }
        if !issuer.is_valid_at(now_unix) {
            return Err(invalid("issuer certificate is expired or not yet valid"));
        }
        if path.iter().any(|c| c.der == issuer.der) {
            return Err(invalid("certificate chain loop detected"));
        }
        path.push(issuer.clone());
        current = issuer.clone();
    }
    Err(invalid("certificate chain exceeds maximum depth"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oid_and_time_parsing_are_bounded() {
        assert_eq!(parse_oid(&[0x2b, 0x65, 0x70]).unwrap(), "1.3.101.112");
        assert_eq!(parse_oid(&[0x55, 0x1d, 0x25]).unwrap(), "2.5.29.37");
        assert_eq!(
            parse_asn1_time(0x17, b"260101000000Z").unwrap(),
            1_767_225_600
        );
        assert_eq!(
            parse_asn1_time(0x18, b"20260101000000Z").unwrap(),
            1_767_225_600
        );
        assert!(parse_asn1_time(0x17, b"bad").is_err());
    }
}
