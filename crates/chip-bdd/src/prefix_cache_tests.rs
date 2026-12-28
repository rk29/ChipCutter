//! Unit tests verifying per-backend [`PrefixSnapshot`] caching safety invariants:
//! - Preserving `world.vars` and `world.value_log` (including `ValueLogEntry::CacheRestored`) on
//!   both passing traces and failure dumps
//! - Strict per-backend isolation across `in-process`, `cli`, `gui`, and `mcp`
//! - Prefix-seeded `GenCtx` during `Given` + scenario-seeded `GenCtx` tail re-seeding on `When`
//! - Automatic bypass on non-cloneable handles (`TempExtractGuard`, live `GuiState`/`require_gui`)
//! - `GuiDriver` hybrid scene-snapshot re-install via `install_headless_scene(...)`
//! - `InProcessDriver` `UndoHistory` preservation across cache hits
//! - Cache-ON vs Cache-OFF pass/fail equivalence on real catalog scenarios.

use std::sync::atomic::{AtomicUsize, Ordering};

use crate::{
    ExecutionMode, PrefixCache, PrefixCacheKey, PrefixSnapshot, ScenarioSpec, StepError, StepKind,
    StepRegistry, StepSpec, ValueLogEntry, build_default_registry, catalog::ALL_SCENARIOS,
    driver::DriverKind, gen_ctx::DEFAULT_BASE_SEED, prefix_cache::hash_given_prefix,
    run_scenario_once_with_driver_cached, run_suite_report_for_driver_with_options,
};

#[test]
fn prefix_cache_preserves_vars_and_value_log_on_hits_and_failure_dumps() {
    static GIVEN_RUNS: AtomicUsize = AtomicUsize::new(0);
    GIVEN_RUNS.store(0, Ordering::SeqCst);

    let mut reg = StepRegistry::new();
    crate::vars::register(&mut reg);
    reg.given("a deterministic setup marker", |world| {
        GIVEN_RUNS.fetch_add(1, Ordering::SeqCst);
        let dx = world.vars.get_f64("dx")?;
        world.record_observation("setup_dx", format!("{dx:.2}"));
        Ok(())
    });
    reg.when("I verify variable preservation", |world| {
        let dx = world.vars.get_f64("dx")?;
        world.record_observation("when_dx", format!("{dx:.2}"));
        Ok(())
    });
    reg.then("the variable is within range", |world| {
        let dx = world.vars.get_f64("dx")?;
        if !(20.0..=40.0).contains(&dx) {
            return Err(StepError::Assertion(format!("dx out of range: {dx}")));
        }
        Ok(())
    });
    reg.then("an intentional failure occurs", |_world| {
        Err(StepError::Assertion("deliberate failure".to_string()))
    });

    const STEPS_PASS: &[StepSpec] = &[
        StepSpec {
            kind: StepKind::Given,
            text: r#"a variable "dx" with an arbitrary value between 20 and 40"#,
        },
        StepSpec {
            kind: StepKind::Given,
            text: "a deterministic setup marker",
        },
        StepSpec {
            kind: StepKind::When,
            text: "I verify variable preservation",
        },
        StepSpec {
            kind: StepKind::Then,
            text: "the variable is within range",
        },
    ];
    const STEPS_FAIL: &[StepSpec] = &[
        StepSpec {
            kind: StepKind::Given,
            text: r#"a variable "dx" with an arbitrary value between 20 and 40"#,
        },
        StepSpec {
            kind: StepKind::Given,
            text: "a deterministic setup marker",
        },
        StepSpec {
            kind: StepKind::When,
            text: "I verify variable preservation",
        },
        StepSpec {
            kind: StepKind::Then,
            text: "an intentional failure occurs",
        },
    ];

    let sc_a = ScenarioSpec {
        id: "test/prefix::scenario_a",
        file_path: "behavior/test/prefix.feature",
        scenario_line: 1,
        feature_name: "Prefix Cache Test",
        feature_description: "As a CNC Machinist",
        tags: &[],
        execution_mode: ExecutionMode::Active,
        scenario_name: "Scenario A",
        outline_name: None,
        example_row: None,
        steps: STEPS_PASS,
    };
    let sc_b = ScenarioSpec {
        id: "test/prefix::scenario_b",
        file_path: "behavior/test/prefix.feature",
        scenario_line: 1,
        feature_name: "Prefix Cache Test",
        feature_description: "As a CNC Machinist",
        tags: &[],
        execution_mode: ExecutionMode::Active,
        scenario_name: "Scenario B",
        outline_name: None,
        example_row: None,
        steps: STEPS_PASS,
    };
    let sc_fail = ScenarioSpec {
        id: "test/prefix::scenario_fail",
        file_path: "behavior/test/prefix.feature",
        scenario_line: 1,
        feature_name: "Prefix Cache Test",
        feature_description: "As a CNC Machinist",
        tags: &[],
        execution_mode: ExecutionMode::Active,
        scenario_name: "Scenario Fail",
        outline_name: None,
        example_row: None,
        steps: STEPS_FAIL,
    };

    let mut cache = PrefixCache::default();

    // First scenario populates cache (executes Given steps once).
    let Ok((_, log_a)) = run_scenario_once_with_driver_cached(
        &sc_a,
        &reg,
        DriverKind::InProcess,
        DEFAULT_BASE_SEED,
        0,
        Some(&mut cache),
    ) else {
        panic!("scenario A should pass");
    };
    assert_eq!(GIVEN_RUNS.load(Ordering::SeqCst), 1);

    let dx_a = log_a.entries().iter().find_map(|e| match e {
        ValueLogEntry::VarAssigned { name, value, .. } if name == "dx" => Some(value.clone()),
        _ => None,
    });
    assert!(dx_a.is_some(), "expected VarAssigned entry for dx in log_a");

    // Second scenario reuses cached prefix without re-running Given step!
    let Ok((_, log_b)) = run_scenario_once_with_driver_cached(
        &sc_b,
        &reg,
        DriverKind::InProcess,
        DEFAULT_BASE_SEED,
        0,
        Some(&mut cache),
    ) else {
        panic!("scenario B should pass");
    };
    assert_eq!(
        GIVEN_RUNS.load(Ordering::SeqCst),
        1,
        "cached Given step must not re-execute on hit"
    );

    let dx_b = log_b.entries().iter().find_map(|e| match e {
        ValueLogEntry::VarAssigned { name, value, .. } if name == "dx" => Some(value.clone()),
        _ => None,
    });
    assert_eq!(dx_a, dx_b, "restored $dx must match cached prefix exactly");
    assert!(
        log_b.entries().iter().any(|e| matches!(
            e,
            ValueLogEntry::CacheRestored {
                prefix_steps: 2,
                snapshot_key
            } if snapshot_key.starts_with("in-process:")
        )),
        "expected CacheRestored provenance marker in value_log: {:?}",
        log_b.entries()
    );

    // Failure dump on cached prefix MUST still show restored $dx AND [cache] provenance!
    let Err(err) = run_scenario_once_with_driver_cached(
        &sc_fail,
        &reg,
        DriverKind::InProcess,
        DEFAULT_BASE_SEED,
        0,
        Some(&mut cache),
    ) else {
        panic!("sc_fail must fail");
    };
    let rendered = format!("{err}");
    assert!(
        rendered.contains("[var]   $dx ="),
        "failure dump must include restored variable assignment:\n{rendered}"
    );
    assert!(
        rendered.contains("[cache] restored prefix (2 steps, key=in-process:"),
        "failure dump must include cache provenance:\n{rendered}"
    );
}

#[test]
fn prefix_cache_strictly_isolates_backends_and_reseeds_when_tail() {
    let mut reg = StepRegistry::new();
    reg.given("a shared pure setup", |world| {
        world.record_observation("given_driver", world.driver_kind.as_str());
        world.mark_driver_exercised();
        Ok(())
    });
    reg.when("I draw a tail random value", |world| {
        let v = world.rng.u32_range("tail_draw", 0, u32::MAX);
        world.record_observation("tail_draw", v.to_string());
        Ok(())
    });
    reg.then("tail value was recorded", |world| {
        if world.value_log.is_empty() {
            return Err(StepError::Assertion("empty log".to_string()));
        }
        Ok(())
    });

    let steps_1 = &[
        StepSpec {
            kind: StepKind::Given,
            text: "a shared pure setup",
        },
        StepSpec {
            kind: StepKind::When,
            text: "I draw a tail random value",
        },
        StepSpec {
            kind: StepKind::Then,
            text: "tail value was recorded",
        },
    ];
    let sc1 = ScenarioSpec {
        id: "test/iso::sc1",
        file_path: "behavior/test/iso.feature",
        scenario_line: 1,
        feature_name: "Isolation",
        feature_description: "As a CNC Machinist",
        tags: &[],
        execution_mode: ExecutionMode::Active,
        scenario_name: "SC1",
        outline_name: None,
        example_row: None,
        steps: steps_1,
    };
    let sc2 = ScenarioSpec {
        id: "test/iso::sc2",
        file_path: "behavior/test/iso.feature",
        scenario_line: 1,
        feature_name: "Isolation",
        feature_description: "As a CNC Machinist",
        tags: &[],
        execution_mode: ExecutionMode::Active,
        scenario_name: "SC2",
        outline_name: None,
        example_row: None,
        steps: steps_1,
    };

    let mut cache = PrefixCache::default();
    let Ok((seed1, log1)) = run_scenario_once_with_driver_cached(
        &sc1,
        &reg,
        DriverKind::InProcess,
        DEFAULT_BASE_SEED,
        0,
        Some(&mut cache),
    ) else {
        panic!("in-process sc1 should pass");
    };
    assert_eq!(cache.len_for_driver(DriverKind::InProcess), 1);
    assert_eq!(cache.len_for_driver(DriverKind::Cli), 0);
    assert_eq!(cache.len_for_driver(DriverKind::Gui), 0);
    assert_eq!(cache.len_for_driver(DriverKind::Mcp), 0);

    // Running on Cli MUST NOT hit InProcess's snapshot!
    let key_cli = PrefixCacheKey {
        driver_kind: DriverKind::Cli,
        prefix_hash: hash_given_prefix(&steps_1[..1]),
        prefix_len: 1,
        base_seed: DEFAULT_BASE_SEED,
        iteration: 0,
    };
    assert!(
        cache.get(&key_cli).is_none(),
        "Cli bucket must never see InProcess snapshots"
    );

    let Ok((_, log_cli)) = run_scenario_once_with_driver_cached(
        &sc1,
        &reg,
        DriverKind::Cli,
        DEFAULT_BASE_SEED,
        0,
        Some(&mut cache),
    ) else {
        panic!("cli sc1 should pass");
    };
    assert!(
        !log_cli
            .entries()
            .iter()
            .any(|e| matches!(e, ValueLogEntry::CacheRestored { .. })),
        "first Cli run must be a cache miss, never reusing InProcess state"
    );
    assert_eq!(cache.len_for_driver(DriverKind::Cli), 1);

    // Second scenario on InProcess hits the prefix cache AND gets a distinct When tail seed!
    let Ok((seed2, log2)) = run_scenario_once_with_driver_cached(
        &sc2,
        &reg,
        DriverKind::InProcess,
        DEFAULT_BASE_SEED,
        0,
        Some(&mut cache),
    ) else {
        panic!("in-process sc2 should pass");
    };
    assert_ne!(seed1, seed2, "scenario tail seeds must remain distinct");

    let draw1 = log1.entries().iter().find_map(|e| match e {
        ValueLogEntry::Observed { label, value, .. } if label == "tail_draw" => Some(value.clone()),
        _ => None,
    });
    let draw2 = log2.entries().iter().find_map(|e| match e {
        ValueLogEntry::Observed { label, value, .. } if label == "tail_draw" => Some(value.clone()),
        _ => None,
    });
    assert_ne!(
        draw1, draw2,
        "distinct scenarios sharing a cached prefix must draw distinct When values"
    );
}

#[test]
fn prefix_cache_bypasses_non_cloneable_handles_and_gui_hybrid_reinstall_works() {
    // 1. Live GUI / TempExtractGuard worlds return None from pure-data capture.
    let mut gui_world = crate::world::BddWorld::new_with_driver(
        crate::gen_ctx::GenCtx::new(42),
        DriverKind::InProcess,
    );
    assert!(
        gui_world.require_gui("live_gui_test").is_ok(),
        "in-process allows require_gui"
    );
    assert!(
        PrefixSnapshot::capture_from_world(&gui_world).is_none(),
        "world marked ineligible via require_gui must bypass snapshotting"
    );

    let mut temp_world = crate::world::BddWorld::new_with_driver(
        crate::gen_ctx::GenCtx::new(43),
        DriverKind::InProcess,
    );
    let Ok(tmp_dir) = chip_project::create_private_temp_extract_dir("bdd_prefix_cache_guard")
    else {
        panic!("tmp dir creation should succeed");
    };
    temp_world
        .project_state
        .temp_guards
        .push(chip_project::TempExtractGuard::new(tmp_dir));
    assert!(
        PrefixSnapshot::capture_from_world(&temp_world).is_none(),
        "world holding TempExtractGuard must bypass snapshotting"
    );

    // 2. GuiDriver hybrid scene-snapshot re-install works on real contextual scenarios with
    //    cache ON vs cache OFF producing 100% identical outcomes.
    let reg = build_default_registry();
    let sample_scenarios: Vec<ScenarioSpec> = ALL_SCENARIOS
        .iter()
        .filter(|sc| {
            sc.file_path == "behavior/setups/stock_modes_and_validation.feature"
                || sc.file_path == "behavior/cad/cad_measurement_tool.feature"
                || sc.file_path
                    == "behavior/setups/per_setup_orientation_and_stock_placement.feature"
        })
        .copied()
        .collect();
    assert!(
        sample_scenarios.len() >= 4,
        "expected sample catalog scenarios for cache-ON vs cache-OFF equivalence check"
    );

    for driver in [DriverKind::InProcess, DriverKind::Gui] {
        let on = run_suite_report_for_driver_with_options(
            &sample_scenarios,
            &reg,
            driver,
            DEFAULT_BASE_SEED,
            1,
            false,
            true,
        );
        let off = run_suite_report_for_driver_with_options(
            &sample_scenarios,
            &reg,
            driver,
            DEFAULT_BASE_SEED,
            1,
            false,
            false,
        );
        assert_eq!(on.active_passed, off.active_passed);
        assert_eq!(on.active_failed, off.active_failed);
        assert_eq!(on.unsupported_by_driver, off.unsupported_by_driver);
        assert_eq!(on.not_applicable_to_driver, off.not_applicable_to_driver);
        assert!(on.is_ok(), "cached run on {driver} must pass");
        let Some(stats) = on.prefix_cache_stats.as_ref() else {
            panic!("cached report must carry PrefixCacheStats");
        };
        assert!(
            stats.snapshots_stored > 0,
            "expected snapshots stored for {driver}"
        );
    }
}

#[test]
fn prefix_cache_preserves_in_process_undo_history() {
    let mut world = crate::world::BddWorld::new_with_driver(
        crate::gen_ctx::GenCtx::new(99),
        DriverKind::InProcess,
    );
    let mut proj = chip_project::ProjectDocument::new("Undo Before");
    let orig_material = proj.workpiece_material.clone();
    let Ok(_) = world
        .driver
        .apply_workpiece_material_presets(&mut proj, "delrin", false)
    else {
        panic!("material edit records undo entry");
    };
    assert_eq!(
        proj.workpiece_material
            .as_ref()
            .map(|m| m.material_id.as_str()),
        Some("delrin")
    );
    world.install_project(proj.clone());

    let Some(snap) = PrefixSnapshot::capture_from_world(&world) else {
        panic!("InProcess world with UndoHistory must be snapshot-eligible");
    };

    let key = PrefixCacheKey {
        driver_kind: DriverKind::InProcess,
        prefix_hash: 0x1234,
        prefix_len: 1,
        base_seed: DEFAULT_BASE_SEED,
        iteration: 0,
    };
    let mut restored_world = crate::world::BddWorld::new_with_driver(
        crate::gen_ctx::GenCtx::new(100),
        DriverKind::InProcess,
    );
    let Ok(()) = snap.restore_into_world(&mut restored_world, &key) else {
        panic!("restore succeeds");
    };

    let mut after_restore_proj = proj.clone();
    let mut dummy_fallback = chip_project::ProjectDocument::new("Fallback Unused");
    dummy_fallback.project_name = "WRONG_FALLBACK".to_string();
    let Ok(undone) = restored_world
        .driver
        .undo_last_project_edit(&mut after_restore_proj, &dummy_fallback)
    else {
        panic!("undo succeeds after snapshot restore");
    };
    assert!(undone, "restored UndoHistory must allow undoing the edit");
    assert_eq!(after_restore_proj.project_name, "Undo Before");
    assert_eq!(
        after_restore_proj.workpiece_material, orig_material,
        "undo must restore prior material from cached UndoHistory rather than fallback"
    );
}
