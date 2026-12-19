use std::fmt::Write as _;

pub(super) struct Cursor<'a> {
    text: &'a str,
    at: usize,
}

const fn is_blank(character: char) -> bool {
    matches!(character, ' ' | '\t' | '\n' | '\r')
}

impl<'a> Cursor<'a> {
    pub(super) fn new(text: &'a str) -> Result<Self, crate::scope::Refused> {
        if text.len() > crate::scope::QUERY_BYTES_MAX {
            return Err(crate::scope::Refused::new(format!(
                "the query is over {} bytes",
                crate::scope::QUERY_BYTES_MAX
            )));
        }
        let mut cursor = Self { text, at: 0 };
        cursor.skip_blanks();
        Ok(cursor)
    }

    pub(super) fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    pub(super) fn is_done(&self) -> bool {
        self.rest().is_empty()
    }

    fn skip_blanks(&mut self) {
        let rest = self.rest();
        self.at += rest.len() - rest.trim_start_matches(is_blank).len();
    }

    fn advance(&mut self, bytes: usize) -> &'a str {
        let taken = &self.rest()[..bytes];
        self.at += bytes;
        self.skip_blanks();
        taken
    }

    pub(super) fn take(&mut self, symbol: &str) -> bool {
        let found = self.rest().starts_with(symbol);
        if found {
            self.advance(symbol.len());
        }
        found
    }

    pub(super) fn expect(&mut self, symbol: &str) -> Result<(), crate::scope::Refused> {
        if self.take(symbol) { Ok(()) } else { Err(self.unexpected(&format!("{symbol:?}"))) }
    }

    pub(super) fn take_symbol(&mut self, symbols: &[&'static str]) -> Option<&'static str> {
        symbols.iter().copied().find(|symbol| self.take(symbol))
    }

    pub(super) fn peek_word(
        &self,
        starts: impl Fn(char) -> bool,
        continues: impl Fn(char) -> bool,
    ) -> Option<&'a str> {
        let rest = self.rest();
        if !rest.starts_with(starts) {
            return None;
        }
        let end = rest.find(|character| !continues(character)).unwrap_or(rest.len());
        assert!(end > 0);
        Some(&rest[..end])
    }

    pub(super) fn take_word(&mut self, word: &str) -> &'a str {
        assert!(self.rest().starts_with(word));
        self.advance(word.len())
    }

    pub(super) fn unexpected(&self, wanted: &str) -> crate::scope::Refused {
        let found = match self.rest().chars().next() {
            None => "the query ends".to_owned(),
            Some('#') => "comments aren't allowed".to_owned(),
            Some(character) => format!("found {character:?}"),
        };
        crate::scope::Refused::new(format!("expected {wanted} at byte {}: {found}", self.at))
    }

    pub(super) fn string(
        &mut self,
        quotes: &[char],
    ) -> Result<Option<String>, crate::scope::Refused> {
        let rest = self.rest();
        let Some(quote) = rest.chars().next().filter(|first| quotes.contains(first)) else {
            return Ok(None);
        };
        let (value, length) = if quote == '`' { raw(rest)? } else { escaped(rest, quote)? };
        self.advance(length);
        Ok(Some(value))
    }
}

fn unterminated() -> crate::scope::Refused {
    crate::scope::Refused::new("a string isn't closed")
}

fn raw(text: &str) -> Result<(String, usize), crate::scope::Refused> {
    let body = &text[1..];
    let end = body.find('`').ok_or_else(unterminated)?;
    let value = &body[..end];
    if value.contains('\r') {
        return Err(crate::scope::Refused::new("a raw string holds a carriage return"));
    }
    Ok((value.to_owned(), end + 2))
}

fn escaped(text: &str, quote: char) -> Result<(String, usize), crate::scope::Refused> {
    let mut value = String::new();
    let mut characters = text.char_indices().skip(1);
    while let Some((at, character)) = characters.next() {
        match character {
            '\n' => return Err(unterminated()),
            '\\' => {
                let (_, kind) = characters.next().ok_or_else(unterminated)?;
                value.push(match kind {
                    'a' => '\u{7}',
                    'b' => '\u{8}',
                    'f' => '\u{c}',
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    'v' => '\u{b}',
                    '\\' => '\\',
                    'x' => code_point(&mut characters, 2)
                        .filter(char::is_ascii)
                        .ok_or_else(unknown_escape)?,
                    'u' => code_point(&mut characters, 4).ok_or_else(unknown_escape)?,
                    'U' => code_point(&mut characters, 8).ok_or_else(unknown_escape)?,
                    other if other == quote => quote,
                    _ => return Err(unknown_escape()),
                });
            },
            closing if closing == quote => return Ok((value, at + closing.len_utf8())),
            other => value.push(other),
        }
    }
    Err(unterminated())
}

fn unknown_escape() -> crate::scope::Refused {
    crate::scope::Refused::new("a string holds an escape that isn't allowed")
}

fn code_point(characters: &mut impl Iterator<Item = (usize, char)>, digits: usize) -> Option<char> {
    let mut code = 0_u32;
    for _ in 0..digits {
        let digit = characters.next()?.1.to_digit(16)?;
        code = code.checked_mul(16)?.checked_add(digit)?;
    }
    char::from_u32(code)
}

pub(super) fn quote(value: &str) -> String {
    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('"');
    for character in value.chars() {
        match character {
            '\\' => quoted.push_str("\\\\"),
            '"' => quoted.push_str("\\\""),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            other if other.is_control() => {
                write!(quoted, "\\u{:04x}", u32::from(other))
                    .unwrap_or_else(|error| unreachable!("a String takes any text: {error}"));
            },
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}

pub(super) const fn starts_name(character: char) -> bool {
    character.is_ascii_alphabetic() || character == '_'
}

pub(super) const fn continues_name(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_'
}
