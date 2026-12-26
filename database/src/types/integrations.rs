pub const INTEGRATION_REQUEST_BYTES_MAX: usize = 4_096;
pub const DATABASE_COLUMN_NAME_BYTES_MAX: usize = 63;

crate::types::diesel_macros::sql_enum! {
    pub IntegrationKind as crate::schema::sql_types::IntegrationKind, "an", "integration_kind" {
        Postgres => "postgres",
        Github => "github",
        Site => "site",
        SiteAudit => "site_audit",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub IntegrationReadOutcome as crate::schema::sql_types::IntegrationReadOutcome,
    "an", "integration_read_outcome" {
        Answered => "answered",
        Refused => "refused",
        Failed => "failed",
    }
}

crate::types::diesel_macros::validated_text_domain!(
    IntegrationRequest as "integration_request" over IntegrationRequest,
    check: check_integration_request
);

fn check_integration_request(value: &str) -> Result<(), &'static str> {
    if value.is_empty() || value.len() > INTEGRATION_REQUEST_BYTES_MAX {
        return Err("must be 1..=4096 bytes");
    }
    if value.contains('\0') {
        return Err("must not contain NUL bytes");
    }
    Ok(())
}

crate::types::diesel_macros::validated_text_domain!(
    DatabaseColumnName as "database_column_name" over DatabaseColumnName,
    check: check_database_column_name
);

fn check_database_column_name(value: &str) -> Result<(), &'static str> {
    if value.is_empty() || value.len() > DATABASE_COLUMN_NAME_BYTES_MAX {
        return Err("must be 1..=63 bytes");
    }
    if value.bytes().any(|byte| byte.is_ascii_control()) {
        return Err("must not contain control characters");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_request_and_a_column_name_have_bounds() {
        let request =
            |text: &str| crate::types::integrations::IntegrationRequest::try_from(text).is_ok();
        assert!(request("SELECT 1\n"));
        assert!(!request(""));
        assert!(!request("SELECT\0"));
        assert!(request(&"x".repeat(4_096)));
        assert!(!request(&"x".repeat(4_097)));
        let column =
            |text: &str| crate::types::integrations::DatabaseColumnName::try_from(text).is_ok();
        assert!(column("?column?"));
        assert!(!column(""));
        assert!(!column("two\nlines"));
        assert!(column(&"x".repeat(63)));
        assert!(!column(&"x".repeat(64)));
    }
}
