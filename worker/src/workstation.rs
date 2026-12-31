pub const AWAY_AFTER: std::time::Duration = std::time::Duration::from_mins(1);
const PAUSE_FILE_BYTES_MAX: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentBudget {
    NoJobs,
    Share(crate::options::BudgetConfig),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub away: crate::options::BudgetConfig,
    pub present: PresentBudget,
    pub thresholds: crate::pressure::Thresholds,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Lane {
    Build,
    Batch,
    CachedBuild,
    Eval,
}

impl Lane {
    const fn takes_budget(self) -> bool {
        match self {
            Self::Build | Self::Batch => true,
            Self::CachedBuild | Self::Eval => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobSize {
    pub memory_mib: u32,
    pub cores_millicores: u32,
}

impl JobSize {
    const fn fits_alone(self, budget: &crate::options::BudgetConfig) -> bool {
        self.memory_mib <= budget.memory_mib.get()
            && self.cores_millicores <= budget.cores_millicores.get()
    }
}

struct RunningJob {
    job_id: i64,
    lane: Lane,
    size: Option<JobSize>,
    started: tokio::time::Instant,
    cancel: crate::gate::GateCancelToken,
}

impl RunningJob {
    fn shed(&self, veto: &crate::gate::GateVeto) {
        tracing::warn!(
            job_id = self.job_id,
            ran_secs = self.started.elapsed().as_secs(),
            reason = %veto.reason,
            "shedding a job"
        );
        self.cancel.shed(veto.clone());
        assert!(self.cancel.is_cancelled());
    }
}

#[derive(Default)]
struct RunningJobsInner {
    next_key: u64,
    jobs: std::collections::BTreeMap<u64, RunningJob>,
}

#[derive(Clone, Default)]
pub struct RunningJobs(std::sync::Arc<std::sync::Mutex<RunningJobsInner>>);

pub struct RunningJobGuard {
    jobs: RunningJobs,
    key: u64,
    cancel: crate::gate::GateCancelToken,
}

impl RunningJobGuard {
    #[must_use]
    pub fn cancel_token(&self) -> crate::gate::GateCancelToken {
        self.cancel.clone()
    }
}

impl Drop for RunningJobGuard {
    fn drop(&mut self) {
        let removed = self.jobs.lock().jobs.remove(&self.key);
        assert!(removed.is_some(), "a running job is removed once, by its own guard");
    }
}

impl RunningJobs {
    fn lock(&self) -> std::sync::MutexGuard<'_, RunningJobsInner> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[must_use]
    pub fn register(
        &self,
        gate: &crate::gate::GateCancelToken,
        job_id: i64,
        lane: Lane,
        size: Option<JobSize>,
    ) -> RunningJobGuard {
        let cancel = gate.for_one_job();
        let mut inner = self.lock();
        let key = inner.next_key;
        inner.next_key += 1;
        let job = RunningJob {
            job_id,
            lane,
            size,
            started: tokio::time::Instant::now(),
            cancel: cancel.clone(),
        };
        assert!(inner.jobs.insert(key, job).is_none());
        drop(inner);
        RunningJobGuard { jobs: self.clone(), key, cancel }
    }

    #[must_use]
    pub fn is_stopping_one(&self) -> bool {
        self.lock().jobs.values().any(|job| job.cancel.is_cancelled())
    }

    #[must_use]
    pub fn stopped_for(&self, job_id: i64) -> Option<crate::gate::GateVeto> {
        self.lock()
            .jobs
            .values()
            .find(|job| job.job_id == job_id && job.cancel.is_cancelled())
            .and_then(|job| job.cancel.veto())
    }

    fn shed_cheapest(&self, veto: &crate::gate::GateVeto) -> bool {
        let inner = self.lock();
        let cheapest = inner
            .jobs
            .values()
            .filter(|job| !job.cancel.is_cancelled())
            .min_by_key(|job| (job.lane, std::cmp::Reverse(job.started)));
        let Some(job) = cheapest else {
            return false;
        };
        job.shed(veto);
        true
    }

    pub(crate) fn shed_one_at_a_time(&self, veto: &crate::gate::GateVeto) -> bool {
        !self.is_stopping_one() && self.shed_cheapest(veto)
    }

    fn shed_larger_than(
        &self,
        budget: &crate::options::BudgetConfig,
        veto: &crate::gate::GateVeto,
    ) {
        let inner = self.lock();
        inner
            .jobs
            .values()
            .filter(|job| job.lane.takes_budget() && !job.cancel.is_cancelled())
            .filter(|job| job.size.is_some_and(|size| !size.fits_alone(budget)))
            .for_each(|job| job.shed(veto));
    }

    fn shed_all(&self, veto: &crate::gate::GateVeto) {
        while self.shed_cheapest(veto) {}
    }

    fn exceeds(&self, budget: &crate::options::BudgetConfig) -> bool {
        let inner = self.lock();
        let counted: Vec<&RunningJob> = inner
            .jobs
            .values()
            .filter(|job| job.lane.takes_budget() && !job.cancel.is_cancelled())
            .collect();
        let sizes = || counted.iter().filter_map(|job| job.size);
        let memory_mib: u64 = sizes().map(|size| u64::from(size.memory_mib)).sum();
        let cores_millicores: u64 = sizes().map(|size| u64::from(size.cores_millicores)).sum();
        counted.len() > usize::from(budget.max_jobs.get())
            || memory_mib > u64::from(budget.memory_mib.get())
            || cores_millicores > u64::from(budget.cores_millicores.get())
    }

    fn shed_to_fit(&self, budget: &crate::options::BudgetConfig, veto: &crate::gate::GateVeto) {
        self.shed_larger_than(budget, veto);
        while self.exceeds(budget) {
            assert!(self.shed_cheapest(veto), "an exceeded budget has a job to shed");
        }
        assert!(!self.exceeds(budget));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    Away,
    Present,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Decision {
    presence: Presence,
    hold: Option<crate::gate::GateVeto>,
    shed_one: Option<crate::gate::GateVeto>,
}

struct Decider {
    config: Config,
    presence: Presence,
    away_since: Option<tokio::time::Instant>,
    pressure: crate::pressure::Watch,
}

impl Decider {
    fn new(config: Config) -> Self {
        let pressure = crate::pressure::Watch::new(config.thresholds.clone());
        Self { config, presence: Presence::Present, away_since: None, pressure }
    }

    fn see_owner(&mut self, now: tokio::time::Instant, owner_active: Option<bool>) {
        if owner_active != Some(false) {
            self.away_since = None;
            self.presence = Presence::Present;
            return;
        }
        let since = *self.away_since.get_or_insert(now);
        if now.saturating_duration_since(since) >= AWAY_AFTER {
            self.presence = Presence::Away;
        }
    }

    fn step(
        &mut self,
        now: tokio::time::Instant,
        owner_active: Option<bool>,
        readings: &crate::pressure::Readings,
        is_stopping_one: bool,
    ) -> Decision {
        self.see_owner(now, owner_active);
        let shed_one = self.pressure.see(now, readings, is_stopping_one);
        let suspended = (self.presence == Presence::Present
            && self.config.present == PresentBudget::NoJobs)
            .then(|| crate::gate::GateVeto {
                kind: crate::proto::WorkerGateKind::Idle,
                reason: "its owner is using this machine and leaves CI no budget".to_owned(),
            });
        let hold = suspended.or_else(|| self.pressure.hold());
        Decision { presence: self.presence, hold, shed_one }
    }
}

pub struct Workstation {
    config: Config,
    decider: std::sync::Mutex<Decider>,
}

fn report_budget(budget: &crate::options::BudgetConfig) -> crate::proto::WorkerBudget {
    crate::proto::WorkerBudget {
        cores_millicores: budget.cores_millicores.get(),
        memory_mib: budget.memory_mib.get(),
        max_jobs: Some(u32::from(budget.max_jobs.get())),
        memory_floor_mib: Some(budget.memory_floor_mib.get()),
    }
}

impl Workstation {
    #[must_use]
    pub fn new(config: Config) -> Self {
        let decider = std::sync::Mutex::new(Decider::new(config.clone()));
        Self { config, decider }
    }

    #[must_use]
    pub fn presence(&self) -> Presence {
        self.decider.lock().unwrap_or_else(std::sync::PoisonError::into_inner).presence
    }

    #[must_use]
    pub fn budget_report(&self) -> crate::proto::OwnerBudgetReport {
        let away = report_budget(&self.config.away);
        let applies = match (self.presence(), &self.config.present) {
            (Presence::Away, _) => crate::proto::owner_budget_report::Applies::Away(away),
            (Presence::Present, PresentBudget::Share(present)) => {
                crate::proto::owner_budget_report::Applies::Present(report_budget(present))
            },
            (Presence::Present, PresentBudget::NoJobs) => {
                crate::proto::owner_budget_report::Applies::Suspended(away)
            },
        };
        crate::proto::OwnerBudgetReport { applies: Some(applies) }
    }

    fn apply(
        &self,
        now: tokio::time::Instant,
        owner_active: Option<bool>,
        readings: &crate::pressure::Readings,
        gate: &crate::gate::GateController,
        jobs: &RunningJobs,
    ) -> bool {
        let is_stopping_one = jobs.is_stopping_one();
        let (before, decision) = {
            let mut decider =
                self.decider.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let before = decider.presence;
            (before, decider.step(now, owner_active, readings, is_stopping_one))
        };
        if before != decision.presence {
            tracing::info!(presence = ?decision.presence, "the owner's presence changed");
        }
        let hold_changed = crate::pressure::apply_hold(gate, decision.hold);
        if decision.presence == Presence::Present {
            let kind = crate::proto::WorkerGateKind::Idle;
            match &self.config.present {
                PresentBudget::NoJobs => {
                    let reason = "its owner came back and leaves CI no budget".to_owned();
                    jobs.shed_all(&crate::gate::GateVeto { kind, reason });
                },
                PresentBudget::Share(budget) => {
                    let reason = "its owner came back, and this job did not fit their budget";
                    let reason = reason.to_owned();
                    jobs.shed_to_fit(budget, &crate::gate::GateVeto { kind, reason });
                },
            }
        }
        if let Some(veto) = &decision.shed_one {
            jobs.shed_one_at_a_time(veto);
        }
        hold_changed || before != decision.presence
    }

    pub async fn check(
        &self,
        headroom: &crate::headroom::HeadroomSampler,
        state_dir: &std::path::Path,
        gate: &crate::gate::GateController,
        jobs: &RunningJobs,
    ) -> bool {
        let (owner_active, readings) =
            tokio::join!(headroom.owner_active(), headroom.pressure(state_dir));
        self.apply(tokio::time::Instant::now(), owner_active, &readings, gate, jobs)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PauseFile {
    Absent,
    UntilResumed,
    Until(u64),
}

fn parse_pause_file(text: &str) -> PauseFile {
    text.trim().parse::<u64>().map_or(PauseFile::UntilResumed, PauseFile::Until)
}

fn read_pause_file(path: &std::path::Path) -> PauseFile {
    use std::io::Read as _;
    match std::fs::File::open(path) {
        Ok(file) => {
            let limit = u64::try_from(PAUSE_FILE_BYTES_MAX)
                .unwrap_or_else(|_| unreachable!("PAUSE_FILE_BYTES_MAX fits in u64"));
            let mut text = String::new();
            match file.take(limit).read_to_string(&mut text) {
                Ok(_) => parse_pause_file(&text),
                Err(_) => PauseFile::UntilResumed,
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => PauseFile::Absent,
        Err(_) => PauseFile::UntilResumed,
    }
}

fn pause_veto(pause: PauseFile, now_unix_secs: u64) -> Option<crate::gate::GateVeto> {
    let reason = match pause {
        PauseFile::Absent => return None,
        PauseFile::UntilResumed => "paused by its owner until they resume it".to_owned(),
        PauseFile::Until(until) if until <= now_unix_secs => return None,
        PauseFile::Until(until) => {
            let at = i64::try_from(until)
                .ok()
                .and_then(|secs| time::OffsetDateTime::from_unix_timestamp(secs).ok());
            match at {
                Some(at) => format!(
                    "paused by its owner until {} {:02}:{:02} UTC",
                    at.date(),
                    at.hour(),
                    at.minute()
                ),
                None => "paused by its owner until they resume it".to_owned(),
            }
        },
    };
    Some(crate::gate::GateVeto { kind: crate::proto::WorkerGateKind::Inhibit, reason })
}

#[expect(
    clippy::disallowed_methods,
    reason = "the owner's pause ends at a time of this machine's clock, outside any transaction"
)]
pub fn check_pause(path: &std::path::Path, gate: &crate::gate::GateController) -> bool {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let veto = pause_veto(read_pause_file(path), now);
    let changed = gate.set_pause(veto.clone());
    if changed {
        if let Some(veto) = veto {
            tracing::warn!(reason = %veto.reason, "stopping every job");
        } else {
            tracing::info!("the owner's pause ended");
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    const MIB_FREE: u32 = 32_768;

    fn budget(cores: u32, memory_mib: u32, max_jobs: u16) -> crate::options::BudgetConfig {
        crate::options::BudgetConfig {
            cores_millicores: std::num::NonZeroU32::new(cores * 1_000).unwrap(),
            memory_mib: std::num::NonZeroU32::new(memory_mib).unwrap(),
            max_jobs: std::num::NonZeroU16::new(max_jobs).unwrap(),
            memory_floor_mib: std::num::NonZeroU32::new(2_048).unwrap(),
        }
    }

    fn config(present: crate::workstation::PresentBudget) -> crate::workstation::Config {
        crate::workstation::Config {
            away: budget(24, 40_960, 8),
            present,
            thresholds: crate::pressure::Thresholds::default(),
        }
    }

    const fn size(cores: u32, memory_mib: u32) -> crate::workstation::JobSize {
        crate::workstation::JobSize { memory_mib, cores_millicores: cores * 1_000 }
    }

    struct Machine {
        workstation: crate::workstation::Workstation,
        gate: crate::gate::GateController,
        jobs: crate::workstation::RunningJobs,
        now: tokio::time::Instant,
    }

    impl Machine {
        fn new(present: crate::workstation::PresentBudget) -> Self {
            Self {
                workstation: crate::workstation::Workstation::new(config(present)),
                gate: crate::gate::GateController::new(None),
                jobs: crate::workstation::RunningJobs::default(),
                now: tokio::time::Instant::now(),
            }
        }

        fn run(
            &self,
            job_id: i64,
            size: crate::workstation::JobSize,
        ) -> crate::workstation::RunningJobGuard {
            let lane = crate::workstation::Lane::Build;
            self.jobs.register(&self.gate.job_cancel_token(), job_id, lane, Some(size))
        }

        fn run_with_unknown_size(&self, job_id: i64) -> crate::workstation::RunningJobGuard {
            let lane = crate::workstation::Lane::Build;
            self.jobs.register(&self.gate.job_cancel_token(), job_id, lane, None)
        }

        fn check(
            &mut self,
            owner_active: Option<bool>,
            readings: &[(crate::pressure::Signal, u32)],
        ) -> bool {
            self.now += crate::pressure::CHECK_EVERY;
            let readings = readings.iter().map(|&(signal, value)| (signal, value.into())).collect();
            self.see(owner_active, &readings)
        }

        fn see(&self, owner_active: Option<bool>, readings: &crate::pressure::Readings) -> bool {
            self.workstation.apply(self.now, owner_active, readings, &self.gate, &self.jobs)
        }

        fn leave(&mut self) {
            for _ in 0..=12 {
                self.check(Some(false), &[(crate::pressure::Signal::MemoryAvailable, MIB_FREE)]);
            }
            assert_eq!(self.workstation.presence(), crate::workstation::Presence::Away);
        }

        fn hold_kind(&self) -> Option<crate::proto::WorkerGateKind> {
            self.gate.current_veto().map(|veto| veto.kind)
        }

        fn reason(&self) -> String {
            self.gate.current_veto().unwrap().reason
        }
    }

    fn is_shed(job: &crate::workstation::RunningJobGuard) -> bool {
        job.cancel_token().is_shed()
    }

    #[tokio::test(start_paused = true)]
    async fn the_owner_counts_as_present_until_away_for_a_minute_and_returns_at_once() {
        let share = crate::workstation::PresentBudget::Share(budget(4, 8_192, 2));
        let mut machine = Machine::new(share);
        assert_eq!(machine.workstation.presence(), crate::workstation::Presence::Present);
        for _ in 0..12 {
            machine.check(Some(false), &[]);
            assert_eq!(machine.workstation.presence(), crate::workstation::Presence::Present);
        }
        assert!(machine.check(Some(false), &[]), "the change asks for a heartbeat");
        assert_eq!(machine.workstation.presence(), crate::workstation::Presence::Away);
        assert!(machine.check(None, &[]), "an unknown owner counts as present");
        assert_eq!(machine.workstation.presence(), crate::workstation::Presence::Present);
        machine.check(Some(false), &[]);
        assert_eq!(machine.workstation.presence(), crate::workstation::Presence::Present);
    }

    #[tokio::test(start_paused = true)]
    async fn a_returning_owner_keeps_the_jobs_that_fit_the_present_budget() {
        let share = crate::workstation::PresentBudget::Share(budget(4, 8_192, 2));
        let mut machine = Machine::new(share);
        machine.leave();
        let oldest = machine.run(1, size(2, 4_096));
        tokio::time::advance(std::time::Duration::from_mins(5)).await;
        let middle = machine.run(2, size(2, 4_096));
        tokio::time::advance(std::time::Duration::from_mins(5)).await;
        let newest = machine.run(3, size(8, 16_384));
        machine.check(Some(true), &[]);
        assert!(is_shed(&newest));
        assert!(!is_shed(&middle));
        assert!(!is_shed(&oldest));
        assert_eq!(machine.hold_kind(), None, "new jobs still fit the present budget");
        drop((oldest, middle, newest));
    }

    #[tokio::test(start_paused = true)]
    async fn a_returning_owner_keeps_a_new_job_that_fits_beside_an_old_one_that_never_can() {
        let share = crate::workstation::PresentBudget::Share(budget(4, 8_192, 2));
        let mut machine = Machine::new(share);
        machine.leave();
        let too_big = machine.run(1, size(8, 4_096));
        tokio::time::advance(std::time::Duration::from_mins(5)).await;
        let fits = machine.run(2, size(2, 4_096));
        machine.check(Some(true), &[]);
        assert!(is_shed(&too_big));
        assert!(!is_shed(&fits));
    }

    #[tokio::test(start_paused = true)]
    async fn a_batch_job_counts_against_the_budget_and_goes_back_when_it_does_not_fit() {
        let share = crate::workstation::PresentBudget::Share(budget(4, 8_192, 2));
        let mut machine = Machine::new(share);
        machine.leave();
        let batch = |machine: &Machine, id, size| {
            machine.jobs.register(
                &machine.gate.job_cancel_token(),
                id,
                crate::workstation::Lane::Batch,
                Some(size),
            )
        };
        let fits = batch(&machine, 1, size(2, 4_096));
        let too_big = batch(&machine, 2, size(8, 4_096));
        machine.check(Some(true), &[]);
        assert!(!is_shed(&fits) && is_shed(&too_big));
        assert_eq!(machine.jobs.stopped_for(1), None);
        assert!(machine.jobs.stopped_for(2).is_some());
        drop(too_big);

        let build = machine.run(3, size(4, 4_096));
        machine.check(Some(true), &[]);
        assert!(is_shed(&build) && !is_shed(&fits));
    }

    #[tokio::test(start_paused = true)]
    async fn a_present_budget_of_zero_sends_every_job_back() {
        let mut machine = Machine::new(crate::workstation::PresentBudget::NoJobs);
        machine.leave();
        assert_eq!(machine.hold_kind(), None);
        let build = machine.run(1, size(2, 4_096));
        let evaluation = machine.jobs.register(
            &machine.gate.job_cancel_token(),
            2,
            crate::workstation::Lane::Eval,
            None,
        );
        machine.check(Some(true), &[]);
        assert!(is_shed(&build) && is_shed(&evaluation));
        assert_eq!(machine.hold_kind(), Some(crate::proto::WorkerGateKind::Idle));
        let report = machine.workstation.budget_report().applies.unwrap();
        assert!(matches!(report, crate::proto::owner_budget_report::Applies::Suspended(_)));
    }

    #[tokio::test(start_paused = true)]
    async fn pressure_holds_first_then_sheds_one_job_at_a_time() {
        let mut machine = Machine::new(crate::workstation::PresentBudget::NoJobs);
        machine.leave();
        let older = machine.run(1, size(2, 4_096));
        tokio::time::advance(std::time::Duration::from_mins(5)).await;
        let newer = machine.run(2, size(2, 4_096));
        machine.check(Some(false), &[(crate::pressure::Signal::MemoryAvailable, 4_095)]);
        assert_eq!(machine.hold_kind(), Some(crate::proto::WorkerGateKind::Memory));
        assert!(!is_shed(&newer), "the first step only takes no new job");
        let low = [(crate::pressure::Signal::MemoryAvailable, 2_047)];
        machine.check(Some(false), &low);
        assert!(!is_shed(&newer), "one bad reading sheds nothing");
        machine.check(Some(false), &low);
        assert!(is_shed(&newer));
        assert!(!is_shed(&older));
        for _ in 0..10 {
            machine.check(Some(false), &low);
        }
        assert!(!is_shed(&older), "the next step waits for the shed job to end");
        drop(newer);
        machine.check(Some(false), &low);
        assert!(is_shed(&older));
    }

    #[tokio::test(start_paused = true)]
    async fn a_second_job_is_shed_only_after_the_first_one_had_time_to_help() {
        let mut machine = Machine::new(crate::workstation::PresentBudget::NoJobs);
        machine.leave();
        let older = machine.run_with_unknown_size(1);
        tokio::time::advance(std::time::Duration::from_secs(1)).await;
        let newer = machine.run_with_unknown_size(2);
        let low = [(crate::pressure::Signal::CpuStall, 80)];
        machine.check(Some(false), &low);
        machine.check(Some(false), &low);
        assert!(is_shed(&newer));
        drop(newer);
        for _ in 0..3 {
            machine.check(Some(false), &low);
            assert!(!is_shed(&older));
        }
        machine.check(Some(false), &low);
        assert!(is_shed(&older));
    }

    #[tokio::test(start_paused = true)]
    async fn a_hold_ends_after_a_minute_below_the_clear_line() {
        let mut machine = Machine::new(crate::workstation::PresentBudget::NoJobs);
        machine.leave();
        machine.check(Some(false), &[(crate::pressure::Signal::CpuStall, 50)]);
        assert_eq!(machine.hold_kind(), Some(crate::proto::WorkerGateKind::Pressure));
        for _ in 0..20 {
            machine.check(Some(false), &[(crate::pressure::Signal::CpuStall, 40)]);
        }
        assert!(machine.gate.is_vetoed(), "just below the hold line is not clear");
        for _ in 0..12 {
            machine.check(Some(false), &[(crate::pressure::Signal::CpuStall, 39)]);
        }
        assert_eq!(
            machine.reason(),
            "programs waited for the CPU 39% of 10 s, limit 50%, jobs again after 60 s below 40%"
        );
        machine.check(Some(false), &[(crate::pressure::Signal::CpuStall, 39)]);
        assert!(!machine.gate.is_vetoed());
    }

    #[tokio::test(start_paused = true)]
    async fn a_disk_hold_shows_the_disk_as_it_is_and_ends_at_the_first_check_with_space() {
        let mut machine = Machine::new(crate::workstation::PresentBudget::NoJobs);
        machine.leave();
        let mut see_disk = |used_mib: u64, available_mib: u64| {
            let mib = 1024 * 1024;
            let filesystem =
                crate::nix_gc::DiskUsage::from_counts(used_mib * mib, available_mib * mib);
            let state_dir = std::path::Path::new("/var/lib/garimpo-worker");
            let disk = crate::headroom::fuller_disk(state_dir, |_| Ok(filesystem)).unwrap();
            let readings = [
                (crate::pressure::Signal::DiskUsed, disk),
                (crate::pressure::Signal::CpuStall, 49.into()),
            ];
            machine.now += crate::pressure::CHECK_EVERY;
            let asks_for_heartbeat = machine.see(Some(false), &readings.into());
            (asks_for_heartbeat, machine.gate.current_veto().map(|veto| veto.reason))
        };
        let held = |reason: &str| Some(reason.to_owned());
        assert_eq!(
            see_disk(752_000, 154_521),
            (true, held("disk 83% full, limit 80% (/nix/store)"))
        );
        assert_eq!(
            see_disk(730_000, 176_521),
            (false, held("disk 81% full, limit 80% (/nix/store)"))
        );
        assert_eq!(
            see_disk(707_000, 199_521),
            (false, held("disk 78% full, limit 80%, jobs again below 78% (/nix/store)"))
        );
        assert_eq!(see_disk(589_000, 317_521), (true, None), "65% full, as df says");
        let wake = tokio::sync::Notify::new();
        assert!(machine.gate.check_before_lease(&wake).await);
    }

    #[tokio::test(start_paused = true)]
    async fn a_signal_near_its_limit_does_not_prolong_the_hold_of_another() {
        let mut machine = Machine::new(crate::workstation::PresentBudget::NoJobs);
        machine.leave();
        let cpu_and_disk = |cpu, disk| {
            [(crate::pressure::Signal::CpuStall, cpu), (crate::pressure::Signal::DiskUsed, disk)]
        };
        machine.check(Some(false), &cpu_and_disk(50, 79));
        for _ in 0..12 {
            machine.check(Some(false), &cpu_and_disk(0, 79));
            assert_eq!(machine.hold_kind(), Some(crate::proto::WorkerGateKind::Pressure));
        }
        machine.check(Some(false), &cpu_and_disk(0, 79));
        assert_eq!(machine.hold_kind(), None);

        machine.check(Some(false), &cpu_and_disk(50, 80));
        assert_eq!(machine.hold_kind(), Some(crate::proto::WorkerGateKind::Disk));
        machine.check(Some(false), &cpu_and_disk(0, 77));
        assert_eq!(machine.hold_kind(), Some(crate::proto::WorkerGateKind::Pressure));
    }

    #[tokio::test(start_paused = true)]
    async fn a_hold_whose_signal_cannot_be_read_any_more_ends_after_a_minute() {
        let mut machine = Machine::new(crate::workstation::PresentBudget::NoJobs);
        machine.leave();
        machine.check(Some(false), &[(crate::pressure::Signal::DiskUsed, 83)]);
        for _ in 0..12 {
            machine.check(Some(false), &[]);
            assert_eq!(machine.reason(), "disk 83% full, limit 80%");
        }
        machine.check(Some(false), &[]);
        assert_eq!(machine.hold_kind(), None);
    }

    #[test]
    fn a_pause_lasts_until_it_is_resumed_or_its_time_is_over() {
        let veto = |text: &str, now| {
            crate::workstation::pause_veto(crate::workstation::parse_pause_file(text), now)
        };
        assert_eq!(veto("1000\n", 1_000), None);
        let timed = veto("3660\n", 1_000).unwrap();
        assert_eq!(timed.kind, crate::proto::WorkerGateKind::Inhibit);
        assert_eq!(timed.reason, "paused by its owner until 1970-01-01 01:01 UTC");
        for forever in ["", "\n", "tomorrow"] {
            let reason = veto(forever, u64::MAX).unwrap().reason;
            assert_eq!(reason, "paused by its owner until they resume it");
        }
        assert_eq!(crate::workstation::pause_veto(crate::workstation::PauseFile::Absent, 0), None);
    }
}
