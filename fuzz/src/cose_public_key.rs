pub fn run(data: &[u8]) {
    let Ok(input) =
        <crate::webauthn_response::Key<'_> as arbitrary::Arbitrary>::arbitrary_take_rest(
            arbitrary::Unstructured::new(data),
        )
    else {
        return;
    };
    let bytes = input.cose();
    check(&bytes);
}

fn check(data: &[u8]) {
    let Ok(key) = webauthn::PublicKey::from_cose(data) else {
        return;
    };
    assert_eq!(key.cose(), data, "a key keeps the bytes it was read from");
    assert_eq!(webauthn::PublicKey::from_cose(key.cose()).as_ref(), Ok(&key));
    assert!(webauthn::ALGORITHMS.contains(&key.algorithm()));
}

#[cfg(test)]
mod tests {
    #[test]
    fn structured_keys_reach_from_cose_ok_and_error_paths() {
        let mut saw_es256 = false;
        let mut saw_ed25519 = false;
        for selector in 0_u32..4 {
            for choice in 0_u8..4 {
                let mut data = selector.to_le_bytes().to_vec();
                data.extend_from_slice(&[choice, 0x01, 0x02, 0x03]);
                let parsed: arbitrary::Result<crate::webauthn_response::Key<'_>> =
                    arbitrary::Arbitrary::arbitrary_take_rest(arbitrary::Unstructured::new(&data));
                let Ok(input) = parsed else {
                    continue;
                };
                let bytes = input.cose();
                if let Ok(key) = webauthn::PublicKey::from_cose(&bytes) {
                    match key.algorithm() {
                        webauthn::Algorithm::Es256 => saw_es256 = true,
                        webauthn::Algorithm::Ed25519 => saw_ed25519 = true,
                    }
                }
                crate::cose_public_key::run(&data);
            }
        }
        assert!(saw_es256, "Key::Of should reach ES256 PublicKey::from_cose");
        assert!(saw_ed25519, "Key::Of should reach Ed25519 PublicKey::from_cose");
    }

    #[test]
    fn raw_and_malformed_cose_variants_do_not_panic() {
        for variant in [
            crate::webauthn_response::Key::Ec2 {
                algorithm: -7,
                curve: 1,
                x: &[1; 32],
                y: &[2; 32],
            },
            crate::webauthn_response::Key::Okp { algorithm: -8, curve: 6, x: &[3; 32] },
            crate::webauthn_response::Key::Raw(&[0xa0, 0xff]),
        ] {
            let bytes = variant.cose();
            crate::cose_public_key::check(&bytes);
        }
    }
}
