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
        serde::de::DeserializeSeed::deserialize(BoundedVisitor { depth: 0 }, deserializer).map(Self)
    }
}

struct BoundedVisitor {
    depth: usize,
}

impl BoundedVisitor {
    const fn child(&self) -> Self {
        Self { depth: self.depth + 1 }
    }
}

impl<'de> serde::de::DeserializeSeed<'de> for BoundedVisitor {
    type Value = BoundedValue;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        assert!(self.depth <= webauthn::cbor::DEPTH_MAX);
        deserializer.deserialize_any(self)
    }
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
        let count = count_within::<A::Error>(seq.size_hint(), self.depth)?;
        let mut items = Vec::with_capacity(count);
        for _ in 0..count {
            let item = seq
                .next_element_seed(self.child())?
                .unwrap_or_else(|| unreachable!("an array of {count} holds {count} items"));
            items.push(item);
        }
        Ok(BoundedValue::Array(items))
    }

    fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
    where
        A: serde::de::MapAccess<'de>,
    {
        let count = count_within::<A::Error>(map.size_hint(), self.depth)?;
        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            let entry = map
                .next_entry_seed(self.child(), self.child())?
                .unwrap_or_else(|| unreachable!("a map of {count} holds {count} entries"));
            entries.push(entry);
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

fn count_within<E>(header_count: Option<usize>, depth: usize) -> Result<usize, E>
where
    E: serde::de::Error,
{
    let Some(count) = header_count else {
        return Err(E::custom("an indefinite length is never canonical"));
    };
    if items_within(count, depth) {
        Ok(count)
    } else {
        Err(E::custom("more items or levels than webauthn reads"))
    }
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
    fn the_reference_accepts_only_what_webauthn_reads() {
        let nested = |innermost: &[u8]| [&[0x81; webauthn::cbor::DEPTH_MAX], innermost].concat();
        let zeros = |head: &[u8], count: usize| [head, &vec![0x00; count]].concat();
        let cases: [(Vec<u8>, Option<usize>); 45] = [
            (vec![], None),
            (vec![0x00], Some(1)),
            (vec![0x00, 0xff], Some(1)),
            (vec![0x18, 0x00], None),
            (vec![0x1b, 0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff], Some(9)),
            (vec![0x1b, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], None),
            (vec![0x3b, 0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff], Some(9)),
            (vec![0x3b, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], None),
            (vec![0x41, 0xaa], Some(2)),
            (vec![0x41], None),
            (vec![0x58, 0x01, 0xaa], None),
            (vec![0x5f, 0x41, 0xaa, 0xff], None),
            (vec![0x61, 0x61], Some(2)),
            (vec![0x61, 0xff], None),
            (vec![0x7f, 0x61, 0x61, 0xff], None),
            (vec![0xf4], Some(1)),
            (vec![0xf5], Some(1)),
            (vec![0xf6], None),
            (vec![0xf7], None),
            (vec![0xf9, 0x3c, 0x00], None),
            (vec![0xfa, 0x3f, 0x80, 0x00, 0x00], None),
            (vec![0xfb, 0x3f, 0xf0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], None),
            (vec![0xc0, 0x61, 0x61], None),
            (vec![0xc2, 0x41, 0x01], None),
            (vec![0xc3, 0x41, 0x01], None),
            (vec![0x80], Some(1)),
            (vec![0x82, 0x00], None),
            (vec![0x9f, 0xff], None),
            (vec![0x9f, 0x01, 0xff], None),
            (vec![0xa0], Some(1)),
            (vec![0xa1, 0x01, 0x02], Some(3)),
            (vec![0xa1, 0x01], None),
            (vec![0xbf, 0xff], None),
            (vec![0xbf, 0x01, 0x02, 0xff], None),
            (nested(&[0x00]), Some(5)),
            (nested(&[0x80]), Some(5)),
            (nested(&[0xa0]), Some(5)),
            (nested(&[0x81, 0x00]), None),
            (nested(&[0xa1, 0x00, 0x00]), None),
            (zeros(&[0x90], 16), Some(17)),
            (zeros(&[0x91], 17), None),
            (zeros(&[0x98, 0x64], 100), None),
            (zeros(&[0xb0], 32), Some(33)),
            (zeros(&[0xb1], 34), None),
            ([zeros(&[0x9f], 100), vec![0xff]].concat(), None),
        ];
        for (bytes, expected) in cases {
            assert_eq!(super::reference(&bytes), expected, "{bytes:02x?}");
            super::run(&bytes);
        }
    }
}
