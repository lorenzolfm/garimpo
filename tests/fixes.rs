#[cfg(test)]
mod tests {
    type State = features::inbox::item::State;
    type Verdict = sentinel::check::Verdict;
    type Stage = features::fixes::view::Stage;

    const FINGERPRINT: &str = "00000000000000f1";
    const QUERY: &str = "sum(rate(shop_errors_total[10m]))";
    const MINUTE: time::Duration = time::Duration::MINUTE;
    const HOUR: time::Duration = time::Duration::HOUR;
    const DAY: time::Duration = time::Duration::DAY;
    const OLD: &str = "0000001";
    const FIX: &str = "aaaaaaa";
    const LATER: &str = "bbbbbbb";
    const CONFIG: &str = r#"
[sentinel]
default_repo = "acme/shop"
console_url = "https://garimpo.test"
default_visibility = "private"

[[metric_probe]]
name = "errors"
datasource_uid = "mimir"
promql = "sum(rate(shop_errors_total[10m]))"
op = ">"
subject_label = "service"
threshold = 5
severity = "warning"
title = "Errors"
"#;
    const QUEUE: &str = "SELECT count(*) FROM shop.orders WHERE state = 'waiting'";
    const INTEGRATIONS: &str = r#"
project = "shop"
reads = "How many orders wait."

[postgres]
host = "127.0.0.1"
port = 5432
database = "shop"
user = "garimpo"
password_file = "/run/secrets/shop"

[[postgres.table]]
name = "shop.orders"
columns = ["state"]
"#;

    #[derive(Clone)]
    struct Seen {
        errors: Option<f64>,
        is_reporting: bool,
        restarts: f64,
        not_ready: f64,
        queue: u32,
        queue_takes: time::Duration,
        running: Vec<&'static str>,
        holds: Vec<&'static str>,
        is_open: bool,
        merged_at: Option<time::OffsetDateTime>,
    }

    type Clock = std::sync::Arc<std::sync::Mutex<time::OffsetDateTime>>;

    struct World {
        clock: Clock,
        history: std::sync::Mutex<Vec<(time::OffsetDateTime, Seen)>>,
        looks: std::sync::Mutex<Vec<(String, time::OffsetDateTime)>>,
        said: std::sync::Mutex<Vec<String>>,
    }

    impl World {
        fn new(clock: &Clock, seen: Seen) -> Self {
            Self {
                clock: std::sync::Arc::clone(clock),
                history: std::sync::Mutex::new(vec![(time::OffsetDateTime::UNIX_EPOCH, seen)]),
                looks: std::sync::Mutex::default(),
                said: std::sync::Mutex::default(),
            }
        }

        fn at(&self, at: time::OffsetDateTime) -> Seen {
            let history = self.history.lock().unwrap();
            history.iter().rfind(|(since, _)| *since <= at).unwrap().1.clone()
        }

        fn now(&self) -> Seen {
            self.at(*self.clock.lock().unwrap())
        }

        fn set(&self, change: impl FnOnce(&mut Seen)) {
            let mut seen = self.now();
            change(&mut seen);
            self.history.lock().unwrap().push((*self.clock.lock().unwrap(), seen));
        }

        fn said(&self) -> Vec<String> {
            self.said.lock().unwrap().clone()
        }

        fn looks_for(&self, query: &str) -> Vec<time::OffsetDateTime> {
            let looks = std::mem::take(&mut *self.looks.lock().unwrap());
            looks.into_iter().filter(|(asked, _)| asked == query).map(|(_, at)| at).collect()
        }
    }

    impl features::fixes::Eyes for World {
        fn look<'a>(
            &'a self,
            grafana: features::fixes::Grafana<'a>,
            question: features::fixes::Question<'a>,
        ) -> features::fixes::Looking<'a> {
            assert!(matches!(grafana, features::fixes::Grafana::Sentinel));
            assert_eq!(question.datasource_uid, "mimir");
            let sample = |labels: &[(&str, &str)], value: f64| features::fixes::Sample {
                labels: labels
                    .iter()
                    .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                    .collect(),
                value,
            };
            let seen = self.at(question.at);
            let query = question.query;
            self.looks.lock().unwrap().push((query.to_owned(), question.at));
            let samples = if query == QUERY {
                seen.errors.iter().map(|value| sample(&[], *value)).collect()
            } else if query.starts_with("sum(increase(kube_pod_container_status_restarts") {
                vec![sample(&[], seen.restarts)]
            } else if query.starts_with("sum((min_over_time(kube_pod_status_ready") {
                vec![sample(&[], seen.not_ready)]
            } else if query.starts_with("count(argocd_app_info{health_status") {
                Vec::new()
            } else if query.starts_with("(kube_pod_container_info") {
                let pod = |sha: &&str| {
                    sample(&[("namespace", "shop"), ("deployment", "shop"), ("sha", sha)], 1.0)
                };
                seen.running.iter().map(pod).collect()
            } else if seen.is_reporting {
                vec![sample(&[], 1.0)]
            } else {
                Vec::new()
            };
            Box::pin(std::future::ready(Ok(samples)))
        }
    }

    impl features::integrations::Reader for World {
        fn database<'a>(
            &'a self,
            _: &'a integrations::config::Postgres,
            ask: features::integrations::DatabaseAsk<'a>,
        ) -> features::integrations::Reading<'a, features::integrations::DatabaseAnswer> {
            let seen = self.now();
            let asked_at = *self.clock.lock().unwrap();
            self.looks.lock().unwrap().push((ask.sql.to_owned(), asked_at));
            *self.clock.lock().unwrap() += seen.queue_takes;
            let rows = integrations::answer::Rows {
                columns: vec!["count".to_owned()],
                masked: Vec::new(),
                rows: vec![vec![Some(seen.queue.to_string())]],
                redacted: 0,
                bytes: 2,
                cut: false,
            };
            let answer = features::integrations::DatabaseAnswer { rows, cost: 1.0 };
            Box::pin(std::future::ready(Ok(answer)))
        }

        fn github<'a>(
            &'a self,
            _: &'a features::integrations::Repository,
            ask: &'a features::integrations::GithubAsk,
        ) -> features::integrations::Reading<'a, features::integrations::GithubAnswer> {
            unreachable!("no check asks GitHub {ask:?}")
        }

        fn page<'a>(
            &'a self,
            _: &'a integrations::config::Site,
            path: &'a str,
        ) -> features::integrations::Reading<'a, features::integrations::PageAnswer> {
            unreachable!("no check reads {path}")
        }

        fn audit<'a>(
            &'a self,
            _: &'a integrations::config::Site,
            _: &'a integrations::config::Audit,
            path: &'a str,
            _: features::integrations::Device,
        ) -> features::integrations::Reading<'a, integrations::audit::Report> {
            unreachable!("no check audits {path}")
        }
    }

    impl features::fixes::tracking::IssueTracker for World {
        fn track_issue<'a>(
            &'a self,
            _: &'a database::types::GithubLogin,
            _: &'a database::types::GithubRepoName,
            _: Option<database::types::PositiveBigint>,
            issue_number: database::types::PositiveInteger,
        ) -> features::fixes::tracking::Tracking<'a> {
            assert_eq!(*issue_number, 7);
            let seen = self.now();
            let closed_by = seen
                .merged_at
                .map(|at| features::fixes::tracking::ClosingPullRequest {
                    number: 8.try_into().unwrap(),
                    state: features::fixes::tracking::PullRequestState::Merged,
                    merge: Some(features::fixes::tracking::Merge {
                        at,
                        commit: Some("a".repeat(40).parse().unwrap()),
                    }),
                })
                .into_iter()
                .collect();
            let issue =
                features::fixes::tracking::TrackedIssue { is_open: seen.is_open, closed_by };
            Box::pin(std::future::ready(Ok(issue)))
        }
    }

    impl features::fixes::Releases for World {
        fn contains_commit<'a>(
            &'a self,
            _: &'a database::types::GithubLogin,
            _: &'a database::types::GithubRepoName,
            _: Option<database::types::PositiveBigint>,
            commit: &'a database::types::Commit,
            version: &'a database::types::fixes::RunningVersion,
        ) -> features::fixes::Comparing<'a> {
            assert_eq!(commit.as_str(), "a".repeat(40));
            let holds = if self.now().holds.contains(&version.as_str()) {
                features::fixes::Holds::Yes
            } else {
                features::fixes::Holds::No
            };
            Box::pin(std::future::ready(Ok(holds)))
        }
    }

    impl features::insights::IssueOpener for World {
        fn details_base_url(&self) -> Option<&str> {
            Some("https://garimpo.test/")
        }

        fn open_issue<'a>(
            &'a self,
            _: &'a database::types::GithubLogin,
            _: &'a database::types::GithubRepoName,
            _: Option<database::types::PositiveBigint>,
            title: &'a str,
            _: &'a str,
            _: &'a [String],
        ) -> std::pin::Pin<
            Box<
                dyn Future<
                        Output = Result<
                            features::insights::OpenedIssue,
                            features::insights::IssueOpenError,
                        >,
                    > + Send
                    + 'a,
            >,
        > {
            unreachable!("nothing opens {title:?} here")
        }

        fn answer_issue<'a>(
            &'a self,
            owner: &'a database::types::GithubLogin,
            repo: &'a database::types::GithubRepoName,
            _: Option<database::types::PositiveBigint>,
            issue_number: database::types::PositiveInteger,
            answer: features::insights::IssueAnswer<'a>,
        ) -> features::insights::Answering<'a> {
            let issue = format!("{}/{}#{}", owner.as_str(), repo.as_str(), *issue_number);
            assert_eq!(issue, "acme/shop#7");
            self.said.lock().unwrap().push(match answer {
                features::insights::IssueAnswer::Comment(text) => text.to_owned(),
                features::insights::IssueAnswer::Reopen => "reopened".to_owned(),
            });
            Box::pin(std::future::ready(Ok(())))
        }
    }

    struct Bench {
        test_database: database::testing::TestDatabase,
        client: tokio_postgres::Client,
        clock: Clock,
        database: database_runtime::Database,
        closer: database_runtime::Closer,
        config: std::sync::Arc<sentinel::config::Config>,
        integrations: features::integrations::Configs,
        world: World,
    }

    fn connect(url: &str, clock: &Clock) -> (database_runtime::Database, database_runtime::Closer) {
        let clock = std::sync::Arc::clone(clock);
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap();
        let connections = std::num::NonZeroU16::new(4).unwrap();
        database_runtime::Database::build_with_clock(
            &url.parse().unwrap(),
            database_runtime::PoolOptions::new("fixes-test", connections, wait),
            std::sync::Arc::new(move || *clock.lock().unwrap()),
            database::Budgeting::Required,
        )
    }

    fn id() -> features::inbox::item::ItemId {
        features::inbox::item::ItemId::Finding(FINGERPRINT.parse().unwrap())
    }

    impl Bench {
        async fn start() -> Self {
            let test_database = database::testing::test_database().await;
            let (client, connection) =
                tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
            tokio::spawn(connection);
            let now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
            let clock = std::sync::Arc::new(std::sync::Mutex::new(now));
            let (database, closer) = connect(test_database.url(), &clock);
            let seen = Seen {
                errors: Some(9.0),
                is_reporting: true,
                restarts: 0.0,
                not_ready: 0.0,
                queue: 10,
                queue_takes: time::Duration::ZERO,
                running: vec![OLD],
                holds: vec![FIX, LATER],
                is_open: true,
                merged_at: None,
            };
            let world = World::new(&clock, seen);
            let config = std::sync::Arc::new(sentinel::config::parse(CONFIG).unwrap());
            let integrations = integrations::config::parse(INTEGRATIONS).unwrap();
            let integrations = features::integrations::Configs::new([integrations]).unwrap();
            let bench = Self {
                test_database,
                client,
                clock,
                database,
                closer,
                config,
                integrations,
                world,
            };
            let evidence = serde_json::json!({
                "kind": "metric", "datasource_uid": "mimir", "query": QUERY, "value": 9.0,
                "comparison": ">", "threshold": 5.0, "labels": [],
            });
            let now = bench.now();
            bench
                .client
                .execute(
                    "INSERT INTO sentinel_findings (fingerprint, probe, kind, subject, severity,
                         title, state, hold_reason, evidence_json, first_seen, last_seen,
                         absent_sweeps, updated_at)
                     VALUES ($1::text, 'errors', 'metric', 'shop', 'warning', 'Errors', 'held',
                         'today''s suggestions are used up', $2::text::jsonb, $3, $3, 0, $3)",
                    &[&FINGERPRINT, &evidence.to_string(), &std::time::SystemTime::from(now)],
                )
                .await
                .unwrap();
            bench
        }

        fn now(&self) -> time::OffsetDateTime {
            *self.clock.lock().unwrap()
        }

        fn pool(&self) -> database::Pool {
            self.database.pool()
        }

        const fn around(&self) -> features::inbox::detail::Around<'_> {
            features::inbox::detail::Around {
                config: Some(&self.config),
                base_url: Some("https://garimpo.test/"),
                can_file: true,
            }
        }

        async fn prepare(&self) -> features::fixes::acts::Prepared {
            let pool = self.pool();
            let preparing = features::fixes::acts::prepare(&pool, self.around(), id(), None);
            let budget = database::Budget::of(1);
            match Box::pin(database::within(budget, preparing)).await.unwrap() {
                features::fixes::acts::PrepareOutcome::Prepared(prepared) => *prepared,
                other => panic!("{other:?}"),
            }
        }

        async fn open(&self, plan: &sentinel::check::Plan, solution: &str) {
            let pool = self.pool();
            let title = solution.to_owned().try_into().unwrap();
            let opening = features::fixes::acts::open(&pool, id(), plan, Some(title), None);
            let opened = database::within(database::Budget::of(1), opening).await.unwrap();
            assert_eq!(opened, features::fixes::acts::OpenOutcome::Opened);
        }

        async fn file(&self) {
            let prepared = self.prepare().await;
            assert!(!prepared.is_again);
            self.file_plan(&prepared.plan.unwrap()).await;
        }

        async fn file_plan(&self, plan: &sentinel::check::Plan) {
            self.open(plan, "Add an index").await;
            self.sql(
                "UPDATE sentinel_findings SET state = 'open', hold_reason = NULL,
                     issue_repo = 'acme/shop', issue_number = 7,
                     issue_url = 'https://github.com/acme/shop/issues/7',
                     issue_created_at = $1, issue_updated_at = $1",
            )
            .await;
        }

        async fn file_with_a_queue(&self) {
            let project = database::queries::ci_projects::UpsertProjectInput {
                slug: "shop".try_into().unwrap(),
                github_owner: "acme".try_into().unwrap(),
                github_repo: "shop".try_into().unwrap(),
                github_repo_id: 42.try_into().unwrap(),
                installation_id: 7.try_into().unwrap(),
                create_only: false,
                default_branch: None,
                visibility: database::types::ProjectVisibility::Private,
                mode: None,
                trust_policy: database::types::ci::TrustPolicy::AnyAuthor,
                default_labels: database::types::ci::Labels::empty(),
                config_override_toml: None,
                cache_name: None,
                enabled: true,
            };
            let pool = self.pool();
            let adding = features::ci_projects::upsert_project(&pool, &project);
            let _: database::queries::ci_projects::UpsertProjectOutcome =
                database::within(database::Budget::of(1), adding).await.unwrap();
            let mut plan = self.prepare().await.plan.unwrap();
            let proposal = sentinel::check::Proposal {
                title: "Waiting orders".to_owned(),
                source: sentinel::check::Source::Database,
                query: QUEUE.to_owned(),
                comparison: sentinel::config::Comparison::Above,
                threshold: 5.0,
            };
            plan.checks.push(proposal.into_check(60));
            self.file_plan(&plan).await;
        }

        async fn sql(&self, sql: &str) {
            self.client.execute(sql, &[&std::time::SystemTime::from(self.now())]).await.unwrap();
        }

        async fn sweep(&self, is_seen: bool) {
            self.sql(
                "INSERT INTO sentinel_control (only_row, swept_at, slow_swept_at)
                 VALUES (true, $1, $1)
                 ON CONFLICT (only_row) DO UPDATE SET swept_at = $1, slow_swept_at = $1",
            )
            .await;
            self.sql(if is_seen {
                "UPDATE sentinel_findings SET last_seen = $1, absent_sweeps = 0"
            } else {
                "UPDATE sentinel_findings SET absent_sweeps = absent_sweeps + 1, updated_at = $1"
            })
            .await;
        }

        async fn look(&self) -> features::fixes::watch::Looked {
            const LOOKS_MAX: u32 = 4;
            let mut total = features::fixes::watch::Looked::default();
            for _ in 0..LOOKS_MAX {
                let looked = self.look_once().await;
                if looked.looked_at == 0 {
                    return total;
                }
                total.looked_at += looked.looked_at;
                total.judged += looked.judged;
            }
            panic!("a watch is due again and again: {total:?}")
        }

        async fn look_once(&self) -> features::fixes::watch::Looked {
            let pool = self.pool();
            let sources = features::fixes::Sources {
                pool: &pool,
                config: Some(&self.config),
                eyes: Some(&self.world),
                github: Some(&self.world),
                signals: None,
                integrations: Some(features::integrations::Integrations {
                    pool: &pool,
                    configs: &self.integrations,
                    reader: &self.world,
                }),
            };
            let budget = database::Budget::of(features::fixes::watch::LOOK_TRANSACTIONS_MAX);
            let looking = features::fixes::watch::look_at_due(sources, || false);
            let looked = Box::pin(database::within(budget, looking)).await.unwrap();
            assert_eq!(looked.errors, 0);
            looked
        }

        async fn after(&self, wait: time::Duration) -> features::fixes::watch::Looked {
            *self.clock.lock().unwrap() += wait;
            self.look().await
        }

        async fn found_at(&self, value: f64, limit: f64) {
            self.world.set(|seen| seen.errors = Some(value));
            self.sql(&format!(
                "UPDATE sentinel_findings SET updated_at = $1, evidence_json = evidence_json
                     || jsonb_build_object('value', {value}, 'threshold', {limit})"
            ))
            .await;
        }

        async fn end_the_watch(&self) -> (Verdict, String) {
            *self.clock.lock().unwrap() += DAY + HOUR;
            self.sweep(self.world.now().errors > Some(5.0)).await;
            assert_eq!(self.look().await.judged, 1);
            self.verdict().await
        }

        async fn merge(&self) {
            *self.clock.lock().unwrap() += HOUR;
            let now = self.now();
            self.world.set(|seen| {
                seen.merged_at = Some(now);
                seen.is_open = false;
            });
            self.look().await;
        }

        async fn deploy(&self, versions: &[&'static str]) {
            *self.clock.lock().unwrap() += MINUTE * 2;
            self.world.set(|seen| seen.running = versions.to_vec());
            self.after(MINUTE * 3).await;
        }

        async fn fix(&self) -> features::fixes::view::Fix {
            self.detail().await.fix.unwrap()
        }

        async fn check_now(&self) {
            let pool = self.pool();
            let asking = features::fixes::acts::check_now(&pool, Some(&self.config), id(), None);
            let budget = database::Budget::of(1);
            let outcome = Box::pin(database::within(budget, asking)).await.unwrap();
            assert_eq!(outcome, features::inbox::deeds::DeedOutcome::Done);
            self.look().await;
        }

        async fn watched(&self) {
            self.file().await;
            self.look().await;
            self.merge().await;
            self.deploy(&[FIX]).await;
        }

        async fn detail(&self) -> features::inbox::detail::Detail {
            let (cipher, indexes) = (seal::testing::cipher(), blind_index::testing::indexes());
            let keys = features::inbox::detail::Keys { cipher: &cipher, indexes: &indexes };
            let pool = self.pool();
            let getting = features::inbox::detail::get(&pool, keys, self.around(), id());
            match Box::pin(database::within(database::Budget::of(4), getting)).await.unwrap() {
                features::inbox::detail::GetOutcome::Found(page) => page.detail,
                features::inbox::detail::GetOutcome::NotFound => panic!("the item exists"),
            }
        }

        async fn state(&self) -> State {
            self.detail().await.item.state
        }

        async fn verdict(&self) -> (Verdict, String) {
            let fix = self.detail().await.fix.unwrap();
            assert_eq!(fix.stage, Stage::Judged, "{fix:?}");
            let decided = fix.decided.unwrap();
            (decided.verdict, decided.reason)
        }

        fn end(self) {
            self.closer.close();
            drop(self.test_database);
        }
    }

    fn titles(detail: &features::inbox::detail::Detail) -> Vec<&str> {
        detail.events.iter().map(|event| event.title.as_str()).collect()
    }

    #[tokio::test]
    async fn the_plan_is_shown_before_the_start_and_nothing_is_watched_until_then() {
        let bench = Bench::start().await;
        let detail = bench.detail().await;
        let plan = detail.plan.unwrap();
        assert_eq!(detail.fix, None);
        assert_eq!(plan.watch_hours, 24);
        let first = &plan.checks[0];
        assert_eq!((first.query.as_str(), first.threshold, first.before), (QUERY, 5.0, Some(9.0)));
        assert_eq!(bench.look().await, features::fixes::watch::Looked::default());

        let edited = |checks, hours| features::fixes::plan::Edited {
            digest: features::fixes::plan::digest(&plan),
            watch_hours: Some(hours),
            checks,
        };
        let kept = features::fixes::plan::KeptOrNew::Kept {
            position: 0,
            comparison: sentinel::config::Comparison::Above,
            threshold: 2.0,
        };
        let added = |query: &str| {
            features::fixes::plan::KeptOrNew::New(sentinel::check::Proposal {
                title: "Queue".to_owned(),
                source: sentinel::check::Source::Metrics,
                query: query.to_owned(),
                comparison: sentinel::config::Comparison::Above,
                threshold: 1.0,
            })
        };
        let pool = bench.pool();
        let prepare = async |edited| {
            let preparing =
                features::fixes::acts::prepare(&pool, bench.around(), id(), Some(edited));
            Box::pin(database::within(database::Budget::of(1), preparing)).await.unwrap()
        };
        let fine = edited(vec![kept.clone(), added("shop_queue_length")], 48);
        let features::fixes::acts::PrepareOutcome::Prepared(prepared) = prepare(fine).await else {
            panic!("the edit is valid");
        };
        let changed = prepared.plan.unwrap();
        assert_eq!((changed.watch_hours, changed.checks.len()), (48, 2));
        assert_eq!((changed.checks[0].threshold, changed.checks[0].before), (2.0, Some(9.0)));

        for (wrong, why) in [
            (edited(vec![added("shop_queue_length{")], 48), "Queue"),
            (edited(Vec::new(), 48), "keep at least one check"),
            (edited(vec![kept.clone()], 1), "watch for 24 to 720 hours"),
            (edited(vec![kept.clone(), kept.clone()], 48), "reload"),
        ] {
            match prepare(wrong).await {
                features::fixes::acts::PrepareOutcome::BadPlan(bad) => {
                    assert!(bad.to_string().contains(why), "{bad}");
                },
                other => panic!("{why}: {other:?}"),
            }
        }
        let stale =
            features::fixes::plan::Edited { digest: "0".repeat(16), ..edited(vec![kept], 48) };
        assert!(matches!(
            prepare(stale).await,
            features::fixes::acts::PrepareOutcome::BadPlan(features::fixes::plan::BadPlan::Changed)
        ));
        bench.end();
    }

    #[tokio::test]
    async fn a_fix_is_watched_from_its_deploy_and_moves_to_done_with_proof() {
        let bench = Bench::start().await;
        bench.file().await;
        bench.look().await;
        assert_eq!(bench.state().await, State::Filed);
        bench.merge().await;
        let detail = bench.detail().await;
        assert_eq!(detail.item.state, State::Verifying);
        assert_eq!(detail.fix.unwrap().stage, Stage::Merged);

        bench.deploy(&[OLD, FIX]).await;
        assert_eq!(bench.detail().await.fix.unwrap().stage, Stage::Merged, "one pod is old");
        bench.deploy(&[FIX]).await;
        let fix = bench.detail().await.fix.unwrap();
        assert_eq!((fix.stage, fix.version.as_deref()), (Stage::Watching, Some(FIX)));

        bench.world.set(|seen| seen.errors = Some(1.0));
        for wait in [MINUTE * 10, HOUR] {
            assert_eq!(bench.after(wait).await.judged, 0);
            assert_eq!(bench.state().await, State::Verifying);
        }
        bench.sweep(false).await;
        *bench.clock.lock().unwrap() += DAY;
        bench.sweep(false).await;
        assert_eq!(bench.look().await.judged, 1);

        let detail = bench.detail().await;
        assert_eq!(
            (detail.item.state, detail.item.state.tray()),
            (State::Fixed, features::inbox::item::Tray::Done)
        );
        let fix = detail.fix.as_ref().unwrap();
        let decided = fix.decided.as_ref().unwrap();
        assert_eq!(decided.verdict, Verdict::Fixed, "{decided:?}");
        assert_eq!(fix.rows[0].check.before, Some(9.0));
        let read: Vec<_> = fix.rows[0].readings.iter().map(|(stage, _)| *stage).collect();
        assert_eq!(read, ["Soon after", "After an hour", "At the end"]);
        let (_, last) = fix.rows[0].readings.last().unwrap();
        assert_eq!(last.reading, sentinel::check::Reading::Found(1.0));
        assert!(!fix.can_reopen && fix.roll_back.is_none());

        let titles = titles(&detail);
        for (earlier, later) in [
            ("Merged in pull request #8", "Deployed aaaaaaa"),
            ("Deployed aaaaaaa", "Checked"),
            ("Checked", "Verdict: Fixed"),
        ] {
            let at = |wanted: &str| titles.iter().position(|title| *title == wanted);
            assert!(at(earlier).unwrap() < at(later).unwrap(), "{titles:?}");
        }
        assert_eq!(bench.after(DAY).await.looked_at, 0, "a verdict ends the watch");
        bench.end();
    }

    #[tokio::test]
    async fn a_fix_that_did_nothing_comes_back_one_grade_higher_with_what_was_tried() {
        let bench = Bench::start().await;
        let before = bench.detail().await.item.ruled.grade;
        bench.watched().await;
        bench.sweep(true).await;
        assert_eq!(bench.after(DAY + HOUR).await.judged, 1);
        let detail = bench.detail().await;
        assert_eq!(detail.item.state, State::NotFixed);
        assert_eq!(detail.item.state.tray(), features::inbox::item::Tray::NeedsYou);
        assert!(detail.item.ruled.grade > before, "{:?} after {before:?}", detail.item.ruled);
        let body = &detail.offers[0].draft.body;
        assert!(body.contains("## Already tried"), "{body}");
        assert!(body.contains("- Add an index: Not fixed."), "{body}");
        let features::inbox::detail::Start::Ready(ready) = &detail.start else {
            panic!("{:?}", detail.start);
        };
        assert_eq!(ready.verb, features::sentinel::filing::Verb::Reopen);
        assert_eq!(ready.issue_number, Some(7));

        let prepared = bench.prepare().await;
        assert!(prepared.is_again);
        let pool = bench.pool();
        let draft = features::brief::Draft::parse("Errors", "Try the other way.").unwrap();
        let again = features::fixes::acts::again(
            &pool,
            Some(&bench.world),
            bench.around(),
            id(),
            &draft,
            None,
        );
        let outcome = Box::pin(database::within(database::Budget::of(3), again)).await.unwrap();
        assert!(
            matches!(outcome, features::fixes::acts::AnswerOutcome::Answered { .. }),
            "{outcome:?}"
        );
        let said = bench.world.said();
        assert_eq!(said[0], "reopened");
        assert!(said[1].ends_with("Try the other way."), "{said:?}");
        *bench.clock.lock().unwrap() += MINUTE;
        bench.open(&prepared.plan.unwrap(), "Cache it").await;
        bench.world.set(|seen| seen.is_open = true);
        bench.look().await;
        let detail = bench.detail().await;
        let fix = detail.fix.unwrap();
        assert_eq!((fix.stage, fix.solution.as_deref()), (Stage::Started, Some("Cache it")));
        assert_eq!(fix.tried.len(), 1, "the merge of the first fix doesn't count again");
        bench.end();
    }

    #[tokio::test]
    async fn worse_is_said_early_and_names_what_to_roll_back() {
        let bench = Bench::start().await;
        bench.watched().await;
        bench.world.set(|seen| seen.restarts = 7.0);
        assert_eq!(bench.after(MINUTE * 10).await.judged, 0, "an hour is not over");
        bench.world.set(|seen| seen.running = vec![LATER]);
        assert_eq!(bench.after(HOUR).await.judged, 1);
        let detail = bench.detail().await;
        assert_eq!(detail.item.state, State::GotWorse);
        assert_eq!(detail.item.ruled.grade, sentinel::grade::Grade::Critical);
        let fix = detail.fix.as_ref().unwrap();
        let text = fix.roll_back.as_deref().unwrap();
        assert!(text.starts_with("Roll back pull request #8 (commit aaaaaaaaaa) of acme/shop"));
        assert!(text.contains(LATER), "{text}");
        assert!(titles(&detail).contains(&"Another version was deployed: bbbbbbb"));
        assert_eq!(bench.world.said(), Vec::<String>::new());

        let pool = bench.pool();
        for (answer, budget) in [
            (features::fixes::acts::Answer::Comment, 2),
            (features::fixes::acts::Answer::Reopen, 2),
        ] {
            let answering = features::fixes::acts::answer(
                &pool,
                Some(&bench.world),
                bench.around(),
                id(),
                answer,
                None,
            );
            let budget = database::Budget::of(budget);
            let outcome = Box::pin(database::within(budget, answering)).await.unwrap();
            assert!(
                matches!(outcome, features::fixes::acts::AnswerOutcome::Answered { .. }),
                "{outcome:?}"
            );
        }
        let said = bench.world.said();
        assert!(said[0].contains("**Worse**"), "{said:?}");
        assert_eq!(said[1], "reopened");
        bench.end();
    }

    #[tokio::test]
    async fn pods_that_never_get_ready_are_worse_ten_minutes_after_the_deploy() {
        let bench = Bench::start().await;
        bench.watched().await;
        bench.world.set(|seen| seen.not_ready = 1.0);
        assert_eq!(bench.after(MINUTE * 10).await.judged, 1);
        let (verdict, reason) = bench.verdict().await;
        assert_eq!(verdict, Verdict::Worse, "{reason}");
        assert!(reason.contains("weren't ready"), "{reason}");
        bench.end();
    }

    #[tokio::test]
    async fn starting_another_solution_ends_the_check_of_the_first() {
        let bench = Bench::start().await;
        let plan = bench.prepare().await.plan.unwrap();
        bench.open(&plan, "Add an index").await;
        let pool = bench.pool();
        let title = "Add an index".to_owned().try_into().unwrap();
        let twice = features::fixes::acts::open(&pool, id(), &plan, Some(title), None);
        assert_eq!(
            database::within(database::Budget::of(1), twice).await.unwrap(),
            features::fixes::acts::OpenOutcome::AlreadyOpen
        );
        bench.open(&plan, "Cache it").await;
        let fix = bench.detail().await.fix.unwrap();
        assert_eq!((fix.stage, fix.solution.as_deref()), (Stage::Started, Some("Cache it")));
        let [tried] = &fix.tried[..] else { panic!("{:?}", fix.tried) };
        assert_eq!(
            (tried.solution.as_deref(), tried.verdict),
            (Some("Add an index"), Verdict::CantTell)
        );
        bench.end();
    }

    #[tokio::test]
    async fn a_paused_sentinel_answers_no_issue() {
        let bench = Bench::start().await;
        bench.watched().await;
        assert_eq!(bench.after(DAY + HOUR).await.judged, 1);
        bench
            .sql(
                "INSERT INTO sentinel_control (only_row, paused_at, pause_reason)
                 VALUES (true, $1, 'maintenance')
                 ON CONFLICT (only_row) DO UPDATE
                     SET paused_at = excluded.paused_at, pause_reason = excluded.pause_reason",
            )
            .await;
        let start = bench.detail().await.start;
        assert!(
            matches!(start, features::inbox::detail::Start::Blocked(why) if why.contains("paused")),
            "{start:?}"
        );
        let pool = bench.pool();
        for answer in
            [features::fixes::acts::Answer::Comment, features::fixes::acts::Answer::Reopen]
        {
            let answering = features::fixes::acts::answer(
                &pool,
                Some(&bench.world),
                bench.around(),
                id(),
                answer,
                None,
            );
            let outcome =
                Box::pin(database::within(database::Budget::of(1), answering)).await.unwrap();
            assert!(
                matches!(outcome, features::fixes::acts::AnswerOutcome::NotNow(why)
                    if why.contains("paused")),
                "{outcome:?}"
            );
        }
        assert_eq!(bench.world.said(), Vec::<String>::new());
        bench.end();
    }

    #[tokio::test]
    async fn silence_without_data_proves_nothing() {
        let bench = Bench::start().await;
        bench.watched().await;
        bench.world.set(|seen| {
            seen.errors = None;
            seen.is_reporting = false;
        });
        *bench.clock.lock().unwrap() += DAY + HOUR;
        bench.sweep(false).await;
        assert_eq!(bench.look().await.judged, 1);
        let (verdict, reason) = bench.verdict().await;
        assert_eq!(verdict, Verdict::CantTell, "{reason}");
        assert!(reason.contains("no longer arrives"), "{reason}");
        let detail = bench.detail().await;
        assert_eq!(detail.item.state, State::CantTell);
        let body = &detail.offers[0].draft.body;
        assert!(!body.contains("Already tried"), "nobody knows if it worked: {body}");

        bench.world.set(|seen| seen.is_reporting = true);
        let pool = bench.pool();
        let asking = features::fixes::acts::check_now(&pool, Some(&bench.config), id(), None);
        let outcome = Box::pin(database::within(database::Budget::of(1), asking)).await.unwrap();
        assert_eq!(outcome, features::inbox::deeds::DeedOutcome::Done);
        bench.look().await;
        let fix = bench.detail().await.fix.unwrap();
        assert_eq!(
            (fix.stage, fix.pull_request_number.map(|number| *number)),
            (Stage::Watching, Some(8))
        );
        *bench.clock.lock().unwrap() += DAY + HOUR;
        bench.sweep(false).await;
        assert_eq!(bench.look().await.judged, 1);
        assert_eq!(bench.verdict().await.0, Verdict::Fixed, "quiet, and its data still arrives");
        bench.end();
    }

    #[tokio::test]
    async fn a_closed_issue_does_not_prove_that_sentinel_stopped_seeing_its_finding() {
        for (is_swept, expected) in [
            (true, sentinel::check::Reading::Found(0.0)),
            (
                false,
                sentinel::check::Reading::Unreadable(
                    "Sentinel hasn't looked for it since the deploy".to_owned(),
                ),
            ),
        ] {
            let bench = Bench::start().await;
            bench.watched().await;
            bench.world.set(|seen| seen.errors = Some(1.0));
            *bench.clock.lock().unwrap() += DAY + HOUR;
            bench.sweep(false).await;
            bench
                .sql(if is_swept {
                    "UPDATE sentinel_findings SET state = 'closed_completed', updated_at = $1"
                } else {
                    "UPDATE sentinel_findings SET state = 'closed_completed', updated_at = $1,
                         absent_sweeps = 0"
                })
                .await;
            bench.look().await;
            let fix = bench.detail().await.fix.unwrap();
            assert!(matches!(fix.rows[1].check.place, sentinel::check::Place::Ledger));
            let (_, last) = fix.rows[1].readings.last().unwrap();
            assert_eq!(last.reading, expected);
            bench.end();
        }
    }

    #[tokio::test]
    async fn a_deploy_that_never_comes_asks_a_person_and_ends_as_unknown() {
        let bench = Bench::start().await;
        bench.file().await;
        bench.look().await;
        bench.merge().await;
        bench.after(HOUR * 7).await;
        let detail = bench.detail().await;
        assert_eq!(detail.item.state, State::CheckNow);
        let fix = detail.fix.unwrap();
        assert!(fix.stuck.unwrap().contains("no running version has it"));
        assert_eq!(bench.after(DAY * 31).await.judged, 1);
        let (verdict, reason) = bench.verdict().await;
        assert_eq!(verdict, Verdict::CantTell);
        assert!(reason.contains("no deploy"), "{reason}");
        bench.end();
    }

    #[tokio::test]
    async fn check_now_starts_the_watch_when_the_version_is_unknown() {
        let bench = Bench::start().await;
        bench.world.set(|seen| seen.running = Vec::new());
        bench.file().await;
        bench.look().await;
        bench.merge().await;
        let detail = bench.detail().await;
        assert_eq!(detail.item.state, State::CheckNow);
        assert!(detail.fix.unwrap().stuck.unwrap().contains("can't tell which version runs"));
        let pool = bench.pool();
        let asking = features::fixes::acts::check_now(&pool, Some(&bench.config), id(), None);
        let outcome = Box::pin(database::within(database::Budget::of(1), asking)).await.unwrap();
        assert_eq!(outcome, features::inbox::deeds::DeedOutcome::Done);
        bench.look().await;
        let fix = bench.detail().await.fix.unwrap();
        assert_eq!((fix.stage, fix.version, fix.is_asked), (Stage::Watching, None, false));
        bench.end();
    }

    #[tokio::test]
    async fn a_rollback_during_the_watch_waits_for_the_next_deploy_and_starts_over() {
        let bench = Bench::start().await;
        bench.watched().await;
        bench.world.set(|seen| seen.restarts = 1.0);
        bench.after(MINUTE * 10).await;
        bench.world.set(|seen| seen.errors = Some(1.0));
        bench.deploy(&[OLD]).await;
        let detail = bench.detail().await;
        assert!(titles(&detail).contains(&"The fix was rolled back"), "{:?}", titles(&detail));
        assert_eq!(detail.item.state, State::CheckNow);
        assert_eq!(bench.after(DAY + HOUR).await.judged, 0, "nothing to check without the fix");
        bench.deploy(&[FIX]).await;
        let fix = bench.detail().await.fix.unwrap();
        assert_eq!(fix.stage, Stage::Watching);
        assert_eq!(fix.rows[0].readings, [], "readings of the first deploy don't count");
        assert_eq!(*before_deploy(&fix.rows[0]), sentinel::check::Reading::Found(1.0));
        *bench.clock.lock().unwrap() += DAY;
        bench.sweep(false).await;
        assert_eq!(bench.look().await.judged, 1);
        assert_eq!(bench.verdict().await.0, Verdict::Fixed);
        bench.end();
    }

    #[tokio::test]
    async fn a_second_deploy_keeps_the_watch_and_a_restart_of_garimpo_loses_nothing() {
        let mut bench = Bench::start().await;
        bench.watched().await;
        bench.after(MINUTE * 10).await;
        let first = bench.detail().await.fix.unwrap();
        let (database, closer) = connect(bench.test_database.url(), &bench.clock);
        std::mem::replace(&mut bench.closer, closer).close();
        bench.database = database;
        bench.deploy(&[LATER]).await;
        let second = bench.detail().await.fix.unwrap();
        assert_eq!(second.deployed_at, first.deployed_at);
        assert_eq!(second.version.as_deref(), Some(LATER));
        assert_eq!(second.rows[0].readings, first.rows[0].readings);
        bench.world.set(|seen| seen.errors = Some(0.0));
        *bench.clock.lock().unwrap() += DAY + HOUR;
        bench.sweep(false).await;
        assert_eq!(bench.look().await.judged, 1);
        assert_eq!(bench.verdict().await.0, Verdict::Fixed);
        bench.end();
    }

    #[tokio::test]
    async fn a_person_can_overrule_a_verdict_and_learning_reads_theirs() {
        let bench = Bench::start().await;
        bench.watched().await;
        let pool = bench.pool();
        let overrule = async |verdict| {
            let overruling = features::fixes::acts::overrule(&pool, id(), verdict, None);
            database::within(database::Budget::of(1), overruling).await.unwrap()
        };
        assert!(matches!(
            overrule(Verdict::Fixed).await,
            features::inbox::deeds::DeedOutcome::NotNow(_)
        ));
        bench.after(DAY + HOUR).await;
        assert_eq!(bench.verdict().await.0, Verdict::NotFixed);
        bench
            .sql(
                "INSERT INTO sentinel_outcomes (fingerprint, outcome, happened_at)
                 VALUES ('00000000000000f1', 'completed', $1)",
            )
            .await;
        let fixes = async || {
            let config = std::sync::Arc::clone(&bench.config);
            let studying = features::sentinel::learning::study(&pool, config, Vec::new());
            let study = database::within(database::Budget::of(1), studying).await.unwrap();
            study.scorecard.fixes
        };
        assert_eq!((fixes().await.unchanged, fixes().await.gone), (0, 0), "an older merge");
        bench
            .sql("UPDATE sentinel_outcomes SET happened_at = $1::timestamptz - INTERVAL '1 day'")
            .await;
        assert_eq!((fixes().await.unchanged, fixes().await.gone), (1, 0));
        assert_eq!(overrule(Verdict::Fixed).await, features::inbox::deeds::DeedOutcome::Done);
        assert_eq!((fixes().await.unchanged, fixes().await.gone), (0, 1));
        let detail = bench.detail().await;
        assert_eq!(detail.item.state, State::Fixed);
        let decided = detail.fix.as_ref().unwrap().decided.clone().unwrap();
        assert_eq!(
            (decided.verdict, decided.by_garimpo, decided.is_overruled),
            (Verdict::Fixed, Verdict::NotFixed, true)
        );
        assert!(titles(&detail).contains(&"Someone changed the verdict to: Fixed"));
        bench.end();
    }

    #[tokio::test]
    async fn an_item_seen_again_after_its_fix_needs_a_person_again() {
        let bench = Bench::start().await;
        bench.watched().await;
        bench.world.set(|seen| seen.errors = Some(1.0));
        *bench.clock.lock().unwrap() += DAY + HOUR;
        bench.sweep(false).await;
        bench.look().await;
        assert_eq!(bench.state().await, State::Fixed);
        *bench.clock.lock().unwrap() += DAY;
        bench.sweep(true).await;
        bench
            .sql(
                "UPDATE sentinel_findings SET state = 'closed_completed', updated_at = $1,
                     hold_reason = 'it came back after its issue was closed'",
            )
            .await;
        let item = bench.detail().await.item;
        assert_eq!(item.state.tray(), features::inbox::item::Tray::NeedsYou, "{item:?}");
        assert_ne!(item.state, State::Fixed);
        bench.end();
    }

    fn row<'a>(fix: &'a features::fixes::view::Fix, title: &str) -> &'a features::fixes::view::Row {
        fix.rows.iter().find(|row| row.check.title.contains(title)).unwrap()
    }

    fn before_deploy(row: &features::fixes::view::Row) -> &sentinel::check::Reading {
        &row.before_deploy.as_ref().unwrap().reading
    }

    #[tokio::test]
    async fn what_got_worse_before_the_deploy_is_not_blamed_on_the_fix() {
        let bench = Bench::start().await;
        bench.found_at(3.0, 2.0).await;
        bench.file().await;
        let started_at = bench.now();
        for _ in 0..6 {
            bench.look().await;
            *bench.clock.lock().unwrap() += MINUTE * 5;
        }
        bench.merge().await;
        assert_eq!(bench.world.looks_for(QUERY), [started_at], "read once until the deploy");
        *bench.clock.lock().unwrap() += HOUR;
        bench.world.set(|seen| seen.errors = Some(4.0));
        bench.after(HOUR * 4).await;
        bench.deploy(&[FIX]).await;
        let noticed_at = bench.now();
        assert_eq!(bench.world.looks_for(QUERY), [noticed_at - MINUTE * 5]);

        for wait in [MINUTE * 10, HOUR] {
            assert_eq!(bench.after(wait).await.judged, 0);
            let fix = bench.fix().await;
            assert_eq!((fix.stage, fix.decided.as_ref()), (Stage::Watching, None));
            let row = row(&fix, "raised it");
            assert_eq!((row.check.before, row.verdict), (Some(3.0), None));
            assert_eq!(*before_deploy(row), sentinel::check::Reading::Found(4.0));
            assert_eq!(row.before_deploy.as_ref().unwrap().at, noticed_at - MINUTE * 5);
        }
        let (verdict, reason) = bench.end_the_watch().await;
        assert_eq!(verdict, Verdict::NotFixed, "{reason}");
        assert!(reason.contains("raised it: 4 just before the deploy, 4 now."), "{reason}");
        let comment = bench.fix().await.comment.unwrap();
        assert!(comment.contains("raised it: 4 before, 4 after"), "{comment}");
        bench.end();
    }

    #[tokio::test]
    async fn a_problem_that_grew_after_the_deploy_is_worse_at_the_last_reading() {
        let bench = Bench::start().await;
        bench.watched().await;
        bench.world.set(|seen| seen.errors = Some(20.0));
        for wait in [MINUTE * 10, HOUR, HOUR * 6] {
            assert_eq!(bench.after(wait).await.judged, 0);
            assert_eq!(row(&bench.fix().await, "raised it").verdict, None);
        }
        let (verdict, reason) = bench.end_the_watch().await;
        assert_eq!(verdict, Verdict::Worse, "{reason}");
        assert!(reason.contains("raised it: 9 just before the deploy, 20 now."), "{reason}");
        assert_eq!(row(&bench.fix().await, "raised it").verdict, Some(Verdict::Worse));
        bench.end();
    }

    #[tokio::test]
    async fn a_guard_that_was_as_bad_just_before_the_deploy_is_not_worse() {
        let bench = Bench::start().await;
        bench.file().await;
        bench.look().await;
        bench.world.set(|seen| seen.restarts = 7.0);
        bench.merge().await;
        bench.deploy(&[FIX]).await;
        bench.world.set(|seen| seen.errors = Some(1.0));
        for wait in [MINUTE * 10, HOUR] {
            assert_eq!(bench.after(wait).await.judged, 0);
        }
        let fix = bench.fix().await;
        let restarts = row(&fix, "Restarts");
        let at_start = &restarts.at_start.as_ref().unwrap().reading;
        assert_eq!(*at_start, sentinel::check::Reading::Found(0.0));
        assert_eq!(*before_deploy(restarts), sentinel::check::Reading::Found(7.0));
        let (verdict, reason) = bench.end_the_watch().await;
        assert_eq!(verdict, Verdict::Fixed, "{reason}");
        bench.end();
    }

    #[tokio::test]
    async fn without_a_value_from_just_before_the_deploy_nothing_is_worse() {
        for is_asked in [true, false] {
            let bench = Bench::start().await;
            bench.file().await;
            bench.look().await;
            bench.world.set(|seen| seen.running = Vec::new());
            bench.merge().await;
            if is_asked {
                bench.check_now().await;
            } else {
                *bench.clock.lock().unwrap() += HOUR * 4;
                bench.deploy(&[FIX]).await;
            }
            assert_eq!(bench.fix().await.stage, Stage::Watching);
            bench.world.set(|seen| (seen.errors, seen.restarts) = (Some(20.0), 7.0));
            for wait in [MINUTE * 10, HOUR] {
                assert_eq!(bench.after(wait).await.judged, 0);
            }
            let fix = bench.fix().await;
            for row in &fix.rows {
                assert_eq!(
                    *before_deploy(row),
                    sentinel::check::Reading::Unreadable(
                        "garimpo doesn't know when the fix began to run".to_owned()
                    )
                );
            }
            let (verdict, reason) = bench.end_the_watch().await;
            assert_eq!(verdict, Verdict::NotFixed, "{reason}");
            assert!(reason.contains("raised it: 9 at the start, 20 now."), "{reason}");
            bench.end();
        }
    }

    #[tokio::test]
    async fn a_fix_that_was_watched_before_an_upgrade_is_compared_with_its_deploy() {
        let plan = serde_json::json!({
            "checks": [
                {
                    "title": "The value that raised it", "role": "problem",
                    "place": {
                        "at": "sentinel", "datasource_uid": "mimir", "language": "promql",
                    },
                    "query": QUERY, "window_minutes": 15, "comparison": ">", "threshold": 5.0,
                    "before": 9.0,
                },
                {
                    "title": "Sentinel still reports it (1 is yes)", "role": "problem",
                    "place": { "at": "ledger" }, "query": "", "window_minutes": 15,
                    "comparison": ">", "threshold": 0.0,
                },
                {
                    "title": "Normal log lines in a day, as a sign of use", "role": "traffic",
                    "place": { "at": "project", "source": "logs" }, "query": "",
                    "window_minutes": 1_440, "comparison": "<=", "threshold": 0.0,
                },
            ],
            "watch_hours": 24,
            "deploy": { "on": "cluster", "service": null },
        });
        for (after, expected) in [(20.0, Verdict::NotFixed), (30.0, Verdict::Worse)] {
            let bench = Bench::start().await;
            let saved = <sentinel::check::Plan as serde::Deserialize>::deserialize(&plan).unwrap();
            bench.file_plan(&saved).await;
            bench.world.set(|seen| seen.errors = Some(20.0));
            *bench.clock.lock().unwrap() += HOUR * 2;
            bench.world.set(|seen| {
                (seen.errors, seen.running) = (Some(after), vec![FIX]);
            });
            *bench.clock.lock().unwrap() += MINUTE * 3;
            bench
                .sql(
                    "UPDATE fix_watches SET state = 'watching', round = 1, deployed_at = $1,
                         deployed_version = 'aaaaaaa', pull_request_number = 8,
                         merge_commit = repeat('a', 40),
                         merged_at = $1::timestamptz - INTERVAL '1 hour'",
                )
                .await;
            bench
                .sql(
                    "INSERT INTO fix_readings
                         (watch_id, round, stage, position, outcome, value, read_at)
                     SELECT id, old.round, old.stage::fix_stage, position, 'found', value, $1
                       FROM fix_watches, (VALUES (0, 'before', 0, 9), (0, 'before', 1, 1),
                           (0, 'before', 2, 1000000), (1, 'soon', 0, 20), (1, 'soon', 1, 1),
                           (1, 'soon', 2, 1000000)) AS old (round, stage, position, value)",
                )
                .await;
            assert_eq!(bench.after(HOUR).await.judged, 0, "the old rule said worse here");
            let fix = bench.fix().await;
            assert_eq!(
                *before_deploy(row(&fix, "raised it")),
                sentinel::check::Reading::Found(20.0)
            );
            let (verdict, reason) = bench.end_the_watch().await;
            assert_eq!(verdict, expected, "{reason}");
            bench.end();
        }
    }

    #[tokio::test]
    async fn a_database_is_read_each_hour_between_the_merge_and_the_deploy() {
        for (blind, after, expected) in [
            (time::Duration::ZERO, 40, Verdict::NotFixed),
            (time::Duration::ZERO, 90, Verdict::Worse),
            (HOUR * 2, 90, Verdict::NotFixed),
        ] {
            let bench = Bench::start().await;
            bench.file_with_a_queue().await;
            let started_at = bench.now();
            bench.look().await;
            bench.merge().await;
            let merged_at = bench.now();
            bench.world.set(|seen| seen.queue = 40);
            for _ in 0..13 {
                bench.after(MINUTE * 5).await;
            }
            let read_at = [started_at, merged_at, merged_at + HOUR];
            assert_eq!(bench.world.looks_for(QUEUE), read_at);
            *bench.clock.lock().unwrap() += blind;
            bench.deploy(&[FIX]).await;
            let fix = bench.fix().await;
            let expected_before = if blind.is_zero() {
                sentinel::check::Reading::Found(40.0)
            } else {
                sentinel::check::Reading::Unreadable(
                    "it wasn't read in the 2 hours before the deploy".to_owned(),
                )
            };
            assert_eq!(*before_deploy(row(&fix, "Waiting orders")), expected_before);
            assert!(bench.world.looks_for(QUEUE).is_empty(), "a database has no past");
            bench.world.set(|seen| (seen.errors, seen.queue) = (Some(1.0), after));
            let (verdict, reason) = bench.end_the_watch().await;
            assert_eq!(verdict, expected, "{reason}");
            assert!(reason.contains("Waiting orders"), "{reason}");
            bench.end();
        }
    }

    #[tokio::test]
    async fn a_slow_database_is_not_skipped_when_garimpo_looks_only_each_hour() {
        let bench = Bench::start().await;
        bench.file_with_a_queue().await;
        bench.look().await;
        bench.merge().await;
        bench.after(DAY * 3).await;
        bench.world.looks_for(QUEUE);
        bench.world.set(|seen| seen.queue_takes = time::Duration::seconds(10));
        for queue in [20, 30, 40] {
            bench.world.set(|seen| seen.queue = queue);
            *bench.clock.lock().unwrap() = bench.fix().await.next_look_at.unwrap();
            let looked_at = bench.now();
            bench.look().await;
            assert_eq!(bench.world.looks_for(QUEUE), [looked_at]);
        }
        *bench.clock.lock().unwrap() = bench.fix().await.next_look_at.unwrap() - MINUTE * 5;
        bench.deploy(&[FIX]).await;
        let fix = bench.fix().await;
        let queue = row(&fix, "Waiting orders");
        assert_eq!(*before_deploy(queue), sentinel::check::Reading::Found(40.0));
        assert!(queue.before_deploy.as_ref().unwrap().at < fix.deployed_at.unwrap());
        bench.end();
    }
}
