const WHO: &str = "{who}";
const MESSAGE_WORDS_MAX: usize = 8;
const MESSAGE_WORDS_MIN: usize = 2;
const QUOTED_MAX_CHARS: usize = 160;
const GROUPED_WORDS: usize = 4;

struct Known {
    marks: &'static [&'static str],
    title: &'static str,
    wrong: &'static str,
    matters: &'static str,
    cause: &'static str,
    fixes: &'static [(&'static str, &'static str, crate::solution::Ratings)],
}

const KNOWN: &[Known] = &[
    Known {
        marks: &[
            "entry too far behind",
            "too far behind",
            "entry out of order",
            "timestamp too old",
            "has timestamp too old",
        ],
        title: "{who} rejects log lines that arrive too late",
        wrong: "Something sends log lines to {who} long after they were written, and {who} \
                refuses them.",
        matters: "Those lines are lost, so they are missing when someone looks for a problem.",
        cause: "A log collector restarted and sends old lines again, or a clock is wrong.",
        fixes: &[
            (
                "Drop old lines in the collector before it sends them",
                "The lines that {who} refuses are lost either way. Dropping them early keeps the \
                 log clean and saves the traffic.",
                crate::problem::rated::QUICK,
            ),
            (
                "Let {who} accept older lines",
                "Raise how old a line may be when it arrives. {who} then needs more memory, \
                 because it keeps more streams open.",
                crate::problem::rated::NARROW,
            ),
            (
                "Correct the clock of the machine that sends them",
                "Do it if the times of the refused lines are off by the same amount. All its \
                 other logs have wrong times too.",
                crate::problem::rated::PARTIAL,
            ),
        ],
    },
    Known {
        marks: &["unable to reach the origin service"],
        title: "{who} can't reach a site behind it",
        wrong: "{who} got requests for a site that doesn't answer behind it.",
        matters: "Visitors of that site see an error page.",
        cause: "The app behind the site is down or restarting.",
        fixes: &[
            (
                "Bring back the app behind the site",
                "The log lines name the address that didn't answer. If its pod isn't ready, its \
                 own log says why.",
                crate::problem::rated::QUICK,
            ),
            (
                "Correct the address that {who} sends requests to",
                "Do it if the app runs and answers under another name or port. The lines show \
                 the address that {who} uses.",
                crate::problem::rated::QUICK,
            ),
        ],
    },
    Known {
        marks: &["incoming request ended abruptly", "client disconnected", "broken pipe"],
        title: "{who} logs visitors who leave early as errors",
        wrong: "Visitors closed the page or lost their connection before {who} had answered.",
        matters: "It is usually harmless, but it hides real errors, and many at once mean that \
                  the answers are slow.",
        cause: "People leave when an answer takes long, and programs stop at their time limit.",
        fixes: &[
            (
                "Leave these lines out of the error watch",
                "They say that a visitor left and not that {who} failed. An exclusion keeps real \
                 errors visible.",
                crate::problem::rated::PARTIAL,
            ),
            (
                "Find the slow answer that visitors don't wait for",
                "Do it if the lines name the same address again and again. That page takes longer \
                 than people wait.",
                crate::problem::rated::THOROUGH,
            ),
        ],
    },
    Known {
        marks: &["could not serialize access", "deadlock detected", "lock timeout"],
        title: "{who} loses requests to database conflicts",
        wrong: "{who} gave up on transactions because another one held the same rows.",
        matters: "The person or program that asked got an error instead of an answer.",
        cause: "Two transactions change the same rows at the same time.",
        fixes: &[
            (
                "Retry the whole transaction in {who}",
                "A second try usually works, and nobody sees the error. Retry the transaction \
                 from its start, not only its last statement.",
                crate::problem::rated::QUICK,
            ),
            (
                "Make the transaction that holds the rows shorter",
                "Move slow work, such as calls to other services, out of it. It also shortens \
                 the wait of everyone else.",
                crate::problem::rated::THOROUGH,
            ),
        ],
    },
    Known {
        marks: &[
            "too many connections",
            "remaining connection slots",
            "too many clients",
            "connection pool",
            "pool timed out",
        ],
        title: "{who} gets no database connection",
        wrong: "{who} asked for a database connection, and none was free.",
        matters: "Requests that need the database fail until one is free.",
        cause: "One app opens more connections than it needs, or doesn't give them back.",
        fixes: &[
            (
                "Lower the connection pool of the app that holds the most",
                "Most of its connections are usually idle. A smaller pool frees them for {who} \
                 without a restart of the database.",
                crate::problem::rated::QUICK,
            ),
            (
                "Wait for a free connection in {who} instead of failing",
                "A short wait hides a brief peak from people. It doesn't help if the connections \
                 never come back.",
                crate::problem::rated::PARTIAL,
            ),
        ],
    },
    Known {
        marks: &["no space left on device", "disk quota exceeded"],
        title: "{who} can't write because its disk is full",
        wrong: "{who} tried to write to a disk that has no space left.",
        matters: "Whatever it wanted to store is lost, and it may stop altogether.",
        cause: "Old data, images or logs filled the disk.",
        fixes: &[
            (
                "Delete what fills the disk of {who}",
                "Look for the directory that grew the most this week. Old images, build results \
                 and logs can go first.",
                crate::problem::rated::QUICK,
            ),
            (
                "Give {who} a larger disk",
                "It helps if everything on the disk is needed. {who} stops while the data moves.",
                crate::problem::rated::EVEN,
            ),
        ],
    },
    Known {
        marks: &["out of memory", "cannot allocate memory", "oomkilled"],
        title: "{who} runs out of memory",
        wrong: "{who} asked for memory and got none.",
        matters: "The work that it had in progress is lost.",
        cause: "The limit is too low for the load, or the memory grows without end.",
        fixes: &[
            (
                "Raise the memory limit of {who}",
                "Set it above the highest use of the last week, with room to spare. The node \
                 needs that much memory free.",
                crate::problem::rated::QUICK,
            ),
            (
                "Find what makes {who} use more memory",
                "Compare its memory before and after the last deploy. If it rises without end, a \
                 higher limit only delays the next stop.",
                crate::problem::rated::THOROUGH,
            ),
        ],
    },
    Known {
        marks: &["too many requests", "rate limit", "ratelimit"],
        title: "{who} asks another service too often",
        wrong: "Another service refuses {who}, because it sends too many requests.",
        matters: "What {who} asked for is missing or late until the other side allows it again.",
        cause: "It retries without a pause, or it asks for the same thing again and again.",
        fixes: &[
            (
                "Wait longer between the retries of {who}",
                "Follow the time that the other side asks for, and double the pause after each \
                 refusal. Most of these errors then go away.",
                crate::problem::rated::QUICK,
            ),
            (
                "Keep the answers that {who} asks for repeatedly",
                "A cache of a few minutes saves most of the requests. The data can then be a few \
                 minutes old.",
                crate::problem::rated::STEADY,
            ),
        ],
    },
    Known {
        marks: &[
            "x509",
            "tls handshake",
            "tls: ",
            "certificate has expired",
            "certificate is not",
            "certificate verify",
            "certificate signed by",
            "bad certificate",
            "invalid certificate",
            "unknown certificate",
            "self signed certificate",
            "self-signed certificate",
        ],
        title: "{who} doesn't trust a certificate",
        wrong: "{who} ended connections because it couldn't check the other side's certificate.",
        matters: "Nothing gets through on these connections.",
        cause: "The certificate expired, or it was made for another name.",
        fixes: &[
            (
                "Renew the certificate that {who} refuses",
                "The log lines name the host. Check the date and the names of its certificate \
                 first.",
                crate::problem::rated::QUICK,
            ),
            (
                "Call the service by the name in its certificate",
                "Do it if the certificate is valid and names another host. The change goes into \
                 the settings of {who}.",
                crate::problem::rated::QUICK,
            ),
        ],
    },
    Known {
        marks: &["no such host", "name resolution", "failed to lookup address", "nxdomain"],
        title: "{who} can't find the address of a service",
        wrong: "{who} looked up the name of another service and got no address.",
        matters: "What {who} needs from that service is missing.",
        cause: "The name is wrong, the service is gone or the name server doesn't answer.",
        fixes: &[
            (
                "Correct the name that {who} looks up",
                "The log lines show it. Compare it with the services that exist, since a rename \
                 is the usual reason.",
                crate::problem::rated::QUICK,
            ),
            (
                "Bring back the service that is gone",
                "Do it if the name is right and nothing runs behind it. {who} finds it again by \
                 itself.",
                crate::problem::rated::LASTING,
            ),
        ],
    },
    Known {
        marks: &["connection refused", "connection reset", "econnrefused", "econnreset"],
        title: "{who} can't connect to a service it needs",
        wrong: "Another service refused or dropped the connections of {who}.",
        matters: "What {who} needs from that service is missing, so its own requests can fail.",
        cause: "The other service is down, restarting or overloaded.",
        fixes: &[
            (
                "Bring back the service that refuses {who}",
                "The log lines name its address. If it restarted at that time, its own log says \
                 why.",
                crate::problem::rated::QUICK,
            ),
            (
                "Retry the connection in {who} with a pause",
                "A restart of the other service then passes unnoticed. It doesn't help if that \
                 service stays down.",
                crate::problem::rated::PARTIAL,
            ),
        ],
    },
    Known {
        marks: &["deadline exceeded", "timed out", "timeout", "i/o timeout", "context deadline"],
        title: "{who} waits too long for another service",
        wrong: "{who} gave up on calls that took longer than its time limit.",
        matters: "Whoever asked {who} waited and then got an error.",
        cause: "The other service is slow or overloaded, or the network drops packets.",
        fixes: &[
            (
                "Speed up the call that {who} waits for",
                "The log lines name what it called. Look at how long that service took at the \
                 time and what it was busy with.",
                crate::problem::rated::THOROUGH,
            ),
            (
                "Retry the call in {who} once",
                "It hides a short break from people. If the other service is overloaded, more \
                 calls make it worse.",
                crate::problem::rated::NARROW,
            ),
        ],
    },
    Known {
        marks: &[
            "permission denied",
            "access denied",
            "unauthorized",
            "authentication failed",
            "forbidden",
            "invalid credentials",
        ],
        title: "{who} is refused access to something it needs",
        wrong: "Another service or a file refused {who}, because it isn't allowed in.",
        matters: "What {who} wanted to read or do doesn't happen.",
        cause: "A password or key expired, or a permission was removed.",
        fixes: &[
            (
                "Renew the key or password that {who} uses",
                "The log lines name what refused it. An expired key is the usual reason.",
                crate::problem::rated::QUICK,
            ),
            (
                "Give {who} the missing permission",
                "Do it if the key is valid. Allow only what the refused call needs.",
                crate::problem::rated::BOLD,
            ),
        ],
    },
    Known {
        marks: &["panicked at", "panic:", "segmentation fault", "unhandled exception", "traceback"],
        title: "{who} crashes on an error in its own code",
        wrong: "{who} hit a case that its code doesn't handle and stopped what it was doing.",
        matters: "The request or job that ran into it is lost, and the next one can hit it too.",
        cause: "An input or a state that nobody expected, often since the last deploy.",
        fixes: &[
            (
                "Fix the line of code that the log names",
                "The log line says where it stopped. Add a test with the same input, so that it \
                 doesn't come back.",
                crate::problem::rated::THOROUGH,
            ),
            (
                "Roll back the last deploy of {who}",
                "It is the faster way if the crashes began with a deploy. Look for the cause \
                 afterwards.",
                crate::problem::rated::QUICK,
            ),
        ],
    },
];

fn known(line: &str) -> Option<&'static Known> {
    let line = line.to_lowercase();
    KNOWN.iter().find(|known| known.marks.iter().any(|mark| line.contains(mark)))
}

fn quoted_value(line: &str, key: &str) -> Option<String> {
    for (mark, is_quoted) in [
        (format!("{key}=\""), true),
        (format!("\"{key}\":\""), true),
        (format!("\"{key}\": \""), true),
        (format!("{key}="), false),
    ] {
        let is_whole_key = |at: &usize| {
            line[..*at].chars().next_back().is_none_or(|before| {
                before.is_whitespace() || matches!(before, '{' | ',' | '"' | '(' | '[')
            })
        };
        let found = line.match_indices(&mark).map(|(at, _)| at).find(is_whole_key);
        let Some(at) = found else { continue };
        let rest = &line[at + mark.len()..];
        let end = if is_quoted {
            let mut is_escaped = false;
            rest.find(|found| {
                let ends = found == '"' && !is_escaped;
                is_escaped = found == '\\' && !is_escaped;
                ends
            })
        } else {
            rest.find(' ')
        };
        let value = rest[..end.unwrap_or(rest.len())].replace("\\\"", "\"");
        if !value.trim().is_empty() {
            return Some(value);
        }
    }
    None
}

fn is_level(word: &str) -> bool {
    let word = word.trim_matches(|found: char| !found.is_ascii_alphanumeric()).to_lowercase();
    matches!(word.as_str(), "err" | "error" | "errors" | "warn" | "warning" | "fatal" | "critical")
}

fn is_machine_made(word: &str) -> bool {
    let has_mask = word.contains('<') || word.contains('>');
    let is_pair = word.contains('=');
    let is_path = word.contains("::") || word.contains("://") || word.matches('/').count() > 1;
    has_mask || is_pair || is_path || word.starts_with('{') || word.starts_with('[')
}

pub(crate) fn message(line: &str) -> String {
    let keys = ["error", "err", "msg", "message"];
    if let Some(value) = keys.into_iter().find_map(|key| {
        quoted_value(line, key).filter(|value| value.split(' ').count() >= MESSAGE_WORDS_MIN)
    }) {
        return value;
    }
    let mut words: Vec<&str> = line.split(' ').filter(|word| !word.is_empty()).collect();
    let starts = words.iter().take_while(|word| is_level(word) || is_machine_made(word)).count();
    words.drain(..starts);
    words.join(" ")
}

fn readable(message: &str) -> Option<String> {
    let clause = message.split([':', ';', ',', '(']).next()?.trim();
    let clause = clause.trim_end_matches(['.', '!']);
    let mut words: Vec<&str> = clause.split(' ').filter(|word| !word.is_empty()).collect();
    while words.last().is_some_and(|word| word.contains('=')) {
        words.pop();
    }
    let fits = (MESSAGE_WORDS_MIN..=MESSAGE_WORDS_MAX).contains(&words.len());
    let is_clean = !words.iter().any(|word| is_machine_made(word) || word.contains('…'));
    let is_prose = words.iter().all(|word| word.chars().any(char::is_alphabetic));
    (fits && is_clean && is_prose).then(|| words.join(" "))
}

fn quote(message: &str) -> String {
    let mut shown = String::new();
    for word in message.split(' ').filter(|word| !word.is_empty()) {
        let word = if word.contains('<') && word.contains('>') { "…" } else { word };
        if !(word == "…" && shown.ends_with('…')) {
            if !shown.is_empty() {
                shown.push(' ');
            }
            shown.push_str(word);
        }
    }
    crate::problem::words::fitting(&shown, QUOTED_MAX_CHARS)
}

pub(crate) fn quoted(line: &str) -> String {
    quote(&message(line))
}

pub(super) fn volume(logs: &crate::finding::LogEvidence) -> String {
    let lines = crate::problem::words::count(logs.current, "error line", "error lines");
    let window = crate::problem::words::lasting(f64::from(logs.window_minutes));
    let before = if logs.baseline > 0.0 {
        crate::problem::words::number(logs.baseline)
    } else {
        "none".to_owned()
    };
    let when = match logs.baseline_offset_hours {
        24 => "at the same time a day earlier".to_owned(),
        hours => format!("{} earlier", crate::problem::words::lasting(f64::from(hours) * 60.0)),
    };
    format!("It logged {lines} in {window}, against {before} {when}.")
}

const fn is_a_search(logs: &crate::finding::LogEvidence) -> bool {
    logs.sampled == 0 && logs.templates.is_empty() && logs.project_slug.is_some()
}

pub(crate) struct Group {
    pub(crate) message: String,
    pub(crate) count: f64,
    pub(crate) patterns: Vec<String>,
}

fn start_of(message: &str) -> String {
    let words = message.split(' ').filter(|word| !word.is_empty() && !word.contains('…'));
    words.take(GROUPED_WORDS).collect::<Vec<_>>().join(" ").to_lowercase()
}

pub(super) fn groups(logs: &crate::finding::LogEvidence) -> Vec<Group> {
    let mut groups: Vec<(String, Group)> = Vec::new();
    for found in &logs.templates {
        let message = quote(&message(&found.template));
        let start = start_of(if message.is_empty() { &found.template } else { &message });
        let count = f64::from(u32::try_from(found.count).unwrap_or(u32::MAX));
        let pattern = format!("{}: {}", crate::problem::words::times(count), found.template);
        if let Some((_, group)) = groups.iter_mut().find(|(other, _)| *other == start) {
            group.count += count;
            group.patterns.push(pattern);
        } else {
            groups.push((start, Group { message, count, patterns: vec![pattern] }));
        }
    }
    groups.into_iter().map(|(_, group)| group).collect()
}

fn search(
    who: &str,
    finding: &crate::finding::Finding,
    lines: f64,
    window: &str,
) -> crate::problem::Problem {
    let what = crate::problem::words::spoken(finding.probe().as_str());
    let is_error = what.split(' ').any(|word| matches!(word, "error" | "errors"));
    let (one, many) = if is_error { ("error line", "error lines") } else { ("line", "lines") };
    let lines = crate::problem::words::count(lines, one, many);
    let about = if is_error { String::new() } else { format!(" about {what}") };
    crate::problem::Problem::new(
        crate::problem::Kind::LogErrors,
        who,
        format!("{who} logged {lines}{about} in {window}"),
        format!("The search for “{what}” found {lines} of {who} in {window}."),
        "Someone set up this search to hear about these lines before they hurt.",
    )
    .look("the first of these lines, and what was deployed just before it.")
}

pub(super) fn of(
    finding: &crate::finding::Finding,
    logs: &crate::finding::LogEvidence,
) -> crate::problem::Problem {
    let who = crate::problem::words::short(finding.subject().as_str());
    if is_a_search(logs) {
        let window = crate::problem::words::lasting(f64::from(logs.window_minutes));
        return search(&who, finding, logs.current, &window);
    }
    let named = |text: &str| text.replace(WHO, &who);
    let volume = volume(logs);
    let look = format!("the first of these lines, and what was deployed on {who} just before it.");
    let worked = format!("{who} logs none of these errors for a day.");
    let line = logs
        .templates
        .iter()
        .map(crate::template::TemplateCount::template)
        .find(|line| known(line).is_some() || !message(line).trim().is_empty());
    if let Some(known) = line.and_then(known) {
        let mut problem = crate::problem::Problem::new(
            crate::problem::Kind::LogErrors,
            &who,
            if known.title.starts_with(WHO) {
                named(known.title)
            } else {
                crate::problem::words::capital(&named(known.title))
            },
            format!("{} {volume}", named(known.wrong)),
            named(known.matters),
        )
        .cause(known.cause)
        .look(look)
        .worked(worked);
        for (title, summary, rated) in known.fixes {
            problem = problem.fix(named(title), named(summary), *rated);
        }
        return problem;
    }
    let message = line.map(message);
    let title = message.as_deref().and_then(readable).map_or_else(
        || match logs.verdict {
            crate::finding::LogVerdict::New => format!("{who} logs errors that are new"),
            crate::finding::LogVerdict::Spike => {
                let ratio =
                    crate::problem::words::number((logs.current / logs.baseline.max(1.0)).floor());
                format!("{who} logs {ratio} times more errors than before")
            },
        },
        |message| format!("{who} logs “{message}”"),
    );
    let mut problem = crate::problem::Problem::new(
        crate::problem::Kind::LogErrors,
        &who,
        title,
        volume.replacen("It logged", &format!("{who} logged"), 1),
        match logs.verdict {
            crate::finding::LogVerdict::New => {
                format!("{who} fails at something that worked before.")
            },
            crate::finding::LogVerdict::Spike => {
                format!("{who} fails at something much more often than before.")
            },
        },
    )
    .look(look)
    .worked(worked);
    if let Some(message) = message {
        problem = problem.said(format!("The most frequent one says “{}”.", quote(&message)));
    }
    match logs.verdict {
        crate::finding::LogVerdict::New => {
            problem.cause("A deploy, a setting or something that it depends on changed since then.")
        },
        crate::finding::LogVerdict::Spike => {
            problem.cause("Something that it depends on fails, or it has much more to do.")
        },
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_message_is_taken_out_of_the_line() {
        for (line, wanted) in [
            (
                "level=error ts=<num>T<num>Z caller=manager.go:<num> component=distributor \
                 msg=\"write failed\" err=\"entry too far behind, oldest is <num>\"",
                "entry too far behind, oldest is <num>",
            ),
            (
                "ERR error=\"Incoming request ended abruptly: context canceled\" connIndex=<num>",
                "Incoming request ended abruptly: context canceled",
            ),
            (
                "{\"level\":\"error\",\"message\":\"the pool is \\\"empty\\\" now\"}",
                "the pool is \\\"empty\\\" now",
            ),
            ("ERROR payment provider answered nothing", "payment provider answered nothing"),
            ("level=error stderr=\"exit 1\" err=\"the disk is full\"", "the disk is full"),
            ("level=error status=<num>", ""),
        ] {
            let wanted = wanted.replace("\\\"", "\"");
            assert_eq!(super::message(line), wanted, "{line}");
        }
    }

    #[test]
    fn only_a_whole_clean_clause_goes_into_a_title() {
        let readable = |message| super::readable(message);
        assert_eq!(
            readable("payment provider answered nothing: status <num>").as_deref(),
            Some("payment provider answered nothing")
        );
        assert_eq!(
            readable("payment provider answered nothing status=<num> id=<num>").as_deref(),
            Some("payment provider answered nothing")
        );
        assert_eq!(readable("failed"), None);
        assert_eq!(readable("job <num> failed again"), None);
        assert_eq!(readable("a message that goes on for much longer than a title can"), None);
        assert_eq!(super::quote("job <num> <hex> failed after <num>ms"), "job … failed after …");
    }

    #[test]
    fn every_known_error_has_a_real_choice() {
        for known in super::KNOWN {
            assert!(known.fixes.len() >= 2, "{}", known.title);
            for mark in known.marks {
                assert_eq!(*mark, mark.to_lowercase());
            }
        }
    }
}
