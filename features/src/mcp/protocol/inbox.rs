#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ListInboxArgs {
    project: Option<String>,
    kind: Option<String>,
    grade: Option<String>,
    tray: Option<String>,
    state: Option<String>,
    offset: Option<u32>,
    limit: Option<u32>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct GetInboxItemArgs {
    kind: String,
    id: String,
}

#[must_use]
pub const fn kind_name(kind: crate::inbox::item::Kind) -> &'static str {
    match kind {
        crate::inbox::item::Kind::Insight => "insight",
    }
}

#[must_use]
pub const fn grade_name(grade: crate::grade::Grade) -> &'static str {
    match grade {
        crate::grade::Grade::Low => "low",
        crate::grade::Grade::Medium => "medium",
        crate::grade::Grade::High => "high",
        crate::grade::Grade::Critical => "critical",
    }
}

#[must_use]
pub const fn tray_name(tray: crate::inbox::item::Tray) -> &'static str {
    match tray {
        crate::inbox::item::Tray::NeedsYou => "needs_you",
        crate::inbox::item::Tray::InFlight => "in_flight",
        crate::inbox::item::Tray::Snoozed => "snoozed",
        crate::inbox::item::Tray::Done => "done",
    }
}

#[must_use]
pub const fn state_name(state: crate::inbox::item::State) -> &'static str {
    match state {
        crate::inbox::item::State::GotWorse => "got_worse",
        crate::inbox::item::State::NotFixed => "not_fixed",
        crate::inbox::item::State::CheckNow => "check_now",
        crate::inbox::item::State::CantTell => "cant_tell",
        crate::inbox::item::State::Suggested => "suggested",
        crate::inbox::item::State::Filed => "filed",
        crate::inbox::item::State::Measuring => "measuring",
        crate::inbox::item::State::Verifying => "verifying",
        crate::inbox::item::State::Fixed => "fixed",
        crate::inbox::item::State::Snoozed => "snoozed",
        crate::inbox::item::State::Stopped => "stopped",
        crate::inbox::item::State::Resolved => "resolved",
        crate::inbox::item::State::Dismissed => "dismissed",
    }
}

fn one_of<T: Copy, const N: usize>(
    field: &str,
    all: [T; N],
    name: fn(T) -> &'static str,
    raw: &str,
) -> Result<T, String> {
    all.into_iter()
        .find(|value| name(*value) == raw)
        .ok_or_else(|| format!("{field} must be one of: {}", all.map(name).join(", ")))
}

fn parse_kind(raw: &str) -> Result<crate::inbox::item::Kind, String> {
    one_of("kind", crate::inbox::item::Kind::ALL, kind_name, raw)
}

pub fn parse_list(raw: serde_json::Value) -> Result<crate::inbox::Asked, String> {
    let args: ListInboxArgs =
        serde_json::from_value(raw).map_err(|error| format!("invalid arguments: {error}"))?;
    let kind = args.kind.as_deref().map(parse_kind).transpose()?;
    let grade = args
        .grade
        .as_deref()
        .map(|raw| one_of("grade", crate::grade::Grade::ALL, grade_name, raw))
        .transpose()?;
    let state = args
        .state
        .as_deref()
        .map(|raw| one_of("state", crate::inbox::item::State::ALL, state_name, raw))
        .transpose()?;
    let tray = args
        .tray
        .as_deref()
        .map(|raw| one_of("tray", crate::inbox::item::Tray::ALL, tray_name, raw))
        .transpose()?;
    let tray = match (tray, state) {
        (Some(tray), Some(state)) if state.tray() != tray => {
            return Err(format!(
                "state {} is in the tray {}, not in {}",
                state_name(state),
                tray_name(state.tray()),
                tray_name(tray)
            ));
        },
        (Some(tray), _) => tray,
        (None, Some(state)) => state.tray(),
        (None, None) => crate::inbox::item::Tray::NeedsYou,
    };
    let project =
        args.project.as_deref().map(crate::mcp::protocol::parse_project_filter).transpose()?;
    let skip = usize::try_from(args.offset.unwrap_or_default())
        .map_err(|_| "offset is too large".to_owned())?;
    let take = crate::mcp::protocol::parse_page_limit(args.limit)?.get().into();
    Ok(crate::inbox::Asked { tray, project, kind, grade, state, skip, take })
}

pub fn parse_id(raw: serde_json::Value) -> Result<crate::inbox::item::ItemId, String> {
    let args: GetInboxItemArgs =
        serde_json::from_value(raw).map_err(|error| format!("invalid arguments: {error}"))?;
    let kind = parse_kind(&args.kind)?;
    crate::inbox::item::ItemId::parse(kind, &args.id)
        .ok_or_else(|| format!("id isn't an id of the kind {}", kind_name(kind)))
}
