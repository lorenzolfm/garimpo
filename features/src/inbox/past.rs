type Fingerprint = database::types::sentinel::SentinelFingerprint;

pub(crate) struct Pasts {
    completed: std::collections::BTreeMap<Fingerprint, time::OffsetDateTime>,
    choices: std::collections::BTreeMap<Fingerprint, sentinel::grade::Choice>,
    pub(crate) checked: crate::fixes::view::Checked,
}

impl Pasts {
    pub(crate) async fn load(
        connection: &mut database::ReadConnection<'_>,
        fingerprints: &[Fingerprint],
    ) -> Result<Self, database::Error> {
        let checked =
            crate::fixes::view::Checked::load(connection, database::queries::inbox::Kind::Finding)
                .await?;
        Self::load_with_checked(connection, fingerprints, checked).await
    }

    pub(crate) async fn load_with_checked(
        connection: &mut database::ReadConnection<'_>,
        fingerprints: &[Fingerprint],
        checked: crate::fixes::view::Checked,
    ) -> Result<Self, database::Error> {
        assert_eq!(checked.kind(), database::queries::inbox::Kind::Finding);
        if fingerprints.is_empty() {
            return Ok(Self {
                completed: std::collections::BTreeMap::new(),
                choices: std::collections::BTreeMap::new(),
                checked,
            });
        }
        let kind = database::queries::inbox::Kind::Finding;
        let completed = database::queries::inbox::last_completed(connection, fingerprints)
            .await?
            .into_iter()
            .map(|row| (row.fingerprint, row.happened_at))
            .collect();
        let choices = database::queries::inbox::last_regrades(connection, kind)
            .await?
            .into_iter()
            .filter_map(|regrade| {
                let choice = crate::inbox::item::choice_of(&regrade)?;
                match regrade.item {
                    database::queries::inbox::Item::Finding(fingerprint) => {
                        Some((fingerprint, choice))
                    },
                    database::queries::inbox::Item::Insight(_)
                    | database::queries::inbox::Item::Suggestion(_) => None,
                }
            })
            .collect();
        Ok(Self { completed, choices, checked })
    }

    pub(crate) fn of(&self, fingerprint: &Fingerprint) -> sentinel::grade::Past {
        let id = database::queries::inbox::Item::Finding(fingerprint.clone());
        sentinel::grade::Past {
            completed_at: self.completed.get(fingerprint).copied(),
            failed_fix: self.checked.failed_fix(&id),
            choice: self.choices.get(fingerprint).copied(),
        }
    }
}
