const CIBORIUM_RECURSION_MAX: usize = webauthn::cbor::DEPTH_MAX + 4;

const _: () = assert!(webauthn::cbor::DEPTH_MAX == 4);
const _: () = assert!(webauthn::cbor::ITEMS_MAX == 16);

std::thread_local! {
    static ENCODE_SCRATCH: std::cell::RefCell<Vec<u8>> = const {
        std::cell::RefCell::new(Vec::new())
    };
}

enum BoundedValue {
    Integer(i64),
    Bytes(Vec<u8>),
    Text(String),
    Array(Vec<Self>),
    Map(Vec<(Self, Self)>),
    Bool(bool),
}

impl serde::Serialize for BoundedValue {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            Self::Integer(value) => serializer.serialize_i64(*value),
            Self::Bytes(bytes) => serializer.serialize_bytes(bytes),
            Self::Text(text) => serializer.serialize_str(text),
            Self::Bool(flag) => serializer.serialize_bool(*flag),
            Self::Array(items) => {
                let mut seq = serializer.serialize_seq(Some(items.len()))?;
                for item in items {
                    serde::ser::SerializeSeq::serialize_element(&mut seq, item)?;
                }
                serde::ser::SerializeSeq::end(seq)
            },
            Self::Map(entries) => {
                let mut map = serializer.serialize_map(Some(entries.len()))?;
                for (key, value) in entries {
                    serde::ser::SerializeMap::serialize_entry(&mut map, key, value)?;
                }
                serde::ser::SerializeMap::end(map)
            },
        }
    }
}

struct BoundedRoot(BoundedValue);

impl<'de> serde::Deserialize<'de> for BoundedRoot {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        serde::de::DeserializeSeed::deserialize(BoundedSeed { depth: 0 }, deserializer).map(Self)
    }
}

struct BoundedSeed {
    depth: usize,
}

impl<'de> serde::de::DeserializeSeed<'de> for BoundedSeed {
    type Value = BoundedValue;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        assert!(self.depth <= webauthn::cbor::DEPTH_MAX);
        deserializer.deserialize_any(BoundedVisitor { depth: self.depth })
    }
}

struct BoundedVisitor {
    depth: usize,
}

impl<'de> serde::de::Visitor<'de> for BoundedVisitor {
    type Value = BoundedValue;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a bounded webauthn CBOR value")
    }

    fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E>
    where
        E: serde::de::Error,
    {
        Ok(BoundedValue::Bool(value))
    }

    fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E>
    where
        E: serde::de::Error,
    {
        Ok(BoundedValue::Integer(value))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
    where
        E: serde::de::Error,
    {
        i64::try_from(value)
            .map(BoundedValue::Integer)
            .map_err(|_| serde::de::Error::custom("integer out of i64 range"))
    }

    fn visit_bytes<E>(self, value: &[u8]) -> Result<Self::Value, E>
    where
        E: serde::de::Error,
    {
        Ok(BoundedValue::Bytes(value.to_vec()))
    }

    fn visit_byte_buf<E>(self, value: Vec<u8>) -> Result<Self::Value, E>
    where
        E: serde::de::Error,
    {
        Ok(BoundedValue::Bytes(value))
    }

    fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
    where
        E: serde::de::Error,
    {
        Ok(BoundedValue::Text(value.to_owned()))
    }

    fn visit_string<E>(self, value: String) -> Result<Self::Value, E>
    where
        E: serde::de::Error,
    {
        Ok(BoundedValue::Text(value))
    }

    fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
    where
        A: serde::de::SeqAccess<'de>,
    {
        let capacity = match serde::de::SeqAccess::size_hint(&seq) {
            Some(0) => return Ok(BoundedValue::Array(Vec::new())),
            Some(count) => {
                if !items_within(count, self.depth) {
                    return Err(serde::de::Error::custom("array exceeds bounds"));
                }
                count
            },
            None => {
                if self.depth >= webauthn::cbor::DEPTH_MAX {
                    return Err(serde::de::Error::custom("array exceeds depth"));
                }
                0
            },
        };
        let mut items = Vec::with_capacity(capacity);
        while let Some(item) = serde::de::SeqAccess::next_element_seed(
            &mut seq,
            BoundedSeed { depth: self.depth + 1 },
        )? {
            if !items_within(items.len() + 1, self.depth) {
                return Err(serde::de::Error::custom("array exceeds bounds"));
            }
            items.push(item);
        }
        Ok(BoundedValue::Array(items))
    }

    fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
    where
        A: serde::de::MapAccess<'de>,
    {
        let capacity = match serde::de::MapAccess::size_hint(&map) {
            Some(0) => return Ok(BoundedValue::Map(Vec::new())),
            Some(count) => {
                if !items_within(count, self.depth) {
                    return Err(serde::de::Error::custom("map exceeds bounds"));
                }
                count
            },
            None => {
                if self.depth >= webauthn::cbor::DEPTH_MAX {
                    return Err(serde::de::Error::custom("map exceeds depth"));
                }
                0
            },
        };
        let mut entries = Vec::with_capacity(capacity);
        while let Some(key) =
            serde::de::MapAccess::next_key_seed(&mut map, BoundedSeed { depth: self.depth + 1 })?
        {
            if !items_within(entries.len() + 1, self.depth) {
                return Err(serde::de::Error::custom("map exceeds bounds"));
            }
            let value = serde::de::MapAccess::next_value_seed(
                &mut map,
                BoundedSeed { depth: self.depth + 1 },
            )?;
            entries.push((key, value));
        }
        Ok(BoundedValue::Map(entries))
    }
}

pub fn run(data: &[u8]) {
    let mut reader = webauthn::cbor::Reader::new(data);
    let ours = reader.skip(0).map(|()| reader.position()).ok();
    assert_eq!(ours, reference(data), "{data:02x?}");
}

fn reference(data: &[u8]) -> Option<usize> {
    let mut rest = data;
    let BoundedRoot(value) = ciborium::de::from_reader_with_recursion_limit::<BoundedRoot, _>(
        &mut rest,
        CIBORIUM_RECURSION_MAX,
    )
    .ok()?;
    assert!(rest.len() <= data.len());
    let length = data.len() - rest.len();
    assert!(length > 0);
    ENCODE_SCRATCH.with(|scratch| {
        let mut encoded = scratch.borrow_mut();
        encoded.clear();
        ciborium::ser::into_writer(&value, &mut *encoded)
            .unwrap_or_else(|error| unreachable!("a decoded value encodes: {error}"));
        (encoded.as_slice() == &data[..length]).then_some(length)
    })
}

fn items_within(count: usize, depth: usize) -> bool {
    assert!(depth <= webauthn::cbor::DEPTH_MAX);
    if count == 0 {
        return true;
    }
    if depth >= webauthn::cbor::DEPTH_MAX {
        return false;
    }
    u64::try_from(count).is_ok_and(|count| count <= webauthn::cbor::ITEMS_MAX)
}

#[cfg(test)]
mod tests {
    #[test]
    fn bounded_reference_matches_webauthn_reader_across_edge_cases() {
        let cases: &[&[u8]] = &[
            &[0x00],
            &[0x1b, 0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
            &[0x1b, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
            &[0x3b, 0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
            &[0x3b, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
            &[0xf4],
            &[0xf5],
            &[0xf6],
            &[0xf7],
            &[0xf9, 0x3c, 0x00],
            &[0xfa, 0x3f, 0x80, 0x00, 0x00],
            &[0xfb, 0x3f, 0xf0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
            &[0xc0, 0x61, 0x61],
            &[0xc2, 0x41, 0x01],
            &[0xc3, 0x41, 0x01],
            &[0x9f, 0xff],
            &[0x9f, 0x01, 0xff],
            &[0xbf, 0xff],
            &[0xbf, 0x01, 0x02, 0xff],
            &[0x18, 0x00],
            &[0x81, 0x81, 0x81, 0x81, 0x80],
            &[0x81, 0x81, 0x81, 0x81, 0x81, 0x00],
            &[0x81, 0x81, 0x81, 0x81, 0xa0],
            &[0x81, 0x81, 0x81, 0x81, 0xa1, 0x00, 0x00],
            &[
                0x90, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c,
                0x0d, 0x0e, 0x0f,
            ],
            &[
                0x91, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c,
                0x0d, 0x0e, 0x0f, 0x10,
            ],
        ];
        for bytes in cases {
            super::run(bytes);
        }

        let mut big_indefinite = vec![0x9f];
        big_indefinite.extend(std::iter::repeat_n(0x00, 100));
        big_indefinite.push(0xff);
        super::run(&big_indefinite);
        assert_eq!(super::reference(&big_indefinite), None);

        let mut big_definite = vec![0x98, 0x64];
        big_definite.extend(std::iter::repeat_n(0x00, 100));
        super::run(&big_definite);
        assert_eq!(super::reference(&big_definite), None);
    }
}
