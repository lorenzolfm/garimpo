pub const CONTEXT_FILE_BYTES_MAX: usize = database::types::loops::CONTEXT_FILE_BYTES_MAX;
pub const CONTEXT_LOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

const _: () = assert!(CONTEXT_FILE_BYTES_MAX <= 0x7fff_ffff);
const _: () = assert!(!CONTEXT_LOAD_TIMEOUT.is_zero());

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

fn loaded_byte_len(len: usize) -> database::types::NonNegativeInteger {
    assert!(len <= CONTEXT_FILE_BYTES_MAX);
    byte_len(len)
        .unwrap_or_else(|| unreachable!("CONTEXT_FILE_BYTES_MAX fits in NonNegativeInteger"))
}

struct CachedFetch {
    outcome: database::queries::analyses::ContextFileOutcome,
    redacted_body: Option<String>,
}

pub async fn load_for_run(
    reader: Option<&dyn ContextFileReader>,
    repo: &database::queries::loops::ProjectRepo,
    context: &[database::queries::loops::ContextItem],
) -> LoadedContextFiles {
    load_for_run_within(reader, repo, context, CONTEXT_LOAD_TIMEOUT).await
}

async fn load_for_run_within(
    reader: Option<&dyn ContextFileReader>,
    repo: &database::queries::loops::ProjectRepo,
    context: &[database::queries::loops::ContextItem],
    timeout: std::time::Duration,
) -> LoadedContextFiles {
    assert!(context.len() <= usize::from(database::queries::loops::CONTEXT_ITEMS_PER_PROJECT_MAX));
    assert!(!timeout.is_zero());
    let repo_items: Vec<(
        database::types::Uuidv7,
        &database::types::loops::LoopName,
        &database::types::loops::ContextFilePath,
    )> = context
        .iter()
        .filter_map(|item| match &item.content {
            database::queries::loops::NewContext::RepoFile { file_path, .. } => {
                Some((item.public_id, &item.title, file_path))
            },
            database::queries::loops::NewContext::Link { .. }
            | database::queries::loops::NewContext::Note(_)
            | database::queries::loops::NewContext::Instruction(_)
            | database::queries::loops::NewContext::DesignSystem { .. } => None,
        })
        .collect();
    if repo_items.is_empty() {
        return LoadedContextFiles::default();
    }

    let deadline = tokio::time::Instant::now() + timeout;
    let Some(reader) = reader else {
        return all_unreadable(&repo_items, None);
    };
    let head_sha = match tokio::time::timeout_at(
        deadline,
        reader.resolve_default_branch_head(
            &repo.github_owner,
            &repo.github_repo,
            repo.installation_id,
            repo.default_branch.as_ref(),
        ),
    )
    .await
    {
        Ok(Some(sha)) => sha,
        Ok(None) => return all_unreadable(&repo_items, None),
        Err(_) => {
            tracing::warn!(
                owner = repo.github_owner.as_str(),
                repo = repo.github_repo.as_str(),
                "timed out resolving default branch head for loop context files"
            );
            return all_unreadable(&repo_items, None);
        },
    };

    let mut loaded = LoadedContextFiles::default();
    let mut cache: std::collections::BTreeMap<
        &database::types::loops::ContextFilePath,
        CachedFetch,
    > = std::collections::BTreeMap::new();
    let mut timed_out = false;
    for &(public_id, title, file_path) in &repo_items {
        if !cache.contains_key(file_path) {
            let fetched = if timed_out {
                ContextFileFetch::Unreadable
            } else if let Ok(fetched) = tokio::time::timeout_at(
                deadline,
                reader.fetch_context_file(
                    &repo.github_owner,
                    &repo.github_repo,
                    repo.installation_id,
                    file_path.as_str(),
                    head_sha,
                    CONTEXT_FILE_BYTES_MAX,
                ),
            )
            .await
            {
                fetched
            } else {
                timed_out = true;
                tracing::warn!(
                    owner = repo.github_owner.as_str(),
                    repo = repo.github_repo.as_str(),
                    file_path = file_path.as_str(),
                    "timed out loading loop context files"
                );
                ContextFileFetch::Unreadable
            };
            let entry = match fetched {
                ContextFileFetch::Loaded(raw) => {
                    if raw.len() > CONTEXT_FILE_BYTES_MAX {
                        CachedFetch {
                            outcome: database::queries::analyses::ContextFileOutcome::oversized(
                                head_sha,
                                byte_len(raw.len()),
                            ),
                            redacted_body: None,
                        }
                    } else {
                        let size = loaded_byte_len(raw.len());
                        let redacted = sentinel::redact::redact(&raw).text;
                        CachedFetch {
                            outcome: database::queries::analyses::ContextFileOutcome::loaded(
                                head_sha, size,
                            ),
                            redacted_body: Some(redacted),
                        }
                    }
                },
                ContextFileFetch::Missing => CachedFetch {
                    outcome: database::queries::analyses::ContextFileOutcome::Missing {
                        commit_sha: head_sha,
                    },
                    redacted_body: None,
                },
                ContextFileFetch::Oversized { bytes } => CachedFetch {
                    outcome: database::queries::analyses::ContextFileOutcome::oversized(
                        head_sha,
                        bytes.filter(|len| *len > CONTEXT_FILE_BYTES_MAX).and_then(byte_len),
                    ),
                    redacted_body: None,
                },
                ContextFileFetch::Unreadable => CachedFetch {
                    outcome: database::queries::analyses::ContextFileOutcome::Unreadable {
                        commit_sha: Some(head_sha),
                    },
                    redacted_body: None,
                },
            };
            drop(cache.insert(file_path, entry));
        }
        let cached =
            cache.get(file_path).unwrap_or_else(|| unreachable!("path was inserted above"));
        loaded.recorded.push(database::queries::analyses::NewContextFile {
            title: title.clone(),
            file_path: file_path.clone(),
            outcome: cached.outcome,
        });
        if let Some(body) = cached.redacted_body.as_ref() {
            drop(
                loaded
                    .bodies
                    .insert(public_id, LoadedRepoFile { commit_sha: head_sha, body: body.clone() }),
            );
        }
    }
    assert_eq!(loaded.recorded.len(), repo_items.len());
    assert!(loaded.bodies.len() <= loaded.recorded.len());
    loaded
}

fn all_unreadable(
    repo_items: &[(
        database::types::Uuidv7,
        &database::types::loops::LoopName,
        &database::types::loops::ContextFilePath,
    )],
    commit_sha: Option<database::types::Commit>,
) -> LoadedContextFiles {
    let recorded = repo_items
        .iter()
        .map(|&(_, title, file_path)| database::queries::analyses::NewContextFile {
            title: title.clone(),
            file_path: file_path.clone(),
            outcome: database::queries::analyses::ContextFileOutcome::Unreadable { commit_sha },
        })
        .collect();
    LoadedContextFiles { recorded, bodies: std::collections::BTreeMap::new() }
}

#[cfg(test)]
mod tests {
    struct FakeReader {
        head: Option<database::types::Commit>,
        files: std::collections::BTreeMap<String, super::ContextFileFetch>,
        fetches: std::sync::Arc<std::sync::atomic::AtomicUsize>,
        delay: std::time::Duration,
    }

    impl FakeReader {
        fn new(
            head: Option<database::types::Commit>,
            files: std::collections::BTreeMap<String, super::ContextFileFetch>,
        ) -> Self {
            Self {
                head,
                files,
                fetches: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
                delay: std::time::Duration::ZERO,
            }
        }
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
            self.fetches.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let delay = self.delay;
            let fetched =
                self.files.get(file_path).cloned().unwrap_or(super::ContextFileFetch::Missing);
            Box::pin(async move {
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
                fetched
            })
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
            title: title.try_into().unwrap(),
            content: database::queries::loops::NewContext::RepoFile {
                file_path: path.try_into().unwrap(),
                as_instruction,
                body: None,
            },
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
        let reader = FakeReader::new(Some(sha), files);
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
        assert_eq!(
            loaded.recorded[0].outcome.status(),
            database::types::loops::ContextFileStatus::Loaded
        );
        assert_eq!(loaded.recorded[0].outcome.commit_sha(), Some(sha));
        assert_eq!(
            loaded.recorded[1].outcome,
            database::queries::analyses::ContextFileOutcome::Missing { commit_sha: sha }
        );
        assert_eq!(
            loaded.recorded[2].outcome,
            database::queries::analyses::ContextFileOutcome::Oversized {
                commit_sha: sha,
                byte_len: Some(database::types::NonNegativeInteger::try_from(49_356).unwrap()),
            }
        );
        assert_eq!(
            loaded.recorded[3].outcome,
            database::queries::analyses::ContextFileOutcome::Unreadable { commit_sha: Some(sha) }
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
        let reader = FakeReader::new(Some(sha), files);
        let items =
            vec![repo_item("0198b2f0-0000-7000-8000-000000000005", "Big", "docs/big.md", false)];

        let loaded = super::load_for_run(Some(&reader), &repo(), &items).await;
        assert_eq!(
            loaded.recorded[0].outcome.status(),
            database::types::loops::ContextFileStatus::Oversized
        );
        assert!(loaded.bodies.is_empty());
    }

    #[tokio::test]
    async fn deduplicates_fetches_by_file_path_and_degrades_on_timeout() {
        let sha: database::types::Commit =
            "8eb6fc8c243a142cb9cff81b559ad4b6ab2140a5".parse().unwrap();
        let mut files = std::collections::BTreeMap::new();
        files.insert("AGENTS.md".to_owned(), super::ContextFileFetch::Loaded("rules".to_owned()));
        let reader = FakeReader::new(Some(sha), files.clone());
        let id_one = "0198b2f0-0000-7000-8000-000000000011";
        let id_two = "0198b2f0-0000-7000-8000-000000000012";
        let dup_items = vec![
            repo_item(id_one, "Agents data", "AGENTS.md", false),
            repo_item(id_two, "Agents rules", "AGENTS.md", true),
        ];

        let loaded = super::load_for_run(Some(&reader), &repo(), &dup_items).await;
        assert_eq!(reader.fetches.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(loaded.recorded.len(), 2);
        assert_eq!(loaded.bodies.len(), 2);

        let mut slow_reader = FakeReader::new(Some(sha), files);
        slow_reader.delay = std::time::Duration::from_millis(200);
        let two_paths = vec![
            repo_item(id_one, "Agents", "AGENTS.md", false),
            repo_item(id_two, "Other", "docs/other.md", false),
        ];
        let timed = super::load_for_run_within(
            Some(&slow_reader),
            &repo(),
            &two_paths,
            std::time::Duration::from_millis(20),
        )
        .await;
        assert_eq!(timed.recorded.len(), 2);
        assert_eq!(
            timed.recorded[0].outcome,
            database::queries::analyses::ContextFileOutcome::Unreadable { commit_sha: Some(sha) }
        );
        assert_eq!(
            timed.recorded[1].outcome,
            database::queries::analyses::ContextFileOutcome::Unreadable { commit_sha: Some(sha) }
        );
        assert_eq!(slow_reader.fetches.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(timed.bodies.is_empty());
    }
}
