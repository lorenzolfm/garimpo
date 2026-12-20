use base64::Engine as _;
use sha2::Digest as _;
use std::io::Write as _;
use tokio::io::AsyncReadExt as _;

pub const QUERY_MISSING_PATHS_BATCH_MAX: usize = 1_024;
pub const CACHE_PUSH_ROOT_PATHS_MAX: usize = 4_096;
pub const CACHE_PUSH_CLOSURE_PATHS_MAX: usize = 65_536;
pub const CACHE_PUSH_BYTES_MAX: u64 = 32 * 1024 * 1024 * 1024;
pub const CACHE_NAR_BYTES_MAX: u64 = 4 * 1024 * 1024 * 1024;
pub const CACHE_NAR_UNCOMPRESSED_BYTES_MAX: u64 = 16 * 1024 * 1024 * 1024;
pub const UPLOAD_NAR_CHUNK_BYTES: usize = 256 * 1024;
pub const UPLOAD_NAR_CHUNKS_MAX: u32 = 131_072;
pub const OUTPUT_DISCOVERY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
pub const PATH_INFO_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
pub const UPLOAD_SINGLE_NAR_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(600);
pub const CACHE_PUSH_TOTAL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(600);

const NIX_STORE_PREFIX: &str = "/nix/store/";
const NIX_STORE_HASH_LEN: usize = 32;
const NIX_STORE_PATH_SIZE_MAX: usize = 512;
const NIX_BASE32_SHA256_LEN: usize = 52;
const NIX_HEX_SHA256_LEN: usize = 64;
const NIX_REFERENCES_COUNT_MAX: usize = 4_096;
const NIX_SIGNATURES_COUNT_MAX: usize = 64;
const NIX_SIGNATURE_SIZE_MAX: usize = 512;
const NIX_CA_SIZE_MAX: usize = 256;
const NIX_BASE32_ALPHABET: &[u8; 32] = b"0123456789abcdfghijklmnpqrsvwxyz";
const UPSTREAM_KEYS_MAX: usize = 8;
const SHA256_BYTES: usize = 32;
const PATH_INFO_ROOT_BATCH_MAX: usize = 256;
const PATH_INFO_JSON_BYTES_MAX: usize = 64 * 1024 * 1024;
const EVAL_OUTPUT_BYTES_MAX: usize = 16 * 1024 * 1024;
const STDERR_BYTES_MAX: usize = 64 * 1024;
const ZSTD_COMPRESSION_LEVEL: i32 = 3;
const DUMP_BUFFER_BYTES: usize = 64 * 1024;
const UPLOAD_CHANNEL_BUFFER: usize = 4;
const TEMP_ATTEMPTS_MAX: u32 = 16;
const DIR_ENTRIES_MAX: usize = 4_096;
const COMPRESSOR_CLEANUP_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

const CHECKS_OUTPUTS_APPLY_EXPR: &str = "checks: if builtins.isAttrs checks then \
    builtins.concatMap (name: let drv = checks.${name}; in if builtins.isAttrs drv && (drv.type \
    or null) == \"derivation\" then builtins.concatMap (outName: if drv ? ${outName} && \
    builtins.isAttrs drv.${outName} && drv.${outName} ? outPath then [ \
    (builtins.unsafeDiscardStringContext drv.${outName}.outPath) ] else if outName == \"out\" && \
    drv ? outPath then [ (builtins.unsafeDiscardStringContext drv.outPath) ] else [ ]) \
    (drv.outputs or [ \"out\" ]) else [ ]) (builtins.attrNames checks) else [ ]";

const ALL_SYSTEMS_CHECKS_OUTPUTS_APPLY_EXPR: &str = "allChecks: if builtins.isAttrs allChecks \
    then builtins.concatMap (sys: let checks = allChecks.${sys}; in if builtins.isAttrs checks \
    then builtins.concatMap (name: let drv = checks.${name}; in if builtins.isAttrs drv && \
    (drv.type or null) == \"derivation\" then builtins.concatMap (outName: if drv ? ${outName} && \
    builtins.isAttrs drv.${outName} && drv.${outName} ? outPath then [ \
    (builtins.unsafeDiscardStringContext drv.${outName}.outPath) ] else if outName == \"out\" && \
    drv ? outPath then [ (builtins.unsafeDiscardStringContext drv.outPath) ] else [ ]) \
    (drv.outputs or [ \"out\" ]) else [ ]) (builtins.attrNames checks) else [ ]) \
    (builtins.attrNames allChecks) else [ ]";

const _: () = assert!(QUERY_MISSING_PATHS_BATCH_MAX > 0);
const _: () = assert!(CACHE_PUSH_ROOT_PATHS_MAX > 0);
const _: () = assert!(CACHE_PUSH_CLOSURE_PATHS_MAX >= CACHE_PUSH_ROOT_PATHS_MAX);
const _: () = assert!(CACHE_NAR_BYTES_MAX <= CACHE_NAR_UNCOMPRESSED_BYTES_MAX);
const _: () = assert!(CACHE_PUSH_BYTES_MAX >= CACHE_NAR_BYTES_MAX);
const _: () = assert!(UPLOAD_NAR_CHUNK_BYTES > 0);
const _: () = assert!(UPLOAD_NAR_CHUNK_BYTES <= 256 * 1024);
const _: () = assert!(UPLOAD_NAR_CHUNKS_MAX > 0);
const _: () = assert!(PATH_INFO_ROOT_BATCH_MAX > 0);
const _: () = assert!(NIX_STORE_PREFIX.len() == 11);
const _: () = assert!(NIX_STORE_HASH_LEN == 32);
const _: () = assert!(SHA256_BYTES == 32);

static TEMP_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalPathInfo {
    pub store_path: String,
    pub nar_sha256: [u8; SHA256_BYTES],
    pub nar_size: u64,
    pub references: Vec<String>,
    pub deriver: Option<String>,
    pub signatures: Vec<String>,
    pub ca: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PushSummary {
    pub root_paths: usize,
    pub closure_paths: usize,
    pub missing_paths: usize,
    pub uploaded: usize,
    pub already_present: usize,
    pub bytes_uploaded: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub discovery: std::time::Duration,
    pub path_info: std::time::Duration,
    pub push: std::time::Duration,
}

impl Limits {
    pub const JOB: Self = Self {
        discovery: OUTPUT_DISCOVERY_TIMEOUT,
        path_info: PATH_INFO_TIMEOUT,
        push: CACHE_PUSH_TOTAL_TIMEOUT,
    };
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outputs {
    pub invocation: NixInvocation,
    pub roots: Vec<String>,
    pub absent: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NixCommandKind {
    FlakeCheck { flake_ref: String, all_systems: bool, no_build: bool },
    Build { installables: Vec<String>, out_link: Option<String>, no_link: bool },
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NixInvocation {
    pub nix_binary: String,
    pub store_uri: Option<String>,
    pub system_override: Option<String>,
    pub impure: bool,
    pub kind: NixCommandKind,
}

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

const fn is_store_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'.' | b'_' | b'?' | b'=' | b'-')
}

fn is_valid_store_basename(text: &str) -> bool {
    if text.len() <= NIX_STORE_HASH_LEN + 1
        || NIX_STORE_PREFIX.len() + text.len() > NIX_STORE_PATH_SIZE_MAX
    {
        return false;
    }
    let Some((hash, rest)) = text.split_at_checked(NIX_STORE_HASH_LEN) else {
        return false;
    };
    if !hash.bytes().all(|byte| decode_nixbase32_digit(byte).is_some()) {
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
pub fn is_valid_store_path(text: &str) -> bool {
    if text.len() > NIX_STORE_PATH_SIZE_MAX {
        return false;
    }
    text.strip_prefix(NIX_STORE_PREFIX).is_some_and(is_valid_store_basename)
}

fn decode_nixbase32_sha256(text: &str) -> Result<[u8; SHA256_BYTES], String> {
    let bytes = text.as_bytes();
    if bytes.len() != NIX_BASE32_SHA256_LEN {
        return Err("nix base32 sha256 must be 52 characters".to_owned());
    }
    let mut out = [0_u8; SHA256_BYTES];
    for (position, &byte) in bytes.iter().enumerate() {
        let digit = decode_nixbase32_digit(byte)
            .ok_or_else(|| "nix base32 sha256 contains an invalid character".to_owned())?;
        let n = NIX_BASE32_SHA256_LEN - 1 - position;
        let bit = n * 5;
        let i = bit / 8;
        let j = bit % 8;
        out[i] |= digit << j;
        let high = if j > 3 { digit >> (8 - j) } else { 0 };
        if high != 0 {
            let Some(next) = out.get_mut(i + 1) else {
                return Err("nix base32 sha256 has non-zero padding bits".to_owned());
            };
            *next |= high;
        }
    }
    Ok(out)
}

fn encode_nixbase32_sha256(digest: &[u8; SHA256_BYTES]) -> String {
    (0..NIX_BASE32_SHA256_LEN)
        .rev()
        .map(|n| {
            let bit = n * 5;
            let (i, j) = (bit / 8, bit % 8);
            let next = digest.get(i + 1).copied().unwrap_or(0);
            let digit = (u16::from_le_bytes([digest[i], next]) >> j) & 0x1f;
            char::from(NIX_BASE32_ALPHABET[usize::from(digit)])
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SigningKey {
    name: String,
    key: ed25519_dalek::VerifyingKey,
}

impl SigningKey {
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let (name, encoded) = text.split_once(':')?;
        let bytes = base64::engine::general_purpose::STANDARD.decode(encoded).ok()?;
        let key = ed25519_dalek::VerifyingKey::from_bytes(&bytes.try_into().ok()?).ok()?;
        (!name.is_empty()).then(|| Self { name: name.to_owned(), key })
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn signature<'info>(&self, info: &'info LocalPathInfo) -> Option<&'info str> {
        let mut named = info
            .signatures
            .iter()
            .filter(|signature| {
                signature.split_once(':').is_some_and(|(name, _)| name == self.name)
            })
            .peekable();
        named.peek()?;
        let fingerprint = fingerprint(info);
        named.find(|signature| self.signed(&fingerprint, signature)).map(String::as_str)
    }

    fn signed(&self, fingerprint: &str, signature: &str) -> bool {
        let Some((name, encoded)) = signature.split_once(':') else {
            return false;
        };
        name == self.name
            && base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .ok()
                .and_then(|bytes| ed25519_dalek::Signature::from_slice(&bytes).ok())
                .is_some_and(|signature| {
                    self.key.verify_strict(fingerprint.as_bytes(), &signature).is_ok()
                })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpstreamKeys(Vec<SigningKey>);

impl UpstreamKeys {
    #[must_use]
    pub fn parse(texts: &[String]) -> Self {
        let mut keys = Vec::new();
        for text in texts.iter().take(UPSTREAM_KEYS_MAX) {
            if let Some(key) = SigningKey::parse(text) {
                keys.push(key);
            } else {
                tracing::warn!(key = text, "ignoring an invalid upstream cache key");
            }
        }
        Self(keys)
    }

    #[must_use]
    pub fn signed(&self, info: &LocalPathInfo) -> bool {
        if self.0.is_empty() {
            return false;
        }
        let fingerprint = fingerprint(info);
        info.signatures
            .iter()
            .any(|signature| self.0.iter().any(|key| key.signed(&fingerprint, signature)))
    }
}

fn fingerprint(info: &LocalPathInfo) -> String {
    assert!(info.references.is_sorted());
    let references: Vec<String> =
        info.references.iter().map(|name| format!("{NIX_STORE_PREFIX}{name}")).collect();
    format!(
        "1;{};sha256:{};{};{}",
        info.store_path,
        encode_nixbase32_sha256(&info.nar_sha256),
        info.nar_size,
        references.join(",")
    )
}

fn decode_hex_sha256(text: &str) -> Result<[u8; SHA256_BYTES], String> {
    let bytes = text.as_bytes();
    if bytes.len() != NIX_HEX_SHA256_LEN {
        return Err("hex sha256 must be 64 characters".to_owned());
    }
    let nibble = |byte: u8| -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    };
    let mut out = [0_u8; SHA256_BYTES];
    for (index, slot) in out.iter_mut().enumerate() {
        let hi =
            nibble(bytes[index * 2]).ok_or_else(|| "hex sha256 contains non-hex".to_owned())?;
        let lo =
            nibble(bytes[index * 2 + 1]).ok_or_else(|| "hex sha256 contains non-hex".to_owned())?;
        *slot = (hi << 4) | lo;
    }
    Ok(out)
}

pub fn parse_nix_sha256(text: &str) -> Result<[u8; SHA256_BYTES], String> {
    if let Some(b64) = text.strip_prefix("sha256-") {
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map_err(|_| "invalid base64 in SRI sha256".to_owned())?;
        return decoded.try_into().map_err(|_| "SRI sha256 must decode to 32 bytes".to_owned());
    }
    if let Some(rest) = text.strip_prefix("sha256:") {
        if rest.len() == NIX_BASE32_SHA256_LEN {
            return decode_nixbase32_sha256(rest);
        }
        if rest.len() == NIX_HEX_SHA256_LEN {
            return decode_hex_sha256(rest);
        }
        return Err("sha256:<hash> must be 52 Nix base32 chars or 64 hex chars".to_owned());
    }
    Err("hash must start with 'sha256-' or 'sha256:'".to_owned())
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

fn is_valid_signature_text(text: &str) -> bool {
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

fn is_valid_ca_text(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= NIX_CA_SIZE_MAX
        && text.bytes().all(|byte| byte > 0x20 && byte < 0x7f)
}

fn convert_raw_path_info(store_path: String, raw: RawPathInfo) -> Result<LocalPathInfo, String> {
    if !is_valid_store_path(&store_path) {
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
        if !is_valid_store_basename(basename) {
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
            let Some(stem) = basename.strip_suffix(".drv") else {
                return Err(format!("{store_path}: invalid deriver {value:?}"));
            };
            if stem.len() <= NIX_STORE_HASH_LEN + 1 || !is_valid_store_basename(basename) {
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
        if !is_valid_signature_text(&sig) {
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
            if !is_valid_ca_text(&value) {
                return Err(format!("{store_path}: invalid ca {value:?}"));
            }
            Some(value)
        },
    };

    Ok(LocalPathInfo {
        store_path,
        nar_sha256,
        nar_size: raw.nar_size,
        references,
        deriver,
        signatures,
        ca,
    })
}

pub fn parse_path_info_json(bytes: &[u8]) -> Result<Vec<LocalPathInfo>, String> {
    if bytes.len() > PATH_INFO_JSON_BYTES_MAX {
        return Err(format!("nix path-info output exceeded {PATH_INFO_JSON_BYTES_MAX} bytes"));
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|error| format!("nix path-info JSON: {error}"))?;
    let mut entries = Vec::new();
    match value {
        serde_json::Value::Object(map) => {
            if map.len() > CACHE_PUSH_CLOSURE_PATHS_MAX {
                return Err(format!(
                    "closure has {} paths, exceeding maximum {CACHE_PUSH_CLOSURE_PATHS_MAX}",
                    map.len()
                ));
            }
            for (path_key, item) in map {
                if item.is_null() {
                    return Err(format!("store path {path_key} is not valid in local Nix store"));
                }
                let raw: RawPathInfo = serde_json::from_value(item)
                    .map_err(|error| format!("nix path-info entry for {path_key}: {error}"))?;
                if let Some(embedded) = &raw.path
                    && embedded != &path_key
                {
                    return Err(format!(
                        "nix path-info key {path_key} disagrees with path field {embedded}"
                    ));
                }
                entries.push(convert_raw_path_info(path_key, raw)?);
            }
        },
        serde_json::Value::Array(array) => {
            if array.len() > CACHE_PUSH_CLOSURE_PATHS_MAX {
                return Err(format!(
                    "closure has {} paths, exceeding maximum {CACHE_PUSH_CLOSURE_PATHS_MAX}",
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

fn is_nix_binary(program: &str) -> bool {
    std::path::Path::new(program).file_name().and_then(std::ffi::OsStr::to_str) == Some("nix")
}

fn flag_extra_arity(flag: &str) -> usize {
    match flag {
        "--option" | "--arg" | "--argstr" | "--override-input" => 2,
        "-o"
        | "--out-link"
        | "--profile"
        | "-f"
        | "--file"
        | "-I"
        | "--include"
        | "--extra-experimental-features"
        | "--experimental-features"
        | "--system"
        | "--store"
        | "--eval-store"
        | "-j"
        | "--max-jobs"
        | "--cores"
        | "--log-format"
        | "--inputs-from"
        | "--substituters"
        | "--extra-substituters"
        | "--trusted-public-keys"
        | "--extra-trusted-public-keys"
        | "--builders"
        | "--max-silent-time"
        | "--timeout" => 1,
        _ => 0,
    }
}

#[must_use]
pub fn extract_nix_invocation(command: &[String]) -> NixInvocation {
    let Some(first) = command.first() else {
        return NixInvocation {
            nix_binary: "nix".to_owned(),
            store_uri: None,
            system_override: None,
            impure: false,
            kind: NixCommandKind::Other,
        };
    };
    if !is_nix_binary(first) {
        return NixInvocation {
            nix_binary: "nix".to_owned(),
            store_uri: None,
            system_override: None,
            impure: false,
            kind: NixCommandKind::Other,
        };
    }

    let mut store_uri = None;
    let mut system_override = None;
    let mut impure = false;
    let mut all_systems = false;
    let mut no_build = false;
    let mut no_link = false;
    let mut out_link = None;
    let mut positionals: Vec<String> = Vec::new();
    let mut index = 1_usize;
    let mut after_double_dash = false;

    while index < command.len() {
        let arg = &command[index];
        if after_double_dash {
            positionals.push(arg.clone());
            index += 1;
            continue;
        }
        if arg == "--" {
            after_double_dash = true;
            index += 1;
            continue;
        }
        if arg == "--impure" {
            impure = true;
            index += 1;
            continue;
        }
        if arg == "--all-systems" {
            all_systems = true;
            index += 1;
            continue;
        }
        if arg == "--no-build" {
            no_build = true;
            index += 1;
            continue;
        }
        if arg == "--no-link" {
            no_link = true;
            index += 1;
            continue;
        }
        if let Some(uri) = arg.strip_prefix("--store=") {
            if !uri.is_empty() {
                store_uri = Some(uri.to_owned());
            }
            index += 1;
            continue;
        }
        if arg == "--store" {
            if let Some(uri) = command.get(index + 1) {
                if !uri.is_empty() {
                    store_uri = Some(uri.clone());
                }
                index += 2;
            } else {
                index += 1;
            }
            continue;
        }
        if let Some(system) = arg.strip_prefix("--system=") {
            if !system.is_empty() {
                system_override = Some(system.to_owned());
            }
            index += 1;
            continue;
        }
        if arg == "--system" {
            if let Some(system) = command.get(index + 1) {
                if !system.is_empty() {
                    system_override = Some(system.clone());
                }
                index += 2;
            } else {
                index += 1;
            }
            continue;
        }
        if let Some(link) = arg.strip_prefix("--out-link=") {
            if !link.is_empty() {
                out_link = Some(link.to_owned());
            }
            index += 1;
            continue;
        }
        if arg == "-o" || arg == "--out-link" {
            if let Some(link) = command.get(index + 1) {
                if !link.is_empty() {
                    out_link = Some(link.clone());
                }
                index += 2;
            } else {
                index += 1;
            }
            continue;
        }
        if arg.starts_with('-') {
            let arity = if arg.contains('=') { 0 } else { flag_extra_arity(arg) };
            index = index.saturating_add(1 + arity);
            continue;
        }
        positionals.push(arg.clone());
        index += 1;
    }

    let kind = match positionals.as_slice() {
        [sub, action, rest @ ..] if sub == "flake" && action == "check" => {
            let flake_ref = rest.first().cloned().unwrap_or_else(|| ".".to_owned());
            NixCommandKind::FlakeCheck { flake_ref, all_systems, no_build }
        },
        [sub, rest @ ..] if sub == "build" => {
            let installables = if rest.is_empty() { vec![".".to_owned()] } else { rest.to_vec() };
            NixCommandKind::Build { installables, out_link, no_link }
        },
        _ => NixCommandKind::Other,
    };

    NixInvocation { nix_binary: first.clone(), store_uri, system_override, impure, kind }
}

fn scan_prefixed_symlinks(
    dir: &std::path::Path,
    prefix: &str,
    candidates: &mut Vec<std::path::PathBuf>,
) {
    assert_ne!(prefix, "");
    let dashed_prefix = format!("{prefix}-");
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.take(DIR_ENTRIES_MAX).flatten() {
            let name = entry.file_name();
            let Some(name_str) = name.to_str() else {
                continue;
            };
            if name_str == prefix || name_str.starts_with(&dashed_prefix) {
                candidates.push(entry.path());
            }
        }
    }
}

fn collect_result_symlinks(source: &std::path::Path, extra_link: Option<&str>) -> Vec<String> {
    let mut found = Vec::new();
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();

    if let Some(link) = extra_link {
        let link_path = std::path::Path::new(link);
        let full_link =
            if link_path.is_absolute() { link_path.to_path_buf() } else { source.join(link_path) };
        if let (Some(parent), Some(link_name)) =
            (full_link.parent(), full_link.file_name().and_then(std::ffi::OsStr::to_str))
            && !link_name.is_empty()
        {
            scan_prefixed_symlinks(parent, link_name, &mut candidates);
        } else {
            candidates.push(full_link);
        }
    }

    scan_prefixed_symlinks(source, "result", &mut candidates);

    for candidate in candidates {
        if found.len() >= CACHE_PUSH_ROOT_PATHS_MAX {
            break;
        }
        let Ok(target) = std::fs::read_link(&candidate) else {
            continue;
        };
        let target_str = target.to_string_lossy();
        if is_valid_store_path(&target_str) {
            found.push(target_str.into_owned());
        } else if let Ok(canonical) = std::fs::canonicalize(&candidate) {
            let canonical_str = canonical.to_string_lossy();
            if is_valid_store_path(&canonical_str) {
                found.push(canonical_str.into_owned());
            }
        }
    }
    found.sort();
    found.dedup();
    assert!(found.len() <= CACHE_PUSH_ROOT_PATHS_MAX);
    found
}

async fn kill_and_reap(child: &mut tokio::process::Child, group: Option<rustix::process::Pid>) {
    if let Some(group) = group {
        crate::process::signal_group(group, rustix::process::Signal::KILL);
    }
    drop(child.kill().await);
    drop(child.wait().await);
}

async fn read_bounded_stream<R: tokio::io::AsyncRead + Unpin>(
    stream: Option<R>,
    max_bytes: usize,
) -> Result<(Vec<u8>, bool), std::io::Error> {
    let Some(reader) = stream else {
        return Ok((Vec::new(), false));
    };
    let limit = u64::try_from(max_bytes).unwrap_or(u64::MAX).saturating_add(1);
    let mut out = Vec::new();
    reader.take(limit).read_to_end(&mut out).await?;
    let truncated = out.len() > max_bytes;
    if truncated {
        out.truncate(max_bytes);
    }
    Ok((out, truncated))
}

async fn run_nix_capture(
    nix_binary: &str,
    args: &[String],
    cwd: &std::path::Path,
    env: &[(String, String)],
    max_stdout: usize,
    timeout: std::time::Duration,
    shutdown: &tokio_util::sync::CancellationToken,
) -> Result<(std::process::ExitStatus, Vec<u8>, String), String> {
    let mut command = tokio::process::Command::new(nix_binary);
    command
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .envs(env.iter().map(|(key, value)| (key.as_str(), value.as_str())))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .process_group(0)
        .kill_on_drop(true);
    let mut child =
        command.spawn().map_err(|error| format!("failed to spawn {nix_binary}: {error}"))?;
    let group =
        child.id().and_then(|id| i32::try_from(id).ok()).and_then(rustix::process::Pid::from_raw);
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let run_fut = async {
        let (stdout_res, stderr_res, status_res) = tokio::join!(
            read_bounded_stream(stdout, max_stdout),
            read_bounded_stream(stderr, STDERR_BYTES_MAX),
            child.wait(),
        );
        let (stdout_bytes, stdout_truncated) =
            stdout_res.map_err(|error| format!("reading {nix_binary} stdout: {error}"))?;
        if stdout_truncated {
            return Err(format!("{nix_binary} stdout exceeded {max_stdout} bytes"));
        }
        let stderr_text = stderr_res
            .map_or_default(|(bytes, _)| String::from_utf8_lossy(&bytes).trim().to_owned());
        let status = status_res.map_err(|error| format!("waiting for {nix_binary}: {error}"))?;
        Ok((status, stdout_bytes, stderr_text))
    };

    tokio::select! {
        biased;
        () = shutdown.cancelled() => {
            kill_and_reap(&mut child, group).await;
            Err("cancelled by worker shutdown".to_owned())
        },
        () = tokio::time::sleep(timeout) => {
            kill_and_reap(&mut child, group).await;
            Err(format!("{nix_binary} timed out after {}s", timeout.as_secs()))
        },
        result = run_fut => result,
    }
}

pub async fn discover_output_paths(
    source: &std::path::Path,
    command: &[String],
    env: &[(String, String)],
    nix_system: crate::NixSystem,
    timeout: std::time::Duration,
    shutdown: &tokio_util::sync::CancellationToken,
) -> Result<Outputs, String> {
    let invocation = extract_nix_invocation(command);
    let mut paths = Vec::new();
    let mut absent = Vec::new();

    match &invocation.kind {
        NixCommandKind::FlakeCheck { flake_ref, all_systems, no_build } => {
            if *no_build {
                return Ok(Outputs { invocation, roots: Vec::new(), absent });
            }
            if !source.join(crate::config::FLAKE_FILE_NAME).is_file() && flake_ref == "." {
                return Ok(Outputs { invocation, roots: Vec::new(), absent });
            }
            let target_system =
                invocation.system_override.as_deref().unwrap_or(nix_system.as_str());
            let (attr, expr) = if *all_systems {
                (format!("{flake_ref}#checks"), ALL_SYSTEMS_CHECKS_OUTPUTS_APPLY_EXPR)
            } else {
                (format!("{flake_ref}#checks.{target_system}"), CHECKS_OUTPUTS_APPLY_EXPR)
            };
            let mut args = vec![
                "--extra-experimental-features".to_owned(),
                "nix-command flakes".to_owned(),
                "eval".to_owned(),
                "--json".to_owned(),
                "--no-write-lock-file".to_owned(),
            ];
            if invocation.impure {
                args.push("--impure".to_owned());
            }
            if let Some(store_uri) = &invocation.store_uri {
                args.push("--store".to_owned());
                args.push(store_uri.clone());
            }
            args.push("--apply".to_owned());
            args.push(expr.to_owned());
            args.push("--".to_owned());
            args.push(attr);

            let (status, stdout, stderr) = run_nix_capture(
                &invocation.nix_binary,
                &args,
                source,
                env,
                EVAL_OUTPUT_BYTES_MAX,
                timeout,
                shutdown,
            )
            .await?;
            if status.success() {
                let uses_custom_store = invocation.store_uri.is_some()
                    || env.iter().any(|(key, value)| {
                        key == "NIX_REMOTE"
                            && !value.is_empty()
                            && value != "daemon"
                            && value != "auto"
                    });
                let raw_paths: Vec<String> = serde_json::from_slice(&stdout)
                    .map_err(|error| format!("parsing nix eval output paths: {error}"))?;
                let checks: Vec<String> = raw_paths
                    .into_iter()
                    .filter(|path| is_valid_store_path(path))
                    .take(CACHE_PUSH_ROOT_PATHS_MAX)
                    .collect();
                let present: std::collections::BTreeSet<String> = if uses_custom_store {
                    let store = invocation.store_uri.as_deref();
                    let binary = &invocation.nix_binary;
                    query_available(binary, source, env, store, &checks, timeout, shutdown)
                        .await?
                        .into_iter()
                        .collect()
                } else {
                    let exists = |path: &&String| std::fs::symlink_metadata(path).is_ok();
                    checks.iter().filter(exists).cloned().collect()
                };
                (paths, absent) = checks.into_iter().partition(|path| present.contains(path));
            } else if !stderr.contains("does not provide attribute") {
                return Err(format!("nix eval checks outputs failed ({status}): {stderr}"));
            }
        },
        NixCommandKind::Build { installables, out_link, no_link } => {
            if !*no_link {
                paths.extend(collect_result_symlinks(source, out_link.as_deref()));
            }
            if paths.is_empty() && !installables.is_empty() {
                let mut args = vec![
                    "--extra-experimental-features".to_owned(),
                    "nix-command flakes".to_owned(),
                    "path-info".to_owned(),
                    "--json".to_owned(),
                    "--no-write-lock-file".to_owned(),
                ];
                if invocation.impure {
                    args.push("--impure".to_owned());
                }
                if let Some(store_uri) = &invocation.store_uri {
                    args.push("--store".to_owned());
                    args.push(store_uri.clone());
                }
                args.push("--".to_owned());
                args.extend(installables.iter().cloned());
                let (status, stdout, stderr) = run_nix_capture(
                    &invocation.nix_binary,
                    &args,
                    source,
                    env,
                    PATH_INFO_JSON_BYTES_MAX,
                    timeout,
                    shutdown,
                )
                .await?;
                if !status.success() {
                    return Err(format!(
                        "nix path-info on build outputs failed ({status}): {stderr}"
                    ));
                }
                for entry in parse_path_info_json(&stdout)? {
                    if paths.len() >= CACHE_PUSH_ROOT_PATHS_MAX {
                        break;
                    }
                    paths.push(entry.store_path);
                }
            }
        },
        NixCommandKind::Other => {
            paths.extend(collect_result_symlinks(source, None));
        },
    }

    paths.sort();
    paths.dedup();
    absent.sort();
    absent.dedup();
    Ok(Outputs { invocation, roots: paths, absent })
}

pub async fn query_closure_info(
    invocation: &NixInvocation,
    cwd: &std::path::Path,
    env: &[(String, String)],
    root_paths: &[String],
    timeout: std::time::Duration,
    shutdown: &tokio_util::sync::CancellationToken,
) -> Result<Vec<LocalPathInfo>, String> {
    assert!(root_paths.len() <= CACHE_PUSH_ROOT_PATHS_MAX);
    if root_paths.is_empty() {
        return Ok(Vec::new());
    }
    let mut merged: std::collections::BTreeMap<String, LocalPathInfo> =
        std::collections::BTreeMap::new();
    for batch in root_paths.chunks(PATH_INFO_ROOT_BATCH_MAX) {
        if shutdown.is_cancelled() {
            return Err("cancelled by worker shutdown".to_owned());
        }
        let mut args = vec![
            "--extra-experimental-features".to_owned(),
            "nix-command".to_owned(),
            "path-info".to_owned(),
            "--recursive".to_owned(),
            "--json".to_owned(),
        ];
        if let Some(store_uri) = &invocation.store_uri {
            args.push("--store".to_owned());
            args.push(store_uri.clone());
        }
        args.push("--".to_owned());
        args.extend(batch.iter().cloned());

        let (status, stdout, stderr) = run_nix_capture(
            &invocation.nix_binary,
            &args,
            cwd,
            env,
            PATH_INFO_JSON_BYTES_MAX,
            timeout,
            shutdown,
        )
        .await?;
        if !status.success() {
            return Err(format!("nix path-info --recursive exited with {status}: {stderr}"));
        }
        for entry in parse_path_info_json(&stdout)? {
            if !merged.contains_key(&entry.store_path)
                && merged.len() >= CACHE_PUSH_CLOSURE_PATHS_MAX
            {
                return Err(format!(
                    "closure exceeded maximum {CACHE_PUSH_CLOSURE_PATHS_MAX} paths"
                ));
            }
            merged.entry(entry.store_path.clone()).or_insert(entry);
        }
    }
    assert!(merged.len() <= CACHE_PUSH_CLOSURE_PATHS_MAX);
    Ok(merged.into_values().collect())
}

pub async fn query_available(
    nix_binary: &str,
    cwd: &std::path::Path,
    env: &[(String, String)],
    store: Option<&str>,
    paths: &[String],
    timeout: std::time::Duration,
    shutdown: &tokio_util::sync::CancellationToken,
) -> Result<Vec<String>, String> {
    assert!(paths.len() <= CACHE_PUSH_ROOT_PATHS_MAX);
    let program = std::path::Path::new(nix_binary).with_file_name("nix-store");
    let program = program.to_string_lossy().into_owned();
    let mut available = Vec::new();
    for batch in paths.chunks(PATH_INFO_ROOT_BATCH_MAX) {
        let mut args = vec!["--check-validity".to_owned(), "--print-invalid".to_owned()];
        if let Some(store) = store {
            args.extend(["--store".to_owned(), store.to_owned()]);
        }
        args.push("--".to_owned());
        args.extend(batch.iter().cloned());
        let (status, stdout, stderr) =
            run_nix_capture(&program, &args, cwd, env, PATH_INFO_JSON_BYTES_MAX, timeout, shutdown)
                .await?;
        if !status.success() {
            return Err(format!("{program} --check-validity exited with {status}: {stderr}"));
        }
        let invalid = String::from_utf8_lossy(&stdout);
        let invalid: std::collections::BTreeSet<&str> = invalid.lines().collect();
        available.extend(batch.iter().filter(|path| !invalid.contains(path.as_str())).cloned());
    }
    Ok(available)
}

#[must_use]
pub fn order_closure_dependencies_first(closure: &[LocalPathInfo]) -> Vec<usize> {
    assert!(closure.len() <= CACHE_PUSH_CLOSURE_PATHS_MAX);
    let count = closure.len();
    if count == 0 {
        return Vec::new();
    }

    let mut basename_to_index: std::collections::BTreeMap<&str, usize> =
        std::collections::BTreeMap::new();
    for (index, entry) in closure.iter().enumerate() {
        let Some(basename) = entry.store_path.strip_prefix(NIX_STORE_PREFIX) else {
            continue;
        };
        basename_to_index.insert(basename, index);
    }

    let mut in_degree = vec![0_usize; count];
    let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); count];
    for (node, entry) in closure.iter().enumerate() {
        for reference in &entry.references {
            let Some(&dep) = basename_to_index.get(reference.as_str()) else {
                continue;
            };
            if dep == node {
                continue;
            }
            dependents[dep].push(node);
            in_degree[node] += 1;
        }
    }

    let mut ready: std::collections::BTreeSet<usize> = std::collections::BTreeSet::new();
    for (node, &degree) in in_degree.iter().enumerate() {
        if degree == 0 {
            ready.insert(node);
        }
    }

    let mut visited = vec![false; count];
    let mut ordered = Vec::with_capacity(count);
    let mut fallback_cursor = 0_usize;
    for _ in 0..count {
        let next = if let Some(node) = ready.pop_first() {
            node
        } else {
            while fallback_cursor < count && visited[fallback_cursor] {
                fallback_cursor += 1;
            }
            assert!(fallback_cursor < count);
            fallback_cursor
        };
        assert!(!visited[next]);
        visited[next] = true;
        ordered.push(next);
        for &dependent in &dependents[next] {
            if visited[dependent] {
                continue;
            }
            assert!(in_degree[dependent] > 0);
            in_degree[dependent] -= 1;
            if in_degree[dependent] == 0 {
                ready.insert(dependent);
            }
        }
    }
    assert_eq!(ordered.len(), count);
    ordered
}

struct TempFileGuard {
    path: std::path::PathBuf,
}

impl TempFileGuard {
    fn create(tmp_dir: &std::path::Path) -> Result<(Self, std::fs::File), std::io::Error> {
        let pid = std::process::id();
        for _ in 0..TEMP_ATTEMPTS_MAX {
            let seq = TEMP_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let candidate = tmp_dir.join(format!("garimpo-upload-{pid}-{seq}.nar.zst"));
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&candidate) {
                Ok(file) => return Ok((Self { path: candidate }, file)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {},
                Err(error) => return Err(error),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "failed to allocate temporary upload file",
        ))
    }

    fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        drop(std::fs::remove_file(&self.path));
    }
}

struct HashingFileWriter {
    file: std::fs::File,
    hasher: sha2::Sha256,
    written: u64,
    max_bytes: u64,
}

impl HashingFileWriter {
    fn new(file: std::fs::File, max_bytes: u64) -> Self {
        Self { file, hasher: sha2::Sha256::new(), written: 0, max_bytes }
    }

    fn finish(self) -> Result<([u8; SHA256_BYTES], u64), std::io::Error> {
        self.file.sync_all()?;
        Ok((self.hasher.finalize().into(), self.written))
    }
}

impl std::io::Write for HashingFileWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let count = u64::try_from(buf.len()).unwrap_or(u64::MAX);
        let next = self.written.saturating_add(count);
        if next > self.max_bytes {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "compressed NAR exceeds maximum allowed size",
            ));
        }
        self.file.write_all(buf)?;
        self.hasher.update(buf);
        self.written = next;
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

struct CompressedNar {
    temp_file: TempFileGuard,
    file_sha256: [u8; SHA256_BYTES],
    file_size: u64,
}

enum CompressChunk {
    Data(Vec<u8>),
    Finish,
}

fn compress_nar_blocking(
    tmp_dir: &std::path::Path,
    store_path: &str,
    expected_nar_sha256: [u8; SHA256_BYTES],
    expected_nar_size: u64,
    mut chunks: tokio::sync::mpsc::Receiver<CompressChunk>,
) -> Result<CompressedNar, String> {
    assert!(expected_nar_size > 0);
    assert!(expected_nar_size <= CACHE_NAR_UNCOMPRESSED_BYTES_MAX);
    let (file_guard, temp_file) = TempFileGuard::create(tmp_dir)
        .map_err(|error| format!("{store_path}: creating temporary upload file: {error}"))?;
    let writer = HashingFileWriter::new(temp_file, CACHE_NAR_BYTES_MAX);
    let mut encoder = zstd::stream::write::Encoder::new(writer, ZSTD_COMPRESSION_LEVEL)
        .map_err(|error| format!("{store_path}: initializing zstd encoder: {error}"))?;
    let mut nar_hasher = sha2::Sha256::new();
    let mut nar_size: u64 = 0;
    let mut finished = false;
    while let Some(item) = chunks.blocking_recv() {
        match item {
            CompressChunk::Data(chunk) => {
                assert_ne!(chunk.len(), 0);
                let count_u64 = u64::try_from(chunk.len()).unwrap_or(u64::MAX);
                nar_size = nar_size.saturating_add(count_u64);
                if nar_size > expected_nar_size {
                    return Err(format!(
                        "{store_path}: dumped NAR exceeded expected size {expected_nar_size}"
                    ));
                }
                nar_hasher.update(&chunk);
                encoder
                    .write_all(&chunk)
                    .map_err(|error| format!("{store_path}: compressing NAR: {error}"))?;
            },
            CompressChunk::Finish => {
                finished = true;
                break;
            },
        }
    }
    if !finished {
        return Err(format!("{store_path}: NAR dump aborted before completion"));
    }
    let hashing_writer = encoder
        .finish()
        .map_err(|error| format!("{store_path}: finalizing zstd stream: {error}"))?;
    let (file_sha256, file_size) = hashing_writer
        .finish()
        .map_err(|error| format!("{store_path}: syncing compressed NAR: {error}"))?;
    let computed_nar_sha256: [u8; SHA256_BYTES] = nar_hasher.finalize().into();
    if computed_nar_sha256 != expected_nar_sha256 || nar_size != expected_nar_size {
        return Err(format!(
            "{store_path}: dumped NAR hash/size did not match nix path-info metadata"
        ));
    }
    if file_size == 0 || file_size > CACHE_NAR_BYTES_MAX {
        return Err(format!("{store_path}: compressed NAR size {file_size} out of bounds"));
    }
    assert_eq!(nar_size, expected_nar_size);
    Ok(CompressedNar { temp_file: file_guard, file_sha256, file_size })
}

async fn abort_dump_and_compress(
    chunk_tx: tokio::sync::mpsc::Sender<CompressChunk>,
    child: &mut tokio::process::Child,
    group: Option<rustix::process::Pid>,
    stderr_task: tokio::task::JoinHandle<Result<(Vec<u8>, bool), std::io::Error>>,
    compressor: tokio::task::JoinHandle<Result<CompressedNar, String>>,
) {
    drop(chunk_tx);
    kill_and_reap(child, group).await;
    stderr_task.abort();
    drop(stderr_task.await);
    drop(tokio::time::timeout(COMPRESSOR_CLEANUP_WAIT, compressor).await);
}

async fn dump_and_compress(
    nix_binary: &str,
    store_uri: Option<&str>,
    env: &[(String, String)],
    tmp_dir: &std::path::Path,
    info: &LocalPathInfo,
    deadline: tokio::time::Instant,
    shutdown: &tokio_util::sync::CancellationToken,
) -> Result<CompressedNar, String> {
    assert!(info.nar_size > 0);
    assert!(info.nar_size <= CACHE_NAR_UNCOMPRESSED_BYTES_MAX);

    let mut command = tokio::process::Command::new(nix_binary);
    command.args(["--extra-experimental-features", "nix-command", "store", "dump-path"]);
    if let Some(uri) = store_uri {
        command.args(["--store", uri]);
    }
    command
        .args(["--", &info.store_path])
        .env_clear()
        .envs(env.iter().map(|(key, value)| (key.as_str(), value.as_str())))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .process_group(0)
        .kill_on_drop(true);

    let mut child = command.spawn().map_err(|error| {
        format!("{}: failed to spawn '{nix_binary} store dump-path': {error}", info.store_path)
    })?;
    let group =
        child.id().and_then(|id| i32::try_from(id).ok()).and_then(rustix::process::Pid::from_raw);
    let mut stdout_pipe = child
        .stdout
        .take()
        .ok_or_else(|| format!("{}: nix store dump-path missing stdout pipe", info.store_path))?;
    let stderr_pipe = child.stderr.take();
    let stderr_task = tokio::spawn(read_bounded_stream(stderr_pipe, STDERR_BYTES_MAX));

    let (chunk_tx, chunk_rx) = tokio::sync::mpsc::channel(UPLOAD_CHANNEL_BUFFER);
    let tmp_dir_owned = tmp_dir.to_path_buf();
    let store_path_owned = info.store_path.clone();
    let expected_nar_sha256 = info.nar_sha256;
    let expected_nar_size = info.nar_size;
    let compressor = tokio::task::spawn_blocking(move || {
        compress_nar_blocking(
            &tmp_dir_owned,
            &store_path_owned,
            expected_nar_sha256,
            expected_nar_size,
            chunk_rx,
        )
    });

    let mut buffer = vec![0_u8; DUMP_BUFFER_BYTES];
    let mut dumped_bytes: u64 = 0;
    let mut compressor_closed_early = false;
    loop {
        let read_res = tokio::select! {
            biased;
            () = shutdown.cancelled() => {
                abort_dump_and_compress(chunk_tx, &mut child, group, stderr_task, compressor).await;
                return Err("cancelled by worker shutdown".to_owned());
            },
            () = tokio::time::sleep_until(deadline) => {
                abort_dump_and_compress(chunk_tx, &mut child, group, stderr_task, compressor).await;
                return Err(format!("{}: nix store dump-path timed out", info.store_path));
            },
            res = stdout_pipe.read(&mut buffer) => res,
        };
        let count = match read_res {
            Ok(0) => break,
            Ok(count) => count,
            Err(error) => {
                abort_dump_and_compress(chunk_tx, &mut child, group, stderr_task, compressor).await;
                return Err(format!("{}: reading nix store dump-path: {error}", info.store_path));
            },
        };
        let count_u64 = u64::try_from(count).unwrap_or(u64::MAX);
        dumped_bytes = dumped_bytes.saturating_add(count_u64);
        if dumped_bytes > expected_nar_size {
            abort_dump_and_compress(chunk_tx, &mut child, group, stderr_task, compressor).await;
            return Err(format!(
                "{}: dumped NAR exceeded expected size {expected_nar_size}",
                info.store_path
            ));
        }
        let sent = tokio::select! {
            biased;
            () = shutdown.cancelled() => {
                abort_dump_and_compress(chunk_tx, &mut child, group, stderr_task, compressor).await;
                return Err("cancelled by worker shutdown".to_owned());
            },
            () = tokio::time::sleep_until(deadline) => {
                abort_dump_and_compress(chunk_tx, &mut child, group, stderr_task, compressor).await;
                return Err(format!("{}: compressing NAR timed out", info.store_path));
            },
            res = chunk_tx.send(CompressChunk::Data(buffer[..count].to_vec())) => res,
        };
        if sent.is_err() {
            compressor_closed_early = true;
            break;
        }
    }
    drop(stdout_pipe);

    if !compressor_closed_early {
        let finished = tokio::select! {
            biased;
            () = shutdown.cancelled() => {
                abort_dump_and_compress(chunk_tx, &mut child, group, stderr_task, compressor).await;
                return Err("cancelled by worker shutdown".to_owned());
            },
            () = tokio::time::sleep_until(deadline) => {
                abort_dump_and_compress(chunk_tx, &mut child, group, stderr_task, compressor).await;
                return Err(format!("{}: finalizing compressed NAR timed out", info.store_path));
            },
            res = chunk_tx.send(CompressChunk::Finish) => res,
        };
        drop(finished);
    }
    drop(chunk_tx);

    let status = tokio::select! {
        biased;
        () = shutdown.cancelled() => {
            kill_and_reap(&mut child, group).await;
            stderr_task.abort();
            drop(stderr_task.await);
            drop(tokio::time::timeout(COMPRESSOR_CLEANUP_WAIT, compressor).await);
            return Err("cancelled by worker shutdown".to_owned());
        },
        () = tokio::time::sleep_until(deadline) => {
            kill_and_reap(&mut child, group).await;
            stderr_task.abort();
            drop(stderr_task.await);
            drop(tokio::time::timeout(COMPRESSOR_CLEANUP_WAIT, compressor).await);
            return Err(format!("{}: waiting for nix store dump-path timed out", info.store_path));
        },
        res = child.wait() => res,
    };
    let status = status.map_err(|error| {
        format!("{}: waiting for nix store dump-path: {error}", info.store_path)
    })?;
    let stderr = tokio::time::timeout(COMPRESSOR_CLEANUP_WAIT, stderr_task)
        .await
        .ok()
        .and_then(Result::ok)
        .and_then(Result::ok)
        .map_or_default(|(bytes, _)| String::from_utf8_lossy(&bytes).trim().to_owned());
    if !status.success() {
        drop(tokio::time::timeout(COMPRESSOR_CLEANUP_WAIT, compressor).await);
        return Err(format!(
            "{}: nix store dump-path exited with {status}: {stderr}",
            info.store_path
        ));
    }

    tokio::select! {
        biased;
        () = shutdown.cancelled() => Err("cancelled by worker shutdown".to_owned()),
        () = tokio::time::sleep_until(deadline) => {
            Err(format!("{}: finalizing compressed NAR timed out", info.store_path))
        },
        res = compressor => {
            res.map_err(|error| format!("NAR dump/compress task failed: {error}"))?
        },
    }
}

struct ReceiverStream<T> {
    receiver: tokio::sync::mpsc::Receiver<T>,
}

impl<T> tokio_stream::Stream for ReceiverStream<T> {
    type Item = T;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        self.receiver.poll_recv(context)
    }
}

const fn zstd_input() -> crate::proto::NarCompressionInput {
    crate::proto::NarCompressionInput {
        compression: Some(crate::proto::nar_compression_input::Compression::Zstd(())),
    }
}

async fn feed_nar<M: Send + 'static>(
    metadata: M,
    chunk: fn(Vec<u8>) -> M,
    store_path: String,
    mut file: tokio::fs::File,
    expected_file_size: u64,
    tx: tokio::sync::mpsc::Sender<M>,
    shutdown: tokio_util::sync::CancellationToken,
) {
    if tx.send(metadata).await.is_err() {
        return;
    }
    let mut buf = vec![0_u8; UPLOAD_NAR_CHUNK_BYTES];
    let mut chunks_sent: u32 = 0;
    let mut bytes_sent: u64 = 0;
    loop {
        if chunks_sent >= UPLOAD_NAR_CHUNKS_MAX {
            tracing::warn!(
                store_path,
                max_chunks = UPLOAD_NAR_CHUNKS_MAX,
                "aborting NAR upload stream after exceeding chunk limit"
            );
            return;
        }
        let read = tokio::select! {
            biased;
            () = shutdown.cancelled() => return,
            res = file.read(&mut buf) => res,
        };
        match read {
            Ok(0) => break,
            Ok(count) => {
                let count_u64 = u64::try_from(count).unwrap_or(u64::MAX);
                bytes_sent = bytes_sent.saturating_add(count_u64);
                if bytes_sent > expected_file_size {
                    tracing::warn!(
                        store_path,
                        bytes_sent,
                        expected_file_size,
                        "compressed NAR file grew past expected file_size while streaming"
                    );
                    return;
                }
                chunks_sent += 1;
                if tx.send(chunk(buf[..count].to_vec())).await.is_err() {
                    return;
                }
            },
            Err(error) => {
                tracing::warn!(
                    store_path,
                    %error,
                    "failed reading compressed NAR while streaming upload"
                );
                return;
            },
        }
    }
}

pub type MachineClient = crate::proto::machine_cache_service_client::MachineCacheServiceClient<
    tonic::transport::Channel,
>;

#[derive(Debug, Clone, Copy)]
pub enum Target<'target> {
    Job {
        client: &'target crate::agent::Client,
        cache: &'target str,
        job_id: i64,
        lease_id: i64,
    },
    Machine {
        client: &'target MachineClient,
        cache: &'target str,
        machine: &'target str,
        key: &'target SigningKey,
    },
}

enum Uploaded {
    Created,
    AlreadyPresent,
}

impl Target<'_> {
    const fn cache(&self) -> &str {
        match self {
            Self::Job { cache, .. } | Self::Machine { cache, .. } => cache,
        }
    }

    async fn query_missing(
        &self,
        store_paths: Vec<String>,
        timeout: std::time::Duration,
    ) -> Result<Vec<String>, String> {
        match *self {
            Self::Job { client, cache, job_id, lease_id } => {
                let mut request = tonic::Request::new(crate::proto::QueryMissingPathsRequest {
                    cache: cache.to_owned(),
                    store_paths,
                    job_id,
                    lease_id,
                });
                request.set_timeout(timeout);
                client
                    .clone()
                    .query_missing_paths(request)
                    .await
                    .map(|response| response.into_inner().missing_store_paths)
                    .map_err(|status| format!("QueryMissingPaths: {status}"))
            },
            Self::Machine { client, cache, machine, .. } => {
                let mut request = tonic::Request::new(crate::proto::QueryMachinePathsRequest {
                    cache: cache.to_owned(),
                    machine: machine.to_owned(),
                    store_paths,
                });
                request.set_timeout(timeout);
                client
                    .clone()
                    .query_machine_paths(request)
                    .await
                    .map(|response| response.into_inner().missing_store_paths)
                    .map_err(|status| format!("QueryMachinePaths: {status}"))
            },
        }
    }

    async fn upload(
        &self,
        info: &LocalPathInfo,
        compressed: &CompressedNar,
        timeout: std::time::Duration,
        shutdown: &tokio_util::sync::CancellationToken,
    ) -> Result<(Uploaded, u64), String> {
        match *self {
            Self::Job { client, cache, job_id, lease_id } => {
                let metadata = crate::proto::UploadNarMetadata {
                    cache: cache.to_owned(),
                    job_id,
                    lease_id,
                    store_path: info.store_path.clone(),
                    nar_sha256: info.nar_sha256.to_vec(),
                    nar_size: info.nar_size,
                    file_sha256: compressed.file_sha256.to_vec(),
                    file_size: compressed.file_size,
                    compression: Some(zstd_input()),
                    references: info.references.clone(),
                    deriver: info.deriver.clone(),
                    signatures: info.signatures.clone(),
                    ca: info.ca.clone(),
                };
                let first = crate::proto::UploadNarRequest {
                    payload: Some(crate::proto::upload_nar_request::Payload::Metadata(metadata)),
                };
                let chunk = |bytes| crate::proto::UploadNarRequest {
                    payload: Some(crate::proto::upload_nar_request::Payload::Chunk(bytes)),
                };
                let mut client = client.clone();
                let response = stream_nar(
                    first,
                    chunk,
                    info,
                    compressed,
                    timeout,
                    shutdown,
                    async move |request| client.upload_nar(request).await,
                )
                .await?;
                let uploaded = match response.outcome {
                    Some(crate::proto::upload_nar_response::Outcome::Created(())) => {
                        Uploaded::Created
                    },
                    Some(crate::proto::upload_nar_response::Outcome::AlreadyPresent(())) => {
                        Uploaded::AlreadyPresent
                    },
                    None => return Err(without_outcome(info)),
                };
                Ok((uploaded, response.bytes_received))
            },
            Self::Machine { client, cache, machine, key } => {
                let Some(signature) = key.signature(info) else {
                    return Err(format!("{}: not signed by {}", info.store_path, key.name()));
                };
                let metadata = crate::proto::UploadMachineNarMetadata {
                    cache: cache.to_owned(),
                    machine: machine.to_owned(),
                    store_path: info.store_path.clone(),
                    nar_sha256: info.nar_sha256.to_vec(),
                    nar_size: info.nar_size,
                    file_sha256: compressed.file_sha256.to_vec(),
                    file_size: compressed.file_size,
                    compression: Some(zstd_input()),
                    references: info.references.clone(),
                    signature: signature.to_owned(),
                };
                let first = crate::proto::UploadMachineNarRequest {
                    payload: Some(crate::proto::upload_machine_nar_request::Payload::Metadata(
                        metadata,
                    )),
                };
                let chunk = |bytes| crate::proto::UploadMachineNarRequest {
                    payload: Some(crate::proto::upload_machine_nar_request::Payload::Chunk(bytes)),
                };
                let mut client = client.clone();
                let response = stream_nar(
                    first,
                    chunk,
                    info,
                    compressed,
                    timeout,
                    shutdown,
                    async move |request| client.upload_machine_nar(request).await,
                )
                .await?;
                let uploaded = match response.outcome {
                    Some(crate::proto::upload_machine_nar_response::Outcome::Created(())) => {
                        Uploaded::Created
                    },
                    Some(crate::proto::upload_machine_nar_response::Outcome::AlreadyPresent(
                        (),
                    )) => Uploaded::AlreadyPresent,
                    None => return Err(without_outcome(info)),
                };
                Ok((uploaded, response.bytes_received))
            },
        }
    }
}

fn without_outcome(info: &LocalPathInfo) -> String {
    format!("{}: garimpo answered the upload without an outcome", info.store_path)
}

async fn stream_nar<M: Send + 'static, R>(
    first: M,
    chunk: fn(Vec<u8>) -> M,
    info: &LocalPathInfo,
    compressed: &CompressedNar,
    timeout: std::time::Duration,
    shutdown: &tokio_util::sync::CancellationToken,
    call: impl AsyncFnOnce(
        tonic::Request<ReceiverStream<M>>,
    ) -> Result<tonic::Response<R>, tonic::Status>,
) -> Result<R, String> {
    assert!(compressed.file_size > 0);
    assert!(compressed.file_size <= CACHE_NAR_BYTES_MAX);
    let file = tokio::fs::File::open(compressed.temp_file.path())
        .await
        .map_err(|error| format!("{}: opening compressed NAR: {error}", info.store_path))?;
    let (tx, receiver) = tokio::sync::mpsc::channel(UPLOAD_CHANNEL_BUFFER);
    let feeder = tokio::spawn(feed_nar(
        first,
        chunk,
        info.store_path.clone(),
        file,
        compressed.file_size,
        tx,
        shutdown.clone(),
    ));
    let mut request = tonic::Request::new(ReceiverStream { receiver });
    request.set_timeout(timeout);
    let outcome = tokio::select! {
        biased;
        () = shutdown.cancelled() => Err("cancelled by worker shutdown".to_owned()),
        response = call(request) => {
            response
                .map(tonic::Response::into_inner)
                .map_err(|status| format!("{}: upload: {status}", info.store_path))
        },
    };
    feeder.abort();
    drop(feeder.await);
    outcome
}

pub async fn push_closure(
    target: Target<'_>,
    invocation: &NixInvocation,
    env: &[(String, String)],
    tmp_dir: &std::path::Path,
    closure: &[LocalPathInfo],
    timeout: std::time::Duration,
    shutdown: &tokio_util::sync::CancellationToken,
) -> Result<PushSummary, String> {
    assert!(closure.len() <= CACHE_PUSH_CLOSURE_PATHS_MAX);
    let mut summary = PushSummary { closure_paths: closure.len(), ..PushSummary::default() };
    let deadline = tokio::time::Instant::now() + timeout;
    let mut missing_set = std::collections::BTreeSet::new();
    for batch in closure.chunks(QUERY_MISSING_PATHS_BATCH_MAX) {
        if shutdown.is_cancelled() {
            return Err("cancelled by worker shutdown".to_owned());
        }
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err("cache push deadline exceeded while asking for missing paths".to_owned());
        }
        let batch_paths: std::collections::BTreeSet<&str> =
            batch.iter().map(|entry| entry.store_path.as_str()).collect();
        let query = target.query_missing(
            batch.iter().map(|entry| entry.store_path.clone()).collect(),
            remaining.min(crate::agent::RPC_TIMEOUT),
        );
        let missing = tokio::select! {
            biased;
            () = shutdown.cancelled() => return Err("cancelled by worker shutdown".to_owned()),
            missing = query => missing?,
        };
        for path in missing {
            if batch_paths.contains(path.as_str()) {
                missing_set.insert(path);
            }
        }
    }

    summary.missing_paths = missing_set.len();
    if missing_set.is_empty() {
        return Ok(summary);
    }

    let upload_order = order_closure_dependencies_first(closure);
    for index in upload_order {
        let info = &closure[index];
        if !missing_set.contains(&info.store_path) {
            continue;
        }
        if shutdown.is_cancelled() {
            return Err("cancelled by worker shutdown".to_owned());
        }
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err("cache push deadline exceeded".to_owned());
        }

        let compressed = dump_and_compress(
            &invocation.nix_binary,
            invocation.store_uri.as_deref(),
            env,
            tmp_dir,
            info,
            deadline,
            shutdown,
        )
        .await?;

        let next_total_bytes = summary.bytes_uploaded.saturating_add(compressed.file_size);
        if next_total_bytes > CACHE_PUSH_BYTES_MAX {
            tracing::warn!(
                cache = target.cache(),
                bytes_uploaded = summary.bytes_uploaded,
                next_file_size = compressed.file_size,
                max_bytes = CACHE_PUSH_BYTES_MAX,
                "stopping cache push after reaching per-run byte cap"
            );
            break;
        }

        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err("cache push deadline exceeded".to_owned());
        }
        let (uploaded, bytes_received) = target
            .upload(info, &compressed, remaining.min(UPLOAD_SINGLE_NAR_TIMEOUT), shutdown)
            .await?;
        drop(compressed);

        match uploaded {
            Uploaded::Created => summary.uploaded += 1,
            Uploaded::AlreadyPresent => summary.already_present += 1,
        }
        summary.bytes_uploaded = summary.bytes_uploaded.saturating_add(bytes_received);
    }

    Ok(summary)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    pub outputs: Outputs,
    pub closure: Vec<LocalPathInfo>,
}

pub async fn find_built(
    source: &std::path::Path,
    command: &[String],
    env: &[(String, String)],
    nix_system: crate::NixSystem,
    limits: Limits,
    shutdown: &tokio_util::sync::CancellationToken,
) -> Result<Built, String> {
    let outputs =
        discover_output_paths(source, command, env, nix_system, limits.discovery, shutdown).await?;
    let closure = query_closure_info(
        &outputs.invocation,
        source,
        env,
        &outputs.roots,
        limits.path_info,
        shutdown,
    )
    .await?;
    Ok(Built { outputs, closure })
}

pub async fn push_job_outputs(
    target: Target<'_>,
    tmp_dir: &std::path::Path,
    env: &[(String, String)],
    built: Built,
    upstream_keys: UpstreamKeys,
    machines: crate::machines::Machines,
    logs: &crate::upload::Sender,
    shutdown: &tokio_util::sync::CancellationToken,
) -> Result<PushSummary, String> {
    let started = tokio::time::Instant::now();
    let cache = target.cache();
    let Built { outputs, closure } = built;
    if outputs.roots.is_empty() {
        tracing::debug!(cache, "no built Nix store outputs discovered to push");
        return Ok(PushSummary::default());
    }
    let closure_paths = closure.len();
    let (ours, upstream, from_machines) = tokio::task::spawn_blocking(move || {
        let (upstream, rest): (Vec<_>, Vec<_>) =
            closure.into_iter().partition(|info| upstream_keys.signed(info));
        let (from_machines, ours): (Vec<_>, Vec<_>) =
            rest.into_iter().partition(|info| machines.builder(info).is_some());
        (ours, upstream, from_machines)
    })
    .await
    .map_err(|error| format!("checking the signatures of the closure: {error}"))?;
    let upstream_bytes =
        upstream.iter().fold(0_u64, |total, info| total.saturating_add(info.nar_size));
    if !upstream.is_empty() {
        logs.system(&format!(
            "left {} of {closure_paths} closure paths ({upstream_bytes} bytes unpacked) to the \
             upstream caches that sign them",
            upstream.len(),
        ))
        .await;
    }
    if !from_machines.is_empty() {
        logs.system(&format!(
            "kept {} of {closure_paths} closure paths out of cache `{cache}`, because a machine \
             built them",
            from_machines.len(),
        ))
        .await;
    }
    let mut summary = push_closure(
        target,
        &outputs.invocation,
        env,
        tmp_dir,
        &ours,
        CACHE_PUSH_TOTAL_TIMEOUT,
        shutdown,
    )
    .await?;
    summary.root_paths = outputs.roots.len();
    summary.closure_paths = closure_paths;
    tracing::info!(
        cache,
        root_paths = summary.root_paths,
        closure_paths,
        upstream_paths = upstream.len(),
        upstream_bytes,
        machine_paths = from_machines.len(),
        missing_paths = summary.missing_paths,
        uploaded = summary.uploaded,
        already_present = summary.already_present,
        bytes_uploaded = summary.bytes_uploaded,
        elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        "finished pushing trusted build outputs to garimpo cache"
    );
    Ok(summary)
}

#[cfg(test)]
mod tests {
    #[test]
    fn extracts_nix_invocations_and_flags() {
        let to_vec = |items: &[&str]| -> Vec<String> {
            items.iter().map(|item| (*item).to_owned()).collect()
        };

        let check =
            crate::cache_push::extract_nix_invocation(&to_vec(&["nix", "flake", "check", "-L"]));
        assert_eq!(check.nix_binary, "nix");
        assert_eq!(check.store_uri, None);
        assert!(!check.impure);
        assert_eq!(
            check.kind,
            crate::cache_push::NixCommandKind::FlakeCheck {
                flake_ref: ".".to_owned(),
                all_systems: false,
                no_build: false,
            }
        );

        let check_store = crate::cache_push::extract_nix_invocation(&to_vec(&[
            "/usr/bin/nix",
            "--extra-experimental-features",
            "nix-command flakes",
            "--store",
            "local?root=/tmp/store",
            "--system",
            "aarch64-linux",
            "flake",
            "check",
            "--impure",
            "--all-systems",
            "path:/repo",
        ]));
        assert_eq!(check_store.nix_binary, "/usr/bin/nix");
        assert_eq!(check_store.store_uri.as_deref(), Some("local?root=/tmp/store"));
        assert_eq!(check_store.system_override.as_deref(), Some("aarch64-linux"));
        assert!(check_store.impure);
        assert_eq!(
            check_store.kind,
            crate::cache_push::NixCommandKind::FlakeCheck {
                flake_ref: "path:/repo".to_owned(),
                all_systems: true,
                no_build: false,
            }
        );

        let build = crate::cache_push::extract_nix_invocation(&to_vec(&[
            "nix",
            "build",
            "--no-link",
            "--option",
            "cores",
            "4",
            ".#pkg-a",
            ".#pkg-b",
        ]));
        assert_eq!(
            build.kind,
            crate::cache_push::NixCommandKind::Build {
                installables: vec![".#pkg-a".to_owned(), ".#pkg-b".to_owned()],
                out_link: None,
                no_link: true,
            }
        );

        let custom = crate::cache_push::extract_nix_invocation(&to_vec(&["sh", "-c", "echo hi"]));
        assert_eq!(custom.kind, crate::cache_push::NixCommandKind::Other);
    }

    #[test]
    fn parses_nix_sha256_and_path_info_json() {
        let sri = crate::cache_push::parse_nix_sha256(
            "sha256-2YjOZTu1MluoemW2sMy0G66cRByuESq6cFhoBwUjHUY=",
        )
        .unwrap();
        let hex = crate::cache_push::parse_nix_sha256(
            "sha256:d988ce653bb5325ba87a65b6b0ccb41bae9c441cae112aba7058680705231d46",
        )
        .unwrap();
        let nix32 = crate::cache_push::parse_nix_sha256(
            "sha256:0ihx4c2hfs2qf2x2l4df3i29rbhvnk6b1dk5gal5ncmm7djwx26r",
        )
        .unwrap();
        assert_eq!(sri, hex);
        assert_eq!(hex, nix32);
        assert!(crate::cache_push::parse_nix_sha256("md5:1234").is_err());

        let object_json = r#"{
          "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key": {
            "ca": "fixed:sha256:0fji0xbsfjakywwcnjihgjhq665qbfr3i2rvsjn9cgvva50br23w",
            "deriver": "/nix/store/a0vh50w9ip1s4z2ps7vdmpsh9jks6dpi-public.drv",
            "narHash": "sha256-1LFFAsSrmQ2+xUpkvrBAUOhZdiXB1VC/9NTG64W4DoE=",
            "narSize": 168,
            "references": [
              "/nix/store/qyfvmac9czhy8iw3iwyx12525y1xyck3-dep-b",
              "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-dep-a"
            ],
            "signatures": []
          }
        }"#;
        let parsed = crate::cache_push::parse_path_info_json(object_json.as_bytes()).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(
            parsed[0].deriver.as_deref(),
            Some("a0vh50w9ip1s4z2ps7vdmpsh9jks6dpi-public.drv")
        );
        assert_eq!(
            parsed[0].references,
            ["2al3w435kf5zd3b46yspkwg0vbkabcyb-dep-a", "qyfvmac9czhy8iw3iwyx12525y1xyck3-dep-b",]
        );
    }

    #[test]
    fn leaves_only_paths_with_a_valid_upstream_signature() {
        let json = r#"{
          "/nix/store/4r0d1hm8458zz59xrh22ga2p0nkwvbpy-libunistring-1.4.2": {
            "narHash": "sha256-wJI1qF5J46evpvQfpHHWCFJwGkjIRaQL3/u8n93rX6I=",
            "narSize": 2083096,
            "references": ["/nix/store/4r0d1hm8458zz59xrh22ga2p0nkwvbpy-libunistring-1.4.2"],
            "signatures": ["SIGNATURE"]
          }
        }"#;
        let signature = concat!(
            "cache.nixos.org-1:8+gSZ1D1G6LWik2PTPsdY9KH2rtddjxrxLpCXmJoiT9VTRclqm8uOflp",
            "JZasmjau8aD/nK47YONrcyuPpXWOAA==",
        );
        let keys = |texts: &[&str]| {
            let texts: Vec<String> = texts.iter().map(|text| (*text).to_owned()).collect();
            crate::cache_push::UpstreamKeys::parse(&texts)
        };
        let nixos = "cache.nixos.org-1:6NCHdD59X431o0gWypbMrAURkbJ16ZPMQFGspcDShjY=";
        let closure = |signature: &str| {
            let json = json.replace("SIGNATURE", signature);
            crate::cache_push::parse_path_info_json(json.as_bytes()).unwrap()
        };
        let left = |closure: &[crate::cache_push::LocalPathInfo],
                    keys: crate::cache_push::UpstreamKeys| {
            let signed = closure.iter().filter(|info| keys.signed(info));
            signed.fold((0, 0), |(count, bytes), info| (count + 1, bytes + info.nar_size))
        };
        let signed = closure(signature);
        assert_eq!(left(&signed, keys(&[nixos])), (1, 2_083_096));
        assert_eq!(left(&signed, keys(&["broken", nixos])), (1, 2_083_096));
        assert_eq!(left(&signed, keys(&[])), (0, 0));
        assert_eq!(left(&signed, keys(&[&nixos.replace("org-1", "org-2")])), (0, 0));
        assert_eq!(left(&closure(&signature.replace("8+gS", "8+gT")), keys(&[nixos])), (0, 0));
        assert_eq!(left(&closure("cache.nixos.org-1:forged"), keys(&[nixos])), (0, 0));

        let tampered = |change: fn(&mut crate::cache_push::LocalPathInfo)| {
            let mut closure = signed.clone();
            change(&mut closure[0]);
            left(&closure, keys(&[nixos]))
        };
        assert_eq!(tampered(|info| info.nar_sha256[0] ^= 1), (0, 0));
        assert_eq!(tampered(|info| info.nar_size += 1), (0, 0));
        assert_eq!(tampered(|info| info.references.clear()), (0, 0));
        assert_eq!(tampered(|info| info.store_path.push('3')), (0, 0));
    }

    fn make_writable(path: &std::path::Path) {
        use std::os::unix::fs::PermissionsExt as _;

        let Ok(meta) = std::fs::symlink_metadata(path) else {
            return;
        };
        if meta.file_type().is_symlink() {
            return;
        }
        let mut perms = meta.permissions();
        let mode = perms.mode();
        let next = if meta.is_dir() { mode | 0o700 } else { mode | 0o200 };
        if next != mode {
            perms.set_mode(next);
            drop(std::fs::set_permissions(path, perms));
        }
        if meta.is_dir()
            && let Ok(entries) = std::fs::read_dir(path)
        {
            for entry in entries.flatten() {
                make_writable(&entry.path());
            }
        }
    }

    #[tokio::test]
    async fn discovers_queries_closure_and_dumps_zstd_nar_from_real_nix_store() {
        use sha2::Digest as _;
        use std::io::Write as _;

        let root = std::env::temp_dir()
            .join(format!("garimpo-worker-cache-push-{}", uuid::Uuid::new_v4()));
        let store_root = root.join("store");
        let work_dir = root.join("src");
        let tmp_dir = root.join("tmp");
        let home_dir = root.join("home");
        let state_dir = root.join("nix-state");
        let log_dir = root.join("nix-log");
        let xdg_dir = root.join("xdg");
        for dir in [&store_root, &work_dir, &tmp_dir, &home_dir, &state_dir, &log_dir, &xdg_dir] {
            std::fs::create_dir_all(dir).unwrap();
        }

        let leaf_path = "/nix/store/11111111111111111111111111111111-worker-leaf";
        let root_path = "/nix/store/22222222222222222222222222222222-worker-root";
        let store_nix_dir = store_root.join("nix").join("store");
        let leaf_dir = store_nix_dir.join(leaf_path.strip_prefix("/nix/store/").unwrap());
        let root_dir = store_nix_dir.join(root_path.strip_prefix("/nix/store/").unwrap());
        std::fs::create_dir_all(&leaf_dir).unwrap();
        std::fs::create_dir_all(&root_dir).unwrap();
        std::fs::write(leaf_dir.join("leaf.txt"), b"worker leaf payload\n").unwrap();
        std::fs::write(root_dir.join("root.txt"), format!("depends on {leaf_path}\n")).unwrap();

        let runtime = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let env = vec![
            ("PATH".to_owned(), runtime.path),
            ("HOME".to_owned(), home_dir.to_string_lossy().into_owned()),
            ("NIX_STATE_DIR".to_owned(), state_dir.to_string_lossy().into_owned()),
            ("NIX_LOG_DIR".to_owned(), log_dir.to_string_lossy().into_owned()),
            ("XDG_CACHE_HOME".to_owned(), xdg_dir.to_string_lossy().into_owned()),
        ];

        let dump = |dir: &std::path::Path| -> (Vec<u8>, String) {
            let out = std::process::Command::new("nix-store")
                .args(["--dump", dir.to_str().unwrap()])
                .env_clear()
                .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "nix-store --dump: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let digest: [u8; 32] = sha2::Sha256::digest(&out.stdout).into();
            let mut hex = String::with_capacity(64);
            for byte in digest {
                use std::fmt::Write as _;
                write!(hex, "{byte:02x}").unwrap();
            }
            (out.stdout, hex)
        };
        let (leaf_nar, leaf_hex) = dump(&leaf_dir);
        let (root_nar, root_hex) = dump(&root_dir);

        let store_uri = format!("local?root={}", store_root.to_string_lossy());
        let reg = format!(
            "{leaf_path}\n{leaf_hex}\n{}\n\n0\n{root_path}\n{root_hex}\n{}\n\n1\n{leaf_path}\n",
            leaf_nar.len(),
            root_nar.len(),
        );
        let mut child = std::process::Command::new("nix-store")
            .args(["--store", &store_uri, "--register-validity", "--reregister", "--hash-given"])
            .env_clear()
            .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(reg.as_bytes()).unwrap();
        let reg_out = child.wait_with_output().unwrap();
        assert!(
            reg_out.status.success(),
            "register-validity: {}",
            String::from_utf8_lossy(&reg_out.stderr)
        );

        std::os::unix::fs::symlink(root_path, work_dir.join("result")).unwrap();
        let shutdown = tokio_util::sync::CancellationToken::new();
        let command = vec![
            "nix".to_owned(),
            "build".to_owned(),
            "--store".to_owned(),
            store_uri.clone(),
            ".#default".to_owned(),
        ];
        let limits = crate::cache_push::Limits::JOB;
        let crate::cache_push::Outputs { invocation, roots, absent } =
            crate::cache_push::discover_output_paths(
                &work_dir,
                &command,
                &env,
                crate::NixSystem::X86_64Linux,
                limits.discovery,
                &shutdown,
            )
            .await
            .unwrap();
        assert_eq!(roots, vec![root_path]);
        assert_eq!(absent, Vec::<String>::new());

        let closure = crate::cache_push::query_closure_info(
            &invocation,
            &work_dir,
            &env,
            &roots,
            limits.path_info,
            &shutdown,
        )
        .await
        .unwrap();
        assert_eq!(closure.len(), 2);
        assert_eq!(closure[0].store_path, leaf_path);
        assert_eq!(closure[0].references, Vec::<String>::new());
        assert_eq!(closure[1].store_path, root_path);
        assert_eq!(closure[1].references, vec!["11111111111111111111111111111111-worker-leaf"]);

        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
        let compressed = crate::cache_push::dump_and_compress(
            &invocation.nix_binary,
            invocation.store_uri.as_deref(),
            &env,
            &tmp_dir,
            &closure[1],
            deadline,
            &shutdown,
        )
        .await
        .unwrap();
        let temp_path = compressed.temp_file.path().to_path_buf();
        let zst_bytes = std::fs::read(&temp_path).unwrap();
        assert_eq!(u64::try_from(zst_bytes.len()).unwrap(), compressed.file_size);
        let zst_digest: [u8; 32] = sha2::Sha256::digest(&zst_bytes).into();
        assert_eq!(zst_digest, compressed.file_sha256);
        let decoded = zstd::stream::decode_all(zst_bytes.as_slice()).unwrap();
        assert_eq!(decoded, root_nar);
        drop(compressed);
        assert!(!temp_path.exists());

        let cancelled = tokio_util::sync::CancellationToken::new();
        cancelled.cancel();
        let cancelled_res = crate::cache_push::dump_and_compress(
            &invocation.nix_binary,
            invocation.store_uri.as_deref(),
            &env,
            &tmp_dir,
            &closure[1],
            deadline,
            &cancelled,
        )
        .await;
        assert!(cancelled_res.is_err());
        assert_eq!(std::fs::read_dir(&tmp_dir).unwrap().count(), 0);

        make_writable(&root);
        drop(std::fs::remove_dir_all(&root));
    }

    #[test]
    fn orders_closure_dependencies_before_dependents_including_self_refs_and_cycles() {
        let make = |path: &str, refs: &[&str]| crate::cache_push::LocalPathInfo {
            store_path: path.to_owned(),
            nar_sha256: [1_u8; 32],
            nar_size: 16,
            references: refs.iter().map(|item| (*item).to_owned()).collect(),
            deriver: None,
            signatures: Vec::new(),
            ca: None,
        };
        let root_base = "00000000000000000000000000000000-root";
        let mid_base = "mmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmm-mid";
        let leaf_base = "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz-leaf";
        let closure = vec![
            make(&format!("/nix/store/{root_base}"), &[root_base, mid_base, leaf_base]),
            make(&format!("/nix/store/{mid_base}"), &[leaf_base]),
            make(&format!("/nix/store/{leaf_base}"), &[leaf_base]),
        ];
        let order = crate::cache_push::order_closure_dependencies_first(&closure);
        assert_eq!(order, vec![2, 1, 0]);

        let cyc_a = "11111111111111111111111111111111-a";
        let cyc_b = "22222222222222222222222222222222-b";
        let cyclic = vec![
            make(&format!("/nix/store/{cyc_a}"), &[cyc_b]),
            make(&format!("/nix/store/{cyc_b}"), &[cyc_a]),
        ];
        let cyc_order = crate::cache_push::order_closure_dependencies_first(&cyclic);
        assert_eq!(cyc_order, vec![0, 1]);
    }

    #[test]
    fn collects_multi_output_custom_out_link_symlinks() {
        let root =
            std::env::temp_dir().join(format!("garimpo-worker-outlink-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let out_path = "/nix/store/11111111111111111111111111111111-pkg-out";
        let dev_path = "/nix/store/22222222222222222222222222222222-pkg-dev";
        std::os::unix::fs::symlink(out_path, root.join("custom")).unwrap();
        std::os::unix::fs::symlink(dev_path, root.join("custom-dev")).unwrap();

        let found = crate::cache_push::collect_result_symlinks(&root, Some("custom"));
        assert_eq!(found, vec![out_path, dev_path]);

        drop(std::fs::remove_dir_all(&root));
    }
}
