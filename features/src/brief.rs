pub const TITLE_CHARS_MAX: usize = 256;
pub const BODY_BYTES_MAX: usize = 60_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidDraft(&'static str);

impl std::fmt::Display for InvalidDraft {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for InvalidDraft {}

impl Draft {
    pub fn parse(title: &str, body: &str) -> Result<Self, InvalidDraft> {
        let title = title.trim();
        let body = body.replace("\r\n", "\n");
        let body = body.trim();
        if title.is_empty() || title.chars().count() > TITLE_CHARS_MAX {
            return Err(InvalidDraft("the title must have 1 to 256 characters"));
        }
        if title.chars().any(char::is_control) {
            return Err(InvalidDraft("the title must be one line"));
        }
        if body.is_empty() || body.len() > BODY_BYTES_MAX {
            return Err(InvalidDraft("the text must have 1 to 60000 bytes"));
        }
        Ok(Self { title: title.to_owned(), body: body.to_owned() })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_draft_is_one_title_line_and_a_bounded_text() {
        let draft = super::Draft::parse(" Fix it ", "a\r\nb\n").unwrap();
        assert_eq!((draft.title.as_str(), draft.body.as_str()), ("Fix it", "a\nb"));
        let long = "é".repeat(super::TITLE_CHARS_MAX);
        assert!(super::Draft::parse(&long, "a").is_ok());
        for (title, body) in [
            (" ", "a".to_owned()),
            ("a\nb", "a".to_owned()),
            (format!("{long}a").as_str(), "a".to_owned()),
            ("a", " \n".to_owned()),
            ("a", "b".repeat(super::BODY_BYTES_MAX + 1)),
        ] {
            assert!(super::Draft::parse(title, &body).is_err(), "{title:?}");
        }
    }
}
