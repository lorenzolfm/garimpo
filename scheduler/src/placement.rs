pub const PLACEMENT_SLOT_MEMORY_MIB: u32 = 2_048;
pub const PLACEMENT_SLOT_CORES_MILLICORES: u32 = 2_000;
pub const PLACEMENT_WARM_BONUS_TENTHS: u64 = 20;
pub const PLACEMENT_OWNER_PRESENT_DIVISOR: u64 = 2;

const _: () = assert!(PLACEMENT_SLOT_MEMORY_MIB > 0);
const _: () = assert!(PLACEMENT_SLOT_CORES_MILLICORES > 0);
const _: () = assert!(PLACEMENT_WARM_BONUS_TENTHS > 0);
const _: () = assert!(PLACEMENT_OWNER_PRESENT_DIVISOR > 1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlacementHeadroom {
    pub memory_mib: u32,
    pub cores_millicores: u32,
}

impl PlacementHeadroom {
    #[must_use]
    pub const fn fits(self, job: Self) -> bool {
        job.memory_mib <= self.memory_mib && job.cores_millicores <= self.cores_millicores
    }

    #[must_use]
    pub const fn after(self, job: Self) -> Self {
        Self {
            memory_mib: self.memory_mib.saturating_sub(job.memory_mib),
            cores_millicores: self.cores_millicores.saturating_sub(job.cores_millicores),
        }
    }

    #[must_use]
    pub fn job_slots_tenths(self) -> u64 {
        let memory = u64::from(self.memory_mib) * 10 / u64::from(PLACEMENT_SLOT_MEMORY_MIB);
        let cores =
            u64::from(self.cores_millicores) * 10 / u64::from(PLACEMENT_SLOT_CORES_MILLICORES);
        memory.min(cores)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PlacementScore(u64);

impl PlacementScore {
    #[must_use]
    pub fn new(left: PlacementHeadroom, owner_present: bool, warm_store: bool) -> Self {
        let slots = left.job_slots_tenths();
        let counted = if owner_present { slots / PLACEMENT_OWNER_PRESENT_DIVISOR } else { slots };
        assert!(counted <= slots);
        let bonus = if warm_store { PLACEMENT_WARM_BONUS_TENTHS } else { 0 };
        Self(counted + bonus)
    }

    #[must_use]
    pub const fn tenths(self) -> u64 {
        self.0
    }
}

impl std::fmt::Display for PlacementScore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}.{}", self.0 / 10, self.0 % 10)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PlacementRank {
    pub built: bool,
    pub score: Option<PlacementScore>,
    pub fallback: bool,
}

impl PlacementRank {
    #[must_use]
    pub fn yields_to(self, peer: Self) -> bool {
        peer.score.is_some() && peer > self
    }
}

#[cfg(test)]
mod tests {
    const fn room(memory_mib: u32, cores_millicores: u32) -> crate::PlacementHeadroom {
        crate::PlacementHeadroom { memory_mib, cores_millicores }
    }

    fn rank(tenths_of_slots: u32, fallback: bool) -> crate::PlacementRank {
        let left = room(tenths_of_slots * 2_048 / 10 + 1, tenths_of_slots * 200);
        let score = crate::PlacementScore::new(left, false, false);
        assert_eq!(score.tenths(), u64::from(tenths_of_slots));
        crate::PlacementRank { built: false, score: Some(score), fallback }
    }

    #[test]
    fn the_scarcer_dimension_sets_the_score() {
        assert_eq!(room(20_480, 4_000).job_slots_tenths(), 20);
        assert_eq!(room(3_072, 64_000).job_slots_tenths(), 15);
        assert_eq!(room(0, 64_000).job_slots_tenths(), 0);
    }

    #[test]
    fn an_owner_at_the_machine_halves_it_and_a_warm_store_adds_two_slots() {
        let left = room(20_480, 20_000);
        let score = |owner, warm| crate::PlacementScore::new(left, owner, warm).to_string();
        assert_eq!(score(false, false), "10.0");
        assert_eq!(score(true, false), "5.0");
        assert_eq!(score(false, true), "12.0");
        assert_eq!(score(true, true), "7.0");
    }

    #[test]
    fn only_a_strictly_better_known_peer_makes_the_asker_wait() {
        let unknown = crate::PlacementRank { built: false, score: None, fallback: false };
        let unknown_fallback = crate::PlacementRank { built: false, score: None, fallback: true };
        assert!(rank(30, false).yields_to(rank(31, false)));
        assert!(!rank(31, false).yields_to(rank(30, true)));
        assert!(!rank(30, false).yields_to(rank(30, false)));
        assert!(rank(30, false).yields_to(rank(30, true)));
        assert!(!rank(30, true).yields_to(rank(30, false)));
        assert!(unknown.yields_to(rank(0, false)));
        assert!(unknown_fallback.yields_to(rank(0, false)));
        assert!(!rank(0, false).yields_to(unknown_fallback));
        assert!(!unknown.yields_to(unknown_fallback));
    }

    #[test]
    fn the_worker_that_built_the_same_derivation_wins_over_any_score() {
        let builder = crate::PlacementRank { built: true, ..rank(1, false) };
        let silent_builder = crate::PlacementRank { score: None, ..builder };
        assert!(rank(90, true).yields_to(builder));
        assert!(!builder.yields_to(rank(90, true)));
        assert!(!rank(1, false).yields_to(silent_builder));
        assert!(builder.yields_to(crate::PlacementRank { built: true, ..rank(2, false) }));
    }
}
