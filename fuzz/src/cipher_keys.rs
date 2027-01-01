use base64::Engine as _;

const SEALING_KEY_BYTES: usize = 32;
const INDEXING_KEY_BYTES: usize = 64;

#[derive(Debug, arbitrary::Arbitrary)]
enum Input<'bytes> {
    Sealing([u8; SEALING_KEY_BYTES]),
    Indexing([u8; INDEXING_KEY_BYTES]),
    Base64(&'bytes [u8]),
    Raw(&'bytes [u8]),
}

pub fn run(data: &[u8]) {
    let Ok(input) = <Input<'_> as arbitrary::Arbitrary>::arbitrary_take_rest(
        arbitrary::Unstructured::new(data),
    ) else {
        return;
    };
    let encoded;
    let bytes = match input {
        Input::Sealing(key) => {
            encoded = base64::engine::general_purpose::STANDARD.encode(key);
            encoded.as_bytes()
        },
        Input::Indexing(key) => {
            encoded = base64::engine::general_purpose::STANDARD.encode(key);
            encoded.as_bytes()
        },
        Input::Base64(raw) => {
            encoded = base64::engine::general_purpose::STANDARD.encode(raw);
            encoded.as_bytes()
        },
        Input::Raw(raw) => raw,
    };
    check(bytes);
}

fn check(data: &[u8]) {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let decoded = base64::engine::general_purpose::STANDARD.decode(text);
    let sealing = text.parse::<seal::Key>();
    let indexing = text.parse::<blind_index::Key>();
    assert_eq!(
        sealing.is_ok(),
        decoded.as_ref().is_ok_and(|bytes| bytes.len() == SEALING_KEY_BYTES),
        "{text:?}"
    );
    assert_eq!(
        indexing.is_ok(),
        decoded.as_ref().is_ok_and(|bytes| bytes.len() == INDEXING_KEY_BYTES),
        "{text:?}"
    );
    if let Ok(bytes) = decoded {
        assert_eq!(base64::engine::general_purpose::STANDARD.encode(bytes), text);
    }
}

#[cfg(test)]
mod tests {
    use base64::Engine as _;

    #[test]
    fn structured_variants_reach_sealing_and_indexing_key_ok_paths() {
        let mut saw_sealing = false;
        let mut saw_indexing = false;
        let mut saw_base64 = false;
        let mut saw_raw = false;
        for selector in [0_u8, 64, 128, 192] {
            let data = [selector; 84];
            let input =
                <crate::cipher_keys::Input<'_> as arbitrary::Arbitrary>::arbitrary_take_rest(
                    arbitrary::Unstructured::new(&data),
                )
                .unwrap();
            match input {
                crate::cipher_keys::Input::Sealing(key) => {
                    let encoded = base64::engine::general_purpose::STANDARD.encode(key);
                    assert!(encoded.parse::<seal::Key>().is_ok());
                    saw_sealing = true;
                },
                crate::cipher_keys::Input::Indexing(key) => {
                    let encoded = base64::engine::general_purpose::STANDARD.encode(key);
                    assert!(encoded.parse::<blind_index::Key>().is_ok());
                    saw_indexing = true;
                },
                crate::cipher_keys::Input::Base64(_) => saw_base64 = true,
                crate::cipher_keys::Input::Raw(_) => saw_raw = true,
            }
            crate::cipher_keys::run(&data);
        }
        assert!(saw_sealing);
        assert!(saw_indexing);
        assert!(saw_base64);
        assert!(saw_raw);
    }

    #[test]
    fn raw_invalid_utf8_and_bad_base64_do_not_panic() {
        crate::cipher_keys::check(&[0xff, 0xfe]);
        crate::cipher_keys::check(b"not-valid-base64!!!");
    }
}
