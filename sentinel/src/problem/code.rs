fn crash(project: &str, target: &str, crash_kind: &str) -> crate::problem::Problem {
    let target = crate::problem::words::short(target);
    let kind = crate::problem::words::spoken(crash_kind);
    crate::problem::Problem::new(
        crate::problem::Kind::Tests,
        project,
        format!("Fuzz target {target} of {project} crashes"),
        format!("Fuzzing found an input that ends {target} in {project} with a {kind}."),
        "Someone who sends such an input can stop the program.",
    )
    .cause("The code doesn't handle the input that the reproducer runs.")
    .look("the reproducer under Evidence, which runs the input again.")
    .worked("The reproducer passes, and a test runs the same input from now on.")
    .fix(
        "Fix the crash and keep its input as a test",
        "The reproducer runs the input again. Handle it where the code first goes wrong, and add \
         the input to the tests.",
        crate::problem::rated::LASTING,
    )
    .fix(
        "Refuse such input before it reaches this code",
        "It stops the crash quickly. The code behind the check still can't handle the input if it \
         arrives another way.",
        crate::problem::rated::PARTIAL,
    )
}

fn mutants(project: &str, function: &str, count: usize) -> crate::problem::Problem {
    let function = crate::problem::words::short(function);
    let changes = crate::problem::words::count(
        f64::from(u32::try_from(count).unwrap_or(u32::MAX)),
        "change",
        "changes",
    );
    crate::problem::Problem::new(
        crate::problem::Kind::Tests,
        project,
        format!("Tests of {project} miss {changes} in {function}"),
        format!("No test of {project} failed after {changes} to {function}."),
        "A real mistake there would go live without anybody noticing.",
    )
    .cause("The tests run this function without checking what it returns or does.")
    .look("the changes under Evidence, which say what no test noticed.")
    .worked("The next mutation run finds a failing test for each of these changes.")
    .fix(
        format!("Add tests that check what {function} returns"),
        "Write one check for each change under Evidence. Most of them need one more assertion in \
         a test that exists.",
        crate::problem::rated::QUICK,
    )
    .fix(
        format!("Remove the part of {function} that nothing needs"),
        "Do it if a change makes no difference because the code has no effect. Check its callers \
         first.",
        crate::problem::rated::NARROW,
    )
}

fn failures(project: &str, target: &str, runs: usize) -> crate::problem::Problem {
    let target = crate::problem::words::short(target);
    let runs = crate::problem::words::number(f64::from(u32::try_from(runs).unwrap_or(u32::MAX)));
    crate::problem::Problem::new(
        crate::problem::Kind::Tests,
        project,
        format!("{target} of {project} failed {runs} times in a row"),
        format!("The last {runs} runs of {target} in {project} all failed."),
        "A check that always fails hides the next real problem.",
    )
    .cause("The target itself is broken, since it never passes.")
    .look("the first error in the log of the newest run.")
    .worked(format!("The next run of {target} passes."))
    .fix(
        format!("Correct the code that {target} fails on first"),
        "The log of the newest run names it. Errors after the first one are usually its result.",
        crate::problem::rated::LASTING,
    )
    .fix(
        "Revert the commit that the failures began with",
        "Compare the first failed run with the last one that passed. It is the faster way if one \
         commit lies between them.",
        crate::problem::rated::QUICK,
    )
}

fn flaky(
    project: &str,
    test: Option<&str>,
    check: &str,
    failures: u32,
    attempts: u32,
) -> crate::problem::Problem {
    let what = test.map_or_else(
        || format!("Check {}", crate::problem::words::short(check)),
        |test| format!("Test {}", crate::problem::words::short(test)),
    );
    let days = crate::flaky::WINDOW.whole_days();
    crate::problem::Problem::new(
        crate::problem::Kind::Tests,
        project,
        format!("{what} of {project} fails at random"),
        format!(
            "{what} of {project} failed {failures} of {attempts} times in {days} days, and the \
             code wasn't the reason."
        ),
        "People run checks again and stop trusting them, so a real failure can pass unnoticed.",
    )
    .cause("The result depends on timing, order, load or the network.")
    .look("the log of a failed run next to one that passed on the same code.")
    .worked("It passes many times in a row without a retry.")
    .fix(
        "Wait for the event and not for a fixed time",
        "Tests that sleep fail on a busy machine. Wait until what the test needs has happened, \
         with a generous limit.",
        crate::problem::rated::QUICK,
    )
    .fix(
        "Stop sharing ports, files and rows between tests",
        "Do it if the test passes alone and fails beside others. Give each test its own.",
        crate::problem::rated::LASTING,
    )
}

pub(super) fn of(
    finding: &crate::finding::Finding,
    signal: &crate::finding::TestSignal,
) -> crate::problem::Problem {
    let project = crate::problem::words::short(finding.subject().as_str());
    match signal {
        crate::finding::TestSignal::Crash { target, crash_kind, .. } => {
            crash(&project, target, crash_kind)
        },
        crate::finding::TestSignal::Mutants { function, survivors, omitted, .. } => {
            let omitted = usize::try_from(*omitted).unwrap_or(usize::MAX);
            mutants(&project, function, survivors.len().saturating_add(omitted))
        },
        crate::finding::TestSignal::Failures { target, runs } => {
            failures(&project, target, runs.len())
        },
        crate::finding::TestSignal::Flaky { test, check, failures, attempts, .. } => {
            flaky(&project, test.as_deref(), check, *failures, *attempts)
        },
    }
}
