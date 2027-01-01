const SIGNING_SEED: [u8; 32] = [0x42; 32];
const NARINFO_LINES_MAX: usize = 128;
const RAW_SIGS_COLLECT_MAX: usize = database::types::nix_cache::NIX_SIGNATURES_COUNT_MAX + 2;

const _: () = assert!(NARINFO_LINES_MAX > 0);
const _: () = assert!(RAW_SIGS_COLLECT_MAX > database::types::nix_cache::NIX_SIGNATURES_COUNT_MAX);

struct SigningFixture {
    cache_name: database::types::nix_cache::NixCacheName,
    signing_key: ed25519_dalek::SigningKey,
    pub_text: String,
}

fn signing_fixture() -> &'static SigningFixture {
    static FIXTURE: std::sync::OnceLock<SigningFixture> = std::sync::OnceLock::new();
    FIXTURE.get_or_init(|| {
        let cache_name = database::types::nix_cache::NixCacheName::parse("garimpo")
            .unwrap_or_else(|error| unreachable!("garimpo is a valid cache name: {error}"));
        let signing_key = ed25519_dalek::SigningKey::from_bytes(&SIGNING_SEED);
        let public_key = database::types::nix_cache::Ed25519PublicKey::from_bytes(
            signing_key.verifying_key().to_bytes(),
        );
        let pub_text = features::nix_cache::format_public_key(&cache_name, &public_key);
        SigningFixture { cache_name, signing_key, pub_text }
    })
}

#[derive(Debug, arbitrary::Arbitrary)]
enum Input<'text> {
    HttpPath(&'text str),
    Narinfo(&'text str),
    Hashes {
        raw: &'text str,
        public_key: &'text str,
        fingerprint: &'text str,
        signature: &'text str,
    },
}

fn check_http_path(path: &str) {
    let trimmed = path.split_once('?').map_or(path, |(head, _)| head);
    let Some(rest) = trimmed.strip_prefix("/cache/") else {
        return;
    };
    let Some((raw_name, tail)) = rest.split_once('/') else {
        return;
    };
    let Ok(cache_name) = database::types::nix_cache::NixCacheName::parse(raw_name) else {
        return;
    };
    assert_eq!(cache_name.as_str(), raw_name);
    assert!(cache_name.len() <= database::types::nix_cache::NIX_CACHE_NAME_SIZE_MAX);

    if tail == "nix-cache-info" {
        return;
    }
    if let Some(nar_file) = tail.strip_prefix("nar/") {
        if let Some(raw_hash) = nar_file.strip_suffix(".nar.zst")
            && let Ok(digest) = database::types::nix_cache::decode_nixbase32_sha256(raw_hash)
        {
            assert_eq!(database::types::nix_cache::encode_nixbase32_sha256(&digest), raw_hash);
        }
        return;
    }
    if let Some(raw_hash) = tail.strip_suffix(".narinfo")
        && let Ok(store_hash) = database::types::nix_cache::NixStoreHash::parse(raw_hash)
    {
        assert_eq!(store_hash.as_str(), raw_hash);
        assert_eq!(store_hash.len(), database::types::nix_cache::NIX_STORE_HASH_LEN);
    }
}

fn check_narinfo(text: &str) {
    let mut store_path: Option<database::types::nix_cache::NixStorePath> = None;
    let mut nar_sha256: Option<database::types::Sha256Digest> = None;
    let mut nar_size: Option<database::types::PositiveBigint> = None;
    let mut references = database::types::nix_cache::NixReferences::empty();
    let mut raw_sigs: Vec<String> = Vec::new();

    for line in text.lines().take(NARINFO_LINES_MAX) {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "StorePath" => {
                if let Ok(parsed) = database::types::nix_cache::NixStorePath::parse(value) {
                    assert_eq!(
                        format!(
                            "{}{}",
                            database::types::nix_cache::NIX_STORE_PREFIX,
                            parsed.basename()
                        ),
                        parsed.as_str()
                    );
                    assert!(parsed.basename().starts_with(parsed.store_hash().as_str()));
                    store_path = Some(parsed);
                }
            },
            "URL" => {
                if let Some(file) = value.strip_prefix("nar/")
                    && let Some(raw_hash) = file.strip_suffix(".nar.zst")
                    && let Ok(digest) =
                        database::types::nix_cache::decode_nixbase32_sha256(raw_hash)
                {
                    assert_eq!(
                        database::types::nix_cache::encode_nixbase32_sha256(&digest),
                        raw_hash
                    );
                }
            },
            "FileHash" => {
                if let Ok(digest) = features::nix_cache::parse_nix_sha256(value) {
                    let b32 = database::types::nix_cache::encode_nixbase32_sha256(&digest);
                    assert_eq!(
                        features::nix_cache::parse_nix_sha256(&format!("sha256:{b32}")),
                        Ok(digest)
                    );
                }
            },
            "NarHash" => {
                if let Ok(digest) = features::nix_cache::parse_nix_sha256(value) {
                    let hex = database::types::nix_cache::encode_hex_sha256(&digest);
                    assert_eq!(
                        features::nix_cache::parse_nix_sha256(&format!("sha256:{hex}")),
                        Ok(digest)
                    );
                    nar_sha256 = Some(digest);
                }
            },
            "NarSize" => {
                if let Ok(size) = value.parse::<i64>()
                    && let Ok(positive) = database::types::PositiveBigint::try_from(size)
                {
                    nar_size = Some(positive);
                }
            },
            "References" => {
                let items: Vec<String> = value
                    .split_whitespace()
                    .take(database::types::nix_cache::NIX_REFERENCES_COUNT_MAX + 1)
                    .map(str::to_owned)
                    .collect();
                let items_len = items.len();
                let parsed = database::types::nix_cache::NixReferences::parse_and_sort(items);
                if items_len > database::types::nix_cache::NIX_REFERENCES_COUNT_MAX {
                    assert!(parsed.is_err());
                } else if let Ok(parsed) = parsed {
                    assert!(parsed.as_slice().len() <= items_len);
                    assert!(parsed.as_slice().windows(2).all(|pair| pair[0] < pair[1]));
                    references = parsed;
                }
            },
            "Deriver" => {
                if let Ok(deriver) =
                    database::types::nix_cache::NixDeriverName::from_store_path_or_basename(value)
                {
                    assert!(deriver.as_str().as_bytes().ends_with(b".drv"));
                }
            },
            "Sig" => {
                if raw_sigs.len() < RAW_SIGS_COLLECT_MAX {
                    raw_sigs.push(value.to_owned());
                }
            },
            "CA" => {
                if let Ok(ca) = database::types::nix_cache::NixCa::parse(value) {
                    assert!(ca.as_str().len() <= database::types::nix_cache::NIX_CA_SIZE_MAX);
                }
            },
            _ => {},
        }
    }

    if let (Some(store_path), Some(nar_sha256), Some(nar_size)) = (store_path, nar_sha256, nar_size)
    {
        let fixture = signing_fixture();
        let fingerprint = features::nix_cache::narinfo_fingerprint(
            &store_path,
            &nar_sha256,
            nar_size,
            &references,
        );
        let sig_text = features::nix_cache::sign_fingerprint(
            &fixture.cache_name,
            &fixture.signing_key,
            &fingerprint,
        );
        assert_eq!(
            features::nix_cache::verify_nix_signature(&fixture.pub_text, &fingerprint, &sig_text),
            Ok(())
        );
        let tampered_fingerprint = format!("{fingerprint}x");
        assert!(
            features::nix_cache::verify_nix_signature(
                &fixture.pub_text,
                &tampered_fingerprint,
                &sig_text,
            )
            .is_err()
        );
        for untrusted_sig in &raw_sigs {
            let outcome = features::nix_cache::verify_nix_signature(
                &fixture.pub_text,
                &fingerprint,
                untrusted_sig,
            );
            std::hint::black_box(&outcome);
        }
    }

    let raw_sigs_len = raw_sigs.len();
    let parsed_sigs = database::types::nix_cache::NixSignatures::parse(raw_sigs);
    if raw_sigs_len > database::types::nix_cache::NIX_SIGNATURES_COUNT_MAX {
        assert!(parsed_sigs.is_err());
    } else if let Ok(sigs) = parsed_sigs {
        assert!(sigs.as_slice().len() <= database::types::nix_cache::NIX_SIGNATURES_COUNT_MAX);
        assert!(sigs.as_slice().len() <= raw_sigs_len);
    }
}

fn check_hashes(raw: &str, public_key: &str, fingerprint: &str, signature: &str) {
    if let Ok(digest) = database::types::nix_cache::decode_nixbase32_sha256(raw) {
        assert_eq!(database::types::nix_cache::encode_nixbase32_sha256(&digest), raw);
    }
    if let Ok(digest) = database::types::nix_cache::decode_hex_sha256(raw) {
        assert_eq!(
            database::types::nix_cache::encode_hex_sha256(&digest),
            raw.to_ascii_lowercase()
        );
    }
    if let Ok(digest) = features::nix_cache::parse_nix_sha256(raw) {
        let b32 = database::types::nix_cache::encode_nixbase32_sha256(&digest);
        assert_eq!(database::types::nix_cache::decode_nixbase32_sha256(&b32), Ok(digest));
    }
    if let Ok(name) = database::types::nix_cache::NixCacheName::parse(raw) {
        assert_eq!(name.as_str(), raw);
        assert!(name.len() <= database::types::nix_cache::NIX_CACHE_NAME_SIZE_MAX);
    }
    if let Ok(hash) = database::types::nix_cache::NixStoreHash::parse(raw) {
        assert_eq!(hash.as_str(), raw);
        assert_eq!(hash.len(), database::types::nix_cache::NIX_STORE_HASH_LEN);
    }
    if let Ok(path) = database::types::nix_cache::NixStorePath::parse(raw) {
        assert!(path.as_str().starts_with(database::types::nix_cache::NIX_STORE_PREFIX));
        assert!(path.len() <= database::types::nix_cache::NIX_STORE_PATH_SIZE_MAX);
    }
    if let Ok(basename) =
        database::types::nix_cache::NixStoreBasename::from_store_path_or_basename(raw)
    {
        assert!(basename.len() <= database::types::nix_cache::NIX_STORE_BASENAME_SIZE_MAX);
        assert!(basename.len() > database::types::nix_cache::NIX_STORE_HASH_LEN);
    }
    if let Ok(deriver) =
        database::types::nix_cache::NixDeriverName::from_store_path_or_basename(raw)
    {
        assert!(deriver.as_str().as_bytes().ends_with(b".drv"));
        assert!(deriver.len() <= database::types::nix_cache::NIX_DERIVER_NAME_SIZE_MAX);
    }
    if let Ok(sig) = database::types::nix_cache::NixSignature::parse(raw) {
        assert_eq!(sig.as_str(), raw);
        assert!(sig.as_str().len() <= database::types::nix_cache::NIX_SIGNATURE_SIZE_MAX);
    }
    if let Ok(ca) = database::types::nix_cache::NixCa::parse(raw) {
        assert_eq!(ca.as_str(), raw);
        assert!(ca.as_str().len() <= database::types::nix_cache::NIX_CA_SIZE_MAX);
    }
    let verified = features::nix_cache::verify_nix_signature(public_key, fingerprint, signature);
    std::hint::black_box(&verified);
}

fn check_path_info_json(data: &[u8]) {
    if let Ok(entries) = nix_cache_core::parse_path_info_json(data) {
        assert!(entries.len() <= nix_cache_core::CLOSURE_PATHS_MAX);
        assert!(entries.windows(2).all(|pair| pair[0].store_path <= pair[1].store_path));
        for entry in &entries {
            assert!(nix_cache_core::is_store_path(&entry.store_path));
            assert!(entry.nar_size > 0);
            assert!(entry.nar_size <= nix_cache_core::CACHE_NAR_UNCOMPRESSED_BYTES_MAX);
            assert!(entry.references.len() <= nix_cache_core::NIX_REFERENCES_COUNT_MAX);
            assert!(entry.references.windows(2).all(|pair| pair[0] < pair[1]));
            assert!(entry.references.iter().all(|name| nix_cache_core::is_store_basename(name)));
            assert!(entry.deriver.as_deref().is_none_or(nix_cache_core::is_deriver_name));
            assert!(entry.signatures.len() <= nix_cache_core::NIX_SIGNATURES_COUNT_MAX);
            assert!(entry.signatures.iter().all(|text| nix_cache_core::is_signature_text(text)));
            assert!(entry.ca.as_deref().is_none_or(nix_cache_core::is_ca_text));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RawRoute<'data> {
    PathInfoJson,
    HttpPath(&'data str),
    Narinfo(&'data str),
    Arbitrary,
}

fn route_raw(data: &[u8]) -> RawRoute<'_> {
    let trimmed = data.trim_ascii_start();
    if matches!(trimmed.first(), Some(b'{' | b'[')) {
        return RawRoute::PathInfoJson;
    }
    let Ok(text) = std::str::from_utf8(data) else {
        return RawRoute::Arbitrary;
    };
    if text.starts_with("/cache/") {
        return RawRoute::HttpPath(text);
    }
    if text
        .as_bytes()
        .first()
        .is_some_and(|byte| byte.is_ascii_alphabetic() || byte.is_ascii_whitespace())
        && text.contains(':')
    {
        return RawRoute::Narinfo(text);
    }
    RawRoute::Arbitrary
}

pub fn run(data: &[u8]) {
    match route_raw(data) {
        RawRoute::PathInfoJson => check_path_info_json(data),
        RawRoute::HttpPath(path) => check_http_path(path),
        RawRoute::Narinfo(text) => check_narinfo(text),
        RawRoute::Arbitrary => check_arbitrary(data),
    }
}

fn arbitrary_input(data: &[u8]) -> arbitrary::Result<Input<'_>> {
    <Input<'_> as arbitrary::Arbitrary>::arbitrary_take_rest(arbitrary::Unstructured::new(data))
}

fn check_arbitrary(data: &[u8]) {
    let Ok(input) = arbitrary_input(data) else {
        return;
    };
    match input {
        Input::HttpPath(path) => check_http_path(path),
        Input::Narinfo(text) => check_narinfo(text),
        Input::Hashes { raw, public_key, fingerprint, signature } => {
            check_hashes(raw, public_key, fingerprint, signature);
        },
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn routes_raw_inputs_to_a_single_parser_and_falls_back_to_arbitrary() {
        assert_eq!(super::route_raw(b"  [{\"path\":\"x\"}]"), super::RawRoute::PathInfoJson);
        assert_eq!(super::route_raw(b"{\"k\":{}}"), super::RawRoute::PathInfoJson);
        assert_eq!(
            super::route_raw(b"/cache/main/nix-cache-info"),
            super::RawRoute::HttpPath("/cache/main/nix-cache-info")
        );
        assert_eq!(
            super::route_raw(b"StorePath: /nix/store/abc"),
            super::RawRoute::Narinfo("StorePath: /nix/store/abc")
        );
        assert_eq!(super::route_raw(&[0xff, 0xfe, 0x02]), super::RawRoute::Arbitrary);
        assert_eq!(super::route_raw(b"\x02garimpo:key"), super::RawRoute::Arbitrary);

        super::run(b"[]");
        super::run(b"/cache/main/nix-cache-info");
        super::run(b"StorePath: /nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key\n");
    }

    #[test]
    fn nixbase32_seed_decodes_the_hash_and_signature_fields() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("corpus/nix_cache_path/arbitrary_hashes_nixbase32");
        let data = std::fs::read(path).unwrap();
        let super::Input::Hashes { raw, public_key, fingerprint, signature } =
            super::arbitrary_input(&data).unwrap()
        else {
            panic!("expected a hash input");
        };
        assert_eq!(raw, format!("sha256:{}", "0".repeat(52)));
        assert!(features::nix_cache::parse_nix_sha256(raw).is_ok());
        assert!(public_key.starts_with("garimpo:"));
        assert!(fingerprint.starts_with("1;/nix/store/"));
        assert!(signature.starts_with("garimpo:"));
    }

    #[test]
    fn the_fallback_still_reaches_the_hash_checks() {
        let fixture = super::signing_fixture();
        let fingerprint = "1;fingerprint";
        let signature = features::nix_cache::sign_fingerprint(
            &fixture.cache_name,
            &fixture.signing_key,
            fingerprint,
        );
        let raw = "sha256:0000000000000000000000000000000000000000000000000000";
        let fields = [raw, &fixture.pub_text, fingerprint];
        let mut data = vec![0xff; 4];
        for field in fields {
            data.extend_from_slice(field.as_bytes());
        }
        data.extend_from_slice(signature.as_bytes());
        for field in fields.iter().rev() {
            data.push(u8::try_from(field.len()).unwrap());
        }

        assert_eq!(super::route_raw(&data), super::RawRoute::Arbitrary);
        let input = super::arbitrary_input(&data).unwrap();
        let super::Input::Hashes {
            raw: decoded_raw,
            public_key,
            fingerprint: text,
            signature: sig,
        } = input
        else {
            panic!("{input:?}: a selector of 0xffffffff is the last variant");
        };
        assert_eq!(decoded_raw, raw);
        assert!(features::nix_cache::parse_nix_sha256(decoded_raw).is_ok());
        assert_eq!(features::nix_cache::verify_nix_signature(public_key, text, sig), Ok(()));
        super::run(&data);
    }
}
