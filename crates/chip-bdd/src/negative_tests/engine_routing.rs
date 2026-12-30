//! Deterministic negative-assertion unit tests for user-configured simulation routing,
//! single-pass backend/resolution verification, composable toolpath precondition parity,
//! suppressed-setup zero-output handling, and invalid simulation configuration rejection.

use chip_sim::{ActiveSimBackendInfo, SimEngineKind, SimulationMetricsReport, StockErrorReport};

use super::empty_sim_metrics;
use crate::{
    driver::DriverGenerateSummary,
    steps::{
        params::{InvalidSimConfigFault, SimResolutionTier, UserSimBackend, UserSimEngine},
        simulation::{engine_routing_and_preconditions::*, state::ToolpathParitySnapshot},
    },
};

fn sample_metrics(
    stock_kind: &str,
    is_gpu: bool,
    removed_mm3: f64,
    critical_errors: usize,
) -> SimulationMetricsReport {
    SimulationMetricsReport {
        engine: if stock_kind == "tri_dexel" {
            SimEngineKind::TriDexel
        } else {
            SimEngineKind::Heightmap
        },
        backend: ActiveSimBackendInfo {
            adapter_name: if is_gpu { "Vulkan Adapter" } else { "CPU" }.into(),
            backend_api: if is_gpu { "Vulkan" } else { "CPU" }.into(),
            is_gpu,
        },
        stock_kind: stock_kind.into(),
        passed: critical_errors == 0,
        initial_stock_volume_mm3: 10_000.0,
        starting_stock_volume_mm3: 10_000.0,
        remaining_stock_volume_mm3: (10_000.0 - removed_mm3).max(0.0),
        removed_volume_mm3: removed_mm3,
        total_time_sec: 12.5,
        cutting_time_sec: 10.0,
        rapid_time_sec: 2.5,
        total_distance_mm: 250.0,
        critical_error_count: critical_errors,
        diagnostic_count: critical_errors,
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
        ..empty_sim_metrics()
    }
}

fn sample_tp_snap(op_id: &str, segs: usize, dist: f64, max_x: f64) -> ToolpathParitySnapshot {
    ToolpathParitySnapshot {
        op_id: op_id.into(),
        segment_count: segs,
        cutting_distance_mm: dist,
        bounds_min_wcs: [-20.0, -15.0, -5.0],
        bounds_max_wcs: [max_x, 15.0, 0.0],
    }
}

#[test]
fn verify_expected_sim_engine_rejects_mismatched_engine() {
    let cases = [
        (
            sample_metrics("heightfield", false, 250.0, 0),
            UserSimEngine::TopDown25d,
        ),
        (
            sample_metrics("tri_dexel", false, 250.0, 0),
            UserSimEngine::Volumetric3d,
        ),
        (
            sample_metrics("cylindrical", false, 250.0, 0),
            UserSimEngine::Rotary4Axis,
        ),
    ];
    for (m, expected) in &cases {
        for &eng in &[
            UserSimEngine::TopDown25d,
            UserSimEngine::Volumetric3d,
            UserSimEngine::Rotary4Axis,
        ] {
            assert_eq!(verify_expected_sim_engine(m, eng).is_ok(), eng == *expected);
        }
    }
}

#[test]
fn verify_finite_sim_metrology_rejects_missing_or_non_finite_values() {
    assert_rejects_mutations!(
        sample_metrics("tri_dexel", false, 250.0, 0),
        verify_finite_sim_metrology,
        [
            |m| m.error_report = None,
            |m| m.remaining_stock_volume_mm3 = f64::NAN,
            |m| m.removed_volume_mm3 = -1.0,
            |m| {
                if let Some(er) = &mut m.error_report {
                    er.max_gouge_mm = f64::INFINITY;
                }
            },
        ]
    );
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
    assert!(
        verify_positive_removal_and_zero_critical(&sample_metrics("tri_dexel", false, 0.0, 0))
            .is_err()
    );
    let critical_err = sample_metrics("tri_dexel", false, 125.0, 2);
    assert!(verify_positive_removal_and_zero_critical(&critical_err).is_err());
    assert!(verify_configured_sim_zero_critical(&critical_err).is_err());

    assert!(verify_recorded_sim_pass_count(1, 1).is_ok());
    assert!(verify_recorded_sim_pass_count(0, 1).is_err());
    assert!(verify_recorded_sim_pass_count(2, 1).is_err());
}

#[test]
fn verify_precondition_vs_direct_generation_and_enabled_op_cutting_distance() {
    let ids = vec!["op_1".into(), "op_2".into()];
    let pre = vec![
        sample_tp_snap("op_1", 40, 180.0, 20.0),
        sample_tp_snap("op_2", 95, 420.0, 20.0),
    ];

    assert!(verify_all_enabled_ops_positive_cutting_distance(&ids, &pre[..1]).is_err());
    assert!(verify_all_enabled_ops_positive_cutting_distance(&[], &[]).is_err());
    assert_rejects_mutations!(
        pre,
        |s| verify_all_enabled_ops_positive_cutting_distance(&ids, s),
        [|s| s[1].cutting_distance_mm = 0.0]
    );
    assert_rejects_mutations!(
        pre,
        |s| verify_precondition_matches_direct_generation(&pre, s),
        [
            |s| s[0].segment_count = 41,
            |s| s[1].bounds_max_wcs[0] = 25.0,
            |s| s[0].op_id = "op_other".into(),
        ]
    );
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
    assert!(verify_zero_generated_toolpaths(None).is_err());
    assert!(verify_zero_generation_errors(None).is_err());

    let non_empty = DriverGenerateSummary {
        generated_count: 2,
        error_count: 0,
        warning_count: 0,
        generated_ops: vec![
            ("setup_1".into(), "op_1".into()),
            ("setup_1".into(), "op_2".into()),
        ],
    };
    assert!(verify_zero_generated_toolpaths(Some(&non_empty)).is_err());

    let with_err = DriverGenerateSummary {
        generated_count: 0,
        error_count: 1,
        warning_count: 0,
        generated_ops: Vec::new(),
    };
    assert!(verify_zero_generation_errors(Some(&with_err)).is_err());
}

#[test]
fn verify_sim_config_rejected_detects_missing_wrong_or_empty_error() {
    let eng_err = (
        "unknown-simulation-engine".into(),
        "unknown simulation engine 'bogus'".into(),
    );
    let be_err = (
        "unknown-compute-backend".into(),
        "unknown simulation backend 'bogus'".into(),
    );
    let res_err = (
        "unknown-resolution-tier".into(),
        "unknown simulation resolution 'bogus'".into(),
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
    assert!(
        verify_sim_config_rejected(None, InvalidSimConfigFault::UnknownSimulationEngine).is_err()
    );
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
    assert!(
        verify_sim_config_rejected(
            Some(&("unknown-simulation-engine".into(), "   ".into())),
            InvalidSimConfigFault::UnknownSimulationEngine
        )
        .is_err()
    );
}
