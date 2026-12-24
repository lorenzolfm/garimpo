pub const JOB_RUNNING_DURATION: &str = "garimpo.job.running.duration";
pub const JOB_RUNNING_P95: &str = "garimpo.job.running.p95";
pub const JOB_QUEUED_OLDEST: &str = "garimpo.job.queued.oldest";
pub const JOB_NETWORK_FAILURES: &str = "garimpo.job.network_failures";
pub const DEPLOY_LAST_DURATION: &str = "garimpo.deploy.last.duration";
pub const DEPLOY_LAST_FAILED: &str = "garimpo.deploy.last.failed";
pub const SCHEDULE_FAILING_SLOTS: &str = "garimpo.schedule.failing_slots";
pub const WORKER_UNAVAILABLE: &str = "garimpo.worker.unavailable";
pub const WORKER_BUILD_BEHIND: &str = "garimpo.worker.build.behind";

pub const ATTR_JOB_LANE: &str = "job.lane";
pub const ATTR_WORKER_GATE: &str = "worker.gate";

pub const LONG_RUNNING_AFTER: std::time::Duration = std::time::Duration::from_mins(10);
pub const P95_SAMPLES_MIN: usize = 5;

const P95: f64 = 0.95;
const NO_GATE: &str = "none";

const _: () = assert!(P95_SAMPLES_MIN > 0);

struct Instrument {
    name: &'static str,
    unit: &'static str,
    description: &'static str,
}

const INSTRUMENTS: [Instrument; 9] = [
    Instrument {
        name: JOB_RUNNING_DURATION,
        unit: "s",
        description: "How long the oldest running job of a check has run, once that is 10 minutes",
    },
    Instrument {
        name: JOB_RUNNING_P95,
        unit: "s",
        description: "The 95th percentile of the recent successful durations of a check that \
                      garimpo.job.running.duration reports",
    },
    Instrument {
        name: JOB_QUEUED_OLDEST,
        unit: "s",
        description: "How long the job that has waited longest for a worker has been ready",
    },
    Instrument {
        name: JOB_NETWORK_FAILURES,
        unit: "{job}",
        description: "Jobs of the last 24 hours that failed on the network",
    },
    Instrument {
        name: DEPLOY_LAST_DURATION,
        unit: "s",
        description: "How long the last finished deploy of the default branch ran",
    },
    Instrument {
        name: DEPLOY_LAST_FAILED,
        unit: "{deploy}",
        description: "Whether the last finished deploy of the default branch failed (1) or not (0)",
    },
    Instrument {
        name: SCHEDULE_FAILING_SLOTS,
        unit: "{slot}",
        description: "Latest scheduled slots in a row that failed or didn't run",
    },
    Instrument {
        name: WORKER_UNAVAILABLE,
        unit: "s",
        description: "How long a worker has been offline or held back by a gate",
    },
    Instrument {
        name: WORKER_BUILD_BEHIND,
        unit: "s",
        description: "How long a connected worker has run another build than the newest one",
    },
];

#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub metric: &'static str,
    pub labels: Vec<(&'static str, String)>,
    pub value: f64,
}

#[must_use]
pub struct Gauges {
    readings: std::sync::Arc<std::sync::Mutex<Vec<Reading>>>,
    _instruments: Vec<opentelemetry::metrics::ObservableGauge<f64>>,
}

impl Drop for Gauges {
    fn drop(&mut self) {
        self.readings.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
    }
}

impl Default for Gauges {
    fn default() -> Self {
        Self::new()
    }
}

impl Gauges {
    pub fn new() -> Self {
        let meter = opentelemetry::global::meter(crate::SERVICE_NAME);
        let readings: std::sync::Arc<std::sync::Mutex<Vec<Reading>>> =
            std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let instruments = INSTRUMENTS
            .iter()
            .map(|instrument| {
                let readings = std::sync::Arc::clone(&readings);
                let name = instrument.name;
                meter
                    .f64_observable_gauge(name)
                    .with_unit(instrument.unit)
                    .with_description(instrument.description)
                    .with_callback(move |observer| {
                        let guard =
                            readings.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        for reading in guard.iter().filter(|reading| reading.metric == name) {
                            let attributes: Vec<opentelemetry::KeyValue> = reading
                                .labels
                                .iter()
                                .map(|(key, value)| {
                                    opentelemetry::KeyValue::new(*key, value.clone())
                                })
                                .collect();
                            observer.observe(reading.value, &attributes);
                        }
                    })
                    .build()
            })
            .collect();
        Self { readings, _instruments: instruments }
    }

    pub fn record(&self, readings: Vec<Reading>) {
        assert!(
            readings.iter().all(|reading| reading.value.is_finite() && reading.value >= 0.0),
            "a delivery reading is a finite count or duration"
        );
        *self.readings.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = readings;
    }
}

pub async fn read(
    connection: &mut database::ReadConnection<'_>,
) -> Result<Vec<Reading>, database::Error> {
    let now = connection.now().get();
    let mut readings = read_long_running_jobs(connection, now).await?;
    for lane in database::queries::delivery::QueueLane::ALL {
        let queued = database::queries::delivery::list_oldest_queued_jobs(connection, lane).await?;
        readings.extend(queued.into_iter().map(|job| Reading {
            metric: JOB_QUEUED_OLDEST,
            labels: vec![
                (crate::metrics::ATTR_PROJECT_SLUG, (*job.project_slug).to_owned()),
                (ATTR_JOB_LANE, lane.as_str().to_owned()),
            ],
            value: seconds_between(job.queued_at, now),
        }));
    }
    let network_failures = database::queries::delivery::count_network_failures(connection).await?;
    readings.extend(network_failures.into_iter().map(|failures| {
        let jobs =
            u32::try_from(failures.jobs).unwrap_or_else(|_| unreachable!("{}", failures.jobs));
        Reading {
            metric: JOB_NETWORK_FAILURES,
            labels: vec![(crate::metrics::ATTR_PROJECT_SLUG, (*failures.project_slug).to_owned())],
            value: f64::from(jobs),
        }
    }));
    let deploys = database::queries::delivery::list_latest_deploys(connection).await?;
    readings.extend(deploys.iter().flat_map(deploy_readings));
    let slots = database::queries::delivery::list_ended_scheduled_slots(connection).await?;
    readings.extend(failing_slots(&slots));
    let workers = database::queries::delivery::list_worker_standings(connection).await?;
    readings.extend(workers.iter().filter_map(|worker| unavailable(worker, now)));
    readings.extend(builds_behind(&workers, now));
    Ok(readings)
}

fn seconds_between(from: time::OffsetDateTime, to: time::OffsetDateTime) -> f64 {
    (to - from).as_seconds_f64().max(0.0)
}

async fn read_long_running_jobs(
    connection: &mut database::ReadConnection<'_>,
    now: time::OffsetDateTime,
) -> Result<Vec<Reading>, database::Error> {
    let started_before = now - LONG_RUNNING_AFTER;
    let jobs =
        database::queries::delivery::list_long_running_jobs(connection, started_before).await?;
    let mut seen = std::collections::BTreeSet::new();
    let mut readings = Vec::new();
    for job in jobs {
        if !seen.insert((job.project_id, job.name.clone())) {
            continue;
        }
        let labels = vec![
            (crate::metrics::ATTR_PROJECT_SLUG, (*job.project_slug).to_owned()),
            (crate::metrics::ATTR_CHECK_NAME, (*job.name).to_owned()),
        ];
        let durations: Vec<f64> =
            database::queries::delivery::list_recent_durations(connection, &job)
                .await?
                .iter()
                .map(std::time::Duration::as_secs_f64)
                .collect();
        if durations.len() >= P95_SAMPLES_MIN
            && let Some(p95) = crate::performance::percentile(&durations, P95)
        {
            readings.push(Reading { metric: JOB_RUNNING_P95, labels: labels.clone(), value: p95 });
        }
        readings.push(Reading {
            metric: JOB_RUNNING_DURATION,
            labels,
            value: seconds_between(job.started_at, now),
        });
    }
    Ok(readings)
}

fn deploy_readings(deploy: &database::queries::delivery::FinishedDeploy) -> Vec<Reading> {
    let labels = vec![
        (crate::metrics::ATTR_PROJECT_SLUG, (*deploy.project_slug).to_owned()),
        (crate::metrics::ATTR_CHECK_NAME, (*deploy.name).to_owned()),
    ];
    let failed = deploy.state != database::types::JobState::Succeeded;
    let mut readings = Vec::with_capacity(2);
    if let (Some(started), Some(finished)) = (deploy.started_at, deploy.finished_at) {
        readings.push(Reading {
            metric: DEPLOY_LAST_DURATION,
            labels: labels.clone(),
            value: seconds_between(started, finished),
        });
    }
    let value = if failed { 1.0 } else { 0.0 };
    readings.push(Reading { metric: DEPLOY_LAST_FAILED, labels, value });
    readings
}

fn failing_slots(newest_first: &[database::queries::delivery::EndedSlot]) -> Vec<Reading> {
    let mut schedules: std::collections::BTreeMap<database::types::ScheduleId, (bool, u32)> =
        std::collections::BTreeMap::new();
    let mut projects: std::collections::BTreeMap<(&str, &str), u32> =
        std::collections::BTreeMap::new();
    for slot in newest_first {
        let (worked, failing) = schedules.entry(slot.schedule_id).or_insert((false, 0));
        *worked |= slot.result == database::queries::delivery::SlotResult::Worked;
        if !*worked {
            *failing += 1;
        }
        let most = projects.entry((&slot.project_slug, slot.kind.as_str())).or_insert(0);
        *most = (*most).max(*failing);
    }
    projects
        .into_iter()
        .map(|((project, kind), failing)| Reading {
            metric: SCHEDULE_FAILING_SLOTS,
            labels: vec![
                (crate::metrics::ATTR_PROJECT_SLUG, project.to_owned()),
                (crate::metrics::ATTR_JOB_KIND, kind.to_owned()),
            ],
            value: f64::from(failing),
        })
        .collect()
}

fn unavailable(
    worker: &database::queries::delivery::WorkerStanding,
    now: time::OffsetDateTime,
) -> Option<Reading> {
    let (since, gate) = match worker.status {
        database::types::WorkerStatus::Offline => (worker.last_heartbeat_at, NO_GATE),
        database::types::WorkerStatus::Gated => {
            (worker.gated_since?, worker.gate_kind.map_or(NO_GATE, |kind| kind.as_str()))
        },
        database::types::WorkerStatus::Online
        | database::types::WorkerStatus::Draining
        | database::types::WorkerStatus::Revoked => return None,
    };
    Some(Reading {
        metric: WORKER_UNAVAILABLE,
        labels: vec![
            (crate::metrics::ATTR_WORKER_NAME, (*worker.name).to_owned()),
            (crate::metrics::ATTR_WORKER_STATUS, worker.status.as_str().to_owned()),
            (ATTR_WORKER_GATE, gate.to_owned()),
        ],
        value: seconds_between(since, now),
    })
}

fn builds_behind(
    workers: &[database::queries::delivery::WorkerStanding],
    now: time::OffsetDateTime,
) -> Vec<Reading> {
    let mut first_seen: std::collections::BTreeMap<
        &database::types::WorkerBuild,
        time::OffsetDateTime,
    > = std::collections::BTreeMap::new();
    for worker in workers {
        if let (Some(build), Some(since)) = (&worker.build, worker.build_since) {
            let earliest = first_seen.entry(build).or_insert(since);
            *earliest = (*earliest).min(since);
        }
    }
    let Some((newest, newest_since)) = first_seen.into_iter().max_by_key(|(_, since)| *since)
    else {
        return Vec::new();
    };
    workers
        .iter()
        .filter(|worker| {
            matches!(
                worker.status,
                database::types::WorkerStatus::Online
                    | database::types::WorkerStatus::Gated
                    | database::types::WorkerStatus::Draining
            )
        })
        .map(|worker| {
            let current = worker.build.as_ref() == Some(newest);
            Reading {
                metric: WORKER_BUILD_BEHIND,
                labels: vec![(crate::metrics::ATTR_WORKER_NAME, (*worker.name).to_owned())],
                value: if current { 0.0 } else { seconds_between(newest_since, now) },
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    fn at(minutes: i64) -> time::OffsetDateTime {
        time::macros::datetime!(2026-12-22 00:00 UTC) + time::Duration::minutes(minutes)
    }

    fn worker(
        name: &str,
        status: database::types::WorkerStatus,
        build: Option<(&str, i64)>,
    ) -> database::queries::delivery::WorkerStanding {
        database::queries::delivery::WorkerStanding {
            name: name.parse().unwrap(),
            status,
            last_heartbeat_at: at(0),
            gate_kind: None,
            gated_since: None,
            build: build.map(|(build, _)| build.parse().unwrap()),
            build_since: build.map(|(_, since)| at(since)),
        }
    }

    fn by_worker(readings: &[super::Reading]) -> Vec<(&str, f64)> {
        readings.iter().map(|reading| (reading.labels[0].1.as_str(), reading.value)).collect()
    }

    #[test]
    fn a_worker_is_behind_from_when_another_worker_first_ran_the_newest_build() {
        let online = database::types::WorkerStatus::Online;
        let workers = [
            worker("homelab-2", online, Some(("newbuild", 60))),
            worker("desktop", online, Some(("newbuild", 90))),
            worker("macbook", online, Some(("oldbuild", 10))),
            worker("before-builds", online, None),
            worker("asleep", database::types::WorkerStatus::Offline, Some(("oldbuild", 5))),
        ];
        let readings = super::builds_behind(&workers, at(120));
        assert_eq!(
            by_worker(&readings),
            [
                ("homelab-2", 0.0),
                ("desktop", 0.0),
                ("macbook", 3_600.0),
                ("before-builds", 3_600.0),
            ]
        );
    }

    #[test]
    fn no_worker_is_behind_until_one_reports_a_build() {
        let workers = [worker("homelab-2", database::types::WorkerStatus::Online, None)];
        assert_eq!(super::builds_behind(&workers, at(120)), []);
    }

    #[test]
    fn a_gated_worker_counts_from_its_gate_and_an_offline_one_from_its_last_heartbeat() {
        let mut gated = worker("macbook", database::types::WorkerStatus::Gated, None);
        gated.gate_kind = Some(database::types::WorkerGateKind::Disk);
        gated.gated_since = Some(at(30));
        let offline = worker("desktop", database::types::WorkerStatus::Offline, None);
        let online = worker("homelab-2", database::types::WorkerStatus::Online, None);
        let label = |reading: &super::Reading| reading.labels[2].1.clone();

        let held_back = super::unavailable(&gated, at(60)).unwrap();
        assert_eq!((label(&held_back).as_str(), held_back.value), ("disk", 1_800.0));
        let gone = super::unavailable(&offline, at(60)).unwrap();
        assert_eq!((label(&gone).as_str(), gone.value), ("none", 3_600.0));
        assert_eq!(super::unavailable(&online, at(60)), None);
    }

    #[test]
    fn failing_slots_count_back_to_the_last_one_that_worked() {
        let slot = |schedule: i64, kind, result| database::queries::delivery::EndedSlot {
            schedule_id: schedule.try_into().unwrap(),
            project_slug: "elo".parse().unwrap(),
            kind,
            result,
        };
        let failed = database::queries::delivery::SlotResult::Failed;
        let missed = database::queries::delivery::SlotResult::Missed;
        let worked = database::queries::delivery::SlotResult::Worked;
        let mutation = database::types::BatchKind::Mutation;
        let fuzz = database::types::BatchKind::Fuzz;
        let readings = super::failing_slots(&[
            slot(1, mutation, failed),
            slot(2, fuzz, worked),
            slot(1, mutation, missed),
            slot(3, mutation, failed),
            slot(1, mutation, worked),
            slot(2, fuzz, failed),
            slot(1, mutation, failed),
        ]);
        let counted: Vec<(&str, f64)> =
            readings.iter().map(|reading| (reading.labels[1].1.as_str(), reading.value)).collect();
        assert_eq!(counted, [("fuzz", 0.0), ("mutation", 2.0)]);
    }
}
