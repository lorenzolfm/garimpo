use tracing::Instrument as _;

pub const APPENDS_MAX: usize = 2;

const JOBS_MAX: usize = 1024;

pub const REST: std::time::Duration = std::time::Duration::from_secs(1);

pub const PAUSE: std::time::Duration = std::time::Duration::from_millis(200);

const RETRY_AFTER: std::time::Duration = std::time::Duration::from_secs(1);

const _: () = assert!(!PAUSE.is_zero());
const _: () = assert!(PAUSE.as_nanos() < REST.as_nanos());
const _: () = assert!(!RETRY_AFTER.is_zero());

#[must_use = "run the waker, or no stored chunk wakes a watcher"]
pub fn new() -> (JobLogs, Waker) {
    let shared = std::sync::Arc::new(Shared {
        appends: std::sync::Arc::new(tokio::sync::Semaphore::new(APPENDS_MAX)),
        jobs: std::sync::Mutex::new(Jobs::default()),
        added: tokio::sync::Notify::new(),
    });
    (JobLogs(std::sync::Arc::clone(&shared)), Waker(shared))
}

struct Shared {
    appends: std::sync::Arc<tokio::sync::Semaphore>,
    jobs: std::sync::Mutex<Jobs>,
    added: tokio::sync::Notify,
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, Jobs> {
        self.jobs.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[derive(Clone)]
pub struct JobLogs(std::sync::Arc<Shared>);

impl JobLogs {
    pub async fn append(
        &self,
        pool: &database::Pool,
        worker_id: database::types::WorkerId,
        job_id: database::types::JobId,
        lease_id: database::types::LeaseId,
        chunks: &[database::queries::ci_runs::LogChunkInput],
    ) -> Result<database::queries::ci_runs::AppendLogChunksOutcome, database::Error> {
        let turn = std::sync::Arc::clone(&self.0.appends).acquire_owned().await;
        let turn = turn.unwrap_or_else(|_| unreachable!("nothing closes the semaphore"));
        let (logs, pool, chunks) = (self.clone(), pool.clone(), chunks.to_vec());
        let saved = tokio::spawn(
            async move {
                let append = pool.write(async move |connection| {
                    database::queries::ci_runs::append_log_chunks(
                        connection, worker_id, job_id, lease_id, &chunks,
                    )
                    .await
                });
                let appended = database::within(database::Budget::of(1), append).await;
                drop(turn);
                if may_have_stored(&appended) {
                    logs.wake(job_id);
                }
                appended
            }
            .in_current_span(),
        );
        saved.await.unwrap_or_else(|error| std::panic::resume_unwind(error.into_panic()))
    }

    fn wake(&self, job_id: database::types::JobId) {
        let added = self.0.lock().add(job_id, tokio::time::Instant::now());
        match added {
            Added::Waits => self.0.added.notify_one(),
            Added::WaitedAlready => {},
            Added::Full => tracing::warn!(
                job_id = *job_id,
                "{JOBS_MAX} jobs wait for a wake-up, so this one's watchers get its log later"
            ),
        }
    }
}

fn may_have_stored(
    appended: &Result<database::queries::ci_runs::AppendLogChunksOutcome, database::Error>,
) -> bool {
    match appended {
        Ok(database::queries::ci_runs::AppendLogChunksOutcome::Appended(appended)) => {
            appended.chunks_stored > 0
        },
        Ok(
            database::queries::ci_runs::AppendLogChunksOutcome::Refused(_)
            | database::queries::ci_runs::AppendLogChunksOutcome::StaleLease,
        ) => false,
        Err(error) => matches!(error, database::Error::CommitUnknown(_)),
    }
}

pub struct Waker(std::sync::Arc<Shared>);

impl Waker {
    pub async fn run(self, database: database::Pool, stop: stop::Stop) -> Result<(), stop::Error> {
        tokio::select! {
            biased;
            () = stop.closed() => Ok(()),
            never = self.wake_all(&database) => match never {},
        }
    }

    async fn wake_all(&self, database: &database::Pool) -> std::convert::Infallible {
        loop {
            let due = self.due().await;
            let woken = wake(database, &due).await;
            let now = tokio::time::Instant::now();
            let pause = match woken {
                Ok(()) => {
                    self.0.lock().woken(&due, now);
                    PAUSE
                },
                Err(error) => {
                    tracing::warn!(%error, jobs = due.len(), "a wake-up of log watchers failed");
                    self.0.lock().failed(&due, now);
                    RETRY_AFTER
                },
            };
            tokio::time::sleep(pause).await;
        }
    }

    async fn due(&self) -> Vec<database::types::JobId> {
        loop {
            let next = {
                let mut jobs = self.0.lock();
                let due = jobs.take_due(tokio::time::Instant::now());
                if !due.is_empty() {
                    return due;
                }
                jobs.next_at()
            };
            let rested = async {
                match next {
                    Some(at) => tokio::time::sleep_until(at).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                () = self.0.added.notified() => {},
                () = rested => {},
            }
        }
    }
}

async fn wake(
    database: &database::Pool,
    jobs: &[database::types::JobId],
) -> Result<(), database::Error> {
    assert!(!jobs.is_empty(), "a wake-up of no job");
    assert!(jobs.len() <= JOBS_MAX, "a wake-up of {} jobs", jobs.len());
    let jobs = jobs.to_vec();
    let notified = database.write(async move |connection| {
        for job_id in &jobs {
            crate::watch::changed::<crate::ci_watch::JobLogsWatch>(connection, job_id).await?;
        }
        Ok(())
    });
    database::within(database::Budget::of(1), notified).await
}

#[derive(Default)]
struct Jobs(std::collections::BTreeMap<database::types::JobId, Job>);

struct Job {
    waits: bool,
    rests_until: tokio::time::Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Added {
    Waits,
    WaitedAlready,
    Full,
}

impl Jobs {
    fn add(&mut self, job_id: database::types::JobId, now: tokio::time::Instant) -> Added {
        if let Some(job) = self.0.get_mut(&job_id) {
            let waited = std::mem::replace(&mut job.waits, true);
            return if waited { Added::WaitedAlready } else { Added::Waits };
        }
        if self.0.len() >= JOBS_MAX {
            return Added::Full;
        }
        self.0.insert(job_id, Job { waits: true, rests_until: now });
        Added::Waits
    }

    fn take_due(&mut self, now: tokio::time::Instant) -> Vec<database::types::JobId> {
        self.0.retain(|_, job| job.waits || job.rests_until > now);
        let mut due = Vec::new();
        for (job_id, job) in &mut self.0 {
            if job.waits && job.rests_until <= now {
                job.waits = false;
                due.push(*job_id);
            }
        }
        due
    }

    fn next_at(&self) -> Option<tokio::time::Instant> {
        self.0.values().map(|job| job.rests_until).min()
    }

    fn woken(&mut self, jobs: &[database::types::JobId], now: tokio::time::Instant) {
        for job_id in jobs {
            self.taken(*job_id).rests_until = now + REST;
        }
    }

    fn failed(&mut self, jobs: &[database::types::JobId], now: tokio::time::Instant) {
        for job_id in jobs {
            *self.taken(*job_id) = Job { waits: true, rests_until: now + RETRY_AFTER };
        }
    }

    fn taken(&mut self, job_id: database::types::JobId) -> &mut Job {
        self.0.get_mut(&job_id).unwrap_or_else(|| {
            unreachable!("a job that was taken is held until the next: {job_id:?}")
        })
    }
}

#[cfg(test)]
mod tests {
    fn job(id: i64) -> database::types::JobId {
        database::types::JobId::try_from(id).unwrap()
    }

    #[tokio::test]
    async fn a_job_is_due_at_once_and_after_a_wake_up_once_it_has_rested() {
        let mut jobs = crate::job_logs::Jobs::default();
        let start = tokio::time::Instant::now();
        assert_eq!(jobs.next_at(), None);

        assert_eq!(jobs.add(job(1), start), crate::job_logs::Added::Waits);
        assert_eq!(jobs.add(job(1), start), crate::job_logs::Added::WaitedAlready);
        assert_eq!(jobs.take_due(start), [job(1)]);

        assert_eq!(jobs.add(job(1), start), crate::job_logs::Added::Waits);
        let woken = start + std::time::Duration::from_millis(300);
        jobs.woken(&[job(1)], woken);
        let rested = woken + crate::job_logs::REST;
        assert_eq!(jobs.next_at(), Some(rested));
        let almost = rested.checked_sub(std::time::Duration::from_nanos(1)).unwrap();
        assert_eq!(jobs.add(job(2), almost), crate::job_logs::Added::Waits);
        assert_eq!(jobs.take_due(almost), [job(2)]);
        jobs.woken(&[job(2)], almost);
        assert_eq!(jobs.take_due(rested), [job(1)]);
    }

    #[tokio::test]
    async fn a_job_whose_wake_up_failed_waits_again() {
        let mut jobs = crate::job_logs::Jobs::default();
        let start = tokio::time::Instant::now();
        jobs.add(job(1), start);
        let due = jobs.take_due(start);
        jobs.failed(&due, start);
        assert_eq!(jobs.take_due(start), []);
        let retried = start + crate::job_logs::RETRY_AFTER;
        assert_eq!(jobs.next_at(), Some(retried));
        assert_eq!(jobs.take_due(retried), [job(1)]);
    }

    #[tokio::test]
    async fn the_set_refuses_a_job_past_its_most_and_forgets_the_ones_that_rested() {
        let mut jobs = crate::job_logs::Jobs::default();
        let start = tokio::time::Instant::now();
        let most = i64::try_from(crate::job_logs::JOBS_MAX).unwrap();
        for id in 1..=most {
            assert_eq!(jobs.add(job(id), start), crate::job_logs::Added::Waits);
        }
        assert_eq!(jobs.add(job(most + 1), start), crate::job_logs::Added::Full);
        assert_eq!(jobs.add(job(most), start), crate::job_logs::Added::WaitedAlready);

        let due = jobs.take_due(start);
        assert_eq!(due.len(), crate::job_logs::JOBS_MAX);
        jobs.woken(&due, start);
        assert_eq!(jobs.add(job(most + 1), start), crate::job_logs::Added::Full);

        let rested = start + crate::job_logs::REST;
        assert_eq!(jobs.take_due(rested), []);
        assert_eq!(jobs.next_at(), None);
        assert_eq!(jobs.add(job(most + 1), rested), crate::job_logs::Added::Waits);
    }
}
