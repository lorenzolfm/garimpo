use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::expression_methods::NullableExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

pub const PER_JOB_MAX: i16 = 2;
pub const PER_RUN_MAX: u16 = 20;
pub const PER_PROJECT_HOUR_MAX: u16 = 60;
pub const NETWORK_DELAYS: [time::Duration; 2] =
    [time::Duration::seconds(30), time::Duration::minutes(2)];
pub const AVOID_WORKER_FOR: time::Duration = time::Duration::minutes(5);
pub const SAFE_TO_RETRY_KEY: &str = "safe_to_retry";

const BUDGET_WINDOW: time::Duration = time::Duration::hours(1);
const LINE_BYTES_MAX: usize = 512;
const EARLIER_ATTEMPTS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(4_096).unwrap();

const _: () = assert!(PER_JOB_MAX == 2 && NETWORK_DELAYS.len() == 2);
const _: () = assert!(PER_RUN_MAX < PER_PROJECT_HOUR_MAX);
const _: () = assert!(AVOID_WORKER_FOR.is_positive());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    SideEffects,
    RunBudget,
    ProjectBudget,
}

impl Refusal {
    #[must_use]
    pub fn note(self) -> String {
        match self {
            Self::SideEffects => "Not retried: this step had started, and `ci.toml` doesn't say \
                                  that it is safe to run again."
                .to_owned(),
            Self::RunBudget => {
                format!("Not retried: this run already used its {PER_RUN_MAX} automatic retries.")
            },
            Self::ProjectBudget => format!(
                "Not retried: this project already used its {PER_PROJECT_HOUR_MAX} automatic \
                 retries of the last hour.",
            ),
        }
    }

    #[must_use]
    pub fn add_to(
        self,
        summary: Option<&crate::types::SummaryMarkdown>,
    ) -> crate::types::SummaryMarkdown {
        let note = self.note();
        let text = match summary {
            None => note,
            Some(summary) => {
                let room = crate::types::SUMMARY_MARKDOWN_BYTES_MAX - note.len() - 2;
                let kept = summary.as_str();
                let kept = &kept[..kept.floor_char_boundary(room)];
                format!("{}\n\n{note}", kept.trim_end())
            },
        };
        crate::types::SummaryMarkdown::try_from(text)
            .unwrap_or_else(|error| unreachable!("the summary leaves room for the note: {error}"))
    }
}

pub(super) struct FailedAttempt<'a> {
    pub(super) kind: crate::types::JobKind,
    pub(super) spec_json: &'a serde_json::Value,
    pub(super) state: crate::types::JobState,
    pub(super) cause: crate::types::FailureCause,
    pub(super) automatic_retries: Option<crate::types::PositiveSmallint>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct AutomaticRetry {
    pub(super) count: crate::types::PositiveSmallint,
    pub(super) delay: Option<time::Duration>,
    pub(super) avoids_worker: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Decision {
    Retry(AutomaticRetry),
    No(Option<Refusal>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Budget {
    run_left: u16,
    project_left: u16,
}

impl Budget {
    pub(super) async fn load(
        connection: &mut crate::ReadConnection<'_>,
        run_id: crate::types::RunId,
        project_id: crate::types::ProjectId,
    ) -> Result<Self, crate::Error> {
        let of_run: Vec<crate::types::PositiveSmallint> = crate::schema::jobs::table
            .filter(crate::schema::jobs::run_id.eq(run_id))
            .filter(crate::schema::jobs::automatic_retries.is_not_null())
            .select(crate::schema::jobs::automatic_retries.assume_not_null())
            .load_at_most(connection, crate::queries::ci_runs::RUN_JOBS_MAX)
            .await?;
        let of_run: i64 = of_run.into_iter().map(|count| i64::from(*count)).sum();
        let since = connection.now().get() - BUDGET_WINDOW;
        let of_project: i64 = crate::schema::job_retries::table
            .inner_join(
                crate::schema::jobs::table
                    .on(crate::schema::jobs::id.eq(crate::schema::job_retries::job_id)),
            )
            .inner_join(
                crate::schema::runs::table
                    .on(crate::schema::runs::id.eq(crate::schema::jobs::run_id)),
            )
            .filter(crate::schema::job_retries::kind.eq(crate::types::RetryKind::Automatic))
            .filter(crate::schema::job_retries::retried_at.gt(since))
            .filter(crate::schema::runs::project_id.eq(project_id))
            .count()
            .load_one(connection)
            .await?;
        Ok(Self::with_used(of_run, of_project))
    }

    fn with_used(of_run: i64, of_project: i64) -> Self {
        let left = |cap: u16, used: i64| {
            assert!(used >= 0);
            cap.saturating_sub(u16::try_from(used).unwrap_or(u16::MAX))
        };
        Self {
            run_left: left(PER_RUN_MAX, of_run),
            project_left: left(PER_PROJECT_HOUR_MAX, of_project),
        }
    }

    const fn take(&mut self) -> Result<(), Refusal> {
        if self.run_left == 0 {
            return Err(Refusal::RunBudget);
        }
        if self.project_left == 0 {
            return Err(Refusal::ProjectBudget);
        }
        self.run_left -= 1;
        self.project_left -= 1;
        Ok(())
    }
}

#[must_use]
pub(super) const fn retries_on(cause: crate::types::FailureCause) -> bool {
    match cause {
        crate::types::FailureCause::Infrastructure | crate::types::FailureCause::Network => true,
        crate::types::FailureCause::Code
        | crate::types::FailureCause::Dependency
        | crate::types::FailureCause::Deploy
        | crate::types::FailureCause::Timeout
        | crate::types::FailureCause::Unknown => false,
    }
}

pub(super) fn may_run_again(
    kind: crate::types::JobKind,
    spec_json: &serde_json::Value,
    state: crate::types::JobState,
) -> bool {
    if kind != crate::types::JobKind::Step || state == crate::types::JobState::Leased {
        return true;
    }
    match spec_json.get(SAFE_TO_RETRY_KEY).and_then(serde_json::Value::as_bool) {
        Some(safe) => safe,
        None => {
            spec_json.get("retries").is_some()
                || !crate::queries::ci_runs::is_ci_toml_deploy_step(kind, spec_json)
        },
    }
}

pub(super) fn decide(attempt: &FailedAttempt<'_>, budget: &mut Budget) -> Decision {
    if attempt.kind.is_batch()
        || attempt.state == crate::types::JobState::Stopping
        || !retries_on(attempt.cause)
    {
        return Decision::No(None);
    }
    let used = attempt.automatic_retries.map_or(0, |count| *count);
    assert!((0..=PER_JOB_MAX).contains(&used));
    if used == PER_JOB_MAX {
        return Decision::No(None);
    }
    if !may_run_again(attempt.kind, attempt.spec_json, attempt.state) {
        return Decision::No(Some(Refusal::SideEffects));
    }
    if let Err(refusal) = budget.take() {
        return Decision::No(Some(refusal));
    }
    let count = crate::types::PositiveSmallint::try_from(used + 1)
        .unwrap_or_else(|_| unreachable!("one more than a count is positive"));
    let on_network = attempt.cause == crate::types::FailureCause::Network;
    let position = usize::try_from(used).unwrap_or_else(|_| unreachable!("a count fits"));
    Decision::Retry(AutomaticRetry {
        count,
        delay: on_network.then(|| NETWORK_DELAYS[position]),
        avoids_worker: !on_network,
    })
}

pub(super) struct NewRetry {
    pub(super) job_id: crate::types::JobId,
    pub(super) attempt: crate::types::NonNegativeSmallint,
    pub(super) kind: crate::types::RetryKind,
    pub(super) cause: crate::types::FailureCause,
    pub(super) line: Option<crate::types::NonEmptyText>,
    pub(super) worker_id: crate::types::WorkerId,
}

#[must_use]
pub(super) fn first_line(
    summary: Option<&crate::types::SummaryMarkdown>,
) -> Option<crate::types::NonEmptyText> {
    let line = summary?.as_str().lines().map(str::trim).find(|line| !line.is_empty())?;
    let line = line[..line.floor_char_boundary(LINE_BYTES_MAX)].trim_end();
    crate::types::NonEmptyText::try_from(line.to_owned()).ok()
}

pub(super) async fn record(
    connection: &mut crate::WriteConnection<'_>,
    retries: &[NewRetry],
) -> Result<(), crate::Error> {
    assert!(retries.len() <= usize::from(crate::queries::ci_runs::RUN_JOBS_MAX));
    if retries.is_empty() {
        return Ok(());
    }
    let now = connection.now();
    let rows: Vec<_> = retries
        .iter()
        .map(|retry| {
            assert!(*retry.attempt > 0);
            (
                crate::schema::job_retries::job_id.eq(retry.job_id),
                crate::schema::job_retries::attempt.eq(retry.attempt),
                crate::schema::job_retries::kind.eq(retry.kind),
                crate::schema::job_retries::cause.eq(retry.cause),
                crate::schema::job_retries::line.eq(retry.line.as_ref()),
                crate::schema::job_retries::worker_id.eq(retry.worker_id),
                crate::schema::job_retries::retried_at.eq(now),
            )
        })
        .collect();
    diesel::insert_into(crate::schema::job_retries::table)
        .values(rows)
        .execute_exact(connection, retries.len())
        .await
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetriedAttempt {
    pub job_id: crate::types::JobId,
    pub run_id: crate::types::RunId,
    pub job_name: crate::types::JobName,
    pub state: crate::types::TerminalJobState,
    pub cause: crate::types::FailureCause,
    pub kind: crate::types::RetryKind,
    pub worker_id: crate::types::WorkerId,
    pub retried_at: time::OffsetDateTime,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::job_retries)]
pub struct EarlierAttempt {
    pub job_id: crate::types::JobId,
    pub attempt: crate::types::NonNegativeSmallint,
    pub kind: crate::types::RetryKind,
    pub cause: crate::types::FailureCause,
    pub line: Option<crate::types::NonEmptyText>,
    #[diesel(select_expression = crate::schema::workers::name)]
    pub worker_name: crate::types::WorkerName,
    pub retried_at: time::OffsetDateTime,
}

pub type EarlierAttempts = std::collections::BTreeMap<crate::types::JobId, Vec<EarlierAttempt>>;

pub async fn of_runs(
    connection: &mut crate::ReadConnection<'_>,
    runs: &[crate::types::RunId],
) -> Result<EarlierAttempts, crate::Error> {
    if runs.is_empty() {
        return Ok(EarlierAttempts::new());
    }
    let newest_first: Vec<EarlierAttempt> = crate::schema::job_retries::table
        .inner_join(
            crate::schema::jobs::table
                .on(crate::schema::jobs::id.eq(crate::schema::job_retries::job_id)),
        )
        .inner_join(
            crate::schema::workers::table
                .on(crate::schema::workers::id.eq(crate::schema::job_retries::worker_id)),
        )
        .filter(crate::schema::jobs::run_id.eq_any(runs))
        .order((
            crate::schema::job_retries::retried_at.desc(),
            crate::schema::job_retries::job_id.desc(),
            crate::schema::job_retries::attempt.desc(),
        ))
        .select(EarlierAttempt::as_select())
        .load_up_to(connection, EARLIER_ATTEMPTS_MAX)
        .await?;
    let mut attempts = EarlierAttempts::new();
    for attempt in newest_first {
        attempts.entry(attempt.job_id).or_default().push(attempt);
    }
    for of_job in attempts.values_mut() {
        of_job.sort_unstable_by_key(|earlier| *earlier.attempt);
    }
    Ok(attempts)
}

pub async fn of_job(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
) -> Result<Vec<EarlierAttempt>, crate::Error> {
    let mut attempts: Vec<EarlierAttempt> = crate::schema::job_retries::table
        .inner_join(
            crate::schema::workers::table
                .on(crate::schema::workers::id.eq(crate::schema::job_retries::worker_id)),
        )
        .filter(crate::schema::job_retries::job_id.eq(job_id))
        .order((
            crate::schema::job_retries::attempt.asc(),
            crate::schema::job_retries::retried_at.asc(),
        ))
        .select(EarlierAttempt::as_select())
        .load_up_to(connection, EARLIER_ATTEMPTS_MAX)
        .await?;
    attempts.sort_unstable_by_key(|earlier| *earlier.attempt);
    Ok(attempts)
}

#[cfg(test)]
mod tests {
    fn summary(text: impl Into<String>) -> crate::types::SummaryMarkdown {
        crate::types::SummaryMarkdown::try_from(text.into()).unwrap()
    }

    #[test]
    fn a_note_always_fits_after_the_summary() {
        let refusal = crate::queries::retries::Refusal::RunBudget;
        let note = refusal.note();
        assert_eq!(refusal.add_to(None).as_str(), note);
        assert_eq!(refusal.add_to(Some(&summary("a\n"))).as_str(), format!("a\n\n{note}"));
        let longest = "é".repeat(crate::types::SUMMARY_MARKDOWN_BYTES_MAX / 2);
        let explained = refusal.add_to(Some(&summary(longest)));
        assert!(explained.as_str().starts_with("éé"));
        assert!(explained.as_str().ends_with(&format!("é\n\n{note}")));
    }

    #[test]
    fn the_first_line_is_the_first_one_with_text_and_is_short() {
        let first_line = |text: String| {
            crate::queries::retries::first_line(Some(&summary(text))).as_deref().map(str::to_owned)
        };
        assert_eq!(first_line("\n  \n  first \nsecond".to_owned()).as_deref(), Some("first"));
        assert_eq!(first_line(" \n\t".to_owned()), None);
        let line = first_line(format!("a{}", "é".repeat(600))).unwrap();
        assert_eq!(line.len(), 511);
        assert_eq!(crate::queries::retries::first_line(None), None);
    }
}
