static CIPHER: std::sync::LazyLock<seal::Cipher> = std::sync::LazyLock::new(seal::testing::cipher);

#[derive(Debug, Clone, Copy, PartialEq)]
struct Class(seal::KeyId);

impl<'bytes> arbitrary::Arbitrary<'bytes> for Class {
    fn arbitrary(unstructured: &mut arbitrary::Unstructured<'bytes>) -> arbitrary::Result<Self> {
        unstructured.choose(&seal::KeyId::ALL).copied().map(Self)
    }
}

#[derive(Debug, arbitrary::Arbitrary)]
enum Change<'bytes> {
    Kept,
    Flipped { index: usize, mask: std::num::NonZeroU8 },
    Cut(usize),
    Extended(&'bytes [u8]),
}

#[derive(Debug, arbitrary::Arbitrary)]
enum Input<'bytes> {
    Raw { bytes: &'bytes [u8], class: Class },
    Sealed { plaintext: &'bytes [u8], sealed_as: Class, change: Change<'bytes>, opened_as: Class },
}

fn open(cipher: &seal::Cipher, class: Class, bytes: &[u8]) -> Result<Vec<u8>, seal::OpenError> {
    match class.0 {
        seal::KeyId::Sensitive => seal::Open::open::<seal::Sensitive, Vec<u8>, [u8]>(cipher, bytes),
        seal::KeyId::Regular => seal::Open::open::<seal::Regular, Vec<u8>, [u8]>(cipher, bytes),
        seal::KeyId::Totp => seal::Open::open::<seal::Totp, Vec<u8>, [u8]>(cipher, bytes),
        seal::KeyId::AdminLog => seal::Open::open::<seal::AdminLog, Vec<u8>, [u8]>(cipher, bytes),
    }
}

fn sealed<C: seal::Class>(cipher: &seal::Cipher, plaintext: &[u8]) -> Option<Vec<u8>> {
    let sealed = seal::Seal::seal::<[u8], seal::Ciphertext<C>>(cipher, plaintext);
    match sealed {
        Ok(ciphertext) => Some(ciphertext.into_bytes()),
        Err(seal::SealError::Empty) => None,
        Err(error) => unreachable!("{} bytes: {error}", plaintext.len()),
    }
}

fn seal(cipher: &seal::Cipher, class: Class, plaintext: &[u8]) -> Option<Vec<u8>> {
    match class.0 {
        seal::KeyId::Sensitive => sealed::<seal::Sensitive>(cipher, plaintext),
        seal::KeyId::Regular => sealed::<seal::Regular>(cipher, plaintext),
        seal::KeyId::Totp => sealed::<seal::Totp>(cipher, plaintext),
        seal::KeyId::AdminLog => sealed::<seal::AdminLog>(cipher, plaintext),
    }
}

pub fn run(data: &[u8]) {
    let Ok(input) = <Input<'_> as arbitrary::Arbitrary>::arbitrary_take_rest(
        arbitrary::Unstructured::new(data),
    ) else {
        return;
    };
    match input {
        Input::Raw { bytes, class } => {
            if let Ok(plaintext) = open(&CIPHER, class, bytes) {
                assert_ne!(plaintext, [0_u8; 0]);
                assert_eq!(plaintext.len() + seal::OVERHEAD_BYTES, bytes.len());
            }
        },
        Input::Sealed { plaintext, sealed_as, change, opened_as } => {
            let Some(sealed) = seal(&CIPHER, sealed_as, plaintext) else {
                assert_eq!(plaintext, [0_u8; 0]);
                return;
            };
            assert_eq!(sealed.len(), plaintext.len() + seal::OVERHEAD_BYTES);
            let mut changed = sealed.clone();
            match change {
                Change::Kept => {},
                Change::Flipped { index, mask } => changed[index % sealed.len()] ^= mask.get(),
                Change::Cut(length) => changed.truncate(length % sealed.len()),
                Change::Extended(bytes) => changed.extend_from_slice(bytes),
            }
            let opened = open(&CIPHER, opened_as, &changed);
            if changed == sealed && opened_as == sealed_as {
                assert_eq!(opened.as_deref(), Ok(plaintext));
            } else {
                assert!(opened.is_err(), "{changed:02x?} opened as {opened_as:?}");
            }
        },
    }
}

#[cfg(test)]
mod tests {
    fn parse(data: &[u8]) -> super::Input<'_> {
        <super::Input<'_> as arbitrary::Arbitrary>::arbitrary_take_rest(
            arbitrary::Unstructured::new(data),
        )
        .unwrap()
    }

    #[test]
    fn repeated_runs_cover_raw_and_sealed_paths() {
        let raw_invalid = [0, 0, 0, 0, b't', b'e', b's', b't', 0x00, 0x04];
        assert!(matches!(
            parse(&raw_invalid),
            super::Input::Raw { bytes: b"test", class: super::Class(seal::KeyId::Sensitive) }
        ));
        assert!(
            super::open(&super::CIPHER, super::Class(seal::KeyId::Sensitive), b"test").is_err()
        );

        let ciphertext =
            super::seal(&super::CIPHER, super::Class(seal::KeyId::Sensitive), b"payload").unwrap();
        assert_eq!(
            super::open(&super::CIPHER, super::Class(seal::KeyId::Sensitive), &ciphertext)
                .as_deref(),
            Ok(b"payload".as_slice())
        );
        let mut raw_valid = Vec::with_capacity(ciphertext.len() + 6);
        raw_valid.extend_from_slice(&0_u32.to_le_bytes());
        raw_valid.extend_from_slice(&ciphertext);
        raw_valid.push(0x00);
        raw_valid.push(u8::try_from(ciphertext.len()).unwrap());
        assert!(matches!(
            parse(&raw_valid),
            super::Input::Raw { bytes, class }
                if bytes == ciphertext.as_slice() && class == super::Class(seal::KeyId::Sensitive)
        ));

        let sealed_empty = [0xff, 0xff, 0xff, 0xff, 0x00, 0, 0, 0, 0, 0x00, 0x00];
        assert!(matches!(
            parse(&sealed_empty),
            super::Input::Sealed {
                plaintext: [],
                sealed_as: super::Class(seal::KeyId::Sensitive),
                change: super::Change::Kept,
                opened_as: super::Class(seal::KeyId::Sensitive),
            }
        ));

        let sealed_kept =
            [0xff, 0xff, 0xff, 0xff, b'h', b'e', b'l', b'l', b'o', 0x01, 0, 0, 0, 0, 0x01, 0x05];
        assert!(matches!(
            parse(&sealed_kept),
            super::Input::Sealed {
                plaintext: b"hello",
                sealed_as: super::Class(seal::KeyId::Regular),
                change: super::Change::Kept,
                opened_as: super::Class(seal::KeyId::Regular),
            }
        ));

        let sealed_wrong_class =
            [0xff, 0xff, 0xff, 0xff, b'h', b'e', b'l', b'l', b'o', 0x01, 0, 0, 0, 0, 0x02, 0x05];
        assert!(matches!(
            parse(&sealed_wrong_class),
            super::Input::Sealed {
                plaintext: b"hello",
                sealed_as: super::Class(seal::KeyId::Regular),
                change: super::Change::Kept,
                opened_as: super::Class(seal::KeyId::Totp),
            }
        ));

        let mut sealed_flipped =
            vec![0xff, 0xff, 0xff, 0xff, b'a', b'b', b'c', 0x00, 0, 0, 0, 0x40];
        sealed_flipped.extend_from_slice(&0_usize.to_le_bytes());
        sealed_flipped.extend_from_slice(&[0x01, 0x00, 0x03]);
        assert!(matches!(
            parse(&sealed_flipped),
            super::Input::Sealed {
                plaintext: b"abc",
                sealed_as: super::Class(seal::KeyId::Sensitive),
                change: super::Change::Flipped { index: 0, mask: _ },
                opened_as: super::Class(seal::KeyId::Sensitive),
            }
        ));

        let mut sealed_cut = vec![0xff, 0xff, 0xff, 0xff, b'a', b'b', b'c', 0x00, 0, 0, 0, 0x80];
        sealed_cut.extend_from_slice(&0_usize.to_le_bytes());
        sealed_cut.extend_from_slice(&[0x00, 0x03]);
        assert!(matches!(
            parse(&sealed_cut),
            super::Input::Sealed {
                plaintext: b"abc",
                sealed_as: super::Class(seal::KeyId::Sensitive),
                change: super::Change::Cut(0),
                opened_as: super::Class(seal::KeyId::Sensitive),
            }
        ));

        let sealed_extended = [
            0xff, 0xff, 0xff, 0xff, b'a', b'b', b'c', 0x00, 0, 0, 0, 0xc0, 0xaa, 0xbb, 0x00, 0x02,
            0x03,
        ];
        assert!(matches!(
            parse(&sealed_extended),
            super::Input::Sealed {
                plaintext: b"abc",
                sealed_as: super::Class(seal::KeyId::Sensitive),
                change: super::Change::Extended([0xaa, 0xbb]),
                opened_as: super::Class(seal::KeyId::Sensitive),
            }
        ));

        for _ in 0..4 {
            super::run(&raw_invalid);
            super::run(&raw_valid);
            super::run(&sealed_empty);
            super::run(&sealed_kept);
            super::run(&sealed_wrong_class);
            super::run(&sealed_flipped);
            super::run(&sealed_cut);
            super::run(&sealed_extended);
        }
    }

    #[test]
    fn static_cipher_generates_distinct_nonces_across_calls() {
        for id in seal::KeyId::ALL {
            let class = super::Class(id);
            let first = super::seal(&super::CIPHER, class, b"same").unwrap();
            let second = super::seal(&super::CIPHER, class, b"same").unwrap();
            assert_ne!(first, second);
            assert_eq!(
                super::open(&super::CIPHER, class, &first).as_deref(),
                Ok(b"same".as_slice())
            );
            assert_eq!(
                super::open(&super::CIPHER, class, &second).as_deref(),
                Ok(b"same".as_slice())
            );
        }
    }
}
