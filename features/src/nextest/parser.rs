const LINE_BYTES: usize = 4096;
const NAME_BYTES: usize = 512;
const SLOWEST: usize = 10;
const SUITES: usize = 8;

#[derive(Default)]
pub(super) struct Parser {
    line: Vec<u8>,
    oversized: bool,
    after_summary: bool,
    suite: crate::nextest::Suite,
    previous: Option<(u32, Option<u32>, time::OffsetDateTime)>,
    unnumbered_last: Option<crate::nextest::FinalTest>,
    finished: Vec<crate::nextest::Suite>,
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

    fn close_suite(&mut self) {
        let suite = std::mem::take(&mut self.suite);
        if !suite.slowest.is_empty() {
            self.finished.push(suite);
        }
        self.previous = None;
        self.unnumbered_last = None;
    }

    pub(super) fn finish(mut self) -> Vec<crate::nextest::Suite> {
        self.close_suite();
        self.finished
    }

    fn observe(
        &mut self,
        line: &str,
        at: time::OffsetDateTime,
        samples: &mut crate::nextest::Samples,
    ) {
        let line = line
            .split_once("> ")
            .filter(|(prefix, _)| !prefix.chars().any(char::is_whitespace))
            .map_or(line, |(_, body)| body.trim_start());
        if line.starts_with("Nextest run ID ") {
            self.close_suite();
            self.after_summary = false;
            return;
        }
        if self.after_summary {
            return;
        }
        let Some((status, rest)) = line.split_once('[') else { return };
        let Some((seconds, rest)) = rest.split_once(']') else { return };
        let Some(ms) = milliseconds(seconds.trim()) else { return };
        let rest = rest.trim_start();
        let status = status.trim();
        if status == "Summary" {
            if let Some((count, rest)) = rest.split_once(' ')
                && (rest.starts_with("tests run:") || rest.starts_with("test run:"))
                && let Ok(count) = count.split('/').next().unwrap_or("").parse::<u32>()
            {
                if count == self.suite.test_count && self.unnumbered_last.is_some() {
                    self.suite.last = self.unnumbered_last.take();
                }
                self.suite.test_count = count;
                self.suite.total_ms = Some(ms);
                self.close_suite();
                self.after_summary = true;
            }
            return;
        }
        let status = if let Some(retry) = status.strip_prefix("TRY ") {
            let Some((tries, status)) = retry.split_once(' ') else { return };
            if tries.parse::<std::num::NonZeroU32>().is_err() {
                return;
            }
            status
        } else {
            status
        };
        if !matches!(
            status,
            "PASS" | "FAIL" | "LEAK" | "TIMEOUT" | "XFAIL" | "XPASS" | "EXEC FAIL" | "ABORT"
        ) && !status.starts_with("SIG")
        {
            return;
        }
        let (index, total, name) = if let Some(rest) = rest.strip_prefix('(') {
            let Some((progress, name)) = rest.split_once(") ") else { return };
            let Some((index, count)) = progress.split_once('/') else { return };
            let (Ok(index), Ok(count)) = (index.trim().parse::<u32>(), count.trim().parse::<u32>())
            else {
                return;
            };
            if index == 0 || index > count {
                return;
            }
            (index, Some(count), name.trim())
        } else {
            (self.suite.test_count.saturating_add(1), None, rest.trim())
        };
        if name.len() > NAME_BYTES
            || name.chars().any(char::is_control)
            || name.split_whitespace().nth(1).is_none()
        {
            return;
        }
        if let Some(sample) = samples.get_mut(name) {
            *sample = Some(sample.unwrap_or_default().max(ms));
        }
        let suite = &mut self.suite;
        suite.test_count = total.unwrap_or(index);
        if total.is_none_or(|count| index == count) {
            let alone_ms = if index == 1 {
                Some(ms)
            } else {
                self.previous.and_then(|(prev, prev_total, before)| {
                    if prev_total != total || prev != index - 1 || before >= at {
                        return None;
                    }
                    let gap = u32::try_from((at - before).whole_milliseconds()).ok()?;
                    Some(gap.min(ms))
                })
            };
            let last = crate::nextest::FinalTest { name: name.to_owned(), alone_ms };
            if total.is_some() {
                suite.last = Some(last);
            } else {
                self.unnumbered_last = Some(last);
            }
        }
        self.previous = Some((index, total, at));
        let rank = suite.slowest.partition_point(|test| test.ms >= ms);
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
