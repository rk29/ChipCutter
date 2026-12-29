//! Driver-neutral request, observation, metrology, and scenario-state DTOs for Phase 49 (`p49-m6`).

#[cfg(test)]
use chip_cam::{GeneratedToolpath, SegmentMotion3D};
use chip_gui::SimToolMesh;
#[cfg(test)]
use chip_math::DVec2;
use chip_tools::{
    AnalyticCutterEnvelope, CutterGeometry, FusionImportReport, ProfileStation, ProfileZone, Tool,
    ToolAssemblyEnvelope,
};

use crate::{
    builders::gui_harness::ModalStabilityReport,
    driver::{BackplotRunObservation, DriverSimResult},
    steps::params::TaperedGrooveCutter,
};

/// Result of attempting to add an invalid tapered ball-nose cutter through a [`crate::driver::BddDriver`].
#[derive(Debug, Clone, PartialEq)]
pub struct P49ToolRejectOutcome {
    pub rejected: bool,
    pub error_message: String,
    pub tool_count_unchanged: bool,
}

/// Unified cross-driver request dispatched through [`crate::driver::BddDriver::tapered_cutters_execute`].
#[derive(Debug, Clone)]
pub enum TaperedCuttersRequest {
    AddTaperedBallTool {
        tip_diameter_mm: f64,
        taper_angle_deg: f64,
        flute_length_mm: f64,
        shank_diameter_mm: f64,
        overall_length_mm: f64,
    },
    AttemptInvalidTaperedBallTool {
        tip_diameter_mm: f64,
        taper_angle_deg: f64,
        flute_length_mm: f64,
        shank_diameter_mm: f64,
        overall_length_mm: f64,
    },
    InspectMachinePreferredTools {
        machine_id: String,
    },
}

/// Unified cross-driver outcome returned by [`crate::driver::BddDriver::tapered_cutters_execute`].
#[derive(Debug, Clone)]
pub enum TaperedCuttersOutcome {
    ToolAdded(Tool),
    ToolRejected(P49ToolRejectOutcome),
    PreferredTools(Vec<Tool>),
}

/// `@gui`-only request dispatched through [`crate::driver::BddDriver::tapered_cutters_gui_execute`].
#[derive(Debug, Clone)]
pub enum TaperedCuttersGuiRequest {
    CreateTaperedBallInToolLibrary { taper_angle_deg: f64 },
    EditEngravingAngleInToolLibrary { included_angle_deg: f64 },
    OpenStandaloneBackplotSession { gcode_text: String },
    SetBackplotTaperedBallOverride { taper_angle_deg: f64 },
}

/// Observation of creating a tapered ball-nose cutter in the Tool Library dialog.
#[derive(Debug, Clone)]
pub struct P49ToolLibraryTaperObs {
    pub stability: ModalStabilityReport,
    pub selected_tool: Option<Tool>,
    pub rendered_texts: Vec<String>,
    pub displayed_upper_diameter_mm: Option<f64>,
}

/// Observation of 2D schematic and 3D viewport cutter mesh parity against the canonical profile.
#[derive(Debug, Clone)]
pub struct P49VisualProfileParityObs {
    pub selected_tool: Option<Tool>,
    pub schematic_station_count: usize,
    pub max_schematic_deviation_mm: f64,
    pub mesh_vertex_count: usize,
    pub mesh_triangle_count: usize,
    pub max_mesh_deviation_mm: f64,
}

/// Observation of setting a tapered ball-nose override in the Backplot Inspector.
#[derive(Debug, Clone)]
pub struct P49BackplotOverrideObs {
    pub frames_checked: usize,
    pub max_height_drift_px: f32,
    pub max_width_drift_px: f32,
    pub exotic_glyph_violations: Vec<String>,
    pub override_tool: Option<Tool>,
    pub effective_tool: Option<Tool>,
    pub rendered_texts: Vec<String>,
}

/// `@gui`-only outcome returned by [`crate::driver::BddDriver::tapered_cutters_gui_execute`].
#[derive(Debug, Clone)]
pub enum TaperedCuttersGuiOutcome {
    ToolLibraryTaperedBall(P49ToolLibraryTaperObs),
    VisualProfileParity(P49VisualProfileParityObs),
    BackplotSessionOpened,
    BackplotOverrideSet(P49BackplotOverrideObs),
}

/// Scenario-scoped Phase 49 observation state stored on [`crate::world::BddWorld`].
#[derive(Debug, Clone, Default)]
pub struct TaperedCuttersState {
    pub added_tool: Option<Tool>,
    pub tool_reject: Option<P49ToolRejectOutcome>,
    pub fusion_json_bytes: Option<Vec<u8>>,
    pub fusion_import_report: Option<FusionImportReport>,
    pub active_machine_id: Option<String>,
    pub preferred_tools: Option<Vec<Tool>>,
    pub steep_wall_taper_deg: Option<f64>,
    pub groove_cutter: Option<TaperedGrooveCutter>,
    pub groove_cut_depth_mm: Option<f64>,
    pub groove_stock_top_z_mm: Option<f64>,
    pub groove_slot_x_mid_mm: Option<f64>,
    pub groove_slot_y_center_mm: Option<f64>,
    pub groove_probe_ys_mm: Vec<f64>,
    pub groove_cpu_sim: Option<DriverSimResult>,
    pub groove_gpu_sim: Option<DriverSimResult>,
    pub groove_cpu_measured_width_mm: Option<f64>,
    pub groove_gpu_measured_width_mm: Option<f64>,
    pub backplot_gcode_text: Option<String>,
    pub backplot_obs: Option<BackplotRunObservation>,
    pub rotary_cpu_sim: Option<DriverSimResult>,
    pub rotary_gpu_sim: Option<DriverSimResult>,
    pub gui_tool_lib_taper: Option<P49ToolLibraryTaperObs>,
    pub gui_visual_parity: Option<P49VisualProfileParityObs>,
    pub gui_backplot_override: Option<P49BackplotOverrideObs>,
}

/// Computes the maximum radial deviation (`mm`) between 2D schematic stations and the canonical
/// [`AnalyticCutterEnvelope`] cutting/neck/shank radii for `tool`.
#[must_use]
pub fn measure_2d_schematic_max_deviation_mm(tool: &Tool, stations: &[ProfileStation]) -> f64 {
    if stations.len() < 2 {
        return f64::INFINITY;
    }
    let asm = ToolAssemblyEnvelope::from_tool(tool);
    let env = asm.envelope;
    let mut max_err = 0.0_f64;
    for st in stations {
        if !st.r_mm.is_finite() || !st.z_mm.is_finite() {
            return f64::INFINITY;
        }
        let expected_r = match st.zone {
            ProfileZone::Cutting => {
                if st.z_mm <= 1e-6 && st.r_mm <= 1e-6 {
                    0.0
                } else {
                    env.cutting_radius_at_dz(st.z_mm)
                        .unwrap_or(env.shank_radius_mm())
                }
            }
            ProfileZone::Neck => env.neck_radius_mm(),
            ProfileZone::Shank => {
                if st.r_mm <= 1e-6 {
                    0.0
                } else if (st.z_mm - env.flute_length_mm()).abs() <= 1e-5 {
                    // Shoulder transition start at z = flute_length_mm connects seamlessly to the
                    // top of the cutting profile before tapering out to shank_radius_mm.
                    env.cutting_radius_at_dz(st.z_mm)
                        .unwrap_or(env.shank_radius_mm())
                } else {
                    env.shank_radius_mm()
                }
            }
            ProfileZone::Holder => {
                if st.r_mm <= 1e-6 {
                    0.0
                } else if (st.z_mm - asm.holder.stickout_length_mm).abs() <= 1e-5
                    && (st.r_mm - asm.holder.nut_radius_mm).abs() > 1e-5
                {
                    // Flat collet step start at z = stickout_length_mm connects seamlessly to shank/cutter top.
                    env.assembly_radius_at_dz(st.z_mm)
                        .unwrap_or(env.shank_radius_mm())
                } else {
                    asm.holder_radius_at_dz(st.z_mm)
                }
            }
        };
        max_err = max_err.max((st.r_mm - expected_r).abs());
    }
    max_err
}

/// Computes the maximum radial deviation (`mm`) between 3D viewport cutter mesh vertices (within
/// the cutting zone `z in [0, flute_length_mm]`) and the canonical [`AnalyticCutterEnvelope`].
#[must_use]
pub fn measure_3d_mesh_max_deviation_mm(tool: &Tool, mesh: &SimToolMesh) -> f64 {
    if mesh.vertices.is_empty() || mesh.indices.is_empty() {
        return f64::INFINITY;
    }
    let env = AnalyticCutterEnvelope::from_geometry(&tool.geometry);
    let flute_len = env.flute_length_mm();
    let mut max_err = 0.0_f64;
    let mut checked_cutting = 0usize;
    for v in &mesh.vertices {
        let pos = v.pos_mm;
        let x = f64::from(pos[0]);
        let y = f64::from(pos[1]);
        let z = f64::from(pos[2]);
        if !x.is_finite() || !y.is_finite() || !z.is_finite() {
            return f64::INFINITY;
        }
        let r = x.hypot(y);
        // Check every non-centerline vertex along the cutting cone/flutes (excluding the closed
        // tip/top disk centers at r == 0).
        if r > 1e-4 && z >= -1e-4 && z <= flute_len - 1e-3 {
            let expected_r = env
                .cutting_radius_at_dz(z.max(0.0))
                .unwrap_or(env.shank_radius_mm());
            max_err = max_err.max((r - expected_r).abs());
            checked_cutting += 1;
        }
    }
    if checked_cutting == 0 {
        f64::INFINITY
    } else {
        max_err
    }
}

/// Computes the maximum upper-cone or tip radial gouge (`mm`) of `tp` against the vertical side
/// walls of a rectangular boss `[boss_min_xy, boss_max_xy] × [deck_z, boss_top_z]` using the
/// canonical [`AnalyticCutterEnvelope`] of `tool`.
#[cfg(test)]
#[must_use]
pub fn compute_tapered_boss_wall_max_gouge_mm(
    tp: &GeneratedToolpath,
    tool: &Tool,
    boss_min_xy: DVec2,
    boss_max_xy: DVec2,
    deck_z_mm: f64,
    boss_top_z_mm: f64,
) -> f64 {
    let env = AnalyticCutterEnvelope::from_geometry(&tool.geometry);
    let mut max_gouge = 0.0_f64;
    let z_samples = 8usize;

    for seg in &tp.segments_wcs {
        if matches!(seg.motion, SegmentMotion3D::Rapid) {
            continue;
        }
        let (p0, p1) = (seg.start_wcs, seg.end_wcs);
        for step in 0..=2 {
            let t = (step as f64) * 0.5;
            let p = p0.lerp(p1, t);
            // Skip points strictly above the boss top surface.
            if p.z >= boss_top_z_mm - 1e-4 {
                continue;
            }
            // Compute XY signed distance to the boss rectangle (positive outside, <= 0 inside).
            let dx = (boss_min_xy.x - p.x).max(0.0).max(p.x - boss_max_xy.x);
            let dy = (boss_min_xy.y - p.y).max(0.0).max(p.y - boss_max_xy.y);
            let dist_xy = dx.hypot(dy);
            let inside_xy = p.x > boss_min_xy.x
                && p.x < boss_max_xy.x
                && p.y > boss_min_xy.y
                && p.y < boss_max_xy.y;

            if inside_xy {
                // Cutter center is directly over the boss interior below boss_top_z -> vertical gouge.
                max_gouge = max_gouge.max(boss_top_z_mm - p.z);
                continue;
            }

            // Sample cutter axial height from the deck (or tip Z) up to boss_top_z.
            let z_lo = p.z.max(deck_z_mm);
            let z_hi = boss_top_z_mm.min(p.z + env.flute_length_mm());
            if z_hi <= z_lo + 1e-6 {
                continue;
            }
            for k in 0..=z_samples {
                let z_wall = z_lo + (z_hi - z_lo) * (k as f64) / (z_samples as f64);
                let dz = (z_wall - p.z).max(0.0);
                let r_cut = env.cutting_radius_at_dz(dz).unwrap_or(0.0);
                let penetration = r_cut - dist_xy;
                if penetration > max_gouge {
                    max_gouge = penetration;
                }
            }
        }
    }
    max_gouge
}

/// Computes the exact theoretical groove top width (`mm`) for a `TaperedGrooveCutter` at `depth_mm`.
#[must_use]
pub fn theoretical_groove_top_width_mm(cutter: TaperedGrooveCutter, depth_mm: f64) -> f64 {
    let tool = build_groove_metrology_tool(cutter);
    let env = AnalyticCutterEnvelope::from_geometry(&tool.geometry);
    2.0 * env.cutting_radius_at_dz(depth_mm).unwrap_or(0.0)
}

/// Builds the canonical physical cutter used in the Phase 49 groove-width metrology scenarios.
#[must_use]
pub fn build_groove_metrology_tool(cutter: TaperedGrooveCutter) -> Tool {
    match cutter {
        TaperedGrooveCutter::NarrowVBit => Tool {
            id: chip_tools::ToolId("p49_narrow_v20".to_string()),
            tool_number: 27,
            length_offset_number: 27,
            diameter_offset_number: 27,
            name: "20 deg 0.1mm Tip V-Engraving Bit".to_string(),
            vendor: None,
            product_id: None,
            native_unit: chip_math::DisplayUnit::Millimeter,
            spindle_direction: chip_tools::SpindleDirection::Cw,
            default_coolant: chip_tools::CoolantMode::AirBlast,
            stickout_length_mm: 24.0,
            geometry: CutterGeometry::ChamferMill {
                diameter_mm: 3.175,
                tip_diameter_mm: 0.1,
                included_angle_deg: 20.0,
                flute_length_mm: 12.0,
                overall_length_mm: 40.0,
                shank_diameter_mm: 3.175,
                flutes: 2,
            },
            presets: vec![],
        },
        TaperedGrooveCutter::TaperedBallNose => Tool {
            id: chip_tools::ToolId("p49_tapered_ball_5deg".to_string()),
            tool_number: 28,
            length_offset_number: 28,
            diameter_offset_number: 28,
            name: "5 deg R0.5mm Tapered Ball Nose".to_string(),
            vendor: None,
            product_id: None,
            native_unit: chip_math::DisplayUnit::Millimeter,
            spindle_direction: chip_tools::SpindleDirection::Cw,
            default_coolant: chip_tools::CoolantMode::AirBlast,
            stickout_length_mm: 26.0,
            geometry: CutterGeometry::TaperedBallEndmill {
                tip_diameter_mm: 1.0,
                taper_angle_deg: 5.0,
                flute_length_mm: 15.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 3.175,
                flutes: 2,
            },
            presets: vec![],
        },
    }
}
