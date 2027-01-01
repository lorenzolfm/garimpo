pub const JOB_RUNNING_DURATION: &str = "garimpo.job.running.duration";
pub const JOB_RUNNING_P95: &str = "garimpo.job.running.p95";
pub const JOB_QUEUED_OLDEST: &str = "garimpo.job.queued.oldest";
pub const JOB_NETWORK_FAILURES: &str = "garimpo.job.network_failures";
pub const DEPLOY_LAST_DURATION: &str = "garimpo.deploy.last.duration";
pub const DEPLOY_LAST_FAILED: &str = "garimpo.deploy.last.failed";
pub const SCHEDULE_FAILING_SLOTS: &str = "garimpo.schedule.failing_slots";
pub const SCHEDULE_STALE: &str = "garimpo.schedule.stale";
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

const INSTRUMENTS: [Instrument; 10] = [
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
        name: SCHEDULE_STALE,
        unit: "{schedule}",
        description: "Enabled mutation schedules, older than 28 days, with no slot that ended \
                      in the last 28 days",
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
        readings.extend(queued.into_iter().map(|job| queued_reading(&job, lane, now)));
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
    let stale = database::queries::delivery::list_stale_mutation_schedules(connection).await?;
    readings.extend(stale_schedules(&stale));
    let workers = database::queries::delivery::list_worker_standings(connection).await?;
    readings.extend(workers.iter().filter_map(|worker| unavailable(worker, now)));
    readings.extend(builds_behind(&workers, now));
    Ok(readings)
}

fn queued_reading(
    job: &database::queries::delivery::OldestQueuedJob,
    lane: database::queries::delivery::QueueLane,
    now: time::OffsetDateTime,
) -> Reading {
    Reading {
        metric: JOB_QUEUED_OLDEST,
        labels: vec![
            (crate::metrics::ATTR_PROJECT_SLUG, (*job.project_slug).to_owned()),
            (ATTR_JOB_LANE, lane.as_str().to_owned()),
        ],
        value: seconds_between(job.queued_at, now),
    }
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
    assert!(
        jobs.len() <= usize::from(database::queries::delivery::LONG_RUNNING_JOBS_MAX.get()),
        "list_long_running_jobs exceeded LONG_RUNNING_JOBS_MAX: {}",
        jobs.len()
    );
    let mut seen = std::collections::BTreeSet::new();
    let unique_jobs: Vec<database::queries::delivery::LongRunningJob> =
        jobs.into_iter().filter(|job| seen.insert((job.project_id, job.name.clone()))).collect();
    assert_eq!(unique_jobs.len(), seen.len());
    let durations_by_key =
        database::queries::delivery::list_recent_durations(connection, &unique_jobs).await?;
    assert_eq!(durations_by_key.len(), unique_jobs.len());
    let mut readings = Vec::with_capacity(unique_jobs.len() * 2);
    for job in unique_jobs {
        let labels = vec![
            (crate::metrics::ATTR_PROJECT_SLUG, (*job.project_slug).to_owned()),
            (crate::metrics::ATTR_CHECK_NAME, (*job.name).to_owned()),
        ];
        let key = job.duration_key();
        let samples = durations_by_key.get(&key).unwrap_or_else(|| {
            unreachable!("list_recent_durations must return every requested key")
        });
        let durations: Vec<f64> = samples.iter().map(std::time::Duration::as_secs_f64).collect();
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
    assert!(readings.len() <= seen.len() * 2);
    Ok(readings)
}

fn deploy_readings(deploy: &database::queries::delivery::FinishedDeploy) -> Vec<Reading> {
    let labels = vec![
        (crate::metrics::ATTR_PROJECT_SLUG, (*deploy.project_slug).to_owned()),
        (crate::metrics::ATTR_CHECK_NAME, (*deploy.name).to_owned()),
    ];
    let failed = deploy.state != database::types::JobState::Succeeded;
    let mut readings = Vec::with_capacity(2);
    if let Some(started) = deploy.started_at {
        readings.push(Reading {
            metric: DEPLOY_LAST_DURATION,
            labels: labels.clone(),
            value: seconds_between(started, deploy.finished_at),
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

fn stale_schedules(stale: &[database::queries::delivery::StaleMutationSchedule]) -> Vec<Reading> {
    let mut projects: std::collections::BTreeMap<&str, u32> = std::collections::BTreeMap::new();
    for schedule in stale {
        let count = projects.entry(&schedule.project_slug).or_insert(0);
        *count += 1;
    }
    assert!(projects.len() <= stale.len());
    projects
        .into_iter()
        .map(|(project, count)| Reading {
            metric: SCHEDULE_STALE,
            labels: vec![
                (crate::metrics::ATTR_PROJECT_SLUG, project.to_owned()),
                (
                    crate::metrics::ATTR_JOB_KIND,
                    database::types::BatchKind::Mutation.as_str().to_owned(),
                ),
            ],
            value: f64::from(count),
        })
        .collect()
}

fn unavailable(
    worker: &database::queries::delivery::WorkerStanding,
    now: time::OffsetDateTime,
) -> Option<Reading> {
    let (status, since, gate) = match worker.availability {
        database::queries::delivery::WorkerAvailability::Connected => return None,
        database::queries::delivery::WorkerAvailability::Gated { kind, since } => {
            (database::types::WorkerStatus::Gated, since, kind.as_str())
        },
        database::queries::delivery::WorkerAvailability::Offline => {
            (database::types::WorkerStatus::Offline, worker.last_heartbeat_at, NO_GATE)
        },
    };
    Some(Reading {
        metric: WORKER_UNAVAILABLE,
        labels: vec![
            (crate::metrics::ATTR_WORKER_NAME, (*worker.name).to_owned()),
            (crate::metrics::ATTR_WORKER_STATUS, status.as_str().to_owned()),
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
    for reported in workers.iter().filter_map(|worker| worker.build.as_ref()) {
        let earliest = first_seen.entry(&reported.build).or_insert(reported.since);
        *earliest = (*earliest).min(reported.since);
    }
    let Some((newest, newest_since)) = first_seen.into_iter().max_by_key(|(_, since)| *since)
    else {
        return Vec::new();
    };
    workers
        .iter()
        .filter(|worker| {
            worker.availability != database::queries::delivery::WorkerAvailability::Offline
        })
        .map(|worker| {
            let current = worker.build.as_ref().is_some_and(|reported| reported.build == *newest);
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
    const CONNECTED: database::queries::delivery::WorkerAvailability =
        database::queries::delivery::WorkerAvailability::Connected;
    const OFFLINE: database::queries::delivery::WorkerAvailability =
        database::queries::delivery::WorkerAvailability::Offline;

    fn at(minutes: i64) -> time::OffsetDateTime {
        time::macros::datetime!(2026-12-22 00:00 UTC) + time::Duration::minutes(minutes)
    }

    fn gated(minutes: i64) -> database::queries::delivery::WorkerAvailability {
        database::queries::delivery::WorkerAvailability::Gated {
            kind: database::types::WorkerGateKind::Disk,
            since: at(minutes),
        }
    }

    fn worker(
        name: &str,
        availability: database::queries::delivery::WorkerAvailability,
        build: Option<(&str, i64)>,
    ) -> database::queries::delivery::WorkerStanding {
        database::queries::delivery::WorkerStanding {
            name: name.parse().unwrap(),
            last_heartbeat_at: at(0),
            availability,
            build: build.map(|(build, since)| database::queries::delivery::ReportedBuild {
                build: build.parse().unwrap(),
                since: at(since),
            }),
        }
    }

    fn by_worker(readings: &[super::Reading]) -> Vec<(&str, f64)> {
        readings.iter().map(|reading| (reading.labels[0].1.as_str(), reading.value)).collect()
    }

    #[test]
    fn a_worker_is_behind_from_when_another_worker_first_ran_the_newest_build() {
        let workers = [
            worker("homelab-2", CONNECTED, Some(("newbuild", 60))),
            worker("desktop", CONNECTED, Some(("newbuild", 90))),
            worker("macbook", gated(30), Some(("oldbuild", 10))),
            worker("before-builds", CONNECTED, None),
            worker("asleep", OFFLINE, Some(("oldbuild", 5))),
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
        let workers = [worker("homelab-2", CONNECTED, None)];
        assert_eq!(super::builds_behind(&workers, at(120)), []);
    }

    #[test]
    fn a_gated_worker_counts_from_its_gate_and_an_offline_one_from_its_last_heartbeat() {
        let gated = worker("macbook", gated(30), None);
        let offline = worker("desktop", OFFLINE, None);
        let online = worker("homelab-2", CONNECTED, None);
        let labels =
            |reading: &super::Reading| (reading.labels[1].1.clone(), reading.labels[2].1.clone());

        let held_back = super::unavailable(&gated, at(60)).unwrap();
        assert_eq!(labels(&held_back), ("gated".to_owned(), "disk".to_owned()));
        assert_eq!(held_back.value, 1_800.0);
        let gone = super::unavailable(&offline, at(60)).unwrap();
        assert_eq!(labels(&gone), ("offline".to_owned(), "none".to_owned()));
        assert_eq!(gone.value, 3_600.0);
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

    #[test]
    fn stale_schedules_counts_the_stale_mutation_schedules_of_each_project() {
        let schedule = |id: i64, slug: &str| database::queries::delivery::StaleMutationSchedule {
            schedule_id: id.try_into().unwrap(),
            project_slug: slug.parse().unwrap(),
        };
        let readings = super::stale_schedules(&[
            schedule(1, "garimpo"),
            schedule(2, "garimpo"),
            schedule(3, "elo"),
        ]);
        let shown: Vec<(&str, &str, &str, f64)> = readings
            .iter()
            .map(|reading| {
                (
                    reading.metric,
                    reading.labels[0].1.as_str(),
                    reading.labels[1].1.as_str(),
                    reading.value,
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                (super::SCHEDULE_STALE, "elo", "mutation", 1.0),
                (super::SCHEDULE_STALE, "garimpo", "mutation", 2.0),
            ],
        );
    }

    #[test]
    fn grafana_alerts_depend_on_these_names_units_and_labels() {
        let deploy = database::queries::delivery::FinishedDeploy {
            project_slug: "elo".parse().unwrap(),
            name: "deploy".parse().unwrap(),
            state: database::types::JobState::Failed,
            started_at: Some(at(0)),
            finished_at: at(5),
        };
        let queued = database::queries::delivery::OldestQueuedJob {
            project_slug: deploy.project_slug.clone(),
            queued_at: at(0),
        };
        let slot = database::queries::delivery::EndedSlot {
            schedule_id: 1_i64.try_into().unwrap(),
            project_slug: deploy.project_slug.clone(),
            kind: database::types::BatchKind::Mutation,
            result: database::queries::delivery::SlotResult::Missed,
        };
        let mut readings = super::deploy_readings(&deploy);
        readings.extend(super::failing_slots(&[slot]));
        readings.extend(super::stale_schedules(&[
            database::queries::delivery::StaleMutationSchedule {
                schedule_id: 1_i64.try_into().unwrap(),
                project_slug: deploy.project_slug.clone(),
            },
        ]));
        readings.push(super::unavailable(&worker("desktop", OFFLINE, None), at(1)).unwrap());
        readings.push(super::queued_reading(
            &queued,
            database::queries::delivery::QueueLane::Build,
            at(1),
        ));

        let exported = readings
            .iter()
            .map(|reading| {
                let instrument =
                    super::INSTRUMENTS.iter().find(|i| i.name == reading.metric).unwrap();
                let mut name = instrument.name.replace('.', "_");
                if instrument.unit == "s" {
                    name.push_str("_seconds");
                }
                let labels = reading
                    .labels
                    .iter()
                    .map(|(key, value)| format!("{}={value}", key.replace('.', "_")))
                    .collect::<Vec<_>>()
                    .join(",");
                format!("{name}{{{labels}}}")
            })
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            exported,
            [
                "garimpo_deploy_last_failed{project_slug=elo,check_name=deploy}",
                "garimpo_deploy_last_duration_seconds{project_slug=elo,check_name=deploy}",
                "garimpo_schedule_failing_slots{project_slug=elo,job_kind=mutation}",
                "garimpo_schedule_stale{project_slug=elo,job_kind=mutation}",
                "garimpo_worker_unavailable_seconds{worker_name=desktop,worker_status=offline,\
             worker_gate=none}",
                "garimpo_job_queued_oldest_seconds{project_slug=elo,job_lane=build}",
            ]
            .map(str::to_owned)
            .into()
        );
    }
}
