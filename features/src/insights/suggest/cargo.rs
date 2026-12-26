const MISS_MIN_EXTERNAL_CRATES: u32 = 5;
const LISTED_COMMANDS_MAX: usize = 8;
const LISTED_SELECTIONS_BYTES_MAX: usize = 320;
const CONTEXT_DETAILS: usize = 4;
const UPPER_BOUND_RANK_MAX: f64 = crate::insights::suggest::CI_MIN_WEEKLY_MINUTES - 0.01;
const _: () = assert!(
    LISTED_COMMANDS_MAX + CONTEXT_DETAILS
        <= database::types::insights::INSIGHT_EVIDENCE_DETAILS_MAX
);
const _: () = assert!(
    LISTED_SELECTIONS_BYTES_MAX < database::types::insights::INSIGHT_OPTION_TRADEOFFS_BYTES_MAX
);

impl crate::insights::suggest::CargoCommandRun {
    fn is_miss(&self) -> bool {
        self.external_crates > 0 && self.seconds.is_finite()
    }

    fn is_clean(&self) -> bool {
        self.external_crates == 0 && self.workspace_crates > 0 && self.seconds.is_finite()
    }

    fn command_label(&self) -> &str {
        self.command.split_once(" -- ").map_or(self.command.as_str(), |(command, _)| command)
    }

    fn selection_label(&self) -> String {
        Invocation::parse(&self.command)
            .map(|invocation| invocation.label())
            .filter(|label| !label.is_empty())
            .unwrap_or_else(|| self.command_label().to_owned())
    }
}

impl crate::insights::suggest::CargoJobScan {
    fn misses(&self) -> Vec<&crate::insights::suggest::CargoCommandRun> {
        let mut misses: Vec<_> = self.commands.iter().filter(|run| run.is_miss()).collect();
        misses.sort_by(|left, right| {
            right
                .external_crates
                .cmp(&left.external_crates)
                .then_with(|| right.seconds.total_cmp(&left.seconds))
        });
        misses
    }

    fn external_crates(&self) -> u32 {
        self.misses().iter().fold(0, |sum, run| sum.saturating_add(run.external_crates))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Selection {
    packages: std::collections::BTreeSet<String>,
    targets: std::collections::BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct BuildFlags {
    profile: String,
    others: std::collections::BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Invocation {
    subcommand: String,
    selection: Selection,
    features: std::collections::BTreeSet<String>,
    flags: BuildFlags,
}

fn split_option(token: &str) -> (&str, Option<&str>) {
    if token.starts_with("--") {
        return token.split_once('=').map_or((token, None), |(name, value)| (name, Some(value)));
    }
    let takes_value = ["-p", "-F", "-Z"].iter().any(|name| token.starts_with(name));
    if takes_value && token.len() > 2 {
        let (name, value) = token.split_at(2);
        return (name, Some(value.trim_start_matches('=')));
    }
    (token, None)
}

impl Invocation {
    fn parse(command: &str) -> Option<Self> {
        let mut tokens = command.split_whitespace().take_while(|token| *token != "--").peekable();
        if tokens.next() != Some("cargo") {
            return None;
        }
        let mut others = std::collections::BTreeSet::new();
        if let Some(toolchain) = tokens.next_if(|token| token.starts_with('+')) {
            others.insert(toolchain.to_owned());
        }
        let subcommand = tokens.next()?.to_owned();
        if !subcommand.starts_with(|first: char| first.is_ascii_lowercase()) {
            return None;
        }
        let mut packages = std::collections::BTreeSet::new();
        let mut targets = std::collections::BTreeSet::new();
        let mut features = std::collections::BTreeSet::new();
        let mut profile = "dev".to_owned();
        while let Some(token) = tokens.next() {
            let (name, attached) = split_option(token);
            match name {
                "--workspace" | "--all" => {
                    packages.insert("--workspace".to_owned());
                },
                "--all-targets" | "--lib" | "--bins" | "--tests" | "--examples" | "--benches"
                | "--doc" => {
                    targets.insert(name.to_owned());
                },
                "--all-features" | "--no-default-features" => {
                    features.insert(name.to_owned());
                },
                "--release" | "-r" => "release".clone_into(&mut profile),
                "-p" | "--package" | "--exclude" | "--manifest-path" | "--bin" | "--test"
                | "--example" | "--bench" | "-F" | "--features" | "--profile"
                | "--cargo-profile" | "--target" | "--target-dir" | "--config" | "-Z" => {
                    let value = attached.or_else(|| tokens.next())?;
                    if value.matches(['\'', '"']).count() % 2 == 1 {
                        return None;
                    }
                    match name {
                        "-p" | "--package" => {
                            packages.insert(format!("-p {value}"));
                        },
                        "--exclude" | "--manifest-path" => {
                            packages.insert(format!("{name} {value}"));
                        },
                        "--bin" | "--test" | "--example" | "--bench" => {
                            targets.insert(format!("{name} {value}"));
                        },
                        "-F" | "--features" => {
                            features.extend(
                                value
                                    .split(',')
                                    .filter(|feature| !feature.is_empty())
                                    .map(|feature| format!("--features {feature}")),
                            );
                        },
                        "--profile" if subcommand == "nextest" => {},
                        "--profile" | "--cargo-profile" => value.clone_into(&mut profile),
                        _ => {
                            others.insert(format!("{name} {value}"));
                        },
                    }
                },
                _ => {},
            }
        }
        Some(Self {
            subcommand,
            selection: Selection { packages, targets },
            features,
            flags: BuildFlags { profile, others },
        })
    }

    fn only_checks(&self) -> bool {
        matches!(self.subcommand.as_str(), "check" | "clippy")
    }

    fn label(&self) -> String {
        self.selection
            .packages
            .iter()
            .chain(&self.selection.targets)
            .chain(&self.features)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" ")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct ComparableKey {
    subcommand: String,
    selection: Selection,
    features: std::collections::BTreeSet<String>,
    workspace_crates: u32,
    codegen_flags: Option<BuildFlags>,
}

impl ComparableKey {
    fn of(run: &crate::insights::suggest::CargoCommandRun) -> Option<Self> {
        let invocation = Invocation::parse(&run.command)?;
        let codegen_flags = (!invocation.only_checks()).then(|| invocation.flags.clone());
        Some(Self {
            subcommand: invocation.subcommand,
            selection: invocation.selection,
            features: invocation.features,
            workspace_crates: run.workspace_crates,
            codegen_flags,
        })
    }
}

struct CleanTimes(std::collections::BTreeMap<ComparableKey, f64>);

impl CleanTimes {
    fn collect(scans: &[crate::insights::suggest::CargoJobScan]) -> Self {
        let mut samples = std::collections::BTreeMap::<ComparableKey, Vec<f64>>::new();
        for run in scans.iter().flat_map(|scan| &scan.commands).filter(|run| run.is_clean()) {
            if let Some(key) = ComparableKey::of(run) {
                samples.entry(key).or_default().push(run.seconds);
            }
        }
        Self(
            samples
                .into_iter()
                .filter_map(|(key, times)| {
                    Some((key, crate::performance::percentile(&times, 0.5)?))
                })
                .collect(),
        )
    }

    fn cost(&self, run: &crate::insights::suggest::CargoCommandRun) -> RebuildCost {
        assert!(run.is_miss());
        if let Some(clean) = ComparableKey::of(run).and_then(|key| self.0.get(&key)) {
            return RebuildCost::Measured((run.seconds - clean).max(0.0));
        }
        if run.workspace_crates == 0 {
            return RebuildCost::UpperBound(run.seconds);
        }
        let external = f64::from(run.external_crates);
        let share = external / (external + f64::from(run.workspace_crates));
        assert!(share > 0.0 && share < 1.0);
        RebuildCost::CrateShare(run.seconds * share)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum RebuildCost {
    Measured(f64),
    CrateShare(f64),
    UpperBound(f64),
}

#[derive(Debug, Clone, Copy, Default)]
struct CostTotals {
    measured: f64,
    crate_share: f64,
    upper_bound: f64,
}

impl CostTotals {
    fn add(&mut self, cost: RebuildCost) {
        match cost {
            RebuildCost::Measured(seconds) => self.measured += seconds,
            RebuildCost::CrateShare(seconds) => self.crate_share += seconds,
            RebuildCost::UpperBound(seconds) => self.upper_bound += seconds,
        }
    }

    fn total(&self) -> f64 {
        self.estimated() + self.upper_bound
    }

    fn capped_at(self, seconds: f64) -> Self {
        let total = self.total();
        if total <= seconds {
            return self;
        }
        let share = seconds / total;
        assert!((0.0..=1.0).contains(&share));
        Self {
            measured: self.measured * share,
            crate_share: self.crate_share * share,
            upper_bound: self.upper_bound * share,
        }
    }

    fn include(&mut self, other: Self) {
        self.measured += other.measured;
        self.crate_share += other.crate_share;
        self.upper_bound += other.upper_bound;
    }

    fn estimated(&self) -> f64 {
        self.measured + self.crate_share
    }

    fn describe(&self, runs: f64) -> String {
        let brief = |seconds: f64| crate::insights::wording::duration(seconds / runs);
        let mut parts = Vec::new();
        if self.measured > 0.0 {
            parts.push(format!(
                "{} measured against the same commands without rebuilds",
                brief(self.measured)
            ));
        }
        if self.crate_share > 0.0 {
            parts.push(format!(
                "{} estimated from the number of dependencies",
                brief(self.crate_share)
            ));
        }
        if self.upper_bound > 0.0 {
            parts.push(format!("at most {} with nothing to compare", brief(self.upper_bound)));
        }
        parts.join(", ")
    }
}

struct WeeklyCost {
    rank: database::types::insights::InsightRankScore,
    impact: database::types::insights::InsightExpectedImpact,
    confidence: f64,
}

impl WeeklyCost {
    fn new(
        costs: CostTotals,
        samples: u32,
        scale: f64,
        days: crate::insights::BaselineDays,
    ) -> Option<Self> {
        if let Some(rank) =
            crate::insights::suggest::weekly_rank(samples, costs.estimated() * scale, days)
        {
            return Some(Self {
                rank,
                impact: crate::insights::suggest::weekly_impact(rank),
                confidence: if costs.measured >= costs.crate_share { 0.82 } else { 0.60 },
            });
        }
        let total = costs.total();
        let bound = crate::insights::suggest::weekly_rank(samples, total * scale, days)?.get();
        let floor = crate::insights::suggest::CI_MIN_WEEKLY_MINUTES;
        let rank = (floor * bound / (floor + bound)).min(UPPER_BOUND_RANK_MAX);
        Some(Self {
            rank: database::types::insights::InsightRankScore::try_new(rank).ok()?,
            impact: crate::insights::suggest::make_impact(
                &crate::insights::wording::lost_a_week(bound).replacen("about", "at most", 1),
            ),
            confidence: 0.40,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fix {
    CacheSelections,
    AlignFlags,
    CacheCommands,
}

impl Fix {
    fn for_job(scan: &crate::insights::suggest::CargoJobScan) -> Self {
        let parsed: Vec<_> =
            scan.commands.iter().map(|run| (run, Invocation::parse(&run.command))).collect();
        let (mut selections, mut flags, mut commands) = (0_u64, 0_u64, 0_u64);
        for (index, (miss, own)) in parsed.iter().enumerate() {
            if !miss.is_miss() {
                continue;
            }
            let cause = own
                .as_ref()
                .map_or(Self::CacheCommands, |own| Self::for_command(index, own, &parsed));
            let weight = match cause {
                Self::CacheSelections => &mut selections,
                Self::AlignFlags => &mut flags,
                Self::CacheCommands => &mut commands,
            };
            *weight += u64::from(miss.external_crates);
        }
        if flags > selections + commands {
            Self::AlignFlags
        } else if selections > 0 && selections >= commands {
            Self::CacheSelections
        } else {
            Self::CacheCommands
        }
    }

    fn for_command(
        index: usize,
        own: &Invocation,
        parsed: &[(&crate::insights::suggest::CargoCommandRun, Option<Invocation>)],
    ) -> Self {
        let derivation = &parsed[index].0.derivation;
        let peers = || {
            parsed.iter().enumerate().filter_map(|(position, (run, other))| {
                let other = other.as_ref()?;
                (run.derivation == *derivation
                    && other.only_checks() == own.only_checks()
                    && other != own)
                    .then_some((position, *run, other))
            })
        };
        let reused_cache = || {
            peers()
                .filter(|(position, run, other)| {
                    run.is_clean() && (*position < index || other.flags != own.flags)
                })
                .map(|(_, _, other)| other)
        };
        let other_selection =
            |other: &Invocation| other.flags == own.flags && other.selection != own.selection;
        let same_settings =
            |other: &Invocation| other.flags == own.flags && other.features == own.features;
        if reused_cache().any(other_selection) {
            Self::CacheSelections
        } else if reused_cache().any(same_settings) {
            Self::CacheCommands
        } else if reused_cache().next().is_some() {
            Self::AlignFlags
        } else if peers().any(|(_, run, other)| run.is_miss() && other_selection(other)) {
            Self::CacheSelections
        } else {
            Self::CacheCommands
        }
    }

    fn action(self) -> &'static str {
        match self {
            Self::CacheSelections => {
                "The rebuilds come from package selections that the prepared dependencies don't \
                 cover. Each selection turns on its own features of the dependencies."
            },
            Self::AlignFlags => {
                "The commands that rebuild use another profile, target, features or flags than \
                 the commands that reuse the prepared dependencies."
            },
            Self::CacheCommands => {
                "The step that prepares the dependencies didn't build what these commands need. \
                 The logs show no difference in packages or flags that explains it."
            },
        }
    }

    fn options(
        self,
        check: &str,
        misses: &[&crate::insights::suggest::CargoCommandRun],
    ) -> database::types::insights::InsightOptions {
        let (what, labels) = if self == Self::CacheSelections {
            ("packages", list_labels(misses.iter().map(|miss| miss.selection_label())))
        } else {
            ("commands", list_labels(misses.iter().map(|miss| miss.command_label().to_owned())))
        };
        let impact = |recommended: bool| {
            if recommended {
                crate::insights::suggest::HIGH
            } else {
                crate::insights::suggest::MEDIUM
            }
        };
        let align = self == Self::AlignFlags;
        crate::insights::suggest::make_options(vec![
            crate::insights::suggest::make_option(
                &format!("Prepare the dependencies of {check} for these {what} too"),
                &format!(
                    "Add {labels} to the step that builds the dependencies. The check then reuses \
                     them, but that step takes longer."
                ),
                [impact(!align), crate::insights::suggest::LOW, crate::insights::suggest::LOW],
                !align,
            ),
            crate::insights::suggest::make_option(
                &format!("Use the same build settings in {check} as for its dependencies"),
                "Give the commands the profile, target, features and flags of the prepared \
                 dependencies. That needs no extra build, but it doesn't help commands that only \
                 select other packages.",
                [impact(align), crate::insights::suggest::LOW, crate::insights::suggest::LOW],
                align,
            ),
            crate::insights::suggest::make_option(
                &format!("Prepare a separate set of dependencies for check {check}"),
                "The other checks then don't wait for builds that only this one needs. It is one \
                 more set to build and to keep in the cache.",
                [
                    crate::insights::suggest::MEDIUM,
                    crate::insights::suggest::MEDIUM,
                    crate::insights::suggest::LOW,
                ],
                false,
            ),
        ])
    }
}

fn list_labels(commands: impl Iterator<Item = String>) -> String {
    let mut labels: Vec<String> = Vec::new();
    for command in commands.filter(|command| command != "cargo") {
        let label = format!("`{command}`");
        if !labels.contains(&label) {
            labels.push(label);
        }
    }
    let total = labels.len();
    let mut bytes = 0;
    labels.retain(|label| {
        bytes += label.len() + 2;
        bytes <= LISTED_SELECTIONS_BYTES_MAX
    });
    match (labels.len(), total - labels.len()) {
        (0, _) => "the commands listed in the evidence".to_owned(),
        (_, 0) => labels.join(", "),
        (_, hidden) => format!("{} and {hidden} more", labels.join(", ")),
    }
}

fn describe_job(
    scan: &crate::insights::suggest::CargoJobScan,
    misses: &[&crate::insights::suggest::CargoCommandRun],
) -> String {
    let named = crate::insights::wording::name(&scan.check_name);
    format!(
        "Check {named} restores its dependencies and then builds some of them again. In run #{}, \
         {} of its {} Cargo commands built {} dependencies again and took {}.",
        *scan.run_id,
        misses.len(),
        scan.commands.len(),
        crate::insights::wording::count(scan.external_crates()),
        crate::insights::wording::duration(misses.iter().map(|run| run.seconds).sum())
    )
}

pub(super) fn suggest_cache_misses(
    inputs: &crate::insights::suggest::SuggestionInputs,
    findings: &crate::insights::suggest::derivations::BuildFindings,
    current: &[crate::insights::suggest::shifts::CurrentCheck],
    out: &mut Vec<crate::insights::suggest::SuggestedInsight>,
) {
    let clean_times = CleanTimes::collect(&inputs.cargo_scans);
    let mut by_check = std::collections::BTreeMap::<_, std::collections::BTreeMap<_, _>>::new();
    for scan in &inputs.cargo_scans {
        if !inputs.is_removed(&scan.check_name)
            && scan.external_crates() >= MISS_MIN_EXTERNAL_CRATES
        {
            by_check.entry(scan.check_name.as_str()).or_default().insert(scan.run_id, scan);
        }
    }
    for (check, jobs) in by_check {
        let Some(latest) = jobs.values().next_back() else { continue };
        if let Some(suggestion) =
            suggest_for_check(inputs, findings, current, &clean_times, check, &jobs, latest)
        {
            out.push(suggestion);
        }
    }
}

fn suggest_for_check(
    inputs: &crate::insights::suggest::SuggestionInputs,
    findings: &crate::insights::suggest::derivations::BuildFindings,
    current: &[crate::insights::suggest::shifts::CurrentCheck],
    clean_times: &CleanTimes,
    check: &str,
    jobs: &std::collections::BTreeMap<
        database::types::RunId,
        &crate::insights::suggest::CargoJobScan,
    >,
    latest: &crate::insights::suggest::CargoJobScan,
) -> Option<crate::insights::suggest::SuggestedInsight> {
    let count = u32::try_from(jobs.len()).unwrap_or(u32::MAX);
    let runs = *inputs.successful_runs.get(check)?;
    let scanned = runs.min(crate::insights::suggest::CACHE_RUNS_PER_CHECK);
    if scanned < count {
        return None;
    }
    let mut costs = CostTotals::default();
    let mut held_costs = CostTotals::default();
    let mut held_runs = 0_u32;
    let checks = findings.checks_held_with(check);
    for (run_id, scan) in jobs {
        let mut job_costs = CostTotals::default();
        for miss in scan.misses() {
            job_costs.add(clean_times.cost(miss));
        }
        let held = inputs
            .completed_runs
            .iter()
            .find(|run| run.run_id == *run_id)
            .map_or(0.0, |run| run.held_by(&checks));
        held_runs += u32::from(held > 0.0);
        costs.include(job_costs);
        held_costs.include(job_costs.capped_at(held));
    }
    let scale = f64::from(runs) / f64::from(scanned);
    let weekly = WeeklyCost::new(held_costs, count, scale, inputs.recent_days)?;
    let metric = database::types::insights::InsightMetric::JobDurationP95;
    let target = database::types::insights::InsightTarget::try_new(
        metric,
        crate::insights::suggest::check_or_project_scope(check),
    )
    .unwrap_or_else(|_| unreachable!("JobDurationP95 accepts check/project"));
    let now = current
        .iter()
        .find(|now| now.series.check_name == check && now.series.sample_count >= count)?;
    let series = &now.series;
    let baseline_value =
        database::types::insights::MetricValue::try_new(metric, series.p95_seconds?).ok()?;

    let misses = latest.misses();
    let worst = misses.first()?;
    let fix = Fix::for_job(latest);
    let named = crate::insights::wording::name(check);
    let affected = describe_job(latest, &misses);
    let mut details = vec![
        format!("The rebuilds cost each affected run {}.", costs.describe(f64::from(count))),
        format!(
            "garimpo read the logs of {scanned} of the {runs} successful runs that built \
             something, and {count} of them rebuilt dependencies. {held_runs} of those {count} \
             waited for this check alone, for {} of the rebuild time in each.",
            crate::insights::wording::duration(held_costs.total() / f64::from(count))
        ),
    ];
    details.extend(now.describe_shift());
    for miss in misses.iter().take(LISTED_COMMANDS_MAX) {
        details.push(format!(
            "{} dependencies and {} own crates in {}: {}",
            miss.external_crates,
            miss.workspace_crates,
            crate::insights::wording::duration(miss.seconds),
            miss.command_label()
        ));
    }
    if misses.len() > LISTED_COMMANDS_MAX {
        details.push(format!("{} more commands", misses.len() - LISTED_COMMANDS_MAX));
    }
    let evidence = crate::insights::suggest::make_evidence(
        &format!(
            "Check {named} built dependencies again that it had just restored, in {} from {}.",
            crate::insights::wording::plural(count, "run", "runs"),
            inputs.recent_period()
        ),
        Some("cargo_dependency_cache_miss"),
        Some(&format!("check=\"{check}\" command=\"{}\"", worst.command)),
        Some(&format!("/runs/{}", *latest.run_id)),
        Some(&format!("Inspect run #{}", *latest.run_id)),
        count,
        details,
    );
    Some(crate::insights::suggest::SuggestedInsight {
        signal_kind: database::types::insights::InsightSignalKind::Metrics,
        fingerprint: crate::insights::suggest::CheckCard::CargoCacheMiss.fingerprint(check),
        target,
        title: crate::insights::suggest::make_title(&crate::insights::wording::rebuild_title(
            &inputs.project_slug,
            check,
        )),
        summary: crate::insights::suggest::make_summary(&affected),
        action: crate::insights::suggest::make_action(fix.action()),
        evidence,
        options: fix.options(&named, &misses),
        expected_impact: weekly.impact,
        confidence: crate::insights::suggest::make_confidence(weekly.confidence),
        rank_score: weekly.rank,
        baseline_value,
        baseline_days: inputs.recent_days,
        baseline_since: now.shift.map(|shift| shift.since),
        baseline_sample_count: crate::insights::suggest::make_sample_count(series.sample_count),
    })
}

#[cfg(test)]
mod tests {
    const JOB_P95_SECONDS: f64 = 400.0;

    fn log(commands: &[(&str, u32, u32, &str)]) -> String {
        let mut lines = vec!["app> copying cargo artifacts from /nix/store/abc-deps".to_owned()];
        for (command, external, workspace, seconds) in commands {
            lines.push(format!("app> +++ command {command}"));
            lines.extend((0..*external).map(|i| format!("app>    Compiling dep-{i} v1.0.{i}")));
            lines.extend(
                (0..*workspace).map(|i| format!("app>     Checking own-{i} v0.1.0 (/build/{i})")),
            );
            lines.push(format!("app>     Finished `dev` profile [unoptimized] in {seconds}s"));
        }
        lines.join("\n").replace("] in ", "] target(s) in ")
    }

    fn inputs(
        jobs: &[(&str, String)],
        runs: u32,
        held_seconds: i64,
    ) -> crate::insights::suggest::SuggestionInputs {
        let mut cargo_scans = Vec::new();
        for (index, (check, log)) in (0_i64..).zip(jobs) {
            let scan = crate::insights::suggest::scan_cargo_log(&[
                database::queries::insights::JobLogChunkForScan {
                    stream: database::types::JobLogStream::Stderr,
                    data: database::types::ci::JobLogChunkData::try_from(log.as_bytes().to_vec())
                        .unwrap(),
                    created_at: time::OffsetDateTime::UNIX_EPOCH,
                },
            ]);
            for run in 0..i64::from(crate::insights::suggest::CACHE_RUNS_PER_CHECK) {
                cargo_scans.push(crate::insights::suggest::CargoJobScan {
                    check_name: (*check).to_owned(),
                    run_id: database::types::RunId::try_from(index * 100 + run + 1).unwrap(),
                    commands: scan.restored.clone(),
                });
            }
        }
        let week = crate::insights::BaselineDays::try_new(7).unwrap();
        crate::insights::suggest::SuggestionInputs {
            project_slug: "garimpo".to_owned(),
            window_days: week,
            recent_days: week,
            window_end: time::OffsetDateTime::UNIX_EPOCH,
            current_checks: None,
            daily_durations: std::collections::BTreeMap::new(),
            scanned_checks: std::collections::BTreeSet::new(),
            slow_steps: std::collections::BTreeMap::new(),
            successful_runs: jobs.iter().map(|(check, _)| ((*check).to_owned(), runs)).collect(),
            check_duration_series: jobs
                .iter()
                .map(|(check, _)| crate::performance::CheckDurationSeries {
                    check_name: (*check).to_owned(),
                    kind: database::types::JobKind::NixBuild,
                    sample_count: runs,
                    p50_seconds: Some(100.0),
                    p95_seconds: Some(JOB_P95_SECONDS),
                    cached_count: 0,
                    uncached_p50_seconds: Some(100.0),
                    infra_failures: 0,
                    code_failures: 0,
                    evaluated_commits: runs,
                    flaky_commits: 0,
                    daily: Vec::new(),
                })
                .collect(),
            flaky_checks: Vec::new(),
            fuzz_crashes: Vec::new(),
            fuzz_targets: Vec::new(),
            fuzz_histories: Vec::new(),
            mutation_clusters: Vec::new(),
            completed_runs: cargo_scans
                .iter()
                .map(|scan: &crate::insights::suggest::CargoJobScan| {
                    let jobs = [(scan.check_name.as_str(), 0, held_seconds, false)];
                    crate::insights::suggest::tests::completed_run(*scan.run_id, &jobs)
                })
                .collect(),
            build_scans: Vec::new(),
            cargo_scans,
            trace_anomalies: Vec::new(),
            outcome_history: std::collections::BTreeMap::new(),
        }
    }

    fn suggest(
        jobs: &[(&str, String)],
        runs: u32,
    ) -> Vec<crate::insights::suggest::SuggestedInsight> {
        crate::insights::suggest::synthesize_suggestions(&inputs(jobs, runs, 3_600))
    }

    fn recommended(card: &crate::insights::suggest::SuggestedInsight) -> (&str, &str) {
        let option = card.options.as_slice().iter().find(|option| option.recommended()).unwrap();
        (option.title(), option.tradeoffs())
    }

    #[test]
    fn per_crate_misses_after_a_clean_workspace_command_recommend_their_selections() {
        let crates = [
            ("blind_index", 9, 2, "0.85"),
            ("cashu", 27, 1, "3.50"),
            ("database", 64, 8, "18.13"),
            ("features", 9, 4, "20.22"),
            ("handlers", 27, 8, "21.07"),
            ("password", 7, 1, "0.41"),
            ("seal", 10, 1, "0.69"),
            ("stop", 2, 1, "1.10"),
            ("totp", 1, 1, "0.17"),
            ("webauthn", 31, 1, "3.40"),
        ];
        let mut commands = vec![
            (
                "cargo clippy --release --locked --all-targets --workspace".to_owned(),
                0,
                14,
                "24.69",
            ),
            ("cargo clippy --release --locked -p keytext --lib".to_owned(), 0, 0, "0.09"),
        ];
        for (name, external, workspace, seconds) in crates {
            let command = format!("cargo clippy --release --locked -p {name} --lib -- -D warnings");
            commands.push((command, external, workspace, seconds));
        }
        let commands: Vec<_> =
            commands.iter().map(|(c, e, w, s)| (c.as_str(), *e, *w, *s)).collect();

        let cards = suggest(&[("clippy", log(&commands))], 40);
        assert_eq!(cards.len(), 1);
        let card = &cards[0];
        crate::insights::suggest::reading_tests::assert_card_reads_well(
            card,
            "clippy",
            "garimpo",
            "Check clippy of garimpo rebuilds dependencies that are already built",
        );
        let (title, tradeoffs) = recommended(card);
        assert_eq!(title, "Prepare the dependencies of clippy for these packages too");
        assert!(tradeoffs.contains("`-p database --lib`"), "{tradeoffs}");
        let summary = card.summary.as_str();
        assert!(summary.contains("10 of its 12 Cargo commands"), "{summary}");
        assert!(summary.contains("built 187 dependencies again"), "{summary}");
        let details = card.evidence.details();
        assert!(details.iter().any(|line| line.contains("2 more commands")));
        let whole = 40.0 * 69.54 / 60.0;
        assert!(card.rank_score.get() > 10.0 && card.rank_score.get() < whole * 0.85);
    }

    #[test]
    fn a_comparable_clean_command_replaces_the_whole_command_time() {
        let packages = "-p lune -p luned -p lune-mux";
        let cross = format!("cargo clippy --profile dev --target aarch64-apple-darwin {packages}");
        let native = format!("cargo clippy --profile checks {packages} -- -D warnings");
        let missing = log(&[(&cross, 7, 6, "23.45")]);

        let estimated = suggest(&[("clippy-cross", missing.clone())], 200);
        assert_eq!(estimated.len(), 1);
        let whole = 200.0 * 23.45 / 60.0;
        assert!((estimated[0].rank_score.get() - whole * 7.0 / 13.0).abs() < 1e-6);

        let same_work = log(&[(&native, 0, 6, "23.24")]);
        let measured = [("clippy-cross", missing.clone()), ("clippy", same_work)];
        assert_eq!(suggest(&measured, 200), Vec::new());

        let less_work = log(&[(&native, 0, 2, "23.24")]);
        let incomparable = [("clippy-cross", missing), ("clippy", less_work)];
        assert_eq!(suggest(&incomparable, 200)[0].rank_score, estimated[0].rank_score);
    }

    #[test]
    fn code_generation_times_compare_only_with_the_same_profile() {
        let miss = log(&[("cargo build --release -p app", 6, 2, "60")]);
        let debug = log(&[("cargo build -p app", 0, 2, "59")]);
        let release = log(&[("cargo build -r --package=app --locked", 0, 2, "20")]);
        let rank = |other: &str| {
            let cards = suggest(&[("package", miss.clone()), ("other", other.to_owned())], 60);
            cards[0].rank_score.get()
        };
        assert!((rank(&debug) - 45.0).abs() < 1e-6);
        assert!((rank(&release) - 40.0).abs() < 1e-6);
    }

    #[test]
    fn misses_under_another_profile_recommend_aligning_flags() {
        let clean = ("cargo clippy --release --workspace", 0, 4, "30");
        for miss in [
            "cargo clippy --workspace",
            "cargo clippy --release --target wasm32-unknown-unknown --workspace",
            "cargo clippy --release --workspace --features extra",
        ] {
            let cards = suggest(&[("clippy", log(&[clean, (miss, 40, 4, "60")]))], 40);
            assert!(recommended(&cards[0]).0.starts_with("Use the same build settings"), "{miss}");
        }
    }

    #[test]
    fn cards_name_the_flags_and_subcommands_of_the_commands_that_rebuild() {
        let clean = ("cargo clippy --workspace", 0, 4, "30");
        let miss = ("cargo clippy --profile checks --workspace -- -D warnings", 40, 4, "60");
        let cards = suggest(&[("clippy", log(&[clean, miss]))], 40);
        let details = cards[0].evidence.details();
        assert!(
            details
                .iter()
                .any(|line| line.ends_with(": cargo clippy --profile checks --workspace"))
        );

        let commands =
            [("cargo clippy --workspace", 40, 4, "60"), ("cargo test --workspace", 40, 4, "60")];
        let cards = suggest(&[("all", log(&commands))], 40);
        let (title, tradeoffs) = recommended(&cards[0]);
        assert_eq!(title, "Prepare the dependencies of all for these commands too");
        assert!(tradeoffs.contains("`cargo clippy --workspace`, `cargo test --workspace`"));

        let cards = suggest(&[("untraced", log(&[("cargo", 40, 4, "60")]))], 40);
        assert!(recommended(&cards[0]).1.starts_with("Add the commands listed in the evidence to"));
    }

    #[test]
    fn flags_that_already_reuse_the_cache_are_not_blamed() {
        let other_subcommand = [
            ("cargo build --release --workspace", 0, 4, "30"),
            ("cargo test --release --workspace", 40, 4, "60"),
        ];
        let clean_after_the_rebuild = [
            ("cargo clippy --workspace", 40, 4, "60"),
            ("cargo clippy --workspace --features extra", 0, 4, "30"),
        ];
        for commands in [other_subcommand, clean_after_the_rebuild] {
            let cards = suggest(&[("check", log(&commands))], 40);
            assert!(recommended(&cards[0]).0.ends_with("for these commands too"));
        }
    }

    #[test]
    fn misses_without_a_clean_command_never_recommend_aligning_flags() {
        let one = ("cargo clippy --workspace", 40, 4, "60");
        let cards = suggest(&[("clippy", log(&[one]))], 40);
        assert!(recommended(&cards[0]).0.ends_with("for these commands too"));

        let several = [("cargo clippy -p a", 40, 4, "60"), ("cargo clippy -p b", 40, 4, "60")];
        let cards = suggest(&[("clippy", log(&several))], 40);
        assert!(recommended(&cards[0]).0.ends_with("for these packages too"));
    }

    #[test]
    fn time_that_cannot_be_split_is_an_upper_bound_ranked_below_estimates() {
        let unsplit = log(&[("cargo build --workspace", 200, 0, "600")]);
        let split = log(&[("cargo build --workspace", 6, 6, "31")]);
        let cards = suggest(&[("unsplit", unsplit), ("split", split)], 40);
        assert_eq!(cards.len(), 2);
        assert!(cards[0].title.as_str().starts_with("Check split of"));
        assert_eq!(cards[0].expected_impact.as_str(), "about 10 min lost a week");
        assert!(cards[1].title.as_str().starts_with("Check unsplit of"));
        assert_eq!(cards[1].expected_impact.as_str(), "at most 6.7 h lost a week");
        assert!(cards[0].rank_score.get() > cards[1].rank_score.get());
    }

    #[test]
    fn rebuilds_cost_at_most_the_time_that_the_check_held_the_run() {
        let jobs = [("clippy", log(&[("cargo clippy --workspace", 40, 40, "240")]))];
        let rank = |held| {
            crate::insights::suggest::synthesize_suggestions(&inputs(&jobs, 40, held))
                .first()
                .map(|card| card.rank_score.get())
        };
        assert_eq!(rank(3_600), Some(80.0));
        assert_eq!(rank(120), Some(80.0));
        assert_eq!(rank(30), Some(20.0));
        assert_eq!(rank(0), None);
    }

    #[test]
    fn logs_without_rebuilds_yield_no_card() {
        let clean = [("cargo clippy --workspace", 0, 4, "600"), ("cargo clippy -p a", 0, 1, "600")];
        assert_eq!(suggest(&[("clippy", log(&clean))], 200), Vec::new());
    }

    #[test]
    fn equivalent_spellings_parse_to_the_same_invocation() {
        let parse = |command: &str| super::Invocation::parse(command).unwrap();
        assert_eq!(
            parse("cargo clippy --release -p a --features x,y --lib -- -D warnings"),
            parse("cargo clippy --lib --features=y -Fx --package=a --locked --profile release"),
        );
        assert_eq!(
            parse("cargo nextest run --profile ci --cargo-profile release -pa"),
            parse("cargo nextest run --release -p a"),
        );
        assert_ne!(parse("cargo check -p a"), parse("cargo check -p b"));
        assert!(super::Invocation::parse("cargo").is_none());
        assert!(super::Invocation::parse("cargo check --features 'x y'").is_none());
        assert!(super::Invocation::parse("cargo 1.99.1 (5f94df478 2026-08-27)").is_none());
    }
}
