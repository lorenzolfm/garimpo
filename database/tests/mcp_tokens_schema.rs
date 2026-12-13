fn constraint(error: &tokio_postgres::Error) -> Option<&str> {
    error.as_db_error().and_then(tokio_postgres::error::DbError::constraint)
}

#[tokio::test]
async fn mcp_tokens_enforces_ttl_bounds_revocation_state_immutability_and_active_name_uniqueness() {
    let test_database = database::testing::test_database().await;
    let (client, connection) =
        tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);

    let over_ttl = client
        .execute(
            "INSERT INTO mcp_tokens (public_id, name, scope, token_sha256, created_at, expires_at)
             VALUES (
               '01900000-0000-7000-8000-000000000001'::uuidv7,
               'claude-desktop',
               'read',
               decode(repeat('aa', 32), 'hex'),
               now(),
               now() + INTERVAL '30 days 1 second'
             )",
            &[],
        )
        .await
        .unwrap_err();
    assert_eq!(constraint(&over_ttl), Some("mcp_tokens_ttl_bounded"));

    let subsecond_ttl = client
        .execute(
            "INSERT INTO mcp_tokens (public_id, name, scope, token_sha256, created_at, expires_at)
             VALUES (
               '01900000-0000-7000-8000-000000000002'::uuidv7,
               'claude-desktop',
               'read',
               decode(repeat('bb', 32), 'hex'),
               now(),
               now() + INTERVAL '500 milliseconds'
             )",
            &[],
        )
        .await
        .unwrap_err();
    assert_eq!(constraint(&subsecond_ttl), Some("mcp_tokens_ttl_bounded"));

    let active_no_hash = client
        .execute(
            "INSERT INTO mcp_tokens (public_id, name, scope, token_sha256, created_at, expires_at)
             VALUES (
               '01900000-0000-7000-8000-000000000003'::uuidv7,
               'claude-desktop',
               'read',
               NULL,
               now(),
               now() + INTERVAL '1 day'
             )",
            &[],
        )
        .await
        .unwrap_err();
    assert_eq!(constraint(&active_no_hash), Some("mcp_tokens_revocation_state"));

    client
        .execute(
            "INSERT INTO mcp_tokens (public_id, name, scope, token_sha256, created_at, expires_at)
             VALUES (
               '01900000-0000-7000-8000-000000000010'::uuidv7,
               'claude-desktop',
               'read',
               decode(repeat('11', 32), 'hex'),
               now(),
               now() + INTERVAL '30 days'
             )",
            &[],
        )
        .await
        .unwrap();

    let duplicate_active = client
        .execute(
            "INSERT INTO mcp_tokens (public_id, name, scope, token_sha256, created_at, expires_at)
             VALUES (
               '01900000-0000-7000-8000-000000000011'::uuidv7,
               'claude-desktop',
               'read',
               decode(repeat('22', 32), 'hex'),
               now(),
               now() + INTERVAL '7 days'
             )",
            &[],
        )
        .await
        .unwrap_err();
    assert_eq!(constraint(&duplicate_active), Some("mcp_tokens_name_unique_active"));

    let rotate_hash = client
        .execute(
            "UPDATE mcp_tokens SET token_sha256 = decode(repeat('33', 32), 'hex')
             WHERE name = 'claude-desktop'",
            &[],
        )
        .await
        .unwrap_err();
    assert_eq!(constraint(&rotate_hash), Some("mcp_tokens_immutable"));

    let extend_expiry = client
        .execute(
            "UPDATE mcp_tokens SET expires_at = expires_at + INTERVAL '1 second'
             WHERE name = 'claude-desktop'",
            &[],
        )
        .await
        .unwrap_err();
    assert_eq!(constraint(&extend_expiry), Some("mcp_tokens_immutable"));

    let mutate_id = client
        .execute("UPDATE mcp_tokens SET id = id + 1 WHERE name = 'claude-desktop'", &[])
        .await
        .unwrap_err();
    assert_eq!(
        mutate_id.as_db_error().map(|error| error.code().code()),
        Some("428C9"),
        "{mutate_id}"
    );

    client
        .execute(
            "UPDATE mcp_tokens SET revoked_at = now(), token_sha256 = NULL
             WHERE name = 'claude-desktop'",
            &[],
        )
        .await
        .unwrap();

    let mutate_revoked = client
        .execute(
            "UPDATE mcp_tokens SET revoked_at = NULL, token_sha256 = decode(repeat('44', 32), 'hex')
             WHERE name = 'claude-desktop'",
            &[],
        )
        .await
        .unwrap_err();
    assert_eq!(constraint(&mutate_revoked), Some("mcp_tokens_immutable"));

    client
        .execute(
            "INSERT INTO mcp_tokens (public_id, name, scope, token_sha256, created_at, expires_at)
             VALUES (
               '01900000-0000-7000-8000-000000000012'::uuidv7,
               'claude-desktop',
               'read',
               decode(repeat('55', 32), 'hex'),
               now(),
               now() + INTERVAL '7 days'
             )",
            &[],
        )
        .await
        .unwrap();
}
