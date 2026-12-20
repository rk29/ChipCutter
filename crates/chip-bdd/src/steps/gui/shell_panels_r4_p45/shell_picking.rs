//! Step bindings and pure the reusable step-library rule verifiers for `behavior/gui/app_shell_menus_and_picking.feature`.

use crate::{
    builders::gui_harness::verify_modal_stability_report,
    driver::{
        GuiR4AsyncLoaderCapture, GuiR4DockPanesCapture, GuiR4ExtendedMcpCapture,
        GuiR4MenusCommandsCapture, GuiR4Outcome, GuiR4Request, GuiR4ViewportPickingCapture,
        GuiR4WelcomeGalleryCapture,
    },
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

use super::dispatch_r4;

pub(super) fn register(reg: &mut StepRegistry) {
    reg.when(
        "I open the top desktop menus, invoke workspace commands, and update project properties",
        when_run_menus_and_commands,
    );
    reg.when(
        "I switch across workspace dock panes, inspector modes, diagnostics, and backplot views",
        when_run_dock_panes_and_diagnostics,
    );
    reg.when(
        "I asynchronously load valid project, CAD, mesh, and bundle files as well as damaged inputs",
        when_run_async_loader_and_errors,
    );
    reg.when(
        "I interactively hover and pick faces, edges, loops, holes, sketches, tabs, measurements, and transform handles in the 3D viewport",
        when_run_viewport_picking_and_gizmos,
    );
    reg.when(
        "the connected automation agent focuses workspace items, toggles viewport display modes, opens G-code backplot, and sends invalid requests",
        when_run_extended_mcp_controls,
    );
    reg.when(
        "I browse the Welcome screen, filter the Sample Projects Gallery, and open a sample project",
        when_run_welcome_and_sample_gallery,
    );

    reg.then(
        "the menu actions, operation commands, display toggles, project properties, and close guard update cleanly with stable layout",
        then_verify_menus_and_commands,
    );
    reg.then(
        "every dock pane, inspector view, machinability diagnostics table, and backplot view renders cleanly with stable layout",
        then_verify_dock_panes_and_diagnostics,
    );
    reg.then(
        "valid files load into the workspace asynchronously while damaged or missing files report clear errors without crashing",
        then_verify_async_loader_and_errors,
    );
    reg.then(
        "every 3D viewport pick mode, holding-tab placement, measurement readout, and transform handle drag updates the active workspace cleanly",
        then_verify_viewport_picking_and_gizmos,
    );
    reg.then(
        "the automation controls focus every item kind, switch viewport modes, verify backplot G-code, and reject every invalid request cleanly",
        then_verify_extended_mcp_controls,
    );
    reg.then(
        "the Welcome screen and Sample Projects Gallery maintain stable layout and load the chosen sample into the workspace",
        then_verify_welcome_and_sample_gallery,
    );
}

// ── When Steps ───────────────────────────────────────────────────────────────────────────────────

fn when_run_menus_and_commands(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiR4Outcome::MenusAndCommands(cap) = dispatch_r4(world, GuiR4Request::MenusAndCommands)?
    else {
        return Err(StepError::Execution("unexpected GuiR4Outcome".to_string()));
    };
    world.gui_state.shell_panels_r4.menus_commands = Some(cap);
    Ok(())
}

fn when_run_dock_panes_and_diagnostics(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiR4Outcome::DockPanesAndDiagnostics(cap) =
        dispatch_r4(world, GuiR4Request::DockPanesAndDiagnostics)?
    else {
        return Err(StepError::Execution("unexpected GuiR4Outcome".to_string()));
    };
    world.gui_state.shell_panels_r4.dock_panes = Some(cap);
    Ok(())
}

fn when_run_async_loader_and_errors(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiR4Outcome::AsyncLoaderAndErrors(cap) =
        dispatch_r4(world, GuiR4Request::AsyncLoaderAndErrors)?
    else {
        return Err(StepError::Execution("unexpected GuiR4Outcome".to_string()));
    };
    world.gui_state.shell_panels_r4.async_loader = Some(cap);
    Ok(())
}

fn when_run_viewport_picking_and_gizmos(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiR4Outcome::ViewportPickingAndGizmos(cap) =
        dispatch_r4(world, GuiR4Request::ViewportPickingAndGizmos)?
    else {
        return Err(StepError::Execution("unexpected GuiR4Outcome".to_string()));
    };
    world.gui_state.shell_panels_r4.viewport_picking = Some(cap);
    Ok(())
}

fn when_run_extended_mcp_controls(world: &mut BddWorld) -> Result<(), StepError> {
    let session_id = world
        .gui_state
        .mcp_agent_status
        .active_sessions
        .first()
        .map(|s| s.session_id.clone())
        .or_else(|| world.gui_state.mcp_agent_status.active_session_id.clone())
        .ok_or_else(|| StepError::MissingState("connected MCP automation session".to_string()))?;
    let auth_token = world.gui_state.mcp_agent_status.auth_token.clone();
    let GuiR4Outcome::ExtendedMcpControls(cap) = dispatch_r4(
        world,
        GuiR4Request::ExtendedMcpControls {
            session_id,
            auth_token,
        },
    )?
    else {
        return Err(StepError::Execution("unexpected GuiR4Outcome".to_string()));
    };
    world.gui_state.shell_panels_r4.extended_mcp = Some(cap);
    Ok(())
}

fn when_run_welcome_and_sample_gallery(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiR4Outcome::WelcomeAndSampleGallery(cap) =
        dispatch_r4(world, GuiR4Request::WelcomeAndSampleGallery)?
    else {
        return Err(StepError::Execution("unexpected GuiR4Outcome".to_string()));
    };
    world.gui_state.shell_panels_r4.welcome_gallery = Some(cap);
    Ok(())
}

// ── Pure Verifiers (public for negative unit tests) ───────────────────────────────────────

pub fn verify_r4_menus_and_commands(cap: &GuiR4MenusCommandsCapture) -> Result<(), StepError> {
    if cap.menus_opened_count < 8 {
        return Err(StepError::Assertion(format!(
            "expected all 8 top menus opened, got {}",
            cap.menus_opened_count
        )));
    }
    if !cap.setup_added_via_menu || !cap.sketch_added_via_menu || !cap.validation_logged {
        return Err(StepError::Assertion(format!(
            "Setup menu actions failed: setup={} sketch={} validation={}",
            cap.setup_added_via_menu, cap.sketch_added_via_menu, cap.validation_logged
        )));
    }
    if cap.ops_added_via_commands < 15
        || !cap.op_duplicated_and_reordered
        || !cap.op_deleted_and_undone
    {
        return Err(StepError::Assertion(format!(
            "Operation command execution failed: ops_added={} dup_reorder={} del_undo={}",
            cap.ops_added_via_commands, cap.op_duplicated_and_reordered, cap.op_deleted_and_undone
        )));
    }
    if !cap.view_toggles_applied
        || !cap.units_switched_to_inch_and_back
        || !cap.theme_toggled
        || !cap.project_properties_renamed
        || !cap.project_material_updated
        || !cap.unsaved_close_prompt_shown
    {
        return Err(StepError::Assertion(format!(
            "Workspace shell toggles/properties/close guard failed: view={} units={} theme={} rename={} mat={} close_prompt={}",
            cap.view_toggles_applied,
            cap.units_switched_to_inch_and_back,
            cap.theme_toggled,
            cap.project_properties_renamed,
            cap.project_material_updated,
            cap.unsaved_close_prompt_shown
        )));
    }
    let pp = cap.project_props_stability.as_ref().ok_or_else(|| {
        StepError::Assertion("missing Project Properties modal stability report".to_string())
    })?;
    verify_modal_stability_report("Project Properties", pp)?;
    if cap.workspace_frames_audited < 3 || !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "workspace frame audit failed: frames={} glyphs={:?}",
            cap.workspace_frames_audited, cap.exotic_glyph_violations
        )));
    }
    Ok(())
}

pub fn verify_r4_dock_panes_and_diagnostics(cap: &GuiR4DockPanesCapture) -> Result<(), StepError> {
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
        || !cap.backplot_panes_rendered
    {
        return Err(StepError::Assertion(format!(
            "dock pane checks failed: vp_overlays={} diag_tbl={} fix={} logs={} backplot={}",
            cap.viewport_overlays_rendered,
            cap.diagnostics_table_rendered,
            cap.machinability_fix_applied,
            cap.activity_log_has_entries,
            cap.backplot_panes_rendered
        )));
    }
    if cap.workspace_frames_audited < 10
        || !cap.max_height_drift_px.is_finite()
        || cap.max_height_drift_px > 1.0
        || !cap.exotic_glyph_violations.is_empty()
    {
        return Err(StepError::Assertion(format!(
            "workspace dock stability/ASCII failed: frames={} drift={:.2}px glyphs={:?}",
            cap.workspace_frames_audited, cap.max_height_drift_px, cap.exotic_glyph_violations
        )));
    }
    Ok(())
}

pub fn verify_r4_async_loader_and_errors(cap: &GuiR4AsyncLoaderCapture) -> Result<(), StepError> {
    if !cap.step_disk_loaded
        || cap.step_face_count == 0
        || !cap.second_part_added
        || !cap.mesh_bytes_loaded
        || !cap.mesh_unit_reloaded
        || !cap.project_saved_and_reloaded
        || !cap.chipz_bundle_unpacked
        || !cap.step_reloaded_associatively
    {
        return Err(StepError::Assertion(format!(
            "async positive load failure: step={} (faces={}) add_part={} mesh={} mesh_unit={} proj={} chipz={} reload={}",
            cap.step_disk_loaded,
            cap.step_face_count,
            cap.second_part_added,
            cap.mesh_bytes_loaded,
            cap.mesh_unit_reloaded,
            cap.project_saved_and_reloaded,
            cap.chipz_bundle_unpacked,
            cap.step_reloaded_associatively
        )));
    }
    if !cap.missing_file_error_reported
        || !cap.corrupt_mesh_error_reported
        || !cap.malformed_project_error_logged
        || !cap.invalid_builtin_uri_error_reported
    {
        return Err(StepError::Assertion(format!(
            "async negative error banner/log failure: missing={} corrupt_mesh={} bad_proj={} bad_builtin={}",
            cap.missing_file_error_reported,
            cap.corrupt_mesh_error_reported,
            cap.malformed_project_error_logged,
            cap.invalid_builtin_uri_error_reported
        )));
    }
    Ok(())
}

pub fn verify_r4_viewport_picking_and_gizmos(
    cap: &GuiR4ViewportPickingCapture,
) -> Result<(), StepError> {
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

pub fn verify_r4_extended_mcp_controls(cap: &GuiR4ExtendedMcpCapture) -> Result<(), StepError> {
    if cap.focus_kinds_succeeded < 8
        || !cap.visibility_heatmaps_toggled
        || !cap.camera_explicit_eye_and_ortho_ok
        || !cap.select_model_and_part_ok
        || !cap.backplot_opened_and_passed
        || !cap.workspace_restored_to_cam_mode
    {
        return Err(StepError::Assertion(format!(
            "Extended GUI MCP controls failed: focus_kinds={} vis={} cam={} sel_part={} backplot={} restored={}",
            cap.focus_kinds_succeeded,
            cap.visibility_heatmaps_toggled,
            cap.camera_explicit_eye_and_ortho_ok,
            cap.select_model_and_part_ok,
            cap.backplot_opened_and_passed,
            cap.workspace_restored_to_cam_mode
        )));
    }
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

pub fn verify_r4_welcome_and_sample_gallery(
    cap: &GuiR4WelcomeGalleryCapture,
) -> Result<(), StepError> {
    let w_rep = cap.welcome_stability.as_ref().ok_or_else(|| {
        StepError::Assertion("missing Welcome modal stability report".to_string())
    })?;
    verify_modal_stability_report("Welcome Modal", w_rep)?;
    let g_rep = cap.gallery_stability.as_ref().ok_or_else(|| {
        StepError::Assertion("missing Sample Gallery modal stability report".to_string())
    })?;
    verify_modal_stability_report("Sample Projects Gallery", g_rep)?;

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

// ── Then Steps ───────────────────────────────────────────────────────────────────────────────────

fn then_verify_menus_and_commands(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .menus_commands
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.menus_commands".to_string()))?;
    verify_r4_menus_and_commands(cap)
}

fn then_verify_dock_panes_and_diagnostics(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .dock_panes
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.dock_panes".to_string()))?;
    verify_r4_dock_panes_and_diagnostics(cap)
}

fn then_verify_async_loader_and_errors(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .async_loader
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.async_loader".to_string()))?;
    verify_r4_async_loader_and_errors(cap)
}

fn then_verify_viewport_picking_and_gizmos(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .viewport_picking
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.viewport_picking".to_string()))?;
    verify_r4_viewport_picking_and_gizmos(cap)
}

fn then_verify_extended_mcp_controls(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .extended_mcp
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.extended_mcp".to_string()))?;
    verify_r4_extended_mcp_controls(cap)
}

fn then_verify_welcome_and_sample_gallery(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .welcome_gallery
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.welcome_gallery".to_string()))?;
    verify_r4_welcome_and_sample_gallery(cap)
}
