mod parser;

type BySource<T> = std::collections::HashMap<String, std::collections::HashMap<String, T>>;
type Samples = BySource<Option<u32>>;

#[derive(Clone, Debug, Default)]
pub struct Suite {
    source: String,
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
        let page =
            database::queries::ci_runs::read_attempt_log_chunks(connection, job, cursor, PAGE_SIZE)
                .await?;
        let full = page.len() == usize::from(PAGE_SIZE.get());
        for chunk in page {
            cursor = Some(chunk.seq);
            let bytes = chunk.data.as_bytes();
            let take = bytes.len().min(remaining);
            remaining -= take;
            match chunk.stream {
                database::types::JobLogStream::Stdout => {
                    stdout.feed(&bytes[..take], chunk.created_at, samples);
                },
                database::types::JobLogStream::Stderr => {
                    stderr.feed(&bytes[..take], chunk.created_at, samples);
                },
                database::types::JobLogStream::System => {},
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

pub struct Budget {
    pub bytes_left: usize,
}

pub async fn failed_tests(
    connection: &mut database::ReadConnection<'_>,
    span: database::queries::ci_runs::LogSpan,
    budget: &mut Budget,
) -> Result<Vec<String>, database::Error> {
    let mut stdout = parser::Failures::default();
    let mut stderr = parser::Failures::default();
    let mut cursor = None;
    let mut remaining = MAX_BYTES;
    for _ in 0..MAX_PAGES {
        let page =
            database::queries::ci_runs::read_log_span(connection, span, cursor, PAGE_SIZE).await?;
        let full = page.len() == usize::from(PAGE_SIZE.get());
        for chunk in page {
            cursor = Some(chunk.seq);
            let bytes = chunk.data.as_bytes();
            let taken = &bytes[..bytes.len().min(remaining)];
            remaining -= taken.len();
            match chunk.stream {
                database::types::JobLogStream::Stdout => stdout.feed(taken),
                database::types::JobLogStream::Stderr => stderr.feed(taken),
                database::types::JobLogStream::System => {},
            }
        }
        if !full || remaining == 0 {
            break;
        }
    }
    budget.bytes_left = budget.bytes_left.saturating_sub(MAX_BYTES - remaining);
    let mut failed = stdout.finish();
    failed.extend(stderr.finish());
    failed.sort_unstable();
    failed.dedup();
    Ok(failed)
}

async fn compare(
    connection: &mut database::ReadConnection<'_>,
    job: &database::queries::ci_runs::FinishedTestJob,
    names: &Samples,
) -> Result<BySource<u32>, database::Error> {
    let mut history = BySource::<Vec<u32>>::new();
    for earlier in database::queries::ci_runs::earlier_main_test_jobs(connection, job).await? {
        let mut samples = names.clone();
        scan(connection, &earlier, &mut samples).await?;
        for (source, tests) in samples {
            let records = history.entry(source).or_default();
            for (name, ms) in tests {
                if let Some(ms) = ms {
                    records.entry(name).or_default().push(ms);
                }
            }
        }
    }
    Ok(history
        .into_iter()
        .map(|(source, tests)| {
            let medians = tests
                .into_iter()
                .map(|(name, mut times)| {
                    let max = usize::from(database::queries::ci_runs::MAIN_TEST_JOBS_MAX.get());
                    assert!((1..=max).contains(&times.len()));
                    times.sort_unstable();
                    let middle = times.len() / 2;
                    (name, u32::midpoint(times[(times.len() - 1) / 2], times[middle]))
                })
                .collect();
            (source, medians)
        })
        .collect())
}

type JobAttempt = (database::types::JobId, database::types::NonNegativeSmallint);
type Cache = indexmap::IndexMap<(database::types::JobId, i16), std::sync::Arc<[Suite]>>;

struct Reader {
    pool: database::Pool,
    cache: tokio::sync::Mutex<Cache>,
    scan_lock: tokio::sync::Mutex<()>,
}

#[derive(Clone)]
pub struct Reports {
    reader: std::sync::Arc<Reader>,
    finished: tokio::sync::mpsc::Sender<JobAttempt>,
}

impl Reports {
    #[must_use]
    pub fn new(pool: database::Pool) -> Self {
        let (finished, mut queue) = tokio::sync::mpsc::channel(64);
        let reader = std::sync::Arc::new(Reader {
            pool,
            cache: tokio::sync::Mutex::default(),
            scan_lock: tokio::sync::Mutex::default(),
        });
        let background = std::sync::Arc::clone(&reader);
        tokio::spawn(async move {
            while let Some(key) = queue.recv().await {
                if let Err(error) =
                    database::within(database::Budget::of(2), background.read(key)).await
                {
                    tracing::warn!(%error, job_id = *key.0, "could not read nextest results");
                }
            }
        });
        Self { reader, finished }
    }

    pub fn job_finished(
        &self,
        job_id: database::types::JobId,
        attempt: database::types::NonNegativeSmallint,
    ) {
        if self.finished.try_send((job_id, attempt)).is_err() {
            tracing::debug!(job_id = *job_id, "deferring test timings until the job is viewed");
        }
    }

    pub async fn for_job(
        &self,
        job_id: database::types::JobId,
        attempt: database::types::NonNegativeSmallint,
    ) -> Result<std::sync::Arc<[Suite]>, database::Error> {
        self.reader.read((job_id, attempt)).await
    }
}

impl Reader {
    async fn read(&self, key: JobAttempt) -> Result<std::sync::Arc<[Suite]>, database::Error> {
        let (job_id, attempt) = key;
        let cache_key = (job_id, *attempt);
        let mut cached = self.cache.lock().await.get(&cache_key).cloned();
        let scan_guard = if cached.is_none() {
            let guard = self.scan_lock.lock().await;
            cached = self.cache.lock().await.get(&cache_key).cloned();
            Some(guard)
        } else {
            None
        };
        let hit = cached.is_some();
        let collect = self.pool.read(async move |connection| {
            let Some(job) =
                database::queries::ci_runs::finished_test_job(connection, job_id, attempt).await?
            else {
                return Ok(None);
            };
            let suites = if let Some(suites) = &cached {
                std::sync::Arc::clone(suites)
            } else {
                scan(connection, &job, &mut Samples::new()).await?.into()
            };
            Ok(Some((job, suites)))
        });
        let Some((job, mut suites)) = collect.await? else { return Ok(std::sync::Arc::default()) };
        if hit {
            return Ok(suites);
        }
        if !suites.is_empty() {
            let mut names = Samples::new();
            for suite in suites.iter() {
                let tests = names.entry(suite.source.clone()).or_default();
                tests.extend(suite.slowest.iter().map(|test| (test.name.clone(), None)));
            }
            let comparison =
                self.pool.read(async move |connection| compare(connection, &job, &names).await);
            match comparison.await {
                Ok(medians) => {
                    for suite in std::sync::Arc::make_mut(&mut suites) {
                        let Some(tests) = medians.get(&suite.source) else { continue };
                        for test in &mut suite.slowest {
                            test.main_ms = tests.get(&test.name).copied();
                        }
                    }
                },
                Err(error) => {
                    tracing::warn!(%error, job_id = *job_id, "could not read main test timings");
                    return Ok(suites);
                },
            }
        }
        let mut cache = self.cache.lock().await;
        if cache.len() == CACHED_JOBS {
            cache.shift_remove_index(0);
        }
        cache.insert(cache_key, std::sync::Arc::clone(&suites));
        drop(cache);
        drop(scan_guard);
        Ok(suites)
    }
}
