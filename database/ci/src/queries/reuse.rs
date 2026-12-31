use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::expression_methods::NullableExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

const SOURCE_RUNS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(16).unwrap();

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::runs)]
struct PushedRunRow {
    project_id: crate::types::ProjectId,
    ref_name: crate::types::GitRefName,
    head_tree: Option<crate::types::GitTree>,
    #[diesel(select_expression = crate::schema::projects::default_branch)]
    default_branch: crate::types::NonEmptyText,
    #[diesel(select_expression = crate::schema::projects::trusted_authors_only)]
    trusted_authors_only: bool,
    #[diesel(select_expression = crate::schema::projects::trusted_authors)]
    trusted_authors: Vec<Option<String>>,
    #[diesel(select_expression = crate::schema::projects::allow_forks)]
    allow_forks: bool,
    #[diesel(select_expression = crate::schema::projects::cache_name)]
    cache_name: Option<crate::types::nix_cache::NixCacheName>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::runs)]
struct SourceRunRow {
    id: crate::types::RunId,
    actor: crate::types::GithubActor,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct SourceJobRow {
    id: crate::types::JobId,
    name: crate::types::JobName,
    kind: crate::types::JobKind,
    required_arch: crate::types::WorkerArch,
    #[diesel(select_expression = crate::schema::jobs::reuse_key.assume_not_null())]
    reuse_key: crate::types::Sha256Digest,
}

impl SourceJobRow {
    fn answers(&self, job: &crate::queries::ci_runs::NewJobSpec) -> bool {
        assert_eq!(self.name, job.name);
        self.kind == job.kind
            && self.required_arch == job.required_arch
            && job.reuse_key == Some(self.reuse_key)
    }
}

struct Source {
    run_id: crate::types::RunId,
    builds_are_published: bool,
}

impl Source {
    fn may_answer(&self, job: &crate::queries::ci_runs::NewJobSpec) -> bool {
        job.may_be_reused()
            && !(self.builds_are_published && job.kind == crate::types::JobKind::NixBuild)
    }
}

pub(super) struct Reuse {
    source_run_id: crate::types::RunId,
    jobs: std::collections::BTreeMap<crate::types::JobName, crate::types::JobId>,
}

impl Reuse {
    pub(super) fn source_of(&self, name: &crate::types::JobName) -> Option<crate::types::RunId> {
        self.jobs.contains_key(name).then_some(self.source_run_id)
    }

    pub(super) async fn find(
        connection: &mut crate::ReadConnection<'_>,
        run_id: crate::types::RunId,
        new_jobs: &[crate::queries::ci_runs::NewJobSpec],
    ) -> Result<Option<Self>, crate::Error> {
        if !new_jobs.iter().any(crate::queries::ci_runs::NewJobSpec::may_be_reused) {
            return Ok(None);
        }
        let Some(source) = find_source_run(connection, run_id).await? else {
            return Ok(None);
        };
        assert_ne!(source.run_id, run_id);
        let earlier: std::collections::BTreeMap<crate::types::JobName, SourceJobRow> =
            crate::schema::jobs::table
                .filter(crate::schema::jobs::run_id.eq(source.run_id))
                .filter(crate::schema::jobs::state.eq(crate::types::JobState::Succeeded))
                .filter(crate::schema::jobs::worker_id.is_not_null())
                .filter(crate::schema::jobs::reuse_key.is_not_null())
                .select(SourceJobRow::as_select())
                .load_at_most(connection, crate::queries::ci_runs::RUN_JOBS_MAX)
                .await?
                .into_iter()
                .map(|row: SourceJobRow| (row.name.clone(), row))
                .collect();
        let jobs = reused_jobs(new_jobs, &source, &earlier);
        assert!(jobs.len() <= new_jobs.len());
        Ok((!jobs.is_empty()).then_some(Self { source_run_id: source.run_id, jobs }))
    }

    pub(super) async fn count_as_default_branch(
        &self,
        connection: &mut crate::WriteConnection<'_>,
    ) -> Result<(), crate::Error> {
        assert!(!self.jobs.is_empty());
        diesel::update(
            crate::schema::job_attempt_resources::table
                .filter(crate::schema::job_attempt_resources::job_id.eq_any(self.jobs.values()))
                .filter(
                    crate::schema::job_attempt_resources::outcome
                        .eq(crate::types::JobState::Succeeded),
                ),
        )
        .set(crate::schema::job_attempt_resources::is_default_branch.eq(true))
        .execute_any(connection)
        .await?;
        Ok(())
    }
}

async fn find_source_run(
    connection: &mut crate::ReadConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<Option<Source>, crate::Error> {
    let pushed: Option<PushedRunRow> = crate::schema::runs::table
        .inner_join(
            crate::schema::projects::table
                .on(crate::schema::projects::id.eq(crate::schema::runs::project_id)),
        )
        .filter(crate::schema::runs::id.eq(run_id))
        .filter(crate::schema::runs::trigger_event.eq(crate::types::RunTriggerEvent::Push))
        .filter(crate::schema::runs::webhook_role.eq(Some(crate::types::WebhookRole::Primary)))
        .filter(crate::schema::projects::ignore_pull_request_results.is_null())
        .select(PushedRunRow::as_select())
        .load_at_most_one(connection)
        .await?;
    let Some(PushedRunRow {
        project_id,
        ref_name,
        head_tree: Some(head_tree),
        default_branch,
        trusted_authors_only,
        trusted_authors,
        allow_forks,
        cache_name,
    }) = pushed
    else {
        return Ok(None);
    };
    if ref_name.as_str().strip_prefix("refs/heads/") != Some(&*default_branch) {
        return Ok(None);
    }
    let policy = crate::types::ci::TrustPolicy::from_stored(
        trusted_authors_only,
        trusted_authors,
        allow_forks,
    )
    .map_err(|error| {
        crate::Error::Query(diesel::result::Error::DeserializationError(error.into()))
    })?;
    let sources: Vec<SourceRunRow> = crate::schema::runs::table
        .filter(crate::schema::runs::project_id.eq(project_id))
        .filter(crate::schema::runs::head_tree.eq(Some(head_tree)))
        .filter(
            crate::schema::runs::trigger_event
                .eq(crate::types::RunTriggerEvent::PullRequest)
                .and(crate::schema::runs::state.eq(crate::types::RunState::Succeeded)),
        )
        .filter(crate::schema::runs::webhook_role.eq(Some(crate::types::WebhookRole::Primary)))
        .filter(crate::schema::runs::released_at.is_null())
        .select(SourceRunRow::as_select())
        .order(crate::schema::runs::id.desc())
        .load_up_to(connection, SOURCE_RUNS_MAX)
        .await?;
    let trusted = sources.into_iter().find(|source| policy.trusts(&source.actor));
    Ok(trusted
        .map(|source| Source { run_id: source.id, builds_are_published: cache_name.is_some() }))
}

fn reused_jobs(
    new_jobs: &[crate::queries::ci_runs::NewJobSpec],
    source: &Source,
    earlier: &std::collections::BTreeMap<crate::types::JobName, SourceJobRow>,
) -> std::collections::BTreeMap<crate::types::JobName, crate::types::JobId> {
    assert!(new_jobs.len() <= usize::from(crate::queries::ci_runs::RUN_JOBS_MAX));
    let mut reused: std::collections::BTreeMap<_, _> = new_jobs
        .iter()
        .filter(|job| source.may_answer(job))
        .filter_map(|job| {
            let same = earlier.get(&job.name).filter(|earlier| earlier.answers(job))?;
            Some((job.name.clone(), same.id))
        })
        .collect();
    for _ in 0..=new_jobs.len() {
        let waits: Vec<&crate::types::JobName> = new_jobs
            .iter()
            .filter(|job| reused.contains_key(&job.name))
            .filter(|job| job.depends_on.as_slice().iter().any(|dep| !reused.contains_key(dep)))
            .map(|job| &job.name)
            .collect();
        if waits.is_empty() {
            return reused;
        }
        for name in waits {
            reused.remove(name);
        }
    }
    unreachable!("each round removes at least one of the reused jobs")
}
