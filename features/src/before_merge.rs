pub const CHECK_NAME: &str = "garimpo / before merge";
pub const ITEMS_MAX: usize = 20;
const BODY_BYTES_MAX: usize = 256 * 1024;
const ITEM_CHARS_MAX: usize = 96;

#[expect(clippy::as_conversions, reason = "widening a u16 in a const assertion")]
const _: () = assert!(ITEMS_MAX < database::queries::before_merge::OPEN_PER_COMMIT.get() as usize);
const _: () = assert!(ITEMS_MAX * (ITEM_CHARS_MAX * 6 + 4) + 64 < 16384);

fn escape(text: &str) -> String {
    use std::fmt::Write as _;

    let mut result = String::new();
    let mut chars = text.trim().chars();
    for ch in chars.by_ref().take(ITEM_CHARS_MAX) {
        if ch.is_ascii_punctuation() {
            write!(result, "&#{};", u32::from(ch)).unwrap_or_else(|_| unreachable!());
        } else if ch.is_control() {
            result.push(' ');
        } else {
            result.push(ch);
        }
    }
    if chars.next().is_some() {
        result.push('…');
    }
    if result.trim().is_empty() {
        return "Untitled task".to_owned();
    }
    result
}

fn without_comments(body: &str) -> std::borrow::Cow<'_, str> {
    if !body.contains("<!--") {
        return std::borrow::Cow::Borrowed(body);
    }
    let mut code = pulldown_cmark::Parser::new(body)
        .into_offset_iter()
        .filter_map(|(event, range)| match event {
            pulldown_cmark::Event::Start(pulldown_cmark::Tag::CodeBlock(_))
            | pulldown_cmark::Event::Code(_) => Some(range),
            _ => None,
        })
        .peekable();
    let mut visible = String::with_capacity(body.len());
    let mut from = 0;
    for (start, _) in body.match_indices("<!--") {
        if start < from {
            continue;
        }
        let escapes = body[..start].bytes().rev().take_while(|byte| *byte == b'\\').count();
        if !escapes.is_multiple_of(2) {
            continue;
        }
        while code.next_if(|span| span.end <= start).is_some() {}
        if code.peek().is_some_and(|span| span.contains(&start)) {
            continue;
        }
        visible.push_str(&body[from..start]);
        let content = start + "<!--".len();
        from = body[content..].find("-->").map_or(body.len(), |end| content + end + 3);
    }
    visible.push_str(&body[from..]);
    std::borrow::Cow::Owned(visible)
}

#[must_use]
pub fn unchecked(body: &str) -> Option<String> {
    if body.len() > BODY_BYTES_MAX {
        return Some("Description too large to check".to_owned());
    }
    let body = without_comments(body);
    let mut section = None;
    let mut heading = None;
    let mut items = Vec::new();
    let mut item = None;
    let parser = pulldown_cmark::Parser::new_ext(&body, pulldown_cmark::Options::ENABLE_TASKLISTS);
    for event in parser {
        match event {
            pulldown_cmark::Event::Start(pulldown_cmark::Tag::Heading { level, .. }) => {
                if section.is_some_and(|outer| level <= outer) {
                    section = None;
                }
                heading = Some(String::new());
            },
            pulldown_cmark::Event::End(pulldown_cmark::TagEnd::Heading(level)) => {
                let title = heading.take().unwrap_or_default();
                let title = title.trim().strip_suffix(':').unwrap_or(title.trim()).trim_end();
                if section.is_none()
                    && (title.eq_ignore_ascii_case("before merge")
                        || title.eq_ignore_ascii_case("before merging"))
                {
                    section = Some(level);
                }
            },
            pulldown_cmark::Event::TaskListMarker(false) if section.is_some() => {
                if items.len() == ITEMS_MAX {
                    items.push("More unchecked tasks…".to_owned());
                    break;
                }
                item = Some(String::new());
            },
            pulldown_cmark::Event::Text(text) | pulldown_cmark::Event::Code(text) => {
                if let Some(buffer) = heading.as_mut().or(item.as_mut()) {
                    buffer.push_str(&text);
                }
            },
            pulldown_cmark::Event::End(
                pulldown_cmark::TagEnd::Item | pulldown_cmark::TagEnd::Paragraph,
            )
            | pulldown_cmark::Event::Start(
                pulldown_cmark::Tag::List(_) | pulldown_cmark::Tag::CodeBlock(_),
            )
            | pulldown_cmark::Event::SoftBreak
            | pulldown_cmark::Event::HardBreak => {
                if let Some(text) = item.take() {
                    items.push(escape(&text));
                }
            },
            _ => {},
        }
    }
    (!items.is_empty()).then(|| items.join("\n"))
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Update {
    pub project_id: i64,
    #[serde(flatten)]
    pub work: Work,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", content = "value")]
pub enum Work {
    Backfill(Option<Cursor>),
    Refresh(Option<String>),
    Report(String),
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Cursor {
    pub page: std::num::NonZeroU16,
    pub after: String,
}

impl crate::outbox::Message for Update {
    const ADDRESS: crate::outbox::Address = crate::outbox::Address::new("github-before-merge");
    const KIND: crate::outbox::Kind = crate::outbox::Kind::Lasting;
    const CONCURRENCY: crate::outbox::Concurrency = crate::outbox::Concurrency::Serial;
}

async fn enqueue(
    connection: &mut database::WriteConnection<'_>,
    project_id: database::types::ProjectId,
    work: Work,
) -> Result<(), database::Error> {
    let outgoing = crate::outbox::Outgoing::new(&Update { project_id: *project_id, work })
        .unwrap_or_else(|_| unreachable!("a project id and commit or page fit in the outbox"));
    crate::outbox::send(connection, &outgoing).await?;
    Ok(())
}

pub async fn backfill(
    connection: &mut database::WriteConnection<'_>,
    project_id: database::types::ProjectId,
    cursor: Option<Cursor>,
) -> Result<(), database::Error> {
    enqueue(connection, project_id, Work::Backfill(cursor)).await
}

pub async fn refresh(
    connection: &mut database::WriteConnection<'_>,
    project_id: database::types::ProjectId,
    after: Option<database::types::Commit>,
) -> Result<(), database::Error> {
    enqueue(connection, project_id, Work::Refresh(after.map(|head| head.as_str().to_owned()))).await
}

pub async fn refresh_locked(
    connection: &mut database::WriteConnection<'_>,
    project_id: database::types::ProjectId,
    after: Option<database::types::Commit>,
) -> Result<(), database::Error> {
    let heads = database::queries::before_merge::open_heads(connection, project_id, after).await?;
    for head in &heads {
        enqueue(connection, project_id, Work::Report(head.as_str().to_owned())).await?;
    }
    if heads.len() == usize::from(database::queries::before_merge::HEADS_PER_PAGE.get()) {
        refresh(connection, project_id, heads.last().copied()).await?;
    }
    Ok(())
}

pub async fn observe_locked(
    connection: &mut database::WriteConnection<'_>,
    project_id: database::types::ProjectId,
    snapshot: &database::queries::before_merge::Snapshot,
) -> Result<(), database::Error> {
    let heads = database::queries::before_merge::observe(connection, project_id, snapshot).await?;
    if heads.is_empty() {
        return Ok(());
    }
    if database::queries::outbox::has_live_matching(
        connection,
        <Update as crate::outbox::Message>::ADDRESS,
        database::queries::outbox::LiveMessages::All,
        "project_id",
        &[(*project_id).to_string()],
        "kind",
        &["Backfill"],
    )
    .await?
    {
        return Ok(());
    }
    for head in heads {
        enqueue(connection, project_id, Work::Report(head.as_str().to_owned())).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn sections_and_tasks() {
        let body = "# Other\r\n- [ ] outside\r\n## BeFoRe MeRgInG: ###\r\n- [x] ready\r\n  \
                    - [ ] nested\r\n### More\r\n* [ ] one\r\n+ [X] two\r\n1. [ ] three\r\n\
                    2) [ ] four\r\n## After\r\n- [ ] outside";
        assert_eq!(
            crate::before_merge::unchecked(body).as_deref(),
            Some("nested\none\nthree\nfour")
        );
        for body in [
            "",
            "## Before merge",
            "## Before merge\nText",
            "# Before merging\n- [x] ok",
            "###### Before merge\n<!--\n- [ ] example\n-->\n~~~md\n- [ ] example\n~~~",
            "```\n# Before merge\n```\n- [ ] outside",
            "## Before merge\n# After\n- [ ] outside",
        ] {
            assert_eq!(crate::before_merge::unchecked(body), None);
        }
    }

    #[test]
    fn comments_can_start_mid_line_and_fences_can_contain_comment_delimiters() {
        let body = "# Before merge\ntext <!--\n- [ ] ignored\n-->\n\n```\n<!--\n```\n- [ ] real";
        assert_eq!(crate::before_merge::unchecked(body).as_deref(), Some("real"));
        let escaped = "# Before merge\nLiteral \\<!--\n- [ ] real";
        assert_eq!(crate::before_merge::unchecked(escaped).as_deref(), Some("real"));
        let nested = "# Before merge\n- [ ] parent\n  ~~~\n  - [ ] ignored\n  ~~~";
        assert_eq!(crate::before_merge::unchecked(nested).as_deref(), Some("parent"));
    }

    #[test]
    fn bounded_plain_text() {
        let tasks = format!("- [ ] @team & [link](https://example.org) {}\n", "🦀".repeat(200));
        let body = format!("## Before merge\n{}", tasks.repeat(50));
        let items = crate::before_merge::unchecked(&body).unwrap();
        assert!(items.starts_with("&#64;team &#38; link "));
        assert!(!items.contains("https"));
        assert_eq!(items.lines().count(), crate::before_merge::ITEMS_MAX + 1);
        assert!(items.len() < 16384);
        assert!(
            crate::before_merge::unchecked(&"a".repeat(crate::before_merge::BODY_BYTES_MAX + 1))
                .is_some()
        );
    }
}
