#[derive(Debug, Clone, Copy, arbitrary::Arbitrary)]
enum UuidFormat {
    Hyphenated,
    Compact,
    Braced,
    BracedCompact,
}

#[derive(Debug, arbitrary::Arbitrary)]
enum UuidInput {
    V7 { bytes: [u8; 16], format: UuidFormat, uppercase: bool },
    Any { bytes: [u8; 16], format: UuidFormat, uppercase: bool },
    Raw(String),
}

impl UuidInput {
    fn into_wire(self) -> String {
        match self {
            Self::V7 { mut bytes, format, uppercase } => {
                bytes[6] = (bytes[6] & 0x0f) | 0x70;
                bytes[8] = (bytes[8] & 0x3f) | 0x80;
                format_uuid(uuid::Uuid::from_bytes(bytes), format, uppercase)
            },
            Self::Any { bytes, format, uppercase } => {
                format_uuid(uuid::Uuid::from_bytes(bytes), format, uppercase)
            },
            Self::Raw(wire) => wire,
        }
    }
}

fn format_uuid(uuid: uuid::Uuid, format: UuidFormat, uppercase: bool) -> String {
    let mut text = match format {
        UuidFormat::Hyphenated => uuid.hyphenated().to_string(),
        UuidFormat::Compact => uuid.simple().to_string(),
        UuidFormat::Braced => uuid.braced().to_string(),
        UuidFormat::BracedCompact => format!("{{{}}}", uuid.simple()),
    };
    if uppercase {
        text.make_ascii_uppercase();
    }
    text
}

#[derive(Debug, arbitrary::Arbitrary)]
enum Input {
    Text(String),
    Bytea(Vec<u8>),
    Smallint(i32),
    Integer(i32),
    Bigint(i64),
    Tautology(bool),
    Uuid(UuidInput),
}

pub fn run(data: &[u8]) {
    let Ok(input) =
        <Input as arbitrary::Arbitrary>::arbitrary_take_rest(arbitrary::Unstructured::new(data))
    else {
        return;
    };
    match input {
        Input::Text(text) => {
            let parsed = database::types::NonEmptyText::try_from(text.clone());
            assert_eq!(parsed.is_ok(), !text.is_empty() && !text.contains('\0'));
            if let Ok(parsed) = parsed {
                assert_eq!(&*parsed, text);
            }
        },
        Input::Bytea(bytes) => {
            let parsed = database::types::NonEmptyBytea::try_from(bytes.clone());
            assert_eq!(parsed.is_ok(), !bytes.is_empty());
        },
        Input::Smallint(wire) => {
            let smallint = i16::try_from(wire).ok();
            let positive = smallint.map(database::types::PositiveSmallint::try_from);
            let non_negative = smallint.map(database::types::NonNegativeSmallint::try_from);
            assert_eq!(
                positive.is_some_and(|parsed| parsed.is_ok()),
                smallint.is_some_and(|value| value > 0)
            );
            assert_eq!(
                non_negative.is_some_and(|parsed| parsed.is_ok()),
                smallint.is_some_and(|value| value >= 0)
            );
        },
        Input::Integer(wire) => {
            assert_eq!(database::types::PositiveInteger::try_from(wire).is_ok(), wire > 0);
            assert_eq!(database::types::NonNegativeInteger::try_from(wire).is_ok(), wire >= 0);
        },
        Input::Bigint(wire) => {
            assert_eq!(database::types::PositiveBigint::try_from(wire).is_ok(), wire > 0);
            assert_eq!(database::types::NonNegativeBigint::try_from(wire).is_ok(), wire >= 0);
        },
        Input::Tautology(wire) => {
            assert_eq!(database::types::Tautology::try_from(wire).is_ok(), wire);
        },
        Input::Uuid(wire) => {
            let wire = wire.into_wire();
            let parsed = wire.parse::<database::types::Uuidv7>();
            match postgres_reads(&wire) {
                None => {
                    assert_eq!(parsed, Err(database::types::Uuidv7TextError::NotUuid), "{wire:?}");
                },
                Some(uuid) => {
                    let v7 =
                        uuid.get_variant() == uuid::Variant::RFC4122 && uuid.get_version_num() == 7;
                    if v7 {
                        assert_eq!(parsed.map(|parsed| *parsed), Ok(uuid), "{wire:?}");
                    } else {
                        let not_v7 =
                            database::types::Uuidv7TextError::NotUuidv7(database::types::NotUuidv7);
                        assert_eq!(parsed, Err(not_v7), "{wire:?}");
                    }
                },
            }
        },
    }
}

const UUID_DIGITS: usize = 32;

fn postgres_reads(wire: &str) -> Option<uuid::Uuid> {
    let inner = match wire.strip_prefix('{') {
        Some(braced) => braced.strip_suffix('}')?,
        None => wire,
    };
    let mut digits = String::new();
    let mut hyphen_allowed = false;
    for character in inner.chars() {
        if character == '-' {
            if !hyphen_allowed {
                return None;
            }
            hyphen_allowed = false;
        } else if character.is_ascii_hexdigit() && digits.len() < UUID_DIGITS {
            digits.push(character);
            hyphen_allowed = digits.len() % 4 == 0 && digits.len() < UUID_DIGITS;
        } else {
            return None;
        }
    }
    if digits.len() != UUID_DIGITS {
        return None;
    }
    uuid::Uuid::try_parse(&digits).ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn structured_v7_uuid_formats_reach_uuidv7_ok_path() {
        let bytes = [0x12; 16];
        for format in [
            crate::handler_fields::UuidFormat::Hyphenated,
            crate::handler_fields::UuidFormat::Compact,
            crate::handler_fields::UuidFormat::Braced,
            crate::handler_fields::UuidFormat::BracedCompact,
        ] {
            for uppercase in [false, true] {
                let wire =
                    crate::handler_fields::UuidInput::V7 { bytes, format, uppercase }.into_wire();
                assert!(wire.parse::<database::types::Uuidv7>().is_ok(), "{wire}");
            }
        }
    }

    #[test]
    fn non_v7_and_raw_uuid_variants_reach_error_paths() {
        let mut non_v7 = [0x12; 16];
        non_v7[6] = 0x40;
        non_v7[8] = 0x80;
        let wire = crate::handler_fields::UuidInput::Any {
            bytes: non_v7,
            format: crate::handler_fields::UuidFormat::Hyphenated,
            uppercase: false,
        }
        .into_wire();
        assert_eq!(
            wire.parse::<database::types::Uuidv7>(),
            Err(database::types::Uuidv7TextError::NotUuidv7(database::types::NotUuidv7))
        );
        let raw = crate::handler_fields::UuidInput::Raw("not-a-uuid".to_owned()).into_wire();
        assert_eq!(
            raw.parse::<database::types::Uuidv7>(),
            Err(database::types::Uuidv7TextError::NotUuid)
        );
    }
}
