pub struct RunWatch;

impl crate::watch::Watch for RunWatch {
    const TOPIC: crate::watch::Topic = crate::watch::Topic::new("run");

    type Key = database::types::RunId;

    type Value = database::queries::ci_runs::RunWithJobs;

    fn key(text: &str) -> Option<Self::Key> {
        let raw: i64 = text.parse().ok()?;
        database::types::RunId::try_from(raw).ok()
    }

    fn format_key(key: &Self::Key) -> String {
        (**key).to_string()
    }

    async fn read(
        connection: &mut database::ReadConnection<'_>,
        keys: &[Self::Key],
    ) -> Result<crate::watch::Values<Self>, database::Error> {
        let runs = database::queries::ci_runs::read_runs_for_watch(connection, keys).await?;
        let mut out = Vec::with_capacity(runs.len());
        for run_with_jobs in runs {
            let version = u64::try_from(*run_with_jobs.run.version)
                .unwrap_or_else(|_| unreachable!("PositiveBigint fits in u64"));
            let run_id = run_with_jobs.run.id;
            out.push((
                run_id,
                crate::watch::Versioned {
                    version: crate::watch::Version::new(version),
                    value: run_with_jobs,
                },
            ));
        }
        Ok(out)
    }

    fn is_last(value: &Self::Value) -> bool {
        value.run.lifecycle.is_terminal()
    }
}

pub struct JobLogsWatch;

impl crate::watch::Watch for JobLogsWatch {
    const TOPIC: crate::watch::Topic = crate::watch::Topic::new("job-logs");

    type Key = database::types::JobId;

    type Value = database::queries::ci_runs::JobLogCursor;

    fn key(text: &str) -> Option<Self::Key> {
        let raw: i64 = text.parse().ok()?;
        database::types::JobId::try_from(raw).ok()
    }

    fn format_key(key: &Self::Key) -> String {
        (**key).to_string()
    }

    async fn read(
        connection: &mut database::ReadConnection<'_>,
        keys: &[Self::Key],
    ) -> Result<crate::watch::Values<Self>, database::Error> {
        let cursors = database::queries::ci_runs::read_job_log_cursors(connection, keys).await?;
        let mut out = Vec::with_capacity(cursors.len());
        for (job_id, cursor) in cursors {
            let run_version = u64::try_from(*cursor.run_version)
                .unwrap_or_else(|_| unreachable!("PositiveBigint fits in u64"));
            let seq_part = cursor.latest_seq.map_or(0_u64, |seq| {
                u64::try_from(*seq)
                    .unwrap_or_else(|_| unreachable!("NonNegativeBigint fits in u64"))
                    .saturating_add(1)
            });
            let version = run_version.saturating_add(seq_part);
            out.push((
                job_id,
                crate::watch::Versioned {
                    version: crate::watch::Version::new(version),
                    value: cursor,
                },
            ));
        }
        Ok(out)
    }

    fn is_last(value: &Self::Value) -> bool {
        matches!(
            value.job_state,
            database::types::ci::JobState::Succeeded
                | database::types::ci::JobState::Failed
                | database::types::ci::JobState::Cancelled
                | database::types::ci::JobState::TimedOut
                | database::types::ci::JobState::WorkerLost
        )
    }
}
