const FILLERS: [&str; 17] = [
    "also",
    "carefully",
    "closely",
    "continue",
    "first",
    "further",
    "immediately",
    "just",
    "manually",
    "next",
    "please",
    "properly",
    "then",
    "thoroughly",
    "to",
    "try",
    "we",
];

const LOOKING: [&str; 27] = [
    "analyse",
    "analyze",
    "assess",
    "debug",
    "determine",
    "diagnose",
    "dig",
    "discover",
    "evaluate",
    "examine",
    "explore",
    "figure",
    "find",
    "identify",
    "inspect",
    "investigate",
    "locate",
    "look",
    "observe",
    "pinpoint",
    "research",
    "root-cause",
    "study",
    "triage",
    "troubleshoot",
    "uncover",
    "understand",
];

const MAYBE_LOOKING: [&str; 12] = [
    "check", "collect", "confirm", "gather", "monitor", "read", "review", "see", "trace",
    "validate", "verify", "watch",
];

const LOOKED_AT: [&str; 35] = [
    "alert",
    "alerts",
    "commit",
    "commits",
    "config",
    "configuration",
    "container",
    "containers",
    "dashboard",
    "dashboards",
    "data",
    "deploy",
    "deployment",
    "deployments",
    "deploys",
    "details",
    "events",
    "evidence",
    "health",
    "information",
    "log",
    "logs",
    "metric",
    "metrics",
    "output",
    "pod",
    "pods",
    "resources",
    "runbook",
    "service",
    "services",
    "settings",
    "status",
    "system",
    "usage",
];

const QUESTIONS: [&str; 8] = ["how", "if", "that", "what", "when", "where", "whether", "why"];

const MENDING: [&str; 29] = [
    "address",
    "avoid",
    "clear",
    "conduct",
    "correct",
    "deal",
    "do",
    "eliminate",
    "ensure",
    "fix",
    "handle",
    "improve",
    "mitigate",
    "patch",
    "perform",
    "prevent",
    "reduce",
    "remediate",
    "remedy",
    "remove",
    "repair",
    "resolve",
    "restore",
    "run",
    "solve",
    "start",
    "stop",
    "tackle",
    "work",
];

const ACTING: [&str; 3] = ["clear", "remove", "run"];

const CHANGING: [&str; 63] = [
    "add",
    "adjust",
    "allow",
    "alter",
    "backport",
    "batch",
    "block",
    "bound",
    "bring",
    "bump",
    "cache",
    "change",
    "close",
    "create",
    "decrease",
    "delete",
    "disable",
    "downgrade",
    "drop",
    "enable",
    "exclude",
    "expose",
    "extend",
    "free",
    "give",
    "increase",
    "index",
    "install",
    "keep",
    "let",
    "limit",
    "lower",
    "make",
    "migrate",
    "move",
    "pin",
    "put",
    "raise",
    "re-run",
    "refactor",
    "renew",
    "replace",
    "rerun",
    "resize",
    "restart",
    "retry",
    "revert",
    "rewrite",
    "roll",
    "rotate",
    "scale",
    "serialize",
    "set",
    "shorten",
    "split",
    "switch",
    "tune",
    "turn",
    "update",
    "upgrade",
    "use",
    "wait",
    "wrap",
];

const ARTICLES: [&str; 13] = [
    "a", "all", "an", "any", "each", "every", "its", "our", "the", "their", "these", "this",
    "those",
];

const UNKNOWNS: [&str; 41] = [
    "analysis",
    "bug",
    "bugs",
    "cause",
    "causes",
    "crash",
    "crashes",
    "debugging",
    "defect",
    "defects",
    "diagnosis",
    "error",
    "errors",
    "exception",
    "exceptions",
    "failure",
    "failures",
    "fault",
    "faults",
    "finding",
    "flakiness",
    "flakes",
    "incident",
    "instability",
    "investigation",
    "issue",
    "issues",
    "it",
    "outage",
    "problem",
    "problems",
    "regression",
    "reliability",
    "resilience",
    "restarts",
    "robustness",
    "situation",
    "stability",
    "symptoms",
    "this",
    "troubleshooting",
];

const BROKEN: [&str; 13] = [
    "affected",
    "broken",
    "crashed",
    "crashing",
    "degraded",
    "failed",
    "failing",
    "faulty",
    "flaky",
    "intermittent",
    "restarting",
    "unhealthy",
    "unstable",
];

const ROOTS: [&str; 5] = ["core", "real", "root", "true", "underlying"];

const RESTATING: [&str; 13] = [
    "affecting",
    "behind",
    "by",
    "causing",
    "for",
    "from",
    "of",
    "reported",
    "that",
    "to",
    "when",
    "which",
    "with",
];

const WHATEVER: [&str; 3] = ["what", "whatever", "why"];

const PLACES: [&str; 11] =
    ["across", "after", "as", "at", "before", "between", "during", "in", "inside", "on", "where"];

const SEPARATORS: [&str; 5] = [" and ", " or ", " then ", " & ", " so "];

const SAYS_UNLESS_KNOWN: &str = "change";
const SAYS_IF_NAMED: &str = "review";

fn has(words: &[&str], word: &str) -> bool {
    words.contains(&word)
}

fn words(clause: &str) -> Vec<&str> {
    let is_edge = |found: char| !found.is_alphanumeric();
    let words = clause.split_whitespace().map(|word| word.trim_matches(is_edge));
    words.filter(|word| !word.is_empty()).skip_while(|word| has(&FILLERS, word)).collect()
}

fn is_gerund_of(word: &str, verb: &str) -> bool {
    let Some(stem) = word.strip_suffix("ing") else {
        return false;
    };
    let is_doubled = |rest: &str| rest.chars().count() == 1 && verb.ends_with(rest);
    stem == verb
        || verb.strip_suffix('e') == Some(stem)
        || stem.strip_prefix(verb).is_some_and(is_doubled)
}

fn verb_of(gerund: &str) -> &str {
    let known = LOOKING.iter().chain(&MAYBE_LOOKING).chain(&MENDING).chain(&CHANGING);
    known.copied().find(|verb| is_gerund_of(gerund, verb)).unwrap_or(SAYS_UNLESS_KNOWN)
}

fn with_ways_apart(text: &str) -> String {
    let words: Vec<&str> = text.split(' ').collect();
    let is_way = |word: &str| word.len() > "ing".len() && word.ends_with("ing");
    let mut apart: Vec<&str> = Vec::with_capacity(words.len());
    for (index, word) in words.iter().copied().enumerate() {
        let before = index.checked_sub(1).map(|index| words[index]);
        match (word, words.get(index + 1).copied()) {
            ("by", Some(way)) if is_way(way) => apart.push("\n"),
            ("with", Some("a" | "an")) => apart.extend(["\n", SAYS_IF_NAMED]),
            _ if before == Some("by") && is_way(word) => apart.push(verb_of(word)),
            _ => apart.push(word),
        }
    }
    apart.join(" ")
}

fn names_nothing(object: &[&str], hiding: &[&str]) -> bool {
    let object: Vec<&str> =
        object.iter().copied().skip_while(|word| has(&ARTICLES, word) || *word == "out").collect();
    if object.windows(2).any(|pair| pair == ["root", "cause"] || pair == ["root", "causes"])
        || object.first().is_some_and(|word| has(&WHATEVER, word))
    {
        return true;
    }
    let is_end = |word: &&str| has(&RESTATING, word) || has(&PLACES, word);
    let end = object.iter().position(is_end).unwrap_or(object.len());
    let (named, rest) = object.split_at(end);
    let Some((head, before)) = named.split_last() else {
        return true;
    };
    if before.iter().any(|word| has(&ROOTS, word)) && has(&UNKNOWNS, head) {
        return true;
    }
    let is_located = rest.first().is_some_and(|word| has(&PLACES, word));
    let is_unknown = has(&UNKNOWNS, head) || before.iter().any(|word| has(hiding, word));
    is_unknown && !is_located
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Says {
    Nothing,
    Something,
    MoreOfTheSame,
}

fn says(clause: &str) -> Says {
    let words = words(clause);
    let Some((verb, object)) = words.split_first() else {
        return Says::Nothing;
    };
    if has(&LOOKING, verb) {
        return Says::Nothing;
    }
    if has(&MAYBE_LOOKING, verb) {
        let asks = object.first().is_none_or(|word| has(&QUESTIONS, word));
        let is_before = object.contains(&"before");
        let looks =
            object.iter().any(|word| has(&LOOKED_AT, word)) || names_nothing(object, &BROKEN);
        return if asks || (looks && !is_before) { Says::Nothing } else { Says::Something };
    }
    if has(&MENDING, verb) {
        let names_a_habit = object.first().is_some_and(|word| {
            !has(&BROKEN, word) && CHANGING.iter().any(|verb| is_gerund_of(word, verb))
        });
        let hiding = if has(&ACTING, verb) { &[][..] } else { &BROKEN };
        let is_nothing = !names_a_habit && names_nothing(object, hiding);
        return if is_nothing { Says::Nothing } else { Says::Something };
    }
    if has(&CHANGING, verb) {
        return Says::Something;
    }
    if names_nothing(&words, &BROKEN) { Says::Nothing } else { Says::MoreOfTheSame }
}

#[must_use]
pub fn says_nothing(title: &str) -> bool {
    let mut text = format!(" {} ", title.to_lowercase().replace([',', ';', ':', '\n'], " and "));
    for separator in SEPARATORS {
        text = text.replace(separator, " \n ");
    }
    let text = with_ways_apart(&text);
    let said: Vec<Says> =
        text.split('\n').filter(|clause| !clause.trim().is_empty()).map(says).collect();
    match said.first() {
        None | Some(Says::Nothing) => !said.contains(&Says::Something),
        Some(Says::Something | Says::MoreOfTheSame) => false,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_title_that_only_says_to_look_or_to_fix_the_cause_says_nothing() {
        for title in [
            "Investigate and fix the root cause of test flakiness",
            "Investigate the failing deployment",
            "Investigate memory usage and garbage collection",
            "Look into the errors of shop",
            "Look at node-1 first, because all of them are on it",
            "Find the cause first",
            "Fix the root cause",
            "Fix the root cause of the restarts",
            "Fix the underlying issue",
            "Fix the error that stops api",
            "Fix it",
            "Fix",
            "Fix what makes the check fail at random",
            "Resolve the deployment failure",
            "Address the underlying problem in production",
            "Fix the flaky test",
            "Fix failing tests",
            "Fix the database connection issue",
            "Resolve issues with the database",
            "Identify and resolve the bug",
            "Check the logs of api",
            "Check whether the database is up",
            "Review the recent deployment",
            "Verify the configuration",
            "Monitor the service",
            "Please debug the crash",
            "Further investigate the outage",
            "Troubleshoot the pod, then fix the problem",
            "Determine why the pod restarts",
            "Perform a root cause analysis",
            "Root cause analysis of the outage",
            "Improve test stability",
            "Prevent future failures",
            "Gather more data",
            "Fix the outage by investigating the logs",
            "Resolve the crash by fixing the root cause",
            "Fix the issue with a deployment",
            "Solve the problem with a root cause analysis",
            "Prevent recurring failures",
            "Remove the errors",
            "",
        ] {
            assert!(super::says_nothing(title), "{title:?}");
        }
    }

    #[test]
    fn a_title_that_names_what_to_change_says_something() {
        for title in [
            "Raise the memory limit of api",
            "Fix the image tag",
            "Fix the crash and keep its input as a test",
            "Fix the volume, secret or network that the pod waits for",
            "Fix the race in the setup of the queue test",
            "Fix the bug in the retry loop",
            "Find the slow query and add an index to it",
            "Check the length before the copy",
            "Verify the signature before the parser runs",
            "Close the pool when a request is cancelled",
            "Stop api from keeping what it no longer needs",
            "Bound the retries of the importer",
            "Correct the setting or the code that stops api",
            "Follow the runbook",
            "Add a timeout to the health check",
            "Wait for the event and not for a fixed time",
            "Monitor the queue length with an alarm at 100",
            "Prevent the crash by validating the header length",
            "Mitigate failures by adding a retry",
            "Fix the error by setting the missing variable",
            "Fix the crash by sanitizing the input",
            "Reduce the restarts of api with a longer probe delay",
            "Improve the reliability of the queue with a dead-letter topic",
            "Stop retrying failed requests forever",
            "Remove the failing node from the pool",
            "Clear the failed jobs of the queue",
            "Run the failed migration again",
        ] {
            assert!(!super::says_nothing(title), "{title:?}");
        }
    }
}
