fn backup(who: &str) -> crate::problem::Problem {
    crate::problem::Problem::new(
        crate::problem::Kind::Backup,
        who,
        format!("The backup of {who} failed or is late"),
        format!("The last backup of {who} didn't finish in time."),
        "If a disk fails now, everything since the last good backup is lost.",
    )
    .cause("The disk or the bucket is full, or its key has expired.")
    .look("the log of the last backup run.")
    .worked("The next backup finishes, and a test restore reads it.")
    .fix(
        "Renew the key of the backup and run it again",
        "Do it if the log says that the login or the key was refused. Run it by hand once, and \
         don't wait for the next planned run.",
        crate::problem::rated::QUICK,
    )
    .fix(
        "Free space where the backups go",
        "Do it if the log says that the disk or bucket is full. Delete the oldest backups that \
         you don't have to keep.",
        crate::problem::rated::BOLD,
    )
}

fn down(who: &str) -> crate::problem::Problem {
    crate::problem::Problem::new(
        crate::problem::Kind::Down,
        who,
        format!("{who} is down"),
        format!("{who} doesn't answer."),
        format!("Nobody can use {who}, and what depends on it fails too."),
    )
    .cause("It crashed, its machine is off or the network between them is broken.")
    .look(format!("whether {who} runs, and the last lines that it logged."))
    .worked(format!("{who} answers for an hour without a break."))
    .fix(
        format!("Start {who} again"),
        "Look at its last log lines first, because a restart can hide the reason. If it stops \
         again, the cause is still there.",
        crate::problem::rated::QUICK,
    )
    .fix(
        format!("Roll back the last deploy of {who}"),
        "It is the faster way if it went down with a deploy. Look for the cause afterwards.",
        crate::problem::rated::QUICK,
    )
}

fn full_disk(who: &str) -> crate::problem::Problem {
    let problem = crate::problem::Problem::new(
        crate::problem::Kind::DiskFull,
        who,
        format!("The disk of {who} is almost full"),
        format!("The disk of {who} has little space left."),
        "When it is full, nothing more can be written to it.",
    )
    .cause("Images, build results, logs or backups pile up on it.");
    crate::problem::cluster::with_disk_fixes(problem, who)
}

const NAME_WORDS_MAX: usize = 8;

fn name_of(alert: &crate::finding::AlertEvidence) -> String {
    let name = crate::problem::words::spoken(&alert.alertname);
    if name.is_empty() {
        return crate::finding::UNNAMED_ALERT.to_owned();
    }
    let words: Vec<&str> = name.split_whitespace().collect();
    if words.len() <= NAME_WORDS_MAX {
        return name;
    }
    format!("{}…", words[..NAME_WORDS_MAX].join(" "))
}

fn who(finding: &crate::finding::Finding, alert: &crate::finding::AlertEvidence) -> Option<String> {
    let subject = finding.subject().as_str();
    let is_named = subject != crate::finding::UNKNOWN_SUBJECT && subject != alert.alertname;
    let label = |name: &str| {
        alert.labels.iter().find(|(label, _)| label == name).map(|(_, value)| value.as_str())
    };
    is_named
        .then_some(subject)
        .or_else(|| label("workload"))
        .or_else(|| label("pod"))
        .or_else(|| label("node"))
        .or_else(|| label("instance"))
        .map(crate::problem::words::short)
        .filter(|found| !found.is_empty())
}

fn shown(text: Option<&str>) -> Option<String> {
    let line = crate::finding::one_line(text?, crate::finding::EVIDENCE_TEXT_MAX_CHARS);
    (!line.is_empty())
        .then(|| crate::problem::words::sentence(&crate::problem::words::fitting(&line, 300)))
}

fn saying(problem: crate::problem::Problem, text: Option<String>) -> crate::problem::Problem {
    match text {
        Some(text) => problem.said(format!("Its text says: {text}")),
        None => problem,
    }
}

fn by_name(
    finding: &crate::finding::Finding,
    alert: &crate::finding::AlertEvidence,
    who: Option<&str>,
) -> crate::problem::Problem {
    let name = name_of(alert);
    let title = match who {
        Some(who) if !crate::problem::mentions(&name, who) => format!("{who}: {name}"),
        Some(_) | None => crate::problem::words::capital(&name),
    };
    let subject = who.unwrap_or_else(|| finding.subject().as_str());
    let problem = crate::problem::Problem::bare(
        crate::problem::Kind::Other,
        subject,
        title,
        format!("The alert “{name}” is firing."),
    )
    .look("the alert rule, for when it began to fire and what changed then.")
    .worked("The alert stops firing.");
    let description = shown(alert.description.as_deref());
    match shown(alert.summary.as_deref()) {
        Some(summary) => crate::problem::Problem { matters: Some(summary), ..problem },
        None => saying(problem, description),
    }
}

pub(super) fn by_symptom(who: &str, symptom: crate::grade::Symptom) -> crate::problem::Problem {
    match symptom {
        crate::grade::Symptom::Backup => backup(who),
        crate::grade::Symptom::CrashLoop => crate::problem::cluster::crash_loop(who, ""),
        crate::grade::Symptom::Restarts => {
            crate::problem::cluster::restarts(who, "again and again")
        },
        crate::grade::Symptom::PublicSiteDown => {
            crate::problem::service::site_down(who, "Visitors get an error")
        },
        crate::grade::Symptom::OutOfMemory => crate::problem::cluster::out_of_memory(who, ""),
        crate::grade::Symptom::ImagePull => crate::problem::cluster::image_pull(who),
        crate::grade::Symptom::CannotStart => crate::problem::cluster::stuck_creating(who, ""),
        crate::grade::Symptom::Storage => full_disk(who),
        crate::grade::Symptom::Down => down(who),
        crate::grade::Symptom::Unhealthy => {
            let wrong = format!("{who} reports that it isn't ready or healthy.");
            crate::problem::service::unhealthy(who, wrong)
        },
    }
}

pub(super) fn of(
    finding: &crate::finding::Finding,
    alert: &crate::finding::AlertEvidence,
) -> crate::problem::Problem {
    let who = who(finding, alert);
    let known = who
        .as_deref()
        .zip(crate::grade::symptom(finding))
        .map(|(who, symptom)| by_symptom(who, symptom));
    let Some(problem) = known else {
        return by_name(finding, alert, who.as_deref());
    };
    let text = shown(alert.summary.as_deref()).or_else(|| shown(alert.description.as_deref()));
    saying(problem, text)
}
