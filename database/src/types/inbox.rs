crate::types::ci::sql_enum! {
    pub InboxGrade as crate::schema::sql_types::InboxGrade, "an", "inbox_grade" {
        Low => "low",
        Medium => "medium",
        High => "high",
        Critical => "critical",
    }
}
