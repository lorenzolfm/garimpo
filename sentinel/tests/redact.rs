fn redacted(text: &str) -> String {
    sentinel::redact::redact(text).text
}

const SEED: &str = "abandon ability able about above absent absorb abstract absurd abuse access \
                    accident";

#[test]
fn known_secret_shapes_are_redacted() {
    let repeated = |text: &str, count: usize| text.repeat(count);
    let glsa = format!("glsa_{}", repeated("aB3", 12));
    let github = format!("ghp_{}", repeated("aB3", 12));
    let xprv = format!("xprv{}", repeated("aB3d", 27));
    let wif = format!("K{}", repeated("aB3", 17));
    let jwt = format!("eyJ{}.eyJ{}.{}", repeated("aB3", 8), repeated("aB3", 8), repeated("aB3", 8));
    let macaroon = format!("0201036c6e64{}", repeated("ab", 40));
    let analyst = format!("gana_{}", repeated("aB3", 14));
    let pairing = format!("gapr_{}", repeated("aB3", 14));
    for secret in [&analyst, &pairing, &glsa, &github, &xprv, &wif, &jwt, &macaroon] {
        assert_eq!(redacted(&format!("using {secret} now")), "using [REDACTED] now");
        assert_eq!(redacted(&format!("{{\"k\":\"{secret}\"}}")), "{\"k\":\"[REDACTED]\"}");
    }
    for (text, expected) in [
        ("password=hunter2 user=elo", "password=[REDACTED] user=elo"),
        (r#"{"api_key": "a\"bcdef", "n": 1}"#, r#"{"api_key": "[REDACTED]", "n": 1}"#),
        (r#"body="{\"dbPassword\":\"hunter2\"}""#, r#"body="{\"dbPassword\":\"[REDACTED]\"}""#),
        ("db.password: hunter2", "db.password: [REDACTED]"),
        ("run --password hunter2 --port 80", "run --password [REDACTED] --port 80"),
        ("Authorization: Bearer abcdef", "Authorization: [REDACTED]"),
        ("cookie: a=b; session=c\nnext", "cookie: [REDACTED]\nnext"),
        ("sent bearer abcdefgh12345678.x", "sent bearer [REDACTED]"),
        ("postgres://elo:hunter2@db:5432/elo", "postgres://elo:[REDACTED]@db:5432/elo"),
        ("redis://:p@ss/word@host/0", "redis://:[REDACTED]@host/0"),
        ("amqp://user:p/ss@host/0", "amqp://user:[REDACTED]@host/0"),
        ("https://abcdef@host/x", "https://[REDACTED]@host/x"),
        (
            "-----BEGIN EC PRIVATE KEY-----\nabc\n-----END EC PRIVATE KEY----- tail",
            "[REDACTED] tail",
        ),
        ("-----BEGIN PRIVATE KEY-----\\nabc", "[REDACTED]"),
        ("  MHcCAQEEIBkg4LVWM9nuwNSk3yByxZpYRTBnVJk5oMcGCCqGSM49\n", "[REDACTED]"),
    ] {
        assert_eq!(redacted(text), expected, "{text}");
    }
    assert_eq!(redacted(&format!("words: {SEED}.")), "words: [REDACTED].");
    let numbered: Vec<String> =
        SEED.split(' ').enumerate().map(|(at, word)| format!("{}. {word}", at + 1)).collect();
    assert_eq!(redacted(&numbered.join(" ")), "1. [REDACTED]");
    let quoted = format!("[\"{}\"]", SEED.replace(' ', "\",\""));
    assert_eq!(redacted(&quoted), "[\"[REDACTED]\"]");
    assert_eq!(sentinel::redact::redact("password=hunter2 token=abcdef").count, 2);
    assert_eq!(sentinel::redact::redact_named("db.password", "x").text, "[REDACTED]");
}

#[test]
fn a_long_hostile_line_is_read_in_time() {
    for part in ["a", "abandon ", "token=", "\\\"", "://", "bearer ", "-----BEGIN ", "eyJ."] {
        let line = part.repeat(256 * 1024 / part.len());
        let started = std::time::Instant::now();
        let found = sentinel::redact::redact(&line);
        assert!(found.text.len() <= line.len() * 4);
        assert!(started.elapsed() < std::time::Duration::from_secs(5), "{part:?}");
    }
}

#[test]
fn ordinary_lines_are_kept() {
    for line in [
        "",
        "level=info msg=\"block 840000 connected\" txid=4a5e1e4baab89f3a32518a88c31bc87f",
        "GET https://host:8080/@user/path?x=a@b 200 12ms",
        "token_count=1234 tokens=99 author=lorenzo oauth flow",
        "password authentication failed for user elo",
        "the quick brown fox jumps over a lazy dog and then it goes to sleep",
        "caf\u{e9} \u{1f980} 日本語",
    ] {
        assert_eq!(redacted(line), line);
    }
}

proptest::proptest! {
    #[test]
    fn a_named_secret_never_survives_its_surroundings(
        before in "[ -~\u{e9}]{0,20}",
        after in "[ -~\u{e9}]{0,20}",
    ) {
        let text = format!("{before} password=Zq7Zq7Zq7 {after}");
        proptest::prop_assert!(!redacted(&text).contains("Zq7Zq7Zq7"), "{}", redacted(&text));
    }

    #[test]
    fn any_text_is_redacted_without_a_panic(text in "\\PC{0,200}") {
        let once = sentinel::redact::redact(&text);
        proptest::prop_assert!(once.count > 0 || once.text == text);
    }
}

const SECRET: &str = "ghp_0123456789abcdefghijABCDEFGHIJ012345";

#[test]
fn a_masked_window_keeps_its_length_and_every_other_byte() {
    let log = format!("one\ntoken {SECRET} end\n\u{e9}\n");
    let masked = sentinel::redact::mask_between(b"", log.as_bytes(), b"");
    assert_eq!(masked.count, 1);
    assert_eq!(masked.bytes.len(), log.len());
    let text = String::from_utf8(masked.bytes).unwrap();
    assert!(text.starts_with("one\ntoken [REDACTED]***"), "{text}");
    assert!(text.ends_with(" end\n\u{e9}\n"), "{text}");

    let clean = sentinel::redact::mask_between(b"a", b"plain \xff text", b"b");
    assert_eq!(clean, sentinel::redact::Masked { bytes: b"plain \xff text".to_vec(), count: 0 });
}

#[test]
fn a_secret_cut_by_the_window_stays_hidden_wherever_the_cut_is() {
    let log = format!("password={SECRET}\nnext line\n");
    let bytes = log.as_bytes();
    for cut in 0..=bytes.len() {
        let (head, tail) = bytes.split_at(cut);
        let shown_head = sentinel::redact::mask_between(b"", head, tail).bytes;
        let shown_tail = sentinel::redact::mask_between(head, tail, b"").bytes;
        let shown = String::from_utf8([shown_head, shown_tail].concat()).unwrap();
        assert_eq!(shown.len(), log.len());
        assert!(shown.starts_with("password="), "{cut}: {shown}");
        assert!(shown.ends_with("\nnext line\n"), "{cut}: {shown}");
        for piece in ["0123", "6789", "abcd", "ABCD", "2345"] {
            assert!(!shown.contains(piece), "{cut}: {shown}");
        }
    }
}

#[test]
fn the_body_of_a_private_key_is_hidden_on_its_own() {
    let line = "MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7";
    let log = format!("{line}\n{line}\nok\n");
    let shown = sentinel::redact::mask_between(b"", log.as_bytes(), b"").bytes;
    let shown = String::from_utf8(shown).unwrap();
    assert!(!shown.contains("MIIE"), "{shown}");
    assert!(shown.ends_with("*\nok\n"), "{shown}");
}

#[test]
fn personal_data_is_masked_and_ordinary_text_is_kept() {
    let cases = [
        ("user ana.silva+x@example.com.br failed.", "user <email> failed."),
        ("from 10.1.2.3:8080 refused", "from <ip>:8080 refused"),
        ("peer 2001:db8::ff00:42:8329 gone", "peer <ip> gone"),
        ("peer 2001:db8::1: refused", "peer <ip>: refused"),
        ("peer 2001:db8::1.Retrying", "peer <ip>.Retrying"),
        ("peer [2001:db8::1]:443 gone.", "peer [<ip>]:443 gone."),
        ("peer ::ffff:203.0.113.9 gone, 10.0.0.1.", "peer <ip> gone, <ip>."),
        ("call +55 (48) 99999-1234 now", "call <phone> now"),
        ("cpf 123.456.789-09 rejected", "cpf <tax-id> rejected"),
        ("at 12:34:56 crate::foo::bar v1.2.3 a@b", "at 12:34:56 crate::foo::bar v1.2.3 a@b"),
        ("ação falhou às 10:20", "ação falhou às 10:20"),
        ("", ""),
    ];
    for (text, expected) in cases {
        assert_eq!(sentinel::redact::mask_personal(text), expected);
        assert_eq!(sentinel::redact::mask_personal(expected), expected);
    }
}

#[test]
fn redacting_twice_changes_nothing_more() {
    for text in ["password=hunter2hunter2 next", "{\"token\": \"hunter2hunter2\"}"] {
        let once = redacted(text);
        assert!(once.contains("[REDACTED]") && !once.contains("hunter2"), "{once}");
        assert_eq!(redacted(&once), once);
        assert_eq!(sentinel::redact::redact_lines(text), once);
    }
    let cookie = redacted("Cookie: [REDACTED]; session=Zq7Zq7Zq7");
    assert!(!cookie.contains("Zq7"), "{cookie}");
}
