//! Driver-neutral request, observation, metrology, and scenario-state DTOs for Phase 52 (`p52-m5`).

use chip_cad::{CadDocument, SurfaceKind};
#[cfg(test)]
use chip_cam::{GeneratedToolpath, MotionRole, SegmentMotion3D};
use chip_gcode::{ParseDiagnosticKind, ParseSeverity};
#[cfg(test)]
use chip_math::DVec2;
use chip_math::{Aabb2, Aabb3, MM_PER_INCH};
use chip_post::{PostOutputFile, PostProfile};

use crate::{
    driver::{BackplotRunObservation, DriverSimResult},
    registry::StepError,
    steps::params::{MeshCamStrategy, VcarveArcDiagnosticKind},
};

/// Single vertical stock ray probe expectation recorded in `Given` and checked against
/// [`DriverSimResult::ray_probes`] across all four drivers (`InProcess`, `CLI`, `GUI`, `MCP`).
#[derive(Debug, Clone)]
pub struct P52ProbeSpec {
    pub label: String,
    pub x_wcs: f64,
    pub y_wcs: f64,
    pub z_start_wcs: f64,
    /// When `Some(z_max)`, simulated top stock at `(x_wcs, y_wcs)` must be `<= z_max` (or fully cleared).
    pub expect_cleared_below_z: Option<f64>,
    /// When `Some(z_min)`, simulated top stock at `(x_wcs, y_wcs)` must hit and remain `>= z_min`.
    pub expect_intact_above_z: Option<f64>,
}

/// Driver-neutral observation of extracted 2.5D features on an imported STL/triangle mesh.
#[derive(Debug, Clone, Default)]
pub struct P52MeshFeatureSummaryObs {
    pub planar_faces: usize,
    pub horizontal_planar_faces: usize,
    pub vertical_planar_faces: usize,
    pub internal_hole_diameters_mm: Vec<f64>,
    pub external_boss_diameters_mm: Vec<f64>,
    pub loop_count: usize,
    pub edge_count: usize,
    pub has_closed_outer_silhouette: bool,
    pub inspector_rendered_text: Option<String>,
}

/// Summarizes extracted 2.5D features directly from a canonical [`CadDocument`].
#[must_use]
pub fn summarize_cad_doc_25d_features(doc: &CadDocument) -> P52MeshFeatureSummaryObs {
    let mut planar_faces = 0usize;
    let mut horizontal_planar_faces = 0usize;
    let mut vertical_planar_faces = 0usize;
    let mut internal_hole_diameters_mm = Vec::new();
    let mut external_boss_diameters_mm = Vec::new();

    for f in &doc.faces {
        match f.surface {
            SurfaceKind::Plane { normal, .. } => {
                planar_faces += 1;
                if normal.z.abs() >= 0.99 {
                    horizontal_planar_faces += 1;
                } else if normal.z.abs() <= 0.01 {
                    vertical_planar_faces += 1;
                }
            }
            SurfaceKind::Cylinder {
                radius_mm,
                is_internal: true,
                ..
            } => internal_hole_diameters_mm.push(radius_mm * 2.0),
            SurfaceKind::Cylinder {
                radius_mm,
                is_internal: false,
                ..
            } => external_boss_diameters_mm.push(radius_mm * 2.0),
            _ => {}
        }
    }

    let has_closed_outer_silhouette = doc.loops.iter().any(|l| l.is_outer) && !doc.edges.is_empty();

    P52MeshFeatureSummaryObs {
        planar_faces,
        horizontal_planar_faces,
        vertical_planar_faces,
        internal_hole_diameters_mm,
        external_boss_diameters_mm,
        loop_count: doc.loops.len(),
        edge_count: doc.edges.len(),
        has_closed_outer_silhouette,
        inspector_rendered_text: None,
    }
}

/// Cross-driver Phase 52 request dispatched through [`crate::driver::BddDriver::mesh_features_vcarve_execute`].
#[derive(Debug, Clone)]
pub enum MeshFeaturesVcarveRequest {
    /// Imports a prismatic STL mesh file into the active project through the active UI surface.
    ImportPrismaticStl {
        file_name: String,
        stl_bytes: Vec<u8>,
    },
    /// Inspects the imported STL model's extracted 2.5D feature summary through the active surface.
    InspectImportedMeshSummary {
        file_name: String,
        stl_bytes: Vec<u8>,
    },
}

/// Cross-driver Phase 52 outcome returned by [`crate::driver::BddDriver::mesh_features_vcarve_execute`].
#[derive(Debug, Clone)]
pub enum MeshFeaturesVcarveOutcome {
    PrismaticStlImported { cad_doc: Box<CadDocument> },
    MeshFeatureSummary(P52MeshFeatureSummaryObs),
}

/// Pure-data scenario-scoped Phase 52 state stored on [`crate::world::BddWorld`] and preserved
/// across [`crate::prefix_cache::PrefixSnapshot`].
#[derive(Debug, Clone, Default)]
pub struct MeshFeaturesVcarveState {
    pub custom_post_profile: Option<PostProfile>,
    pub vcarve_artwork_bounds_wcs: Option<Aabb2>,
    pub vcarve_cutter_radius_mm: Option<f64>,
    pub external_gcode_file: Option<(String, String)>,
    pub external_backplot_obs: Option<BackplotRunObservation>,
    pub vertical_wall_op_id: Option<String>,
    pub vertical_wall_stock_aabb_wcs: Option<Aabb3>,
    pub vertical_wall_tool_radius_mm: Option<f64>,
    pub vertical_wall_probes: Vec<P52ProbeSpec>,
    pub pending_stl_file: Option<(String, Vec<u8>)>,
    pub mesh_feature_summary: Option<P52MeshFeatureSummaryObs>,
    pub mesh_cam_strategy: Option<MeshCamStrategy>,
    pub mesh_cam_op_id: Option<String>,
    pub mesh_cam_probes: Vec<P52ProbeSpec>,
    pub patterned_drill_op_id: Option<String>,
    pub patterned_pitch_x_mm: Option<f64>,
}

// ── Shared Pure-Data Verification Helpers (Reused by `Then` Steps & `p52_negative_tests.rs`) ────

const FIRMWARE_ANGULAR_WRAP_EPS_F32: f32 = 5e-7;

fn strip_gcode_comments(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_paren = false;
    for ch in line.chars() {
        match ch {
            ';' if !in_paren => break,
            '(' => in_paren = true,
            ')' if in_paren => in_paren = false,
            _ if !in_paren => out.push(ch),
            _ => {}
        }
    }
    out
}

/// Audits posted G-code across all emitted files with a faithful GRBL 1.1 + Smoothieware `f32`
/// arc evaluator and verifies zero collapsed/implicit 360-degree full-circle arc moves and zero
/// `f32` wraparound blowups.
pub fn verify_zero_implicit_full_circle_arcs(files: &[PostOutputFile]) -> Result<(), StepError> {
    if files.is_empty() {
        return Err(StepError::Assertion(
            "expected at least one posted G-code file, got 0".to_string(),
        ));
    }
    let mut total_motion_blocks = 0usize;

    for file in files {
        let mut unit_scale_f32 = 1.0_f32;
        let mut ijk_absolute = false;
        let mut motion_mode: Option<&'static str> = None;
        let mut pos_mm = [0.0_f32; 3];
        let mut has_pos = false;

        for (idx, raw) in file.content.lines().enumerate() {
            let line_no = idx + 1;
            let clean = strip_gcode_comments(raw);
            let trimmed = clean.trim();
            if trimmed.is_empty() || trimmed == "%" {
                continue;
            }

            let mut x_w: Option<f32> = None;
            let mut y_w: Option<f32> = None;
            let mut z_w: Option<f32> = None;
            let mut i_w: Option<f32> = None;
            let mut j_w: Option<f32> = None;
            let mut p_w: Option<f32> = None;

            for tok in trimmed.split_whitespace() {
                let mut chars = tok.chars();
                let Some(letter) = chars.next() else {
                    continue;
                };
                let rest = chars.as_str();
                match letter.to_ascii_uppercase() {
                    'G' => match rest {
                        "0" | "00" => motion_mode = Some("G0"),
                        "1" | "01" => motion_mode = Some("G1"),
                        "2" | "02" => motion_mode = Some("G2"),
                        "3" | "03" => motion_mode = Some("G3"),
                        "20" => unit_scale_f32 = MM_PER_INCH as f32,
                        "21" => unit_scale_f32 = 1.0_f32,
                        "90.1" => ijk_absolute = true,
                        "91.1" => ijk_absolute = false,
                        _ => {}
                    },
                    'X' => x_w = rest.parse::<f32>().ok(),
                    'Y' => y_w = rest.parse::<f32>().ok(),
                    'Z' => z_w = rest.parse::<f32>().ok(),
                    'I' => i_w = rest.parse::<f32>().ok(),
                    'J' => j_w = rest.parse::<f32>().ok(),
                    'P' => p_w = rest.parse::<f32>().ok(),
                    _ => {}
                }
            }

            if x_w.is_none() && y_w.is_none() && z_w.is_none() && i_w.is_none() && j_w.is_none() {
                continue;
            }

            let target_mm = [
                x_w.map_or(pos_mm[0], |v| v * unit_scale_f32),
                y_w.map_or(pos_mm[1], |v| v * unit_scale_f32),
                z_w.map_or(pos_mm[2], |v| v * unit_scale_f32),
            ];

            match motion_mode {
                Some("G0") | Some("G1") => {
                    total_motion_blocks += 1;
                    pos_mm = target_mm;
                    has_pos = true;
                }
                Some("G2") | Some("G3") => {
                    total_motion_blocks += 1;
                    if !has_pos {
                        pos_mm = target_mm;
                        has_pos = true;
                        continue;
                    }
                    let is_cw = motion_mode == Some("G2");
                    let dx = target_mm[0] - pos_mm[0];
                    let dy = target_mm[1] - pos_mm[1];
                    let chord = dx.hypot(dy);
                    if chord <= 1e-4_f32 && p_w.is_none() {
                        return Err(StepError::Assertion(format!(
                            "{}:{} collapsed implicit full-circle arc (chord={chord:.6} mm): {trimmed}",
                            file.filename, line_no
                        )));
                    }

                    if i_w.is_some() || j_w.is_some() {
                        let (off_u, off_v) = if ijk_absolute {
                            let cu = i_w.map_or(pos_mm[0], |v| v * unit_scale_f32);
                            let cv = j_w.map_or(pos_mm[1], |v| v * unit_scale_f32);
                            (cu - pos_mm[0], cv - pos_mm[1])
                        } else {
                            (
                                i_w.unwrap_or(0.0) * unit_scale_f32,
                                j_w.unwrap_or(0.0) * unit_scale_f32,
                            )
                        };
                        let r_u = -off_u;
                        let r_v = -off_v;
                        let rt_u = dx - off_u;
                        let rt_v = dy - off_v;

                        let mut grbl_ang = (r_u * rt_v - r_v * rt_u).atan2(r_u * rt_u + r_v * rt_v);
                        if is_cw {
                            if grbl_ang >= -FIRMWARE_ANGULAR_WRAP_EPS_F32 {
                                grbl_ang -= std::f32::consts::TAU;
                            }
                        } else if grbl_ang <= FIRMWARE_ANGULAR_WRAP_EPS_F32 {
                            grbl_ang += std::f32::consts::TAU;
                        }

                        let mut smoothie_ang = rt_v.atan2(rt_u) - r_v.atan2(r_u);
                        if is_cw {
                            if smoothie_ang >= -FIRMWARE_ANGULAR_WRAP_EPS_F32 {
                                smoothie_ang -= std::f32::consts::TAU;
                            }
                            while smoothie_ang < -std::f32::consts::TAU - 1e-5_f32 {
                                smoothie_ang += std::f32::consts::TAU;
                            }
                        } else {
                            if smoothie_ang <= FIRMWARE_ANGULAR_WRAP_EPS_F32 {
                                smoothie_ang += std::f32::consts::TAU;
                            }
                            while smoothie_ang > std::f32::consts::TAU + 1e-5_f32 {
                                smoothie_ang -= std::f32::consts::TAU;
                            }
                        }

                        if grbl_ang.abs() >= std::f32::consts::TAU - 0.02_f32
                            || smoothie_ang.abs() >= std::f32::consts::TAU - 0.02_f32
                        {
                            return Err(StepError::Assertion(format!(
                                "{}:{} implicit 360-degree crop-circle wraparound (grbl={:.2} deg, smoothie={:.2} deg): {trimmed}",
                                file.filename,
                                line_no,
                                grbl_ang.to_degrees(),
                                smoothie_ang.to_degrees()
                            )));
                        }
                    }

                    pos_mm = target_mm;
                }
                _ => {}
            }
        }
    }

    if total_motion_blocks == 0 {
        return Err(StepError::Assertion(
            "posted G-code contained zero motion blocks".to_string(),
        ));
    }
    Ok(())
}

/// Verifies every posted cutting move (`G1`/`G2`/`G3` at `Z < -0.001 mm`, including sampled arc
/// sweeps) stays strictly within `artwork_bounds` inflated by `cutter_radius_mm + 0.5 mm`.
pub fn verify_posted_cutting_moves_within_bounds(
    files: &[PostOutputFile],
    artwork_bounds: Aabb2,
    cutter_radius_mm: f64,
) -> Result<(), StepError> {
    if files.is_empty() {
        return Err(StepError::Assertion(
            "expected posted G-code files for bounds verification, got 0".to_string(),
        ));
    }
    let min_x = artwork_bounds.min.x - cutter_radius_mm - 0.5;
    let max_x = artwork_bounds.max.x + cutter_radius_mm + 0.5;
    let min_y = artwork_bounds.min.y - cutter_radius_mm - 0.5;
    let max_y = artwork_bounds.max.y + cutter_radius_mm + 0.5;
    let mut cutting_moves = 0usize;

    for file in files {
        let mut unit_scale = 1.0_f64;
        let mut ijk_absolute = false;
        let mut motion_mode: Option<&'static str> = None;
        let mut pos_mm = [0.0_f64; 3];
        let mut has_pos = false;

        for (idx, raw) in file.content.lines().enumerate() {
            let line_no = idx + 1;
            let clean = strip_gcode_comments(raw);
            let trimmed = clean.trim();
            if trimmed.is_empty() || trimmed == "%" {
                continue;
            }

            let mut x_w: Option<f64> = None;
            let mut y_w: Option<f64> = None;
            let mut z_w: Option<f64> = None;
            let mut i_w: Option<f64> = None;
            let mut j_w: Option<f64> = None;

            for tok in trimmed.split_whitespace() {
                let mut chars = tok.chars();
                let Some(letter) = chars.next() else {
                    continue;
                };
                let rest = chars.as_str();
                match letter.to_ascii_uppercase() {
                    'G' => match rest {
                        "0" | "00" => motion_mode = Some("G0"),
                        "1" | "01" => motion_mode = Some("G1"),
                        "2" | "02" => motion_mode = Some("G2"),
                        "3" | "03" => motion_mode = Some("G3"),
                        "20" => unit_scale = MM_PER_INCH,
                        "21" => unit_scale = 1.0,
                        "90.1" => ijk_absolute = true,
                        "91.1" => ijk_absolute = false,
                        _ => {}
                    },
                    'X' => x_w = rest.parse::<f64>().ok(),
                    'Y' => y_w = rest.parse::<f64>().ok(),
                    'Z' => z_w = rest.parse::<f64>().ok(),
                    'I' => i_w = rest.parse::<f64>().ok(),
                    'J' => j_w = rest.parse::<f64>().ok(),
                    _ => {}
                }
            }

            if x_w.is_none() && y_w.is_none() && z_w.is_none() && i_w.is_none() && j_w.is_none() {
                continue;
            }

            let target_mm = [
                x_w.map_or(pos_mm[0], |v| v * unit_scale),
                y_w.map_or(pos_mm[1], |v| v * unit_scale),
                z_w.map_or(pos_mm[2], |v| v * unit_scale),
            ];

            let check_pt = |px: f64, py: f64| -> Result<(), StepError> {
                if px < min_x || px > max_x || py < min_y || py > max_y {
                    return Err(StepError::Assertion(format!(
                        "{}:{} cutting move ({px:.3}, {py:.3}) exceeded artwork bounds + cutter radius [{min_x:.2}..{max_x:.2}] x [{min_y:.2}..{max_y:.2}]: {trimmed}",
                        file.filename, line_no
                    )));
                }
                Ok(())
            };

            match motion_mode {
                Some("G0") => {
                    pos_mm = target_mm;
                    has_pos = true;
                }
                Some("G1") => {
                    if has_pos && (target_mm[2] < -1e-3 || pos_mm[2] < -1e-3) {
                        cutting_moves += 1;
                        check_pt(target_mm[0], target_mm[1])?;
                    }
                    pos_mm = target_mm;
                    has_pos = true;
                }
                Some("G2") | Some("G3") => {
                    if has_pos && (target_mm[2] < -1e-3 || pos_mm[2] < -1e-3) {
                        cutting_moves += 1;
                        check_pt(target_mm[0], target_mm[1])?;
                        if i_w.is_some() || j_w.is_some() {
                            let is_cw = motion_mode == Some("G2");
                            let (cx, cy) = if ijk_absolute {
                                (
                                    i_w.map_or(pos_mm[0], |v| v * unit_scale),
                                    j_w.map_or(pos_mm[1], |v| v * unit_scale),
                                )
                            } else {
                                (
                                    pos_mm[0] + i_w.unwrap_or(0.0) * unit_scale,
                                    pos_mm[1] + j_w.unwrap_or(0.0) * unit_scale,
                                )
                            };
                            let r0 = (pos_mm[0] - cx).hypot(pos_mm[1] - cy);
                            let r1 = (target_mm[0] - cx).hypot(target_mm[1] - cy);
                            let a0 = (pos_mm[1] - cy).atan2(pos_mm[0] - cx);
                            let a1 = (target_mm[1] - cy).atan2(target_mm[0] - cx);
                            let mut sweep = if is_cw {
                                let mut d = (a0 - a1).rem_euclid(std::f64::consts::TAU);
                                if d <= 1e-8 {
                                    d = std::f64::consts::TAU;
                                }
                                -d
                            } else {
                                let mut d = (a1 - a0).rem_euclid(std::f64::consts::TAU);
                                if d <= 1e-8 {
                                    d = std::f64::consts::TAU;
                                }
                                d
                            };
                            if !sweep.is_finite() {
                                sweep = 0.0;
                            }
                            for s in 1..12 {
                                let u = f64::from(s) / 12.0;
                                let theta = a0 + sweep * u;
                                let r = r0 + (r1 - r0) * u;
                                check_pt(cx + r * theta.cos(), cy + r * theta.sin())?;
                            }
                        }
                    }
                    pos_mm = target_mm;
                    has_pos = true;
                }
                _ => {}
            }
        }
    }

    if cutting_moves == 0 {
        return Err(StepError::Assertion(
            "expected at least one cutting move in posted G-code, found 0".to_string(),
        ));
    }
    Ok(())
}

/// Verifies standalone G-code backplot reported zero arc-geometry warnings or malformed-arc errors.
pub fn verify_backplot_zero_arc_warnings(obs: &BackplotRunObservation) -> Result<(), StepError> {
    if obs.total_segments == 0 {
        return Err(StepError::Assertion(
            "standalone backplot parsed zero segments".to_string(),
        ));
    }
    let arc_diags: Vec<String> = obs
        .parse_diagnostics
        .iter()
        .filter(|d| {
            d.kind == ParseDiagnosticKind::MalformedArc
                || d.message.contains("arc-radius-mismatch")
                || d.message.contains("arc-wraparound-risk")
                || d.message.contains("implicit-full-circle-arc")
        })
        .map(|d| {
            format!(
                "line {} [{:?}/{:?}]: {}",
                d.line, d.severity, d.kind, d.message
            )
        })
        .collect();
    if !arc_diags.is_empty() {
        return Err(StepError::Assertion(format!(
            "standalone backplot reported {} arc-geometry diagnostic(s): {:?}",
            arc_diags.len(),
            arc_diags
        )));
    }
    Ok(())
}

/// Verifies posted G-code non-comment lines include or omit incremental arc-center mode `G91.1`.
pub fn verify_posted_header_g91_1(
    files: &[PostOutputFile],
    expect_present: bool,
) -> Result<(), StepError> {
    if files.is_empty() {
        return Err(StepError::Assertion(
            "expected posted G-code files for G91.1 verification, got 0".to_string(),
        ));
    }
    let mut non_empty_code_lines = 0usize;
    let mut has_g91_1 = false;
    for file in files {
        for raw in file.content.lines() {
            let clean = strip_gcode_comments(raw).to_ascii_uppercase();
            let trimmed = clean.trim();
            if trimmed.is_empty() || trimmed == "%" {
                continue;
            }
            non_empty_code_lines += 1;
            if trimmed.split_whitespace().any(|t| t == "G91.1") {
                has_g91_1 = true;
            }
        }
    }
    if non_empty_code_lines == 0 {
        return Err(StepError::Assertion(
            "posted G-code contained zero non-comment code lines".to_string(),
        ));
    }
    if expect_present && !has_g91_1 {
        return Err(StepError::Assertion(
            "expected posted G-code header to include incremental arc-center mode code G91.1"
                .to_string(),
        ));
    }
    if !expect_present && has_g91_1 {
        return Err(StepError::Assertion(
            "expected posted G-code header to omit G91.1, but G91.1 was emitted".to_string(),
        ));
    }
    Ok(())
}

/// Verifies standalone G-code backplot reported the expected structured arc-geometry warning tag.
pub fn verify_backplot_reports_arc_warning(
    obs: &BackplotRunObservation,
    diagnostic: VcarveArcDiagnosticKind,
) -> Result<(), StepError> {
    let tag = diagnostic.tag();
    let matched = obs.parse_diagnostics.iter().any(|d| {
        d.severity == ParseSeverity::Warning
            && d.kind == ParseDiagnosticKind::MalformedArc
            && d.message.contains(tag)
    });
    if !matched {
        return Err(StepError::Assertion(format!(
            "expected standalone backplot warning containing '{tag}', got parse diagnostics: {:?}",
            obs.parse_diagnostics
        )));
    }
    Ok(())
}

/// Verifies the first plunge of a vertical-face open pocket enters in free air outside `stock_aabb`.
#[cfg(test)]
pub fn verify_vertical_pocket_free_air_entry(
    tp: &GeneratedToolpath,
    stock_aabb: Aabb3,
    tool_r: f64,
) -> Result<(), StepError> {
    let first_plunge = tp
        .segments_wcs
        .iter()
        .find(|s| {
            matches!(
                s.motion,
                SegmentMotion3D::Linear {
                    role: MotionRole::Plunge,
                    ..
                } | SegmentMotion3D::Arc {
                    role: MotionRole::Plunge,
                    ..
                }
            )
        })
        .ok_or_else(|| {
            StepError::Assertion(
                "vertical-face open pocket toolpath contained zero plunge segments".to_string(),
            )
        })?;
    let px = first_plunge.end_wcs.x;
    let py = first_plunge.end_wcs.y;
    let out_x = px < stock_aabb.min.x - tool_r + 0.15 || px > stock_aabb.max.x + tool_r - 0.15;
    let out_y = py < stock_aabb.min.y - tool_r + 0.15 || py > stock_aabb.max.y + tool_r - 0.15;
    if !out_x && !out_y {
        return Err(StepError::Assertion(format!(
            "vertical-face open pocket first plunge ({px:.2}, {py:.2}) is inside stock X=[{:.2}..{:.2}] Y=[{:.2}..{:.2}] (tool_r={tool_r:.2})",
            stock_aabb.min.x, stock_aabb.max.x, stock_aabb.min.y, stock_aabb.max.y
        )));
    }
    Ok(())
}

/// Verifies every registered vertical stock probe in `probes` against `sim.ray_probes` (uniform
/// across all four BDD drivers).
pub fn verify_simulated_stock_probes(
    sim: &DriverSimResult,
    probes: &[P52ProbeSpec],
) -> Result<(), StepError> {
    if probes.is_empty() {
        return Err(StepError::Assertion(
            "expected at least one vertical stock probe to verify".to_string(),
        ));
    }
    if sim.removed_volume_mm3 <= 1.0 {
        return Err(StepError::Assertion(format!(
            "expected positive simulated material removal, got {:.3} mm^3",
            sim.removed_volume_mm3
        )));
    }
    if sim.ray_probes.len() < probes.len() {
        return Err(StepError::Assertion(format!(
            "expected at least {} ray probe results from driver simulation, got {}",
            probes.len(),
            sim.ray_probes.len()
        )));
    }

    for (spec, res) in probes.iter().zip(sim.ray_probes.iter()) {
        let top_z = if res.hit {
            res.spans
                .iter()
                .map(|sp| sp.entry_wcs[2].max(sp.exit_wcs[2]))
                .reduce(f64::max)
        } else {
            None
        };

        if let Some(max_z) = spec.expect_cleared_below_z
            && let Some(actual_z) = top_z
            && actual_z > max_z
        {
            return Err(StepError::Assertion(format!(
                "stock probe '{}' at ({:.2}, {:.2}) not cleared: top Z={actual_z:.3} mm > max allowed {max_z:.3} mm",
                spec.label, spec.x_wcs, spec.y_wcs
            )));
        }
        if let Some(min_z) = spec.expect_intact_above_z {
            let Some(actual_z) = top_z else {
                return Err(StepError::Assertion(format!(
                    "stock probe '{}' at ({:.2}, {:.2}) expected intact material >= {min_z:.3} mm, but ray missed stock completely",
                    spec.label, spec.x_wcs, spec.y_wcs
                )));
            };
            if actual_z < min_z {
                return Err(StepError::Assertion(format!(
                    "stock probe '{}' at ({:.2}, {:.2}) was gouged/overcut: top Z={actual_z:.3} mm < min intact {min_z:.3} mm",
                    spec.label, spec.x_wcs, spec.y_wcs
                )));
            }
        }
    }
    Ok(())
}

/// Verifies toolpath generation failed specifically with an unsupported pocket face orientation error.
pub fn verify_unsupported_pocket_face_orientation_error(
    errors: &[(String, String)],
) -> Result<(), StepError> {
    if errors.is_empty() {
        return Err(StepError::Assertion(
            "expected toolpath generation to fail with an unsupported-pocket-face-orientation error, but succeeded with zero errors".to_string(),
        ));
    }
    let matched = errors.iter().any(|(_, msg)| {
        let low = msg.to_ascii_lowercase();
        (low.contains("sloped")
            || low.contains("orientation")
            || low.contains("neither horizontal"))
            && (low.contains("pocket") || low.contains("face") || low.contains("vertical"))
    });
    if !matched {
        return Err(StepError::Assertion(format!(
            "expected unsupported-pocket-face-orientation error, got: {errors:?}"
        )));
    }
    Ok(())
}

/// Verifies the inspected STL model feature summary reports at least `min_planes` horizontal planes.
#[cfg(test)]
pub fn verify_mesh_summary_min_horizontal_planes(
    summary: &P52MeshFeatureSummaryObs,
    min_planes: usize,
) -> Result<(), StepError> {
    if summary.horizontal_planar_faces < min_planes {
        return Err(StepError::Assertion(format!(
            "expected at least {min_planes} horizontal planar faces in STL feature summary, got {} (total planar={})",
            summary.horizontal_planar_faces, summary.planar_faces
        )));
    }
    Ok(())
}

/// Verifies the inspected STL model feature summary reports an internal cylindrical hole matching
/// `expected_dia_mm` within `tol_mm`.
#[cfg(test)]
pub fn verify_mesh_summary_internal_hole_dia(
    summary: &P52MeshFeatureSummaryObs,
    expected_dia_mm: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    let matched = summary
        .internal_hole_diameters_mm
        .iter()
        .any(|&d| (d - expected_dia_mm).abs() <= tol_mm);
    if !matched {
        return Err(StepError::Assertion(format!(
            "expected internal cylindrical hole diameter {expected_dia_mm:.3} mm +/- {tol_mm:.3} mm, got {:?}",
            summary.internal_hole_diameters_mm
        )));
    }
    Ok(())
}

/// Verifies the inspected STL model feature summary reports an external cylindrical boss matching
/// `expected_dia_mm` within `tol_mm`.
pub fn verify_mesh_summary_external_boss_dia(
    summary: &P52MeshFeatureSummaryObs,
    expected_dia_mm: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    let matched = summary
        .external_boss_diameters_mm
        .iter()
        .any(|&d| (d - expected_dia_mm).abs() <= tol_mm);
    if !matched {
        return Err(StepError::Assertion(format!(
            "expected external cylindrical boss diameter {expected_dia_mm:.3} mm +/- {tol_mm:.3} mm, got {:?}",
            summary.external_boss_diameters_mm
        )));
    }
    Ok(())
}

/// Verifies the inspected STL model feature summary reports a closed outer silhouette with selectable edges.
pub fn verify_mesh_summary_closed_outer_silhouette(
    summary: &P52MeshFeatureSummaryObs,
) -> Result<(), StepError> {
    if !summary.has_closed_outer_silhouette || summary.loop_count == 0 || summary.edge_count == 0 {
        return Err(StepError::Assertion(format!(
            "expected closed outer silhouette with selectable edges, got has_closed_outer_silhouette={}, loop_count={}, edge_count={}",
            summary.has_closed_outer_silhouette, summary.loop_count, summary.edge_count
        )));
    }
    Ok(())
}

/// Verifies the STL 2.5D CAM operation produced a non-empty cutting toolpath.
#[cfg(test)]
pub fn verify_stl_operation_non_empty_cutting_toolpath(
    tp: &GeneratedToolpath,
    strategy: MeshCamStrategy,
) -> Result<(), StepError> {
    let cutting_segs = tp
        .segments_wcs
        .iter()
        .filter(|s| !matches!(s.motion, SegmentMotion3D::Rapid))
        .count();
    if cutting_segs == 0 || tp.stats.cutting_distance_mm <= 1e-3 {
        return Err(StepError::Assertion(format!(
            "expected non-empty cutting toolpath for STL {strategy:?} operation, got {cutting_segs} non-rapid segs ({:.4} mm)",
            tp.stats.cutting_distance_mm
        )));
    }
    Ok(())
}

/// Verifies a patterned drill-bore toolpath drills matching holes across 2 patterned instances
/// separated by `expected_pitch_x_mm` along X within `tol_mm`.
#[cfg(test)]
pub fn verify_patterned_drill_hole_spacing(
    tp: &GeneratedToolpath,
    expected_pitch_x_mm: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    let mut centers: Vec<DVec2> = Vec::new();
    for seg in &tp.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Plunge | MotionRole::Cut,
                ..
            }
        ) && seg.end_wcs.z < 12.0
        {
            let xy = DVec2::new(seg.end_wcs.x, seg.end_wcs.y);
            if !centers.iter().any(|c| c.distance(xy) < 0.1) {
                centers.push(xy);
            }
        }
    }
    centers.sort_by(|a, b| a.x.total_cmp(&b.x).then_with(|| a.y.total_cmp(&b.y)));

    if centers.len() < 2 {
        return Err(StepError::Assertion(format!(
            "expected drilled holes on both patterned STL instances (>= 2 distinct centers), got {centers:?}"
        )));
    }

    // Group by matching Y coordinate and verify every hole on instance 0 has a matching hole on
    // instance 1 shifted by `expected_pitch_x_mm` along X.
    let mut matched_pairs = 0usize;
    let mut used = vec![false; centers.len()];
    for i in 0..centers.len() {
        if used[i] {
            continue;
        }
        let c0 = centers[i];
        let partner = (i + 1..centers.len()).find(|&j| {
            !used[j]
                && ((centers[j].x - c0.x) - expected_pitch_x_mm).abs() <= tol_mm
                && (centers[j].y - c0.y).abs() <= tol_mm
        });
        let Some(j) = partner else {
            return Err(StepError::Assertion(format!(
                "drilled hole at ({:.3}, {:.3}) lacks patterned partner shifted by X={expected_pitch_x_mm:.3} +/- {tol_mm:.3} mm (all centers: {centers:?})",
                c0.x, c0.y
            )));
        };
        used[i] = true;
        used[j] = true;
        matched_pairs += 1;
    }

    if matched_pairs == 0 {
        return Err(StepError::Assertion(format!(
            "expected at least one matched pair of patterned drilled holes spaced {expected_pitch_x_mm:.3} mm along X, got {centers:?}"
        )));
    }
    Ok(())
}
