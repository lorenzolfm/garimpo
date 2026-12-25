pub(super) const SERVICE: &str = "resource.service.name";
pub(super) const SELECTED: &str = "name, status, kind, resource.service.name";

const QUOTES: [char; 2] = ['"', '`'];
const SYMBOLS: [&str; 17] =
    ["&&", "||", "=~", "!~", "!=", ">=", "<=", "=", ">", "<", "!", "+", "-", "*", "/", "%", "^"];
const ATTRIBUTE_SCOPES: [&str; 5] = [".", "span.", "resource.", "event.", "instrumentation."];
const WORDS: [&str; 29] = [
    "name",
    "status",
    "statusMessage",
    "kind",
    "duration",
    "span:name",
    "span:status",
    "span:statusMessage",
    "span:kind",
    "span:duration",
    "span:id",
    "event:name",
    "event:timeSinceStart",
    "instrumentation:name",
    "instrumentation:version",
    "error",
    "ok",
    "unset",
    "unspecified",
    "internal",
    "server",
    "client",
    "producer",
    "consumer",
    "true",
    "false",
    "nil",
    "minInt",
    "maxInt",
];

const fn continues_word(character: char) -> bool {
    crate::scope::lex::continues_name(character) || matches!(character, '.' | ':' | '-')
}

fn is_allowed(word: &str) -> bool {
    let is_attribute = ATTRIBUTE_SCOPES.iter().any(|scope| {
        word.strip_prefix(scope).is_some_and(|rest| {
            rest.starts_with(crate::scope::lex::starts_name) && !rest.contains(':')
        })
    });
    is_attribute || WORDS.contains(&word)
}

pub(super) fn reports(query: &str) -> Option<String> {
    let (_, rest) = query.split_once(SERVICE)?;
    let rest = rest.trim_start();
    let (operator, rest) = match rest.strip_prefix("=~") {
        Some(rest) => ("=~", rest),
        None => ("=", rest.strip_prefix('=')?),
    };
    let (service, _) = rest.trim_start().strip_prefix('"')?.split_once('"')?;
    let is_plain = !service.is_empty() && !service.contains('\\');
    is_plain.then(|| format!(r#"{{ {SERVICE} {operator} "{service}" }}"#))
}

pub(super) fn filter(text: &str) -> Result<String, crate::scope::Refused> {
    let mut cursor = crate::scope::lex::Cursor::new(text)?;
    let mut printed: Vec<String> = Vec::new();
    let mut depth = 0_usize;
    while !cursor.is_done() {
        if cursor.take("(") {
            depth += 1;
            if depth > crate::scope::DEPTH_MAX {
                return Err(crate::scope::Refused::new(format!(
                    "the filter nests over {} deep",
                    crate::scope::DEPTH_MAX
                )));
            }
            printed.push("(".to_owned());
        } else if cursor.rest().starts_with(')') {
            depth = depth
                .checked_sub(1)
                .ok_or_else(|| cursor.unexpected("no more closing parentheses than opening"))?;
            cursor.expect(")")?;
            printed.push(")".to_owned());
        } else if let Some(value) = cursor.string(&QUOTES)? {
            printed.push(crate::scope::lex::quote(&value));
        } else if let Some(number) = cursor.peek_word(
            |first| first.is_ascii_digit(),
            |next| next.is_ascii_alphanumeric() || next == '.',
        ) {
            printed.push(cursor.take_word(number).to_owned());
        } else if let Some(word) = cursor.peek_word(
            |first| crate::scope::lex::starts_name(first) || first == '.',
            continues_word,
        ) {
            if !is_allowed(word) {
                return Err(crate::scope::Refused::new(format!(
                    "{word:?} isn't a field of the span itself: use span. or resource. attributes, \
                     name, status, kind or duration"
                )));
            }
            printed.push(cursor.take_word(word).to_owned());
        } else if let Some(symbol) = cursor.take_symbol(&SYMBOLS) {
            printed.push(symbol.to_owned());
        } else {
            return Err(cursor.unexpected(
                "a span filter, as garimpo writes the braces and the service around it",
            ));
        }
    }
    if depth != 0 {
        return Err(cursor.unexpected("a closing parenthesis"));
    }
    Ok(printed.join(" "))
}
