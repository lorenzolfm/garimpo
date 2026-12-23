const FILE_BYTES_MAX: usize = 1024 * 1024;

fn unread(
    error: &crate::github::client::GithubError,
    needs: &'static str,
) -> features::integrations::Unread {
    tracing::warn!(%error, needs, "an integration's GitHub read failed");
    match error {
        crate::github::client::GithubError::HttpStatus { status: 404 | 410, .. } => {
            super::refused("GitHub has nothing there")
        },
        crate::github::client::GithubError::HttpStatus { status: 403 | 422, .. } => super::failed(
            format!("GitHub refused it: the garimpo App may lack the read permission for {needs}"),
        ),
        error => super::failed(error.operator_summary()),
    }
}

fn unreadable(error: integrations::github::Unreadable) -> features::integrations::Unread {
    super::failed(error.to_string())
}

const fn scope(needs: integrations::config::GithubRead) -> crate::github::client::RepoTokenScope {
    match needs {
        integrations::config::GithubRead::Issues => {
            crate::github::client::RepoTokenScope::IssuesRead
        },
        integrations::config::GithubRead::PullRequests => {
            crate::github::client::RepoTokenScope::PullRequestsRead
        },
        integrations::config::GithubRead::Discussions => {
            crate::github::client::RepoTokenScope::DiscussionsRead
        },
        integrations::config::GithubRead::Releases | integrations::config::GithubRead::Files => {
            crate::github::client::RepoTokenScope::ContentsRead
        },
    }
}

struct Repo<'a> {
    client: &'a crate::github::client::Client,
    repository: &'a features::integrations::Repository,
}

impl Repo<'_> {
    async fn read(
        &self,
        needs: integrations::config::GithubRead,
        path: &str,
        graphql: Option<&serde_json::Value>,
    ) -> Result<serde_json::Value, features::integrations::Unread> {
        let read = crate::github::client::RepoRead { scope: scope(needs), path, graphql };
        let features::integrations::Repository { owner, name, installation_id, .. } =
            self.repository;
        self.client
            .read_repository(owner, name, *installation_id, read)
            .await
            .map_err(|error| unread(&error, needs.label()))
    }

    fn path(&self, rest: &str) -> String {
        let features::integrations::Repository { owner, name, .. } = self.repository;
        format!("/repos/{}/{}/{rest}", owner.as_str(), name.as_str())
    }

    async fn list(
        &self,
        list: features::integrations::GithubList,
        limit: usize,
    ) -> Result<integrations::github::Listed, features::integrations::Unread> {
        let limit = limit.min(integrations::github::LISTED_MAX);
        let one_more = limit + 1;
        let sorted = "sort=updated&direction=desc";
        let path = match list {
            features::integrations::GithubList::Issues(state) => {
                let per_page = integrations::github::FETCHED_PER_LIST;
                let state = state.as_str();
                self.path(&format!("issues?state={state}&{sorted}&per_page={per_page}"))
            },
            features::integrations::GithubList::PullRequests(state) => {
                let state = state.as_str();
                self.path(&format!("pulls?state={state}&{sorted}&per_page={one_more}"))
            },
            features::integrations::GithubList::Releases => {
                self.path(&format!("releases?per_page={one_more}"))
            },
            features::integrations::GithubList::Discussions => {
                let features::integrations::Repository { owner, name, .. } = self.repository;
                let query = integrations::github::discussions_query(owner, name, one_more);
                let answer = self.read(list.needs(), "/graphql", Some(&query)).await?;
                return integrations::github::parse_discussions(answer, limit)
                    .map_err(|_| discussions_unreadable());
            },
        };
        let answer = self.read(list.needs(), &path, None).await?;
        integrations::github::parse_list(answer, limit).map_err(unreadable)
    }

    async fn one(
        &self,
        thread: features::integrations::GithubThread,
        number: std::num::NonZeroU32,
    ) -> Result<features::integrations::GithubAnswer, features::integrations::Unread> {
        let needs = thread.needs();
        let path = match thread {
            features::integrations::GithubThread::Issue => format!("issues/{number}"),
            features::integrations::GithubThread::PullRequest => format!("pulls/{number}"),
            features::integrations::GithubThread::Discussion => {
                let features::integrations::Repository { owner, name, .. } = self.repository;
                let query = integrations::github::discussion_query(owner, name, number.get());
                let answer = self.read(needs, "/graphql", Some(&query)).await?;
                let (item, comments) = integrations::github::parse_discussion(answer)
                    .map_err(|_| discussions_unreadable())?;
                let item = Box::new(item);
                return Ok(features::integrations::GithubAnswer::One { item, comments });
            },
        };
        let answer = self.read(needs, &self.path(&path), None).await?;
        let item = integrations::github::parse_one(answer)
            .map_err(|_| super::refused(format!("{number} isn't one of the {}", needs.label())))?;
        let per_page = integrations::github::COMMENTS_MAX;
        let path = self.path(&format!("issues/{number}/comments?per_page={per_page}"));
        let answer = self.read(needs, &path, None).await?;
        let comments = integrations::github::parse_comments(answer).map_err(unreadable)?;
        Ok(features::integrations::GithubAnswer::One { item: Box::new(item), comments })
    }

    async fn file(
        &self,
        path: &str,
    ) -> Result<features::integrations::GithubAnswer, features::integrations::Unread> {
        let features::integrations::Repository { owner, name, installation_id, default_branch } =
            self.repository;
        let fetched = self
            .client
            .fetch_repo_file(owner, name, *installation_id, path, default_branch, FILE_BYTES_MAX)
            .await
            .map_err(|error| unread(&error, "contents"))?;
        match fetched.file {
            crate::github::client::RepoFileLookup::Found(text) => {
                Ok(features::integrations::GithubAnswer::File {
                    path: path.to_owned(),
                    text: integrations::github::file_text(&text),
                })
            },
            crate::github::client::RepoFileLookup::NotFound => {
                Err(super::refused("the default branch has no such file"))
            },
        }
    }
}

fn discussions_unreadable() -> features::integrations::Unread {
    super::failed(
        "GitHub gave no discussion: it doesn't exist, the repository has discussions off, or the \
         garimpo App lacks the read permission for discussions",
    )
}

pub(super) async fn read(
    client: &crate::github::client::Client,
    repository: &features::integrations::Repository,
    ask: &features::integrations::GithubAsk,
) -> Result<features::integrations::GithubAnswer, features::integrations::Unread> {
    let repo = Repo { client, repository };
    match ask {
        features::integrations::GithubAsk::List { list, limit } => {
            let found = repo.list(*list, usize::from(limit.get())).await?;
            Ok(features::integrations::GithubAnswer::List(found))
        },
        features::integrations::GithubAsk::One { thread, number } => {
            repo.one(*thread, *number).await
        },
        features::integrations::GithubAsk::File { path } => repo.file(path).await,
    }
}
