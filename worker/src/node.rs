pub const LEASE_MARGIN_MIB: u32 = 2_048;

const _: () = assert!(LEASE_MARGIN_MIB > 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetLimit {
    pub cores_millicores: std::num::NonZeroU32,
    pub memory_mib: std::num::NonZeroU32,
}

impl BudgetLimit {
    #[must_use]
    pub const fn holds(self, budget: &crate::options::BudgetConfig) -> bool {
        budget.cores_millicores.get() <= self.cores_millicores.get()
            && budget.memory_mib.get() <= self.memory_mib.get()
    }

    #[must_use]
    pub const fn to_proto(self) -> crate::proto::WorkerBudgetLimit {
        crate::proto::WorkerBudgetLimit {
            cores_millicores: self.cores_millicores.get(),
            memory_mib: self.memory_mib.get(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Config {
    pub thresholds: crate::pressure::Thresholds,
    pub budget_limit: Option<BudgetLimit>,
    #[cfg(feature = "testing")]
    pub test_node: Option<TestNode>,
}

#[cfg(feature = "testing")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TestNode {
    pub memory_mib: u32,
    pub memory_available_mib: u32,
    pub heartbeat_every: std::time::Duration,
}

fn memory_limits(
    configured: crate::pressure::Limits,
    memory_floor_mib: u32,
) -> crate::pressure::Limits {
    let most = crate::options::BUDGET_MEMORY_MIB_MAX;
    let shed = configured.shed().max(memory_floor_mib).min(most - 1);
    let hold = configured.hold().max(memory_floor_mib.saturating_add(LEASE_MARGIN_MIB)).min(most);
    assert!(hold > memory_floor_mib || memory_floor_mib >= most, "leases stop above the floor");
    crate::pressure::Limits::try_new(crate::pressure::Signal::MemoryAvailable, hold, shed)
        .unwrap_or_else(|| unreachable!("the floor keeps the hold limit above the shed limit"))
}

struct Leasing {
    memory_floor_mib: u32,
    pressure: crate::pressure::Watch,
}

pub struct NodeWatch {
    signals: &'static [crate::pressure::Signal],
    config: Config,
    leasing: std::sync::Mutex<Option<Leasing>>,
}

impl NodeWatch {
    const fn new(signals: &'static [crate::pressure::Signal], config: Config) -> Self {
        Self { signals, config, leasing: std::sync::Mutex::new(None) }
    }

    pub async fn start(
        config: &Config,
        headroom: &crate::headroom::HeadroomSampler,
    ) -> Option<Self> {
        let signals: &[crate::pressure::Signal] = if cfg!(target_os = "macos") {
            &crate::pressure::Signal::MACOS
        } else {
            &crate::pressure::Signal::LINUX
        };
        if let Some(veto) = unreadable(signals, &headroom.node_pressure().await) {
            tracing::warn!(reason = %veto.reason, "this worker can lease only by fixed slots");
            return None;
        }
        Some(Self::new(signals, config.clone()))
    }

    #[must_use]
    pub const fn budget_limit(&self) -> Option<BudgetLimit> {
        self.config.budget_limit
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Leasing>> {
        self.leasing.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn follow(
        &self,
        leasing_by_budget: Option<&crate::proto::WorkerBudget>,
        gate: &crate::gate::GateController,
    ) -> bool {
        let mut leasing = self.lock();
        let Some(budget) = leasing_by_budget else {
            if leasing.take().is_none() {
                return false;
            }
            tracing::info!("leasing by fixed slots, so the node's pressure no longer counts");
            crate::pressure::apply_hold(gate, None);
            return true;
        };
        let memory_floor_mib =
            budget.memory_floor_mib.unwrap_or(crate::options::BUDGET_MEMORY_FLOOR_MIB_DEFAULT);
        if leasing.as_ref().is_some_and(|current| current.memory_floor_mib == memory_floor_mib) {
            return false;
        }
        let signal = crate::pressure::Signal::MemoryAvailable;
        let limits = memory_limits(self.config.thresholds.get(signal), memory_floor_mib);
        tracing::info!(
            hold_below_mib = limits.hold(),
            shed_below_mib = limits.shed(),
            "leasing by budget, and watching the node's memory and pressure"
        );
        let mut pressure = leasing.take().map_or_else(
            || crate::pressure::Watch::new(self.config.thresholds.clone()),
            |current| current.pressure,
        );
        pressure.set_limits(signal, limits);
        *leasing = Some(Leasing { memory_floor_mib, pressure });
        true
    }

    fn apply(
        &self,
        now: tokio::time::Instant,
        readings: &crate::pressure::Readings,
        gate: &crate::gate::GateController,
        jobs: &crate::workstation::RunningJobs,
    ) -> bool {
        let mut leasing = self.lock();
        let Some(leasing) = leasing.as_mut() else {
            return false;
        };
        let shed_one = leasing.pressure.see(now, readings, jobs.is_stopping_one());
        let hold = unreadable(self.signals, readings).or_else(|| leasing.pressure.hold());
        let hold_changed = crate::pressure::apply_hold(gate, hold);
        if let Some(veto) = &shed_one {
            jobs.shed_one_at_a_time(veto);
        }
        hold_changed
    }

    pub async fn check(
        &self,
        headroom: &crate::headroom::HeadroomSampler,
        gate: &crate::gate::GateController,
        jobs: &crate::workstation::RunningJobs,
    ) -> bool {
        if self.lock().is_none() {
            return false;
        }
        let readings = headroom.node_pressure().await;
        self.apply(tokio::time::Instant::now(), &readings, gate, jobs)
    }
}

fn unreadable(
    signals: &[crate::pressure::Signal],
    readings: &crate::pressure::Readings,
) -> Option<crate::gate::GateVeto> {
    let missing = signals.iter().find(|signal| !readings.contains_key(signal))?;
    Some(crate::gate::GateVeto {
        kind: crate::proto::WorkerGateKind::Pressure,
        reason: format!("cannot read {} of this node", missing.flag_name()),
    })
}

#[cfg(test)]
mod tests {
    const JOB_MIB: u32 = 1_024;
    const FLOOR_MIB: u32 = 2_048;

    struct Node {
        dir: std::path::PathBuf,
        watch: crate::node::NodeWatch,
        gate: crate::gate::GateController,
        jobs: crate::workstation::RunningJobs,
        running: Vec<crate::workstation::RunningJobGuard>,
        now: tokio::time::Instant,
        free_without_jobs_mib: u32,
        io_stall: u32,
    }

    impl Drop for Node {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    impl Node {
        fn new(free_mib: u32) -> Self {
            let dir = std::env::temp_dir().join(format!("garimpo-node-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(dir.join("proc/pressure")).unwrap();
            let config = crate::node::Config::default();
            Self {
                dir,
                watch: crate::node::NodeWatch::new(&crate::pressure::Signal::LINUX, config),
                gate: crate::gate::GateController::new(None),
                jobs: crate::workstation::RunningJobs::default(),
                running: Vec::new(),
                now: tokio::time::Instant::now(),
                free_without_jobs_mib: free_mib,
                io_stall: 0,
            }
        }

        fn lease_by_budget(&self, memory_floor_mib: u32) -> bool {
            let budget = crate::proto::WorkerBudget {
                cores_millicores: 8_000,
                memory_mib: 32_768,
                max_jobs: Some(32),
                memory_floor_mib: Some(memory_floor_mib),
            };
            self.watch.follow(Some(&budget), &self.gate)
        }

        fn available_mib(&self) -> u32 {
            let used = u32::try_from(self.running.len()).unwrap() * JOB_MIB;
            self.free_without_jobs_mib.saturating_sub(used)
        }

        fn write_proc(&self) {
            let proc_root = self.dir.join("proc");
            let meminfo = format!("MemAvailable: {} kB\n", self.available_mib() * 1_024);
            std::fs::write(proc_root.join("meminfo"), meminfo).unwrap();
            for (name, full) in [("cpu", 0), ("memory", 0), ("io", self.io_stall)] {
                let stall = format!(
                    "some avg10={full}.00 avg60=0.00 avg300=0.00 total=1\n\
                     full avg10={full}.00 avg60=0.00 avg300=0.00 total=1\n"
                );
                std::fs::write(proc_root.join("pressure").join(name), stall).unwrap();
            }
        }

        fn check(&mut self) -> bool {
            self.now += crate::pressure::CHECK_EVERY;
            self.running.retain(|job| !job.cancel_token().is_shed());
            let readings = crate::headroom::linux_pressure(&self.dir.join("proc"));
            self.watch.apply(self.now, &readings, &self.gate, &self.jobs)
        }

        fn lease_one(&mut self) -> bool {
            if self.gate.is_vetoed() {
                return false;
            }
            let job_id = i64::try_from(self.running.len()).unwrap() + 1;
            let lane = crate::workstation::Lane::Build;
            let job = self.jobs.register(&self.gate.job_cancel_token(), job_id, lane, None);
            self.running.push(job);
            true
        }

        fn check_and_lease(&mut self) -> bool {
            self.write_proc();
            self.check();
            self.lease_one()
        }

        fn checks_until_it_leases(&mut self) -> u64 {
            (1..=100)
                .find(|_| self.check_and_lease())
                .unwrap_or_else(|| panic!("no lease in 100 checks"))
        }

        fn hold(&self) -> Option<crate::gate::GateVeto> {
            self.gate.current_veto()
        }
    }

    const CHECKS_TO_RESUME: u64 =
        crate::pressure::RESUME_AFTER.as_secs() / crate::pressure::CHECK_EVERY.as_secs();

    #[tokio::test(start_paused = true)]
    async fn leases_stop_before_the_memory_floor_and_resume_when_memory_is_back() {
        let mut node = Node::new(16_384);
        assert!(node.lease_by_budget(FLOOR_MIB));
        let mut leased = 0;
        while node.check_and_lease() {
            leased += 1;
            assert!(leased < 100, "the node has memory for a few jobs only");
        }
        assert_eq!(leased, 13);
        assert_eq!(node.available_mib(), 3_072);
        assert!(node.available_mib() > FLOOR_MIB, "leases stop before the floor");
        let hold = node.hold().unwrap();
        assert_eq!(hold.kind, crate::proto::WorkerGateKind::Memory);
        assert_eq!(hold.reason, "3072 MiB of memory available, limit 4096 MiB");

        for _ in 0..20 {
            assert!(!node.check_and_lease());
        }
        assert_eq!(node.running.len(), 13, "above the floor, running jobs go on");

        node.free_without_jobs_mib = 13 * JOB_MIB + 5_119;
        for _ in 0..20 {
            assert!(!node.check_and_lease(), "just above the hold line is not clear");
        }
        node.free_without_jobs_mib = 13 * JOB_MIB + 5_120;
        assert_eq!(node.checks_until_it_leases(), CHECKS_TO_RESUME + 1);
    }

    #[tokio::test(start_paused = true)]
    async fn jobs_are_given_back_one_at_a_time_when_other_pods_push_memory_below_the_floor() {
        let mut node = Node::new(16_384);
        node.lease_by_budget(FLOOR_MIB);
        for _ in 0..3 {
            assert!(node.check_and_lease());
        }
        node.free_without_jobs_mib = 3 * JOB_MIB + FLOOR_MIB - 1;
        assert!(!node.check_and_lease());
        assert!(!node.check_and_lease());
        let shed =
            |node: &Node| node.running.iter().filter(|job| job.cancel_token().is_shed()).count();
        assert_eq!(shed(&node), 1);
        for _ in 0..20 {
            assert!(!node.check_and_lease());
        }
        assert_eq!(node.running.len(), 2, "one job less puts the node above the floor again");
        assert_eq!(shed(&node), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_node_under_io_pressure_takes_no_new_job_until_the_pressure_clears() {
        let mut node = Node::new(65_536);
        node.lease_by_budget(FLOOR_MIB);
        for io_stall in [0, 10, 19] {
            node.io_stall = io_stall;
            assert!(node.check_and_lease());
        }
        for io_stall in [20, 30, 39] {
            node.io_stall = io_stall;
            assert!(!node.check_and_lease());
        }
        let hold = node.hold().unwrap();
        assert_eq!(hold.kind, crate::proto::WorkerGateKind::Pressure);
        assert_eq!(hold.reason, "every task waited for I/O 39% of 10 s, limit 20%");
        assert_eq!(node.running.len(), 3);
        node.io_stall = 100;
        for _ in 0..3 {
            assert!(!node.check_and_lease());
        }
        assert_eq!(node.running.len(), 2, "a disk that stays busy costs one job");
        node.io_stall = 15;
        assert_eq!(node.checks_until_it_leases(), CHECKS_TO_RESUME + 1);
    }

    #[tokio::test(start_paused = true)]
    async fn the_node_counts_only_while_the_worker_leases_by_budget() {
        let mut node = Node::new(1_024);
        node.io_stall = 100;
        for _ in 0..3 {
            assert!(node.check_and_lease(), "fixed slots ignore the node");
        }
        assert!(node.lease_by_budget(FLOOR_MIB));
        assert!(!node.lease_by_budget(FLOOR_MIB), "each heartbeat repeats the budget");
        assert!(!node.check_and_lease());
        assert!(node.watch.follow(None, &node.gate));
        assert!(!node.watch.follow(None, &node.gate));
        assert_eq!(node.hold(), None);
        assert!(node.lease_one());
    }

    #[tokio::test(start_paused = true)]
    async fn a_node_whose_pressure_cannot_be_read_takes_no_new_job() {
        let mut node = Node::new(65_536);
        node.lease_by_budget(FLOOR_MIB);
        assert!(node.check_and_lease());
        std::fs::remove_file(node.dir.join("proc/pressure/io")).unwrap();
        assert!(node.check());
        assert!(!node.lease_one());
        assert_eq!(node.hold().unwrap().reason, "cannot read io-stall-percent of this node");
        assert!(node.check_and_lease());
    }

    #[test]
    fn the_memory_limits_stay_above_the_floor_of_the_budget() {
        let signal = crate::pressure::Signal::MemoryAvailable;
        let limits = |hold, shed, floor| {
            let configured = crate::pressure::Limits::try_new(signal, hold, shed).unwrap();
            let limits = crate::node::memory_limits(configured, floor);
            (limits.hold(), limits.shed())
        };
        assert_eq!(limits(4_096, 2_048, 2_048), (4_096, 2_048));
        assert_eq!(limits(4_096, 2_048, 256), (4_096, 2_048));
        assert_eq!(limits(4_096, 2_048, 8_192), (10_240, 8_192));
        assert_eq!(limits(4_096, 3_000, 2_048), (4_096, 3_000));
        let most = crate::options::BUDGET_MEMORY_MIB_MAX;
        assert_eq!(limits(4_096, 2_048, most), (most, most - 1));
    }
}
