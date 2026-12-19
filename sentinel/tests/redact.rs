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
    for secret in [&glsa, &github, &xprv, &wif, &jwt, &macaroon] {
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
