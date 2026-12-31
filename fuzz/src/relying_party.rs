const LABEL_CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789-";
const LABEL_EDGE_CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
const LABEL_ALPHA_CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
const LABEL_BYTES_MAX: usize = 63;
const LABEL_BYTES_TRIED: usize = LABEL_BYTES_MAX + 1;

#[derive(Debug, arbitrary::Arbitrary)]
enum Input<'text> {
    Https { subdomain: Option<Vec<u8>>, domain: Vec<u8>, tld: Vec<u8>, port: Option<u16> },
    Localhost { https: bool, subdomain: Option<Vec<u8>>, port: Option<u16> },
    Paired { https: bool, id: &'text str, subdomain: Option<&'text str>, port: Option<&'text str> },
    Raw { id: &'text str, origin: &'text str },
}

fn label_from_bytes(bytes: &[u8], fallback: &str, alpha_start: bool) -> String {
    if bytes.is_empty() {
        return fallback.to_owned();
    }
    let len = bytes.len().min(LABEL_BYTES_TRIED);
    let mut out = String::with_capacity(len);
    for (index, &byte) in bytes.iter().take(len).enumerate() {
        let alphabet = if index == 0 && alpha_start {
            LABEL_ALPHA_CHARS
        } else if index == 0 || index + 1 == len {
            LABEL_EDGE_CHARS
        } else {
            LABEL_CHARS
        };
        out.push(char::from(alphabet[usize::from(byte) % alphabet.len()]));
    }
    out
}

fn build_origin(scheme: &str, subdomain: Option<&str>, host: &str, port: Option<&str>) -> String {
    let mut origin = String::new();
    origin.push_str(scheme);
    origin.push_str("://");
    if let Some(sub) = subdomain {
        origin.push_str(sub);
        origin.push('.');
    }
    origin.push_str(host);
    if let Some(port) = port {
        origin.push(':');
        origin.push_str(port);
    }
    origin
}

impl Input<'_> {
    fn into_id_and_origin(self) -> (String, String) {
        match self {
            Self::Https { subdomain, domain, tld, port } => {
                let domain = label_from_bytes(&domain, "example", false);
                let tld = label_from_bytes(&tld, "com", true);
                let id = format!("{domain}.{tld}");
                let sub = subdomain.as_deref().map(|raw| label_from_bytes(raw, "app", false));
                let port_text = port.map(|value| value.to_string());
                let origin = build_origin("https", sub.as_deref(), &id, port_text.as_deref());
                (id, origin)
            },
            Self::Localhost { https, subdomain, port } => {
                let scheme = if https { "https" } else { "http" };
                let id = "localhost".to_owned();
                let sub = subdomain.as_deref().map(|raw| label_from_bytes(raw, "app", false));
                let port_text = port.map(|value| value.to_string());
                let origin = build_origin(scheme, sub.as_deref(), &id, port_text.as_deref());
                (id, origin)
            },
            Self::Paired { https, id, subdomain, port } => {
                let scheme = if https { "https" } else { "http" };
                (id.to_owned(), build_origin(scheme, subdomain, id, port))
            },
            Self::Raw { id, origin } => (id.to_owned(), origin.to_owned()),
        }
    }
}

pub fn run(data: &[u8]) {
    let Ok(input) = <Input<'_> as arbitrary::Arbitrary>::arbitrary_take_rest(
        arbitrary::Unstructured::new(data),
    ) else {
        return;
    };
    let (id, origin) = input.into_id_and_origin();
    check(&id, &origin);
}

fn check(id: &str, origin: &str) {
    let Ok(relying_party) = webauthn::RelyingParty::new(id, origin) else {
        return;
    };
    assert_eq!(relying_party.id(), id);
    assert_eq!(relying_party.origin(), origin);
    assert!(!id.is_empty(), "{id}");
    assert!(id.len() <= webauthn::HOST_BYTES_MAX, "{id}");
    assert!(origin.len() <= webauthn::ORIGIN_BYTES_MAX, "{origin}");
    if !origin.starts_with("https://") {
        assert_eq!(id, "localhost", "{origin}");
        assert!(origin.starts_with("http://"), "{origin}");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn each_input_variant_reaches_a_relying_party() {
        let structured_https: &[u8] = &[1, 1, 0, 0, 1, 1, 0, 1, 2, 0, 1, 0x90, 0x1f];
        let structured_localhost: &[u8] = &[0, 1, 1, 0, 0, 1, 0x90, 0x1f];
        for (selector, rest, id, origin) in [
            (0x00, structured_https, "b.c", "https://a.b.c:8080"),
            (0x40, structured_localhost, "localhost", "http://a.localhost:8080"),
            (0x80, b"\x01example.com\x00\x00\x0b", "example.com", "https://example.com"),
            (0xc0, b"example.comhttps://example.com\x0b", "example.com", "https://example.com"),
        ] {
            let data = [&[0, 0, 0, selector], rest].concat();
            let input: crate::relying_party::Input<'_> =
                arbitrary::Arbitrary::arbitrary_take_rest(arbitrary::Unstructured::new(&data))
                    .unwrap();
            let made = input.into_id_and_origin();
            assert_eq!(made, (id.to_owned(), origin.to_owned()));
            assert!(webauthn::RelyingParty::new(id, origin).is_ok(), "{id} at {origin}");
            crate::relying_party::run(&data);
        }
    }

    #[test]
    fn a_label_is_tried_at_its_bound_and_one_byte_past_it() {
        for (length, accepted) in [
            (crate::relying_party::LABEL_BYTES_MAX, true),
            (crate::relying_party::LABEL_BYTES_TRIED, false),
            (crate::relying_party::LABEL_BYTES_TRIED + 1, false),
        ] {
            let label = crate::relying_party::label_from_bytes(&vec![0; length], "app", false);
            assert_eq!(label.len(), length.min(crate::relying_party::LABEL_BYTES_TRIED));
            let id = format!("{label}.com");
            let origin = format!("https://{id}");
            assert_eq!(webauthn::RelyingParty::new(&id, &origin).is_ok(), accepted, "{length}");
        }
    }
}
