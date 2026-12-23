pub const REDACTED: &str = "[REDACTED]";
const REDACTED_UNCLOSED: &[u8] = REDACTED.as_bytes().split_last().unwrap().1;

const SEED_WORDS_MIN: usize = 12;
const SEED_WORD_BYTES: std::ops::RangeInclusive<usize> = 3..=8;
const SEED_GAP_BYTES_MAX: usize = 8;
const VALUE_BYTES_MIN: usize = 4;
const CREDENTIALS_BYTES_MAX: usize = 2_048;

const PEM_BEGIN: &str = "-----BEGIN ";
const PEM_END: &str = "-----END ";
const PEM_PRIVATE: &str = "PRIVATE KEY";

struct Shape {
    prefix: &'static str,
    rest_bytes_min: usize,
}

const fn shape(prefix: &'static str, rest_bytes_min: usize) -> Shape {
    Shape { prefix, rest_bytes_min }
}

const TOKENS: [Shape; 46] = [
    shape("ghp_", 20),
    shape("gho_", 20),
    shape("ghu_", 20),
    shape("ghs_", 20),
    shape("ghr_", 20),
    shape("github_pat_", 20),
    shape("glpat-", 16),
    shape("glsa_", 16),
    shape("glc_", 16),
    shape("gmcp_", 16),
    shape("gana_", 16),
    shape("gapr_", 16),
    shape("sk-", 16),
    shape("sk_live_", 12),
    shape("sk_test_", 12),
    shape("rk_live_", 12),
    shape("whsec_", 12),
    shape("xoxa-", 10),
    shape("xoxb-", 10),
    shape("xoxe-", 10),
    shape("xoxp-", 10),
    shape("xoxr-", 10),
    shape("xoxs-", 10),
    shape("xapp-", 10),
    shape("AKIA", 16),
    shape("ASIA", 16),
    shape("AIza", 30),
    shape("ya29.", 16),
    shape("npm_", 20),
    shape("pypi-", 16),
    shape("hf_", 20),
    shape("dop_v1_", 20),
    shape("tskey-", 10),
    shape("eyJ", 16),
    shape("AGE-SECRET-KEY-", 16),
    shape("nsec1", 50),
    shape("xprv", 100),
    shape("yprv", 100),
    shape("zprv", 100),
    shape("tprv", 100),
    shape("uprv", 100),
    shape("vprv", 100),
    shape("0201036c6e64", 32),
    shape("AgEDbG5k", 32),
    shape("cashuA", 32),
    shape("cashuB", 32),
];

const SENSITIVE_NAMES: [&str; 25] = [
    "accesskey",
    "apikey",
    "auth",
    "authorization",
    "bearer",
    "cookie",
    "credential",
    "credentials",
    "encryptionkey",
    "macaroon",
    "mnemonic",
    "passphrase",
    "passwd",
    "password",
    "preimage",
    "privatekey",
    "privkey",
    "pwd",
    "secret",
    "secretkey",
    "seed",
    "seedphrase",
    "signingkey",
    "token",
    "xprv",
];

fn is_token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b'+' | b'/' | b'=' | b'~')
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn run(bytes: &[u8], from: usize, holds: impl Fn(u8) -> bool) -> usize {
    bytes[from..].iter().take_while(|byte| holds(**byte)).count()
}

fn private_key(text: &str, at: usize) -> Option<usize> {
    let rest = text[at..].strip_prefix(PEM_BEGIN)?;
    let label_end = rest.find("-----")?;
    if !rest[..label_end].contains(PEM_PRIVATE) {
        return None;
    }
    let body = at + PEM_BEGIN.len() + label_end;
    Some(text[body..].find(PEM_END).map_or(text.len(), |end| {
        let closing = body + end + PEM_END.len();
        text[closing..].find("-----").map_or(text.len(), |dashes| closing + dashes + 5)
    }))
}

fn known_token(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    if at > 0 && is_word_byte(bytes[at - 1]) {
        return None;
    }
    let shape = TOKENS.iter().find(|shape| text[at..].starts_with(shape.prefix))?;
    let rest_at = at + shape.prefix.len();
    let rest_bytes = run(bytes, rest_at, is_token_byte);
    (rest_bytes >= shape.rest_bytes_min).then_some(rest_at + rest_bytes)
}

fn raw_key(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    if at > 0 && is_word_byte(bytes[at - 1]) {
        return None;
    }
    let end = at + run(bytes, at, is_word_byte);
    let word = &bytes[at..end];
    let is_base58 =
        |byte: &u8| byte.is_ascii_alphanumeric() && !matches!(byte, b'0' | b'O' | b'I' | b'l');
    let is_wif = match word.first() {
        Some(b'5' | b'9') => word.len() == 51,
        Some(b'K' | b'L' | b'c') => word.len() == 52,
        _ => false,
    };
    let mixed = word.iter().any(u8::is_ascii_lowercase) && word.iter().any(u8::is_ascii_uppercase);
    (is_wif && mixed && word.iter().all(is_base58)).then_some(end)
}

fn url_password(text: &str, at: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    if !text[at..].starts_with("://") || at == 0 || !bytes[at - 1].is_ascii_alphanumeric() {
        return None;
    }
    let start = at + "://".len();
    let in_url = |byte: u8| {
        !byte.is_ascii_whitespace() && !matches!(byte, b'"' | b'\'' | b'<' | b'>' | b'`')
    };
    let url = &bytes[start..bytes.len().min(start + CREDENTIALS_BYTES_MAX)];
    let url = &url[..run(url, 0, in_url)];
    let authority = &url[..run(url, 0, |byte| !matches!(byte, b'/' | b'?' | b'#'))];
    let colon = authority.iter().position(|byte| *byte == b':');
    let is_host = !authority.contains(&b'@')
        && colon.is_none_or(|colon| authority[colon + 1..].iter().all(u8::is_ascii_digit));
    let credentials = if is_host { authority } else { url };
    let host_at = credentials.iter().rposition(|byte| *byte == b'@')?;
    let password = colon.filter(|colon| *colon < host_at).map_or(0, |colon| colon + 1);
    (password < host_at).then_some((start + password, start + host_at))
}

fn is_sensitive_name(name: &str) -> bool {
    let plain: String =
        name.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
    SENSITIVE_NAMES.iter().any(|sensitive| {
        plain.strip_suffix(sensitive).is_some_and(|before| {
            before.is_empty() || {
                let bytes = name.as_bytes();
                let letters = sensitive.len();
                let mut seen = 0;
                let mut start = bytes.len();
                while seen < letters {
                    start -= 1;
                    if bytes[start].is_ascii_alphanumeric() {
                        seen += 1;
                    }
                }
                matches!(bytes[start - 1], b'_' | b'-' | b'.')
                    || (bytes[start].is_ascii_uppercase() && bytes[start - 1].is_ascii_lowercase())
            }
        })
    })
}

#[derive(Clone, Copy)]
enum Quote {
    Plain(u8),
    Escaped(u8),
}

fn skip_quote(bytes: &[u8], at: usize) -> (usize, Option<Quote>) {
    let slashes = run(bytes, at, |byte| byte == b'\\');
    let quoted = at + slashes;
    match bytes.get(quoted) {
        Some(&quote @ (b'"' | b'\'' | b'`')) if slashes == 0 => {
            (quoted + 1, Some(Quote::Plain(quote)))
        },
        Some(&quote @ (b'"' | b'\'' | b'`')) => (quoted + 1, Some(Quote::Escaped(quote))),
        _ => (at, None),
    }
}

fn skip_spaces(bytes: &[u8], at: usize) -> usize {
    at + run(bytes, at, |byte| byte == b' ')
}

const fn is_name_joint(byte: u8) -> bool {
    matches!(byte, b'-' | b'.')
}

fn named_value(text: &str, at: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    if !bytes[at].is_ascii_alphabetic() {
        return None;
    }
    let joints = bytes[..at].iter().rev().take_while(|byte| is_name_joint(**byte)).count();
    if bytes[..at - joints].last().is_some_and(|byte| is_word_byte(*byte)) {
        return None;
    }
    let name_end = at + run(bytes, at, |byte| is_word_byte(byte) || is_name_joint(byte));
    let name = &text[at..name_end];
    if !is_sensitive_name(name) {
        return None;
    }
    let (after_name, _) = skip_quote(bytes, name_end);
    let separator = skip_spaces(bytes, after_name);
    let after_separator = match bytes.get(separator) {
        Some(b'=' | b':') => {
            separator + 1 + run(bytes, separator + 1, |byte| matches!(byte, b'>' | b'='))
        },
        Some(_) if bytes[..at].ends_with(b"--") && separator > name_end => separator,
        _ => return None,
    };
    let (start, quote) = skip_quote(bytes, skip_spaces(bytes, after_separator));
    let lower = name.to_ascii_lowercase();
    let takes_line = lower.ends_with("cookie") || lower.ends_with("authorization");
    let end = value_end(bytes, start, quote, takes_line);
    let value = &bytes[start..end];
    let is_redacted = value.strip_suffix(b"]").unwrap_or(value) == REDACTED_UNCLOSED;
    (value.len() >= VALUE_BYTES_MIN && !is_redacted).then_some((start, end))
}

fn value_end(bytes: &[u8], start: usize, quote: Option<Quote>, takes_line: bool) -> usize {
    match quote {
        Some(Quote::Escaped(quote)) => {
            let value = &bytes[start..start + run(bytes, start, |byte| byte != quote)];
            start + value.len() - value.iter().rev().take_while(|byte| **byte == b'\\').count()
        },
        Some(Quote::Plain(quote)) => {
            let mut end = start;
            while end < bytes.len() && bytes[end] != quote {
                end += if bytes[end] == b'\\' { 2 } else { 1 };
            }
            end.min(bytes.len())
        },
        None if takes_line => {
            start + run(bytes, start, |byte| !matches!(byte, b'\n' | b'\r' | b'"' | b'\''))
        },
        None => {
            start
                + run(bytes, start, |byte| {
                    !byte.is_ascii_whitespace()
                        && !matches!(byte, b',' | b';' | b'&' | b'"' | b'\'' | b'}' | b']' | b')')
                })
        },
    }
}

fn bearer(text: &str, at: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    if at > 0 && is_word_byte(bytes[at - 1]) {
        return None;
    }
    let scheme = ["bearer ", "basic "].into_iter().find(|scheme| {
        bytes
            .get(at..at + scheme.len())
            .is_some_and(|found| found.eq_ignore_ascii_case(scheme.as_bytes()))
    })?;
    let start = skip_spaces(bytes, at + scheme.len());
    let length = run(bytes, start, is_token_byte);
    let has_digit = bytes[start..start + length].iter().any(u8::is_ascii_digit);
    (length >= 16 && has_digit).then_some((start, start + length))
}

fn seed_phrase(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    if at > 0 && bytes[at - 1].is_ascii_alphanumeric() {
        return None;
    }
    let mut words = 0;
    let mut end = at;
    let mut next = at;
    loop {
        let length = run(bytes, next, |byte| byte.is_ascii_lowercase());
        let stops = bytes.get(next + length).is_none_or(|byte| !is_word_byte(*byte));
        if !SEED_WORD_BYTES.contains(&length) || !stops {
            break;
        }
        words += 1;
        end = next + length;
        let gap = run(bytes, end, |byte| {
            byte.is_ascii_digit()
                || matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | b',' | b'.' | b')' | b'"' | b'\'')
        });
        if gap == 0 || gap > SEED_GAP_BYTES_MAX {
            break;
        }
        next = end + gap;
    }
    (words >= SEED_WORDS_MIN).then_some(end)
}

fn secret_at(text: &str, at: usize) -> Option<(usize, usize)> {
    private_key(text, at)
        .or_else(|| known_token(text, at))
        .or_else(|| raw_key(text, at))
        .or_else(|| seed_phrase(text, at))
        .map(|end| (at, end))
        .or_else(|| url_password(text, at))
        .or_else(|| named_value(text, at))
        .or_else(|| bearer(text, at))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redaction {
    pub text: String,
    pub count: usize,
}

const KEY_LINE_BYTES_MIN: usize = 40;

fn is_key_line(text: &str) -> bool {
    let line = text.trim();
    let has = |wanted: fn(&u8) -> bool| line.as_bytes().iter().any(wanted);
    line.len() >= KEY_LINE_BYTES_MIN
        && line
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'='))
        && has(u8::is_ascii_uppercase)
        && has(u8::is_ascii_lowercase)
        && has(u8::is_ascii_digit)
}

#[must_use]
pub fn redact(text: &str) -> Redaction {
    if is_key_line(text) {
        return Redaction { text: REDACTED.to_owned(), count: 1 };
    }
    let mut out = String::with_capacity(text.len());
    let mut count = 0;
    let mut copied = 0;
    let mut at = 0;
    while at < text.len() {
        if !text.is_char_boundary(at) {
            at += 1;
            continue;
        }
        match secret_at(text, at) {
            Some((start, end)) => {
                assert!(copied <= start && start < end);
                let end = text.ceil_char_boundary(end);
                out.push_str(&text[copied..start]);
                out.push_str(REDACTED);
                count += 1;
                copied = end;
                at = end;
            },
            None => at += 1,
        }
    }
    out.push_str(&text[copied..]);
    Redaction { text: out, count }
}

#[must_use]
pub fn redact_lines(text: &str) -> String {
    let whole = redact(text).text;
    let lines: Vec<String> = whole.split('\n').map(|line| redact(line).text).collect();
    lines.join("\n")
}

pub const EMAIL: &str = "<email>";
pub const IP: &str = "<ip>";
pub const PHONE: &str = "<phone>";
pub const TAX_ID: &str = "<tax-id>";

const PHONE_DIGITS: std::ops::RangeInclusive<usize> = 10..=15;
const TAX_ID_LEN: usize = "000.000.000-00".len();

#[must_use]
pub fn mask_personal(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    let mut copied = 0;
    while at < text.len() {
        if !text.is_char_boundary(at) {
            at += 1;
            continue;
        }
        let Some((end, mask)) = personal_at(text, at) else {
            at += 1;
            continue;
        };
        assert!(copied <= at && at < end && end <= text.len());
        out.push_str(&text[copied..at]);
        out.push_str(mask);
        copied = end;
        at = end;
    }
    out.push_str(&text[copied..]);
    out
}

fn personal_at(text: &str, at: usize) -> Option<(usize, &'static str)> {
    let bytes = text.as_bytes();
    if at > 0 && (bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'.') {
        return None;
    }
    if let Some(end) = email(bytes, at) {
        return Some((end, EMAIL));
    }
    if let Some(end) = tax_id(bytes, at) {
        return Some((end, TAX_ID));
    }
    if let Some(end) = ip(text, at) {
        return Some((end, IP));
    }
    phone(bytes, at).map(|end| (end, PHONE))
}

fn email(bytes: &[u8], at: usize) -> Option<usize> {
    let local = at
        + run(bytes, at, |byte| {
            byte.is_ascii_alphanumeric() || b"._%+-".contains(&byte) || !byte.is_ascii()
        });
    if local == at || bytes.get(local) != Some(&b'@') {
        return None;
    }
    let start = local + 1;
    let domain =
        start + run(bytes, start, |byte| byte.is_ascii_alphanumeric() || b".-".contains(&byte));
    let end = domain - bytes[start..domain].iter().rev().take_while(|b| **b == b'.').count();
    let host = &bytes[start..end];
    let dot = host.iter().rposition(|byte| *byte == b'.')?;
    (dot > 0 && host.len() - dot > 2).then_some(end)
}

fn tax_id(bytes: &[u8], at: usize) -> Option<usize> {
    let found = bytes.get(at..at + TAX_ID_LEN)?;
    let shaped = found.iter().enumerate().all(|(index, byte)| match index {
        3 | 7 => *byte == b'.',
        11 => *byte == b'-',
        _ => byte.is_ascii_digit(),
    });
    let end = at + TAX_ID_LEN;
    (shaped && !bytes.get(end).is_some_and(u8::is_ascii_alphanumeric)).then_some(end)
}

fn ip(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let v4 = at + run(bytes, at, |byte| byte.is_ascii_digit() || byte == b'.');
    let v4_text = text[at..v4].trim_end_matches('.');
    if v4_text.parse::<std::net::Ipv4Addr>().is_ok() {
        return Some(at + v4_text.len());
    }
    let groups = run(bytes, at, |byte| byte.is_ascii_hexdigit() || byte == b':');
    let dotted = run(bytes, at, |byte| byte.is_ascii_hexdigit() || matches!(byte, b':' | b'.'));
    let v6_text = [dotted, groups]
        .into_iter()
        .map(|length| text[at..at + length].trim_end_matches('.'))
        .flat_map(|shown| [Some(shown), shown.strip_suffix(':')])
        .flatten()
        .filter(|shown| !bytes.get(at + shown.len()).is_some_and(|byte| is_word_byte(*byte)))
        .find(|shown| shown.parse::<std::net::Ipv6Addr>().is_ok())?;
    let digits = v6_text.bytes().filter(u8::is_ascii_hexdigit).count();
    (digits > 2).then_some(at + v6_text.len())
}

fn phone(bytes: &[u8], at: usize) -> Option<usize> {
    if bytes[at] != b'+' {
        return None;
    }
    let shown =
        at + 1 + run(bytes, at + 1, |byte| byte.is_ascii_digit() || b" -()".contains(&byte));
    let last = bytes[at + 1..shown].iter().rposition(u8::is_ascii_digit)?;
    let end = at + 1 + last + 1;
    let digits = bytes[at + 1..end].iter().filter(|byte| byte.is_ascii_digit()).count();
    PHONE_DIGITS.contains(&digits).then_some(end)
}

fn one_byte_per_invalid(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        text.push_str(chunk.valid());
        text.extend(std::iter::repeat_n('?', chunk.invalid().len()));
    }
    assert_eq!(text.len(), bytes.len());
    text
}

fn secret_spans(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut spans = Vec::new();
    let mut line_start = 0;
    for line in text.split_inclusive('\n') {
        if is_key_line(line) {
            spans.push(line_start..line_start + line.trim_end().len());
        }
        line_start += line.len();
    }
    let mut at = 0;
    while at < text.len() {
        if !text.is_char_boundary(at) {
            at += 1;
            continue;
        }
        match secret_at(text, at) {
            Some((start, end)) => {
                assert!(start < end);
                spans.push(start..end);
                at = end;
            },
            None => at += 1,
        }
    }
    spans
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Masked {
    pub bytes: Vec<u8>,
    pub count: usize,
}

#[must_use]
pub fn mask_between(before: &[u8], bytes: &[u8], after: &[u8]) -> Masked {
    let whole = one_byte_per_invalid(&[before, bytes, after].concat());
    let shown = before.len()..before.len() + bytes.len();
    let mut masked = bytes.to_vec();
    let mut count = 0;
    for span in secret_spans(&whole) {
        let start = span.start.max(shown.start);
        let end = span.end.min(shown.end);
        if start >= end {
            continue;
        }
        let hidden = &mut masked[start - shown.start..end - shown.start];
        hidden.fill(b'*');
        if let Some(label) = hidden.get_mut(..REDACTED.len()) {
            label.copy_from_slice(REDACTED.as_bytes());
        }
        count += 1;
    }
    assert_eq!(masked.len(), bytes.len());
    Masked { bytes: masked, count }
}

#[must_use]
pub fn redact_named(name: &str, value: &str) -> Redaction {
    if !value.is_empty() && is_sensitive_name(name) {
        return Redaction { text: REDACTED.to_owned(), count: 1 };
    }
    redact(value)
}
