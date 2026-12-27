pub const TITLE_CHARS_MAX: usize = 256;
pub const BODY_BYTES_MAX: usize = 60_000;
pub const LABEL: &str = "garimpo-loop";

const FENCE_MIN: usize = 3;
const REMARKS_BYTES_MAX: usize = 6_000;
const SECTION_BYTES_MAX: usize = 64;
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

fn console_url(base_url: Option<&str>) -> Option<sentinel::config::ConsoleUrl> {
    base_url.and_then(|raw| sentinel::config::ConsoleUrl::parse(raw).ok())
}

fn evidence(detail: &database::queries::suggestions::Detail, base_url: Option<&str>) -> String {
    let console = console_url(base_url);
    let mut lines = Vec::with_capacity(detail.signals.len() + detail.runs.len());
    for run in &detail.runs {
        let id = *run.run_public_id;
        let name = console.as_ref().map_or_else(
            || format!("Run `{id}`"),
            |console| format!("[Run {}]({})", *run.run_id, console.run(id)),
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
    lines.extend(detail.pages.iter().map(|page| cited_page(detail, page, base_url)));
    if let Some(design) = &detail.design {
        lines.push(format!(
            "- <{}>, as it was {}{}",
            design.page.url.as_str(),
            sentinel::render::when(design.page.captured_at),
            screens(detail, design, None, base_url)
        ));
        let system = crate::designs::System::stored(&design.page.system_json);
        lines.extend(system.inconsistencies.iter().map(|text| format!("- {}", line(text))));
    }
    lines.join("\n")
}

fn cited_page(
    detail: &database::queries::suggestions::Detail,
    page: &database::queries::tours::PageEvidence,
    base_url: Option<&str>,
) -> String {
    let size = page.viewport.label();
    let screen = console_url(base_url).map_or_else(
        || size.to_owned(),
        |console| {
            let id = *detail.listed.suggestion.public_id;
            format!("[{size}]({})", console.suggestion_screen(id, *page.screen_public_id))
        },
    );
    let mut text = format!(
        "- {}\n  <{}>, {screen}, as it was {}",
        line(&page.note),
        page.url.as_str(),
        sentinel::render::when(page.captured_at)
    );
    if let Some(item) = page.finding_json.as_ref().map(crate::tours::Item::stored) {
        crate::designs::add(
            &mut text,
            format_args!(
                "\n  {}: {}: {}",
                item.area.label(),
                sentinel::render::code(&item.element),
                line(&item.detail)
            ),
        );
    }
    if let Some(measured) = page.measured() {
        crate::designs::add(
            &mut text,
            format_args!("\n  {} was {}", measured.measure.label(), measured.observed),
        );
    }
    text
}

fn comparison(detail: &database::queries::suggestions::Detail) -> String {
    let rows = crate::tours::stored_comparison(&detail.listed.suggestion.comparison_json);
    if rows.is_empty() {
        return String::new();
    }
    let cell = |text: &str| line(text).replace('|', "\\|");
    let mut table = String::from("| | This project | Competitors |\n| --- | --- | --- |\n");
    for row in rows {
        crate::designs::add(
            &mut table,
            format_args!(
                "| {} | {} | {} |\n",
                cell(&row.aspect),
                cell(&row.ours),
                cell(&row.theirs)
            ),
        );
    }
    table
}

fn screens(
    detail: &database::queries::suggestions::Detail,
    design: &database::queries::designs::Design,
    version_id: Option<database::types::DesignVersionId>,
    base_url: Option<&str>,
) -> String {
    let Some(console) = console_url(base_url) else {
        return String::new();
    };
    let id = *detail.listed.suggestion.public_id;
    let links: Vec<String> = design
        .screens_of(version_id)
        .map(|screen| {
            let name = screen.viewport.label();
            format!("[{name}]({})", console.suggestion_screen(id, *screen.public_id))
        })
        .collect();
    format!(" ({})", links.join(", "))
}

fn fenced(language: &str, code: &str) -> String {
    let longest = code.split(|found| found != '`').map(str::len).max().unwrap_or_default();
    let fence = "`".repeat(FENCE_MIN.max(longest + 1));
    format!("{fence}{language}\n{code}\n{fence}")
}

fn remarks(
    design: &database::queries::designs::Design,
    id: database::types::DesignVersionId,
) -> String {
    let mut out = String::new();
    for comment in design.comments_on(None).chain(design.comments_on(Some(id))) {
        let place = if comment.version_id.is_some() { "this design" } else { "the page today" };
        let part = crate::designs::place(comment.region);
        let size = comment.viewport.label();
        let remark = format!("- On {place}, {size}, {part}: {}\n", line(&comment.body));
        if out.len() + remark.len() > REMARKS_BYTES_MAX {
            out.push_str("- More comments are in garimpo.\n");
            break;
        }
        out.push_str(&remark);
    }
    out
}

fn design(
    body: &mut String,
    detail: &database::queries::suggestions::Detail,
    design: &database::queries::designs::Design,
    version: &database::queries::designs::DesignVersion,
    base_url: Option<&str>,
) {
    let mut text = format!(
        "Version {} of this design{}.\n\n{}\n\n- It improves: {}\n- Accessibility checks: {}",
        *version.number,
        screens(detail, design, Some(version.id), base_url),
        quiet(&version.rationale),
        crate::designs::goals(version.improves).join(", "),
        if version.accessible { "passed" } else { "failed" }
    );
    for finding in crate::designs::stored_findings(&version.findings_json) {
        crate::designs::add(
            &mut text,
            format_args!(
                "\n  - {}: {}: {}",
                finding.check.label(),
                sentinel::render::code(&finding.element),
                line(&finding.detail)
            ),
        );
    }
    section(body, "Design", &text);
    let remarks = remarks(design, version.id);
    if !remarks.is_empty() {
        section(body, "Comments", &remarks);
    }
}

#[must_use]
pub fn draft_design(
    detail: &database::queries::suggestions::Detail,
    of: &database::queries::designs::Design,
    version: &database::queries::designs::DesignVersion,
    base_url: Option<&str>,
) -> Draft {
    let chosen = usize::try_from(*version.position)
        .unwrap_or_else(|_| unreachable!("a position isn't negative"));
    let Draft { title, mut body } = draft(detail, chosen, base_url);
    design(&mut body, detail, of, version, base_url);
    let code = format!(
        "This is a static sketch of the result. Build it with the project's own components.\n\n\
         {}\n\n{}",
        fenced("html", &version.html),
        fenced("css", &version.css)
    );
    if body.len() + code.len() + SECTION_BYTES_MAX <= BODY_BYTES_MAX {
        section(&mut body, "HTML and CSS", &code);
    } else {
        section(&mut body, "HTML and CSS", "Too long for an issue: copy them from garimpo.");
    }
    Draft { title, body }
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
    let comparison = comparison(detail);
    if !comparison.is_empty() {
        section(&mut body, "Compared with competitors", &comparison);
    }
    section(&mut body, "What to do", &plan(option, str::to_owned));
    section(&mut body, "Brief", &quiet(&option.brief));
    section(&mut body, "Options not taken", &not_taken(&detail.options, chosen, str::to_owned));
    Draft { title: titled(suggestion.title.as_str()), body }
}

pub(crate) fn titled(text: &str) -> String {
    let mut title = line(text);
    if let Some((end, _)) = title.char_indices().nth(TITLE_CHARS_MAX) {
        title.truncate(end);
    }
    title
}

pub(crate) fn plan(
    option: &database::queries::suggestions::SuggestedOption,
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
    options: &[database::queries::suggestions::SuggestedOption],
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

#[must_use]
pub fn footer(suggestion: database::types::Uuidv7, base_url: Option<&str>) -> String {
    let id = *suggestion;
    let origin = console_url(base_url).map_or_else(
        || format!("Started by a person from garimpo suggestion `{id}`."),
        |console| {
            format!("Started by a person from [a garimpo suggestion]({}).", console.suggestion(id))
        },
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
        assert!(linked.contains("(https://garimpo.test/inbox/suggestion/0198b2f0-"));
        assert!(linked.ends_with(marker));
    }
}
