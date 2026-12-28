//! Toolpath Geometry, Kinematics & Clearance Inspector (`chip-cam`, Part A4 + Tool B2).
//!
//! Computes canonical [`ToolpathSummaryReport`] and [`ToolpathInspectionReport`] from any
//! [`GeneratedToolpath`], [`Operation`], [`ResolvedSetup`], optional [`Tool`], and optional
//! resolved fixtures / keep-out footprints.

use std::f64::consts::TAU;

use chip_cad::CadDocument;
use chip_math::{Aabb3, DVec2, DVec3, DisplayUnit};
use chip_sketch::SketchLayer;
use chip_tools::{Tool, ToolAssemblyEnvelope};
use serde::{Deserialize, Serialize};

use crate::{
    avoid_regions::{AvoidRegionInput, resolve_avoid_region_2d},
    cl_data::{ArcDir, ArcPlane, ClEvent, CutterCompMode, DrillCycleKind, MotionRole},
    operation::{Operation, OperationKind},
    params::{HoleMachiningMode, SharedAvoidRegion, StrategyParams},
    setup::ResolvedSetup,
    toolpath::{GeneratedToolpath, SegmentMotion3D, TabMarker3D, ToolpathSegment3D},
    workholding::ResolvedFixtureSolid,
};

/// Entry move classification detected in a generated toolpath.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DetectedEntryMode {
    HelicalRamp,
    OpenAir,
    LinearRamp,
    PreDrill,
    CenterBore,
    Plunge,
}

impl DetectedEntryMode {
    pub const fn slug(self) -> &'static str {
        match self {
            Self::HelicalRamp => "helical_ramp",
            Self::OpenAir => "open_air",
            Self::LinearRamp => "linear_ramp",
            Self::PreDrill => "pre_drill",
            Self::CenterBore => "center_bore",
            Self::Plunge => "plunge",
        }
    }
}

/// Concise summary statistics for a single generated operation toolpath (Part A4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolpathSummaryReport {
    pub op_id: String,
    pub op_name: String,
    pub op_kind: OperationKind,
    pub pass_count: usize,
    pub segment_count: usize,
    pub rapid_move_count: usize,
    pub linear_move_count: usize,
    pub arc_move_count: usize,
    pub drill_cycle_count: usize,
    pub plunge_move_count: usize,
    pub ramp_move_count: usize,
    pub lead_in_move_count: usize,
    pub cut_move_count: usize,
    pub finish_cut_move_count: usize,
    pub lead_out_move_count: usize,
    pub tab_ramp_move_count: usize,
    pub link_transition_move_count: usize,
    pub cutting_distance_mm: f64,
    pub rapid_distance_mm: f64,
    pub est_cutting_time_sec: f64,
    pub est_rapid_time_sec: f64,
    pub total_est_time_sec: f64,
    pub min_feed_mm_min: f64,
    pub max_feed_mm_min: f64,
    pub tab_marker_count: usize,
    pub tab_markers_wcs: Vec<TabMarker3D>,
    pub rapid_lifts_inserted: usize,
    pub max_lifted_z_wcs: f64,
    pub bounds_min_wcs: [f64; 3],
    pub bounds_max_wcs: [f64; 3],
    pub warnings: Vec<String>,
}

/// Full geometric, kinematic, and clearance inspection report for a single operation toolpath
/// (Tool B2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolpathInspectionReport {
    pub summary: ToolpathSummaryReport,
    pub cutting_bounds_min_wcs: [f64; 3],
    pub cutting_bounds_max_wcs: [f64; 3],
    pub rapid_bounds_min_wcs: [f64; 3],
    pub rapid_bounds_max_wcs: [f64; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_rapid_z_wcs: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_rapid_z_wcs: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_retract_z_wcs: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotary_angle_min_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotary_angle_max_deg: Option<f64>,
    pub rotary_angular_span_deg: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotary_r_min_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotary_r_max_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotary_u_min_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotary_u_max_mm: Option<f64>,
    pub stock_max_outside_xy_mm: f64,
    pub stock_min_margin_xy_mm: f64,
    pub distinct_z_levels_wcs: Vec<f64>,
    pub distinct_z_level_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_stepdown_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_stepdown_mm: Option<f64>,
    pub stepdown_uniform: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_stepover_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_stepover_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub median_stepover_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theoretical_cusp_mm: Option<f64>,
    pub detected_entry_modes: Vec<DetectedEntryMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub helical_pitch_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub helical_orbit_radius_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_marker_vs_ramp_center_err_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_tab_bridge_z_wcs: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_tab_bridge_height_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_fixture_clearance_3d_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_fixture_clearance_xy_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_fixture_clearance_z_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_rapid_over_fixture_z_clearance_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_keepout_clearance_xy_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_chuck_clearance_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_tailstock_clearance_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_island_clearance_xy_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_wall_clearance_xy_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_relieved_neck_clearance_mm: Option<f64>,
    pub climb_cutting_share_pct: f64,
    pub conventional_cutting_share_pct: f64,
    pub feed_min_mm_min: f64,
    pub feed_median_mm_min: f64,
    pub feed_max_mm_min: f64,
    pub corner_slowdown_count: usize,
    pub drill_cycle_kinds: Vec<DrillCycleKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_drill_tip_breakthrough_mm: Option<f64>,
    pub cutter_comp_left_count: usize,
    pub cutter_comp_right_count: usize,
    pub arc_xy_count: usize,
    pub arc_xz_count: usize,
    pub arc_yz_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vcarve_corner_ramp_angle_deg: Option<f64>,
    /// Longest horizontal rapid segment (`SegmentMotion3D::Rapid` with `xy_len > 1e-6`),
    /// recorded as `(start_wcs, end_wcs, xy_length_mm)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub longest_horizontal_rapid_wcs: Option<([f64; 3], [f64; 3], f64)>,
}

/// Borrowed context passed into [`inspect_toolpath`] when `include_clearances` is requested.
pub struct ToolpathInspectContext<'a> {
    pub op: &'a Operation,
    pub toolpath: &'a GeneratedToolpath,
    pub resolved_setup: Option<&'a ResolvedSetup>,
    pub tool: Option<&'a Tool>,
    pub doc: Option<&'a CadDocument>,
    pub sketches: &'a [SketchLayer],
    pub shared_avoid_regions: &'a [SharedAvoidRegion],
    pub fixtures: &'a [ResolvedFixtureSolid],
    pub display_unit: DisplayUnit,
    pub include_clearances: bool,
}

/// Builds a concise [`ToolpathSummaryReport`] for a single operation toolpath (Part A4).
pub fn summarize_toolpath(op: &Operation, tp: &GeneratedToolpath) -> ToolpathSummaryReport {
    let mut rapid_move_count = 0usize;
    let mut plunge_move_count = 0usize;
    let mut ramp_move_count = 0usize;
    let mut lead_in_move_count = 0usize;
    let mut cut_move_count = 0usize;
    let mut finish_cut_move_count = 0usize;
    let mut lead_out_move_count = 0usize;
    let mut tab_ramp_move_count = 0usize;
    let mut link_transition_move_count = 0usize;

    let mut min_feed = f64::INFINITY;
    let mut max_feed = 0.0_f64;

    for seg in &tp.segments_wcs {
        match seg.motion {
            SegmentMotion3D::Rapid => rapid_move_count += 1,
            SegmentMotion3D::Linear { feed_mm_min, role }
            | SegmentMotion3D::Arc {
                feed_mm_min, role, ..
            } => {
                if feed_mm_min.is_finite() && feed_mm_min > 0.0 {
                    min_feed = min_feed.min(feed_mm_min);
                    max_feed = max_feed.max(feed_mm_min);
                }
                match role {
                    MotionRole::Plunge => plunge_move_count += 1,
                    MotionRole::Ramp => ramp_move_count += 1,
                    MotionRole::LeadIn => lead_in_move_count += 1,
                    MotionRole::Cut => cut_move_count += 1,
                    MotionRole::FinishCut => finish_cut_move_count += 1,
                    MotionRole::LeadOut => lead_out_move_count += 1,
                    MotionRole::TabRamp => tab_ramp_move_count += 1,
                    MotionRole::LinkTransition => link_transition_move_count += 1,
                }
            }
        }
    }
    if !min_feed.is_finite() {
        min_feed = 0.0;
    }

    let (bmin, bmax) = aabb3_min_max(tp.stats.bounds_wcs);
    ToolpathSummaryReport {
        op_id: op.id.clone(),
        op_name: op.name.clone(),
        op_kind: op.kind,
        pass_count: tp.stats.pass_count,
        segment_count: tp.segments_wcs.len(),
        rapid_move_count,
        linear_move_count: tp.stats.linear_move_count,
        arc_move_count: tp.stats.arc_move_count,
        drill_cycle_count: tp.stats.drill_cycle_count,
        plunge_move_count,
        ramp_move_count,
        lead_in_move_count,
        cut_move_count,
        finish_cut_move_count,
        lead_out_move_count,
        tab_ramp_move_count,
        link_transition_move_count,
        cutting_distance_mm: tp.stats.cutting_distance_mm,
        rapid_distance_mm: tp.stats.rapid_distance_mm,
        est_cutting_time_sec: tp.stats.est_cutting_time_sec,
        est_rapid_time_sec: tp.stats.est_rapid_time_sec,
        total_est_time_sec: tp.stats.total_est_time_sec,
        min_feed_mm_min: min_feed,
        max_feed_mm_min: max_feed,
        tab_marker_count: tp.tab_markers_wcs.len(),
        tab_markers_wcs: tp.tab_markers_wcs.clone(),
        rapid_lifts_inserted: tp.rapid_lifts_inserted,
        max_lifted_z_wcs: tp.max_lifted_z_wcs,
        bounds_min_wcs: bmin,
        bounds_max_wcs: bmax,
        warnings: tp.warnings.clone(),
    }
}

/// Runs full geometric, kinematic, entry, tab, and optional clearance inspection on a toolpath
/// (Tool B2).
pub fn inspect_toolpath(ctx: &ToolpathInspectContext<'_>) -> ToolpathInspectionReport {
    let summary = summarize_toolpath(ctx.op, ctx.toolpath);
    let tool_radius_mm = ctx
        .tool
        .map_or(0.0, |t| 0.5 * t.geometry.cutting_diameter_mm().max(0.0));

    let mut cut_aabb = Aabb3::EMPTY;
    let mut rapid_aabb = Aabb3::EMPTY;
    let mut min_rapid_z = f64::INFINITY;
    let mut max_rapid_z = f64::NEG_INFINITY;
    let mut min_retract_z = f64::INFINITY;
    let mut longest_horizontal_rapid_wcs: Option<([f64; 3], [f64; 3], f64)> = None;

    let mut rot_min = f64::INFINITY;
    let mut rot_max = f64::NEG_INFINITY;
    let mut rot_r_min = f64::INFINITY;
    let mut rot_r_max = f64::NEG_INFINITY;
    let mut rot_u_min = f64::INFINITY;
    let mut rot_u_max = f64::NEG_INFINITY;

    let mut z_cut_samples: Vec<f64> = Vec::new();
    let mut cut_feeds: Vec<f64> = Vec::new();
    let mut arc_xy_count = 0usize;
    let mut arc_xz_count = 0usize;
    let mut arc_yz_count = 0usize;
    let mut vcarve_ramp_angles: Vec<f64> = Vec::new();

    let rotary_cfg = ctx.resolved_setup.and_then(|s| s.rotary);
    let stock_aabb = ctx
        .resolved_setup
        .map(|s| s.stock.aabb_wcs())
        .unwrap_or(Aabb3::EMPTY);
    let mut stock_max_outside = 0.0_f64;
    let mut stock_min_margin = f64::INFINITY;

    for seg in &ctx.toolpath.segments_wcs {
        let mut extend_rotary = |p: DVec3, ang: f64| {
            if ang.is_finite() {
                rot_min = rot_min.min(ang);
                rot_max = rot_max.max(ang);
            }
            if let Some(rot) = rotary_cfg {
                let (e1, e2, u_ax) = rot.axis.basis();
                let rel = p - rot.center_wcs;
                let u = rel.dot(u_ax);
                let r = rel.dot(e1).hypot(rel.dot(e2));
                rot_u_min = rot_u_min.min(u);
                rot_u_max = rot_u_max.max(u);
                rot_r_min = rot_r_min.min(r);
                rot_r_max = rot_r_max.max(r);
            }
        };

        match seg.motion {
            SegmentMotion3D::Rapid => {
                rapid_aabb.extend_point(seg.start_wcs);
                rapid_aabb.extend_point(seg.end_wcs);
                let rapid_xy_len =
                    (seg.end_wcs.x - seg.start_wcs.x).hypot(seg.end_wcs.y - seg.start_wcs.y);
                if rapid_xy_len.is_finite() && rapid_xy_len > 1e-6 {
                    let is_longer = longest_horizontal_rapid_wcs
                        .is_none_or(|(_, _, best_len)| rapid_xy_len > best_len);
                    if is_longer {
                        longest_horizontal_rapid_wcs = Some((
                            [seg.start_wcs.x, seg.start_wcs.y, seg.start_wcs.z],
                            [seg.end_wcs.x, seg.end_wcs.y, seg.end_wcs.z],
                            rapid_xy_len,
                        ));
                    }
                }
                if rapid_xy_len > 1e-4 {
                    let z_hi = seg.start_wcs.z.min(seg.end_wcs.z);
                    min_rapid_z = min_rapid_z.min(z_hi);
                    max_rapid_z = max_rapid_z.max(seg.start_wcs.z.max(seg.end_wcs.z));
                }
                if seg.end_wcs.z > seg.start_wcs.z + 0.1 {
                    min_retract_z = min_retract_z.min(seg.end_wcs.z);
                }
                extend_rotary(seg.start_wcs, seg.start_rotary_deg);
                extend_rotary(seg.end_wcs, seg.end_rotary_deg);
            }
            SegmentMotion3D::Linear { feed_mm_min, role } => {
                extend_rotary(seg.start_wcs, seg.start_rotary_deg);
                extend_rotary(seg.end_wcs, seg.end_rotary_deg);
                if is_cutting_role(role) {
                    cut_aabb.extend_point(seg.start_wcs);
                    cut_aabb.extend_point(seg.end_wcs);
                    if feed_mm_min.is_finite() && feed_mm_min > 0.0 {
                        cut_feeds.push(feed_mm_min);
                    }
                    let dz = (seg.end_wcs.z - seg.start_wcs.z).abs();
                    let dxy =
                        (seg.end_wcs.x - seg.start_wcs.x).hypot(seg.end_wcs.y - seg.start_wcs.y);
                    if dz <= 0.02 && dxy > 1e-3 {
                        z_cut_samples.push(0.5 * (seg.start_wcs.z + seg.end_wcs.z));
                    }
                    if ctx.op.kind == OperationKind::VCarve && dz > 1e-3 && dxy > 1e-3 {
                        vcarve_ramp_angles.push(dz.atan2(dxy).to_degrees());
                    }
                    update_stock_margins(
                        stock_aabb,
                        seg.start_wcs,
                        seg.end_wcs,
                        &mut stock_max_outside,
                        &mut stock_min_margin,
                    );
                }
            }
            SegmentMotion3D::Arc {
                plane,
                feed_mm_min,
                role,
                ..
            } => {
                match plane {
                    ArcPlane::XY => arc_xy_count += 1,
                    ArcPlane::XZ => arc_xz_count += 1,
                    ArcPlane::YZ => arc_yz_count += 1,
                }
                extend_rotary(seg.start_wcs, seg.start_rotary_deg);
                extend_rotary(seg.end_wcs, seg.end_rotary_deg);
                if is_cutting_role(role) {
                    for k in 0..=4 {
                        let p = seg.sample_point(f64::from(k) / 4.0);
                        cut_aabb.extend_point(p);
                        update_stock_margins(
                            stock_aabb,
                            p,
                            p,
                            &mut stock_max_outside,
                            &mut stock_min_margin,
                        );
                    }
                    if feed_mm_min.is_finite() && feed_mm_min > 0.0 {
                        cut_feeds.push(feed_mm_min);
                    }
                    if (seg.end_wcs.z - seg.start_wcs.z).abs() <= 0.02 {
                        z_cut_samples.push(0.5 * (seg.start_wcs.z + seg.end_wcs.z));
                    }
                }
            }
        }
    }

    if !stock_min_margin.is_finite() {
        stock_min_margin = 0.0;
    }

    // Distinct Z-levels & stepdown metrics
    let distinct_z_levels_wcs = cluster_z_levels(&z_cut_samples, 0.02);
    let (min_stepdown_mm, max_stepdown_mm, stepdown_uniform) =
        compute_stepdowns(&distinct_z_levels_wcs);

    // Lateral stepover & theoretical cusp
    let (min_stepover_mm, max_stepover_mm, median_stepover_mm) =
        estimate_lateral_stepover(&ctx.toolpath.segments_wcs);
    let theoretical_cusp_mm = median_stepover_mm.and_then(|ae| {
        let r = ctx.tool.and_then(|t| match t.geometry {
            chip_tools::CutterGeometry::BallEndmill { diameter_mm, .. } => Some(0.5 * diameter_mm),
            chip_tools::CutterGeometry::TaperedBallEndmill {
                tip_diameter_mm, ..
            } => Some(0.5 * tip_diameter_mm),
            chip_tools::CutterGeometry::BullNoseEndmill {
                corner_radius_mm, ..
            } if corner_radius_mm > 1e-4 => Some(corner_radius_mm),
            _ => None,
        })?;
        let half = (0.5 * ae).min(r);
        Some((r - (r * r - half * half).max(0.0).sqrt()).max(0.0))
    });

    // Entry modes + helical pitch/radius
    let (detected_entry_modes, helical_pitch_mm, helical_orbit_radius_mm) =
        detect_entries(ctx.op, ctx.toolpath, ctx.resolved_setup);

    // Tab ramp alignment
    let (tab_marker_vs_ramp_center_err_mm, min_tab_bridge_z_wcs, min_tab_bridge_height_mm) =
        audit_tab_ramps(&ctx.toolpath.segments_wcs, &ctx.toolpath.tab_markers_wcs);

    // Climb vs. conventional share
    let (climb_cutting_share_pct, conventional_cutting_share_pct) =
        compute_climb_share(ctx.op, &ctx.toolpath.segments_wcs);

    // Feedrate stats & corner slowdowns
    let (feed_min_mm_min, feed_median_mm_min, feed_max_mm_min, corner_slowdown_count) =
        compute_feed_stats(&cut_feeds);

    // Drill cycles & cutter comp from CL events
    let mut drill_cycle_kinds = Vec::new();
    let mut max_drill_breakthrough: Option<f64> = None;
    let mut cutter_comp_left_count = 0usize;
    let mut cutter_comp_right_count = 0usize;
    let model_min_z = ctx
        .resolved_setup
        .filter(|s| s.model_aabb_wcs.is_valid())
        .map(|s| s.model_aabb_wcs.min.z);
    for ev in &ctx.toolpath.events {
        match *ev {
            ClEvent::DrillCycle {
                kind, bottom_wcs, ..
            } => {
                if !drill_cycle_kinds.contains(&kind) {
                    drill_cycle_kinds.push(kind);
                }
                if let Some(m_bot) = model_min_z {
                    let bt = (m_bot - bottom_wcs.z).max(0.0);
                    max_drill_breakthrough = Some(max_drill_breakthrough.map_or(bt, |p| p.max(bt)));
                }
            }
            ClEvent::CutterComp { mode } => match mode {
                CutterCompMode::WearLeft => cutter_comp_left_count += 1,
                CutterCompMode::WearRight => cutter_comp_right_count += 1,
                CutterCompMode::Off => {}
            },
            _ => {}
        }
    }

    // Clearances (optional when include_clearances is true)
    let clearances = if ctx.include_clearances {
        compute_clearances(ctx, tool_radius_mm)
    } else {
        ToolpathClearances::default()
    };

    let has_rotary_angles = rot_min.is_finite() && rot_max.is_finite();
    let rotary_angular_span_deg = if has_rotary_angles {
        (rot_max - rot_min).abs()
    } else {
        0.0
    };
    let (cut_min, cut_max) = aabb3_min_max(cut_aabb);
    let (rap_min, rap_max) = aabb3_min_max(rapid_aabb);
    let vcarve_corner_ramp_angle_deg = if vcarve_ramp_angles.is_empty() {
        None
    } else {
        let sum: f64 = vcarve_ramp_angles.iter().sum();
        Some(sum / (vcarve_ramp_angles.len() as f64))
    };

    ToolpathInspectionReport {
        summary,
        cutting_bounds_min_wcs: cut_min,
        cutting_bounds_max_wcs: cut_max,
        rapid_bounds_min_wcs: rap_min,
        rapid_bounds_max_wcs: rap_max,
        min_rapid_z_wcs: min_rapid_z.is_finite().then_some(min_rapid_z),
        max_rapid_z_wcs: max_rapid_z.is_finite().then_some(max_rapid_z),
        min_retract_z_wcs: min_retract_z.is_finite().then_some(min_retract_z),
        rotary_angle_min_deg: has_rotary_angles.then_some(rot_min),
        rotary_angle_max_deg: has_rotary_angles.then_some(rot_max),
        rotary_angular_span_deg,
        rotary_r_min_mm: rot_r_min.is_finite().then_some(rot_r_min),
        rotary_r_max_mm: rot_r_max.is_finite().then_some(rot_r_max),
        rotary_u_min_mm: rot_u_min.is_finite().then_some(rot_u_min),
        rotary_u_max_mm: rot_u_max.is_finite().then_some(rot_u_max),
        stock_max_outside_xy_mm: stock_max_outside,
        stock_min_margin_xy_mm: stock_min_margin,
        distinct_z_level_count: distinct_z_levels_wcs.len(),
        distinct_z_levels_wcs,
        min_stepdown_mm,
        max_stepdown_mm,
        stepdown_uniform,
        min_stepover_mm,
        max_stepover_mm,
        median_stepover_mm,
        theoretical_cusp_mm,
        detected_entry_modes,
        helical_pitch_mm,
        helical_orbit_radius_mm,
        tab_marker_vs_ramp_center_err_mm,
        min_tab_bridge_z_wcs,
        min_tab_bridge_height_mm,
        min_fixture_clearance_3d_mm: clearances.min_fixture_3d,
        min_fixture_clearance_xy_mm: clearances.min_fixture_xy,
        min_fixture_clearance_z_mm: clearances.min_fixture_z,
        min_rapid_over_fixture_z_clearance_mm: clearances.min_rapid_over_fixture_z,
        min_keepout_clearance_xy_mm: clearances.min_keepout_xy,
        min_chuck_clearance_mm: clearances.min_chuck,
        min_tailstock_clearance_mm: clearances.min_tailstock,
        min_island_clearance_xy_mm: clearances.min_island_xy,
        min_wall_clearance_xy_mm: clearances.min_wall_xy,
        min_relieved_neck_clearance_mm: clearances.min_relieved_neck,
        climb_cutting_share_pct,
        conventional_cutting_share_pct,
        feed_min_mm_min,
        feed_median_mm_min,
        feed_max_mm_min,
        corner_slowdown_count,
        drill_cycle_kinds,
        max_drill_tip_breakthrough_mm: max_drill_breakthrough,
        cutter_comp_left_count,
        cutter_comp_right_count,
        arc_xy_count,
        arc_xz_count,
        arc_yz_count,
        vcarve_corner_ramp_angle_deg,
        longest_horizontal_rapid_wcs,
    }
}

fn aabb3_min_max(b: Aabb3) -> ([f64; 3], [f64; 3]) {
    if b.is_valid() {
        ([b.min.x, b.min.y, b.min.z], [b.max.x, b.max.y, b.max.z])
    } else {
        ([0.0; 3], [0.0; 3])
    }
}

#[inline]
fn is_cutting_role(role: MotionRole) -> bool {
    matches!(role, MotionRole::Cut | MotionRole::FinishCut)
}

fn update_stock_margins(
    stock_aabb: Aabb3,
    p0: DVec3,
    p1: DVec3,
    max_outside: &mut f64,
    min_margin: &mut f64,
) {
    if !stock_aabb.is_valid() {
        return;
    }
    for p in [p0, p1] {
        let dx_lo = stock_aabb.min.x - p.x;
        let dx_hi = p.x - stock_aabb.max.x;
        let dy_lo = stock_aabb.min.y - p.y;
        let dy_hi = p.y - stock_aabb.max.y;
        let out_x = dx_lo.max(dx_hi).max(0.0);
        let out_y = dy_lo.max(dy_hi).max(0.0);
        let outside = out_x.hypot(out_y);
        *max_outside = (*max_outside).max(outside);
        let margin = (p.x - stock_aabb.min.x)
            .min(stock_aabb.max.x - p.x)
            .min(p.y - stock_aabb.min.y)
            .min(stock_aabb.max.y - p.y);
        *min_margin = (*min_margin).min(margin);
    }
}

fn cluster_z_levels(samples: &[f64], tol_mm: f64) -> Vec<f64> {
    if samples.is_empty() {
        return Vec::new();
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| b.total_cmp(a));
    let mut levels: Vec<f64> = Vec::new();
    for z in sorted {
        if let Some(last) = levels.last()
            && (*last - z).abs() <= tol_mm
        {
            continue;
        }
        levels.push(z);
    }
    levels
}

fn compute_stepdowns(levels_desc: &[f64]) -> (Option<f64>, Option<f64>, bool) {
    if levels_desc.len() < 2 {
        return (None, None, true);
    }
    let mut min_sd = f64::INFINITY;
    let mut max_sd = 0.0_f64;
    for w in levels_desc.windows(2) {
        let sd = (w[0] - w[1]).abs();
        if sd > 1e-4 {
            min_sd = min_sd.min(sd);
            max_sd = max_sd.max(sd);
        }
    }
    if !min_sd.is_finite() {
        return (None, None, true);
    }
    let uniform = (max_sd - min_sd).abs() <= 0.05;
    (Some(min_sd), Some(max_sd), uniform)
}

fn estimate_lateral_stepover(
    segs: &[ToolpathSegment3D],
) -> (Option<f64>, Option<f64>, Option<f64>) {
    let mut stepovers = Vec::new();
    for seg in segs {
        if let SegmentMotion3D::Linear {
            role: MotionRole::LinkTransition,
            ..
        } = seg.motion
        {
            let dz = (seg.end_wcs.z - seg.start_wcs.z).abs();
            let dxy = (seg.end_wcs.x - seg.start_wcs.x).hypot(seg.end_wcs.y - seg.start_wcs.y);
            if dz <= 0.05 && dxy > 0.05 {
                stepovers.push(dxy);
            }
        }
    }
    if stepovers.is_empty() {
        return (None, None, None);
    }
    stepovers.sort_by(f64::total_cmp);
    let min_v = stepovers[0];
    let max_v = stepovers[stepovers.len() - 1];
    let med_v = stepovers[stepovers.len() / 2];
    (Some(min_v), Some(max_v), Some(med_v))
}

fn detect_entries(
    op: &Operation,
    tp: &GeneratedToolpath,
    resolved: Option<&ResolvedSetup>,
) -> (Vec<DetectedEntryMode>, Option<f64>, Option<f64>) {
    let mut modes = Vec::new();
    let mut push_mode = |m: DetectedEntryMode| {
        if !modes.contains(&m) {
            modes.push(m);
        }
    };

    let mut helical_pitch: Option<f64> = None;
    let mut helical_radius: Option<f64> = None;
    let mut has_ramp = false;
    let mut has_open_air = false;
    let mut has_plunge = false;

    let model_aabb = resolved.map(|s| s.model_aabb_wcs).unwrap_or(Aabb3::EMPTY);
    let stock_aabb = resolved.map(|s| s.stock.aabb_wcs()).unwrap_or(Aabb3::EMPTY);

    for seg in &tp.segments_wcs {
        match seg.motion {
            SegmentMotion3D::Arc {
                plane: ArcPlane::XY,
                radius_mm,
                signed_sweep_rad,
                role: MotionRole::Ramp,
                ..
            } if (seg.end_wcs.z - seg.start_wcs.z).abs() > 1e-4 => {
                has_ramp = true;
                push_mode(DetectedEntryMode::HelicalRamp);
                helical_radius = Some(helical_radius.map_or(radius_mm, |r| r.max(radius_mm)));
                let turns = signed_sweep_rad.abs() / TAU;
                if turns > 1e-4 {
                    let pitch = (seg.end_wcs.z - seg.start_wcs.z).abs() / turns;
                    helical_pitch = Some(helical_pitch.map_or(pitch, |p| p.min(pitch)));
                }
            }
            SegmentMotion3D::Linear {
                role: MotionRole::Ramp,
                ..
            } => {
                has_ramp = true;
                let dxy = (seg.end_wcs.x - seg.start_wcs.x).hypot(seg.end_wcs.y - seg.start_wcs.y);
                if dxy > 1e-3 && (seg.end_wcs.z - seg.start_wcs.z) < -1e-4 {
                    push_mode(DetectedEntryMode::LinearRamp);
                }
            }
            SegmentMotion3D::Linear {
                role: MotionRole::Plunge,
                ..
            } if seg.end_wcs.z < seg.start_wcs.z - 1e-4 => {
                let p = seg.end_wcs;
                let outside_stock = stock_aabb.is_valid()
                    && (p.x < stock_aabb.min.x - 1e-3
                        || p.x > stock_aabb.max.x + 1e-3
                        || p.y < stock_aabb.min.y - 1e-3
                        || p.y > stock_aabb.max.y + 1e-3);
                let outside_model = model_aabb.is_valid()
                    && (p.x < model_aabb.min.x - 1e-3
                        || p.x > model_aabb.max.x + 1e-3
                        || p.y < model_aabb.min.y - 1e-3
                        || p.y > model_aabb.max.y + 1e-3);
                if outside_stock || outside_model {
                    has_open_air = true;
                } else {
                    has_plunge = true;
                }
            }
            SegmentMotion3D::Linear {
                role: MotionRole::LeadIn,
                ..
            }
            | SegmentMotion3D::Arc {
                role: MotionRole::LeadIn,
                ..
            } if !has_ramp
                && (seg.end_wcs.z - seg.start_wcs.z).abs() <= 0.05
                && (seg.start_wcs.x - seg.end_wcs.x).hypot(seg.start_wcs.y - seg.end_wcs.y)
                    > 0.1 =>
            {
                let p = seg.start_wcs;
                let outside_model = model_aabb.is_valid()
                    && (p.x <= model_aabb.min.x + 0.1
                        || p.x >= model_aabb.max.x - 0.1
                        || p.y <= model_aabb.min.y + 0.1
                        || p.y >= model_aabb.max.y - 0.1);
                if outside_model {
                    has_open_air = true;
                }
            }
            _ => {}
        }
    }

    if tp
        .events
        .iter()
        .any(|e| matches!(e, ClEvent::DrillCycle { .. }))
    {
        push_mode(DetectedEntryMode::PreDrill);
    }
    if matches!(
        op.resolved_strategy(),
        StrategyParams::DrillBore(p) if matches!(p.mode, HoleMachiningMode::HelicalBore)
    ) {
        push_mode(DetectedEntryMode::CenterBore);
    }
    if has_open_air {
        push_mode(DetectedEntryMode::OpenAir);
    }
    drop(push_mode);
    if has_plunge && modes.is_empty() {
        modes.push(DetectedEntryMode::Plunge);
    }

    (modes, helical_pitch, helical_radius)
}

fn audit_tab_ramps(
    segs: &[ToolpathSegment3D],
    markers: &[TabMarker3D],
) -> (Option<f64>, Option<f64>, Option<f64>) {
    if markers.is_empty() {
        return (None, None, None);
    }
    // Group consecutive TabRamp segments into discrete tab-bridge lifts
    let mut clusters: Vec<(DVec2, f64)> = Vec::new();
    let mut cur_pts: Vec<DVec3> = Vec::new();
    for seg in segs {
        let is_tab = matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::TabRamp,
                ..
            } | SegmentMotion3D::Arc {
                role: MotionRole::TabRamp,
                ..
            }
        );
        if is_tab {
            if cur_pts.is_empty() {
                cur_pts.push(seg.start_wcs);
            }
            cur_pts.push(seg.end_wcs);
        } else if !cur_pts.is_empty() {
            push_tab_cluster(&cur_pts, &mut clusters);
            cur_pts.clear();
        }
    }
    if !cur_pts.is_empty() {
        push_tab_cluster(&cur_pts, &mut clusters);
    }
    if clusters.is_empty() {
        return (None, None, None);
    }

    let mut max_err = 0.0_f64;
    let mut min_bridge_z = f64::INFINITY;
    let mut min_bridge_h = f64::INFINITY;

    for tab in markers {
        let tab_xy = DVec2::new(tab.center_wcs.x, tab.center_wcs.y);
        let tan = tab.tangent_xy.normalize_or_zero();
        let best = clusters.iter().min_by(|a, b| {
            a.0.distance_squared(tab_xy)
                .total_cmp(&b.0.distance_squared(tab_xy))
        });
        if let Some(&(ramp_xy, peak_z)) = best {
            let delta = ramp_xy - tab_xy;
            let err = if tan.length_squared() > 0.5 {
                delta.dot(tan).abs()
            } else {
                delta.length()
            };
            max_err = max_err.max(err);
            min_bridge_z = min_bridge_z.min(peak_z);
            min_bridge_h = min_bridge_h.min((peak_z - tab.center_wcs.z).max(0.0));
        }
    }

    (
        Some(max_err),
        min_bridge_z.is_finite().then_some(min_bridge_z),
        min_bridge_h.is_finite().then_some(min_bridge_h),
    )
}

fn push_tab_cluster(pts: &[DVec3], out: &mut Vec<(DVec2, f64)>) {
    let mut peak_z = f64::NEG_INFINITY;
    for p in pts {
        peak_z = peak_z.max(p.z);
    }
    let mut sum_xy = DVec2::ZERO;
    let mut peak_count = 0usize;
    for p in pts {
        if (peak_z - p.z).abs() <= 0.05 {
            sum_xy += DVec2::new(p.x, p.y);
            peak_count += 1;
        }
    }
    let mid_xy = if peak_count > 0 {
        sum_xy / (peak_count as f64)
    } else {
        let mid = pts[pts.len() / 2];
        DVec2::new(mid.x, mid.y)
    };
    out.push((mid_xy, peak_z));
}

fn compute_climb_share(op: &Operation, segs: &[ToolpathSegment3D]) -> (f64, f64) {
    // Expected climb winding for standard CW spindle:
    // - Outside Contour2D: CW (signed_area < 0)
    // - Pocket2D / Adaptive / Circular Bore: CCW (signed_area > 0)
    let expect_ccw = !matches!(op.kind, OperationKind::Contour2D);

    let mut climb_len = 0.0_f64;
    let mut conv_len = 0.0_f64;

    // Group consecutive horizontal Cut/FinishCut segments at constant Z into chains.
    let mut chain_pts: Vec<DVec2> = Vec::new();
    let mut chain_len = 0.0_f64;
    let mut chain_z: Option<f64> = None;

    let flush_chain = |pts: &mut Vec<DVec2>, len: &mut f64, climb: &mut f64, conv: &mut f64| {
        if pts.len() >= 3 && *len > 1e-4 {
            let mut area2 = 0.0_f64;
            for w in pts.windows(2) {
                area2 += w[0].x * w[1].y - w[1].x * w[0].y;
            }
            area2 += pts[pts.len() - 1].x * pts[0].y - pts[0].x * pts[pts.len() - 1].y;
            if area2.abs() > 1e-4 {
                let is_ccw = area2 > 0.0;
                if is_ccw == expect_ccw {
                    *climb += *len;
                } else {
                    *conv += *len;
                }
            }
        }
        pts.clear();
        *len = 0.0;
    };

    for seg in segs {
        match seg.motion {
            SegmentMotion3D::Linear { role, .. } if is_cutting_role(role) => {
                let z = 0.5 * (seg.start_wcs.z + seg.end_wcs.z);
                let p0 = DVec2::new(seg.start_wcs.x, seg.start_wcs.y);
                let p1 = DVec2::new(seg.end_wcs.x, seg.end_wcs.y);
                let same_z = chain_z.is_some_and(|cz| (cz - z).abs() <= 0.05);
                let connected = chain_pts.last().is_some_and(|lp| lp.distance(p0) <= 0.25);
                if !same_z || !connected {
                    flush_chain(
                        &mut chain_pts,
                        &mut chain_len,
                        &mut climb_len,
                        &mut conv_len,
                    );
                    chain_z = Some(z);
                    chain_pts.push(p0);
                }
                chain_pts.push(p1);
                chain_len += seg.length_mm();
            }
            SegmentMotion3D::Arc {
                plane: ArcPlane::XY,
                dir,
                role,
                ..
            } if is_cutting_role(role) => {
                let is_ccw = matches!(dir, ArcDir::CCW);
                let l = seg.length_mm();
                if is_ccw == expect_ccw {
                    climb_len += l;
                } else {
                    conv_len += l;
                }
                let p0 = DVec2::new(seg.start_wcs.x, seg.start_wcs.y);
                let p1 = DVec2::new(seg.end_wcs.x, seg.end_wcs.y);
                let z = 0.5 * (seg.start_wcs.z + seg.end_wcs.z);
                if chain_z.is_some_and(|cz| (cz - z).abs() <= 0.05)
                    && chain_pts.last().is_some_and(|lp| lp.distance(p0) <= 0.25)
                {
                    chain_pts.push(p1);
                } else {
                    flush_chain(
                        &mut chain_pts,
                        &mut chain_len,
                        &mut climb_len,
                        &mut conv_len,
                    );
                    chain_z = Some(z);
                    chain_pts.push(p0);
                    chain_pts.push(p1);
                }
            }
            _ => {
                flush_chain(
                    &mut chain_pts,
                    &mut chain_len,
                    &mut climb_len,
                    &mut conv_len,
                );
                chain_z = None;
            }
        }
    }
    flush_chain(
        &mut chain_pts,
        &mut chain_len,
        &mut climb_len,
        &mut conv_len,
    );

    let total = climb_len + conv_len;
    if total <= 1e-6 {
        (0.0, 0.0)
    } else {
        let climb_pct = 100.0 * climb_len / total;
        (climb_pct, (100.0 - climb_pct).max(0.0))
    }
}

fn compute_feed_stats(feeds: &[f64]) -> (f64, f64, f64, usize) {
    if feeds.is_empty() {
        return (0.0, 0.0, 0.0, 0);
    }
    let mut sorted = feeds.to_vec();
    sorted.sort_by(f64::total_cmp);
    let min_f = sorted[0];
    let max_f = sorted[sorted.len() - 1];
    let med_f = sorted[sorted.len() / 2];
    let slowdown_thresh = max_f * 0.98;
    let slowdowns = feeds.iter().filter(|&&f| f < slowdown_thresh).count();
    (min_f, med_f, max_f, slowdowns)
}

#[derive(Default)]
struct ToolpathClearances {
    min_fixture_3d: Option<f64>,
    min_fixture_xy: Option<f64>,
    min_fixture_z: Option<f64>,
    min_rapid_over_fixture_z: Option<f64>,
    min_keepout_xy: Option<f64>,
    min_chuck: Option<f64>,
    min_tailstock: Option<f64>,
    min_island_xy: Option<f64>,
    min_wall_xy: Option<f64>,
    min_relieved_neck: Option<f64>,
}

fn compute_clearances(ctx: &ToolpathInspectContext<'_>, tool_radius_mm: f64) -> ToolpathClearances {
    let mut out = ToolpathClearances::default();

    // 1. Relieved cutter neck radial clearance
    if let Some(tool) = ctx.tool {
        let asm = ToolAssemblyEnvelope::from_tool(tool);
        if asm.has_relieved_neck() {
            out.min_relieved_neck = Some((asm.cutting_radius_mm() - asm.neck_radius_mm()).max(0.0));
        }
    }

    // 2. Workholding fixture clearances (3D, XY, Z, rapid-over-fixture Z)
    if !ctx.fixtures.is_empty() {
        let mut min_3d = f64::INFINITY;
        let mut min_xy = f64::INFINITY;
        let mut min_z = f64::INFINITY;
        let mut min_rapid_z_clr = f64::INFINITY;

        for seg in &ctx.toolpath.segments_wcs {
            let is_rapid = matches!(seg.motion, SegmentMotion3D::Rapid);
            let sample_count = if is_rapid {
                ((seg.length_mm() / 0.5).ceil() as usize).clamp(2, 48)
            } else {
                6
            };
            let samples = sample_segment_points(seg, sample_count);
            for fix in ctx.fixtures {
                let fb = fix.aabb_wcs;
                if !fb.is_valid() {
                    continue;
                }
                let rapid_inflate =
                    (tool_radius_mm + fix.clearance_margin_mm - 1e-3).max(tool_radius_mm);
                for &p in &samples {
                    let dx = (fb.min.x - p.x).max(0.0).max(p.x - fb.max.x);
                    let dy = (fb.min.y - p.y).max(0.0).max(p.y - fb.max.y);
                    let dz = (fb.min.z - p.z).max(0.0).max(p.z - fb.max.z);
                    let d_xy = (dx.hypot(dy) - tool_radius_mm).max(0.0);
                    let d_3d = d_xy.hypot(dz);
                    if !is_rapid {
                        // Only count XY clearance when Z overlaps or approaches fixture Z band
                        if p.z <= fb.max.z + 1.0 {
                            min_xy = min_xy.min(d_xy);
                        }
                        min_3d = min_3d.min(d_3d);
                        min_z = min_z.min(dz);
                    } else if !fix.is_spoilboard
                        && dx.hypot(dy) <= rapid_inflate + 1e-3
                        && let Some(local_top_z) =
                            local_fixture_top_z_within_xy(DVec2::new(p.x, p.y), fix, rapid_inflate)
                    {
                        min_rapid_z_clr = min_rapid_z_clr.min(p.z - local_top_z);
                    }
                }
            }
        }
        out.min_fixture_3d = min_3d.is_finite().then_some(min_3d);
        out.min_fixture_xy = min_xy.is_finite().then_some(min_xy);
        out.min_fixture_z = min_z.is_finite().then_some(min_z);
        out.min_rapid_over_fixture_z = min_rapid_z_clr.is_finite().then_some(min_rapid_z_clr);
    }

    // 3. Keep-out / avoid region XY clearance
    if let (Some(doc), Some(setup)) = (ctx.doc, ctx.resolved_setup)
        && (!ctx.op.avoid.is_empty() || !ctx.shared_avoid_regions.is_empty())
    {
        let z_bot = ctx.toolpath.stats.bounds_wcs.min.z;
        let z_top = ctx.toolpath.stats.bounds_wcs.max.z;
        let resolved_avoid = resolve_avoid_region_2d(&AvoidRegionInput {
            doc,
            sketches: ctx.sketches,
            setup,
            avoid: &ctx.op.avoid,
            shared_regions: ctx.shared_avoid_regions,
            fixtures: &[],
            tool: ctx.tool,
            tool_radius_mm,
            z_bottom_wcs: z_bot,
            z_top_wcs: z_top,
            display_unit: ctx.display_unit,
        });
        if !resolved_avoid.nominal_region.is_empty() {
            let mut min_ko = f64::INFINITY;
            for seg in &ctx.toolpath.segments_wcs {
                if matches!(seg.motion, SegmentMotion3D::Rapid) {
                    continue;
                }
                for p in sample_segment_points(seg, 6) {
                    let p2 = DVec2::new(p.x, p.y);
                    let d = min_distance_to_region_set_2d(&resolved_avoid.nominal_region, p2);
                    let clr = (d - tool_radius_mm).max(0.0);
                    min_ko = min_ko.min(clr);
                }
            }
            out.min_keepout_xy = min_ko.is_finite().then_some(min_ko);
        }
    }

    // 4. Rotary chuck & tailstock axial clearance
    if let Some(setup) = ctx.resolved_setup
        && let Some(rot) = setup.rotary
    {
        let u_ax = rot.axis.axis_unit();
        let chuck_face_u = if rot.chuck_end_positive {
            rot.chuck_u_min
        } else {
            rot.chuck_u_max
        };
        let tail_u = rot.tailstock_tip_u_mm;
        let mut min_chuck = f64::INFINITY;
        let mut min_tail = f64::INFINITY;
        for seg in &ctx.toolpath.segments_wcs {
            if matches!(seg.motion, SegmentMotion3D::Rapid) {
                continue;
            }
            for p in [seg.start_wcs, seg.end_wcs] {
                let u = (p - rot.center_wcs).dot(u_ax);
                let dc = if rot.chuck_end_positive {
                    (chuck_face_u - u) - tool_radius_mm
                } else {
                    (u - chuck_face_u) - tool_radius_mm
                };
                min_chuck = min_chuck.min(dc);
                if let Some(tu) = tail_u {
                    let dt = if rot.chuck_end_positive {
                        (u - tu) - tool_radius_mm
                    } else {
                        (tu - u) - tool_radius_mm
                    };
                    min_tail = min_tail.min(dt);
                }
            }
        }
        out.min_chuck = min_chuck.is_finite().then_some(min_chuck);
        out.min_tailstock = min_tail.is_finite().then_some(min_tail);
    }

    // 5. Wall / island clearance estimate against model AABB walls (when 3D model exists)
    if let Some(setup) = ctx.resolved_setup
        && setup.model_aabb_wcs.is_valid()
    {
        let mb = setup.model_aabb_wcs;
        let mut min_wall = f64::INFINITY;
        for seg in &ctx.toolpath.segments_wcs {
            if matches!(seg.motion, SegmentMotion3D::Rapid) {
                continue;
            }
            for p in [seg.start_wcs, seg.end_wcs] {
                if p.z < mb.max.z - 0.1 && p.z > mb.min.z - 0.1 {
                    let dx = (p.x - mb.min.x).abs().min((mb.max.x - p.x).abs());
                    let dy = (p.y - mb.min.y).abs().min((mb.max.y - p.y).abs());
                    min_wall = min_wall.min(dx.min(dy));
                }
            }
        }
        out.min_wall_xy = min_wall.is_finite().then_some(min_wall);
    }

    out
}

fn sample_segment_points(seg: &ToolpathSegment3D, steps: usize) -> Vec<DVec3> {
    let n = match seg.motion {
        SegmentMotion3D::Arc { .. } => steps.max(4),
        _ => steps.max(2),
    };
    (0..=n)
        .map(|k| seg.sample_point((k as f64) / (n as f64)))
        .collect()
}

fn min_distance_to_region_set_2d(region: &crate::RegionSet2D, p: DVec2) -> f64 {
    if region.contains_point(p) {
        return 0.0;
    }
    let mut best = f64::INFINITY;
    for r in &region.regions {
        for poly in std::iter::once(&r.outer_ccw).chain(r.islands_cw.iter()) {
            if let Some(proj) = poly.project_point(p) {
                best = best.min(proj.distance_mm);
            }
        }
    }
    if best.is_finite() { best } else { 0.0 }
}

/// Returns the maximum Z coordinate among all triangles of `fix` whose XY projection comes within
/// `radius_xy` of `p` (returns `None` when `p` is outside the local fixture footprint).
fn local_fixture_top_z_within_xy(
    p: DVec2,
    fix: &ResolvedFixtureSolid,
    radius_xy: f64,
) -> Option<f64> {
    let verts = &fix.mesh_wcs.vertices;
    let mut max_z: Option<f64> = None;
    for tri in &fix.mesh_wcs.triangles {
        let v0 = verts[tri.indices[0] as usize];
        let v1 = verts[tri.indices[1] as usize];
        let v2 = verts[tri.indices[2] as usize];
        let a = DVec2::new(v0.x, v0.y);
        let b = DVec2::new(v1.x, v1.y);
        let c = DVec2::new(v2.x, v2.y);
        let d_xy = if point_in_triangle_2d(p, a, b, c) {
            0.0
        } else {
            dist_point_segment_2d(p, a, b)
                .min(dist_point_segment_2d(p, b, c))
                .min(dist_point_segment_2d(p, c, a))
        };
        if d_xy <= radius_xy {
            let tri_top_z = v0.z.max(v1.z).max(v2.z);
            max_z = Some(max_z.map_or(tri_top_z, |cur| cur.max(tri_top_z)));
        }
    }
    max_z
}

fn point_in_triangle_2d(p: DVec2, a: DVec2, b: DVec2, c: DVec2) -> bool {
    let c1 = (b - a).perp_dot(p - a);
    let c2 = (c - b).perp_dot(p - b);
    let c3 = (a - c).perp_dot(p - c);
    let has_neg = (c1 < -1e-9) || (c2 < -1e-9) || (c3 < -1e-9);
    let has_pos = (c1 > 1e-9) || (c2 > 1e-9) || (c3 > 1e-9);
    !(has_neg && has_pos)
}

fn dist_point_segment_2d(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let ab = b - a;
    let len2 = ab.length_squared();
    if len2 <= 1e-18 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_math::{Aabb3, DVec3};

    use super::*;
    use crate::toolpath::ToolpathBuilder;

    #[test]
    fn inspects_z_levels_stepdowns_helical_entry_climb_share_and_feed_slowdowns() {
        let op = Operation::new("op_pkt", "Pocket", OperationKind::Pocket2D);
        let mut b = ToolpathBuilder::new("op_pkt");
        // Rapid to clearance and above start
        b.rapid_to(DVec3::new(0.0, 0.0, 15.0));
        b.rapid_to(DVec3::new(10.0, 10.0, 2.0));
        // Helical ramp down to Z = -2.0
        b.arc_xy_to(crate::XyArcMove {
            end_wcs: DVec3::new(10.0, 10.0, -2.0),
            center_xy: DVec2::new(8.0, 10.0),
            radius_mm: 2.0,
            ccw: true,
            turns: 1,
            feed_mm_min: 600.0,
            role: MotionRole::Ramp,
        });
        // CCW square loop at Z = -2.0 with one corner slowdown
        b.linear_to(DVec3::new(20.0, 10.0, -2.0), 1200.0, MotionRole::Cut);
        b.linear_to(DVec3::new(20.0, 20.0, -2.0), 800.0, MotionRole::Cut);
        b.linear_to(DVec3::new(10.0, 20.0, -2.0), 1200.0, MotionRole::Cut);
        b.linear_to(DVec3::new(10.0, 10.0, -2.0), 1200.0, MotionRole::Cut);
        // Second Z-level at Z = -4.0 (2.0 mm stepdown)
        b.linear_to(DVec3::new(10.0, 10.0, -4.0), 400.0, MotionRole::Plunge);
        b.linear_to(DVec3::new(20.0, 10.0, -4.0), 1200.0, MotionRole::Cut);
        b.linear_to(DVec3::new(20.0, 20.0, -4.0), 1200.0, MotionRole::Cut);
        b.linear_to(DVec3::new(10.0, 20.0, -4.0), 1200.0, MotionRole::Cut);
        b.linear_to(DVec3::new(10.0, 10.0, -4.0), 1200.0, MotionRole::Cut);
        b.rapid_to(DVec3::new(10.0, 10.0, 15.0));

        let tp = b.finish();
        let rep = inspect_toolpath(&ToolpathInspectContext {
            op: &op,
            toolpath: &tp,
            resolved_setup: None,
            tool: None,
            doc: None,
            sketches: &[],
            shared_avoid_regions: &[],
            fixtures: &[],
            display_unit: DisplayUnit::Millimeter,
            include_clearances: false,
        });

        assert_eq!(rep.distinct_z_level_count, 2);
        assert!((rep.max_stepdown_mm.unwrap() - 2.0).abs() < 1e-4);
        assert!(rep.stepdown_uniform);
        assert!(
            rep.detected_entry_modes
                .contains(&DetectedEntryMode::HelicalRamp)
        );
        assert!((rep.helical_orbit_radius_mm.unwrap() - 2.0).abs() < 1e-4);
        assert!(rep.climb_cutting_share_pct >= 99.0);
        assert!(rep.feed_min_mm_min < rep.feed_max_mm_min);
        assert_eq!(rep.corner_slowdown_count, 1);
        assert!(rep.summary.cutting_distance_mm > 0.0);
        let (r_start, r_end, r_len) = rep.longest_horizontal_rapid_wcs.unwrap();
        assert_eq!(r_start, [0.0, 0.0, 15.0]);
        assert_eq!(r_end, [10.0, 10.0, 2.0]);
        assert!((r_len - 10.0_f64.hypot(10.0)).abs() < 1e-6);
        let _ = Aabb3::EMPTY;
    }

    #[test]
    fn longest_horizontal_rapid_wcs_returns_none_for_vertical_only_rapids_and_picks_max() {
        let op = Operation::new("op_drill", "Drill", OperationKind::DrillBore);

        // Vertical-only rapids -> None
        let mut b_vert = ToolpathBuilder::new("op_drill");
        b_vert.rapid_to(DVec3::new(0.0, 0.0, 15.0));
        b_vert.rapid_to(DVec3::new(0.0, 0.0, 2.0));
        b_vert.linear_to(DVec3::new(0.0, 0.0, -8.0), 300.0, MotionRole::Plunge);
        b_vert.rapid_to(DVec3::new(0.0, 0.0, 15.0));
        let tp_vert = b_vert.finish();
        let rep_vert = inspect_toolpath(&ToolpathInspectContext {
            op: &op,
            toolpath: &tp_vert,
            resolved_setup: None,
            tool: None,
            doc: None,
            sketches: &[],
            shared_avoid_regions: &[],
            fixtures: &[],
            display_unit: DisplayUnit::Millimeter,
            include_clearances: false,
        });
        assert!(rep_vert.longest_horizontal_rapid_wcs.is_none());

        // Multiple horizontal rapids -> picks the strictly longest XY move
        let mut b_multi = ToolpathBuilder::new("op_drill");
        b_multi.rapid_to(DVec3::new(0.0, 0.0, 15.0));
        b_multi.rapid_to(DVec3::new(5.0, 0.0, 15.0)); // 5 mm
        b_multi.rapid_to(DVec3::new(35.0, 40.0, 15.0)); // 50 mm (30, 40)
        b_multi.rapid_to(DVec3::new(20.0, 40.0, 15.0)); // 15 mm
        let tp_multi = b_multi.finish();
        let rep_multi = inspect_toolpath(&ToolpathInspectContext {
            op: &op,
            toolpath: &tp_multi,
            resolved_setup: None,
            tool: None,
            doc: None,
            sketches: &[],
            shared_avoid_regions: &[],
            fixtures: &[],
            display_unit: DisplayUnit::Millimeter,
            include_clearances: false,
        });
        let (start, end, xy_len) = rep_multi.longest_horizontal_rapid_wcs.unwrap();
        assert_eq!(start, [5.0, 0.0, 15.0]);
        assert_eq!(end, [35.0, 40.0, 15.0]);
        assert!((xy_len - 50.0).abs() < 1e-9);
    }
}
