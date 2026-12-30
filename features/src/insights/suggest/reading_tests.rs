const VERBS: [&str; 22] = [
    "Add", "Clean", "Correct", "Exclude", "Fix", "Generate", "Give", "Limit", "Make", "Merge",
    "Pause", "Prepare", "Raise", "Reject", "Remove", "Reuse", "Run", "Set", "Shorten", "Speed",
    "Split", "Use",
];
const UNREADABLE: [&str; 20] = [
    "<num>",
    "p95",
    "p50",
    "median",
    "uncached",
    "derivation",
    "cache miss",
    "occurrence",
    "lost/week",
    "job_duration",
    "run_duration",
    "queue_wait",
    "flaky_rate",
    "failure_rate",
    "mutation_cluster",
    "metrics:",
    "fuzz:",
    "mutation:",
    "traces:",
    "exec/s",
];
const TITLE_WORDS_MAX: usize = 11;

fn sentences(text: &str) -> usize {
    assert!(text.ends_with('.'), "{text}");
    text.matches(". ").count() + 1
}

fn assert_reads_well(
    card: &crate::insights::suggest::SuggestedInsight,
    subject: &str,
    owner: &str,
) {
    let title = card.title.as_str();
    assert!(title.contains(subject), "{title} doesn't name {subject}");
    assert!(title.contains(owner), "{title} doesn't name {owner}");
    assert!(title.split_whitespace().count() <= TITLE_WORDS_MAX, "{title}");
    assert!(!title.ends_with('.'), "{title}");
    let mut texts =
        vec![title, card.summary.as_str(), card.expected_impact.as_str(), card.evidence.summary()];
    assert!(sentences(card.summary.as_str()) >= 1);
    let options = card.options.as_slice();
    assert!((2..=3).contains(&options.len()), "{title}");
    assert!(options[0].recommended(), "{title}");
    assert_eq!(options.iter().filter(|option| option.recommended()).count(), 1);
    let mut names_subject = false;
    for option in options {
        let verb = option.title().split(' ').next().unwrap();
        assert!(VERBS.contains(&verb), "{}", option.title());
        let says_nothing = sentinel::solution::vague::says_nothing(option.title());
        assert!(!says_nothing, "{} names nothing to change", option.title());
        assert!(!option.title().ends_with('.'), "{}", option.title());
        assert!((2..=3).contains(&sentences(option.tradeoffs())), "{}", option.tradeoffs());
        assert!(option.ratings().is_some(), "{}", option.title());
        names_subject |= option.title().contains(subject) || option.tradeoffs().contains(subject);
        texts.extend([option.title(), option.tradeoffs()]);
    }
    assert!(names_subject || owner == "fleet", "no option of {title} names {subject}");
    for text in texts {
        for word in UNREADABLE {
            assert!(!text.contains(word), "{word} is in: {text}");
        }
    }
}

fn inputs() -> crate::insights::suggest::SuggestionInputs {
    let mut inputs = crate::insights::suggest::tests::inputs_for(Vec::new(), Vec::new());
    inputs.project_slug = "acme".to_owned();
    inputs
}

fn only(
    inputs: &crate::insights::suggest::SuggestionInputs,
) -> crate::insights::suggest::SuggestedInsight {
    let mut cards = crate::insights::suggest::synthesize_suggestions(inputs);
    assert_eq!(cards.len(), 1, "{cards:?}");
    cards.remove(0)
}

fn history(target: &str, speeds: &[u32], edges: u32) -> crate::insights::suggest::FuzzHistory {
    let runs = (1_i64..).zip(speeds).map(|(night, speed)| crate::insights::suggest::FuzzRun {
        run_id: database::types::RunId::try_from(night).unwrap(),
        finished_at: Some(time::OffsetDateTime::UNIX_EPOCH + time::Duration::days(night)),
        crashed: false,
        executions: u64::from(*speed) * 300,
        execs_per_sec: Some(*speed),
        coverage_edges: Some(edges),
        corpus_files: Some(9),
    });
    let mut runs: Vec<_> = runs.collect();
    runs.reverse();
    crate::insights::suggest::FuzzHistory { target_name: target.to_owned(), runs }
}

fn fuzz_target(
    name: &str,
    crashed_runs: u32,
    idle_runs: u32,
) -> crate::insights::suggest::FuzzTargetRunStats {
    crate::insights::suggest::FuzzTargetRunStats {
        target_name: name.to_owned(),
        enabled: true,
        total_runs: 9,
        crashed_runs,
        no_work_runs: idle_runs,
        latest_no_work: crate::insights::suggest::NoWorkRuns { timed_out: idle_runs, failed: 0 },
    }
}

#[test]
fn the_fuzzing_rules_read_well() {
    for (kind, title) in [
        ("crash", "Fuzz target parse of acme crashes on some inputs"),
        ("oom", "Fuzz target parse of acme runs out of memory"),
        ("timeout", "Fuzz target parse of acme hangs on some inputs"),
        ("leak", "Fuzz target parse of acme leaks memory on some inputs"),
    ] {
        let mut inputs = inputs();
        inputs.fuzz_crashes = vec![crate::insights::suggest::FuzzCrashSignal {
            signature: "parse:panic:index".to_owned(),
            target_name: "parse".to_owned(),
            kind: kind.to_owned(),
            occurrence_count: 1_204,
            artifact_public_id: None,
            error_summary: Some("index out of bounds".to_owned()),
        }];
        let card = only(&inputs);
        assert_eq!(card.title.as_str(), title);
        assert_reads_well(&card, "parse", "acme");
        assert!(card.summary.as_str().contains("1,204 runs"), "{}", card.summary.as_str());
    }

    let mut inputs = inputs();
    inputs.fuzz_targets = vec![fuzz_target("parse", 4, 0)];
    let card = only(&inputs);
    assert_eq!(card.title.as_str(), "Fuzz target parse of acme crashed in 4 of 9 runs");
    assert_reads_well(&card, "parse", "acme");

    inputs.fuzz_targets = vec![fuzz_target("parse", 0, 9)];
    let card = only(&inputs);
    assert_eq!(card.title.as_str(), "Fuzz target parse of acme ends before fuzzing starts");
    assert_reads_well(&card, "parse", "acme");
    inputs.fuzz_targets.push(fuzz_target("frame", 0, 9));
    let card = only(&inputs);
    assert_eq!(card.title.as_str(), "2 fuzz targets of acme end before fuzzing starts");
    assert_reads_well(&card, "2 fuzz targets", "acme");
}

#[test]
fn the_fuzz_trends_read_well() {
    let mut inputs = inputs();
    inputs.fuzz_histories = vec![history("parse", &[1_000; 8], 2_207)];
    let card = only(&inputs);
    assert_eq!(card.title.as_str(), "Fuzz target parse of acme finds no new code");
    assert_reads_well(&card, "parse", "acme");
    assert!(card.summary.as_str().ends_with("It stays at 2,207 covered branches."));
    inputs.fuzz_histories.push(history("frame", &[1_000; 8], 40));
    assert_reads_well(&only(&inputs), "2 fuzz targets", "acme");

    let fell = [9_000, 9_000, 9_000, 9_000, 9_000, 9_000, 3_600, 3_600];
    inputs.fuzz_histories = vec![history("parse", &fell, 50), history("frame", &[1_000; 8], 40)];
    let cards = crate::insights::suggest::synthesize_suggestions(&inputs);
    let slower = cards.iter().find(|card| card.fingerprint.as_str() == "fuzz:slower").unwrap();
    assert_eq!(slower.title.as_str(), "Fuzz target parse of acme got 60% slower");
    assert_reads_well(slower, "parse", "acme");
    let summary = slower.summary.as_str();
    assert!(summary.contains("fell from 9,000 to 3,600 inputs a second"), "{summary}");
}

#[test]
fn the_mutation_rule_reads_well() {
    let mut inputs = inputs();
    let place = "gateway::routes::internal::session_tokens::Rotation::rotate_every_session_token";
    for (function, survivors, title) in [
        (Some("parse_header"), 4, "Tests of acme miss 4 changes in parse_header of header.rs"),
        (Some(place), 2, "Tests of acme miss 2 changes in rotate_every_session_token of header.rs"),
        (None, 12, "Tests of acme miss 12 changes in parser/src/header.rs"),
    ] {
        inputs.mutation_clusters = vec![crate::insights::suggest::MutationClusterSignal {
            tool: project_config::MutationTool::CargoMutants,
            package: "parser".to_owned(),
            file: "parser/src/header.rs".to_owned(),
            function_name: function.map(str::to_owned),
            surviving_count: survivors,
            total_mutants: 20,
            priority_tier: crate::mutants::PriorityTier::Core,
            priority_score: 28,
            mutant_kinds: vec![crate::mutants::MutantKindCount {
                kind: "BinaryOperator".to_owned(),
                count: survivors,
            }],
            sample_survivors: vec!["12:4 replace == with !=".to_owned()],
            sample_diffs: Vec::new(),
            exclude_re: Some(r"parser/src/header\.rs:.*parse_header".to_owned()),
            run_id: None,
        }];
        let card = only(&inputs);
        assert_eq!(card.title.as_str(), title);
        assert_reads_well(&card, "header", "acme");
    }
}

#[test]
fn the_check_rules_read_well() {
    let runs = |seconds: i64| {
        let run =
            |id| crate::insights::suggest::tests::completed_run(id, &[("test", 0, seconds, false)]);
        (1..=20).map(run).collect::<Vec<_>>()
    };
    for (seconds, title) in [
        (450, "Check test of acme is 50% over its time budget"),
        (1_260, "Check test of acme takes 4.2 times its time budget"),
    ] {
        let mut inputs = crate::insights::suggest::tests::inputs_for(runs(seconds), Vec::new());
        inputs.project_slug = "acme".to_owned();
        let card = only(&inputs);
        assert_eq!(card.title.as_str(), title);
        assert_reads_well(&card, "test", "acme");
        assert!(card.expected_impact.as_str().ends_with(" lost a week"));
        let step = "The longest step that garimpo timed is app-0.1.0, with 5 min in run #7.";
        inputs.slow_steps.insert("test".to_owned(), step.to_owned());
        let card = only(&inputs);
        assert_eq!(card.options.as_slice()[0].title(), "Shorten the longest step of check test");
        assert_reads_well(&card, "test", "acme");
    }

    let mut inputs = crate::insights::suggest::tests::inputs_for(runs(120), Vec::new());
    inputs.project_slug = "acme".to_owned();
    inputs.flaky_checks = vec![crate::performance::FlakyCheckSummary {
        check_name: "test".to_owned(),
        evaluated_commits: 20,
        flaky_commits: 5,
        flaky_rate: 0.25,
        commits_until_flake: 4,
        passes_since_flake: 0,
    }];
    let card = only(&inputs);
    assert_eq!(card.title.as_str(), "Check test of acme fails at random");
    assert_reads_well(&card, "test", "acme");
}

#[test]
fn the_trace_rule_reads_well() {
    let mut inputs = inputs();
    for (p95_ms, error_rate, title) in [
        (1_450.0, 0.001, "Some calls of GetOrder in shop take over 1.4 s"),
        (900.0, 0.12, "12% of the calls of GetOrder in shop fail"),
    ] {
        inputs.trace_anomalies = vec![crate::insights::suggest::TraceAnomalySignal {
            fingerprint: "0123456789abcdef".to_owned(),
            service: "shop".to_owned(),
            span_name: "GetOrder".to_owned(),
            p95_ms,
            error_rate,
            sample_count: 40,
            query: None,
            link: None,
        }];
        let card = only(&inputs);
        assert_eq!(card.title.as_str(), title);
        assert_reads_well(&card, "GetOrder", "shop");
    }
}

pub(super) fn assert_card_reads_well(
    card: &crate::insights::suggest::SuggestedInsight,
    subject: &str,
    owner: &str,
    title: &str,
) {
    assert_eq!(card.title.as_str(), title);
    assert_reads_well(card, subject, owner);
}
