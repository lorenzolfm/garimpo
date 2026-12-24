#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub draft: crate::loops::brief::Draft,
    pub digest: crate::sentinel::suggestions::TextDigest,
    pub solution: Option<database::types::NonEmptyText>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verb {
    Open,
    Comment,
    Reopen,
    Quiet { closes: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Filing {
    pub(crate) write: crate::sentinel::suggestions::SentinelWrite,
    pub(crate) issue: Option<database::queries::sentinel::IssueRef>,
    pub(crate) waiting: Option<database::types::SentinelActionId>,
    waiting_digest: Option<crate::sentinel::suggestions::TextDigest>,
}

impl Filing {
    pub(crate) const fn verb(&self) -> Verb {
        match &self.write.write {
            crate::sentinel::SentinelWritePayload::Open { .. } => Verb::Open,
            crate::sentinel::SentinelWritePayload::Comment { .. } => Verb::Comment,
            crate::sentinel::SentinelWritePayload::Reopen { .. } => Verb::Reopen,
            crate::sentinel::SentinelWritePayload::Quiet { close, .. } => {
                Verb::Quiet { closes: *close }
            },
        }
    }

    pub(crate) fn labels(&self) -> &[String] {
        match &self.write.write {
            crate::sentinel::SentinelWritePayload::Open { labels, .. } => labels,
            crate::sentinel::SentinelWritePayload::Comment { .. }
            | crate::sentinel::SentinelWritePayload::Reopen { .. }
            | crate::sentinel::SentinelWritePayload::Quiet { .. } => &[],
        }
    }

    pub(crate) fn body(&self) -> &str {
        match &self.write.write {
            crate::sentinel::SentinelWritePayload::Open { body, .. }
            | crate::sentinel::SentinelWritePayload::Comment { body, .. }
            | crate::sentinel::SentinelWritePayload::Reopen { body, .. }
            | crate::sentinel::SentinelWritePayload::Quiet { body, .. } => body,
        }
    }

    pub(crate) fn digest(&self) -> crate::sentinel::suggestions::TextDigest {
        let (repo, number) = self.write.target();
        let verb = match self.verb() {
            Verb::Open => "open",
            Verb::Comment => "comment",
            Verb::Reopen => "reopen",
            Verb::Quiet { closes: true } => "close",
            Verb::Quiet { closes: false } => "quiet",
        };
        crate::sentinel::suggestions::TextDigest::of(&serde_json::json!({
            "verb": verb,
            "repo": repo,
            "number": number,
            "audience": self.write.audience,
            "labels": self.labels(),
            "waiting": self.waiting_digest.as_ref().map(ToString::to_string),
        }))
    }

    pub(crate) fn ending(
        &self,
        finding: &sentinel::finding::Finding,
        config: &sentinel::config::Config,
    ) -> String {
        let opens = self.verb() == Verb::Open;
        sentinel::render::ending(finding, config.policy().garimpo_url(), opens)
    }

    pub(crate) fn written(
        &self,
        draft: &crate::loops::brief::Draft,
        ending: &str,
    ) -> Option<crate::sentinel::suggestions::SentinelWrite> {
        let mut written = self.write.clone();
        let text = format!("{}\n{ending}", draft.body);
        match &mut written.write {
            crate::sentinel::SentinelWritePayload::Open { title, body, .. } => {
                title.clone_from(&draft.title);
                *body = text;
            },
            crate::sentinel::SentinelWritePayload::Comment { body, .. }
            | crate::sentinel::SentinelWritePayload::Reopen { body, .. } => *body = text,
            crate::sentinel::SentinelWritePayload::Quiet { .. } => return None,
        }
        Some(written)
    }
}

pub(crate) enum Planned {
    Ready(Box<Filing>),
    AlreadyOpen,
    Unreadable,
}

pub(crate) async fn waiting(
    connection: &mut database::ReadConnection<'_>,
    fingerprint: &database::types::sentinel::SentinelFingerprint,
) -> Result<Option<Planned>, database::Error> {
    let Some(waiting) = crate::sentinel::suggestions::waiting_for(connection, fingerprint).await?
    else {
        return Ok(None);
    };
    let Some(crate::sentinel::suggestions::Suggestion { action, write }) =
        crate::sentinel::suggestions::Suggestion::from_action(waiting)
    else {
        return Ok(Some(Planned::Unreadable));
    };
    Ok(Some(Planned::Ready(Box::new(Filing {
        waiting: Some(action.id),
        waiting_digest: Some(write.digest()),
        write,
        issue: None,
    }))))
}

pub(crate) async fn plan(
    connection: &mut database::ReadConnection<'_>,
    config: &sentinel::config::Config,
    row: &database::queries::sentinel::SentinelFinding,
    finding: &sentinel::finding::Finding,
    visibilities: &crate::sentinel::suggestions::Visibilities,
) -> Result<Planned, database::Error> {
    if let Some(planned) = waiting(connection, &row.fingerprint).await? {
        return Ok(planned);
    }
    if matches!(
        row.state,
        database::types::sentinel::SentinelFindingState::Open
            | database::types::sentinel::SentinelFindingState::Quiet
    ) {
        return Ok(Planned::AlreadyOpen);
    }
    let now = connection.now().get();
    let context = |repo: &sentinel::config::Repo| {
        crate::sentinel::suggestions::render_context(config, finding, repo, visibilities, now)
    };
    let (write, issue) = if row.state
        == database::types::sentinel::SentinelFindingState::ClosedCompleted
        && let Some(issue) = row.issue_ref()
        && let Ok(repo) = sentinel::config::Repo::parse(issue.repo.as_str())
        && let Ok(number) = u64::try_from(*issue.number)
    {
        let context = context(&repo);
        let write = crate::sentinel::SentinelWritePayload::Reopen {
            repo: issue.repo.as_str().to_owned(),
            number,
            body: sentinel::render::regression_comment(finding, context),
        };
        let audience = context.audience;
        (crate::sentinel::suggestions::SentinelWrite { audience, write }, Some(issue))
    } else {
        let route = config.route_finding(finding);
        let context = context(route.repo);
        let draft = sentinel::render::issue(finding, route, context);
        let write = crate::sentinel::SentinelWritePayload::Open {
            repo: route.repo.to_string(),
            title: draft.title,
            body: draft.body,
            labels: draft.labels,
        };
        let audience = context.audience;
        (crate::sentinel::suggestions::SentinelWrite { audience, write }, None)
    };
    let write =
        crate::sentinel::investigation::enrich(connection, &row.fingerprint, &write).await?;
    Ok(Planned::Ready(Box::new(Filing { write, issue, waiting: None, waiting_digest: None })))
}
