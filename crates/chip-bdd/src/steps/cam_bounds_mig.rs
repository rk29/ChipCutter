//! Migrated BDD steps for 2.5D/3D Machining Boundaries, Overhang & Reach Protection,
//! and Undercut / 3D Deburr / Thread-Milling Verification (`Rule 1`–`Rule 7`).
//!
//! Zero `unsafe`, zero `.unwrap()`, zero `.expect()` across all step implementations and
//! negative assertion unit tests.

use chip_cad::{
    CadDocument, CadKernel, MeshImportOptions, MonstertruckKernel, SurfaceKind,
    find_same_diameter_holes, load_mesh_cad_document,
};
use chip_cam::{
    AdaptiveClearingParams, AxisAnchor, BoxAnchor27, ChamferSourceMode, ChamferTraceMode, ClEvent,
    ContourCompensation, Deburr3DParams, DovetailMode, DovetailParams, EntryStrategy,
    ExtractedSelectionSummary, FixedBoxXyAlign, FixedBoxZAlign, GeneratedToolpath,
    GeometrySelectionItem, HeightReference, HeightSpec, HoleMachiningMode, MachiningBoundaryConfig,
    MachiningBoundaryMode, MotionRole, Operation, OperationKind, ParallelCutDirection,
    PocketBoundaryMode, PocketPassOrder, PocketStrategyKind, ResolvedSetup, ResolvedStockGeometry,
    RestMachiningConfig, RestMachiningMode, SegmentMotion3D, Setup, SlotUndercutMode,
    SlotUndercutParams, SlotUndercutPreset, StockAxis, StockConfig, StrategyParams, SurfaceMesh3D,
    ThreadCutDirection, ThreadFormKind, ThreadHandedness, ThreadMillParams, ToolContainmentMode,
    ToolpathBuilder, ToolpathSegment3D, Undercut3DParams, UndercutEntryMode, WcsOriginMode,
    WorkOffsetSlot, XyArcMove, resolve_3d_boundary_config_detailed,
    resolve_3d_containment_region_detailed, stock_xy_region,
};
use chip_fixtures::{
    sample_machined_plate_step, sample_multi_feature_bracket_step, sample_overhang_flange_step,
    tutorial_adaptive_pocket_step,
};
use chip_math::{
    Aabb3, ArcPolyline2D, ArcSegment2D, DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3, DisplayUnit,
    ParamLength, RigidFrame3, approx_eq,
};
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};
use chip_sim::{
    MachineKinematicsConfig, SetupSimulationInput, SetupSimulationResult, SimComputeBackendChoice,
    SimEngineKind, SimIssueKind, SimOperationInput, SimResolution, SimSeverity,
    SimVerificationConfig, TriDexelStock, extract_tridexel_target_from_cad, run_setup_simulation,
    stock_shape_spec_from_cam,
};
use chip_sketch::{
    RectAnchorMode, SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef,
};
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId, default_starter_tool_library, starter_dovetail_60deg_12mm, starter_lollipop_6mm,
    starter_tslot_12mm,
};

use crate::{
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

// ── Dedicated BddWorld state (`CamBoundsMigState`) ───────────────────────────────────────────────

/// Scenario state carried on [`BddWorld`] for migrated boundary, overhang, and undercut behaviors.
#[derive(Default)]
pub struct CamBoundsMigState {
    // Circular dome silhouette & Adaptive3D containment
    pub dome_radius_mm: f64,
    pub dome_tool_r_mm: f64,
    pub box_half_stock_mm: f64,
    pub neg_offset_mm: f64,
    pub cyl_stock_r_mm: f64,
    pub cyl_boundary_offset_mm: f64,

    // Hollow ring silhouette through-hole toggle
    pub ring_r_outer_mm: f64,
    pub ring_r_inner_mm: f64,

    // ModelBoundingBox wavy concave bar & collapse guard
    pub wavy_half_x_mm: f64,
    pub wavy_y_end_mm: f64,
    pub wavy_bay_depth_mm: f64,
    pub wavy_tool_r_mm: f64,
    pub wavy_x_neg_off_mm: f64,
    pub wavy_x_pos_off_mm: f64,
    pub wavy_y_neg_off_mm: f64,
    pub wavy_y_pos_off_mm: f64,
    pub collapsed_neg_x_mm: f64,

    // Undercut3D SelectedRegions
    pub u3d_win_cx_mm: f64,
    pub u3d_win_w_mm: f64,
    pub u3d_tool_r_mm: f64,
    pub u3d_out_offset_mm: f64,

    // Deburr3D SelectedRegions
    pub deburr_split_x_mm: f64,

    // L-shape + raised boss Facing
    pub l_arm_mm: f64,
    pub l_deck_z_mm: f64,
    pub l_boss_top_z_mm: f64,
    pub l_boss_min_mm: f64,
    pub l_boss_max_mm: f64,
    pub l_tool_r_mm: f64,

    // 2D Pocket treat_outer_boundary_as_open
    pub open_pkt_min_x_mm: f64,
    pub open_pkt_max_x_mm: f64,
    pub open_pkt_min_y_mm: f64,
    pub open_pkt_max_y_mm: f64,
    pub open_pkt_tool_r_mm: f64,

    // Inside-out island pocket
    pub island_half_mm: f64,
    pub island_tool_r_mm: f64,

    // Adaptive2D circular island rest
    pub rest_island_radius_mm: f64,
    pub rest_finish_tool_r_mm: f64,

    // Contour2D open-chain extension & stock-bound clipping
    pub contour_line_x0_mm: f64,
    pub contour_line_x1_mm: f64,
    pub contour_ext_mm: f64,
    pub contour_stock_lx_mm: f64,

    // Deburr3D auto-detect sharp edges
    pub auto_deburr_expected_z_mm: f64,

    // Undercut3D lollipop neck clipping
    pub lollipop_wall_len_x_mm: f64,
    pub lollipop_lip_y_mm: f64,
    pub lollipop_r_sphere_mm: f64,
    pub lollipop_r_neck_mm: f64,
    pub lollipop_neck_clr_mm: f64,

    // Thread mill fault-injection state
    pub tm_fault_no_pilot_z_mm: f64,
    pub tm_fault_too_deep_z_mm: f64,
    pub tm_no_pilot_sims: Vec<(&'static str, SetupSimulationResult)>,
    pub tm_too_deep_sims: Vec<(&'static str, SetupSimulationResult)>,
}

// ── Step Registration ────────────────────────────────────────────────────────────────────────────

pub fn register(reg: &mut StepRegistry) {
    // ── File 1: behavior/cam/machining_boundaries_25d_and_3d.feature ───────────────────────────
    reg.given(
        "a setup with a circular dome part in rectangular stock and 3-axis finishing operations using a model silhouette machining boundary with tool inside",
        given_circular_dome_silhouette_finishing,
    );
    reg.then(
        "the model silhouette matches the circular part outline without corner air-cuts and simulates without crashes or gouges",
        then_circular_silhouette_no_corner_air_cuts,
    );

    reg.given(
        "a setup with a circular dome part and a 3-axis finishing operation configured with a selected-region machining boundary but no selected contours",
        given_circular_dome_empty_selected_regions,
    );
    reg.then(
        "the generated 3-axis finishing toolpath includes a fallback warning for missing selected contours",
        then_selected_regions_emits_fallback_warning,
    );

    reg.given(
        "a setup with a circular dome part comparing box-stock containment modes, a negative boundary offset, and cylindrical raw stock for 3D Adaptive roughing",
        given_adaptive3d_containment_and_cylindrical_stock,
    );
    reg.then(
        "3D Adaptive roughing honors tool inside, center, outside, and negative boundary offsets on box stock",
        then_adaptive3d_honors_box_containment_and_negative_offset,
    );
    reg.then(
        "3D Adaptive roughing stays within the circular cylindrical raw stock footprint without crashes or gouges",
        then_adaptive3d_honors_cylindrical_stock_and_sim,
    );

    reg.given(
        "a setup with a hollow ring part and 3D Adaptive roughing operations comparing filled versus unfilled model silhouette through-holes",
        given_hollow_ring_silhouette_fill_holes,
    );
    reg.then(
        "filling through-holes machines inside the central through-hole void cleanly while keeping through-holes unfilled skips the interior void",
        then_hollow_ring_fill_holes_toggles_interior_machining,
    );

    reg.given(
        "a setup with a concave waisted part inside extended raw stock configured with model bounding-box facing and 3D Adaptive roughing operations",
        given_wavy_bar_model_bounding_box_ops,
    );
    reg.then(
        "the model bounding-box boundary applies signed per-side offsets, clears the concave exterior bays, stops short of the extended stock ends, and simulates cleanly",
        then_model_bounding_box_offsets_and_bay_clearing,
    );

    reg.given(
        "a setup with a concave waisted part and a 3D Adaptive roughing operation whose negative model bounding-box offsets collapse the machining region",
        given_wavy_bar_collapsed_model_bounding_box,
    );
    reg.then(
        "the collapsed model bounding-box boundary emits a clear diagnostic warning and produces no invalid cutting passes",
        then_collapsed_model_bounding_box_warns_safely,
    );

    reg.given(
        "a setup with an overhanging wall part and 3D lollipop undercut operations restricted to a selected machining boundary with tool inside and tool outside containment",
        given_undercut3d_selected_regions,
    );
    reg.then(
        "3D undercut passes stay strictly within each configured containment boundary and simulate cleanly in volumetric stock simulation",
        then_undercut3d_respects_selected_regions_and_sim,
    );

    reg.given(
        "a setup with a machined plate part and auto-detected 3D edge deburring operations comparing full part coverage against a half-part selected machining boundary",
        given_deburr3d_selected_regions,
    );
    reg.then(
        "the restricted 3D edge deburring toolpath chamfers only sharp edges inside the selected boundary and simulates without crashes or gouges",
        then_deburr3d_restricted_to_selected_boundary_and_sim,
    );

    reg.given(
        "a setup with an L-shaped part featuring a raised boss and a facing operation bound to the L-shaped region around the boss",
        given_facing_l_shape_with_raised_boss,
    );
    reg.then(
        "the facing toolpath clears the L-shaped deck to target depth while leaving the raised boss and empty quadrant untouched with zero crashes or gouges",
        then_facing_l_shape_avoids_boss_and_missing_quadrant,
    );

    reg.given(
        "a pure-2D setup with rectangular pocket operations comparing closed containment against treating the outer boundary as open",
        given_pocket2d_closed_vs_open_outer_boundary,
    );
    reg.then(
        "the closed 2D pocket stays strictly inside the pocket boundary while the open-boundary 2D pockets approach from outside the boundary",
        then_pocket2d_open_approaches_outside_closed_stays_inside,
    );

    reg.given(
        "a setup with an inside-out 2D Pocket operation around a central island whose channel width leaves a narrow stepover remainder",
        given_inside_out_island_pocket_thin_leaf,
    );
    reg.then(
        "the inside-out island pocket enters via a helical ramp and keeps every cutting pass clear of the central island",
        then_inside_out_island_pocket_helical_and_clear,
    );

    reg.given(
        "a setup with a pocketed part containing an internal circular island roughed by a larger endmill and rest-machined by a smaller 2D Adaptive endmill",
        given_adaptive2d_rest_circular_island,
    );
    reg.then(
        "the rest-machined 2D Adaptive operation emits finishing arcs that remove the remaining radial stock around the circular island",
        then_adaptive2d_rest_finishes_circular_island,
    );

    reg.given(
        "a setup with an open-chain 2D contour operation configured with a positive open-chain tangential extension",
        given_contour2d_open_chain_extension,
    );
    reg.then(
        "the open-chain 2D contour cutting pass extends tangentially beyond both original endpoints by the generated extension distance",
        then_contour2d_extends_tangentially,
    );

    reg.given(
        "a setup with an oversized open-chain 2D contour operation extending past raw stock with clip to stock bounds enabled",
        given_contour2d_clip_to_stock_bounds,
    );
    reg.then(
        "the clipped 2D contour cutting pass trims cleanly to the raw stock footprint without overtravel",
        then_contour2d_clips_to_stock_bounds,
    );

    // ── File 2: behavior/cam/overhang_and_reach_protection.feature ─────────────────────────────
    reg.given(
        "a setup with an overhanging T-flange part machined by 3D Adaptive roughing and 3D waterline operations using a reduced-flute wider-shank cutter",
        given_overhang_tflange_wider_shank,
    );
    reg.then(
        "both 3-axis operations emit shank reach-limit warnings and simulate with zero shank rubs, holder collisions, gouges, or rapid crashes",
        then_overhang_wider_shank_warns_and_sim_clean,
    );

    reg.given(
        "a setup with a tall overhanging T-flange part machined by 3D Adaptive roughing and 3D waterline operations using a limited-stickout cutter",
        given_overhang_tflange_limited_stickout,
    );
    reg.then(
        "both 3-axis operations emit holder reach-limit warnings and simulate with zero holder collisions, gouges, or rapid crashes",
        then_overhang_limited_stickout_warns_and_sim_clean,
    );

    reg.given(
        "a setup with an overhanging bridge part and lower-shelf facing, pocket, contour, and drilling operations comparing default overhang warnings against overhang avoidance",
        given_overhang_bridge_25d_ops,
    );
    reg.then(
        "the default 2.5D operations emit overhang warnings while the overhang-avoiding operations skip occluded holes and simulate with zero gouges or holder collisions",
        then_overhang_bridge_25d_warns_and_avoids_cleanly,
    );

    reg.given(
        "a setup with a standard non-overhanging prismatic bracket configured with facing, pocket, contour, drilling, and edge chamfering operations",
        given_prismatic_bracket_25d_ops,
    );
    reg.then(
        "none of the standard prismatic 2.5D operations emit false overhang warnings",
        then_prismatic_bracket_emits_zero_overhang_warnings,
    );

    // ── File 3: behavior/cam/undercut_and_thread_verification.feature ──────────────────────────
    reg.given(
        "a setup with an overhanging flange part and an auto-detected lollipop 3D edge deburring operation with underside back-chamfering enabled",
        given_lollipop_underside_deburr_setup,
    );
    reg.when(
        "I run volumetric 3D stock simulation on the machined part",
        when_run_volumetric_sim_on_machined_part,
    );
    reg.then(
        "the lollipop deburring toolpath machines the underside overhang rims and removes measurable bevel material with zero critical diagnostics",
        then_lollipop_underside_deburr_clean,
    );

    reg.given(
        "a setup with a machined plate part and an auto-detected 3D edge deburring operation configured to exclude vertical walls and smooth fillets",
        given_auto_detect_sharp_edges_deburr_setup,
    );
    reg.then(
        "the auto-detected 3D deburring toolpath cuts only sharp horizontal upper edges at the configured chamfer depth with zero critical diagnostics",
        then_auto_detect_sharp_edges_clean,
    );

    reg.given(
        "a setup with a sloped overhanging underside wall and a 3D lollipop undercut operation configured with positive neck clearance",
        given_lollipop_undercut_neck_clipping_setup,
    );
    reg.then(
        "the 3D lollipop undercut passes preserve neck clearance beneath the overhanging lip, enter and exit in open air, and carve the undercut cavity while leaving the roof intact with zero critical diagnostics",
        then_lollipop_undercut_neck_clipping_verified,
    );

    reg.given(
        "a setup with a machined plate part containing a cylindrical bore drilled to pilot size and followed by internal helical thread milling",
        given_pre_drilled_step_hole_thread_mill_setup,
    );
    reg.then(
        "simulating the pre-drilled helical thread milling sequence reports zero critical, gouge, or flute-reach diagnostics",
        then_pre_drilled_thread_mill_zero_diagnostics,
    );

    reg.given(
        "a setup with solid raw stock testing an un-drilled thread mill plunge and an over-depth thread mill exceeding cutter neck reach",
        given_thread_mill_fault_injection_setup,
    );
    reg.when(
        "I simulate both fault-injected helical thread milling sequences",
        when_simulate_thread_mill_fault_sequences,
    );
    reg.then(
        "plunging a thread mill into solid stock reports a critical unsafe plunge diagnostic",
        then_thread_mill_no_pilot_flags_unsafe_plunge,
    );
    reg.then(
        "threading deeper than cutter neck reach reports a flute-reach diagnostic",
        then_thread_mill_too_deep_flags_flute_reach,
    );

    reg.given(
        "a setup with raw stock containing T-slot and dovetail undercut operations without a preceding entry throat pre-slot",
        given_undercut_missing_preslot_setup,
    );
    reg.then(
        "volumetric stock simulation flags critical neck-reach collisions on both the T-slot and dovetail undercut operations",
        then_undercut_missing_preslot_flags_neck_collisions,
    );
}

// ── Shared Geometry, Tool, and Project Helpers ───────────────────────────────────────────────────

fn encode_binary_stl(tris: &[[DVec3; 3]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(84 + tris.len() * 50);
    out.extend_from_slice(&[0u8; 80]);
    out.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for &[a, b, c] in tris {
        let n = (b - a).cross(c - a).normalize_or_zero();
        for v in [n, a, b, c] {
            out.extend_from_slice(&(v.x as f32).to_le_bytes());
            out.extend_from_slice(&(v.y as f32).to_le_bytes());
            out.extend_from_slice(&(v.z as f32).to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out
}

fn push_box_tris(tris: &mut Vec<[DVec3; 3]>, x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) {
    let v = [
        DVec3::new(x0, y0, z0),
        DVec3::new(x1, y0, z0),
        DVec3::new(x1, y1, z0),
        DVec3::new(x0, y1, z0),
        DVec3::new(x0, y0, z1),
        DVec3::new(x1, y0, z1),
        DVec3::new(x1, y1, z1),
        DVec3::new(x0, y1, z1),
    ];
    let quads = [
        [0, 3, 2, 1], // -Z
        [4, 5, 6, 7], // +Z
        [0, 1, 5, 4], // -Y
        [2, 3, 7, 6], // +Y
        [0, 4, 7, 3], // -X
        [1, 2, 6, 5], // +X
    ];
    for [a, b, c, d] in quads {
        tris.push([v[a], v[b], v[c]]);
        tris.push([v[a], v[c], v[d]]);
    }
}

fn build_circular_dome_boss_stl(radius_mm: f64, base_h: f64) -> Vec<u8> {
    let n_theta = 72usize;
    let n_phi = 18usize;
    let mut tris: Vec<[DVec3; 3]> = Vec::new();
    let center_bot = DVec3::new(0.0, 0.0, 0.0);
    for i in 0..n_theta {
        let a0 = std::f64::consts::TAU * (i as f64) / (n_theta as f64);
        let a1 = std::f64::consts::TAU * ((i + 1) as f64) / (n_theta as f64);
        let p0 = DVec3::new(radius_mm * a0.cos(), radius_mm * a0.sin(), 0.0);
        let p1 = DVec3::new(radius_mm * a1.cos(), radius_mm * a1.sin(), 0.0);
        tris.push([center_bot, p1, p0]);
        let q0 = DVec3::new(p0.x, p0.y, base_h);
        let q1 = DVec3::new(p1.x, p1.y, base_h);
        tris.push([p0, p1, q1]);
        tris.push([p0, q1, q0]);
    }
    for ip in 0..n_phi {
        let phi0 = std::f64::consts::FRAC_PI_2 * (ip as f64) / (n_phi as f64);
        let phi1 = std::f64::consts::FRAC_PI_2 * ((ip + 1) as f64) / (n_phi as f64);
        let r0 = radius_mm * phi0.cos();
        let z0 = base_h + radius_mm * phi0.sin();
        let r1 = radius_mm * phi1.cos();
        let z1 = base_h + radius_mm * phi1.sin();
        for it in 0..n_theta {
            let a0 = std::f64::consts::TAU * (it as f64) / (n_theta as f64);
            let a1 = std::f64::consts::TAU * ((it + 1) as f64) / (n_theta as f64);
            let p00 = DVec3::new(r0 * a0.cos(), r0 * a0.sin(), z0);
            let p10 = DVec3::new(r0 * a1.cos(), r0 * a1.sin(), z0);
            let p11 = DVec3::new(r1 * a1.cos(), r1 * a1.sin(), z1);
            let p01 = DVec3::new(r1 * a0.cos(), r1 * a0.sin(), z1);
            if ip + 1 == n_phi {
                let apex = DVec3::new(0.0, 0.0, base_h + radius_mm);
                tris.push([p00, p10, apex]);
            } else {
                tris.push([p00, p10, p11]);
                tris.push([p00, p11, p01]);
            }
        }
    }
    encode_binary_stl(&tris)
}

fn build_hollow_ring_stl(r_outer: f64, r_inner: f64, height: f64) -> Vec<u8> {
    let segs = 48usize;
    let mut tris = Vec::new();
    for i in 0..segs {
        let a0 = (i as f64 / segs as f64) * std::f64::consts::TAU;
        let a1 = ((i + 1) as f64 / segs as f64) * std::f64::consts::TAU;
        let (c0, s0) = (a0.cos(), a0.sin());
        let (c1, s1) = (a1.cos(), a1.sin());
        let ob0 = DVec3::new(r_outer * c0, r_outer * s0, 0.0);
        let ob1 = DVec3::new(r_outer * c1, r_outer * s1, 0.0);
        let ot0 = DVec3::new(r_outer * c0, r_outer * s0, height);
        let ot1 = DVec3::new(r_outer * c1, r_outer * s1, height);
        let ib0 = DVec3::new(r_inner * c0, r_inner * s0, 0.0);
        let ib1 = DVec3::new(r_inner * c1, r_inner * s1, 0.0);
        let it0 = DVec3::new(r_inner * c0, r_inner * s0, height);
        let it1 = DVec3::new(r_inner * c1, r_inner * s1, height);
        tris.push([ob0, ob1, ot1]);
        tris.push([ob0, ot1, ot0]);
        tris.push([ib0, it1, ib1]);
        tris.push([ib0, it0, it1]);
        tris.push([it0, ot0, ot1]);
        tris.push([it0, ot1, it1]);
        tris.push([ib0, ob1, ob0]);
        tris.push([ib0, ib1, ob1]);
    }
    encode_binary_stl(&tris)
}

fn build_wavy_concave_bar_stl(half_x: f64, y_end: f64, bay_depth: f64, height: f64) -> Vec<u8> {
    let steps = 40usize;
    let y_at = |x: f64| -> f64 {
        let u = (x / half_x).clamp(-1.0, 1.0);
        let c = (0.5 * std::f64::consts::PI * u).cos();
        (y_end - bay_depth * c * c).max(2.0)
    };
    let mut tris: Vec<[DVec3; 3]> = Vec::new();
    for i in 0..steps {
        let x0 = -half_x + (2.0 * half_x) * (i as f64 / steps as f64);
        let x1 = -half_x + (2.0 * half_x) * ((i + 1) as f64 / steps as f64);
        let y0 = y_at(x0);
        let y1 = y_at(x1);
        let b0n = DVec3::new(x0, -y0, 0.0);
        let b1n = DVec3::new(x1, -y1, 0.0);
        let b0p = DVec3::new(x0, y0, 0.0);
        let b1p = DVec3::new(x1, y1, 0.0);
        let t0n = DVec3::new(x0, -y0, height);
        let t1n = DVec3::new(x1, -y1, height);
        let t0p = DVec3::new(x0, y0, height);
        let t1p = DVec3::new(x1, y1, height);
        tris.push([t0n, t1n, t1p]);
        tris.push([t0n, t1p, t0p]);
        tris.push([b0n, b1p, b1n]);
        tris.push([b0n, b0p, b1p]);
        tris.push([b0n, b1n, t1n]);
        tris.push([b0n, t1n, t0n]);
        tris.push([b1p, b0p, t0p]);
        tris.push([b1p, t0p, t1p]);
    }
    let y_neg = y_at(-half_x);
    let nb0 = DVec3::new(-half_x, -y_neg, 0.0);
    let nb1 = DVec3::new(-half_x, y_neg, 0.0);
    let nt0 = DVec3::new(-half_x, -y_neg, height);
    let nt1 = DVec3::new(-half_x, y_neg, height);
    tris.push([nb0, nt0, nt1]);
    tris.push([nb0, nt1, nb1]);

    let y_pos = y_at(half_x);
    let pb0 = DVec3::new(half_x, -y_pos, 0.0);
    let pb1 = DVec3::new(half_x, y_pos, 0.0);
    let pt0 = DVec3::new(half_x, -y_pos, height);
    let pt1 = DVec3::new(half_x, y_pos, height);
    tris.push([pb0, pb1, pt1]);
    tris.push([pb0, pt1, pt0]);

    encode_binary_stl(&tris)
}

fn build_extruded_yz_prism_stl(
    prof_yz: &[(f64, f64)],
    x0: f64,
    x1: f64,
    cap_yz: (f64, f64),
) -> Vec<u8> {
    let mut tris: Vec<[DVec3; 3]> = Vec::new();
    let n = prof_yz.len();
    for i in 0..n {
        let (ya, za) = prof_yz[i];
        let (yb, zb) = prof_yz[(i + 1) % n];
        tris.push([
            DVec3::new(x0, ya, za),
            DVec3::new(x0, yb, zb),
            DVec3::new(x1, yb, zb),
        ]);
        tris.push([
            DVec3::new(x0, ya, za),
            DVec3::new(x1, yb, zb),
            DVec3::new(x1, ya, za),
        ]);
    }
    let c0 = DVec3::new(x0, cap_yz.0, cap_yz.1);
    let c1 = DVec3::new(x1, cap_yz.0, cap_yz.1);
    for i in 0..n {
        let (ya, za) = prof_yz[i];
        let (yb, zb) = prof_yz[(i + 1) % n];
        tris.push([c0, DVec3::new(x0, yb, zb), DVec3::new(x0, ya, za)]);
        tris.push([c1, DVec3::new(x1, ya, za), DVec3::new(x1, yb, zb)]);
    }
    encode_binary_stl(&tris)
}

fn build_overhanging_t_flange_stl(roof_top_z: f64) -> Vec<u8> {
    let mut tris = Vec::new();
    push_box_tris(&mut tris, -22.0, -16.0, 0.0, 22.0, 16.0, 2.0);
    push_box_tris(&mut tris, -4.0, -4.0, 2.0, 4.0, 4.0, 10.0);
    push_box_tris(&mut tris, -12.0, -8.0, 10.0, 12.0, 8.0, roof_top_z);
    encode_binary_stl(&tris)
}

fn build_stepped_overhanging_bridge_stl(bridge_half_y: f64) -> Vec<u8> {
    let mut tris = Vec::new();
    push_box_tris(&mut tris, -24.0, -18.0, 0.0, 24.0, 18.0, 4.0);
    push_box_tris(&mut tris, -24.0, -18.0, 4.0, -18.0, 18.0, 20.0);
    push_box_tris(&mut tris, 18.0, -18.0, 4.0, 24.0, 18.0, 20.0);
    push_box_tris(
        &mut tris,
        -18.0,
        -bridge_half_y,
        14.0,
        18.0,
        bridge_half_y,
        20.0,
    );
    encode_binary_stl(&tris)
}

fn make_rect_sketch(
    sketch_id: &str,
    setup_id: &str,
    cx: f64,
    cy: f64,
    w: f64,
    h: f64,
) -> SketchLayer {
    let mut sk = SketchLayer::new(sketch_id, "Boundary Sketch", setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "rect_1".to_string(),
        name: "Boundary Rect".to_string(),
        is_construction: false,
        sub_layer: Some("DEFAULT".to_string()),
        entity: SketchEntity::Rectangle {
            x: ParamLength::from_mm(cx),
            y: ParamLength::from_mm(cy),
            width: ParamLength::from_mm(w),
            height: ParamLength::from_mm(h),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
            anchor: RectAnchorMode::Center,
        },
    });
    sk.rebuild_regions(None);
    sk
}

fn rect_ccw_poly(cx: f64, cy: f64, w: f64, h: f64) -> ArcPolyline2D {
    let hx = 0.5 * w;
    let hy = 0.5 * h;
    let pts = [
        DVec2::new(cx - hx, cy - hy),
        DVec2::new(cx + hx, cy - hy),
        DVec2::new(cx + hx, cy + hy),
        DVec2::new(cx - hx, cy + hy),
    ];
    ArcPolyline2D {
        segments: vec![
            ArcSegment2D::Line {
                start: pts[0],
                end: pts[1],
            },
            ArcSegment2D::Line {
                start: pts[1],
                end: pts[2],
            },
            ArcSegment2D::Line {
                start: pts[2],
                end: pts[3],
            },
            ArcSegment2D::Line {
                start: pts[3],
                end: pts[0],
            },
        ],
        closed: true,
    }
}

fn make_flat_tool(
    id: &str,
    tool_number: u32,
    cutting_d: f64,
    flute_len: f64,
    shank_d: f64,
    stickout: f64,
) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("Flat {cutting_d:.1}mm / Shank {shank_d:.1}mm"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: stickout,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm: cutting_d,
            flute_length_mm: flute_len,
            overall_length_mm: (stickout + 25.0).max(55.0),
            shank_diameter_mm: shank_d,
            flutes: 3,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al6061",
            name: "Aluminum 6061",
            material: "Aluminum 6061",
            diameter_mm: cutting_d,
            flutes: 3,
            surface_speed_m_min: 180.0,
            chipload_mm_tooth: 0.025,
            default_stepdown_mm: 2.0,
            default_stepover_mm: (cutting_d * 0.4).max(0.5),
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

fn make_ball_tool(id: &str, tool_number: u32, diameter_mm: f64, stickout: f64) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("Ball {diameter_mm:.1}mm"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: stickout,
        geometry: CutterGeometry::BallEndmill {
            diameter_mm,
            flute_length_mm: 22.0,
            overall_length_mm: (stickout + 25.0).max(60.0),
            shank_diameter_mm: diameter_mm,
            flutes: 2,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al6061_ball",
            name: "Aluminum 6061 - Ball",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 2,
            surface_speed_m_min: 200.0,
            chipload_mm_tooth: 0.025,
            default_stepdown_mm: 2.0,
            default_stepover_mm: 1.5,
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

fn make_drill_tool(id: &str, tool_number: u32, diameter_mm: f64, flute_len: f64) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("Twist Drill {diameter_mm:.1}mm"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: flute_len + 8.0,
        geometry: CutterGeometry::TwistDrill {
            diameter_mm,
            point_angle_deg: 118.0,
            flute_length_mm: flute_len,
            overall_length_mm: flute_len + 26.0,
            shank_diameter_mm: diameter_mm,
            flutes: 2,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al6061_drill",
            name: "Aluminum 6061 - Drill",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 2,
            surface_speed_m_min: 90.0,
            chipload_mm_tooth: 0.05,
            default_stepdown_mm: 3.0,
            default_stepover_mm: 0.0,
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

fn project_with_model(name: &str, model_file: &str, bytes: &[u8], setup: Setup) -> ProjectDocument {
    let mut project = ProjectDocument::new(name);
    let sha = compute_sha256_hex(bytes);
    project
        .models
        .push(ModelEntry::new("model_1", model_file, &sha));
    project.setups = vec![setup];
    project
}

fn cached_tp(
    world: &BddWorld,
    setup_idx: usize,
    op_idx: usize,
    label: &str,
) -> Result<std::sync::Arc<GeneratedToolpath>, StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let (_, tp) = world
        .toolpath_cache
        .get_for_operation(project, setup_idx, op_idx, world.cad_revision)
        .ok_or_else(|| StepError::MissingState(format!("cached toolpath '{label}'")))?;
    Ok(tp)
}

fn seg_role(seg: &ToolpathSegment3D) -> Option<MotionRole> {
    match seg.motion {
        SegmentMotion3D::Rapid => None,
        SegmentMotion3D::Linear { role, .. } | SegmentMotion3D::Arc { role, .. } => Some(role),
    }
}

fn is_cut_or_finish_motion(seg: &ToolpathSegment3D) -> bool {
    matches!(
        seg.motion,
        SegmentMotion3D::Linear {
            role: MotionRole::Cut | MotionRole::FinishCut,
            ..
        } | SegmentMotion3D::Arc {
            role: MotionRole::Cut | MotionRole::FinishCut,
            ..
        }
    )
}

fn max_non_rapid_xy(tp: &GeneratedToolpath) -> f64 {
    tp.segments_wcs
        .iter()
        .filter(|s| !matches!(s.motion, SegmentMotion3D::Rapid))
        .map(|s| {
            s.start_wcs
                .x
                .abs()
                .max(s.start_wcs.y.abs())
                .max(s.end_wcs.x.abs())
                .max(s.end_wcs.y.abs())
        })
        .fold(0.0_f64, f64::max)
}

// ── Public Assertion Verifiers (Unit-Tested Negatively Below) ────────────────────────────────────

/// Verifies every non-rapid segment stays within radial bound `max_r_mm` (eliminating corner air-cuts).
pub fn verify_toolpath_within_radius(
    tp: &GeneratedToolpath,
    max_r_mm: f64,
    label: &str,
) -> Result<(), StepError> {
    if tp.segments_wcs.len() <= 10 {
        return Err(StepError::Assertion(format!(
            "{label}: expected > 10 toolpath segments, got {}",
            tp.segments_wcs.len()
        )));
    }
    for seg in &tp.segments_wcs {
        if !matches!(seg.motion, SegmentMotion3D::Rapid) {
            let r_s = seg.start_wcs.x.hypot(seg.start_wcs.y);
            let r_e = seg.end_wcs.x.hypot(seg.end_wcs.y);
            if r_s > max_r_mm || r_e > max_r_mm {
                return Err(StepError::Assertion(format!(
                    "{label}: cutting move escaped circular bound max_r={max_r_mm:.2} mm (r_s={r_s:.2}, r_e={r_e:.2})"
                )));
            }
        }
    }
    Ok(())
}

/// Verifies `tp.warnings` contains at least one message matching every required substring.
pub fn verify_toolpath_has_warning_containing(
    tp: &GeneratedToolpath,
    needles: &[&str],
    label: &str,
) -> Result<(), StepError> {
    let matched = tp
        .warnings
        .iter()
        .any(|w| needles.iter().all(|n| w.contains(n)));
    if !matched {
        return Err(StepError::Assertion(format!(
            "{label}: expected warning containing {needles:?}, got {:?}",
            tp.warnings
        )));
    }
    Ok(())
}

/// Verifies all cutting segments have X coordinates within `[min_x_mm, max_x_mm]`.
pub fn verify_cut_x_span_within(
    tp: &GeneratedToolpath,
    min_x_mm: f64,
    max_x_mm: f64,
    label: &str,
) -> Result<(f64, f64), StepError> {
    let (mut obs_min, mut obs_max) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut count = 0usize;
    for seg in &tp.segments_wcs {
        if is_cut_or_finish_motion(seg) {
            count += 1;
            obs_min = obs_min.min(seg.start_wcs.x).min(seg.end_wcs.x);
            obs_max = obs_max.max(seg.start_wcs.x).max(seg.end_wcs.x);
        }
    }
    if count == 0 {
        return Err(StepError::Assertion(format!(
            "{label}: expected cutting moves, got 0"
        )));
    }
    if obs_min < min_x_mm || obs_max > max_x_mm {
        return Err(StepError::Assertion(format!(
            "{label}: cut X span [{obs_min:.3}, {obs_max:.3}] escaped allowed [{min_x_mm:.3}, {max_x_mm:.3}]"
        )));
    }
    Ok((obs_min, obs_max))
}

/// Verifies every lollipop undercut cutting segment preserves neck clearance `y >= lip_y + r_neck + neck_clr`
/// and every vertical move stays in open air `y >= lip_y + r_sphere + neck_clr`.
pub fn verify_lollipop_neck_clipping_and_open_air(
    tp: &GeneratedToolpath,
    lip_y_mm: f64,
    r_sphere_mm: f64,
    r_neck_mm: f64,
    neck_clr_mm: f64,
) -> Result<(), StepError> {
    let min_allowed_cut_y = lip_y_mm + r_neck_mm + neck_clr_mm - 0.02;
    let min_allowed_vert_y = lip_y_mm + r_sphere_mm + neck_clr_mm - 0.02;
    let mut cut_count = 0usize;
    for seg in &tp.segments_wcs {
        if is_cut_or_finish_motion(seg) {
            cut_count += 1;
            if seg.start_wcs.y < min_allowed_cut_y || seg.end_wcs.y < min_allowed_cut_y {
                return Err(StepError::Assertion(format!(
                    "neck-clearance clipping violated: lip at Y={lip_y_mm:.2} requires cut Y >= {min_allowed_cut_y:.3}, got ({:.3} -> {:.3})",
                    seg.start_wcs.y, seg.end_wcs.y
                )));
            }
        }
        if (seg.end_wcs.z - seg.start_wcs.z).abs() > 1e-4 && seg.start_wcs.y < min_allowed_vert_y {
            return Err(StepError::Assertion(format!(
                "vertical plunge/retract must occur in open air past overhang lip (Y >= {min_allowed_vert_y:.3}), got Y={:.3}",
                seg.start_wcs.y
            )));
        }
    }
    if cut_count < 5 {
        return Err(StepError::Assertion(format!(
            "expected >= 5 undercut cutting moves, got {cut_count}"
        )));
    }
    Ok(())
}

/// Verifies `sim` contains zero diagnostics of any kind in `forbidden_kinds`.
pub fn verify_sim_has_none_of_kinds(
    sim: &SetupSimulationResult,
    forbidden_kinds: &[SimIssueKind],
    label: &str,
) -> Result<(), StepError> {
    let bad: Vec<_> = sim
        .diagnostics
        .iter()
        .filter(|d| forbidden_kinds.contains(&d.kind))
        .collect();
    if !bad.is_empty() {
        return Err(StepError::Assertion(format!(
            "{label}: unexpected simulation diagnostics ({} found): {bad:#?}",
            bad.len()
        )));
    }
    Ok(())
}

/// Verifies `sim` reports a diagnostic of `kind` (and optional `severity` and `op_id`).
pub fn verify_sim_reports_issue(
    sim: &SetupSimulationResult,
    kind: SimIssueKind,
    severity: Option<SimSeverity>,
    op_id: Option<&str>,
    label: &str,
) -> Result<(), StepError> {
    let found = sim.diagnostics.iter().any(|d| {
        d.kind == kind
            && severity.is_none_or(|s| d.severity == s)
            && op_id.is_none_or(|id| d.op_id == id)
    });
    if !found {
        return Err(StepError::Assertion(format!(
            "{label}: expected diagnostic kind={kind:?} severity={severity:?} op_id={op_id:?}, got: {:#?}",
            sim.diagnostics
        )));
    }
    Ok(())
}

// ── Scenario 1: Circular Dome ModelSilhouette ────────────────────────────────────────────────────

fn given_circular_dome_silhouette_finishing(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_circular_dome_silhouette_finishing")?;
    let radius = world.rng.f64_step("dome_radius_mm", 18.0, 22.0, 1.0);
    let base_h = world.rng.f64_step("dome_base_h_mm", 5.0, 7.0, 1.0);
    let stl = build_circular_dome_boss_stl(radius, base_h);
    let doc = load_mesh_cad_document("circular_dome.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load dome STL: {e}")))?;

    let mut setup = Setup::new("s_circ", "Circular Dome Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        symmetric_xy: true,
        side_pos_x: ParamLength::from_mm(4.0),
        side_neg_x: ParamLength::from_mm(4.0),
        side_pos_y: ParamLength::from_mm(4.0),
        side_neg_y: ParamLength::from_mm(4.0),
        top_offset_z: ParamLength::from_mm(0.5),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(radius + base_h + 0.5),
        round_increment_mm: None,
    };

    let ball_6 = make_ball_tool("t_ball_6", 1, 6.0, 32.0);
    let mut op_par = Operation::new("op_par", "Parallel Circular", OperationKind::Parallel3D);
    op_par.tool_id = Some(ball_6.id.clone());
    op_par.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -(radius - 2.0));
    if let StrategyParams::Parallel3D(p) = op_par.strategy_mut() {
        p.boundary = MachiningBoundaryConfig::new(
            MachiningBoundaryMode::ModelSilhouette,
            ToolContainmentMode::ToolInsideBoundary,
            0.0,
        );
        p.use_cusp_height = false;
        p.stepover = ParamLength::from_mm(2.0);
        p.cut_direction = ParallelCutDirection::ZigZag;
    }

    let mut op_sc = Operation::new("op_sc", "Scallop Circular", OperationKind::Scallop3D);
    op_sc.tool_id = Some(ball_6.id.clone());
    op_sc.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -(radius - 2.0));
    if let StrategyParams::Scallop3D(p) = op_sc.strategy_mut() {
        p.boundary = MachiningBoundaryConfig::new(
            MachiningBoundaryMode::ModelSilhouette,
            ToolContainmentMode::ToolInsideBoundary,
            0.0,
        );
        p.cusp_height = ParamLength::from_mm(0.15);
        p.max_stepover = ParamLength::from_mm(2.0);
        p.min_stepover = ParamLength::from_mm(0.5);
    }

    setup.operations.push(op_par);
    setup.operations.push(op_sc);

    let mut project = project_with_model("Circular Dome", "circular_dome.stl", &stl, setup);
    project.ensure_tool_embedded(&ball_6);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_bounds_mig.dome_radius_mm = radius;
    world.cam_bounds_mig.dome_tool_r_mm = 3.0;
    Ok(())
}

fn then_circular_silhouette_no_corner_air_cuts(world: &mut BddWorld) -> Result<(), StepError> {
    let radius = world.cam_bounds_mig.dome_radius_mm;
    let tool_r = world.cam_bounds_mig.dome_tool_r_mm;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let resolved = project.setups[0]
        .resolve_immutable(doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve dome setup: {e}")))?;
    let surface = SurfaceMesh3D::from_cad_document(doc, &[], &resolved.frame);
    let empty_sel = ExtractedSelectionSummary::default();

    let res_sil = resolve_3d_containment_region_detailed(
        &surface,
        &resolved,
        &empty_sel,
        MachiningBoundaryMode::ModelSilhouette,
        ToolContainmentMode::ToolCenterOnBoundary,
        0.0,
        tool_r,
    );
    if !res_sil.warnings.is_empty() {
        return Err(StepError::Assertion(format!(
            "ModelSilhouette unexpectedly warned: {:?}",
            res_sil.warnings
        )));
    }
    let expected_area = std::f64::consts::PI * radius * radius;
    let actual_area = res_sil.nominal_region.total_area_mm2();
    let rel_err = (actual_area - expected_area).abs() / expected_area;
    if rel_err >= 0.02 {
        return Err(StepError::Assertion(format!(
            "ModelSilhouette area ({actual_area:.1} mm²) differs from πR² ({expected_area:.1} mm²) by {:.2}%",
            rel_err * 100.0
        )));
    }
    let corner_xy = 0.9 * radius;
    for corner in [
        DVec2::new(corner_xy, corner_xy),
        DVec2::new(-corner_xy, corner_xy),
        DVec2::new(corner_xy, -corner_xy),
        DVec2::new(-corner_xy, -corner_xy),
    ] {
        if res_sil.nominal_region.contains_point(corner) {
            return Err(StepError::Assertion(format!(
                "empty AABB corner {corner:?} must lie outside circular ModelSilhouette"
            )));
        }
    }

    let tp_par = cached_tp(world, 0, 0, "op_par")?;
    let tp_sc = cached_tp(world, 0, 1, "op_sc")?;
    let max_r_par = radius - tool_r + 0.35;
    verify_toolpath_within_radius(&tp_par, max_r_par, "Parallel3D ModelSilhouette")?;
    verify_toolpath_within_radius(&tp_sc, max_r_par + 0.3, "Scallop3D ModelSilhouette")?;

    let sim = world
        .sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("sim_results".to_string()))?;
    if sim.critical_error_count() != 0 {
        return Err(StepError::Assertion(format!(
            "Circular dome Parallel3D + Scallop3D had {} critical errors: {:#?}",
            sim.critical_error_count(),
            sim.diagnostics
        )));
    }
    Ok(())
}

// ── Scenario 2: Empty SelectedRegions Fallback Warning ───────────────────────────────────────────

fn given_circular_dome_empty_selected_regions(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_circular_dome_empty_selected_regions")?;
    let radius = world.rng.f64_step("warn_dome_radius_mm", 16.0, 22.0, 1.0);
    let stl = build_circular_dome_boss_stl(radius, 6.0);
    let doc = load_mesh_cad_document(
        "circular_dome_warn.stl",
        &stl,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load dome STL: {e}")))?;

    let mut setup = Setup::new("s_warn", "Empty SelectedRegions Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        symmetric_xy: true,
        side_pos_x: ParamLength::from_mm(4.0),
        side_neg_x: ParamLength::from_mm(4.0),
        side_pos_y: ParamLength::from_mm(4.0),
        side_neg_y: ParamLength::from_mm(4.0),
        top_offset_z: ParamLength::from_mm(0.5),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(radius + 6.5),
        round_increment_mm: None,
    };

    let ball_6 = make_ball_tool("t_ball_warn", 1, 6.0, 32.0);
    let mut op_warn = Operation::new("op_warn", "Parallel Empty Sel", OperationKind::Parallel3D);
    op_warn.tool_id = Some(ball_6.id.clone());
    op_warn.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -(radius - 2.0));
    if let StrategyParams::Parallel3D(p) = op_warn.strategy_mut() {
        p.boundary = MachiningBoundaryConfig::new(
            MachiningBoundaryMode::SelectedRegions,
            ToolContainmentMode::ToolInsideBoundary,
            0.0,
        );
        p.use_cusp_height = false;
        p.stepover = ParamLength::from_mm(2.5);
    }
    setup.operations.push(op_warn);

    let mut project = project_with_model("Dome Warn", "circular_dome_warn.stl", &stl, setup);
    project.ensure_tool_embedded(&ball_6);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    Ok(())
}

fn then_selected_regions_emits_fallback_warning(world: &mut BddWorld) -> Result<(), StepError> {
    let tp_warn = cached_tp(world, 0, 0, "op_warn")?;
    verify_toolpath_has_warning_containing(
        &tp_warn,
        &["Selected 2D Contours"],
        "Parallel3D empty SelectedRegions",
    )?;
    if tp_warn.segments_wcs.is_empty() {
        return Err(StepError::Assertion(
            "expected safe fallback passes after empty SelectedRegions warning".to_string(),
        ));
    }
    Ok(())
}

// ── Scenario 3: Adaptive3D Containment Modes, Negative Offset & Cylindrical Z Stock ──────────────

fn given_adaptive3d_containment_and_cylindrical_stock(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_in_process_only("given_adaptive3d_containment_and_cylindrical_stock")?;
    let radius = world.rng.f64_step("a3d_dome_r_mm", 15.0, 18.0, 1.0);
    let box_margin = world.rng.f64_step("a3d_box_margin_mm", 7.0, 9.0, 1.0);
    let neg_off = world.rng.f64_step("a3d_neg_offset_mm", 2.0, 3.0, 0.5);
    let cyl_margin = world.rng.f64_step("a3d_cyl_margin_mm", 5.0, 7.0, 1.0);
    let cyl_r = radius + cyl_margin;
    let cyl_off = world.rng.f64_step("a3d_cyl_offset_mm", 0.5, 1.5, 0.5);

    let stl = build_circular_dome_boss_stl(radius, 4.0);
    let doc = load_mesh_cad_document("boss_cyl.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load boss STL: {e}")))?;

    let flat_6 = make_flat_tool("t_flat_6", 1, 6.0, 22.0, 6.0, 30.0);

    // Setup 0 (active_setup_idx = 0): Cylindrical Z-axis stock (simulated via canonical stock sim step)
    let mut cyl_setup = Setup::new("s_cyl_z", "Cylindrical Z Stock", WorkOffsetSlot::G54);
    cyl_setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    cyl_setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::Z,
        diameter: ParamLength::from_mm(2.0 * cyl_r),
        length: ParamLength::from_mm(radius + 5.0),
        axial_top_offset: ParamLength::from_mm(0.5),
    };
    let mut op_cyl = Operation::new("op_a3d_cyl", "Adaptive3D Cyl Z", OperationKind::Adaptive3D);
    op_cyl.tool_id = Some(flat_6.id.clone());
    op_cyl.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -(radius - 2.0));
    op_cyl.passes.stock_to_leave_radial = ParamLength::from_mm(0.3);
    op_cyl.passes.stock_to_leave_axial = ParamLength::from_mm(0.2);
    if let StrategyParams::Adaptive3D(p) = op_cyl.strategy_mut() {
        p.boundary = MachiningBoundaryConfig::new(
            MachiningBoundaryMode::StockBox,
            ToolContainmentMode::ToolOutsideBoundary,
            cyl_off,
        );
        p.max_roughing_stepdown = ParamLength::from_mm(7.0);
        p.fine_stepdown = ParamLength::from_mm(3.5);
        p.adaptive.optimal_load = ParamLength::from_mm(2.0);
    }
    cyl_setup.operations.push(op_cyl);

    // Setup 1: Box stock comparing ToolInside, ToolCenter, ToolOutside, and negative offset
    let mut box_setup = Setup::new("s_box", "Box Stock", WorkOffsetSlot::G54);
    box_setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    box_setup.stock = StockConfig::RelativeBox {
        symmetric_xy: true,
        side_pos_x: ParamLength::from_mm(box_margin),
        side_neg_x: ParamLength::from_mm(box_margin),
        side_pos_y: ParamLength::from_mm(box_margin),
        side_neg_y: ParamLength::from_mm(box_margin),
        top_offset_z: ParamLength::from_mm(0.5),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(radius + 4.5),
        round_increment_mm: None,
    };
    let make_box_op = |id: &str, mode: ToolContainmentMode, offset_mm: f64| {
        let mut op = Operation::new(id, id, OperationKind::Adaptive3D);
        op.tool_id = Some(flat_6.id.clone());
        op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -12.0);
        op.passes.stock_to_leave_radial = ParamLength::from_mm(0.3);
        op.passes.stock_to_leave_axial = ParamLength::from_mm(0.2);
        if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
            p.boundary =
                MachiningBoundaryConfig::new(MachiningBoundaryMode::StockBox, mode, offset_mm);
            p.max_roughing_stepdown = ParamLength::from_mm(6.0);
            p.fine_stepdown = ParamLength::from_mm(3.0);
            p.adaptive.optimal_load = ParamLength::from_mm(2.0);
        }
        op
    };
    box_setup.operations.push(make_box_op(
        "op_in",
        ToolContainmentMode::ToolInsideBoundary,
        0.0,
    ));
    box_setup.operations.push(make_box_op(
        "op_ctr",
        ToolContainmentMode::ToolCenterOnBoundary,
        0.0,
    ));
    box_setup.operations.push(make_box_op(
        "op_out0",
        ToolContainmentMode::ToolOutsideBoundary,
        0.0,
    ));
    box_setup.operations.push(make_box_op(
        "op_neg",
        ToolContainmentMode::ToolCenterOnBoundary,
        -neg_off,
    ));

    let mut project = project_with_model("Adaptive3D Bounds", "boss_cyl.stl", &stl, cyl_setup);
    project.setups.push(box_setup);
    project.ensure_tool_embedded(&flat_6);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_bounds_mig.dome_radius_mm = radius;
    world.cam_bounds_mig.dome_tool_r_mm = 3.0;
    world.cam_bounds_mig.box_half_stock_mm = radius + box_margin;
    world.cam_bounds_mig.neg_offset_mm = neg_off;
    world.cam_bounds_mig.cyl_stock_r_mm = cyl_r;
    world.cam_bounds_mig.cyl_boundary_offset_mm = cyl_off;
    Ok(())
}

fn then_adaptive3d_honors_box_containment_and_negative_offset(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let half_stock = world.cam_bounds_mig.box_half_stock_mm;
    let tool_r = world.cam_bounds_mig.dome_tool_r_mm;
    let neg_off = world.cam_bounds_mig.neg_offset_mm;

    let tp_in = cached_tp(world, 1, 0, "op_in")?;
    let tp_ctr = cached_tp(world, 1, 1, "op_ctr")?;
    let tp_out0 = cached_tp(world, 1, 2, "op_out0")?;
    let tp_neg = cached_tp(world, 1, 3, "op_neg")?;
    let max_in = max_non_rapid_xy(&tp_in);
    let max_ctr = max_non_rapid_xy(&tp_ctr);
    let max_out0 = max_non_rapid_xy(&tp_out0);
    let max_neg = max_non_rapid_xy(&tp_neg);

    if max_in > half_stock - tool_r + 0.15 {
        return Err(StepError::Assertion(format!(
            "Adaptive3D ToolInside must stay <= {:.2}, got {max_in:.2}",
            half_stock - tool_r
        )));
    }
    if max_neg > half_stock - neg_off + 0.15 {
        return Err(StepError::Assertion(format!(
            "Adaptive3D negative offset (-{neg_off:.2}) must stay <= {:.2}, got {max_neg:.2}",
            half_stock - neg_off
        )));
    }
    if !(max_ctr <= half_stock + 0.15 && max_ctr > max_in + 1.5) {
        return Err(StepError::Assertion(format!(
            "Adaptive3D ToolCenter expected in ({:.2}, {:.2}], got {max_ctr:.2}",
            max_in + 1.5,
            half_stock
        )));
    }
    if !(max_out0 <= half_stock + tool_r + 0.15 && max_out0 > max_ctr + 1.5) {
        return Err(StepError::Assertion(format!(
            "Adaptive3D ToolOutside (offset=0) expected in ({:.2}, {:.2}], got {max_out0:.2}",
            max_ctr + 1.5,
            half_stock + tool_r
        )));
    }
    Ok(())
}

fn then_adaptive3d_honors_cylindrical_stock_and_sim(world: &mut BddWorld) -> Result<(), StepError> {
    let cyl_r = world.cam_bounds_mig.cyl_stock_r_mm;
    let tool_r = world.cam_bounds_mig.dome_tool_r_mm;
    let cyl_off = world.cam_bounds_mig.cyl_boundary_offset_mm;

    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let resolved_cyl = project.setups[0]
        .resolve_immutable(doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve cyl setup: {e}")))?;

    let cyl_reg = stock_xy_region(&resolved_cyl);
    let expected_area = std::f64::consts::PI * cyl_r * cyl_r;
    if (cyl_reg.total_area_mm2() - expected_area).abs() / expected_area >= 0.01 {
        return Err(StepError::Assertion(format!(
            "cylindrical stock XY area ({:.1}) does not match πR² ({expected_area:.1})",
            cyl_reg.total_area_mm2()
        )));
    }

    let tp_cyl = cached_tp(world, 0, 0, "op_a3d_cyl")?;
    let max_cyl_r = cyl_r + tool_r + cyl_off + 0.25;
    verify_toolpath_within_radius(&tp_cyl, max_cyl_r, "Adaptive3D Cylindrical Z-Stock")?;

    let sim = world
        .sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("sim_results".to_string()))?;
    if sim.critical_error_count() != 0 {
        return Err(StepError::Assertion(format!(
            "Cylindrical Z-stock Adaptive3D had {} critical errors: {:#?}",
            sim.critical_error_count(),
            sim.diagnostics
        )));
    }
    Ok(())
}

// ── Scenario 4: ModelSilhouette Fill Through-Holes Toggle ────────────────────────────────────────

fn given_hollow_ring_silhouette_fill_holes(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_hollow_ring_silhouette_fill_holes")?;
    let r_outer = world.rng.f64_step("ring_r_outer_mm", 22.0, 26.0, 1.0);
    let r_inner = world.rng.f64_step("ring_r_inner_mm", 11.0, 13.0, 1.0);
    let height = world.rng.f64_step("ring_height_mm", 9.0, 12.0, 1.0);

    let stl = build_hollow_ring_stl(r_outer, r_inner, height);
    let doc = load_mesh_cad_document("hollow_ring.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load ring STL: {e}")))?;

    let flat_3 = make_flat_tool("t_flat_3", 1, 3.0, 16.0, 3.0, 24.0);

    let build_ring_setup = |id: &str, op_id: &str, fill_holes: bool| {
        let mut setup = Setup::new(id, id, WorkOffsetSlot::G54);
        setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        setup.stock = StockConfig::RelativeBox {
            symmetric_xy: true,
            side_pos_x: ParamLength::from_mm(4.0),
            side_neg_x: ParamLength::from_mm(4.0),
            side_pos_y: ParamLength::from_mm(4.0),
            side_neg_y: ParamLength::from_mm(4.0),
            top_offset_z: ParamLength::from_mm(0.0),
            bottom_offset_z: ParamLength::from_mm(0.0),
            sheet_thickness_z: ParamLength::from_mm(height),
            round_increment_mm: None,
        };
        let mut op = Operation::new(op_id, op_id, OperationKind::Adaptive3D);
        op.tool_id = Some(flat_3.id.clone());
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
        if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
            p.boundary.boundary_mode = MachiningBoundaryMode::ModelSilhouette;
            p.boundary.tool_containment = ToolContainmentMode::ToolOutsideBoundary;
            p.boundary.boundary_offset = ParamLength::from_mm(2.0);
            p.boundary.silhouette_fill_holes = fill_holes;
            p.max_roughing_stepdown = ParamLength::from_mm(5.0);
            p.fine_stepdown = ParamLength::from_mm(0.0);
        }
        setup.operations.push(op);
        setup
    };

    let setup_fill = build_ring_setup("s_ring_fill", "op_ring_fill", true);
    let setup_keep = build_ring_setup("s_ring_keep", "op_ring_keep", false);

    let mut project = project_with_model("Hollow Ring", "hollow_ring.stl", &stl, setup_fill);
    project.setups.push(setup_keep);
    project.ensure_tool_embedded(&flat_3);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_bounds_mig.ring_r_outer_mm = r_outer;
    world.cam_bounds_mig.ring_r_inner_mm = r_inner;
    Ok(())
}

fn then_hollow_ring_fill_holes_toggles_interior_machining(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let r_inner = world.cam_bounds_mig.ring_r_inner_mm;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let resolved = project.setups[0]
        .resolve_immutable(doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve ring setup: {e}")))?;
    let surface = SurfaceMesh3D::from_cad_document(doc, &[], &resolved.frame);
    let empty_sel = ExtractedSelectionSummary::default();

    let mut cfg = MachiningBoundaryConfig::new(
        MachiningBoundaryMode::ModelSilhouette,
        ToolContainmentMode::ToolCenterOnBoundary,
        0.5,
    );
    let res_filled =
        resolve_3d_boundary_config_detailed(&surface, &resolved, &empty_sel, &cfg, 1.5);
    if !res_filled
        .nominal_region
        .regions
        .iter()
        .all(|r| r.islands_cw.is_empty())
        || !res_filled.effective_region.contains_point(DVec2::ZERO)
    {
        return Err(StepError::Assertion(
            "silhouette_fill_holes=true must fill interior through-hole and include origin"
                .to_string(),
        ));
    }

    cfg.silhouette_fill_holes = false;
    let res_hollow =
        resolve_3d_boundary_config_detailed(&surface, &resolved, &empty_sel, &cfg, 1.5);
    let hole_count: usize = res_hollow
        .nominal_region
        .regions
        .iter()
        .map(|r| r.islands_cw.len())
        .sum();
    if hole_count != 1 || res_hollow.effective_region.contains_point(DVec2::ZERO) {
        return Err(StepError::Assertion(format!(
            "silhouette_fill_holes=false must preserve 1 interior hole and exclude origin (holes={hole_count})"
        )));
    }

    let tp_fill = cached_tp(world, 0, 0, "op_ring_fill")?;
    let tp_keep = cached_tp(world, 1, 0, "op_ring_keep")?;
    let probe_r = 0.55 * r_inner;
    let cuts_inside_hole = |tp: &GeneratedToolpath| -> bool {
        tp.segments_wcs.iter().any(|s| {
            is_cut_or_finish_motion(s)
                && (s.start_wcs.x.hypot(s.start_wcs.y) < probe_r
                    || s.end_wcs.x.hypot(s.end_wcs.y) < probe_r)
        })
    };
    if !cuts_inside_hole(&tp_fill) {
        return Err(StepError::Assertion(
            "Adaptive3D must machine inside the through-hole when silhouette_fill_holes=true"
                .to_string(),
        ));
    }
    if cuts_inside_hole(&tp_keep) {
        return Err(StepError::Assertion(
            "Adaptive3D must skip the through-hole when silhouette_fill_holes=false".to_string(),
        ));
    }

    let sim = world
        .sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("sim_results".to_string()))?;
    if sim.critical_error_count() != 0 {
        return Err(StepError::Assertion(format!(
            "Filled-hole Adaptive3D had {} critical errors: {:#?}",
            sim.critical_error_count(),
            sim.diagnostics
        )));
    }
    Ok(())
}

// ── Scenario 5: ModelBoundingBox Per-Side Offsets & Concave Bay Clearing ─────────────────────────

fn given_wavy_bar_model_bounding_box_ops(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_wavy_bar_model_bounding_box_ops")?;
    let half_x = world.rng.f64_step("wavy_half_x_mm", 25.0, 30.0, 1.0);
    let y_end = world.rng.f64_step("wavy_y_end_mm", 13.0, 16.0, 1.0);
    let bay_depth = world.rng.f64_step("wavy_bay_depth_mm", 6.5, 8.0, 0.5);
    let height = world.rng.f64_step("wavy_height_mm", 9.0, 11.0, 1.0);
    let x_neg_off = world.rng.f64_step("wavy_x_neg_off_mm", 2.0, 3.5, 0.5);
    let x_pos_off = -world.rng.f64_step("wavy_x_pos_off_mm", 2.0, 3.5, 0.5);
    let y_neg_off = world.rng.f64_step("wavy_y_neg_off_mm", 1.0, 2.0, 0.5);
    let y_pos_off = -world.rng.f64_step("wavy_y_pos_off_mm", 1.5, 3.0, 0.5);

    let stl = build_wavy_concave_bar_stl(half_x, y_end, bay_depth, height);
    let doc = load_mesh_cad_document("wavy_bar.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load wavy bar STL: {e}")))?;

    let mut setup = Setup::new("s_m84", "Wavy Bar Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        symmetric_xy: false,
        side_pos_x: ParamLength::from_mm(18.0),
        side_neg_x: ParamLength::from_mm(18.0),
        side_pos_y: ParamLength::from_mm(6.0),
        side_neg_y: ParamLength::from_mm(6.0),
        top_offset_z: ParamLength::from_mm(1.5),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(height + 1.5),
        round_increment_mm: None,
    };

    let flat_4 = make_flat_tool("t_flat_4", 1, 4.0, 18.0, 4.0, 26.0);

    let mut face_op = Operation::new("op_face_mb", "Face Model Bounds", OperationKind::Facing);
    face_op.tool_id = Some(flat_4.id.clone());
    face_op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    face_op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    if let StrategyParams::Facing(p) = face_op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::ModelBoundingBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.boundary.model_bounds_offset_x_neg = ParamLength::from_mm(1.0);
        p.boundary.model_bounds_offset_x_pos = ParamLength::from_mm(1.0);
    }

    let mut rough_op = Operation::new("op_a3d_mb", "Rough Model Bounds", OperationKind::Adaptive3D);
    rough_op.tool_id = Some(flat_4.id.clone());
    rough_op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    rough_op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    if let StrategyParams::Adaptive3D(p) = rough_op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::ModelBoundingBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolOutsideBoundary;
        p.boundary.boundary_offset = ParamLength::from_mm(0.5);
        p.boundary.model_bounds_offset_y_neg = ParamLength::from_mm(1.0);
        p.boundary.model_bounds_offset_y_pos = ParamLength::from_mm(1.0);
        p.max_roughing_stepdown = ParamLength::from_mm(5.0);
        p.fine_stepdown = ParamLength::from_mm(0.0);
    }

    setup.operations.push(face_op);
    setup.operations.push(rough_op);

    let mut project = project_with_model("Wavy Bar", "wavy_bar.stl", &stl, setup);
    project.ensure_tool_embedded(&flat_4);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_bounds_mig.wavy_half_x_mm = half_x;
    world.cam_bounds_mig.wavy_y_end_mm = y_end;
    world.cam_bounds_mig.wavy_bay_depth_mm = bay_depth;
    world.cam_bounds_mig.wavy_tool_r_mm = 2.0;
    world.cam_bounds_mig.wavy_x_neg_off_mm = x_neg_off;
    world.cam_bounds_mig.wavy_x_pos_off_mm = x_pos_off;
    world.cam_bounds_mig.wavy_y_neg_off_mm = y_neg_off;
    world.cam_bounds_mig.wavy_y_pos_off_mm = y_pos_off;
    Ok(())
}

fn then_model_bounding_box_offsets_and_bay_clearing(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_bounds_mig;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let resolved = project.setups[0]
        .resolve_immutable(doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve wavy bar setup: {e}")))?;
    let surface = SurfaceMesh3D::from_cad_document(doc, &[], &resolved.frame);
    let empty_sel = ExtractedSelectionSummary::default();

    // 1. Nominal ModelBoundingBox has crisp 4-segment rectangle containing concave exterior bay
    let cfg_nom = MachiningBoundaryConfig::new(
        MachiningBoundaryMode::ModelBoundingBox,
        ToolContainmentMode::ToolCenterOnBoundary,
        0.0,
    );
    let res_nom = resolve_3d_boundary_config_detailed(
        &surface,
        &resolved,
        &empty_sel,
        &cfg_nom,
        st.wavy_tool_r_mm,
    );
    if !res_nom.warnings.is_empty()
        || res_nom.nominal_region.regions.len() != 1
        || res_nom.nominal_region.regions[0].outer_ccw.segments.len() != 4
    {
        return Err(StepError::Assertion(
            "ModelBoundingBox must emit a warning-free 4-segment rectangle".to_string(),
        ));
    }
    let bay_probe = DVec2::new(0.0, st.wavy_y_end_mm - 0.45 * st.wavy_bay_depth_mm);
    if !res_nom.nominal_region.contains_point(bay_probe) {
        return Err(StepError::Assertion(format!(
            "ModelBoundingBox must contain concave bay probe {bay_probe:?}"
        )));
    }
    let res_sil = resolve_3d_boundary_config_detailed(
        &surface,
        &resolved,
        &empty_sel,
        &MachiningBoundaryConfig::new(
            MachiningBoundaryMode::ModelSilhouette,
            ToolContainmentMode::ToolCenterOnBoundary,
            0.0,
        ),
        st.wavy_tool_r_mm,
    );
    if res_sil.nominal_region.contains_point(bay_probe) {
        return Err(StepError::Assertion(format!(
            "sanity check failed: {bay_probe:?} should sit outside ModelSilhouette"
        )));
    }

    // 2. Signed per-side offsets + uniform offset preserve crisp 4-segment rectangle corners
    let mut cfg_sides = MachiningBoundaryConfig::new(
        MachiningBoundaryMode::ModelBoundingBox,
        ToolContainmentMode::ToolOutsideBoundary,
        1.0,
    );
    cfg_sides.model_bounds_offset_x_neg = ParamLength::from_mm(st.wavy_x_neg_off_mm);
    cfg_sides.model_bounds_offset_x_pos = ParamLength::from_mm(st.wavy_x_pos_off_mm);
    cfg_sides.model_bounds_offset_y_neg = ParamLength::from_mm(st.wavy_y_neg_off_mm);
    cfg_sides.model_bounds_offset_y_pos = ParamLength::from_mm(st.wavy_y_pos_off_mm);
    let res_sides = resolve_3d_boundary_config_detailed(
        &surface,
        &resolved,
        &empty_sel,
        &cfg_sides,
        st.wavy_tool_r_mm,
    );
    if !res_sides.warnings.is_empty()
        || res_sides.effective_region.regions.len() != 1
        || res_sides.effective_region.regions[0]
            .outer_ccw
            .segments
            .len()
            != 4
    {
        return Err(StepError::Assertion(
            "per-side offset ModelBoundingBox must preserve 4-segment sharp corners".to_string(),
        ));
    }
    let nb = res_sides.nominal_region.regions[0].outer_ccw.exact_aabb();
    let eb = res_sides.effective_region.regions[0].outer_ccw.exact_aabb();
    let delta = st.wavy_tool_r_mm + 1.0;
    if (nb.min.x - (-st.wavy_half_x_mm - st.wavy_x_neg_off_mm)).abs() > 1e-2
        || (nb.max.x - (st.wavy_half_x_mm + st.wavy_x_pos_off_mm)).abs() > 1e-2
        || (eb.min.x - (nb.min.x - delta)).abs() > 1e-2
        || (eb.max.x - (nb.max.x + delta)).abs() > 1e-2
    {
        return Err(StepError::Assertion(format!(
            "per-side/effective ModelBoundingBox AABB mismatch: nb={nb:?}, eb={eb:?}"
        )));
    }

    // 3. Generated Adaptive3D clears concave bay while stopping short of extended stock ends
    let tp_rough = cached_tp(world, 0, 1, "op_a3d_mb")?;
    let bay_y_thresh = st.wavy_y_end_mm - st.wavy_bay_depth_mm + 2.0;
    let cuts_bay = tp_rough.segments_wcs.iter().any(|s| {
        is_cut_or_finish_motion(s)
            && s.end_wcs.x.abs() < 0.4 * st.wavy_half_x_mm
            && s.end_wcs.y.abs() > bay_y_thresh
    });
    if !cuts_bay {
        return Err(StepError::Assertion(
            "Adaptive3D with ModelBoundingBox did not clear concave exterior bays".to_string(),
        ));
    }
    let max_abs_x = tp_rough
        .segments_wcs
        .iter()
        .filter(|s| !matches!(s.motion, SegmentMotion3D::Rapid))
        .map(|s| s.start_wcs.x.abs().max(s.end_wcs.x.abs()))
        .fold(0.0_f64, f64::max);
    let x_limit = st.wavy_half_x_mm + st.wavy_tool_r_mm + 1.5;
    if max_abs_x > x_limit {
        return Err(StepError::Assertion(format!(
            "ModelBoundingBox roughing extended to |X|={max_abs_x:.2} > limit {x_limit:.2} (towards extended stock ends)"
        )));
    }

    let sim = world
        .sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("sim_results".to_string()))?;
    if sim.critical_error_count() != 0 {
        return Err(StepError::Assertion(format!(
            "ModelBoundingBox Facing + Adaptive3D had {} critical errors: {:#?}",
            sim.critical_error_count(),
            sim.diagnostics
        )));
    }
    Ok(())
}

// ── Scenario 6: Collapsed ModelBoundingBox Guard ─────────────────────────────────────────────────

fn given_wavy_bar_collapsed_model_bounding_box(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_wavy_bar_collapsed_model_bounding_box")?;
    let half_x = world.rng.f64_step("col_half_x_mm", 22.0, 28.0, 2.0);
    let collapse_neg = -(half_x + world.rng.f64_step("col_excess_mm", 2.0, 6.0, 1.0));
    let stl = build_wavy_concave_bar_stl(half_x, 14.0, 7.0, 10.0);
    let doc = load_mesh_cad_document("wavy_collapsed.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load wavy STL: {e}")))?;

    let mut setup = Setup::new("s_col", "Collapsed Bounds Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        symmetric_xy: true,
        side_pos_x: ParamLength::from_mm(4.0),
        side_neg_x: ParamLength::from_mm(4.0),
        side_pos_y: ParamLength::from_mm(4.0),
        side_neg_y: ParamLength::from_mm(4.0),
        top_offset_z: ParamLength::from_mm(1.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(11.0),
        round_increment_mm: None,
    };

    let flat_4 = make_flat_tool("t_flat_col", 1, 4.0, 18.0, 4.0, 26.0);
    let mut op = Operation::new(
        "op_collapsed",
        "Collapsed Model Bounds",
        OperationKind::Adaptive3D,
    );
    op.tool_id = Some(flat_4.id.clone());
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
        p.boundary = MachiningBoundaryConfig::new(
            MachiningBoundaryMode::ModelBoundingBox,
            ToolContainmentMode::ToolOutsideBoundary,
            5.0,
        );
        p.boundary.model_bounds_offset_x_neg = ParamLength::from_mm(collapse_neg);
        p.boundary.model_bounds_offset_x_pos = ParamLength::from_mm(collapse_neg);
    }
    setup.operations.push(op);

    let mut project = project_with_model("Collapsed Bounds", "wavy_collapsed.stl", &stl, setup);
    project.ensure_tool_embedded(&flat_4);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_bounds_mig.collapsed_neg_x_mm = collapse_neg;
    Ok(())
}

fn then_collapsed_model_bounding_box_warns_safely(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let resolved = project.setups[0]
        .resolve_immutable(doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve collapsed setup: {e}")))?;
    let surface = SurfaceMesh3D::from_cad_document(doc, &[], &resolved.frame);
    let empty_sel = ExtractedSelectionSummary::default();

    let mut cfg = MachiningBoundaryConfig::new(
        MachiningBoundaryMode::ModelBoundingBox,
        ToolContainmentMode::ToolOutsideBoundary,
        5.0,
    );
    cfg.model_bounds_offset_x_neg = ParamLength::from_mm(world.cam_bounds_mig.collapsed_neg_x_mm);
    cfg.model_bounds_offset_x_pos = ParamLength::from_mm(world.cam_bounds_mig.collapsed_neg_x_mm);

    let res = resolve_3d_boundary_config_detailed(&surface, &resolved, &empty_sel, &cfg, 2.0);
    if !res.nominal_region.is_empty() || !res.effective_region.is_empty() {
        return Err(StepError::Assertion(
            "collapsed ModelBoundingBox must produce empty nominal and effective regions"
                .to_string(),
        ));
    }
    if !res.warnings.iter().any(|w| w.contains("collapsed")) {
        return Err(StepError::Assertion(format!(
            "collapsed ModelBoundingBox must emit a clear diagnostic warning, got: {:?}",
            res.warnings
        )));
    }
    if world.cam_2d.last_gen_errors.is_empty() {
        return Err(StepError::Assertion(
            "collapsed ModelBoundingBox toolpath generation must not silently succeed with invalid passes"
                .to_string(),
        ));
    }
    if world
        .toolpath_cache
        .get_for_operation(project, 0, 0, world.cad_revision)
        .is_some()
    {
        return Err(StepError::Assertion(
            "collapsed ModelBoundingBox must not cache invalid cutting passes".to_string(),
        ));
    }
    Ok(())
}

// ── Scenario 7: Undercut3D SelectedRegions ───────────────────────────────────────────────────────

fn given_undercut3d_selected_regions(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_undercut3d_selected_regions")?;
    let wall_len = world.rng.f64_step("u3d_wall_len_mm", 38.0, 44.0, 2.0);
    let win_w = world.rng.f64_step("u3d_win_w_mm", 14.0, 18.0, 1.0);
    let out_off = world.rng.f64_step("u3d_out_off_mm", 0.5, 1.5, 0.5);
    let win_cx = 0.5 * wall_len;

    let prof_yz = [
        (0.0, 0.0),
        (18.0, 0.0),
        (18.0, 11.0),
        (20.0, 16.0),
        (20.0, 20.0),
        (0.0, 20.0),
    ];
    let stl = build_extruded_yz_prism_stl(&prof_yz, 0.0, wall_len, (10.0, 10.0));
    let doc = load_mesh_cad_document("overhang_u3d.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load overhang wall STL: {e}")))?;

    let lolli_6 = starter_lollipop_6mm();

    let make_u3d_setup = |setup_id: &str,
                          sk_id: &str,
                          op_id: &str,
                          containment: ToolContainmentMode,
                          offset_mm: f64| {
        let mut setup = Setup::new(setup_id, setup_id, WorkOffsetSlot::G54);
        setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
            anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
        };
        setup.stock = StockConfig::RelativeBox {
            side_pos_x: ParamLength::from_mm(0.0),
            side_neg_x: ParamLength::from_mm(0.0),
            side_pos_y: ParamLength::from_mm(0.0),
            side_neg_y: ParamLength::from_mm(0.0),
            symmetric_xy: true,
            top_offset_z: ParamLength::from_mm(0.0),
            bottom_offset_z: ParamLength::from_mm(0.0),
            sheet_thickness_z: ParamLength::from_mm(20.0),
            round_increment_mm: None,
        };
        let mut op = Operation::new(op_id, op_id, OperationKind::Undercut3D);
        op.tool_id = Some(lolli_6.id.clone());
        op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
        op.selections.push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: sk_id.to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
        op.strategy = Some(StrategyParams::Undercut3D(Undercut3DParams {
            boundary: MachiningBoundaryConfig::new(
                MachiningBoundaryMode::SelectedRegions,
                containment,
                offset_mm,
            ),
            z_stepdown: ParamLength::from_mm(0.5),
            ..Undercut3DParams::default()
        }));
        setup.operations.push(op);
        setup
    };

    let setup_in = make_u3d_setup(
        "s_u3d_in",
        "sk_u3d_in",
        "op_u3d_in",
        ToolContainmentMode::ToolInsideBoundary,
        0.0,
    );
    let setup_out = make_u3d_setup(
        "s_u3d_out",
        "sk_u3d_out",
        "op_u3d_out",
        ToolContainmentMode::ToolOutsideBoundary,
        out_off,
    );

    let mut project = project_with_model("Undercut3D Bounds", "overhang_u3d.stl", &stl, setup_in);
    project.setups.push(setup_out);
    project.sketches.push(make_rect_sketch(
        "sk_u3d_in",
        "s_u3d_in",
        win_cx,
        22.0,
        win_w,
        14.0,
    ));
    project.sketches.push(make_rect_sketch(
        "sk_u3d_out",
        "s_u3d_out",
        win_cx,
        22.0,
        win_w,
        14.0,
    ));
    project.ensure_tool_embedded(&lolli_6);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_bounds_mig.u3d_win_cx_mm = win_cx;
    world.cam_bounds_mig.u3d_win_w_mm = win_w;
    world.cam_bounds_mig.u3d_tool_r_mm = 3.0;
    world.cam_bounds_mig.u3d_out_offset_mm = out_off;
    Ok(())
}

fn then_undercut3d_respects_selected_regions_and_sim(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = &world.cam_bounds_mig;
    let half_w = 0.5 * st.u3d_win_w_mm;
    let r = st.u3d_tool_r_mm;

    let tp_in = cached_tp(world, 0, 0, "op_u3d_in")?;
    let (min_in, max_in) = verify_cut_x_span_within(
        &tp_in,
        st.u3d_win_cx_mm - half_w + r - 0.15,
        st.u3d_win_cx_mm + half_w - r + 0.15,
        "Undercut3D ToolInsideBoundary",
    )?;
    if max_in - min_in <= 4.0 {
        return Err(StepError::Assertion(format!(
            "Undercut3D ToolInside span too narrow: [{min_in:.2}, {max_in:.2}]"
        )));
    }

    let tp_out = cached_tp(world, 1, 0, "op_u3d_out")?;
    let (min_out, max_out) = verify_cut_x_span_within(
        &tp_out,
        st.u3d_win_cx_mm - half_w - r - st.u3d_out_offset_mm - 0.15,
        st.u3d_win_cx_mm + half_w + r + st.u3d_out_offset_mm + 0.15,
        "Undercut3D ToolOutsideBoundary",
    )?;
    if !(min_out < st.u3d_win_cx_mm - half_w && max_out > st.u3d_win_cx_mm + half_w) {
        return Err(StepError::Assertion(format!(
            "Undercut3D ToolOutside expected to extend beyond nominal window, got [{min_out:.2}, {max_out:.2}]"
        )));
    }

    let sim = world
        .sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("sim_results".to_string()))?;
    if sim.critical_error_count() != 0 {
        return Err(StepError::Assertion(format!(
            "Undercut3D SelectedRegions volumetric sim had {} critical errors: {:#?}",
            sim.critical_error_count(),
            sim.diagnostics
        )));
    }
    Ok(())
}

// ── Scenario 8: Deburr3D Auto-Detect SelectedRegions ─────────────────────────────────────────────

fn given_deburr3d_selected_regions(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_deburr3d_selected_regions")?;
    let shift_x = world.rng.f64_step("deburr_split_shift_mm", -4.0, 4.0, 2.0);
    let step = sample_machined_plate_step()
        .map_err(|e| StepError::Execution(format!("build sample plate STEP: {e}")))?;
    let doc = MonstertruckKernel
        .load_step_bytes("plate.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load sample plate STEP: {e}")))?;

    let mut setup_left = Setup::new("s_deb_left", "Deburr Left Half", WorkOffsetSlot::G54);
    setup_left.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    let resolved = setup_left
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve plate setup: {e}")))?;
    let aabb = resolved.model_aabb_wcs;
    let split_x = 0.5 * (aabb.min.x + aabb.max.x) + shift_x;

    let lib = default_starter_tool_library();
    let chamfer_90 = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::ChamferMill { .. }))
        .ok_or_else(|| StepError::Execution("missing starter ChamferMill".to_string()))?
        .clone();

    let left_w = (split_x - (-10.0)).max(10.0);
    let left_cx = -10.0 + 0.5 * left_w;
    let sk_left = make_rect_sketch(
        "sk_deb_left",
        "s_deb_left",
        left_cx,
        0.5 * (aabb.min.y + aabb.max.y),
        left_w,
        aabb.size().y + 20.0,
    );

    let mut op_left = Operation::new("op_deb_left", "Deburr Left Half", OperationKind::Deburr3D);
    op_left.tool_id = Some(chamfer_90.id.clone());
    op_left
        .selections
        .push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: "sk_deb_left".to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
    op_left.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams {
        boundary: MachiningBoundaryConfig::new(
            MachiningBoundaryMode::SelectedRegions,
            ToolContainmentMode::ToolCenterOnBoundary,
            0.0,
        ),
        auto_detect_edges: true,
        ..Deburr3DParams::default()
    }));
    setup_left.operations.push(op_left);

    let mut setup_full = Setup::new("s_deb_full", "Deburr Full", WorkOffsetSlot::G54);
    setup_full.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    let mut op_full = Operation::new("op_deb_full", "Deburr Full", OperationKind::Deburr3D);
    op_full.tool_id = Some(chamfer_90.id.clone());
    op_full.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams {
        auto_detect_edges: true,
        ..Deburr3DParams::default()
    }));
    setup_full.operations.push(op_full);

    let mut project =
        project_with_model("Deburr Bounds", "plate.step", step.as_bytes(), setup_left);
    project.setups.push(setup_full);
    project.sketches.push(sk_left);
    project.ensure_tool_embedded(&chamfer_90);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_bounds_mig.deburr_split_x_mm = split_x;
    Ok(())
}

fn then_deburr3d_restricted_to_selected_boundary_and_sim(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let split_x = world.cam_bounds_mig.deburr_split_x_mm;
    let tp_left = cached_tp(world, 0, 0, "op_deb_left")?;
    let tp_full = cached_tp(world, 1, 0, "op_deb_full")?;

    let full_max_x = tp_full
        .segments_wcs
        .iter()
        .filter(|s| is_cut_or_finish_motion(s))
        .map(|s| s.start_wcs.x.max(s.end_wcs.x))
        .fold(f64::NEG_INFINITY, f64::max);
    if full_max_x <= split_x + 8.0 {
        return Err(StepError::Assertion(format!(
            "Full Deburr3D should cut past split_x+8 ({:.1}), got max_x={full_max_x:.1}",
            split_x + 8.0
        )));
    }

    let mut left_cut_count = 0usize;
    for seg in &tp_left.segments_wcs {
        if is_cut_or_finish_motion(seg) {
            left_cut_count += 1;
            if seg.start_wcs.x > split_x + 0.1 || seg.end_wcs.x > split_x + 0.1 {
                return Err(StepError::Assertion(format!(
                    "Deburr3D SelectedRegions escaped X <= {split_x:.2} at {:?}",
                    seg
                )));
            }
        }
    }
    if left_cut_count <= 10 {
        return Err(StepError::Assertion(format!(
            "Deburr3D SelectedRegions expected > 10 cut segments, got {left_cut_count}"
        )));
    }

    let sim = world
        .sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("sim_results".to_string()))?;
    if sim.critical_error_count() != 0 {
        return Err(StepError::Assertion(format!(
            "Deburr3D SelectedRegions had {} critical errors: {:#?}",
            sim.critical_error_count(),
            sim.diagnostics
        )));
    }
    Ok(())
}

// ── Scenario 9: Facing L-Shape with Raised Boss ──────────────────────────────────────────────────

fn given_facing_l_shape_with_raised_boss(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_facing_l_shape_with_raised_boss")?;
    let arm = world.rng.f64_step("l_arm_mm", 38.0, 44.0, 2.0);
    let deck_z = world.rng.f64_step("l_deck_z_mm", 9.0, 11.0, 1.0);
    let boss_h = world.rng.f64_step("l_boss_h_mm", 5.0, 7.0, 1.0);
    let boss_w = world.rng.f64_step("l_boss_w_mm", 10.0, 14.0, 2.0);
    let boss_top_z = deck_z + boss_h;
    let boss_c = 0.5 * arm;
    let boss_min = boss_c - 0.5 * boss_w;
    let boss_max = boss_c + 0.5 * boss_w;
    let full = 2.0 * arm;

    let mut tris = Vec::new();
    push_box_tris(&mut tris, 0.0, 0.0, 0.0, full, arm, deck_z);
    push_box_tris(&mut tris, 0.0, arm, 0.0, arm, full, deck_z);
    push_box_tris(
        &mut tris, boss_min, boss_min, deck_z, boss_max, boss_max, boss_top_z,
    );
    let stl = encode_binary_stl(&tris);
    let doc = load_mesh_cad_document("l_boss.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load L-boss STL: {e}")))?;

    let mut setup = Setup::new("s_l_boss", "L-Boss Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(full),
        depth_y: ParamLength::from_mm(full),
        height_z: ParamLength::from_mm(boss_top_z),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromBottom {
            bottom_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mut sk = SketchLayer::new("sk_l_boss", "L-Shape + Raised Boss", &setup.id);
    let pts = [
        DVec2::new(0.0, 0.0),
        DVec2::new(full, 0.0),
        DVec2::new(full, arm),
        DVec2::new(arm, arm),
        DVec2::new(arm, full),
        DVec2::new(0.0, full),
    ];
    let segs = (0..pts.len())
        .map(|i| ArcSegment2D::Line {
            start: pts[i],
            end: pts[(i + 1) % pts.len()],
        })
        .collect();
    sk.entities.push(SketchEntityEntry {
        id: "e_l_outer".to_string(),
        name: "L Outer".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(ArcPolyline2D {
            segments: segs,
            closed: true,
        }),
    });
    sk.entities.push(SketchEntityEntry {
        id: "e_boss".to_string(),
        name: "Raised Boss".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(boss_c),
            y: ParamLength::from_mm(boss_c),
            width: ParamLength::from_mm(boss_w),
            height: ParamLength::from_mm(boss_w),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    let l_region_id = sk
        .regions
        .iter()
        .find(|r| !r.islands_cw.is_empty())
        .ok_or_else(|| StepError::Execution("missing L-shape region with boss island".to_string()))?
        .id
        .clone();

    let tool = make_flat_tool("t_face_6", 1, 6.0, 24.0, 6.0, 30.0);
    let mut op = Operation::new(
        "op_face_l",
        "Face L-Deck Around Boss",
        OperationKind::Facing,
    );
    op.tool_id = Some(tool.id.clone());
    op.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: sk.id.clone(),
        region_id: l_region_id,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, deck_z);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(2.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    if let StrategyParams::Facing(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::SelectedRegions;
        p.boundary.tool_containment = ToolContainmentMode::ToolOutsideBoundary;
        p.boundary.boundary_offset = ParamLength::from_mm(0.0);
        p.stepover = ParamLength::from_mm(4.0);
        p.pass_extension = ParamLength::from_mm(2.0);
        p.finishing_stepdown = Some(ParamLength::from_mm(0.4));
    }
    setup.operations.push(op);

    let mut project = project_with_model("L-Shape Facing", "l_boss.stl", &stl, setup);
    project.sketches.push(sk);
    project.ensure_tool_embedded(&tool);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_bounds_mig.l_arm_mm = arm;
    world.cam_bounds_mig.l_deck_z_mm = deck_z;
    world.cam_bounds_mig.l_boss_top_z_mm = boss_top_z;
    world.cam_bounds_mig.l_boss_min_mm = boss_min;
    world.cam_bounds_mig.l_boss_max_mm = boss_max;
    world.cam_bounds_mig.l_tool_r_mm = 3.0;
    Ok(())
}

fn then_facing_l_shape_avoids_boss_and_missing_quadrant(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = &world.cam_bounds_mig;
    let tp = cached_tp(world, 0, 0, "op_face_l")?;

    if !tp
        .segments_wcs
        .iter()
        .any(|s| seg_role(s) == Some(MotionRole::FinishCut))
    {
        return Err(StepError::Assertion(
            "finishing_stepdown must emit FinishCut segments".to_string(),
        ));
    }

    let missing_lim = st.l_arm_mm + st.l_tool_r_mm + 4.5;
    for seg in &tp.segments_wcs {
        if matches!(seg.motion, SegmentMotion3D::Rapid) {
            continue;
        }
        if seg.start_wcs.z > st.l_boss_top_z_mm - 0.1 && seg.end_wcs.z > st.l_boss_top_z_mm - 0.1 {
            continue;
        }
        for k in 0..=16 {
            let p = seg.sample_point(f64::from(k) / 16.0);
            if p.x > missing_lim && p.y > missing_lim {
                return Err(StepError::Assertion(format!(
                    "Facing pass intruded into missing quadrant at ({:.2}, {:.2}, {:.2})",
                    p.x, p.y, p.z
                )));
            }
            let clamped_x = p.x.clamp(st.l_boss_min_mm, st.l_boss_max_mm);
            let clamped_y = p.y.clamp(st.l_boss_min_mm, st.l_boss_max_mm);
            let dist_to_boss = (p.x - clamped_x).hypot(p.y - clamped_y);
            if dist_to_boss < st.l_tool_r_mm - 0.05 {
                return Err(StepError::Assertion(format!(
                    "Facing pass gouged raised boss keep-out at ({:.2}, {:.2}, {:.2}) (dist={dist_to_boss:.3} < tool_r={:.2})",
                    p.x, p.y, p.z, st.l_tool_r_mm
                )));
            }
        }
    }

    let sim = world
        .sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("sim_results".to_string()))?;
    if sim.critical_error_count() != 0 {
        return Err(StepError::Assertion(format!(
            "L-shape + boss Facing had {} critical sim errors: {:#?}",
            sim.critical_error_count(),
            sim.diagnostics
        )));
    }
    let boss_c = 0.5 * st.l_arm_mm;
    let z_boss = sim
        .final_stock
        .sample_stock_z(boss_c, boss_c)
        .ok_or_else(|| StepError::Assertion("boss center missing from stock".to_string()))?;
    if z_boss < st.l_boss_top_z_mm - 0.1 {
        return Err(StepError::Assertion(format!(
            "Raised boss center gouged: expected >= {:.2}, got {z_boss:.3}",
            st.l_boss_top_z_mm - 0.1
        )));
    }
    let far = 1.6 * st.l_arm_mm;
    for (label, x, y) in [
        ("lower-right arm", far, boss_c),
        ("upper-left arm", boss_c, far),
        ("lower-left corner", 5.0, 5.0),
    ] {
        let z_deck = sim
            .final_stock
            .sample_stock_z(x, y)
            .ok_or_else(|| StepError::Assertion(format!("{label} missing from stock")))?;
        if (z_deck - st.l_deck_z_mm).abs() > 0.15 {
            return Err(StepError::Assertion(format!(
                "L-shape {label} ({x:.1}, {y:.1}) expected cleared to {:.2}, got {z_deck:.3}",
                st.l_deck_z_mm
            )));
        }
    }
    let z_missing = sim
        .final_stock
        .sample_stock_z(far, far)
        .ok_or_else(|| StepError::Assertion("missing quadrant probe out of stock".to_string()))?;
    if z_missing < st.l_boss_top_z_mm - 0.1 {
        return Err(StepError::Assertion(format!(
            "Missing quadrant ({far:.1}, {far:.1}) must stay untouched at {:.2}, got {z_missing:.3}",
            st.l_boss_top_z_mm
        )));
    }
    Ok(())
}

// ── Scenario 10: Pocket2D Closed vs Open Outer Boundary ──────────────────────────────────────────

fn given_pocket2d_closed_vs_open_outer_boundary(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_pocket2d_closed_vs_open_outer_boundary")?;
    let stock_w = world.rng.f64_step("open_pkt_stock_w_mm", 60.0, 72.0, 4.0);
    let stock_h = world.rng.f64_step("open_pkt_stock_h_mm", 50.0, 62.0, 4.0);
    let pkt_w = world.rng.f64_step("open_pkt_w_mm", 26.0, 34.0, 2.0);
    let pkt_h = world.rng.f64_step("open_pkt_h_mm", 18.0, 24.0, 2.0);
    let cx = 0.5 * stock_w;
    let cy = 0.5 * stock_h;

    let mut setup = Setup::new("s_2d_open", "2D Open Sketch Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_FRONT_LEFT,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(stock_w),
        depth_y: ParamLength::from_mm(stock_h),
        height_z: ParamLength::from_mm(10.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    let sk = make_rect_sketch("sk_open", &setup.id, cx, cy, pkt_w, pkt_h);
    let tool = make_flat_tool("t_open_6", 1, 6.0, 20.0, 6.0, 28.0);

    let make_op = |id: &str, open_outer: bool, strategy: PocketStrategyKind| {
        let mut op = Operation::new(id, id, OperationKind::Pocket2D);
        op.tool_id = Some(tool.id.clone());
        op.selections.push(GeometrySelectionItem::SketchEntity {
            sketch_id: sk.id.clone(),
            entity_id: "rect_1".to_string(),
            reverse: false,
            side_flip: false,
        });
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -4.0);
        op.passes.multiple_depths = false;
        op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
        op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
        if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
            p.treat_outer_boundary_as_open = open_outer;
            p.strategy = strategy;
            p.stepover = ParamLength::from_mm(2.4);
        }
        op
    };

    setup.operations.push(make_op(
        "op_closed",
        false,
        PocketStrategyKind::ContourParallel,
    ));
    setup.operations.push(make_op(
        "op_open_cp",
        true,
        PocketStrategyKind::ContourParallel,
    ));
    setup.operations.push(make_op(
        "op_open_ad",
        true,
        PocketStrategyKind::Adaptive(AdaptiveClearingParams::default()),
    ));

    let mut project = ProjectDocument::new("2D Open Outer Pocket");
    project.setups = vec![setup];
    project.sketches.push(sk);
    project.ensure_tool_embedded(&tool);

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.active_setup_idx = 0;
    world.cam_bounds_mig.open_pkt_min_x_mm = cx - 0.5 * pkt_w;
    world.cam_bounds_mig.open_pkt_max_x_mm = cx + 0.5 * pkt_w;
    world.cam_bounds_mig.open_pkt_min_y_mm = cy - 0.5 * pkt_h;
    world.cam_bounds_mig.open_pkt_max_y_mm = cy + 0.5 * pkt_h;
    world.cam_bounds_mig.open_pkt_tool_r_mm = 3.0;
    Ok(())
}

fn then_pocket2d_open_approaches_outside_closed_stays_inside(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = &world.cam_bounds_mig;
    let r = st.open_pkt_tool_r_mm;
    let tp_closed = cached_tp(world, 0, 0, "op_closed")?;
    for seg in &tp_closed.segments_wcs {
        if matches!(seg.motion, SegmentMotion3D::Rapid) {
            continue;
        }
        for p in [seg.start_wcs, seg.end_wcs] {
            if p.x < st.open_pkt_min_x_mm + r - 0.1
                || p.x > st.open_pkt_max_x_mm - r + 0.1
                || p.y < st.open_pkt_min_y_mm + r - 0.1
                || p.y > st.open_pkt_max_y_mm - r + 0.1
            {
                return Err(StepError::Assertion(format!(
                    "Closed pocket escaped inset boundary at ({:.2}, {:.2})",
                    p.x, p.y
                )));
            }
        }
    }

    for (idx, label) in [(1, "ContourParallel open"), (2, "Adaptive2D open")] {
        let tp_open = cached_tp(world, 0, idx, label)?;
        let entered_outside = tp_open.segments_wcs.iter().any(|seg| {
            !matches!(seg.motion, SegmentMotion3D::Rapid)
                && (seg.start_wcs.x < st.open_pkt_min_x_mm - 0.5
                    || seg.start_wcs.x > st.open_pkt_max_x_mm + 0.5
                    || seg.start_wcs.y < st.open_pkt_min_y_mm - 0.5
                    || seg.start_wcs.y > st.open_pkt_max_y_mm + 0.5)
        });
        if !entered_outside {
            return Err(StepError::Assertion(format!(
                "{label} must approach from outside the pocket boundary"
            )));
        }
    }
    Ok(())
}

// ── Scenario 11: Inside-Out Island Pocket Helical Entry ──────────────────────────────────────────

fn given_inside_out_island_pocket_thin_leaf(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_inside_out_island_pocket_thin_leaf")?;
    let tool_d = world.rng.f64_step("isl_tool_d_mm", 3.5, 5.0, 0.5);
    let tool_r = 0.5 * tool_d;
    let stepover = tool_d * 0.45;
    let island_half = world.rng.f64_step("isl_half_mm", 4.5, 6.5, 0.5);
    let rem = world.rng.f64_step("isl_sliver_rem_mm", 0.10, 0.25, 0.05);
    let channel_w = 2.0 * tool_r + 2.0 * (2.0 * stepover + rem);
    let outer_w = 2.0 * (island_half + channel_w);
    let outer_h = outer_w + 6.0;

    let mut sk = SketchLayer::new("sk_isl", "Island Pocket", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_outer".to_string(),
        name: "Outer".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_poly(0.0, 0.0, outer_w, outer_h)),
    });
    sk.entities.push(SketchEntityEntry {
        id: "ent_island".to_string(),
        name: "Island".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_poly(
            0.0,
            0.0,
            2.0 * island_half,
            2.0 * island_half,
        )),
    });
    sk.rebuild_regions(None);
    let annular_reg = sk
        .regions
        .iter()
        .find(|r| !r.islands_cw.is_empty())
        .ok_or_else(|| StepError::Execution("missing annular island pocket region".to_string()))?
        .id
        .clone();

    let mut setup = Setup::new("setup_1", "Top", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(outer_w + 16.0),
        depth_y: ParamLength::from_mm(outer_h + 16.0),
        height_z: ParamLength::from_mm(12.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    let tool = make_flat_tool("t_isl", 1, tool_d, 16.0, tool_d, 25.0);
    let mut op = Operation::new("op_isl", "Island Inside-Out", OperationKind::Pocket2D);
    op.tool_id = Some(tool.id.clone());
    op.preset_id = Some("al6061".to_string());
    op.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_isl".to_string(),
        region_id: annular_reg,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -4.0);
    op.passes.multiple_depths = false;
    op.linking.entry_mode = EntryStrategy::HelicalRamp;
    op.linking.min_ramp_diameter = ParamLength::from_mm(tool_d * 0.4);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.pass_order = PocketPassOrder::InsideOut;
        p.stepover = ParamLength::from_mm(stepover);
        p.finish_wall_pass = false;
    }
    setup.operations.push(op);

    let mut project = ProjectDocument::new("Inside-Out Island Pocket");
    project.setups = vec![setup];
    project.sketches.push(sk);
    project.ensure_tool_embedded(&tool);

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.active_setup_idx = 0;
    world.cam_bounds_mig.island_half_mm = island_half;
    world.cam_bounds_mig.island_tool_r_mm = tool_r;
    Ok(())
}

fn then_inside_out_island_pocket_helical_and_clear(world: &mut BddWorld) -> Result<(), StepError> {
    let island_half = world.cam_bounds_mig.island_half_mm;
    let tool_r = world.cam_bounds_mig.island_tool_r_mm;
    let tp = cached_tp(world, 0, 0, "op_isl")?;

    let helical_arcs = tp
        .segments_wcs
        .iter()
        .filter(|s| {
            matches!(
                s.motion,
                SegmentMotion3D::Arc {
                    role: MotionRole::Ramp,
                    ..
                }
            ) && s.end_wcs.z < s.start_wcs.z - 1e-4
        })
        .count();
    if helical_arcs < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 helical ramp entry arcs in wide annular island pocket, got {helical_arcs}"
        )));
    }

    for seg in &tp.segments_wcs {
        if matches!(seg.motion, SegmentMotion3D::Rapid)
            || seg.start_wcs.z.min(seg.end_wcs.z) >= -0.05
        {
            continue;
        }
        let steps = ((seg.length_mm() / 0.5).ceil() as usize).clamp(2, 32);
        for k in 0..=steps {
            let pt = seg.sample_point(k as f64 / steps as f64);
            let dx = (pt.x.abs() - island_half).max(0.0);
            let dy = (pt.y.abs() - island_half).max(0.0);
            let dist = (dx * dx + dy * dy).sqrt();
            if dist < tool_r - 0.05 {
                return Err(StepError::Assertion(format!(
                    "island pocket segment gouged central island at ({:.2}, {:.2}, {:.2}): dist={dist:.3} < tool_r={tool_r:.2}",
                    pt.x, pt.y, pt.z
                )));
            }
        }
    }
    Ok(())
}

// ── Scenario 12: 2D Adaptive Rest Around Circular Island ─────────────────────────────────────────

fn given_adaptive2d_rest_circular_island(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_adaptive2d_rest_circular_island")?;
    let rough_stl = world.rng.f64_step("rest_rough_stl_mm", 0.15, 0.30, 0.05);
    let step = tutorial_adaptive_pocket_step()
        .map_err(|e| StepError::Execution(format!("build tutorial adaptive STEP: {e}")))?;
    let doc = MonstertruckKernel
        .load_step_bytes("adap.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load tutorial adaptive STEP: {e}")))?;

    let mut setup = Setup::new("setup_1", "Top", WorkOffsetSlot::G54);
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(20.0),
        round_increment_mm: None,
    };

    let floor = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && approx_eq(origin_mm.z, 10.0, 1e-2)
            )
        })
        .ok_or_else(|| StepError::Execution("missing pocket floor face at Z=10".to_string()))?;
    let bind = doc
        .bind_face(floor.id)
        .ok_or_else(|| StepError::Execution("failed to bind pocket floor face".to_string()))?;

    let t10 = make_flat_tool("t10_rough", 10, 10.0, 22.0, 10.0, 30.0);
    let t3 = make_flat_tool("t3_rest", 3, 3.0, 12.0, 3.0, 18.0);

    let mut op1 = Operation::new_adaptive_2d("op1", "Rough");
    op1.tool_id = Some(t10.id.clone());
    op1.passes.stock_to_leave_radial = ParamLength::from_mm(rough_stl);
    op1.selections.push(GeometrySelectionItem::PlanarFace {
        binding: bind.clone(),
    });

    let mut op2 = Operation::new_adaptive_2d("op2", "Rest");
    op2.tool_id = Some(t3.id.clone());
    op2.selections
        .push(GeometrySelectionItem::PlanarFace { binding: bind });
    op2.passes.rest_machining = RestMachiningConfig {
        mode: RestMachiningMode::FromPrecedingOperations {
            source_op_ids: vec!["op1".to_string()],
        },
        rest_overlap: ParamLength::from_mm(0.30),
        min_rest_thickness: ParamLength::from_mm(0.08),
    };
    if let StrategyParams::Pocket2D(p) = op2.strategy_mut() {
        p.strategy = PocketStrategyKind::Adaptive(AdaptiveClearingParams::default());
    }

    setup.operations.push(op1);
    setup.operations.push(op2);

    let mut project =
        project_with_model("Adaptive Rest Island", "adap.step", step.as_bytes(), setup);
    project.ensure_tool_embedded(&t10);
    project.ensure_tool_embedded(&t3);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_bounds_mig.rest_island_radius_mm = 8.0; // Ø16 mm circular island in tutorial_adaptive_pocket_step
    world.cam_bounds_mig.rest_finish_tool_r_mm = 1.5;
    Ok(())
}

fn then_adaptive2d_rest_finishes_circular_island(world: &mut BddWorld) -> Result<(), StepError> {
    let expected_arc_r =
        world.cam_bounds_mig.rest_island_radius_mm + world.cam_bounds_mig.rest_finish_tool_r_mm;
    let tp2 = cached_tp(world, 0, 1, "op2")?;
    let island_fin_segs = tp2
        .segments_wcs
        .iter()
        .filter(|s| {
            matches!(
                s.motion,
                SegmentMotion3D::Arc {
                    radius_mm,
                    role: MotionRole::FinishCut,
                    ..
                } if (radius_mm - expected_arc_r).abs() < 0.05
            )
        })
        .count();
    if island_fin_segs < 4 {
        return Err(StepError::Assertion(format!(
            "Rest finish pass must emit >= 4 finishing arcs around circular island (expected r={expected_arc_r:.2}), got {island_fin_segs}"
        )));
    }
    Ok(())
}

// ── Scenarios 13 & 14: Contour2D Open-Chain Extension & Clip to Stock Bounds ─────────────────────

fn build_contour_plate_project(
    lx: f64,
    ly: f64,
    line_x0: f64,
    line_x1: f64,
    extension_mm: f64,
    clip_to_stock: bool,
) -> Result<(ProjectDocument, CadDocument), StepError> {
    let mut tris = Vec::new();
    push_box_tris(&mut tris, 0.0, 0.0, 0.0, lx, ly, 10.0);
    let stl = encode_binary_stl(&tris);
    let doc = load_mesh_cad_document("stock_plate.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load stock plate STL: {e}")))?;

    let mut setup = Setup::new("s_cnt", "Contour Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(lx),
        depth_y: ParamLength::from_mm(ly),
        height_z: ParamLength::from_mm(10.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromBottom {
            bottom_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mid_y = 0.5 * ly;
    let mut sk = SketchLayer::new("sk_cnt", "Open Chain", &setup.id);
    sk.entities.push(SketchEntityEntry {
        id: "e_line".to_string(),
        name: "Open Line".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(ArcPolyline2D {
            segments: vec![ArcSegment2D::Line {
                start: DVec2::new(line_x0, mid_y),
                end: DVec2::new(line_x1, mid_y),
            }],
            closed: false,
        }),
    });
    sk.rebuild_regions(None);

    let tool = make_flat_tool("t_cnt_6", 1, 6.0, 20.0, 6.0, 28.0);
    let mut op = Operation::new("op_cnt", "Open Chain Contour", OperationKind::Contour2D);
    op.tool_id = Some(tool.id.clone());
    op.selections.push(GeometrySelectionItem::SketchEntity {
        sketch_id: sk.id.clone(),
        entity_id: "e_line".to_string(),
        reverse: false,
        side_flip: false,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -3.0);
    op.passes.multiple_depths = false;
    op.linking.lead_in.enabled = false;
    if let StrategyParams::Contour2D(p) = op.strategy_mut() {
        p.compensation = ContourCompensation::CenterOff;
        p.open_chain_extension = ParamLength::from_mm(extension_mm);
        p.clip_to_stock_bounds = clip_to_stock;
    }
    setup.operations.push(op);

    let mut project = project_with_model("Contour Bounds", "stock_plate.stl", &stl, setup);
    project.sketches.push(sk);
    project.ensure_tool_embedded(&tool);
    Ok((project, doc))
}

fn given_contour2d_open_chain_extension(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_contour2d_open_chain_extension")?;
    let lx = world.rng.f64_step("cnt_ext_lx_mm", 46.0, 58.0, 2.0);
    let ly = world.rng.f64_step("cnt_ext_ly_mm", 36.0, 44.0, 2.0);
    let inset = world.rng.f64_step("cnt_ext_inset_mm", 4.0, 7.0, 1.0);
    let ext = world.rng.f64_step("cnt_ext_mm", 4.0, 8.0, 1.0);
    let x0 = inset;
    let x1 = lx - inset;

    let (project, doc) = build_contour_plate_project(lx, ly, x0, x1, ext, false)?;
    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_bounds_mig.contour_line_x0_mm = x0;
    world.cam_bounds_mig.contour_line_x1_mm = x1;
    world.cam_bounds_mig.contour_ext_mm = ext;
    Ok(())
}

fn then_contour2d_extends_tangentially(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_bounds_mig;
    let tp = cached_tp(world, 0, 0, "op_cnt")?;
    let expected_min = st.contour_line_x0_mm - st.contour_ext_mm;
    let expected_max = st.contour_line_x1_mm + st.contour_ext_mm;
    let (obs_min, obs_max) = verify_cut_x_span_within(
        &tp,
        expected_min - 1e-2,
        expected_max + 1e-2,
        "Contour2D open-chain extension",
    )?;
    if (obs_min - expected_min).abs() > 1e-3 || (obs_max - expected_max).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "open-chain extension expected [{expected_min:.3}, {expected_max:.3}], got [{obs_min:.3}, {obs_max:.3}]"
        )));
    }
    Ok(())
}

fn given_contour2d_clip_to_stock_bounds(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_contour2d_clip_to_stock_bounds")?;
    let lx = world.rng.f64_step("cnt_clip_lx_mm", 46.0, 58.0, 2.0);
    let ly = world.rng.f64_step("cnt_clip_ly_mm", 36.0, 44.0, 2.0);
    let over = world.rng.f64_step("cnt_clip_over_mm", 8.0, 14.0, 2.0);

    let (project, doc) = build_contour_plate_project(lx, ly, -over, lx + over, 0.0, true)?;
    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_bounds_mig.contour_stock_lx_mm = lx;
    Ok(())
}

fn then_contour2d_clips_to_stock_bounds(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.cam_bounds_mig.contour_stock_lx_mm;
    let tp = cached_tp(world, 0, 0, "op_cnt")?;
    let (obs_min, obs_max) =
        verify_cut_x_span_within(&tp, -1e-3, lx + 1e-3, "Contour2D clip_to_stock_bounds")?;
    if ((obs_max - obs_min) - lx).abs() > 1e-2 {
        return Err(StepError::Assertion(format!(
            "clip_to_stock_bounds expected span [0..{lx:.2}], got [{obs_min:.4}..{obs_max:.4}]"
        )));
    }
    Ok(())
}

// ── Scenario 15: Wider-Shank Overhang Reach Limits ───────────────────────────────────────────────

fn given_overhang_tflange_wider_shank(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_overhang_tflange_wider_shank")?;
    let roof_top_z = world.rng.f64_step("shank_roof_top_z_mm", 15.5, 17.5, 0.5);
    let stl = build_overhanging_t_flange_stl(roof_top_z);
    let doc = load_mesh_cad_document("t_flange.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load T-flange STL: {e}")))?;

    let mut setup = Setup::new("setup_tflange", "T-Flange Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Center,
            y: AxisAnchor::Center,
            z: AxisAnchor::Min,
        },
    };
    setup.stock = StockConfig::RelativeBox {
        symmetric_xy: true,
        side_pos_x: ParamLength::from_mm(4.0),
        side_neg_x: ParamLength::from_mm(4.0),
        side_pos_y: ParamLength::from_mm(4.0),
        side_neg_y: ParamLength::from_mm(4.0),
        top_offset_z: ParamLength::from_mm(0.5),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(roof_top_z + 0.5),
        round_increment_mm: None,
    };

    let tool = make_flat_tool("t_reduced", 1, 4.0, 8.0, 8.0, 18.0);

    let mut op_adap = Operation::new("op_adap3d", "Adaptive 3D Rough", OperationKind::Adaptive3D);
    op_adap.tool_id = Some(tool.id.clone());
    op_adap.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 2.0);
    op_adap.passes.stock_to_leave_radial = ParamLength::from_mm(0.2);
    op_adap.passes.stock_to_leave_axial = ParamLength::from_mm(0.1);
    if let StrategyParams::Adaptive3D(p) = op_adap.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
        p.max_roughing_stepdown = ParamLength::from_mm(4.0);
        p.fine_stepdown = ParamLength::from_mm(2.0);
        p.adaptive.optimal_load = ParamLength::from_mm(1.5);
        p.detect_flats = true;
    }

    let mut op_wl = Operation::new("op_wl3d", "Waterline 3D Finish", OperationKind::Waterline3D);
    op_wl.tool_id = Some(tool.id.clone());
    op_wl.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 2.5);
    op_wl.passes.max_stepdown = ParamLength::from_mm(2.5);
    if let StrategyParams::Waterline3D(p) = op_wl.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolOutsideBoundary;
        p.adaptive_stepdown = false;
        p.detect_flats = true;
    }

    setup.operations.push(op_adap);
    setup.operations.push(op_wl);

    let mut project = project_with_model("T-Flange Shank", "t_flange.stl", &stl, setup);
    project.ensure_tool_embedded(&tool);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    Ok(())
}

fn then_overhang_wider_shank_warns_and_sim_clean(world: &mut BddWorld) -> Result<(), StepError> {
    let tp_adap = cached_tp(world, 0, 0, "op_adap3d")?;
    let tp_wl = cached_tp(world, 0, 1, "op_wl3d")?;
    verify_toolpath_has_warning_containing(
        &tp_adap,
        &["Reach-limit", "shank"],
        "Adaptive3D shank reach",
    )?;
    verify_toolpath_has_warning_containing(
        &tp_wl,
        &["Reach-limit", "shank"],
        "Waterline3D shank reach",
    )?;

    let sim = world
        .sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("sim_results".to_string()))?;
    verify_sim_has_none_of_kinds(
        sim,
        &[
            SimIssueKind::FluteLengthExceeded,
            SimIssueKind::HolderCollision,
            SimIssueKind::TargetModelGouge,
            SimIssueKind::RapidIntoStock,
        ],
        "Wider-shank Adaptive3D + Waterline3D",
    )
}

// ── Scenario 16: Limited-Stickout Holder Clearance Limits ────────────────────────────────────────

fn given_overhang_tflange_limited_stickout(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_overhang_tflange_limited_stickout")?;
    let roof_top_z = world.rng.f64_step("holder_roof_top_z_mm", 21.0, 23.0, 0.5);
    let stl = build_overhanging_t_flange_stl(roof_top_z);
    let doc = load_mesh_cad_document("t_flange_tall.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load tall T-flange STL: {e}")))?;

    let mut setup = Setup::new("setup_tflange_tall", "Tall T-Flange", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Center,
            y: AxisAnchor::Center,
            z: AxisAnchor::Min,
        },
    };
    setup.stock = StockConfig::RelativeBox {
        symmetric_xy: true,
        side_pos_x: ParamLength::from_mm(10.0),
        side_neg_x: ParamLength::from_mm(10.0),
        side_pos_y: ParamLength::from_mm(10.0),
        side_neg_y: ParamLength::from_mm(10.0),
        top_offset_z: ParamLength::from_mm(0.5),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(roof_top_z + 0.5),
        round_increment_mm: None,
    };

    let tool = make_flat_tool("t_holder_test", 3, 6.0, 14.0, 6.0, 18.0);

    let mut op_adap = Operation::new("op_adap_h", "Adaptive 3D Holder", OperationKind::Adaptive3D);
    op_adap.tool_id = Some(tool.id.clone());
    op_adap.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 2.0);
    op_adap.passes.stock_to_leave_radial = ParamLength::from_mm(0.2);
    op_adap.passes.stock_to_leave_axial = ParamLength::from_mm(0.1);
    if let StrategyParams::Adaptive3D(p) = op_adap.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
        p.max_roughing_stepdown = ParamLength::from_mm(6.0);
        p.fine_stepdown = ParamLength::from_mm(2.0);
        p.adaptive.optimal_load = ParamLength::from_mm(2.0);
        p.detect_flats = true;
    }

    let mut op_wl = Operation::new("op_wl_h", "Waterline 3D Holder", OperationKind::Waterline3D);
    op_wl.tool_id = Some(tool.id.clone());
    op_wl.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 2.5);
    op_wl.passes.max_stepdown = ParamLength::from_mm(3.0);
    if let StrategyParams::Waterline3D(p) = op_wl.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolOutsideBoundary;
        p.adaptive_stepdown = false;
        p.detect_flats = true;
    }

    setup.operations.push(op_adap);
    setup.operations.push(op_wl);

    let mut project = project_with_model("T-Flange Holder", "t_flange_tall.stl", &stl, setup);
    project.ensure_tool_embedded(&tool);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    Ok(())
}

fn then_overhang_limited_stickout_warns_and_sim_clean(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let tp_adap = cached_tp(world, 0, 0, "op_adap_h")?;
    let tp_wl = cached_tp(world, 0, 1, "op_wl_h")?;
    verify_toolpath_has_warning_containing(
        &tp_adap,
        &["Reach-limit", "holder"],
        "Adaptive3D holder reach",
    )?;
    verify_toolpath_has_warning_containing(
        &tp_wl,
        &["Reach-limit", "holder"],
        "Waterline3D holder reach",
    )?;

    let sim = world
        .sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("sim_results".to_string()))?;
    verify_sim_has_none_of_kinds(
        sim,
        &[
            SimIssueKind::HolderCollision,
            SimIssueKind::TargetModelGouge,
            SimIssueKind::RapidIntoStock,
        ],
        "Limited-stickout Adaptive3D + Waterline3D",
    )
}

// ── Scenario 17: 2.5D Operations Beneath Overhanging Bridge ──────────────────────────────────────

fn given_overhang_bridge_25d_ops(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_overhang_bridge_25d_ops")?;
    let bridge_half_y = world.rng.f64_step("bridge_half_y_mm", 4.5, 5.5, 0.5);
    let clear_hole_y = bridge_half_y + 6.5;

    let stl = build_stepped_overhanging_bridge_stl(bridge_half_y);
    let doc = load_mesh_cad_document("bridge_overhang.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load bridge STL: {e}")))?;

    let flat_4 = make_flat_tool("t_flat4", 1, 4.0, 18.0, 4.0, 28.0);
    let drill_4 = make_drill_tool("t_drill4", 2, 4.0, 20.0);

    let make_shelf_sketch = |sk_id: &str, setup_id: &str| {
        let mut layer = SketchLayer::new(sk_id, "Shelf Features", setup_id);
        layer.anchor = SketchAnchor::SetupXy {
            setup_id: setup_id.to_string(),
            plane_ref: SketchPlaneRef::WcsOrigin,
            z_offset: ParamLength::from_mm(4.0),
        };
        layer.entities.push(SketchEntityEntry {
            id: "e_pocket".to_string(),
            name: "Shelf Pocket".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Rectangle {
                anchor: RectAnchorMode::Center,
                x: ParamLength::from_mm(0.0),
                y: ParamLength::from_mm(0.0),
                width: ParamLength::from_mm(32.0),
                height: ParamLength::from_mm(32.0),
                corner_radius: ParamLength::from_mm(0.0),
                rotation_deg: 0.0,
            },
        });
        layer.entities.push(SketchEntityEntry {
            id: "e_contour".to_string(),
            name: "Shelf Contour".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Rectangle {
                anchor: RectAnchorMode::Center,
                x: ParamLength::from_mm(0.0),
                y: ParamLength::from_mm(0.0),
                width: ParamLength::from_mm(24.0),
                height: ParamLength::from_mm(26.0),
                corner_radius: ParamLength::from_mm(0.0),
                rotation_deg: 0.0,
            },
        });
        layer.entities.push(SketchEntityEntry {
            id: "e_hole_occ".to_string(),
            name: "Occluded Hole".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Circle {
                center_x: ParamLength::from_mm(0.0),
                center_y: ParamLength::from_mm(0.0),
                center_xy: None,
                diameter: ParamLength::from_mm(4.0),
            },
        });
        layer.entities.push(SketchEntityEntry {
            id: "e_hole_clr".to_string(),
            name: "Clear Hole".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Circle {
                center_x: ParamLength::from_mm(0.0),
                center_y: ParamLength::from_mm(clear_hole_y),
                center_xy: None,
                diameter: ParamLength::from_mm(4.0),
            },
        });
        layer.rebuild_regions(None);
        layer
    };

    let build_bridge_setup = |setup_id: &str, sk_id: &str, avoid: bool| {
        let mut setup = Setup::new(setup_id, setup_id, WorkOffsetSlot::G54);
        setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
            anchor: BoxAnchor27 {
                x: AxisAnchor::Center,
                y: AxisAnchor::Center,
                z: AxisAnchor::Min,
            },
        };
        setup.stock = StockConfig::RelativeBox {
            symmetric_xy: true,
            side_pos_x: ParamLength::from_mm(0.0),
            side_neg_x: ParamLength::from_mm(0.0),
            side_pos_y: ParamLength::from_mm(0.0),
            side_neg_y: ParamLength::from_mm(0.0),
            top_offset_z: ParamLength::from_mm(0.0),
            bottom_offset_z: ParamLength::from_mm(0.0),
            sheet_thickness_z: ParamLength::from_mm(20.0),
            round_increment_mm: None,
        };

        // 0: Facing
        let mut op_face = Operation::new(
            format!("op_face_{avoid}"),
            "Shelf Facing",
            OperationKind::Facing,
        );
        op_face.tool_id = Some(flat_4.id.clone());
        op_face
            .selections
            .push(GeometrySelectionItem::SketchEntity {
                sketch_id: sk_id.to_string(),
                entity_id: "e_pocket".to_string(),
                reverse: false,
                side_flip: false,
            });
        op_face.heights.top = HeightSpec::new(HeightReference::ModelBottom, 6.0);
        op_face.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 4.0);
        op_face.passes.multiple_depths = false;
        op_face.passes.avoid_model_overhangs = avoid;
        if let StrategyParams::Facing(p) = op_face.strategy_mut() {
            p.stepover = ParamLength::from_mm(2.5);
        }

        // 1: Pocket2D
        let mut op_pkt = Operation::new(
            format!("op_pkt_{avoid}"),
            "Shelf Pocket",
            OperationKind::Pocket2D,
        );
        op_pkt.tool_id = Some(flat_4.id.clone());
        op_pkt.selections.push(GeometrySelectionItem::SketchEntity {
            sketch_id: sk_id.to_string(),
            entity_id: "e_pocket".to_string(),
            reverse: false,
            side_flip: false,
        });
        op_pkt.heights.top = HeightSpec::new(HeightReference::ModelBottom, 6.0);
        op_pkt.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 4.0);
        op_pkt.passes.multiple_depths = false;
        op_pkt.passes.avoid_model_overhangs = avoid;
        if let StrategyParams::Pocket2D(p) = op_pkt.strategy_mut() {
            p.strategy = PocketStrategyKind::ContourParallel;
            p.stepover = ParamLength::from_mm(1.8);
            p.finish_wall_pass = false;
        }

        // 2: Contour2D
        let mut op_cnt = Operation::new(
            format!("op_cnt_{avoid}"),
            "Shelf Contour",
            OperationKind::Contour2D,
        );
        op_cnt.tool_id = Some(flat_4.id.clone());
        op_cnt.selections.push(GeometrySelectionItem::SketchEntity {
            sketch_id: sk_id.to_string(),
            entity_id: "e_contour".to_string(),
            reverse: false,
            side_flip: false,
        });
        op_cnt.heights.top = HeightSpec::new(HeightReference::ModelBottom, 6.0);
        op_cnt.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 4.0);
        op_cnt.passes.multiple_depths = false;
        op_cnt.passes.avoid_model_overhangs = avoid;
        if let StrategyParams::Contour2D(p) = op_cnt.strategy_mut() {
            p.compensation = ContourCompensation::LeftClimb;
        }

        // 3: DrillBore
        let mut op_drill = Operation::new(
            format!("op_drill_{avoid}"),
            "Shelf Holes",
            OperationKind::DrillBore,
        );
        op_drill.tool_id = Some(drill_4.id.clone());
        op_drill
            .selections
            .push(GeometrySelectionItem::SketchEntity {
                sketch_id: sk_id.to_string(),
                entity_id: "e_hole_occ".to_string(),
                reverse: false,
                side_flip: false,
            });
        op_drill
            .selections
            .push(GeometrySelectionItem::SketchEntity {
                sketch_id: sk_id.to_string(),
                entity_id: "e_hole_clr".to_string(),
                reverse: false,
                side_flip: false,
            });
        op_drill.heights.top = HeightSpec::new(HeightReference::ModelBottom, 4.0);
        op_drill.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 4.0);
        op_drill.passes.avoid_model_overhangs = avoid;
        if let StrategyParams::DrillBore(p) = op_drill.strategy_mut() {
            p.mode = HoleMachiningMode::Drill;
            p.tip_breakthrough = false;
        }

        setup.operations.push(op_face);
        setup.operations.push(op_pkt);
        setup.operations.push(op_cnt);
        setup.operations.push(op_drill);
        setup
    };

    // Setup 0: avoid=true (simulated via canonical volumetric sim step); Setup 1: avoid=false (warnings)
    let setup_safe = build_bridge_setup("s_bridge_safe", "sk_safe", true);
    let setup_warn = build_bridge_setup("s_bridge_warn", "sk_warn", false);

    let mut project =
        project_with_model("Bridge Overhang", "bridge_overhang.stl", &stl, setup_safe);
    project.setups.push(setup_warn);
    project
        .sketches
        .push(make_shelf_sketch("sk_safe", "s_bridge_safe"));
    project
        .sketches
        .push(make_shelf_sketch("sk_warn", "s_bridge_warn"));
    project.ensure_tool_embedded(&flat_4);
    project.ensure_tool_embedded(&drill_4);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    Ok(())
}

fn then_overhang_bridge_25d_warns_and_avoids_cleanly(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    // Setup 1 (avoid=false): all 4 ops must emit overhang warnings
    for (idx, label, needles) in [
        (0, "Facing default", &["overhanging"][..]),
        (
            1,
            "Pocket2D default",
            &["overhanging", "Avoid Model Overhangs"][..],
        ),
        (2, "Contour2D default", &["overhanging"][..]),
        (3, "DrillBore default", &["overhanging"][..]),
    ] {
        let tp = cached_tp(world, 1, idx, label)?;
        verify_toolpath_has_warning_containing(&tp, needles, label)?;
    }

    // Setup 0 (avoid=true): non-empty safe toolpaths + DrillBore skips occluded hole
    for (idx, label) in [
        (0, "Facing safe"),
        (1, "Pocket2D safe"),
        (2, "Contour2D safe"),
    ] {
        let tp = cached_tp(world, 0, idx, label)?;
        if tp.segments_wcs.is_empty() {
            return Err(StepError::Assertion(format!(
                "{label}: expected non-empty overhang-avoiding toolpath"
            )));
        }
    }
    let tp_drill_safe = cached_tp(world, 0, 3, "DrillBore safe")?;
    verify_toolpath_has_warning_containing(
        &tp_drill_safe,
        &["Skipped hole", "occluded"],
        "DrillBore overhang avoidance",
    )?;
    if tp_drill_safe.stats.pass_count != 1 {
        return Err(StepError::Assertion(format!(
            "DrillBore with avoid_model_overhangs=true should drill only 1 clear hole, got {}",
            tp_drill_safe.stats.pass_count
        )));
    }

    let sim = world
        .sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("sim_results".to_string()))?;
    verify_sim_has_none_of_kinds(
        sim,
        &[
            SimIssueKind::TargetModelGouge,
            SimIssueKind::HolderCollision,
        ],
        "2.5D overhang-avoiding ops beneath bridge",
    )
}

// ── Scenario 18: Standard Prismatic Bracket Emits Zero False Overhang Warnings ───────────────────

fn given_prismatic_bracket_25d_ops(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_prismatic_bracket_25d_ops")?;
    let side_allow = world.rng.f64_step("bracket_side_allow_mm", 1.5, 3.0, 0.5);
    let top_allow = world.rng.f64_step("bracket_top_allow_mm", 0.5, 1.5, 0.5);

    let step = sample_multi_feature_bracket_step(false)
        .map_err(|e| StepError::Execution(format!("build prismatic bracket STEP: {e}")))?;
    let doc = MonstertruckKernel
        .load_step_bytes("bracket.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load prismatic bracket STEP: {e}")))?;

    let mut setup = Setup::new("setup_bracket", "Prismatic Bracket", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    setup.stock = StockConfig::RelativeBox {
        symmetric_xy: true,
        side_pos_x: ParamLength::from_mm(side_allow),
        side_neg_x: ParamLength::from_mm(side_allow),
        side_pos_y: ParamLength::from_mm(side_allow),
        side_neg_y: ParamLength::from_mm(side_allow),
        top_offset_z: ParamLength::from_mm(top_allow),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(20.0 + top_allow),
        round_increment_mm: None,
    };

    let starter = default_starter_tool_library();
    let flat_6 = starter
        .tools
        .iter()
        .find(|t| {
            matches!(
                t.geometry,
                CutterGeometry::FlatEndmill { diameter_mm, .. } if (diameter_mm - 6.0).abs() < 0.2
            )
        })
        .ok_or_else(|| StepError::Execution("missing starter 6mm FlatEndmill".to_string()))?
        .clone();
    let chamfer_tool = starter
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::ChamferMill { .. }))
        .ok_or_else(|| StepError::Execution("missing starter ChamferMill".to_string()))?
        .clone();
    let drill_6 = make_drill_tool("t_drill_6", 8, 6.0, 24.0);

    // 0: Facing
    let mut op_face = Operation::new("op_face", "Face Top", OperationKind::Facing);
    op_face.tool_id = Some(flat_6.id.clone());

    // 1: Pocket2D on Pocket A floor (Z = 12.0)
    let pkt_floor = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && (origin_mm.z - 12.0).abs() < 0.05 && !f.inner_loops.is_empty()
            )
        })
        .ok_or_else(|| StepError::Execution("missing bracket Pocket A floor face".to_string()))?;
    let pkt_binding = doc
        .bind_face(pkt_floor.id)
        .ok_or_else(|| StepError::Execution("failed to bind Pocket A floor".to_string()))?;
    let mut op_pkt = Operation::new("op_pkt", "Pocket A", OperationKind::Pocket2D);
    op_pkt.tool_id = Some(flat_6.id.clone());
    op_pkt.selections.push(GeometrySelectionItem::PlanarFace {
        binding: pkt_binding,
    });

    // 2: Contour2D around outer top face (Z = 20.0)
    let top_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && (origin_mm.z - 20.0).abs() < 0.05
            )
        })
        .ok_or_else(|| StepError::Execution("missing bracket top face".to_string()))?;
    let top_binding = doc
        .bind_face(top_face.id)
        .ok_or_else(|| StepError::Execution("failed to bind bracket top face".to_string()))?;
    let mut op_cnt = Operation::new("op_cnt", "Outer Profile", OperationKind::Contour2D);
    op_cnt.tool_id = Some(flat_6.id.clone());
    op_cnt.selections.push(GeometrySelectionItem::PlanarFace {
        binding: top_binding.clone(),
    });
    op_cnt.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);

    // 3: DrillBore on Ø6 mm through-holes
    let r3_seed = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    radius_mm,
                    is_internal: true,
                    ..
                } if (radius_mm - 3.0).abs() < 0.05
            )
        })
        .ok_or_else(|| StepError::Execution("missing Ø6 through-hole face".to_string()))?
        .id;
    let mut op_drill = Operation::new("op_drill", "Drill Holes", OperationKind::DrillBore);
    op_drill.tool_id = Some(drill_6.id.clone());
    for fid in find_same_diameter_holes(&doc, r3_seed, 1e-3, 1e-3) {
        let b = doc
            .bind_face(fid)
            .ok_or_else(|| StepError::Execution("failed to bind hole face".to_string()))?;
        op_drill
            .selections
            .push(GeometrySelectionItem::CylindricalHole { binding: b });
    }

    // 4: ChamferTrace on top face perimeter
    let mut op_ch = Operation::new("op_ch", "Top Edge Chamfer", OperationKind::ChamferTrace);
    op_ch.tool_id = Some(chamfer_tool.id.clone());
    op_ch.selections.push(GeometrySelectionItem::PlanarFace {
        binding: top_binding,
    });
    if let StrategyParams::ChamferTrace(p) = op_ch.strategy_mut() {
        p.mode = ChamferTraceMode::EdgeChamfer;
        p.chamfer_source = ChamferSourceMode::SharpEdge {
            width: ParamLength::from_mm(0.5),
        };
    }

    setup.operations.push(op_face);
    setup.operations.push(op_pkt);
    setup.operations.push(op_cnt);
    setup.operations.push(op_drill);
    setup.operations.push(op_ch);

    let mut project =
        project_with_model("Prismatic Bracket", "bracket.step", step.as_bytes(), setup);
    project.ensure_tool_embedded(&flat_6);
    project.ensure_tool_embedded(&chamfer_tool);
    project.ensure_tool_embedded(&drill_6);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    Ok(())
}

fn then_prismatic_bracket_emits_zero_overhang_warnings(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    for (idx, label) in [
        (0, "Facing"),
        (1, "Pocket2D"),
        (2, "Contour2D"),
        (3, "DrillBore"),
        (4, "ChamferTrace"),
    ] {
        let tp = cached_tp(world, 0, idx, label)?;
        if tp.warnings.iter().any(|w| w.contains("overhanging")) {
            return Err(StepError::Assertion(format!(
                "Normal prismatic {label} emitted false overhang warning: {:?}",
                tp.warnings
            )));
        }
    }
    Ok(())
}

// ── Shared Machined-Part Volumetric Simulation `When` Step ───────────────────────────────────────

fn when_run_volumetric_sim_on_machined_part(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let setup = project
        .setups
        .get(world.active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    let resolved = setup
        .resolve_with_sketches(doc, &project.sketches, project.display_units)
        .map_err(|e| StepError::Execution(format!("resolve setup for machined-part sim: {e}")))?;

    let template = TriDexelStock::from_stock_spec(
        &stock_shape_spec_from_cam(&resolved.stock),
        SimResolution::Standard,
    )
    .map_err(|e| StepError::Execution(format!("build TriDexel template: {e}")))?;
    let init_stock = extract_tridexel_target_from_cad(doc, &resolved, &[], &template)
        .ok_or_else(|| StepError::Execution("extract machined part stock failed".to_string()))?;

    let mut owned_tps = Vec::new();
    let mut owned_tools = Vec::new();
    let mut op_indices = Vec::new();
    for (op_idx, op) in setup.operations.iter().enumerate() {
        if op.suppressed {
            continue;
        }
        let (_, tp) = world
            .toolpath_cache
            .get_for_operation(project, world.active_setup_idx, op_idx, world.cad_revision)
            .ok_or_else(|| {
                StepError::MissingState(format!("cached toolpath for op '{}'", op.id))
            })?;
        let tool_id = op
            .tool_id
            .as_ref()
            .ok_or_else(|| StepError::Execution(format!("op '{}' missing tool_id", op.id)))?;
        let tool = project
            .tools
            .iter()
            .find(|t| &t.id == tool_id)
            .ok_or_else(|| {
                StepError::Execution(format!("tool '{}' missing from project", tool_id.0))
            })?
            .clone();
        owned_tps.push(tp);
        owned_tools.push(tool);
        op_indices.push(op_idx);
    }

    let sim_ops: Vec<SimOperationInput<'_>> = op_indices
        .iter()
        .enumerate()
        .map(|(i, &op_idx)| {
            SimOperationInput::from_operation(
                &setup.operations[op_idx],
                &owned_tools[i],
                &owned_tps[i],
            )
        })
        .collect();

    let sim = run_setup_simulation(&SetupSimulationInput {
        doc,
        setup: &resolved,
        target_bodies: &[],
        fixtures: &[],
        operations: &sim_ops,
        resolution: SimResolution::Standard,
        kinematics: MachineKinematicsConfig::default(),
        verify_config: SimVerificationConfig::default(),
        initial_stock: Some(&init_stock),
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        engine: SimEngineKind::TriDexel,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..SetupSimulationInput::new(doc, &resolved, &[])
    })
    .map_err(|e| StepError::Execution(format!("machined-part volumetric sim failed: {e}")))?;

    world.sim_results = vec![sim];
    Ok(())
}

// ── Scenario 19: Lollipop Underside Back-Chamfer ─────────────────────────────────────────────────

fn given_lollipop_underside_deburr_setup(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_lollipop_underside_deburr_setup")?;
    let chamfer_w = world.rng.f64_step("lolli_deburr_w_mm", 0.4, 0.6, 0.1);
    let wall_clr = world.rng.f64_step("lolli_deburr_clr_mm", 0.12, 0.20, 0.04);

    let step = sample_overhang_flange_step()
        .map_err(|e| StepError::Execution(format!("build overhang flange STEP: {e}")))?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "overhang_flange.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load overhang flange STEP: {e}")))?;

    let mut setup = Setup::new("s_lolli_deb", "Lollipop Underside", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(18.0),
        round_increment_mm: None,
    };

    let lolli_6 = starter_lollipop_6mm();
    let mut op = Operation::new(
        "op_deburr_underside",
        "Lollipop Back-Chamfer",
        OperationKind::Deburr3D,
    );
    op.tool_id = Some(lolli_6.id.clone());
    op.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams {
        chamfer_width: ParamLength::from_mm(chamfer_w),
        wall_clearance: ParamLength::from_mm(wall_clr),
        auto_detect_edges: true,
        min_dihedral_angle_deg: 15.0,
        exclude_vertical_edges: true,
        allow_underside_back_chamfer: true,
        ..Deburr3DParams::default()
    }));
    setup.operations.push(op);

    let mut project = project_with_model(
        "Lollipop Back-Chamfer",
        "overhang_flange.step",
        step.as_bytes(),
        setup,
    );
    project.ensure_tool_embedded(&lolli_6);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    Ok(())
}

fn then_lollipop_underside_deburr_clean(world: &mut BddWorld) -> Result<(), StepError> {
    let tp = cached_tp(world, 0, 0, "op_deburr_underside")?;
    let underside_cut_count = tp
        .segments_wcs
        .iter()
        .filter(|s| is_cut_or_finish_motion(s) && s.start_wcs.z < 9.0 && s.end_wcs.z < 9.0)
        .count();
    if underside_cut_count < 10 {
        return Err(StepError::Assertion(format!(
            "expected >= 10 lollipop underside back-chamfer cut segments (tip Z < 9 mm), got {underside_cut_count}"
        )));
    }
    let sim = world
        .sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("sim_results".to_string()))?;
    if sim.has_critical_errors() {
        return Err(StepError::Assertion(format!(
            "Lollipop underside back-chamfer had critical errors: {:#?}",
            sim.diagnostics
        )));
    }
    if sim.removed_volume_mm3 <= 5.0 {
        return Err(StepError::Assertion(format!(
            "Lollipop underside back-chamfer expected removed bevel volume > 5 mm³, got {:.3}",
            sim.removed_volume_mm3
        )));
    }
    Ok(())
}

// ── Scenario 20: Auto-Detect Sharp Edges Ignores Smooth Fillets & Vertical Walls ─────────────────

fn given_auto_detect_sharp_edges_deburr_setup(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_auto_detect_sharp_edges_deburr_setup")?;
    let chamfer_w = world.rng.f64_step("auto_deb_w_mm", 0.4, 0.6, 0.1);
    let tip_off = world.rng.f64_step("auto_deb_tip_off_mm", 0.6, 0.9, 0.1);

    let step = sample_machined_plate_step()
        .map_err(|e| StepError::Execution(format!("build plate STEP: {e}")))?;
    let doc = MonstertruckKernel
        .load_step_bytes("plate.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load plate STEP: {e}")))?;

    let mut setup = Setup::new("s_auto_deb", "Auto-Detect Sharp Edges", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    let resolved = setup
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve plate setup: {e}")))?;
    let top_z = resolved.model_aabb_wcs.max.z;

    let lib = default_starter_tool_library();
    let chamfer_90 = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::ChamferMill { .. }))
        .ok_or_else(|| StepError::Execution("missing starter ChamferMill".to_string()))?
        .clone();

    let mut op = Operation::new("op_auto_deburr", "Auto Deburr", OperationKind::Deburr3D);
    op.tool_id = Some(chamfer_90.id.clone());
    op.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams {
        chamfer_width: ParamLength::from_mm(chamfer_w),
        tip_offset: ParamLength::from_mm(tip_off),
        wall_clearance: ParamLength::from_mm(0.15),
        auto_detect_edges: true,
        min_dihedral_angle_deg: 15.0,
        exclude_vertical_edges: true,
        ..Deburr3DParams::default()
    }));
    setup.operations.push(op);

    let mut project = project_with_model("Auto Sharp Deburr", "plate.step", step.as_bytes(), setup);
    project.ensure_tool_embedded(&chamfer_90);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_bounds_mig.auto_deburr_expected_z_mm = top_z - chamfer_w - tip_off;
    Ok(())
}

fn then_auto_detect_sharp_edges_clean(world: &mut BddWorld) -> Result<(), StepError> {
    let expected_z = world.cam_bounds_mig.auto_deburr_expected_z_mm;
    let tp = cached_tp(world, 0, 0, "op_auto_deburr")?;

    let mut cut_count = 0usize;
    for seg in &tp.segments_wcs {
        if is_cut_or_finish_motion(seg) {
            cut_count += 1;
            let dz = (seg.end_wcs.z - seg.start_wcs.z).abs();
            if dz >= 1e-3 {
                return Err(StepError::Assertion(format!(
                    "expected only horizontal top sharp edges (vertical excluded), got dz={dz:.4}"
                )));
            }
            if (seg.start_wcs.z - expected_z).abs() >= 0.05 {
                return Err(StepError::Assertion(format!(
                    "expected chamfer tip Z ~{expected_z:.3}, got {:.3}",
                    seg.start_wcs.z
                )));
            }
        }
    }
    if cut_count < 20 {
        return Err(StepError::Assertion(format!(
            "expected >= 20 sharp upper edge cut segments, got {cut_count}"
        )));
    }

    let sim = world
        .sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("sim_results".to_string()))?;
    if sim.has_critical_errors() {
        return Err(StepError::Assertion(format!(
            "Auto-detected plate Deburr3D had critical errors: {:#?}",
            sim.diagnostics
        )));
    }
    Ok(())
}

// ── Scenario 21: 3D Lollipop Undercut Neck Clipping & Open-Air Entry ─────────────────────────────

fn given_lollipop_undercut_neck_clipping_setup(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_lollipop_undercut_neck_clipping_setup")?;
    let len_x = world.rng.f64_step("lolli_wall_len_x_mm", 52.0, 64.0, 4.0);
    let neck_clr = world.rng.f64_step("lolli_neck_clr_mm", 0.20, 0.35, 0.05);

    let prof_yz = [
        (0.0, 0.0),
        (14.0, 0.0),
        (14.0, 10.0),
        (20.0, 16.0),
        (20.0, 20.0),
        (0.0, 20.0),
    ];
    let stl = build_extruded_yz_prism_stl(&prof_yz, 0.0, len_x, (7.0, 10.0));
    let doc = load_mesh_cad_document("m66_overhang.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load overhang prism STL: {e}")))?;

    let mut setup = Setup::new("s_u3d_clip", "3D Undercut Neck Clip", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(20.0),
        round_increment_mm: None,
    };

    let lolli_6 = starter_lollipop_6mm();
    let (r_sphere, r_neck) = match lolli_6.geometry {
        CutterGeometry::LollipopEndmill {
            diameter_mm,
            neck_diameter_mm,
            ..
        } => (0.5 * diameter_mm, 0.5 * neck_diameter_mm),
        _ => {
            return Err(StepError::Execution(
                "starter_lollipop_6mm was not a LollipopEndmill".to_string(),
            ));
        }
    };

    let mut op = Operation::new("op_u3d", "3D Lollipop Undercut", OperationKind::Undercut3D);
    op.tool_id = Some(lolli_6.id.clone());
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.strategy = Some(StrategyParams::Undercut3D(Undercut3DParams {
        z_stepdown: ParamLength::from_mm(0.35),
        use_cusp_height: false,
        target_cusp: ParamLength::from_mm(0.025),
        min_overhang_angle_deg: 5.0,
        neck_clearance: ParamLength::from_mm(neck_clr),
        stock_to_leave: ParamLength::from_mm(0.0),
        lead_out_distance: ParamLength::from_mm(4.0),
        climb_direction: true,
        ..Undercut3DParams::default()
    }));
    setup.operations.push(op);

    let mut project = project_with_model("3D Lollipop Neck Clip", "m66_overhang.stl", &stl, setup);
    project.ensure_tool_embedded(&lolli_6);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_bounds_mig.lollipop_wall_len_x_mm = len_x;
    world.cam_bounds_mig.lollipop_lip_y_mm = 20.0;
    world.cam_bounds_mig.lollipop_r_sphere_mm = r_sphere;
    world.cam_bounds_mig.lollipop_r_neck_mm = r_neck;
    world.cam_bounds_mig.lollipop_neck_clr_mm = neck_clr;
    Ok(())
}

fn then_lollipop_undercut_neck_clipping_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_bounds_mig;
    let tp = cached_tp(world, 0, 0, "op_u3d")?;
    verify_lollipop_neck_clipping_and_open_air(
        &tp,
        st.lollipop_lip_y_mm,
        st.lollipop_r_sphere_mm,
        st.lollipop_r_neck_mm,
        st.lollipop_neck_clr_mm,
    )?;

    let sim = world
        .sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("sim_results".to_string()))?;
    if sim.has_critical_errors() {
        return Err(StepError::Assertion(format!(
            "Undercut3D Lollipop had critical errors: {:#?}",
            sim.diagnostics
        )));
    }
    if sim.removed_volume_mm3 <= 15.0 {
        return Err(StepError::Assertion(format!(
            "Undercut3D Lollipop must carve measurable undercut material (> 15 mm³), got {:.3}",
            sim.removed_volume_mm3
        )));
    }
    let td = sim
        .as_tridexel()
        .ok_or_else(|| StepError::Assertion("expected volumetric stock result".to_string()))?;
    let y_plane = td.y_plane();
    let mid_x = 0.5 * st.lollipop_wall_len_x_mm;
    let u_mid = ((mid_x - y_plane.origin_u_mm) / y_plane.du_mm)
        .round()
        .clamp(0.0, (y_plane.nu.saturating_sub(1)) as f64) as usize;
    let v_z18 = ((18.0 - y_plane.origin_v_mm) / y_plane.dv_mm)
        .round()
        .clamp(0.0, (y_plane.nv.saturating_sub(1)) as f64) as usize;
    let roof_spans = y_plane.ray_spans(u_mid, v_z18);
    if roof_spans.len() != 1 || roof_spans[0].max_mm <= st.lollipop_lip_y_mm - 0.2 {
        return Err(StepError::Assertion(format!(
            "overhanging roof at Z=18 must stay intact out to Y={:.1}, got spans={roof_spans:?}",
            st.lollipop_lip_y_mm
        )));
    }
    Ok(())
}

// ── Scenario 22: Pre-Drilled STEP Hole + Helical Thread Milling ──────────────────────────────────

fn given_pre_drilled_step_hole_thread_mill_setup(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_pre_drilled_step_hole_thread_mill_setup")?;
    let thread_depth = world.rng.f64_step("tm_depth_mm", 8.5, 11.5, 1.0);
    let radial_passes = world.rng.u32_range("tm_radial_passes", 1, 2);

    let step = sample_machined_plate_step()
        .map_err(|e| StepError::Execution(format!("build plate STEP: {e}")))?;
    let doc = MonstertruckKernel
        .load_step_bytes("plate.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load plate STEP: {e}")))?;

    let hole_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(f.surface, SurfaceKind::Cylinder { radius_mm, .. } if (radius_mm - 4.0).abs() < 0.05)
        })
        .ok_or_else(|| StepError::Execution("missing Ø8mm cylindrical bore in sample plate".to_string()))?;
    let binding = doc
        .bind_face(hole_face.id)
        .ok_or_else(|| StepError::Execution("failed to bind Ø8mm bore face".to_string()))?;
    let hole_sel = vec![GeometrySelectionItem::CylindricalHole { binding }];

    let drill_8 = make_drill_tool("t_drill_8", 6, 8.0, 28.0);
    let lib = default_starter_tool_library();
    let tm_475 = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::ThreadMill { .. }))
        .ok_or_else(|| StepError::Execution("missing starter ThreadMill".to_string()))?
        .clone();

    let mut setup = Setup::new("s_step_tm", "STEP Thread Setup", WorkOffsetSlot::G54);

    let mut op_drill = Operation::new("op_drill_8", "Drill Pilot", OperationKind::DrillBore);
    op_drill.tool_id = Some(drill_8.id.clone());
    op_drill.selections = hole_sel.clone();
    op_drill.heights.bottom = HeightSpec::new(HeightReference::StockBottom, -3.5);

    let mut op_tm = Operation::new("op_tm_m9", "Thread Mill", OperationKind::ThreadMill);
    op_tm.tool_id = Some(tm_475.id.clone());
    op_tm.selections = hole_sel;
    op_tm.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_tm.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -thread_depth);
    op_tm.strategy = Some(StrategyParams::ThreadMill(ThreadMillParams {
        form: ThreadFormKind::InternalHole,
        handedness: ThreadHandedness::RightHand,
        cut_direction: ThreadCutDirection::Climb,
        standard_preset: None,
        major_diameter: ParamLength::from_mm(9.0),
        pitch: ParamLength::from_mm(1.0),
        pitch_diameter_offset: ParamLength::from_mm(0.0),
        radial_passes,
        spring_passes: 1,
        lead_in_clearance: ParamLength::from_mm(0.5),
        compensate_centerline_feed: true,
        optimize_hole_order: true,
    }));

    setup.operations.push(op_drill);
    setup.operations.push(op_tm);

    let mut project = project_with_model("STEP Thread Mill", "plate.step", step.as_bytes(), setup);
    project.ensure_tool_embedded(&drill_8);
    project.ensure_tool_embedded(&tm_475);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    Ok(())
}

fn then_pre_drilled_thread_mill_zero_diagnostics(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = world
        .sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("sim_results".to_string()))?;
    if sim.has_critical_errors() {
        return Err(StepError::Assertion(format!(
            "Pre-drilled + thread-milled setup reported critical errors: {:#?}",
            sim.diagnostics
        )));
    }
    let bad_tm = sim.diagnostics.iter().any(|d| {
        d.op_id == "op_tm_m9"
            && matches!(
                d.kind,
                SimIssueKind::FluteLengthExceeded | SimIssueKind::TargetModelGouge
            )
    });
    if bad_tm {
        return Err(StepError::Assertion(format!(
            "Thread mill within neck reach must not report gouge or flute-reach diagnostics: {:#?}",
            sim.diagnostics
        )));
    }
    Ok(())
}

// ── Scenario 23: Thread Mill Fault Injection (Missing Pilot & Over-Depth Neck Reach) ─────────────

fn build_internal_helical_thread_tp(
    op_id: &str,
    center: DVec2,
    r_path: f64,
    pitch: f64,
    z_bottom: f64,
    n_turns: u32,
) -> GeneratedToolpath {
    let mut b = ToolpathBuilder::new(op_id);
    b.push_event(ClEvent::SpindleStart {
        rpm: 10_000.0,
        direction: SpindleDirection::Cw,
    });
    b.rapid_to(DVec3::new(center.x, center.y, 8.0));
    b.rapid_to(DVec3::new(center.x, center.y, 2.0));
    b.linear_to(
        DVec3::new(center.x, center.y, z_bottom),
        400.0,
        MotionRole::Plunge,
    );

    let dz_lead = 0.5 * pitch;
    let r_lead = 0.5 * r_path;
    let c_lead = DVec2::new(center.x + r_lead, center.y);
    let z_helix_start = z_bottom + dz_lead;
    b.arc_xy_to(XyArcMove {
        end_wcs: DVec3::new(center.x + r_path, center.y, z_helix_start),
        center_xy: c_lead,
        radius_mm: r_lead,
        ccw: true,
        turns: 0,
        feed_mm_min: 300.0,
        role: MotionRole::LeadIn,
    });

    let mut cur_z = z_helix_start;
    for _ in 0..n_turns {
        let quads = [
            (
                DVec2::new(center.x, center.y + r_path),
                cur_z + 0.25 * pitch,
            ),
            (
                DVec2::new(center.x - r_path, center.y),
                cur_z + 0.50 * pitch,
            ),
            (
                DVec2::new(center.x, center.y - r_path),
                cur_z + 0.75 * pitch,
            ),
            (DVec2::new(center.x + r_path, center.y), cur_z + pitch),
        ];
        for (xy, z_end) in quads {
            b.arc_xy_to(XyArcMove {
                end_wcs: DVec3::new(xy.x, xy.y, z_end),
                center_xy: center,
                radius_mm: r_path,
                ccw: true,
                turns: 0,
                feed_mm_min: 400.0,
                role: MotionRole::FinishCut,
            });
        }
        cur_z += pitch;
    }

    b.arc_xy_to(XyArcMove {
        end_wcs: DVec3::new(center.x, center.y, cur_z + dz_lead),
        center_xy: c_lead,
        radius_mm: r_lead,
        ccw: true,
        turns: 0,
        feed_mm_min: 300.0,
        role: MotionRole::LeadOut,
    });
    b.rapid_to(DVec3::new(center.x, center.y, 8.0));
    b.finish()
}

fn given_thread_mill_fault_injection_setup(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_thread_mill_fault_injection_setup")?;
    world.cam_bounds_mig.tm_fault_no_pilot_z_mm =
        -world.rng.f64_step("tm_no_pilot_depth_mm", 7.0, 9.5, 0.5);
    world.cam_bounds_mig.tm_fault_too_deep_z_mm =
        -world.rng.f64_step("tm_too_deep_depth_mm", 17.5, 19.5, 0.5);
    world.cam_bounds_mig.tm_no_pilot_sims.clear();
    world.cam_bounds_mig.tm_too_deep_sims.clear();
    Ok(())
}

fn when_simulate_thread_mill_fault_sequences(world: &mut BddWorld) -> Result<(), StepError> {
    let lib = default_starter_tool_library();
    let tm_475 = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::ThreadMill { .. }))
        .ok_or_else(|| StepError::Execution("missing starter ThreadMill".to_string()))?;
    let pilot_drill = make_drill_tool("t_pilot_68", 6, 6.8, 26.0);

    let aabb = Aabb3::new(DVec3::new(-15.0, -15.0, -22.0), DVec3::new(15.0, 15.0, 0.0));
    let resolved = ResolvedSetup {
        frame: RigidFrame3::IDENTITY,
        model_aabb_wcs: aabb,
        stock: ResolvedStockGeometry::Box { aabb_wcs: aabb },
        rotary: None,
        clearance_z_wcs: 12.0,
        retract_z_wcs: 5.0,
    };
    let doc = CadDocument::empty();

    let tp_no_pilot = build_internal_helical_thread_tp(
        "op_no_pilot",
        DVec2::ZERO,
        1.625,
        1.25,
        world.cam_bounds_mig.tm_fault_no_pilot_z_mm,
        4,
    );

    let mut b_deep_drill = ToolpathBuilder::new("op_deep_pilot");
    b_deep_drill.rapid_to(DVec3::new(0.0, 0.0, 8.0));
    b_deep_drill.linear_to(DVec3::new(0.0, 0.0, -25.0), 300.0, MotionRole::Plunge);
    b_deep_drill.rapid_to(DVec3::new(0.0, 0.0, 8.0));
    let tp_deep_drill = b_deep_drill.finish();

    let tp_too_deep = build_internal_helical_thread_tp(
        "op_too_deep",
        DVec2::ZERO,
        1.625,
        1.25,
        world.cam_bounds_mig.tm_fault_too_deep_z_mm,
        2,
    );

    let mut no_pilot_sims = Vec::new();
    let mut too_deep_sims = Vec::new();

    for (label, engine) in [
        ("Heightmap", SimEngineKind::Heightmap),
        ("TriDexel", SimEngineKind::TriDexel),
    ] {
        let sim_no_pilot = run_setup_simulation(&SetupSimulationInput {
            doc: &doc,
            setup: &resolved,
            target_bodies: &[],
            fixtures: &[],
            operations: &[SimOperationInput {
                op_id: "op_no_pilot",
                op_name: "Un-Drilled Thread Plunge",
                tool: tm_475,
                fallback_spindle_rpm: 10_000.0,
                intentional_edge_break_mm: 0.0,
                toolpath: &tp_no_pilot,
            }],
            resolution: SimResolution::Standard,
            kinematics: MachineKinematicsConfig::default(),
            verify_config: SimVerificationConfig::default(),
            initial_stock: None,
            initial_raw_volume_mm3: None,
            carried_over_from_setup: None,
            cancel: None,
            engine,
            backend_choice: SimComputeBackendChoice::Cpu,
            ..SetupSimulationInput::new(&doc, &resolved, &[])
        })
        .map_err(|e| StepError::Execution(format!("no-pilot thread sim ({label}) failed: {e}")))?;

        let sim_too_deep = run_setup_simulation(&SetupSimulationInput {
            doc: &doc,
            setup: &resolved,
            target_bodies: &[],
            fixtures: &[],
            operations: &[
                SimOperationInput {
                    op_id: "op_deep_pilot",
                    op_name: "Deep Pilot Drill",
                    tool: &pilot_drill,
                    fallback_spindle_rpm: 3_500.0,
                    intentional_edge_break_mm: 0.0,
                    toolpath: &tp_deep_drill,
                },
                SimOperationInput {
                    op_id: "op_too_deep",
                    op_name: "Over-Reach Thread Mill",
                    tool: tm_475,
                    fallback_spindle_rpm: 10_000.0,
                    intentional_edge_break_mm: 0.0,
                    toolpath: &tp_too_deep,
                },
            ],
            resolution: SimResolution::Standard,
            kinematics: MachineKinematicsConfig::default(),
            verify_config: SimVerificationConfig::default(),
            initial_stock: None,
            initial_raw_volume_mm3: None,
            carried_over_from_setup: None,
            cancel: None,
            engine,
            backend_choice: SimComputeBackendChoice::Cpu,
            ..SetupSimulationInput::new(&doc, &resolved, &[])
        })
        .map_err(|e| {
            StepError::Execution(format!("over-depth thread sim ({label}) failed: {e}"))
        })?;

        no_pilot_sims.push((label, sim_no_pilot));
        too_deep_sims.push((label, sim_too_deep));
    }

    world.cam_bounds_mig.tm_no_pilot_sims = no_pilot_sims;
    world.cam_bounds_mig.tm_too_deep_sims = too_deep_sims;
    Ok(())
}

fn then_thread_mill_no_pilot_flags_unsafe_plunge(world: &mut BddWorld) -> Result<(), StepError> {
    if world.cam_bounds_mig.tm_no_pilot_sims.is_empty() {
        return Err(StepError::MissingState("tm_no_pilot_sims".to_string()));
    }
    for (label, sim) in &world.cam_bounds_mig.tm_no_pilot_sims {
        verify_sim_reports_issue(
            sim,
            SimIssueKind::UnsafeVerticalPlunge,
            Some(SimSeverity::CriticalError),
            Some("op_no_pilot"),
            label,
        )?;
    }
    Ok(())
}

fn then_thread_mill_too_deep_flags_flute_reach(world: &mut BddWorld) -> Result<(), StepError> {
    if world.cam_bounds_mig.tm_too_deep_sims.is_empty() {
        return Err(StepError::MissingState("tm_too_deep_sims".to_string()));
    }
    for (label, sim) in &world.cam_bounds_mig.tm_too_deep_sims {
        verify_sim_reports_issue(
            sim,
            SimIssueKind::FluteLengthExceeded,
            None,
            Some("op_too_deep"),
            label,
        )?;
    }
    Ok(())
}

// ── Scenario 24: Missing Entry Throat Pre-Slot Triggers T-Slot & Dovetail Neck Collisions ────────

fn given_undercut_missing_preslot_setup(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_in_process_only("given_undercut_missing_preslot_setup")?;
    let lx = world.rng.f64_step("nopre_lx_mm", 68.0, 84.0, 4.0);
    let ly = world.rng.f64_step("nopre_ly_mm", 60.0, 72.0, 4.0);
    let lz = world.rng.f64_step("nopre_lz_mm", 22.0, 28.0, 2.0);
    let half_x = 0.5 * lx;

    let mut tris = Vec::new();
    push_box_tris(&mut tris, -half_x, -0.5 * ly, -lz, half_x, 0.5 * ly, 0.0);
    let stl = encode_binary_stl(&tris);
    let doc = load_mesh_cad_document(
        "solid_undercut_block.stl",
        &stl,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load solid block STL: {e}")))?;

    let mut setup = Setup::new("s_nopre", "Missing Pre-Slot Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(lx),
        depth_y: ParamLength::from_mm(ly),
        height_z: ParamLength::from_mm(lz),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mut sk = SketchLayer::new("sk_nopre", "Undercut Centerlines", &setup.id);
    sk.anchor = SketchAnchor::SetupXy {
        setup_id: setup.id.clone(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "e_tslot".to_string(),
        name: "T-Slot Centerline".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(ArcPolyline2D {
            segments: vec![ArcSegment2D::Line {
                start: DVec2::new(-half_x, -14.0),
                end: DVec2::new(half_x, -14.0),
            }],
            closed: false,
        }),
    });
    sk.entities.push(SketchEntityEntry {
        id: "e_dovetail".to_string(),
        name: "Dovetail Centerline".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(ArcPolyline2D {
            segments: vec![ArcSegment2D::Line {
                start: DVec2::new(-half_x, 14.0),
                end: DVec2::new(half_x, 14.0),
            }],
            closed: false,
        }),
    });
    sk.rebuild_regions(None);

    let tslot_tool = starter_tslot_12mm();
    let dovetail_tool = starter_dovetail_60deg_12mm();

    let mut op_tslot = Operation::new(
        "op_tslot_no_preslot",
        "T-Slot Without Pre-Slot",
        OperationKind::SlotUndercut,
    );
    op_tslot.tool_id = Some(tslot_tool.id.clone());
    op_tslot
        .selections
        .push(GeometrySelectionItem::SketchEntity {
            sketch_id: sk.id.clone(),
            entity_id: "e_tslot".to_string(),
            reverse: false,
            side_flip: false,
        });
    op_tslot.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_tslot.heights.bottom = HeightSpec::new(HeightReference::StockTop, -13.0);
    op_tslot.strategy = Some(StrategyParams::SlotUndercut(SlotUndercutParams {
        mode: SlotUndercutMode::TSlot,
        preset: SlotUndercutPreset::Custom,
        slot_width: ParamLength::from_mm(14.0),
        throat_width: ParamLength::from_mm(9.0),
        slot_height: ParamLength::from_mm(5.0),
        radial_stepover: ParamLength::from_mm(1.5),
        axial_stepdown: ParamLength::from_mm(3.0),
        finish_allowance: ParamLength::from_mm(0.0),
        entry_mode: UndercutEntryMode::OpenEnd,
        entry_extension: ParamLength::from_mm(8.0),
        ..Default::default()
    }));

    let mut op_dove = Operation::new(
        "op_dovetail_no_preslot",
        "Dovetail Without Pre-Slot",
        OperationKind::Dovetail,
    );
    op_dove.tool_id = Some(dovetail_tool.id.clone());
    op_dove
        .selections
        .push(GeometrySelectionItem::SketchEntity {
            sketch_id: sk.id.clone(),
            entity_id: "e_dovetail".to_string(),
            reverse: false,
            side_flip: false,
        });
    op_dove.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_dove.heights.bottom = HeightSpec::new(HeightReference::StockTop, -10.0);
    op_dove.strategy = Some(StrategyParams::Dovetail(DovetailParams {
        mode: DovetailMode::InternalSlot,
        top_throat_width: ParamLength::from_mm(9.0),
        dovetail_depth: ParamLength::from_mm(4.5),
        side_angle_deg: 60.0,
        radial_stepover: ParamLength::from_mm(0.8),
        finish_allowance: ParamLength::from_mm(0.0),
        spring_pass: false,
        entry_mode: UndercutEntryMode::OpenEnd,
        entry_extension: ParamLength::from_mm(8.0),
        climb_direction: true,
    }));

    setup.operations.push(op_tslot);
    setup.operations.push(op_dove);

    let mut project = project_with_model(
        "Missing Pre-Slot Fault",
        "solid_undercut_block.stl",
        &stl,
        setup,
    );
    project.sketches.push(sk);
    project.ensure_tool_embedded(&tslot_tool);
    project.ensure_tool_embedded(&dovetail_tool);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    Ok(())
}

fn then_undercut_missing_preslot_flags_neck_collisions(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let sim = world
        .sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("sim_results".to_string()))?;
    if !sim.has_critical_errors() {
        return Err(StepError::Assertion(
            "omitting entry throat pre-slot must trigger critical neck collision diagnostics"
                .to_string(),
        ));
    }
    verify_sim_reports_issue(
        sim,
        SimIssueKind::FluteLengthExceeded,
        Some(SimSeverity::CriticalError),
        Some("op_tslot_no_preslot"),
        "T-Slot missing pre-slot",
    )?;
    verify_sim_reports_issue(
        sim,
        SimIssueKind::FluteLengthExceeded,
        Some(SimSeverity::CriticalError),
        Some("op_dovetail_no_preslot"),
        "Dovetail missing pre-slot",
    )?;
    Ok(())
}

// ── Negative Assertion Unit Tests (Rule 4, Zero .unwrap() / .expect()) ───────────────────────────

#[cfg(test)]
mod tests {
    use chip_cam::{MotionRole, ToolpathBuilder};
    use chip_math::DVec3;
    use chip_sim::{SimDiagnostic, SimIssueKind, SimSeverity};

    use super::*;

    #[test]
    fn negative_circular_radius_verifier_rejects_corner_air_cut() {
        let mut b = ToolpathBuilder::new("corner_escape");
        b.rapid_to(DVec3::new(0.0, 0.0, 10.0));
        for i in 0..12 {
            let x = f64::from(i);
            b.linear_to(DVec3::new(x, 0.0, -2.0), 600.0, MotionRole::Cut);
        }
        // Escape out to corner (18, 18) -> radius 25.46 > max_r 17.0
        b.linear_to(DVec3::new(18.0, 18.0, -2.0), 600.0, MotionRole::Cut);
        let tp = b.finish();

        let err = verify_toolpath_within_radius(&tp, 17.0, "test_circle");
        assert!(
            matches!(err, Err(StepError::Assertion(_))),
            "expected corner air-cut to fail radius assertion, got {err:?}"
        );
    }

    #[test]
    fn negative_warning_verifier_rejects_missing_expected_warning() {
        let mut b = ToolpathBuilder::new("no_warn");
        b.warnings.push("unrelated info notice".to_string());
        let tp = b.finish();

        let err = verify_toolpath_has_warning_containing(&tp, &["Reach-limit", "shank"], "test");
        assert!(
            matches!(err, Err(StepError::Assertion(_))),
            "expected missing warning to fail assertion, got {err:?}"
        );
    }

    #[test]
    fn negative_cut_x_span_verifier_rejects_overtravel() {
        let mut b = ToolpathBuilder::new("overtravel");
        b.linear_to(DVec3::new(-5.0, 10.0, -2.0), 600.0, MotionRole::Cut);
        b.linear_to(DVec3::new(55.0, 10.0, -2.0), 600.0, MotionRole::Cut);
        let tp = b.finish();

        let err = verify_cut_x_span_within(&tp, 0.0, 50.0, "clip_bounds");
        assert!(
            matches!(err, Err(StepError::Assertion(_))),
            "expected overtravel outside [0..50] to fail assertion, got {err:?}"
        );
    }

    #[test]
    fn negative_lollipop_neck_clipping_verifier_rejects_neck_intrusion_and_roof_plunge() {
        // Case 1: cut intrudes inside lip_y + r_neck + neck_clr = 20 + 1.5 + 0.25 = 21.75
        let mut b_neck = ToolpathBuilder::new("neck_rub");
        for i in 0..6 {
            b_neck.linear_to(
                DVec3::new(f64::from(i) * 5.0, 21.0, 14.0),
                400.0,
                MotionRole::FinishCut,
            );
        }
        let tp_neck = b_neck.finish();
        let err_neck = verify_lollipop_neck_clipping_and_open_air(&tp_neck, 20.0, 3.0, 1.5, 0.25);
        assert!(
            matches!(err_neck, Err(StepError::Assertion(_))),
            "expected neck intrusion to fail assertion, got {err_neck:?}"
        );

        // Case 2: vertical plunge occurs at Y = 22.0 < open-air threshold 23.25
        let mut b_plunge = ToolpathBuilder::new("roof_plunge");
        b_plunge.rapid_to(DVec3::new(0.0, 22.0, 25.0));
        b_plunge.linear_to(DVec3::new(0.0, 22.0, 14.0), 200.0, MotionRole::Plunge);
        for i in 0..6 {
            b_plunge.linear_to(
                DVec3::new(f64::from(i) * 5.0, 22.0, 14.0),
                400.0,
                MotionRole::FinishCut,
            );
        }
        let tp_plunge = b_plunge.finish();
        let err_plunge =
            verify_lollipop_neck_clipping_and_open_air(&tp_plunge, 20.0, 3.0, 1.5, 0.25);
        assert!(
            matches!(err_plunge, Err(StepError::Assertion(_))),
            "expected vertical plunge inside overhang shadow to fail assertion, got {err_plunge:?}"
        );
    }

    #[test]
    fn negative_sim_diagnostic_verifiers_catch_unexpected_and_missing_issues() {
        let aabb = Aabb3::new(DVec3::new(0.0, 0.0, -10.0), DVec3::new(20.0, 20.0, 0.0));
        let resolved = ResolvedSetup {
            frame: RigidFrame3::IDENTITY,
            model_aabb_wcs: aabb,
            stock: ResolvedStockGeometry::Box { aabb_wcs: aabb },
            rotary: None,
            clearance_z_wcs: 10.0,
            retract_z_wcs: 5.0,
        };
        let doc = CadDocument::empty();
        let mut sim = match run_setup_simulation(&SetupSimulationInput::new(&doc, &resolved, &[])) {
            Ok(s) => s,
            Err(e) => panic!("empty baseline simulation failed: {e}"),
        };

        // Missing expected critical diagnostic -> MUST fail
        let missing_err = verify_sim_reports_issue(
            &sim,
            SimIssueKind::UnsafeVerticalPlunge,
            Some(SimSeverity::CriticalError),
            Some("op_no_pilot"),
            "missing_plunge",
        );
        assert!(
            matches!(missing_err, Err(StepError::Assertion(_))),
            "expected missing diagnostic to fail, got {missing_err:?}"
        );

        // Inject a forbidden HolderCollision -> verify_sim_has_none_of_kinds MUST fail
        sim.diagnostics.push(SimDiagnostic {
            severity: SimSeverity::CriticalError,
            kind: SimIssueKind::HolderCollision,
            op_idx: 0,
            op_id: "op_bad".to_string(),
            op_name: "Bad Op".to_string(),
            tool_number: 1,
            global_seg_idx: 0,
            timeline_time_sec: 0.1,
            location_wcs: DVec3::ZERO,
            max_excess_mm: 1.5,
            message: "injected holder crash".to_string(),
            fixture_id: None,
            fixture_name: None,
        });
        let forbidden_err =
            verify_sim_has_none_of_kinds(&sim, &[SimIssueKind::HolderCollision], "holder_guard");
        assert!(
            matches!(forbidden_err, Err(StepError::Assertion(_))),
            "expected injected HolderCollision to fail guard, got {forbidden_err:?}"
        );
    }
}
