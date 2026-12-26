const NAME_BYTES_MAX: usize = 44;
const FUNCTION_BYTES_MAX: usize = 60;
const HOUR_SECONDS: f64 = 3_600.0;
const DAY_SECONDS: f64 = 24.0 * HOUR_SECONDS;
const TIMES_FROM: f64 = 2.0;
pub(crate) const FAILING_FROM: f64 = 0.05;
const COARSE_FROM_HOURS: f64 = 1_000.0;
const COPY_PREFIXES: [&str; 3] =
    ["Resolve trace anomaly: ", "Address log burst: ", "Resolve metric regression: "];

const _: () = assert!(
    3 * NAME_BYTES_MAX + FUNCTION_BYTES_MAX < database::types::insights::INSIGHT_TITLE_BYTES_MAX
);

fn grouped(whole: &str) -> String {
    let mut out = String::with_capacity(whole.len() + whole.len() / 3);
    for (index, digit) in whole.char_indices() {
        if index > 0 && (whole.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

pub(crate) fn count(number: impl std::fmt::Display) -> String {
    let digits = number.to_string();
    if digits.bytes().all(|byte| byte.is_ascii_digit()) { grouped(&digits) } else { digits }
}

pub(crate) fn number(value: f64) -> String {
    let value = if value.is_finite() { value.max(0.0) } else { 0.0 };
    if value >= 9.95 {
        return grouped(&format!("{value:.0}"));
    }
    let short = format!("{value:.1}");
    short.strip_suffix(".0").map_or(short.clone(), str::to_owned)
}

pub(crate) fn duration(seconds: f64) -> String {
    let seconds = if seconds.is_finite() { seconds.max(0.0) } else { 0.0 };
    if seconds == 0.0 {
        "0 s".to_owned()
    } else if seconds < 0.9995 {
        format!("{} ms", number((seconds * 1_000.0).max(1.0).round()))
    } else if seconds < 59.5 {
        format!("{} s", number(seconds))
    } else if seconds < 1.5 * HOUR_SECONDS {
        format!("{} min", number(seconds / 60.0))
    } else if seconds < 2.0 * DAY_SECONDS {
        format!("{} h", number(seconds / HOUR_SECONDS))
    } else {
        format!("{} days", number(seconds / DAY_SECONDS))
    }
}

pub(crate) fn percent(share: f64) -> String {
    let share = if share.is_finite() { share.max(0.0) } else { 0.0 };
    match format!("{:.0}", share * 100.0) {
        zero if zero == "0" && share > 0.0 => "under 1%".to_owned(),
        whole => format!("{}%", grouped(&whole)),
    }
}

pub(crate) fn plural(number: u32, one: &str, many: &str) -> String {
    if number == 1 { format!("1 {one}") } else { format!("{} {many}", count(number)) }
}

pub(crate) fn lost_a_week(minutes: f64) -> String {
    let time = if minutes < 89.5 {
        format!("{} min", number(minutes))
    } else {
        let hours = minutes / 60.0;
        let hours = if hours < COARSE_FROM_HOURS { hours } else { (hours / 10.0).round() * 10.0 };
        format!("{} h", number(hours))
    };
    format!("about {time} lost a week")
}

fn shorten(name: &str, bytes_max: usize) -> String {
    let mut rest = name.trim();
    while rest.len() > bytes_max {
        let next = [rest.find("::").map(|at| at + 2), rest.find('/').map(|at| at + 1)];
        match next.into_iter().flatten().min().filter(|at| *at < rest.len()) {
            Some(at) => rest = &rest[at..],
            None => break,
        }
    }
    if rest.len() <= bytes_max {
        return if rest.is_empty() { "-".to_owned() } else { rest.to_owned() };
    }
    let start = rest.ceil_char_boundary(rest.len() - (bytes_max - '…'.len_utf8()));
    let tail = &rest[start..];
    let whole = tail
        .find(|found: char| !found.is_alphanumeric())
        .map(|at| tail[at..].trim_start_matches(|found: char| !found.is_alphanumeric()));
    format!("…{}", whole.filter(|whole| !whole.is_empty()).unwrap_or(tail))
}

pub(crate) fn name(raw: &str) -> String {
    shorten(raw, NAME_BYTES_MAX)
}

pub(crate) fn capitalized(text: &str) -> String {
    let mut characters = text.chars();
    characters
        .next()
        .map_or_else(String::new, |first| first.to_uppercase().chain(characters).collect())
}

pub(crate) fn listed(names: &[&str], shown_max: usize) -> String {
    assert!(shown_max > 0);
    let mut shown: Vec<String> = names.iter().take(shown_max).map(|found| name(found)).collect();
    if names.len() > shown.len() {
        shown.push(format!("{} more", names.len() - shown.len()));
    }
    match shown.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => shown.join(", "),
    }
}

pub(crate) fn code_place(file: &str, function: Option<&str>) -> String {
    let file_name = match file.rsplit('/').next() {
        Some("lib.rs" | "main.rs" | "mod.rs") | None => file,
        Some(file_name) => file_name,
    };
    let function = function
        .map(str::trim)
        .filter(|function| !function.is_empty())
        .map(|function| function.rsplit("::").next().unwrap_or(function).trim())
        .filter(|function| !function.is_empty() && !function.contains(' '));
    match function {
        Some(function) => {
            format!("{} of {}", shorten(function, FUNCTION_BYTES_MAX), name(file_name))
        },
        None => name(file),
    }
}

pub(crate) fn fuzz_crash_title(project: &str, target: &str, kind: &str) -> String {
    let what = match kind {
        "oom" => "runs out of memory",
        "timeout" | "slow_unit" => "hangs on some inputs",
        "leak" => "leaks memory on some inputs",
        _ => "crashes on some inputs",
    };
    format!("Fuzz target {} of {} {what}", name(target), name(project))
}

pub(crate) fn crash_rate_title(project: &str, target: &str, crashed: u32, runs: u32) -> String {
    let (target, project) = (name(target), name(project));
    format!("Fuzz target {target} of {project} crashed in {crashed} of {runs} runs")
}

pub(crate) fn fuzz_targets(project: &str, targets: &[&str]) -> String {
    match targets {
        [only] => format!("Fuzz target {} of {}", name(only), name(project)),
        _ => format!("{} fuzz targets of {}", count(targets.len()), name(project)),
    }
}

pub(crate) fn no_work_title(project: &str, targets: &[&str]) -> String {
    let verb = if targets.len() == 1 { "ends" } else { "end" };
    format!("{} {verb} before fuzzing starts", fuzz_targets(project, targets))
}

pub(crate) fn stuck_title(project: &str, targets: &[&str]) -> String {
    let verb = if targets.len() == 1 { "finds" } else { "find" };
    format!("{} {verb} no new code", fuzz_targets(project, targets))
}

pub(crate) fn slower_title(project: &str, targets: &[&str], lost: f64) -> String {
    let subject = fuzz_targets(project, targets);
    if targets.len() == 1 {
        format!("{subject} got {} slower", percent(lost))
    } else {
        format!("{subject} got slower")
    }
}

pub(crate) fn mutants_title(project: &str, place: &str, survivors: u32) -> String {
    let changes = plural(survivors, "change", "changes");
    format!("Tests of {} miss {changes} in {place}", name(project))
}

pub(crate) fn slow_check_title(project: &str, slow: &str, seconds: f64, budget: f64) -> String {
    assert!(budget > 0.0);
    let ratio = (seconds / budget).max(1.0);
    let over = if ratio >= TIMES_FROM {
        format!("takes {} times", number(ratio))
    } else {
        format!("is {} over", percent((ratio - 1.0).max(0.01)))
    };
    format!("Check {} of {} {over} its time budget", name(slow), name(project))
}

pub(crate) fn shared_build_title(project: &str, build: &str, jobs: &[&str]) -> String {
    let held = match jobs {
        [one, other] => format!("{} and {}", name(one), name(other)),
        _ => plural(u32::try_from(jobs.len()).unwrap_or(u32::MAX), "check", "checks"),
    };
    format!("Building {} holds up {held} of {}", name(build), name(project))
}

pub(crate) fn flaky_check_title(project: &str, flaky: &str) -> String {
    format!("Check {} of {} fails at random", name(flaky), name(project))
}

pub(crate) fn rebuild_title(project: &str, check: &str) -> String {
    format!(
        "Check {} of {} rebuilds dependencies that are already built",
        name(check),
        name(project)
    )
}

pub(crate) fn fleet_queue_title(seconds: f64) -> String {
    format!("CI jobs of the fleet can wait {} for workers", duration(seconds))
}

pub(crate) fn slow_span_title(service: &str, span: &str, p95_ms: f64, error_rate: f64) -> String {
    let (span, service) = (name(span), name(service));
    if error_rate >= FAILING_FROM {
        format!("{} of the calls of {span} in {service} fail", percent(error_rate))
    } else {
        format!("Some calls of {span} in {service} take over {}", duration(p95_ms / 1_000.0))
    }
}

const fn metric(metric: database::types::insights::InsightMetric) -> &'static str {
    match metric {
        database::types::insights::InsightMetric::RunDurationP50 => "the time of a typical run",
        database::types::insights::InsightMetric::RunDurationP95 => "the time of the slowest runs",
        database::types::insights::InsightMetric::JobDurationP50 => "the time of a typical job",
        database::types::insights::InsightMetric::JobDurationP95 => "the time of the slowest jobs",
        database::types::insights::InsightMetric::QueueWaitP50 => "the typical wait for a worker",
        database::types::insights::InsightMetric::QueueWaitP95 => "the longest wait for a worker",
        database::types::insights::InsightMetric::WorkerUtilisation => {
            "the share of time that the worker is busy"
        },
        database::types::insights::InsightMetric::FailureRate => "the share of runs that fail",
        database::types::insights::InsightMetric::InfraFailureRate => {
            "the share of runs that fail because of a machine or the network"
        },
        database::types::insights::InsightMetric::CodeFailureRate => {
            "the share of runs that fail because of the code"
        },
        database::types::insights::InsightMetric::FlakyRate => {
            "the share of commits where it fails at random"
        },
        database::types::insights::InsightMetric::MutationClusterSurvivors => {
            "the number of changes that no test notices"
        },
    }
}

pub(crate) fn watched(insight: &database::queries::insights::Insight) -> &'static str {
    let fingerprint = insight.fingerprint.as_ref().map_or("", |found| found.as_str());
    let shares = [
        ("fuzz:crash", "the share of runs that crash"),
        ("fuzz:no-work", "the share of runs that end before fuzzing starts"),
        ("fuzz:stuck", "the share of fuzz targets that find no new code"),
        ("fuzz:slower", "the share of fuzz targets that got slower"),
    ];
    let found = shares.into_iter().find(|(prefix, _)| fingerprint.starts_with(prefix));
    found.map_or_else(|| metric(insight.target.metric()), |(_, words)| words)
}

pub(crate) fn scope(insight: &database::queries::insights::Insight) -> String {
    if crate::insights::is_about_the_fleet(insight) {
        return "the fleet".to_owned();
    }
    match insight.target.scope() {
        database::types::insights::InsightScope::Project => "the project".to_owned(),
        database::types::insights::InsightScope::Check(check) => {
            format!("check {}", name(check.as_str()))
        },
        database::types::insights::InsightScope::Machine(machine) => {
            format!("machine {}", name(machine.as_str()))
        },
    }
}

pub(super) fn shown_title(project: &str, stored: &str) -> String {
    older_title(project, stored).unwrap_or_else(|| stored.to_owned())
}

pub(crate) fn title(project: &str, insight: &database::queries::insights::Insight) -> String {
    shown_title(project, insight.title.as_str())
}

pub(crate) fn measured(
    metric: database::types::insights::InsightMetric,
    value: database::types::insights::MetricValue,
) -> String {
    if metric.is_ratio() {
        percent(value.get())
    } else if metric.is_count() {
        number(value.get())
    } else {
        duration(value.get())
    }
}

fn counted(text: &str) -> Option<(u32, &str)> {
    let (number, rest) = text.split_once(' ')?;
    Some((number.parse().ok()?, rest))
}

fn older_seconds(text: &str) -> Option<f64> {
    if let Some(minutes) = text.strip_suffix('m') {
        return minutes.parse::<f64>().ok().map(|minutes| minutes * 60.0);
    }
    text.strip_suffix('s')?.parse().ok()
}

fn older_survivors(project: &str, title: &str) -> Option<String> {
    let (survivors, rest) = counted(title.strip_prefix("Kill ")?)?;
    let label = ["surviving mutants in ", "surviving mutant in ", "survivors in ", "survivor in "]
        .into_iter()
        .find_map(|noun| rest.strip_prefix(noun))?;
    let (file, function) =
        label.split_once("::").map_or((label, None), |(file, name)| (file, Some(name)));
    Some(mutants_title(project, &code_place(file, function), survivors))
}

fn older_slow_check(project: &str, title: &str) -> Option<String> {
    let (check, rest) = title.split_once(" exceeds the 5 min budget (median ")?;
    let seconds = older_seconds(rest.strip_suffix(" uncached)")?)?;
    Some(slow_check_title(project, check, seconds, 300.0))
}

fn older_trend(project: &str, title: &str) -> Option<String> {
    if let Some(rest) = title.strip_prefix("Fuzz target ") {
        if let Some(target) = rest.strip_suffix(" does no work") {
            return Some(no_work_title(project, &[target]));
        }
        if let Some(target) = rest.strip_suffix(" finds no new code") {
            return Some(stuck_title(project, &[target]));
        }
        let (target, lost) = rest.strip_suffix("% slower")?.split_once(" got ")?;
        return Some(slower_title(project, &[target], lost.parse::<f64>().ok()? / 100.0));
    }
    let (number, rest) = title.split_once(" fuzz targets ")?;
    let number: u32 = number.parse().ok()?;
    let verb = match rest {
        "do no work" => "end before fuzzing starts",
        "find no new code" | "got slower" => rest,
        _ => return None,
    };
    Some(format!("{} fuzz targets of {} {verb}", count(number), name(project)))
}

fn older_copy(title: &str) -> Option<String> {
    let mut rest = COPY_PREFIXES.into_iter().find_map(|prefix| title.strip_prefix(prefix))?;
    let mut out = String::with_capacity(rest.len());
    while let Some((before, after)) = rest.split_once('<') {
        out.push_str(before);
        match after.split_once('>') {
            Some((token, after))
                if !token.is_empty() && token.bytes().all(|byte| byte.is_ascii_lowercase()) =>
            {
                out.push('…');
                rest = after;
            },
            _ => {
                out.push('<');
                rest = after;
            },
        }
    }
    out.push_str(rest);
    Some(out).filter(|title| !title.trim().is_empty())
}

fn older_title(project: &str, title: &str) -> Option<String> {
    if title == "Fleet CI queue wait" {
        return Some("CI jobs of the fleet can wait long for workers".to_owned());
    }
    if let Some(rest) = title.strip_prefix("Fix ")
        && let Some((kind, target)) = rest.split_once(" crash in fuzz target ")
    {
        return Some(fuzz_crash_title(project, target, kind));
    }
    if let Some(rest) = title.strip_prefix("Reduce ")
        && let Some((share, target)) = rest.split_once("% crash rate on fuzz target ")
        && share.parse::<u32>().is_ok()
    {
        let (target, project) = (name(target), name(project));
        return Some(format!("Fuzz target {target} of {project} crashed in {share}% of its runs"));
    }
    if let Some(rest) = title.strip_prefix("Stabilize flaky check ") {
        let flaky = rest.split_once(" (").map_or(rest, |(flaky, _)| flaky);
        return Some(flaky_check_title(project, flaky));
    }
    if let Some(check) = title.strip_prefix("Repeated Cargo dependency rebuilds in ") {
        return Some(rebuild_title(project, check));
    }
    older_survivors(project, title)
        .or_else(|| older_slow_check(project, title))
        .or_else(|| older_trend(project, title))
        .or_else(|| older_copy(title))
}

pub(crate) fn older_impact(impact: &str) -> Option<String> {
    let text = impact.strip_suffix(" min lost/week")?;
    if let Some(minutes) = text.strip_prefix("At most ") {
        let lost = lost_a_week(minutes.parse().ok()?);
        return Some(lost.replacen("about", "at most", 1));
    }
    Some(lost_a_week(text.strip_prefix('~')?.parse().ok()?))
}

#[cfg(test)]
mod tests {
    #[test]
    fn numbers_are_rounded_for_people() {
        let durations = [0.0, 0.25, 45.0, 59.9, 450.0, 600.0, 9_000.0, 129_600.0, 259_200.0];
        let read = durations.map(super::duration);
        assert_eq!(
            read,
            ["0 s", "250 ms", "45 s", "1 min", "7.5 min", "10 min", "2.5 h", "36 h", "3 days"]
        );
        assert_eq!(super::duration(f64::NAN), "0 s");
        let numbers = [0.0, 1.04, 9.94, 9.96, 1_234.5, 1_234_567.0].map(super::number);
        assert_eq!(numbers, ["0", "1", "9.9", "10", "1,234", "1,234,567"]);
        assert_eq!(super::count(128), "128");
        assert_eq!(super::count(12_345), "12,345");
        assert_eq!([0.0, 0.001, 0.254, 1.0].map(super::percent), ["0%", "under 1%", "25%", "100%"]);
        assert_eq!(super::plural(1, "run", "runs"), "1 run");
        assert_eq!(super::plural(1_200, "run", "runs"), "1,200 runs");
        assert_eq!(super::lost_a_week(2_340.0), "about 39 h lost a week");
        assert_eq!(super::lost_a_week(12.4), "about 12 min lost a week");
    }

    #[test]
    fn long_names_lose_whole_parts_on_the_left() {
        assert_eq!(super::name("parse"), "parse");
        assert_eq!(
            super::name("acme_parser::formats::headers::tests::a_header_without_a_value"),
            "headers::tests::a_header_without_a_value"
        );
        assert_eq!(
            super::name("services/gateway/src/routes/internal/session_tokens.rs"),
            "src/routes/internal/session_tokens.rs"
        );
        let one_word = "a".repeat(60);
        let short = super::name(&one_word);
        assert!(short.starts_with('…') && short.len() <= super::NAME_BYTES_MAX, "{short}");
        assert_eq!(super::name("one-very-long-check-name-with-many-words-in-its-name"), {
            "…check-name-with-many-words-in-its-name"
        });
        assert_eq!(super::code_place("src/parser.rs", Some("Parser::next")), "next of parser.rs");
        assert_eq!(super::code_place("seal/src/lib.rs", Some("open")), "open of seal/src/lib.rs");
        assert_eq!(super::code_place("src/parser.rs", Some(" ")), "src/parser.rs");
        assert_eq!(super::code_place("src/parser.rs", None), "src/parser.rs");
    }

    #[test]
    fn titles_that_older_sweeps_stored_name_their_subject_too() {
        for (stored, read) in [
            ("Fix oom crash in fuzz target parse", "Fuzz target parse of acme runs out of memory"),
            (
                "Reduce 40% crash rate on fuzz target parse",
                "Fuzz target parse of acme crashed in 40% of its runs",
            ),
            ("Stabilize flaky check e2e (25%)", "Check e2e of acme fails at random"),
            (
                "Repeated Cargo dependency rebuilds in test",
                "Check test of acme rebuilds dependencies that are already built",
            ),
            (
                "Kill 4 surviving mutants in src/parser.rs::parse_header",
                "Tests of acme miss 4 changes in parse_header of parser.rs",
            ),
            ("Kill 1 survivor in src/parser.rs", "Tests of acme miss 1 change in src/parser.rs"),
            (
                "test exceeds the 5 min budget (median 7.5m uncached)",
                "Check test of acme is 50% over its time budget",
            ),
            (
                "Fuzz target parse does no work",
                "Fuzz target parse of acme ends before fuzzing starts",
            ),
            ("3 fuzz targets do no work", "3 fuzz targets of acme end before fuzzing starts"),
            ("Fuzz target parse finds no new code", "Fuzz target parse of acme finds no new code"),
            ("Fuzz target parse got 60% slower", "Fuzz target parse of acme got 60% slower"),
            ("4 fuzz targets got slower", "4 fuzz targets of acme got slower"),
            ("Fleet CI queue wait", "CI jobs of the fleet can wait long for workers"),
            ("Address log burst: gateway lost <num> jobs", "gateway lost … jobs"),
            ("Resolve metric regression: a < b", "a < b"),
        ] {
            assert_eq!(super::older_title("acme", stored).as_deref(), Some(read), "{stored}");
        }
        for current in [
            "Check e2e of acme fails at random",
            "Fuzz target parse of acme finds new bugs",
            "Kill the old worker",
            "Fix the login page",
            "3 fuzz targets of acme got slower",
        ] {
            assert_eq!(super::older_title("acme", current), None, "{current}");
        }
        for (stored, read) in [
            ("~2340.0 min lost/week", Some("about 39 h lost a week")),
            ("~140469.1 min lost/week", Some("about 2,340 h lost a week")),
            ("At most 45.0 min lost/week", Some("at most 45 min lost a week")),
            ("about 39 h lost a week", None),
            ("Fewer red runs", None),
        ] {
            assert_eq!(super::older_impact(stored).as_deref(), read, "{stored}");
        }
    }
}
