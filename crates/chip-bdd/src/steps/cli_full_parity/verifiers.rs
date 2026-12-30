//! Pure read-only current-state verifiers for CLI full subcommand parity.

use crate::{
    driver::{
        CliParitySetupCrudCapture, OpKeepoutCrudCapture, ProjectSetupCrudCapture,
        ToolsFullCrudCapture, ValidateSimMeasureCapture, VerifyGcodeFlagsCapture,
        WorkholdingSamplesCapture,
    },
    registry::StepError,
};

// ── Public Focused Current-State Pure Verifiers ──────────────────────────────────────────────────

define_capture_verifiers! {
    pub fn verify_cli_machine_swap(cap: &ProjectSetupCrudCapture) =>
        !cap.expected_machine_id.trim().is_empty()
            && cap.machine_swapped_to == cap.expected_machine_id
            && cap.reloaded_machine_matches,
        "machine swap mismatch: got '{}', expected '{}', reloaded_ok={}",
        cap.machine_swapped_to, cap.expected_machine_id, cap.reloaded_machine_matches;
    pub fn verify_cli_model_added(cap: &ProjectSetupCrudCapture) =>
        cap.model_added_and_listed,
        "secondary part model is missing from project model list after add";
    pub fn verify_cli_model_removed(cap: &ProjectSetupCrudCapture) =>
        cap.model_removed_cleanly,
        "secondary part model is still present after removal";

    pub fn verify_cli_setup_added_present(cap: &CliParitySetupCrudCapture) =>
        !cap.added_setup_id.trim().is_empty(),
        "added secondary setup ID is missing from reloaded project";
    pub fn verify_cli_setup_uses_g55(cap: &CliParitySetupCrudCapture) =>
        cap.wcs_slot_g55_persisted,
        "added secondary setup did not persist WCS slot G55";
    pub fn verify_cli_setup_fixed_box(cap: &CliParitySetupCrudCapture) =>
        cap.fixed_box_stock_persisted,
        "secondary setup did not persist FixedBox stock";
    pub fn verify_cli_setup_post_linuxcnc(cap: &CliParitySetupCrudCapture) =>
        cap.post_override_linuxcnc,
        "secondary setup did not persist linuxcnc post override";
    pub fn verify_cli_setup_duplicated(cap: &CliParitySetupCrudCapture) =>
        !cap.duplicated_setup_id.trim().is_empty(),
        "duplicated setup ID is missing from reloaded project";
    pub fn verify_cli_setup_removed(cap: &CliParitySetupCrudCapture) =>
        cap.duplicate_removed,
        "removed secondary setup is still present in reloaded project";

    pub fn verify_cli_op_bound_selections(cap: &OpKeepoutCrudCapture) =>
        cap.op_selection_updated,
        "operation has no bound face selections after op select";
    pub fn verify_cli_op_suppressed(cap: &OpKeepoutCrudCapture) =>
        cap.op_is_suppressed,
        "operation is not marked suppressed in reloaded project";
    pub fn verify_cli_op_active(cap: &OpKeepoutCrudCapture) =>
        cap.op_is_active,
        "operation is still suppressed after unsuppress";
    pub fn verify_cli_op_duplicated(cap: &OpKeepoutCrudCapture) =>
        cap.op_duplicated_present,
        "duplicated operation is missing from setup";
    pub fn verify_cli_op_reordered_first(cap: &OpKeepoutCrudCapture) =>
        cap.op_reordered_first,
        "reordered operation is not first in setup";
    pub fn verify_cli_keepout_present(cap: &OpKeepoutCrudCapture) =>
        !cap.keepout_id.trim().is_empty() && cap.keepout_added_and_listed,
        "shared keep-out region missing after add: {cap:?}";
    pub fn verify_cli_keepout_edited(cap: &OpKeepoutCrudCapture) =>
        cap.keepout_edited_accurately,
        "shared keep-out region did not persist updated name and clearance";
    pub fn verify_cli_keepout_linked(cap: &OpKeepoutCrudCapture) =>
        cap.keepout_linked_and_unlinked,
        "operation does not link the shared keep-out ID";
    pub fn verify_cli_keepout_avoid_all(cap: &OpKeepoutCrudCapture) =>
        cap.keepout_applied_to_setup,
        "operation did not enable fixture avoidance after keepout apply-to-setup";

    pub fn verify_cli_tools_remove_exits_nonzero(cap: &ToolsFullCrudCapture) =>
        cap.remove_exited_nonzero,
        "removing in-use cutter without --force did not exit non-zero";
    pub fn verify_cli_in_use_cutter_retained(cap: &ToolsFullCrudCapture) =>
        cap.in_use_tool_retained,
        "in-use cutter was not retained in project tool library";
    pub fn verify_cli_cutter_absent_after_force_remove(cap: &ToolsFullCrudCapture) =>
        cap.forced_remove_succeeded,
        "forced removal did not delete the cutter from project tool library";
    pub fn verify_cli_op_tool_reference_cleared(cap: &ToolsFullCrudCapture) =>
        cap.forced_remove_detached_op,
        "forced tool removal did not clear the operation tool reference";
    pub fn verify_cli_tools_edited(cap: &ToolsFullCrudCapture) =>
        cap.tool_edited,
        "edited cutter name and stickout did not persist";
    pub fn verify_cli_tools_duplicated(cap: &ToolsFullCrudCapture) =>
        cap.duplicated_tool_present,
        "duplicated cutter is missing from project tool library";
    pub fn verify_cli_unused_spare_pruned(cap: &ToolsFullCrudCapture) =>
        cap.unused_pruned_count != 0 && cap.spare_tool_absent,
        "unused spare cutter was not pruned cleanly: pruned_count={}, absent={}",
        cap.unused_pruned_count, cap.spare_tool_absent;
    pub fn verify_cli_preset_added(cap: &ToolsFullCrudCapture) =>
        cap.preset_present,
        "added cutting preset is missing from cutter";
    pub fn verify_cli_preset_deleted(cap: &ToolsFullCrudCapture) =>
        cap.preset_absent,
        "deleted cutting preset is still present on cutter";
    pub fn verify_cli_tools_synced(cap: &ToolsFullCrudCapture) =>
        cap.synced_from_machine,
        "syncing machine tools did not increase project tool count";

    pub fn verify_cli_posts_list(cap: &WorkholdingSamplesCapture) =>
        cap.post_catalog_count != 0,
        "post-processor catalog returned 0 entries";
    pub fn verify_cli_posts_inspect_grbl(cap: &WorkholdingSamplesCapture) =>
        cap.post_inspected_grbl,
        "grbl post-processor inspection did not report id 'grbl'";
    pub fn verify_cli_sample_step_faces(cap: &WorkholdingSamplesCapture) =>
        cap.sample_step_generated && cap.sample_step_face_count != 0,
        "generated sample STEP missing faces: generated={}, faces={}",
        cap.sample_step_generated, cap.sample_step_face_count;
    pub fn verify_cli_sample_step_bounds(cap: &WorkholdingSamplesCapture) =>
        cap.sample_step_bounds_valid,
        "generated sample STEP does not have positive bounding dimensions";
    pub fn verify_cli_fixture_attached(cap: &WorkholdingSamplesCapture) =>
        cap.custom_fixture_attached && cap.custom_fixture_listed,
        "custom STEP fixture not present in setup workholding list: attached={}, listed={}",
        cap.custom_fixture_attached, cap.custom_fixture_listed;
    pub fn verify_cli_fixture_removed(cap: &WorkholdingSamplesCapture) =>
        cap.custom_fixture_removed,
        "custom STEP fixture is still present after removal";

    #[cfg(test)]
    pub fn verify_cli_verify_gcode_valid(cap: &VerifyGcodeFlagsCapture) =>
        cap.valid_exit_zero
            && cap.valid_report_written
            && cap.valid_report_passed
            && cap.stock_stl_exported
            && cap.stock_stl_triangle_count != 0
            && cap.tool_library_resolved
            && cap.target_comparison_ran,
        "valid G-code CLI verification failed: {cap:?}";
    pub fn verify_cli_verify_gcode_strict_crash(cap: &VerifyGcodeFlagsCapture) =>
        cap.strict_crash_exit_nonzero && cap.strict_crash_critical_count != 0,
        "expected verify-gcode --strict to fail on rapid crash: nonzero={}, critical={}",
        cap.strict_crash_exit_nonzero, cap.strict_crash_critical_count;
    pub fn verify_cli_verify_gcode_inch(cap: &VerifyGcodeFlagsCapture) =>
        cap.units_fallback_inches_detected,
        "expected verify-gcode --units-fallback in to report initial_units == 'in'";
    pub fn verify_cli_verify_gcode_abs_arc(cap: &VerifyGcodeFlagsCapture) =>
        cap.arc_ijk_absolute_passed,
        "expected verify-gcode --arc-ijk absolute to pass";
    pub fn verify_cli_verify_gcode_strict_warning(cap: &VerifyGcodeFlagsCapture) =>
        cap.strict_warning_exit_nonzero,
        "expected verify-gcode --strict to exit non-zero on undefined-tool warning";

    pub fn verify_cli_validate_generate(cap: &ValidateSimMeasureCapture) =>
        cap.validate_generate_passed,
        "expected `validate --generate --json` to report passed=true and error_count=0";
    pub fn verify_cli_sim_benchmark(cap: &ValidateSimMeasureCapture) =>
        cap.sim_benchmark_passed
            && cap.sim_benchmark_has_timing
            && cap.sim_stock_stl_exported
            && cap.sim_stock_stl_triangle_count != 0,
        "simulate --benchmark --export-stock-stl failed: passed={}, timing={}, stl={}, tris={}",
        cap.sim_benchmark_passed,
        cap.sim_benchmark_has_timing,
        cap.sim_stock_stl_exported,
        cap.sim_stock_stl_triangle_count;

    #[cfg(test)]
    pub fn verify_cli_op_lifecycle(cap: &OpKeepoutCrudCapture) =>
        cap.op_selection_updated
            && cap.op_suppress_unsuppress_roundtrip
            && cap.op_duplicated_reordered_removed,
        "operation lifecycle incomplete: select={}, suppress_roundtrip={}, reordered={}",
        cap.op_selection_updated,
        cap.op_suppress_unsuppress_roundtrip,
        cap.op_duplicated_reordered_removed;
    #[cfg(test)]
    pub fn verify_cli_keepout_apply(cap: &OpKeepoutCrudCapture) =>
        cap.keepout_added_and_listed
            && cap.keepout_edited_accurately
            && cap.keepout_linked_and_unlinked
            && cap.keepout_applied_to_setup,
        "keep-out apply incomplete: add={}, edit={}, link={}, apply={}",
        cap.keepout_added_and_listed,
        cap.keepout_edited_accurately,
        cap.keepout_linked_and_unlinked,
        cap.keepout_applied_to_setup;
    #[cfg(test)]
    pub fn verify_cli_tools_refuse_in_use(cap: &ToolsFullCrudCapture) =>
        cap.in_use_remove_refused,
        "expected removing an in-use cutter without --force to exit non-zero and retain the cutter";
    #[cfg(test)]
    pub fn verify_cli_tools_edit_dup_prune(cap: &ToolsFullCrudCapture) =>
        cap.tool_edited && cap.tool_duplicated && cap.unused_pruned_count != 0,
        "tool edit/dup/prune failed: edited={}, dup_pruned={}, pruned_count={}",
        cap.tool_edited, cap.tool_duplicated, cap.unused_pruned_count;
    #[cfg(test)]
    pub fn verify_cli_tools_preset_sync(cap: &ToolsFullCrudCapture) =>
        cap.preset_added_and_deleted && cap.synced_from_machine,
        "tool preset/sync failed: preset_ok={}, synced={}",
        cap.preset_added_and_deleted, cap.synced_from_machine;
}

pub fn verify_cli_measure_bores(cap: &ValidateSimMeasureCapture) -> Result<(), StepError> {
    const MEASURE_TOL_MM: f64 = 0.05;
    ensure_step!(
        cap.measure_entities_hole_count >= 2,
        "measure --entities expected >= 2 logical holes, got {}",
        cap.measure_entities_hole_count
    );
    let d1_err = (cap.measured_bore1_dia_mm - cap.expected_bore1_dia_mm).abs();
    let d2_err = (cap.measured_bore2_dia_mm - cap.expected_bore2_dia_mm).abs();
    let sp_err = (cap.measured_spacing_mm - cap.expected_spacing_mm).abs();
    ensure_step!(
        d1_err <= MEASURE_TOL_MM && d2_err <= MEASURE_TOL_MM && sp_err <= MEASURE_TOL_MM,
        "CLI entity measurement drift exceeded {MEASURE_TOL_MM} mm: d1={:.4} vs {:.4}, d2={:.4} vs {:.4}, spacing={:.4} vs {:.4}",
        cap.measured_bore1_dia_mm,
        cap.expected_bore1_dia_mm,
        cap.measured_bore2_dia_mm,
        cap.expected_bore2_dia_mm,
        cap.measured_spacing_mm,
        cap.expected_spacing_mm
    );
    Ok(())
}

// ── Backwards-Compatible Legacy Verifiers (used by existing unit tests) ──────────────────────────

define_composite_verifiers! {
    #[cfg(test)]
    pub fn verify_cli_model_add_remove(cap: &ProjectSetupCrudCapture) =>
        [verify_cli_model_added, verify_cli_model_removed];
    #[cfg(test)]
    pub fn verify_cli_setup_crud(cap: &CliParitySetupCrudCapture) => [
        verify_cli_setup_added_present,
        verify_cli_setup_uses_g55,
        verify_cli_setup_fixed_box,
        verify_cli_setup_post_linuxcnc,
        verify_cli_setup_removed,
    ];
    #[cfg(test)]
    pub fn verify_cli_tools_force_remove(cap: &ToolsFullCrudCapture) =>
        [verify_cli_cutter_absent_after_force_remove, verify_cli_op_tool_reference_cleared];
    #[cfg(test)]
    pub fn verify_cli_posts_list_inspect(cap: &WorkholdingSamplesCapture) =>
        [verify_cli_posts_list, verify_cli_posts_inspect_grbl];
    #[cfg(test)]
    pub fn verify_cli_samples_generate(cap: &WorkholdingSamplesCapture) =>
        [verify_cli_sample_step_faces, verify_cli_sample_step_bounds];
    #[cfg(test)]
    pub fn verify_cli_fixture_attach_remove(cap: &WorkholdingSamplesCapture) =>
        [verify_cli_fixture_attached, verify_cli_fixture_removed];
    #[cfg(test)]
    pub fn verify_workholding_samples_capture(cap: &WorkholdingSamplesCapture) => [
        verify_cli_fixture_attach_remove,
        verify_cli_posts_list_inspect,
        verify_cli_samples_generate,
    ];
    #[cfg(test)]
    pub fn verify_gcode_valid_report_and_mesh_capture(cap: &VerifyGcodeFlagsCapture) => [
        verify_cli_verify_gcode_valid,
        verify_cli_verify_gcode_inch,
        verify_cli_verify_gcode_abs_arc,
    ];
    #[cfg(test)]
    pub fn verify_gcode_strict_crash_failure_capture(cap: &VerifyGcodeFlagsCapture) =>
        [verify_cli_verify_gcode_strict_warning, verify_cli_verify_gcode_strict_crash];
    #[cfg(test)]
    pub fn verify_validate_sim_measure_capture(cap: &ValidateSimMeasureCapture) => [
        verify_cli_validate_generate,
        verify_cli_sim_benchmark,
        verify_cli_measure_bores,
    ];
}

#[cfg(test)]
pub fn verify_project_setup_crud_capture(cap: &ProjectSetupCrudCapture) -> Result<(), StepError> {
    verify_cli_machine_swap(cap)?;
    verify_cli_model_add_remove(cap)?;
    ensure_step!(
        !cap.setup_added_id.trim().is_empty()
            && cap.setup_duplicated_and_removed
            && cap.setup_reordered
            && cap.rotary_configured
            && cap.post_overridden_to == "linuxcnc"
            && cap.target_bodies_configured
            && cap.reloaded_setup_count != 0
            && cap.reloaded_setup_count == cap.expected_setup_count,
        "setup CRUD/config lifecycle incomplete: {cap:?}"
    );
    Ok(())
}

#[cfg(test)]
pub fn verify_op_keepout_crud_capture(cap: &OpKeepoutCrudCapture) -> Result<(), StepError> {
    ensure_step!(
        cap.op_listed_and_inspected,
        "operation list/inspect check failed"
    );
    verify_cli_op_lifecycle(cap)?;
    verify_cli_keepout_apply(cap)?;
    ensure_step!(
        cap.temp_keepout_removed,
        "temporary keep-out removal check failed"
    );
    Ok(())
}

#[cfg(test)]
pub fn verify_tools_full_crud_capture(cap: &ToolsFullCrudCapture) -> Result<(), StepError> {
    ensure_step!(
        cap.materials_listed_count != 0 && cap.tool_inspected,
        "expected built-in workpiece material catalog listing and tool inspect"
    );
    verify_cli_tools_edit_dup_prune(cap)?;
    verify_cli_tools_preset_sync(cap)?;
    verify_cli_tools_refuse_in_use(cap)?;
    verify_cli_tools_force_remove(cap)
}
