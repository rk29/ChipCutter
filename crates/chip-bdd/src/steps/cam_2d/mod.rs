//! Rule 3 BDD steps for Tool Library, Fusion 360 Import, Cutter Validation, 2.5D Operations
//! (Facing, Pocket, Contour Tabs & Rest, Drilling/Helical Boring, Thread Milling,
//! Chamfer/Engraving), and Two-Stage V-Carve Clearing & V-Inlay Male Plugs.

mod chamfer_and_vcarve;
mod drilling_and_thread;
mod facing_and_pocket;
mod state;
mod tools_and_fusion;

#[cfg(test)]
mod tests;

use chip_math::DisplayUnit;
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId,
};

use crate::{
    registry::{StepError, StepRegistry},
    steps::common::generate_project_for_world,
    world::BddWorld,
};

#[cfg(test)]
pub use chamfer_and_vcarve::{
    EdgeChamferExpectation, verify_curve_trace_strokes,
    verify_edge_chamfer_kinematics_and_floor_clearance, verify_inlay_mirrored_plug_preservation,
};
#[cfg(test)]
pub use drilling_and_thread::{
    verify_drill_cycles_and_tip_breakthrough, verify_helical_bore_inner_arc_feed,
    verify_thread_mill_helical_entry_exit_and_pitch,
};
#[cfg(test)]
pub use facing_and_pocket::{
    verify_enclosed_pocket_helical_entry, verify_facing_bounds_and_z,
    verify_rectangular_tab_vertical_retracts, verify_rest_cuts_restricted_to_corners,
};
pub use state::Cam2dState;
#[cfg(test)]
pub use tools_and_fusion::{
    verify_coupled_feeds_and_speeds, verify_fusion_traversal_rejected,
    verify_invalid_cutter_diagnostics, verify_radial_chip_thinning_hint,
};

pub fn register(reg: &mut StepRegistry) {
    // Shared canonical When steps (Rule 4)
    reg.when("I validate the project", when_validate_project);
    reg.when(
        "I attempt to generate toolpaths for the setup",
        when_attempt_generate_toolpaths_for_setup,
    );

    tools_and_fusion::register(reg);
    facing_and_pocket::register(reg);
    drilling_and_thread::register(reg);
    chamfer_and_vcarve::register(reg);
}

// ── Shared `cam_2d`-local helpers & canonical When steps ─────────────────────────────────────────

pub(super) fn make_thread_mill_tool(
    id: &str,
    tool_number: u32,
    diameter_mm: f64,
    pitch_mm: f64,
    teeth_count: u32,
) -> Tool {
    let flute_len = (pitch_mm * f64::from(teeth_count.max(1))).max(0.8);
    let neck_len = (flute_len + 14.0).max(20.0);
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("Ø{diameter_mm:.2}mm P{pitch_mm:.2} Thread Mill"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm: neck_len + 8.0,
        geometry: CutterGeometry::ThreadMill {
            diameter_mm,
            neck_diameter_mm: diameter_mm * 0.65,
            neck_length_mm: neck_len,
            pitch_mm,
            teeth_count,
            thread_angle_deg: 60.0,
            flute_length_mm: flute_len,
            overall_length_mm: neck_len + 25.0,
            shank_diameter_mm: diameter_mm.max(6.0),
            flutes: 3,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al_thread",
            name: "Aluminum Thread Mill",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 3,
            surface_speed_m_min: 140.0,
            chipload_mm_tooth: 0.02,
            default_stepdown_mm: pitch_mm,
            default_stepover_mm: 0.5,
            coolant_override: Some(CoolantMode::Flood),
        })],
    }
}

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
    let outcome = generate_project_for_world(world, None, None)?;
    world.cam_2d.last_gen_errors = outcome.errors;
    Ok(())
}
