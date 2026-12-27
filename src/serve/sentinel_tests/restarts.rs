const CONFIG: &str = r#"
[sentinel]
default_repo = "acme/ops"
garimpo_url = "https://garimpo.test"
default_visibility = "private"
max_suggestions_per_day = 1

[[metric_probe]]
name = "container-restarts"
datasource_uid = "mimir"
promql = '''
sum by (namespace, workload, container) (
  increase(kube_pod_container_status_restarts_total[1h])
)'''
op = ">="
threshold = 3
identity_labels = ["namespace", "workload", "container"]
subject_label = "workload"
title = "restarted {value} times in the last hour"
"#;

const PROGRAMS: [&str; 9] =
    ["api", "blog", "cart", "cron", "feed", "mail", "photos", "search", "wiki"];

const TOGETHER: &str = "9 programs restarted at the same time";

struct Cluster {
    harness: crate::serve::sentinel_tests::SentinelHarness,
    token: String,
}

fn answer(kind: &str, result: &[serde_json::Value]) -> String {
    let data = serde_json::json!({ "resultType": kind, "result": result });
    serde_json::json!({ "status": "success", "data": data }).to_string()
}

fn labels(program: &str) -> serde_json::Value {
    let pod = format!("{program}-7d9f6c5b8-x2z4q");
    serde_json::json!({ "namespace": "apps", "pod": pod, "container": program })
}

impl Cluster {
    async fn start() -> Self {
        let harness =
            crate::serve::sentinel_tests::SentinelHarness::start(CONFIG, "[]".to_owned()).await;
        let token = crate::serve::sentinel_tests::mint_full_admin_token(&harness.pool).await;
        Self { harness, token }
    }

    async fn set(&self, booted: i64, restarted: impl Fn(&str) -> Vec<i64>) {
        let clock = "SELECT extract(epoch FROM now())::bigint";
        let now: i64 = self.harness.sql().await.query_one(clock, &[]).await.unwrap().get(0);
        let history = PROGRAMS.map(|program| {
            let restarted = restarted(program);
            let values: Vec<_> = (0..=120)
                .rev()
                .map(|ago| {
                    let count = restarted.iter().filter(|other| **other >= ago).count();
                    serde_json::json!([now - ago * 60, count.to_string()])
                })
                .collect();
            serde_json::json!({ "metric": labels(program), "values": values })
        });
        let ready = PROGRAMS
            .map(|program| serde_json::json!({ "metric": labels(program), "value": [now, "1"] }));
        let machines = ["node-1", "node-2"].map(|node| {
            let boot = (now - booted * 60).to_string();
            serde_json::json!({ "metric": { "node": node }, "value": [now, boot] })
        });
        let counted = PROGRAMS.map(|program| {
            let mut labels = labels(program);
            labels["workload"] = program.into();
            labels.as_object_mut().unwrap().remove("pod");
            let count = restarted(program).len().to_string();
            serde_json::json!({ "metric": labels, "value": [now, count] })
        });
        self.harness.mocks.set_mimir_answers(vec![
            ("query_range?", answer("matrix", &history)),
            ("kube_pod_status_ready", answer("vector", &ready)),
            ("node_boot_time_seconds", answer("vector", &machines)),
        ]);
        self.harness.mocks.set_mimir(answer("vector", &counted));
    }

    async fn rows(&self, tray: crate::proto::InboxTray) -> Vec<crate::proto::InboxRow> {
        let request = crate::proto::ListInboxRequest { tray: tray.into(), ..Default::default() };
        let request = crate::serve::sentinel_tests::with_admin_bearer(request, &self.token);
        let listed = self.harness.loops_client.clone().list_inbox(request).await.unwrap();
        let listed = listed.into_inner();
        assert_eq!(listed.missing, Vec::<i32>::new());
        listed.act_now.into_iter().chain(listed.groups.into_iter().flat_map(|of| of.rows)).collect()
    }

    async fn needs_you(&self) -> Vec<crate::proto::InboxRow> {
        self.rows(crate::proto::InboxTray::NeedsYou).await
    }

    async fn get(&self, id: &str) -> crate::proto::GetInboxItemResponse {
        let kind = crate::proto::InboxKind::Finding.into();
        let item = Some(crate::proto::InboxRef { kind, id: id.to_owned() });
        let request = crate::proto::GetInboxItemRequest { item };
        let request = crate::serve::sentinel_tests::with_admin_bearer(request, &self.token);
        self.harness.loops_client.clone().get_inbox_item(request).await.unwrap().into_inner()
    }
}

fn subjects(row: &crate::proto::InboxRow) -> Vec<&str> {
    let mut subjects: Vec<_> = row.members.iter().map(|member| member.subject.as_str()).collect();
    subjects.sort_unstable();
    subjects
}

#[tokio::test]
async fn nine_programs_that_restart_with_their_machines_are_one_row_until_they_are_healthy() {
    let mut cluster = Cluster::start().await;
    cluster.set(6, |_| vec![5, 4, 3]).await;
    cluster.harness.sweep().await;
    let rows = cluster.needs_you().await;
    let [row] = &rows[..] else { panic!("{rows:?}") };
    assert_eq!((row.title.as_str(), row.problems, row.shares_cause), (TOGETHER, 9, true));
    assert_eq!(subjects(row), PROGRAMS);
    assert!(row.note.starts_with("node-1 and node-2 restarted at "), "{}", row.note);
    assert!(row.note.contains("There is nothing to fix if they stay up"), "{}", row.note);
    assert_eq!(row.recommended_fix, "");
    let shown = cluster.get(&row.members[0].item.as_ref().unwrap().id).await;
    assert!(shown.no_recommendation.starts_with("There is nothing to fix"), "{shown:?}");
    assert_eq!(shown.origin(), crate::proto::InboxOrigin::Evidence);

    cluster.set(29, |_| vec![28, 27, 26]).await;
    cluster.harness.sweep().await;
    assert_eq!(cluster.needs_you().await.len(), 1, "30 minutes haven't passed");

    let came_back = "UPDATE sentinel_findings SET came_back_at = ARRAY[now(), now()]";
    assert_eq!(cluster.harness.sql().await.execute(came_back, &[]).await.unwrap(), 9);
    cluster
        .set(41, |program| match program {
            "wiki" => vec![40, 39, 38, 2],
            _ => vec![40, 39, 38],
        })
        .await;
    cluster.harness.sweep().await;
    let rows = cluster.needs_you().await;
    let [row] = &rows[..] else { panic!("{rows:?}") };
    assert_eq!((row.problems, row.shares_cause, subjects(row)), (1, false, vec!["wiki"]));
    let stopped = cluster.rows(crate::proto::InboxTray::Done).await;
    let mut stopped: Vec<_> = stopped.iter().flat_map(subjects).collect();
    stopped.sort_unstable();
    assert_eq!(stopped, PROGRAMS[..8]);

    cluster.set(75, |_| vec![74, 73, 72]).await;
    cluster.harness.sweep().await;
    assert_eq!(cluster.needs_you().await, []);
    cluster.harness.stop().await;
}

#[tokio::test]
async fn nine_programs_that_restart_without_their_machines_are_one_row_with_an_unknown_cause() {
    let mut cluster = Cluster::start().await;
    cluster.set(60 * 24 * 30, |_| vec![45, 44, 43]).await;
    cluster.harness.sweep().await;
    let rows = cluster.needs_you().await;
    let [row] = &rows[..] else { panic!("{rows:?}") };
    assert_eq!((row.title.as_str(), row.problems, row.shares_cause), (TOGETHER, 9, true));
    assert!(row.note.contains("the cause isn't known"), "{}", row.note);
    assert!(!row.note.contains("node-1"), "{}", row.note);

    let suggested = crate::proto::InboxState::Suggested;
    let member = row.members.iter().find(|member| member.state() == suggested).unwrap();
    let id = member.item.as_ref().unwrap().id.clone();
    let before = cluster.get(&id).await;
    let old = "This failure is detected because the restart metric is greater than zero.";
    let empty = "Investigate and fix the root cause of the restarts";
    let given = [sentinel::solution::Source {
        id: "e1".to_owned(),
        label: "Metric".to_owned(),
        text: before.sources[0].text.clone(),
        detail: None,
        url: None,
    }];
    let answered = serde_json::json!({
        "claims": [{ "text": old, "evidence": ["e1"] }],
        "suspected_component": "The program",
        "next_diagnostic_step": "Look at its logs.",
        "solutions": [crate::serve::inbox_item_tests::solution("Raise the limit")],
    });
    let config = sentinel::config::parse(CONFIG).unwrap();
    let hosts = sentinel::explain::AllowedHosts::from_policy(config.policy());
    let explained =
        sentinel::explain::parse_and_sanitize(&answered.to_string(), &hosts, &given).unwrap();
    let mut explained = serde_json::to_value(explained).unwrap();
    explained["solutions"][0]["title"] = empty.into();
    let stored = Some(serde_json::json!({ "audience": "private", "explanation": explained }));
    let fingerprint = id.parse().unwrap();
    let writing = cluster.harness.pool.write(async move |connection| {
        let stored = stored.as_ref();
        database::queries::sentinel::replace_explanation(connection, &fingerprint, stored).await
    });
    database::within(database::Budget::of(1), writing).await.unwrap();

    let shown = cluster.get(&id).await;
    assert_eq!(shown.what_is_wrong, before.what_is_wrong);
    assert_eq!(shown.claims, before.claims);
    assert_eq!(shown.no_recommendation, before.no_recommendation);
    assert!(shown.solutions.iter().all(|solution| solution.title != empty), "{shown:?}");
    assert_eq!(shown.origin(), before.origin());
    cluster.harness.stop().await;
}
