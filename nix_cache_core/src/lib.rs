use base64::Engine as _;
use sha2::Digest as _;

pub const SHA256_BYTES: usize = 32;
pub const NIX_STORE_DIR: &str = "/nix/store";
pub const NIX_STORE_PREFIX: &str = "/nix/store/";
pub const NIX_STORE_HASH_LEN: usize = 32;
const NIX_BASE32_SHA256_LEN: usize = 52;
const NIX_HEX_SHA256_LEN: usize = 64;
pub const NIX_STORE_PATH_SIZE_MAX: usize = 512;
pub const NIX_STORE_BASENAME_SIZE_MAX: usize = NIX_STORE_PATH_SIZE_MAX - NIX_STORE_PREFIX.len();
pub const NIX_DERIVER_NAME_SIZE_MAX: usize = NIX_STORE_BASENAME_SIZE_MAX;
pub const NIX_REFERENCES_COUNT_MAX: usize = 4_096;
pub const NIX_SIGNATURES_COUNT_MAX: usize = 64;
pub const NIX_SIGNATURE_SIZE_MAX: usize = 512;
pub const NIX_CA_SIZE_MAX: usize = 256;
pub const NIX_UPSTREAM_KEYS_COUNT_MAX: usize = 8;
pub const PATH_INFO_JSON_BYTES_MAX: usize = 64 * 1024 * 1024;
pub const CLOSURE_PATHS_MAX: usize = 65_536;
pub const CACHE_NAR_BYTES_MAX: u64 = 4 * 1024 * 1024 * 1024;
pub const CACHE_NAR_UNCOMPRESSED_BYTES_MAX: u64 = 16 * 1024 * 1024 * 1024;

const NIX_BASE32_ALPHABET: &[u8; 32] = b"0123456789abcdfghijklmnpqrsvwxyz";

const _: () = assert!(SHA256_BYTES == 32);
const _: () = assert!(NIX_STORE_PREFIX.len() == 11);
const _: () = assert!(NIX_STORE_HASH_LEN == 32);
const _: () = assert!(NIX_STORE_BASENAME_SIZE_MAX == 501);
const _: () = assert!(NIX_DERIVER_NAME_SIZE_MAX == NIX_STORE_BASENAME_SIZE_MAX);
const _: () = assert!(NIX_BASE32_SHA256_LEN == 52);
const _: () = assert!(NIX_HEX_SHA256_LEN == 64);
const _: () = assert!(PATH_INFO_JSON_BYTES_MAX == 67_108_864);
const _: () = assert!(CLOSURE_PATHS_MAX == 65_536);
const _: () = assert!(CACHE_NAR_BYTES_MAX == 4_294_967_296);
const _: () = assert!(CACHE_NAR_UNCOMPRESSED_BYTES_MAX == 17_179_869_184);
const _: () = assert!(CACHE_NAR_BYTES_MAX <= CACHE_NAR_UNCOMPRESSED_BYTES_MAX);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NixCacheValueError(&'static str);

impl NixCacheValueError {
    #[must_use]
    pub const fn new(message: &'static str) -> Self {
        Self(message)
    }
}

impl std::fmt::Display for NixCacheValueError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for NixCacheValueError {}

const fn decode_nixbase32_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'd' => Some(byte - b'a' + 10),
        b'f'..=b'n' => Some(byte - b'f' + 14),
        b'p'..=b's' => Some(byte - b'p' + 23),
        b'v'..=b'z' => Some(byte - b'v' + 27),
        _ => None,
    }
}

const fn is_nixbase32_byte(byte: u8) -> bool {
    decode_nixbase32_digit(byte).is_some()
}

#[must_use]
pub fn encode_nixbase32(bytes: &[u8]) -> String {
    (0..(bytes.len() * 8).div_ceil(5))
        .rev()
        .map(|n| {
            let bit = n * 5;
            let (i, j) = (bit / 8, bit % 8);
            let next = bytes.get(i + 1).copied().unwrap_or(0);
            let digit = (u16::from_le_bytes([bytes[i], next]) >> j) & 0x1f;
            char::from(NIX_BASE32_ALPHABET[usize::from(digit)])
        })
        .collect()
}

#[must_use]
pub fn encode_nixbase32_sha256(digest: &[u8; SHA256_BYTES]) -> String {
    let encoded = encode_nixbase32(digest);
    assert_eq!(encoded.len(), NIX_BASE32_SHA256_LEN);
    encoded
}

pub fn decode_nixbase32_sha256(text: &str) -> Result<[u8; SHA256_BYTES], NixCacheValueError> {
    let bytes = text.as_bytes();
    if bytes.len() != NIX_BASE32_SHA256_LEN {
        return Err(NixCacheValueError("nix base32 sha256 must be 52 characters"));
    }
    let mut out = [0_u8; SHA256_BYTES];
    for (position, &byte) in bytes.iter().enumerate() {
        let digit = decode_nixbase32_digit(byte)
            .ok_or(NixCacheValueError("nix base32 sha256 contains an invalid character"))?;
        let n = NIX_BASE32_SHA256_LEN - 1 - position;
        let bit = n * 5;
        let i = bit / 8;
        let j = bit % 8;
        out[i] |= digit << j;
        let high = if j > 3 { digit >> (8 - j) } else { 0 };
        if high != 0 {
            let Some(next) = out.get_mut(i + 1) else {
                return Err(NixCacheValueError("nix base32 sha256 has non-zero padding bits"));
            };
            *next |= high;
        }
    }
    Ok(out)
}

#[must_use]
pub fn encode_hex_sha256(digest: &[u8; SHA256_BYTES]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(NIX_HEX_SHA256_LEN);
    for &byte in digest {
        encoded.push(char::from(HEX[usize::from(byte >> 4)]));
        encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    assert_eq!(encoded.len(), NIX_HEX_SHA256_LEN);
    encoded
}

pub fn decode_hex_sha256(text: &str) -> Result<[u8; SHA256_BYTES], NixCacheValueError> {
    let bytes = text.as_bytes();
    if bytes.len() != NIX_HEX_SHA256_LEN {
        return Err(NixCacheValueError("hex sha256 must be 64 characters"));
    }
    let hex_nibble = |byte: u8| -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    };
    let mut out = [0_u8; SHA256_BYTES];
    for (index, slot) in out.iter_mut().enumerate() {
        let hi = hex_nibble(bytes[index * 2])
            .ok_or(NixCacheValueError("hex sha256 contains a non-hex character"))?;
        let lo = hex_nibble(bytes[index * 2 + 1])
            .ok_or(NixCacheValueError("hex sha256 contains a non-hex character"))?;
        *slot = (hi << 4) | lo;
    }
    Ok(out)
}

pub fn parse_nix_sha256(text: &str) -> Result<[u8; SHA256_BYTES], NixCacheValueError> {
    if let Some(b64) = text.strip_prefix("sha256-") {
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map_err(|_| NixCacheValueError::new("invalid base64 in SRI sha256"))?;
        return decoded
            .try_into()
            .map_err(|_| NixCacheValueError::new("SRI sha256 must decode to 32 bytes"));
    }
    if let Some(rest) = text.strip_prefix("sha256:") {
        if rest.len() == NIX_BASE32_SHA256_LEN {
            return decode_nixbase32_sha256(rest);
        }
        if rest.len() == NIX_HEX_SHA256_LEN {
            return decode_hex_sha256(rest);
        }
        return Err(NixCacheValueError::new(
            "sha256:<hash> must be 52 Nix base32 chars or 64 hex chars",
        ));
    }
    Err(NixCacheValueError::new("hash must start with 'sha256-' or 'sha256:'"))
}

#[must_use]
pub const fn is_store_hash(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != NIX_STORE_HASH_LEN {
        return false;
    }
    let mut index = 0;
    while index < bytes.len() {
        if !is_nixbase32_byte(bytes[index]) {
            return false;
        }
        index += 1;
    }
    true
}

const fn is_store_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'.' | b'_' | b'?' | b'=' | b'-')
}

#[must_use]
pub fn is_store_basename(text: &str) -> bool {
    if text.len() <= NIX_STORE_HASH_LEN + 1
        || NIX_STORE_PREFIX.len() + text.len() > NIX_STORE_PATH_SIZE_MAX
    {
        return false;
    }
    let Some((hash, rest)) = text.split_at_checked(NIX_STORE_HASH_LEN) else {
        return false;
    };
    if !is_store_hash(hash) {
        return false;
    }
    let Some(name) = rest.strip_prefix('-') else {
        return false;
    };
    if name.is_empty() || name == "." || name == ".." {
        return false;
    }
    name.bytes().all(is_store_name_byte)
}

#[must_use]
pub fn is_store_path(text: &str) -> bool {
    if text.len() > NIX_STORE_PATH_SIZE_MAX {
        return false;
    }
    let Some(basename) = text.strip_prefix(NIX_STORE_PREFIX) else {
        return false;
    };
    is_store_basename(basename)
}

#[must_use]
pub fn is_deriver_name(text: &str) -> bool {
    if text.len() > NIX_DERIVER_NAME_SIZE_MAX {
        return false;
    }
    let Some(stem) = text.strip_suffix(".drv") else {
        return false;
    };
    if stem.len() <= NIX_STORE_HASH_LEN + 1 {
        return false;
    }
    is_store_basename(text)
}

#[must_use]
pub fn is_signature_text(text: &str) -> bool {
    if text.is_empty() || text.len() > NIX_SIGNATURE_SIZE_MAX {
        return false;
    }
    let Some((name, sig)) = text.split_once(':') else {
        return false;
    };
    if name.is_empty() || sig.is_empty() {
        return false;
    }
    text.bytes().all(|byte| byte > 0x20 && byte < 0x7f)
}

#[must_use]
pub fn is_ca_text(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= NIX_CA_SIZE_MAX
        && text.bytes().all(|byte| byte > 0x20 && byte < 0x7f)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedPathInfo {
    pub store_path: String,
    pub nar_sha256: [u8; SHA256_BYTES],
    pub nar_size: u64,
    pub references: Vec<String>,
    pub deriver: Option<String>,
    pub signatures: Vec<String>,
    pub ca: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPathInfo {
    path: Option<String>,
    nar_hash: String,
    nar_size: u64,
    #[serde(default)]
    references: Vec<String>,
    deriver: Option<String>,
    #[serde(default)]
    signatures: Vec<String>,
    ca: Option<String>,
}

fn convert_raw_path_info(store_path: String, raw: RawPathInfo) -> Result<ParsedPathInfo, String> {
    if !is_store_path(&store_path) {
        return Err(format!("invalid store path: {store_path:?}"));
    }
    let nar_sha256 = parse_nix_sha256(&raw.nar_hash)
        .map_err(|error| format!("{store_path}: invalid narHash: {error}"))?;
    if raw.nar_size == 0 || raw.nar_size > CACHE_NAR_UNCOMPRESSED_BYTES_MAX {
        return Err(format!(
            "{store_path}: narSize {} out of bounds 1..={CACHE_NAR_UNCOMPRESSED_BYTES_MAX}",
            raw.nar_size
        ));
    }
    if raw.references.len() > NIX_REFERENCES_COUNT_MAX {
        return Err(format!(
            "{store_path}: {} references exceed maximum {NIX_REFERENCES_COUNT_MAX}",
            raw.references.len()
        ));
    }
    let mut references = Vec::with_capacity(raw.references.len());
    for raw_ref in raw.references {
        let basename = raw_ref.strip_prefix(NIX_STORE_PREFIX).unwrap_or(&raw_ref);
        if !is_store_basename(basename) {
            return Err(format!("{store_path}: invalid reference {raw_ref:?}"));
        }
        references.push(basename.to_owned());
    }
    references.sort();
    references.dedup();
    assert!(references.len() <= NIX_REFERENCES_COUNT_MAX);

    let deriver = match raw.deriver.as_deref() {
        None | Some("" | "unknown-deriver") => None,
        Some(value) => {
            let basename = value.strip_prefix(NIX_STORE_PREFIX).unwrap_or(value);
            if !is_deriver_name(basename) {
                return Err(format!("{store_path}: invalid deriver {value:?}"));
            }
            Some(basename.to_owned())
        },
    };

    if raw.signatures.len() > NIX_SIGNATURES_COUNT_MAX {
        return Err(format!(
            "{store_path}: {} signatures exceed maximum {NIX_SIGNATURES_COUNT_MAX}",
            raw.signatures.len()
        ));
    }
    let mut signatures = Vec::with_capacity(raw.signatures.len());
    let mut seen_sigs = std::collections::BTreeSet::new();
    for sig in raw.signatures {
        if !is_signature_text(&sig) {
            return Err(format!("{store_path}: invalid signature {sig:?}"));
        }
        if seen_sigs.insert(sig.clone()) {
            signatures.push(sig);
        }
    }
    assert!(signatures.len() <= NIX_SIGNATURES_COUNT_MAX);

    let ca = match raw.ca {
        None => None,
        Some(value) if value.is_empty() => None,
        Some(value) => {
            if !is_ca_text(&value) {
                return Err(format!("{store_path}: invalid ca {value:?}"));
            }
            Some(value)
        },
    };

    Ok(ParsedPathInfo {
        store_path,
        nar_sha256,
        nar_size: raw.nar_size,
        references,
        deriver,
        signatures,
        ca,
    })
}

pub fn parse_path_info_json(bytes: &[u8]) -> Result<Vec<ParsedPathInfo>, String> {
    if bytes.len() > PATH_INFO_JSON_BYTES_MAX {
        return Err(format!("nix path-info output exceeded {PATH_INFO_JSON_BYTES_MAX} bytes"));
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|error| format!("nix path-info JSON: {error}"))?;
    let mut entries = Vec::new();
    match value {
        serde_json::Value::Object(map) => {
            if map.len() > CLOSURE_PATHS_MAX {
                return Err(format!(
                    "closure has {} paths, exceeding maximum {CLOSURE_PATHS_MAX}",
                    map.len()
                ));
            }
            for (path_key, item) in map {
                if item.is_null() {
                    return Err(format!(
                        "store path {path_key} is not valid in the local Nix store"
                    ));
                }
                let raw: RawPathInfo = serde_json::from_value(item)
                    .map_err(|error| format!("nix path-info entry for {path_key}: {error}"))?;
                if let Some(embedded_path) = &raw.path
                    && embedded_path != &path_key
                {
                    return Err(format!(
                        "nix path-info entry key {path_key} disagrees with path field \
                         {embedded_path}"
                    ));
                }
                entries.push(convert_raw_path_info(path_key, raw)?);
            }
        },
        serde_json::Value::Array(array) => {
            if array.len() > CLOSURE_PATHS_MAX {
                return Err(format!(
                    "closure has {} paths, exceeding maximum {CLOSURE_PATHS_MAX}",
                    array.len()
                ));
            }
            for item in array {
                let raw: RawPathInfo = serde_json::from_value(item)
                    .map_err(|error| format!("nix path-info array entry: {error}"))?;
                let path = raw
                    .path
                    .clone()
                    .ok_or_else(|| "nix path-info array entry missing 'path'".to_owned())?;
                entries.push(convert_raw_path_info(path, raw)?);
            }
        },
        _ => return Err("nix path-info JSON must be an object or array".to_owned()),
    }
    entries.sort_by(|left, right| left.store_path.cmp(&right.store_path));
    Ok(entries)
}

pub struct HashingWriter<W> {
    inner: W,
    hasher: sha2::Sha256,
    written: u64,
    max_bytes: u64,
}

impl<W: std::io::Write> HashingWriter<W> {
    #[must_use]
    pub fn new(inner: W, max_bytes: u64) -> Self {
        Self { inner, hasher: sha2::Sha256::new(), written: 0, max_bytes }
    }

    pub fn finish(mut self) -> Result<(W, [u8; SHA256_BYTES], u64), std::io::Error> {
        assert!(self.written <= self.max_bytes);
        std::io::Write::flush(&mut self)?;
        Ok((self.inner, self.hasher.finalize().into(), self.written))
    }
}

impl<W: std::io::Write> std::io::Write for HashingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let offered = u64::try_from(buf.len()).unwrap_or(u64::MAX);
        if self.written.saturating_add(offered) > self.max_bytes {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "compressed NAR exceeds maximum allowed size",
            ));
        }
        let count = self.inner.write(buf)?;
        self.hasher.update(&buf[..count]);
        self.written = self.written.saturating_add(u64::try_from(count).unwrap_or(u64::MAX));
        assert!(self.written <= self.max_bytes);
        Ok(count)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use sha2::Digest as _;
    use std::io::Write as _;

    #[test]
    fn encodes_and_decodes_nix_hashes() {
        let hex = "d988ce653bb5325ba87a65b6b0ccb41bae9c441cae112aba7058680705231d46";
        let nix32 = "0ihx4c2hfs2qf2x2l4df3i29rbhvnk6b1dk5gal5ncmm7djwx26r";
        let sri = "sha256-2YjOZTu1MluoemW2sMy0G66cRByuESq6cFhoBwUjHUY=";

        let from_hex = crate::decode_hex_sha256(hex).unwrap();
        let from_nix32 = crate::decode_nixbase32_sha256(nix32).unwrap();
        let from_sri = crate::parse_nix_sha256(sri).unwrap();
        assert_eq!(from_hex, from_nix32);
        assert_eq!(from_hex, from_sri);
        assert_eq!(crate::decode_hex_sha256(&hex.to_uppercase()), Ok(from_hex));
        assert_eq!(crate::encode_hex_sha256(&from_hex), hex);
        assert_eq!(crate::encode_nixbase32_sha256(&from_hex), nix32);
        assert_eq!(crate::encode_nixbase32(&from_hex), nix32);
        assert_eq!(crate::encode_nixbase32(&[]), "");
        assert_eq!(crate::encode_nixbase32(&[0_u8; 20]), "0".repeat(crate::NIX_STORE_HASH_LEN));
        assert_eq!(crate::parse_nix_sha256(&format!("sha256:{hex}")), Ok(from_hex));
        assert_eq!(crate::parse_nix_sha256(&format!("sha256:{nix32}")), Ok(from_hex));
        assert!(crate::parse_nix_sha256("md5:1234").is_err());
        assert!(crate::decode_nixbase32_sha256(&format!("2{}", "0".repeat(51))).is_err());
    }

    #[test]
    fn validates_store_paths_derivers_signatures_and_ca() {
        assert!(crate::is_store_path("/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key"));
        assert!(!crate::is_store_path("/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-."));
        assert!(!crate::is_store_path("/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-.."));
        assert!(!crate::is_store_path("/nix/store/eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee-bad"));
        assert!(!crate::is_store_path("/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-a/b"));
        assert!(!crate::is_store_path("/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-a b"));
        assert!(crate::is_deriver_name("a0vh50w9ip1s4z2ps7vdmpsh9jks6dpi-cache-probe.drv"));
        assert!(!crate::is_deriver_name("a0vh50w9ip1s4z2ps7vdmpsh9jks6dpi-.drv"));
        assert!(!crate::is_deriver_name("a0vh50w9ip1s4z2ps7vdmpsh9jks6dpi-cache-probe"));
        assert!(crate::is_signature_text("cache.nixos.org-1:AAAA"));
        assert!(!crate::is_signature_text("no-colon"));
        assert!(!crate::is_signature_text("has space:AAAA"));
        assert!(!crate::is_signature_text(":AAAA"));
        assert!(!crate::is_signature_text("cache.nixos.org-1:"));
        assert!(!crate::is_signature_text("cache.nixos.org-1:\u{7f}"));
        assert!(crate::is_ca_text(
            "fixed:sha256:0fji0xbsfjakywwcnjihgjhq665qbfr3i2rvsjn9cgvva50br23w"
        ));
        assert!(!crate::is_ca_text(""));
        assert!(!crate::is_ca_text("has space"));
        assert!(!crate::is_ca_text("fixed\u{7f}"));
    }

    #[test]
    fn parses_object_and_array_path_info_json() {
        let object_json = r#"{
          "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key": {
            "ca": "fixed:sha256:0fji0xbsfjakywwcnjihgjhq665qbfr3i2rvsjn9cgvva50br23w",
            "deriver": "unknown-deriver",
            "narHash": "sha256-1LFFAsSrmQ2+xUpkvrBAUOhZdiXB1VC/9NTG64W4DoE=",
            "narSize": 168,
            "references": [
              "/nix/store/qyfvmac9czhy8iw3iwyx12525y1xyck3-dep-b",
              "2al3w435kf5zd3b46yspkwg0vbkabcyb-dep-a",
              "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-dep-a"
            ],
            "signatures": ["k:2", "k:1", "k:2"]
          }
        }"#;
        let parsed = crate::parse_path_info_json(object_json.as_bytes()).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].deriver, None);
        assert_eq!(
            parsed[0].references,
            ["2al3w435kf5zd3b46yspkwg0vbkabcyb-dep-a", "qyfvmac9czhy8iw3iwyx12525y1xyck3-dep-b"]
        );
        assert_eq!(parsed[0].signatures, ["k:2", "k:1"]);

        let array_json = r#"[{
          "path": "/nix/store/qyfvmac9czhy8iw3iwyx12525y1xyck3-cache-probe",
          "deriver": "/nix/store/a0vh50w9ip1s4z2ps7vdmpsh9jks6dpi-cache-probe.drv",
          "narHash": "sha256:1xmr8jicvzszfzpz46g37mlpvbzjl2wpwvl2b05psipssyp1sm8h",
          "narSize": 120,
          "references": [],
          "signatures": []
        }]"#;
        let parsed_array = crate::parse_path_info_json(array_json.as_bytes()).unwrap();
        assert_eq!(parsed_array.len(), 1);
        assert_eq!(
            parsed_array[0].deriver.as_deref(),
            Some("a0vh50w9ip1s4z2ps7vdmpsh9jks6dpi-cache-probe.drv")
        );

        let null_entry = r#"{"/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-missing": null}"#;
        assert!(crate::parse_path_info_json(null_entry.as_bytes()).is_err());

        let zero_size = r#"{
          "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key": {
            "narHash": "sha256-1LFFAsSrmQ2+xUpkvrBAUOhZdiXB1VC/9NTG64W4DoE=",
            "narSize": 0
          }
        }"#;
        assert!(crate::parse_path_info_json(zero_size.as_bytes()).is_err());
    }

    fn parse_entry(
        change: impl FnOnce(&mut serde_json::Value),
    ) -> Result<crate::ParsedPathInfo, String> {
        let mut entry = serde_json::json!({
            "path": "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key",
            "narHash": "sha256-1LFFAsSrmQ2+xUpkvrBAUOhZdiXB1VC/9NTG64W4DoE=",
            "narSize": 168
        });
        change(&mut entry);
        let mut entries =
            crate::parse_path_info_json(serde_json::json!([entry]).to_string().as_bytes())?;
        assert_eq!(entries.len(), 1);
        Ok(entries.remove(0))
    }

    #[test]
    fn accepts_path_info_at_each_limit_and_refuses_it_past_one() {
        let store_path = |size: usize| {
            let prefix = "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-";
            format!("{prefix}{}", "a".repeat(size - prefix.len()))
        };
        let references = |count: usize| -> Vec<String> {
            (0..count)
                .map(|index| format!("2al3w435kf5zd3b46yspkwg0vbkabcyb-dep-{index:04}"))
                .collect()
        };
        let signatures = |count: usize| -> Vec<String> {
            (0..count).map(|index| format!("k:{index}")).collect()
        };
        let signature = |size: usize| format!("k:{}", "a".repeat(size - 2));

        let path_size = |size| parse_entry(|entry| entry["path"] = store_path(size).into());
        assert!(path_size(crate::NIX_STORE_PATH_SIZE_MAX).is_ok());
        assert!(path_size(crate::NIX_STORE_PATH_SIZE_MAX + 1).is_err());

        let reference_size =
            |size| parse_entry(|entry| entry["references"] = vec![store_path(size)].into());
        assert!(reference_size(crate::NIX_STORE_PATH_SIZE_MAX).is_ok());
        assert!(reference_size(crate::NIX_STORE_PATH_SIZE_MAX + 1).is_err());

        let deriver_size = |size: usize| {
            let deriver = format!("{}.drv", store_path(size - ".drv".len()));
            parse_entry(|entry| entry["deriver"] = deriver.into())
        };
        assert!(deriver_size(crate::NIX_STORE_PATH_SIZE_MAX).is_ok());
        assert!(deriver_size(crate::NIX_STORE_PATH_SIZE_MAX + 1).is_err());

        let nar_size = |size: u64| parse_entry(|entry| entry["narSize"] = size.into());
        assert!(nar_size(1).is_ok());
        assert!(nar_size(crate::CACHE_NAR_UNCOMPRESSED_BYTES_MAX).is_ok());
        assert!(nar_size(crate::CACHE_NAR_UNCOMPRESSED_BYTES_MAX + 1).is_err());

        let with_references =
            |count| parse_entry(|entry| entry["references"] = references(count).into());
        let full = with_references(crate::NIX_REFERENCES_COUNT_MAX).unwrap();
        assert_eq!(full.references.len(), crate::NIX_REFERENCES_COUNT_MAX);
        assert!(with_references(crate::NIX_REFERENCES_COUNT_MAX + 1).is_err());

        let with_signatures =
            |count| parse_entry(|entry| entry["signatures"] = signatures(count).into());
        let full = with_signatures(crate::NIX_SIGNATURES_COUNT_MAX).unwrap();
        assert_eq!(full.signatures.len(), crate::NIX_SIGNATURES_COUNT_MAX);
        assert!(with_signatures(crate::NIX_SIGNATURES_COUNT_MAX + 1).is_err());

        let signature_size =
            |size| parse_entry(|entry| entry["signatures"] = vec![signature(size)].into());
        assert!(signature_size(crate::NIX_SIGNATURE_SIZE_MAX).is_ok());
        assert!(signature_size(crate::NIX_SIGNATURE_SIZE_MAX + 1).is_err());

        let ca_size = |size: usize| parse_entry(|entry| entry["ca"] = "a".repeat(size).into());
        assert_eq!(ca_size(0).unwrap().ca, None);
        assert!(ca_size(crate::NIX_CA_SIZE_MAX).is_ok());
        assert!(ca_size(crate::NIX_CA_SIZE_MAX + 1).is_err());
    }

    #[test]
    fn refuses_path_info_json_past_its_size_and_its_path_count() {
        let mut json = vec![b' '; crate::PATH_INFO_JSON_BYTES_MAX];
        json[..2].copy_from_slice(b"[]");
        assert_eq!(crate::parse_path_info_json(&json), Ok(Vec::new()));
        json.push(b' ');
        assert!(crate::parse_path_info_json(&json).is_err());

        let array = |count: usize| format!("[{}]", vec!["null"; count].join(","));
        let object = |count: usize| {
            let entries: Vec<String> =
                (0..count).map(|index| format!("\"{index}\":null")).collect();
            format!("{{{}}}", entries.join(","))
        };
        let shapes: [&dyn Fn(usize) -> String; 2] = [&array, &object];
        for json_of in shapes {
            let too_many = |count| {
                crate::parse_path_info_json(json_of(count).as_bytes())
                    .unwrap_err()
                    .contains("exceeding maximum")
            };
            assert!(!too_many(crate::CLOSURE_PATHS_MAX));
            assert!(too_many(crate::CLOSURE_PATHS_MAX + 1));
        }
    }

    #[test]
    fn refuses_path_info_that_is_malformed() {
        let refused = |field: &str, value: serde_json::Value| {
            assert!(parse_entry(|entry| entry[field] = value).is_err(), "{field}");
        };
        refused("path", serde_json::Value::Null);
        refused("path", "/nix/store/short-name".into());
        refused("narHash", "sha256:short".into());
        refused("references", serde_json::json!(["short-name"]));
        refused("deriver", "2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key".into());
        refused("signatures", serde_json::json!(["no-colon"]));
        refused("ca", "has space".into());

        let other_path = r#"{
          "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key": {
            "path": "/nix/store/qyfvmac9czhy8iw3iwyx12525y1xyck3-other",
            "narHash": "sha256-1LFFAsSrmQ2+xUpkvrBAUOhZdiXB1VC/9NTG64W4DoE=",
            "narSize": 168
          }
        }"#;
        assert!(crate::parse_path_info_json(other_path.as_bytes()).is_err());
        assert!(crate::parse_path_info_json(b"168").is_err());
        assert!(crate::parse_path_info_json(b"{").is_err());
    }

    #[test]
    fn hashing_writer_hashes_and_enforces_max_bytes() {
        let mut writer = crate::HashingWriter::new(Vec::new(), 10);
        writer.write_all(b"hello").unwrap();
        writer.write_all(b"world").unwrap();
        let err = writer.write(b"!").unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
        writer.flush().unwrap();
        let (written_bytes, digest, written) = writer.finish().unwrap();
        assert_eq!(written, 10);
        let expected: [u8; 32] = sha2::Sha256::digest(b"helloworld").into();
        assert_eq!(digest, expected);
        assert_eq!(written_bytes, b"helloworld");
    }

    struct FullAfter {
        bytes: Vec<u8>,
        capacity: usize,
        flushes: u32,
    }

    impl std::io::Write for FullAfter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let count = buf.len().min(3).min(self.capacity - self.bytes.len());
            if count == 0 {
                return Err(std::io::ErrorKind::StorageFull.into());
            }
            self.bytes.extend_from_slice(&buf[..count]);
            Ok(count)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            self.flushes += 1;
            Ok(())
        }
    }

    #[test]
    fn hashing_writer_hashes_the_bytes_that_the_inner_writer_took_before_it_failed() {
        let inner = FullAfter { bytes: Vec::new(), capacity: 7, flushes: 0 };
        let mut writer = crate::HashingWriter::new(inner, 10);
        let error = writer.write_all(b"helloworld").unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::StorageFull);

        let (inner, digest, written) = writer.finish().unwrap();
        assert_eq!(inner.bytes, b"hellowo");
        assert_eq!(inner.flushes, 1);
        assert_eq!(written, 7);
        let expected: [u8; 32] = sha2::Sha256::digest(b"hellowo").into();
        assert_eq!(digest, expected);
    }
}
