pub const LOG_BYTES_MAX: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    AnotherJob,
    NotWaiting,
    Draining,
}

impl std::fmt::Display for StopReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::AnotherJob => "another deploy was ready",
            Self::NotWaiting => "its step no longer waited for this worker",
            Self::Draining => "garimpo asked this worker to drain",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Passed(String),
    Failed(String),
    Stopped(String),
}

#[derive(Debug, Default)]
pub struct Log {
    pieces: std::collections::VecDeque<(crate::upload::Stream, Vec<u8>, std::time::SystemTime)>,
    bytes: usize,
    dropped_bytes: u64,
}

impl Log {
    fn push(
        &mut self,
        stream: crate::upload::Stream,
        piece: Vec<u8>,
        received_at: std::time::SystemTime,
    ) {
        self.bytes += piece.len();
        self.pieces.push_back((stream, piece, received_at));
        while self.bytes > LOG_BYTES_MAX {
            let Some((_, oldest, _)) = self.pieces.pop_front() else {
                unreachable!("a log with bytes has a piece");
            };
            self.bytes -= oldest.len();
            self.dropped_bytes +=
                u64::try_from(oldest.len()).unwrap_or_else(|_| unreachable!("lengths fit in u64"));
        }
        assert!(self.bytes <= LOG_BYTES_MAX);
    }

    pub async fn keep(mut receiver: crate::upload::Receiver) -> Self {
        let mut log = Self::default();
        while let Some((stream, piece, received_at)) = receiver.recv().await {
            log.push(stream, piece, received_at);
        }
        log
    }
}

#[derive(Debug)]
pub struct Report {
    pub outcome: Outcome,
    pub ran: std::time::Duration,
    pub log: Log,
}

impl Report {
    const fn is_final(&self) -> bool {
        match self.outcome {
            Outcome::Passed(_) | Outcome::Failed(_) => true,
            Outcome::Stopped(_) => false,
        }
    }

    pub async fn write_to(self, logs: &crate::upload::Sender) {
        let Self { outcome, ran, log } = self;
        if log.dropped_bytes > 0 {
            logs.system(&format!(
                "the first {} bytes of the prepare command's output are left out",
                log.dropped_bytes
            ))
            .await;
        }
        for (stream, piece, received_at) in log.pieces {
            logs.send_at(stream, piece, received_at).await;
        }
        let ran = crate::job::elapsed_text(ran);
        logs.system(&match outcome {
            Outcome::Passed(summary) => {
                format!("this step's prepare command passed after {ran}: {summary}")
            },
            Outcome::Failed(reason) => format!(
                "this step's prepare command failed after {ran}, so the step builds everything \
                 itself: {reason}"
            ),
            Outcome::Stopped(reason) => format!(
                "this step's prepare command was stopped after {ran}, so the step builds the rest \
                 itself: {reason}"
            ),
        })
        .await;
    }
}

#[derive(Debug)]
struct Running {
    job_id: i64,
    stop: tokio_util::sync::CancellationToken,
    stopped_for: Option<StopReason>,
    ended: tokio_util::sync::CancellationToken,
}

impl Running {
    fn stop_for(&mut self, reason: StopReason) {
        self.stopped_for.get_or_insert(reason);
        self.stop.cancel();
    }
}

#[derive(Debug, Default)]
struct State {
    jobs: u32,
    running: Option<Running>,
    reports: std::collections::BTreeMap<i64, Report>,
}

#[derive(Debug, Clone, Default)]
pub struct Prepares(std::sync::Arc<std::sync::Mutex<State>>);

impl Prepares {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[must_use]
    pub fn is_running(&self) -> bool {
        self.lock().running.is_some()
    }

    pub fn stop(&self, reason: StopReason) {
        if let Some(running) = &mut self.lock().running {
            running.stop_for(reason);
        }
    }

    #[must_use]
    pub fn choose(&self, waiting: &[i64]) -> Option<Preparation> {
        let mut state = self.lock();
        if state.jobs > 0 {
            return None;
        }
        state.reports.retain(|job_id, _| waiting.contains(job_id));
        if let Some(running) = &mut state.running {
            if !waiting.contains(&running.job_id) {
                running.stop_for(StopReason::NotWaiting);
            }
            return None;
        }
        let job_id = waiting
            .iter()
            .copied()
            .find(|job_id| !state.reports.get(job_id).is_some_and(Report::is_final))?;
        let stop = tokio_util::sync::CancellationToken::new();
        state.running = Some(Running {
            job_id,
            stop: stop.clone(),
            stopped_for: None,
            ended: tokio_util::sync::CancellationToken::new(),
        });
        drop(state);
        Some(Preparation { prepares: self.clone(), job_id, stop, report: None })
    }

    #[must_use]
    pub fn begin_job(&self, job_id: i64) -> ActiveJob {
        let mut state = self.lock();
        state.jobs += 1;
        if let Some(running) = &mut state.running
            && running.job_id != job_id
        {
            running.stop_for(StopReason::AnotherJob);
        }
        drop(state);
        ActiveJob { prepares: self.clone(), job_id }
    }

    pub async fn ended(&self) {
        while let Some(ended) = self.running_until() {
            ended.cancelled().await;
        }
    }

    fn running_until(&self) -> Option<tokio_util::sync::CancellationToken> {
        self.lock().running.as_ref().map(|running| running.ended.clone())
    }
}

#[derive(Debug)]
pub struct Preparation {
    prepares: Prepares,
    job_id: i64,
    stop: tokio_util::sync::CancellationToken,
    report: Option<Report>,
}

impl Preparation {
    #[must_use]
    pub const fn job_id(&self) -> i64 {
        self.job_id
    }

    #[must_use]
    pub fn stop_token(&self) -> tokio_util::sync::CancellationToken {
        self.stop.clone()
    }

    #[must_use]
    pub fn stopped_for(&self) -> Option<StopReason> {
        self.prepares.lock().running.as_ref().and_then(|running| running.stopped_for)
    }

    pub fn finish(mut self, report: Report) {
        self.report = Some(report);
    }
}

impl Drop for Preparation {
    fn drop(&mut self) {
        let mut state = self.prepares.lock();
        let Some(running) = state.running.take() else {
            unreachable!("a prepare command runs until its own guard ends it");
        };
        assert_eq!(running.job_id, self.job_id);
        if let Some(report) = self.report.take() {
            state.reports.insert(self.job_id, report);
        }
        drop(state);
        running.ended.cancel();
    }
}

#[derive(Debug)]
pub struct ActiveJob {
    prepares: Prepares,
    job_id: i64,
}

impl ActiveJob {
    #[must_use]
    pub fn must_wait(&self) -> bool {
        self.prepares.is_running()
    }

    pub async fn report(&self) -> Option<Report> {
        self.prepares.ended().await;
        self.prepares.lock().reports.remove(&self.job_id)
    }
}

impl Drop for ActiveJob {
    fn drop(&mut self) {
        let mut state = self.prepares.lock();
        assert!(state.jobs > 0, "a job ends once");
        state.jobs -= 1;
    }
}

#[cfg(test)]
mod tests {
    const SOON: std::time::Duration = std::time::Duration::from_millis(50);

    fn report(outcome: crate::prepare::Outcome) -> crate::prepare::Report {
        crate::prepare::Report {
            outcome,
            ran: std::time::Duration::from_secs(62),
            log: crate::prepare::Log::default(),
        }
    }

    fn passed() -> crate::prepare::Report {
        report(crate::prepare::Outcome::Passed("built".to_owned()))
    }

    fn stopped() -> crate::prepare::Report {
        report(crate::prepare::Outcome::Stopped("why".to_owned()))
    }

    #[test]
    fn prepares_each_waiting_step_once_and_one_at_a_time() {
        let prepares = crate::prepare::Prepares::default();
        assert!(prepares.choose(&[]).is_none());
        let first = prepares.choose(&[4, 7]).unwrap();
        assert_eq!(first.job_id(), 4);
        assert!(prepares.is_running());
        assert!(prepares.choose(&[4, 7]).is_none());
        assert!(!first.stop_token().is_cancelled());
        first.finish(passed());

        let second = prepares.choose(&[4, 7]).unwrap();
        assert_eq!(second.job_id(), 7);
        second.finish(report(crate::prepare::Outcome::Failed("exited with code 1".to_owned())));
        assert!(!prepares.is_running());
        assert!(prepares.choose(&[4, 7]).is_none());
        assert_eq!(prepares.choose(&[4, 7, 9]).unwrap().job_id(), 9);
    }

    #[test]
    fn stops_a_prepare_command_whose_step_no_longer_waits() {
        let prepares = crate::prepare::Prepares::default();
        let old = prepares.choose(&[4, 7]).unwrap();
        assert!(prepares.choose(&[7]).is_none(), "the old one still runs");
        assert!(old.stop_token().is_cancelled());
        assert_eq!(old.stopped_for(), Some(crate::prepare::StopReason::NotWaiting));
        old.finish(stopped());
        assert_eq!(prepares.choose(&[7]).unwrap().job_id(), 7);
    }

    #[tokio::test]
    async fn a_deploy_stops_the_prepare_command_of_another_step_which_runs_again_later() {
        let prepares = crate::prepare::Prepares::default();
        let later = prepares.choose(&[7]).unwrap();
        let deploy = prepares.begin_job(4);
        assert!(later.stop_token().is_cancelled());
        assert_eq!(later.stopped_for(), Some(crate::prepare::StopReason::AnotherJob));
        assert!(deploy.must_wait());
        assert!(tokio::time::timeout(SOON, deploy.report()).await.is_err());
        later.finish(stopped());
        assert!(!deploy.must_wait());
        assert!(deploy.report().await.is_none());

        assert!(prepares.choose(&[7]).is_none(), "nothing runs beside the deploy");
        drop(deploy);
        assert_eq!(prepares.choose(&[7]).unwrap().job_id(), 7);
    }

    #[tokio::test]
    async fn a_deploy_waits_for_its_own_prepare_command_and_takes_its_report() {
        let prepares = crate::prepare::Prepares::default();
        let own = prepares.choose(&[4]).unwrap();
        let deploy = prepares.begin_job(4);
        assert!(prepares.choose(&[]).is_none());
        assert!(!own.stop_token().is_cancelled(), "a leased step no longer waits");
        assert!(tokio::time::timeout(SOON, deploy.report()).await.is_err());
        own.finish(passed());
        let taken = deploy.report().await.unwrap();
        assert_eq!(taken.outcome, crate::prepare::Outcome::Passed("built".to_owned()));
        assert!(deploy.report().await.is_none());
    }

    #[tokio::test]
    async fn a_prepare_command_that_panics_frees_the_worker() {
        let prepares = crate::prepare::Prepares::default();
        let own = prepares.choose(&[4]).unwrap();
        let deploy = prepares.begin_job(4);
        let task = tokio::spawn(async move {
            let _own = own;
            panic!("expected by this test");
        });
        assert!(task.await.unwrap_err().is_panic());
        assert!(deploy.report().await.is_none());
    }

    #[tokio::test]
    async fn a_report_ends_with_the_outcome_and_keeps_the_last_output() {
        let mut long = crate::prepare::Log::default();
        let at = std::time::SystemTime::UNIX_EPOCH;
        let piece = 1024;
        for index in 0..=crate::prepare::LOG_BYTES_MAX / piece {
            let byte = if index == 0 { b'a' } else { b'b' };
            long.push(crate::upload::Stream::Stderr, vec![byte; piece], at);
        }
        for (outcome, expected) in [
            (
                crate::prepare::Outcome::Passed("`nix build` passed in 1.0s.".to_owned()),
                "this step's prepare command passed after 1m 02s: `nix build` passed in 1.0s.",
            ),
            (
                crate::prepare::Outcome::Failed("`nix build` exited with code 1.".to_owned()),
                "this step's prepare command failed after 1m 02s, so the step builds everything \
                 itself: `nix build` exited with code 1.",
            ),
            (
                crate::prepare::Outcome::Stopped("another deploy was ready".to_owned()),
                "this step's prepare command was stopped after 1m 02s, so the step builds the rest \
                 itself: another deploy was ready",
            ),
        ] {
            let mut ended = report(outcome);
            ended.log = std::mem::take(&mut long);
            let truncated = ended.log.dropped_bytes > 0;
            let (logs, receiver) = crate::upload::channel();
            let keep = tokio::spawn(crate::prepare::Log::keep(receiver));
            ended.write_to(&logs).await;
            drop(logs);
            let mut pieces = keep.await.unwrap().pieces;
            let (stream, last, _) = pieces.pop_back().unwrap();
            assert_eq!(stream, crate::upload::Stream::System);
            assert_eq!(String::from_utf8(last).unwrap(), format!("[garimpo-worker] {expected}\n"));
            if truncated {
                assert!(pieces.iter().all(|(_, piece, _)| !piece.starts_with(b"a")));
                assert_eq!(pieces.back().unwrap().2, at);
            } else {
                assert!(pieces.is_empty());
            }
        }
    }
}
