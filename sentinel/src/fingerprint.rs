use sha2::Digest as _;

pub const SCHEME: &str = "sentinel/v1";
pub const BYTES: usize = 8;
pub const HEX_LEN: usize = BYTES * 2;

const _: () = assert!(HEX_LEN == 16);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Fingerprint([u8; BYTES]);

impl Fingerprint {
    #[must_use]
    pub fn of(
        kind: crate::finding::ProbeKind,
        probe: &crate::config::ProbeName,
        subject: &crate::finding::Subject,
        identity: &[(String, String)],
    ) -> Self {
        let mut sorted: Vec<&(String, String)> = identity.iter().collect();
        sorted.sort();
        let mut hasher = sha2::Sha256::new();
        hasher.update(SCHEME.as_bytes());
        for part in [kind.as_str(), probe.as_str(), subject.as_str()] {
            hasher.update([0]);
            hasher.update(part.as_bytes());
        }
        for (key, value) in sorted {
            hasher.update([0]);
            hasher.update(key.as_bytes());
            hasher.update(b"=");
            hasher.update(value.as_bytes());
        }
        Self::from_hash(hasher)
    }

    pub(crate) fn of_alert_labels(labels: &std::collections::BTreeMap<String, String>) -> Self {
        let mut hasher = sha2::Sha256::new();
        for (key, value) in labels {
            for part in [key, value] {
                hasher.update(
                    u64::try_from(part.len())
                        .unwrap_or_else(|_| unreachable!("bounded alert"))
                        .to_le_bytes(),
                );
                hasher.update(part.as_bytes());
            }
        }
        Self::from_hash(hasher)
    }

    fn from_hash(hasher: sha2::Sha256) -> Self {
        let digest = hasher.finalize();
        let mut bytes = [0_u8; BYTES];
        bytes.copy_from_slice(&digest[..BYTES]);
        Self(bytes)
    }

    pub fn parse(hex: &str) -> Result<Self, InvalidFingerprint> {
        decode_hex(hex).map(Self).ok_or(InvalidFingerprint)
    }
}

pub(crate) fn decode_hex<const N: usize>(hex: &str) -> Option<[u8; N]> {
    let (pairs, tail) = hex.as_bytes().as_chunks::<2>();
    if pairs.len() != N || !tail.is_empty() {
        return None;
    }
    let mut decoded = [0; N];
    for (byte, pair) in decoded.iter_mut().zip(pairs) {
        *byte = nibble(pair[0])? * 16 + nibble(pair[1])?;
    }
    Some(decoded)
}

const fn nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

impl std::fmt::Display for Fingerprint {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for byte in self.0 {
            write!(formatter, "{byte:02x}")?;
        }
        Ok(())
    }
}

impl std::str::FromStr for Fingerprint {
    type Err = InvalidFingerprint;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidFingerprint;

impl std::fmt::Display for InvalidFingerprint {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "a fingerprint is {HEX_LEN} lowercase hex characters")
    }
}

impl std::error::Error for InvalidFingerprint {}

impl serde::Serialize for Fingerprint {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> serde::Deserialize<'de> for Fingerprint {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let hex = <String as serde::Deserialize>::deserialize(deserializer)?;
        Self::parse(&hex).map_err(serde::de::Error::custom)
    }
}
