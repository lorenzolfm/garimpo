#![cfg(feature = "targets")]

pub mod assertion;
pub mod cargo_log;
pub mod cbor_differential;
pub mod cbor_reader;
pub mod cipher_keys;
pub mod cose_public_key;
pub mod forwarded;
pub mod garimpo_toml;
pub mod github_webhook;
pub mod handler_fields;
pub mod mcp_jsonrpc;
pub mod nix_cache_path;
pub mod password_hash;
pub mod registration;
pub mod relying_party;
pub mod seal_open;
pub mod telemetry_requests;
pub mod totp_codes;
mod webauthn_response;

pub type Target = fn(&[u8]);

pub const TARGETS: [(&str, Target); 18] = [
    ("assertion", crate::assertion::run),
    ("cargo_log", crate::cargo_log::run),
    ("cbor_differential", crate::cbor_differential::run),
    ("cbor_reader", crate::cbor_reader::run),
    ("cipher_keys", crate::cipher_keys::run),
    ("cose_public_key", crate::cose_public_key::run),
    ("forwarded", crate::forwarded::run),
    ("garimpo_toml", crate::garimpo_toml::run),
    ("github_webhook", crate::github_webhook::run),
    ("handler_fields", crate::handler_fields::run),
    ("mcp_jsonrpc", crate::mcp_jsonrpc::run),
    ("nix_cache_path", crate::nix_cache_path::run),
    ("password_hash", crate::password_hash::run),
    ("registration", crate::registration::run),
    ("relying_party", crate::relying_party::run),
    ("seal_open", crate::seal_open::run),
    ("telemetry_requests", crate::telemetry_requests::run),
    ("totp_codes", crate::totp_codes::run),
];
