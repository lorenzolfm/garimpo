const SIGNING_SEED: [u8; 32] = [0x42; 32];
const NARINFO_LINES_MAX: usize = 128;
const RAW_SIGS_COLLECT_MAX: usize = database::types::nix_cache::NIX_SIGNATURES_COUNT_MAX + 2;

const _: () = assert!(NARINFO_LINES_MAX > 0);
const _: () = assert!(RAW_SIGS_COLLECT_MAX > database::types::nix_cache::NIX_SIGNATURES_COUNT_MAX);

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
                let items: Vec<String> = value.split_whitespace().map(str::to_owned).collect();
                if let Ok(parsed) = database::types::nix_cache::NixReferences::parse_and_sort(items)
                {
                    assert!(
                        parsed.as_slice().len()
                            <= database::types::nix_cache::NIX_REFERENCES_COUNT_MAX
                    );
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

    let parsed_sigs = database::types::nix_cache::NixSignatures::parse(raw_sigs.clone());
    if raw_sigs.len() > database::types::nix_cache::NIX_SIGNATURES_COUNT_MAX {
        assert!(parsed_sigs.is_err());
    } else if let Ok(sigs) = parsed_sigs {
        assert!(sigs.as_slice().len() <= database::types::nix_cache::NIX_SIGNATURES_COUNT_MAX);
        assert!(sigs.as_slice().len() <= raw_sigs.len());
    }

    if let (Some(store_path), Some(nar_sha256), Some(nar_size)) = (store_path, nar_sha256, nar_size)
    {
        let fingerprint = features::nix_cache::narinfo_fingerprint(
            &store_path,
            &nar_sha256,
            nar_size,
            &references,
        );
        let cache_name = database::types::nix_cache::NixCacheName::parse("garimpo")
            .unwrap_or_else(|error| unreachable!("garimpo is a valid cache name: {error}"));
        let signing_key = ed25519_dalek::SigningKey::from_bytes(&SIGNING_SEED);
        let public_key = database::types::nix_cache::Ed25519PublicKey::from_bytes(
            signing_key.verifying_key().to_bytes(),
        );
        let pub_text = features::nix_cache::format_public_key(&cache_name, &public_key);
        let sig_text =
            features::nix_cache::sign_fingerprint(&cache_name, &signing_key, &fingerprint);
        assert_eq!(
            features::nix_cache::verify_nix_signature(&pub_text, &fingerprint, &sig_text),
            Ok(())
        );
        let tampered_fingerprint = format!("{fingerprint}x");
        assert!(
            features::nix_cache::verify_nix_signature(&pub_text, &tampered_fingerprint, &sig_text)
                .is_err()
        );
        for untrusted_sig in &raw_sigs {
            let outcome =
                features::nix_cache::verify_nix_signature(&pub_text, &fingerprint, untrusted_sig);
            std::hint::black_box(&outcome);
        }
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

pub fn run(data: &[u8]) {
    check_path_info_json(data);
    if let Ok(text) = std::str::from_utf8(data) {
        check_http_path(text);
        check_narinfo(text);
    }
    let Ok(input) = <Input<'_> as arbitrary::Arbitrary>::arbitrary_take_rest(
        arbitrary::Unstructured::new(data),
    ) else {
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
