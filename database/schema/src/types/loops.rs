pub const LOOP_NAME_BYTES_MAX: usize = 80;
pub const LOOP_TEXT_BYTES_MAX: usize = 8_192;
pub const LOOP_TEMPLATE_BYTES_MAX: usize = 40;
pub const CONTEXT_FILE_PATH_BYTES_MAX: usize = 256;
pub const CONTEXT_FILE_BYTES_MAX: usize = 32 * 1024;
pub const TOUR_PAGES_MAX: usize = 8;
pub const URL_BYTES_MAX: usize = 2_048;
pub const RUNS_PER_WEEK_MAX: i16 = 35;
pub const TOKENS_PER_WEEK_MIN: i64 = 100_000;
pub const TOKENS_PER_WEEK_MAX: i64 = 100_000_000;

const _: () = assert!(CONTEXT_FILE_BYTES_MAX <= 0x7fff_ffff);

crate::types::diesel_macros::sql_enum! {
    pub LoopCadence as crate::schema::sql_types::LoopCadence, "loop_cadence" {
        Manual => "manual",
        Daily => "daily",
        Weekly => "weekly",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub ContextKind as crate::schema::sql_types::ContextKind, "context_kind" {
        Link => "link",
        Note => "note",
        Instruction => "instruction",
        DesignSystem => "design_system",
        RepoFile => "repo_file",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub ContextFileStatus as crate::schema::sql_types::ContextFileStatus, "context_file_status" {
        Loaded => "loaded",
        Missing => "missing",
        Oversized => "oversized",
        Unreadable => "unreadable",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub SuggestionState as crate::schema::sql_types::SuggestionState, "suggestion_state" {
        New => "new",
        Started => "started",
        InProgress => "in_progress",
        ReadyForReview => "ready_for_review",
        Merged => "merged",
        Closed => "closed",
        Reflected => "reflected",
        Dismissed => "dismissed",
    }
}

impl SuggestionState {
    pub const TRACKED: [Self; 3] = [Self::Started, Self::InProgress, Self::ReadyForReview];

    #[must_use]
    pub const fn is_tracked(self) -> bool {
        matches!(self, Self::Started | Self::InProgress | Self::ReadyForReview)
    }

    #[must_use]
    pub const fn awaits_reflection(self) -> bool {
        matches!(self, Self::Merged | Self::Closed)
    }
}

crate::types::diesel_macros::sql_enum! {
    pub SuggestionLevel as crate::schema::sql_types::SuggestionLevel, "suggestion_level" {
        Low => "low",
        Medium => "medium",
        High => "high",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub SuggestionOutcome as crate::schema::sql_types::SuggestionOutcome, "suggestion_outcome" {
        Worked => "worked",
        DidNotWork => "did_not_work",
        Unclear => "unclear",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopRead {
    Runs,
    JobLogs,
    Tests,
    Signals,
    Insights,
}

impl LoopRead {
    pub const ALL: [Self; 5] =
        [Self::Runs, Self::JobLogs, Self::Tests, Self::Signals, Self::Insights];
}

fn check_loop_name(value: &str) -> Result<(), &'static str> {
    if value.is_empty() || value.len() > LOOP_NAME_BYTES_MAX {
        return Err("must be 1..=80 bytes");
    }
    if value.starts_with(' ') || value.ends_with(' ') {
        return Err("must not start or end with a space");
    }
    if value.bytes().any(|byte| byte <= 0x1f || byte == 0x7f) {
        return Err("must be one line without control characters");
    }
    Ok(())
}

fn check_loop_text(value: &str) -> Result<(), &'static str> {
    if value.is_empty() || value.len() > LOOP_TEXT_BYTES_MAX {
        return Err("must be 1..=8192 bytes");
    }
    if value.bytes().any(|byte| matches!(byte, 0x00..=0x08 | 0x0b..=0x1f | 0x7f)) {
        return Err("must not contain control characters");
    }
    Ok(())
}

fn has_host(value: &str, scheme: &str) -> bool {
    value
        .strip_prefix(scheme)
        .and_then(|rest| rest.split(['/', '?', '#']).next())
        .is_some_and(|host| !host.is_empty())
}

fn check_context_url(value: &str) -> Result<(), &'static str> {
    if value.len() > URL_BYTES_MAX {
        return Err("must be at most 2048 bytes");
    }
    if !has_host(value, "https://") {
        return Err("must be an https:// address");
    }
    if value.chars().any(|found| found.is_whitespace() || found.is_control()) {
        return Err("must not contain spaces");
    }
    Ok(())
}

fn check_issue_url(value: &str) -> Result<(), &'static str> {
    if value.len() > URL_BYTES_MAX {
        return Err("must be at most 2048 bytes");
    }
    if !has_host(value, "https://") && !has_host(value, "http://") {
        return Err("must be an http(s) address");
    }
    if value.chars().any(|found| found.is_whitespace() || found.is_control()) {
        return Err("must not contain spaces");
    }
    Ok(())
}

fn check_context_file_path(value: &str) -> Result<(), &'static str> {
    if value.is_empty() || value.len() > CONTEXT_FILE_PATH_BYTES_MAX {
        return Err("must be 1..=256 bytes");
    }
    if value.split('/').any(|segment| matches!(segment, "." | "..")) {
        return Err("must not contain '.' or '..' segments");
    }
    if value.starts_with('/')
        || value.ends_with('/')
        || value.contains("//")
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'.' | b'_' | b'-'))
    {
        return Err("must be a path inside the repository");
    }
    Ok(())
}

crate::types::diesel_macros::validated_text_domain!(
    LoopName as "loop_name" over LoopName,
    check: check_loop_name
);
crate::types::diesel_macros::validated_text_domain!(
    LoopText as "loop_text" over LoopText,
    check: check_loop_text
);
crate::types::diesel_macros::validated_text_domain!(
    ContextUrl as "context_url" over ContextUrl,
    check: check_context_url
);
crate::types::diesel_macros::validated_text_domain!(
    ContextFilePath as "context_file_path" over ContextFilePath,
    check: check_context_file_path
);
crate::types::diesel_macros::validated_text_domain!(
    GithubIssueUrl as "github_issue_url" over GithubIssueUrl,
    check: check_issue_url
);

fn check_loop_template(value: &str) -> Result<(), &'static str> {
    if value.is_empty() || value.len() > LOOP_TEMPLATE_BYTES_MAX {
        return Err("must be 1..=40 bytes");
    }
    if !value.starts_with(|first: char| first.is_ascii_lowercase())
        || !value.bytes().all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'))
    {
        return Err("must be lowercase letters, digits and hyphens");
    }
    Ok(())
}

crate::types::diesel_macros::validated_text_domain!(
    LoopTemplate as "loop_template" over LoopTemplate,
    check: check_loop_template
);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TourPage {
    pub url: ContextUrl,
    pub label: LoopName,
    pub is_competitor: bool,
}

impl TourPage {
    fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "url": self.url.as_str(),
            "label": self.label.as_str(),
            "is_competitor": self.is_competitor,
        })
    }

    fn stored(value: &serde_json::Value) -> Result<Self, crate::types::DomainTextError> {
        let text = |name: &str| value.get(name).and_then(serde_json::Value::as_str).unwrap_or("");
        Ok(Self {
            url: text("url").try_into()?,
            label: text("label").try_into()?,
            is_competitor: value
                .get("is_competitor")
                .and_then(serde_json::Value::as_bool)
                .ok_or(crate::types::DomainTextError::new("tour", "must say whose page it is"))?,
        })
    }
}

#[derive(
    Debug,
    Clone,
    Default,
    PartialEq,
    Eq,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = diesel::sql_types::Jsonb)]
pub struct Tour(Vec<TourPage>);

impl Tour {
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[must_use]
    pub fn pages(&self) -> &[TourPage] {
        &self.0
    }
}

impl TryFrom<Vec<TourPage>> for Tour {
    type Error = crate::types::DomainTextError;

    fn try_from(pages: Vec<TourPage>) -> Result<Self, Self::Error> {
        let refuse = |reason| Err(crate::types::DomainTextError::new("tour", reason));
        if pages.len() > TOUR_PAGES_MAX {
            return refuse("must have at most 8 pages");
        }
        if !pages.is_empty() && pages.iter().all(|page| page.is_competitor) {
            return refuse("must have a page of the project itself");
        }
        let addresses: std::collections::BTreeSet<&str> =
            pages.iter().map(|page| page.url.as_str()).collect();
        if addresses.len() != pages.len() {
            return refuse("must name each page once");
        }
        Ok(Self(pages))
    }
}

impl diesel::serialize::ToSql<diesel::sql_types::Jsonb, diesel::pg::Pg> for Tour {
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        let pages: Vec<serde_json::Value> = self.0.iter().map(TourPage::json).collect();
        diesel::serialize::ToSql::<diesel::sql_types::Jsonb, diesel::pg::Pg>::to_sql(
            &serde_json::Value::Array(pages),
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<diesel::sql_types::Jsonb, diesel::pg::Pg> for Tour {
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let json: serde_json::Value = diesel::deserialize::FromSql::<
            diesel::sql_types::Jsonb,
            diesel::pg::Pg,
        >::from_sql(bytes)?;
        let stored = json.as_array().map_or(&[][..], Vec::as_slice);
        let pages: Result<Vec<TourPage>, crate::types::DomainTextError> =
            stored.iter().map(TourPage::stored).collect();
        Self::try_from(pages?).map_err(Into::into)
    }
}

crate::types::diesel_macros::sql_enum! {
    pub PageMeasure as crate::schema::sql_types::PageMeasure, "page_measure" {
        TtfbMs => "ttfb_ms",
        FcpMs => "fcp_ms",
        LcpMs => "lcp_ms",
        Cls => "cls",
        LoadMs => "load_ms",
        BlockingMs => "blocking_ms",
        Requests => "requests",
        TransferKb => "transfer_kb",
        ScriptKb => "script_kb",
        StyleKb => "style_kb",
        ImageKb => "image_kb",
        FontKb => "font_kb",
        DomElements => "dom_elements",
    }
}

#[cfg(test)]
mod tests {
    fn page(url: &str, is_competitor: bool) -> super::TourPage {
        super::TourPage {
            url: url.try_into().unwrap(),
            label: "Home".try_into().unwrap(),
            is_competitor,
        }
    }

    #[test]
    fn a_tour_has_a_few_pages_of_its_own() {
        let own = |count: usize| -> Vec<super::TourPage> {
            (0..count).map(|index| page(&format!("https://a.example/{index}"), false)).collect()
        };
        assert!(super::Tour::try_from(Vec::new()).unwrap().is_empty());
        assert_eq!(super::Tour::try_from(own(8)).unwrap().pages().len(), 8);
        for bad in [
            own(9),
            vec![page("https://b.example", true)],
            vec![page("https://a.example", false), page("https://a.example", true)],
        ] {
            assert!(super::Tour::try_from(bad).is_err());
        }
    }

    #[test]
    fn a_template_is_a_short_slug() {
        assert!(super::LoopTemplate::try_from("ux-review").is_ok());
        for bad in ["", "Ux", "-ux", "ux review", &"a".repeat(41)] {
            assert!(super::LoopTemplate::try_from(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_context_link_is_an_https_address() {
        for good in ["https://a.example", "https://a.example/b?c#d", "https://a?b"] {
            assert!(super::ContextUrl::try_from(good).is_ok(), "{good}");
        }
        for bad in ["", "http://a.example", "https://", "https:///a", "javascript:alert(1)"] {
            assert!(super::ContextUrl::try_from(bad).is_err(), "{bad}");
        }
        assert!(super::ContextUrl::try_from("https://a.example/b c").is_err());
        assert!(super::GithubIssueUrl::try_from("http://127.0.0.1/issues/1").is_ok());
    }

    #[test]
    fn a_name_is_one_trimmed_line() {
        assert!(super::LoopName::try_from("Trustworthy tests").is_ok());
        for bad in ["", " a", "a ", "a\nb"] {
            assert!(super::LoopName::try_from(bad).is_err(), "{bad:?}");
        }
        assert!(super::LoopName::try_from("a".repeat(81)).is_err());
    }

    #[test]
    fn a_context_file_path_is_a_safe_relative_path() {
        for good in ["AGENTS.md", "docs/skills/security.md", ".github/instructions_1.md", "a/b-c"] {
            assert!(super::ContextFilePath::try_from(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "/AGENTS.md",
            "docs/",
            "docs//skills.md",
            ".",
            "..",
            "./AGENTS.md",
            "docs/../AGENTS.md",
            "docs/./AGENTS.md",
            "docs/skills/securit\u{00e9}.md",
            "docs/my file.md",
            "docs\\skills.md",
            &"a".repeat(257),
        ] {
            assert!(super::ContextFilePath::try_from(bad).is_err(), "{bad}");
        }
    }
}
