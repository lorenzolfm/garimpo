use std::fmt::Write as _;

const LINE_BYTES_MAX: usize = 4 * 1024;
const TRIES_MAX: u32 = 8;
const BACKOFF_INITIAL: std::time::Duration = std::time::Duration::from_secs(5);
const BACKOFF_MAX: std::time::Duration = std::time::Duration::from_secs(60);
pub(crate) const RETRY_WINDOW: std::time::Duration = std::time::Duration::from_mins(10);

const _: () = assert!(LINE_BYTES_MAX > 0);
const _: () = assert!(TRIES_MAX >= 2);
const _: () = assert!(!BACKOFF_INITIAL.is_zero());
const _: () = assert!(BACKOFF_INITIAL.as_secs() <= BACKOFF_MAX.as_secs());
const _: () = assert!(BACKOFF_MAX.as_secs() < RETRY_WINDOW.as_secs());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchKind {
    NixDownload,
    AdvisoryDatabase,
    Git,
}

impl FetchKind {
    const fn is_retryable(self) -> bool {
        match self {
            Self::NixDownload | Self::AdvisoryDatabase => true,
            Self::Git => false,
        }
    }

    const fn problem(self) -> &'static str {
        match self {
            Self::NixDownload => "could not download with Nix",
            Self::AdvisoryDatabase => "could not fetch the advisory database",
            Self::Git => "could not fetch with git",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchFailure {
    pub kind: FetchKind,
    pub reason: String,
}

#[derive(Debug, Default)]
enum Verdict {
    #[default]
    Nothing,
    Network(FetchFailure),
    NetworkThenOutput,
    OtherError,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResponseBody {
    Absent,
    Flush,
    Indented,
}

#[derive(Debug)]
pub(crate) struct StderrScanner {
    line: Vec<u8>,
    verdict: Verdict,
    body: ResponseBody,
    fetches_advisories: bool,
}

impl StderrScanner {
    pub(crate) fn new() -> Self {
        Self {
            line: Vec::new(),
            verdict: Verdict::Nothing,
            body: ResponseBody::Absent,
            fetches_advisories: false,
        }
    }

    pub(crate) fn push(&mut self, bytes: &[u8]) {
        if matches!(self.verdict, Verdict::OtherError) {
            return;
        }
        for &byte in bytes {
            if byte == b'\n' {
                self.end_line();
            } else if self.line.len() < LINE_BYTES_MAX {
                self.line.push(byte);
            }
        }
        assert!(self.line.len() <= LINE_BYTES_MAX);
    }

    pub(crate) fn finish(mut self) -> Option<FetchFailure> {
        self.end_line();
        match self.verdict {
            Verdict::Network(failure) => Some(failure),
            Verdict::Nothing | Verdict::NetworkThenOutput | Verdict::OtherError => None,
        }
    }

    fn end_line(&mut self) {
        let line = std::mem::take(&mut self.line);
        if !line.is_empty() && !matches!(self.verdict, Verdict::OtherError) {
            let text = crate::secrets::strip_ansi(&String::from_utf8_lossy(&line));
            self.read_line(&text);
        }
    }

    fn read_line(&mut self, text: &str) {
        let line = text.trim();
        if line.is_empty() {
            return;
        }
        let lower = line.to_ascii_lowercase();
        if line == "error:" || lower.starts_with("warning:") {
            self.body = ResponseBody::Absent;
            return;
        }
        if is_error_line(&lower) {
            self.body = ResponseBody::Absent;
            self.read_error(line, &lower);
            return;
        }
        let is_indented = text.starts_with(char::is_whitespace);
        if lower == "response body:" {
            self.body = if is_indented { ResponseBody::Indented } else { ResponseBody::Flush };
            return;
        }
        match self.body {
            ResponseBody::Flush => return,
            ResponseBody::Indented if is_indented => return,
            ResponseBody::Indented | ResponseBody::Absent => self.body = ResponseBody::Absent,
        }
        if lower.starts_with("dev deny: ") {
            return;
        }
        if matches!(self.verdict, Verdict::Network(_)) {
            self.verdict = Verdict::NetworkThenOutput;
        }
    }

    fn read_error(&mut self, line: &str, lower: &str) {
        let about_advisories = lower.contains("advisory database");
        self.fetches_advisories |= about_advisories;
        let kind = if lower.contains("unable to download '") {
            Some(FetchKind::NixDownload)
        } else if about_advisories {
            Some(FetchKind::AdvisoryDatabase)
        } else if lower.contains("unable to access '") {
            Some(if self.fetches_advisories { FetchKind::AdvisoryDatabase } else { FetchKind::Git })
        } else {
            None
        };
        let detail = error_detail(lower);
        if let Some(kind) = kind
            && !is_permanent(detail)
            && is_transient(detail)
        {
            let masker = crate::secrets::SecretMasker::empty();
            let reason = crate::job::sanitize_fetch_reason(line, &masker);
            self.verdict = Verdict::Network(FetchFailure { kind, reason });
            return;
        }
        let only_wraps_a_fetch = lower.contains("failed to fetch advisory database")
            || lower.contains("failed to fetch git repository")
            || lower.contains("program 'git' failed");
        if !only_wraps_a_fetch || is_permanent(detail) {
            self.verdict = Verdict::OtherError;
        }
    }
}

fn is_error_line(lower: &str) -> bool {
    lower.starts_with("error:")
        || lower.starts_with("error[")
        || lower.starts_with("error (")
        || lower.starts_with("fatal:")
        || lower.contains("[error]")
}

fn error_detail(lower: &str) -> &str {
    ["unable to download '", "unable to access '"]
        .into_iter()
        .find_map(|prefix| lower.split_once(prefix))
        .and_then(|(_, rest)| rest.split_once("': "))
        .map_or(lower, |(_, detail)| detail)
}

fn is_permanent(detail: &str) -> bool {
    let nix_status =
        |min, max| crate::job::contains_http_status_in_range(detail, "http error ", min, max);
    crate::job::is_permanent_fetch_line(detail) || nix_status(400, 428) || nix_status(430, 499)
}

fn is_transient(detail: &str) -> bool {
    crate::job::is_specific_transient_network_line(detail)
        || crate::job::contains_http_status_in_range(detail, "http error ", 429, 429)
        || crate::job::contains_http_status_in_range(detail, "http error ", 500, 599)
        || detail.contains("timeout was reached")
        || detail.contains("failure when receiving data")
        || detail.contains("failed sending data")
        || detail.contains("ssl connect error")
        || detail.contains("transferred a partial file")
        || detail.contains("server returned nothing")
}

pub(crate) fn classify(text: &str) -> Option<FetchFailure> {
    let mut scanner = StderrScanner::new();
    scanner.push(text.as_bytes());
    scanner.finish()
}

pub(crate) fn classify_all<'text>(
    texts: impl IntoIterator<Item = &'text str>,
) -> Option<FetchFailure> {
    let mut last = None;
    for text in texts {
        last = Some(classify(text)?);
    }
    last
}

fn backoff(attempt: u32) -> std::time::Duration {
    assert!(attempt >= 1);
    assert!(attempt < TRIES_MAX);
    BACKOFF_INITIAL.saturating_mul(1 << (attempt - 1)).min(BACKOFF_MAX)
}

fn retry_delay(
    attempt: u32,
    since_first_failure: std::time::Duration,
) -> Option<std::time::Duration> {
    assert!(attempt >= 1);
    if attempt >= TRIES_MAX {
        return None;
    }
    let delay = backoff(attempt);
    (since_first_failure.saturating_add(delay) <= RETRY_WINDOW).then_some(delay)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Next {
    TryAgain,
    GiveUp,
}

pub(crate) struct Retries {
    label: String,
    attempt: u32,
    started: tokio::time::Instant,
    first_failure: Option<tokio::time::Instant>,
}

impl Retries {
    pub(crate) fn start(label: String) -> Self {
        assert_ne!(label, "");
        Self { label, attempt: 1, started: tokio::time::Instant::now(), first_failure: None }
    }

    pub(crate) fn time_left(&self) -> std::time::Duration {
        self.first_failure
            .map_or(RETRY_WINDOW, |first| RETRY_WINDOW.saturating_sub(first.elapsed()))
    }

    pub(crate) async fn after(
        &mut self,
        failure: &FetchFailure,
        logs: &crate::upload::Sender,
        stopper: &mut crate::process::Stopper,
    ) -> Result<Next, crate::process::StopCause> {
        let first_failure = *self.first_failure.get_or_insert_with(tokio::time::Instant::now);
        let mut line = format!("{} try {} failed: {}", self.label, self.attempt, failure.reason);
        let delay = failure
            .kind
            .is_retryable()
            .then(|| retry_delay(self.attempt, first_failure.elapsed()))
            .flatten();
        let Some(delay) = delay else {
            let elapsed = crate::job::elapsed_text(self.started.elapsed());
            write!(line, "; giving up after {elapsed}")
                .unwrap_or_else(|_| unreachable!("writing to a String cannot fail"));
            logs.system(&line).await;
            return Ok(Next::GiveUp);
        };
        self.attempt += 1;
        assert!(self.attempt <= TRIES_MAX);
        write!(line, "; try {} starts in {}", self.attempt, crate::job::backoff_text(delay))
            .unwrap_or_else(|_| unreachable!("writing to a String cannot fail"));
        logs.system(&line).await;
        tokio::select! {
            biased;
            cause = stopper.wait() => Err(cause),
            () = tokio::time::sleep(delay) => Ok(Next::TryAgain),
        }
    }

    pub(crate) fn summary(&self, failure: &FetchFailure) -> String {
        failure_summary(&self.label, self.attempt, self.started.elapsed(), failure)
    }
}

pub(crate) fn failure_summary(
    label: &str,
    tries: u32,
    elapsed: std::time::Duration,
    failure: &FetchFailure,
) -> String {
    assert!(tries >= 1);
    let try_word = if tries == 1 { "try" } else { "tries" };
    format!(
        "Network failure: {label} {} after {tries} {try_word} ({}); last error: {}.",
        failure.kind.problem(),
        crate::job::elapsed_text(elapsed),
        failure.reason.trim_end_matches('.')
    )
}

#[cfg(test)]
mod tests {
    const TIMED_OUT: &str = "\
unpacking 'github:oxalica/rust-overlay/19e0e6c951a7a8a7d3232c64e58d26b89df44c60' into the \
Git cache...
error:
       … while evaluating the attribute 'packages.x86_64-linux.deploy'
         at /var/lib/garimpo-worker/jobs/job-99564-lease-1/src/flake.nix:1095:11:
         1095|           packages =
             |           ^

       (stack trace truncated; use '--show-trace' to show the full, detailed trace)

       error: unable to download 'https://github.com/oxalica/rust-overlay/archive/19e0.tar.gz': \
Timeout was reached (28) Connection timed out after 15000 milliseconds
";
    const ADVISORIES: &str = "\
2026-12-22 02:41:56 [ERROR] failed to fetch advisory database \
https://github.com/RustSec/advisory-db with cli: failed to clone: [\"clone\", \"--depth=1\"]
Cloning into '/home/.cargo/advisory-dbs/advisory-db-3157b0e258782691'...
fatal: unable to access 'https://github.com/RustSec/advisory-db/': Failed to connect to \
github.com:443 after 134028 ms: Could not connect to server

";

    fn kind(text: &str) -> Option<crate::network_fetch::FetchKind> {
        crate::network_fetch::classify(text).map(|failure| failure.kind)
    }

    fn bad_gateway() -> String {
        let page = "<p>error: this page is taking way too long to load</p>\n".repeat(3_000);
        assert!(page.len() > 2 * crate::process::STDERR_TAIL_BYTES_MAX);
        let indented = page.replace("<p>", "       <p>");
        format!(
            "warning: unable to download 'https://github.com/a.tar.gz': HTTP error 502\n\n\
             response body:\n\n{page}; retrying in 46 ms (attempt 1/5)\n\
             error:\n       … while fetching the input 'github:a/b'\n\n       \
             \u{1b}[31;1merror:\u{1b}[0m unable to download 'https://github.com/a.tar.gz': \
             HTTP error 502\n\n       response body:\n\n{indented}"
        )
    }

    #[test]
    fn recognises_the_network_failures_that_broke_deploys() {
        assert_eq!(kind(TIMED_OUT), Some(crate::network_fetch::FetchKind::NixDownload));
        assert_eq!(kind(ADVISORIES), Some(crate::network_fetch::FetchKind::AdvisoryDatabase));
        let page = bad_gateway();
        for size in [1, 7, 16 * 1024] {
            let mut scanner = crate::network_fetch::StderrScanner::new();
            for chunk in page.as_bytes().chunks(size) {
                scanner.push(chunk);
            }
            let failure = scanner.finish().unwrap();
            assert_eq!(failure.kind, crate::network_fetch::FetchKind::NixDownload);
            assert_eq!(
                failure.reason,
                "unable to download 'https://github.com/a.tar.gz': HTTP error 502"
            );
        }
        let git = "error: Failed to fetch git repository 'https://github.com/a/b'\n\
            fatal: unable to access 'https://github.com/a/b/': Could not resolve host: github.com";
        assert_eq!(kind(git), Some(crate::network_fetch::FetchKind::Git));
        let gave_up = "error: fetching the advisory database timed out after 60 seconds\n\
            dev deny: failed to fetch advisory database and crate index after 4 attempts\n";
        assert_eq!(kind(gave_up), Some(crate::network_fetch::FetchKind::AdvisoryDatabase));
        let limited = "error: unable to download 'https://api.github.com/x': HTTP error 429";
        assert_eq!(kind(limited), Some(crate::network_fetch::FetchKind::NixDownload));
    }

    #[test]
    fn leaves_every_other_failure_alone() {
        let recovered = "warning: unable to download 'https://github.com/a': HTTP error 502; \
            retrying in 46 ms (attempt 1/5)\n";
        for text in [
            String::new(),
            recovered.to_owned(),
            format!("{recovered}test result: FAILED. 3 passed; 1 failed\n"),
            "error: unable to download 'https://github.com/a': HTTP error 404\n".to_owned(),
            "error: unable to download 'https://a.test/timed-out-after': HTTP error 403".to_owned(),
            "error: unable to download 'https://a.test/x': SSL certificate problem".to_owned(),
            "error: attribute 'connection refused' missing\n".to_owned(),
            "error: Failed to fetch git repository 'https://github.com/a/b'\n".to_owned(),
            format!("{TIMED_OUT}error: build of '/nix/store/a.drv' failed\n"),
            format!("error[E0308]: mismatched types\n{TIMED_OUT}"),
            format!("{TIMED_OUT}2 tests failed\n"),
            format!("{ADVISORIES}error[vulnerability]: a crate has a vulnerability\n"),
            format!("{}2 tests failed\n", bad_gateway()),
        ] {
            assert_eq!(kind(&text), None, "{text:.300}");
        }
    }

    #[test]
    fn evaluation_errors_count_only_when_all_of_them_are_network_failures() {
        let network = [TIMED_OUT, TIMED_OUT];
        assert!(crate::network_fetch::classify_all(network).is_some());
        assert_eq!(crate::network_fetch::classify_all([TIMED_OUT, "error: assertion"]), None);
        assert_eq!(crate::network_fetch::classify_all([]), None);
    }

    fn stopper() -> crate::process::Stopper {
        crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            tokio::time::Instant::now() + std::time::Duration::from_hours(2),
            tokio::spawn(std::future::pending()),
        )
    }

    async fn exhaust(try_time: std::time::Duration) -> (u32, std::time::Duration, String) {
        let failure = crate::network_fetch::classify(TIMED_OUT).unwrap();
        let (logs, mut receiver) = crate::upload::channel();
        let mut stopper = stopper();
        let mut retries = crate::network_fetch::Retries::start("`step deny`".to_owned());
        let mut tries = 0;
        let mut first_failure = None;
        let last_start = loop {
            let started = tokio::time::Instant::now();
            tries += 1;
            tokio::time::sleep(try_time).await;
            let first = *first_failure.get_or_insert_with(tokio::time::Instant::now);
            match retries.after(&failure, &logs, &mut stopper).await.unwrap() {
                crate::network_fetch::Next::TryAgain => {},
                crate::network_fetch::Next::GiveUp => break started.duration_since(first),
            }
        };
        drop(logs);
        let mut log = Vec::new();
        while let Some((_, bytes, _)) = receiver.recv().await {
            log.extend_from_slice(&bytes);
        }
        assert!(retries.summary(&failure).contains(&format!("after {tries} tries")));
        (tries, last_start, String::from_utf8(log).unwrap())
    }

    #[tokio::test(start_paused = true)]
    async fn retries_stop_at_eight_tries_or_ten_minutes_and_the_log_says_each_one() {
        let (tries, last_start, log) = exhaust(std::time::Duration::from_secs(1)).await;
        assert_eq!(tries, 8);
        assert!(last_start <= crate::network_fetch::RETRY_WINDOW);
        for (index, wait) in ["5s", "10s", "20s", "40s", "1m", "1m", "1m"].iter().enumerate() {
            let line = format!("try {} starts in {wait}", index + 2);
            assert!(log.contains(&line), "{line}: {log}");
        }
        assert_eq!(log.matches("Connection timed out after 15000 milliseconds").count(), 8);
        assert!(log.contains("`step deny` try 8 failed"), "{log}");
        assert!(log.contains("giving up after"), "{log}");

        let (tries, last_start, _) = exhaust(std::time::Duration::from_secs(135)).await;
        assert_eq!(tries, 5);
        assert!(last_start <= crate::network_fetch::RETRY_WINDOW);
    }

    #[tokio::test(start_paused = true)]
    async fn a_stopped_job_does_not_wait_for_the_next_try() {
        let failure = crate::network_fetch::classify(TIMED_OUT).unwrap();
        let (logs, _receiver) = crate::upload::channel();
        let mut stopper = crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            tokio::time::Instant::now() + std::time::Duration::from_secs(2),
            tokio::spawn(std::future::pending()),
        );
        let started = tokio::time::Instant::now();
        let mut retries = crate::network_fetch::Retries::start("`step deny`".to_owned());
        assert_eq!(
            retries.after(&failure, &logs, &mut stopper).await,
            Err(crate::process::StopCause::TimedOut)
        );
        assert_eq!(started.elapsed(), std::time::Duration::from_secs(2));
    }
}
