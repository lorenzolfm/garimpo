use hmac::Mac as _;

pub const PAYLOAD_BYTES_MAX: usize = 64 * 1024;
pub const FINDINGS_MAX: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureCheck {
    Valid,
    EmptySecret,
    PayloadTooLarge,
    MalformedHeader,
    InvalidSignature,
}

#[must_use]
pub fn verify_grafana_signature(secret: &[u8], body: &[u8], header: &str) -> SignatureCheck {
    if secret.is_empty() {
        return SignatureCheck::EmptySecret;
    }
    if body.len() > PAYLOAD_BYTES_MAX {
        return SignatureCheck::PayloadTooLarge;
    }
    let Some(expected) = crate::fingerprint::decode_hex::<32>(header) else {
        return SignatureCheck::MalformedHeader;
    };
    let mut mac = <hmac::Hmac<sha2::Sha256> as hmac::KeyInit>::new_from_slice(secret)
        .unwrap_or_else(|_| unreachable!("HMAC accepts a key of any length"));
    mac.update(body);
    if mac.verify_slice(&expected).is_ok() {
        SignatureCheck::Valid
    } else {
        SignatureCheck::InvalidSignature
    }
}

#[derive(serde::Deserialize)]
struct RawNotification {
    alerts: Vec<NotificationAlert>,
}

#[derive(serde::Deserialize)]
struct NotificationAlert {
    #[serde(flatten)]
    fields: crate::sources::AlertFields,
    #[serde(flatten)]
    status: Status,
}

#[derive(serde::Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
enum Status {
    Firing,
    Resolved {
        #[serde(rename = "endsAt", with = "time::serde::rfc3339")]
        ends_at: time::OffsetDateTime,
    },
}

#[derive(Debug)]
pub struct Observation {
    pub finding: crate::finding::Finding,
    starts_at: time::OffsetDateTime,
    pub resolved_at: Option<time::OffsetDateTime>,
}

#[derive(Debug)]
pub struct Notification {
    observations: Vec<Observation>,
}

impl Notification {
    #[must_use]
    pub fn observations(&self) -> &[Observation] {
        &self.observations
    }
}

pub fn parse(
    body: &[u8],
    config: &crate::config::Config,
    now: time::OffsetDateTime,
) -> Result<Notification, crate::sources::SourceError> {
    if body.len() > PAYLOAD_BYTES_MAX {
        return Err(crate::sources::SourceError::TooLarge {
            bytes: body.len(),
            max: PAYLOAD_BYTES_MAX,
        });
    }
    let notification: RawNotification = serde_json::from_slice(body)
        .map_err(|error| crate::sources::SourceError::Json { message: error.to_string() })?;
    let mut observations: std::collections::BTreeMap<_, Observation> =
        std::collections::BTreeMap::new();
    for item in notification.alerts {
        let alert = item.fields.into_alert(crate::sources::AlertState::Active)?;
        let resolved_at = match item.status {
            Status::Firing => None,
            Status::Resolved { ends_at } if ends_at >= alert.starts_at => Some(ends_at),
            Status::Resolved { .. } => {
                return Err(crate::sources::SourceError::Json {
                    message: "endsAt precedes startsAt".to_owned(),
                });
            },
        };
        for probe in config.alert_probes() {
            let Some(finding) = crate::detect::alert_finding(probe, &alert, now, resolved_at)
            else {
                continue;
            };
            let fingerprint = finding.fingerprint();
            let next = Observation { finding, starts_at: alert.starts_at, resolved_at };
            match observations.entry(fingerprint) {
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert(next);
                },
                std::collections::btree_map::Entry::Occupied(mut entry) => {
                    let old = entry.get();
                    if (next.starts_at, next.resolved_at) > (old.starts_at, old.resolved_at) {
                        entry.insert(next);
                    }
                },
            }
            if observations.len() > FINDINGS_MAX {
                return Err(crate::sources::SourceError::TooMany {
                    what: "matched findings",
                    count: observations.len(),
                    max: FINDINGS_MAX,
                });
            }
        }
    }
    Ok(Notification { observations: observations.into_values().collect() })
}
