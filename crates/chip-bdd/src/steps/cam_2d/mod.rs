//! Rule 3 BDD steps for Tool Library, Fusion 360 Import, Cutter Validation, 2.5D Operations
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
        params::{HistoryRestoreAction, UndoRestoreScope, ValidationOutcome},
    },
    template::StepArgs,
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
    verify_external_boss_thread_mill, verify_narrow_slot_reach_blocked,
    verify_one_way_conventional_facing, verify_rest_corner_slowdown_and_plate_clearance,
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
    WallFinishExpectation, verify_adaptive_options_trio, verify_direct_plunge_entry,
    verify_even_stepdown_minimum_retract, verify_invalid_pocket_ops_errors,
    verify_linear_ramp_entry, verify_open_channel_free_air_and_breakout,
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
    verify_coupled_feeds_and_speeds, verify_fusion_traversal_rejected,
    verify_invalid_cutter_diagnostics, verify_radial_chip_thinning_hint,
};

pub fn register(reg: &mut StepRegistry) {
    // Shared canonical When & Then steps (Rule 4)
    reg.when("I validate the project", when_validate_project);
    reg.when(
        "I attempt to generate toolpaths for the setup",
        when_attempt_generate_toolpaths_for_setup,
    );
    reg.then_param(
        "project validation reports {outcome:ValidationOutcome}",
        then_project_validation_reports_outcome,
    );
    reg.then(
        "toolpath generation fails with an actionable error",
        then_toolpath_generation_fails_with_error,
    );
    reg.then(
        "reloading the saved project preserves the configured state identically",
        then_reloading_saved_project_preserves_state,
    );
    reg.then_template(
        "{history:HistoryRestoreAction} the prior {scope:UndoRestoreScope}",
        then_history_restores_prior_scope,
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
    if let Some(res) = crate::steps::project_p44::try_validate_opened_builtin_samples(world) {
        return res;
    }
    if let Some(res) = crate::steps::post::try_validate_against_target_machine(world) {
        return res;
    }
    if let Some(res) = crate::steps::project::try_validate_modified_and_missing_cad(world) {
        return res;
    }
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let project_dir = world.project_state.active_validation_dir.as_deref();
    let report = world.driver.validate_project(
        project,
        project_dir,
        world.cad_doc.as_ref(),
        model_ref,
        None,
    )?;
    world.mark_driver_exercised();
    world.cam_2d.validation_report = Some(report);
    Ok(())
}

pub(super) fn when_attempt_generate_toolpaths_for_setup(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    if let Some(res) = crate::steps::cam_rotary::try_attempt_generate_rotary_toolpaths(world) {
        return res;
    }
    let outcome = generate_project_for_world(world, None, None)?;
    world.cam_2d.last_gen_errors = outcome.errors;
    Ok(())
}

pub(crate) fn try_attempt_import_invalid_fusion(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    tools_and_fusion::try_attempt_import_invalid_fusion(world)
}

pub(crate) fn when_import_fusion_library(world: &mut BddWorld) -> Result<(), StepError> {
    tools_and_fusion::when_import_fusion_library(world)
}

pub(crate) fn given_invalid_and_traversal_fusion_archives(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    tools_and_fusion::given_invalid_and_traversal_fusion_archives(world)
}

pub(crate) fn then_fusion_malformed_fails(world: &mut BddWorld) -> Result<(), StepError> {
    tools_and_fusion::then_fusion_malformed_fails(world)
}

pub(crate) fn then_fusion_traversal_rejected(world: &mut BddWorld) -> Result<(), StepError> {
    tools_and_fusion::then_fusion_traversal_rejected(world)
}

/// Verifies `report` contains at least one `Severity::Error` diagnostic.
/// Exposed publicly for Rule 4 negative unit tests.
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
/// Exposed publicly for Rule 4 negative unit tests.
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
/// Exposed publicly for Rule 4 negative unit tests.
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
        ValidationOutcome::ValidationError => {
            if let Some(check) = world.cam_2d.expected_validation_error {
                return check(world);
            }
            verify_validation_report_has_error(world.cam_2d.validation_report.as_ref())
        }
        ValidationOutcome::ValidationWarning => {
            if let Some(check) = world.cam_2d.expected_validation_warning {
                return check(world);
            }
            verify_validation_report_has_warning(world.cam_2d.validation_report.as_ref())
        }
    }
}

fn then_toolpath_generation_fails_with_error(world: &mut BddWorld) -> Result<(), StepError> {
    if let Some(res) = crate::steps::cam_rotary::try_verify_rotary_gen_error(world) {
        return res;
    }
    if let Some(check) = world.cam_2d.expected_gen_error {
        return check(world);
    }
    verify_toolpath_generation_failed_actionably(&world.cam_2d.last_gen_errors)
}

pub(crate) fn then_importing_invalid_file_fails(world: &mut BddWorld) -> Result<(), StepError> {
    let check = world
        .cam_2d
        .expected_import_error
        .ok_or_else(|| StepError::MissingState("expected_import_error".to_string()))?;
    check(world)
}

fn then_reloading_saved_project_preserves_state(world: &mut BddWorld) -> Result<(), StepError> {
    let check = world
        .cam_2d
        .expected_reload_check
        .ok_or_else(|| StepError::MissingState("expected_reload_check".to_string()))?;
    check(world)
}

fn then_history_restores_prior_scope(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let history: HistoryRestoreAction = args.param("history")?;
    let scope: UndoRestoreScope = args.param("scope")?;
    match (history, scope) {
        (HistoryRestoreAction::UndoRestores, UndoRestoreScope::CuttingPreset) => {
            crate::steps::materials::then_undo_restores_prior_cutting_preset(world)
        }
        (HistoryRestoreAction::UndoRestores, UndoRestoreScope::ProjectState) => {
            let check = world
                .cam_2d
                .expected_undo_check
                .ok_or_else(|| StepError::MissingState("expected_undo_check".to_string()))?;
            check(world)
        }
        (HistoryRestoreAction::UndoAndRedoRestore, UndoRestoreScope::ProjectState) => {
            crate::steps::gui::then_verify_undo_redo_state_restoration(world)
        }
        (HistoryRestoreAction::UndoAndRedoRestore, UndoRestoreScope::CuttingPreset) => {
            Err(StepError::InvalidParameter(
                "Undo and Redo restore is only defined for project state".to_string(),
            ))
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
