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
    pub shares_cause: bool,
    pub grade: sentinel::grade::Grade,
    pub reason: String,
    pub started_at: time::OffsetDateTime,
    pub members: Vec<crate::inbox::item::Item>,
    pub fix: Option<String>,
    pub note: Option<String>,
    pub is_event: bool,
}

impl Row {
    fn of(cluster: Option<&sentinel::cause::Cluster>, mut problems: Vec<Problem>) -> Self {
        problems.sort_by(|left, right| compare_items(left.head(), right.head()));
        let first = problems.first().unwrap_or_else(|| unreachable!("a row has a problem"));
        let head = first.head();
        Self {
            title: cluster.map_or_else(|| first.title(), |cluster| &cluster.title).to_owned(),
            problems: count(problems.len()),
            shares_cause: cluster.is_some(),
            grade: head.grade,
            reason: head.reason.clone(),
            started_at: cluster.map_or(head.started_at, |cluster| cluster.started_at),
            fix: cluster.map_or_else(|| first.fix(), |cluster| cluster.fix.clone()),
            note: cluster.and_then(|cluster| cluster.note.clone()),
            is_event: cluster
                .is_some_and(|cluster| cluster.cause == sentinel::cause::Cause::Restarts),
            members: problems.into_iter().flat_map(|problem| problem.0).collect(),
        }
    }

    fn heads(&self) -> impl Iterator<Item = &crate::inbox::item::Item> {
        let mut seen = std::collections::BTreeSet::new();
        self.members.iter().filter(move |item| seen.insert(item.problem()))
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
        self.grade == sentinel::grade::Grade::Critical
            && matches!(
                self.tray(),
                crate::inbox::item::Tray::NeedsYou | crate::inbox::item::Tray::InFlight
            )
    }

    fn stopped_at(&self) -> Option<time::OffsetDateTime> {
        self.members
            .iter()
            .filter(|item| item.state == crate::inbox::item::State::Stopped)
            .filter_map(|item| item.stopped_at)
            .max()
    }

    fn matches(&self, filter: &Filter) -> bool {
        let words: Vec<String> = filter.search.split_whitespace().map(str::to_lowercase).collect();
        let text = || {
            let mut text = self.title.to_lowercase();
            for item in &self.members {
                let loop_name = match &item.goal {
                    crate::inbox::item::Goal::Loop { name, .. } => Some(name.as_str()),
                    crate::inbox::item::Goal::Reliability
                    | crate::inbox::item::Goal::Delivery
                    | crate::inbox::item::Goal::Tests
                    | crate::inbox::item::Goal::Performance => None,
                };
                let parts = [
                    Some(item.title.as_str()),
                    item.subject.as_deref(),
                    item.probe.as_deref(),
                    item.project.as_deref(),
                    loop_name,
                ];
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

    pub(super) fn recommend(
        &mut self,
        fixes: &std::collections::BTreeMap<crate::inbox::item::ItemId, String>,
    ) {
        for member in &mut self.members {
            if let Some(fix) = fixes.get(&member.id) {
                member.fix = Some(fix.clone());
            }
        }
        if !self.shares_cause {
            self.fix = fix_of(&self.members);
        }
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

fn compare_items(
    left: &crate::inbox::item::Item,
    right: &crate::inbox::item::Item,
) -> std::cmp::Ordering {
    compare_rank(left, right)
        .then_with(|| left.started_at.cmp(&right.started_at))
        .then_with(|| left.id.cmp(&right.id))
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

fn fix_of(members: &[crate::inbox::item::Item]) -> Option<String> {
    let finding = members.iter().find(|item| item.signal.is_some());
    finding.or_else(|| members.first()).and_then(|item| item.fix.clone())
}

#[derive(Debug)]
struct Problem(Vec<crate::inbox::item::Item>);

impl Problem {
    fn head(&self) -> &crate::inbox::item::Item {
        self.0.first().unwrap_or_else(|| unreachable!("a problem has an item"))
    }

    fn title(&self) -> &str {
        let is_finding =
            |item: &&crate::inbox::item::Item| item.id.kind() == crate::inbox::item::Kind::Finding;
        &self.0.iter().find(is_finding).unwrap_or_else(|| self.head()).title
    }

    fn fix(&self) -> Option<String> {
        fix_of(&self.0)
    }

    fn signal(&self) -> Option<&crate::inbox::item::Signal> {
        self.0.iter().find_map(|item| item.signal.as_ref())
    }
}

const fn failed_fix(item: &crate::inbox::item::Item) -> Option<sentinel::grade::FailedFix> {
    match item.state {
        crate::inbox::item::State::GotWorse => Some(sentinel::grade::FailedFix::Worse),
        crate::inbox::item::State::NotFixed => Some(sentinel::grade::FailedFix::NotFixed),
        _ => None,
    }
}

fn follow(finding: &mut crate::inbox::item::Item, started: &crate::inbox::item::Item) {
    finding.state = started.state;
    finding.note.clone_from(&started.note);
    finding.issue_url.clone_from(&started.issue_url);
    finding.pull_request_url.clone_from(&started.pull_request_url);
    finding.changed_at = finding.changed_at.max(started.changed_at);
}

fn split_by_tray(
    finding: Option<crate::inbox::item::Item>,
    mut copies: Vec<crate::inbox::item::Item>,
) -> Vec<Problem> {
    copies.sort_by(compare_items);
    let Some(mut finding) = finding else {
        return crate::inbox::item::Tray::ALL
            .into_iter()
            .map(|tray| copies.extract_if(.., |copy| copy.state.tray() == tray).collect())
            .filter(|copies: &Vec<_>| !copies.is_empty())
            .map(Problem)
            .collect();
    };
    for copy in &mut copies {
        let ruled = failed_fix(copy)
            .map_or_else(|| finding.ruled.clone(), |failed| failed.apply(&finding.ruled));
        copy.grade_by(ruled);
        copy.goal = finding.goal.clone();
    }
    let mut leader = None;
    if finding.state.tray() == crate::inbox::item::Tray::NeedsYou {
        let in_flight = |copy: &crate::inbox::item::Item| {
            copy.state.tray() == crate::inbox::item::Tray::InFlight
        };
        leader = copies
            .iter()
            .position(|copy| copy.is_started_copy() && in_flight(copy))
            .or_else(|| copies.iter().position(crate::inbox::item::Item::is_started_copy))
            .map(|at| copies.remove(at));
    }
    if let Some(leader) = &leader {
        follow(&mut finding, leader);
    }
    let tray = finding.state.tray();
    let mut beside: Vec<_> = copies.extract_if(.., |copy| copy.state.tray() == tray).collect();
    let worst = leader
        .iter()
        .chain(&beside)
        .filter(|copy| copy.ruled.grade > finding.ruled.grade)
        .max_by_key(|copy| copy.ruled.grade)
        .map(|copy| copy.ruled.clone());
    if let Some(ruled) = worst {
        finding.grade_by(ruled);
    }
    let mut together = Vec::with_capacity(beside.len() + 2);
    together.extend(leader);
    let at = together.len();
    together.append(&mut beside);
    for copy in &mut together {
        copy.choice = finding.choice;
        copy.grade_by(finding.ruled.clone());
    }
    together.insert(at, finding);
    let mut problems = vec![Problem(together)];
    problems.extend(split_by_tray(None, copies));
    problems
}

fn problems(items: Vec<crate::inbox::item::Item>) -> Vec<Problem> {
    let mut found: std::collections::BTreeMap<
        crate::inbox::item::ItemId,
        (Option<crate::inbox::item::Item>, Vec<crate::inbox::item::Item>),
    > = std::collections::BTreeMap::new();
    for item in items {
        let (original, copies) = found.entry(item.problem()).or_default();
        if item.repeats.is_some() {
            copies.push(item);
        } else {
            *original = Some(item);
        }
    }
    found.into_values().flat_map(|(original, copies)| split_by_tray(original, copies)).collect()
}

fn cluster_tray(tray: crate::inbox::item::Tray, problems: Vec<Problem>) -> Vec<Row> {
    assert!(problems.iter().all(|problem| problem.head().state.tray() == tray));
    let mut signals = Vec::new();
    for (index, problem) in problems.iter().enumerate() {
        let can_join = tray != crate::inbox::item::Tray::Done
            || problem.head().state == crate::inbox::item::State::Stopped;
        if let Some(signal) = problem.signal().filter(|_| can_join) {
            signals.push((index, signal));
        }
    }
    let clusters = if signals.is_empty() {
        Vec::new()
    } else {
        let candidates: Vec<_> = signals
            .iter()
            .map(|(_, signal)| sentinel::cause::Candidate {
                finding: &signal.finding,
                started_at: signal.started_at,
                is_now: signal.is_now,
            })
            .collect();
        sentinel::cause::clusters(&candidates)
    };
    let positions: Vec<usize> = signals.iter().map(|(index, _)| *index).collect();
    let mut problems: Vec<Option<Problem>> = problems.into_iter().map(Some).collect();
    let mut rows = Vec::new();
    for cluster in &clusters {
        let members: Vec<_> = cluster
            .members
            .iter()
            .filter_map(|member| problems[positions[*member]].take())
            .collect();
        rows.push(Row::of(Some(cluster), members));
    }
    rows.extend(problems.into_iter().flatten().map(|problem| Row::of(None, vec![problem])));
    rows
}

fn grouped_rows(items: Vec<crate::inbox::item::Item>) -> Vec<Row> {
    let mut trays: [Vec<Problem>; 4] = Default::default();
    for problem in problems(items) {
        let tray = problem.head().state.tray();
        let index = crate::inbox::item::Tray::ALL
            .iter()
            .position(|candidate| *candidate == tray)
            .unwrap_or_else(|| unreachable!("ALL has every tray"));
        trays[index].push(problem);
    }
    let mut rows = Vec::new();
    for (tray, problems) in crate::inbox::item::Tray::ALL.into_iter().zip(trays) {
        rows.extend(cluster_tray(tray, problems));
    }
    rows
}

#[must_use]
pub fn rows(items: Vec<crate::inbox::item::Item>) -> Vec<Row> {
    let mut rows = grouped_rows(items);
    rows.sort_by(compare_rows);
    rows
}

#[must_use]
pub fn count_act_now(items: Vec<crate::inbox::item::Item>) -> u32 {
    let referenced: std::collections::BTreeSet<_> = items
        .iter()
        .filter(|item| item.state.tray() != crate::inbox::item::Tray::Done)
        .filter_map(|item| item.repeats.as_ref())
        .cloned()
        .collect();
    let candidates: Vec<_> = items
        .into_iter()
        .filter(|item| {
            item.state.tray() != crate::inbox::item::Tray::Done
                || matches!(
                    &item.id,
                    crate::inbox::item::ItemId::Finding(fingerprint)
                        if referenced.contains(fingerprint)
                )
        })
        .collect();
    let mut trays: [Vec<Problem>; 2] = Default::default();
    for problem in problems(candidates) {
        match problem.head().state.tray() {
            crate::inbox::item::Tray::NeedsYou => trays[0].push(problem),
            crate::inbox::item::Tray::InFlight => trays[1].push(problem),
            crate::inbox::item::Tray::Snoozed | crate::inbox::item::Tray::Done => {},
        }
    }
    let active_trays = [crate::inbox::item::Tray::NeedsYou, crate::inbox::item::Tray::InFlight];
    let mut rows = Vec::new();
    for (tray, problems) in active_trays.into_iter().zip(trays) {
        rows.extend(cluster_tray(tray, problems));
    }
    count_problems(rows.iter().filter(|row| row.is_act_now()))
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
    pub grade: Option<sentinel::grade::Grade>,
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
            Self::Goal(crate::inbox::item::Goal::Loop { public_id, .. }) => {
                format!("loop:{}", **public_id)
            },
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
            Self::Goal(crate::inbox::item::Goal::Loop { name, .. }) => name,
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
    pub held: u32,
    pub in_progress: u32,
    pub ready_for_review: u32,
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
    pub findings: u32,
    pub insights: u32,
    pub suggestions: u32,
}

#[must_use]
pub fn summary_of(items: Vec<crate::inbox::item::Item>) -> Summary {
    let rows = grouped_rows(items);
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
        findings: pending_kind(crate::inbox::item::Kind::Finding),
        insights: pending_kind(crate::inbox::item::Kind::Insight),
        suggestions: pending_kind(crate::inbox::item::Kind::Suggestion),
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

impl View {
    pub(super) fn rows_mut(&mut self) -> Vec<&mut Row> {
        let cards = self.cards.iter_mut().flat_map(|card| &mut card.rows);
        self.act_now.iter_mut().chain(&mut self.stopped).chain(cards).collect()
    }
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

    fn held(&self) -> u32 {
        self.count(|state| state == crate::inbox::item::State::Held)
    }

    fn in_progress(&self) -> u32 {
        self.count(|state| state.tray() == crate::inbox::item::Tray::InFlight)
    }

    fn ready_for_review(&self) -> u32 {
        self.count(|state| state == crate::inbox::item::State::ReadyForReview)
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
        held: part.held(),
        in_progress: part.in_progress(),
        ready_for_review: part.ready_for_review(),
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
    pub held: u32,
    pub in_progress: u32,
    pub ready_for_review: u32,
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

impl Listed {
    pub(super) fn rows_mut(&mut self) -> Vec<&mut Row> {
        self.act_now.iter_mut().chain(self.rows.iter_mut().map(|(_, row)| row)).collect()
    }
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
                held: part.held(),
                in_progress: part.in_progress(),
                ready_for_review: part.ready_for_review(),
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
