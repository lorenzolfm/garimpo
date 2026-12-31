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
    fn decoded(data: &[u8]) -> crate::webauthn_response::Key<'_> {
        arbitrary::Arbitrary::arbitrary_take_rest(arbitrary::Unstructured::new(data)).unwrap()
    }

    #[test]
    fn built_and_raw_inputs_reach_a_key_of_each_algorithm() {
        for (choice, algorithm) in (0_u8..).zip(webauthn::ALGORITHMS) {
            let built = [0, 0, 0, 0, choice];
            let input = decoded(&built);
            assert!(matches!(input, crate::webauthn_response::Key::Of(_)), "{input:?}");
            let cose = input.cose();
            let key = webauthn::PublicKey::from_cose(&cose).unwrap();
            assert_eq!(key.algorithm(), algorithm);
            crate::cose_public_key::run(&built);

            let raw = [&[0, 0, 0, 0xc0], cose.as_slice()].concat();
            let input = decoded(&raw);
            assert!(matches!(input, crate::webauthn_response::Key::Raw(_)), "{input:?}");
            assert_eq!(input.cose(), cose);
            crate::cose_public_key::run(&raw);
        }
    }

    #[test]
    fn malformed_keys_are_refused_without_a_panic() {
        for (selector, algorithm) in [(0x40, -7_i64), (0x80, -999)] {
            let mut data = vec![0, 0, 0, selector];
            data.extend_from_slice(&algorithm.to_le_bytes());
            data.extend_from_slice(&1_i64.to_le_bytes());
            data.extend_from_slice(&[1; 32]);
            let input = decoded(&data);
            match selector {
                0x40 => assert!(matches!(input, crate::webauthn_response::Key::Ec2 { .. })),
                _ => assert!(matches!(input, crate::webauthn_response::Key::Okp { .. })),
            }
            assert!(webauthn::PublicKey::from_cose(&input.cose()).is_err(), "{input:?}");
            crate::cose_public_key::run(&data);
        }
        crate::cose_public_key::check(&[0xa0, 0xff]);
    }
}
