pub(super) fn unhealthy(who: &str, wrong: String) -> crate::problem::Problem {
    crate::problem::Problem::new(
        crate::problem::Kind::Unhealthy,
        who,
        format!("{who} isn't healthy"),
        wrong,
        format!("{who} may answer slowly, with errors or not at all."),
    )
    .cause("One of its pods doesn't start, or something that it needs is missing.")
    .look(format!("the part of {who} that is degraded or missing, and the events of its pods."))
    .worked(format!("{who} is reported as healthy for a day."))
    .fix(
        format!("Fix the part of {who} that is degraded"),
        "Its status names the resource and why it isn't ready. The logs of its pods usually say \
         the rest.",
        crate::problem::rated::THOROUGH,
    )
    .fix(
        format!("Roll back the last change of {who}"),
        "It is the faster way if it was healthy before the last sync. Look for the reason \
         afterwards.",
        crate::problem::rated::QUICK,
    )
}

fn application(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if !facts.asks(&["argocd_app_info"]) {
        return None;
    }
    let who = facts.label("name").unwrap_or_else(|| facts.subject());
    let long = facts.window().map_or_else(String::new, |window| format!(" for {window} or more"));
    if facts.asks(&["health_status"]) {
        let wrong = format!("Argo CD has reported that {who} is degraded or missing{long}.");
        return Some(unhealthy(&who, wrong));
    }
    if !facts.asks(&["sync_status"]) {
        return None;
    }
    let problem = crate::problem::Problem::new(
        crate::problem::Kind::OutOfSync,
        &who,
        format!("{who} doesn't run what its repository says"),
        format!("Argo CD couldn't apply the repository's version of {who}{long}."),
        format!("The old version of {who} keeps running, and later changes don't go live either."),
    )
    .cause("A manifest is invalid, or a step that runs before the sync failed.")
    .look("the last sync error, which names the resource that didn't apply.")
    .worked(format!("Argo CD reports {who} as synced."))
    .fix(
        "Fix the resource that doesn't apply",
        "The last sync error names it and says why. The next sync applies the rest by itself.",
        crate::problem::rated::QUICK,
    )
    .fix(
        "Revert the change that doesn't apply",
        "It lets later changes go live again. Do it if the fix takes longer than the others can \
         wait.",
        crate::problem::rated::PARTIAL,
    );
    Some(problem)
}

fn connections(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if !facts.asks(&["pg_stat_database_numbackends"]) {
        return None;
    }
    let used = crate::problem::words::percent(facts.value);
    let problem = crate::problem::Problem::new(
        crate::problem::Kind::DatabaseConnections,
        "Postgres",
        format!("Postgres has {used} of its connections in use"),
        format!(
            "The shared Postgres has {used} of its connections in use, and {} is the limit.",
            crate::problem::words::percent(facts.limit)
        ),
        "When none is left, every app that shares this database gets errors.",
    )
    .cause("One app opens more connections than it needs, or doesn't give them back.")
    .look("which app holds the most connections, and whether they are idle.")
    .worked("The share of connections in use stays below the limit for a day.")
    .fix(
        "Lower the connection pool of the app that holds the most",
        "Most of its connections are usually idle. A smaller pool frees them for the others \
         without a restart of the database.",
        crate::problem::rated::QUICK,
    )
    .fix(
        "Restart the app that doesn't give its connections back",
        "It frees them at once. They pile up again until the leak in the app is fixed.",
        crate::problem::rated::PARTIAL,
    )
    .fix(
        "Raise the connection limit of Postgres",
        "Each connection costs memory, and the change needs a restart of the database. Do it only \
         if every app needs what it holds.",
        crate::problem::rated::RISKY,
    );
    Some(problem)
}

fn growth(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if !facts.asks(&["pg_database_size_bytes", "delta(", "1024 ^ 3"]) {
        return None;
    }
    let who = facts.label("datname").unwrap_or_else(|| facts.subject());
    let grown = format!("{} GiB", crate::problem::words::number(facts.value));
    let window = facts.window().unwrap_or_else(|| "a short time".to_owned());
    let problem = crate::problem::Problem::new(
        crate::problem::Kind::DatabaseGrowth,
        &who,
        format!("Database {who} grew by {grown} in {window}"),
        format!("The database {who} grew by {grown} in {window}, which is far more than usual."),
        "A disk that fills up stops every database on it.",
    )
    .cause("One table keeps rows that should be deleted, or something writes in a loop.")
    .look(format!("the largest tables of {who}."))
    .worked(format!("{who} grows by less than the limit for a week."))
    .fix(
        "Delete old rows of the table that grew",
        "Give it a retention period and delete in small batches. Postgres then uses the space \
         again for new rows.",
        crate::problem::rated::THOROUGH,
    )
    .fix(
        "Roll back the change that writes too much",
        "Compare the growth with the last deploy. If one job or endpoint writes in a loop, fix or \
         roll back that change.",
        crate::problem::rated::BOLD,
    );
    Some(problem)
}

pub(super) fn conflicts(who: &str, how_many: &str, window: &str) -> crate::problem::Problem {
    crate::problem::Problem::new(
        crate::problem::Kind::DatabaseConflicts,
        who,
        format!("{who} lost {how_many} to database conflicts"),
        format!("{who} gave up on {how_many}{window} because another one held the same rows."),
        "The person or program that asked got an error instead of an answer.",
    )
    .cause("Two transactions change the same rows at the same time.")
    .look("the first of these log lines, which names the statement.")
    .worked(format!("{who} logs none of these errors for a day."))
    .fix(
        format!("Retry the whole transaction in {who}"),
        "A second try usually works, and nobody sees the error. Retry the transaction from its \
         start, not only its last statement.",
        crate::problem::rated::QUICK,
    )
    .fix(
        "Make the transaction that holds the rows shorter",
        "Move slow work, such as calls to other services, out of it. It also shortens the wait of \
         everyone else.",
        crate::problem::rated::THOROUGH,
    )
}

fn request_errors(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if !facts.asks(&["http_server_request_duration_seconds_count", "100 *", "5.."]) {
        return None;
    }
    let who = facts.label("service").unwrap_or_else(|| facts.subject());
    let share = crate::problem::words::percent(facts.value);
    let window = facts.window().map_or_else(String::new, |window| format!(" in {window}"));
    let problem = crate::problem::Problem::new(
        crate::problem::Kind::RequestErrors,
        &who,
        format!("{who} answers {share} of its requests with an error"),
        format!("{who} failed {share} of its requests{window} because of an error of its own."),
        format!("People who use {who} see an error page or lose what they sent."),
    )
    .cause("One route or something that it depends on fails.")
    .look("which route fails most often, and its log lines at that time.")
    .worked(format!(
        "{who} fails less than {} of its requests.",
        crate::problem::words::percent(facts.limit)
    ))
    .fix(
        "Fix the route that fails most often",
        "Group the errors by route. One route usually makes most of them, and its log lines name \
         the cause.",
        crate::problem::rated::THOROUGH,
    )
    .fix(
        format!("Roll back the last deploy of {who}"),
        "It is the faster way if the errors began with a deploy. Look for the cause afterwards.",
        crate::problem::rated::QUICK,
    );
    Some(problem)
}

pub(super) fn site_down(who: &str, how_many: &str) -> crate::problem::Problem {
    crate::problem::Problem::new(
        crate::problem::Kind::SiteDown,
        who,
        format!("The public site of {who} can't be reached"),
        format!("{how_many} because {who} doesn't answer behind its public address."),
        format!("Nobody outside can use {who} right now."),
    )
    .cause(format!("No pod of {who} is ready, or it listens on another port."))
    .look(format!("whether a pod of {who} is ready behind its service."))
    .worked(format!("The public address of {who} answers for an hour without an error."))
    .fix(
        format!("Bring a pod of {who} back"),
        "If no pod is ready, its last log lines and events say why. The site is back as soon as \
         one is ready.",
        crate::problem::rated::QUICK,
    )
    .fix(
        format!("Roll back the last deploy of {who}"),
        "It is the faster way if the site went down with a deploy. Look for the cause afterwards.",
        crate::problem::rated::QUICK,
    )
}

fn tunnel_errors(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if !facts.asks(&["cloudflared_tunnel_response_by_code"]) {
        return None;
    }
    let requests = crate::problem::words::count(facts.value, "request", "requests");
    let window = facts.window().map_or_else(String::new, |window| format!(" in {window}"));
    let problem = crate::problem::Problem::new(
        crate::problem::Kind::RequestErrors,
        "the public sites",
        format!("The public sites answered {requests} with an error"),
        format!("Visitors got an error for {requests}{window}, across all public sites."),
        "Someone outside sees an error page, and the tunnel doesn't say on which site.",
    )
    .look(
        "the apps that report errors of their own at the same time, and then at the log of the \
         tunnel. It counts all sites together, so it can't name the one that fails.",
    );
    Some(problem)
}

pub(super) fn of(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if facts.asks(&["could not serialize access"]) {
        let who = facts.label("service_name").unwrap_or_else(|| facts.subject());
        let requests = crate::problem::words::count(facts.value, "request", "requests");
        let window = facts.window().map_or_else(String::new, |window| format!(" in {window}"));
        return Some(conflicts(&who, &requests, &window));
    }
    if facts.asks(&["Unable to reach the origin service"]) {
        let who = facts.label("origin").unwrap_or_else(|| facts.subject());
        let window = facts.window().map_or_else(String::new, |window| format!(" in {window}"));
        let requests = crate::problem::words::count(facts.value, "request", "requests");
        return Some(site_down(&who, &format!("{requests} failed{window}")));
    }
    application(facts)
        .or_else(|| connections(facts))
        .or_else(|| growth(facts))
        .or_else(|| request_errors(facts))
        .or_else(|| tunnel_errors(facts))
}

fn milliseconds(value: f64) -> String {
    if value >= 1_000.0 {
        crate::problem::words::count_exact(value / 1_000.0, "second", "seconds")
    } else {
        crate::problem::words::count(value, "millisecond", "milliseconds")
    }
}

pub(super) fn traces(
    finding: &crate::finding::Finding,
    traces: &crate::finding::TraceEvidence,
) -> crate::problem::Problem {
    let who = crate::problem::words::short(
        traces.service.as_deref().unwrap_or(finding.subject().as_str()),
    );
    let step = traces.span_name.as_deref().map(crate::problem::words::short);
    let what = step.as_ref().map_or_else(|| who.clone(), |step| format!("{step} in {who}"));
    let looked_at = traces.sample_count.map_or_else(String::new, |count| {
        format!(
            " Sentinel looked at {}.",
            crate::problem::words::count(f64::from(count), "request", "requests")
        )
    });
    let window = crate::problem::words::lasting(f64::from(traces.window_seconds) / 60.0);
    let wrong = traces.p95_ms.map_or_else(
        || {
            format!(
                "The last value for {what} was {} in {window}, and the limit is {}.{looked_at}",
                crate::problem::words::number(traces.value),
                crate::problem::words::number(traces.threshold),
            )
        },
        |p95| {
            format!(
                "One in twenty runs of {what} took {} or longer in the last {window}.{looked_at}",
                milliseconds(p95)
            )
        },
    );
    crate::problem::Problem::new(
        crate::problem::Kind::SlowRequests,
        &who,
        format!("{what} is slow or fails"),
        wrong,
        format!("Everyone who waits for {who} waits longer."),
    )
    .cause("A deploy made it slower, or something that it calls answers slowly.")
    .look("the slowest trace, and the step in it that takes the time.")
    .worked(format!("{what} stays below the limit for a day."))
    .fix(
        "Speed up the step that takes the time",
        "The slowest trace shows it. A missing index, a query in a loop and a slow call to \
         another service are the usual ones.",
        crate::problem::rated::THOROUGH,
    )
    .fix(
        format!("Roll back the last deploy of {who}"),
        "It is the faster way if it got slow with a deploy. Compare the time of the first slow \
         trace with the deploy.",
        crate::problem::rated::QUICK,
    )
}
