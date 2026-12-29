//! Phase 50 (`p50-m6`) `@gui` BDD steps for:
//! - `behavior/simulation/tool_holder_envelope_parity.feature` (3D mesh + 2D schematic holder/stickout parity)
//! - `behavior/setups/placement_and_rotary_bounds_parity.feature` (mirrored part gizmo/picker + rotary Heights `R_max`)
//!
//! Routes 100% through `world.open_desktop_session(...)` and `world.driver.cross_surface_parity_gui_execute(...)`
//! (returns `NotApplicableToDriver` on non-GUI drivers, zero direct GUI state mutations).

use chip_project::ProjectDocument;
use chip_tools::{Tool, ToolProfileReport};

use crate::{
    builders::gui_harness::verify_modal_stability_report,
    driver::cross_surface_parity_types::{
        CrossSurfaceParityGuiOutcome, CrossSurfaceParityGuiRequest, P50MirroredPartObs,
        P50RotaryHeightsObs, P50ToolHolderVisualObs,
    },
    registry::{StepError, StepRegistry},
    template::StepArgs,
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    // ── Tool Library stickout -> 3D cutter mesh & 2D schematic holder parity ─────────────────────
    reg.when_template(
        "I set the active cutter stickout length to {stickout:VarNum} mm in the Tool Library dialog",
        when_set_stickout_in_tool_library,
    );
    reg.then(
        "the 3D viewport cutter mesh matches the canonical holder and stickout envelope within 0.01 mm",
        then_3d_mesh_matches_canonical_holder_envelope,
    );
    reg.then_template(
        "the 2D cutter schematic renders the holder silhouette at stickout {stickout:VarNum} mm within 0.01 mm",
        then_2d_schematic_renders_holder_at_stickout,
    );

    // ── Mirrored patterned part 3D gizmo pivot & viewport picker bounds parity ───────────────────
    reg.given(
        "an open desktop workspace with a multi-part setup",
        given_open_desktop_workspace_with_multipart_setup,
    );
    reg.given_template(
        "a patterned part instance placed at X offset {offset_x:VarNum} mm",
        given_patterned_part_instance_at_x_offset,
    );
    reg.when(
        "I mirror the patterned part instance across X in the Setup Inspector",
        when_mirror_patterned_part_in_setup_inspector,
    );
    reg.then(
        "the 3D transform gizmo pivot matches the mirrored part bounds center within 0.01 mm",
        then_gizmo_pivot_matches_mirrored_bounds_center,
    );
    reg.then(
        "the mirrored part viewport picker bounds match the canonical posed part bounds within 0.01 mm",
        then_picker_bounds_match_canonical_posed_bounds,
    );

    // ── Rotary Heights tab square-stock circumscribed corner radius + 10-frame stability ─────────
    reg.given_template(
        "a 4th-axis rotary setup with square box stock of width {bar_width:VarNum} mm",
        given_rotary_setup_with_square_box_stock,
    );
    reg.given(
        "a rotary-finishing operation using stock-top outer height",
        given_rotary_finishing_using_stock_top,
    );
    reg.when(
        "I inspect the Heights tab for the active rotary operation",
        when_inspect_heights_tab_for_rotary_op,
    );
    reg.then_template(
        "the Heights tab displays outer radius matching the circumscribed corner radius of {bar_width:VarNum} mm square stock within 0.05 mm",
        then_heights_tab_displays_circumscribed_corner_radius,
    );
    reg.then(
        "the Operation Inspector stays within 1 px drift across 10 frames",
        then_operation_inspector_stays_within_1px_drift,
    );
}

fn dispatch_p50_gui(
    world: &mut BddWorld,
    req: CrossSurfaceParityGuiRequest,
) -> Result<CrossSurfaceParityGuiOutcome, StepError> {
    world.require_gui("dispatch_p50_gui")?;
    let ctx = world
        .gui_state
        .app_ctx
        .as_ref()
        .ok_or_else(|| StepError::MissingState("open desktop workspace ctx".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;
    let out = world
        .driver
        .cross_surface_parity_gui_execute(app, ctx, req)?;
    world.mark_driver_exercised();
    Ok(out)
}

// ── 1. Tool Library Holder & Stickout Visual Parity ──────────────────────────────────────────────

fn when_set_stickout_in_tool_library(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let stickout = args.var_num("stickout")?;
    let out = dispatch_p50_gui(
        world,
        CrossSurfaceParityGuiRequest::EditToolStickoutInToolLibrary {
            stickout_mm: stickout,
        },
    )?;
    match out {
        CrossSurfaceParityGuiOutcome::ToolStickoutParity(obs) => {
            world.record_observation(
                "gui_3d_holder_mesh_max_dev_mm",
                format!("{:.6}", obs.max_3d_holder_mesh_dev_mm),
            );
            world.record_observation(
                "gui_2d_holder_schematic_max_dev_mm",
                format!("{:.6}", obs.max_2d_holder_schematic_dev_mm),
            );
            world.record_observation(
                "gui_2d_holder_stickout_z_mm",
                format!("{:?}", obs.observed_schematic_stickout_z_mm),
            );
            world.cross_surface_parity.gui_tool_holder_parity = Some(*obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected CrossSurfaceParityGuiOutcome: {other:?}"
        ))),
    }
}

/// Verifies Tool Library modal layout stability across 10 frames. Exposed publicly for negative tests.
pub fn verify_tool_library_holder_stability(obs: &P50ToolHolderVisualObs) -> Result<(), StepError> {
    verify_modal_stability_report("Tool Library (Holder Stickout Parity)", &obs.stability)
}

/// Verifies the 3D viewport cutter mesh matches the canonical holder & stickout envelope within 0.01 mm.
/// Exposed publicly for negative unit testing.
pub fn verify_3d_holder_mesh_parity(obs: &P50ToolHolderVisualObs) -> Result<(), StepError> {
    if obs.selected_tool.is_none() || obs.mesh_vertex_count == 0 || obs.mesh_triangle_count == 0 {
        return Err(StepError::Assertion(format!(
            "3D viewport cutter mesh is empty (verts={}, tris={})",
            obs.mesh_vertex_count, obs.mesh_triangle_count
        )));
    }
    if !obs.max_3d_holder_mesh_dev_mm.is_finite() || obs.max_3d_holder_mesh_dev_mm > 0.01 {
        return Err(StepError::Assertion(format!(
            "3D cutter+holder mesh deviated by {:.5} mm (max allowed 0.01 mm)",
            obs.max_3d_holder_mesh_dev_mm
        )));
    }
    Ok(())
}

/// Verifies the 2D cutter schematic renders the holder silhouette starting at `expected_stickout_mm`
/// and matching the canonical profile within `0.01 mm`. Exposed publicly for negative unit testing.
pub fn verify_2d_holder_schematic_parity(
    obs: &P50ToolHolderVisualObs,
    expected_stickout_mm: f64,
) -> Result<(), StepError> {
    if obs.selected_tool.is_none()
        || obs.schematic_station_count < 4
        || obs.schematic_holder_station_count < 2
    {
        return Err(StepError::Assertion(format!(
            "2D cutter schematic missing holder silhouette stations (total={}, holder={})",
            obs.schematic_station_count, obs.schematic_holder_station_count
        )));
    }
    let observed_z = obs.observed_schematic_stickout_z_mm.ok_or_else(|| {
        StepError::Assertion("2D cutter schematic did not report holder stickout Z".to_string())
    })?;
    if !observed_z.is_finite() || (observed_z - expected_stickout_mm).abs() > 0.01 {
        return Err(StepError::Assertion(format!(
            "2D schematic holder stickout Z {observed_z:.4} mm deviates from expected {expected_stickout_mm:.4} mm (> 0.01 mm)"
        )));
    }
    if !obs.max_2d_holder_schematic_dev_mm.is_finite() || obs.max_2d_holder_schematic_dev_mm > 0.01
    {
        return Err(StepError::Assertion(format!(
            "2D schematic holder silhouette deviated by {:.5} mm (max allowed 0.01 mm)",
            obs.max_2d_holder_schematic_dev_mm
        )));
    }
    Ok(())
}

fn query_p50_gui_tool_profile(
    world: &mut BddWorld,
    tool: &Tool,
    probe_dz_mm: &[f64],
) -> Result<ToolProfileReport, StepError> {
    let mut proj = ProjectDocument::new("GUI Holder Profile Audit");
    proj.ensure_tool_embedded(tool);
    let empty_files = std::collections::BTreeMap::new();
    let env = crate::driver::measurement_queries_types::DriverQueryEnv {
        project: Some(&proj),
        cad_doc: None,
        primary_model_bytes: None,
        model_files: &empty_files,
        cad_revision: world.cad_revision,
        toolpath_cache: &world.toolpath_cache,
        sim_results: &[],
        tool_library: None,
        project_dir: None,
        has_simulated_setup: false,
    };
    let prof = world
        .driver
        .query_tool_profile(&env, &tool.id.0, probe_dz_mm)?
        .map_err(|e| StepError::Assertion(format!("query_tool_profile failed: {e}")))?;
    world.mark_driver_exercised();
    Ok(prof)
}

fn then_3d_mesh_matches_canonical_holder_envelope(world: &mut BddWorld) -> Result<(), StepError> {
    let (obs, tool_opt) = {
        let obs = world
            .cross_surface_parity
            .gui_tool_holder_parity
            .as_ref()
            .ok_or_else(|| StepError::MissingState("p50.gui_tool_holder_parity".to_string()))?;
        (obs.clone(), obs.selected_tool.clone())
    };
    if let Some(tool) = tool_opt.as_ref() {
        let prof = query_p50_gui_tool_profile(world, tool, &[])?;
        world.record_observation(
            "gui_3d_holder.profile_steps",
            prof.holder_steps.len().to_string(),
        );
        if prof.holder_steps.len() < 2 {
            return Err(StepError::Assertion(format!(
                "canonical holder profile expected >= 2 steps, got {}",
                prof.holder_steps.len()
            )));
        }
    }
    verify_3d_holder_mesh_parity(&obs)
}

fn then_2d_schematic_renders_holder_at_stickout(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let stickout = args.var_num("stickout")?;
    let (obs, tool_opt) = {
        let obs = world
            .cross_surface_parity
            .gui_tool_holder_parity
            .as_ref()
            .ok_or_else(|| StepError::MissingState("p50.gui_tool_holder_parity".to_string()))?;
        (obs.clone(), obs.selected_tool.clone())
    };
    if let Some(tool) = tool_opt.as_ref() {
        let prof = query_p50_gui_tool_profile(world, tool, &[stickout + 5.0])?;
        world.record_observation(
            "gui_2d_holder.profile_start_z_mm",
            format!("{:.4}", prof.holder_start_z_mm),
        );
        if (prof.holder_start_z_mm - stickout).abs() > 0.01 || prof.holder_steps.len() < 2 {
            return Err(StepError::Assertion(format!(
                "canonical holder profile start Z {:.4} mm != expected stickout {stickout:.4} mm (steps={})",
                prof.holder_start_z_mm,
                prof.holder_steps.len()
            )));
        }
    }
    verify_2d_holder_schematic_parity(&obs, stickout)
}

// ── 2. Mirrored Patterned Part 3D Gizmo Pivot & Picker Bounds Parity ─────────────────────────────

fn given_open_desktop_workspace_with_multipart_setup(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("given_open_desktop_workspace_with_multipart_setup")?;
    let (ctx, app) = world.open_desktop_session(None)?;
    world.gui_state.app_ctx = Some(ctx);
    world.gui_state.app = Some(app);
    Ok(())
}

fn given_patterned_part_instance_at_x_offset(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let offset_x = args.var_num("offset_x")?;
    let _ = dispatch_p50_gui(
        world,
        CrossSurfaceParityGuiRequest::SetupMirroredMultiPartWorkspace {
            offset_x_mm: offset_x,
        },
    )?;
    world.record_observation("patterned_part_offset_x_mm", format!("{offset_x:.3}"));
    Ok(())
}

fn when_mirror_patterned_part_in_setup_inspector(world: &mut BddWorld) -> Result<(), StepError> {
    let out = dispatch_p50_gui(
        world,
        CrossSurfaceParityGuiRequest::MirrorPatternedPartInSetupInspector,
    )?;
    match out {
        CrossSurfaceParityGuiOutcome::MirroredPartBounds(obs) => {
            world.record_observation("mirrored_part_mirror_x", obs.mirror_x_active.to_string());
            world.record_observation(
                "mirrored_gizmo_pivot",
                format!("{:?}", obs.gizmo_pivot_world),
            );
            world.record_observation(
                "mirrored_canonical_center",
                format!("{:?}", obs.canonical_posed_aabb.center()),
            );
            world.cross_surface_parity.gui_mirrored_part = Some(obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected CrossSurfaceParityGuiOutcome: {other:?}"
        ))),
    }
}

/// Verifies the 3D transform gizmo pivot matches the mirrored part's canonical posed AABB center
/// within `0.01 mm`. Exposed publicly for negative unit testing.
pub fn verify_mirrored_gizmo_pivot_parity(obs: &P50MirroredPartObs) -> Result<(), StepError> {
    if !obs.mirror_x_active {
        return Err(StepError::Assertion(
            "patterned part instance is not mirrored across X".to_string(),
        ));
    }
    if !obs.canonical_posed_aabb.is_valid() {
        return Err(StepError::Assertion(
            "canonical posed AABB for mirrored part is invalid/empty".to_string(),
        ));
    }
    let pivot = obs.gizmo_pivot_world.ok_or_else(|| {
        StepError::Assertion("3D transform gizmo pivot is missing for mirrored part".to_string())
    })?;
    let expected = obs.canonical_posed_aabb.center();
    let dist = (pivot - expected).length();
    if !dist.is_finite() || dist > 0.01 {
        return Err(StepError::Assertion(format!(
            "3D transform gizmo pivot {pivot:?} deviates from mirrored part bounds center {expected:?} by {dist:.5} mm (> 0.01 mm)"
        )));
    }
    Ok(())
}

/// Verifies the viewport picker triangle AABB matches the mirrored part's canonical posed AABB
/// within `0.01 mm`. Exposed publicly for negative unit testing.
pub fn verify_mirrored_picker_bounds_parity(obs: &P50MirroredPartObs) -> Result<(), StepError> {
    if !obs.mirror_x_active {
        return Err(StepError::Assertion(
            "patterned part instance is not mirrored across X".to_string(),
        ));
    }
    if !obs.canonical_posed_aabb.is_valid() || !obs.picker_bounds_aabb.is_valid() {
        return Err(StepError::Assertion(
            "canonical or picker AABB is empty for mirrored part".to_string(),
        ));
    }
    let min_err = (obs.picker_bounds_aabb.min - obs.canonical_posed_aabb.min).length();
    let max_err = (obs.picker_bounds_aabb.max - obs.canonical_posed_aabb.max).length();
    if !min_err.is_finite() || !max_err.is_finite() || min_err > 0.01 || max_err > 0.01 {
        return Err(StepError::Assertion(format!(
            "mirrored picker bounds {:?} deviate from canonical posed bounds {:?} (min_err={min_err:.5}, max_err={max_err:.5})",
            obs.picker_bounds_aabb, obs.canonical_posed_aabb
        )));
    }
    Ok(())
}

fn then_gizmo_pivot_matches_mirrored_bounds_center(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .cross_surface_parity
        .gui_mirrored_part
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.gui_mirrored_part".to_string()))?;
    verify_mirrored_gizmo_pivot_parity(obs)
}

fn then_picker_bounds_match_canonical_posed_bounds(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .cross_surface_parity
        .gui_mirrored_part
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.gui_mirrored_part".to_string()))?;
    verify_mirrored_picker_bounds_parity(obs)
}

// ── 3. Rotary Heights Tab Square-Stock Circumscribed Corner Radius + 10-Frame Stability ──────────

fn given_rotary_setup_with_square_box_stock(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let bar_width = args.var_num("bar_width")?;
    world.cross_surface_parity.gui_rotary_bar_width_mm = Some(bar_width);
    world.record_observation("rotary_square_bar_width_mm", format!("{bar_width:.3}"));
    Ok(())
}

fn given_rotary_finishing_using_stock_top(world: &mut BddWorld) -> Result<(), StepError> {
    let bar_width = world
        .cross_surface_parity
        .gui_rotary_bar_width_mm
        .ok_or_else(|| StepError::MissingState("p50.gui_rotary_bar_width_mm".to_string()))?;
    let _ = dispatch_p50_gui(
        world,
        CrossSurfaceParityGuiRequest::SetupRotarySquareBarWorkspace {
            bar_width_mm: bar_width,
        },
    )?;
    Ok(())
}

fn when_inspect_heights_tab_for_rotary_op(world: &mut BddWorld) -> Result<(), StepError> {
    let out = dispatch_p50_gui(world, CrossSurfaceParityGuiRequest::InspectRotaryHeightsTab)?;
    match out {
        CrossSurfaceParityGuiOutcome::RotaryHeightsReadout(obs) => {
            world.record_observation(
                "rotary_heights_r_max_mm",
                format!("{:?}", obs.displayed_r_max_mm),
            );
            world.record_observation(
                "op_inspector_drift_px",
                format!(
                    "{:.2}x{:.2}",
                    obs.max_width_drift_px, obs.max_height_drift_px
                ),
            );
            world.cross_surface_parity.gui_rotary_heights = Some(obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected CrossSurfaceParityGuiOutcome: {other:?}"
        ))),
    }
}

/// Verifies the Heights tab displayed `R_max` matches the circumscribed corner radius
/// `0.5 * bar_width_mm * sqrt(2)` within `0.05 mm`. Exposed publicly for negative unit testing.
pub fn verify_rotary_heights_circumscribed_radius(
    obs: &P50RotaryHeightsObs,
    bar_width_mm: f64,
) -> Result<(), StepError> {
    let actual = obs.displayed_r_max_mm.ok_or_else(|| {
        StepError::Assertion(format!(
            "Heights tab did not render an 'R_max = ...' readout (rendered: {:?})",
            obs.rendered_texts
        ))
    })?;
    let expected = 0.5 * bar_width_mm * std::f64::consts::SQRT_2;
    if !actual.is_finite() || (actual - expected).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "Heights tab displayed R_max = {actual:.4} mm, expected circumscribed corner radius {expected:.4} mm for {bar_width_mm:.3} mm square stock (tol 0.05 mm)"
        )));
    }
    Ok(())
}

/// Verifies the Operation Inspector stayed within `<= 1.0 px` drift across `>= 8` frames with zero
/// exotic glyphs. Exposed publicly for negative unit testing.
pub fn verify_operation_inspector_stability(obs: &P50RotaryHeightsObs) -> Result<(), StepError> {
    if obs.frames_checked < 8 {
        return Err(StepError::Assertion(format!(
            "Operation Inspector stability checked only {} frames (expected >= 8)",
            obs.frames_checked
        )));
    }
    if obs.max_width_drift_px > 1.0 || obs.max_height_drift_px > 1.0 {
        return Err(StepError::Assertion(format!(
            "Operation Inspector drifted beyond 1 px across {} frames: dw={:.2} px, dh={:.2} px",
            obs.frames_checked, obs.max_width_drift_px, obs.max_height_drift_px
        )));
    }
    if !obs.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "Operation Inspector rendered forbidden exotic glyphs: {}",
            obs.exotic_glyph_violations.join("; ")
        )));
    }
    Ok(())
}

fn then_heights_tab_displays_circumscribed_corner_radius(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let bar_width = args.var_num("bar_width")?;
    let obs = world
        .cross_surface_parity
        .gui_rotary_heights
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.gui_rotary_heights".to_string()))?;
    verify_rotary_heights_circumscribed_radius(obs, bar_width)
}

fn then_operation_inspector_stays_within_1px_drift(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .cross_surface_parity
        .gui_rotary_heights
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.gui_rotary_heights".to_string()))?;
    verify_operation_inspector_stability(obs)
}
