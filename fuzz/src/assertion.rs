const USER_HANDLE_BYTES: usize = 16;

#[derive(Debug, arbitrary::Arbitrary)]
enum Signature<'bytes> {
    Signed,
    Flipped { index: usize, mask: std::num::NonZeroU8 },
    Raw(&'bytes [u8]),
}

enum PreparedSignature<'bytes> {
    Signed(Vec<u8>),
    Flipped(Vec<u8>),
    Raw(&'bytes [u8]),
}

impl PreparedSignature<'_> {
    fn bytes(&self) -> &[u8] {
        match self {
            Self::Signed(bytes) | Self::Flipped(bytes) => bytes,
            Self::Raw(bytes) => bytes,
        }
    }
}

#[derive(Debug, arbitrary::Arbitrary)]
enum AuthenticatorData<'bytes> {
    Built(crate::webauthn_response::AuthenticatorData<'bytes>),
    Raw(&'bytes [u8]),
}

#[derive(Debug, arbitrary::Arbitrary)]
struct Input<'bytes> {
    challenge: [u8; webauthn::CHALLENGE_BYTES],
    algorithm: crate::webauthn_response::Algorithm,
    stored_counter: u32,
    stored_user_handle: [u8; USER_HANDLE_BYTES],
    user_handle: Option<&'bytes [u8]>,
    client_data: Option<crate::webauthn_response::ClientData<'bytes>>,
    authenticator_data: Option<AuthenticatorData<'bytes>>,
    signature: Signature<'bytes>,
}

pub fn run(data: &[u8]) {
    run_with_signer(data, crate::webauthn_response::Algorithm::sign);
}

fn run_with_signer(
    data: &[u8],
    mut sign: impl FnMut(crate::webauthn_response::Algorithm, &[u8], &[u8]) -> Vec<u8>,
) {
    let Ok(input) = <Input<'_> as arbitrary::Arbitrary>::arbitrary_take_rest(
        arbitrary::Unstructured::new(data),
    ) else {
        return;
    };
    let stored_user_handle = &input.stored_user_handle[..];
    let challenge = webauthn::Challenge::from_bytes(&input.challenge)
        .unwrap_or_else(|error| unreachable!("{error}"));
    let client_data = input.client_data.as_ref().map_or_else(
        || {
            let origin = crate::webauthn_response::ORIGIN;
            crate::webauthn_response::Encoded {
                bytes: webauthn::testing::client_data_json(
                    webauthn::testing::GET,
                    &challenge,
                    origin,
                ),
                valid: true,
            }
        },
        |client_data| client_data.encode(webauthn::testing::GET, &challenge),
    );
    let authenticator = match &input.authenticator_data {
        None => crate::webauthn_response::Encoded {
            bytes: webauthn::testing::authenticator_data(
                crate::webauthn_response::RELYING_PARTY_ID,
                webauthn::testing::SIGNED_IN,
                input.stored_counter.wrapping_add(1),
                None,
            ),
            valid: true,
        },
        Some(AuthenticatorData::Built(built)) => {
            let encoded = built.encode();
            crate::webauthn_response::Encoded {
                bytes: encoded.bytes,
                valid: built.attested.is_none() && encoded.valid,
            }
        },
        Some(AuthenticatorData::Raw(bytes)) => {
            crate::webauthn_response::Encoded { bytes: bytes.to_vec(), valid: false }
        },
    };
    let signature = match input.signature {
        Signature::Signed => {
            let signed = sign(input.algorithm, &authenticator.bytes, &client_data.bytes);
            assert_ne!(signed, [0_u8; 0]);
            PreparedSignature::Signed(signed)
        },
        Signature::Flipped { index, mask } => {
            let mut flipped = sign(input.algorithm, &authenticator.bytes, &client_data.bytes);
            assert_ne!(flipped, [0_u8; 0]);
            let length = flipped.len();
            flipped[index % length] ^= mask.get();
            PreparedSignature::Flipped(flipped)
        },
        Signature::Raw(bytes) => PreparedSignature::Raw(bytes),
    };
    let stored_counter = webauthn::Counter::from(input.stored_counter);
    let assertion = webauthn::Assertion {
        client_data_json: &client_data.bytes,
        authenticator_data: &authenticator.bytes,
        signature: signature.bytes(),
        user_handle: input.user_handle,
    };
    let signed_in = crate::webauthn_response::relying_party().verify_assertion(
        &challenge,
        stored_user_handle,
        input.algorithm.public_key(),
        stored_counter,
        &assertion,
    );

    let counter_end =
        crate::webauthn_response::COUNTER_OFFSET + crate::webauthn_response::COUNTER_BYTES;
    let read_counter = authenticator
        .bytes
        .get(crate::webauthn_response::COUNTER_OFFSET..counter_end)
        .map(|counter| <[u8; 4]>::try_from(counter).unwrap_or_else(|_| unreachable!("4 bytes")))
        .map(|counter| webauthn::Counter::from(u32::from_be_bytes(counter)));
    let expected = read_counter.and_then(|read| match (stored_counter, read) {
        (webauthn::Counter::Zero, webauthn::Counter::Zero) => Some(webauthn::Signed::NoCounter),
        (webauthn::Counter::Zero, webauthn::Counter::At(read)) => {
            Some(webauthn::Signed::Counter(read))
        },
        (webauthn::Counter::At(stored), webauthn::Counter::At(read)) if read > stored => {
            Some(webauthn::Signed::Counter(read))
        },
        (webauthn::Counter::At(_), _) => None,
    });
    let valid = matches!(signature, PreparedSignature::Signed(_))
        && client_data.valid
        && input.user_handle.is_none_or(|given| given == stored_user_handle)
        && authenticator.valid
        && expected.is_some();
    let signed_in = match signed_in {
        Ok(signed_in) => signed_in,
        Err(refused) => {
            assert!(!valid, "{refused:?}: an assertion built to pass was refused");
            return;
        },
    };
    assert_eq!(Some(signed_in), expected);
    match signature {
        PreparedSignature::Signed(_) => {},
        PreparedSignature::Flipped(flipped) => {
            let signed = sign(input.algorithm, &authenticator.bytes, &client_data.bytes);
            assert_ne!(signed, [0_u8; 0]);
            assert_eq!(
                flipped.as_slice(),
                signed.as_slice(),
                "only the key's own signature signs in",
            );
            unreachable!("a flipped signature cannot equal the key's own signature");
        },
        PreparedSignature::Raw(raw) => {
            let signed = sign(input.algorithm, &authenticator.bytes, &client_data.bytes);
            assert_ne!(signed, [0_u8; 0]);
            assert_eq!(raw, signed.as_slice(), "only the key's own signature signs in");
        },
    }
    assert!(crate::webauthn_response::signs_client_data(
        &client_data.bytes,
        webauthn::testing::GET,
        &challenge,
    ));
    assert!(crate::webauthn_response::signs_for_a_present_verified_user(&authenticator.bytes));
    assert_eq!(
        authenticator.bytes[crate::webauthn_response::FLAGS_OFFSET]
            & webauthn::testing::ATTESTED_CREDENTIAL,
        0
    );
    assert!(input.user_handle.is_none_or(|given| given == stored_user_handle));
}

#[cfg(test)]
mod tests {
    const ALGORITHMS: [(u8, webauthn::Algorithm); 2] =
        [(0, webauthn::Algorithm::Es256), (1, webauthn::Algorithm::Ed25519)];
    const CHALLENGE: [u8; webauthn::CHALLENGE_BYTES] = [0x11; webauthn::CHALLENGE_BYTES];
    const STORED_COUNTER: u32 = 7;
    const STORED_USER_HANDLE: [u8; super::USER_HANDLE_BYTES] = [0x22; super::USER_HANDLE_BYTES];

    const _: () = assert!(ALGORITHMS.len() == webauthn::ALGORITHMS.len());

    fn parse(data: &[u8]) -> super::Input<'_> {
        <super::Input<'_> as arbitrary::Arbitrary>::arbitrary_take_rest(
            arbitrary::Unstructured::new(data),
        )
        .unwrap()
    }

    fn valid_prefix(algorithm_byte: u8) -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(&CHALLENGE);
        data.push(algorithm_byte);
        data.extend_from_slice(&STORED_COUNTER.to_le_bytes());
        data.extend_from_slice(&STORED_USER_HANDLE);
        data.push(0);
        data.push(0);
        data.push(0);
        data
    }

    fn signed_input(algorithm_byte: u8) -> Vec<u8> {
        let mut data = valid_prefix(algorithm_byte);
        data.extend_from_slice(&0_u32.to_le_bytes());
        data
    }

    fn flipped_input(algorithm_byte: u8) -> Vec<u8> {
        let mut data = valid_prefix(algorithm_byte);
        data.extend_from_slice(&(u32::MAX / 3 + 1).to_le_bytes());
        data.extend_from_slice(&0_usize.to_le_bytes());
        data.push(1);
        data
    }

    fn raw_input(algorithm_byte: u8, signature: &[u8]) -> Vec<u8> {
        let mut data = valid_prefix(algorithm_byte);
        data.extend_from_slice(&u32::MAX.to_le_bytes());
        data.extend_from_slice(signature);
        data
    }

    fn valid_signature_for(algorithm: crate::webauthn_response::Algorithm) -> Vec<u8> {
        let challenge = webauthn::Challenge::from_bytes(&CHALLENGE).unwrap();
        let client_data = webauthn::testing::client_data_json(
            webauthn::testing::GET,
            &challenge,
            crate::webauthn_response::ORIGIN,
        );
        let authenticator_data = webauthn::testing::authenticator_data(
            crate::webauthn_response::RELYING_PARTY_ID,
            webauthn::testing::SIGNED_IN,
            STORED_COUNTER.wrapping_add(1),
            None,
        );
        algorithm.sign(&authenticator_data, &client_data)
    }

    #[test]
    fn signed_flipped_and_raw_variants_pass_assertions() {
        for (algorithm_byte, expected_algorithm) in ALGORITHMS {
            let signed = signed_input(algorithm_byte);
            let parsed_signed = parse(&signed);
            assert_eq!(parsed_signed.algorithm.public_key().algorithm(), expected_algorithm);
            assert!(matches!(parsed_signed.signature, super::Signature::Signed));
            assert!(parsed_signed.user_handle.is_none());
            assert!(parsed_signed.client_data.is_none());
            assert!(parsed_signed.authenticator_data.is_none());
            let mut sign_calls = 0_usize;
            super::run_with_signer(&signed, |algorithm, authenticator_data, client_data| {
                sign_calls += 1;
                algorithm.sign(authenticator_data, client_data)
            });
            assert_eq!(sign_calls, 1);
            super::run(&signed);

            let flipped = flipped_input(algorithm_byte);
            let parsed_flipped = parse(&flipped);
            assert_eq!(parsed_flipped.algorithm.public_key().algorithm(), expected_algorithm);
            assert!(matches!(parsed_flipped.signature, super::Signature::Flipped { .. }));
            let mut flipped_sign_calls = 0_usize;
            super::run_with_signer(&flipped, |algorithm, authenticator_data, client_data| {
                flipped_sign_calls += 1;
                algorithm.sign(authenticator_data, client_data)
            });
            assert_eq!(flipped_sign_calls, 1);
            super::run(&flipped);

            let expected_signature = valid_signature_for(parsed_signed.algorithm);
            let raw_valid = raw_input(algorithm_byte, &expected_signature);
            let parsed_raw = parse(&raw_valid);
            assert_eq!(parsed_raw.algorithm.public_key().algorithm(), expected_algorithm);
            assert!(matches!(
                parsed_raw.signature,
                super::Signature::Raw(bytes) if bytes == expected_signature.as_slice()
            ));
            let mut raw_valid_sign_calls = 0_usize;
            super::run_with_signer(&raw_valid, |algorithm, authenticator_data, client_data| {
                raw_valid_sign_calls += 1;
                algorithm.sign(authenticator_data, client_data)
            });
            assert_eq!(raw_valid_sign_calls, 1);
            super::run(&raw_valid);

            let mismatched = std::panic::catch_unwind(|| {
                super::run_with_signer(&raw_valid, |algorithm, authenticator_data, client_data| {
                    let mut wrong = algorithm.sign(authenticator_data, client_data);
                    wrong[0] ^= 0x01;
                    wrong
                });
            });
            assert!(mismatched.is_err());
        }
    }

    #[test]
    fn raw_rejected_inputs_bypass_signing() {
        for (algorithm_byte, expected_algorithm) in ALGORITHMS {
            let signed_bytes = signed_input(algorithm_byte);
            let signed = parse(&signed_bytes);
            assert_eq!(signed.algorithm.public_key().algorithm(), expected_algorithm);
            let mut flipped_signature = valid_signature_for(signed.algorithm);
            let last = flipped_signature.len() - 1;
            flipped_signature[last] ^= 0x01;

            for raw_bytes in
                [b"".as_slice(), b"not a valid signature".as_slice(), flipped_signature.as_slice()]
            {
                let raw_invalid = raw_input(algorithm_byte, raw_bytes);
                let parsed = parse(&raw_invalid);
                assert_eq!(parsed.algorithm.public_key().algorithm(), expected_algorithm);
                assert!(parsed.user_handle.is_none());
                assert!(parsed.client_data.is_none());
                assert!(parsed.authenticator_data.is_none());
                assert!(matches!(
                    parsed.signature,
                    super::Signature::Raw(bytes) if bytes == raw_bytes
                ));
                super::run_with_signer(&raw_invalid, |_, _, _| {
                    panic!("Signature::Raw rejection must not call Algorithm::sign");
                });
                super::run(&raw_invalid);
            }
        }
    }
}
