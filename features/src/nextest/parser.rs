const LINE_BYTES: usize = 4096;
const NAME_BYTES: usize = 512;
const SLOWEST: usize = 10;
const SUITES: usize = 8;
const FAILURES: usize = 100;

#[derive(Default)]
pub(super) struct Parser {
    line: Vec<u8>,
    oversized: bool,
    sources: indexmap::IndexMap<String, Option<Invocation>>,
    finished: Vec<crate::nextest::Suite>,
}

struct Invocation {
    suite: crate::nextest::Suite,
    previous: Option<Completion>,
}

struct Completion {
    index: u32,
    total: Option<u32>,
    at: time::OffsetDateTime,
    may_retry: bool,
    test: crate::nextest::FinalTest,
}

#[derive(Clone, Copy)]
struct Summary {
    completed: u32,
    planned: u32,
    ms: u32,
}

impl Summary {
    fn parse(rest: &str, ms: u32) -> Option<Self> {
        let (count, rest) = rest.split_once(' ')?;
        if !rest.starts_with("tests run:") && !rest.starts_with("test run:") {
            return None;
        }
        let (completed, planned) = count.split_once('/').unwrap_or((count, count));
        let completed = completed.parse().ok()?;
        let planned = planned.parse().ok()?;
        (completed <= planned).then_some(Self { completed, planned, ms })
    }
}

impl Invocation {
    fn record(
        &mut self,
        name: &str,
        ms: u32,
        at: time::OffsetDateTime,
        progress: Option<(u32, u32)>,
        retry: Option<std::num::NonZeroU32>,
        may_retry: bool,
    ) {
        let suite = &mut self.suite;
        let (index, total) = if let Some((index, count)) = progress {
            (index, Some(count))
        } else {
            let first = retry.is_none_or(|attempt| attempt.get() == 1);
            (suite.test_count.saturating_add(u32::from(first)).max(1), None)
        };
        suite.test_count = index;
        let alone_ms = if index == 1 {
            (total.is_none_or(|count| count == 1) && retry.is_none()).then_some(ms)
        } else {
            self.previous.as_ref().and_then(|prev| {
                if prev.may_retry
                    || prev.total != total
                    || prev.index.checked_add(1) != Some(index)
                    || prev.at >= at
                {
                    return None;
                }
                let gap = u32::try_from((at - prev.at).whole_milliseconds()).ok()?;
                Some(gap.min(ms))
            })
        };
        let last = crate::nextest::FinalTest { name: name.to_owned(), alone_ms };

        self.previous = Some(Completion { index, total, at, may_retry, test: last });
        let rank = suite.slowest.partition_point(|test| test.ms >= ms);
        if retry.is_some()
            && let Some(old) = suite.slowest.iter().position(|test| test.name == name)
        {
            if old < rank {
                return;
            }
            suite.slowest.remove(old);
        }
        if rank < SLOWEST {
            if suite.slowest.len() == SLOWEST {
                suite.slowest.pop();
            }
            suite.slowest.insert(
                rank,
                crate::nextest::SlowTest { name: name.to_owned(), ms, main_ms: None },
            );
        }
    }

    fn finish(mut self, summary: Option<Summary>) -> crate::nextest::Suite {
        if let Some(summary) = summary {
            self.suite.test_count = summary.completed;
            self.suite.total_ms = Some(summary.ms);
        }
        self.suite.last = self.previous.and_then(|mut last| {
            if let Some(summary) = summary {
                if last.index != summary.completed
                    || last.total.is_some_and(|n| n != summary.planned)
                {
                    return None;
                }
                if summary.completed < summary.planned {
                    last.test.alone_ms = None;
                }
                Some(last.test)
            } else {
                (last.total == Some(last.index)).then_some(last.test)
            }
        });
        self.suite
    }
}

impl Parser {
    pub(super) fn feed(
        &mut self,
        bytes: &[u8],
        at: time::OffsetDateTime,
        samples: &mut crate::nextest::Samples,
    ) {
        for part in bytes.split_inclusive(|byte| *byte == b'\n') {
            if self.finished.len() >= SUITES {
                break;
            }
            if self.line.len() + part.len() > LINE_BYTES {
                self.oversized = true;
            }
            if !self.oversized {
                self.line.extend_from_slice(part);
            }
            if part.ends_with(b"\n") {
                let mut line = std::mem::take(&mut self.line);
                if !self.oversized
                    && let Ok(line) = std::str::from_utf8(&line)
                {
                    if line.contains('\x1b') {
                        self.observe(crate::github::strip_ansi(line).trim(), at, samples);
                    } else {
                        self.observe(line.trim(), at, samples);
                    }
                }
                line.clear();
                self.line = line;
                self.oversized = false;
            }
        }
    }

    pub(super) fn finish(mut self) -> Vec<crate::nextest::Suite> {
        self.finished.extend(self.sources.into_values().flatten().map(|s| s.finish(None)));
        assert!(self.finished.len() <= SUITES);
        self.finished
    }

    fn source(&mut self, name: &str) -> Option<&mut Option<Invocation>> {
        if self.sources.contains_key(name) {
            return self.sources.get_mut(name);
        }
        let active = self.sources.values().flatten().count();
        if self.finished.len() + active >= SUITES || self.sources.len() >= SUITES {
            return None;
        }
        let suite = crate::nextest::Suite { source: name.to_owned(), ..Default::default() };
        Some(
            self.sources
                .entry(name.to_owned())
                .or_insert(Some(Invocation { suite, previous: None })),
        )
    }

    fn observe(
        &mut self,
        line: &str,
        at: time::OffsetDateTime,
        samples: &mut crate::nextest::Samples,
    ) {
        let (source, line) = line
            .split_once("> ")
            .filter(|(prefix, _)| !prefix.chars().any(char::is_whitespace))
            .map_or(("", line), |(prefix, body)| (prefix, body.trim_start()));
        if line.starts_with("Nextest run ID ") {
            if let Some(Some(invocation)) = self.sources.shift_remove(source) {
                self.finished.push(invocation.finish(None));
            }
            return;
        }
        let Some((status, rest)) = line.split_once('[') else { return };
        let Some((seconds, rest)) = rest.split_once(']') else { return };
        let Some(ms) = milliseconds(seconds.trim()) else { return };
        let rest = rest.trim_start();
        let status = status.trim();
        if status == "Summary" {
            if let Some(summary) = Summary::parse(rest, ms)
                && let Some(invocation) = self.source(source).and_then(Option::take)
                && !invocation.suite.slowest.is_empty()
            {
                self.finished.push(invocation.finish(Some(summary)));
            }
            return;
        }
        let Some(TestLine { retry, status, progress, name }) = TestLine::parse(status, rest) else {
            return;
        };
        let Some(invocation) = self.source(source).and_then(Option::as_mut) else { return };
        if let Some(sample) = samples.get_mut(source).and_then(|tests| tests.get_mut(name)) {
            *sample = Some(sample.unwrap_or_default().max(ms));
        }
        let may_retry = progress.is_none() && retry.is_some() && status != "PASS";
        invocation.record(name, ms, at, progress, retry, may_retry);
    }
}

struct TestLine<'l> {
    retry: Option<std::num::NonZeroU32>,
    status: &'l str,
    progress: Option<(u32, u32)>,
    name: &'l str,
}

impl<'l> TestLine<'l> {
    fn parse(status: &'l str, rest: &'l str) -> Option<Self> {
        let (retry, status) = if let Some(retry) = status.strip_prefix("TRY ") {
            let (tries, status) = retry.split_once(' ')?;
            (Some(tries.parse::<std::num::NonZeroU32>().ok()?), status)
        } else {
            (None, status)
        };
        if !matches!(
            status,
            "PASS"
                | "FAIL"
                | "LEAK"
                | "TIMEOUT"
                | "XFAIL"
                | "XPASS"
                | "EXEC FAIL"
                | "ABORT"
                | "TIMEOUT-PASS"
                | "LEAK-FAIL"
                | "FAIL + LEAK"
                | "FL+LK"
                | "LKFAIL"
                | "TMPASS"
                | "TMT"
        ) && !status.starts_with("SIG")
        {
            return None;
        }
        let (progress, name) = if let Some(rest) = rest.strip_prefix('(') {
            let (progress, name) = rest.split_once(") ")?;
            let (index, count) = progress.split_once('/')?;
            let (index, count) =
                (index.trim().parse::<u32>().ok()?, count.trim().parse::<u32>().ok()?);
            if index == 0 || index > count {
                return None;
            }
            (Some((index, count)), name.trim())
        } else {
            (None, rest.trim())
        };
        if name.len() > NAME_BYTES
            || name.chars().any(char::is_control)
            || name.split_whitespace().nth(1).is_none()
        {
            return None;
        }
        Some(Self { retry, status, progress, name })
    }

    fn failed(&self) -> Option<bool> {
        match self.status {
            "PASS" | "LEAK" | "XFAIL" | "TIMEOUT-PASS" | "TMPASS" => Some(false),
            "XPASS" | "SIGTERM" | "SIGINT" | "SIGHUP" | "SIGKILL" => None,
            _ => Some(true),
        }
    }
}

#[derive(Default)]
pub(super) struct Failures {
    line: Vec<u8>,
    oversized: bool,
    failed: std::collections::BTreeSet<String>,
}

impl Failures {
    pub(super) fn feed(&mut self, bytes: &[u8]) {
        for part in bytes.split_inclusive(|byte| *byte == b'\n') {
            self.oversized |= self.line.len() + part.len() > LINE_BYTES;
            if !self.oversized {
                self.line.extend_from_slice(part);
            }
            if part.ends_with(b"\n") {
                self.end_line();
            }
        }
    }

    fn end_line(&mut self) {
        let line = std::mem::take(&mut self.line);
        if std::mem::take(&mut self.oversized) {
            return;
        }
        let Ok(line) = std::str::from_utf8(&line) else { return };
        let clean = crate::github::strip_ansi(line);
        let line = clean.trim();
        let line = line
            .split_once("> ")
            .filter(|(prefix, _)| !prefix.chars().any(char::is_whitespace))
            .map_or(line, |(_, body)| body.trim_start());
        let Some((status, rest)) = line.split_once('[') else { return };
        let Some((seconds, rest)) = rest.split_once(']') else { return };
        if milliseconds(seconds.trim()).is_none() {
            return;
        }
        let Some(test) = TestLine::parse(status.trim(), rest.trim_start()) else { return };
        match test.failed() {
            Some(true) if self.failed.len() < FAILURES => {
                self.failed.insert(test.name.to_owned());
            },
            Some(false) => {
                self.failed.remove(test.name);
            },
            Some(true) | None => {},
        }
    }

    pub(super) fn finish(mut self) -> Vec<String> {
        self.end_line();
        assert!(self.failed.len() <= FAILURES);
        self.failed.into_iter().collect()
    }
}

fn milliseconds(value: &str) -> Option<u32> {
    let value = value.strip_suffix('s')?;
    let (seconds, fraction) = value.split_once('.').unwrap_or((value, ""));
    if seconds.is_empty()
        || !seconds.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.len() > 3
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let mut millis = 0;
    for (byte, scale) in fraction.bytes().zip([100, 10, 1]) {
        millis += u32::from(byte - b'0') * scale;
    }
    seconds.parse::<u32>().ok()?.checked_mul(1000)?.checked_add(millis)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_truncated_run_reports_only_confirmed_progress() {
        let mut parser = crate::nextest::parser::Parser::default();
        parser.feed(
            b"PASS [1s] (2/100) lib second\n",
            time::OffsetDateTime::UNIX_EPOCH,
            &mut crate::nextest::Samples::new(),
        );
        let suites = parser.finish();
        assert_eq!(suites[0].test_count, 2);
        assert_eq!(suites[0].total_ms, None);
        assert!(suites[0].last.is_none());
    }

    #[test]
    fn interleaved_builds_keep_their_results_summaries_and_final_replays_separate() {
        let mut parser = crate::nextest::parser::Parser::default();
        let mut samples = crate::nextest::Samples::from([(
            "left".to_owned(),
            std::collections::HashMap::from([("lib a".to_owned(), None)]),
        )]);
        let at = time::OffsetDateTime::UNIX_EPOCH;
        parser.feed(
            b"left> PASS [2s] (1/2) lib a\nright> PASS [20s] (1/3) lib a\n",
            at,
            &mut samples,
        );
        let later = at + time::Duration::seconds(2);
        parser.feed(
            concat!(
                "right> FAIL + LEAK [2s] (2/3) lib y\n",
                "right> Summary [3s] 2/3 tests run: 1 passed, 1 failed\n",
                "right> FAIL + LEAK [2s] (2/3) lib y\n",
                "left> TIMEOUT-PASS [5s] (2/2) lib b\n",
                "left> Summary [6s] 2 tests run: 2 passed\n",
            )
            .as_bytes(),
            later,
            &mut samples,
        );
        let suites = parser.finish();
        assert_eq!(suites.len(), 2);
        assert_eq!(suites[0].slowest.len(), 2);
        assert_eq!(suites[0].last.as_ref().unwrap().name, "lib y");
        assert_eq!(suites[0].last.as_ref().unwrap().alone_ms, None);
        assert_eq!(suites[1].slowest.len(), 2);
        assert_eq!(suites[1].slowest[0].name, "lib b");
        assert_eq!(suites[1].last.as_ref().unwrap().alone_ms, Some(2000));
        assert_eq!(samples["left"]["lib a"], Some(2000));
    }

    #[test]
    fn failed_tests_are_the_ones_whose_last_status_is_a_failure() {
        let mut failures = crate::nextest::parser::Failures::default();
        let log = concat!(
            "tested>         FAIL [   1.2s] (1/9) garimpo::serve shutdown::drains\n",
            "tested>         PASS [   1.2s] (2/9) garimpo::serve starts\n",
            "tested>    TRY 1 FAIL [   1.2s] (3/9) lib retried\n",
            "tested>    TRY 2 PASS [   1.2s] (3/9) lib retried\n",
            "tested>      TIMEOUT [  60.0s] (4/9) lib slow\n",
            "tested>      SIGTERM [   0.3s] (5/9) lib stopped by fail-fast\n",
            "tested>      SIGSEGV [   0.3s] (6/9) lib crashes\n",
            "tested>      Summary [  61.0s] 9 tests run: 4 passed, 5 failed\n",
            "tested>         FAIL [   1.2s] (1/9) garimpo::serve shutdown::drains\n",
            "FAIL [not a time] (1/9) lib other\n",
            "\x1b[31mFAIL\x1b[0m [ 2s] lib last",
        );
        for bytes in log.as_bytes().chunks(7) {
            failures.feed(bytes);
        }
        assert_eq!(
            failures.finish(),
            ["garimpo::serve shutdown::drains", "lib crashes", "lib last", "lib slow"]
        );
    }

    #[test]
    fn plain_retries_rank_the_slowest_attempt_once() {
        let mut parser = crate::nextest::parser::Parser::default();
        let mut samples = crate::nextest::Samples::new();
        parser.feed(
            concat!(
                "TRY 1 FAIL [5s] lib flaky\n",
                "PASS [3s] lib other\n",
                "TRY 2 PASS [2s] lib flaky\n",
                "Summary [9s] 2 tests run: 2 passed\n",
            )
            .as_bytes(),
            time::OffsetDateTime::UNIX_EPOCH,
            &mut samples,
        );
        let suites = parser.finish();
        assert_eq!(suites[0].slowest.len(), 2);
        assert_eq!(suites[0].slowest[0].ms, 5000);
        assert_eq!(suites[0].last.as_ref().unwrap().name, "lib flaky");
        assert_eq!(suites[0].last.as_ref().unwrap().alone_ms, None);
    }

    #[test]
    fn interleaved_unfinished_sources_share_the_suite_limit() {
        let mut parser = crate::nextest::parser::Parser::default();
        let mut samples = crate::nextest::Samples::new();
        for i in 0..super::SUITES * 2 {
            let line = format!("src-{i}> PASS [1s] (1/1) lib test\n");
            parser.feed(line.as_bytes(), time::OffsetDateTime::UNIX_EPOCH, &mut samples);
        }
        assert_eq!(parser.finish().len(), super::SUITES);
    }

    #[test]
    fn garimpos_cron_test_is_longest_and_holds_up_the_end() {
        let mut parser = crate::nextest::parser::Parser::default();
        let mut samples = crate::nextest::Samples::new();
        let at = time::OffsetDateTime::UNIX_EPOCH;
        let earlier = concat!(
            "garimpo-tested>         PASS [  53.287s] (1604/1605) features ",
            "admins::lifecycle::sign_ins_factors_passkeys_grants_and_deactivations_in_any_order_",
            "leave_admins_the_model_s\n",
        );
        let end = concat!(
            "garimpo-tested>         PASS [ 121.177s] (1605/1605) garimpo::process ",
            "admin::an_admin_the_cli_made_switches_a_cron_over_the_socket_and_the_leader_",
            "runs_it_while_on\n",
            "garimpo-tested>      Summary [ 140.806s] 1605 tests run: 1604 passed (1 slow), ",
            "1 failed, 2 skipped\n",
            "garimpo-tested>         FAIL [  31.949s] (1603/1605) garimpo::process ",
            "leader::a_restarted_worker_with_lost_jobs_leases_new_work_with_no_crons_rows\n",
        );
        for byte in earlier.as_bytes().chunks(1) {
            parser.feed(byte, at, &mut samples);
        }
        parser.feed(end.as_bytes(), at + time::Duration::seconds(85), &mut samples);
        let suites = parser.finish();
        assert_eq!(suites.len(), 1);
        let suite = &suites[0];
        assert_eq!(suite.test_count, 1605);
        assert_eq!(suite.total_ms, Some(140_806));
        assert_eq!(suite.slowest.len(), 2);
        assert_eq!(suite.slowest[0].ms, 121_177);
        assert_eq!(suite.slowest[1].ms, 53_287);
        let last = suite.last.as_ref().unwrap();
        assert_eq!(suite.slowest[0].name, last.name);
        assert!(last.name.ends_with("the_leader_runs_it_while_on"));
        assert_eq!(last.alone_ms, Some(85_000));
    }

    #[test]
    fn lunes_slowest_test_and_the_last_test_can_differ() {
        let mut parser = crate::nextest::parser::Parser::default();
        let mut samples = crate::nextest::Samples::new();
        let at = time::OffsetDateTime::UNIX_EPOCH;
        let earlier = concat!(
            "luned-tested>         PASS [  46.693s] (3425/3789) luned::daemon ",
            "git::pending_checks_are_asked_about_again_soon_and_stand_stale_where_gh_fails\n",
            "luned-tested>         PASS [   4.093s] (3788/3789) luned::daemon ",
            "worktrees::start_ship_harness_overrides_kept_harness_without_changing_it\n",
        );
        let end = concat!(
            "luned-tested>         PASS [  28.063s] (3789/3789) luned::daemon ",
            "prune::it_lists_what_is_merged_at_its_head_and_deletes_only_that_once_told_yes\n",
            "luned-tested>      Summary [ 100.453s] 3789 tests run: 3789 passed, 10 skipped\n",
        );
        parser.feed(earlier.as_bytes(), at, &mut samples);
        parser.feed(end.as_bytes(), at + time::Duration::milliseconds(11_590), &mut samples);
        let suites = parser.finish();
        assert_eq!(suites[0].total_ms, Some(100_453));
        assert_eq!(suites[0].slowest[0].ms, 46_693);
        assert!(suites[0].slowest[0].name.starts_with("luned::daemon git::"));
        let last = suites[0].last.as_ref().unwrap();
        assert_eq!(last.name, suites[0].slowest[1].name);
        assert_eq!(last.alone_ms, Some(11_590));
    }

    #[test]
    fn plain_output_and_numbered_output_from_two_invocations_keep_separate_totals() {
        let mut parser = crate::nextest::parser::Parser::default();
        let mut samples = crate::nextest::Samples::new();
        let at = time::OffsetDateTime::UNIX_EPOCH;
        parser.feed(b"PASS [9.321s] lib first\n", at, &mut samples);
        let end = at + time::Duration::seconds(7);
        parser.feed(
            b"PASS [3s] lib second\nSummary [10s] 2 tests run: 2 passed\n",
            end,
            &mut samples,
        );
        parser.feed(b"Nextest run ID another\nPASS [0.010s] (1/1) other only\n", end, &mut samples);
        parser.feed(b"Summary [0.1s] 1 test run: 1 passed\n", end, &mut samples);
        let suites = parser.finish();
        assert_eq!(suites.len(), 2);
        assert_eq!(suites[0].test_count, 2);
        assert_eq!(suites[0].total_ms, Some(10_000));
        assert_eq!(suites[0].last.as_ref().unwrap().alone_ms, Some(3000));
        assert_eq!(suites[1].test_count, 1);
        assert_eq!(suites[1].last.as_ref().unwrap().alone_ms, Some(10));
    }

    #[test]
    fn oversized_or_cut_lines_do_not_create_results_and_missing_times_stay_unknown() {
        let mut parser = crate::nextest::parser::Parser::default();
        let at = time::OffsetDateTime::UNIX_EPOCH;
        let mut samples = crate::nextest::Samples::new();
        parser.feed(&vec![b' '; 100_000], at, &mut samples);
        parser.feed(b"PASS [99s] (1/2) a fake\n\xff\n", at, &mut samples);
        parser.feed(b"PASS [NaNs] (1/2) a fake\nSLOW [>60s] (1/2) a fake\n", at, &mut samples);
        parser.feed(b"PASS [999999999999s] (1/2) a fake\n", at, &mut samples);
        parser.feed(b"\x1b[32;1mPASS\x1b[0m [2.314s] (1/2) a real\r\n", at, &mut samples);
        parser.feed(b"FAIL [1.002s] (2/2) a other\nPASS [88s] (1/2) a cut", at, &mut samples);
        let suites = parser.finish();
        assert_eq!(suites[0].slowest.len(), 2);
        assert_eq!(suites[0].slowest[0].name, "a real");
        assert_eq!(suites[0].total_ms, None);
        assert_eq!(suites[0].last.as_ref().unwrap().alone_ms, None);
    }
}
