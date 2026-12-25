//! Canonical post-simulation stock caliper & holding-tab / smooth-preview metrology (`chip-sim`).
//!
//! Absorbs and supersedes duplicated ray-probing, tab-verification, rotary U-zone, and smooth-preview
//! logic previously replicated across `chip-cli`, `chip-mcp`, and `chip-bdd`.

use chip_cam::TabMarker3D;
use chip_math::{DVec2, DVec3};
use chip_stock::{
    RotaryUZoneSpec, RotaryUZonesReport, SimMeshOptions, SimStockColorMode, SimStockMesh,
    SimulatedStock, StockCaliperError, StockGrooveSectionReport, StockPointProbeReport,
    StockRayProbeReport, probe_rotary_u_zones, probe_stock_groove_section, probe_stock_point,
    probe_stock_ray,
};
use serde::{Deserialize, Serialize};

use crate::result::SetupSimulationResult;

/// Typed stateless post-simulation caliper probe specification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StockCaliperProbe {
    /// Sample top stock surface, remaining thickness, cut depth, and target deviation at `(X, Y, Z)`.
    Point { point_wcs: [f64; 3] },
    /// Cast a 3D ray through the simulated stock returning all solid spans and air cavities.
    Ray {
        origin_wcs: [f64; 3],
        dir_wcs: [f64; 3],
    },
    /// Verify remaining holding-tab bridge heights vs. adjacent cut kerfs across setup operations.
    VerifyTabs,
    /// Measure cross-section groove top width, bottom width, and depth along an XY line segment.
    GrooveSection {
        start_xy_wcs: [f64; 2],
        end_xy_wcs: [f64; 2],
        z_ref_wcs: f64,
    },
    /// Compare remaining radius and target deviation across axial `[u_min, u_max]` zones on rotary stock.
    RotaryUZones {
        zones: Vec<RotaryUZoneSpec>,
        #[serde(default = "default_rotary_zone_tol_mm")]
        tolerance_mm: f64,
    },
}

fn default_rotary_zone_tol_mm() -> f64 {
    0.05
}

/// Borrowed operation metadata supplying holding-tab markers for [`StockCaliperProbe::VerifyTabs`].
#[derive(Debug, Clone, Copy)]
pub struct TabProbeSource<'a> {
    pub op_id: &'a str,
    pub op_name: &'a str,
    pub tool_radius_mm: f64,
    pub tab_markers_wcs: &'a [TabMarker3D],
}

/// Verification result for a single contour holding tab bridge on simulated stock.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabBridgeCheck {
    pub op_id: String,
    pub op_name: String,
    pub tab_index: usize,
    pub contour_index: usize,
    pub center_wcs: [f64; 3],
    pub kerf_point_xy: [f64; 2],
    pub width_mm: f64,
    pub height_mm: f64,
    pub is_triangular: bool,
    pub expected_min_bridge_z_wcs: f64,
    pub actual_bridge_z_wcs: f64,
    pub adjacent_kerf_z_wcs: f64,
    /// Measured tab bridge height above the adjacent through-cut kerf (`actual_bridge_z - adjacent_kerf_z`).
    pub bridge_height_above_kerf_mm: f64,
    /// Vertical clearance of the adjacent cut kerf above the raw stock bottom (`|adjacent_kerf_z - stock_bottom_z|`).
    pub kerf_bottom_clearance_mm: f64,
    pub intact: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Aggregate holding-tab verification report across a simulated Setup.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabVerificationReport {
    pub total_tabs: usize,
    pub intact_tabs: usize,
    pub failed_tabs: usize,
    pub passed: bool,
    pub min_bridge_height_mm: f64,
    pub max_bridge_height_mm: f64,
    pub mean_bridge_height_mm: f64,
    pub max_kerf_bottom_clearance_mm: f64,
    pub checks: Vec<TabBridgeCheck>,
}

/// Unified typed output of [`probe_simulated_stock`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StockCaliperReport {
    Point(StockPointProbeReport),
    Ray(StockRayProbeReport),
    VerifyTabs(TabVerificationReport),
    GrooveSection(StockGrooveSectionReport),
    RotaryUZones(RotaryUZonesReport),
}

/// Crease-preserving smooth-preview metrology-invariance summary shared by CLI and MCP.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SmoothPreviewReport {
    pub raw_vertex_count: usize,
    pub raw_triangle_count: usize,
    pub raw_non_flat_quad_count: usize,
    pub smoothed_vertex_count: usize,
    pub smoothed_triangle_count: usize,
    pub smoothed_non_flat_quad_count: usize,
    pub volume_before_mm3: f64,
    pub volume_after_mm3: f64,
    pub volume_delta_mm3: f64,
    pub metrology_invariant: bool,
}

/// Executes any [`StockCaliperProbe`] against a completed [`SetupSimulationResult`].
pub fn probe_simulated_stock(
    sim: &SetupSimulationResult,
    probe: &StockCaliperProbe,
    tab_sources: &[TabProbeSource<'_>],
) -> Result<StockCaliperReport, StockCaliperError> {
    match probe {
        StockCaliperProbe::Point { point_wcs } => {
            let rep = probe_stock_point(
                &sim.final_stock,
                sim.target_tridexel_stock.as_ref(),
                DVec3::from_array(*point_wcs),
            )?;
            Ok(StockCaliperReport::Point(rep))
        }
        StockCaliperProbe::Ray {
            origin_wcs,
            dir_wcs,
        } => {
            let rep = probe_stock_ray(
                &sim.final_stock,
                DVec3::from_array(*origin_wcs),
                DVec3::from_array(*dir_wcs),
            )?;
            Ok(StockCaliperReport::Ray(rep))
        }
        StockCaliperProbe::VerifyTabs => Ok(StockCaliperReport::VerifyTabs(
            verify_simulated_stock_tabs(sim, tab_sources),
        )),
        StockCaliperProbe::GrooveSection {
            start_xy_wcs,
            end_xy_wcs,
            z_ref_wcs,
        } => {
            let rep = probe_stock_groove_section(
                &sim.final_stock,
                *start_xy_wcs,
                *end_xy_wcs,
                *z_ref_wcs,
            )?;
            Ok(StockCaliperReport::GrooveSection(rep))
        }
        StockCaliperProbe::RotaryUZones {
            zones,
            tolerance_mm,
        } => {
            let rep = probe_rotary_u_zones(&sim.final_stock, zones, *tolerance_mm)?;
            Ok(StockCaliperReport::RotaryUZones(rep))
        }
    }
}

fn stock_bottom_z_wcs(stock: &SimulatedStock) -> Option<f64> {
    match stock {
        SimulatedStock::Heightfield(hf) => Some(hf.min_bottom_z_mm),
        SimulatedStock::TriDexel(td) => {
            let aabb = td.aabb_wcs();
            aabb.is_valid().then_some(aabb.min.z)
        }
        SimulatedStock::Cylindrical(_) => None,
    }
}

/// Evaluates all contour holding-tab bridges against `sim.final_stock`.
pub fn verify_simulated_stock_tabs(
    sim: &SetupSimulationResult,
    tab_sources: &[TabProbeSource<'_>],
) -> TabVerificationReport {
    let mut checks = Vec::new();
    let mut intact_tabs = 0usize;
    let mut failed_tabs = 0usize;
    let stock_bot = stock_bottom_z_wcs(&sim.final_stock);

    for src in tab_sources {
        if src.tab_markers_wcs.is_empty() {
            continue;
        }
        let tool_radius_mm = src.tool_radius_mm.max(1e-6);
        for (tab_idx, tab) in src.tab_markers_wcs.iter().enumerate() {
            let part_bottom_z = tab.center_wcs.z;
            let min_bridge_z = part_bottom_z + (tab.height_mm * 0.45).max(0.35);
            let center_xy = DVec2::new(tab.center_wcs.x, tab.center_wcs.y);
            let tan = tab.tangent_xy.normalize_or_zero();
            let shift = tan * (tab.width_mm + tool_radius_mm + 2.0);
            let (kerf_pt, away_z) = if tab.is_shared_bridge {
                let away_pos_z = sim
                    .final_stock
                    .sample_stock_z(center_xy.x + shift.x, center_xy.y + shift.y)
                    .unwrap_or(part_bottom_z);
                let away_neg_z = sim
                    .final_stock
                    .sample_stock_z(center_xy.x - shift.x, center_xy.y - shift.y)
                    .unwrap_or(part_bottom_z);
                (center_xy, away_pos_z.min(away_neg_z))
            } else {
                let n_left = DVec2::new(-tan.y, tan.x);
                let n_right = -n_left;
                let kerf_left = center_xy + n_left * tool_radius_mm;
                let kerf_right = center_xy + n_right * tool_radius_mm;
                let away_left_z = sim
                    .final_stock
                    .sample_stock_z(kerf_left.x + shift.x, kerf_left.y + shift.y)
                    .unwrap_or(part_bottom_z);
                let away_right_z = sim
                    .final_stock
                    .sample_stock_z(kerf_right.x + shift.x, kerf_right.y + shift.y)
                    .unwrap_or(part_bottom_z);
                if away_left_z <= away_right_z {
                    (kerf_left, away_left_z)
                } else {
                    (kerf_right, away_right_z)
                }
            };
            let bridge_z = sim
                .final_stock
                .sample_stock_z(kerf_pt.x, kerf_pt.y)
                .unwrap_or(part_bottom_z);
            let bridge_height_above_kerf_mm = (bridge_z - away_z).max(0.0);
            let ref_bot = stock_bot.unwrap_or(part_bottom_z);
            let kerf_bottom_clearance_mm = (away_z - ref_bot).abs();

            let (intact, detail) = if bridge_z < min_bridge_z {
                (
                    false,
                    Some(format!(
                        "kerf Z={bridge_z:.3} mm < min_bridge_z={min_bridge_z:.3} mm (adjacent kerf Z={away_z:.3} mm)"
                    )),
                )
            } else if bridge_z <= away_z + 0.35 {
                (
                    false,
                    Some(format!(
                        "bridge Z={bridge_z:.3} mm is not raised above surrounding cut kerf Z={away_z:.3} mm"
                    )),
                )
            } else {
                (true, None)
            };
            if intact {
                intact_tabs += 1;
            } else {
                failed_tabs += 1;
            }
            checks.push(TabBridgeCheck {
                op_id: src.op_id.to_string(),
                op_name: src.op_name.to_string(),
                tab_index: tab_idx,
                contour_index: tab.contour_index,
                center_wcs: [tab.center_wcs.x, tab.center_wcs.y, tab.center_wcs.z],
                kerf_point_xy: [kerf_pt.x, kerf_pt.y],
                width_mm: tab.width_mm,
                height_mm: tab.height_mm,
                is_triangular: tab.is_triangular,
                expected_min_bridge_z_wcs: min_bridge_z,
                actual_bridge_z_wcs: bridge_z,
                adjacent_kerf_z_wcs: away_z,
                bridge_height_above_kerf_mm,
                kerf_bottom_clearance_mm,
                intact,
                detail,
            });
        }
    }

    let total_tabs = checks.len();
    let (min_h, max_h, mean_h, max_kerf_clr) = if checks.is_empty() {
        (0.0, 0.0, 0.0, 0.0)
    } else {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        let mut sum = 0.0;
        let mut max_c = 0.0_f64;
        for c in &checks {
            lo = lo.min(c.bridge_height_above_kerf_mm);
            hi = hi.max(c.bridge_height_above_kerf_mm);
            sum += c.bridge_height_above_kerf_mm;
            max_c = max_c.max(c.kerf_bottom_clearance_mm);
        }
        (lo, hi, sum / (checks.len() as f64), max_c)
    };

    TabVerificationReport {
        total_tabs,
        intact_tabs,
        failed_tabs,
        passed: failed_tabs == 0,
        min_bridge_height_mm: min_h,
        max_bridge_height_mm: max_h,
        mean_bridge_height_mm: mean_h,
        max_kerf_bottom_clearance_mm: max_kerf_clr,
        checks,
    }
}

fn count_non_flat_quads(mesh: &SimStockMesh) -> usize {
    if mesh.vertices.len() < 4 || !mesh.vertices.len().is_multiple_of(4) {
        return 0;
    }
    let mut non_flat = 0usize;
    for vs in mesh.vertices.as_chunks::<4>().0 {
        let mut max_angle_deg = 0.0_f64;
        for (a, va) in vs.iter().enumerate() {
            let na = DVec3::new(
                f64::from(va.normal[0]),
                f64::from(va.normal[1]),
                f64::from(va.normal[2]),
            );
            for vb in &vs[(a + 1)..] {
                let nb = DVec3::new(
                    f64::from(vb.normal[0]),
                    f64::from(vb.normal[1]),
                    f64::from(vb.normal[2]),
                );
                let ang = na.cross(nb).length().atan2(na.dot(nb)).to_degrees();
                if ang > max_angle_deg {
                    max_angle_deg = ang;
                }
            }
        }
        if max_angle_deg > 0.1 {
            non_flat += 1;
        }
    }
    non_flat
}

/// Evaluates crease-preserving smooth-preview mesh tessellation while verifying exact volume and
/// error-report metrology invariance.
pub fn evaluate_smooth_preview(
    sim: &SetupSimulationResult,
    tolerance_mm: f64,
) -> SmoothPreviewReport {
    let volume_before_mm3 = sim.final_stock.compute_volume_mm3();
    let err_before = sim.error_report.clone();

    let raw_mesh = sim.extract_stock_mesh_with_options(
        &sim.final_stock,
        SimMeshOptions::new(SimStockColorMode::ByOperation, false),
    );
    let smooth_mesh = sim.extract_stock_mesh_with_options(
        &sim.final_stock,
        SimMeshOptions::new(SimStockColorMode::ByOperation, true),
    );

    let volume_after_mm3 = sim.final_stock.compute_volume_mm3();
    let volume_delta_mm3 = (volume_after_mm3 - volume_before_mm3).abs();
    let err_after = sim.compute_error_report_at_tolerance(tolerance_mm);
    let error_identical = match (&err_before, &err_after) {
        (Some(a), Some(b)) => {
            (a.total_error_volume_mm3 - b.total_error_volume_mm3).abs() <= 1e-6
                && (a.rms_error_mm - b.rms_error_mm).abs() <= 1e-6
                && (a.max_gouge_mm - b.max_gouge_mm).abs() <= 1e-6
        }
        (None, None) => true,
        _ => false,
    };

    SmoothPreviewReport {
        raw_vertex_count: raw_mesh.vertices.len(),
        raw_triangle_count: raw_mesh.indices.len() / 3,
        raw_non_flat_quad_count: count_non_flat_quads(&raw_mesh),
        smoothed_vertex_count: smooth_mesh.vertices.len(),
        smoothed_triangle_count: smooth_mesh.indices.len() / 3,
        smoothed_non_flat_quad_count: count_non_flat_quads(&smooth_mesh),
        volume_before_mm3,
        volume_after_mm3,
        volume_delta_mm3,
        metrology_invariant: volume_delta_mm3 <= 1e-9 && error_identical,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_math::{Aabb3, DVec2, DVec3};
    use chip_stock::{
        ActiveSimBackendInfo, HeightfieldStock, SimEngineKind, SimResolution, SimulatedStock,
        StockShapeSpec,
    };

    use super::*;
    use crate::{SimTimingBreakdown, SimulationTimeline};

    #[test]
    fn verify_tabs_detects_intact_tab_bridge_height_and_kerf_clearance() {
        let aabb = Aabb3::new(DVec3::new(0.0, 0.0, -10.0), DVec3::new(60.0, 60.0, 0.0));
        let mut hf = HeightfieldStock::from_stock_spec(
            &StockShapeSpec::Box { aabb_wcs: aabb },
            SimResolution::Fine,
        )
        .unwrap();
        // Cut a 6 mm wide kerf around Y = 30.0 down to Z = -10.0 except a 2.5 mm tall tab bridge
        // centered at (30.0, 30.0) of width 6.0 mm.
        for j in 0..hf.ny {
            let y = hf.origin_wcs.y + (j as f64 + 0.5) * hf.dy_mm;
            if (y - 30.0).abs() > 3.5 {
                continue;
            }
            for i in 0..hf.nx {
                let x = hf.origin_wcs.x + (i as f64 + 0.5) * hf.dx_mm;
                let idx = j * hf.nx + i;
                if (x - 30.0).abs() <= 3.0 {
                    // Tab bridge: Z = -7.5 mm (2.5 mm above bottom -10.0 mm)
                    hf.z_stock[idx] = (-7.5 - hf.origin_wcs.z) as f32;
                } else {
                    // Adjacent through-cut kerf: Z = -10.0 mm
                    hf.z_stock[idx] = (-10.0 - hf.origin_wcs.z) as f32;
                }
            }
        }
        let sim = SetupSimulationResult {
            engine: SimEngineKind::Heightmap,
            resolution: SimResolution::Fine,
            active_backend: ActiveSimBackendInfo::default(),
            timing: SimTimingBreakdown::default(),
            timeline: SimulationTimeline::default(),
            initial_stock_volume_mm3: 36_000.0,
            remaining_stock_volume_mm3: 30_000.0,
            removed_volume_mm3: 6_000.0,
            final_stock: SimulatedStock::Heightfield(hf),
            target_tridexel_stock: None,
            checkpoints: Vec::new(),
            operation_profiles: Vec::new(),
            diagnostics: Vec::new(),
            error_report: None,
            surface_finish_report: None,
            carried_over_from_setup: None,
        };
        let marker = TabMarker3D {
            center_wcs: DVec3::new(30.0, 30.0, -10.0),
            tangent_xy: DVec2::X,
            width_mm: 6.0,
            height_mm: 2.5,
            is_triangular: false,
            contour_index: 0,
            s_norm: 0.5,
            is_shared_bridge: true,
        };
        let src = [TabProbeSource {
            op_id: "op_1",
            op_name: "Contour",
            tool_radius_mm: 3.0,
            tab_markers_wcs: &[marker],
        }];
        let rep = probe_simulated_stock(&sim, &StockCaliperProbe::VerifyTabs, &src).unwrap();
        let StockCaliperReport::VerifyTabs(tv) = rep else {
            panic!("expected VerifyTabs report");
        };
        assert!(tv.passed);
        assert_eq!(tv.intact_tabs, 1);
        assert!((tv.min_bridge_height_mm - 2.5).abs() < 0.15);
        assert!(tv.max_kerf_bottom_clearance_mm < 0.15);
    }
}
