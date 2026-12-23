pub const LISTED_MAX: usize = 30;
pub const FETCHED_PER_LIST: usize = 100;
pub const COMMENTS_MAX: usize = 30;
pub const EXCERPT_CHARS_MAX: usize = 600;
pub const BODY_CHARS_MAX: usize = 12_000;
pub const COMMENT_CHARS_MAX: usize = 2_000;
pub const FILE_CHARS_MAX: usize = 48_000;

const SHORT_CHARS_MAX: usize = 256;
const LABELS_MAX: usize = 20;

const _: () = assert!(LISTED_MAX * EXCERPT_CHARS_MAX < 65_536);
const _: () = assert!(LISTED_MAX < FETCHED_PER_LIST);

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Item {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answered: Option<bool>,
    pub labels: Vec<String>,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comments: Option<u64>,
    pub url: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Listed {
    pub items: Vec<Item>,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Comment {
    pub created_at: String,
    pub body: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unreadable;

impl std::fmt::Display for Unreadable {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("GitHub's answer doesn't have the expected shape")
    }
}

impl std::error::Error for Unreadable {}

#[derive(serde::Deserialize)]
struct RawLabel {
    name: String,
}

#[derive(serde::Deserialize)]
struct RawItem {
    number: Option<u64>,
    tag_name: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    name: Option<String>,
    state: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    merged_at: Option<String>,
    #[serde(default)]
    labels: Vec<RawLabel>,
    created_at: String,
    published_at: Option<String>,
    updated_at: Option<String>,
    comments: Option<u64>,
    html_url: String,
    body: Option<String>,
    pull_request: Option<serde::de::IgnoredAny>,
}

#[derive(serde::Deserialize)]
struct RawComment {
    created_at: String,
    body: Option<String>,
}

fn text(raw: &str, chars_max: usize) -> String {
    crate::answer::clipped(&sentinel::redact::redact(raw).text, chars_max)
}

impl RawItem {
    fn state(&self) -> Option<String> {
        let state = match &self.state {
            Some(_) if self.merged_at.is_some() => "merged",
            Some(state) if state == "open" && self.draft => "draft",
            Some(state) => state,
            None if self.draft => "draft",
            None if self.prerelease => "prerelease",
            None => return None,
        };
        Some(text(state, SHORT_CHARS_MAX))
    }

    fn item(self, body_chars_max: usize) -> Item {
        let title = self
            .title
            .as_deref()
            .or(self.name.as_deref())
            .or(self.tag_name.as_deref())
            .unwrap_or_default();
        Item {
            number: self.number,
            tag: self.tag_name.as_deref().map(|tag| text(tag, SHORT_CHARS_MAX)),
            title: text(title, SHORT_CHARS_MAX),
            state: self.state(),
            category: None,
            answered: None,
            labels: self
                .labels
                .iter()
                .take(LABELS_MAX)
                .map(|label| text(&label.name, SHORT_CHARS_MAX))
                .collect(),
            created_at: text(
                self.published_at.as_deref().unwrap_or(&self.created_at),
                SHORT_CHARS_MAX,
            ),
            updated_at: self.updated_at.as_deref().map(|at| text(at, SHORT_CHARS_MAX)),
            comments: self.comments,
            url: text(&self.html_url, SHORT_CHARS_MAX),
            body: text(self.body.as_deref().unwrap_or_default(), body_chars_max),
        }
    }
}

pub fn parse_list(answer: serde_json::Value, limit: usize) -> Result<Listed, Unreadable> {
    assert!(limit <= LISTED_MAX);
    let mut raw: Vec<RawItem> = serde_json::from_value(answer).map_err(|_| Unreadable)?;
    let page_is_full = raw.len() >= FETCHED_PER_LIST;
    raw.retain(|item| item.pull_request.is_none());
    let truncated = page_is_full || raw.len() > limit;
    let items = raw.into_iter().take(limit).map(|item| item.item(EXCERPT_CHARS_MAX)).collect();
    Ok(Listed { items, truncated })
}

pub fn parse_one(answer: serde_json::Value) -> Result<Item, Unreadable> {
    let raw: RawItem = serde_json::from_value(answer).map_err(|_| Unreadable)?;
    if raw.pull_request.is_some() {
        return Err(Unreadable);
    }
    Ok(raw.item(BODY_CHARS_MAX))
}

pub fn parse_comments(answer: serde_json::Value) -> Result<Vec<Comment>, Unreadable> {
    let raw: Vec<RawComment> = serde_json::from_value(answer).map_err(|_| Unreadable)?;
    Ok(raw.iter().take(COMMENTS_MAX).map(comment).collect())
}

fn comment(raw: &RawComment) -> Comment {
    Comment {
        created_at: text(&raw.created_at, SHORT_CHARS_MAX),
        body: text(raw.body.as_deref().unwrap_or_default(), COMMENT_CHARS_MAX),
    }
}

const DISCUSSION_FIELDS: &str = "number title body url createdAt updatedAt closed isAnswered \
    category { name } labels(first: 20) { nodes { name } }";

#[must_use]
pub fn discussions_query(owner: &str, repository: &str, limit: usize) -> serde_json::Value {
    let query = format!(
        "query($owner: String!, $name: String!, $first: Int!) {{ \
         repository(owner: $owner, name: $name) {{ \
         discussions(first: $first, orderBy: {{field: UPDATED_AT, direction: DESC}}) {{ \
         nodes {{ {DISCUSSION_FIELDS} comments {{ totalCount }} }} }} }} }}"
    );
    serde_json::json!({
        "query": query,
        "variables": { "owner": owner, "name": repository, "first": limit },
    })
}

#[must_use]
pub fn discussion_query(owner: &str, repository: &str, number: u32) -> serde_json::Value {
    let query = format!(
        "query($owner: String!, $name: String!, $number: Int!, $first: Int!) {{ \
         repository(owner: $owner, name: $name) {{ \
         discussion(number: $number) {{ {DISCUSSION_FIELDS} \
         comments(first: $first) {{ totalCount nodes {{ createdAt body }} }} }} }} }}"
    );
    serde_json::json!({
        "query": query,
        "variables": {
            "owner": owner, "name": repository, "number": number, "first": COMMENTS_MAX
        },
    })
}

#[derive(serde::Deserialize)]
struct GraphqlAnswer {
    data: Option<GraphqlData>,
}

#[derive(serde::Deserialize)]
struct GraphqlData {
    repository: Option<RawRepository>,
}

#[derive(serde::Deserialize)]
struct RawRepository {
    discussions: Option<Nodes<RawDiscussion>>,
    discussion: Option<RawDiscussion>,
}

#[derive(serde::Deserialize)]
struct Nodes<T> {
    nodes: Vec<T>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawDiscussion {
    number: u64,
    title: String,
    body: String,
    url: String,
    created_at: String,
    updated_at: String,
    closed: bool,
    is_answered: Option<bool>,
    category: RawLabel,
    labels: Option<Nodes<RawLabel>>,
    comments: RawDiscussionComments,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawDiscussionComments {
    total_count: u64,
    #[serde(default)]
    nodes: Vec<RawDiscussionComment>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawDiscussionComment {
    created_at: String,
    body: String,
}

impl RawDiscussion {
    fn read(self, body_chars_max: usize) -> (Item, Vec<Comment>) {
        let labels = self.labels.map_or_default(|labels| labels.nodes);
        let item = Item {
            number: Some(self.number),
            tag: None,
            title: text(&self.title, SHORT_CHARS_MAX),
            state: Some(if self.closed { "closed" } else { "open" }.to_owned()),
            category: Some(text(&self.category.name, SHORT_CHARS_MAX)),
            answered: self.is_answered,
            labels: labels.iter().map(|label| text(&label.name, SHORT_CHARS_MAX)).collect(),
            created_at: text(&self.created_at, SHORT_CHARS_MAX),
            updated_at: Some(text(&self.updated_at, SHORT_CHARS_MAX)),
            comments: Some(self.comments.total_count),
            url: text(&self.url, SHORT_CHARS_MAX),
            body: text(&self.body, body_chars_max),
        };
        let comments = self
            .comments
            .nodes
            .into_iter()
            .take(COMMENTS_MAX)
            .map(|raw| comment(&RawComment { created_at: raw.created_at, body: Some(raw.body) }))
            .collect();
        (item, comments)
    }
}

fn repository(answer: serde_json::Value) -> Result<RawRepository, Unreadable> {
    let found: GraphqlAnswer = serde_json::from_value(answer).map_err(|_| Unreadable)?;
    found.data.and_then(|data| data.repository).ok_or(Unreadable)
}

pub fn parse_discussions(answer: serde_json::Value, limit: usize) -> Result<Listed, Unreadable> {
    assert!(limit <= LISTED_MAX);
    let found = repository(answer)?.discussions.ok_or(Unreadable)?.nodes;
    let truncated = found.len() > limit;
    let items = found.into_iter().take(limit).map(|raw| raw.read(EXCERPT_CHARS_MAX).0).collect();
    Ok(Listed { items, truncated })
}

pub fn parse_discussion(answer: serde_json::Value) -> Result<(Item, Vec<Comment>), Unreadable> {
    let found = repository(answer)?.discussion.ok_or(Unreadable)?;
    Ok(found.read(BODY_CHARS_MAX))
}

#[must_use]
pub fn file_text(raw: &str) -> String {
    text(raw, FILE_CHARS_MAX)
}
