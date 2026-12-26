crate::types::diesel_macros::sql_enum! {
    pub PauseCause as crate::schema::sql_types::MergeQueuePauseCause, "merge_queue_pause_cause" {
        WorkFailed => "work_failed",
        ClientTreeDiffers => "client_tree_differs",
        LandedTreeDiffers => "landed_tree_differs",
        MainKeptMoving => "main_kept_moving",
        RuleMissing => "rule_missing",
        MainIsRed => "main_is_red",
    }
}

impl From<merge_queue::PauseCause> for PauseCause {
    fn from(cause: merge_queue::PauseCause) -> Self {
        match cause {
            merge_queue::PauseCause::WorkFailed => Self::WorkFailed,
            merge_queue::PauseCause::ClientTreeDiffers => Self::ClientTreeDiffers,
            merge_queue::PauseCause::LandedTreeDiffers => Self::LandedTreeDiffers,
            merge_queue::PauseCause::MainKeptMoving => Self::MainKeptMoving,
            merge_queue::PauseCause::RuleMissing => Self::RuleMissing,
            merge_queue::PauseCause::MainIsRed => Self::MainIsRed,
        }
    }
}

impl From<PauseCause> for merge_queue::PauseCause {
    fn from(cause: PauseCause) -> Self {
        match cause {
            PauseCause::WorkFailed => Self::WorkFailed,
            PauseCause::ClientTreeDiffers => Self::ClientTreeDiffers,
            PauseCause::LandedTreeDiffers => Self::LandedTreeDiffers,
            PauseCause::MainKeptMoving => Self::MainKeptMoving,
            PauseCause::RuleMissing => Self::RuleMissing,
            PauseCause::MainIsRed => Self::MainIsRed,
        }
    }
}

crate::types::diesel_macros::sql_enum! {
    pub LeaveReason as crate::schema::sql_types::MergeQueueLeaveReason,
    "merge_queue_leave_reason" {
        Landed => "landed",
        Failed => "failed",
        Conflict => "conflict",
        Changed => "changed",
        Closed => "closed",
        Withdrawn => "withdrawn",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub GiveUpCause as crate::schema::sql_types::MergeQueueGiveUpCause,
    "merge_queue_give_up_cause" {
        MainMoved => "main_moved",
        EntryLeft => "entry_left",
        NothingLands => "nothing_lands",
        MainIsRed => "main_is_red",
        ClientTreeDiffers => "client_tree_differs",
    }
}

impl From<merge_queue::GiveUp> for GiveUpCause {
    fn from(cause: merge_queue::GiveUp) -> Self {
        match cause {
            merge_queue::GiveUp::MainMoved => Self::MainMoved,
            merge_queue::GiveUp::EntryLeft => Self::EntryLeft,
            merge_queue::GiveUp::NothingLands => Self::NothingLands,
            merge_queue::GiveUp::MainIsRed => Self::MainIsRed,
            merge_queue::GiveUp::ClientTreeDiffers => Self::ClientTreeDiffers,
        }
    }
}

crate::types::diesel_macros::sql_enum! {
    pub RunResult as crate::schema::sql_types::MergeQueueRunResult, "merge_queue_run_result" {
        Passed => "passed",
        Failed => "failed",
    }
}

impl From<merge_queue::RunResult> for RunResult {
    fn from(result: merge_queue::RunResult) -> Self {
        match result {
            merge_queue::RunResult::Passed => Self::Passed,
            merge_queue::RunResult::Failed => Self::Failed,
        }
    }
}

impl From<RunResult> for merge_queue::RunResult {
    fn from(result: RunResult) -> Self {
        match result {
            RunResult::Passed => Self::Passed,
            RunResult::Failed => Self::Failed,
        }
    }
}
