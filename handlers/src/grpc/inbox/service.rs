pub(crate) struct Inbox {
    pub(crate) state: crate::state::AppState,
}

fn positive(number: database::types::PositiveInteger) -> u32 {
    crate::grpc::analyses::unsigned(*number)
}

impl Inbox {
    fn around(&self) -> features::inbox::detail::Around<'_> {
        let opener = self.state.issue_opener.as_deref();
        features::inbox::detail::Around {
            config: self.state.sentinel_config.as_ref(),
            base_url: opener.and_then(features::insights::IssueOpener::details_base_url),
            can_file: opener.is_some(),
        }
    }

    async fn watch(
        &self,
        id: features::inbox::item::ItemId,
        plan: Option<sentinel::check::Plan>,
        solution: Option<database::types::NonEmptyText>,
        by: database::types::Uuidv7,
    ) {
        let Some(plan) = plan else { return };
        let opened =
            features::fixes::acts::open(&self.state.database, id, &plan, solution, Some(by));
        match opened.await {
            Ok(features::fixes::acts::OpenOutcome::Opened) => {},
            Ok(outcome) => {
                tracing::warn!(?outcome, "an item was started, but its checks weren't saved");
            },
            Err(error) => {
                tracing::error!(%error, "an item was started, but its checks weren't saved");
            },
        }
    }

    async fn start_item(
        &self,
        request: crate::grpc::whole::public::StartInboxItemRequest,
        by: database::types::Uuidv7,
    ) -> Result<crate::proto::StartInboxItemResponse, tonic::Status> {
        let pool = &self.state.database;
        let id = crate::grpc::inbox::parse_ref(&request.item)?;
        let edited = request.plan.map(crate::grpc::inbox::fix::parse_edit).transpose()?;
        let preparing = features::fixes::acts::prepare(pool, self.around(), id.clone(), edited);
        let prepared =
            Box::pin(preparing).await.map_err(|error| crate::grpc::database_status(&error))?;
        let features::fixes::acts::Prepared { plan, is_again } = match prepared {
            features::fixes::acts::PrepareOutcome::Prepared(prepared) => *prepared,
            features::fixes::acts::PrepareOutcome::NotFound => {
                return Err(tonic::Status::not_found("this item is gone"));
            },
            features::fixes::acts::PrepareOutcome::BadPlan(
                changed @ features::fixes::plan::BadPlan::Changed,
            ) => return Err(tonic::Status::failed_precondition(changed.to_string())),
            features::fixes::acts::PrepareOutcome::BadPlan(bad) => {
                return Err(crate::grpc::analyses::invalid("plan", bad));
            },
        };
        let solution = crate::grpc::inbox::detail::parse_note(&request.solution_title)?;
        let option = usize::try_from(request.option)
            .map_err(|error| crate::grpc::analyses::invalid("option", error))?;
        let draft = request
            .text
            .map(|text| features::brief::Draft::parse(&text.title, &text.body))
            .transpose()
            .map_err(|error| crate::grpc::analyses::invalid("text", error))?;
        let needs_text = || crate::grpc::analyses::invalid("text", "must be given");
        let status = |error: database::Error| crate::grpc::database_status(&error);
        let opener = self.state.issue_opener.as_deref();
        if is_again {
            let draft = draft.ok_or_else(needs_text)?;
            let again = features::fixes::acts::again(
                pool,
                opener,
                self.around(),
                id.clone(),
                &draft,
                Some(by),
            );
            let filed = crate::grpc::inbox::fix::answered(Box::pin(again).await.map_err(status)?)?;
            self.watch(id, plan, solution, by).await;
            let filed = crate::proto::start_inbox_item_response::Outcome::Filed(filed);
            return Ok(crate::proto::StartInboxItemResponse { outcome: Some(filed) });
        }
        let (issue_number, issue_url) = match id.clone() {
            features::inbox::item::ItemId::Finding(fingerprint) => {
                let config = self
                    .state
                    .sentinel_config
                    .as_ref()
                    .ok_or_else(crate::grpc::sentinel::not_configured)?;
                let digest = request.digest.map(features::sentinel::suggestions::TextDigest::from);
                let filing = match draft {
                    Some(draft) => {
                        let digest = digest.ok_or_else(|| {
                            crate::grpc::analyses::invalid("digest", "must be given")
                        })?;
                        let solution = solution.clone();
                        let written =
                            features::sentinel::filing::Written { draft, digest, solution };
                        features::sentinel::suggestions::FilingRequest::Written(Box::new(written))
                    },
                    None => features::sentinel::suggestions::FilingRequest::Shown(digest),
                };
                let config = std::sync::Arc::clone(config);
                let outcome =
                    features::sentinel::file_issue(pool, config, fingerprint, filing, Some(by))
                        .await
                        .map_err(status)?;
                let (_, action) = crate::grpc::sentinel::queued(outcome)?;
                self.watch(id, plan, solution, by).await;
                let queued =
                    crate::proto::start_inbox_item_response::Outcome::QueuedActionId(*action.id);
                return Ok(crate::proto::StartInboxItemResponse { outcome: Some(queued) });
            },
            features::inbox::item::ItemId::Insight(id) => {
                let draft = draft.ok_or_else(needs_text)?;
                let found = features::insights::handoff(
                    pool,
                    opener,
                    id,
                    Some(option),
                    Some(&draft),
                    Some(by),
                );
                let (_, number, url) = crate::grpc::ci::handed_off(found.await.map_err(status)?)?;
                (number, url)
            },
        };
        self.watch(id, plan, solution, by).await;
        let filed =
            crate::proto::InboxFiledIssue { number: positive(issue_number), url: issue_url };
        let filed = crate::proto::start_inbox_item_response::Outcome::Filed(filed);
        Ok(crate::proto::StartInboxItemResponse { outcome: Some(filed) })
    }
}

fn audited_ref(raw: &crate::grpc::whole::public::InboxRef) -> serde_json::Value {
    serde_json::json!({ "kind": raw.kind.as_str_name(), "id": raw.id })
}

fn did(outcome: features::inbox::deeds::DeedOutcome) -> Result<(), tonic::Status> {
    match outcome {
        features::inbox::deeds::DeedOutcome::Done => Ok(()),
        features::inbox::deeds::DeedOutcome::NotFound => {
            Err(tonic::Status::not_found("this item is gone"))
        },
        features::inbox::deeds::DeedOutcome::NotNow(why) => {
            Err(tonic::Status::failed_precondition(why))
        },
    }
}

#[tonic::async_trait]
impl crate::grpc::whole::public::LoopsService for Inbox {
    const LIST_INBOX_TRANSACTIONS: database::Budget = database::Budget::of(6);
    const LIST_SOURCE_CHECKS_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const COUNT_ACT_NOW_TRANSACTIONS: database::Budget = database::Budget::of(5);
    const GET_INBOX_SUMMARY_TRANSACTIONS: database::Budget = database::Budget::of(6);
    const SET_INBOX_GRADE_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const GET_INBOX_ITEM_TRANSACTIONS: database::Budget = database::Budget::of(5);
    const START_INBOX_ITEM_TRANSACTIONS: database::Budget = database::Budget::of(7);
    const ARCHIVE_INBOX_ITEM_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const SET_INBOX_HEART_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const SNOOZE_INBOX_ITEM_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const UNMUTE_INBOX_ITEM_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const CHECK_FIX_NOW_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const OVERRULE_FIX_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const ANSWER_FIX_ISSUE_TRANSACTIONS: database::Budget = database::Budget::of(4);

    async fn list_inbox(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListInboxRequest>,
    ) -> Result<tonic::Response<crate::proto::ListInboxResponse>, tonic::Status> {
        crate::grpc::audited::authorize(&self.state, request.metadata()).await?;
        let query = crate::grpc::inbox::parse_query(request.into_inner())?;
        let config = self.state.sentinel_config.as_ref();
        let inbox = features::inbox::inbox(&self.state.database, config, &query)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        Ok(tonic::Response::new(crate::grpc::inbox::proto_inbox(inbox)))
    }

    async fn list_source_checks(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListSourceChecksRequest>,
    ) -> Result<tonic::Response<crate::proto::ListSourceChecksResponse>, tonic::Status> {
        crate::grpc::audited::authorize(&self.state, request.metadata()).await?;
        let checks = features::checks::list(&self.state.database)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        Ok(tonic::Response::new(crate::proto::ListSourceChecksResponse {
            checks: checks.into_iter().map(crate::grpc::inbox::proto_check).collect(),
        }))
    }

    async fn count_act_now(
        &self,
        request: tonic::Request<crate::grpc::whole::public::CountActNowRequest>,
    ) -> Result<tonic::Response<crate::proto::CountActNowResponse>, tonic::Status> {
        crate::grpc::audited::authorize(&self.state, request.metadata()).await?;
        let found = features::inbox::count_act_now(&self.state.database)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        Ok(tonic::Response::new(crate::proto::CountActNowResponse {
            problems: found.problems,
            is_partial: found.is_partial,
        }))
    }

    async fn get_inbox_summary(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetInboxSummaryRequest>,
    ) -> Result<tonic::Response<crate::proto::GetInboxSummaryResponse>, tonic::Status> {
        crate::grpc::audited::authorize(&self.state, request.metadata()).await?;
        let found = features::inbox::summary(&self.state.database)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        Ok(tonic::Response::new(crate::grpc::inbox::proto_summary(found)))
    }

    async fn set_inbox_grade(
        &self,
        request: tonic::Request<crate::grpc::whole::public::SetInboxGradeRequest>,
    ) -> Result<tonic::Response<crate::proto::SetInboxGradeResponse>, tonic::Status> {
        let (metadata, _, body) = request.into_parts();
        let audit_body = serde_json::json!({
            "kind": body.item.kind.as_str_name(),
            "id": body.item.id,
            "grade": body.grade.as_str_name(),
        });
        crate::grpc::audited::write_as(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Inbox, "SetInboxGrade"),
            &audit_body,
            |by| async move {
                let id = crate::grpc::inbox::parse_ref(&body.item)?;
                let grade = crate::grpc::inbox::parse_grade(body.grade);
                let outcome = features::inbox::set_grade(&self.state.database, id, grade, Some(by))
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                match outcome {
                    features::inbox::SetGradeOutcome::Set { grade, reason } => {
                        Ok(crate::proto::SetInboxGradeResponse {
                            grade: crate::grpc::inbox::proto_grade(grade).into(),
                            reason,
                        })
                    },
                    features::inbox::SetGradeOutcome::NotFound => {
                        Err(tonic::Status::not_found("this item is gone"))
                    },
                }
            },
        )
        .await
    }

    async fn get_inbox_item(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetInboxItemRequest>,
    ) -> Result<tonic::Response<crate::proto::GetInboxItemResponse>, tonic::Status> {
        crate::grpc::audited::authorize(&self.state, request.metadata()).await?;
        let id = crate::grpc::inbox::parse_ref(&request.into_inner().item)?;
        let keys = features::inbox::detail::Keys {
            cipher: &*self.state.cipher,
            indexes: &self.state.indexes,
        };
        let pool = &self.state.database;
        let found = Box::pin(features::inbox::detail::get(pool, keys, self.around(), id))
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        match found {
            features::inbox::detail::GetOutcome::Found(page) => {
                Ok(tonic::Response::new(crate::grpc::inbox::detail::proto_detail(*page)))
            },
            features::inbox::detail::GetOutcome::NotFound => {
                Err(tonic::Status::not_found("this item is gone"))
            },
        }
    }

    async fn start_inbox_item(
        &self,
        request: tonic::Request<crate::grpc::whole::public::StartInboxItemRequest>,
    ) -> Result<tonic::Response<crate::proto::StartInboxItemResponse>, tonic::Status> {
        let (metadata, _, body) = request.into_parts();
        let audit_body = serde_json::json!({
            "item": audited_ref(&body.item),
            "option": body.option,
            "solution_title": body.solution_title,
            "issue_title": body.text.as_ref().map(|text| text.title.as_str()),
            "issue_body": body.text.as_ref().map(|text| text.body.as_str()),
            "digest": body.digest,
            "plan": body.plan.as_ref().map(crate::grpc::inbox::fix::audited_plan),
        });
        crate::grpc::audited::write_as(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Inbox, "StartInboxItem"),
            &audit_body,
            |by| self.start_item(body, by),
        )
        .await
    }

    async fn archive_inbox_item(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ArchiveInboxItemRequest>,
    ) -> Result<tonic::Response<crate::proto::ArchiveInboxItemResponse>, tonic::Status> {
        let (metadata, _, body) = request.into_parts();
        let audit_body = serde_json::json!({
            "item": audited_ref(&body.item),
            "reason": body.reason.as_str_name(),
            "note": body.note,
        });
        crate::grpc::audited::write_as(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Inbox, "ArchiveInboxItem"),
            &audit_body,
            |by| async move {
                let id = crate::grpc::inbox::parse_ref(&body.item)?;
                let reason = crate::grpc::inbox::detail::parse_reason(body.reason)?;
                let note = crate::grpc::inbox::detail::parse_note(&body.note)?;
                let pool = &self.state.database;
                let outcome = features::inbox::deeds::archive(pool, id, reason, note, Some(by))
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                did(outcome)?;
                Ok(crate::proto::ArchiveInboxItemResponse {})
            },
        )
        .await
    }

    async fn set_inbox_heart(
        &self,
        request: tonic::Request<crate::grpc::whole::public::SetInboxHeartRequest>,
    ) -> Result<tonic::Response<crate::proto::SetInboxHeartResponse>, tonic::Status> {
        let (metadata, _, body) = request.into_parts();
        let audit_body = serde_json::json!({
            "item": audited_ref(&body.item),
            "is_hearted": body.is_hearted,
        });
        crate::grpc::audited::write_as(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Inbox, "SetInboxHeart"),
            &audit_body,
            |by| async move {
                let id = crate::grpc::inbox::parse_ref(&body.item)?;
                let pool = &self.state.database;
                let outcome =
                    features::inbox::deeds::set_heart(pool, id, body.is_hearted, Some(by))
                        .await
                        .map_err(|error| crate::grpc::database_status(&error))?;
                did(outcome)?;
                Ok(crate::proto::SetInboxHeartResponse {})
            },
        )
        .await
    }

    async fn snooze_inbox_item(
        &self,
        request: tonic::Request<crate::grpc::whole::public::SnoozeInboxItemRequest>,
    ) -> Result<tonic::Response<crate::proto::SnoozeInboxItemResponse>, tonic::Status> {
        let (metadata, _, body) = request.into_parts();
        let audit_body = serde_json::json!({
            "item": audited_ref(&body.item),
            "hours": body.hours,
        });
        crate::grpc::audited::write_as(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Inbox, "SnoozeInboxItem"),
            &audit_body,
            |by| async move {
                let features::inbox::item::ItemId::Finding(fingerprint) =
                    crate::grpc::inbox::parse_ref(&body.item)?
                else {
                    return Err(crate::grpc::analyses::invalid("item", "only a finding can wait"));
                };
                let length = crate::grpc::sentinel::parse_snooze(body.hours)?;
                let pool = &self.state.database;
                let outcome = features::inbox::deeds::snooze(pool, fingerprint, length, Some(by))
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                did(outcome)?;
                Ok(crate::proto::SnoozeInboxItemResponse {})
            },
        )
        .await
    }

    async fn unmute_inbox_item(
        &self,
        request: tonic::Request<crate::grpc::whole::public::UnmuteInboxItemRequest>,
    ) -> Result<tonic::Response<crate::proto::UnmuteInboxItemResponse>, tonic::Status> {
        let (metadata, _, body) = request.into_parts();
        let audit_body = serde_json::json!({ "item": audited_ref(&body.item) });
        crate::grpc::audited::write_as(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Inbox, "UnmuteInboxItem"),
            &audit_body,
            |by| async move {
                let features::inbox::item::ItemId::Finding(fingerprint) =
                    crate::grpc::inbox::parse_ref(&body.item)?
                else {
                    return Err(crate::grpc::analyses::invalid(
                        "item",
                        "only a finding can be muted",
                    ));
                };
                let pool = &self.state.database;
                let outcome = features::inbox::deeds::unmute(pool, fingerprint, Some(by))
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                did(outcome)?;
                Ok(crate::proto::UnmuteInboxItemResponse {})
            },
        )
        .await
    }

    async fn check_fix_now(
        &self,
        request: tonic::Request<crate::grpc::whole::public::CheckFixNowRequest>,
    ) -> Result<tonic::Response<crate::proto::CheckFixNowResponse>, tonic::Status> {
        let (metadata, _, body) = request.into_parts();
        let audit_body = serde_json::json!({ "item": audited_ref(&body.item) });
        crate::grpc::audited::write_as(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Inbox, "CheckFixNow"),
            &audit_body,
            |by| async move {
                let id = crate::grpc::inbox::parse_ref(&body.item)?;
                let config = self.state.sentinel_config.as_ref();
                let asking =
                    features::fixes::acts::check_now(&self.state.database, config, id, Some(by));
                let outcome =
                    Box::pin(asking).await.map_err(|error| crate::grpc::database_status(&error))?;
                did(outcome)?;
                Ok(crate::proto::CheckFixNowResponse {})
            },
        )
        .await
    }

    async fn overrule_fix(
        &self,
        request: tonic::Request<crate::grpc::whole::public::OverruleFixRequest>,
    ) -> Result<tonic::Response<crate::proto::OverruleFixResponse>, tonic::Status> {
        let (metadata, _, body) = request.into_parts();
        let audit_body = serde_json::json!({
            "item": audited_ref(&body.item),
            "verdict": body.verdict.as_str_name(),
        });
        crate::grpc::audited::write_as(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Inbox, "OverruleFix"),
            &audit_body,
            |by| async move {
                let id = crate::grpc::inbox::parse_ref(&body.item)?;
                let verdict = crate::grpc::inbox::fix::parse_verdict(body.verdict)?;
                let pool = &self.state.database;
                let outcome = features::fixes::acts::overrule(pool, id, verdict, Some(by))
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                did(outcome)?;
                Ok(crate::proto::OverruleFixResponse {})
            },
        )
        .await
    }

    async fn answer_fix_issue(
        &self,
        request: tonic::Request<crate::grpc::whole::public::AnswerFixIssueRequest>,
    ) -> Result<tonic::Response<crate::proto::AnswerFixIssueResponse>, tonic::Status> {
        let (metadata, _, body) = request.into_parts();
        let audit_body = serde_json::json!({
            "item": audited_ref(&body.item),
            "answer": body.answer.as_str_name(),
        });
        crate::grpc::audited::write_as(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Inbox, "AnswerFixIssue"),
            &audit_body,
            |by| async move {
                let id = crate::grpc::inbox::parse_ref(&body.item)?;
                let answer = crate::grpc::inbox::fix::parse_answer(body.answer)?;
                let opener = self.state.issue_opener.as_deref();
                let answering = features::fixes::acts::answer(
                    &self.state.database,
                    opener,
                    self.around(),
                    id,
                    answer,
                    Some(by),
                );
                let outcome = Box::pin(answering)
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                let issue = Some(crate::grpc::inbox::fix::answered(outcome)?);
                Ok(crate::proto::AnswerFixIssueResponse { issue })
            },
        )
        .await
    }
}
