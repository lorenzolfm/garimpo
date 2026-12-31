crate::types::diesel_macros::sql_enum! {
    pub InboxGrade as crate::schema::sql_types::InboxGrade, "an", "inbox_grade" {
        Low => "low",
        Medium => "medium",
        High => "high",
        Critical => "critical",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub InboxDeed as crate::schema::sql_types::InboxDeed, "an", "inbox_deed" {
        Start => "start",
        Archive => "archive",
        Heart => "heart",
        Unheart => "unheart",
        Snooze => "snooze",
        Unmute => "unmute",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub CheckSource as crate::schema::sql_types::CheckSource, "a", "check_source" {
        Sentinel => "sentinel",
        Insights => "insights",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub ArchiveReason as crate::schema::sql_types::ArchiveReason, "an", "archive_reason" {
        NotWorthIt => "not_worth_it",
        Expected => "expected",
        Wrong => "wrong",
    }
}
