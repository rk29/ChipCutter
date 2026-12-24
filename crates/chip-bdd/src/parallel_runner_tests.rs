//! Unit tests for multi-threaded BDD suite execution (`parallel_runner`) and pluggable
//! prefix-cache concurrency strategies (`Off`, `PerThread`, `PrefixPartitioned`, `SharedArc`).

use std::{
    collections::HashSet,
    str::FromStr as _,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use crate::{
    ExecutionMode, PrefixCacheKey, PrefixCacheMode, PrefixCacheStats, PrefixSnapshot, RunOptions,
    ScenarioSpec, SharedPrefixCache, StepError, StepKind, StepRegistry, StepSpec,
    build_default_registry,
    catalog::ALL_SCENARIOS,
    driver::DriverKind,
    gen_ctx::{DEFAULT_BASE_SEED, GenCtx},
    parallel_runner::{
        build_prefix_partitions, build_shared_arc_dispatch_order, parse_jobs_str,
        run_suite_report_for_driver_with_run_options,
    },
    world::BddWorld,
};

#[test]
fn prefix_snapshot_and_shared_cache_are_send_and_sync() {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<PrefixSnapshot>();
    assert_send_sync::<SharedPrefixCache>();
    assert_send_sync::<PrefixCacheMode>();
    assert_send_sync::<RunOptions>();
}

#[test]
fn cache_mode_and_jobs_parsing_enforce_strict_validation() {
    assert_eq!(PrefixCacheMode::from_str("off"), Ok(PrefixCacheMode::Off));
    assert_eq!(
        PrefixCacheMode::from_str("per-thread"),
        Ok(PrefixCacheMode::PerThread)
    );
    assert_eq!(
        PrefixCacheMode::from_str("per_thread"),
        Ok(PrefixCacheMode::PerThread)
    );
    assert_eq!(
        PrefixCacheMode::from_str("prefix-partitioned"),
        Ok(PrefixCacheMode::PrefixPartitioned)
    );
    assert_eq!(
        PrefixCacheMode::from_str("PREFIX_PARTITIONED"),
        Ok(PrefixCacheMode::PrefixPartitioned)
    );
    assert_eq!(
        PrefixCacheMode::from_str("shared-arc"),
        Ok(PrefixCacheMode::SharedArc)
    );
    assert!(PrefixCacheMode::from_str("bogus-mode").is_err());

    assert_eq!(parse_jobs_str("1"), Ok(1));
    assert_eq!(parse_jobs_str("8"), Ok(8));
    assert_eq!(parse_jobs_str(" 4 "), Ok(4));
    assert!(parse_jobs_str("0").is_err());
    assert!(parse_jobs_str("-2").is_err());
    assert!(parse_jobs_str("auto").is_err());
    assert!(parse_jobs_str("").is_err());
}

#[test]
fn prefix_cache_stats_merge_sums_all_counters() {
    let mut a = PrefixCacheStats {
        scenarios_total: 10,
        scenarios_with_hit: 7,
        scenarios_full_given_hit: 5,
        given_steps_total: 30,
        given_steps_reused: 20,
        given_steps_executed: 10,
        snapshots_stored: 8,
        snapshots_bypassed_ineligible: 1,
    };
    let b = PrefixCacheStats {
        scenarios_total: 6,
        scenarios_with_hit: 4,
        scenarios_full_given_hit: 3,
        given_steps_total: 18,
        given_steps_reused: 12,
        given_steps_executed: 6,
        snapshots_stored: 5,
        snapshots_bypassed_ineligible: 2,
    };
    a.merge(&b);
    assert_eq!(a.scenarios_total, 16);
    assert_eq!(a.scenarios_with_hit, 11);
    assert_eq!(a.scenarios_full_given_hit, 8);
    assert_eq!(a.given_steps_total, 48);
    assert_eq!(a.given_steps_reused, 32);
    assert_eq!(a.given_steps_executed, 16);
    assert_eq!(a.snapshots_stored, 13);
    assert_eq!(a.snapshots_bypassed_ineligible, 3);
}

#[test]
fn parallel_execution_preserves_deterministic_ordering_across_jobs_and_cache_modes() {
    let mut reg = StepRegistry::new();
    crate::vars::register(&mut reg);

    reg.given("root setup alpha", |world| {
        std::thread::sleep(Duration::from_millis(2));
        world.record_observation("root", "alpha");
        Ok(())
    });
    reg.given("root setup beta", |world| {
        std::thread::sleep(Duration::from_millis(1));
        world.record_observation("root", "beta");
        Ok(())
    });
    reg.when("slow work executes", |world| {
        std::thread::sleep(Duration::from_millis(12));
        let v = world.rng.f64_range("work", 1.0, 10.0);
        world.record_observation("work", format!("{v:.3}"));
        Ok(())
    });
    reg.when("fast work executes", |world| {
        let v = world.rng.f64_range("work", 1.0, 10.0);
        world.record_observation("work", format!("{v:.3}"));
        Ok(())
    });
    reg.then("outcome passes", |_world| Ok(()));
    reg.then("outcome fails deliberately", |_world| {
        Err(StepError::Assertion("synthetic failure".to_string()))
    });

    const S_SLOW_PASS_A: &[StepSpec] = &[
        StepSpec {
            kind: StepKind::Given,
            text: "root setup alpha",
        },
        StepSpec {
            kind: StepKind::When,
            text: "slow work executes",
        },
        StepSpec {
            kind: StepKind::Then,
            text: "outcome passes",
        },
    ];
    const S_FAST_FAIL_A: &[StepSpec] = &[
        StepSpec {
            kind: StepKind::Given,
            text: "root setup alpha",
        },
        StepSpec {
            kind: StepKind::When,
            text: "fast work executes",
        },
        StepSpec {
            kind: StepKind::Then,
            text: "outcome fails deliberately",
        },
    ];
    const S_SLOW_PASS_B: &[StepSpec] = &[
        StepSpec {
            kind: StepKind::Given,
            text: "root setup beta",
        },
        StepSpec {
            kind: StepKind::When,
            text: "slow work executes",
        },
        StepSpec {
            kind: StepKind::Then,
            text: "outcome passes",
        },
    ];
    const S_FAST_PASS_B: &[StepSpec] = &[
        StepSpec {
            kind: StepKind::Given,
            text: "root setup beta",
        },
        StepSpec {
            kind: StepKind::When,
            text: "fast work executes",
        },
        StepSpec {
            kind: StepKind::Then,
            text: "outcome passes",
        },
    ];

    const IGNORE_TAG: &[&str] = &["@ignore"];
    const DISABLED_TAG: &[&str] = &["@disabled"];

    let suite = vec![
        ScenarioSpec {
            id: "test/par::00_slow_pass_a",
            file_path: "behavior/test/par.feature",
            feature_name: "Parallel Determinism",
            feature_description: "As a CNC Machinist",
            tags: &[],
            execution_mode: ExecutionMode::Active,
            scenario_name: "00 Slow Pass A",
            outline_name: None,
            example_row: None,
            steps: S_SLOW_PASS_A,
        },
        ScenarioSpec {
            id: "test/par::01_fast_fail_a",
            file_path: "behavior/test/par.feature",
            feature_name: "Parallel Determinism",
            feature_description: "As a CNC Machinist",
            tags: &[],
            execution_mode: ExecutionMode::Active,
            scenario_name: "01 Fast Fail A",
            outline_name: None,
            example_row: None,
            steps: S_FAST_FAIL_A,
        },
        ScenarioSpec {
            id: "test/par::02_disabled",
            file_path: "behavior/test/par.feature",
            feature_name: "Parallel Determinism",
            feature_description: "As a CNC Machinist",
            tags: DISABLED_TAG,
            execution_mode: ExecutionMode::Disabled,
            scenario_name: "02 Disabled",
            outline_name: None,
            example_row: None,
            steps: S_FAST_PASS_B,
        },
        ScenarioSpec {
            id: "test/par::03_ignored_fail",
            file_path: "behavior/test/par.feature",
            feature_name: "Parallel Determinism",
            feature_description: "As a CNC Machinist",
            tags: IGNORE_TAG,
            execution_mode: ExecutionMode::Ignored,
            scenario_name: "03 Ignored Fail",
            outline_name: None,
            example_row: None,
            steps: S_FAST_FAIL_A,
        },
        ScenarioSpec {
            id: "test/par::04_ignored_passing",
            file_path: "behavior/test/par.feature",
            feature_name: "Parallel Determinism",
            feature_description: "As a CNC Machinist",
            tags: IGNORE_TAG,
            execution_mode: ExecutionMode::Ignored,
            scenario_name: "04 Ignored Passing",
            outline_name: None,
            example_row: None,
            steps: S_SLOW_PASS_B,
        },
        ScenarioSpec {
            id: "test/par::05_fast_pass_b",
            file_path: "behavior/test/par.feature",
            feature_name: "Parallel Determinism",
            feature_description: "As a CNC Machinist",
            tags: &[],
            execution_mode: ExecutionMode::Active,
            scenario_name: "05 Fast Pass B",
            outline_name: None,
            example_row: None,
            steps: S_FAST_PASS_B,
        },
        ScenarioSpec {
            id: "test/par::06_fast_fail_a_second",
            file_path: "behavior/test/par.feature",
            feature_name: "Parallel Determinism",
            feature_description: "As a CNC Machinist",
            tags: &[],
            execution_mode: ExecutionMode::Active,
            scenario_name: "06 Fast Fail A Second",
            outline_name: None,
            example_row: None,
            steps: S_FAST_FAIL_A,
        },
    ];

    let baseline = run_suite_report_for_driver_with_run_options(
        &suite,
        &reg,
        DriverKind::InProcess,
        DEFAULT_BASE_SEED,
        2,
        RunOptions {
            capture_trace: true,
            jobs: 1,
            cache_mode: PrefixCacheMode::Off,
        },
    );

    let baseline_failure_names: Vec<&str> = baseline
        .active_failures
        .iter()
        .map(|f| f.scenario_name.as_str())
        .collect();
    let baseline_ignored_fail_names: Vec<&str> = baseline
        .ignored_known_failures
        .iter()
        .map(|f| f.scenario_name.as_str())
        .collect();
    let baseline_trace_keys: Vec<(&str, usize, &str)> = baseline
        .traces
        .iter()
        .map(|t| (t.scenario_id.as_str(), t.iteration, t.outcome.as_str()))
        .collect();

    assert_eq!(baseline.active_passed, 2);
    assert_eq!(baseline.active_failed, 2);
    assert_eq!(baseline.disabled_total, 1);
    assert_eq!(baseline.ignored_known_fail, 1);
    assert_eq!(baseline.ignored_now_passing, 1);
    assert_eq!(
        baseline_failure_names,
        vec!["01 Fast Fail A", "06 Fast Fail A Second"]
    );

    for cache_mode in [
        PrefixCacheMode::Off,
        PrefixCacheMode::PerThread,
        PrefixCacheMode::PrefixPartitioned,
        PrefixCacheMode::SharedArc,
    ] {
        for jobs in [1usize, 2, 4] {
            let rep = run_suite_report_for_driver_with_run_options(
                &suite,
                &reg,
                DriverKind::InProcess,
                DEFAULT_BASE_SEED,
                2,
                RunOptions {
                    capture_trace: true,
                    jobs,
                    cache_mode,
                },
            );
            assert_eq!(rep.jobs, jobs);
            assert_eq!(rep.cache_mode, cache_mode);
            assert_eq!(rep.active_passed, baseline.active_passed);
            assert_eq!(rep.active_failed, baseline.active_failed);
            assert_eq!(rep.disabled_total, baseline.disabled_total);
            assert_eq!(rep.disabled_names, baseline.disabled_names);
            assert_eq!(rep.ignored_total, baseline.ignored_total);
            assert_eq!(rep.ignored_known_fail, baseline.ignored_known_fail);
            assert_eq!(rep.ignored_now_passing, baseline.ignored_now_passing);
            assert_eq!(rep.ignored_passing_names, baseline.ignored_passing_names);

            let fail_names: Vec<&str> = rep
                .active_failures
                .iter()
                .map(|f| f.scenario_name.as_str())
                .collect();
            assert_eq!(
                fail_names, baseline_failure_names,
                "active_failures order diverged for jobs={jobs} mode={cache_mode}"
            );

            let ignored_fail_names: Vec<&str> = rep
                .ignored_known_failures
                .iter()
                .map(|f| f.scenario_name.as_str())
                .collect();
            assert_eq!(
                ignored_fail_names, baseline_ignored_fail_names,
                "ignored_known_failures order diverged for jobs={jobs} mode={cache_mode}"
            );

            let trace_keys: Vec<(&str, usize, &str)> = rep
                .traces
                .iter()
                .map(|t| (t.scenario_id.as_str(), t.iteration, t.outcome.as_str()))
                .collect();
            assert_eq!(
                trace_keys, baseline_trace_keys,
                "traces order diverged for jobs={jobs} mode={cache_mode}"
            );

            if cache_mode.is_enabled() {
                assert!(rep.prefix_cache_stats.is_some());
            } else {
                assert!(rep.prefix_cache_stats.is_none());
            }
        }
    }
}

#[test]
fn prefix_partitioned_colocates_shared_roots_and_matches_sequential_reuse() {
    static ROOT_A_RUNS: AtomicUsize = AtomicUsize::new(0);
    static ROOT_B_RUNS: AtomicUsize = AtomicUsize::new(0);

    let mut reg = StepRegistry::new();
    reg.given("shared root A", |_world| {
        ROOT_A_RUNS.fetch_add(1, Ordering::SeqCst);
        Ok(())
    });
    reg.given("shared root B", |_world| {
        ROOT_B_RUNS.fetch_add(1, Ordering::SeqCst);
        Ok(())
    });
    reg.given("second step common", |_world| Ok(()));
    reg.when("an action runs", |_world| Ok(()));
    reg.then("it succeeds", |_world| Ok(()));

    const STEPS_A: &[StepSpec] = &[
        StepSpec {
            kind: StepKind::Given,
            text: "shared root A",
        },
        StepSpec {
            kind: StepKind::Given,
            text: "second step common",
        },
        StepSpec {
            kind: StepKind::When,
            text: "an action runs",
        },
        StepSpec {
            kind: StepKind::Then,
            text: "it succeeds",
        },
    ];
    const STEPS_B: &[StepSpec] = &[
        StepSpec {
            kind: StepKind::Given,
            text: "shared root B",
        },
        StepSpec {
            kind: StepKind::Given,
            text: "second step common",
        },
        StepSpec {
            kind: StepKind::When,
            text: "an action runs",
        },
        StepSpec {
            kind: StepKind::Then,
            text: "it succeeds",
        },
    ];

    let mut suite = Vec::new();
    for i in 0..8usize {
        suite.push(ScenarioSpec {
            id: if i % 2 == 0 {
                "test/part::a"
            } else {
                "test/part::b"
            },
            file_path: "behavior/test/part.feature",
            feature_name: "Partition Test",
            feature_description: "As a CNC Machinist",
            tags: &[],
            execution_mode: ExecutionMode::Active,
            scenario_name: if i % 2 == 0 { "A" } else { "B" },
            outline_name: None,
            example_row: None,
            steps: if i % 2 == 0 { STEPS_A } else { STEPS_B },
        });
    }

    let partitions = build_prefix_partitions(&suite, 2);
    assert_eq!(
        partitions.len(),
        2,
        "two root prefixes yield two partitions"
    );
    let mut seen: HashSet<usize> = HashSet::new();
    for part in &partitions {
        assert_eq!(part.len(), 4);
        let parity = part[0] % 2;
        for &idx in part {
            assert_eq!(
                idx % 2,
                parity,
                "scenarios sharing a Given root must be co-located"
            );
            assert!(
                seen.insert(idx),
                "no duplicate scenario index in partitions"
            );
        }
    }
    assert_eq!(seen.len(), suite.len());

    let dispatch = build_shared_arc_dispatch_order(&suite);
    assert_eq!(dispatch.len(), suite.len());
    // First two dispatched scenarios must come from distinct root groups to warm in parallel.
    assert_ne!(dispatch[0] % 2, dispatch[1] % 2);

    ROOT_A_RUNS.store(0, Ordering::SeqCst);
    ROOT_B_RUNS.store(0, Ordering::SeqCst);
    let seq = run_suite_report_for_driver_with_run_options(
        &suite,
        &reg,
        DriverKind::InProcess,
        DEFAULT_BASE_SEED,
        1,
        RunOptions {
            capture_trace: false,
            jobs: 1,
            cache_mode: PrefixCacheMode::PerThread,
        },
    );
    let Some(seq_stats) = seq.prefix_cache_stats else {
        panic!("expected sequential cache stats");
    };
    assert_eq!(ROOT_A_RUNS.load(Ordering::SeqCst), 1);
    assert_eq!(ROOT_B_RUNS.load(Ordering::SeqCst), 1);

    ROOT_A_RUNS.store(0, Ordering::SeqCst);
    ROOT_B_RUNS.store(0, Ordering::SeqCst);
    let par = run_suite_report_for_driver_with_run_options(
        &suite,
        &reg,
        DriverKind::InProcess,
        DEFAULT_BASE_SEED,
        1,
        RunOptions {
            capture_trace: false,
            jobs: 2,
            cache_mode: PrefixCacheMode::PrefixPartitioned,
        },
    );
    let Some(par_stats) = par.prefix_cache_stats else {
        panic!("expected prefix-partitioned cache stats");
    };
    assert_eq!(ROOT_A_RUNS.load(Ordering::SeqCst), 1);
    assert_eq!(ROOT_B_RUNS.load(Ordering::SeqCst), 1);
    assert_eq!(par_stats.given_steps_reused, seq_stats.given_steps_reused);
    assert_eq!(par_stats.scenarios_with_hit, seq_stats.scenarios_with_hit);
}

#[test]
fn shared_arc_cache_enforces_capacity_and_per_driver_isolation_under_contention() {
    let cap = 8usize;
    let cache = Arc::new(SharedPrefixCache::new(cap));

    let world = BddWorld::new_with_driver(GenCtx::new(7), DriverKind::InProcess);
    let Some(base_snap) = PrefixSnapshot::capture_from_world(&world) else {
        panic!("fresh world must be snapshot-eligible");
    };
    let shared_snap: Arc<PrefixSnapshot> = Arc::from(base_snap);

    std::thread::scope(|scope| {
        for thread_id in 0..8usize {
            let cache_ref = Arc::clone(&cache);
            let snap_ref = Arc::clone(&shared_snap);
            scope.spawn(move || {
                for j in 0..16usize {
                    let key = PrefixCacheKey {
                        driver_kind: DriverKind::InProcess,
                        prefix_hash: (thread_id as u64) * 1000 + (j as u64),
                        prefix_len: 1,
                        base_seed: DEFAULT_BASE_SEED,
                        iteration: 0,
                    };
                    cache_ref.insert(key, Arc::clone(&snap_ref));
                    let _ = cache_ref.get(&key);
                }
            });
        }
    });

    assert_eq!(cache.len_for_driver(DriverKind::InProcess), cap);
    assert_eq!(cache.stats(DriverKind::InProcess).snapshots_stored, cap);

    // Strict per-driver isolation: other drivers must remain completely empty.
    for other in [DriverKind::Cli, DriverKind::Gui, DriverKind::Mcp] {
        assert_eq!(cache.len_for_driver(other), 0);
        assert_eq!(cache.stats(other).snapshots_stored, 0);
    }
}

#[test]
fn build_prefix_partitions_covers_full_catalog_without_duplicates_or_drops() {
    for workers in [1usize, 2, 4, 8] {
        let partitions = build_prefix_partitions(ALL_SCENARIOS, workers);
        let mut seen = HashSet::with_capacity(ALL_SCENARIOS.len());
        for bucket in &partitions {
            assert!(!bucket.is_empty());
            for &idx in bucket {
                assert!(idx < ALL_SCENARIOS.len());
                assert!(
                    seen.insert(idx),
                    "duplicate index {idx} for workers={workers}"
                );
            }
        }
        assert_eq!(
            seen.len(),
            ALL_SCENARIOS.len(),
            "missing scenario indices for workers={workers}"
        );
    }
}

#[test]
fn live_catalog_slice_parallel_matches_sequential_across_modes() {
    let reg = build_default_registry();
    let sample: Vec<ScenarioSpec> = ALL_SCENARIOS
        .iter()
        .filter(|sc| {
            sc.file_path == "behavior/setups/stock_modes_and_validation.feature"
                || sc.file_path == "behavior/cad/cad_measurement_tool.feature"
        })
        .copied()
        .collect();
    assert!(sample.len() >= 4);

    for driver in [DriverKind::InProcess, DriverKind::Gui] {
        let seq = run_suite_report_for_driver_with_run_options(
            &sample,
            &reg,
            driver,
            DEFAULT_BASE_SEED,
            1,
            RunOptions {
                capture_trace: true,
                jobs: 1,
                cache_mode: PrefixCacheMode::PerThread,
            },
        );
        assert!(seq.is_ok(), "sequential run on {driver} must pass");

        for mode in [
            PrefixCacheMode::Off,
            PrefixCacheMode::PerThread,
            PrefixCacheMode::PrefixPartitioned,
            PrefixCacheMode::SharedArc,
        ] {
            let par = run_suite_report_for_driver_with_run_options(
                &sample,
                &reg,
                driver,
                DEFAULT_BASE_SEED,
                1,
                RunOptions {
                    capture_trace: true,
                    jobs: 4,
                    cache_mode: mode,
                },
            );
            assert!(par.is_ok(), "parallel run on {driver} ({mode}) must pass");
            assert_eq!(par.active_passed, seq.active_passed);
            assert_eq!(par.active_failed, seq.active_failed);
            assert_eq!(par.unsupported_by_driver, seq.unsupported_by_driver);
            assert_eq!(par.not_applicable_to_driver, seq.not_applicable_to_driver);
            let par_ids: Vec<&str> = par.traces.iter().map(|t| t.scenario_id.as_str()).collect();
            let seq_ids: Vec<&str> = seq.traces.iter().map(|t| t.scenario_id.as_str()).collect();
            assert_eq!(
                par_ids, seq_ids,
                "trace scenario order must match sequential for {driver} ({mode})"
            );
        }
    }
}
