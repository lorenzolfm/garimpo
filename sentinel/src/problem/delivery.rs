const DEPLOY: &str = "deploy";

fn project(facts: &crate::problem::Facts<'_>) -> String {
    facts.label("project_slug").unwrap_or_else(|| facts.subject())
}

fn last_deploy(facts: &crate::problem::Facts<'_>) -> (String, String) {
    let project = project(facts);
    let last = match facts.label("check_name") {
        Some(check) if check != DEPLOY => format!("deploy step {check} of {project}"),
        Some(_) | None => format!("deploy of {project}"),
    };
    (project, last)
}

fn messages(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if !facts.asks(&["garimpo_outbox"]) {
        return None;
    }
    let address = facts.label("message_address")?.replace(['.', '_'], " ");
    let address = address.replace("github", "GitHub");
    let messages = crate::problem::words::count(facts.value, "message", "messages");
    let problem = crate::problem::Problem::new(
        crate::problem::Kind::MessagesLost,
        "garimpo",
        format!("garimpo gave up on {messages} about a {address}"),
        format!("garimpo couldn't deliver {messages} about a {address} and won't try again."),
        "What they said never arrives, such as the result of a check on a pull request.",
    )
    .cause("The other side refused them, or garimpo's access to it has expired.")
    .look("garimpo's error lines for these messages, which quote the answer.")
    .worked("New messages of this kind are delivered, and the count stops growing.")
    .fix(
        "Renew garimpo's access to the service that refused them",
        "Do it if the answer says that access is denied. An expired key or a permission that \
         somebody removed is the usual reason.",
        crate::problem::rated::QUICK,
    )
    .fix(
        "Fix the message that the other side refuses",
        "Do it if the answer says that the message is wrong. The change goes into garimpo's code \
         and needs a deploy.",
        crate::problem::rated::THOROUGH,
    );
    Some(problem)
}

fn jobs_stuck(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if !facts.asks(&["garimpo_jobs{", "job_state=\"queued\""]) {
        return None;
    }
    let project = project(facts);
    let jobs = crate::problem::words::count(facts.value, "job", "jobs");
    let (wait, them) = if facts.value.round() <= 1.0 { ("waits", "it") } else { ("wait", "them") };
    let window = facts.window().map_or_else(String::new, |window| format!(" for {window} or more"));
    let problem = crate::problem::Problem::new(
        crate::problem::Kind::JobsStuck,
        &project,
        format!("{jobs} of {project} {wait}, and no worker takes {them}"),
        format!("{jobs} of {project} {wait}{window} while no worker runs anything."),
        format!("Pull requests of {project} get no result, and nothing of it is deployed."),
    )
    .cause("No online worker has the system or the label that the job asks for.")
    .look("the page of the machines, for a worker that fits the job and is offline or held back.")
    .worked("The jobs start within a few minutes.")
    .fix(
        "Bring back the worker that fits these jobs",
        "The page of the machines says which one is offline or held back, and why. The jobs start \
         by themselves once it is online.",
        crate::problem::rated::QUICK,
    )
    .fix(
        "Let another worker take these jobs",
        "Give an online worker the label that the job asks for, or take the label out of the job. \
         It works only if that machine can build them.",
        crate::problem::rated::BOLD,
    );
    Some(problem)
}

fn no_worker(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if !facts.asks(&["garimpo_workers{", "worker_status=\"online\""]) {
        return None;
    }
    let window = facts.window().map_or_else(String::new, |window| format!(" for {window} or more"));
    let problem = crate::problem::Problem::new(
        crate::problem::Kind::NoWorker,
        "garimpo",
        "No worker is online, so garimpo runs no jobs",
        format!("garimpo has had no online worker{window}."),
        "Every check and every deploy of every project waits.",
    )
    .cause("The workers stopped, or they can't reach garimpo.")
    .look("the logs of the worker that is always on, for the first error after it went away.")
    .worked("A worker is online for an hour, and waiting jobs start.")
    .fix(
        "Start the worker that is always on again",
        "Its log says why it stopped. Waiting jobs start by themselves once it is online.",
        crate::problem::rated::QUICK,
    )
    .fix(
        "Fix the connection between the workers and garimpo",
        "Do it if the workers run but can't connect. Check the address, the certificate and the \
         token that they use.",
        crate::problem::rated::BOLD,
    );
    Some(problem)
}

fn jobs_lost(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if !facts.asks(&["garimpo_jobs_completed_total"]) {
        return None;
    }
    let project = project(facts);
    let jobs = crate::problem::words::count(facts.value, "job", "jobs");
    let window = facts.window().map_or_else(String::new, |window| format!(" in {window}"));
    let (title, wrong, cause) = match facts.label("job_state")?.as_str() {
        "worker_lost" => (
            format!("{jobs} of {project} lost the worker that ran them"),
            format!("{jobs} of {project} ended{window} because their worker went away."),
            "The worker restarted, ran out of memory or lost its connection.",
        ),
        "timed_out" => (
            format!("{jobs} of {project} ran into their time limit"),
            format!("{jobs} of {project} were stopped{window} because they took too long."),
            "Something in them hangs, or they have more work than before.",
        ),
        "crashed" => (
            format!("{jobs} of {project} crashed before they finished"),
            format!("{jobs} of {project} ended{window} without a result of their own."),
            "The process that runs the job stopped, usually for a lack of memory.",
        ),
        _ => return None,
    };
    let is_timeout = facts.label("job_state").as_deref() == Some("timed_out");
    let problem = crate::problem::Problem::new(
        crate::problem::Kind::JobsLost,
        &project,
        title,
        wrong,
        "Their work is thrown away, and somebody has to run them again.",
    )
    .cause(cause)
    .look("the last log lines of the newest of these jobs.")
    .worked("No job ends like this for a day.");
    let problem = if is_timeout {
        problem
            .fix(
                "Fix the step that hangs",
                "The log of the newest run stops where it waits. A test that waits for something \
                 that never happens is the usual reason.",
                crate::problem::rated::LASTING,
            )
            .fix(
                "Raise the time limit of the job",
                "It helps if the job does more work than before and still moves. It hides the \
                 problem if the job hangs.",
                crate::problem::rated::PARTIAL,
            )
    } else {
        problem
            .fix(
                "Give the worker more memory or a steadier connection",
                "The worker's own log at that time says which of the two it lacked. A planned \
                 restart needs no change.",
                crate::problem::rated::THOROUGH,
            )
            .fix(
                "Run fewer jobs at the same time on that worker",
                "It helps if the jobs together need more memory than the machine has. The queue \
                 gets longer.",
                crate::problem::rated::PARTIAL,
            )
    };
    Some(problem)
}

fn jobs_out_of_memory(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if !facts.asks(&["garimpo_jobs_out_of_memory_total"]) {
        return None;
    }
    let worker = facts.label("worker_name").unwrap_or_else(|| facts.subject());
    let jobs = crate::problem::words::count(facts.value, "job", "jobs");
    let window = facts.window().map_or_else(String::new, |window| format!(" in {window}"));
    let problem = crate::problem::Problem::new(
        crate::problem::Kind::OutOfMemory,
        &worker,
        format!("{jobs} ran out of memory on {worker}{window}"),
        format!("The builds of {jobs} needed more memory than {worker} had, so they all stopped."),
        "Every build that ran at that moment is lost and starts again from zero.",
    )
    .cause("One job needs more memory than garimpo expected from its earlier runs.")
    .look("which jobs ran together at that time, and how much memory each one used.")
    .worked(format!("No job runs out of memory on {worker} for a week."))
    .fix(
        "Reserve more memory for the job that needs the most",
        "garimpo then runs fewer jobs beside it. Take the highest use that its page shows, with \
         room to spare.",
        crate::problem::rated::QUICK,
    )
    .fix(
        "Split the job that needs the most memory",
        "Two smaller builds need less at the same time than one large one. It takes more work and \
         makes other builds faster too.",
        crate::problem::rated::THOROUGH,
    );
    Some(problem)
}

fn overrunning(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if !facts.asks(&["garimpo_job_running_duration_seconds", "garimpo_job_running_p95_seconds"]) {
        return None;
    }
    let project = project(facts);
    let check = facts.label("check_name")?;
    let ratio = crate::problem::words::number(facts.value);
    let problem = crate::problem::Problem::new(
        crate::problem::Kind::JobOverrunning,
        &project,
        format!("{check} of {project} takes {ratio} times longer than usual"),
        format!("A run of {check} in {project} has taken {ratio} times its usual longest time."),
        "It holds a worker that other jobs wait for.",
    )
    .cause("It hangs, or it builds something that is usually cached.")
    .look("the last log lines of the run, and whether new ones still arrive.")
    .worked(format!("The next run of {check} takes its usual time."))
    .fix(
        "Cancel the run if its log stands still",
        "That frees the worker at once. Run it again to see if it hangs at the same place.",
        crate::problem::rated::QUICK,
    )
    .fix(
        "Restore the cache that the run usually has",
        "Do it if the log still moves and builds things that earlier runs downloaded. Something \
         changed what the build depends on.",
        crate::problem::rated::STEADY,
    );
    Some(problem)
}

fn queue(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if !facts.asks(&["garimpo_job_queued_oldest_seconds"]) {
        return None;
    }
    let project = project(facts);
    let (long, limit) =
        (crate::problem::words::lasting(facts.value), crate::problem::words::lasting(facts.limit));
    if facts.asks(&["job_lane=\"deploy\""]) {
        let problem = crate::problem::Problem::new(
            crate::problem::Kind::DeployWaiting,
            &project,
            format!("A deploy of {project} has waited {long} in line"),
            format!(
                "A deploy of {project} has waited {long} behind other deploys, and the limit is \
                 {limit}."
            ),
            format!("What was merged in {project} isn't live yet."),
        )
        .cause("Deploys run one at a time, and the one that runs now is slow.")
        .look("the deploy that runs right now, and the step in its log that takes the time.")
        .worked(format!("Deploys wait less than {limit} for a week."))
        .fix(
            "Shorten the deploy that everyone waits for",
            "It probably builds something that an earlier job should have built and cached. Move \
             that build into a check, so that the deploy only downloads it.",
            crate::problem::rated::LASTING,
        )
        .fix(
            "Add a second worker for deploys",
            "Two projects can then deploy at the same time. It needs a machine that may hold the \
             secrets of the deploys.",
            crate::problem::rated::THOROUGH,
        );
        return Some(problem);
    }
    let problem = crate::problem::Problem::new(
        crate::problem::Kind::QueueWait,
        &project,
        format!("A job of {project} has waited {long} for a worker"),
        format!("The oldest job of {project} has waited {long}, and the limit is {limit}."),
        format!("Pull requests of {project} get their result late."),
    )
    .cause("The workers that fit the job are offline, held back or busy.")
    .look("the page of the machines, for the workers that fit this job.")
    .worked(format!("Jobs wait less than {limit} for a day."))
    .fix(
        "Bring back the worker that fits the job",
        "A job that asks for a label or a system that only one machine has waits for that \
         machine. The page of the machines says why it takes no jobs.",
        crate::problem::rated::QUICK,
    )
    .fix(
        "Give the workers more slots or add a machine",
        "It helps if every worker that fits is busy all day. More slots on the same machine make \
         each job slower.",
        crate::problem::rated::THOROUGH,
    );
    Some(problem)
}

fn deploy_slow(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if !facts.asks(&["garimpo_deploy_last_duration_seconds", "/ 60"]) {
        return None;
    }
    let (project, last) = last_deploy(facts);
    let (took, limit) =
        (crate::problem::words::lasting(facts.value), crate::problem::words::lasting(facts.limit));
    let problem = crate::problem::Problem::new(
        crate::problem::Kind::DeploySlow,
        &project,
        format!("The last {last} took {took}"),
        format!("The last {last} took {took}, and the limit is {limit}."),
        "Deploys run one at a time, so the deploys of other projects wait meanwhile.",
    )
    .cause("It builds or downloads something that an earlier job should have cached.")
    .look("the step in the log of the last deploy that takes the time.")
    .worked(format!("The next deploys of {project} take less than {limit}."))
    .fix(
        "Build in an earlier job what the deploy builds",
        "The log of the deploy names what it builds. A check that builds the same thing first \
         leaves it in the cache, and the deploy only downloads it.",
        crate::problem::rated::LASTING,
    )
    .fix(
        "Skip the parts of the deploy that didn't change",
        "Compare the inputs of each image or service with the last deploy. What is the same \
         doesn't have to be built or started again.",
        crate::problem::rated::EVEN,
    );
    Some(problem)
}

fn deploy_failed(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if !facts.asks(&["garimpo_deploy_last_failed"]) {
        return None;
    }
    let (project, last) = last_deploy(facts);
    let problem = crate::problem::Problem::new(
        crate::problem::Kind::DeployFailed,
        &project,
        format!("The last {last} failed"),
        format!("The last {last} from the main branch failed."),
        format!("What was merged in {project} isn't live."),
    )
    .cause("The commit doesn't deploy, or the network failed at that moment.")
    .look("the end of the log of that deploy.")
    .worked(format!("The next deploy of {project} succeeds."))
    .fix(
        "Fix or revert the commit that doesn't deploy",
        "The end of the log names the error. Revert the commit if the fix takes longer than the \
         other changes can wait.",
        crate::problem::rated::QUICK,
    )
    .fix(
        "Run the deploy again",
        "It is enough if the log ends with a network failure or a timeout. If it fails at the \
         same place again, the commit is the cause.",
        crate::problem::rated::PARTIAL,
    );
    Some(problem)
}

fn network(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if !facts.asks(&["garimpo_job_network_failures"]) {
        return None;
    }
    let jobs = crate::problem::words::count(facts.value, "CI job", "CI jobs");
    let problem = crate::problem::Problem::new(
        crate::problem::Kind::NetworkFailures,
        "garimpo",
        format!("{jobs} failed on the network in a day"),
        format!("{jobs} failed in the last day because a download or a call didn't get through."),
        "The code is fine, but somebody has to run these jobs again.",
    )
    .cause("One host fails or is slow: a registry, a cache or GitHub.")
    .look("the host that the failed jobs have in common.")
    .worked("Fewer jobs than the limit fail on the network for a week.")
    .fix(
        "Retry the step that calls the failing host",
        "Timeouts and errors of the other side usually pass with a second try. Retry only the \
         call and not the whole job.",
        crate::problem::rated::QUICK,
    )
    .fix(
        "Serve the download from a cache of your own",
        "It helps if the same host fails again and again. The jobs then don't depend on it.",
        crate::problem::rated::LASTING,
    );
    Some(problem)
}

fn schedule(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if !facts.asks(&["garimpo_schedule_failing_slots"]) {
        return None;
    }
    let project = project(facts);
    let what = match facts.label("job_kind")?.as_str() {
        "fuzz" => "fuzzing",
        "mutation" | "mutants" => "mutation",
        _ => "scheduled",
    };
    let is_one = facts.value.round() <= 1.0;
    let title = if is_one {
        format!("The last {what} run of {project} failed or didn't start")
    } else {
        let runs = crate::problem::words::number(facts.value.round());
        format!("The last {runs} {what} runs of {project} failed")
    };
    let wrong = if is_one {
        format!("The last {what} run that {project} had planned failed or didn't start.")
    } else {
        let runs = crate::problem::words::number(facts.value.round());
        format!("The last {runs} {what} runs that {project} had planned failed or didn't start.")
    };
    let problem = crate::problem::Problem::new(
        crate::problem::Kind::ScheduleFailing,
        &project,
        title,
        wrong,
        format!("Nobody looks for new bugs in {project} until these runs work again."),
    )
    .cause("The worker went away, the time ran out or the image is missing.")
    .look("the end of the newest of these runs on the page of the schedules.")
    .worked("The next planned run ends with a result.")
    .fix(
        "Bring back the worker or the image that the runs need",
        "The log of the newest run ends with the reason: a lost worker, a timeout or a missing \
         image. The runs before it usually ended the same way.",
        crate::problem::rated::LASTING,
    )
    .fix(
        "Move the runs to a time when a worker is free",
        "It helps if a run never started. No worker was online or free in its window then.",
        crate::problem::rated::PARTIAL,
    );
    Some(problem)
}

fn worker_away(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if !facts.asks(&["garimpo_worker_unavailable_seconds"]) {
        return None;
    }
    let worker = facts.label("worker_name")?;
    let long = crate::problem::words::lasting(facts.value);
    if facts.asks(&["worker_status=\"offline\""]) {
        let problem = crate::problem::Problem::new(
            crate::problem::Kind::WorkerOffline,
            &worker,
            format!("Worker {worker} has been offline for {long}"),
            format!("garimpo hasn't heard from the worker {worker} for {long}."),
            "Jobs that only this machine can run wait, and the others have more to do.",
        )
        .cause("The machine is off, its worker stopped or it can't reach garimpo.")
        .look(format!("whether {worker} is on, and the last log lines of its worker."))
        .worked(format!("{worker} is online for a day."))
        .fix(
            format!("Start the worker on {worker} again"),
            "Its log says why it stopped. Jobs that wait for it start by themselves.",
            crate::problem::rated::QUICK,
        )
        .fix(
            format!("Remove {worker} if the machine is gone"),
            "garimpo then stops waiting for it. Jobs that only it could run need another worker \
             first.",
            crate::problem::rated::NARROW,
        );
        return Some(problem);
    }
    let gate = facts.label("worker_gate")?;
    let what = match gate.as_str() {
        "disk" => "disk space",
        "memory" => "memory",
        _ => return None,
    };
    let problem = crate::problem::Problem::new(
        crate::problem::Kind::WorkerHeldBack,
        &worker,
        format!("Worker {worker} takes no jobs for lack of {what}"),
        format!("The worker {worker} has taken no jobs for {long}, because it is short of {what}."),
        "Jobs that only this machine can run wait, and the others have more to do.",
    )
    .cause(format!("Something on {worker} used up its {what}."))
    .look(format!("what uses the {what} of {worker}."))
    .worked(format!("{worker} takes jobs for a day."))
    .fix(
        format!("Free {what} on {worker}"),
        "Old build results and images are the usual cause of a full disk, and a forgotten program \
         that of full memory. The worker takes jobs again by itself.",
        crate::problem::rated::QUICK,
    )
    .fix(
        "Lower how much the worker must keep free",
        "It helps if the machine has enough for a job and the limit is too careful. A job can \
         then fill the machine up.",
        crate::problem::rated::NARROW,
    );
    Some(problem)
}

fn worker_behind(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if !facts.asks(&["garimpo_worker_build_behind_seconds", "/ 86400"]) {
        return None;
    }
    let worker = facts.label("worker_name")?;
    let long = crate::problem::words::lasting(facts.value * 24.0 * 60.0);
    let problem = crate::problem::Problem::new(
        crate::problem::Kind::WorkerBehind,
        &worker,
        format!("Worker {worker} has run an old version for {long}"),
        format!("Another worker got a newer version of garimpo {long} ago, and {worker} didn't."),
        "Fixes are missing there, so the same job can end differently on two machines.",
    )
    .cause("Nobody updated the machine after the last release.")
    .look(format!("the version that {worker} runs, on the page of the machines."))
    .worked(format!("{worker} runs the same version as the other workers."))
    .fix(
        format!("Update garimpo on {worker}"),
        "Move its pinned version to the newest one and switch the machine to it. Jobs that run \
         there finish first.",
        crate::problem::rated::QUICK,
    )
    .fix(
        format!("Update {worker} by itself from now on"),
        "Let a schedule or a pull request move the pinned version. It saves the next reminder.",
        crate::problem::rated::EVEN,
    );
    Some(problem)
}

pub(super) fn of(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    let rules = [
        messages,
        jobs_stuck,
        no_worker,
        jobs_lost,
        jobs_out_of_memory,
        overrunning,
        queue,
        deploy_slow,
        deploy_failed,
        network,
        schedule,
        worker_away,
        worker_behind,
    ];
    rules.into_iter().find_map(|rule| rule(facts))
}
