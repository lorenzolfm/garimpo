type LoopsClient =
    crate::proto::loops_service_client::LoopsServiceClient<tonic::transport::Channel>;
type Reason = crate::proto::AnalysisRejectionReason;

const RUN: &str = "0198b2f0-0000-7000-8000-000000000001";
const RUN_ELSEWHERE: &str = "0198b2f0-0000-7000-8000-000000000002";

pub(super) struct Bench {
    pub(super) analyses: crate::serve::analyses_tests::Bench,
    pub(super) loops: LoopsClient,
}

pub(super) fn settings(name: &str) -> crate::proto::LoopSettings {
    crate::proto::LoopSettings {
        name: name.to_owned(),
        objective: "Keep the tests trustworthy.".to_owned(),
        cadence: crate::proto::LoopCadence::Weekly.into(),
        reads: vec![crate::proto::LoopRead::Runs.into(), crate::proto::LoopRead::Signals.into()],
        runs_per_week_max: 2,
        tokens_per_week_max: 100_000,
        page_url: None,
        template: None,
        tour: Vec::new(),
    }
}

fn suggestion(
    title: &str,
    signals: &serde_json::Value,
    runs: &serde_json::Value,
) -> serde_json::Value {
    let option = |title: &str| {
        serde_json::json!({
            "title": title,
            "summary": "Do it, @alice.",
            "impact": "Fewer reruns.",
            "scope": "One file.",
            "risk": "Little.",
            "risk_level": "low",
            "brief": "Change the clock in tests/clock.rs.",
        })
    };
    serde_json::json!({
        "title": title,
        "problem": "The clock test fails once a week.",
        "impact": "high",
        "options": [option("Fake the clock"), option("Retry the test")],
        "recommended": 0,
        "signals": signals,
        "runs": runs,
    })
}

fn cites(run: &str) -> serde_json::Value {
    serde_json::json!([{ "run_public_id": run, "note": "It failed here." }])
}

fn suggested(suggestions: &serde_json::Value) -> crate::serve::analyses_tests::Outcome {
    crate::serve::analyses_tests::answered(&serde_json::json!({
        "summary": "One flaky test.",
        "suggestions": suggestions,
    }))
}

impl Bench {
    pub(super) async fn start() -> Self {
        let analyses = Box::pin(crate::serve::analyses_tests::Bench::start()).await;
        let loops = LoopsClient::connect(analyses.served.grpc_url.clone()).await.unwrap();
        analyses
            .signals
            .client
            .batch_execute(&format!(
                "INSERT INTO projects (public_id, slug, github_owner, github_repo, github_repo_id,
                     installation_id, default_branch, visibility, trusted_authors_only,
                     trusted_authors, allow_forks, default_labels, enabled, created_at, updated_at)
                 VALUES (uuidv7(), 'elsewhere', 'acme', 'elsewhere', 987654, 1, 'main', 'private',
                     false, '{{}}', false, '{{}}', true, now(), now());
                 INSERT INTO runs (public_id, project_id, trigger_event, ref_name, head_sha, actor,
                     state, version, created_at, started_at, finished_at, updated_at)
                 SELECT CASE slug WHEN 'elo' THEN '{RUN}' ELSE '{RUN_ELSEWHERE}' END::uuid, id,
                     'push', 'refs/heads/main', repeat('a', 40), 'alice', 'failed', 1, now(),
                     now(), now(), now()
                   FROM projects WHERE slug IN ('elo', 'elsewhere')"
            ))
            .await
            .unwrap();
        Self { analyses, loops }
    }

    pub(super) fn pool(&self) -> &database::Pool {
        &self.analyses.signals.pool
    }

    async fn create(&self, name: &str) -> Result<String, tonic::Status> {
        let request = crate::proto::CreateLoopRequest {
            project_public_id: self.analyses.project(),
            settings: Some(settings(name)),
        };
        let created = self.loops.clone().create_loop(self.analyses.with_session(request)).await?;
        Ok(created.into_inner().loop_public_id)
    }

    pub(super) async fn run(
        &self,
        id: &str,
    ) -> Result<crate::proto::RunLoopResponse, tonic::Status> {
        let request = crate::proto::RunLoopRequest { loop_public_id: id.to_owned() };
        let answer = self.loops.clone().run_loop(self.analyses.with_session(request)).await?;
        Ok(answer.into_inner())
    }

    pub(super) async fn pause(&self, id: &str, paused: bool) -> u32 {
        let request = crate::proto::SetLoopPausedRequest { loop_public_id: id.to_owned(), paused };
        let request = self.analyses.with_session(request);
        self.loops.clone().set_loop_paused(request).await.unwrap().into_inner().cancelled
    }

    pub(super) async fn get(&self, id: &str) -> crate::proto::GetLoopResponse {
        let request = crate::proto::GetLoopRequest { loop_public_id: id.to_owned() };
        let request = self.analyses.with_session(request);
        self.loops.clone().get_loop(request).await.unwrap().into_inner()
    }

    async fn inbox(&self, tray: crate::proto::InboxTray) -> crate::proto::ListInboxResponse {
        let request = crate::proto::ListInboxRequest { tray: tray.into(), ..Default::default() };
        let request = self.analyses.with_session(request);
        self.loops.clone().list_inbox(request).await.unwrap().into_inner()
    }

    pub(super) async fn detail(&self, id: &str) -> crate::proto::GetSuggestionResponse {
        let request = crate::proto::GetSuggestionRequest { suggestion_public_id: id.to_owned() };
        let request = self.analyses.with_session(request);
        self.loops.clone().get_suggestion(request).await.unwrap().into_inner()
    }

    pub(super) async fn dismiss(&self, id: &str, reason: &str) -> Result<(), tonic::Status> {
        let request = crate::proto::DismissSuggestionRequest {
            suggestion_public_id: id.to_owned(),
            reason: reason.to_owned(),
        };
        let request = self.analyses.with_session(request);
        self.loops.clone().dismiss_suggestion(request).await.map(|_| ())
    }

    async fn reflect(&self, id: &str) -> Result<(), tonic::Status> {
        let request = crate::proto::ReflectSuggestionRequest {
            suggestion_public_id: id.to_owned(),
            outcome: crate::proto::SuggestionOutcome::Worked.into(),
            note: Some("No failure in two weeks.".to_owned()),
        };
        let request = self.analyses.with_session(request);
        self.loops.clone().reflect_suggestion(request).await.map(|_| ())
    }

    async fn work(&self, id: &str, answer: serde_json::Value) -> crate::proto::LoopRun {
        let (_, harness) = crate::serve::analyses_tests::fake("claude", move |_, _| {
            std::future::ready(suggested(&answer))
        });
        self.run(id).await.unwrap();
        self.work_until_ended(id, harness).await
    }

    async fn work_until_ended(
        &self,
        id: &str,
        harness: Box<dyn garimpo_analyst::harness::Harness>,
    ) -> crate::proto::LoopRun {
        let last = async || self.get(id).await.runs.into_iter().next().unwrap();
        self.analyses.work_until(&[harness], async || last().await.finished_at.is_some()).await;
        last().await
    }

    pub(super) fn client(&self) -> &tokio_postgres::Client {
        &self.analyses.signals.client
    }

    pub(super) async fn suggestion(&self) -> (String, String) {
        let id = self.create("Tests").await.unwrap();
        let run =
            self.work(&id, serde_json::json!([suggestion("Flaky", &EMPTY, &cites(RUN))])).await;
        assert_eq!(run.state(), crate::proto::AnalysisState::Completed, "{run:?}");
        let found = self.get(&id).await.suggestions.into_iter().next().unwrap();
        (id, found.public_id)
    }

    async fn start_with(
        &self,
        opener: &FakeOpener,
        id: &str,
        option: usize,
    ) -> features::loops::StartOutcome {
        let detail = self.detail(id).await;
        let chosen = &detail.options[option.min(1)];
        let draft =
            features::loops::brief::Draft::parse(&chosen.issue_title, &chosen.issue_body).unwrap();
        let id = id.parse().unwrap();
        let starting =
            features::loops::start(self.pool(), Some(opener), id, option, None, &draft, None);
        database::within(database::Budget::of(2), starting).await.unwrap()
    }

    pub(super) async fn track(&self, tracker: &FakeTracker) -> features::loops::Tracked {
        let tracking = features::loops::track(self.pool(), tracker);
        let budget = database::Budget::of(features::loops::TRACK_TRANSACTIONS_MAX);
        database::within(budget, tracking).await.unwrap()
    }

    async fn state(&self, id: &str) -> crate::proto::SuggestionState {
        self.detail(id).await.item.unwrap().suggestion.unwrap().state()
    }
}

const EMPTY: serde_json::Value = serde_json::Value::Array(Vec::new());

#[derive(Default)]
pub(super) struct FakeOpener {
    pub(super) fails: Option<features::insights::IssueOpenError>,
    pub(super) is_slow: bool,
    pub(super) label: Option<&'static str>,
    pub(super) opened: std::sync::Mutex<Vec<(String, String)>>,
}

impl features::insights::IssueOpener for FakeOpener {
    fn details_base_url(&self) -> Option<&str> {
        Some("https://garimpo.test/")
    }

    fn answer_issue<'a>(
        &'a self,
        _: &'a database::types::GithubLogin,
        _: &'a database::types::GithubRepoName,
        _: Option<database::types::PositiveBigint>,
        issue_number: database::types::PositiveInteger,
        answer: features::insights::IssueAnswer<'a>,
    ) -> features::insights::Answering<'a> {
        assert_eq!(*issue_number, 7);
        let said = match answer {
            features::insights::IssueAnswer::Comment(text) => {
                ("comment".to_owned(), text.to_owned())
            },
            features::insights::IssueAnswer::Reopen => ("reopen".to_owned(), String::new()),
        };
        self.opened.lock().unwrap().push(said);
        Box::pin(std::future::ready(Ok(())))
    }

    fn open_issue<'a>(
        &'a self,
        owner: &'a database::types::GithubLogin,
        repo: &'a database::types::GithubRepoName,
        _: Option<database::types::PositiveBigint>,
        title: &'a str,
        body: &'a str,
        labels: &'a [String],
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
        Box::pin(async move {
            assert_eq!(labels, [self.label.unwrap_or("garimpo-loop")]);
            if self.is_slow {
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }
            if let Some(error) = &self.fails {
                return Err(error.clone());
            }
            self.opened.lock().unwrap().push((title.to_owned(), body.to_owned()));
            Ok(features::insights::OpenedIssue {
                number: 7.try_into().unwrap(),
                url: format!("https://github.com/{}/{}/issues/7", owner.as_str(), repo.as_str()),
            })
        })
    }
}

pub(super) struct FakeTracker(Result<features::loops::TrackedIssue, ()>);

impl FakeTracker {
    pub(super) fn saw(is_open: bool, closed_by: Option<features::loops::PullRequestState>) -> Self {
        let closed_by = closed_by
            .map(|state| features::loops::ClosingPullRequest {
                merge: None,
                number: 8.try_into().unwrap(),
                state,
            })
            .into_iter()
            .collect();
        Self(Ok(features::loops::TrackedIssue { is_open, closed_by }))
    }
}

impl features::loops::IssueTracker for FakeTracker {
    fn track_issue<'a>(
        &'a self,
        _: &'a database::types::GithubLogin,
        _: &'a database::types::GithubRepoName,
        _: Option<database::types::PositiveBigint>,
        issue_number: database::types::PositiveInteger,
    ) -> features::loops::Tracking<'a> {
        assert_eq!(*issue_number, 7);
        let answer =
            self.0.clone().map_err(|()| features::insights::IssueFetchError::new("GitHub is down"));
        Box::pin(std::future::ready(answer))
    }
}

#[tokio::test]
async fn a_run_keeps_only_suggestions_with_evidence_that_checks_out() {
    let bench = Bench::start().await;
    let matrix = crate::serve::signals_tests::matrix(1, 3);
    bench.analyses.signals.grafana.answer("/uid/mimir/api/v1/query_range", 200, &matrix);
    let id = bench.create("Tests").await.unwrap();
    let router = bench.analyses.signals.router.clone();
    let (watched, harness) = crate::serve::analyses_tests::fake("claude", move |_, token| {
        let router = router.clone();
        async move {
            let own = crate::serve::analyses_tests::result_id(&router, &token).await;
            let signal = |value| {
                let evidence = crate::serve::analyses_tests::evidence(&own, value);
                serde_json::json!([{ "note": "Errors rise.", "evidence": evidence[0] }])
            };
            let mut one_option = suggestion("One option", &EMPTY, &cites(RUN));
            one_option["options"].as_array_mut().unwrap().pop();
            suggested(&serde_json::json!([
                suggestion("Flaky clock", &signal(1.5), &cites(RUN)),
                suggestion("flaky, CLOCK!", &EMPTY, &cites(RUN)),
                suggestion("A feeling", &EMPTY, &EMPTY),
                suggestion("Not ours", &EMPTY, &cites(RUN_ELSEWHERE)),
                one_option,
            ]))
        }
    });
    assert!(!bench.run(&id).await.unwrap().already_open);
    assert!(bench.run(&id).await.unwrap().already_open);
    let run = bench.work_until_ended(&id, harness).await;

    assert_eq!(run.state(), crate::proto::AnalysisState::Completed, "{run:?}");
    assert_eq!((run.input_tokens, run.output_tokens, run.cost_microusd), (10, 2, Some(1_500)));
    let rejected: Vec<_> = run
        .rejections
        .iter()
        .map(|rejection| (rejection.title.as_str(), rejection.reason()))
        .collect();
    assert_eq!(
        rejected,
        [
            ("flaky, CLOCK!", Reason::Duplicate),
            ("A feeling", Reason::CitesNothing),
            ("Not ours", Reason::UnknownResult),
            ("One option", Reason::Invalid),
        ]
    );
    let found = bench.get(&id).await;
    assert_eq!(found.suggestions.len(), 1);
    let usage = found.r#loop.unwrap().r#use.unwrap();
    assert_eq!((usage.runs, usage.tokens, usage.cost_microusd), (1, 12, Some(1_500)));
    let detail = bench.detail(&found.suggestions[0].public_id).await;
    assert_eq!((detail.options.len(), detail.signals.len(), detail.runs.len()), (2, 1, 1));
    assert!(detail.options[0].issue_body.contains("Change the clock in tests/clock.rs."));
    assert!(!detail.options[0].issue_body.contains("@alice"), "agents notify nobody");
    assert!(!detail.can_file && !detail.being_started && !detail.start_was_interrupted);
    let list = bench.analyses.list().await;
    assert!(list.analyses.is_empty(), "the runs of a loop show on the loop");
    assert!(bench.analyses.is_refused(&watched.last_token()).await);
    bench.analyses.signals.closer.close();
}

#[tokio::test]
async fn a_loop_reads_only_what_its_settings_name() {
    let bench = Bench::start().await;
    let id = bench.create("Tests").await.unwrap();
    let router = bench.analyses.signals.router.clone();
    let answers = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = std::sync::Arc::clone(&answers);
    let (_, harness) = crate::serve::analyses_tests::fake("claude", move |_, token| {
        let (router, seen) = (router.clone(), std::sync::Arc::clone(&seen));
        async move {
            for tool in ["list_runs", "list_insights"] {
                let arguments = serde_json::json!({ "project_slug": "elo" });
                let call =
                    crate::serve::mcp_tests::call_tool(&router, &token, tool, arguments).await;
                seen.lock().unwrap().push((tool, call.to_string()));
            }
            suggested(&EMPTY)
        }
    });
    bench.run(&id).await.unwrap();
    let run = bench.work_until_ended(&id, harness).await;
    assert_eq!(run.state(), crate::proto::AnalysisState::Completed);
    let answers = answers.lock().unwrap().clone();
    let is_refused = |answer: &str| answer.contains("may not read");
    assert!(!is_refused(&answers[0].1), "{answers:?}");
    assert!(is_refused(&answers[1].1), "{answers:?}");
    bench.analyses.signals.closer.close();
}

#[tokio::test]
async fn a_loop_stops_at_its_budget_and_when_paused() {
    let bench = Bench::start().await;
    let id = bench.create("Tests").await.unwrap();
    assert_eq!(bench.create("Tests").await.unwrap_err().code(), tonic::Code::AlreadyExists);
    bench.run(&id).await.unwrap();
    assert_eq!(bench.pause(&id, true).await, 1);
    assert_eq!(bench.run(&id).await.unwrap_err().code(), tonic::Code::FailedPrecondition);
    let due = || async {
        let due = features::loops::enqueue_due(bench.pool());
        database::within(database::Budget::of(1), due).await.unwrap()
    };
    assert_eq!(due().await, features::loops::Enqueued::default());
    assert_eq!(bench.pause(&id, false).await, 0);

    bench.work(&id, EMPTY).await;
    bench.work(&id, EMPTY).await;
    let refused = bench.run(&id).await.unwrap_err();
    assert_eq!(refused.code(), tonic::Code::ResourceExhausted, "{refused}");
    let usage = bench.get(&id).await.r#loop.unwrap().r#use.unwrap();
    assert_eq!((usage.runs, usage.spent()), (2, crate::proto::LoopSpentBudget::Runs));
    let sql = "UPDATE analyses SET requested_at = requested_at - INTERVAL '8 days'";
    let changed = bench.analyses.signals.client.execute(sql, &[]).await;
    assert!(changed.is_err(), "history is immutable");

    let other = bench.create("Other").await.unwrap();
    assert_eq!(due().await, features::loops::Enqueued { runs: 1, over_budget: 0 });
    assert_eq!(due().await, features::loops::Enqueued::default());
    assert_eq!(bench.get(&other).await.runs[0].trigger(), crate::proto::AnalysisTrigger::Cadence);
    bench.analyses.signals.closer.close();
}

#[tokio::test]
async fn only_a_start_files_an_issue_and_it_files_one() {
    let bench = Bench::start().await;
    let (_, id) = bench.suggestion().await;
    let needs_you = bench.inbox(crate::proto::InboxTray::NeedsYou).await;
    assert_eq!((needs_you.groups.len(), needs_you.needs_you, needs_you.in_flight), (1, 1, 0));

    let request = crate::proto::StartSuggestionRequest {
        suggestion_public_id: id.clone(),
        option: 0,
        issue_title: "Fix it".to_owned(),
        issue_body: "Please".to_owned(),
        design_version_public_id: None,
    };
    let anonymous = bench.loops.clone().start_suggestion(request.clone()).await.unwrap_err();
    assert_eq!(anonymous.code(), tonic::Code::Unauthenticated);
    let request = bench.analyses.with_session(request);
    let without_app = bench.loops.clone().start_suggestion(request).await.unwrap_err();
    assert_eq!(without_app.code(), tonic::Code::FailedPrecondition);

    let failing = |error| FakeOpener { fails: Some(error), ..FakeOpener::default() };
    let why = || "GitHub is down".to_owned();
    for (error, outcome, may_exist) in [
        (
            features::insights::IssueOpenError::Unconfirmed(why()),
            features::loops::StartOutcome::GithubUnconfirmed(why()),
            true,
        ),
        (
            features::insights::IssueOpenError::Refused(why()),
            features::loops::StartOutcome::GithubRefused(why()),
            false,
        ),
    ] {
        assert_eq!(bench.start_with(&failing(error), &id, 0).await, outcome);
        assert_eq!(bench.state(&id).await, crate::proto::SuggestionState::New);
        let detail = bench.detail(&id).await;
        assert!(!detail.being_started);
        assert_eq!(detail.start_was_interrupted, may_exist);
    }
    let opener = FakeOpener { is_slow: true, ..FakeOpener::default() };
    assert_eq!(
        bench.start_with(&opener, &id, 2).await,
        features::loops::StartOutcome::NoSuchOption
    );
    let (first, second) =
        tokio::join!(bench.start_with(&opener, &id, 1), bench.start_with(&opener, &id, 0));
    let started = |outcome: &features::loops::StartOutcome| {
        matches!(outcome, features::loops::StartOutcome::Started { .. })
    };
    assert!(started(&first) != started(&second), "{first:?} {second:?}");
    let issues = opener.opened.lock().unwrap().clone();
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].0, "Flaky");
    assert!(issues[0].1.contains(&format!("<!-- garimpo-suggestion: {id} -->")));
    assert!(issues[0].1.contains(&format!("https://garimpo.test/inbox/suggestion/{id}")));
    assert_eq!(
        bench.start_with(&opener, &id, 0).await,
        features::loops::StartOutcome::NotNew(database::types::loops::SuggestionState::Started)
    );
    let refused = bench.dismiss(&id, "Too late").await.unwrap_err();
    assert_eq!(refused.code(), tonic::Code::FailedPrecondition);
    assert_eq!(bench.inbox(crate::proto::InboxTray::InFlight).await.groups.len(), 1);
    bench.analyses.signals.closer.close();
}

#[tokio::test]
async fn a_started_suggestion_follows_github_until_a_person_reflects() {
    let bench = Bench::start().await;
    let (_, id) = bench.suggestion().await;
    let nothing = features::loops::Tracked::default();
    assert_eq!(bench.track(&FakeTracker(Err(()))).await, nothing, "it isn't started yet");
    let started = bench.start_with(&FakeOpener::default(), &id, 1).await;
    assert!(matches!(started, features::loops::StartOutcome::Started { .. }), "{started:?}");
    assert_eq!(bench.track(&FakeTracker(Err(()))).await.errors, 1);
    assert_eq!(bench.reflect(&id).await.unwrap_err().code(), tonic::Code::FailedPrecondition);

    let (draft, open, merged) = (
        features::loops::PullRequestState::Draft,
        features::loops::PullRequestState::Open,
        features::loops::PullRequestState::Merged,
    );
    for (is_open, closed_by, moved, state) in [
        (true, None, 0, crate::proto::SuggestionState::Started),
        (true, Some(draft), 1, crate::proto::SuggestionState::InProgress),
        (true, Some(open), 1, crate::proto::SuggestionState::ReadyForReview),
        (true, Some(open), 0, crate::proto::SuggestionState::ReadyForReview),
        (true, None, 1, crate::proto::SuggestionState::Started),
        (false, Some(merged), 1, crate::proto::SuggestionState::Merged),
        (true, None, 0, crate::proto::SuggestionState::Merged),
    ] {
        let tracked = bench.track(&FakeTracker::saw(is_open, closed_by)).await;
        assert_eq!((tracked.moved, bench.state(&id).await), (moved, state));
    }
    assert_eq!(bench.inbox(crate::proto::InboxTray::NeedsYou).await.groups.len(), 1);
    bench.reflect(&id).await.unwrap();
    let detail = bench.detail(&id).await;
    let found = detail.item.unwrap().suggestion.unwrap();
    assert_eq!(found.state(), crate::proto::SuggestionState::Reflected);
    assert_eq!(found.outcome(), crate::proto::SuggestionOutcome::Worked);
    assert!(found.pull_request_url.unwrap().ends_with("/pull/8"));
    assert_eq!(detail.chosen_option, Some(1));
    let entered: Vec<_> = detail.events.iter().map(crate::proto::SuggestionEvent::state).collect();
    assert_eq!(
        entered,
        [
            crate::proto::SuggestionState::New,
            crate::proto::SuggestionState::Started,
            crate::proto::SuggestionState::InProgress,
            crate::proto::SuggestionState::ReadyForReview,
            crate::proto::SuggestionState::Started,
            crate::proto::SuggestionState::Merged,
            crate::proto::SuggestionState::Reflected,
        ]
    );
    bench.analyses.signals.closer.close();
}

#[tokio::test]
async fn the_next_run_learns_why_a_suggestion_was_dismissed() {
    let bench = Bench::start().await;
    let (loop_id, id) = bench.suggestion().await;
    assert_eq!(bench.dismiss(&id, " ").await.unwrap_err().code(), tonic::Code::InvalidArgument);
    bench.dismiss(&id, "We delete this test next week.").await.unwrap();
    let request = crate::proto::AddContextItemRequest {
        project_public_id: bench.analyses.project(),
        kind: crate::proto::ContextKind::Instruction.into(),
        title: "House rules".to_owned(),
        url: None,
        body: Some("Never raise a timeout.".to_owned()),
        file_path: None,
        as_instruction: false,
    };
    let request = bench.analyses.with_session(request);
    let added = bench.loops.clone().add_context_item(request).await.unwrap().into_inner();
    bench.run(&loop_id).await.unwrap();
    let assignment = bench.analyses.lease().await;
    assert_eq!(assignment.kind(), garimpo_analyst::proto::AnalysisKind::Suggest);
    for expected in
        ["Flaky", "We delete this test next week.", "Never raise a timeout.", "trustworthy"]
    {
        assert!(assignment.prompt.contains(expected), "{expected}: {}", assignment.prompt);
    }
    assert_eq!(bench.pause(&loop_id, true).await, 1);
    assert!(bench.analyses.is_refused(&assignment.mcp_token).await);

    let remove = || {
        let item_public_id = added.item.clone().unwrap().public_id;
        let request = crate::proto::RemoveContextItemRequest { item_public_id };
        let request = bench.analyses.with_session(request);
        let mut loops = bench.loops.clone();
        async move { loops.remove_context_item(request).await }
    };
    remove().await.unwrap();
    assert_eq!(remove().await.unwrap_err().code(), tonic::Code::NotFound);
    let request = crate::proto::GetProjectLoopsRequest { project_slug: "elo".to_owned() };
    let request = bench.analyses.with_session(request);
    let project = bench.loops.clone().get_project_loops(request).await.unwrap().into_inner();
    assert!(project.context.is_empty() && project.loops[0].paused);
    assert_eq!(project.project_public_id, bench.analyses.project());
    let logged = "SELECT count(*) FROM admin_logs WHERE method LIKE '%LoopsService/%'";
    assert_eq!(bench.analyses.signals.count(logged).await, 9);
    bench.analyses.signals.closer.close();
}

#[tokio::test]
async fn a_session_that_is_due_for_a_touch_still_reads() {
    let bench = Box::pin(Bench::start()).await;
    let id = bench.create("Tests").await.unwrap();
    let client = &bench.analyses.signals.client;
    let earlier = crate::serve::admin_tests::SIGN_IN_WAS_EARLIER;
    assert!(client.execute(earlier, &[]).await.unwrap() > 0);
    let age = async || {
        let aged = "UPDATE admin_sessions SET last_seen_at = created_at";
        assert!(client.execute(aged, &[]).await.unwrap() > 0);
    };
    age().await;
    bench.get(&id).await;
    age().await;
    bench.inbox(crate::proto::InboxTray::NeedsYou).await;
    age().await;
    bench.analyses.list().await;
    age().await;
    let request = crate::proto::GetProjectLoopsRequest { project_slug: "elo".to_owned() };
    let request = bench.analyses.with_session(request);
    let found = bench.loops.clone().get_project_loops(request).await.unwrap().into_inner();
    assert_eq!(found.templates.len(), features::loops::templates::ALL.len());
    bench.analyses.signals.closer.close();
}

struct Cited {
    bench: Bench,
    id: features::inbox::item::ItemId,
}

impl Cited {
    async fn start(goal: &'static str) -> Self {
        let bench = Bench::start().await;
        let matrix = crate::serve::signals_tests::matrix(1, 3);
        bench.analyses.signals.grafana.answer("/uid/mimir/api/v1/query_range", 200, &matrix);
        let id = bench.create("Tests").await.unwrap();
        let router = bench.analyses.signals.router.clone();
        let (_, harness) = crate::serve::analyses_tests::fake("claude", move |_, token| {
            let router = router.clone();
            async move {
                let own = crate::serve::analyses_tests::result_id(&router, &token).await;
                let evidence = crate::serve::analyses_tests::evidence(&own, 1.5);
                let mut signal =
                    serde_json::json!({ "note": "Errors rise.", "evidence": evidence[0] });
                if !goal.is_empty() {
                    signal["goal"] = goal.into();
                }
                let signals = serde_json::json!([signal]);
                suggested(&serde_json::json!([suggestion("Flaky", &signals, &EMPTY)]))
            }
        });
        bench.run(&id).await.unwrap();
        let run = bench.work_until_ended(&id, harness).await;
        assert_eq!(run.rejections, [], "{run:?}");
        let found = bench.get(&id).await.suggestions.remove(0).public_id.parse().unwrap();
        Self { bench, id: features::inbox::item::ItemId::Suggestion(found) }
    }

    async fn plan(&self) -> sentinel::check::Plan {
        let around = features::inbox::detail::Around {
            config: None,
            base_url: Some("https://garimpo.test/"),
            can_file: true,
        };
        let preparing =
            features::fixes::acts::prepare(self.bench.pool(), around, self.id.clone(), None);
        match Box::pin(database::within(database::Budget::of(1), preparing)).await.unwrap() {
            features::fixes::acts::PrepareOutcome::Prepared(prepared) => prepared.plan.unwrap(),
            other => panic!("{other:?}"),
        }
    }

    async fn check_now(&self) -> String {
        let pool = self.bench.pool();
        let asking = features::fixes::acts::check_now(pool, None, self.id.clone(), None);
        let asked = Box::pin(database::within(database::Budget::of(1), asking)).await.unwrap();
        assert_eq!(asked, features::inbox::deeds::DeedOutcome::Done);
        let (cipher, reader) = (
            seal::testing::cipher(),
            garimpo::data_sources::GrafanaConnector::new(
                garimpo::github::client::SharedTls::default(),
            ),
        );
        let sources = features::fixes::Sources {
            pool,
            config: None,
            eyes: None,
            github: None,
            signals: Some(features::signals::Garimpo { pool, cipher: &cipher, reader: &reader }),
            integrations: None,
        };
        let mut looks = 0;
        loop {
            let budget = database::Budget::of(features::fixes::watch::LOOK_TRANSACTIONS_MAX);
            let looking = features::fixes::watch::look_at_due(sources, || false);
            let looked = Box::pin(database::within(budget, looking)).await.unwrap();
            assert_eq!(looked.errors, 0);
            if looked.looked_at == 0 {
                break;
            }
            looks += 1;
            assert!(looks <= 3, "the answer takes too many looks");
        }
        let sql = "SELECT string_agg(concat_ws(' ', stage, outcome, value, note), '; '
                       ORDER BY stage) FROM fix_readings WHERE position = 0";
        self.bench.client().query_one(sql, &[]).await.unwrap().get(0)
    }
}

#[tokio::test]
async fn a_cited_signal_is_measured_again_in_the_scope_it_was_cited_from() {
    let cited = Cited::start("").await;
    let plan = cited.plan().await;
    let check = &plan.checks[0];
    assert_eq!((check.before, check.comparison), (Some(1.5), sentinel::config::Comparison::Above));
    assert!((check.threshold - 1.2).abs() < 1e-9, "{check:?}");
    assert!(plan.notes.iter().any(|note| note.contains("lower value as better")), "{plan:?}");
    let higher = Cited::start("higher").await;
    let opposite = higher.plan().await;
    assert_eq!(opposite.checks[0].comparison, sentinel::config::Comparison::Below);
    assert!((opposite.checks[0].threshold - 1.8).abs() < 1e-9);
    assert!(!opposite.notes.iter().any(|note| note.contains("lower value as better")));
    higher.bench.analyses.signals.closer.close();

    let pool = cited.bench.pool();
    let opening = features::fixes::acts::open(pool, cited.id.clone(), &plan, None, None);
    let opened = database::within(database::Budget::of(1), opening).await.unwrap();
    assert_eq!(opened, features::fixes::acts::OpenOutcome::Opened);
    let read = cited.check_now().await;
    let unknown = "before_deploy unreadable garimpo doesn't know when the fix began to run";
    assert_eq!(read, format!("before found 1.5; {unknown}; asked found 1.5"));

    let change = async |sql: &str| cited.bench.client().batch_execute(sql).await.unwrap();
    change("UPDATE project_observability SET service_names = ARRAY['elo']").await;
    let read = cited.check_now().await;
    assert!(
        read.contains("asked unreadable the project's scope changed after the start"),
        "{read}"
    );
    change("UPDATE project_observability SET service_names = ARRAY['elo', 'elo-signet']").await;
    assert!(cited.check_now().await.ends_with("asked found 1.5"));
    change("UPDATE data_sources SET enabled = false").await;
    let read = cited.check_now().await;
    assert!(read.contains("asked unreadable"), "{read}");
    cited.bench.analyses.signals.closer.close();
}

#[tokio::test]
async fn get_loop_returns_the_matching_template_and_omits_it_for_custom_loops() {
    let bench = Box::pin(Bench::start()).await;
    let custom_id = bench.create("Custom").await.unwrap();
    let custom = bench.get(&custom_id).await;
    assert_eq!(custom.template, None);

    let mut ux_settings = settings("UX review");
    ux_settings.template = Some("ux-review".to_owned());
    ux_settings.reads = vec![crate::proto::LoopRead::Insights.into()];
    ux_settings.tour = vec![crate::proto::TourPage {
        url: "https://elo.example/".to_owned(),
        label: "Home".to_owned(),
        is_competitor: false,
    }];
    let request = crate::proto::CreateLoopRequest {
        project_public_id: bench.analyses.project(),
        settings: Some(ux_settings),
    };
    let created =
        bench.loops.clone().create_loop(bench.analyses.with_session(request)).await.unwrap();
    let found = bench.get(&created.into_inner().loop_public_id).await;
    let template = found.template.expect("templated loop returns its template");
    assert_eq!(template.area(), crate::proto::LoopTemplateArea::Product);
    assert_eq!(template.pages(), crate::proto::LoopTemplatePages::Needed);
    let returned = template.settings.expect("template includes settings");
    assert_eq!(returned.template.as_deref(), Some("ux-review"));
    assert_eq!(returned.name, "UX review");
    bench.analyses.signals.closer.close();
}

#[tokio::test]
async fn of_project_and_enqueue_due_run_constant_statement_counts() {
    use opentelemetry::trace::TracerProvider as _;
    use tracing_subscriber::layer::SubscriberExt as _;

    let spans = opentelemetry_sdk::trace::InMemorySpanExporter::default();
    let traces = opentelemetry_sdk::trace::SdkTracerProvider::builder()
        .with_simple_exporter(spans.clone())
        .build();
    let layer = tracing_opentelemetry::layer().with_tracer(traces.tracer("loops-test"));
    let subscriber = tracing::subscriber::set_default(tracing_subscriber::registry().with(layer));

    let bench = Box::pin(Bench::start()).await;
    let project_slug: database::types::ProjectSlug = "elo".parse().unwrap();
    let lookup = || features::observability::ProjectLookup::Slug(project_slug.clone());

    let count_statements = || -> usize {
        spans
            .get_finished_spans()
            .unwrap()
            .iter()
            .filter(|span| matches!(span.name.as_ref(), "read transaction" | "write transaction"))
            .map(|span| span.events.len())
            .sum()
    };

    spans.reset();
    let empty_project = database::within(
        database::Budget::of(1),
        features::loops::of_project(bench.pool(), lookup()),
    )
    .await
    .unwrap();
    let features::loops::ProjectLoopsOutcome::Found(found) = empty_project else {
        panic!("expected project to be found");
    };
    assert_eq!(found.loops, []);
    assert_eq!(count_statements(), 3, "empty project should run 3 statements");

    spans.reset();
    let none_due =
        database::within(database::Budget::of(1), features::loops::enqueue_due(bench.pool()))
            .await
            .unwrap();
    assert_eq!(none_due, features::loops::Enqueued::default());
    assert_eq!(count_statements(), 1, "enqueue_due with no cadence loops should run 1 statement");

    let mut loop_ids = Vec::new();
    for index in 0..5 {
        loop_ids.push(bench.create(&format!("Loop {index}")).await.unwrap());
    }
    let first_run = bench
        .work(&loop_ids[0], serde_json::json!([suggestion("Flaky", &EMPTY, &cites(RUN))]))
        .await;
    assert_eq!(first_run.state(), crate::proto::AnalysisState::Completed);

    spans.reset();
    let loaded = database::within(
        database::Budget::of(1),
        features::loops::of_project(bench.pool(), lookup()),
    )
    .await
    .unwrap();
    let features::loops::ProjectLoopsOutcome::Found(project) = loaded else {
        panic!("expected project to be found");
    };
    assert_eq!(project.loops.len(), 5);
    assert_eq!(project.loops[0].new_suggestions, 1);
    assert_eq!(project.loops[0].used.runs, 1);
    assert!(project.loops[0].last_run.is_some());
    assert_eq!(project.loops[1].new_suggestions, 0);
    assert_eq!(project.loops[1].used, database::queries::loops::Used::default());
    assert!(project.loops[1].last_run.is_none());
    assert_eq!(count_statements(), 6, "of_project with 5 loops should run 6 statements");

    let enqueued =
        database::within(database::Budget::of(1), features::loops::enqueue_due(bench.pool()))
            .await
            .unwrap();
    assert_eq!(enqueued, features::loops::Enqueued { runs: 4, over_budget: 0 });

    spans.reset();
    let none_due_again =
        database::within(database::Budget::of(1), features::loops::enqueue_due(bench.pool()))
            .await
            .unwrap();
    assert_eq!(none_due_again, features::loops::Enqueued::default());
    assert_eq!(
        count_statements(),
        2,
        "enqueue_due with 5 non-due cadence loops should run 2 statements"
    );

    bench.analyses.signals.closer.close();
    drop(subscriber);
}

#[tokio::test]
async fn repo_file_context_edits_and_leases_within_budget_and_clears_on_retry() {
    let bench = Box::pin(Bench::start()).await;
    let loop_id = bench.create("Repo context").await.unwrap();

    let add_req = crate::proto::AddContextItemRequest {
        project_public_id: bench.analyses.project(),
        kind: crate::proto::ContextKind::RepoFile.into(),
        title: "Architecture".to_owned(),
        url: None,
        body: Some("System map".to_owned()),
        file_path: Some("docs/architecture.md".to_owned()),
        as_instruction: false,
    };
    let added = bench
        .loops
        .clone()
        .add_context_item(bench.analyses.with_session(add_req))
        .await
        .unwrap()
        .into_inner()
        .item
        .unwrap();
    assert_eq!(added.file_path.as_deref(), Some("docs/architecture.md"));
    assert!(!added.as_instruction);

    let edit_req = crate::proto::UpdateContextItemRequest {
        item_public_id: added.public_id.clone(),
        kind: crate::proto::ContextKind::RepoFile.into(),
        title: "Agent rules".to_owned(),
        url: None,
        body: None,
        file_path: Some("AGENTS.md".to_owned()),
        as_instruction: true,
    };
    let updated = bench
        .loops
        .clone()
        .update_context_item(bench.analyses.with_session(edit_req))
        .await
        .unwrap()
        .into_inner()
        .item
        .unwrap();
    assert_eq!(updated.public_id, added.public_id);
    assert_eq!(updated.title, "Agent rules");
    assert_eq!(updated.file_path.as_deref(), Some("AGENTS.md"));
    assert!(updated.as_instruction);

    let design_system_id: String = bench
        .analyses
        .signals
        .client
        .query_one(
            "INSERT INTO project_context_items (public_id, project_id, kind, title, url, body,
                 created_at)
             SELECT uuidv7(), id, 'design_system', 'Tokens', 'https://elo.example', 'Palette', now()
               FROM projects WHERE slug = 'elo'
             RETURNING public_id::text",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    let edit_readonly = crate::proto::UpdateContextItemRequest {
        item_public_id: design_system_id,
        kind: crate::proto::ContextKind::Note.into(),
        title: "Overwrite".to_owned(),
        url: None,
        body: Some("Nope".to_owned()),
        file_path: None,
        as_instruction: false,
    };
    assert_eq!(
        bench
            .loops
            .clone()
            .update_context_item(bench.analyses.with_session(edit_readonly))
            .await
            .unwrap_err()
            .code(),
        tonic::Code::FailedPrecondition
    );

    let edit_missing = crate::proto::UpdateContextItemRequest {
        item_public_id: "0198b2f0-0000-7000-8000-000000000099".to_owned(),
        kind: crate::proto::ContextKind::Note.into(),
        title: "Missing".to_owned(),
        url: None,
        body: Some("Nope".to_owned()),
        file_path: None,
        as_instruction: false,
    };
    assert_eq!(
        bench
            .loops
            .clone()
            .update_context_item(bench.analyses.with_session(edit_missing))
            .await
            .unwrap_err()
            .code(),
        tonic::Code::NotFound
    );

    bench.run(&loop_id).await.unwrap();
    let first = bench.analyses.lease().await;
    assert_eq!(first.claim.as_ref().unwrap().attempt, 1);

    let project_view =
        bench
            .loops
            .clone()
            .get_project_loops(bench.analyses.with_session(crate::proto::GetProjectLoopsRequest {
                project_slug: "elo".to_owned(),
            }))
            .await
            .unwrap()
            .into_inner();
    let recorded = &project_view.loops[0].last_run.as_ref().unwrap().context_files;
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].file_path, "AGENTS.md");
    assert_eq!(recorded[0].status(), crate::proto::ContextFileStatus::Unreadable);

    let remove_req =
        crate::proto::RemoveContextItemRequest { item_public_id: added.public_id.clone() };
    bench.loops.clone().remove_context_item(bench.analyses.with_session(remove_req)).await.unwrap();

    let second = bench.analyses.lease().await;
    assert_eq!(second.claim.as_ref().unwrap().attempt, 2);

    let detail = bench.get(&loop_id).await;
    assert_eq!(detail.runs[0].context_files, []);
    bench.analyses.signals.closer.close();
}
