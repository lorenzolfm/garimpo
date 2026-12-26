const PLANNED_MAX: usize = 1_024;
const BUILT_MAX: usize = 1_024;
const LISTED_JOBS_MAX: usize = 5;
const STORE_DIR: &str = "/nix/store/";
const STORE_HASH_BYTES: usize = 32;
const DERIVATION_SUFFIX: &str = ".drv";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Derivation(String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivationBuild {
    pub derivation: Derivation,
    pub started_at: time::OffsetDateTime,
    pub last_output_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildLog {
    pub planned: std::collections::BTreeSet<Derivation>,
    pub built: Vec<DerivationBuild>,
    reading_plan: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildScan {
    pub check_name: String,
    pub run_id: database::types::RunId,
    pub started_at: time::OffsetDateTime,
    pub finished_at: time::OffsetDateTime,
    pub log: BuildLog,
}

impl Derivation {
    fn parse(path: &str) -> Option<Self> {
        let (hash, name) = path.strip_prefix(STORE_DIR)?.split_once('-')?;
        let name = name.strip_suffix(DERIVATION_SUFFIX)?;
        let valid = hash.len() == STORE_HASH_BYTES
            && hash.bytes().all(|byte| byte.is_ascii_alphanumeric())
            && !name.is_empty()
            && name.bytes().all(|byte| {
                byte.is_ascii_alphanumeric()
                    || matches!(byte, b'+' | b'-' | b'.' | b'_' | b'?' | b'=')
            });
        valid.then(|| Self(path.to_owned()))
    }

    fn name(&self) -> &str {
        let start = STORE_DIR.len() + STORE_HASH_BYTES + 1;
        let end = self.0.len() - DERIVATION_SUFFIX.len();
        assert!(start < end);
        &self.0[start..end]
    }

    fn logs_as(&self, prefix: &str) -> bool {
        self.name().starts_with(prefix) && log_prefix(self.name()) == prefix
    }
}

fn log_prefix(name: &str) -> &str {
    let version = name
        .match_indices('-')
        .map(|(dash, _)| dash)
        .find(|dash| name[dash + 1..].starts_with(|next: char| !next.is_ascii_alphabetic()));
    version.map_or(name, |dash| &name[..dash])
}

impl BuildLog {
    pub(super) fn read_line(&mut self, derivation: &str, body: &str, at: time::OffsetDateTime) {
        if !derivation.is_empty() {
            self.reading_plan = false;
            let current =
                self.built.iter_mut().rev().find(|build| build.derivation.logs_as(derivation));
            if let Some(build) = current {
                build.last_output_at = build.last_output_at.max(at);
            }
            return;
        }
        if (body.starts_with("these ") || body.starts_with("this derivation "))
            && body.ends_with(" will be built:")
        {
            self.reading_plan = true;
            return;
        }
        if self.reading_plan
            && let Some(planned) = Derivation::parse(body)
        {
            if self.planned.len() < PLANNED_MAX {
                self.planned.insert(planned);
            }
            return;
        }
        self.reading_plan = false;
        let building = body
            .strip_prefix("building '")
            .or_else(|| body.strip_prefix("checking outputs of '"))
            .and_then(|rest| rest.split_once('\''))
            .and_then(|(path, _)| Derivation::parse(path));
        if let Some(derivation) = building
            && self.built.len() < BUILT_MAX
        {
            self.built.push(DerivationBuild { derivation, started_at: at, last_output_at: at });
        }
    }

    fn needed(&self) -> std::collections::BTreeSet<&Derivation> {
        self.planned.iter().chain(self.built.iter().map(|build| &build.derivation)).collect()
    }
}

struct Dominant<'a> {
    name: &'a str,
    seconds: f64,
    needed_by: std::collections::BTreeSet<&'a str>,
}

impl BuildScan {
    fn seconds_on(&self, build: &DerivationBuild) -> f64 {
        let start = build.started_at.max(self.started_at);
        let end = build.last_output_at.min(self.finished_at);
        (end - start).as_seconds_f64().max(0.0)
    }

    fn dominant<'a>(&'a self, run: &[&'a Self]) -> Option<Dominant<'a>> {
        let needed = self.log.needed();
        let (build, seconds) = run
            .iter()
            .flat_map(|scan| &scan.log.built)
            .filter(|build| needed.contains(&build.derivation))
            .map(|build| (build, self.seconds_on(build)))
            .max_by(|(_, left), (_, right)| left.total_cmp(right))?;
        let duration = (self.finished_at - self.started_at).as_seconds_f64();
        if seconds * 2.0 <= duration {
            return None;
        }
        Some(Dominant {
            name: build.derivation.name(),
            seconds,
            needed_by: run
                .iter()
                .filter(|scan| scan.log.needed().contains(&build.derivation))
                .map(|scan| scan.check_name.as_str())
                .collect(),
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct SharedDerivation {
    pub(super) held_checks: std::collections::BTreeSet<String>,
    pub(super) needed_by: std::collections::BTreeSet<String>,
    seconds_by_run: std::collections::BTreeMap<database::types::RunId, f64>,
    sampled_runs: std::collections::BTreeSet<database::types::RunId>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct BuildFindings {
    pub(super) shared: std::collections::BTreeMap<String, SharedDerivation>,
    own: std::collections::BTreeMap<String, String>,
}

pub(super) struct SharedSaving {
    pub(super) seconds: f64,
    pub(super) median_build: f64,
    pub(super) sampled_runs: u32,
    pub(super) uncached_runs: u32,
    pub(super) latest_run: database::types::RunId,
}

#[derive(Default)]
struct Votes<'a> {
    scans: usize,
    shared: std::collections::BTreeMap<&'a str, usize>,
    own: std::collections::BTreeMap<&'a str, usize>,
}

impl BuildFindings {
    pub(super) fn of(inputs: &crate::insights::suggest::SuggestionInputs) -> Self {
        let mut runs = std::collections::BTreeMap::<_, Vec<&BuildScan>>::new();
        for scan in &inputs.build_scans {
            if !inputs.is_removed(&scan.check_name) {
                runs.entry(scan.run_id).or_default().push(scan);
            }
        }
        let mut dominants = Vec::new();
        let mut votes = std::collections::BTreeMap::<&str, Votes<'_>>::new();
        for (run_id, scans) in &runs {
            for scan in scans {
                let vote = votes.entry(scan.check_name.as_str()).or_default();
                vote.scans += 1;
                let Some(dominant) = scan.dominant(scans) else { continue };
                let shared = dominant.needed_by.len() > 1;
                let names = if shared { &mut vote.shared } else { &mut vote.own };
                *names.entry(dominant.name).or_default() += 1;
                if shared {
                    dominants.push((*run_id, scan.check_name.as_str(), dominant));
                }
            }
        }
        let mut findings = Self::default();
        for (check, vote) in votes {
            let most = |names: &std::collections::BTreeMap<&str, usize>| {
                names
                    .iter()
                    .find(|(_, count)| **count * 2 > vote.scans)
                    .map(|(name, _)| (*name).to_owned())
            };
            if let Some(name) = most(&vote.shared) {
                findings.shared.entry(name).or_default().held_checks.insert(check.to_owned());
            } else if let Some(name) = most(&vote.own) {
                findings.own.insert(check.to_owned(), name);
            }
        }
        for (run_id, check, dominant) in dominants {
            if let Some(shared) = findings.shared.get_mut(dominant.name)
                && shared.held_checks.contains(check)
            {
                shared.needed_by.extend(dominant.needed_by.into_iter().map(str::to_owned));
                let seconds = shared.seconds_by_run.entry(run_id).or_default();
                *seconds = seconds.max(dominant.seconds);
            }
        }
        for shared in findings.shared.values_mut() {
            shared.sampled_runs = runs
                .iter()
                .filter(|(_, scans)| {
                    scans.iter().any(|scan| shared.held_checks.contains(&scan.check_name))
                })
                .map(|(run_id, _)| *run_id)
                .collect();
            assert!(shared.needed_by.len() > 1);
            assert!(shared.needed_by.is_superset(&shared.held_checks));
        }
        findings
    }

    pub(super) fn shared_by(&self, check: &str) -> Option<(&str, &SharedDerivation)> {
        self.shared
            .iter()
            .find(|(_, shared)| shared.held_checks.contains(check))
            .map(|(name, shared)| (name.as_str(), shared))
    }

    pub(super) fn describe(&self, check: &str) -> String {
        if let Some((name, shared)) = self.shared_by(check) {
            let name = crate::insights::wording::name(name);
            return format!(
                "Building {name} takes most of its time, and {} need it.",
                shared.jobs_label()
            );
        }
        self.own.get(check).map_or_else(
            || {
                "The logs that garimpo read don't show whether another check needs the build \
                 that takes most of its time."
                    .to_owned()
            },
            |name| {
                let name = crate::insights::wording::name(name);
                format!(
                    "Building {name} takes most of its time. The logs that garimpo read show no \
                     other check that needs it."
                )
            },
        )
    }

    pub(super) fn checks_held_with<'a>(
        &'a self,
        check: &'a str,
    ) -> crate::insights::suggest::holds::Checks<'a> {
        self.shared_by(check).map_or_else(
            || std::iter::once(check).collect(),
            |(_, shared)| shared.held_checks.iter().map(String::as_str).collect(),
        )
    }
}

impl SharedDerivation {
    pub(super) fn saving(
        &self,
        runs: &[crate::insights::suggest::holds::CompletedRun],
        since: Option<time::OffsetDateTime>,
    ) -> Option<SharedSaving> {
        let checks = self.held_checks.iter().map(String::as_str).collect();
        let mut built = std::collections::BTreeMap::new();
        let mut uncached_runs = 0_u32;
        let mut sampled_runs = 0_u32;
        let mut seconds = 0.0;
        for run in runs {
            let uncached = run
                .jobs
                .iter()
                .any(|job| !job.cached && self.held_checks.contains(&job.check_name));
            if !uncached {
                continue;
            }
            uncached_runs = uncached_runs.saturating_add(1);
            if self.sampled_runs.contains(&run.run_id) && run.is_since(&checks, since) {
                sampled_runs = sampled_runs.saturating_add(1);
                if let Some(build) = self.seconds_by_run.get(&run.run_id) {
                    built.insert(run.run_id, *build);
                    seconds += run.held_by(&checks).min(*build);
                }
            }
        }
        if sampled_runs == 0 {
            return None;
        }
        let latest_run = *built.keys().next_back()?;
        let built: Vec<f64> = built.into_values().collect();
        Some(SharedSaving {
            seconds: seconds * f64::from(uncached_runs) / f64::from(sampled_runs),
            median_build: crate::performance::percentile(&built, 0.5)?,
            sampled_runs,
            uncached_runs,
            latest_run,
        })
    }

    pub(super) fn jobs_label(&self) -> String {
        let names: Vec<_> = self.needed_by.iter().map(String::as_str).collect();
        crate::insights::wording::listed(&names, LISTED_JOBS_MAX)
    }
}

#[cfg(test)]
mod tests {
    const APP: &str = "/nix/store/r7j1fasksn9h27h1gjzhma8q4sxnmkhv-app-tested-0.1.0.drv";
    const PACKAGE: &str = "/nix/store/il0pw3y9zryb7r1kfmh69nin7snrlfwd-app-0.1.0.drv";
    const IMAGE: &str = "/nix/store/5s8fpc5fmdbx53gd33hpz8nrmqvicmhd-app-image.drv";

    fn at(seconds: i64) -> time::OffsetDateTime {
        time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(seconds)
    }

    fn scan(
        check: &str,
        run: i64,
        (started, finished): (i64, i64),
        lines: &[(i64, &str)],
    ) -> super::BuildScan {
        let chunks: Vec<_> = lines
            .iter()
            .map(|(seconds, line)| database::queries::insights::JobLogChunkForScan {
                stream: database::types::JobLogStream::Stderr,
                data: database::types::ci::JobLogChunkData::try_from(
                    format!("{line}\n").into_bytes(),
                )
                .unwrap(),
                created_at: at(*seconds),
            })
            .collect();
        super::BuildScan {
            check_name: check.to_owned(),
            run_id: database::types::RunId::try_from(run).unwrap(),
            started_at: at(started),
            finished_at: at(finished),
            log: crate::insights::suggest::scan_cargo_log(&chunks).builds,
        }
    }

    fn image(run: i64) -> super::BuildScan {
        let plan = format!("these 3 derivations will be built:\n  {APP}\n  {PACKAGE}\n  {IMAGE}");
        scan(
            "image",
            run,
            (0, 703),
            &[
                (1, &plan),
                (1, &format!("building '{APP}'...")),
                (2, "app-tested> Running phase: buildPhase"),
                (602, "app-tested> Finished tests"),
                (603, &format!("building '{PACKAGE}'...")),
                (690, "app> stripping"),
                (691, &format!("building '{IMAGE}'...")),
                (702, "app-image> Done."),
            ],
        )
    }

    fn package(run: i64) -> super::BuildScan {
        let plan = format!("these 2 derivations will be built:\n  {APP}\n  {PACKAGE}");
        scan("package", run, (30, 700), &[(31, &plan)])
    }

    fn runs(count: i64) -> Vec<crate::insights::suggest::CompletedRun> {
        let jobs =
            [("image", 0, 703, false), ("package", 30, 700, false), ("clippy", 0, 400, false)];
        (1..=count).map(|id| crate::insights::suggest::tests::completed_run(id, &jobs)).collect()
    }

    #[test]
    fn jobs_waiting_on_one_derivation_yield_one_insight_about_it() {
        let scans = (1..=8).flat_map(|run| [image(run), package(run)]).collect();
        let inputs = crate::insights::suggest::tests::inputs_for(runs(16), scans);
        let cards = crate::insights::suggest::synthesize_suggestions(&inputs);
        assert_eq!(cards.len(), 1);
        let card = &cards[0];
        assert_eq!(card.fingerprint.as_str(), "metrics:shared-derivation:app-tested-0.1.0");
        crate::insights::suggest::reading_tests::assert_card_reads_well(
            card,
            "app-tested-0.1.0",
            "garimpo",
            "Building app-tested-0.1.0 holds up image and package of garimpo",
        );
        assert!(card.action.as_str().contains("image and package need the same build"));
        assert!((card.rank_score.get() - 16.0 * 303.0 / 60.0).abs() < 1e-9);
        assert!(card.summary.as_str().contains("They finished last in 16 of 16 runs"));

        let findings = super::BuildFindings::of(&inputs);
        let (_, confirmed) = crate::insights::suggest::ranked_suggestions(&inputs, &findings);
        for check in ["image", "package"] {
            let replaced = database::queries::insights::OpenSuggestion {
                id: database::types::InsightId::try_from(1).unwrap(),
                fingerprint: crate::insights::suggest::CheckCard::SlowestCheck.fingerprint(check),
                scope_value: Some(
                    database::types::NonEmptyText::try_from(check.to_owned()).unwrap(),
                ),
            };
            assert!(matches!(
                crate::insights::suggest::recheck::judge_check(
                    &inputs, &findings, &confirmed, &replaced
                ),
                database::queries::insights::RecheckVerdict::Expire(reason)
                    if reason.contains("the build that this check shares")
            ));
        }
    }

    #[test]
    fn a_shared_derivation_is_credited_with_no_more_than_its_build_time() {
        let jobs = [("image", 0, 703, false), ("package", 30, 700, false), ("lint", 0, 10, false)];
        let runs =
            (1..=8).map(|id| crate::insights::suggest::tests::completed_run(id, &jobs)).collect();
        let scans = (1..=8).flat_map(|run| [image(run), package(run)]).collect();
        let cards = crate::insights::suggest::synthesize_suggestions(
            &crate::insights::suggest::tests::inputs_for(runs, scans),
        );
        assert_eq!(cards.len(), 1);
        assert!((cards[0].rank_score.get() - 8.0 * 601.0 / 60.0).abs() < 1e-9);
    }

    #[test]
    fn a_check_without_a_shared_card_still_names_the_derivation_it_shares() {
        let jobs = [("image", 0, 703, false), ("package", 30, 600, false), ("lint", 0, 603, false)];
        let runs =
            (1..=8).map(|id| crate::insights::suggest::tests::completed_run(id, &jobs)).collect();
        let scans = (1..=5)
            .flat_map(|run| [image(run), package(run)])
            .chain((6..=8).map(|run| scan("image", run, (0, 703), &[])))
            .collect();
        let cards = crate::insights::suggest::synthesize_suggestions(
            &crate::insights::suggest::tests::inputs_for(runs, scans),
        );
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].fingerprint.as_str(), "metrics:slowest-check:image");
        let details = cards[0].evidence.details();
        let expected = "takes most of its time, and image and package need it.";
        assert!(details.iter().any(|line| line.ends_with(expected)), "{details:?}");
    }

    #[test]
    fn a_derivation_that_no_other_check_needs_stays_on_the_card_of_its_check() {
        let scans = (1..=8).map(image).collect();
        let inputs = crate::insights::suggest::tests::inputs_for(
            (1..=8)
                .map(|id| {
                    let jobs = [("image", 0, 703, false), ("clippy", 0, 400, false)];
                    crate::insights::suggest::tests::completed_run(id, &jobs)
                })
                .collect(),
            scans,
        );
        let cards = crate::insights::suggest::synthesize_suggestions(&inputs);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].fingerprint.as_str(), "metrics:slowest-check:image");
        let details = cards[0].evidence.details();
        assert!(
            details.iter().any(|line| line.ends_with("no other check that needs it.")),
            "{details:?}"
        );
    }

    #[test]
    fn a_wait_without_the_log_of_the_builder_is_reported_as_unknown() {
        let scans = (1..=8).map(package).collect();
        let inputs = crate::insights::suggest::tests::inputs_for(runs(8), scans);
        let findings = super::BuildFindings::of(&inputs);
        assert_eq!(findings, super::BuildFindings::default());
        assert!(findings.describe("package").contains("don't show"));
    }

    #[test]
    fn plans_and_builds_are_read_only_from_nix_itself() {
        let log = scan(
            "nested",
            1,
            (0, 10),
            &[
                (1, &format!("  {APP}")),
                (2, &format!("app> building '{APP}'...")),
                (3, "this derivation will be built:"),
                (3, &format!("  {PACKAGE}")),
                (3, "these 2 paths will be fetched (1.0 MiB download):"),
                (3, &format!("  {IMAGE}")),
                (4, "building '/nix/store/short-app.drv'..."),
                (5, &format!("checking outputs of '{PACKAGE}'...")),
                (9, "app> done"),
            ],
        )
        .log;
        let package = super::Derivation::parse(PACKAGE).unwrap();
        assert_eq!(package.name(), "app-0.1.0");
        assert_eq!(log.planned.iter().collect::<Vec<_>>(), [&package]);
        assert_eq!(
            log.built,
            [super::DerivationBuild {
                derivation: package,
                started_at: at(5),
                last_output_at: at(9),
            }]
        );
        for (name, prefix) in [
            ("app-tested-0.1.0", "app-tested"),
            ("app-conf.json", "app-conf.json"),
            ("rust-1.2-x", "rust"),
            ("app-", "app-"),
        ] {
            assert_eq!(super::log_prefix(name), prefix);
        }
    }
}
