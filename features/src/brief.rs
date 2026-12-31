pub const TITLE_CHARS_MAX: usize = 256;
pub const BODY_BYTES_MAX: usize = 60_000;
const ZERO_WIDTH_SPACE: char = '\u{200b}';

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

pub(crate) fn quiet(text: &str) -> String {
    let mut quiet = String::with_capacity(text.len());
    for found in text.chars() {
        quiet.push(found);
        if found == '@' {
            quiet.push(ZERO_WIDTH_SPACE);
        }
    }
    quiet.replace("<!--", "&lt;!--")
}

pub(crate) fn line(text: &str) -> String {
    quiet(text).replace('\n', " ")
}

pub(crate) fn section(out: &mut String, heading: &str, text: &str) {
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    out.push_str("## ");
    out.push_str(heading);
    out.push_str("\n\n");
    out.push_str(text.trim_end());
}

pub(crate) fn titled(text: &str) -> String {
    let mut title = line(text);
    if let Some((end, _)) = title.char_indices().nth(TITLE_CHARS_MAX) {
        title.truncate(end);
    }
    title
}

pub(crate) fn plan(
    option: &database::queries::reviews::SolutionOption,
    clean: fn(&str) -> String,
) -> String {
    let line = |text: &str| line(&clean(text));
    format!(
        "**{}**\n\n{}\n\n- Impact: {}\n- Scope: {}\n- Risk ({}): {}",
        line(option.title.as_str()),
        quiet(&clean(&option.summary)),
        line(&option.impact),
        line(&option.scope),
        option.risk_level.label(),
        line(&option.risk)
    )
}

pub(crate) fn not_taken(
    options: &[database::queries::reviews::SolutionOption],
    chosen: usize,
    clean: fn(&str) -> String,
) -> String {
    let line = |text: &str| line(&clean(text));
    let others: Vec<String> = options
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != chosen)
        .map(|(_, other)| format!("- **{}**: {}", line(other.title.as_str()), line(&other.summary)))
        .collect();
    others.join("\n")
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

    #[test]
    fn what_an_agent_writes_notifies_nobody_and_hides_nothing() {
        assert_eq!(super::quiet("ask @alice"), "ask @\u{200b}alice");
        assert_eq!(super::quiet("<!-- hidden -->"), "&lt;!-- hidden -->");
        assert_eq!(super::line("a\nb"), "a b");
    }
}
