#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullRequestState {
    Draft,
    Open,
    Merged,
    Closed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosingPullRequest {
    pub number: database::types::PositiveInteger,
    pub state: PullRequestState,
    pub merge: Option<Merge>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merge {
    pub at: time::OffsetDateTime,
    pub commit: Option<database::types::Commit>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackedIssue {
    pub is_open: bool,
    pub closed_by: Vec<ClosingPullRequest>,
}

pub type Tracking<'a> = std::pin::Pin<
    Box<dyn Future<Output = Result<TrackedIssue, crate::insights::IssueFetchError>> + Send + 'a>,
>;

pub trait IssueTracker: Send + Sync + 'static {
    fn track_issue<'a>(
        &'a self,
        owner: &'a database::types::GithubLogin,
        repo: &'a database::types::GithubRepoName,
        installation_id: Option<database::types::PositiveBigint>,
        issue_number: database::types::PositiveInteger,
    ) -> Tracking<'a>;
}

pub const TRANSACTIONS_MAX: u16 = 2;
pub(crate) const TRACKED_TOGETHER_MAX: usize = 8;
pub(crate) async fn together<T>(
    mut running: Vec<std::pin::Pin<Box<dyn Future<Output = T> + Send + '_>>>,
) -> Vec<T> {
    assert!(running.len() <= TRACKED_TOGETHER_MAX);
    let mut done: Vec<Option<T>> = running.iter().map(|_| None).collect();
    std::future::poll_fn(move |context| {
        for (future, done) in running.iter_mut().zip(&mut done) {
            if done.is_none()
                && let std::task::Poll::Ready(value) = future.as_mut().poll(context)
            {
                *done = Some(value);
            }
        }
        if done.iter().any(Option::is_none) {
            return std::task::Poll::Pending;
        }
        std::task::Poll::Ready(done.iter_mut().filter_map(Option::take).collect())
    })
    .await
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tracked {
    pub read: u32,
    pub moved: u32,
    pub errors: u32,
}

const fn known_state(state: PullRequestState) -> database::types::PullRequestState {
    match state {
        PullRequestState::Draft | PullRequestState::Open => database::types::PullRequestState::Open,
        PullRequestState::Merged => database::types::PullRequestState::Merged,
        PullRequestState::Closed => database::types::PullRequestState::Closed,
    }
}

pub async fn follow(
    pool: &database::Pool,
    tracker: &dyn IssueTracker,
) -> Result<Tracked, database::Error> {
    let mut totals = Tracked::default();
    let issues = pool
        .read(async move |connection| {
            database::queries::pull_requests::issues_to_follow(connection).await
        })
        .await?;
    let mut seen = Vec::new();
    for few in issues.chunks(TRACKED_TOGETHER_MAX) {
        let asked = few
            .iter()
            .map(|issue| {
                let (owner, repo) = (&issue.github_owner, &issue.github_repo);
                tracker.track_issue(owner, repo, issue.installation_id, issue.number)
            })
            .collect();
        for (issue, answer) in few.iter().zip(together(asked).await) {
            match answer {
                Ok(TrackedIssue { closed_by, .. }) => {
                    totals.read += 1;
                    let pulls = closed_by.into_iter().map(|pull| {
                        (issue.project_id, issue.number, pull.number, known_state(pull.state))
                    });
                    seen.extend(pulls);
                },
                Err(error) => {
                    totals.errors += 1;
                    let (owner, repo) = (&issue.github_owner, &issue.github_repo);
                    tracing::warn!(
                        owner = owner.as_str(),
                        repo = repo.as_str(),
                        issue = *issue.number,
                        %error,
                        "couldn't read the pull requests of an issue"
                    );
                },
            }
        }
    }
    if !seen.is_empty() {
        totals.moved += pool
            .write(async move |connection| {
                let mut moved = 0;
                for (project_id, issue, number, state) in &seen {
                    let changed = database::queries::pull_requests::record_of_issue(
                        connection,
                        *project_id,
                        *issue,
                        *number,
                        *state,
                    )
                    .await?;
                    moved += u32::from(changed);
                }
                Ok(moved)
            })
            .await?;
    }
    Ok(totals)
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn futures_run_together_and_answer_in_order() {
        let (send, receive) = tokio::sync::oneshot::channel();
        let first = Box::pin(async move { receive.await.unwrap() });
        let second = Box::pin(async move {
            send.send(1).unwrap();
            2
        });
        assert_eq!(super::together(vec![first, second]).await, [1, 2]);
    }
}
