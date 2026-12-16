mod parser;

type Samples = std::collections::HashMap<String, Option<u32>>;

#[derive(Clone, Debug, Default)]
pub struct Suite {
    pub test_count: u32,
    pub total_ms: Option<u32>,
    pub slowest: Vec<SlowTest>,
    pub last: Option<FinalTest>,
}

#[derive(Clone, Debug)]
pub struct SlowTest {
    pub name: String,
    pub ms: u32,
    pub main_ms: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct FinalTest {
    pub name: String,
    pub alone_ms: Option<u32>,
}

const PAGE_SIZE: std::num::NonZeroU16 = std::num::NonZeroU16::new(32).unwrap();
const MAX_PAGES: usize = 128;
const MAX_BYTES: usize = 16 * 1024 * 1024;
const CACHED_JOBS: usize = 128;

async fn scan(
    connection: &mut database::ReadConnection<'_>,
    job: &database::queries::ci_runs::FinishedTestJob,
    samples: &mut Samples,
) -> Result<Vec<Suite>, database::Error> {
    let mut stdout = parser::Parser::default();
    let mut stderr = parser::Parser::default();
    let mut cursor = None;
    let mut remaining = MAX_BYTES;
    for _ in 0..MAX_PAGES {
        let page = database::queries::ci_runs::read_log_chunks_in_window(
            connection,
            job.id,
            cursor,
            PAGE_SIZE,
            Some((job.started_at, job.finished_at)),
        )
        .await?;
        let full = page.len() == usize::from(PAGE_SIZE.get());
        for chunk in page {
            cursor = Some(chunk.seq);
            let bytes = chunk.data.as_bytes();
            let take = bytes.len().min(remaining);
            remaining -= take;
            match chunk.stream {
                database::types::ci::JobLogStream::Stdout => {
                    stdout.feed(&bytes[..take], chunk.created_at, samples);
                },
                database::types::ci::JobLogStream::Stderr => {
                    stderr.feed(&bytes[..take], chunk.created_at, samples);
                },
                database::types::ci::JobLogStream::System => {},
            }
            if remaining == 0 {
                break;
            }
        }
        if !full || remaining == 0 {
            break;
        }
    }
    let mut suites = stdout.finish();
    suites.extend(stderr.finish());
    suites.sort_by_key(|suite| std::cmp::Reverse(suite.slowest[0].ms));
    Ok(suites)
}

async fn compare(
    connection: &mut database::ReadConnection<'_>,
    job: &database::queries::ci_runs::FinishedTestJob,
    names: &Samples,
) -> Result<std::collections::HashMap<String, u32>, database::Error> {
    let mut history = std::collections::HashMap::<String, Vec<u32>>::new();
    for earlier in database::queries::ci_runs::earlier_main_test_jobs(connection, job).await? {
        let mut samples = names.clone();
        scan(connection, &earlier, &mut samples).await?;
        for (name, ms) in samples {
            if let Some(ms) = ms {
                history.entry(name).or_default().push(ms);
            }
        }
    }
    Ok(history
        .into_iter()
        .filter_map(|(name, mut times)| {
            times.sort_unstable();
            let last = times.len().checked_sub(1)?;
            Some((name, u32::midpoint(times[last / 2], times[times.len() / 2])))
        })
        .collect())
}

type Cache = indexmap::IndexMap<(database::types::JobId, i16), std::sync::Arc<[Suite]>>;

#[derive(Clone)]
pub struct Reports {
    cache: std::sync::Arc<tokio::sync::Mutex<Cache>>,
    finished: tokio::sync::mpsc::Sender<(database::types::JobId, i16)>,
}

impl Reports {
    #[must_use]
    pub fn new(pool: database::Pool) -> Self {
        let (finished, mut queue) = tokio::sync::mpsc::channel(64);
        let cache = std::sync::Arc::new(tokio::sync::Mutex::new(Cache::new()));
        let background = std::sync::Arc::clone(&cache);
        tokio::spawn(async move {
            while let Some((job_id, attempt)) = queue.recv().await {
                let mut cache = background.lock().await;
                database::within(
                    database::Budget::of(2),
                    read_report(&mut cache, &pool, job_id, attempt),
                )
                .await;
            }
        });
        Self { cache, finished }
    }

    pub fn job_finished(&self, job_id: database::types::JobId, attempt: i16) {
        if self.finished.try_send((job_id, attempt)).is_err() {
            tracing::debug!(job_id = *job_id, "deferring test timings until the job is viewed");
        }
    }

    pub async fn for_job(
        &self,
        pool: &database::Pool,
        job_id: database::types::JobId,
        attempt: i16,
    ) -> Option<std::sync::Arc<[Suite]>> {
        let mut cache = self.cache.lock().await;
        read_report(&mut cache, pool, job_id, attempt).await
    }
}

async fn read_report(
    cache: &mut Cache,
    pool: &database::Pool,
    job_id: database::types::JobId,
    attempt: i16,
) -> Option<std::sync::Arc<[Suite]>> {
    let key = (job_id, attempt);
    let cached = cache.get(&key).cloned();
    let hit = cached.is_some();
    let collect = pool.read(async move |connection| {
        let Some(job) = database::queries::ci_runs::finished_test_job(connection, job_id).await?
        else {
            return Ok(None);
        };
        if *job.attempt != attempt {
            return Ok(None);
        }
        let suites = if let Some(suites) = &cached {
            std::sync::Arc::clone(suites)
        } else {
            scan(connection, &job, &mut Samples::new()).await?.into()
        };
        Ok(Some((job, suites)))
    });
    let (job, mut suites) = match collect.await {
        Ok(report) => report?,
        Err(error) => {
            tracing::warn!(%error, job_id = *job_id, "could not read nextest results");
            return None;
        },
    };
    if hit {
        return Some(suites);
    }
    if !suites.is_empty() {
        let names = suites
            .iter()
            .flat_map(|suite| suite.slowest.iter().map(|test| (test.name.clone(), None)))
            .collect();
        let comparison = pool.read(async move |connection| compare(connection, &job, &names).await);
        match comparison.await {
            Ok(medians) => {
                for suite in std::sync::Arc::make_mut(&mut suites) {
                    for test in &mut suite.slowest {
                        test.main_ms = medians.get(&test.name).copied();
                    }
                }
            },
            Err(error) => {
                tracing::warn!(%error, job_id = *job_id, "could not read main test timings");
                return Some(suites);
            },
        }
    }
    if cache.len() == CACHED_JOBS {
        cache.shift_remove_index(0);
    }
    cache.insert(key, std::sync::Arc::clone(&suites));
    Some(suites)
}
