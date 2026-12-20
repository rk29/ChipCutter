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

pub fn verify_cli_machine_swap(cap: &ProjectSetupCrudCapture) -> Result<(), StepError> {
    if cap.expected_machine_id.trim().is_empty()
        || cap.machine_swapped_to != cap.expected_machine_id
        || !cap.reloaded_machine_matches
    {
        return Err(StepError::Assertion(format!(
            "machine swap mismatch: got '{}', expected '{}', reloaded_ok={}",
            cap.machine_swapped_to, cap.expected_machine_id, cap.reloaded_machine_matches
        )));
    }
    Ok(())
}

pub fn verify_cli_model_added(cap: &ProjectSetupCrudCapture) -> Result<(), StepError> {
    if !cap.model_added_and_listed {
        return Err(StepError::Assertion(
            "secondary part model is missing from project model list after add".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_model_removed(cap: &ProjectSetupCrudCapture) -> Result<(), StepError> {
    if !cap.model_removed_cleanly {
        return Err(StepError::Assertion(
            "secondary part model is still present after removal".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_setup_added_present(cap: &CliParitySetupCrudCapture) -> Result<(), StepError> {
    if cap.added_setup_id.trim().is_empty() {
        return Err(StepError::Assertion(
            "added secondary setup ID is missing from reloaded project".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_setup_uses_g55(cap: &CliParitySetupCrudCapture) -> Result<(), StepError> {
    if !cap.wcs_slot_g55_persisted {
        return Err(StepError::Assertion(
            "added secondary setup did not persist WCS slot G55".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_setup_fixed_box(cap: &CliParitySetupCrudCapture) -> Result<(), StepError> {
    if !cap.fixed_box_stock_persisted {
        return Err(StepError::Assertion(
            "secondary setup did not persist FixedBox stock".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_setup_post_linuxcnc(cap: &CliParitySetupCrudCapture) -> Result<(), StepError> {
    if !cap.post_override_linuxcnc {
        return Err(StepError::Assertion(
            "secondary setup did not persist linuxcnc post override".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_setup_duplicated(cap: &CliParitySetupCrudCapture) -> Result<(), StepError> {
    if cap.duplicated_setup_id.trim().is_empty() {
        return Err(StepError::Assertion(
            "duplicated setup ID is missing from reloaded project".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_setup_removed(cap: &CliParitySetupCrudCapture) -> Result<(), StepError> {
    if !cap.duplicate_removed {
        return Err(StepError::Assertion(
            "removed secondary setup is still present in reloaded project".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_op_bound_selections(cap: &OpKeepoutCrudCapture) -> Result<(), StepError> {
    if !cap.op_selection_updated {
        return Err(StepError::Assertion(
            "operation has no bound face selections after op select".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_op_suppressed(cap: &OpKeepoutCrudCapture) -> Result<(), StepError> {
    if !cap.op_is_suppressed {
        return Err(StepError::Assertion(
            "operation is not marked suppressed in reloaded project".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_op_active(cap: &OpKeepoutCrudCapture) -> Result<(), StepError> {
    if !cap.op_is_active {
        return Err(StepError::Assertion(
            "operation is still suppressed after unsuppress".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_op_duplicated(cap: &OpKeepoutCrudCapture) -> Result<(), StepError> {
    if !cap.op_duplicated_present {
        return Err(StepError::Assertion(
            "duplicated operation is missing from setup".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_op_reordered_first(cap: &OpKeepoutCrudCapture) -> Result<(), StepError> {
    if !cap.op_reordered_first {
        return Err(StepError::Assertion(
            "reordered operation is not first in setup".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_keepout_present(cap: &OpKeepoutCrudCapture) -> Result<(), StepError> {
    if cap.keepout_id.trim().is_empty() || !cap.keepout_added_and_listed {
        return Err(StepError::Assertion(format!(
            "shared keep-out region missing after add: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_cli_keepout_edited(cap: &OpKeepoutCrudCapture) -> Result<(), StepError> {
    if !cap.keepout_edited_accurately {
        return Err(StepError::Assertion(
            "shared keep-out region did not persist updated name and clearance".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_keepout_linked(cap: &OpKeepoutCrudCapture) -> Result<(), StepError> {
    if !cap.keepout_linked_and_unlinked {
        return Err(StepError::Assertion(
            "operation does not link the shared keep-out ID".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_keepout_avoid_all(cap: &OpKeepoutCrudCapture) -> Result<(), StepError> {
    if !cap.keepout_applied_to_setup {
        return Err(StepError::Assertion(
            "operation did not enable fixture avoidance after keepout apply-to-setup".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_tools_remove_exits_nonzero(cap: &ToolsFullCrudCapture) -> Result<(), StepError> {
    if !cap.remove_exited_nonzero {
        return Err(StepError::Assertion(
            "removing in-use cutter without --force did not exit non-zero".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_in_use_cutter_retained(cap: &ToolsFullCrudCapture) -> Result<(), StepError> {
    if !cap.in_use_tool_retained {
        return Err(StepError::Assertion(
            "in-use cutter was not retained in project tool library".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_cutter_absent_after_force_remove(
    cap: &ToolsFullCrudCapture,
) -> Result<(), StepError> {
    if !cap.forced_remove_succeeded {
        return Err(StepError::Assertion(
            "forced removal did not delete the cutter from project tool library".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_op_tool_reference_cleared(cap: &ToolsFullCrudCapture) -> Result<(), StepError> {
    if !cap.forced_remove_detached_op {
        return Err(StepError::Assertion(
            "forced tool removal did not clear the operation tool reference".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_tools_edited(cap: &ToolsFullCrudCapture) -> Result<(), StepError> {
    if !cap.tool_edited {
        return Err(StepError::Assertion(
            "edited cutter name and stickout did not persist".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_tools_duplicated(cap: &ToolsFullCrudCapture) -> Result<(), StepError> {
    if !cap.duplicated_tool_present {
        return Err(StepError::Assertion(
            "duplicated cutter is missing from project tool library".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_unused_spare_pruned(cap: &ToolsFullCrudCapture) -> Result<(), StepError> {
    if cap.unused_pruned_count == 0 || !cap.spare_tool_absent {
        return Err(StepError::Assertion(format!(
            "unused spare cutter was not pruned cleanly: pruned_count={}, absent={}",
            cap.unused_pruned_count, cap.spare_tool_absent
        )));
    }
    Ok(())
}

pub fn verify_cli_preset_added(cap: &ToolsFullCrudCapture) -> Result<(), StepError> {
    if !cap.preset_present {
        return Err(StepError::Assertion(
            "added cutting preset is missing from cutter".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_preset_deleted(cap: &ToolsFullCrudCapture) -> Result<(), StepError> {
    if !cap.preset_absent {
        return Err(StepError::Assertion(
            "deleted cutting preset is still present on cutter".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_tools_synced(cap: &ToolsFullCrudCapture) -> Result<(), StepError> {
    if !cap.synced_from_machine {
        return Err(StepError::Assertion(
            "syncing machine tools did not increase project tool count".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_posts_list(cap: &WorkholdingSamplesCapture) -> Result<(), StepError> {
    if cap.post_catalog_count == 0 {
        return Err(StepError::Assertion(
            "post-processor catalog returned 0 entries".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_posts_inspect_grbl(cap: &WorkholdingSamplesCapture) -> Result<(), StepError> {
    if !cap.post_inspected_grbl {
        return Err(StepError::Assertion(
            "grbl post-processor inspection did not report id 'grbl'".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_sample_step_faces(cap: &WorkholdingSamplesCapture) -> Result<(), StepError> {
    if !cap.sample_step_generated || cap.sample_step_face_count == 0 {
        return Err(StepError::Assertion(format!(
            "generated sample STEP missing faces: generated={}, faces={}",
            cap.sample_step_generated, cap.sample_step_face_count
        )));
    }
    Ok(())
}

pub fn verify_cli_sample_step_bounds(cap: &WorkholdingSamplesCapture) -> Result<(), StepError> {
    if !cap.sample_step_bounds_valid {
        return Err(StepError::Assertion(
            "generated sample STEP does not have positive bounding dimensions".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_fixture_attached(cap: &WorkholdingSamplesCapture) -> Result<(), StepError> {
    if !cap.custom_fixture_attached || !cap.custom_fixture_listed {
        return Err(StepError::Assertion(format!(
            "custom STEP fixture not present in setup workholding list: attached={}, listed={}",
            cap.custom_fixture_attached, cap.custom_fixture_listed
        )));
    }
    Ok(())
}

pub fn verify_cli_fixture_removed(cap: &WorkholdingSamplesCapture) -> Result<(), StepError> {
    if !cap.custom_fixture_removed {
        return Err(StepError::Assertion(
            "custom STEP fixture is still present after removal".to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_cli_verify_gcode_valid(cap: &VerifyGcodeFlagsCapture) -> Result<(), StepError> {
    if !cap.valid_exit_zero || !cap.valid_report_written || !cap.valid_report_passed {
        return Err(StepError::Assertion(format!(
            "valid G-code CLI verification failed: exit0={}, report_written={}, report_passed={}",
            cap.valid_exit_zero, cap.valid_report_written, cap.valid_report_passed
        )));
    }
    if !cap.stock_stl_exported || cap.stock_stl_triangle_count == 0 {
        return Err(StepError::Assertion(format!(
            "exported stock STL invalid: exported={}, triangles={}",
            cap.stock_stl_exported, cap.stock_stl_triangle_count
        )));
    }
    if !cap.tool_library_resolved || !cap.target_comparison_ran {
        return Err(StepError::Assertion(format!(
            "verify-gcode tool_library/target checks failed: tool_lib={}, target={}",
            cap.tool_library_resolved, cap.target_comparison_ran
        )));
    }
    Ok(())
}

pub fn verify_cli_verify_gcode_strict_crash(
    cap: &VerifyGcodeFlagsCapture,
) -> Result<(), StepError> {
    if !cap.strict_crash_exit_nonzero || cap.strict_crash_critical_count == 0 {
        return Err(StepError::Assertion(format!(
            "expected verify-gcode --strict to fail on rapid crash: nonzero={}, critical={}",
            cap.strict_crash_exit_nonzero, cap.strict_crash_critical_count
        )));
    }
    Ok(())
}

pub fn verify_cli_verify_gcode_inch(cap: &VerifyGcodeFlagsCapture) -> Result<(), StepError> {
    if !cap.units_fallback_inches_detected {
        return Err(StepError::Assertion(
            "expected verify-gcode --units-fallback in to report initial_units == 'in'".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_verify_gcode_abs_arc(cap: &VerifyGcodeFlagsCapture) -> Result<(), StepError> {
    if !cap.arc_ijk_absolute_passed {
        return Err(StepError::Assertion(
            "expected verify-gcode --arc-ijk absolute to pass".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_verify_gcode_strict_warning(
    cap: &VerifyGcodeFlagsCapture,
) -> Result<(), StepError> {
    if !cap.strict_warning_exit_nonzero {
        return Err(StepError::Assertion(
            "expected verify-gcode --strict to exit non-zero on undefined-tool warning".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_validate_generate(cap: &ValidateSimMeasureCapture) -> Result<(), StepError> {
    if !cap.validate_generate_passed {
        return Err(StepError::Assertion(
            "expected `validate --generate --json` to report passed=true and error_count=0"
                .to_string(),
        ));
    }
    Ok(())
}

pub fn verify_cli_sim_benchmark(cap: &ValidateSimMeasureCapture) -> Result<(), StepError> {
    if !cap.sim_benchmark_passed
        || !cap.sim_benchmark_has_timing
        || !cap.sim_stock_stl_exported
        || cap.sim_stock_stl_triangle_count == 0
    {
        return Err(StepError::Assertion(format!(
            "simulate --benchmark --export-stock-stl failed: passed={}, timing={}, stl={}, tris={}",
            cap.sim_benchmark_passed,
            cap.sim_benchmark_has_timing,
            cap.sim_stock_stl_exported,
            cap.sim_stock_stl_triangle_count
        )));
    }
    Ok(())
}

pub fn verify_cli_measure_bores(cap: &ValidateSimMeasureCapture) -> Result<(), StepError> {
    const MEASURE_TOL_MM: f64 = 0.05;
    if cap.measure_entities_hole_count < 2 {
        return Err(StepError::Assertion(format!(
            "measure --entities expected >= 2 logical holes, got {}",
            cap.measure_entities_hole_count
        )));
    }
    let d1_err = (cap.measured_bore1_dia_mm - cap.expected_bore1_dia_mm).abs();
    let d2_err = (cap.measured_bore2_dia_mm - cap.expected_bore2_dia_mm).abs();
    let sp_err = (cap.measured_spacing_mm - cap.expected_spacing_mm).abs();
    if d1_err > MEASURE_TOL_MM || d2_err > MEASURE_TOL_MM || sp_err > MEASURE_TOL_MM {
        return Err(StepError::Assertion(format!(
            "CLI entity measurement drift exceeded {MEASURE_TOL_MM} mm: d1={:.4} vs {:.4}, d2={:.4} vs {:.4}, spacing={:.4} vs {:.4}",
            cap.measured_bore1_dia_mm,
            cap.expected_bore1_dia_mm,
            cap.measured_bore2_dia_mm,
            cap.expected_bore2_dia_mm,
            cap.measured_spacing_mm,
            cap.expected_spacing_mm
        )));
    }
    Ok(())
}

// ── Backwards-Compatible Legacy Verifiers (used by existing unit tests) ──────────────────────────

#[cfg(test)]
pub fn verify_cli_model_add_remove(cap: &ProjectSetupCrudCapture) -> Result<(), StepError> {
    verify_cli_model_added(cap)?;
    verify_cli_model_removed(cap)
}

#[cfg(test)]
pub fn verify_cli_setup_crud(cap: &CliParitySetupCrudCapture) -> Result<(), StepError> {
    verify_cli_setup_added_present(cap)?;
    verify_cli_setup_uses_g55(cap)?;
    verify_cli_setup_fixed_box(cap)?;
    verify_cli_setup_post_linuxcnc(cap)?;
    verify_cli_setup_removed(cap)
}

#[cfg(test)]
pub fn verify_cli_op_lifecycle(cap: &OpKeepoutCrudCapture) -> Result<(), StepError> {
    if !cap.op_selection_updated
        || !cap.op_suppress_unsuppress_roundtrip
        || !cap.op_duplicated_reordered_removed
    {
        return Err(StepError::Assertion(format!(
            "operation lifecycle incomplete: select={}, suppress_roundtrip={}, reordered={}",
            cap.op_selection_updated,
            cap.op_suppress_unsuppress_roundtrip,
            cap.op_duplicated_reordered_removed
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_cli_keepout_apply(cap: &OpKeepoutCrudCapture) -> Result<(), StepError> {
    if !cap.keepout_added_and_listed
        || !cap.keepout_edited_accurately
        || !cap.keepout_linked_and_unlinked
        || !cap.keepout_applied_to_setup
    {
        return Err(StepError::Assertion(format!(
            "keep-out apply incomplete: add={}, edit={}, link={}, apply={}",
            cap.keepout_added_and_listed,
            cap.keepout_edited_accurately,
            cap.keepout_linked_and_unlinked,
            cap.keepout_applied_to_setup
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_cli_tools_refuse_in_use(cap: &ToolsFullCrudCapture) -> Result<(), StepError> {
    if !cap.in_use_remove_refused {
        return Err(StepError::Assertion(
            "expected removing an in-use cutter without --force to exit non-zero and retain the cutter".to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_cli_tools_force_remove(cap: &ToolsFullCrudCapture) -> Result<(), StepError> {
    verify_cli_cutter_absent_after_force_remove(cap)?;
    verify_cli_op_tool_reference_cleared(cap)
}

#[cfg(test)]
pub fn verify_cli_tools_edit_dup_prune(cap: &ToolsFullCrudCapture) -> Result<(), StepError> {
    if !cap.tool_edited || !cap.tool_duplicated || cap.unused_pruned_count == 0 {
        return Err(StepError::Assertion(format!(
            "tool edit/dup/prune failed: edited={}, dup_pruned={}, pruned_count={}",
            cap.tool_edited, cap.tool_duplicated, cap.unused_pruned_count
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_cli_tools_preset_sync(cap: &ToolsFullCrudCapture) -> Result<(), StepError> {
    if !cap.preset_added_and_deleted || !cap.synced_from_machine {
        return Err(StepError::Assertion(format!(
            "tool preset/sync failed: preset_ok={}, synced={}",
            cap.preset_added_and_deleted, cap.synced_from_machine
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_cli_posts_list_inspect(cap: &WorkholdingSamplesCapture) -> Result<(), StepError> {
    verify_cli_posts_list(cap)?;
    verify_cli_posts_inspect_grbl(cap)
}

#[cfg(test)]
pub fn verify_cli_samples_generate(cap: &WorkholdingSamplesCapture) -> Result<(), StepError> {
    verify_cli_sample_step_faces(cap)?;
    verify_cli_sample_step_bounds(cap)
}

#[cfg(test)]
pub fn verify_cli_fixture_attach_remove(cap: &WorkholdingSamplesCapture) -> Result<(), StepError> {
    verify_cli_fixture_attached(cap)?;
    verify_cli_fixture_removed(cap)
}

#[cfg(test)]
pub fn verify_project_setup_crud_capture(cap: &ProjectSetupCrudCapture) -> Result<(), StepError> {
    verify_cli_machine_swap(cap)?;
    verify_cli_model_add_remove(cap)?;
    if cap.setup_added_id.trim().is_empty()
        || !cap.setup_duplicated_and_removed
        || !cap.setup_reordered
    {
        return Err(StepError::Assertion(format!(
            "setup CRUD lifecycle incomplete: added='{}', dup_removed={}, reordered={}",
            cap.setup_added_id, cap.setup_duplicated_and_removed, cap.setup_reordered
        )));
    }
    if !cap.rotary_configured
        || cap.post_overridden_to != "linuxcnc"
        || !cap.target_bodies_configured
    {
        return Err(StepError::Assertion(format!(
            "setup rotary/post/target-bodies config incomplete: rotary={}, post='{}', target_bodies={}",
            cap.rotary_configured, cap.post_overridden_to, cap.target_bodies_configured
        )));
    }
    if cap.reloaded_setup_count == 0 || cap.reloaded_setup_count != cap.expected_setup_count {
        return Err(StepError::Assertion(format!(
            "reloaded setup count mismatch: {} vs {}",
            cap.reloaded_setup_count, cap.expected_setup_count
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_op_keepout_crud_capture(cap: &OpKeepoutCrudCapture) -> Result<(), StepError> {
    if !cap.op_listed_and_inspected {
        return Err(StepError::Assertion(
            "operation list/inspect check failed".to_string(),
        ));
    }
    verify_cli_op_lifecycle(cap)?;
    verify_cli_keepout_apply(cap)?;
    if !cap.temp_keepout_removed {
        return Err(StepError::Assertion(
            "temporary keep-out removal check failed".to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_tools_full_crud_capture(cap: &ToolsFullCrudCapture) -> Result<(), StepError> {
    if cap.materials_listed_count == 0 {
        return Err(StepError::Assertion(
            "expected built-in workpiece material catalog listing to be non-empty".to_string(),
        ));
    }
    if !cap.tool_inspected {
        return Err(StepError::Assertion("tool inspect failed".to_string()));
    }
    verify_cli_tools_edit_dup_prune(cap)?;
    verify_cli_tools_preset_sync(cap)?;
    verify_cli_tools_refuse_in_use(cap)?;
    verify_cli_tools_force_remove(cap)
}

#[cfg(test)]
pub fn verify_workholding_samples_capture(
    cap: &WorkholdingSamplesCapture,
) -> Result<(), StepError> {
    verify_cli_fixture_attach_remove(cap)?;
    verify_cli_posts_list_inspect(cap)?;
    verify_cli_samples_generate(cap)
}

#[cfg(test)]
pub fn verify_gcode_valid_report_and_mesh_capture(
    cap: &VerifyGcodeFlagsCapture,
) -> Result<(), StepError> {
    verify_cli_verify_gcode_valid(cap)?;
    verify_cli_verify_gcode_inch(cap)?;
    verify_cli_verify_gcode_abs_arc(cap)
}

#[cfg(test)]
pub fn verify_gcode_strict_crash_failure_capture(
    cap: &VerifyGcodeFlagsCapture,
) -> Result<(), StepError> {
    verify_cli_verify_gcode_strict_warning(cap)?;
    verify_cli_verify_gcode_strict_crash(cap)
}

#[cfg(test)]
pub fn verify_validate_sim_measure_capture(
    cap: &ValidateSimMeasureCapture,
) -> Result<(), StepError> {
    verify_cli_validate_generate(cap)?;
    verify_cli_sim_benchmark(cap)?;
    verify_cli_measure_bores(cap)
}
