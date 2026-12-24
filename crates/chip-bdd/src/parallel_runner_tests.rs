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
    DriverSelection, ExecutionMode, PrefixCacheKey, PrefixCacheMode, PrefixCacheStats,
    PrefixSnapshot, REPORT_JSON_SCHEMA_VERSION, RunOptions, ScenarioSpec, SharedPrefixCache,
    StepError, StepKind, StepRegistry, StepSpec, build_default_registry,
    catalog::ALL_SCENARIOS,
    driver::DriverKind,
    gen_ctx::{DEFAULT_BASE_SEED, GenCtx, parse_seed_offset_str, parse_seed_str, parse_seeds_str},
    parallel_runner::{
        build_prefix_partitions, build_shared_arc_dispatch_order, parse_jobs_str,
        run_multi_driver_suite_report_with_run_options,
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
            scenario_line: 10,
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
            scenario_line: 20,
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
            scenario_line: 30,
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
            scenario_line: 40,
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
            scenario_line: 50,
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
            scenario_line: 60,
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
            scenario_line: 70,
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
            seed_offset: 0,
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
                    seed_offset: 0,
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
            scenario_line: 10 + i * 5,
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
            seed_offset: 0,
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
            seed_offset: 0,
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
                seed_offset: 0,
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
                    seed_offset: 0,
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

#[test]
fn seed_cli_parsers_validate_strictly() {
    assert_eq!(parse_seed_str("0"), Ok(0));
    assert_eq!(parse_seed_str(" 42 "), Ok(42));
    assert_eq!(parse_seed_str("18446744073709551615"), Ok(u64::MAX));
    assert!(parse_seed_str("-1").is_err());
    assert!(parse_seed_str("abc").is_err());
    assert!(parse_seed_str("").is_err());

    assert_eq!(parse_seeds_str("1"), Ok(1));
    assert_eq!(parse_seeds_str(" 3 "), Ok(3));
    assert!(parse_seeds_str("0").is_err());
    assert!(parse_seeds_str("-2").is_err());
    assert!(parse_seeds_str("three").is_err());

    assert_eq!(parse_seed_offset_str("0"), Ok(0));
    assert_eq!(parse_seed_offset_str(" 1 "), Ok(1));
    assert_eq!(parse_seed_offset_str("5"), Ok(5));
    assert!(parse_seed_offset_str("-1").is_err());
    assert!(parse_seed_offset_str("nope").is_err());
}

#[test]
fn seed_offset_matches_equivalent_slice_of_multi_seed_run() {
    let mut reg = StepRegistry::new();
    crate::vars::register(&mut reg);

    reg.given("shared seeded setup", |world| {
        let g = world.rng.f64_range("setup_dim", 10.0, 50.0);
        world.record_observation("setup_dim", format!("{g:.4}"));
        Ok(())
    });
    reg.when("tail work draws random parameter", |world| {
        let w = world.rng.f64_range("tail_val", 1.0, 100.0);
        world.record_observation("tail_val", format!("{w:.4}"));
        Ok(())
    });
    reg.then("tail assertion succeeds", |_world| Ok(()));

    const STEPS_1: &[StepSpec] = &[
        StepSpec {
            kind: StepKind::Given,
            text: "shared seeded setup",
        },
        StepSpec {
            kind: StepKind::When,
            text: "tail work draws random parameter",
        },
        StepSpec {
            kind: StepKind::Then,
            text: "tail assertion succeeds",
        },
    ];
    const STEPS_2: &[StepSpec] = &[
        StepSpec {
            kind: StepKind::Given,
            text: "shared seeded setup",
        },
        StepSpec {
            kind: StepKind::When,
            text: "tail work draws random parameter",
        },
        StepSpec {
            kind: StepKind::Then,
            text: "tail assertion succeeds",
        },
    ];

    let suite = vec![
        ScenarioSpec {
            id: "test/seed_slice::alpha",
            file_path: "behavior/test/seed_slice.feature",
            scenario_line: 5,
            feature_name: "Seed Slice Equivalence",
            feature_description: "As a CNC Machinist",
            tags: &[],
            execution_mode: ExecutionMode::Active,
            scenario_name: "Alpha",
            outline_name: None,
            example_row: None,
            steps: STEPS_1,
        },
        ScenarioSpec {
            id: "test/seed_slice::beta",
            file_path: "behavior/test/seed_slice.feature",
            scenario_line: 12,
            feature_name: "Seed Slice Equivalence",
            feature_description: "As a CNC Machinist",
            tags: &[],
            execution_mode: ExecutionMode::Active,
            scenario_name: "Beta",
            outline_name: None,
            example_row: None,
            steps: STEPS_2,
        },
    ];

    for cache_mode in [PrefixCacheMode::Off, PrefixCacheMode::PrefixPartitioned] {
        let full = run_suite_report_for_driver_with_run_options(
            &suite,
            &reg,
            DriverKind::InProcess,
            DEFAULT_BASE_SEED,
            3,
            RunOptions {
                capture_trace: true,
                jobs: 2,
                cache_mode,
                seed_offset: 0,
            },
        );
        assert!(full.is_ok());
        assert_eq!(full.seed_offset, 0);
        assert_eq!(full.seed_iterations, 3);
        assert_eq!(full.traces.len(), 6);

        let sliced = run_suite_report_for_driver_with_run_options(
            &suite,
            &reg,
            DriverKind::InProcess,
            DEFAULT_BASE_SEED,
            2,
            RunOptions {
                capture_trace: true,
                jobs: 2,
                cache_mode,
                seed_offset: 1,
            },
        );
        assert!(sliced.is_ok());
        assert_eq!(sliced.seed_offset, 1);
        assert_eq!(sliced.seed_iterations, 2);
        assert_eq!(sliced.traces.len(), 4);

        let expected_tail: Vec<_> = full
            .traces
            .iter()
            .filter(|t| t.iteration == 1 || t.iteration == 2)
            .collect();
        assert_eq!(expected_tail.len(), sliced.traces.len());

        for (got, exp) in sliced.traces.iter().zip(expected_tail.iter()) {
            assert_eq!(got.scenario_id, exp.scenario_id);
            assert_eq!(got.base_seed, exp.base_seed);
            assert_eq!(got.iteration, exp.iteration);
            assert_eq!(got.scenario_seed, exp.scenario_seed);
            assert_eq!(got.outcome, exp.outcome);
            let got_json = serde_json::to_string(&got.entries);
            let exp_json = serde_json::to_string(&exp.entries);
            assert_eq!(
                got_json.ok(),
                exp_json.ok(),
                "value log diverged for {} iter {} ({cache_mode})",
                got.scenario_id,
                got.iteration
            );
        }
    }
}

#[test]
fn multi_driver_report_json_schema_contains_all_telemetry_fields() {
    let mut reg = StepRegistry::new();
    reg.given("shared telemetry root", |_world| Ok(()));
    reg.when("telemetry action runs", |_world| Ok(()));
    reg.then("telemetry passes", |_world| Ok(()));

    const STEPS: &[StepSpec] = &[
        StepSpec {
            kind: StepKind::Given,
            text: "shared telemetry root",
        },
        StepSpec {
            kind: StepKind::When,
            text: "telemetry action runs",
        },
        StepSpec {
            kind: StepKind::Then,
            text: "telemetry passes",
        },
    ];
    let suite = vec![
        ScenarioSpec {
            id: "test/json::one",
            file_path: "behavior/test/json.feature",
            scenario_line: 3,
            feature_name: "Report JSON",
            feature_description: "As a CNC Machinist",
            tags: &[],
            execution_mode: ExecutionMode::Active,
            scenario_name: "One",
            outline_name: None,
            example_row: None,
            steps: STEPS,
        },
        ScenarioSpec {
            id: "test/json::two",
            file_path: "behavior/test/json.feature",
            scenario_line: 9,
            feature_name: "Report JSON",
            feature_description: "As a CNC Machinist",
            tags: &[],
            execution_mode: ExecutionMode::Active,
            scenario_name: "Two",
            outline_name: None,
            example_row: None,
            steps: STEPS,
        },
    ];

    let report = run_multi_driver_suite_report_with_run_options(
        &suite,
        &reg,
        DriverSelection::Single(DriverKind::InProcess),
        99,
        2,
        RunOptions {
            capture_trace: false,
            jobs: 1,
            cache_mode: PrefixCacheMode::PrefixPartitioned,
            seed_offset: 1,
        },
    );

    let rendered = match serde_json::to_value(report.to_json_report()) {
        Ok(v) => v,
        Err(err) => panic!("failed to serialize report JSON: {err}"),
    };
    assert_eq!(rendered["schema_version"], REPORT_JSON_SCHEMA_VERSION);
    assert_eq!(rendered["ok"], true);
    assert_eq!(rendered["base_seed"], 99);
    assert_eq!(rendered["seed_offset"], 1);
    assert_eq!(rendered["seed_iterations"], 2);
    assert_eq!(rendered["jobs"], 1);
    assert_eq!(rendered["cache_mode"], "prefix-partitioned");
    assert_eq!(rendered["total_unsupported"], 0);
    assert_eq!(rendered["total_ignored"], 0);
    assert!(rendered["elapsed_secs"].is_f64());

    let Some(drivers) = rendered["drivers"].as_array() else {
        panic!("expected drivers array in report JSON");
    };
    assert_eq!(drivers.len(), 1);
    let drv = &drivers[0];
    assert_eq!(drv["driver"], "in-process");
    assert_eq!(drv["ok"], true);
    assert_eq!(drv["total"], 2);
    assert_eq!(drv["applicable"], 2);
    assert_eq!(drv["supported"], 2);
    assert_eq!(drv["passed"], 2);
    assert_eq!(drv["failed"], 0);
    assert_eq!(drv["ignored"], 0);
    assert_eq!(drv["disabled"], 0);
    assert_eq!(drv["unsupported"], 0);
    assert_eq!(drv["not_applicable"], 0);
    assert_eq!(drv["base_seed"], 99);
    assert_eq!(drv["seed_offset"], 1);
    assert_eq!(drv["seed_iterations"], 2);
    assert_eq!(drv["jobs"], 1);
    assert_eq!(drv["cache_mode"], "prefix-partitioned");
    let stats = &drv["prefix_cache_stats"];
    assert_eq!(stats["scenarios_total"], 4);
    assert_eq!(stats["scenarios_with_hit"], 2);
    assert_eq!(stats["given_steps_total"], 4);
    assert_eq!(stats["given_steps_reused"], 2);
    assert_eq!(stats["snapshots_stored"], 2);
    assert_eq!(stats["snapshots_bypassed_ineligible"], 0);
    assert!(stats["scenario_hit_rate_pct"].is_f64());
    assert!(stats["given_step_reuse_pct"].is_f64());

    assert!(report.format_terminal().contains("offset 1"));
    assert!(report.format_markdown().contains("`offset=1`"));
}
