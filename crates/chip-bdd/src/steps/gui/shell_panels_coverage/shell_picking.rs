//! Step bindings and pure read-only verifiers for `behavior/gui/app_shell_menus_and_picking.feature`.

use crate::{
    builders::gui_harness::verify_modal_stability_report,
    driver::{
        GuiR4AsyncLoaderCapture, GuiR4DockPanesCapture, GuiR4ExtendedMcpCapture,
        GuiR4MenusCommandsCapture, GuiR4ViewportPickingCapture, GuiR4WelcomeGalleryCapture,
        GuiShellPanelsOutcome, GuiShellPanelsRequest,
    },
    registry::{StepError, StepRegistry},
    steps::params::AsyncCorruptAssetParam,
    world::BddWorld,
};

use super::dispatch_r4;

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given(
        "the focused operation has been deleted via the DeleteSelected palette command",
        given_focused_op_deleted_for_undo,
    );
    reg.given(
        "the connected automation agent has opened G-code backplot in the workspace",
        when_run_extended_mcp_controls_positive,
    );
    reg.when(
        "I exercise all 8 top desktop menus with Setup and View actions",
        when_run_top_menus_and_setup_actions,
    );
    reg.when(
        "I run operation palette commands, update Project Properties, and trigger the unsaved close prompt",
        when_run_operation_commands_and_properties,
    );
    reg.when(
        "I switch across all 6 dock panes, 8 inspector modes, and Diagnostics Machinability fixes",
        when_run_dock_panes_and_diagnostics,
    );
    reg.when(
        "I open inline G-code in standalone backplot mode and render all 4 backplot panes",
        when_run_backplot_workspace_panes,
    );
    reg.when(
        "I asynchronously load valid CAD, project, and mesh files into the workspace",
        when_run_async_valid_loaders,
    );
    reg.when_param(
        "I asynchronously load a {asset:AsyncCorruptAssetParam} input in the desktop workspace",
        when_run_async_corrupt_asset,
    );
    reg.when(
        "I pick CAD geometry for Inspect, Setup WCS, and 2.5D operation targets",
        when_run_viewport_picking_wcs_and_ops,
    );
    reg.when(
        "I pick interactive sketch, workholding, and gizmo targets in the viewport",
        when_run_viewport_picking_sketch_tabs_measure_gizmo,
    );
    reg.when(
        "the connected automation agent focuses all 8 workspace kinds, toggles viewport heatmaps, and opens G-code backplot",
        when_run_extended_mcp_controls_positive,
    );
    reg.when(
        "I exit G-code backplot mode in the desktop workspace",
        when_exit_gcode_backplot_mode,
    );
    reg.when(
        "the connected automation agent sends 17 invalid GUI automation requests",
        when_run_extended_mcp_controls_invalid,
    );
    reg.when(
        "I browse the Welcome screen, filter the Sample Projects Gallery, and open a sample project",
        when_run_welcome_and_sample_gallery,
    );

    reg.then("all 8 top desktop menus open", then_verify_top_menus_opened);
    reg.then(
        "Setup menu actions add a setup and sketch with logged validation",
        then_verify_setup_menu_actions,
    );
    reg.then(
        "Ghost Part view toggles take effect",
        then_verify_ghost_part_toggles,
    );
    reg.then(
        "the top menus render with 0 exotic glyphs",
        then_verify_top_menus_glyphs,
    );
    reg.then(
        "at least 15 operations are added with duplication and reorder succeeding",
        then_verify_ops_added_and_reordered,
    );
    reg.then(
        "Project Properties edits persist within 1 px drift",
        then_verify_project_properties_persisted,
    );
    reg.then(
        "the unsaved close guard dialog opens",
        then_verify_unsaved_close_guard_opened,
    );
    reg.then(
        "the workspace commands render with 0 exotic glyphs",
        then_verify_top_menus_glyphs,
    );
    reg.then(
        "undoing the deleted operation restores the prior operation count",
        then_verify_delete_operation_undo,
    );
    reg.then(
        "all 6 dock panes and 8 inspector modes render",
        then_verify_dock_panes_and_modes,
    );
    reg.then(
        "workspace dock height drift stays within 1 px across 10 frames",
        then_verify_dock_panes_drift,
    );
    reg.then(
        "the workspace dock panes render with 0 exotic glyphs",
        then_verify_dock_panes_glyphs,
    );
    reg.then(
        "all 4 backplot workspace panes render non-empty text with 0 exotic glyphs",
        then_verify_backplot_workspace_panes,
    );
    reg.then(
        "asynchronous STEP load, second part addition, and associative reload succeed",
        then_verify_async_step_loaders,
    );
    reg.then(
        "asynchronous saved project load and bundle unpack succeed",
        then_verify_async_project_bundle_loaders,
    );
    reg.then(
        "asynchronous mesh load and unit reload succeed",
        then_verify_async_mesh_loaders,
    );
    reg.then_param(
        "the desktop workspace reports an error for the {asset:AsyncCorruptAssetParam} input without crashing",
        then_verify_async_corrupt_asset,
    );
    reg.then(
        "Inspect and Setup WCS Z/X/XY/Origin picks update",
        then_verify_viewport_picking_wcs,
    );
    reg.then(
        "operation face, loop, chain, and hole picks update",
        then_verify_viewport_picking_ops,
    );
    reg.then(
        "CAD geometry picking renders with 0 exotic glyphs",
        then_verify_viewport_picking_glyphs,
    );
    reg.then(
        "sketch faces, keep-outs, holding tabs, measurement, gizmo hover, clamps, and 6 sketch tools update with 0 exotic glyphs",
        then_verify_viewport_picking_sketch_tabs_measure_gizmo,
    );
    reg.then(
        "all 8 workspace item kinds focus successfully",
        then_verify_extended_mcp_focus_kinds,
    );
    reg.then(
        "viewport visibility heatmaps and camera updates succeed",
        then_verify_extended_mcp_vis_and_camera,
    );
    reg.then(
        "the workspace is currently in G-code backplot mode",
        then_verify_workspace_in_gcode_backplot_mode,
    );
    reg.then(
        "the workspace is currently in CAM project mode",
        then_verify_workspace_in_cam_project_mode,
    );
    reg.then(
        "all 17 invalid GUI automation requests are rejected with structured JSON-RPC errors",
        then_verify_extended_mcp_controls_invalid,
    );
    reg.then(
        "the Welcome screen and Sample Gallery stay within 1 px drift across 10 frames",
        then_verify_welcome_gallery_stability,
    );
    reg.then(
        "the selected sample setup loads into the workspace",
        then_verify_welcome_gallery_sample_loaded,
    );
}

// ── Given / When Steps ───────────────────────────────────────────────────────────────────────────

fn undo_r4_delete_selected_operation(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;
    let undone = app.undo_headless();
    let count_after_undo = app.project().setups[0].operations.len();
    if let Some(cap) = world.gui_state.shell_panels_r4.menus_commands.as_mut() {
        let count_before_delete = cap.ops_added_via_commands;
        cap.op_deleted_and_undone =
            cap.op_deleted_and_undone && undone && count_after_undo == count_before_delete;
    }
    Ok(())
}

fn given_focused_op_deleted_for_undo(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiShellPanelsOutcome::MenusAndCommands(cap) =
        dispatch_r4(world, GuiShellPanelsRequest::DeleteSelectedOperationForUndo)?
    else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.menus_commands = Some(cap);
    world.gui_state.inspectors_modals.undo_hook = Some(undo_r4_delete_selected_operation);
    Ok(())
}

fn when_run_top_menus_and_setup_actions(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiShellPanelsOutcome::MenusAndCommands(cap) =
        dispatch_r4(world, GuiShellPanelsRequest::TopMenusAndSetupActions)?
    else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.menus_commands = Some(cap);
    Ok(())
}

fn when_run_operation_commands_and_properties(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiShellPanelsOutcome::MenusAndCommands(cap) =
        dispatch_r4(world, GuiShellPanelsRequest::OperationCommandsAndProperties)?
    else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.menus_commands = Some(cap);
    Ok(())
}

fn when_run_dock_panes_and_diagnostics(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiShellPanelsOutcome::DockPanesAndDiagnostics(cap) =
        dispatch_r4(world, GuiShellPanelsRequest::DockPanesAndDiagnostics)?
    else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.dock_panes = Some(cap);
    Ok(())
}

fn when_run_backplot_workspace_panes(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiShellPanelsOutcome::DockPanesAndDiagnostics(cap) =
        dispatch_r4(world, GuiShellPanelsRequest::BackplotWorkspacePanes)?
    else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.dock_panes = Some(cap);
    Ok(())
}

fn when_run_async_valid_loaders(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiShellPanelsOutcome::AsyncLoaderAndErrors(cap) =
        dispatch_r4(world, GuiShellPanelsRequest::AsyncValidLoaders)?
    else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.async_loader = Some(cap);
    Ok(())
}

fn when_run_async_corrupt_asset(
    world: &mut BddWorld,
    asset: AsyncCorruptAssetParam,
) -> Result<(), StepError> {
    let GuiShellPanelsOutcome::AsyncLoaderAndErrors(cap) =
        dispatch_r4(world, GuiShellPanelsRequest::AsyncCorruptAsset(asset))?
    else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.async_loader = Some(cap);
    Ok(())
}

fn when_run_viewport_picking_wcs_and_ops(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiShellPanelsOutcome::ViewportPickingAndGizmos(cap) =
        dispatch_r4(world, GuiShellPanelsRequest::ViewportPickingWcsAndOps)?
    else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.viewport_picking = Some(cap);
    Ok(())
}

fn when_run_viewport_picking_sketch_tabs_measure_gizmo(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let GuiShellPanelsOutcome::ViewportPickingAndGizmos(cap) = dispatch_r4(
        world,
        GuiShellPanelsRequest::ViewportPickingSketchTabsMeasureGizmo,
    )?
    else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.viewport_picking = Some(cap);
    Ok(())
}

fn mcp_session_and_token(world: &BddWorld) -> Result<(String, Option<String>), StepError> {
    let session_id = world
        .gui_state
        .mcp_agent_status
        .active_sessions
        .first()
        .map(|s| s.session_id.clone())
        .or_else(|| world.gui_state.mcp_agent_status.active_session_id.clone())
        .ok_or_else(|| StepError::MissingState("connected MCP automation session".to_string()))?;
    let auth_token = world.gui_state.mcp_agent_status.auth_token.clone();
    Ok((session_id, auth_token))
}

fn when_run_extended_mcp_controls_positive(world: &mut BddWorld) -> Result<(), StepError> {
    let (session_id, auth_token) = mcp_session_and_token(world)?;
    let GuiShellPanelsOutcome::ExtendedMcpControls(cap) = dispatch_r4(
        world,
        GuiShellPanelsRequest::ExtendedMcpControlsPositive {
            session_id,
            auth_token,
        },
    )?
    else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.extended_mcp = Some(cap);
    Ok(())
}

fn when_exit_gcode_backplot_mode(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiShellPanelsOutcome::ExtendedMcpControls(cap) =
        dispatch_r4(world, GuiShellPanelsRequest::ExitGcodeBackplotMode)?
    else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.extended_mcp = Some(cap);
    Ok(())
}

fn when_run_extended_mcp_controls_invalid(world: &mut BddWorld) -> Result<(), StepError> {
    let (session_id, auth_token) = mcp_session_and_token(world)?;
    let GuiShellPanelsOutcome::ExtendedMcpControls(cap) = dispatch_r4(
        world,
        GuiShellPanelsRequest::ExtendedMcpControlsInvalid {
            session_id,
            auth_token,
        },
    )?
    else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.extended_mcp = Some(cap);
    Ok(())
}

fn when_run_welcome_and_sample_gallery(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiShellPanelsOutcome::WelcomeAndSampleGallery(cap) =
        dispatch_r4(world, GuiShellPanelsRequest::WelcomeAndSampleGallery)?
    else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.welcome_gallery = Some(cap);
    Ok(())
}

// ── Pure Verifiers (public for negative unit tests) ──────────────────────────────────────────────

pub fn verify_r4_top_menus_opened(cap: &GuiR4MenusCommandsCapture) -> Result<(), StepError> {
    if cap.menus_opened_count < 8 {
        return Err(StepError::Assertion(format!(
            "expected all 8 top menus opened, got {}",
            cap.menus_opened_count
        )));
    }
    Ok(())
}

pub fn verify_r4_setup_menu_actions(cap: &GuiR4MenusCommandsCapture) -> Result<(), StepError> {
    if !cap.setup_added_via_menu || !cap.sketch_added_via_menu || !cap.validation_logged {
        return Err(StepError::Assertion(format!(
            "Setup menu actions failed: setup={} sketch={} validation={}",
            cap.setup_added_via_menu, cap.sketch_added_via_menu, cap.validation_logged
        )));
    }
    Ok(())
}

pub fn verify_r4_ghost_part_toggles(cap: &GuiR4MenusCommandsCapture) -> Result<(), StepError> {
    if !cap.view_toggles_applied {
        return Err(StepError::Assertion(
            "Ghost Part view toggles did not apply".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_r4_menus_glyphs(cap: &GuiR4MenusCommandsCapture) -> Result<(), StepError> {
    if cap.workspace_frames_audited < 3 || !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "top menus frame audit failed: frames={} glyphs={:?}",
            cap.workspace_frames_audited, cap.exotic_glyph_violations
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r4_top_menus_and_setup_actions(
    cap: &GuiR4MenusCommandsCapture,
) -> Result<(), StepError> {
    verify_r4_top_menus_opened(cap)?;
    verify_r4_setup_menu_actions(cap)?;
    verify_r4_ghost_part_toggles(cap)?;
    verify_r4_menus_glyphs(cap)
}

pub fn verify_r4_ops_added_and_reordered(cap: &GuiR4MenusCommandsCapture) -> Result<(), StepError> {
    if cap.ops_added_via_commands < 15 || !cap.op_duplicated_and_reordered {
        return Err(StepError::Assertion(format!(
            "Operation command execution failed: ops_added={} dup_reorder={}",
            cap.ops_added_via_commands, cap.op_duplicated_and_reordered
        )));
    }
    Ok(())
}

pub fn verify_r4_project_properties_persisted(
    cap: &GuiR4MenusCommandsCapture,
) -> Result<(), StepError> {
    if !cap.units_switched_to_inch_and_back
        || !cap.theme_toggled
        || !cap.project_properties_renamed
        || !cap.project_material_updated
    {
        return Err(StepError::Assertion(format!(
            "Workspace toggles/properties failed: units={} theme={} rename={} mat={}",
            cap.units_switched_to_inch_and_back,
            cap.theme_toggled,
            cap.project_properties_renamed,
            cap.project_material_updated
        )));
    }
    let pp = cap.project_props_stability.as_ref().ok_or_else(|| {
        StepError::Assertion("missing Project Properties modal stability report".to_string())
    })?;
    verify_modal_stability_report("Project Properties", pp)
}

pub fn verify_r4_unsaved_close_guard_opened(
    cap: &GuiR4MenusCommandsCapture,
) -> Result<(), StepError> {
    if !cap.unsaved_close_prompt_shown {
        return Err(StepError::Assertion(
            "unsaved close guard dialog did not open".to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r4_operation_commands_and_properties(
    cap: &GuiR4MenusCommandsCapture,
) -> Result<(), StepError> {
    verify_r4_ops_added_and_reordered(cap)?;
    verify_r4_project_properties_persisted(cap)?;
    verify_r4_unsaved_close_guard_opened(cap)?;
    verify_r4_menus_glyphs(cap)
}

pub fn verify_r4_delete_operation_undo(cap: &GuiR4MenusCommandsCapture) -> Result<(), StepError> {
    if !cap.op_deleted_and_undone {
        return Err(StepError::Assertion(
            "DeleteSelected operation was not deleted and restored on undo".to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r4_menus_and_commands(cap: &GuiR4MenusCommandsCapture) -> Result<(), StepError> {
    verify_r4_top_menus_and_setup_actions(cap)?;
    verify_r4_operation_commands_and_properties(cap)?;
    verify_r4_delete_operation_undo(cap)
}

pub fn verify_r4_dock_panes_and_modes(cap: &GuiR4DockPanesCapture) -> Result<(), StepError> {
    if cap.panes_rendered_count < 6 || cap.inspector_modes_rendered < 8 {
        return Err(StepError::Assertion(format!(
            "incomplete pane/inspector coverage: panes={} inspector_modes={}",
            cap.panes_rendered_count, cap.inspector_modes_rendered
        )));
    }
    if !cap.viewport_overlays_rendered
        || !cap.diagnostics_table_rendered
        || !cap.machinability_fix_applied
        || !cap.activity_log_has_entries
    {
        return Err(StepError::Assertion(format!(
            "dock pane checks failed: vp_overlays={} diag_tbl={} fix={} logs={}",
            cap.viewport_overlays_rendered,
            cap.diagnostics_table_rendered,
            cap.machinability_fix_applied,
            cap.activity_log_has_entries
        )));
    }
    Ok(())
}

pub fn verify_r4_dock_panes_drift(cap: &GuiR4DockPanesCapture) -> Result<(), StepError> {
    if cap.workspace_frames_audited < 10
        || !cap.max_height_drift_px.is_finite()
        || cap.max_height_drift_px > 1.0
    {
        return Err(StepError::Assertion(format!(
            "workspace dock stability failed: frames={} drift={:.2}px",
            cap.workspace_frames_audited, cap.max_height_drift_px
        )));
    }
    Ok(())
}

pub fn verify_r4_dock_panes_glyphs(cap: &GuiR4DockPanesCapture) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "workspace dock ASCII failed: glyphs={:?}",
            cap.exotic_glyph_violations
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r4_dock_panes_only(cap: &GuiR4DockPanesCapture) -> Result<(), StepError> {
    verify_r4_dock_panes_and_modes(cap)?;
    verify_r4_dock_panes_drift(cap)?;
    verify_r4_dock_panes_glyphs(cap)
}

pub fn verify_r4_backplot_workspace_panes(cap: &GuiR4DockPanesCapture) -> Result<(), StepError> {
    if cap.panes_rendered_count < 4
        || !cap.backplot_panes_rendered
        || !cap.exotic_glyph_violations.is_empty()
    {
        return Err(StepError::Assertion(format!(
            "backplot workspace panes failed: panes={} rendered={} glyphs={:?}",
            cap.panes_rendered_count, cap.backplot_panes_rendered, cap.exotic_glyph_violations
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r4_dock_panes_and_diagnostics(cap: &GuiR4DockPanesCapture) -> Result<(), StepError> {
    verify_r4_dock_panes_only(cap)?;
    verify_r4_backplot_workspace_panes(cap)
}

pub fn verify_r4_async_step_loaders(cap: &GuiR4AsyncLoaderCapture) -> Result<(), StepError> {
    if !cap.step_disk_loaded
        || cap.step_face_count == 0
        || !cap.second_part_added
        || !cap.step_reloaded_associatively
    {
        return Err(StepError::Assertion(format!(
            "async STEP load failure: step={} (faces={}) add_part={} reload={}",
            cap.step_disk_loaded,
            cap.step_face_count,
            cap.second_part_added,
            cap.step_reloaded_associatively
        )));
    }
    Ok(())
}

pub fn verify_r4_async_project_bundle_loaders(
    cap: &GuiR4AsyncLoaderCapture,
) -> Result<(), StepError> {
    if !cap.project_saved_and_reloaded || !cap.chipz_bundle_unpacked {
        return Err(StepError::Assertion(format!(
            "async project/bundle load failure: proj={} chipz={}",
            cap.project_saved_and_reloaded, cap.chipz_bundle_unpacked
        )));
    }
    Ok(())
}

pub fn verify_r4_async_mesh_loaders(cap: &GuiR4AsyncLoaderCapture) -> Result<(), StepError> {
    if !cap.mesh_bytes_loaded || !cap.mesh_unit_reloaded {
        return Err(StepError::Assertion(format!(
            "async mesh load failure: mesh={} mesh_unit={}",
            cap.mesh_bytes_loaded, cap.mesh_unit_reloaded
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r4_async_valid_loaders(cap: &GuiR4AsyncLoaderCapture) -> Result<(), StepError> {
    verify_r4_async_step_loaders(cap)?;
    verify_r4_async_project_bundle_loaders(cap)?;
    verify_r4_async_mesh_loaders(cap)
}

pub fn verify_r4_async_corrupt_asset(
    cap: &GuiR4AsyncLoaderCapture,
    asset: AsyncCorruptAssetParam,
) -> Result<(), StepError> {
    let reported = match asset {
        AsyncCorruptAssetParam::MissingStep => cap.missing_file_error_reported,
        AsyncCorruptAssetParam::CorruptMesh => cap.corrupt_mesh_error_reported,
        AsyncCorruptAssetParam::MalformedProject => cap.malformed_project_error_logged,
        AsyncCorruptAssetParam::InvalidBuiltinUri => cap.invalid_builtin_uri_error_reported,
    };
    if !reported {
        return Err(StepError::Assertion(format!(
            "async negative error banner/log missing for {asset:?}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r4_async_loader_and_errors(cap: &GuiR4AsyncLoaderCapture) -> Result<(), StepError> {
    verify_r4_async_valid_loaders(cap)?;
    for asset in [
        AsyncCorruptAssetParam::MissingStep,
        AsyncCorruptAssetParam::CorruptMesh,
        AsyncCorruptAssetParam::MalformedProject,
        AsyncCorruptAssetParam::InvalidBuiltinUri,
    ] {
        verify_r4_async_corrupt_asset(cap, asset)?;
    }
    Ok(())
}

pub fn verify_r4_viewport_picking_wcs(cap: &GuiR4ViewportPickingCapture) -> Result<(), StepError> {
    if !cap.inspected_entity_selected
        || !cap.wcs_z_and_x_picked
        || !cap.wcs_xy_plane_and_edge_picked
        || !cap.wcs_origin_feature_picked
    {
        return Err(StepError::Assertion(format!(
            "WCS/Inspect picking failed: inspect={} z_x={} xy_edge={} origin={}",
            cap.inspected_entity_selected,
            cap.wcs_z_and_x_picked,
            cap.wcs_xy_plane_and_edge_picked,
            cap.wcs_origin_feature_picked
        )));
    }
    Ok(())
}

pub fn verify_r4_viewport_picking_ops(cap: &GuiR4ViewportPickingCapture) -> Result<(), StepError> {
    if !cap.op_planar_face_toggled
        || !cap.op_closed_loop_toggled
        || !cap.op_open_chain_added
        || !cap.op_cylindrical_hole_toggled
    {
        return Err(StepError::Assertion(format!(
            "Operation geometry picking failed: face={} loop={} chain={} hole={}",
            cap.op_planar_face_toggled,
            cap.op_closed_loop_toggled,
            cap.op_open_chain_added,
            cap.op_cylindrical_hole_toggled
        )));
    }
    Ok(())
}

pub fn verify_r4_viewport_picking_glyphs(
    cap: &GuiR4ViewportPickingCapture,
) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "CAD geometry picking rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r4_viewport_picking_wcs_and_ops(
    cap: &GuiR4ViewportPickingCapture,
) -> Result<(), StepError> {
    verify_r4_viewport_picking_wcs(cap)?;
    verify_r4_viewport_picking_ops(cap)?;
    verify_r4_viewport_picking_glyphs(cap)
}

pub fn verify_r4_viewport_picking_sketch_tabs_measure_gizmo(
    cap: &GuiR4ViewportPickingCapture,
) -> Result<(), StepError> {
    if !cap.sketch_host_face_created_and_rebound
        || !cap.keepout_geometry_picked
        || !cap.sketch_click_selected_region
        || !cap.manual_tab_placed_and_removed
        || !cap.measure_hover_and_pair_applied
        || !cap.gizmo_handle_hovered_and_dragged
        || !cap.exotic_glyph_violations.is_empty()
    {
        return Err(StepError::Assertion(format!(
            "Interactive sketch/keepout/tab/measure/gizmo picking failed: sk_face={} ko={} sk_click={} tab={} measure={} gizmo={} glyphs={:?}",
            cap.sketch_host_face_created_and_rebound,
            cap.keepout_geometry_picked,
            cap.sketch_click_selected_region,
            cap.manual_tab_placed_and_removed,
            cap.measure_hover_and_pair_applied,
            cap.gizmo_handle_hovered_and_dragged,
            cap.exotic_glyph_violations
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r4_viewport_picking_and_gizmos(
    cap: &GuiR4ViewportPickingCapture,
) -> Result<(), StepError> {
    verify_r4_viewport_picking_wcs_and_ops(cap)?;
    verify_r4_viewport_picking_sketch_tabs_measure_gizmo(cap)
}

pub fn verify_r4_extended_mcp_focus_kinds(cap: &GuiR4ExtendedMcpCapture) -> Result<(), StepError> {
    if cap.focus_kinds_succeeded < 8 || !cap.select_model_and_part_ok {
        return Err(StepError::Assertion(format!(
            "Extended GUI MCP focus failed: focus_kinds={} sel_part={}",
            cap.focus_kinds_succeeded, cap.select_model_and_part_ok
        )));
    }
    Ok(())
}

pub fn verify_r4_extended_mcp_vis_and_camera(
    cap: &GuiR4ExtendedMcpCapture,
) -> Result<(), StepError> {
    if !cap.visibility_heatmaps_toggled || !cap.camera_explicit_eye_and_ortho_ok {
        return Err(StepError::Assertion(format!(
            "Extended GUI MCP visibility/camera failed: vis={} cam={}",
            cap.visibility_heatmaps_toggled, cap.camera_explicit_eye_and_ortho_ok
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r4_extended_mcp_controls_positive(
    cap: &GuiR4ExtendedMcpCapture,
) -> Result<(), StepError> {
    verify_r4_extended_mcp_focus_kinds(cap)?;
    verify_r4_extended_mcp_vis_and_camera(cap)
}

pub fn verify_r4_workspace_in_backplot_mode(
    cap: &GuiR4ExtendedMcpCapture,
) -> Result<(), StepError> {
    if !cap.backplot_opened_and_passed {
        return Err(StepError::Assertion(
            "expected workspace to be currently in G-code backplot mode".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_r4_workspace_in_cam_mode(cap: &GuiR4ExtendedMcpCapture) -> Result<(), StepError> {
    if !cap.workspace_restored_to_cam_mode {
        return Err(StepError::Assertion(
            "expected workspace to be currently in CAM project mode".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_r4_extended_mcp_controls_invalid(
    cap: &GuiR4ExtendedMcpCapture,
) -> Result<(), StepError> {
    if cap.expected_invalid_tool_errors == 0
        || cap.invalid_tool_errors_rejected != cap.expected_invalid_tool_errors
    {
        return Err(StepError::Assertion(format!(
            "Invalid GUI MCP requests not all rejected: {}/{}",
            cap.invalid_tool_errors_rejected, cap.expected_invalid_tool_errors
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r4_extended_mcp_controls(cap: &GuiR4ExtendedMcpCapture) -> Result<(), StepError> {
    verify_r4_extended_mcp_controls_positive(cap)?;
    verify_r4_workspace_in_backplot_mode(cap)?;
    verify_r4_workspace_in_cam_mode(cap)?;
    verify_r4_extended_mcp_controls_invalid(cap)
}

pub fn verify_r4_welcome_gallery_stability(
    cap: &GuiR4WelcomeGalleryCapture,
) -> Result<(), StepError> {
    let w_rep = cap.welcome_stability.as_ref().ok_or_else(|| {
        StepError::Assertion("missing Welcome modal stability report".to_string())
    })?;
    verify_modal_stability_report("Welcome Modal", w_rep)?;
    let g_rep = cap.gallery_stability.as_ref().ok_or_else(|| {
        StepError::Assertion("missing Sample Gallery modal stability report".to_string())
    })?;
    verify_modal_stability_report("Sample Projects Gallery", g_rep)
}

pub fn verify_r4_welcome_gallery_sample_loaded(
    cap: &GuiR4WelcomeGalleryCapture,
) -> Result<(), StepError> {
    if !cap.welcome_rendered_recent_file
        || cap.gallery_categories_visited < 5
        || !cap.gallery_search_filtered_cards
        || !cap.sample_loaded_into_workspace
        || cap.loaded_sample_setup_count == 0
    {
        return Err(StepError::Assertion(format!(
            "Welcome/Sample Gallery workflow failed: recent={} cats={} search={} loaded={} setups={}",
            cap.welcome_rendered_recent_file,
            cap.gallery_categories_visited,
            cap.gallery_search_filtered_cards,
            cap.sample_loaded_into_workspace,
            cap.loaded_sample_setup_count
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r4_welcome_and_sample_gallery(
    cap: &GuiR4WelcomeGalleryCapture,
) -> Result<(), StepError> {
    verify_r4_welcome_gallery_stability(cap)?;
    verify_r4_welcome_gallery_sample_loaded(cap)
}

// ── Then Steps ───────────────────────────────────────────────────────────────────────────────────

fn require_menus_commands(world: &BddWorld) -> Result<&GuiR4MenusCommandsCapture, StepError> {
    world
        .gui_state
        .shell_panels_r4
        .menus_commands
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.menus_commands".to_string()))
}

fn then_verify_top_menus_opened(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_top_menus_opened(require_menus_commands(world)?)
}

fn then_verify_setup_menu_actions(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_setup_menu_actions(require_menus_commands(world)?)
}

fn then_verify_ghost_part_toggles(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_ghost_part_toggles(require_menus_commands(world)?)
}

fn then_verify_top_menus_glyphs(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_menus_glyphs(require_menus_commands(world)?)
}

fn then_verify_ops_added_and_reordered(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_ops_added_and_reordered(require_menus_commands(world)?)
}

fn then_verify_project_properties_persisted(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_project_properties_persisted(require_menus_commands(world)?)
}

fn then_verify_unsaved_close_guard_opened(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_unsaved_close_guard_opened(require_menus_commands(world)?)
}

fn then_verify_delete_operation_undo(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_delete_operation_undo(require_menus_commands(world)?)
}

fn require_dock_panes(world: &BddWorld) -> Result<&GuiR4DockPanesCapture, StepError> {
    world
        .gui_state
        .shell_panels_r4
        .dock_panes
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.dock_panes".to_string()))
}

fn then_verify_dock_panes_and_modes(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_dock_panes_and_modes(require_dock_panes(world)?)
}

fn then_verify_dock_panes_drift(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_dock_panes_drift(require_dock_panes(world)?)
}

fn then_verify_dock_panes_glyphs(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_dock_panes_glyphs(require_dock_panes(world)?)
}

fn then_verify_backplot_workspace_panes(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_backplot_workspace_panes(require_dock_panes(world)?)
}

fn require_async_loader(world: &BddWorld) -> Result<&GuiR4AsyncLoaderCapture, StepError> {
    world
        .gui_state
        .shell_panels_r4
        .async_loader
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.async_loader".to_string()))
}

fn then_verify_async_step_loaders(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_async_step_loaders(require_async_loader(world)?)
}

fn then_verify_async_project_bundle_loaders(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_async_project_bundle_loaders(require_async_loader(world)?)
}

fn then_verify_async_mesh_loaders(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_async_mesh_loaders(require_async_loader(world)?)
}

fn then_verify_async_corrupt_asset(
    world: &mut BddWorld,
    asset: AsyncCorruptAssetParam,
) -> Result<(), StepError> {
    verify_r4_async_corrupt_asset(require_async_loader(world)?, asset)
}

fn require_viewport_picking(world: &BddWorld) -> Result<&GuiR4ViewportPickingCapture, StepError> {
    world
        .gui_state
        .shell_panels_r4
        .viewport_picking
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.viewport_picking".to_string()))
}

fn then_verify_viewport_picking_wcs(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_viewport_picking_wcs(require_viewport_picking(world)?)
}

fn then_verify_viewport_picking_ops(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_viewport_picking_ops(require_viewport_picking(world)?)
}

fn then_verify_viewport_picking_glyphs(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_viewport_picking_glyphs(require_viewport_picking(world)?)
}

fn then_verify_viewport_picking_sketch_tabs_measure_gizmo(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    verify_r4_viewport_picking_sketch_tabs_measure_gizmo(require_viewport_picking(world)?)
}

fn require_extended_mcp(world: &BddWorld) -> Result<&GuiR4ExtendedMcpCapture, StepError> {
    world
        .gui_state
        .shell_panels_r4
        .extended_mcp
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.extended_mcp".to_string()))
}

fn then_verify_extended_mcp_focus_kinds(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_extended_mcp_focus_kinds(require_extended_mcp(world)?)
}

fn then_verify_extended_mcp_vis_and_camera(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_extended_mcp_vis_and_camera(require_extended_mcp(world)?)
}

fn then_verify_workspace_in_gcode_backplot_mode(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_workspace_in_backplot_mode(require_extended_mcp(world)?)
}

fn then_verify_workspace_in_cam_project_mode(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_workspace_in_cam_mode(require_extended_mcp(world)?)
}

fn then_verify_extended_mcp_controls_invalid(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_extended_mcp_controls_invalid(require_extended_mcp(world)?)
}

fn require_welcome_gallery(world: &BddWorld) -> Result<&GuiR4WelcomeGalleryCapture, StepError> {
    world
        .gui_state
        .shell_panels_r4
        .welcome_gallery
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.welcome_gallery".to_string()))
}

fn then_verify_welcome_gallery_stability(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_welcome_gallery_stability(require_welcome_gallery(world)?)
}

fn then_verify_welcome_gallery_sample_loaded(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_welcome_gallery_sample_loaded(require_welcome_gallery(world)?)
}
