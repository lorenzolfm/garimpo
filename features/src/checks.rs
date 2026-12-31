pub const ERROR_BYTES_MAX: usize = 4_096;
pub type SourceCheck = database::queries::source_checks::SourceCheck;
pub type Success = database::queries::source_checks::Success;

fn bounded(error: &str) -> database::types::NonEmptyText {
    let error = error.trim();
    let end = error.floor_char_boundary(ERROR_BYTES_MAX);
    crate::text::non_empty(error[..end].trim_end())
        .or_else(|| crate::text::non_empty("it gave no reason"))
        .unwrap_or_else(|| unreachable!("the fallback has text"))
}

pub async fn list(pool: &database::Pool) -> Result<Vec<SourceCheck>, database::Error> {
    let checks = pool
        .read(async |connection| database::queries::source_checks::list(connection).await)
        .await?;
    assert!(
        checks.windows(2).all(|pair| matches!(pair, [left, right] if left.source != right.source))
    );
    for check in &checks {
        assert!(check.checked_at.is_some() || check.failure.is_some());
    }
    Ok(checks)
}

pub async fn worked(pool: &database::Pool, success: Success) {
    let source = success.source();
    let recorded = pool
        .write(async move |connection| {
            database::queries::source_checks::record_success(connection, &success).await
        })
        .await;
    if let Err(error) = recorded {
        tracing::warn!(?source, %error, "couldn't record that a source was checked");
    }
}

pub async fn failed(
    pool: &database::Pool,
    source: database::types::inbox::CheckSource,
    error: &str,
) {
    let error = bounded(error);
    let recorded = pool
        .write(async move |connection| {
            database::queries::source_checks::record_failure(connection, source, &error).await
        })
        .await;
    if let Err(error) = recorded {
        tracing::warn!(?source, %error, "couldn't record that a source failed");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_long_error_is_cut_at_a_character_and_an_empty_one_still_says_something() {
        let long = "é".repeat(super::ERROR_BYTES_MAX);
        let cut = super::bounded(&long);
        assert_eq!(cut.len(), super::ERROR_BYTES_MAX);
        assert!(long.starts_with(&*cut));
        assert_eq!(&*super::bounded(" \n "), "it gave no reason");
    }

    #[tokio::test]
    async fn a_failing_source_keeps_its_last_good_check_and_since_when_it_fails() {
        let database = database::testing::test_database().await;
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap();
        let connections = std::num::NonZeroU16::new(2).unwrap();
        let pool = &database::testing::pool(database.url(), connections, wait).unwrap();
        let source = database::types::inbox::CheckSource::Insights;
        let read = async || {
            let checks = pool
                .read(async |connection| database::queries::source_checks::list(connection).await)
                .await
                .unwrap();
            checks.into_iter().next()
        };
        assert_eq!(read().await, None);

        super::worked(pool, super::Success::Insights).await;
        let first = read().await.unwrap();
        assert_eq!(first.failure, None);
        super::failed(pool, source, "GitHub timed out").await;
        let failing = read().await.unwrap();
        assert_eq!(failing.checked_at, first.checked_at);
        super::failed(pool, source, "GitHub said no").await;
        let still = read().await.unwrap();
        let (before, after) = (failing.failure.unwrap(), still.failure.unwrap());
        assert_eq!(before.since, after.since);
        assert_eq!(&*after.error, "GitHub said no");

        super::worked(pool, super::Success::Insights).await;
        let last = read().await.unwrap();
        assert_eq!(last.failure, None);
        assert!(last.checked_at > first.checked_at);
    }
}
