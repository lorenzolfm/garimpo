type Bench = crate::serve::analyses_tests::Bench;
type Outcome = features::analyses::review::FileOutcome;

const METRICS: &str = "/uid/mimir/api/v1/query_range";
const LOGS: &str = "/uid/loki/loki/api/v1/query_range";
const LOG_LINE: &str = "payment txn8812 of customer Zelda Fitzgerald was declined";

fn matrix_of(value: &str) -> serde_json::Value {
    serde_json::json!({ "status": "success", "data": { "resultType": "matrix", "result": [
        { "metric": { "route": "/0" }, "values": [[0, value], [1, value], [2, value]] }
    ] } })
}

fn limit(value: f64) -> crate::proto::ProbeThreshold {
    let comparator = crate::proto::ProbeThresholdComparator::Gt.into();
    crate::proto::ProbeThreshold { comparator, value }
}

fn probe(name: &str, query: &str) -> serde_json::Value {
    serde_json::json!({
        "name": name,
        "kind": "metrics",
        "query": query,
        "threshold": { "comparator": "gt", "value": 100.0 },
        "window_seconds": 600,
        "severity": "warning",
        "rationale": "People notice.",
    })
}

async fn result_of(router: &axum::Router, token: &str, tool: &str, query: &str) -> String {
    let arguments = match tool {
        "query_metrics" => serde_json::json!({ "query": query, "window_seconds": 600 }),
        _ => serde_json::json!({ "limit": 200 }),
    };
    let called = crate::serve::mcp_tests::call_tool(router, token, tool, arguments).await;
    let found = crate::serve::mcp_tests::tool_json(&called);
    found["result_id"].as_str().unwrap().to_owned()
}

impl Bench {
    async fn try_probe(
        &self,
        id: &str,
        query: &str,
        value: f64,
    ) -> Result<crate::proto::TryProbeResponse, tonic::Status> {
        let request = crate::proto::TryProbeRequest {
            proposal_public_id: id.to_owned(),
            query: query.to_owned(),
            threshold: Some(limit(value)),
            window_seconds: 600,
        };
        let answer = self.projects().await.try_probe(self.with_session(request)).await?;
        Ok(answer.into_inner())
    }

    fn accepting(id: &str, name: &str, query: &str) -> crate::proto::AcceptProbeRequest {
        crate::proto::AcceptProbeRequest {
            proposal_public_id: id.to_owned(),
            name: name.to_owned(),
            query: query.to_owned(),
            threshold: Some(limit(50.0)),
            window_seconds: 900,
            severity: crate::proto::ProjectProbeSeverity::High.into(),
        }
    }

    async fn accept(
        &self,
        id: &str,
        name: &str,
        query: &str,
    ) -> Result<crate::proto::AcceptProbeResponse, tonic::Status> {
        let request = self.with_session(Self::accepting(id, name, query));
        Ok(self.projects().await.accept_probe(request).await?.into_inner())
    }

    async fn reject(&self, id: &str, reason: &str) -> Result<(), tonic::Status> {
        let request = crate::proto::RejectProbeRequest {
            proposal_public_id: id.to_owned(),
            reason: reason.to_owned(),
        };
        self.projects().await.reject_probe(self.with_session(request)).await.map(|_| ())
    }

    pub(super) async fn insight(&self, id: &str) -> crate::proto::GetAnalystInsightResponse {
        let request = crate::proto::GetAnalystInsightRequest { insight_public_id: id.to_owned() };
        let request = self.with_session(request);
        self.projects().await.get_analyst_insight(request).await.unwrap().into_inner()
    }

    async fn state(&self, id: &str) -> crate::proto::AnalystInsightState {
        self.insight(id).await.insight.unwrap().state()
    }

    async fn dismiss(
        &self,
        id: &str,
        dismissal: crate::proto::InsightDismissal,
        note: Option<&str>,
    ) -> Result<(), tonic::Status> {
        let request = crate::proto::DismissAnalystInsightRequest {
            insight_public_id: id.to_owned(),
            dismissal: dismissal.into(),
            note: note.map(str::to_owned),
        };
        self.projects().await.dismiss_analyst_insight(self.with_session(request)).await.map(|_| ())
    }

    async fn file_with(
        &self,
        opener: &crate::serve::loops_tests::FakeOpener,
        id: &str,
        option: usize,
    ) -> Outcome {
        let detail = self.insight(id).await;
        let shown = &detail.options[option.min(1)];
        let draft =
            features::loops::brief::Draft::parse(&shown.issue_title, &shown.issue_body).unwrap();
        let (pool, id) = (&self.signals.pool, id.parse().unwrap());
        let filing = features::analyses::review::file(pool, Some(opener), id, Some(option), &draft);
        database::within(database::Budget::of(2), filing).await.unwrap()
    }

    async fn found(
        &self,
        act: impl Fn(axum::Router, String) -> crate::serve::analyses_tests::Acting
        + Send
        + Sync
        + 'static,
    ) -> Vec<String> {
        let router = self.signals.router.clone();
        let (_, harness) = crate::serve::analyses_tests::fake("claude", move |_, token| {
            act(router.clone(), token)
        });
        self.review().await;
        let ended = self.work_until_ended(&[harness]).await;
        assert_eq!(ended.state(), crate::proto::AnalysisState::Completed, "{ended:?}");
        assert!(ended.rejections.is_empty(), "{ended:?}");
        ended.insights.into_iter().map(|insight| insight.public_id).collect()
    }

    async fn found_errors(&self, tracked: serde_json::Value) -> String {
        self.signals.grafana.answer(METRICS, 200, &matrix_of("1.5"));
        let found = self.found(move |router, token| {
            let tracked = tracked.clone();
            Box::pin(async move {
                let result = result_of(&router, &token, "query_metrics", "up").await;
                let evidence = crate::serve::analyses_tests::evidence(&result, 1.5);
                let mut insight = crate::serve::analyses_tests::insight("Errors rise", &evidence);
                insight["tracked"] = tracked;
                investigated(&serde_json::json!([insight]))
            })
        });
        let found = found.await;
        assert_eq!(found.len(), 1);
        found.into_iter().next().unwrap()
    }

    async fn reflect(&self, tracker: &FakeTracker) -> features::analyses::reflect::Reflected {
        let cipher = seal::testing::cipher();
        let reader = garimpo::data_sources::GrafanaConnector::new(
            garimpo::github::client::SharedTls::default(),
        );
        let garimpo = features::signals::Garimpo {
            pool: &self.signals.pool,
            cipher: &cipher,
            reader: &reader,
        };
        let budget = database::Budget::of(features::analyses::reflect::TRANSACTIONS_MAX);
        let reflecting = features::analyses::reflect::reflect_once(garimpo, Some(tracker));
        Box::pin(database::within(budget, reflecting)).await.unwrap()
    }

    async fn closed(&self, id: &str) -> FakeTracker {
        let filed_at = self.insight(id).await.insight.unwrap().filed_at.unwrap();
        let closed_at = time::OffsetDateTime::from_unix_timestamp(filed_at.seconds + 1).unwrap();
        FakeTracker(Ok(features::insights::IssueState::Closed { closed_at }))
    }

    async fn is_due(&self) {
        let due = "UPDATE analyst_insights SET measure_after = now() - INTERVAL '1 second'
                WHERE measure_after IS NOT NULL";
        assert_eq!(self.signals.client.execute(due, &[]).await.unwrap(), 1);
    }
}

fn investigated(insights: &serde_json::Value) -> crate::serve::analyses_tests::Outcome {
    crate::serve::analyses_tests::answered(&serde_json::json!({
        "summary": "Something is wrong.",
        "insights": insights,
    }))
}

fn opener() -> crate::serve::loops_tests::FakeOpener {
    crate::serve::loops_tests::FakeOpener {
        label: Some("garimpo-insight"),
        ..crate::serve::loops_tests::FakeOpener::default()
    }
}

struct FakeTracker(Result<features::insights::IssueState, ()>);

impl features::insights::IssueStatusFetcher for FakeTracker {
    fn fetch_issue_state<'a>(
        &'a self,
        _: &'a database::types::GithubLogin,
        _: &'a database::types::GithubRepoName,
        _: Option<database::types::PositiveBigint>,
        issue_number: database::types::PositiveInteger,
    ) -> std::pin::Pin<
        Box<
            dyn Future<
                    Output = Result<
                        features::insights::IssueState,
                        features::insights::IssueFetchError,
                    >,
                > + Send
                + 'a,
        >,
    > {
        assert_eq!(*issue_number, 7);
        let answer =
            self.0.map_err(|()| features::insights::IssueFetchError::new("GitHub is down"));
        Box::pin(std::future::ready(answer))
    }
}

#[tokio::test]
async fn a_person_answers_each_proposed_probe_once() {
    let bench = Bench::enabled().await;
    bench.signals.grafana.answer(METRICS, 200, &matrix_of("1.5"));
    let result = serde_json::json!({ "summary": "Probes.", "probes": [
        probe("errors-high", "up"),
        probe("queue-long", "max(up)"),
        probe("latency-high", "min(up)"),
    ] });
    let (_, harness) = crate::serve::analyses_tests::fake("claude", move |_, _| {
        std::future::ready(crate::serve::analyses_tests::answered(&result))
    });
    let observe = crate::proto::AnalysisKind::Observe;
    bench.request(observe, None).await.unwrap();
    bench.work_until_ended(&[harness]).await;
    let open = bench.list().await.open_probes;
    let names: Vec<&str> = open.iter().map(|probe| probe.name.as_str()).collect();
    assert_eq!(names, ["latency-high", "queue-long", "errors-high"]);
    let [latency, queue, errors] = [&open[0], &open[1], &open[2]].map(|probe| &probe.public_id);
    for probe in &open {
        assert!(!probe.points.is_empty() && probe.points_fired == 0, "{probe:?}");
        assert!(probe.points.iter().all(|point| (point.value - 1.5).abs() < 1e-9));
        assert_eq!(probe.feed_name.as_deref(), Some("homelab / Mimir"));
        let link = crate::serve::signals_tests::decoded(probe.explore_url.as_deref().unwrap());
        assert!(link.contains("/explore?") && link.contains("elo-signet"), "{link}");
    }

    let quiet = bench.try_probe(errors, "sum(up)", 2.0).await.unwrap();
    let noisy = bench.try_probe(errors, "sum(up)", 1.0).await.unwrap();
    assert!(quiet.points_evaluated > 0 && !quiet.points.is_empty());
    assert_eq!((quiet.points_fired, noisy.points_fired), (0, noisy.points_evaluated));
    let broken = bench.try_probe(errors, "up{job=\"a\"", 1.0).await.unwrap_err();
    assert_eq!(broken.code(), tonic::Code::InvalidArgument, "{broken:?}");
    bench.signals.grafana.answer(METRICS, 503, &serde_json::json!({}));
    let later = bench.try_probe(errors, "sum(up)", 1.0).await.unwrap_err();
    assert_eq!(later.code(), tonic::Code::Aborted, "{later:?}");

    let anonymous = Bench::accepting(errors, "errors-rise", "sum(up)");
    let anonymous = bench.projects().await.accept_probe(anonymous).await.unwrap_err();
    assert_eq!(anonymous.code(), tonic::Code::Unauthenticated);
    assert_eq!(bench.signals.count("SELECT count(*) FROM project_probes").await, 0);
    let broken = bench.accept(errors, "errors-rise", "up{job=\"a\"").await.unwrap_err();
    assert_eq!(broken.code(), tonic::Code::InvalidArgument, "{broken:?}");
    let accepted = bench.accept(errors, "errors-rise", "sum(up)").await.unwrap();
    assert_eq!(accepted.probe_name, "errors-rise");
    let taken = bench.accept(queue, "errors-rise", "sum(up)").await.unwrap_err();
    assert_eq!(taken.code(), tonic::Code::AlreadyExists);
    let saved = "SELECT count(*) FROM project_probes WHERE enabled AND name = 'errors-rise'
            AND query LIKE 'sum({job=~\"%elo-signet%\", __name__=\"up\"})'
            AND threshold_value = 50 AND window_seconds = 900 AND severity = 'high'";
    assert_eq!(bench.signals.count(saved).await, 1, "it runs what a try showed");

    let silent = bench.reject(latency, " ").await.unwrap_err();
    assert_eq!(silent.code(), tonic::Code::InvalidArgument);
    let reason = "The load balancer already watches this.";
    bench.reject(latency, reason).await.unwrap();
    for again in [
        bench.reject(latency, reason).await,
        bench.reject(errors, reason).await,
        bench.accept(latency, "latency", "sum(up)").await.map(|_| ()),
        bench.accept(errors, "errors", "sum(up)").await.map(|_| ()),
        bench.try_probe(latency, "up", 1.0).await.map(|_| ()),
    ] {
        assert_eq!(again.unwrap_err().code(), tonic::Code::FailedPrecondition);
    }
    let unknown = bench.signals.elo.public_id.to_string();
    assert_eq!(bench.reject(&unknown, reason).await.unwrap_err().code(), tonic::Code::NotFound);

    let listed = bench.list().await;
    let left: Vec<&str> = listed.open_probes.iter().map(|probe| probe.name.as_str()).collect();
    assert_eq!(left, ["queue-long"]);
    let states: Vec<_> =
        listed.analyses[0].proposed_probes.iter().map(crate::proto::ProposedProbe::state).collect();
    assert_eq!(
        states,
        [
            crate::proto::ProposedProbeState::Accepted,
            crate::proto::ProposedProbeState::Open,
            crate::proto::ProposedProbeState::Rejected,
        ]
    );
    bench.request(observe, None).await.unwrap();
    let prompt = bench.lease().await.prompt;
    let (known, rejected) = prompt.split_once("Probes that a person rejected").unwrap();
    assert!(known.contains("errors-rise") && known.contains("queue-long"), "{prompt}");
    assert!(!known.contains("latency-high"), "{prompt}");
    assert!(rejected.contains("latency-high") && rejected.contains(reason), "{prompt}");

    let disable = "UPDATE project_observability SET enabled = false
            WHERE project_id = (SELECT id FROM projects WHERE slug = 'elo')";
    assert_eq!(bench.signals.client.execute(disable, &[]).await.unwrap(), 1);
    let unscoped = bench.accept(queue, "queue-long", "sum(up)").await.unwrap_err();
    assert_eq!(unscoped.code(), tonic::Code::Aborted, "{unscoped:?}");
    bench.accept(queue, "queue-long", &open[1].query).await.unwrap();
    let as_proposed = "SELECT count(*) FROM project_probes JOIN probe_proposals USING (query)
            WHERE project_probes.name = 'queue-long' AND probe_id = project_probes.id";
    assert_eq!(bench.signals.count(as_proposed).await, 1);
    bench.signals.closer.close();
}

#[tokio::test]
async fn an_insight_shows_its_evidence_and_no_log_line_reaches_its_issue() {
    let bench = Bench::enabled().await;
    let client = &bench.signals.client;
    client.execute("UPDATE projects SET visibility = 'public'", &[]).await.unwrap();
    bench.signals.grafana.answer(METRICS, 200, &matrix_of("1.5"));
    let lines = crate::serve::signals_tests::streams("elo", &[LOG_LINE.to_owned()]);
    bench.signals.grafana.answer(LOGS, 200, &lines);
    let found = bench.found(|router, token| {
        Box::pin(async move {
            let metric = result_of(&router, &token, "query_metrics", "up").await;
            let logs = result_of(&router, &token, "query_logs", "").await;
            let evidence = serde_json::json!([
                { "result_id": metric, "measure": "max", "series": [], "value": 1.5 },
                { "result_id": logs, "measure": "lines", "series": [], "value": 1 },
            ]);
            let copied = format!("The log says \"{LOG_LINE}\", @alice.");
            let mut insight = crate::serve::analyses_tests::insight("Payments fail", &evidence);
            insight["summary"] = copied.as_str().into();
            insight["importance"] = copied.as_str().into();
            insight["options"] = serde_json::json!([
                crate::serve::analyses_tests::option("Roll back", &copied),
                crate::serve::analyses_tests::option("Retry them", &copied),
            ]);
            for option in insight["options"].as_array_mut().unwrap() {
                option["summary"] = "Ask ops@example.com first.".into();
                option["risk"] = "ops@example.com may be away.".into();
            }
            investigated(&serde_json::json!([insight]))
        })
    });
    let found = found.await;
    let [id] = found.as_slice() else { panic!("{found:?}") };

    let detail = bench.insight(id).await;
    let insight = detail.insight.clone().unwrap();
    assert_eq!(
        (insight.harness.as_deref(), insight.model.as_deref(), insight.confidence()),
        (Some("claude"), Some("fake-1"), crate::proto::SuggestionLevel::High)
    );
    assert!(insight.created_at.is_some() && insight.importance.is_some());
    let [metric, logs] = insight.evidence.as_slice() else { panic!("{insight:?}") };
    assert!(metric.points.iter().any(|point| (point.value - 1.5).abs() < 1e-9), "{metric:?}");
    for cited in [metric, logs] {
        let link = crate::serve::signals_tests::decoded(cited.explore_url.as_deref().unwrap());
        assert!(link.contains("/explore?") && link.contains("elo-signet"), "{link}");
    }
    assert_eq!((detail.options.len(), detail.recommended_option), (2, Some(0)));
    assert!(detail.is_public && !detail.can_file, "this server has no GitHub App");
    assert_eq!(
        (detail.project_slug.as_str(), detail.repository.as_str()),
        ("elo", "lorenzolfm/elo")
    );
    let shown = format!("{detail:?}");
    for word in ["Zelda", "txn8812", "declined"] {
        assert!(!shown.contains(word), "{word}: {shown}");
    }
    for option in &detail.options {
        assert!(option.issue_body.contains("[log line left out]"), "{}", option.issue_body);
        assert!(!option.issue_body.contains("@alice"), "{}", option.issue_body);
        assert!(!option.issue_body.contains("example.com"), "{}", option.issue_body);
        assert_eq!(option.issue_body.matches("<email>").count(), 3, "{}", option.issue_body);
        assert!(option.issue_body.contains("the log query is in garimpo"), "{}", option.issue_body);
    }

    let request = crate::proto::FileAnalystInsightRequest {
        insight_public_id: id.clone(),
        option: Some(0),
        issue_title: detail.options[0].issue_title.clone(),
        issue_body: detail.options[0].issue_body.clone(),
    };
    let anonymous = bench.projects().await.file_analyst_insight(request.clone()).await;
    assert_eq!(anonymous.unwrap_err().code(), tonic::Code::Unauthenticated);
    let request = bench.with_session(request);
    let without_app = bench.projects().await.file_analyst_insight(request).await.unwrap_err();
    assert_eq!(without_app.code(), tonic::Code::FailedPrecondition);

    let why = || "GitHub is down".to_owned();
    for (error, outcome, may_exist) in [
        (
            features::insights::IssueOpenError::Unconfirmed(why()),
            Outcome::GithubUnconfirmed(why()),
            true,
        ),
        (features::insights::IssueOpenError::Refused(why()), Outcome::GithubRefused(why()), false),
    ] {
        let failing = crate::serve::loops_tests::FakeOpener { fails: Some(error), ..opener() };
        assert_eq!(bench.file_with(&failing, id, 0).await, outcome);
        let detail = bench.insight(id).await;
        assert_eq!((detail.being_filed, detail.filing_was_interrupted), (false, may_exist));
    }
    let slow = crate::serve::loops_tests::FakeOpener { is_slow: true, ..opener() };
    assert_eq!(bench.file_with(&slow, id, 2).await, Outcome::NoSuchOption);
    let (first, second) =
        tokio::join!(bench.file_with(&slow, id, 1), bench.file_with(&slow, id, 1));
    let is_filed = |outcome: &Outcome| matches!(outcome, Outcome::Filed { .. });
    assert!(is_filed(&first) != is_filed(&second), "{first:?} {second:?}");
    let issues = slow.opened.lock().unwrap().clone();
    let [(title, body)] = issues.as_slice() else { panic!("{issues:?}") };
    assert_eq!(title, "Payments fail");
    let footer = body.strip_prefix(&format!("{}\n\n", detail.options[1].issue_body)).unwrap();
    let page = format!("https://garimpo.test/projects/elo/observability/insights/{id}");
    assert!(footer.contains(&page), "{footer}");
    assert!(footer.contains(&format!("<!-- garimpo-insight: {id} -->")), "{footer}");
    let filed = bench.insight(id).await;
    assert_eq!(filed.chosen_option, Some(1));
    let insight = filed.insight.unwrap();
    assert_eq!(insight.state(), crate::proto::AnalystInsightState::Filed);
    assert_eq!(insight.issue_url.unwrap(), "https://github.com/lorenzolfm/elo/issues/7");
    let late = bench.dismiss(id, crate::proto::InsightDismissal::Wrong, None).await.unwrap_err();
    assert_eq!(late.code(), tonic::Code::FailedPrecondition);
    bench.signals.closer.close();
}

#[tokio::test]
async fn a_dismissal_lowers_what_resembles_it_and_reaches_the_next_analysis() {
    let bench = Bench::enabled().await;
    let errors = bench.found_errors(serde_json::Value::Null).await;
    let (unsaid, not_worth_it) =
        (crate::proto::InsightDismissal::Unspecified, crate::proto::InsightDismissal::NotWorthIt);
    let refused = bench.dismiss(&errors, unsaid, None).await.unwrap_err();
    assert_eq!(refused.code(), tonic::Code::InvalidArgument);
    let note = "Only a bot hits this route.";
    bench.dismiss(&errors, not_worth_it, Some(note)).await.unwrap();
    let again = bench.dismiss(&errors, not_worth_it, None).await.unwrap_err();
    assert_eq!(again.code(), tonic::Code::FailedPrecondition);
    let dismissed = bench.insight(&errors).await.insight.unwrap();
    assert_eq!(
        (dismissed.state(), dismissed.dismissal(), dismissed.dismiss_note.as_deref()),
        (crate::proto::AnalystInsightState::Dismissed, not_worth_it, Some(note))
    );

    let found = bench.found(|router, token| {
        Box::pin(async move {
            let up = result_of(&router, &token, "query_metrics", "up").await;
            let sum = result_of(&router, &token, "query_metrics", "sum(up)").await;
            let cites = |results: &[&str]| -> serde_json::Value {
                let cite = |result: &&str| {
                    serde_json::json!(
                        { "result_id": result, "measure": "max", "series": [], "value": 1.5 }
                    )
                };
                results.iter().map(cite).collect()
            };
            let insight = crate::serve::analyses_tests::insight;
            investigated(&serde_json::json!([
                insight("Saturation", &cites(&[&sum])),
                insight("Errors spread", &cites(&[&up, &sum])),
            ]))
        })
    });
    assert_eq!(found.await.len(), 2);
    let ranked: Vec<_> = bench
        .list()
        .await
        .insights
        .into_iter()
        .map(|insight| (insight.title, insight.similar_dismissed))
        .collect();
    let expected = [("Saturation", 0), ("Errors spread", 1), ("Errors rise", 0)]
        .map(|(title, similar)| (title.to_owned(), similar));
    assert_eq!(ranked, expected);

    bench.review().await;
    let prompt = bench.lease().await.prompt;
    let (open, earlier) = prompt.split_once("Earlier insights that a person dismissed").unwrap();
    assert!(open.contains("Saturation") && open.contains("Errors spread"), "{prompt}");
    let told = format!("Errors rise. Dismissed as not_worth_it: {note}");
    assert!(earlier.contains(&told), "{prompt}");
    bench.signals.closer.close();
}

#[tokio::test]
async fn an_insight_is_measured_again_after_its_issue_closes() {
    let bench = Bench::enabled().await;
    let tracked = serde_json::json!({ "evidence": 0, "better": "lower" });
    let id = bench.found_errors(tracked).await;
    let nothing = features::analyses::reflect::Reflected::default();
    let down = FakeTracker(Err(()));
    assert_eq!(bench.reflect(&down).await, nothing, "it has no issue yet");
    let filed = bench.file_with(&opener(), &id, 0).await;
    assert!(matches!(filed, Outcome::Filed { .. }), "{filed:?}");
    assert_eq!(bench.reflect(&down).await.errors, 1);
    let open = FakeTracker(Ok(features::insights::IssueState::Open));
    assert_eq!(bench.reflect(&open).await, nothing);
    assert_eq!(bench.state(&id).await, crate::proto::AnalystInsightState::Filed);

    let closed = bench.closed(&id).await;
    let after = bench.reflect(&closed).await;
    assert_eq!((after.closed, after.measured), (1, 0), "the change has to settle first");
    assert_eq!(bench.state(&id).await, crate::proto::AnalystInsightState::Measuring);
    assert_eq!(bench.reflect(&closed).await, nothing);

    bench.is_due().await;
    bench.signals.grafana.answer(METRICS, 503, &serde_json::json!({}));
    let after = bench.reflect(&closed).await;
    assert_eq!((after.postponed, after.measured), (1, 0));
    for (value, expected) in [
        ("0.5", crate::proto::AnalystInsightState::Improved),
        ("1.5", crate::proto::AnalystInsightState::NoChange),
        ("9.0", crate::proto::AnalystInsightState::Worse),
    ] {
        bench.is_due().await;
        bench.signals.grafana.answer(METRICS, 200, &matrix_of(value));
        assert_eq!(bench.reflect(&closed).await.measured, 1);
        let detail = bench.insight(&id).await;
        let insight = detail.insight.unwrap();
        assert_eq!(insight.state(), expected);
        assert!(insight.measure_after.is_some(), "it is measured again in a week");
        let measurement = detail.measurement.unwrap();
        assert_eq!(measurement.value, Some(value.parse().unwrap()));
        assert_eq!(measurement.better(), crate::proto::BetterDirection::Lower);
        assert!(!measurement.points.is_empty() && measurement.measured_at.is_some());
    }
    bench.review().await;
    let prompt = bench.lease().await.prompt;
    assert!(prompt.contains("Errors rise. Outcome: worse"), "{prompt}");
    bench.signals.closer.close();
}

#[tokio::test]
async fn an_insight_that_tracks_nothing_only_follows_its_issue() {
    let bench = Bench::enabled().await;
    let id = bench.found_errors(serde_json::Value::Null).await;
    let filed = bench.file_with(&opener(), &id, 0).await;
    assert!(matches!(filed, Outcome::Filed { .. }), "{filed:?}");
    let closed = bench.closed(&id).await;
    assert_eq!(bench.reflect(&closed).await.closed, 1);
    assert_eq!(bench.state(&id).await, crate::proto::AnalystInsightState::Closed);
    assert_eq!(bench.insight(&id).await.measurement, None);
    bench.signals.closer.close();
}

#[tokio::test]
async fn a_copied_line_of_a_job_log_is_left_out() {
    let bench = Bench::enabled().await;
    bench.signals.grafana.answer(METRICS, 200, &matrix_of("1.5"));
    let triggered = features::runs::trigger_run(
        &bench.signals.pool,
        features::runs::TriggerRunRequest {
            project_public_id: bench.signals.elo.public_id,
            trigger_event: database::types::RunTriggerEvent::Push,
            ref_name: "refs/heads/main".parse().unwrap(),
            head_sha: "cccccccccccccccccccccccccccccccccccccccc".parse().unwrap(),
            base_sha: None,
            pr_number: None,
            actor: "lorenzolfm".parse().unwrap(),
            jobs: vec![features::runs::TriggerJobSpec {
                name: "stream".parse().unwrap(),
                kind: database::types::JobKind::Step,
                target_public_id: None,
                depends_on: Vec::new(),
                required_arch: database::types::WorkerArch::X86_64,
                required_labels: Vec::new(),
                spec_json: serde_json::json!({}),
                max_attempts: database::types::PositiveSmallint::try_from(1).unwrap(),
            }],
        },
    );
    let created = database::within(database::Budget::of(1), triggered).await.unwrap();
    let features::runs::TriggerRunOutcome::Created { jobs, .. } = created else {
        panic!("expected created run");
    };
    let chunk = "INSERT INTO job_log_chunks (job_id, seq, stream, data, byte_offset, created_at)
        VALUES ($1, 0, 'stdout', convert_to($2, 'UTF8')::job_log_chunk_data, 0, now())";
    let line = format!("{LOG_LINE}\n");
    bench.signals.client.execute(chunk, &[&*jobs[0].id, &line]).await.unwrap();
    let job = jobs[0].public_id.to_string();
    let found = bench.found(move |router, token| {
        let job = job.clone();
        Box::pin(async move {
            let arguments = serde_json::json!({ "job_id": job });
            let read = crate::serve::mcp_tests::call_tool(&router, &token, "job_log", arguments);
            let read = crate::serve::mcp_tests::tool_json(&read.await);
            assert!(read["content"].as_str().unwrap().contains(LOG_LINE), "{read}");
            let result = result_of(&router, &token, "query_metrics", "up").await;
            let evidence = crate::serve::analyses_tests::evidence(&result, 1.5);
            let mut insight = crate::serve::analyses_tests::insight("Payments fail", &evidence);
            insight["summary"] = format!("CI prints {LOG_LINE} each time.").into();
            investigated(&serde_json::json!([insight]))
        })
    });
    let found = found.await;
    let insight = bench.insight(&found[0]).await.insight.unwrap();
    assert_eq!(insight.summary, "CI prints [log line left out] each time.");

    bench.review().await;
    let token = bench.lease().await.mcp_token;
    let arguments = serde_json::json!({ "job_id": jobs[0].public_id.to_string() });
    let read = async || {
        let router = &bench.signals.router;
        crate::serve::mcp_tests::call_tool(router, &token, "job_log", arguments.clone()).await
    };
    assert_ne!(read().await["result"]["isError"], serde_json::json!(true));
    let most = database::queries::job_log_reads::PER_TOKEN_MAX;
    let fill = "INSERT INTO job_log_reads (token_id, job_id, start_byte, end_byte, read_at)
        SELECT last.token_id, last.job_id, 0, 1, now()
          FROM (SELECT token_id, job_id FROM job_log_reads ORDER BY id DESC LIMIT 1) last,
               generate_series(2, $1::integer)";
    bench.signals.client.execute(fill, &[&i32::from(most)]).await.unwrap();
    assert_eq!(read().await["result"]["isError"], serde_json::json!(true));
    bench.signals.closer.close();
}
