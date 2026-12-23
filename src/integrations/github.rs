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

const fn scope(what: features::integrations::GithubThing) -> crate::github::client::RepoTokenScope {
    match what {
        features::integrations::GithubThing::Issue => {
            crate::github::client::RepoTokenScope::IssuesRead
        },
        features::integrations::GithubThing::PullRequest => {
            crate::github::client::RepoTokenScope::PullRequestsRead
        },
        features::integrations::GithubThing::Discussion => {
            crate::github::client::RepoTokenScope::DiscussionsRead
        },
        features::integrations::GithubThing::Release => {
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
        what: features::integrations::GithubThing,
        path: &str,
        graphql: Option<&serde_json::Value>,
    ) -> Result<serde_json::Value, features::integrations::Unread> {
        let read = crate::github::client::RepoRead { scope: scope(what), path, graphql };
        let features::integrations::Repository { owner, name, installation_id, .. } =
            self.repository;
        self.client
            .read_repository(owner, name, *installation_id, read)
            .await
            .map_err(|error| unread(&error, what.needs().label()))
    }

    fn path(&self, rest: &str) -> String {
        let features::integrations::Repository { owner, name, .. } = self.repository;
        format!("/repos/{}/{}/{rest}", owner.as_str(), name.as_str())
    }

    async fn list(
        &self,
        what: features::integrations::GithubThing,
        state: features::integrations::ItemState,
        limit: usize,
    ) -> Result<Vec<integrations::github::Item>, features::integrations::Unread> {
        let limit = limit.min(integrations::github::LISTED_MAX);
        let per_page = integrations::github::FETCHED_PER_LIST;
        let state = state.as_str();
        let sorted = "sort=updated&direction=desc";
        let path = match what {
            features::integrations::GithubThing::Issue => {
                self.path(&format!("issues?state={state}&{sorted}&per_page={per_page}"))
            },
            features::integrations::GithubThing::PullRequest => {
                self.path(&format!("pulls?state={state}&{sorted}&per_page={limit}"))
            },
            features::integrations::GithubThing::Release => {
                self.path(&format!("releases?per_page={limit}"))
            },
            features::integrations::GithubThing::Discussion => {
                let features::integrations::Repository { owner, name, .. } = self.repository;
                let query = integrations::github::discussions_query(owner, name, limit);
                let answer = self.read(what, "/graphql", Some(&query)).await?;
                return integrations::github::parse_discussions(answer, limit)
                    .map_err(|_| discussions_unreadable());
            },
        };
        let answer = self.read(what, &path, None).await?;
        integrations::github::parse_list(answer, limit).map_err(unreadable)
    }

    async fn one(
        &self,
        what: features::integrations::GithubThing,
        number: std::num::NonZeroU32,
    ) -> Result<features::integrations::GithubAnswer, features::integrations::Unread> {
        let path = match what {
            features::integrations::GithubThing::Issue => format!("issues/{number}"),
            features::integrations::GithubThing::PullRequest => format!("pulls/{number}"),
            features::integrations::GithubThing::Discussion => {
                let features::integrations::Repository { owner, name, .. } = self.repository;
                let query = integrations::github::discussion_query(owner, name, number.get());
                let answer = self.read(what, "/graphql", Some(&query)).await?;
                let (item, comments) = integrations::github::parse_discussion(answer)
                    .map_err(|_| discussions_unreadable())?;
                let item = Box::new(item);
                return Ok(features::integrations::GithubAnswer::One { item, comments });
            },
            features::integrations::GithubThing::Release => {
                return Err(super::refused("a release has no number: list the releases"));
            },
        };
        let answer = self.read(what, &self.path(&path), None).await?;
        let item = integrations::github::parse_one(answer).map_err(|_| {
            super::refused(format!("{number} isn't one of the {}", what.needs().label()))
        })?;
        let per_page = integrations::github::COMMENTS_MAX;
        let path = self.path(&format!("issues/{number}/comments?per_page={per_page}"));
        let answer = self.read(what, &path, None).await?;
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
        features::integrations::GithubAsk::List { what, state, limit } => {
            let found = repo.list(*what, *state, usize::from(limit.get())).await?;
            Ok(features::integrations::GithubAnswer::List(found))
        },
        features::integrations::GithubAsk::One { what, number } => repo.one(*what, *number).await,
        features::integrations::GithubAsk::File { path } => repo.file(path).await,
    }
}
