#[rustfmt::skip]
#[allow(
    clippy::allow_attributes,
    clippy::wildcard_imports,
    reason = "diesel::table! writes a wildcard import for each table, and with no table an \
              `expect` would go unfulfilled"
)]
pub mod schema;

mod joins;
pub mod listen;
mod shape;
pub mod sql_functions;
pub mod types;

pub use database_runtime::Error;
pub use database_runtime::Run;
pub use database_runtime::TransactionAt;
pub use database_runtime::WriteConnection;
