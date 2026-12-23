pub const TITLE_CHARS_MAX: usize = 256;
pub const BODY_BYTES_MAX: usize = 60_000;
pub const LABEL: &str = "garimpo-loop";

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

fn quiet(text: &str) -> String {
    let mut quiet = String::with_capacity(text.len());
    for found in text.chars() {
        quiet.push(found);
        if found == '@' {
            quiet.push(ZERO_WIDTH_SPACE);
        }
    }
    quiet.replace("<!--", "&lt;!--")
}

fn line(text: &str) -> String {
    quiet(text).replace('\n', " ")
}

fn section(out: &mut String, heading: &str, text: &str) {
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    out.push_str("## ");
    out.push_str(heading);
    out.push_str("\n\n");
    out.push_str(text.trim_end());
}

fn evidence(detail: &database::queries::suggestions::Detail, base_url: Option<&str>) -> String {
    let mut lines = Vec::with_capacity(detail.signals.len() + detail.runs.len());
    for run in &detail.runs {
        let id = *run.run_public_id;
        let name = base_url.map_or_else(
            || format!("Run `{id}`"),
            |base| format!("[Run {}]({base}/runs/{id})", *run.run_id),
        );
        lines.push(format!(
            "- {name} ({}, {}): {}",
            run.state.as_str(),
            sentinel::render::when(run.created_at),
            line(&run.note)
        ));
    }
    for signal in &detail.signals {
        let series = signal
            .series
            .as_ref()
            .filter(|series| !matches!(series.as_str(), "" | "{}"))
            .map_or_default(|series| format!(" of {}", sentinel::render::code(series)));
        lines.push(format!(
            "- {}\n  {}{series} was {} from {} to {}:\n  {}",
            line(&signal.note),
            signal.measure.label(),
            signal.observed_value,
            sentinel::render::when(signal.window_start),
            sentinel::render::when(signal.window_end),
            sentinel::render::code(&signal.query)
        ));
    }
    lines.join("\n")
}

#[must_use]
pub fn draft(
    detail: &database::queries::suggestions::Detail,
    chosen: usize,
    base_url: Option<&str>,
) -> Draft {
    let suggestion = &detail.listed.suggestion;
    let option = &detail.options[chosen];
    let mut body = String::new();
    section(&mut body, "Problem", &quiet(&suggestion.problem));
    section(&mut body, "Evidence", &evidence(detail, base_url));
    let plan = format!(
        "**{}**\n\n{}\n\n- Impact: {}\n- Scope: {}\n- Risk ({}): {}",
        line(option.title.as_str()),
        quiet(&option.summary),
        line(&option.impact),
        line(&option.scope),
        option.risk_level.label(),
        line(&option.risk)
    );
    section(&mut body, "What to do", &plan);
    section(&mut body, "Brief", &quiet(&option.brief));
    let others: Vec<String> = detail
        .options
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != chosen)
        .map(|(_, other)| format!("- **{}**: {}", line(other.title.as_str()), line(&other.summary)))
        .collect();
    section(&mut body, "Options not taken", &others.join("\n"));
    let mut title = line(suggestion.title.as_str());
    if let Some((end, _)) = title.char_indices().nth(TITLE_CHARS_MAX) {
        title.truncate(end);
    }
    Draft { title, body }
}

#[must_use]
pub fn footer(suggestion: database::types::Uuidv7, base_url: Option<&str>) -> String {
    let id = *suggestion;
    let origin = base_url.map_or_else(
        || format!("Started by a person from garimpo suggestion `{id}`."),
        |base| format!("Started by a person from [a garimpo suggestion]({base}/suggestions/{id})."),
    );
    format!("---\n\n{origin}\n\n<!-- garimpo-suggestion: {id} -->")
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

    #[test]
    fn the_footer_names_the_suggestion_with_and_without_an_address() {
        let id: database::types::Uuidv7 = "0198b2f0-0000-7000-8000-000000000001".parse().unwrap();
        let marker = "<!-- garimpo-suggestion: 0198b2f0-0000-7000-8000-000000000001 -->";
        assert!(super::footer(id, None).ends_with(marker));
        let linked = super::footer(id, Some("https://garimpo.test"));
        assert!(linked.contains("(https://garimpo.test/suggestions/0198b2f0-"));
        assert!(linked.ends_with(marker));
    }
}
