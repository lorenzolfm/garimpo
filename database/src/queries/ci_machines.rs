use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const LIST_LIMIT_MAX: u16 = 200;

#[derive(Debug, Clone, diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::ci_machines, check_for_backend(diesel::pg::Pg))]
pub struct Machine {
    pub id: crate::types::CiMachineId,
    pub public_id: crate::types::Uuidv7,
    pub name: String,
    pub os: String,
    pub arch: String,
    pub nix_system: String,
    pub cpu_cores: crate::types::PositiveInteger,
    pub last_heartbeat_at: time::OffsetDateTime,
    pub created_at: time::OffsetDateTime,
}

pub struct NewMachine<'a> {
    pub name: &'a str,
    pub os: &'a str,
    pub arch: &'a str,
    pub nix_system: &'a str,
    pub cpu_cores: crate::types::PositiveInteger,
    pub credential_blind_index: crate::types::BlindIndex<blind_index::WorkerCredentialBlindIndex>,
    pub credential_sealed: crate::types::SealedBytea<seal::Sensitive>,
}

pub async fn create(
    connection: &mut crate::WriteConnection<'_>,
    machine: NewMachine<'_>,
) -> Result<Machine, crate::Error> {
    let now = connection.now();
    let public_id = crate::types::Uuidv7::new(now);
    diesel::insert_into(crate::schema::ci_machines::table)
        .values((
            crate::schema::ci_machines::public_id.eq(public_id),
            crate::schema::ci_machines::name.eq(machine.name),
            crate::schema::ci_machines::os.eq(machine.os),
            crate::schema::ci_machines::arch.eq(machine.arch),
            crate::schema::ci_machines::nix_system.eq(machine.nix_system),
            crate::schema::ci_machines::cpu_cores.eq(machine.cpu_cores),
            crate::schema::ci_machines::credential_blind_index.eq(machine.credential_blind_index),
            crate::schema::ci_machines::credential_sealed.eq(machine.credential_sealed),
            crate::schema::ci_machines::last_heartbeat_at.eq(now),
            crate::schema::ci_machines::created_at.eq(now),
        ))
        .returning(Machine::as_select())
        .get_one(connection)
        .await
}

pub async fn find_by_credential(
    connection: &mut crate::ReadConnection<'_>,
    credential_blind_index: &crate::types::BlindIndex<blind_index::WorkerCredentialBlindIndex>,
) -> Result<Option<Machine>, crate::Error> {
    crate::schema::ci_machines::table
        .filter(crate::schema::ci_machines::credential_blind_index.eq(credential_blind_index))
        .select(Machine::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn find_by_name(
    connection: &mut crate::ReadConnection<'_>,
    name: &str,
) -> Result<Option<Machine>, crate::Error> {
    crate::schema::ci_machines::table
        .filter(crate::schema::ci_machines::name.eq(name))
        .select(Machine::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn record_heartbeat(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::CiMachineId,
    os: &str,
    arch: &str,
    nix_system: &str,
    cpu_cores: crate::types::PositiveInteger,
) -> Result<Machine, crate::Error> {
    let now = connection.now();
    diesel::update(crate::schema::ci_machines::table.find(id))
        .set((
            crate::schema::ci_machines::os.eq(os),
            crate::schema::ci_machines::arch.eq(arch),
            crate::schema::ci_machines::nix_system.eq(nix_system),
            crate::schema::ci_machines::cpu_cores.eq(cpu_cores),
            crate::schema::ci_machines::last_heartbeat_at.eq(now),
        ))
        .returning(Machine::as_select())
        .get_one(connection)
        .await
}

pub async fn list(
    connection: &mut crate::ReadConnection<'_>,
    limit: u16,
) -> Result<Vec<Machine>, crate::Error> {
    let limit = std::num::NonZeroU16::new(limit.min(LIST_LIMIT_MAX))
        .unwrap_or(std::num::NonZeroU16::MIN);
    crate::schema::ci_machines::table
        .order_by((
            crate::schema::ci_machines::last_heartbeat_at.desc(),
            crate::schema::ci_machines::id.asc(),
        ))
        .select(Machine::as_select())
        .load_up_to(connection, limit)
        .await
}
