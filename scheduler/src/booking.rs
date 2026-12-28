#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BookingConflict {
    pub capacity_unit_id: crate::types::CapacityUnitId,
    pub conflicting_slot_id: crate::types::SlotId,
    pub conflicting_window: crate::types::TimeWindow,
    pub candidate_window: crate::types::TimeWindow,
}

impl std::fmt::Display for BookingConflict {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "capacity unit {} is already booked by slot {}",
            self.capacity_unit_id, self.conflicting_slot_id,
        )
    }
}

impl std::error::Error for BookingConflict {}

pub fn can_book(
    existing_slots: &[crate::types::BookedSlot],
    candidate: &crate::types::BookingCandidate,
) -> Result<(), BookingConflict> {
    assert!(existing_slots.len() <= crate::types::SLOTS_MAX);

    let conflict = existing_slots
        .iter()
        .filter(|slot| {
            slot.status.holds_reservation()
                && slot.capacity_unit_id == candidate.capacity_unit_id
                && slot.window.overlaps(candidate.window)
        })
        .min_by_key(|slot| (slot.window.starts_at(), slot.window.ends_at(), slot.id));

    match conflict {
        Some(slot) => {
            assert!(slot.status.holds_reservation());
            assert_eq!(slot.capacity_unit_id, candidate.capacity_unit_id);
            assert!(slot.window.overlaps(candidate.window));
            Err(BookingConflict {
                capacity_unit_id: candidate.capacity_unit_id.clone(),
                conflicting_slot_id: slot.id,
                conflicting_window: slot.window,
                candidate_window: candidate.window,
            })
        },
        None => Ok(()),
    }
}
