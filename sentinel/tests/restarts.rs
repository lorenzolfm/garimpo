#![expect(clippy::unwrap_used, reason = "a broken fixture fails the test")]

const CONFIG: &str = include_str!("../../examples/sentinel-homelab.toml");
const PROGRAMS: [&str; 9] =
    ["api", "blog", "cart", "cron", "feed", "mail", "photos", "search", "wiki"];

fn at(minute: i64) -> time::OffsetDateTime {
    time::OffsetDateTime::from_unix_timestamp(1_798_279_200).unwrap()
        + time::Duration::minutes(minute)
}

fn labels(pairs: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
    pairs.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect()
}

fn pod(program: &str) -> String {
    format!("{program}-7d9f6c5b8-x2z4q")
}

fn finding(program: &str) -> sentinel::finding::Finding {
    let config = sentinel::config::parse(CONFIG).unwrap();
    let probes = config.metric_probes();
    let probe = probes.iter().find(|probe| probe.name().as_str() == "container-restarts").unwrap();
    let labels = labels(&[("namespace", "apps"), ("workload", program), ("container", program)]);
    sentinel::detect::metric(probe, &[sentinel::sources::Sample::new(labels, 4.0)]).remove(0)
}

fn found(programs: &[&str]) -> Vec<sentinel::finding::Finding> {
    programs.iter().map(|program| finding(program)).collect()
}

struct World {
    now: i64,
    restarts: Vec<(String, Vec<i64>)>,
    machines: Vec<(&'static str, i64)>,
    unready: Vec<&'static str>,
}

fn world(now: i64) -> World {
    let restarts = PROGRAMS.map(|program| (program.to_owned(), vec![1, 2, 3])).to_vec();
    World { now, restarts, machines: Vec::new(), unready: Vec::new() }
}

impl World {
    fn booted(mut self, machines: &[(&'static str, i64)]) -> Self {
        self.machines = machines.to_vec();
        self
    }

    fn restarted(mut self, program: &str, minutes: &[i64]) -> Self {
        self.restarts.retain(|(name, _)| name != program);
        self.restarts.push((program.to_owned(), minutes.to_vec()));
        self
    }

    fn facts(&self) -> sentinel::restarts::Facts {
        let from = self.now - sentinel::restarts::LOOK_BACK.whole_minutes();
        let series: Vec<_> = self
            .restarts
            .iter()
            .map(|(program, minutes)| sentinel::sources::Series {
                labels: labels(&[
                    ("namespace", "apps"),
                    ("pod", &pod(program)),
                    ("container", program),
                ]),
                points: (from..=self.now)
                    .map(|minute| {
                        let count = minutes.iter().filter(|other| **other <= minute).count();
                        (at(minute).unix_timestamp(), f64::from(u32::try_from(count).unwrap()))
                    })
                    .collect(),
            })
            .collect();
        let ready: Vec<_> = self
            .restarts
            .iter()
            .map(|(program, _)| {
                let labels = labels(&[("namespace", "apps"), ("pod", &pod(program))]);
                let is_ready = !self.unready.contains(&program.as_str());
                sentinel::sources::Sample::new(labels, f64::from(u8::from(is_ready)))
            })
            .collect();
        let machines: Vec<_> = self
            .machines
            .iter()
            .map(|(name, minute)| {
                let seconds = at(*minute).unix_timestamp();
                let boot = f64::from(u32::try_from(seconds).unwrap());
                sentinel::sources::Sample::new(
                    labels(&[("instance", &format!("{name}:9100"))]),
                    boot,
                )
            })
            .collect();
        sentinel::restarts::Facts::new(&series, &ready, &machines, at(self.now))
    }
}

fn services() -> Vec<sentinel::config::SharedService> {
    let used_by = PROGRAMS.map(|program| format!("\"{program}\"")).join(", ");
    let table = format!(
        "\n[[shared_service]]\nname = \"Postgres\"\nnamespace = \"apps\"\n\
         workload = \"postgres\"\nused_by = [{used_by}]\n"
    );
    let config = sentinel::config::parse(&format!("{CONFIG}{table}")).unwrap();
    config.shared_services().to_vec()
}

fn known(finding: sentinel::finding::Finding) -> sentinel::restarts::Known {
    sentinel::restarts::Known {
        finding,
        active_since: at(5),
        last_seen: at(10),
        is_stopped: false,
        needs_someone: true,
    }
}

struct Settled {
    listed: Vec<sentinel::finding::Finding>,
    over: Vec<sentinel::finding::Finding>,
}

fn settle(world: &World, services: &[sentinel::config::SharedService]) -> Settled {
    let mut listed = found(&PROGRAMS);
    let known = found(&PROGRAMS).into_iter().map(known).collect();
    let facts = world.facts();
    let over =
        sentinel::restarts::settle(&mut listed, known, Some(&facts), services, at(world.now));
    Settled { listed, over }
}

fn rows(findings: &[sentinel::finding::Finding]) -> Vec<sentinel::cause::Cluster> {
    let candidates: Vec<_> = findings
        .iter()
        .map(|finding| sentinel::cause::Candidate { finding, started_at: at(5), is_now: true })
        .collect();
    sentinel::cause::clusters(&candidates)
}

fn note(findings: &[sentinel::finding::Finding]) -> String {
    let rows = rows(findings);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].title, "9 programs restarted at the same time");
    assert_eq!(rows[0].cause, sentinel::cause::Cause::Restarts);
    assert_eq!(rows[0].members.len(), 9);
    assert_eq!(rows[0].fix, None, "nothing is wrong with one of them");
    rows[0].note.clone().unwrap()
}

#[test]
fn nine_programs_that_restarted_with_their_machines_are_one_row_that_says_so() {
    let settled = settle(&world(20).booted(&[("node-1", 0), ("node-2", 0)]), &[]);
    assert_eq!(settled.over, Vec::new());
    assert_eq!(
        note(&settled.listed),
        "node-1 and node-2 restarted at 10:00 UTC on Dec 26, just before these programs did. \
         There is nothing to fix if they stay up: this leaves the list once all of them have been \
         healthy for 30 minutes."
    );
    let problem = sentinel::problem::of(&settled.listed[0]);
    let cause = "It began just after node-1 and node-2 restarted at 10:00 UTC on Dec 26.";
    assert_eq!(problem.cause.as_deref(), Some(cause));
    assert_eq!(problem.fixes, Vec::new());
    let why = problem.no_recommendation().unwrap();
    assert!(why.starts_with("There is nothing to fix in api if it stays up."), "{why}");
}

#[test]
fn nine_programs_that_restarted_without_a_machine_are_one_row_of_an_unknown_cause() {
    let days_ago = [("node-1", -60 * 48)];
    for world in [world(20), world(20).booted(&days_ago)] {
        let settled = settle(&world, &services());
        assert_eq!(settled.over, Vec::new());
        assert_eq!(
            note(&settled.listed),
            "They restarted together at 10:01 UTC on Dec 26, and the cause isn't known. Look first \
             at what they share: a machine, a database, a setting or a deploy."
        );
        assert!(sentinel::problem::of(&settled.listed[0]).recommended().is_some());
    }
}

#[test]
fn a_service_that_all_of_them_use_is_named_only_if_it_restarted_first() {
    let first = world(20).restarted("postgres", &[-1]);
    let settled = settle(&first, &services());
    assert_eq!(
        note(&settled.listed),
        "Postgres restarted first, at 09:59 UTC on Dec 26, and all of these use it. Look first at \
         why it restarted."
    );
    let problem = sentinel::problem::of(&settled.listed[0]);
    let title = &problem.recommended().unwrap().title;
    assert_eq!(title, "Let api retry its connection to Postgres");

    let unknown = note(&settle(&first, &[]).listed);
    assert!(unknown.contains("the cause isn't known"), "nobody said who uses it: {unknown}");
    for late in [2, 6] {
        let later = world(20).restarted("postgres", &[late]);
        let unknown = note(&settle(&later, &services()).listed);
        assert!(unknown.contains("the cause isn't known"), "it came after them: {unknown}");
    }
}

#[test]
fn a_row_whose_machines_restarted_ends_when_all_have_been_healthy_for_half_an_hour() {
    let booted = |now: i64| world(now).booted(&[("node-1", 0)]);
    assert_eq!(settle(&booted(32), &[]).over, Vec::new());
    let settled = settle(&booted(34), &[]);
    assert_eq!((settled.listed.len(), settled.over.len()), (0, 9));
    let one_is_down = World { unready: vec!["wiki"], ..booted(34) };
    let waiting = settle(&one_is_down, &[]);
    assert_eq!((waiting.listed.len(), waiting.over.len()), (9, 0));
    assert_eq!(settle(&world(34), &[]).over, Vec::new(), "nobody knows why they restarted");
}

#[test]
fn a_program_that_goes_on_restarting_gets_a_row_of_its_own() {
    let world = world(45).booted(&[("node-1", 0)]).restarted("wiki", &[1, 2, 15, 31, 44]);
    let settled = settle(&world, &[]);
    assert_eq!(settled.over.len(), 8, "the others are over");
    assert_eq!(settled.listed.len(), 1);
    assert_eq!(settled.listed[0].subject().as_str(), "wiki");
    let problem = sentinel::problem::of(&settled.listed[0]);
    assert!(problem.recommended().is_some(), "{problem:?}");
    let cause = problem.cause.unwrap();
    assert!(cause.ends_with("and something has stopped wiki again since then."), "{cause}");

    let facts = World { unready: vec!["api"], ..world }.facts();
    let mut listed = found(&PROGRAMS);
    let over = sentinel::restarts::settle(&mut listed, Vec::new(), Some(&facts), &[], at(45));
    assert_eq!((listed.len(), over.len()), (9, 0));
    let rows = rows(&listed);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "8 programs restarted at the same time");
    assert!(!rows[0].members.iter().any(|at| listed[*at].subject().as_str() == "wiki"));
}

#[test]
fn a_finding_that_someone_works_on_stays_and_one_that_is_gone_can_still_end() {
    let facts = world(34).booted(&[("node-1", 0)]).facts();
    let mut listed = found(&["api"]);
    let tracked = sentinel::restarts::Known { needs_someone: false, ..known(finding("api")) };
    let absent = known(finding("blog"));
    let over =
        sentinel::restarts::settle(&mut listed, vec![tracked, absent], Some(&facts), &[], at(34));
    assert_eq!(listed.len(), 1, "an open issue ends in its own way");
    let over: Vec<_> = over.iter().map(|finding| finding.subject().as_str()).collect();
    assert_eq!(over, ["blog"]);
}

#[test]
fn what_an_earlier_sweep_knew_stays_when_the_metrics_dont_answer() {
    let mut listed = found(&PROGRAMS);
    let facts = world(20).booted(&[("node-1", 0)]).facts();
    let over = sentinel::restarts::settle(&mut listed, Vec::new(), Some(&facts), &[], at(20));
    assert_eq!(over, Vec::new());
    let known = listed.iter().cloned().map(known).collect();
    let mut again = found(&PROGRAMS);
    let over = sentinel::restarts::settle(&mut again, known, None, &[], at(60));
    assert_eq!(over, Vec::new(), "nobody saw that they are healthy");
    assert_eq!(again, listed);
}

#[test]
fn only_restarts_ask_the_cluster_about_the_namespaces_that_matter() {
    let ask = |findings: &[sentinel::finding::Finding]| {
        sentinel::restarts::Questions::about(findings, &services())
    };
    assert_eq!(ask(&[]), None);
    let questions = ask(&found(&["api"])).unwrap();
    assert!(questions.restarts.contains("{namespace=~\"apps\"}"), "{questions:?}");
    assert!(questions.ready.contains("[30m]"), "{questions:?}");
    assert!(questions.machines.contains("node_boot_time_seconds"), "{questions:?}");
}
