//! Deterministic negative-assertion unit tests for user-configured simulation routing,
//! single-pass backend/resolution verification, composable toolpath precondition parity,
//! suppressed-setup zero-output handling, and invalid simulation configuration rejection
//! (`behavior/simulation/user_configured_simulation_and_precondition_parity.feature`).

use chip_sim::{
    ActiveSimBackendInfo, SimDiagnosticCounts, SimEngineKind, SimulationMetricsReport,
    StockErrorReport,
};

use crate::{
    driver::DriverGenerateSummary,
    steps::{
        params::{InvalidSimConfigFault, SimResolutionTier, UserSimBackend, UserSimEngine},
        simulation::{
            engine_routing_and_preconditions::{
                verify_all_enabled_ops_positive_cutting_distance,
                verify_configured_sim_zero_critical, verify_expected_sim_engine,
                verify_finite_sim_metrology, verify_positive_removal_and_zero_critical,
                verify_precondition_matches_direct_generation, verify_recorded_sim_pass_count,
                verify_sim_backend_and_resolution, verify_sim_config_rejected,
                verify_zero_generated_toolpaths, verify_zero_generation_errors,
            },
            state::ToolpathParitySnapshot,
        },
    },
};

fn sample_metrics(
    stock_kind: &str,
    is_gpu: bool,
    removed_mm3: f64,
    critical_errors: usize,
) -> SimulationMetricsReport {
    SimulationMetricsReport {
        setup_id: "setup_1".to_string(),
        setup_name: "Setup 1".to_string(),
        engine: if stock_kind == "tri_dexel" {
            SimEngineKind::TriDexel
        } else {
            SimEngineKind::Heightmap
        },
        backend: ActiveSimBackendInfo {
            adapter_name: if is_gpu { "Vulkan Adapter" } else { "CPU" }.to_string(),
            backend_api: if is_gpu { "Vulkan" } else { "CPU" }.to_string(),
            is_gpu,
        },
        stock_kind: stock_kind.to_string(),
        carried_over_from_setup: None,
        passed: critical_errors == 0,
        initial_stock_volume_mm3: 10_000.0,
        starting_stock_volume_mm3: 10_000.0,
        remaining_stock_volume_mm3: (10_000.0 - removed_mm3).max(0.0),
        removed_volume_mm3: removed_mm3,
        total_time_sec: 12.5,
        cutting_time_sec: 10.0,
        rapid_time_sec: 2.5,
        dwell_time_sec: 0.0,
        tool_change_time_sec: 0.0,
        total_distance_mm: 250.0,
        critical_error_count: critical_errors,
        warning_count: 0,
        diagnostic_count: critical_errors,
        issue_counts: SimDiagnosticCounts::default(),
        diagnostics: Vec::new(),
        error_report: Some(StockErrorReport {
            tolerance_mm: 0.05,
            target_volume_mm3: 9_000.0,
            excess_volume_mm3: 50.0,
            gouge_volume_mm3: 0.0,
            total_error_volume_mm3: 50.0,
            error_volume_pct_of_target: 0.55,
            material_removal_efficiency_pct: 95.0,
            sample_count: 2_000,
            rms_error_mm: 0.005,
            excess_rms_mm: 0.005,
            gouge_rms_mm: 0.0,
            mean_abs_error_mm: 0.004,
            mean_signed_error_mm: 0.004,
            p95_abs_error_mm: 0.012,
            p99_abs_error_mm: 0.014,
            max_excess_mm: 0.015,
            max_excess_location_wcs: None,
            max_gouge_mm: 0.002,
            max_gouge_location_wcs: None,
            in_tolerance_surface_pct: 99.5,
            per_operation: Vec::new(),
            holding_stub_volume_mm3: None,
            part_excess_volume_mm3: None,
        }),
        surface_finish_report: None,
        multi_setup: None,
    }
}

fn sample_tp_snap(op_id: &str, segs: usize, dist: f64, max_x: f64) -> ToolpathParitySnapshot {
    ToolpathParitySnapshot {
        op_id: op_id.to_string(),
        segment_count: segs,
        cutting_distance_mm: dist,
        bounds_min_wcs: [-20.0, -15.0, -5.0],
        bounds_max_wcs: [max_x, 15.0, 0.0],
    }
}

#[test]
fn verify_expected_sim_engine_rejects_mismatched_engine() {
    let hf = sample_metrics("heightfield", false, 250.0, 0);
    let td = sample_metrics("tri_dexel", false, 250.0, 0);
    let cyl = sample_metrics("cylindrical", false, 250.0, 0);

    assert!(verify_expected_sim_engine(&hf, UserSimEngine::TopDown25d).is_ok());
    assert!(verify_expected_sim_engine(&td, UserSimEngine::Volumetric3d).is_ok());
    assert!(verify_expected_sim_engine(&cyl, UserSimEngine::Rotary4Axis).is_ok());

    assert!(verify_expected_sim_engine(&hf, UserSimEngine::Volumetric3d).is_err());
    assert!(verify_expected_sim_engine(&hf, UserSimEngine::Rotary4Axis).is_err());
    assert!(verify_expected_sim_engine(&td, UserSimEngine::TopDown25d).is_err());
    assert!(verify_expected_sim_engine(&td, UserSimEngine::Rotary4Axis).is_err());
    assert!(verify_expected_sim_engine(&cyl, UserSimEngine::TopDown25d).is_err());
    assert!(verify_expected_sim_engine(&cyl, UserSimEngine::Volumetric3d).is_err());
}

#[test]
fn verify_finite_sim_metrology_rejects_missing_or_non_finite_values() {
    let good = sample_metrics("tri_dexel", false, 250.0, 0);
    assert!(verify_finite_sim_metrology(&good).is_ok());

    let mut no_err_rep = good.clone();
    no_err_rep.error_report = None;
    assert!(verify_finite_sim_metrology(&no_err_rep).is_err());

    let mut nan_rem = good.clone();
    nan_rem.remaining_stock_volume_mm3 = f64::NAN;
    assert!(verify_finite_sim_metrology(&nan_rem).is_err());

    let mut neg_removed = good.clone();
    neg_removed.removed_volume_mm3 = -1.0;
    assert!(verify_finite_sim_metrology(&neg_removed).is_err());

    let mut inf_gouge = good;
    if let Some(ref mut er) = inf_gouge.error_report {
        er.max_gouge_mm = f64::INFINITY;
    }
    assert!(verify_finite_sim_metrology(&inf_gouge).is_err());
}

#[test]
fn verify_sim_backend_and_resolution_rejects_wrong_backend_or_tier() {
    let cpu = sample_metrics("tri_dexel", false, 100.0, 0);
    let gpu = sample_metrics("tri_dexel", true, 100.0, 0);

    assert!(
        verify_sim_backend_and_resolution(
            &cpu,
            Some(SimResolutionTier::Fine),
            UserSimBackend::Cpu,
            SimResolutionTier::Fine
        )
        .is_ok()
    );
    assert!(
        verify_sim_backend_and_resolution(
            &gpu,
            Some(SimResolutionTier::Standard),
            UserSimBackend::Gpu,
            SimResolutionTier::Standard
        )
        .is_ok()
    );

    // Wrong backend
    assert!(
        verify_sim_backend_and_resolution(
            &cpu,
            Some(SimResolutionTier::Standard),
            UserSimBackend::Gpu,
            SimResolutionTier::Standard
        )
        .is_err()
    );
    assert!(
        verify_sim_backend_and_resolution(
            &gpu,
            Some(SimResolutionTier::Fine),
            UserSimBackend::Cpu,
            SimResolutionTier::Fine
        )
        .is_err()
    );

    // Wrong resolution tier or missing tier
    assert!(
        verify_sim_backend_and_resolution(
            &cpu,
            Some(SimResolutionTier::Standard),
            UserSimBackend::Cpu,
            SimResolutionTier::Fine
        )
        .is_err()
    );
    assert!(
        verify_sim_backend_and_resolution(
            &gpu,
            None,
            UserSimBackend::Gpu,
            SimResolutionTier::Standard
        )
        .is_err()
    );
}

#[test]
fn verify_positive_removal_zero_critical_and_exact_pass_count() {
    let clean = sample_metrics("tri_dexel", false, 125.0, 0);
    assert!(verify_positive_removal_and_zero_critical(&clean).is_ok());
    assert!(verify_configured_sim_zero_critical(&clean).is_ok());

    let zero_removed = sample_metrics("tri_dexel", false, 0.0, 0);
    assert!(verify_positive_removal_and_zero_critical(&zero_removed).is_err());

    let critical_err = sample_metrics("tri_dexel", false, 125.0, 2);
    assert!(verify_positive_removal_and_zero_critical(&critical_err).is_err());
    assert!(verify_configured_sim_zero_critical(&critical_err).is_err());

    assert!(verify_recorded_sim_pass_count(1, 1).is_ok());
    assert!(verify_recorded_sim_pass_count(0, 1).is_err());
    assert!(verify_recorded_sim_pass_count(2, 1).is_err());
}

#[test]
fn verify_precondition_vs_direct_generation_and_enabled_op_cutting_distance() {
    let ids = vec!["op_1".to_string(), "op_2".to_string()];
    let pre = vec![
        sample_tp_snap("op_1", 40, 180.0, 20.0),
        sample_tp_snap("op_2", 95, 420.0, 20.0),
    ];
    let direct = pre.clone();

    assert!(verify_all_enabled_ops_positive_cutting_distance(&ids, &pre).is_ok());
    assert!(verify_precondition_matches_direct_generation(&pre, &direct).is_ok());

    // Zero cutting distance fails
    let mut zero_cut = pre.clone();
    zero_cut[1].cutting_distance_mm = 0.0;
    assert!(verify_all_enabled_ops_positive_cutting_distance(&ids, &zero_cut).is_err());

    // Missing op fails
    assert!(verify_all_enabled_ops_positive_cutting_distance(&ids, &pre[..1]).is_err());
    assert!(verify_all_enabled_ops_positive_cutting_distance(&[], &[]).is_err());

    // Mismatched segment count fails
    let mut bad_segs = direct.clone();
    bad_segs[0].segment_count = 41;
    assert!(verify_precondition_matches_direct_generation(&pre, &bad_segs).is_err());

    // Mismatched bounds fails
    let mut bad_bounds = direct.clone();
    bad_bounds[1].bounds_max_wcs[0] = 25.0;
    assert!(verify_precondition_matches_direct_generation(&pre, &bad_bounds).is_err());

    // Mismatched op ID fails
    let mut bad_id = direct;
    bad_id[0].op_id = "op_other".to_string();
    assert!(verify_precondition_matches_direct_generation(&pre, &bad_id).is_err());
}

#[test]
fn verify_zero_generated_and_zero_errors_reject_nonzero_or_missing_outcomes() {
    let empty_ok = DriverGenerateSummary {
        generated_count: 0,
        error_count: 0,
        warning_count: 0,
        generated_ops: Vec::new(),
    };
    assert!(verify_zero_generated_toolpaths(Some(&empty_ok)).is_ok());
    assert!(verify_zero_generation_errors(Some(&empty_ok)).is_ok());

    let non_empty = DriverGenerateSummary {
        generated_count: 2,
        error_count: 0,
        warning_count: 0,
        generated_ops: vec![
            ("setup_1".to_string(), "op_1".to_string()),
            ("setup_1".to_string(), "op_2".to_string()),
        ],
    };
    assert!(verify_zero_generated_toolpaths(Some(&non_empty)).is_err());
    assert!(verify_zero_generated_toolpaths(None).is_err());

    let with_err = DriverGenerateSummary {
        generated_count: 0,
        error_count: 1,
        warning_count: 0,
        generated_ops: Vec::new(),
    };
    assert!(verify_zero_generation_errors(Some(&with_err)).is_err());
    assert!(verify_zero_generation_errors(None).is_err());
}

#[test]
fn verify_sim_config_rejected_detects_missing_wrong_or_empty_error() {
    let eng_err = (
        "unknown-simulation-engine".to_string(),
        "unknown simulation engine 'bogus'".to_string(),
    );
    let be_err = (
        "unknown-compute-backend".to_string(),
        "unknown simulation backend 'bogus'".to_string(),
    );
    let res_err = (
        "unknown-resolution-tier".to_string(),
        "unknown simulation resolution 'bogus'".to_string(),
    );

    assert!(
        verify_sim_config_rejected(
            Some(&eng_err),
            InvalidSimConfigFault::UnknownSimulationEngine
        )
        .is_ok()
    );
    assert!(
        verify_sim_config_rejected(Some(&be_err), InvalidSimConfigFault::UnknownComputeBackend)
            .is_ok()
    );
    assert!(
        verify_sim_config_rejected(Some(&res_err), InvalidSimConfigFault::UnknownResolutionTier)
            .is_ok()
    );

    // Missing rejection fails
    assert!(
        verify_sim_config_rejected(None, InvalidSimConfigFault::UnknownSimulationEngine).is_err()
    );
    // Wrong code fails
    assert!(
        verify_sim_config_rejected(
            Some(&be_err),
            InvalidSimConfigFault::UnknownSimulationEngine
        )
        .is_err()
    );
    assert!(
        verify_sim_config_rejected(Some(&eng_err), InvalidSimConfigFault::UnknownResolutionTier)
            .is_err()
    );
    // Empty message fails
    let empty_msg = ("unknown-simulation-engine".to_string(), "   ".to_string());
    assert!(
        verify_sim_config_rejected(
            Some(&empty_msg),
            InvalidSimConfigFault::UnknownSimulationEngine
        )
        .is_err()
    );
}
