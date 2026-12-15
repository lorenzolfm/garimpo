use base64::Engine as _;
use zeroize::Zeroize as _;

const PEM_BYTES_MAX: usize = 64 * 1024;
const JWT_ISSUED_AT_BACKDATE_SECS: i64 = 60;
const JWT_EXPIRY_SECS: i64 = 540;
const PKCS1_BEGIN: &str = "-----BEGIN RSA PRIVATE KEY-----";
const PKCS1_END: &str = "-----END RSA PRIVATE KEY-----";
const PKCS8_BEGIN: &str = "-----BEGIN PRIVATE KEY-----";
const PKCS8_END: &str = "-----END PRIVATE KEY-----";

const _: () = assert!(JWT_EXPIRY_SECS <= 600);
const _: () = assert!(JWT_ISSUED_AT_BACKDATE_SECS >= 0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JwtError {
    EmptyKey,
    KeyTooLarge { bytes: usize, max: usize },
    InvalidPem(String),
    InvalidKeyPair,
    ClockError,
    SignFailed,
}

impl std::fmt::Display for JwtError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyKey => formatter.write_str("GitHub App private key must not be empty"),
            Self::KeyTooLarge { bytes, max } => {
                write!(formatter, "GitHub App private key is {bytes} bytes, exceeding {max}")
            },
            Self::InvalidPem(reason) => {
                write!(formatter, "invalid GitHub App private key: {reason}")
            },
            Self::InvalidKeyPair => {
                formatter.write_str("GitHub App private key is not a valid RSA key pair")
            },
            Self::ClockError => formatter.write_str("system clock is before the Unix epoch"),
            Self::SignFailed => formatter.write_str("failed to sign GitHub App JWT with RS256"),
        }
    }
}

impl std::error::Error for JwtError {}

#[derive(Clone)]
pub struct AppPrivateKey {
    key_pair: std::sync::Arc<ring::rsa::KeyPair>,
}

impl std::fmt::Debug for AppPrivateKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("AppPrivateKey([REDACTED])")
    }
}

impl AppPrivateKey {
    pub fn parse_pem_or_base64(raw: &str) -> Result<Self, JwtError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(JwtError::EmptyKey);
        }
        if trimmed.len() > PEM_BYTES_MAX {
            return Err(JwtError::KeyTooLarge { bytes: trimmed.len(), max: PEM_BYTES_MAX });
        }
        let pem = if trimmed.contains("-----BEGIN ") {
            if trimmed.contains('\n') {
                zeroize::Zeroizing::new(trimmed.to_owned())
            } else {
                zeroize::Zeroizing::new(trimmed.replace("\\n", "\n"))
            }
        } else {
            let compact: zeroize::Zeroizing<String> = zeroize::Zeroizing::new(
                trimmed.chars().filter(|ch| !ch.is_ascii_whitespace()).collect(),
            );
            let mut decoded = zeroize::Zeroizing::new(
                base64::engine::general_purpose::STANDARD
                    .decode(compact.as_bytes())
                    .map_err(|_| JwtError::InvalidPem("not PEM or valid base64".to_owned()))?,
            );
            let raw_bytes = std::mem::take(&mut *decoded);
            let text = String::from_utf8(raw_bytes).map_err(|error| {
                let mut bytes = error.into_bytes();
                bytes.zeroize();
                JwtError::InvalidPem("base64 payload is not UTF-8".to_owned())
            })?;
            zeroize::Zeroizing::new(text)
        };
        Self::from_pem(&pem)
    }

    pub fn from_pem(pem: &str) -> Result<Self, JwtError> {
        let (is_pkcs8, der) = if let Some(der) = extract_pem_block(pem, PKCS1_BEGIN, PKCS1_END)? {
            (false, der)
        } else if let Some(der) = extract_pem_block(pem, PKCS8_BEGIN, PKCS8_END)? {
            (true, der)
        } else {
            return Err(JwtError::InvalidPem(
                "expected PKCS#1 (RSA PRIVATE KEY) or PKCS#8 (PRIVATE KEY) PEM block".to_owned(),
            ));
        };
        let key_pair = if is_pkcs8 {
            ring::rsa::KeyPair::from_pkcs8(der.as_slice())
        } else {
            ring::rsa::KeyPair::from_der(der.as_slice())
        }
        .map_err(|_| JwtError::InvalidKeyPair)?;
        Ok(Self { key_pair: std::sync::Arc::new(key_pair) })
    }

    pub fn sign_jwt(
        &self,
        app_id: database::types::PositiveBigint,
        now_unix: i64,
    ) -> Result<zeroize::Zeroizing<String>, JwtError> {
        let header = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(br#"{"alg":"RS256","typ":"JWT"}"#);
        let claims = serde_json::json!({
            "iat": now_unix.saturating_sub(JWT_ISSUED_AT_BACKDATE_SECS),
            "exp": now_unix.saturating_add(JWT_EXPIRY_SECS),
            "iss": (*app_id).to_string(),
        });
        let claims_bytes = serde_json::to_vec(&claims)
            .unwrap_or_else(|error| unreachable!("JWT claims JSON serialization failed: {error}"));
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(claims_bytes);
        let signing_input = format!("{header}.{payload}");
        let mut signature =
            zeroize::Zeroizing::new(vec![0_u8; self.key_pair.public().modulus_len()]);
        let rng = ring::rand::SystemRandom::new();
        self.key_pair
            .sign(
                &ring::signature::RSA_PKCS1_SHA256,
                &rng,
                signing_input.as_bytes(),
                signature.as_mut_slice(),
            )
            .map_err(|_| JwtError::SignFailed)?;
        let encoded_sig = zeroize::Zeroizing::new(
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(signature.as_slice()),
        );
        Ok(zeroize::Zeroizing::new(format!("{signing_input}.{}", encoded_sig.as_str())))
    }

    pub fn sign_jwt_now(
        &self,
        app_id: database::types::PositiveBigint,
    ) -> Result<zeroize::Zeroizing<String>, JwtError> {
        self.sign_jwt(app_id, now_unix_seconds()?)
    }
}

impl std::str::FromStr for AppPrivateKey {
    type Err = JwtError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        Self::parse_pem_or_base64(raw)
    }
}

fn extract_pem_block(
    pem: &str,
    begin_marker: &str,
    end_marker: &str,
) -> Result<Option<zeroize::Zeroizing<Vec<u8>>>, JwtError> {
    let Some(after_begin) = pem.split_once(begin_marker).map(|(_, rest)| rest) else {
        return Ok(None);
    };
    let Some((body, _)) = after_begin.split_once(end_marker) else {
        return Err(JwtError::InvalidPem(format!("missing {end_marker} footer")));
    };
    let compact: zeroize::Zeroizing<String> =
        zeroize::Zeroizing::new(body.chars().filter(|ch| !ch.is_ascii_whitespace()).collect());
    if compact.is_empty() {
        return Err(JwtError::InvalidPem("empty PEM body".to_owned()));
    }
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(compact.as_bytes())
        .map_err(|_| JwtError::InvalidPem("invalid base64 inside PEM block".to_owned()))?;
    Ok(Some(zeroize::Zeroizing::new(decoded)))
}

#[expect(
    clippy::disallowed_methods,
    reason = "GitHub App JWT iat and exp claims require wall-clock UTC time"
)]
fn now_unix_seconds() -> Result<i64, JwtError> {
    let since_epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| JwtError::ClockError)?;
    i64::try_from(since_epoch.as_secs()).map_err(|_| JwtError::ClockError)
}

#[cfg(test)]
pub(crate) mod tests {
    use base64::Engine as _;

    const TEST_PKCS1_BODY: &str = concat!(
        "MIIEowIBAAKCAQEAsLlVmiqtgAiSOIzJwUXwnNgXTW7g9ylwlWY9cif/Iws20EJ5",
        "6uYBxto4b1eq6VjHeb/OHVyk3Aq/LkOqC3zVJ0IvRTIK2xAU4o6OhAoSY1nb0wdd",
        "kIox2uPp3Zji9WnfuZ6Qr7zsCEKAEvLOE2KMcvp+865SCk/UBC1KjFbgnRDOM5yF",
        "DAFIIh3Qlg3MwajY5iq+VDFHblDcZXCocbmQFk1Q138tpPYYDN5srXYpzBp+r4TH",
        "qDyL9iihactCn4I0wgSDWCSZpYMpbXO/6CwqubPwIBoHZneKbqdwgm/z4KvSnjN3",
        "fXUip0aR2hncJ6Sq2Miz+eY/EkjqQG7InzYNBwIDAQABAoIBABf0x7niVyqn/spT",
        "q3XbuUZJtL72bOCUaYKXHXVAHsHtXzzUBhrlmxANvOC7DZwcQM4sRhCM4nxBqLDo",
        "00BDZ9GukyHaKsaPY4VitccIZn25TKdKtFBHq4J0qtszQnDqLT3IVOy9u3FTMnFf",
        "ILhX/5oGgvcdhlmHgMIgMZ7cmA4yYwz7oa0ogXjtbFYp/edh5kEqcai7pNt8h/M4",
        "ZmOu0bnwf5ucHxtK5WvkywZzh63bru3M0+XNuJ2tkLb96zvTkqcAqylX3cQu6g3O",
        "ztClFMcZJoxOD5S4qIpzJ72P4ahwMklS3xKnUQngC2LQksP/ubznaEI+dYTBlyLh",
        "2sQ7KsECgYEA6wz35Qo9S4nbezstJT+GR7MVWRccF4MPPQElwbSAnP/dJnx7XuCX",
        "gQ+62ark0ZPnFINkc9MtXxZD1xO+BgFbZBHnFhCPQFPVioAhWOqp64OA/H3ZRsOn",
        "7yIgPLqzUq2bzvarq9ygtQc4LbDxUcajtzbv3BaqAtIpeRY22YLc7w8CgYEAwHmO",
        "L/K37Gqlie1Pa6WkTn0thPWyedPu4TbeZF+1gjkRfVeQlM50eCITH2wwzska9Mqe",
        "1ncSrcGhwN5VGNX5Nve2jLBFRDl0CjdpUl+3V6RzViReJd9RPdiU+IOghyQGXnAr",
        "sERR1/qfPbIXqqLc0v6Z4EEYvbbBKOGS8dEkAokCgYAh7qRWz0yb/BHQT3Gr/+it",
        "rx+01c47YrMvdlvyA9HRWGqfpLbWsouMmS27QJ151+UzI+i7g8/3+yneAb6b9VQx",
        "NRhsKgXUHoYkUWz+/hl7o2dai/xy58n1jrKisb0zgVaN4TRVQit9Fsa4aePcj1WR",
        "HIAyAJ+Yeqh8D4XpjqfAZwKBgQCR55NxpXznKrDyLYLXB2nWVe37rITu9UlQUFel",
        "nyfo33nymj5vj1Ga/7mfSFR3bNuSVUazLPBr5yzHF8NKYGna0U0AuV7IqQTd+cNN",
        "PmGtfmwwEMGN1Aux5kyHVsCJsTViwYVcyW2BW+r6ydZG886R446iALbQmYkzhEvw",
        "I6o4gQKBgH6mGwLYH0ri8WNrOwlGp1yZKR1Yh49nDcWbgB3vWeqHgpnqm0d2Tme9",
        "gHMD4cnG+pdSSXpZHVLyuy2tIzPbtzotLfnB739WS+IH/kJvw/3sMSYtsA40q05t",
        "0XeOVQY63S8dsNCZuRLu5H6f1AquwhM+Ht62I2QyPsaLvSQVFPK4",
    );

    const TEST_PKCS8_BODY: &str = concat!(
        "MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQCwuVWaKq2ACJI4",
        "jMnBRfCc2BdNbuD3KXCVZj1yJ/8jCzbQQnnq5gHG2jhvV6rpWMd5v84dXKTcCr8u",
        "Q6oLfNUnQi9FMgrbEBTijo6EChJjWdvTB12QijHa4+ndmOL1ad+5npCvvOwIQoAS",
        "8s4TYoxy+n7zrlIKT9QELUqMVuCdEM4znIUMAUgiHdCWDczBqNjmKr5UMUduUNxl",
        "cKhxuZAWTVDXfy2k9hgM3mytdinMGn6vhMeoPIv2KKFpy0KfgjTCBINYJJmlgylt",
        "c7/oLCq5s/AgGgdmd4pup3CCb/Pgq9KeM3d9dSKnRpHaGdwnpKrYyLP55j8SSOpA",
        "bsifNg0HAgMBAAECggEAF/THueJXKqf+ylOrddu5Rkm0vvZs4JRpgpcddUAewe1f",
        "PNQGGuWbEA284LsNnBxAzixGEIzifEGosOjTQENn0a6TIdoqxo9jhWK1xwhmfblM",
        "p0q0UEergnSq2zNCcOotPchU7L27cVMycV8guFf/mgaC9x2GWYeAwiAxntyYDjJj",
        "DPuhrSiBeO1sVin952HmQSpxqLuk23yH8zhmY67RufB/m5wfG0rla+TLBnOHrduu",
        "7czT5c24na2Qtv3rO9OSpwCrKVfdxC7qDc7O0KUUxxkmjE4PlLioinMnvY/hqHAy",
        "SVLfEqdRCeALYtCSw/+5vOdoQj51hMGXIuHaxDsqwQKBgQDrDPflCj1Lidt7Oy0l",
        "P4ZHsxVZFxwXgw89ASXBtICc/90mfHte4JeBD7rZquTRk+cUg2Rz0y1fFkPXE74G",
        "AVtkEecWEI9AU9WKgCFY6qnrg4D8fdlGw6fvIiA8urNSrZvO9qur3KC1BzgtsPFR",
        "xqO3Nu/cFqoC0il5FjbZgtzvDwKBgQDAeY4v8rfsaqWJ7U9rpaROfS2E9bJ50+7h",
        "Nt5kX7WCORF9V5CUznR4IhMfbDDOyRr0yp7WdxKtwaHA3lUY1fk297aMsEVEOXQK",
        "N2lSX7dXpHNWJF4l31E92JT4g6CHJAZecCuwRFHX+p89sheqotzS/pngQRi9tsEo",
        "4ZLx0SQCiQKBgCHupFbPTJv8EdBPcav/6K2vH7TVzjtisy92W/ID0dFYap+kttay",
        "i4yZLbtAnXnX5TMj6LuDz/f7Kd4Bvpv1VDE1GGwqBdQehiRRbP7+GXujZ1qL/HLn",
        "yfWOsqKxvTOBVo3hNFVCK30Wxrhp49yPVZEcgDIAn5h6qHwPhemOp8BnAoGBAJHn",
        "k3GlfOcqsPItgtcHadZV7fushO71SVBQV6WfJ+jfefKaPm+PUZr/uZ9IVHds25JV",
        "RrMs8GvnLMcXw0pgadrRTQC5XsipBN35w00+Ya1+bDAQwY3UC7HmTIdWwImxNWLB",
        "hVzJbYFb6vrJ1kbzzpHjjqIAttCZiTOES/AjqjiBAoGAfqYbAtgfSuLxY2s7CUan",
        "XJkpHViHj2cNxZuAHe9Z6oeCmeqbR3ZOZ72AcwPhycb6l1JJelkdUvK7La0jM9u3",
        "Oi0t+cHvf1ZL4gf+Qm/D/ewxJi2wDjSrTm3Rd45VBjrdLx2w0Jm5Eu7kfp/UCq7C",
        "Ez4e3rYjZDI+xou9JBUU8rg=",
    );

    const TEST_PUB_PKCS1_DER_B64: &str = concat!(
        "MIIBCgKCAQEAsLlVmiqtgAiSOIzJwUXwnNgXTW7g9ylwlWY9cif/Iws20EJ56uYB",
        "xto4b1eq6VjHeb/OHVyk3Aq/LkOqC3zVJ0IvRTIK2xAU4o6OhAoSY1nb0wddkIox",
        "2uPp3Zji9WnfuZ6Qr7zsCEKAEvLOE2KMcvp+865SCk/UBC1KjFbgnRDOM5yFDAFI",
        "Ih3Qlg3MwajY5iq+VDFHblDcZXCocbmQFk1Q138tpPYYDN5srXYpzBp+r4THqDyL",
        "9iihactCn4I0wgSDWCSZpYMpbXO/6CwqubPwIBoHZneKbqdwgm/z4KvSnjN3fXUi",
        "p0aR2hncJ6Sq2Miz+eY/EkjqQG7InzYNBwIDAQAB",
    );

    pub(crate) fn test_private_key() -> crate::github::jwt::AppPrivateKey {
        let raw = pem("RSA PRIVATE KEY", TEST_PKCS1_BODY);
        crate::github::jwt::AppPrivateKey::from_pem(&raw).unwrap()
    }

    fn pem(label: &str, body: &str) -> String {
        format!("-----BEGIN {label}-----\n{body}\n-----END {label}-----\n")
    }

    #[test]
    fn signs_verifiable_rs256_jwt_from_pkcs1_pkcs8_escaped_and_base64_pem() {
        let pkcs1 = pem("RSA PRIVATE KEY", TEST_PKCS1_BODY);
        let pkcs8 = pem("PRIVATE KEY", TEST_PKCS8_BODY);
        let escaped = pkcs1.replace('\n', "\\n");
        let b64 = base64::engine::general_purpose::STANDARD.encode(pkcs8.as_bytes());

        let pub_der =
            base64::engine::general_purpose::STANDARD.decode(TEST_PUB_PKCS1_DER_B64).unwrap();
        let verifier = ring::signature::UnparsedPublicKey::new(
            &ring::signature::RSA_PKCS1_2048_8192_SHA256,
            pub_der,
        );
        let app_id = database::types::PositiveBigint::try_from(987_654).unwrap();
        let now = 1_765_600_000_i64;

        for raw in [pkcs1, pkcs8, escaped, b64] {
            let key = crate::github::jwt::AppPrivateKey::parse_pem_or_base64(&raw).unwrap();
            assert_eq!(format!("{key:?}"), "AppPrivateKey([REDACTED])");
            let jwt = key.sign_jwt(app_id, now).unwrap();
            let parts: Vec<&str> = jwt.split('.').collect();
            assert_eq!(parts.len(), 3);
            let signing_input = format!("{}.{}", parts[0], parts[1]);
            let signature =
                base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(parts[2]).unwrap();
            verifier.verify(signing_input.as_bytes(), &signature).unwrap();

            let header: serde_json::Value = serde_json::from_slice(
                &base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(parts[0]).unwrap(),
            )
            .unwrap();
            assert_eq!(header, serde_json::json!({ "alg": "RS256", "typ": "JWT" }));

            let claims: serde_json::Value = serde_json::from_slice(
                &base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(parts[1]).unwrap(),
            )
            .unwrap();
            assert_eq!(
                claims,
                serde_json::json!({ "iat": now - 60, "exp": now + 540, "iss": "987654" })
            );
        }
    }

    #[test]
    fn refuses_empty_or_corrupt_private_key() {
        assert_eq!(
            crate::github::jwt::AppPrivateKey::parse_pem_or_base64("   ").unwrap_err(),
            crate::github::jwt::JwtError::EmptyKey
        );
        assert!(matches!(
            crate::github::jwt::AppPrivateKey::parse_pem_or_base64("not-a-key").unwrap_err(),
            crate::github::jwt::JwtError::InvalidPem(_)
        ));
    }
}
