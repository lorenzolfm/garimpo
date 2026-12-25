pub const PATTERNS_VERSION: i16 = 1;
const TAIL_BYTES_MAX: usize = 64 * 1024;
const TAIL_READ_BYTES: usize = TAIL_BYTES_MAX + 1;
const LINE_BYTES_MAX: usize = 512;

const SWEEP_BATCH_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(32).unwrap();
const SWEEP_BATCHES_MAX: u16 = 16;
const SWEEP_AGE_MAX: time::Duration = time::Duration::days(90);
pub const SWEEP_TRANSACTIONS_MAX: u16 = 2 * SWEEP_BATCHES_MAX;

const _: () = assert!(PATTERNS_VERSION > 0);
const _: () = assert!(LINE_BYTES_MAX < TAIL_BYTES_MAX);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Printed {
    ByTheJob,
    Anywhere,
}

#[derive(Debug, Clone, Copy)]
struct Pattern {
    cause: database::types::FailureCause,
    printed: Printed,
    all: &'static [&'static str],
    any: &'static [&'static str],
}

const fn by_the_job(
    cause: database::types::FailureCause,
    all: &'static [&'static str],
    any: &'static [&'static str],
) -> Pattern {
    assert!(!all.is_empty() || !any.is_empty());
    Pattern { cause, printed: Printed::ByTheJob, all, any }
}

const fn anywhere(
    cause: database::types::FailureCause,
    all: &'static [&'static str],
    any: &'static [&'static str],
) -> Pattern {
    assert!(!all.is_empty() || !any.is_empty());
    Pattern { cause, printed: Printed::Anywhere, all, any }
}

const UNREACHABLE: &[&str] = &[
    "timeout was reached",
    "i/o timeout",
    "connection refused",
    "connection reset",
    "connection timed out",
    "operation timed out",
    "tls handshake",
    "could not resolve host",
    "no such host",
    "temporary failure in name resolution",
    "could not connect to server",
    "network is unreachable",
    ": eof",
    "http error 429",
    "http error 5",
    "http 429",
    "http 5",
    "too many requests",
];

const ROOTS: &[Pattern] = &[
    by_the_job(
        database::types::FailureCause::Infrastructure,
        &["nix daemon disconnected unexpectedly"],
        &[],
    ),
    by_the_job(
        database::types::FailureCause::Infrastructure,
        &["cannot connect to socket at", "daemon-socket"],
        &[],
    ),
    by_the_job(
        database::types::FailureCause::Infrastructure,
        &["deleting cgroup", "device or resource busy"],
        &[],
    ),
    by_the_job(
        database::types::FailureCause::Infrastructure,
        &[],
        &["was killed by signal 9 after", "was killed by signal 15 after"],
    ),
    by_the_job(
        database::types::FailureCause::Infrastructure,
        &["the kernel stopped the run: it needed more than its"],
        &[],
    ),
    by_the_job(database::types::FailureCause::Infrastructure, &["oomkilled"], &[]),
    by_the_job(
        database::types::FailureCause::Infrastructure,
        &["/targets/", "no such file or directory"],
        &[],
    ),
    by_the_job(
        database::types::FailureCause::Infrastructure,
        &["pushing build outputs to garimpo cache failed"],
        &[],
    ),
    anywhere(
        database::types::FailureCause::Infrastructure,
        &["builder failed due to signal 9"],
        &[],
    ),
    anywhere(database::types::FailureCause::Infrastructure, &["no space left on device"], &[]),
    anywhere(database::types::FailureCause::Infrastructure, &["signal: 9, sigkill"], &[]),
    by_the_job(database::types::FailureCause::Network, &["unable to download"], UNREACHABLE),
    by_the_job(database::types::FailureCause::Network, &["unable to access"], UNREACHABLE),
    by_the_job(database::types::FailureCause::Network, &["://api.github.com/"], UNREACHABLE),
    by_the_job(database::types::FailureCause::Network, &["://ghcr.io/"], UNREACHABLE),
    by_the_job(
        database::types::FailureCause::Network,
        &["pinging container registry"],
        UNREACHABLE,
    ),
    by_the_job(database::types::FailureCause::Network, &["api rate limit", "exceeded"], &[]),
    by_the_job(
        database::types::FailureCause::Network,
        &["npm error audit endpoint returned an error"],
        &[],
    ),
    anywhere(database::types::FailureCause::Network, &["curl: ("], UNREACHABLE),
    by_the_job(
        database::types::FailureCause::Deploy,
        &["homelab#", "not merged after", "merge state"],
        &[],
    ),
    by_the_job(
        database::types::FailureCause::Deploy,
        &["cannot update pr branch due to conflicts"],
        &[],
    ),
    by_the_job(
        database::types::FailureCause::Deploy,
        &["docker://ghcr.io/", "manifest unknown"],
        &[],
    ),
    by_the_job(database::types::FailureCause::Code, &["failed: ci.toml "], &[]),
    by_the_job(database::types::FailureCause::Code, &["does not provide attribute"], &[]),
    by_the_job(database::types::FailureCause::Code, &["unmutated baseline failed"], &[]),
    by_the_job(database::types::FailureCause::Code, &["surviving mutant"], &[]),
    anywhere(database::types::FailureCause::Code, &["error: could not compile"], &[]),
    anywhere(database::types::FailureCause::Code, &["error: test failed"], &[]),
    anywhere(database::types::FailureCause::Code, &["error: test run failed"], &[]),
    anywhere(database::types::FailureCause::Code, &["test result: failed"], &[]),
    anywhere(database::types::FailureCause::Code, &["error["], &[]),
    anywhere(database::types::FailureCause::Code, &["!!! test \"", "failed with error"], &[]),
    anywhere(database::types::FailureCause::Code, &["dev lint: "], &[]),
];

const FALLBACKS: &[Pattern] = &[
    by_the_job(
        database::types::FailureCause::Code,
        &["reason: builder failed with exit code"],
        &[],
    ),
    by_the_job(database::types::FailureCause::Deploy, &["`gh pr ", "exited"], &[]),
    by_the_job(database::types::FailureCause::Code, &["flake evaluation failed"], &[]),
    by_the_job(database::types::FailureCause::Code, &["was killed by signal"], &[]),
    by_the_job(
        database::types::FailureCause::Dependency,
        &["reason: "],
        &["dependency failed", "dependencies failed"],
    ),
];

const PASSING: &[&str] = &["warning:", "npm warn", "error (ignored)", "pass "];
const RETRIED: &[&str] = &["level=warning", "retrying in", "; try "];

struct Line<'a> {
    text: &'a str,
    lower: String,
    printed: Printed,
}

impl<'a> Line<'a> {
    fn parse(raw: &'a str) -> Option<Self> {
        let (text, printed) = without_builder(raw);
        let text = text.trim();
        let lower = text.to_ascii_lowercase();
        let counts = !text.is_empty()
            && !printed_by_a_machine(text)
            && !PASSING.iter().any(|start| lower.starts_with(start))
            && !RETRIED.iter().any(|part| lower.contains(part));
        counts.then_some(Self { text, lower, printed })
    }

    fn matches(&self, pattern: &Pattern) -> bool {
        (pattern.printed == Printed::Anywhere || self.printed == Printed::ByTheJob)
            && pattern.all.iter().all(|part| self.lower.contains(part))
            && (pattern.any.is_empty() || pattern.any.iter().any(|part| self.lower.contains(part)))
    }
}

fn without_builder(raw: &str) -> (&str, Printed) {
    if let Some(quoted) = raw.trim_start().strip_prefix("> ") {
        return (quoted, Printed::Anywhere);
    }
    match raw.split_once("> ") {
        Some((builder, text)) if is_derivation_name(builder) => (text, Printed::Anywhere),
        _ => (raw, Printed::ByTheJob),
    }
}

fn is_derivation_name(text: &str) -> bool {
    !text.is_empty()
        && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"+-._?=".contains(&byte))
}

fn printed_by_a_machine(text: &str) -> bool {
    text.split_once(" # ").is_some_and(|(machine, _)| is_derivation_name(machine))
}

#[must_use]
pub fn read(summary: Option<&str>, log_tail: &[u8]) -> database::queries::failures::Reading {
    let mut text = String::from_utf8_lossy(whole_lines(log_tail)).into_owned();
    if let Some(summary) = summary {
        text.push('\n');
        text.push_str(summary);
    }
    let text = crate::github::strip_ansi(&text.replace("\u{1b}(B", ""));
    let lines: Vec<Line<'_>> = text.split(['\n', '\r']).filter_map(Line::parse).collect();
    let (cause, line) = root(&lines)
        .or_else(|| fallback(&lines))
        .unwrap_or_else(|| (database::types::FailureCause::Unknown, last_words(&lines)));
    database::queries::failures::Reading { cause, line: kept(line), patterns: patterns_version() }
}

fn whole_lines(log_tail: &[u8]) -> &[u8] {
    let Some(before) = log_tail.len().checked_sub(TAIL_READ_BYTES) else {
        return log_tail;
    };
    let window = &log_tail[before..];
    let cut = window.iter().position(|byte| matches!(byte, b'\n' | b'\r'));
    cut.map_or(&[], |end| &window[end + 1..])
}

pub(crate) async fn read_completion(
    pool: &database::Pool,
    job_id: database::types::JobId,
    completion: &database::queries::ci_runs::JobCompletion,
) -> Result<Option<database::queries::failures::Reading>, database::Error> {
    let database::queries::ci_runs::JobCompletion::Failed { summary_markdown, .. } = completion
    else {
        return Ok(None);
    };
    let tail = pool
        .read(async move |connection| {
            database::queries::ci_runs::read_attempt_log_tail(connection, job_id, TAIL_READ_BYTES)
                .await
        })
        .await?;
    Ok(Some(read(summary_markdown.as_deref(), &tail.bytes)))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Swept {
    pub read: u32,
    pub unknown: u32,
}

pub async fn sweep(pool: &database::Pool) -> Result<Swept, database::Error> {
    let mut swept = Swept::default();
    for _ in 0..SWEEP_BATCHES_MAX {
        let readings = read_batch(pool).await?;
        if readings.is_empty() {
            break;
        }
        let batch = pool
            .write(async move |connection| {
                let mut batch = Swept::default();
                for (failure, reading) in &readings {
                    if !database::queries::failures::record_reading(connection, failure, reading)
                        .await?
                    {
                        continue;
                    }
                    batch.read += 1;
                    batch.unknown +=
                        u32::from(reading.cause == database::types::FailureCause::Unknown);
                }
                Ok::<_, database::Error>(batch)
            })
            .await?;
        swept.read += batch.read;
        swept.unknown += batch.unknown;
    }
    assert!(swept.unknown <= swept.read);
    Ok(swept)
}

async fn read_batch(
    pool: &database::Pool,
) -> Result<
    Vec<(database::queries::failures::UnreadFailure, database::queries::failures::Reading)>,
    database::Error,
> {
    pool.read(async move |connection| {
        let since = connection.now().get() - SWEEP_AGE_MAX;
        let failures = database::queries::failures::list_unread(
            connection,
            patterns_version(),
            since,
            SWEEP_BATCH_MAX,
        )
        .await?;
        let mut readings = Vec::with_capacity(failures.len());
        for failure in failures {
            let tail = database::queries::ci_runs::read_attempt_log_tail(
                connection,
                failure.id,
                TAIL_READ_BYTES,
            )
            .await?;
            let reading = read(failure.summary_markdown.as_deref(), &tail.bytes);
            readings.push((failure, reading));
        }
        Ok(readings)
    })
    .await
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrendDay {
    pub date: time::Date,
    pub finished_runs: u64,
    pub failed_runs: std::collections::BTreeMap<database::types::FailureCause, u64>,
}

impl TrendDay {
    const fn empty(date: time::Date) -> Self {
        Self { date, finished_runs: 0, failed_runs: std::collections::BTreeMap::new() }
    }
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrendOutcome {
    Found(Vec<TrendDay>),
    ProjectNotFound,
}

pub async fn trend(
    pool: &database::Pool,
    project_id: Option<database::types::ProjectId>,
    which: database::queries::failures::TrendRuns,
    window_days: crate::performance::PerformanceWindowDays,
) -> Result<TrendOutcome, database::Error> {
    pool.read(async move |connection| {
        if let Some(project_id) = project_id
            && database::queries::ci_projects::find_project_by_id(connection, project_id)
                .await?
                .is_none()
        {
            return Ok(TrendOutcome::ProjectNotFound);
        }
        let today = connection.now().get().to_offset(time::UtcOffset::UTC).date();
        let days: Vec<time::Date> = (0..i64::from(window_days.days()))
            .rev()
            .map(|back| today - time::Duration::days(back))
            .collect();
        let from = days.first().copied().unwrap_or(today).midnight().assume_utc();
        let to = (today + time::Duration::DAY).midnight().assume_utc();
        let counts = database::queries::failures::count_finished_runs(
            connection, project_id, which, from, to,
        )
        .await?;
        Ok(TrendOutcome::Found(trend_days(&days, &counts)))
    })
    .await
}

fn trend_days(
    dates: &[time::Date],
    counts: &[database::queries::failures::FinishedRuns],
) -> Vec<TrendDay> {
    let mut days: std::collections::BTreeMap<time::Date, TrendDay> =
        dates.iter().map(|date| (*date, TrendDay::empty(*date))).collect();
    for count in counts {
        let Some(day) = days.get_mut(&count.day) else {
            unreachable!("{} is outside of the window", count.day);
        };
        day.finished_runs += count.runs;
        if let database::queries::failures::RunEnding::Failed { cause } = count.ending {
            let cause = cause.unwrap_or(database::types::FailureCause::Unknown);
            *day.failed_runs.entry(cause).or_default() += count.runs;
        }
    }
    for day in days.values() {
        assert!(day.failed_runs.values().sum::<u64>() <= day.finished_runs);
    }
    days.into_values().collect()
}

#[must_use]
pub fn patterns_version() -> database::types::PositiveSmallint {
    database::types::PositiveSmallint::try_from(PATTERNS_VERSION)
        .unwrap_or_else(|_| unreachable!("PATTERNS_VERSION is positive"))
}

fn root<'a>(lines: &[Line<'a>]) -> Option<(database::types::FailureCause, &'a str)> {
    lines.iter().rev().find_map(|line| {
        let pattern = ROOTS.iter().find(|pattern| line.matches(pattern))?;
        Some((pattern.cause, line.text))
    })
}

fn fallback<'a>(lines: &[Line<'a>]) -> Option<(database::types::FailureCause, &'a str)> {
    FALLBACKS.iter().find_map(|pattern| {
        let line = lines.iter().rev().find(|line| line.matches(pattern))?;
        Some((pattern.cause, line.text))
    })
}

fn last_words<'a>(lines: &[Line<'a>]) -> &'a str {
    let by_the_worker = |line: &&Line<'_>| {
        line.text.starts_with("[garimpo-worker] ") || line.text.contains("` exited with code ")
    };
    let said = lines.iter().rev().find(|line| !by_the_worker(line)).or_else(|| lines.last());
    said.map_or("", |line| line.text)
}

fn kept(line: &str) -> Option<database::types::NonEmptyText> {
    let redacted = sentinel::redact::redact(&line.replace('\0', "")).text;
    let masked = sentinel::redact::mask_personal(&redacted);
    let clipped = &masked[..masked.floor_char_boundary(LINE_BYTES_MAX)];
    database::types::NonEmptyText::try_from(clipped.trim().to_owned()).ok()
}

#[cfg(test)]
mod tests {
    const CODE: database::types::FailureCause = database::types::FailureCause::Code;
    const DEPLOY: database::types::FailureCause = database::types::FailureCause::Deploy;
    const DEPENDENCY: database::types::FailureCause = database::types::FailureCause::Dependency;
    const INFRASTRUCTURE: database::types::FailureCause =
        database::types::FailureCause::Infrastructure;
    const NETWORK: database::types::FailureCause = database::types::FailureCause::Network;
    const UNKNOWN: database::types::FailureCause = database::types::FailureCause::Unknown;

    const LINES: &[(database::types::FailureCause, &str)] = &[
        (INFRASTRUCTURE, "error: Nix daemon disconnected unexpectedly (maybe it crashed?)"),
        (
            INFRASTRUCTURE,
            "error: cannot connect to socket at \"/nix/var/nix/daemon-socket/socket\": \
             Connection refused",
        ),
        (
            INFRASTRUCTURE,
            "error: deleting cgroup \"/sys/fs/cgroup/garimpo.slice/garimpo-worker.slice/\
             garimpo-nix-daemon.service/nix-build-uid-30016\": Device or resource busy",
        ),
        (INFRASTRUCTURE, "[garimpo-worker] failed: `sleep 9` was killed by signal 9 after 0.5s."),
        (
            INFRASTRUCTURE,
            "The kernel stopped the run: it needed more than its 4096 MiB of memory. ",
        ),
        (INFRASTRUCTURE, "Fuzz target `policy` failed after 7.2s: OOMKilled."),
        (INFRASTRUCTURE, "_: line 1: /targets/policy: No such file or directory"),
        (
            INFRASTRUCTURE,
            "Pushing build outputs to Garimpo cache failed: HTTP 503 Service Unavailable",
        ),
        (INFRASTRUCTURE, "       Reason: builder failed due to signal 9 (Killed)."),
        (INFRASTRUCTURE, "elo-clippy> error: No space left on device (os error 28)"),
        (
            INFRASTRUCTURE,
            "elo-clippy>   process didn't exit successfully: `rustc` (signal: 9, SIGKILL: kill)",
        ),
        (
            NETWORK,
            "       error: unable to download 'https://github.com/hercules-ci/flake-parts/archive/\
             024633cd702b10285db5cb19b40ad48d2399ba60.tar.gz': HTTP error 302 \
             (curl error: Timeout was reached)",
        ),
        (
            NETWORK,
            "       error: unable to download 'https://github.com/oxalica/rust-overlay/archive/\
             fad80eb74614f7dc37c1c83df8caae64361eda22.tar.gz': Timeout was reached (28) \
             Connection timed out after 15000 milliseconds",
        ),
        (
            NETWORK,
            "fatal: unable to access 'https://github.com/RustSec/advisory-db/': Failed to connect \
             to github.com:443 after 135771 ms: Could not connect to server",
        ),
        (NETWORK, "Post \"https://api.github.com/graphql\": dial tcp [REDACTED]:443: i/o timeout"),
        (
            NETWORK,
            "Error: trying to reuse blob sha256:336936f0ee02 at destination: Head \
             \"https://ghcr.io/v2/[REDACTED]/serialmint/blobs/sha256:336936f0ee02\": EOF",
        ),
        (
            NETWORK,
            "time=\"2026-12-22T03:11:41Z\" level=fatal msg=\"initializing source \
             docker://ghcr.io/[REDACTED]/elo@sha256:585b5754de6d: pinging container registry \
             ghcr.io: Get \\\"https://ghcr.io/v2/\\\": dial tcp [REDACTED]:443: i/o timeout\"",
        ),
        (NETWORK, "GraphQL: API rate limit already exceeded for user ID [REDACTED]."),
        (NETWORK, "npm error audit endpoint returned an error"),
        (NETWORK, "source> curl: (6) Could not resolve host: static.crates.io"),
        (
            DEPLOY,
            "::error::homelab#2116 not merged after 900s (merge state BLOCKED); auto-merge stays \
             on, so check the pull request",
        ),
        (DEPLOY, "X Cannot update PR branch due to conflicts"),
        (DEPLOY, "::error::`gh pr update-branch ...` exited 1"),
        (
            DEPLOY,
            "Error: initializing source docker://ghcr.io/[REDACTED]/serialmint-admin@sha256:\
             93a50e725d4f: reading manifest sha256:93a50e725d4f in \
             ghcr.io/[REDACTED]/serialmint-admin: manifest unknown",
        ),
        (
            CODE,
            "[garimpo-worker] failed: ci.toml step `deploy` has secrets and runs on a push to \
             `main`, but it does not need `elo-fuzz-image`, `elo-mutants-image`.",
        ),
        (
            CODE,
            "error: worker error: error: flake 'git+file:///var/lib/garimpo-worker/jobs/\
             job-66621-lease-1/src' does not provide attribute 'checks.x86_64-linux'",
        ),
        (CODE, "[garimpo-worker] failed: Flake evaluation failed: error: syntax error"),
        (CODE, "Unmutated baseline failed. Mutation target `elo-mutants`: 0 tested"),
        (CODE, "Timed out with 2 surviving mutant(s). Mutation target `elo-mutants`"),
        (CODE, "luned-cross-clippy> error: could not compile `lune` (lib test)"),
        (CODE, "elo-fuzz> error: test failed, to rerun pass `--lib`"),
        (CODE, "luned-tested> error: test run failed"),
        (CODE, "elo-fuzz> test result: FAILED. 1517 passed; 1 failed; 1 ignored; 0 measured"),
        (CODE, "luned-cross-clippy> error[E0061]: this function takes 4 arguments"),
        (
            CODE,
            "vm-test-run-garimpo-workstation-steps> [366.07s] !!! Test \"a game stops every job \
             within seconds\" failed with error: \"56.86946404102491\"",
        ),
        (CODE, "garimpo-ci-lint> dev lint: these rules failed: migrations-only-grow"),
        (CODE, "       Reason: builder failed with exit code 1."),
        (CODE, "`elo-fuzz` was killed by signal 11 after 3.1s."),
        (DEPENDENCY, "       Reason: 1 dependency failed."),
        (DEPENDENCY, "       Reason: 2 dependencies failed."),
    ];

    fn cause(log: &str) -> database::types::FailureCause {
        crate::failures::read(None, log.as_bytes()).cause
    }

    fn line(log: &str) -> String {
        let reading = crate::failures::read(None, log.as_bytes());
        reading.line.as_deref().unwrap_or_default().to_owned()
    }

    #[test]
    fn each_line_has_its_cause() {
        for (expected, log) in LINES {
            assert_eq!(cause(log), *expected, "{log}");
        }
    }

    #[test]
    fn each_pattern_has_a_line() {
        let lines: Vec<crate::failures::Line<'_>> = LINES
            .iter()
            .map(|(_, log)| crate::failures::Line::parse(log).unwrap_or_else(|| panic!("{log}")))
            .collect();
        for pattern in crate::failures::ROOTS.iter().chain(crate::failures::FALLBACKS) {
            assert!(
                lines.iter().any(|line| line.matches(pattern)),
                "no line in LINES matches {pattern:?}"
            );
            for part in pattern.all.iter().chain(pattern.any) {
                assert_eq!(*part, part.to_ascii_lowercase(), "{pattern:?}");
            }
        }
    }

    #[test]
    fn the_root_in_the_log_wins_over_its_dependency() {
        let log = "luned-cross-clippy> error: could not compile `lune` (lib test) due to 1 \
                   previous\n\
                   error: Cannot build '/nix/store/nbs95r8v-luned-cross-clippy-0.3.0.drv'.\n\
                   \x20      Reason: builder failed with exit code 101.\n\
                   error: Cannot build '/nix/store/83xf7fxl-lune-lints-cross.drv'.\n\
                   \x20      Reason: 1 dependency failed.\n\
                   [garimpo-worker] failed: `step lints-cross` exited with code 1 after 1m 02s.";
        assert_eq!(cause(log), CODE);
        assert_eq!(line(log), "error: could not compile `lune` (lib test) due to 1 previous");

        let quiet = "garimpo-line-width> ./a.svelte:780: 102 characters, more than 100\n\
                     \x20      Reason: builder failed with exit code 123.\n\
                     \x20      Reason: 1 dependency failed.";
        assert_eq!(cause(quiet), CODE);
    }

    #[test]
    fn a_deploy_step_that_lost_github_failed_on_the_network() {
        let log = "homelab#2079: auto-merge on\n\
                   Post \"https://api.github.com/graphql\": dial tcp [REDACTED]:443: i/o timeout\n\
                   ::error::`gh pr view ...` exited 1\n\
                   [garimpo-worker] failed: `step deploy` exited with code 1 after 21m 08s.";
        assert_eq!(cause(log), NETWORK);
    }

    #[test]
    fn a_problem_that_a_retry_fixed_is_no_cause() {
        let log = "[garimpo-worker] git fetch try 1 failed: fatal: unable to access \
                   'https://github.com/a/b/': Could not resolve host: github.com; try 2 \
                   starts in 5s\n\
                   warning: unable to download 'https://cache.nixos.org/nix-cache-info': Timeout \
                   was reached (28) Connection timed out after 15000 milliseconds\n\
                   time=\"2026-12-24T01:33:59Z\" level=warning msg=\"Failed, retrying in 1s ... \
                   (1/3). Error: pinging container registry ghcr.io: i/o timeout\"\n\
                   homelab#2116: auto-merge on\n\
                   ::error::homelab#2116 not merged after 900s (merge state BLOCKED)";
        assert_eq!(cause(log), DEPLOY);
        let (recovered, _) = log.split_once("homelab#").unwrap_or_else(|| unreachable!());
        assert_eq!(cause(recovered), UNKNOWN);
    }

    #[test]
    fn what_a_test_prints_about_a_network_is_no_network_failure() {
        let machine = "vm-test-run-garimpo-workstation-batch> [295.14s] !!! Test \"no container \
                       outlives the worker\" failed with error: \"unexpectedly succeeded\"\n\
                       \x20      > machine # [  291.512840] registry[820]: level=error \
                       msg=\"traces export: Post \\\"https://localhost:4318/v1/traces\\\": dial \
                       tcp [::1]:4318: connect: connection refused\"\n\
                       \x20      Reason: builder failed with exit code 1.";
        assert_eq!(cause(machine), CODE);

        let sandbox = "garimpo-tested> connection to server on socket \
                       \"/build/.s.PGSQL.5432\" failed: timeout expired\n\
                       garimpo-tested>         PASS [   0.012s] a_curl: (6) could not \
                       resolve host\n\
                       \x20      Reason: builder failed with exit code 1.";
        assert_eq!(cause(sandbox), CODE);

        let nested = "vm-test-run-a> error: Nix daemon disconnected unexpectedly\n\
                      vm-test-run-a> error: unable to download 'https://a.test': i/o timeout\n\
                      \x20      Reason: builder failed with exit code 1.";
        assert_eq!(cause(nested), CODE);
    }

    #[test]
    fn an_unknown_failure_keeps_its_last_words() {
        let log = "copying the image\n\
                   the registry said something new\n\
                   \n\
                   [garimpo-worker] failed: `step publish` exited with code 1 after 1m 34s.";
        assert_eq!(cause(log), UNKNOWN);
        assert_eq!(line(log), "the registry said something new");

        let summary = "Fuzz target `frame` failed after 4m 56s: JobFailed.";
        let reading = crate::failures::read(Some(summary), b"");
        assert_eq!(reading.cause, UNKNOWN);
        assert_eq!(reading.line.as_deref(), Some(summary));

        let empty = crate::failures::read(None, b"");
        assert_eq!((empty.cause, empty.line), (UNKNOWN, None));
    }

    #[test]
    fn the_summary_is_read_with_the_log() {
        let summary = "`nix build .#test` was killed by signal 9 after 4m 01s.";
        let reading = crate::failures::read(Some(summary), b"elo-fuzz> test result: FAILED. 0");
        assert_eq!(reading.cause, INFRASTRUCTURE);
        assert_eq!(reading.patterns, crate::failures::patterns_version());
    }

    #[test]
    fn the_note_about_a_refused_retry_is_no_cause() {
        let summary = "`nix build .#test` was killed by signal 9 after 4m 01s.";
        let summary = database::types::SummaryMarkdown::try_from(summary).unwrap();
        for refusal in [
            database::queries::retries::Refusal::SideEffects,
            database::queries::retries::Refusal::RunBudget,
            database::queries::retries::Refusal::ProjectBudget,
        ] {
            assert_eq!(cause(&refusal.note()), UNKNOWN);
            let explained = refusal.add_to(Some(&summary));
            let reading = crate::failures::read(Some(explained.as_str()), b"");
            assert_eq!(reading.cause, INFRASTRUCTURE);
            assert_eq!(reading.line.as_deref(), Some(summary.as_str()));
        }
    }

    #[test]
    fn colors_and_carriage_returns_dont_hide_a_line() {
        let log = "elo-fuzz> \u{1b}[1m\u{1b}[31merror\u{1b}(B\u{1b}[m: test failed\u{1b}[0m\r\n";
        assert_eq!(cause(log), CODE);
        assert_eq!(line(log), "error: test failed");
    }

    #[test]
    fn a_kept_line_has_no_secret_and_is_short() {
        let token = format!("ghp_{}", "a1B2".repeat(9));
        let log = format!("pushing\0 as someone@example.com with {token} {}", "é".repeat(600));
        let kept = line(&log);
        assert!(!kept.contains(&token), "{kept}");
        assert!(!kept.contains("someone@example.com"), "{kept}");
        assert!(!kept.contains('\0'));
        assert!(kept.len() <= crate::failures::LINE_BYTES_MAX);
        assert!(kept.starts_with("pushing as "), "{kept}");
    }

    #[test]
    fn only_the_tail_of_a_long_log_is_read() {
        let mut log = b"error: test failed\n".to_vec();
        log.resize(log.len() + crate::failures::TAIL_BYTES_MAX, b'\n');
        assert_eq!(crate::failures::read(None, &log).cause, UNKNOWN);
    }

    #[test]
    fn a_line_cut_by_the_tail_is_not_read_without_its_builder() {
        let printed = "error: unable to download 'https://a.test': i/o timeout\n";
        let end = "       Reason: builder failed with exit code 1.\n";
        let filler = "\n".repeat(crate::failures::TAIL_BYTES_MAX - printed.len() - end.len());
        let tail = |before: &str| format!("{before}{printed}{filler}{end}");
        assert_eq!(cause(&tail("garimpo-tested> ")), CODE);
        assert_eq!(cause(&tail("a whole line\n")), NETWORK);

        let endless = "x".repeat(2 * crate::failures::TAIL_BYTES_MAX);
        let reading = crate::failures::read(None, endless.as_bytes());
        assert_eq!((reading.cause, reading.line), (UNKNOWN, None));
    }
}
