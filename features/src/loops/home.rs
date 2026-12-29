pub const TOP_ITEMS_MAX: usize = 3;
pub const RELIABILITY_NAME: &str = "Reliability";
pub const CI_SPEED_NAME: &str = "CI speed and tests";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LoopKind {
    Custom,
    Reliability,
    CiSpeed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LoopHealth {
    Healthy,
    Attention,
    Critical,
}

impl LoopHealth {
    const fn severity(self) -> u8 {
        match self {
            Self::Healthy => 0,
            Self::Attention => 1,
            Self::Critical => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LoopCounts {
    pub needs_you: u32,
    pub in_flight: u32,
    pub snoozed: u32,
    pub done: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoopCard {
    pub id: String,
    pub project_slug: String,
    pub name: String,
    pub kind: LoopKind,
    pub health: LoopHealth,
    pub new_by_day: [u32; crate::inbox::view::DAYS],
    pub counts: LoopCounts,
    pub top_items: Vec<crate::inbox::view::Row>,
    pub paused: bool,
    pub last_activity_at: Option<time::OffsetDateTime>,
    pub created_at: Option<time::OffsetDateTime>,
    pub loop_public_id: Option<database::types::Uuidv7>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoopsHome {
    pub loops: Vec<LoopCard>,
    pub project_slugs: Vec<String>,
    pub missing: Vec<crate::inbox::item::Kind>,
    pub is_cut: bool,
    pub sentinel_paused: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomLoopInput {
    pub public_id: database::types::Uuidv7,
    pub project_slug: String,
    pub name: String,
    pub paused: bool,
    pub created_at: time::OffsetDateTime,
}

fn summarize_rows(
    matched: &[&crate::inbox::view::Row],
    now: time::OffsetDateTime,
    created_at: Option<time::OffsetDateTime>,
) -> (
    LoopHealth,
    [u32; crate::inbox::view::DAYS],
    LoopCounts,
    Vec<crate::inbox::view::Row>,
    Option<time::OffsetDateTime>,
) {
    let mut counts = LoopCounts::default();
    let mut has_critical = false;
    let mut has_high = false;
    let mut last_activity_at = created_at;
    let mut needs_you_rows: Vec<&crate::inbox::view::Row> = Vec::new();
    let mut in_flight_rows: Vec<&crate::inbox::view::Row> = Vec::new();

    for row in matched {
        let tray = row.tray();
        match tray {
            crate::inbox::item::Tray::NeedsYou => {
                counts.needs_you = counts.needs_you.saturating_add(row.problems);
                needs_you_rows.push(row);
            },
            crate::inbox::item::Tray::InFlight => {
                counts.in_flight = counts.in_flight.saturating_add(row.problems);
                in_flight_rows.push(row);
            },
            crate::inbox::item::Tray::Snoozed => {
                counts.snoozed = counts.snoozed.saturating_add(row.problems);
            },
            crate::inbox::item::Tray::Done => {
                counts.done = counts.done.saturating_add(row.problems);
            },
        }
        if matches!(tray, crate::inbox::item::Tray::NeedsYou | crate::inbox::item::Tray::InFlight) {
            match row.grade {
                sentinel::grade::Grade::Critical => has_critical = true,
                sentinel::grade::Grade::High => has_high = true,
                sentinel::grade::Grade::Medium | sentinel::grade::Grade::Low => {},
            }
        }
        let activity = row.head().changed_at.max(row.started_at);
        last_activity_at = Some(last_activity_at.map_or(activity, |prev| prev.max(activity)));
    }

    let health = if has_critical {
        LoopHealth::Critical
    } else if has_high || counts.needs_you > 0 {
        LoopHealth::Attention
    } else {
        LoopHealth::Healthy
    };

    let new_by_day = crate::inbox::view::new_by_day(matched, now);
    let top_items: Vec<crate::inbox::view::Row> =
        needs_you_rows.into_iter().chain(in_flight_rows).take(TOP_ITEMS_MAX).cloned().collect();

    (health, new_by_day, counts, top_items, last_activity_at)
}

#[must_use]
pub fn build_cards(
    enabled_projects: &[String],
    custom_loops: &[CustomLoopInput],
    rows: &[crate::inbox::view::Row],
    sentinel_paused: bool,
    project_filter: Option<&str>,
    now: time::OffsetDateTime,
) -> Vec<LoopCard> {
    let mut projects: Vec<&String> = enabled_projects
        .iter()
        .filter(|slug| project_filter.is_none_or(|wanted| slug.as_str() == wanted))
        .collect();
    projects.sort();
    projects.dedup();

    let mut cards = Vec::with_capacity(projects.len() * 2 + custom_loops.len());

    for slug in projects {
        let reliability_rows: Vec<&crate::inbox::view::Row> = rows
            .iter()
            .filter(|row| {
                row.has(|item| {
                    item.id.kind() == crate::inbox::item::Kind::Finding
                        && item.project.as_deref() == Some(slug.as_str())
                })
            })
            .collect();
        let (health, new_by_day, counts, top_items, last_activity_at) =
            summarize_rows(&reliability_rows, now, None);
        cards.push(LoopCard {
            id: format!("builtin:reliability:{slug}"),
            project_slug: slug.clone(),
            name: RELIABILITY_NAME.to_owned(),
            kind: LoopKind::Reliability,
            health,
            new_by_day,
            counts,
            top_items,
            paused: sentinel_paused,
            last_activity_at,
            created_at: None,
            loop_public_id: None,
        });

        let ci_rows: Vec<&crate::inbox::view::Row> = rows
            .iter()
            .filter(|row| {
                row.has(|item| {
                    item.id.kind() == crate::inbox::item::Kind::Insight
                        && item.project.as_deref() == Some(slug.as_str())
                })
            })
            .collect();
        let (health, new_by_day, counts, top_items, last_activity_at) =
            summarize_rows(&ci_rows, now, None);
        cards.push(LoopCard {
            id: format!("builtin:ci-speed:{slug}"),
            project_slug: slug.clone(),
            name: CI_SPEED_NAME.to_owned(),
            kind: LoopKind::CiSpeed,
            health,
            new_by_day,
            counts,
            top_items,
            paused: false,
            last_activity_at,
            created_at: None,
            loop_public_id: None,
        });
    }

    for custom in custom_loops {
        if project_filter.is_some_and(|wanted| custom.project_slug != wanted) {
            continue;
        }
        let loop_rows: Vec<&crate::inbox::view::Row> = rows
            .iter()
            .filter(|row| {
                row.has(|item| {
                    matches!(
                        &item.goal,
                        crate::inbox::item::Goal::Loop { public_id, .. }
                            if *public_id == custom.public_id
                    )
                })
            })
            .collect();
        let (health, new_by_day, counts, top_items, last_activity_at) =
            summarize_rows(&loop_rows, now, Some(custom.created_at));
        cards.push(LoopCard {
            id: custom.public_id.to_string(),
            project_slug: custom.project_slug.clone(),
            name: custom.name.clone(),
            kind: LoopKind::Custom,
            health,
            new_by_day,
            counts,
            top_items,
            paused: custom.paused,
            last_activity_at,
            created_at: Some(custom.created_at),
            loop_public_id: Some(custom.public_id),
        });
    }

    cards.sort_by(|left, right| {
        right
            .health
            .severity()
            .cmp(&left.health.severity())
            .then_with(|| right.counts.needs_you.cmp(&left.counts.needs_you))
            .then_with(|| left.project_slug.cmp(&right.project_slug))
            .then_with(|| left.name.cmp(&right.name))
    });

    cards
}

async fn load_projects_and_loops(
    connection: &mut database::ReadConnection<'_>,
) -> Result<(Vec<String>, Vec<CustomLoopInput>), database::Error> {
    let limit = std::num::NonZeroU16::new(database::queries::projects::LIST_LIMIT_MAX)
        .unwrap_or_else(|| unreachable!("LIST_LIMIT_MAX is positive"));
    let mut after = None;
    let mut slug_by_id = std::collections::BTreeMap::new();
    let mut project_slugs = Vec::new();
    loop {
        let page =
            database::queries::projects::list_projects(connection, false, after, limit).await?;
        let next_after = page.more_after().map(|row| *row.id);
        for project in page.into_rows() {
            let slug = project.slug.into_string();
            project_slugs.push(slug.clone());
            slug_by_id.insert(project.id, slug);
        }
        let Some(next) = next_after else {
            break;
        };
        after = Some(next);
    }
    project_slugs.sort();
    project_slugs.dedup();

    let found_loops = database::queries::loops::list_for_enabled_projects(connection).await?;
    let custom_loops = found_loops
        .into_iter()
        .filter_map(|found| {
            let project_slug = slug_by_id.get(&found.project_id)?.clone();
            Some(CustomLoopInput {
                public_id: found.public_id,
                project_slug,
                name: found.name.into_string(),
                paused: found.paused_at.is_some(),
                created_at: found.created_at,
            })
        })
        .collect();

    Ok((project_slugs, custom_loops))
}

pub async fn list_all(
    pool: &database::Pool,
    config: Option<&std::sync::Arc<sentinel::config::Config>>,
    project_filter: Option<String>,
) -> Result<LoopsHome, database::Error> {
    let metadata = pool.read(async move |connection| load_projects_and_loops(connection).await);
    let inbox = crate::inbox::load_for_loops(pool);
    let (metadata, inbox) = tokio::join!(metadata, inbox);
    let (project_slugs, custom_loops) = metadata?;
    let loaded = inbox?;

    let mut loops = build_cards(
        &project_slugs,
        &custom_loops,
        &loaded.rows,
        loaded.paused,
        project_filter.as_deref(),
        loaded.read_at,
    );

    let top_rows: Vec<&mut crate::inbox::view::Row> =
        loops.iter_mut().flat_map(|card| card.top_items.iter_mut()).collect();
    crate::inbox::fixes::recommend(pool, config, top_rows).await?;

    Ok(LoopsHome {
        loops,
        project_slugs,
        missing: loaded.missing,
        is_cut: loaded.is_cut,
        sentinel_paused: loaded.paused,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        CI_SPEED_NAME, CustomLoopInput, LoopHealth, LoopKind, RELIABILITY_NAME, TOP_ITEMS_MAX,
        build_cards,
    };

    fn ts(days_ago: i64) -> time::OffsetDateTime {
        time::OffsetDateTime::from_unix_timestamp(1_760_000_000).unwrap()
            - time::Duration::days(days_ago)
    }

    fn make_item(
        id: crate::inbox::item::ItemId,
        project: &str,
        title: &str,
        goal: crate::inbox::item::Goal,
        state: crate::inbox::item::State,
        grade: sentinel::grade::Grade,
        days_ago: i64,
    ) -> crate::inbox::item::Item {
        let at = ts(days_ago);
        let ruled = sentinel::grade::Graded { grade, reason: "rule".to_owned() };
        crate::inbox::item::Item {
            id,
            title: title.to_owned(),
            subject: Some(project.to_owned()),
            probe: None,
            project: Some(project.to_owned()),
            goal,
            state,
            note: None,
            grade,
            reason: "rule".to_owned(),
            ruled,
            choice: None,
            weight: 1.0,
            raised_at: at,
            started_at: at,
            changed_at: at,
            stopped_at: None,
            comebacks: 0,
            issue_url: None,
            pull_request_url: None,
            repeats: None,
            signal: None,
            fix: None,
        }
    }

    #[test]
    fn projects_builtin_loops_for_every_enabled_project_alongside_custom_loops() {
        let now = ts(0);
        let loop_id: database::types::Uuidv7 =
            "01950000-0000-7000-8000-000000000001".parse().unwrap();
        let suggestion_id: database::types::Uuidv7 =
            "01950000-0000-7000-8000-000000000002".parse().unwrap();
        let fingerprint: database::types::sentinel::SentinelFingerprint =
            "a".repeat(16).parse().unwrap();

        let items = vec![
            make_item(
                crate::inbox::item::ItemId::Finding(fingerprint),
                "garimpo",
                "Worker pod OOMKilled",
                crate::inbox::item::Goal::Reliability,
                crate::inbox::item::State::Suggested,
                sentinel::grade::Grade::Critical,
                0,
            ),
            make_item(
                crate::inbox::item::ItemId::Insight(
                    database::types::InsightId::try_from(42).unwrap(),
                ),
                "garimpo",
                "cargo test slowed 38%",
                crate::inbox::item::Goal::Performance,
                crate::inbox::item::State::Suggested,
                sentinel::grade::Grade::Medium,
                1,
            ),
            make_item(
                crate::inbox::item::ItemId::Suggestion(suggestion_id),
                "lune",
                "Quarantine flaky async test",
                crate::inbox::item::Goal::Loop {
                    public_id: loop_id,
                    name: "Trustworthy tests".to_owned(),
                },
                crate::inbox::item::State::Filed,
                sentinel::grade::Grade::Low,
                2,
            ),
        ];

        let rows = crate::inbox::view::rows(items);
        let projects = vec!["garimpo".to_owned(), "lune".to_owned()];
        let custom = vec![CustomLoopInput {
            public_id: loop_id,
            project_slug: "lune".to_owned(),
            name: "Trustworthy tests".to_owned(),
            paused: false,
            created_at: ts(5),
        }];

        let cards = build_cards(&projects, &custom, &rows, false, None, now);
        assert_eq!(cards.len(), 5);

        let reliability_garimpo = cards
            .iter()
            .find(|card| card.project_slug == "garimpo" && card.kind == LoopKind::Reliability)
            .unwrap();
        assert_eq!(reliability_garimpo.name, RELIABILITY_NAME);
        assert_eq!(reliability_garimpo.health, LoopHealth::Critical);
        assert_eq!(reliability_garimpo.counts.needs_you, 1);
        assert_eq!(reliability_garimpo.top_items.len(), 1);
        assert_eq!(reliability_garimpo.new_by_day[crate::inbox::view::DAYS - 1], 1);

        let ci_garimpo = cards
            .iter()
            .find(|card| card.project_slug == "garimpo" && card.kind == LoopKind::CiSpeed)
            .unwrap();
        assert_eq!(ci_garimpo.name, CI_SPEED_NAME);
        assert_eq!(ci_garimpo.health, LoopHealth::Attention);
        assert_eq!(ci_garimpo.counts.needs_you, 1);

        let custom_lune = cards.iter().find(|card| card.kind == LoopKind::Custom).unwrap();
        assert_eq!(custom_lune.name, "Trustworthy tests");
        assert_eq!(custom_lune.health, LoopHealth::Healthy);
        assert_eq!(custom_lune.counts.in_flight, 1);
        assert_eq!(custom_lune.top_items.len(), 1);

        assert_eq!(cards[0].id, "builtin:reliability:garimpo");
    }

    #[test]
    fn filters_by_project_and_caps_top_items_to_three() {
        let now = ts(0);
        let items: Vec<_> = (1..=5_i64)
            .map(|id| {
                make_item(
                    crate::inbox::item::ItemId::Insight(
                        database::types::InsightId::try_from(id).unwrap(),
                    ),
                    "garimpo",
                    &format!("Insight {id}"),
                    crate::inbox::item::Goal::Performance,
                    crate::inbox::item::State::Suggested,
                    sentinel::grade::Grade::Medium,
                    0,
                )
            })
            .collect();
        let rows = crate::inbox::view::rows(items);
        let projects = vec!["garimpo".to_owned(), "lune".to_owned()];

        let cards = build_cards(&projects, &[], &rows, true, Some("garimpo"), now);
        assert_eq!(cards.len(), 2);
        let ci = cards.iter().find(|card| card.kind == LoopKind::CiSpeed).unwrap();
        assert_eq!(ci.counts.needs_you, 5);
        assert_eq!(ci.top_items.len(), TOP_ITEMS_MAX);
        let rel = cards.iter().find(|card| card.kind == LoopKind::Reliability).unwrap();
        assert!(rel.paused);
    }
}
