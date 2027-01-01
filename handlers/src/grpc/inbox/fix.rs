const fn proto_verdict(verdict: features::check::Verdict) -> crate::proto::FixVerdict {
    match verdict {
        features::check::Verdict::Fixed => crate::proto::FixVerdict::Fixed,
        features::check::Verdict::NotFixed => crate::proto::FixVerdict::NotFixed,
        features::check::Verdict::Worse => crate::proto::FixVerdict::Worse,
        features::check::Verdict::CantTell => crate::proto::FixVerdict::CantTell,
    }
}

pub(in crate::grpc) fn parse_verdict(
    raw: crate::proto::FixVerdict,
) -> Result<features::check::Verdict, tonic::Status> {
    match raw {
        crate::proto::FixVerdict::Unspecified => {
            Err(crate::grpc::inbox::invalid("verdict", "must be given"))
        },
        crate::proto::FixVerdict::Fixed => Ok(features::check::Verdict::Fixed),
        crate::proto::FixVerdict::NotFixed => Ok(features::check::Verdict::NotFixed),
        crate::proto::FixVerdict::Worse => Ok(features::check::Verdict::Worse),
        crate::proto::FixVerdict::CantTell => Ok(features::check::Verdict::CantTell),
    }
}

pub(in crate::grpc) fn parse_answer(
    raw: crate::proto::FixAnswer,
) -> Result<features::fixes::acts::Answer, tonic::Status> {
    match raw {
        crate::proto::FixAnswer::Unspecified => {
            Err(crate::grpc::inbox::invalid("answer", "must be given"))
        },
        crate::proto::FixAnswer::Comment => Ok(features::fixes::acts::Answer::Comment),
        crate::proto::FixAnswer::Reopen => Ok(features::fixes::acts::Answer::Reopen),
    }
}

const fn proto_comparison(comparison: features::check::Comparison) -> crate::proto::FixComparison {
    match comparison {
        features::check::Comparison::Above => crate::proto::FixComparison::Above,
        features::check::Comparison::AtLeast => crate::proto::FixComparison::AtLeast,
        features::check::Comparison::Below => crate::proto::FixComparison::Below,
        features::check::Comparison::AtMost => crate::proto::FixComparison::AtMost,
    }
}

fn parse_comparison(
    raw: crate::proto::FixComparison,
) -> Result<features::check::Comparison, tonic::Status> {
    match raw {
        crate::proto::FixComparison::Unspecified => {
            Err(crate::grpc::inbox::invalid("comparison", "must be given"))
        },
        crate::proto::FixComparison::Above => Ok(features::check::Comparison::Above),
        crate::proto::FixComparison::AtLeast => Ok(features::check::Comparison::AtLeast),
        crate::proto::FixComparison::Below => Ok(features::check::Comparison::Below),
        crate::proto::FixComparison::AtMost => Ok(features::check::Comparison::AtMost),
    }
}

fn proto_check(check: features::check::Check) -> crate::proto::FixCheck {
    let role = match check.role {
        features::check::Role::Problem => crate::proto::FixRole::Problem,
    };
    crate::proto::FixCheck {
        source: check.place.label().to_owned(),
        title: check.title,
        role: role.into(),
        comparison: proto_comparison(check.comparison).into(),
        threshold: check.threshold,
        window_minutes: check.window_minutes,
        before: check.before,
    }
}

pub(super) fn proto_plan(plan: features::check::Plan) -> crate::proto::FixPlan {
    let digest = features::fixes::plan::digest(&plan);
    let starts = features::fixes::plan::starts(&plan);
    crate::proto::FixPlan {
        digest,
        watch_hours: plan.watch_hours,
        watch_hours_min: plan.watch_hours_least(),
        watch_hours_max: features::check::WATCH_HOURS_MAX,
        starts: starts.to_owned(),
        checks: plan.checks.into_iter().map(proto_check).collect(),
        notes: plan.notes,
    }
}

fn proto_reading(label: &str, cell: features::fixes::view::Cell) -> crate::proto::FixReading {
    let outcome = match cell.reading {
        features::check::Reading::Found(value) => crate::proto::fix_reading::Outcome::Value(value),
        features::check::Reading::Quiet => crate::proto::fix_reading::Outcome::Quiet(()),
        features::check::Reading::Unreadable(why) => {
            crate::proto::fix_reading::Outcome::Unreadable(why)
        },
    };
    crate::proto::FixReading {
        label: label.to_owned(),
        at: Some(crate::grpc::timestamp(cell.at)),
        outcome: Some(outcome),
    }
}

fn proto_row(row: features::fixes::view::Row) -> crate::proto::FixRow {
    let verdict = row.verdict.map_or(crate::proto::FixVerdict::Unspecified, proto_verdict);
    crate::proto::FixRow {
        check: Some(proto_check(row.check)),
        at_start: row.at_start.map(|cell| proto_reading(features::fixes::view::AT_START, cell)),
        before_deploy: row
            .before_deploy
            .map(|cell| proto_reading(features::fixes::view::BEFORE_DEPLOY, cell)),
        readings: row
            .readings
            .into_iter()
            .map(|(label, cell)| proto_reading(label, cell))
            .collect(),
        verdict: verdict.into(),
    }
}

fn proto_tried(tried: features::fixes::view::Tried) -> crate::proto::FixTried {
    crate::proto::FixTried {
        solution: tried.solution.unwrap_or_default(),
        verdict: proto_verdict(tried.verdict).into(),
        reason: tried.reason,
        at: Some(crate::grpc::timestamp(tried.at)),
    }
}

fn proto_decision(decided: features::fixes::view::Decided) -> crate::proto::FixDecision {
    crate::proto::FixDecision {
        verdict: proto_verdict(decided.verdict).into(),
        verdict_of_garimpo: proto_verdict(decided.by_garimpo).into(),
        reason: decided.reason,
        at: Some(crate::grpc::timestamp(decided.at)),
        is_overruled: decided.is_overruled,
    }
}

pub(super) fn proto_fix(fix: features::fixes::view::Fix) -> crate::proto::InboxFix {
    let stage = match fix.stage {
        features::fixes::view::Stage::Started => crate::proto::FixStage::Started,
        features::fixes::view::Stage::Merged => crate::proto::FixStage::Merged,
        features::fixes::view::Stage::Stuck => crate::proto::FixStage::Stuck,
        features::fixes::view::Stage::Watching => crate::proto::FixStage::Watching,
        features::fixes::view::Stage::Judged => crate::proto::FixStage::Judged,
    };
    crate::proto::InboxFix {
        stage: stage.into(),
        plan: Some(proto_plan(fix.plan)),
        solution: fix.solution.unwrap_or_default(),
        started_at: Some(crate::grpc::timestamp(fix.started_at)),
        pull_request_url: fix.pull_request,
        pull_request_number: fix.pull_request_number.map(|number| number.unsigned_abs()),
        merged_at: fix.merged_at.map(crate::grpc::timestamp),
        deployed_at: fix.deployed_at.map(crate::grpc::timestamp),
        version: fix.version,
        next_look_at: fix.next_look_at.map(crate::grpc::timestamp),
        is_asked: fix.is_asked,
        stuck_reason: fix.stuck.unwrap_or_default(),
        decision: fix.decided.map(proto_decision),
        rows: fix.rows.into_iter().map(proto_row).collect(),
        roll_back: fix.roll_back.unwrap_or_default(),
        comment: fix.comment.unwrap_or_default(),
        can_reopen: fix.can_reopen,
        tried: fix.tried.into_iter().map(proto_tried).collect(),
    }
}

pub(in crate::grpc) fn parse_edit(
    raw: crate::grpc::whole::public::FixPlanEdit,
) -> Result<features::fixes::plan::Edited, tonic::Status> {
    if raw.checks.len() > features::check::CHECKS_MAX {
        let many = features::fixes::plan::BadPlan::TooManyChecks;
        return Err(crate::grpc::inbox::invalid("plan", many));
    }
    let mut checks = Vec::with_capacity(raw.checks.len());
    for edit in raw.checks {
        checks.push(match edit.check {
            crate::grpc::whole::public::fix_check_edit::Check::Kept(kept) => {
                let position = usize::try_from(kept.position)
                    .map_err(|error| crate::grpc::inbox::invalid("position", error))?;
                features::fixes::plan::Kept {
                    position,
                    comparison: parse_comparison(kept.comparison)?,
                    threshold: kept.threshold,
                }
            },
        });
    }
    Ok(features::fixes::plan::Edited {
        digest: raw.digest,
        watch_hours: Some(raw.watch_hours),
        checks,
    })
}

pub(in crate::grpc) fn answered(
    outcome: features::fixes::acts::AnswerOutcome,
) -> Result<crate::proto::InboxFiledIssue, tonic::Status> {
    match outcome {
        features::fixes::acts::AnswerOutcome::Answered { number, url } => {
            Ok(crate::proto::InboxFiledIssue { number: number.unsigned_abs(), url })
        },
        features::fixes::acts::AnswerOutcome::NotFound => {
            Err(tonic::Status::not_found("this item is gone"))
        },
        features::fixes::acts::AnswerOutcome::NotNow(why) => {
            Err(tonic::Status::failed_precondition(why))
        },
        features::fixes::acts::AnswerOutcome::GitHub(error) => {
            Err(tonic::Status::unavailable(format!("GitHub didn't take it: {error}")))
        },
    }
}

pub(in crate::grpc) fn audited_plan(
    raw: &crate::grpc::whole::public::FixPlanEdit,
) -> serde_json::Value {
    let checks: Vec<serde_json::Value> = raw
        .checks
        .iter()
        .map(|edit| match &edit.check {
            crate::grpc::whole::public::fix_check_edit::Check::Kept(kept) => serde_json::json!({
                "position": kept.position,
                "comparison": kept.comparison.as_str_name(),
                "threshold": kept.threshold,
            }),
        })
        .collect();
    serde_json::json!({
        "digest": raw.digest,
        "checks": checks,
        "watch_hours": raw.watch_hours,
    })
}
