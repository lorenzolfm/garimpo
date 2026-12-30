const LABEL_CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789-";
const LABEL_EDGE_CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
const LABEL_ALPHA_CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
const LABEL_BYTES_MAX: usize = 64;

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
    let len = bytes.len().min(LABEL_BYTES_MAX);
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

pub fn run(data: &[u8]) {
    let Ok(input) = <Input<'_> as arbitrary::Arbitrary>::arbitrary_take_rest(
        arbitrary::Unstructured::new(data),
    ) else {
        return;
    };
    match input {
        Input::Https { subdomain, domain, tld, port } => {
            let domain = label_from_bytes(&domain, "example", false);
            let tld = label_from_bytes(&tld, "com", true);
            let id = format!("{domain}.{tld}");
            let sub = subdomain.as_deref().map(|raw| label_from_bytes(raw, "app", false));
            let port_text = port.map(|value| value.to_string());
            let origin = build_origin("https", sub.as_deref(), &id, port_text.as_deref());
            check(&id, &origin);
        },
        Input::Localhost { https, subdomain, port } => {
            let scheme = if https { "https" } else { "http" };
            let sub = subdomain.as_deref().map(|raw| label_from_bytes(raw, "app", false));
            let port_text = port.map(|value| value.to_string());
            let origin = build_origin(scheme, sub.as_deref(), "localhost", port_text.as_deref());
            check("localhost", &origin);
        },
        Input::Paired { https, id, subdomain, port } => {
            let scheme = if https { "https" } else { "http" };
            let origin = build_origin(scheme, subdomain, id, port);
            check(id, &origin);
        },
        Input::Raw { id, origin } => {
            check(id, origin);
        },
    }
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
    fn structured_https_and_localhost_reach_relying_party_ok_paths() {
        let https_id = format!(
            "{}.{}",
            crate::relying_party::label_from_bytes(b"app", "example", false),
            crate::relying_party::label_from_bytes(b"io", "com", true)
        );
        let https_origin =
            crate::relying_party::build_origin("https", Some("sub"), &https_id, Some("8443"));
        assert!(webauthn::RelyingParty::new(&https_id, &https_origin).is_ok());
        crate::relying_party::check(&https_id, &https_origin);

        let localhost_origin =
            crate::relying_party::build_origin("http", None, "localhost", Some("3000"));
        assert!(webauthn::RelyingParty::new("localhost", &localhost_origin).is_ok());
        crate::relying_party::check("localhost", &localhost_origin);

        for selector in 0_u8..4 {
            let data = [selector, 0, 1, b'a', 1, b'b', 0, 0, 1, 0x1f, 0x90];
            crate::relying_party::run(&data);
        }
    }
}
