#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockedCiSlotsSnapshot {
    pub blocked_ci_slots: u16,
    pub held_by: Option<String>,
}

#[must_use]
pub fn compute_batch_ci_slot_weight(
    memory_mib: u32,
    explicit_weight: Option<u32>,
    ci_slot_memory_mib: std::num::NonZeroU32,
    max_concurrency: std::num::NonZeroU16,
) -> u16 {
    assert!(
        ci_slot_memory_mib.get() >= crate::options::CI_SLOT_MEMORY_MIB_MIN,
        "ci_slot_memory_mib must satisfy CLI minimum"
    );
    assert!(
        max_concurrency.get() <= crate::options::MAX_CONCURRENCY_MAX,
        "max_concurrency must satisfy CLI maximum"
    );
    let max_blocked = max_concurrency.get().saturating_sub(1);
    let raw = explicit_weight.unwrap_or_else(|| {
        let excess = memory_mib.saturating_sub(crate::options::BATCH_SLOT_BASELINE_MEMORY_MIB);
        excess.div_ceil(ci_slot_memory_mib.get())
    });
    let bounded = u16::try_from(raw).unwrap_or(u16::MAX).min(max_blocked);
    assert!(bounded < max_concurrency.get(), "at least one CI slot must always stay available");
    bounded
}

#[derive(Debug, Clone)]
struct BatchHold {
    id: u64,
    weight: u16,
    held_by: String,
}

struct SlotPoolState {
    ci_in_flight: u16,
    batch_in_flight: u16,
    ci_concurrency_limit: u16,
    next_hold_id: u64,
    holds: Vec<BatchHold>,
}

impl SlotPoolState {
    fn blocked_ci_slots(&self, fixed_ci_slots: u16) -> u16 {
        let max_blocked = fixed_ci_slots.saturating_sub(1);
        let sum = self.holds.iter().fold(0_u16, |acc, hold| acc.saturating_add(hold.weight));
        let bounded = sum.min(max_blocked);
        assert!(bounded < fixed_ci_slots);
        bounded
    }

    fn available_ci_slots(&self, fixed_ci_slots: u16) -> u16 {
        let blocked = self.blocked_ci_slots(fixed_ci_slots);
        let available = if blocked > 0 {
            fixed_ci_slots.saturating_sub(blocked).max(1).min(self.ci_concurrency_limit.max(1))
        } else {
            self.ci_concurrency_limit.max(1)
        };
        assert!(available >= 1);
        available
    }

    fn snapshot(&self, fixed_ci_slots: u16) -> BlockedCiSlotsSnapshot {
        let blocked_ci_slots = self.blocked_ci_slots(fixed_ci_slots);
        let held_by = if blocked_ci_slots > 0 {
            self.holds.first().map(|hold| hold.held_by.clone())
        } else {
            None
        };
        BlockedCiSlotsSnapshot { blocked_ci_slots, held_by }
    }
}

pub struct SlotPool {
    max_ci_slots: u16,
    max_poller_slots: u16,
    batch_enabled: bool,
    state: std::sync::Mutex<SlotPoolState>,
    changed: tokio::sync::Notify,
    heartbeat_wake: tokio::sync::Notify,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PermitRole {
    Ci,
    Batch { hold_id: Option<u64> },
}

pub struct SlotPermit {
    pool: std::sync::Arc<SlotPool>,
    role: PermitRole,
}

impl SlotPool {
    #[must_use]
    pub fn new(max_ci_slots: std::num::NonZeroU16, batch_enabled: bool) -> std::sync::Arc<Self> {
        Self::with_poller_cap(max_ci_slots, max_ci_slots, batch_enabled)
    }

    #[must_use]
    pub fn with_poller_cap(
        max_ci_slots: std::num::NonZeroU16,
        max_poller_slots: std::num::NonZeroU16,
        batch_enabled: bool,
    ) -> std::sync::Arc<Self> {
        assert!(max_ci_slots.get() <= crate::options::MAX_CONCURRENCY_MAX);
        assert!(max_poller_slots.get() >= max_ci_slots.get());
        assert!(max_poller_slots.get() <= crate::options::MAX_CONCURRENCY_MAX);
        std::sync::Arc::new(Self {
            max_ci_slots: max_ci_slots.get(),
            max_poller_slots: max_poller_slots.get(),
            batch_enabled,
            state: std::sync::Mutex::new(SlotPoolState {
                ci_in_flight: 0,
                batch_in_flight: 0,
                ci_concurrency_limit: max_ci_slots.get(),
                next_hold_id: 0,
                holds: Vec::new(),
            }),
            changed: tokio::sync::Notify::new(),
            heartbeat_wake: tokio::sync::Notify::new(),
        })
    }

    pub fn set_ci_concurrency_limit(&self, limit: u16) -> Option<u16> {
        let clamped = limit.clamp(1, self.max_poller_slots);
        assert!(clamped >= 1);
        assert!(clamped <= self.max_poller_slots);
        let mut state = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.ci_concurrency_limit == clamped {
            return None;
        }
        state.ci_concurrency_limit = clamped;
        drop(state);
        self.changed.notify_waiters();
        Some(clamped)
    }

    #[must_use]
    pub fn blocked_snapshot(&self) -> BlockedCiSlotsSnapshot {
        let state = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        state.snapshot(self.max_ci_slots)
    }

    pub async fn wait_heartbeat_requested(&self) {
        self.heartbeat_wake.notified().await;
    }

    #[must_use]
    pub fn try_acquire_lease_permit(self: &std::sync::Arc<Self>) -> Option<SlotPermit> {
        let mut state = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let available_ci = state.available_ci_slots(self.max_ci_slots);
        if state.ci_in_flight < available_ci {
            state.ci_in_flight = state.ci_in_flight.saturating_add(1);
            return Some(SlotPermit { pool: std::sync::Arc::clone(self), role: PermitRole::Ci });
        }
        if self.batch_enabled && state.batch_in_flight == 0 {
            state.batch_in_flight = state.batch_in_flight.saturating_add(1);
            return Some(SlotPermit {
                pool: std::sync::Arc::clone(self),
                role: PermitRole::Batch { hold_id: None },
            });
        }
        None
    }

    pub async fn wait_for_lease_permit(
        self: &std::sync::Arc<Self>,
        shutdown: &tokio_util::sync::CancellationToken,
    ) -> Option<SlotPermit> {
        loop {
            if shutdown.is_cancelled() {
                return None;
            }
            let notified = self.changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if let Some(permit) = self.try_acquire_lease_permit() {
                return Some(permit);
            }
            tokio::select! {
                biased;
                () = shutdown.cancelled() => return None,
                () = notified => {},
            }
        }
    }
}

impl SlotPermit {
    pub fn into_ci(&mut self) {
        let mut state = self.pool.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match self.role {
            PermitRole::Ci => {},
            PermitRole::Batch { hold_id } => {
                assert!(state.batch_in_flight > 0, "batch permit must match batch_in_flight");
                state.batch_in_flight -= 1;
                if let Some(id) = hold_id {
                    state.holds.retain(|hold| hold.id != id);
                    self.pool.heartbeat_wake.notify_one();
                }
                state.ci_in_flight = state.ci_in_flight.saturating_add(1);
                self.role = PermitRole::Ci;
                drop(state);
                self.pool.changed.notify_waiters();
            },
        }
    }

    pub fn into_batch(&mut self, weight: u16, held_by: &str) -> u16 {
        assert!(!held_by.is_empty(), "batch slot holder label must not be empty");
        let clamped = weight.min(self.pool.max_ci_slots.saturating_sub(1));
        assert!(clamped < self.pool.max_ci_slots);
        let mut state = self.pool.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match self.role {
            PermitRole::Ci => {
                assert!(state.ci_in_flight > 0, "CI permit must match ci_in_flight");
                state.ci_in_flight -= 1;
                state.batch_in_flight = state.batch_in_flight.saturating_add(1);
            },
            PermitRole::Batch { hold_id } => {
                if let Some(id) = hold_id {
                    state.holds.retain(|hold| hold.id != id);
                }
            },
        }
        let next_hold_id = if clamped > 0 {
            state.next_hold_id = state.next_hold_id.wrapping_add(1);
            let id = state.next_hold_id;
            state.holds.push(BatchHold { id, weight: clamped, held_by: held_by.to_owned() });
            Some(id)
        } else {
            None
        };
        let blocked_after = state.blocked_ci_slots(self.pool.max_ci_slots);
        let available_after = state.available_ci_slots(self.pool.max_ci_slots);
        self.role = PermitRole::Batch { hold_id: next_hold_id };
        drop(state);
        if clamped > 0 {
            tracing::info!(
                blocked_ci_slots = blocked_after,
                max_ci_slots = self.pool.max_ci_slots,
                available_ci_slots = available_after,
                held_by = %held_by,
                "holding CI slots while heavy batch job runs"
            );
            self.pool.heartbeat_wake.notify_one();
        }
        self.pool.changed.notify_waiters();
        clamped
    }
}

impl Drop for SlotPermit {
    fn drop(&mut self) {
        let mut released_log: Option<(u16, String)> = None;
        {
            let mut state =
                self.pool.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            match self.role {
                PermitRole::Ci => {
                    assert!(state.ci_in_flight > 0, "CI permit must match ci_in_flight");
                    state.ci_in_flight -= 1;
                },
                PermitRole::Batch { hold_id } => {
                    assert!(state.batch_in_flight > 0, "batch permit must match batch_in_flight");
                    state.batch_in_flight -= 1;
                    if let Some(id) = hold_id
                        && let Some(pos) = state.holds.iter().position(|hold| hold.id == id)
                    {
                        let removed = state.holds.remove(pos);
                        released_log = Some((removed.weight, removed.held_by));
                    }
                },
            }
        }
        if let Some((released_ci_slots, held_by)) = released_log {
            tracing::info!(
                released_ci_slots,
                max_ci_slots = self.pool.max_ci_slots,
                held_by = %held_by,
                "released CI slots after batch job ended"
            );
            self.pool.heartbeat_wake.notify_one();
        }
        self.pool.changed.notify_waiters();
    }
}

#[cfg(test)]
mod tests {
    fn nz32(value: u32) -> std::num::NonZeroU32 {
        std::num::NonZeroU32::new(value).unwrap()
    }

    fn nz16(value: u16) -> std::num::NonZeroU16 {
        std::num::NonZeroU16::new(value).unwrap()
    }

    #[test]
    fn derives_weight_above_1gib_baseline_and_respects_overrides_and_bounds() {
        assert_eq!(
            crate::slots::compute_batch_ci_slot_weight(1_024, None, nz32(2_048), nz16(4)),
            0
        );
        assert_eq!(crate::slots::compute_batch_ci_slot_weight(512, None, nz32(2_048), nz16(4)), 0);
        assert_eq!(
            crate::slots::compute_batch_ci_slot_weight(1_025, None, nz32(2_048), nz16(4)),
            1
        );
        assert_eq!(
            crate::slots::compute_batch_ci_slot_weight(3_072, None, nz32(2_048), nz16(4)),
            1
        );
        assert_eq!(
            crate::slots::compute_batch_ci_slot_weight(4_096, None, nz32(2_048), nz16(4)),
            2
        );
        assert_eq!(
            crate::slots::compute_batch_ci_slot_weight(4_096, None, nz32(1_024), nz16(4)),
            3
        );
        assert_eq!(
            crate::slots::compute_batch_ci_slot_weight(16_384, None, nz32(1_024), nz16(4)),
            3
        );
        assert_eq!(
            crate::slots::compute_batch_ci_slot_weight(4_096, Some(0), nz32(1_024), nz16(4)),
            0
        );
        assert_eq!(
            crate::slots::compute_batch_ci_slot_weight(1_024, Some(3), nz32(2_048), nz16(4)),
            3
        );
        assert_eq!(
            crate::slots::compute_batch_ci_slot_weight(4_096, Some(10), nz32(2_048), nz16(4)),
            3
        );
        assert_eq!(
            crate::slots::compute_batch_ci_slot_weight(4_096, Some(3), nz32(1_024), nz16(1)),
            0
        );
    }

    #[test]
    fn slot_pool_blocks_ci_permits_during_heavy_batch_and_restores_on_drop() {
        let pool = crate::slots::SlotPool::new(nz16(4), true);
        let mut batch_permit = pool.try_acquire_lease_permit().unwrap();
        let held = batch_permit.into_batch(3, "mutation:garimpo-mutants");
        assert_eq!(held, 3);
        assert_eq!(
            pool.blocked_snapshot(),
            crate::slots::BlockedCiSlotsSnapshot {
                blocked_ci_slots: 3,
                held_by: Some("mutation:garimpo-mutants".to_owned()),
            }
        );

        let ci_one = pool.try_acquire_lease_permit().unwrap();
        assert!(pool.try_acquire_lease_permit().is_none());

        drop(batch_permit);
        assert_eq!(
            pool.blocked_snapshot(),
            crate::slots::BlockedCiSlotsSnapshot { blocked_ci_slots: 0, held_by: None }
        );

        let ci_two = pool.try_acquire_lease_permit().unwrap();
        let ci_three = pool.try_acquire_lease_permit().unwrap();
        let ci_four = pool.try_acquire_lease_permit().unwrap();
        let batch_slot = pool.try_acquire_lease_permit().unwrap();
        assert!(pool.try_acquire_lease_permit().is_none());
        drop((ci_one, ci_two, ci_three, ci_four, batch_slot));
    }

    #[test]
    fn running_ci_jobs_finish_without_underflow_when_heavy_batch_starts() {
        let pool = crate::slots::SlotPool::new(nz16(4), true);
        let ci1 = pool.try_acquire_lease_permit().unwrap();
        let ci2 = pool.try_acquire_lease_permit().unwrap();
        let ci3 = pool.try_acquire_lease_permit().unwrap();
        let ci4 = pool.try_acquire_lease_permit().unwrap();
        let mut batch = pool.try_acquire_lease_permit().unwrap();
        assert!(pool.try_acquire_lease_permit().is_none());

        assert_eq!(batch.into_batch(3, "mutation:garimpo-mutants"), 3);
        drop(ci1);
        assert!(pool.try_acquire_lease_permit().is_none());
        drop(ci2);
        assert!(pool.try_acquire_lease_permit().is_none());
        drop(ci3);
        assert!(pool.try_acquire_lease_permit().is_none());
        drop(ci4);
        let ci5 = pool.try_acquire_lease_permit().unwrap();
        assert!(pool.try_acquire_lease_permit().is_none());
        drop((ci5, batch));
    }

    #[tokio::test]
    async fn concurrent_tasks_hold_at_most_one_ci_slot_during_weight_three_batch_then_four() {
        let pool = crate::slots::SlotPool::new(nz16(4), true);
        let shutdown = tokio_util::sync::CancellationToken::new();

        let mut batch_permit = pool.wait_for_lease_permit(&shutdown).await.unwrap();
        assert_eq!(batch_permit.into_batch(3, "mutation:garimpo-mutants"), 3);

        let active_ci = std::sync::Arc::new(std::sync::atomic::AtomicU16::new(0));
        let peak_ci_during_batch = std::sync::Arc::new(std::sync::atomic::AtomicU16::new(0));
        let mut during_batch = tokio::task::JoinSet::new();
        for _ in 0..4 {
            let pool = std::sync::Arc::clone(&pool);
            let shutdown = shutdown.clone();
            let active_ci = std::sync::Arc::clone(&active_ci);
            let peak = std::sync::Arc::clone(&peak_ci_during_batch);
            during_batch.spawn(async move {
                let mut permit = pool.wait_for_lease_permit(&shutdown).await.unwrap();
                permit.into_ci();
                let now = active_ci.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                peak.fetch_max(now, std::sync::atomic::Ordering::SeqCst);
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                active_ci.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                drop(permit);
            });
        }
        while let Some(joined) = during_batch.join_next().await {
            joined.unwrap();
        }
        assert_eq!(peak_ci_during_batch.load(std::sync::atomic::Ordering::SeqCst), 1);

        drop(batch_permit);

        let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(4));
        let mut after_batch = tokio::task::JoinSet::new();
        for _ in 0..4 {
            let pool = std::sync::Arc::clone(&pool);
            let shutdown = shutdown.clone();
            let barrier = std::sync::Arc::clone(&barrier);
            after_batch.spawn(async move {
                let mut permit = pool.wait_for_lease_permit(&shutdown).await.unwrap();
                permit.into_ci();
                barrier.wait().await;
                drop(permit);
            });
        }
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while let Some(joined) = after_batch.join_next().await {
                joined.unwrap();
            }
        })
        .await
        .expect("all 4 CI slots must run concurrently once the batch job ends");
    }

    #[test]
    fn dynamic_build_concurrency_scales_up_rolls_back_and_respects_heavy_batch_holds() {
        let pool = crate::slots::SlotPool::with_poller_cap(nz16(4), nz16(16), true);
        let p1 = pool.try_acquire_lease_permit().unwrap();
        let p2 = pool.try_acquire_lease_permit().unwrap();
        let p3 = pool.try_acquire_lease_permit().unwrap();
        let p4 = pool.try_acquire_lease_permit().unwrap();
        let mut batch = pool.try_acquire_lease_permit().unwrap();
        assert!(pool.try_acquire_lease_permit().is_none());

        assert_eq!(pool.set_ci_concurrency_limit(8), Some(8));
        assert_eq!(pool.set_ci_concurrency_limit(8), None);
        let p5 = pool.try_acquire_lease_permit().unwrap();
        let p6 = pool.try_acquire_lease_permit().unwrap();
        let p7 = pool.try_acquire_lease_permit().unwrap();
        let p8 = pool.try_acquire_lease_permit().unwrap();
        assert!(pool.try_acquire_lease_permit().is_none());

        assert_eq!(pool.set_ci_concurrency_limit(4), Some(4));
        assert!(pool.try_acquire_lease_permit().is_none());
        drop((p5, p6, p7, p8));
        assert!(pool.try_acquire_lease_permit().is_none());

        assert_eq!(batch.into_batch(3, "mutation:garimpo-mutants"), 3);
        drop((p1, p2, p3, p4));
        let held_ci = pool.try_acquire_lease_permit().unwrap();
        assert!(
            pool.try_acquire_lease_permit().is_none(),
            "heavy batch hold must cap CI permits at max_concurrency - blocked even if raised"
        );
        drop((held_ci, batch));
    }
}
