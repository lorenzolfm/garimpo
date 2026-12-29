pub const CONTEXT_FILE_BYTES_MAX: usize = 32 * 1024;

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContextFileFetch {
    Loaded(String),
    Missing,
    Oversized { bytes: Option<usize> },
    Unreadable,
}

pub type BranchHeadFuture<'a> =
    std::pin::Pin<Box<dyn Future<Output = Option<database::types::Commit>> + Send + 'a>>;

pub type ContextFileFuture<'a> =
    std::pin::Pin<Box<dyn Future<Output = ContextFileFetch> + Send + 'a>>;

pub trait ContextFileReader: Send + Sync + 'static {
    fn resolve_default_branch_head<'a>(
        &'a self,
        owner: &'a database::types::GithubLogin,
        repository: &'a database::types::GithubRepoName,
        installation_id: Option<database::types::PositiveBigint>,
        default_branch: &'a str,
    ) -> BranchHeadFuture<'a>;

    fn fetch_context_file<'a>(
        &'a self,
        owner: &'a database::types::GithubLogin,
        repository: &'a database::types::GithubRepoName,
        installation_id: Option<database::types::PositiveBigint>,
        file_path: &'a str,
        commit_sha: database::types::Commit,
        max_bytes: usize,
    ) -> ContextFileFuture<'a>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedRepoFile {
    pub commit_sha: database::types::Commit,
    pub body: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoadedContextFiles {
    pub recorded: Vec<database::queries::analyses::NewContextFile>,
    pub bodies: std::collections::BTreeMap<database::types::Uuidv7, LoadedRepoFile>,
}

fn byte_len(len: usize) -> Option<database::types::NonNegativeInteger> {
    i32::try_from(len)
        .ok()
        .and_then(|value| database::types::NonNegativeInteger::try_from(value).ok())
}

pub async fn load_for_run(
    reader: Option<&dyn ContextFileReader>,
    repo: &database::queries::loops::ProjectRepo,
    context: &[database::queries::loops::ContextItem],
) -> LoadedContextFiles {
    let repo_items: Vec<&database::queries::loops::ContextItem> = context
        .iter()
        .filter(|item| item.kind == database::types::loops::ContextKind::RepoFile)
        .collect();
    if repo_items.is_empty() {
        return LoadedContextFiles::default();
    }

    let head_sha = match reader {
        Some(reader) => {
            reader
                .resolve_default_branch_head(
                    &repo.github_owner,
                    &repo.github_repo,
                    repo.installation_id,
                    repo.default_branch.as_ref(),
                )
                .await
        },
        None => None,
    };

    let mut loaded = LoadedContextFiles::default();
    for item in repo_items {
        let Some(file_path) = item.file_path.as_ref() else {
            continue;
        };
        let Some(commit_sha) = head_sha else {
            loaded.recorded.push(database::queries::analyses::NewContextFile {
                title: item.title.clone(),
                file_path: file_path.clone(),
                commit_sha: None,
                byte_len: None,
                status: database::types::loops::ContextFileStatus::Unreadable,
            });
            continue;
        };
        let Some(reader) = reader else {
            unreachable!("head_sha is only Some when reader is Some");
        };
        let fetched = reader
            .fetch_context_file(
                &repo.github_owner,
                &repo.github_repo,
                repo.installation_id,
                file_path.as_str(),
                commit_sha,
                CONTEXT_FILE_BYTES_MAX,
            )
            .await;
        match fetched {
            ContextFileFetch::Loaded(raw) => {
                if raw.len() > CONTEXT_FILE_BYTES_MAX {
                    loaded.recorded.push(database::queries::analyses::NewContextFile {
                        title: item.title.clone(),
                        file_path: file_path.clone(),
                        commit_sha: Some(commit_sha),
                        byte_len: byte_len(raw.len()),
                        status: database::types::loops::ContextFileStatus::Oversized,
                    });
                    continue;
                }
                let size = raw.len();
                let redacted = sentinel::redact::redact(&raw).text;
                loaded.recorded.push(database::queries::analyses::NewContextFile {
                    title: item.title.clone(),
                    file_path: file_path.clone(),
                    commit_sha: Some(commit_sha),
                    byte_len: byte_len(size),
                    status: database::types::loops::ContextFileStatus::Loaded,
                });
                loaded.bodies.insert(item.public_id, LoadedRepoFile { commit_sha, body: redacted });
            },
            ContextFileFetch::Missing => {
                loaded.recorded.push(database::queries::analyses::NewContextFile {
                    title: item.title.clone(),
                    file_path: file_path.clone(),
                    commit_sha: Some(commit_sha),
                    byte_len: None,
                    status: database::types::loops::ContextFileStatus::Missing,
                });
            },
            ContextFileFetch::Oversized { bytes } => {
                loaded.recorded.push(database::queries::analyses::NewContextFile {
                    title: item.title.clone(),
                    file_path: file_path.clone(),
                    commit_sha: Some(commit_sha),
                    byte_len: bytes.and_then(byte_len),
                    status: database::types::loops::ContextFileStatus::Oversized,
                });
            },
            ContextFileFetch::Unreadable => {
                loaded.recorded.push(database::queries::analyses::NewContextFile {
                    title: item.title.clone(),
                    file_path: file_path.clone(),
                    commit_sha: Some(commit_sha),
                    byte_len: None,
                    status: database::types::loops::ContextFileStatus::Unreadable,
                });
            },
        }
    }
    loaded
}

#[cfg(test)]
mod tests {
    struct FakeReader {
        head: Option<database::types::Commit>,
        files: std::collections::BTreeMap<String, super::ContextFileFetch>,
    }

    impl super::ContextFileReader for FakeReader {
        fn resolve_default_branch_head<'a>(
            &'a self,
            _owner: &'a database::types::GithubLogin,
            _repository: &'a database::types::GithubRepoName,
            _installation_id: Option<database::types::PositiveBigint>,
            _default_branch: &'a str,
        ) -> super::BranchHeadFuture<'a> {
            let head = self.head;
            Box::pin(async move { head })
        }

        fn fetch_context_file<'a>(
            &'a self,
            _owner: &'a database::types::GithubLogin,
            _repository: &'a database::types::GithubRepoName,
            _installation_id: Option<database::types::PositiveBigint>,
            file_path: &'a str,
            _commit_sha: database::types::Commit,
            _max_bytes: usize,
        ) -> super::ContextFileFuture<'a> {
            let fetched =
                self.files.get(file_path).cloned().unwrap_or(super::ContextFileFetch::Missing);
            Box::pin(async move { fetched })
        }
    }

    fn repo() -> database::queries::loops::ProjectRepo {
        database::queries::loops::ProjectRepo {
            github_owner: "acme".try_into().unwrap(),
            github_repo: "elo".try_into().unwrap(),
            installation_id: Some(database::types::PositiveBigint::try_from(1).unwrap()),
            default_branch: "main".to_owned().try_into().unwrap(),
        }
    }

    fn repo_item(
        id: &str,
        title: &str,
        path: &str,
        as_instruction: bool,
    ) -> database::queries::loops::ContextItem {
        database::queries::loops::ContextItem {
            public_id: id.parse().unwrap(),
            kind: database::types::loops::ContextKind::RepoFile,
            title: title.try_into().unwrap(),
            url: None,
            body: None,
            file_path: Some(path.try_into().unwrap()),
            as_instruction,
        }
    }

    #[tokio::test]
    async fn loads_redacts_and_degrades_missing_or_oversized_files() {
        let sha: database::types::Commit =
            "8eb6fc8c243a142cb9cff81b559ad4b6ab2140a5".parse().unwrap();
        let mut files = std::collections::BTreeMap::new();
        let secret = format!("token = ghp_{}", "A1b2C3d4E5f6G7h8I9j0K1l2M3n4O5p6Q7r8");
        files.insert("AGENTS.md".to_owned(), super::ContextFileFetch::Loaded(secret));
        files.insert(
            "docs/large.md".to_owned(),
            super::ContextFileFetch::Oversized { bytes: Some(49_356) },
        );
        files.insert("docs/binary.bin".to_owned(), super::ContextFileFetch::Unreadable);
        let reader = FakeReader { head: Some(sha), files };
        let id_loaded = "0198b2f0-0000-7000-8000-000000000001";
        let id_missing = "0198b2f0-0000-7000-8000-000000000002";
        let id_oversized = "0198b2f0-0000-7000-8000-000000000003";
        let id_unreadable = "0198b2f0-0000-7000-8000-000000000004";
        let items = vec![
            repo_item(id_loaded, "Agent guidelines", "AGENTS.md", true),
            repo_item(id_missing, "Gone", "docs/missing.md", false),
            repo_item(id_oversized, "Big spec", "docs/large.md", false),
            repo_item(id_unreadable, "Binary", "docs/binary.bin", false),
        ];

        let loaded = super::load_for_run(Some(&reader), &repo(), &items).await;
        assert_eq!(loaded.recorded.len(), 4);
        assert_eq!(loaded.recorded[0].status, database::types::loops::ContextFileStatus::Loaded);
        assert_eq!(loaded.recorded[0].commit_sha, Some(sha));
        assert_eq!(loaded.recorded[1].status, database::types::loops::ContextFileStatus::Missing);
        assert_eq!(loaded.recorded[2].status, database::types::loops::ContextFileStatus::Oversized);
        assert_eq!(loaded.recorded[2].byte_len.map(|value| *value), Some(49_356));
        assert_eq!(
            loaded.recorded[3].status,
            database::types::loops::ContextFileStatus::Unreadable
        );
        assert_eq!(loaded.bodies.len(), 1);
        let body = &loaded.bodies[&id_loaded.parse().unwrap()].body;
        assert!(!body.contains("ghp_"), "{body}");
    }

    #[tokio::test]
    async fn enforces_size_limit_even_if_reader_returns_oversized_body() {
        let sha: database::types::Commit =
            "8eb6fc8c243a142cb9cff81b559ad4b6ab2140a5".parse().unwrap();
        let mut files = std::collections::BTreeMap::new();
        files.insert(
            "docs/big.md".to_owned(),
            super::ContextFileFetch::Loaded("a".repeat(super::CONTEXT_FILE_BYTES_MAX + 1)),
        );
        let reader = FakeReader { head: Some(sha), files };
        let items =
            vec![repo_item("0198b2f0-0000-7000-8000-000000000005", "Big", "docs/big.md", false)];

        let loaded = super::load_for_run(Some(&reader), &repo(), &items).await;
        assert_eq!(loaded.recorded[0].status, database::types::loops::ContextFileStatus::Oversized);
        assert!(loaded.bodies.is_empty());
    }
}
