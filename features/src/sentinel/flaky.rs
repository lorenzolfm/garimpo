const READ_PER_SWEEP_MAX: usize = 20;
const LOG_BYTES_PER_SWEEP_MAX: usize = 64 * 1024 * 1024;
const TESTS_STORED_MAX: usize = 100;
const BUILD_JOB_KINDS: database::types::JobKinds = database::types::JobKinds::BUILD;

const _: () = assert!(READ_PER_SWEEP_MAX > 0);
const _: () = assert!(TESTS_STORED_MAX > sentinel::flaky::TESTS_PER_FAILURE_MAX);
const _: () = assert!(
    database::queries::projects::LIST_LIMIT_MAX
        <= database::queries::performance::BATCH_WINDOW_PROJECTS_MAX
);

#[derive(Debug, Default)]
pub struct Seen {
    pub findings: Vec<sentinel::finding::Finding>,
    pub newly_read: Vec<database::queries::sentinel_learning::FailedTests>,
}

type AttemptKey = (database::types::JobId, i16);
type NamesByAttempt = std::collections::BTreeMap<AttemptKey, Vec<String>>;

struct Reader {
    attempts_left: usize,
    logs: crate::nextest::Budget,
    newly_read: Vec<database::queries::sentinel_learning::FailedTests>,
}

impl Reader {
    async fn names(
        &mut self,
        connection: &mut database::ReadConnection<'_>,
        job_id: database::types::JobId,
        attempt: database::types::NonNegativeSmallint,
        span: database::queries::ci_runs::LogSpan,
    ) -> Result<Option<Vec<String>>, database::Error> {
        if self.attempts_left == 0 || self.logs.bytes_left == 0 {
            return Ok(None);
        }
        self.attempts_left -= 1;
        let stored =
            database::queries::ci_runs::get_job_test_report(connection, job_id, attempt).await?;
        let report = stored
            .as_ref()
            .and_then(|stored| crate::junit::decode_test_report(job_id, attempt, stored))
            .filter(|report| !report.failures.is_empty());
        let mut names = match report {
            Some(report) => {
                let mut names: Vec<String> = report
                    .failures
                    .iter()
                    .map(artifacts::junit::JunitTestFailure::display_name)
                    .collect();
                names.sort_unstable();
                names.dedup();
                names
            },
            None => crate::nextest::failed_tests(connection, span, &mut self.logs).await?,
        };
        names.truncate(TESTS_STORED_MAX);
        self.newly_read.push(database::queries::sentinel_learning::FailedTests {
            job_id,
            attempt,
            tests_json: serde_json::Value::from(names.clone()),
        });
        Ok(Some(names))
    }
}

pub async fn observe(pool: &database::Pool) -> Result<Seen, database::Error> {
    pool.read(async move |connection| {
        let now = connection.now().get();
        let since = now - sentinel::flaky::WINDOW;
        assert!(since < now);
        let mut fixed_at = std::collections::BTreeMap::new();
        let outcomes = database::queries::sentinel_learning::outcomes_since(
            connection,
            since - sentinel::flaky::FIX_GRACE,
        )
        .await?;
        for row in outcomes {
            if row.outcome == database::types::sentinel::SentinelOutcome::Completed {
                fixed_at.entry(row.fingerprint).or_insert(row.happened_at);
            }
        }
        let left_after: std::collections::BTreeMap<_, _> =
            database::queries::sentinel_learning::flakes_left_since(connection, since)
                .await?
                .into_iter()
                .map(failure_before_leaving)
                .collect();
        let limit = std::num::NonZeroU16::new(database::queries::projects::LIST_LIMIT_MAX)
            .unwrap_or_else(|| unreachable!("LIST_LIMIT_MAX is positive"));
        let projects =
            database::queries::projects::list_projects(connection, false, None, limit).await?;
        let targets: Vec<_> = projects
            .into_rows()
            .into_iter()
            .filter_map(|project| {
                let full_name = format!("{}/{}", &*project.github_owner, &*project.github_repo);
                let repo = sentinel::config::Repo::parse(&full_name).ok()?;
                Some((project, repo))
            })
            .collect();
        let project_ids: Vec<_> = targets.iter().map(|(project, _)| project.id).collect();
        assert_eq!(project_ids.len(), targets.len());
        assert!(project_ids.len() <= usize::from(database::queries::projects::LIST_LIMIT_MAX));
        assert!(project_ids.windows(2).all(|pair| pair[0] < pair[1]));
        if project_ids.is_empty() {
            return Ok(Seen::default());
        }
        let mut jobs_by_project = database::queries::performance::list_projects_jobs_in_window(
            connection,
            &project_ids,
            BUILD_JOB_KINDS,
            since,
            now,
        )
        .await?;
        assert!(jobs_by_project.len() <= project_ids.len());
        if jobs_by_project.is_empty() {
            return Ok(Seen::default());
        }
        let runs: std::collections::BTreeMap<_, _> =
            database::queries::sentinel_learning::run_branches(connection, &project_ids, since)
                .await?
                .into_iter()
                .map(|run| (run.id, run))
                .collect();
        let read: NamesByAttempt = database::queries::sentinel_learning::failed_tests(
            connection,
            &project_ids,
            BUILD_JOB_KINDS,
            since,
        )
        .await?
        .into_iter()
        .filter_map(|row| {
            Some(((row.job_id, *row.attempt), serde_json::from_value(row.tests_json).ok()?))
        })
        .collect();
        let mut reader = Reader {
            attempts_left: READ_PER_SWEEP_MAX,
            logs: crate::nextest::Budget { bytes_left: LOG_BYTES_PER_SWEEP_MAX },
            newly_read: Vec::new(),
        };
        let mut findings = Vec::new();
        for (project, repo) in targets {
            let jobs = jobs_by_project.remove(&project.id).unwrap_or_default();
            let attempts = project_attempts(connection, &jobs, &runs, &read, &mut reader).await?;
            let slug = project.slug.as_str();
            let flakes = sentinel::flaky::detect(&attempts, |name| {
                let fingerprint = crate::sentinel::db_fingerprint(
                    sentinel::detect::flaky_fingerprint(slug, &repo, name),
                );
                sentinel::flaky::Past {
                    fixed_at: fixed_at.get(&fingerprint).copied(),
                    left_after: left_after.get(&fingerprint).copied(),
                }
            });
            findings.extend(
                flakes.into_iter().map(|flake| sentinel::detect::flaky(slug, &repo, flake)),
            );
        }
        assert!(jobs_by_project.is_empty());
        assert!(reader.newly_read.len() <= READ_PER_SWEEP_MAX);
        Ok(Seen { findings, newly_read: reader.newly_read })
    })
    .await
}

fn failure_before_leaving(
    left: database::queries::sentinel_learning::FlakeLeft,
) -> (database::types::sentinel::SentinelFingerprint, time::OffsetDateTime) {
    let failed_at = match serde_json::from_value(left.evidence_json) {
        Ok(sentinel::finding::Evidence::Test {
            signal: sentinel::finding::TestSignal::Flaky { streak: Some(streak), .. },
            ..
        }) => streak.last_failed_at,
        _ => left.last_seen,
    };
    (left.fingerprint, failed_at)
}

pub async fn remember(pool: &database::Pool, seen: &mut Seen) -> Result<(), database::Error> {
    let rows = std::mem::take(&mut seen.newly_read);
    if rows.is_empty() {
        return Ok(());
    }
    pool.write(async move |connection| {
        database::queries::sentinel_learning::record_failed_tests(connection, &rows).await
    })
    .await?;
    Ok(())
}

async fn project_attempts(
    connection: &mut database::ReadConnection<'_>,
    jobs: &[database::queries::performance::PerformanceJob],
    runs: &std::collections::BTreeMap<
        database::types::RunId,
        database::queries::sentinel_learning::RunBranch,
    >,
    read: &NamesByAttempt,
    reader: &mut Reader,
) -> Result<Vec<sentinel::flaky::Attempt>, database::Error> {
    let mut attempts = Vec::new();
    for job in jobs {
        assert!(BUILD_JOB_KINDS.contains(job.kind), "unexpected job kind {:?}", job.kind);
        let Some(run) = runs.get(&job.run_id) else { continue };
        let cached = crate::performance::is_cached(job);
        for (attempt, class, at, after) in dated_attempts(job) {
            let outcome = match class {
                crate::performance::JobOutcomeClass::Succeeded if !cached => {
                    sentinel::flaky::Outcome::Passed
                },
                crate::performance::JobOutcomeClass::CodeFailure => {
                    let span =
                        database::queries::ci_runs::LogSpan { job_id: job.id, after, until: at };
                    let known = match read.get(&(job.id, *attempt)) {
                        Some(names) => Some(names.clone()),
                        None => reader.names(connection, job.id, attempt, span).await?,
                    };
                    let Some(tests) = known else { continue };
                    sentinel::flaky::Outcome::Failed { tests }
                },
                crate::performance::JobOutcomeClass::Succeeded
                | crate::performance::JobOutcomeClass::Cancelled
                | crate::performance::JobOutcomeClass::Pending
                | crate::performance::JobOutcomeClass::InfrastructureFailure(_) => continue,
            };
            let base = job.base_sha.as_ref().map_or("", |sha| sha.as_str());
            attempts.push(sentinel::flaky::Attempt {
                check: job.name.as_str().to_owned(),
                commit: job.head_sha.as_str().to_owned(),
                setting: format!("{} {base}", job.trigger_event.as_str()),
                branch: run.ref_name.as_str().to_owned(),
                run: format!("Run {} at {}", *run.public_id, job.head_sha.as_str()),
                at,
                outcome,
            });
        }
    }
    Ok(attempts)
}

type DatedAttempt = (
    database::types::NonNegativeSmallint,
    crate::performance::JobOutcomeClass,
    time::OffsetDateTime,
    Option<time::OffsetDateTime>,
);

fn dated_attempts(job: &database::queries::performance::PerformanceJob) -> Vec<DatedAttempt> {
    let mut dated = Vec::with_capacity(job.earlier_attempts.len() + 1);
    let mut previous = None;
    for earlier in &job.earlier_attempts {
        let summary = earlier.summary_markdown.as_deref();
        let class = crate::performance::classify_job_outcome(earlier.state, None, summary);
        dated.push((earlier.attempt, class, earlier.finished_at, previous));
        previous = Some(earlier.finished_at);
    }
    if let Some(finished_at) = job.finished_at {
        let summary = job.summary_markdown.as_deref();
        let class = crate::performance::classify_job_outcome(job.state, job.failure_cause, summary);
        dated.push((job.attempt, class, finished_at, previous));
    }
    dated.retain(|(attempt, ..)| **attempt > 0);
    dated.reverse();
    dated
}
