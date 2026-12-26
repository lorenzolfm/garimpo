const SYSTEM_DISK: &str = "/";

pub(super) fn crash_loop(who: &str, how: &str) -> crate::problem::Problem {
    crate::problem::Problem::new(
        crate::problem::Kind::Restarting,
        who,
        format!("{who} is stuck restarting"),
        format!("{who} starts, stops with an error and is started again, over and over{how}."),
        format!("Nobody can use {who} while it restarts, and what depends on it fails too."),
    )
    .cause("It usually starts with a deploy, a changed setting or a dependency that went away.")
    .look(format!("the last lines that {who} logged before it stopped."))
    .worked(format!("{who} keeps running for an hour without a restart."))
    .fix(
        format!("Roll back the last deploy of {who}"),
        "It brings the last working version back in minutes. Do it if the restarts began with a \
         deploy, and look for the error afterwards.",
        crate::problem::rated::QUICK,
    )
    .fix(
        format!("Correct the setting or the code that stops {who}"),
        "The previous container's log ends with the reason. A missing setting, a database that \
         doesn't answer and a bug in the new version are the usual ones.",
        crate::problem::rated::THOROUGH,
    )
    .fix(
        format!("Raise the memory limit of {who}"),
        "It helps only if the container's last state says that it ran out of memory. The node \
         needs that much memory free.",
        crate::problem::rated::PARTIAL,
    )
}

pub(super) fn image_pull(who: &str) -> crate::problem::Problem {
    crate::problem::Problem::new(
        crate::problem::Kind::ImagePull,
        who,
        format!("{who} can't download its image"),
        format!("The new pod of {who} can't download its container image, so it never starts."),
        format!("The new version isn't live, and {who} goes down if its old pod stops."),
    )
    .cause("The tag doesn't exist, or the registry refuses the download.")
    .look("the events of the pod, which quote the registry's answer.")
    .worked(format!("The new pod of {who} runs and reports that it is ready."))
    .fix(
        "Publish the missing image or correct its tag",
        "The pod's events name the image that it asked for. If the registry doesn't have it, \
         publish it, or pin a tag that exists.",
        crate::problem::rated::QUICK,
    )
    .fix(
        "Renew the secret that opens the registry",
        "It helps if the registry answers that access is denied. The secret has expired, or this \
         namespace doesn't have it.",
        crate::problem::rated::QUICK,
    )
}

fn missing_setting(who: &str) -> crate::problem::Problem {
    crate::problem::Problem::new(
        crate::problem::Kind::MissingSetting,
        who,
        format!("{who} can't start because a secret or setting is missing"),
        format!("The pod of {who} points to a secret or setting that isn't there."),
        format!("The new version isn't live, and {who} goes down if its old pod stops."),
    )
    .cause("The deploy names a secret or a key that nobody created in this namespace.")
    .look("the events of the pod, which name the missing secret or key.")
    .worked(format!("The new pod of {who} runs and reports that it is ready."))
    .fix(
        format!("Create the secret or setting that {who} needs"),
        "The pod's events name it. The pod starts by itself as soon as it exists.",
        crate::problem::rated::QUICK,
    )
    .fix(
        format!("Roll back the last deploy of {who}"),
        "It removes the new reference and brings the last working version back. Do it if the \
         value takes a while to get.",
        crate::problem::rated::QUICK,
    )
}

pub(super) fn stuck_creating(who: &str, minutes: &str) -> crate::problem::Problem {
    let is_runner = crate::problem::is_runner_job(who);
    let (title, matters) = if is_runner {
        (
            format!("Runner job {who} is stuck in ContainerCreating"),
            "The CI job that asked for this runner waits until it times out.".to_owned(),
        )
    } else {
        (
            format!("{who} is stuck before its container starts"),
            format!("The new version isn't live, and {who} is down if no old pod runs."),
        )
    };
    let wrong = format!("The pod of {who} has a node, but its container didn't start{minutes}.");
    let again = if is_runner {
        "It frees the slot, and the job gets a new runner. If that one gets stuck as well, the \
         cause is still there."
    } else {
        "It helps if the volume or image is ready again and the pod didn't notice. If the new pod \
         gets stuck as well, the cause is still there."
    };
    crate::problem::Problem::new(crate::problem::Kind::StuckCreating, who, title, wrong, matters)
        .cause("It waits for a volume, a secret, an address or a large image.")
        .look("the events of the pod, which name what it waits for.")
        .worked("New pods start within two minutes.")
        .fix(
            "Fix the volume, secret or network that the pod waits for",
            "The pod's events say which one it is. A volume that another node still holds is the \
             usual reason.",
            crate::problem::rated::LASTING,
        )
        .fix("Delete the stuck pod so that a new one starts", again, crate::problem::rated::PARTIAL)
}

fn waiting(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if !facts.asks(&["kube_pod_container_status_waiting_reason"]) {
        return None;
    }
    let who = facts.workload();
    let minutes = format!(" for {}", crate::problem::words::lasting(facts.value));
    Some(match facts.label("reason")?.as_str() {
        "CrashLoopBackOff" => crash_loop(&who, ""),
        "ImagePullBackOff" | "ErrImagePull" | "InvalidImageName" => image_pull(&who),
        "CreateContainerConfigError" | "CreateContainerError" => missing_setting(&who),
        "ContainerCreating" => stuck_creating(&who, &minutes),
        _ => return None,
    })
}

pub(super) fn restarts(who: &str, how_often: &str) -> crate::problem::Problem {
    crate::problem::Problem::new(
        crate::problem::Kind::Restarting,
        who,
        format!("{who} restarted {how_often}"),
        format!("{who} stopped and was started again {how_often}."),
        format!("Each restart drops the requests and the work that {who} had in progress."),
    )
    .cause("It crashed, ran out of memory or failed its health check.")
    .look("the last state of the container, which says if it crashed or ran out of memory.")
    .worked(format!("{who} runs for a day without a restart."))
    .fix(
        format!("Correct the setting or the code that stops {who}"),
        "The previous container's log ends with the reason. Its last state tells a crash from a \
         lack of memory.",
        crate::problem::rated::THOROUGH,
    )
    .fix(
        format!("Roll back the last deploy of {who}"),
        "It is the faster way if the restarts began with a deploy. The old version runs while \
         someone looks for the error.",
        crate::problem::rated::QUICK,
    )
    .fix(
        format!("Raise the memory limit of {who}"),
        "It helps only if the last state says that it ran out of memory. The node needs that much \
         memory free.",
        crate::problem::rated::PARTIAL,
    )
}

fn after_a_machine(
    problem: crate::problem::Problem,
    restarts: &crate::restarts::Restarts,
) -> crate::problem::Problem {
    let restarted = crate::restarts::restarted(&restarts.machines, "machines");
    if restarts.goes_on() {
        let who = problem.who.clone();
        return problem.cause(format!(
            "It began just after {restarted}, and something has stopped {who} again since then."
        ));
    }
    let machines = crate::restarts::names(&restarts.machines, "the machines");
    problem.cause(format!("It began just after {restarted}.")).passing(format!(
        "why {machines} restarted, if nobody planned it. This leaves the list by itself after {} \
         healthy minutes.",
        crate::restarts::SETTLED_AFTER.whole_minutes()
    ))
}

fn after_a_service(
    problem: crate::problem::Problem,
    service: &crate::restarts::Moment,
) -> crate::problem::Problem {
    let (who, name) = (problem.who.clone(), &service.name);
    let at = crate::problem::words::moment(service.at);
    crate::problem::Problem { fixes: Vec::new(), ..problem }
        .cause(format!("It began after {name}, which {who} uses, restarted at {at}."))
        .look(format!("why {name} restarted. Its last state and the events of its pod say it."))
        .fix(
            format!("Let {who} retry its connection to {name}"),
            format!(
                "A short outage of {name} then no longer stops {who}. The lines that it logged \
                 before it stopped show the call that gave up."
            ),
            crate::problem::rated::LASTING,
        )
        .fix(
            format!("Start {who} only when {name} is ready"),
            format!(
                "An init container that waits for {name} avoids the restarts after an outage. \
                 It doesn't help if {who} loses the connection later."
            ),
            crate::problem::rated::PARTIAL,
        )
}

fn with_origin(
    facts: &crate::problem::Facts<'_>,
    problem: crate::problem::Problem,
) -> crate::problem::Problem {
    let Some(restarts) = facts.restarts else {
        return problem;
    };
    if !restarts.machines.is_empty() {
        return after_a_machine(problem, restarts);
    }
    match restarts.shared.iter().find(|service| service.at < restarts.first_at) {
        Some(service) => after_a_service(problem, service),
        None => problem,
    }
}

pub(super) fn out_of_memory(who: &str, how_often: &str) -> crate::problem::Problem {
    crate::problem::Problem::new(
        crate::problem::Kind::OutOfMemory,
        who,
        format!("{who} ran out of memory{how_often}"),
        format!("The system stopped {who}{how_often} because it used more memory than its limit."),
        format!("Each time, {who} loses its work in progress and is gone until it starts again."),
    )
    .cause("The limit is too low for the load, or the memory grows without end.")
    .look(format!("the memory of {who} over the last week, next to its limit."))
    .worked(format!("The memory of {who} stays below its limit for a week."))
    .fix(
        format!("Raise the memory limit of {who}"),
        "Set it above the highest use of the last week, with room to spare. The node needs that \
         much memory free.",
        crate::problem::rated::QUICK,
    )
    .fix(
        format!("Stop {who} from keeping what it no longer needs"),
        "Compare its memory before and after the last deploy. If it rises without end, a higher \
         limit only delays the next stop.",
        crate::problem::rated::THOROUGH,
    )
}

fn pending(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if !facts.asks(&["kube_pod_status_phase", "phase=\"Pending\""]) {
        return None;
    }
    let who = facts.workload();
    let pods = crate::problem::words::count(facts.value, "pod", "pods");
    let verb = if facts.value.round() <= 1.0 { "waits" } else { "wait" };
    let problem = crate::problem::Problem::new(
        crate::problem::Kind::NoRoom,
        &who,
        format!("{pods} of {who} {verb} for a node with room"),
        format!("No node has room for {pods} of {who}, so {who} runs with less than it should."),
        format!("{who} is slower or down until a node has room."),
    )
    .cause("It asks for more processor or memory than any node has free.")
    .look("the events of the pod, which name the resource that no node has free.")
    .worked(format!("All pods of {who} run."))
    .fix(
        format!("Lower what {who} asks for"),
        "The pod's events name the resource that is missing. If it uses less than it asks for, a \
         lower request lets it start at once.",
        crate::problem::rated::BOLD,
    )
    .fix(
        "Free room on the nodes",
        "Stop or move something that matters less, or add a node. The pod starts by itself as \
         soon as there is room.",
        crate::problem::rated::THOROUGH,
    );
    Some(problem)
}

fn disk(mountpoint: Option<&str>) -> String {
    match mountpoint {
        Some(SYSTEM_DISK) | None => "system disk".to_owned(),
        Some(other) => format!("disk {other}"),
    }
}

fn full_disk_matters(mountpoint: Option<&str>) -> &'static str {
    match mountpoint {
        Some(SYSTEM_DISK) | None => {
            "When it is nearly full, the node deletes images and stops pods to make room."
        },
        Some(_) => "When it is full, nothing more can be written to it, backups included.",
    }
}

pub(super) fn with_disk_fixes(
    problem: crate::problem::Problem,
    node: &str,
) -> crate::problem::Problem {
    problem
        .look(format!("the directories of {node} that grew the most this week."))
        .worked(format!("{node} stays above the limit for a week."))
        .fix(
            format!("Delete old images and build results on {node}"),
            "They are the usual cause, and both can be downloaded or built again. It frees the \
             most space for the least work.",
            crate::problem::rated::QUICK,
        )
        .fix(
            "Limit how much the directory that grew may keep",
            "Set a shorter retention or a size limit for it. That stops the disk from filling up \
             again.",
            crate::problem::rated::LASTING,
        )
        .fix(
            "Move data to a larger disk",
            "It helps if everything on the disk is needed. Whatever uses the data stops while it \
             moves.",
            crate::problem::rated::LARGE,
        )
}

fn disk_space(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if !facts.asks(&["node_filesystem_avail_bytes"]) {
        return None;
    }
    let node = facts.label("node").unwrap_or_else(|| facts.subject());
    let mountpoint = facts.label("mountpoint");
    let mountpoint = mountpoint.as_deref();
    let disk = disk(mountpoint);
    let (title, wrong, cause) = if facts.asks(&["deriv(", "3600"]) {
        let left = crate::problem::words::lasting(facts.value * 60.0);
        let (title, wrong) = if facts.value * 60.0 < 1.0 {
            (
                format!("The {disk} of {node} is full"),
                format!("The {disk} of {node} has used up the space that it may use."),
            )
        } else {
            (
                format!("The {disk} of {node} fills up in {left}"),
                format!("At the pace of the last hours, the {disk} of {node} is full in {left}."),
            )
        };
        (title, wrong, "Something on it writes much faster than it deletes.")
    } else if facts.asks(&["100 *", "node_filesystem_size_bytes"]) {
        let (free, limit) = (
            crate::problem::words::percent(facts.value),
            crate::problem::words::percent(facts.limit),
        );
        (
            format!("{node} has only {free} of its {disk} free"),
            format!(
                "Only {free} of the {disk} of {node} is free, and {limit} is the least it \
                     should have."
            ),
            "Images, build results and logs pile up on it.",
        )
    } else {
        return None;
    };
    let matters = full_disk_matters(mountpoint);
    let problem =
        crate::problem::Problem::new(crate::problem::Kind::DiskFull, &node, title, wrong, matters)
            .cause(cause);
    Some(with_disk_fixes(problem, &node))
}

fn node_condition(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if !facts.asks(&["kube_node_status_condition"]) {
        return None;
    }
    let node = facts.label("node").unwrap_or_else(|| facts.subject());
    let what = match facts.label("condition")?.as_str() {
        "DiskPressure" => "disk space",
        "MemoryPressure" => "memory",
        "PIDPressure" => "process slots",
        _ => return None,
    };
    let problem = crate::problem::Problem::new(
        crate::problem::Kind::NodePressure,
        &node,
        format!("{node} is short of {what} and stops pods"),
        format!("{node} has so little {what} left that it stops pods to protect itself."),
        "Every app on this node can be stopped until there is room again.",
    )
    .cause(format!("Something on {node} used up its {what}."));
    if what == "disk space" {
        return Some(with_disk_fixes(problem, &node));
    }
    let problem = problem
        .look(format!("what uses the most {what} on {node} right now."))
        .worked(format!("{node} reports that it has enough {what} for a day."))
        .fix(
            format!("Stop or move what uses the most {what}"),
            "The node starts to take pods again once there is room. Pods that it stopped come back \
             by themselves.",
            crate::problem::rated::BOLD,
        )
        .fix(
            format!("Set limits for the apps on {node}"),
            "An app without a limit can take everything. A limit makes that app stop alone and \
             leaves its neighbours running.",
            crate::problem::rated::THOROUGH,
        );
    Some(problem)
}

fn node_memory(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    if !facts.asks(&["node_memory_MemAvailable_bytes"]) {
        return None;
    }
    let node = facts.label("node").unwrap_or_else(|| facts.subject());
    let free = crate::problem::words::percent(facts.value);
    let window = facts.window().map_or_else(String::new, |window| format!(" for {window}"));
    let problem = crate::problem::Problem::new(
        crate::problem::Kind::NodeMemory,
        &node,
        format!("{node} has only {free} of its memory free"),
        format!("{node} has had at most {free} of its memory free{window}."),
        "When it runs out, the system stops the largest process on it, whichever that is.",
    )
    .cause("CI jobs and apps together need more memory than the node has.")
    .look(format!("which pods and CI jobs use the most memory on {node}."))
    .worked(format!("{node} keeps more memory free than the limit for a day."))
    .fix(
        format!("Run fewer CI jobs at the same time on {node}"),
        "Builds are what uses the memory in bursts. Fewer slots make the queue longer and the \
         apps safe.",
        crate::problem::rated::QUICK,
    )
    .fix(
        "Lower the memory limit of the largest app",
        "It helps if one app uses much more than it needs. If it needs the memory, it stops \
         instead of its neighbours.",
        crate::problem::rated::NARROW,
    );
    Some(problem)
}

pub(super) fn of(facts: &crate::problem::Facts<'_>) -> Option<crate::problem::Problem> {
    let window = || facts.window().map_or_else(String::new, |window| format!(" in {window}"));
    if facts.asks(&["container_oom_events_total"]) {
        let how_often = if facts.value.round() <= 1.0 {
            String::new()
        } else {
            format!(" {}{}", crate::problem::words::times(facts.value), window())
        };
        return Some(out_of_memory(&facts.workload(), &how_often));
    }
    if facts.asks(&["kube_pod_container_status_restarts_total"]) {
        let how_often = format!("{}{}", crate::problem::words::times(facts.value), window());
        return Some(with_origin(facts, restarts(&facts.workload(), &how_often)));
    }
    waiting(facts)
        .or_else(|| pending(facts))
        .or_else(|| disk_space(facts))
        .or_else(|| node_condition(facts))
        .or_else(|| node_memory(facts))
}
