use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const JOB_PEAK_MEMORY_MIB_MAX: i32 = 1_048_576;
pub const JOB_CPU_TIME_MS_MAX: i64 = 5_529_600_000;
pub const JOB_CPU_CORES_MILLICORES_MAX: i32 = 256_000;
pub const JOB_WALL_TIME_MS_MAX: i64 = 172_800_000;

pub const DEFAULT_EXPECTED_MEMORY_MIB: u32 = 2_048;
pub const DEFAULT_EXPECTED_CORES_MILLICORES: u32 = 2_000;
pub const EXPECTED_SIZE_WINDOW: u16 = 20;
pub const EXPECTED_SIZE_LOOKBACK_DAYS: i64 = 30;
pub const EXPECTED_SIZE_KEYS_BATCH_MAX: usize = 512;

const EXPECTED_SIZE_WINDOW_NZ: std::num::NonZeroU16 =
    match std::num::NonZeroU16::new(EXPECTED_SIZE_WINDOW) {
        Some(value) => value,
        None => unreachable!(),
    };
const ATTEMPT_LOAD_CHUNK_MAX: usize = 64;

const _: () = assert!(JOB_PEAK_MEMORY_MIB_MAX > 0);
const _: () = assert!(JOB_CPU_TIME_MS_MAX > 0);
const _: () = assert!(JOB_CPU_CORES_MILLICORES_MAX > 0);
const _: () = assert!(JOB_WALL_TIME_MS_MAX > 0);
const _: () = assert!(DEFAULT_EXPECTED_MEMORY_MIB > 0);
const _: () = assert!(DEFAULT_EXPECTED_CORES_MILLICORES > 0);
const _: () = assert!(EXPECTED_SIZE_WINDOW > 0);
const _: () = assert!(EXPECTED_SIZE_LOOKBACK_DAYS > 0);
const _: () = assert!(EXPECTED_SIZE_KEYS_BATCH_MAX == 512);
const _: () = assert!(crate::queries::ci_runs::RUN_JOBS_MAX <= 512);
const _: () = assert!(ATTEMPT_LOAD_CHUNK_MAX == 64);
const _: () = assert!(crate::types::ci::JOB_MAX_ATTEMPTS_MAX <= 1_023);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct JobResourceUsage {
    peak_memory_mib: Option<crate::types::PositiveInteger>,
    cpu_time_ms: Option<crate::types::PositiveBigint>,
    cpu_cores_millicores: Option<crate::types::PositiveInteger>,
    wall_time_ms: Option<crate::types::PositiveBigint>,
}

impl JobResourceUsage {
    pub fn try_from_raw(
        peak_memory_mib: Option<u32>,
        cpu_time_ms: Option<u64>,
        cpu_cores_millicores: Option<u32>,
        wall_time_ms: Option<u64>,
    ) -> Result<Self, crate::types::ci::InvalidValue> {
        let peak_memory_mib = peak_memory_mib
            .map(|raw| {
                let value = i32::try_from(raw)
                    .ok()
                    .filter(|&v| v > 0 && v <= JOB_PEAK_MEMORY_MIB_MAX)
                    .ok_or_else(|| {
                        crate::types::ci::InvalidValue::new(
                            "peak_memory_mib must be in 1..=1048576",
                        )
                    })?;
                crate::types::PositiveInteger::try_from(value)
                    .map_err(|_| crate::types::ci::InvalidValue::new("peak_memory_mib invalid"))
            })
            .transpose()?;
        let cpu_time_ms = cpu_time_ms
            .map(|raw| {
                let value = i64::try_from(raw)
                    .ok()
                    .filter(|&v| v > 0 && v <= JOB_CPU_TIME_MS_MAX)
                    .ok_or_else(|| {
                        crate::types::ci::InvalidValue::new("cpu_time_ms must be in 1..=5529600000")
                    })?;
                crate::types::PositiveBigint::try_from(value)
                    .map_err(|_| crate::types::ci::InvalidValue::new("cpu_time_ms invalid"))
            })
            .transpose()?;
        let cpu_cores_millicores = cpu_cores_millicores
            .map(|raw| {
                let value = i32::try_from(raw)
                    .ok()
                    .filter(|&v| v > 0 && v <= JOB_CPU_CORES_MILLICORES_MAX)
                    .ok_or_else(|| {
                        crate::types::ci::InvalidValue::new(
                            "cpu_cores_millicores must be in 1..=256000",
                        )
                    })?;
                crate::types::PositiveInteger::try_from(value).map_err(|_| {
                    crate::types::ci::InvalidValue::new("cpu_cores_millicores invalid")
                })
            })
            .transpose()?;
        let wall_time_ms = wall_time_ms
            .map(|raw| {
                let value = i64::try_from(raw)
                    .ok()
                    .filter(|&v| v > 0 && v <= JOB_WALL_TIME_MS_MAX)
                    .ok_or_else(|| {
                        crate::types::ci::InvalidValue::new("wall_time_ms must be in 1..=172800000")
                    })?;
                crate::types::PositiveBigint::try_from(value)
                    .map_err(|_| crate::types::ci::InvalidValue::new("wall_time_ms invalid"))
            })
            .transpose()?;
        Ok(Self { peak_memory_mib, cpu_time_ms, cpu_cores_millicores, wall_time_ms })
    }

    fn from_columns(
        job_id: crate::types::JobId,
        peak_memory_mib: Option<crate::types::PositiveInteger>,
        cpu_time_ms: Option<crate::types::PositiveBigint>,
        cpu_cores_millicores: Option<crate::types::PositiveInteger>,
        wall_time_ms: Option<crate::types::PositiveBigint>,
    ) -> Result<Self, crate::Error> {
        let corrupt = |field: &str| {
            crate::Error::Query(diesel::result::Error::DeserializationError(
                format!("job {} has out-of-range {field}", *job_id).into(),
            ))
        };
        if peak_memory_mib.is_some_and(|v| *v > JOB_PEAK_MEMORY_MIB_MAX) {
            return Err(corrupt("peak_memory_mib"));
        }
        if cpu_time_ms.is_some_and(|v| *v > JOB_CPU_TIME_MS_MAX) {
            return Err(corrupt("cpu_time_ms"));
        }
        if cpu_cores_millicores.is_some_and(|v| *v > JOB_CPU_CORES_MILLICORES_MAX) {
            return Err(corrupt("cpu_cores_millicores"));
        }
        if wall_time_ms.is_some_and(|v| *v > JOB_WALL_TIME_MS_MAX) {
            return Err(corrupt("wall_time_ms"));
        }
        Ok(Self { peak_memory_mib, cpu_time_ms, cpu_cores_millicores, wall_time_ms })
    }

    #[must_use]
    pub const fn peak_memory_mib(self) -> Option<crate::types::PositiveInteger> {
        self.peak_memory_mib
    }

    #[must_use]
    pub const fn cpu_time_ms(self) -> Option<crate::types::PositiveBigint> {
        self.cpu_time_ms
    }

    #[must_use]
    pub const fn cpu_cores_millicores(self) -> Option<crate::types::PositiveInteger> {
        self.cpu_cores_millicores
    }

    #[must_use]
    pub const fn wall_time_ms(self) -> Option<crate::types::PositiveBigint> {
        self.wall_time_ms
    }

    #[must_use]
    pub fn with_wall_time_ms(self, wall_time_ms: Option<crate::types::PositiveBigint>) -> Self {
        if let Some(wall) = wall_time_ms {
            assert!(*wall <= JOB_WALL_TIME_MS_MAX, "wall_time_ms must be <= JOB_WALL_TIME_MS_MAX");
        }
        Self { wall_time_ms, ..self }
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.peak_memory_mib.is_none()
            && self.cpu_time_ms.is_none()
            && self.cpu_cores_millicores.is_none()
            && self.wall_time_ms.is_none()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpectedSizeSource {
    Default,
    Measured,
}

impl ExpectedSizeSource {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Measured => "measured",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpectedDimension {
    Default,
    Measured { value: std::num::NonZeroU32, sample_count: std::num::NonZeroU32 },
}

impl ExpectedDimension {
    #[must_use]
    pub const fn value_or(self, default: u32) -> u32 {
        match self {
            Self::Default => default,
            Self::Measured { value, .. } => value.get(),
        }
    }

    #[must_use]
    pub const fn sample_count(self) -> u32 {
        match self {
            Self::Default => 0,
            Self::Measured { sample_count, .. } => sample_count.get(),
        }
    }

    #[must_use]
    pub const fn source(self) -> ExpectedSizeSource {
        match self {
            Self::Default => ExpectedSizeSource::Default,
            Self::Measured { .. } => ExpectedSizeSource::Measured,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobExpectedSize {
    pub memory: ExpectedDimension,
    pub cores: ExpectedDimension,
}

impl JobExpectedSize {
    #[must_use]
    pub const fn default_slot() -> Self {
        Self { memory: ExpectedDimension::Default, cores: ExpectedDimension::Default }
    }

    #[must_use]
    pub const fn memory_mib(self) -> u32 {
        self.memory.value_or(DEFAULT_EXPECTED_MEMORY_MIB)
    }

    #[must_use]
    pub const fn cores_millicores(self) -> u32 {
        self.cores.value_or(DEFAULT_EXPECTED_CORES_MILLICORES)
    }

    #[must_use]
    pub const fn memory_sample_count(self) -> u32 {
        self.memory.sample_count()
    }

    #[must_use]
    pub const fn cores_sample_count(self) -> u32 {
        self.cores.sample_count()
    }

    #[must_use]
    pub const fn memory_source(self) -> ExpectedSizeSource {
        self.memory.source()
    }

    #[must_use]
    pub const fn cores_source(self) -> ExpectedSizeSource {
        self.cores.source()
    }
}

#[must_use]
pub fn p90_u32(samples: &mut [u32]) -> Option<u32> {
    if samples.is_empty() {
        return None;
    }
    samples.sort_unstable();
    let rank = (samples.len().saturating_mul(90)).div_ceil(100);
    let index = rank.saturating_sub(1);
    assert!(index < samples.len(), "p90 index must lie within sorted samples");
    Some(samples[index])
}

fn dimension_from_samples(samples: &mut [u32]) -> ExpectedDimension {
    let Some(raw_value) = p90_u32(samples) else {
        return ExpectedDimension::Default;
    };
    assert!(raw_value > 0, "expected size samples must be strictly positive");
    let value = std::num::NonZeroU32::new(raw_value)
        .unwrap_or_else(|| unreachable!("checked raw_value > 0"));
    let count_u32 = u32::try_from(samples.len()).unwrap_or(u32::MAX);
    let sample_count = std::num::NonZeroU32::new(count_u32)
        .unwrap_or_else(|| unreachable!("p90_u32 returned Some so samples is non-empty"));
    ExpectedDimension::Measured { value, sample_count }
}

#[must_use]
pub fn compute_expected_size_from_samples(
    memory_samples: &mut [u32],
    cores_samples: &mut [u32],
) -> JobExpectedSize {
    let expected = JobExpectedSize {
        memory: dimension_from_samples(memory_samples),
        cores: dimension_from_samples(cores_samples),
    };
    assert!(expected.memory_mib() > 0);
    assert!(expected.cores_millicores() > 0);
    expected
}

pub type JobMeasuredSizes = std::collections::BTreeMap<crate::types::JobId, JobResourceUsage>;
pub type JobExpectedSizes =
    std::collections::BTreeMap<(crate::types::JobName, crate::types::WorkerArch), JobExpectedSize>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordableAttemptOutcome {
    Succeeded,
    Failed,
    Cancelled,
    TimedOut,
    Crashed,
    Incomplete,
    Preempted,
}

impl RecordableAttemptOutcome {
    #[must_use]
    pub const fn try_from_job_state(state: crate::types::JobState) -> Option<Self> {
        match state {
            crate::types::JobState::Succeeded => Some(Self::Succeeded),
            crate::types::JobState::Failed => Some(Self::Failed),
            crate::types::JobState::Cancelled => Some(Self::Cancelled),
            crate::types::JobState::TimedOut => Some(Self::TimedOut),
            crate::types::JobState::Crashed => Some(Self::Crashed),
            crate::types::JobState::Incomplete => Some(Self::Incomplete),
            crate::types::JobState::Preempted => Some(Self::Preempted),
            crate::types::JobState::Queued
            | crate::types::JobState::Leased
            | crate::types::JobState::Running
            | crate::types::JobState::Stopping
            | crate::types::JobState::WorkerLost => None,
        }
    }

    #[must_use]
    pub const fn into_job_state(self) -> crate::types::JobState {
        match self {
            Self::Succeeded => crate::types::JobState::Succeeded,
            Self::Failed => crate::types::JobState::Failed,
            Self::Cancelled => crate::types::JobState::Cancelled,
            Self::TimedOut => crate::types::JobState::TimedOut,
            Self::Crashed => crate::types::JobState::Crashed,
            Self::Incomplete => crate::types::JobState::Incomplete,
            Self::Preempted => crate::types::JobState::Preempted,
        }
    }
}

pub struct RecordJobAttemptResourcesInput<'a> {
    pub job_id: crate::types::JobId,
    pub attempt: crate::types::PositiveSmallint,
    pub project_id: crate::types::ProjectId,
    pub job_name: &'a crate::types::JobName,
    pub required_arch: crate::types::WorkerArch,
    pub job_kind: crate::types::JobKind,
    pub worker_id: crate::types::WorkerId,
    pub outcome: RecordableAttemptOutcome,
    pub is_default_branch: bool,
    pub from_cache: bool,
    pub usage: JobResourceUsage,
    pub recorded_at: time::OffsetDateTime,
}

pub async fn record_job_attempt_resources(
    connection: &mut crate::WriteConnection<'_>,
    input: &RecordJobAttemptResourcesInput<'_>,
) -> Result<(), crate::Error> {
    diesel::insert_into(crate::schema::job_attempt_resources::table)
        .values((
            crate::schema::job_attempt_resources::job_id.eq(input.job_id),
            crate::schema::job_attempt_resources::attempt.eq(input.attempt),
            crate::schema::job_attempt_resources::project_id.eq(input.project_id),
            crate::schema::job_attempt_resources::job_name.eq(input.job_name),
            crate::schema::job_attempt_resources::required_arch.eq(input.required_arch),
            crate::schema::job_attempt_resources::job_kind.eq(input.job_kind),
            crate::schema::job_attempt_resources::worker_id.eq(input.worker_id),
            crate::schema::job_attempt_resources::outcome.eq(input.outcome.into_job_state()),
            crate::schema::job_attempt_resources::is_default_branch.eq(input.is_default_branch),
            crate::schema::job_attempt_resources::from_cache.eq(input.from_cache),
            crate::schema::job_attempt_resources::peak_memory_mib.eq(input.usage.peak_memory_mib()),
            crate::schema::job_attempt_resources::cpu_time_ms.eq(input.usage.cpu_time_ms()),
            crate::schema::job_attempt_resources::cpu_cores_millicores
                .eq(input.usage.cpu_cores_millicores()),
            crate::schema::job_attempt_resources::wall_time_ms.eq(input.usage.wall_time_ms()),
            crate::schema::job_attempt_resources::recorded_at.eq(input.recorded_at),
        ))
        .on_conflict((
            crate::schema::job_attempt_resources::job_id,
            crate::schema::job_attempt_resources::attempt,
        ))
        .do_nothing()
        .execute_any(connection)
        .await?;
    Ok(())
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::job_attempt_resources, check_for_backend(diesel::pg::Pg))]
struct AttemptResourceRow {
    job_id: crate::types::JobId,
    attempt: crate::types::PositiveSmallint,
    peak_memory_mib: Option<crate::types::PositiveInteger>,
    cpu_time_ms: Option<crate::types::PositiveBigint>,
    cpu_cores_millicores: Option<crate::types::PositiveInteger>,
    wall_time_ms: Option<crate::types::PositiveBigint>,
}

pub async fn load_measured_sizes_for_jobs(
    connection: &mut crate::ReadConnection<'_>,
    targets: &[(crate::types::JobId, crate::types::NonNegativeSmallint)],
) -> Result<JobMeasuredSizes, crate::Error> {
    if targets.is_empty() {
        return Ok(JobMeasuredSizes::new());
    }
    let expected_attempt: std::collections::BTreeMap<crate::types::JobId, i16> = targets
        .iter()
        .filter(|(_, attempt)| **attempt > 0)
        .map(|(job_id, attempt)| (*job_id, **attempt))
        .collect();
    if expected_attempt.is_empty() {
        return Ok(JobMeasuredSizes::new());
    }
    let job_ids: Vec<crate::types::JobId> = expected_attempt.keys().copied().collect();
    let max_per_chunk = u16::try_from(
        ATTEMPT_LOAD_CHUNK_MAX
            * usize::try_from(crate::types::ci::JOB_MAX_ATTEMPTS_MAX)
                .unwrap_or_else(|_| unreachable!("JOB_MAX_ATTEMPTS_MAX is positive")),
    )
    .unwrap_or_else(|_| unreachable!("chunk bound fits in u16"));
    let mut results = JobMeasuredSizes::new();
    for chunk in job_ids.chunks(ATTEMPT_LOAD_CHUNK_MAX) {
        let rows: Vec<AttemptResourceRow> = crate::schema::job_attempt_resources::table
            .filter(crate::schema::job_attempt_resources::job_id.eq_any(chunk))
            .select(AttemptResourceRow::as_select())
            .load_at_most(connection, max_per_chunk)
            .await?;
        for row in rows {
            if expected_attempt.get(&row.job_id).copied() == Some(*row.attempt) {
                let usage = JobResourceUsage::from_columns(
                    row.job_id,
                    row.peak_memory_mib,
                    row.cpu_time_ms,
                    row.cpu_cores_millicores,
                    row.wall_time_ms,
                )?;
                if !usage.is_empty() {
                    results.insert(row.job_id, usage);
                }
            }
        }
    }
    Ok(results)
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::job_attempt_resources, check_for_backend(diesel::pg::Pg))]
struct ExpectedSampleRow {
    peak_memory_mib: Option<crate::types::PositiveInteger>,
    cpu_cores_millicores: Option<crate::types::PositiveInteger>,
}

pub async fn load_expected_sizes(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    keys: &[(crate::types::JobName, crate::types::WorkerArch)],
) -> Result<JobExpectedSizes, crate::Error> {
    if keys.is_empty() {
        return Ok(JobExpectedSizes::new());
    }
    let unique: std::collections::BTreeSet<(crate::types::JobName, crate::types::WorkerArch)> =
        keys.iter().cloned().collect();
    assert!(
        unique.len() <= EXPECTED_SIZE_KEYS_BATCH_MAX,
        "load_expected_sizes exceeded EXPECTED_SIZE_KEYS_BATCH_MAX: {}",
        unique.len()
    );
    let cutoff = connection.now().get() - time::Duration::days(EXPECTED_SIZE_LOOKBACK_DAYS);
    let mut results = JobExpectedSizes::new();
    for (job_name, required_arch) in unique {
        let rows: Vec<ExpectedSampleRow> = crate::schema::job_attempt_resources::table
            .filter(crate::schema::job_attempt_resources::project_id.eq(project_id))
            .filter(crate::schema::job_attempt_resources::job_name.eq(&job_name))
            .filter(crate::schema::job_attempt_resources::required_arch.eq(required_arch))
            .filter(
                crate::schema::job_attempt_resources::outcome.eq(crate::types::JobState::Succeeded),
            )
            .filter(crate::schema::job_attempt_resources::is_default_branch.eq(true))
            .filter(crate::schema::job_attempt_resources::from_cache.eq(false))
            .filter(crate::schema::job_attempt_resources::recorded_at.ge(cutoff))
            .select(ExpectedSampleRow::as_select())
            .order((
                crate::schema::job_attempt_resources::recorded_at.desc(),
                crate::schema::job_attempt_resources::job_id.desc(),
            ))
            .load_up_to(connection, EXPECTED_SIZE_WINDOW_NZ)
            .await?;
        let mut memory_samples = Vec::with_capacity(rows.len());
        let mut cores_samples = Vec::with_capacity(rows.len());
        for row in rows {
            if let Some(mem) = row.peak_memory_mib {
                let value =
                    u32::try_from(*mem).unwrap_or_else(|_| unreachable!("PositiveInteger > 0"));
                memory_samples.push(value);
            }
            if let Some(cores) = row.cpu_cores_millicores {
                let value =
                    u32::try_from(*cores).unwrap_or_else(|_| unreachable!("PositiveInteger > 0"));
                cores_samples.push(value);
            }
        }
        let expected = compute_expected_size_from_samples(&mut memory_samples, &mut cores_samples);
        results.insert((job_name, required_arch), expected);
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    #[test]
    fn p90_nearest_rank_handles_edge_sizes() {
        assert_eq!(crate::queries::job_resources::p90_u32(&mut []), None);
        assert_eq!(crate::queries::job_resources::p90_u32(&mut [512]), Some(512));
        assert_eq!(crate::queries::job_resources::p90_u32(&mut [100, 500]), Some(500));
        let mut ten = [10, 20, 30, 40, 50, 60, 70, 80, 90, 100];
        assert_eq!(crate::queries::job_resources::p90_u32(&mut ten), Some(90));
        let mut twenty: Vec<u32> = (1..=20).map(|n| n * 100).collect();
        twenty.reverse();
        assert_eq!(crate::queries::job_resources::p90_u32(&mut twenty), Some(1800));
    }

    #[test]
    fn expected_size_falls_back_per_dimension_to_default() {
        let empty =
            crate::queries::job_resources::compute_expected_size_from_samples(&mut [], &mut []);
        assert_eq!(empty, crate::queries::job_resources::JobExpectedSize::default_slot());

        let mem_only = crate::queries::job_resources::compute_expected_size_from_samples(
            &mut [4096, 2048],
            &mut [],
        );
        assert_eq!(mem_only.memory_mib(), 4096);
        assert_eq!(mem_only.memory_sample_count(), 2);
        assert_eq!(
            mem_only.memory_source(),
            crate::queries::job_resources::ExpectedSizeSource::Measured
        );
        assert_eq!(
            mem_only.cores_millicores(),
            crate::queries::job_resources::DEFAULT_EXPECTED_CORES_MILLICORES
        );
        assert_eq!(mem_only.cores_sample_count(), 0);
        assert_eq!(
            mem_only.cores_source(),
            crate::queries::job_resources::ExpectedSizeSource::Default
        );
    }

    #[test]
    fn resource_usage_rejects_zero_and_out_of_range() {
        assert!(
            crate::queries::job_resources::JobResourceUsage::try_from_raw(
                Some(0),
                None,
                None,
                None
            )
            .is_err()
        );
        assert!(
            crate::queries::job_resources::JobResourceUsage::try_from_raw(
                None,
                Some(0),
                None,
                None
            )
            .is_err()
        );
        assert!(
            crate::queries::job_resources::JobResourceUsage::try_from_raw(
                None,
                None,
                Some(0),
                None
            )
            .is_err()
        );
        assert!(
            crate::queries::job_resources::JobResourceUsage::try_from_raw(
                None,
                None,
                None,
                Some(0)
            )
            .is_err()
        );
        assert!(
            crate::queries::job_resources::JobResourceUsage::try_from_raw(
                Some(2_000_000),
                None,
                None,
                None
            )
            .is_err()
        );
        let ok = crate::queries::job_resources::JobResourceUsage::try_from_raw(
            Some(512),
            Some(2_500),
            Some(1_500),
            Some(1_800),
        )
        .unwrap();
        assert_eq!(ok.peak_memory_mib().map(|v| *v), Some(512));
        assert_eq!(ok.cpu_time_ms().map(|v| *v), Some(2_500));
        assert_eq!(ok.cpu_cores_millicores().map(|v| *v), Some(1_500));
        assert_eq!(ok.wall_time_ms().map(|v| *v), Some(1_800));
    }
}
