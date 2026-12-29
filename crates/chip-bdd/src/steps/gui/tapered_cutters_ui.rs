//! Phase 49 (`p49-m6`) `@gui` BDD steps for
//! `behavior/gui/tapered_cutter_visuals_and_editors.feature` (3 scenarios).
//!
//! Routes 100% through `world.open_desktop_session(...)` and `world.driver.tapered_cutters_gui_execute(...)`
//! (returns `NotApplicableToDriver` on non-GUI drivers, zero direct GUI state mutations).

use chip_project::ProjectDocument;
use chip_tools::{CutterGeometry, CutterKind, Tool, ToolProfileReport};

use crate::{
    builders::gui_harness::verify_modal_stability_report,
    driver::tapered_cutters_types::{
        P49BackplotOverrideObs, P49ToolLibraryTaperObs, P49VisualProfileParityObs,
        TaperedCuttersGuiOutcome, TaperedCuttersGuiRequest,
    },
    registry::{StepError, StepRegistry},
    template::StepArgs,
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    // ── Tool Library TaperedBallEndmill creation & 10-frame stability ────────────────
    reg.when_template(
        "I create a tapered-ball-nose cutter with taper angle {taper_deg:VarNum} degrees in the Tool Library dialog",
        when_create_tapered_ball_in_tool_library,
    );
    reg.then_template(
        "the Tool Library inspector displays taper angle {taper_deg:VarNum} degrees and a derived upper cutting diameter",
        then_tool_library_displays_taper_and_upper_dia,
    );

    // ── Narrow engraving cutter 2D schematic & 3D mesh <= 0.01 mm parity ─────────────
    reg.when_template(
        "I set the active engraving cutter included angle to {angle_deg:VarNum} degrees in the Tool Library dialog",
        when_set_engraving_angle_in_tool_library,
    );
    reg.then(
        "the 2D cutter schematic matches the configured cutter profile within 0.01 mm",
        then_2d_schematic_matches_profile_within_001mm,
    );
    reg.then(
        "the 3D viewport cutter mesh matches the configured cutter profile within 0.01 mm",
        then_3d_mesh_matches_profile_within_001mm,
    );

    // ── Backplot Inspector tapered-ball override & 10-frame stability ────────────────
    reg.given(
        "an open desktop workspace with a standalone G-code backplot session",
        given_open_desktop_workspace_with_backplot,
    );
    reg.when_template(
        "I set the backplot tool override to tapered-ball-nose at {taper_deg:VarNum} degrees",
        when_set_backplot_tapered_ball_override,
    );
    reg.then_template(
        "the Backplot Inspector displays a tapered-ball-nose tool override at {taper_deg:VarNum} degrees",
        then_backplot_displays_tapered_ball_override,
    );
    reg.then(
        "the Backplot Inspector stays within 1 px drift across 10 frames",
        then_backplot_inspector_stays_within_1px_drift,
    );
}

fn dispatch_p49_gui(
    world: &mut BddWorld,
    req: TaperedCuttersGuiRequest,
) -> Result<TaperedCuttersGuiOutcome, StepError> {
    world.require_gui("dispatch_p49_gui")?;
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
    let out = world.driver.tapered_cutters_gui_execute(app, ctx, req)?;
    world.mark_driver_exercised();
    Ok(out)
}

fn when_create_tapered_ball_in_tool_library(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let taper_deg = args.var_num("taper_deg")?;
    let out = dispatch_p49_gui(
        world,
        TaperedCuttersGuiRequest::CreateTaperedBallInToolLibrary {
            taper_angle_deg: taper_deg,
        },
    )?;
    match out {
        TaperedCuttersGuiOutcome::ToolLibraryTaperedBall(obs) => {
            world.record_observation(
                "gui_tool_lib_max_drift_px",
                format!(
                    "{:.2}x{:.2}",
                    obs.stability.max_width_drift_px, obs.stability.max_height_drift_px
                ),
            );
            world.record_observation(
                "gui_tool_lib_upper_dia_mm",
                format!("{:?}", obs.displayed_upper_diameter_mm),
            );
            world.tapered_cutters.gui_tool_lib_taper = Some(obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected TaperedCuttersGuiOutcome: {other:?}"
        ))),
    }
}

pub fn verify_tool_library_stability(obs: &P49ToolLibraryTaperObs) -> Result<(), StepError> {
    verify_modal_stability_report("Tool Library (Tapered Ball Endmill)", &obs.stability)
}

pub fn verify_tool_library_taper_and_upper_dia(
    obs: &P49ToolLibraryTaperObs,
    expected_taper_deg: f64,
) -> Result<(), StepError> {
    let tool = obs
        .selected_tool
        .as_ref()
        .ok_or_else(|| StepError::Assertion("Tool Library had no selected tool".to_string()))?;
    let actual_taper = match tool.geometry {
        CutterGeometry::TaperedBallEndmill {
            taper_angle_deg, ..
        } => taper_angle_deg,
        ref other => {
            return Err(StepError::Assertion(format!(
                "Tool Library selected tool is {} instead of TaperedBallEndmill",
                other.kind_label()
            )));
        }
    };
    if (actual_taper - expected_taper_deg).abs() > 0.1 {
        return Err(StepError::Assertion(format!(
            "Tool Library tapered ball angle {actual_taper:.3} deg does not match expected {expected_taper_deg:.3} deg"
        )));
    }
    let has_upper_label = obs
        .rendered_texts
        .iter()
        .any(|t| t.contains("Upper Dia (Derived)"));
    let upper_val = obs.displayed_upper_diameter_mm.unwrap_or(0.0);
    if !has_upper_label || !upper_val.is_finite() || upper_val <= tool.geometry.tip_diameter_mm() {
        return Err(StepError::Assertion(format!(
            "Tool Library inspector did not render valid derived upper cutting diameter (has_label={has_upper_label}, upper={upper_val:.4} mm)"
        )));
    }
    Ok(())
}

fn query_gui_tool_profile(
    world: &mut BddWorld,
    tool: &Tool,
) -> Result<ToolProfileReport, StepError> {
    let mut proj = ProjectDocument::new("GUI Tool Profile Audit");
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
        .query_tool_profile(&env, &tool.id.0, &[])?
        .map_err(|e| StepError::Assertion(format!("query_tool_profile failed: {e}")))?;
    world.mark_driver_exercised();
    Ok(prof)
}

fn then_tool_library_displays_taper_and_upper_dia(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let taper_deg = args.var_num("taper_deg")?;
    let (obs, selected_tool) = {
        let obs = world
            .tapered_cutters
            .gui_tool_lib_taper
            .as_ref()
            .ok_or_else(|| StepError::MissingState("p49.gui_tool_lib_taper".to_string()))?;
        (obs.clone(), obs.selected_tool.clone())
    };
    if let Some(tool) = selected_tool.as_ref() {
        let prof = query_gui_tool_profile(world, tool)?;
        world.record_observation(
            "gui_tool_lib.profile_upper_dia_mm",
            format!("{:.4}", prof.upper_diameter_mm),
        );
        if prof.cutter_kind != CutterKind::TaperedBallEndmill
            || prof
                .taper_half_angle_deg
                .is_none_or(|a| (a - taper_deg).abs() > 0.1)
            || prof.upper_diameter_mm <= prof.tip_diameter_mm.unwrap_or(0.0)
        {
            return Err(StepError::Assertion(format!(
                "Tool Library canonical profile mismatch: kind={:?}, taper={:?}, upper={:.4}",
                prof.cutter_kind, prof.taper_half_angle_deg, prof.upper_diameter_mm
            )));
        }
    }
    verify_tool_library_taper_and_upper_dia(&obs, taper_deg)
}

fn when_set_engraving_angle_in_tool_library(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let angle_deg = args.var_num("angle_deg")?;
    let out = dispatch_p49_gui(
        world,
        TaperedCuttersGuiRequest::EditEngravingAngleInToolLibrary {
            included_angle_deg: angle_deg,
        },
    )?;
    match out {
        TaperedCuttersGuiOutcome::VisualProfileParity(obs) => {
            world.record_observation(
                "gui_2d_schematic_max_dev_mm",
                format!("{:.6}", obs.max_schematic_deviation_mm),
            );
            world.record_observation(
                "gui_3d_mesh_max_dev_mm",
                format!("{:.6}", obs.max_mesh_deviation_mm),
            );
            world.tapered_cutters.gui_visual_parity = Some(obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected TaperedCuttersGuiOutcome: {other:?}"
        ))),
    }
}

pub fn verify_2d_schematic_profile_parity(
    obs: &P49VisualProfileParityObs,
) -> Result<(), StepError> {
    if obs.selected_tool.is_none() || obs.schematic_station_count < 2 {
        return Err(StepError::Assertion(format!(
            "2D cutter schematic missing stations (count={})",
            obs.schematic_station_count
        )));
    }
    if !obs.max_schematic_deviation_mm.is_finite() || obs.max_schematic_deviation_mm > 0.01 {
        return Err(StepError::Assertion(format!(
            "2D cutter schematic deviated by {:.5} mm (max allowed 0.01 mm)",
            obs.max_schematic_deviation_mm
        )));
    }
    Ok(())
}

pub fn verify_3d_mesh_profile_parity(obs: &P49VisualProfileParityObs) -> Result<(), StepError> {
    if obs.selected_tool.is_none() || obs.mesh_vertex_count == 0 || obs.mesh_triangle_count == 0 {
        return Err(StepError::Assertion(format!(
            "3D viewport cutter mesh is empty (verts={}, tris={})",
            obs.mesh_vertex_count, obs.mesh_triangle_count
        )));
    }
    if !obs.max_mesh_deviation_mm.is_finite() || obs.max_mesh_deviation_mm > 0.01 {
        return Err(StepError::Assertion(format!(
            "3D viewport cutter mesh deviated by {:.5} mm (max allowed 0.01 mm)",
            obs.max_mesh_deviation_mm
        )));
    }
    Ok(())
}

fn then_2d_schematic_matches_profile_within_001mm(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .tapered_cutters
        .gui_visual_parity
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p49.gui_visual_parity".to_string()))?;
    verify_2d_schematic_profile_parity(obs)
}

fn then_3d_mesh_matches_profile_within_001mm(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .tapered_cutters
        .gui_visual_parity
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p49.gui_visual_parity".to_string()))?;
    verify_3d_mesh_profile_parity(obs)
}

fn given_open_desktop_workspace_with_backplot(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_open_desktop_workspace_with_backplot")?;
    let (ctx, app) = world.open_desktop_session(None)?;
    world.gui_state.app_ctx = Some(ctx);
    world.gui_state.app = Some(app);
    let gcode = "G90 G21 G17\n\
                 T1 M6\n\
                 S12000 M3\n\
                 G0 Z10.0\n\
                 G0 X0.0 Y0.0\n\
                 G1 Z-1.0 F200\n\
                 G1 X20.0 Y0.0 F600\n\
                 G0 Z10.0\n\
                 M5\n\
                 M30\n"
        .to_string();
    let _ = dispatch_p49_gui(
        world,
        TaperedCuttersGuiRequest::OpenStandaloneBackplotSession { gcode_text: gcode },
    )?;
    Ok(())
}

fn when_set_backplot_tapered_ball_override(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let taper_deg = args.var_num("taper_deg")?;
    let out = dispatch_p49_gui(
        world,
        TaperedCuttersGuiRequest::SetBackplotTaperedBallOverride {
            taper_angle_deg: taper_deg,
        },
    )?;
    match out {
        TaperedCuttersGuiOutcome::BackplotOverrideSet(obs) => {
            world.record_observation(
                "gui_backplot_drift_px",
                format!(
                    "{:.2}x{:.2}",
                    obs.max_width_drift_px, obs.max_height_drift_px
                ),
            );
            world.tapered_cutters.gui_backplot_override = Some(obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected TaperedCuttersGuiOutcome: {other:?}"
        ))),
    }
}

pub fn verify_backplot_tapered_ball_override(
    obs: &P49BackplotOverrideObs,
    expected_taper_deg: f64,
) -> Result<(), StepError> {
    let tool = obs
        .override_tool
        .as_ref()
        .or(obs.effective_tool.as_ref())
        .ok_or_else(|| {
            StepError::Assertion(
                "Backplot Inspector has no active tapered-ball override".to_string(),
            )
        })?;
    let actual_taper = match tool.geometry {
        CutterGeometry::TaperedBallEndmill {
            taper_angle_deg, ..
        } => taper_angle_deg,
        ref other => {
            return Err(StepError::Assertion(format!(
                "Backplot Inspector override is {} instead of TaperedBallEndmill",
                other.kind_label()
            )));
        }
    };
    if (actual_taper - expected_taper_deg).abs() > 0.1 {
        return Err(StepError::Assertion(format!(
            "Backplot Inspector tapered-ball override angle {actual_taper:.3} deg does not match expected {expected_taper_deg:.3} deg"
        )));
    }
    let has_taper_label = obs
        .rendered_texts
        .iter()
        .any(|t| t.contains("Taper (deg):") || t.contains("Tapered Ball"));
    if !has_taper_label {
        return Err(StepError::Assertion(
            "Backplot Inspector rendered UI did not display Tapered Ball override controls"
                .to_string(),
        ));
    }
    Ok(())
}

pub fn verify_backplot_inspector_stability(obs: &P49BackplotOverrideObs) -> Result<(), StepError> {
    if obs.frames_checked < 8 {
        return Err(StepError::Assertion(format!(
            "Backplot Inspector stability checked only {} frames (expected >= 8)",
            obs.frames_checked
        )));
    }
    if obs.max_width_drift_px > 1.0 || obs.max_height_drift_px > 1.0 {
        return Err(StepError::Assertion(format!(
            "Backplot Inspector drifted beyond 1 px across {} frames: dw={:.2} px, dh={:.2} px",
            obs.frames_checked, obs.max_width_drift_px, obs.max_height_drift_px
        )));
    }
    if !obs.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "Backplot Inspector rendered forbidden exotic glyphs: {}",
            obs.exotic_glyph_violations.join("; ")
        )));
    }
    Ok(())
}

fn then_backplot_displays_tapered_ball_override(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let taper_deg = args.var_num("taper_deg")?;
    let (obs, tool_opt) = {
        let obs = world
            .tapered_cutters
            .gui_backplot_override
            .as_ref()
            .ok_or_else(|| StepError::MissingState("p49.gui_backplot_override".to_string()))?;
        let t = obs
            .override_tool
            .as_ref()
            .or(obs.effective_tool.as_ref())
            .cloned();
        (obs.clone(), t)
    };
    if let Some(tool) = tool_opt.as_ref() {
        let prof = query_gui_tool_profile(world, tool)?;
        world.record_observation(
            "gui_backplot.profile_taper_deg",
            format!("{:?}", prof.taper_half_angle_deg),
        );
        if prof.cutter_kind != CutterKind::TaperedBallEndmill
            || prof
                .taper_half_angle_deg
                .is_none_or(|a| (a - taper_deg).abs() > 0.1)
        {
            return Err(StepError::Assertion(format!(
                "Backplot override canonical profile mismatch: kind={:?}, taper={:?}",
                prof.cutter_kind, prof.taper_half_angle_deg
            )));
        }
    }
    verify_backplot_tapered_ball_override(&obs, taper_deg)
}

fn then_backplot_inspector_stays_within_1px_drift(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .tapered_cutters
        .gui_backplot_override
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p49.gui_backplot_override".to_string()))?;
    verify_backplot_inspector_stability(obs)
}
