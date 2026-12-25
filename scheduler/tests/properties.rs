fn runner() -> proptest::test_runner::TestRunner {
    proptest::test_runner::TestRunner::new(proptest::test_runner::Config {
        failure_persistence: None,
        ..proptest::test_runner::Config::default()
    })
}

fn ts(seconds: i64) -> time::OffsetDateTime {
    match time::OffsetDateTime::from_unix_timestamp(1_700_000_000 + seconds) {
        Ok(instant) => instant,
        Err(error) => unreachable!("valid unix timestamp in test: {error}"),
    }
}

fn unit_strategy() -> impl proptest::strategy::Strategy<Value = scheduler::CapacityUnitId> {
    use proptest::strategy::Strategy as _;
    proptest::sample::select(vec!["unit-a", "unit-b", "unit-c"]).prop_map(|name| {
        match scheduler::CapacityUnitId::new(name) {
            Ok(id) => id,
            Err(error) => unreachable!("valid unit id in test: {error}"),
        }
    })
}

fn status_strategy() -> impl proptest::strategy::Strategy<Value = scheduler::SlotStatus> {
    proptest::sample::select(vec![
        scheduler::SlotStatus::Scheduled,
        scheduler::SlotStatus::Active,
        scheduler::SlotStatus::Completed,
        scheduler::SlotStatus::Cancelled,
    ])
}

fn kind_strategy() -> impl proptest::strategy::Strategy<Value = scheduler::TestKind> {
    proptest::sample::select(vec![scheduler::TestKind::Fuzz, scheduler::TestKind::Mutation])
}

fn window_strategy(
    max_start: i64,
    max_len: i64,
) -> impl proptest::strategy::Strategy<Value = scheduler::TimeWindow> {
    use proptest::strategy::Strategy as _;
    (0_i64..=max_start, 1_i64..=max_len).prop_map(|(start, len)| {
        match scheduler::TimeWindow::new(ts(start), ts(start + len)) {
            Ok(window) => window,
            Err(error) => unreachable!("valid window in test: {error}"),
        }
    })
}

fn booked_slot_strategy() -> impl proptest::strategy::Strategy<Value = scheduler::BookedSlot> {
    use proptest::strategy::Strategy as _;
    (
        1_i64..=500,
        unit_strategy(),
        1_i64..=20,
        kind_strategy(),
        window_strategy(1_000, 300),
        status_strategy(),
    )
        .prop_map(|(id, capacity_unit_id, project_id, kind, window, status)| {
            scheduler::BookedSlot {
                id: scheduler::SlotId::new(id),
                capacity_unit_id,
                project_id: scheduler::ProjectId::new(project_id),
                kind,
                window,
                status,
            }
        })
}

fn candidate_for(slot: &scheduler::BookedSlot) -> scheduler::BookingCandidate {
    scheduler::BookingCandidate::new(slot.capacity_unit_id.clone(), slot.window)
}

#[test]
fn can_book_rejects_overlaps_admits_adjacent_and_is_order_independent() {
    let strategy = (
        proptest::collection::vec(booked_slot_strategy(), 0..25),
        booked_slot_strategy(),
        proptest::collection::vec(0_usize..100, 0..25),
    );

    runner()
        .run(&strategy, |(existing, candidate_slot, perm_keys)| {
            let candidate = candidate_for(&candidate_slot);
            let result = scheduler::can_book(&existing, &candidate);

            let expected_conflict = existing.iter().any(|slot| {
                !slot.status.is_cancelled()
                    && slot.capacity_unit_id == candidate.capacity_unit_id
                    && slot.window.starts_at() < candidate.window.ends_at()
                    && candidate.window.starts_at() < slot.window.ends_at()
            });
            proptest::prop_assert_eq!(result.is_err(), expected_conflict);

            let mut reversed = existing.clone();
            reversed.reverse();
            proptest::prop_assert_eq!(&result, &scheduler::can_book(&reversed, &candidate));

            let mut indexed: Vec<(usize, scheduler::BookedSlot)> = existing
                .iter()
                .enumerate()
                .map(|(index, slot)| {
                    let key = perm_keys.get(index).copied().unwrap_or(index);
                    (key, slot.clone())
                })
                .collect();
            indexed.sort_by_key(|(key, _)| *key);
            let shuffled: Vec<scheduler::BookedSlot> =
                indexed.into_iter().map(|(_, slot)| slot).collect();
            proptest::prop_assert_eq!(&result, &scheduler::can_book(&shuffled, &candidate));

            let adjacent_window = scheduler::TimeWindow::new(
                candidate.window.ends_at(),
                candidate.window.ends_at() + time::Duration::seconds(60),
            )
            .unwrap();
            let adjacent_slot = scheduler::BookedSlot {
                id: scheduler::SlotId::new(candidate_slot.id.get() + 1_000),
                window: adjacent_window,
                ..candidate_slot.clone()
            };
            proptest::prop_assert_eq!(
                scheduler::can_book(
                    std::slice::from_ref(&candidate_slot),
                    &candidate_for(&adjacent_slot),
                ),
                Ok(())
            );
            proptest::prop_assert_eq!(
                scheduler::can_book(std::slice::from_ref(&adjacent_slot), &candidate),
                Ok(())
            );

            Ok(())
        })
        .unwrap();
}

#[test]
fn allocate_fuzz_slices_conserves_budget_balances_fairly_and_is_order_independent() {
    use proptest::strategy::Strategy as _;

    let target_ids =
        proptest::collection::vec((1_i64..=40).prop_map(scheduler::TargetId::new), 1..25);
    let strategy = (0_u32..=100_000, target_ids);

    runner()
        .run(&strategy, |(remaining_seconds, targets)| {
            let slices = scheduler::allocate_fuzz_slices(remaining_seconds, &targets);
            let unique: std::collections::BTreeSet<scheduler::TargetId> =
                targets.iter().copied().collect();

            proptest::prop_assert_eq!(slices.len(), unique.len());

            let returned_ids: Vec<scheduler::TargetId> = slices.iter().map(|&(id, _)| id).collect();
            let sorted_unique: Vec<scheduler::TargetId> = unique.iter().copied().collect();
            proptest::prop_assert_eq!(returned_ids, sorted_unique);

            let total: u64 = slices.iter().map(|&(_, secs)| u64::from(secs)).sum();
            proptest::prop_assert_eq!(total, u64::from(remaining_seconds));

            let min_slice = slices.iter().map(|&(_, secs)| secs).min().unwrap();
            let max_slice = slices.iter().map(|&(_, secs)| secs).max().unwrap();
            proptest::prop_assert!(max_slice - min_slice <= 1);

            if u64::from(remaining_seconds) >= u64::try_from(unique.len()).unwrap() {
                proptest::prop_assert!(min_slice >= 1);
            }

            let mut reversed = targets.clone();
            reversed.reverse();
            proptest::prop_assert_eq!(
                &slices,
                &scheduler::allocate_fuzz_slices(remaining_seconds, &reversed)
            );

            let crashed = *unique.iter().next().unwrap();
            let elapsed_on_crashed = min_slice / 2;
            let progress: Vec<scheduler::FuzzTargetProgress> = unique
                .iter()
                .map(|&target_id| scheduler::FuzzTargetProgress {
                    target_id,
                    state: if target_id == crashed {
                        scheduler::TargetState::Running
                    } else {
                        scheduler::TargetState::Pending
                    },
                    elapsed_seconds: if target_id == crashed { elapsed_on_crashed } else { 0 },
                })
                .collect();
            let redistributed =
                scheduler::redistribute_after_crash(remaining_seconds, &progress, crashed);
            proptest::prop_assert!(redistributed.iter().all(|&(id, _)| id != crashed));
            if unique.len() > 1 {
                let redistributed_sum: u64 =
                    redistributed.iter().map(|&(_, secs)| u64::from(secs)).sum();
                proptest::prop_assert_eq!(
                    redistributed_sum,
                    u64::from(remaining_seconds.saturating_sub(elapsed_on_crashed))
                );
            } else {
                proptest::prop_assert!(redistributed.is_empty());
            }

            Ok(())
        })
        .unwrap();
}

#[test]
fn plan_tick_transitions_cleanly_through_lifecycle_without_exceeding_capacity() {
    let slot_specs = proptest::collection::vec(
        (unit_strategy(), kind_strategy(), 0_i64..=600, 10_i64..=200),
        1..16,
    );
    let strategy = (slot_specs, 1_u32..=60);

    runner()
        .run(&strategy, |(specs, grace_secs)| {
            let grace_period = scheduler::GracePeriod::from_seconds(grace_secs).unwrap();
            let mut booked_slots: Vec<scheduler::BookedSlot> = Vec::new();
            for (index, (unit_id, kind, start, len)) in specs.into_iter().enumerate() {
                let id = scheduler::SlotId::new(i64::try_from(index + 1).unwrap());
                let candidate = scheduler::BookedSlot {
                    id,
                    capacity_unit_id: unit_id,
                    project_id: scheduler::ProjectId::new(id.get()),
                    kind,
                    window: scheduler::TimeWindow::new(ts(start), ts(start + len)).unwrap(),
                    status: scheduler::SlotStatus::Scheduled,
                };
                if scheduler::can_book(&booked_slots, &candidate_for(&candidate)).is_ok() {
                    booked_slots.push(candidate);
                }
            }

            let mut ticks: std::collections::BTreeSet<time::OffsetDateTime> =
                std::collections::BTreeSet::new();
            for slot in &booked_slots {
                ticks.insert(slot.window.starts_at());
                let stop_at = slot.window.graceful_stop_at(grace_period);
                ticks.insert(stop_at);
                ticks.insert(slot.window.starts_at() + time::Duration::seconds(1));
                ticks.insert(slot.window.ends_at() - time::Duration::seconds(1));
                ticks.insert(slot.window.ends_at());
                ticks.insert(slot.window.ends_at() + time::Duration::seconds(1));
            }

            let mut active_runs: Vec<scheduler::ActiveRun> = Vec::new();
            let mut next_run_id: i64 = 1;
            let mut lifecycle_stages: std::collections::BTreeMap<
                scheduler::SlotId,
                Vec<&'static str>,
            > = std::collections::BTreeMap::new();

            for now in ticks {
                for run in &mut active_runs {
                    if let scheduler::ActiveRunState::Scheduled { preemption_requested } = run.state
                    {
                        let transitioned = run
                            .run_state()
                            .transition(scheduler::RunState::Running, run.kind())
                            .unwrap();
                        proptest::prop_assert_eq!(transitioned, scheduler::RunState::Running);
                        run.state = scheduler::ActiveRunState::Running { preemption_requested };
                        if let Some(slot_id) = run.slot_id() {
                            lifecycle_stages.entry(slot_id).or_default().push("running");
                        }
                    }
                }

                let actions = scheduler::plan_tick(now, grace_period, &booked_slots, &active_runs);

                let mut rev_slots = booked_slots.clone();
                rev_slots.reverse();
                let mut rev_runs = active_runs.clone();
                rev_runs.reverse();
                let rev_actions = scheduler::plan_tick(now, grace_period, &rev_slots, &rev_runs);
                proptest::prop_assert_eq!(&actions, &rev_actions);

                for action in actions {
                    match action {
                        scheduler::ScheduleAction::StartSlot(slot_id) => {
                            let slot =
                                booked_slots.iter_mut().find(|slot| slot.id == slot_id).unwrap();
                            proptest::prop_assert_eq!(
                                slot.status,
                                scheduler::SlotStatus::Scheduled
                            );
                            proptest::prop_assert!(slot.window.contains(now));
                            let unit_busy = active_runs
                                .iter()
                                .any(|run| run.capacity_unit_id == slot.capacity_unit_id);
                            proptest::prop_assert!(!unit_busy);

                            slot.status =
                                slot.status.transition(scheduler::SlotStatus::Active).unwrap();
                            let run_id = scheduler::RunId::new(next_run_id);
                            next_run_id += 1;
                            active_runs.push(scheduler::ActiveRun {
                                id: run_id,
                                origin: scheduler::RunOrigin::Booked {
                                    slot_id: slot.id,
                                    kind: slot.kind,
                                },
                                capacity_unit_id: slot.capacity_unit_id.clone(),
                                project_id: slot.project_id,
                                state: scheduler::ActiveRunState::Scheduled {
                                    preemption_requested: false,
                                },
                                window: slot.window,
                                overrun_policy: scheduler::OverrunPolicy::KillAtEnd,
                            });
                            lifecycle_stages.entry(slot.id).or_default().push("scheduled");
                        },
                        scheduler::ScheduleAction::RequestGracefulStop { run_id, reason } => {
                            proptest::prop_assert_eq!(reason, scheduler::StopReason::SlotEnding);
                            let run = active_runs.iter_mut().find(|run| run.id == run_id).unwrap();
                            let transitioned = run
                                .run_state()
                                .transition(scheduler::RunState::Stopping, run.kind())
                                .unwrap();
                            proptest::prop_assert_eq!(transitioned, scheduler::RunState::Stopping);
                            run.state =
                                scheduler::ActiveRunState::Stopping { started_at: now, reason };
                            if let Some(slot_id) = run.slot_id() {
                                lifecycle_stages.entry(slot_id).or_default().push("stopping");
                            }
                        },
                        scheduler::ScheduleAction::ForceKill { run_id, reason } => {
                            proptest::prop_assert_eq!(reason, scheduler::StopReason::SlotEnded);
                            let index =
                                active_runs.iter().position(|run| run.id == run_id).unwrap();
                            let run = active_runs.remove(index);
                            proptest::prop_assert!(now >= run.window.ends_at());
                            let terminal = match run.kind() {
                                scheduler::TestKind::Fuzz => scheduler::RunState::Completed,
                                scheduler::TestKind::Mutation => scheduler::RunState::Incomplete,
                            };
                            let transitioned =
                                run.run_state().transition(terminal, run.kind()).unwrap();
                            proptest::prop_assert_eq!(transitioned, terminal);
                            if let Some(slot_id) = run.slot_id() {
                                lifecycle_stages.entry(slot_id).or_default().push("force_kill");
                                let slot = booked_slots
                                    .iter_mut()
                                    .find(|slot| slot.id == slot_id)
                                    .unwrap();
                                slot.status = slot
                                    .status
                                    .transition(scheduler::SlotStatus::Completed)
                                    .unwrap();
                            }
                        },
                        scheduler::ScheduleAction::StartIdle { .. } => {
                            return Err(proptest::test_runner::TestCaseError::fail(
                                "plan_tick must never emit StartIdle",
                            ));
                        },
                    }
                }

                let mut active_per_unit: std::collections::BTreeMap<
                    scheduler::CapacityUnitId,
                    usize,
                > = std::collections::BTreeMap::new();
                for run in &active_runs {
                    *active_per_unit.entry(run.capacity_unit_id.clone()).or_insert(0) += 1;
                }
                for (_, count) in active_per_unit {
                    proptest::prop_assert!(count <= 1);
                }
            }

            for slot in &booked_slots {
                let stages = lifecycle_stages.get(&slot.id).cloned().unwrap_or_default();
                proptest::prop_assert_eq!(
                    stages,
                    vec!["scheduled", "running", "stopping", "force_kill"]
                );
            }

            Ok(())
        })
        .unwrap();
}

#[test]
fn plan_tick_with_idle_never_exceeds_capacity_and_preempts_for_booked_slots() {
    let strategy = (
        proptest::collection::vec(
            (unit_strategy(), 0_i64..=300, 30_i64..=120, proptest::bool::ANY),
            0..8,
        ),
        proptest::collection::vec(
            (unit_strategy(), 1_i64..=10, 0_i64..=300, 60_i64..=200, 0_u32..=20),
            1..8,
        ),
        0_u32..=30,
    );

    runner()
        .run(&strategy, |(booked_specs, idle_specs, grace_secs)| {
            let grace_period = scheduler::GracePeriod::from_seconds(grace_secs).unwrap();
            let mut booked_slots: Vec<scheduler::BookedSlot> = Vec::new();
            let mut policies: std::collections::BTreeMap<
                scheduler::SlotId,
                scheduler::OverrunPolicy,
            > = std::collections::BTreeMap::new();
            for (index, (unit_id, start, len, allow_overrun)) in
                booked_specs.into_iter().enumerate()
            {
                let candidate = scheduler::BookedSlot {
                    id: scheduler::SlotId::new(i64::try_from(index + 1).unwrap()),
                    capacity_unit_id: unit_id,
                    project_id: scheduler::ProjectId::new(100),
                    kind: scheduler::TestKind::Mutation,
                    window: scheduler::TimeWindow::new(ts(start), ts(start + len)).unwrap(),
                    status: scheduler::SlotStatus::Scheduled,
                };
                if scheduler::can_book(&booked_slots, &candidate_for(&candidate)).is_ok() {
                    let policy = if allow_overrun {
                        scheduler::OverrunPolicy::AllowOverrun
                    } else {
                        scheduler::OverrunPolicy::KillAtEnd
                    };
                    policies.insert(candidate.id, policy);
                    booked_slots.push(candidate);
                }
            }

            let idle_candidates: Vec<scheduler::IdleCandidate> = idle_specs
                .into_iter()
                .map(|(unit_id, project_id, start, len, priority)| scheduler::IdleCandidate {
                    capacity_unit_id: unit_id,
                    project_id: scheduler::ProjectId::new(project_id),
                    window: scheduler::TimeWindow::new(ts(start), ts(start + len)).unwrap(),
                    priority,
                })
                .collect();

            let mut active_runs: Vec<scheduler::ActiveRun> = Vec::new();
            let mut next_run_id: i64 = 1;

            for tick in (0_i64..=520).step_by(10) {
                let now = ts(tick);
                let actions = scheduler::plan_tick_with_idle(
                    now,
                    grace_period,
                    &booked_slots,
                    &active_runs,
                    &idle_candidates,
                );

                for action in actions {
                    match action {
                        scheduler::ScheduleAction::StartSlot(slot_id) => {
                            let slot =
                                booked_slots.iter_mut().find(|slot| slot.id == slot_id).unwrap();
                            slot.status =
                                slot.status.transition(scheduler::SlotStatus::Active).unwrap();
                            active_runs.push(scheduler::ActiveRun {
                                id: scheduler::RunId::new(next_run_id),
                                origin: scheduler::RunOrigin::Booked {
                                    slot_id: slot.id,
                                    kind: slot.kind,
                                },
                                capacity_unit_id: slot.capacity_unit_id.clone(),
                                project_id: slot.project_id,
                                state: scheduler::ActiveRunState::Running {
                                    preemption_requested: false,
                                },
                                window: slot.window,
                                overrun_policy: policies[&slot.id],
                            });
                            next_run_id += 1;
                        },
                        scheduler::ScheduleAction::StartIdle {
                            capacity_unit_id,
                            project_id,
                            window,
                        } => {
                            proptest::prop_assert!(window.contains(now));
                            proptest::prop_assert_eq!(window.starts_at(), now);
                            proptest::prop_assert!(now < window.graceful_stop_at(grace_period));
                            active_runs.push(scheduler::ActiveRun {
                                id: scheduler::RunId::new(next_run_id),
                                origin: scheduler::RunOrigin::Idle,
                                capacity_unit_id,
                                project_id,
                                state: scheduler::ActiveRunState::Running {
                                    preemption_requested: false,
                                },
                                window,
                                overrun_policy: scheduler::OverrunPolicy::KillAtEnd,
                            });
                            next_run_id += 1;
                        },
                        scheduler::ScheduleAction::RequestGracefulStop { run_id, reason } => {
                            let run = active_runs.iter_mut().find(|run| run.id == run_id).unwrap();
                            let transitioned = run
                                .run_state()
                                .transition(scheduler::RunState::Stopping, run.kind())
                                .unwrap();
                            proptest::prop_assert_eq!(transitioned, scheduler::RunState::Stopping);
                            run.state =
                                scheduler::ActiveRunState::Stopping { started_at: now, reason };
                        },
                        scheduler::ScheduleAction::ForceKill { run_id, reason } => {
                            let index =
                                active_runs.iter().position(|run| run.id == run_id).unwrap();
                            let run = active_runs.remove(index);
                            if run.allows_overrun() {
                                proptest::prop_assert_eq!(
                                    reason,
                                    scheduler::StopReason::BookedSlotPreemption
                                );
                            }
                            let terminal = match reason {
                                scheduler::StopReason::ManualPreemption
                                | scheduler::StopReason::BookedSlotPreemption => {
                                    scheduler::RunState::Preempted
                                },
                                scheduler::StopReason::SlotEnding
                                | scheduler::StopReason::SlotEnded => match run.kind() {
                                    scheduler::TestKind::Fuzz => scheduler::RunState::Completed,
                                    scheduler::TestKind::Mutation => {
                                        scheduler::RunState::Incomplete
                                    },
                                },
                            };
                            let transitioned =
                                run.run_state().transition(terminal, run.kind()).unwrap();
                            proptest::prop_assert_eq!(transitioned, terminal);
                            if let Some(slot_id) = run.slot_id() {
                                let slot = booked_slots
                                    .iter_mut()
                                    .find(|slot| slot.id == slot_id)
                                    .unwrap();
                                slot.status = slot
                                    .status
                                    .transition(scheduler::SlotStatus::Completed)
                                    .unwrap();
                            }
                        },
                    }
                }

                for run in &active_runs {
                    if run.allows_overrun() {
                        let blocks_booked_slot = booked_slots.iter().any(|slot| {
                            slot.capacity_unit_id == run.capacity_unit_id
                                && slot.status == scheduler::SlotStatus::Scheduled
                                && slot.window.contains(now)
                        });
                        proptest::prop_assert!(!blocks_booked_slot);
                    } else {
                        proptest::prop_assert!(now < run.window.ends_at());
                    }
                }

                let mut active_per_unit: std::collections::BTreeMap<
                    scheduler::CapacityUnitId,
                    usize,
                > = std::collections::BTreeMap::new();
                for run in &active_runs {
                    *active_per_unit.entry(run.capacity_unit_id.clone()).or_insert(0) += 1;
                }
                for (_, count) in active_per_unit {
                    proptest::prop_assert!(count <= 1);
                }
            }

            Ok(())
        })
        .unwrap();
}

#[test]
fn lease_fuzz_budget_fits_within_window_with_overhead_delays_and_releases() {
    let target_events = proptest::collection::vec((0_u32..=40, 0_u32..=120, 0_u8..=100), 1..=25);
    let strategy = (60_u32..=14_400, 0_u32..=60, 0_u32..=40, target_events);

    runner()
        .run(&strategy, |(window_secs, grace_secs, overhead_secs, events)| {
            let grace_clamped = grace_secs.min(window_secs.saturating_sub(1));
            let window = scheduler::TimeWindow::new(ts(0), ts(i64::from(window_secs))).unwrap();
            let grace = scheduler::GracePeriod::from_seconds(grace_clamped).unwrap();
            let stop_at = window.graceful_stop_at(grace);
            let target_count = u32::try_from(events.len()).unwrap();

            let mut now = ts(0);
            let mut remaining = target_count;
            let mut leased_count = 0_u32;
            let mut total_budget_plus_overhead = 0_u64;
            let mut released_once = false;

            for (raw_overhead, raw_delay, outcome_roll) in &events {
                let actual_overhead = (*raw_overhead).min(overhead_secs);
                now += time::Duration::seconds(i64::from(*raw_delay));

                let remaining_before_grace = (stop_at - now).whole_seconds().max(0);
                let budget =
                    scheduler::lease_fuzz_budget(window, now, grace, overhead_secs, remaining);
                if remaining_before_grace > i64::from(overhead_secs) {
                    let budget =
                        budget.expect("must lease while remaining time fits overhead + 1s");
                    let leased_secs = budget.get();
                    proptest::prop_assert!(
                        i64::from(leased_secs) + i64::from(overhead_secs) <= remaining_before_grace
                    );

                    if !released_once && *outcome_roll < 15 && leased_secs > 1 {
                        released_once = true;
                        let partial = leased_secs / 2;
                        let step = u64::from(partial) + u64::from(actual_overhead);
                        now += time::Duration::seconds(i64::try_from(step).unwrap());
                        total_budget_plus_overhead += step;

                        let re_remaining = (stop_at - now).whole_seconds().max(0);
                        let re_budget = scheduler::lease_fuzz_budget(
                            window,
                            now,
                            grace,
                            overhead_secs,
                            remaining,
                        );
                        if re_remaining > i64::from(overhead_secs) {
                            let re_budget =
                                re_budget.expect("released job must re-lease while time remains");
                            let re_step = u64::from(re_budget.get()) + u64::from(actual_overhead);
                            now += time::Duration::seconds(i64::try_from(re_step).unwrap());
                            total_budget_plus_overhead += re_step;
                            proptest::prop_assert!(now <= stop_at);
                            leased_count += 1;
                            remaining -= 1;
                        } else {
                            proptest::prop_assert!(re_budget.is_none());
                            break;
                        }
                        continue;
                    }

                    let actual_run = if *outcome_roll >= 85 && leased_secs > 1 {
                        leased_secs / 3
                    } else {
                        leased_secs
                    };
                    let step = u64::from(actual_run) + u64::from(actual_overhead);
                    now += time::Duration::seconds(i64::try_from(step).unwrap());
                    total_budget_plus_overhead += step;
                    proptest::prop_assert!(now <= stop_at);
                    leased_count += 1;
                    remaining -= 1;
                } else {
                    proptest::prop_assert!(budget.is_none());
                    break;
                }
            }

            let usable_window = u64::from(window_secs.saturating_sub(grace_clamped));
            proptest::prop_assert_eq!(leased_count + remaining, target_count);
            proptest::prop_assert!(total_budget_plus_overhead <= usable_window);
            proptest::prop_assert!(total_budget_plus_overhead <= u64::from(window_secs));

            let initial_delay = u64::from(events[0].1);
            let min_needed_for_all =
                u64::from(target_count) * (u64::from(overhead_secs) + 1) + initial_delay;
            if min_needed_for_all <= usable_window {
                let mut steady_now = ts(i64::try_from(initial_delay).unwrap());
                let mut steady_remaining = target_count;
                let mut steady_total = 0_u64;
                for (raw_overhead, _, _) in &events {
                    let actual_overhead = (*raw_overhead).min(overhead_secs);
                    let budget = scheduler::lease_fuzz_budget(
                        window,
                        steady_now,
                        grace,
                        overhead_secs,
                        steady_remaining,
                    )
                    .expect("all targets must lease when initial delay + N*(overhead+1) fits");
                    let step = u64::from(budget.get()) + u64::from(actual_overhead);
                    steady_now += time::Duration::seconds(i64::try_from(step).unwrap());
                    steady_total += step;
                    proptest::prop_assert!(steady_now <= stop_at);
                    steady_remaining -= 1;
                }
                proptest::prop_assert_eq!(steady_remaining, 0);
                proptest::prop_assert!(steady_total <= usable_window);
            }
            Ok(())
        })
        .unwrap();
}

#[test]
fn order_fuzz_targets_for_slot_rotates_all_targets_across_short_windows() {
    let strategy = (1_usize..=24, 1_usize..=24);

    runner()
        .run(&strategy, |(target_count, raw_per_night)| {
            let per_night = raw_per_night.min(target_count);
            let mut history: Vec<scheduler::FuzzTargetHistory> = (1..=target_count)
                .map(|index| scheduler::FuzzTargetHistory {
                    target_id: scheduler::TargetId::new(i64::try_from(index).unwrap()),
                    last_run_id: None,
                    last_elapsed_seconds: 0,
                })
                .collect();

            let nights_to_cover = target_count.div_ceil(per_night);
            let mut ever_ran = std::collections::BTreeSet::new();

            for night in 1..=nights_to_cover {
                let mut reversed = history.clone();
                reversed.reverse();
                let ordered = scheduler::order_fuzz_targets_for_slot(&history);
                proptest::prop_assert_eq!(
                    &ordered,
                    &scheduler::order_fuzz_targets_for_slot(&reversed)
                );
                proptest::prop_assert_eq!(ordered.len(), target_count);

                let run_id = scheduler::RunId::new(i64::try_from(night).unwrap());
                for &ran_id in ordered.iter().take(per_night) {
                    ever_ran.insert(ran_id);
                    let entry = history.iter_mut().find(|item| item.target_id == ran_id).unwrap();
                    entry.last_run_id = Some(run_id);
                    entry.last_elapsed_seconds = 120;
                }
            }

            proptest::prop_assert_eq!(ever_ran.len(), target_count);
            Ok(())
        })
        .unwrap();
}
