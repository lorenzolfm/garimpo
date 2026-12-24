pub const ROWS_PER_CARD: usize = 3;
pub const ROWS_PER_PAGE: usize = 50;
pub const ACT_NOW_MAX: usize = 50;
pub const DAYS: usize = 14;
pub const NO_PROJECT: &str = "no-project";
pub const SEVERAL_PROJECTS: &str = "several-projects";

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub title: String,
    pub shares_cause: bool,
    pub grade: sentinel::grade::Grade,
    pub reason: String,
    pub started_at: time::OffsetDateTime,
    pub members: Vec<crate::inbox::item::Item>,
}

impl Row {
    fn of(
        cluster: Option<&sentinel::cause::Cluster>,
        mut members: Vec<crate::inbox::item::Item>,
    ) -> Self {
        members.sort_by(compare_items);
        let head = members.first().unwrap_or_else(|| unreachable!("a row has a member"));
        Self {
            title: cluster.map_or(&head.title, |cluster| &cluster.title).clone(),
            shares_cause: cluster.is_some(),
            grade: head.grade,
            reason: head.reason.clone(),
            started_at: cluster.map_or(head.started_at, |cluster| cluster.started_at),
            members,
        }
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
    let (first, second) = (left.head(), right.head());
    let by_time = || left.started_at.cmp(&right.started_at).then_with(|| first.id.cmp(&second.id));
    if left.tray() == crate::inbox::item::Tray::Done
        && right.tray() == crate::inbox::item::Tray::Done
    {
        return second.changed_at.cmp(&first.changed_at).then_with(by_time);
    }
    compare_rank(first, second).then_with(by_time)
}

fn follow_findings(items: Vec<crate::inbox::item::Item>) -> Vec<Vec<crate::inbox::item::Item>> {
    let (findings, others): (Vec<_>, Vec<_>) =
        items.into_iter().partition(|item| item.id.kind() == crate::inbox::item::Kind::Finding);
    let mut found: std::collections::BTreeMap<
        crate::inbox::item::ItemId,
        Vec<crate::inbox::item::Item>,
    > = findings.into_iter().map(|item| (item.id.clone(), vec![item])).collect();
    let mut alone = Vec::new();
    for mut item in others {
        let repeated = item.repeats.clone().map(crate::inbox::item::ItemId::Finding);
        let Some(together) = repeated.and_then(|id| found.get_mut(&id)) else {
            alone.push(vec![item]);
            continue;
        };
        let finding = &together[0];
        let is_judged = matches!(
            item.state,
            crate::inbox::item::State::GotWorse | crate::inbox::item::State::NotFixed
        );
        if !is_judged {
            item.grade_by(finding.ruled.clone());
        }
        item.goal = finding.goal.clone();
        if item.issue_url.is_none() && item.state == crate::inbox::item::State::Suggested {
            item.state = finding.state;
            item.note.clone_from(&finding.note);
            item.choice = finding.choice;
            item.grade = finding.grade;
            item.reason.clone_from(&finding.reason);
            together.push(item);
        } else {
            alone.push(vec![item]);
        }
    }
    found.into_values().chain(alone).collect()
}

#[must_use]
pub fn rows(items: Vec<crate::inbox::item::Item>) -> Vec<Row> {
    let mut trays: [Vec<Vec<crate::inbox::item::Item>>; 4] = Default::default();
    for together in follow_findings(items) {
        let tray = together[0].state.tray();
        let index = crate::inbox::item::Tray::ALL
            .iter()
            .position(|candidate| *candidate == tray)
            .unwrap_or_else(|| unreachable!("ALL has every tray"));
        trays[index].push(together);
    }
    let mut rows = Vec::new();
    for (tray, groups) in crate::inbox::item::Tray::ALL.into_iter().zip(trays) {
        let mut signals = Vec::new();
        for (index, together) in groups.iter().enumerate() {
            if let Some(signal) = &together[0].signal
                && tray != crate::inbox::item::Tray::Done
            {
                signals.push((index, signal));
            }
        }
        let candidates: Vec<_> = signals
            .iter()
            .map(|(_, signal)| sentinel::cause::Candidate {
                finding: &signal.finding,
                started_at: signal.started_at,
            })
            .collect();
        let clusters = sentinel::cause::clusters(&candidates);
        let positions: Vec<usize> = signals.iter().map(|(index, _)| *index).collect();
        let mut groups: Vec<Option<Vec<crate::inbox::item::Item>>> =
            groups.into_iter().map(Some).collect();
        for cluster in &clusters {
            let members: Vec<_> = cluster
                .members
                .iter()
                .filter_map(|member| groups[positions[*member]].take())
                .flatten()
                .collect();
            rows.push(Row::of(Some(cluster), members));
        }
        rows.extend(groups.into_iter().flatten().map(|members| Row::of(None, members)));
    }
    rows.sort_by(compare_rows);
    rows
}

#[must_use]
pub fn act_now(rows: &[Row]) -> Vec<&Row> {
    let mut pinned: Vec<&Row> = rows.iter().filter(|row| row.is_act_now()).collect();
    pinned.sort_by(|left, right| {
        (left.started_at.cmp(&right.started_at)).then_with(|| left.head().id.cmp(&right.head().id))
    });
    pinned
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
    pub in_progress: u32,
    pub ready_for_review: u32,
    pub new_by_day: [u32; DAYS],
    pub rows_total: u32,
    pub rows: Vec<Row>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub counts: [(crate::inbox::item::Tray, u32); 4],
    pub act_now: Vec<Row>,
    pub act_now_total: u32,
    pub cards: Vec<Card>,
    pub projects: Vec<String>,
}

fn count(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}

fn new_by_day(rows: &[&Row], now: time::OffsetDateTime) -> [u32; DAYS] {
    let mut days = [0; DAYS];
    let today = now.to_offset(time::UtcOffset::UTC).date();
    for item in rows.iter().flat_map(|row| &row.members) {
        let raised = item.raised_at.to_offset(time::UtcOffset::UTC).date();
        let Ok(age) = usize::try_from((today - raised).whole_days()) else { continue };
        if let Some(index) = (DAYS - 1).checked_sub(age) {
            days[index] += 1;
        }
    }
    days
}

fn card(group: Group, all: &[&Row], query: &Query, now: time::OffsetDateTime) -> Option<Card> {
    let is_open = query.group.is_some();
    let shown: Vec<&Row> =
        all.iter().copied().filter(|row| row.tray() == query.tray && !row.is_act_now()).collect();
    if shown.is_empty() && !is_open {
        return None;
    }
    let (skip, take) = if is_open { (query.skip, ROWS_PER_PAGE) } else { (0, ROWS_PER_CARD) };
    let states = |wanted: &dyn Fn(crate::inbox::item::State) -> bool| {
        count(all.iter().filter(|row| wanted(row.head().state)).count())
    };
    Some(Card {
        suggested: states(&|state| state == crate::inbox::item::State::Suggested),
        in_progress: states(&|state| state.tray() == crate::inbox::item::Tray::InFlight),
        ready_for_review: states(&|state| state == crate::inbox::item::State::ReadyForReview),
        new_by_day: new_by_day(all, now),
        rows_total: count(shown.len()),
        rows: shown.into_iter().skip(skip).take(take).cloned().collect(),
        group,
    })
}

#[must_use]
pub fn view(rows: &[Row], query: &Query, now: time::OffsetDateTime) -> View {
    let pinned = act_now(rows);
    let matching: Vec<&Row> = rows.iter().filter(|row| row.matches(&query.filter)).collect();
    let counts = crate::inbox::item::Tray::ALL
        .map(|tray| (tray, count(matching.iter().filter(|row| row.tray() == tray).count())));
    let mut groups: std::collections::BTreeMap<Group, Vec<&Row>> =
        std::collections::BTreeMap::new();
    for row in matching {
        groups.entry(Group::of(row, query.grouping)).or_default().push(row);
    }
    let cards = groups
        .into_iter()
        .filter(|(group, _)| query.group.as_ref().is_none_or(|key| group.key() == *key))
        .filter_map(|(group, all)| card(group, &all, query, now))
        .collect();
    let projects: std::collections::BTreeSet<&String> =
        rows.iter().flat_map(|row| &row.members).filter_map(|item| item.project.as_ref()).collect();
    View {
        counts,
        act_now_total: count(pinned.len()),
        act_now: pinned.into_iter().take(ACT_NOW_MAX).cloned().collect(),
        cards,
        projects: projects.into_iter().cloned().collect(),
    }
}
