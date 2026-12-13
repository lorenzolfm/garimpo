use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

#[derive(Debug, Clone, diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::ci_pairing_tokens, check_for_backend(diesel::pg::Pg))]
pub struct PairingToken {
    pub id: crate::types::CiPairingTokenId,
    pub label: String,
    pub expires_at: time::OffsetDateTime,
    pub used_at: Option<time::OffsetDateTime>,
    pub used_by_machine_id: Option<crate::types::CiMachineId>,
    pub created_at: time::OffsetDateTime,
}

pub async fn create(
    connection: &mut crate::WriteConnection<'_>,
    token_blind_index: crate::types::BlindIndex<blind_index::PairingTokenBlindIndex>,
    token_sealed: crate::types::SealedBytea<seal::Sensitive>,
    label: &str,
    expires_at: time::OffsetDateTime,
) -> Result<PairingToken, crate::Error> {
    let now = connection.now();
    diesel::insert_into(crate::schema::ci_pairing_tokens::table)
        .values((
            crate::schema::ci_pairing_tokens::token_blind_index.eq(token_blind_index),
            crate::schema::ci_pairing_tokens::token_sealed.eq(token_sealed),
            crate::schema::ci_pairing_tokens::label.eq(label),
            crate::schema::ci_pairing_tokens::expires_at.eq(expires_at),
            crate::schema::ci_pairing_tokens::created_at.eq(now),
        ))
        .returning(PairingToken::as_select())
        .get_one(connection)
        .await
}

pub async fn find_by_blind_index(
    connection: &mut crate::ReadConnection<'_>,
    token_blind_index: &crate::types::BlindIndex<blind_index::PairingTokenBlindIndex>,
) -> Result<Option<PairingToken>, crate::Error> {
    crate::schema::ci_pairing_tokens::table
        .filter(crate::schema::ci_pairing_tokens::token_blind_index.eq(token_blind_index))
        .select(PairingToken::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn mark_used(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::CiPairingTokenId,
    machine_id: crate::types::CiMachineId,
) -> Result<(), crate::Error> {
    let now = connection.now();
    diesel::update(
        crate::schema::ci_pairing_tokens::table
            .find(id)
            .filter(crate::schema::ci_pairing_tokens::used_at.is_null()),
    )
    .set((
        crate::schema::ci_pairing_tokens::used_at.eq(Some(now)),
        crate::schema::ci_pairing_tokens::used_by_machine_id.eq(Some(machine_id)),
    ))
    .execute_one(connection)
    .await
}
