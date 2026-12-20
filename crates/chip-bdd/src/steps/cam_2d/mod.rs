//! BDD steps for Tool Library, Fusion 360 Import, Cutter Validation, 2.5D Operations
//! (Facing, Pocket, Contour Tabs & Rest, Drilling/Helical Boring, Thread Milling,
//! Chamfer/Engraving), and Two-Stage V-Carve Clearing & V-Inlay Male Plugs.

mod chamfer_and_vcarve;
mod drilling_and_thread;
mod extended_presets_p45;
mod facing_and_pocket;
mod pocket_strategies;
mod state;
mod tools_and_fusion;

#[cfg(test)]
mod tests;

use crate::{
    registry::{StepError, StepRegistry},
    steps::{
        common::generate_project_for_world,
        params::{
            CamGenErrorKind, CamToolValidationErrorKind, HistoryRestoreAction, ValidationOutcome,
        },
    },
    world::BddWorld,
};

#[cfg(test)]
pub use chamfer_and_vcarve::{
    EdgeChamferExpectation, verify_curve_trace_strokes,
    verify_edge_chamfer_kinematics_and_floor_clearance, verify_inlay_mirrored_plug_preservation,
};
pub(crate) use drilling_and_thread::{
    then_invalid_thread_mill_ops_fail, then_undersized_hole_fails_for_both_ops,
};
#[cfg(test)]
pub use drilling_and_thread::{
    verify_drill_cycles_and_tip_breakthrough, verify_helical_bore_inner_arc_feed,
    verify_thread_mill_helical_entry_exit_and_pitch,
};
#[cfg(test)]
pub use extended_presets_p45::{
    verify_external_boss_thread_mill, verify_finishing_plate_clearance,
    verify_narrow_slot_reach_blocked, verify_one_way_conventional_facing,
    verify_rest_corner_slowdown, verify_rest_corner_slowdown_and_plate_clearance,
    verify_standard_slot_undercut_preset_toolpath, verify_vcarve_adaptive_flat_clearing,
};
pub(crate) use facing_and_pocket::{
    given_setup_with_outer_contour_rectangular_tabs, then_narrow_pocket_generation_fails,
};
#[cfg(test)]
pub use facing_and_pocket::{
    verify_enclosed_pocket_helical_entry, verify_facing_bounds_and_z,
    verify_rectangular_tab_vertical_retracts, verify_rest_cuts_restricted_to_corners,
};
#[cfg(test)]
pub use pocket_strategies::{
    WallFinishExpectation, verify_adaptive_both_ways_micro_lift, verify_adaptive_climb_thinned,
    verify_adaptive_conventional_nominal, verify_adaptive_options_trio, verify_direct_plunge_entry,
    verify_empty_selection_pocket_error, verify_even_stepdown_minimum_retract,
    verify_invalid_pocket_ops_errors, verify_linear_ramp_entry,
    verify_open_channel_free_air_and_breakout, verify_oversized_stepover_pocket_error,
    verify_pre_drilled_pilot_entry, verify_rough_only_pocket_omits_finish,
    verify_u_channel_simulated_stock_probes, verify_uneven_stepdown_full_clearance,
    verify_wall_finish_leads_overlap_and_allowance, verify_zigzag_angle_and_perimeter,
};
pub(crate) use pocket_strategies::{
    then_invalid_pocket_ops_fail, then_narrow_slot_helical_fallback_warns,
};
pub use state::Cam2dState;
pub(crate) use tools_and_fusion::{
    then_generation_rejects_incompatible_cutters, then_validation_rejects_incompatible_cutters,
};
#[cfg(test)]
pub use tools_and_fusion::{
    verify_coupled_feeds_and_speeds, verify_fusion_malformed_rejected,
    verify_fusion_traversal_rejected, verify_invalid_cutter_diagnostics,
    verify_radial_chip_thinning_hint,
};

pub fn register(reg: &mut StepRegistry) {
    // Shared canonical When & Then steps (reusable step library)
    reg.when("I validate the project", when_validate_project);
    reg.when(
        "I attempt to generate toolpaths for the setup",
        when_attempt_generate_toolpaths_for_setup,
    );
    reg.then_param(
        "project validation reports {outcome:ValidationOutcome}",
        then_project_validation_reports_outcome,
    );
    reg.then_param(
        "project validation reports {kind:CamToolValidationErrorKind} CAM error",
        then_cam_validation_reports_error_kind,
    );
    reg.then_param(
        "toolpath generation fails with a {kind:CamGenErrorKind} CAM error",
        then_cam_toolpath_gen_fails_with_kind,
    );
    reg.then(
        "toolpath generation fails with an incompatible-cutter CAM error",
        tools_and_fusion::then_generation_rejects_incompatible_cutters,
    );
    reg.then(
        "reloading the saved project preserves the configured state identically",
        then_reloading_saved_project_preserves_state,
    );
    reg.then_param(
        "{history:HistoryRestoreAction} the prior project-state",
        then_history_restores_prior_project_state,
    );
    reg.then(
        "the imported model bounds match the generated dimensions within geometric tolerance",
        then_imported_model_bounds_match,
    );

    tools_and_fusion::register(reg);
    facing_and_pocket::register(reg);
    pocket_strategies::register(reg);
    drilling_and_thread::register(reg);
    chamfer_and_vcarve::register(reg);
    extended_presets_p45::register(reg);
}

// ── Shared `cam_2d`-local canonical When steps ───────────────────────────────────────────────────

pub(super) fn when_validate_project(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let project_dir = world.project_state.active_validation_dir.as_deref();
    let has_target_machine = world.post_state.travel_target_machine.is_some();
    let report = world.driver.validate_project(
        project,
        project_dir,
        world.cad_doc.as_ref(),
        model_ref,
        world.post_state.travel_target_machine.as_ref(),
    )?;
    world.mark_driver_exercised();
    if has_target_machine {
        world.post_state.travel_validation_report = Some(report.clone());
    }
    world.cam_2d.validation_report = Some(report);
    Ok(())
}

pub(super) fn when_attempt_generate_toolpaths_for_setup(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let outcome = generate_project_for_world(world, None, None)?;
    world.cam_2d.last_gen_errors = outcome.errors;
    Ok(())
}

pub(crate) fn when_import_fusion_library(world: &mut BddWorld) -> Result<(), StepError> {
    tools_and_fusion::when_import_fusion_library(world)
}

/// Verifies `report` contains at least one `Severity::Error` diagnostic.
/// Exposed publicly for negative unit tests.
#[cfg(test)]
pub fn verify_validation_report_has_error(
    report: Option<&chip_project::ProjectValidationReport>,
) -> Result<(), StepError> {
    let report = report.ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    if report.error_count() == 0 {
        return Err(StepError::Assertion(format!(
            "expected project validation to report at least one error, got {:?}",
            report.diagnostics
        )));
    }
    Ok(())
}

/// Verifies `report` contains at least one `Severity::Warning` diagnostic.
/// Exposed publicly for negative unit tests.
pub fn verify_validation_report_has_warning(
    report: Option<&chip_project::ProjectValidationReport>,
) -> Result<(), StepError> {
    let report = report.ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    let has_warn = report
        .diagnostics
        .iter()
        .any(|d| d.severity == chip_project::DiagnosticSeverity::Warning);
    if !has_warn {
        return Err(StepError::Assertion(format!(
            "expected project validation to report at least one warning, got {:?}",
            report.diagnostics
        )));
    }
    Ok(())
}

/// Verifies `errors` is non-empty with at least one non-blank actionable error message.
/// Exposed publicly for negative unit tests.
#[cfg(test)]
pub fn verify_toolpath_generation_failed_actionably(
    errors: &[(String, String)],
) -> Result<(), StepError> {
    if errors.is_empty() || errors.iter().all(|(_, msg)| msg.trim().is_empty()) {
        return Err(StepError::Assertion(format!(
            "expected toolpath generation to fail with an actionable error, got {errors:?}"
        )));
    }
    Ok(())
}

fn then_project_validation_reports_outcome(
    world: &mut BddWorld,
    outcome: ValidationOutcome,
) -> Result<(), StepError> {
    match outcome {
        ValidationOutcome::ZeroErrors => {
            crate::steps::project::then_project_validation_succeeds_with_zero_errors(world)
        }
        ValidationOutcome::ValidationWarning => {
            if let Some(check) = world.cam_2d.expected_validation_warning {
                return check(world);
            }
            verify_validation_report_has_warning(world.cam_2d.validation_report.as_ref())
        }
    }
}

fn then_cam_validation_reports_error_kind(
    world: &mut BddWorld,
    kind: CamToolValidationErrorKind,
) -> Result<(), StepError> {
    match kind {
        CamToolValidationErrorKind::InvalidCutterDimensions => {
            tools_and_fusion::then_validation_reports_invalid_cutter_dimensions(world)
        }
        CamToolValidationErrorKind::IncompatibleCutterForOperation => {
            tools_and_fusion::then_validation_rejects_incompatible_cutters(world)
        }
        CamToolValidationErrorKind::IncompatibleUndersideDeburrCutter => {
            crate::steps::cam_3d::then_validation_rejects_incompatible_underside_deburr(world)
        }
        CamToolValidationErrorKind::DovetailAngleMismatch => {
            crate::steps::cam_3d::then_validation_rejects_dovetail_angle_mismatch(world)
        }
        CamToolValidationErrorKind::InsufficientNeckClearance => {
            crate::steps::cam_3d::then_validation_rejects_insufficient_neck_clearance(world)
        }
        CamToolValidationErrorKind::InvertedRotaryAngularSpan => {
            crate::steps::cam_3d::then_validation_fails_for_inverted_rotary_span(world)
        }
    }
}

fn then_cam_toolpath_gen_fails_with_kind(
    world: &mut BddWorld,
    kind: CamGenErrorKind,
) -> Result<(), StepError> {
    match kind {
        CamGenErrorKind::Requires3dModel => {
            crate::steps::cam_3d::then_adaptive3d_empty_cad_error(world)
        }
        CamGenErrorKind::HoleSmallerThanCutter => {
            drilling_and_thread::then_hole_smaller_than_cutter_error(world)
        }
        CamGenErrorKind::CutterExceedsPocketWidth => {
            facing_and_pocket::then_narrow_pocket_generation_fails(world)
        }
        CamGenErrorKind::ThreadPitchMismatch => {
            drilling_and_thread::then_thread_pitch_mismatch_error(world)
        }
        CamGenErrorKind::InsufficientPilotClearance => {
            drilling_and_thread::then_insufficient_pilot_clearance_error(world)
        }
        CamGenErrorKind::EmptyPocketSelection => {
            pocket_strategies::then_empty_selection_pocket_fails(world)
        }
        CamGenErrorKind::OversizedPocketStepover => {
            pocket_strategies::then_oversized_stepover_pocket_fails(world)
        }
        CamGenErrorKind::SlopeBandExcludesAllGeometry => {
            crate::steps::cam_3d::then_waterline_excluded_slope_error(world)
        }
    }
}

fn then_reloading_saved_project_preserves_state(world: &mut BddWorld) -> Result<(), StepError> {
    let check = world
        .cam_2d
        .expected_reload_check
        .ok_or_else(|| StepError::MissingState("expected_reload_check".to_string()))?;
    check(world)
}

fn then_history_restores_prior_project_state(
    world: &mut BddWorld,
    history: HistoryRestoreAction,
) -> Result<(), StepError> {
    match history {
        HistoryRestoreAction::UndoRestores => {
            let check = world
                .cam_2d
                .expected_undo_check
                .ok_or_else(|| StepError::MissingState("expected_undo_check".to_string()))?;
            check(world)
        }
        HistoryRestoreAction::UndoAndRedoRestore => {
            crate::steps::gui::then_verify_undo_redo_state_restoration(world)
        }
    }
}

fn then_imported_model_bounds_match(world: &mut BddWorld) -> Result<(), StepError> {
    let check = world
        .cam_2d
        .expected_model_bounds_check
        .ok_or_else(|| StepError::MissingState("expected_model_bounds_check".to_string()))?;
    check(world)
}
