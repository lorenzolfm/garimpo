pub const ROWS_PER_CARD: usize = 3;
pub const ROWS_PER_PAGE: usize = 50;
pub const ACT_NOW_MAX: usize = 50;
pub const STOPPED_MAX: usize = 50;
pub const STOPPED_SHOWN_FOR: time::Duration = time::Duration::days(1);
pub const DAYS: usize = 14;
pub const NO_PROJECT: &str = "no-project";
pub const SEVERAL_PROJECTS: &str = "several-projects";

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub title: String,
    pub problems: u32,
    pub grade: crate::grade::Grade,
    pub reason: String,
    pub started_at: time::OffsetDateTime,
    pub members: Vec<crate::inbox::item::Item>,
    pub fix: Option<String>,
}

impl Row {
    fn of(head: crate::inbox::item::Item) -> Self {
        Self {
            title: head.title.clone(),
            problems: 1,
            grade: head.grade,
            reason: head.reason.clone(),
            started_at: head.started_at,
            fix: head.fix.clone(),
            members: vec![head],
        }
    }

    fn heads(&self) -> impl Iterator<Item = &crate::inbox::item::Item> {
        self.members.iter()
    }

    #[must_use]
    pub fn head(&self) -> &crate::inbox::item::Item {
        self.members.first().unwrap_or_else(|| unreachable!("a row has a member"))
    }

    #[must_use]
    pub fn tray(&self) -> crate::inbox::item::Tray {
        self.head().state.tray()
    }

    fn is_act_now(&self) -> bool {
        self.grade == crate::grade::Grade::Critical
            && matches!(
                self.tray(),
                crate::inbox::item::Tray::NeedsYou | crate::inbox::item::Tray::InFlight
            )
    }

    fn stopped_at(&self) -> Option<time::OffsetDateTime> {
        self.members.iter().filter_map(crate::inbox::item::Item::stopped_at).max()
    }

    fn matches(&self, filter: &Filter) -> bool {
        let words: Vec<String> = filter.search.split_whitespace().map(str::to_lowercase).collect();
        let text = || {
            let mut text = self.title.to_lowercase();
            for item in &self.members {
                let parts = [Some(item.title.as_str()), item.project.as_deref()];
                for part in parts.into_iter().flatten() {
                    text.push('\n');
                    text.push_str(&part.to_lowercase());
                }
            }
            text
        };
        filter.grade.is_none_or(|grade| self.grade == grade)
            && filter.state.is_none_or(|state| self.has(|item| item.state == state))
            && filter.kind.is_none_or(|kind| self.has(|item| item.id.kind() == kind))
            && (filter.project.as_ref())
                .is_none_or(|project| self.has(|item| item.project.as_ref() == Some(project)))
            && (words.is_empty() || {
                let text = text();
                words.iter().all(|word| text.contains(word.as_str()))
            })
    }

    pub(super) fn has(&self, wanted: impl Fn(&crate::inbox::item::Item) -> bool) -> bool {
        self.members.iter().any(wanted)
    }
}

fn compare_rank(
    left: &crate::inbox::item::Item,
    right: &crate::inbox::item::Item,
) -> std::cmp::Ordering {
    (right.grade.cmp(&left.grade))
        .then_with(|| left.state.order().cmp(&right.state.order()))
        .then_with(|| left.id.kind().cmp(&right.id.kind()))
        .then_with(|| right.weight.total_cmp(&left.weight))
}

fn compare_rows(left: &Row, right: &Row) -> std::cmp::Ordering {
    let is_done = |row: &Row| row.tray() == crate::inbox::item::Tray::Done;
    let (first, second) = (left.head(), right.head());
    let within = || {
        if is_done(left) {
            second.changed_at.cmp(&first.changed_at)
        } else {
            compare_rank(first, second)
        }
    };
    (is_done(left).cmp(&is_done(right)))
        .then_with(within)
        .then_with(|| left.started_at.cmp(&right.started_at))
        .then_with(|| first.id.cmp(&second.id))
}

#[must_use]
pub fn rows(items: Vec<crate::inbox::item::Item>) -> Vec<Row> {
    let mut rows: Vec<_> = items.into_iter().map(Row::of).collect();
    rows.sort_by(compare_rows);
    rows
}

#[must_use]
pub fn count_act_now(items: Vec<crate::inbox::item::Item>) -> u32 {
    count_problems(rows(items).iter().filter(|row| row.is_act_now()))
}

#[must_use]
pub fn act_now(rows: &[Row]) -> Vec<&Row> {
    let mut pinned: Vec<&Row> = rows.iter().filter(|row| row.is_act_now()).collect();
    pinned.sort_by(|left, right| {
        (left.started_at.cmp(&right.started_at)).then_with(|| left.head().id.cmp(&right.head().id))
    });
    pinned
}

fn stopped<'r>(rows: impl Iterator<Item = &'r Row>, now: time::OffsetDateTime) -> Vec<&'r Row> {
    let mut stopped: Vec<(time::OffsetDateTime, &Row)> = rows
        .filter_map(|row| Some((row.stopped_at()?, row)))
        .filter(|(stopped_at, _)| now - *stopped_at < STOPPED_SHOWN_FOR)
        .collect();
    stopped.sort_by(|(left_at, left), (right_at, right)| {
        right_at.cmp(left_at).then_with(|| left.head().id.cmp(&right.head().id))
    });
    stopped.into_iter().map(|(_, row)| row).collect()
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    pub search: String,
    pub project: Option<String>,
    pub kind: Option<crate::inbox::item::Kind>,
    pub grade: Option<crate::grade::Grade>,
    pub state: Option<crate::inbox::item::State>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grouping {
    Goal,
    Project,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    pub tray: crate::inbox::item::Tray,
    pub filter: Filter,
    pub grouping: Grouping,
    pub group: Option<String>,
    pub skip: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Goal(crate::inbox::item::Goal),
    Project(String),
    SeveralProjects,
    NoProject,
}

impl Group {
    fn of(row: &Row, grouping: Grouping) -> Self {
        match grouping {
            Grouping::Goal => Self::Goal(row.head().goal.clone()),
            Grouping::Project => {
                let projects: std::collections::BTreeSet<_> =
                    row.members.iter().map(|item| item.project.as_ref()).collect();
                match (projects.len(), row.head().project.as_ref()) {
                    (1, Some(project)) => Self::Project(project.clone()),
                    (1, None) => Self::NoProject,
                    _ => Self::SeveralProjects,
                }
            },
        }
    }

    #[must_use]
    pub fn key(&self) -> String {
        match self {
            Self::Goal(crate::inbox::item::Goal::Reliability) => "reliability".to_owned(),
            Self::Goal(crate::inbox::item::Goal::Delivery) => "delivery".to_owned(),
            Self::Goal(crate::inbox::item::Goal::Tests) => "tests".to_owned(),
            Self::Goal(crate::inbox::item::Goal::Performance) => "performance".to_owned(),
            Self::Project(slug) => format!("project:{slug}"),
            Self::SeveralProjects => SEVERAL_PROJECTS.to_owned(),
            Self::NoProject => NO_PROJECT.to_owned(),
        }
    }

    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Goal(crate::inbox::item::Goal::Reliability) => "Reliability",
            Self::Goal(crate::inbox::item::Goal::Delivery) => "CI and delivery",
            Self::Goal(crate::inbox::item::Goal::Tests) => "Tests",
            Self::Goal(crate::inbox::item::Goal::Performance) => "Performance",
            Self::Project(slug) => slug,
            Self::SeveralProjects => "Several projects",
            Self::NoProject => "Not tied to a project",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub group: Group,
    pub suggested: u32,
    pub in_progress: u32,
    pub new_by_day: [u32; DAYS],
    pub rows_total: u32,
    pub rows: Vec<Row>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    pub act_now: u32,
    pub needs_you: u32,
    pub in_flight: u32,
    pub snoozed: u32,
    pub done: u32,
    pub insights: u32,
}

#[must_use]
pub fn summary_of(items: Vec<crate::inbox::item::Item>) -> Summary {
    let rows: Vec<_> = items.into_iter().map(Row::of).collect();
    summary(&rows)
}

#[must_use]
pub fn summary(rows: &[Row]) -> Summary {
    let tray_count = |wanted: crate::inbox::item::Tray| {
        count_problems(rows.iter().filter(|row| row.tray() == wanted))
    };
    let pending_kind = |kind: crate::inbox::item::Kind| {
        count_problems(rows.iter().filter(|row| {
            row.tray() == crate::inbox::item::Tray::NeedsYou
                && row.has(|item| item.id.kind() == kind)
        }))
    };
    Summary {
        act_now: count_problems(rows.iter().filter(|row| row.is_act_now())),
        needs_you: tray_count(crate::inbox::item::Tray::NeedsYou),
        in_flight: tray_count(crate::inbox::item::Tray::InFlight),
        snoozed: tray_count(crate::inbox::item::Tray::Snoozed),
        done: tray_count(crate::inbox::item::Tray::Done),
        insights: pending_kind(crate::inbox::item::Kind::Insight),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub counts: [(crate::inbox::item::Tray, u32); 4],
    pub act_now: Vec<Row>,
    pub act_now_total: u32,
    pub stopped: Vec<Row>,
    pub stopped_total: u32,
    pub cards: Vec<Card>,
    pub projects: Vec<String>,
}

fn count(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}

#[must_use]
pub fn count_problems<'r>(rows: impl IntoIterator<Item = &'r Row>) -> u32 {
    rows.into_iter().map(|row| row.problems).fold(0, u32::saturating_add)
}

fn new_by_day(rows: &[&Row], now: time::OffsetDateTime) -> [u32; DAYS] {
    let mut raised_at = std::collections::BTreeMap::new();
    for item in rows.iter().flat_map(|row| &row.members) {
        let first = raised_at.entry(item.problem()).or_insert(item.raised_at);
        *first = item.raised_at.min(*first);
    }
    let mut days = [0; DAYS];
    let today = now.to_offset(time::UtcOffset::UTC).date();
    for raised_at in raised_at.into_values() {
        let raised = raised_at.to_offset(time::UtcOffset::UTC).date();
        let Ok(age) = usize::try_from((today - raised).whole_days()) else { continue };
        if let Some(index) = (DAYS - 1).checked_sub(age) {
            days[index] += 1;
        }
    }
    days
}

struct Part<'a> {
    group: Group,
    all: Vec<&'a Row>,
    shown: Vec<&'a Row>,
}

impl Part<'_> {
    fn count(&self, wanted: impl Fn(crate::inbox::item::State) -> bool) -> u32 {
        let heads = self.all.iter().flat_map(|row| row.heads());
        count(heads.filter(|item| wanted(item.state)).count())
    }

    fn suggested(&self) -> u32 {
        self.count(|state| state == crate::inbox::item::State::Suggested)
    }

    fn in_progress(&self) -> u32 {
        self.count(|state| state.tray() == crate::inbox::item::Tray::InFlight)
    }
}

struct Sorted<'a> {
    counts: [(crate::inbox::item::Tray, u32); 4],
    parts: Vec<Part<'a>>,
}

fn sort_out<'a>(
    rows: &'a [Row],
    filter: &Filter,
    tray: crate::inbox::item::Tray,
    grouping: Grouping,
) -> Sorted<'a> {
    let matching: Vec<&Row> = rows.iter().filter(|row| row.matches(filter)).collect();
    let counts = crate::inbox::item::Tray::ALL.map(|tray| {
        let rows = matching.iter().copied().filter(|row| row.tray() == tray);
        (tray, count_problems(rows))
    });
    let mut groups: std::collections::BTreeMap<Group, Vec<&Row>> =
        std::collections::BTreeMap::new();
    for row in matching {
        groups.entry(Group::of(row, grouping)).or_default().push(row);
    }
    let parts = groups
        .into_iter()
        .map(|(group, all)| {
            let is_shown = |row: &&Row| row.tray() == tray && !row.is_act_now();
            Part { group, shown: all.iter().copied().filter(is_shown).collect(), all }
        })
        .collect();
    Sorted { counts, parts }
}

fn card(part: Part<'_>, query: &Query, now: time::OffsetDateTime) -> Option<Card> {
    let is_open = query.group.is_some();
    if part.shown.is_empty() && !is_open {
        return None;
    }
    let (skip, take) = if is_open { (query.skip, ROWS_PER_PAGE) } else { (0, ROWS_PER_CARD) };
    Some(Card {
        suggested: part.suggested(),
        in_progress: part.in_progress(),
        new_by_day: new_by_day(&part.all, now),
        rows_total: count(part.shown.len()),
        rows: part.shown.into_iter().skip(skip).take(take).cloned().collect(),
        group: part.group,
    })
}

#[must_use]
pub fn view(rows: &[Row], query: &Query, now: time::OffsetDateTime) -> View {
    let pinned = act_now(rows);
    let Sorted { counts, parts } = sort_out(rows, &query.filter, query.tray, query.grouping);
    let shows_stopped = query.tray == crate::inbox::item::Tray::NeedsYou && query.group.is_none();
    let stopped = if shows_stopped {
        stopped(parts.iter().flat_map(|part| part.all.iter().copied()), now)
    } else {
        Vec::new()
    };
    let cards = parts
        .into_iter()
        .filter(|part| query.group.as_ref().is_none_or(|key| part.group.key() == *key))
        .filter_map(|part| card(part, query, now))
        .collect();
    View {
        counts,
        act_now_total: count_problems(pinned.iter().copied()),
        act_now: pinned.into_iter().take(ACT_NOW_MAX).cloned().collect(),
        stopped_total: count_problems(stopped.iter().copied()),
        stopped: stopped.into_iter().take(STOPPED_MAX).cloned().collect(),
        cards,
        projects: projects(rows).into_iter().cloned().collect(),
    }
}

pub(super) fn projects(rows: &[Row]) -> std::collections::BTreeSet<&String> {
    rows.iter().flat_map(|row| &row.members).filter_map(|item| item.project.as_ref()).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    pub tray: crate::inbox::item::Tray,
    pub filter: Filter,
    pub skip: usize,
    pub take: std::num::NonZeroUsize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedGroup {
    pub group: Group,
    pub suggested: u32,
    pub in_progress: u32,
    pub rows_total: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub counts: [(crate::inbox::item::Tray, u32); 4],
    pub act_now: Vec<Row>,
    pub act_now_total: u32,
    pub groups: Vec<ListedGroup>,
    pub rows: Vec<(Group, Row)>,
    pub next_skip: Option<usize>,
}

#[must_use]
pub fn list(rows: &[Row], listing: &Listing) -> Listed {
    let pinned = act_now(rows);
    let act_now_total = count_problems(pinned.iter().copied());
    let act_now_max = if listing.skip == 0 { ACT_NOW_MAX } else { 0 };
    let Sorted { counts, parts } = sort_out(rows, &listing.filter, listing.tray, Grouping::Goal);
    let shown: Vec<&Part<'_>> = parts.iter().filter(|part| !part.shown.is_empty()).collect();
    let rows_total: usize = shown.iter().map(|part| part.shown.len()).sum();
    let end = listing.skip.saturating_add(listing.take.get());
    Listed {
        counts,
        act_now: pinned.into_iter().take(act_now_max).cloned().collect(),
        act_now_total,
        groups: shown
            .iter()
            .map(|part| ListedGroup {
                group: part.group.clone(),
                suggested: part.suggested(),
                in_progress: part.in_progress(),
                rows_total: count(part.shown.len()),
            })
            .collect(),
        rows: shown
            .iter()
            .flat_map(|part| part.shown.iter().map(|row| (part.group.clone(), Row::clone(row))))
            .skip(listing.skip)
            .take(listing.take.get())
            .collect(),
        next_skip: (end < rows_total).then_some(end),
    }
}
