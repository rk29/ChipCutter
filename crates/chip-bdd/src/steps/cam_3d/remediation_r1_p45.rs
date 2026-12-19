//! Wave 2.5 Remediation `p45-r1` cross-driver CAM, Tools, and CAD edge-coverage BDD steps
//! (`behavior/cam/cam_tools_and_cad_edge_coverage.feature`):
//! - Blind T-slot entry-bore choreography, multi-axial/multi-lateral passes, & blind rejection (`slot_undercut.rs`)
//! - Explicit 3D edge deburring on planar-to-cylindrical bore rims & extended open chains (`deburr3d/extract.rs`)
//! - Simultaneous 4-axis partial-sector & rectangular-box-stock spiral machining + CAD face axial window (`rotary4axis_sim/spiral.rs`, `rotary/window.rs`)
//! - Automatic rapid fixture bridging over an intervening toe clamp (`fixture_avoidance/routing.rs`)
//! - CAD face avoid region keeping 3D parallel finishing clear of a protected boss (`avoid_regions.rs`)
//! - Aligned fixed-box stock with rotated/translated `StockTransform` (`stock.rs`)
//! - Specialty Fusion 360 cutter import across bull-nose, face-mill, lollipop, slot-mill, dovetail, and engraving cutters (`chip-tools/src/fusion_import.rs`, `model.rs`, `materials.rs`)
//! - Mixed STEP solid + rotated triangle mesh multi-part setup composition (`chip-cad/src/compose.rs`, `transform.rs`)

use std::collections::BTreeSet;

use chip_cad::{CurveKind, SurfaceKind, encode_binary_stl};
use chip_cam::{
    FixedBoxAxisAlign, FixedBoxXyAlign, FixedBoxZAlign, FixtureBody, GeneratedToolpath,
    GeometrySelectionItem, HeightReference, HeightSpec, MotionRole, Operation, OperationKind,
    Rotary4AxisPattern, RotaryAxialBoundaryMode, RotaryAxisKind, RotaryCutDirection,
    RotaryPatternMode, SegmentMotion3D, Setup, SetupModelTransform, SetupPartPlacement,
    SharedAvoidRegion, SlotUndercutMode, StockAxis, StockConfig, StockTransform, StrategyParams,
    UndercutEntryMode, WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{ArcPolyline2D, ArcSegment2D, DVec2, DVec3, ParamLength};
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};
use chip_sketch::{
    RectAnchorMode, SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef,
};
use chip_tools::{CoolantMode, CutterGeometry, FusionImportReport};

use crate::{
    builders::{
        geometry::{build_parametric_plate_step, push_box_tris},
        tools::{ball_endmill, chamfer_mill, flat_endmill, slot_mill},
        world_context::active_op_mut,
    },
    registry::{StepError, StepRegistry},
    steps::{
        common::{active_op_toolpath, build_stored_zip_bytes, load_step_doc},
        params::RotarySpiralCoverageMode,
    },
    world::BddWorld,
};

/// Mutable per-scenario state slot on [`BddWorld`] for `cam_tools_and_cad_edge_coverage.feature`.
#[derive(Debug, Default)]
pub struct CamRemediationR1State {
    // Scenario 1: Blind T-slot entry bore & multi-pass depth
    pub blind_slot_op_idx: Option<usize>,
    pub blind_slot_bore_center_xy: DVec2,
    pub blind_slot_bottom_z: f64,

    // Scenario 3: Explicit 3D deburr on bore rim + open chain
    pub explicit_deburr_op_idx: Option<usize>,
    pub explicit_deburr_bore_center_xy: DVec2,
    pub explicit_deburr_bore_radius_mm: f64,
    pub explicit_deburr_open_chain_len_mm: f64,

    // Scenarios 4 & 5: Simultaneous 4-axis spiral coverage
    pub spiral_op_idx: Option<usize>,
    pub spiral_u_bounds: Option<(f64, f64)>,
    pub spiral_angle_bounds_deg: Option<(f64, f64)>,

    // Scenario 6: Rapid fixture bridging over toe clamp
    pub fixture_bridge_op_idx: Option<usize>,
    pub clamp_top_z_wcs: f64,

    // Scenario 7: CAD face avoid region
    pub avoid_boss_op_idx: Option<usize>,
    pub avoid_boss_xy_min: DVec2,
    pub avoid_boss_xy_max: DVec2,
    pub avoid_boss_tool_r: f64,

    // Scenario 8: Aligned fixed-box stock with rotated/translated StockTransform
    pub fixed_stock_op_idx: Option<usize>,
    pub fixed_stock_expected_span_xy: (f64, f64),

    // Scenario 9: Specialty Fusion 360 cutter import
    pub specialty_fusion_expected_tools: usize,

    // Scenario 10: Multi-part STEP + rotated STL composition
    pub composed_op_idx: Option<usize>,
    pub composed_step_x_range: (f64, f64),
    pub composed_mesh_x_range: (f64, f64),

    // Scenario 11: STEP face/edge selected-geometry axial-parallel rotary
    pub step_rotary_op_idx: Option<usize>,
    pub step_rotary_angle_bounds_deg: (f64, f64),

    // Scenario 12: Y-axis relative cylindrical stock B-axis rotary
    pub y_rotary_op_idx: Option<usize>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    // Scenarios 1 & 2: Blind T-slot undercut
    reg.given(
        "the slot undercut uses a blind centerline with a verified circular entry bore and multi-pass groove depth",
        given_blind_slot_with_verified_entry_bore,
    );
    reg.then(
        "the blind T-slot undercut enters and retracts exclusively at the entry bore center with multiple axial and lateral passes",
        then_blind_slot_entry_bore_and_multipass,
    );
    reg.given(
        "the slot undercut uses a blind centerline without a valid entry bore",
        given_blind_slot_without_entry_bore,
    );

    // Scenario 3: Explicit 3D edge deburring
    reg.given(
        "the 3D edge deburring selects explicit bore rim loops and an open edge chain with lead extensions",
        given_explicit_deburr_bore_and_open_chain,
    );
    reg.then(
        "the explicit 3D deburring toolpath traces both the circular bore rim and the extended open edge chain cleanly",
        then_explicit_deburr_traced_cleanly,
    );

    // Scenarios 4 & 5: Simultaneous 4th-axis spiral coverage
    reg.given_param(
        "simultaneous 4th-axis spiral machining uses {mode:RotarySpiralCoverageMode} coverage",
        given_rotary_spiral_coverage_mode,
    );
    reg.then(
        "the simultaneous 4th-axis spiral stays within the selected axial window and angular sector without collisions",
        then_partial_sector_spiral_honors_window,
    );
    reg.then(
        "the simultaneous 4th-axis spiral clears the rectangular stock corners across multiple radial depth passes cleanly",
        then_full_turn_box_spiral_multi_radial_passes,
    );

    // Scenario 6: Automatic rapid fixture bridging
    reg.given(
        "an intervening toe clamp sits across the rapid transit path with automatic rapid fixture avoidance enabled",
        given_intervening_toe_clamp_with_auto_avoid,
    );
    reg.given(
        "the pocket cuts two separated cavities bridged across the clamp",
        given_two_separated_pocket_cavities_across_clamp,
    );
    reg.then(
        "automatic rapid fixture routing lifts transit moves safely above the intervening toe clamp",
        then_rapid_fixture_routing_lifted_over_clamp,
    );

    // Scenario 7: CAD face avoid region
    reg.given(
        "a CAD face avoid region protects the top surface of the boss",
        given_cad_face_avoid_region_on_boss,
    );
    reg.then(
        "the 3D parallel toolpath stays clear of the protected CAD face avoid region",
        then_parallel_3d_clears_cad_face_avoid_region,
    );

    // Scenario 8: Aligned fixed-box stock with rotated/translated StockTransform
    reg.given(
        "the setup uses aligned fixed-box stock with a rotated and translated stock placement",
        given_aligned_fixed_box_rotated_stock,
    );
    reg.then(
        "the facing toolpath covers the resolved aligned fixed-box stock envelope accurately",
        then_facing_covers_aligned_fixed_box_stock,
    );

    // Scenario 9: Specialty Fusion 360 cutter import
    reg.given(
        "a Fusion 360 specialty cutter library archive with bull-nose, face-mill, lollipop, slot-mill, dovetail, and engraving tools",
        given_specialty_fusion_archive,
    );
    reg.then(
        "every specialty Fusion 360 cutter geometry and coolant preset is converted accurately with warnings for invalid diameters",
        then_specialty_fusion_converted_accurately,
    );

    // Scenario 10: Multi-part STEP + rotated STL composition
    reg.given(
        "a multi-part setup combining a positioned STEP solid with a through-hole and a rotated triangle mesh block",
        given_multipart_step_and_rotated_stl_setup,
    );
    reg.then(
        "the composed multi-part setup toolpath spans both the positioned STEP solid and the rotated mesh block accurately",
        then_composed_multipart_toolpath_spans_both_parts,
    );

    // Scenario 11: STEP face/edge bounded axial-parallel rotary
    reg.given(
        "the rotary-2-linear operation uses axial-parallel partial-sector passes bounded by selected STEP faces and edges",
        given_rotary2linear_step_face_edge_axial_parallel,
    );
    reg.then(
        "the axial-parallel rotary toolpath stays within the projected STEP face and edge axial window cleanly",
        then_rotary2linear_step_window_verified,
    );

    // Scenario 12: Y-axis relative cylindrical stock B-axis rotary
    reg.given(
        "the setup uses Y-axis relative cylindrical stock for B-axis rotary machining",
        given_setup_y_axis_relative_cylindrical_stock,
    );
    reg.given(
        "the rotary-2-linear operation uses coarse single-depth spiral passes",
        given_rotary2linear_coarse_single_depth_spiral,
    );
    reg.then(
        "the B-axis rotary toolpath spans the resolved Y-axis cylindrical stock cleanly",
        then_b_axis_y_cylinder_rotary_verified,
    );
}

// ── Scenarios 1 & 2: Blind T-slot entry bore & multi-pass depth ──────────────────────────────────

fn given_blind_slot_with_verified_entry_bore(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, slot_op_idx) = world.cursor.require_op_coords()?;
    let bore_x = world.rng.f64_step("r1_blind_bore_x", -2.0, 2.0, 1.0);
    let bore_y = 0.0_f64;
    let half_len = world.rng.f64_step("r1_blind_half_len", 16.0, 20.0, 2.0);
    let head_d = 10.0_f64;
    let head_h = 3.0_f64;
    let neck_d = 4.0_f64;
    let neck_len = 18.0_f64;
    let slot_w = 13.0_f64;
    let throat_w = 8.0_f64;
    let slot_h = 5.5_f64; // > head_h -> forces >= 2 overlapping axial Z levels!
    let bottom_z = -11.0_f64;
    let bore_d = head_d + 2.0; // verified entry bore > head_d + 0.5 mm clearance

    let t_slot = slot_mill("r1_blind_slot_mill", 61, head_d, head_h, neck_d, neck_len);
    let t_rough = flat_endmill("r1_throat_rough_mill", 62, 4.0).build();
    let t_slot_id = t_slot.id.clone();
    let t_slot_preset = t_slot.presets.first().map(|p| p.id.clone());
    let t_rough_id = t_rough.id.clone();
    let t_rough_preset = t_rough.presets.first().map(|p| p.id.clone());

    let setup_id = {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup = &mut project.setups[setup_idx];
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(80.0),
            depth_y: ParamLength::from_mm(60.0),
            height_z: ParamLength::from_mm(20.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: chip_cam::BoxAnchor27::TOP_CENTER,
        };
        setup.id.clone()
    };

    // Sketch 1: Blind slot centerline + circular entry bore
    let mut sk_slot = SketchLayer::new("sk_r1_blind_slot", "Blind T-Slot Axis & Bore", &setup_id);
    sk_slot.anchor = SketchAnchor::SetupXy {
        setup_id: setup_id.clone(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk_slot.entities.push(SketchEntityEntry {
        id: "e_blind_axis".to_string(),
        name: "Blind Slot Centerline".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(ArcPolyline2D {
            segments: vec![ArcSegment2D::Line {
                start: DVec2::new(bore_x - half_len, bore_y),
                end: DVec2::new(bore_x + half_len, bore_y),
            }],
            closed: false,
        }),
    });
    sk_slot.entities.push(SketchEntityEntry {
        id: "e_entry_bore".to_string(),
        name: "Entry Bore".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(bore_x),
            ParamLength::from_mm(bore_y),
            ParamLength::from_mm(bore_d),
        ),
    });
    sk_slot.rebuild_regions(None);
    let bore_region_id = sk_slot
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("entry bore sketch region missing".to_string()))?;

    // Sketch 2: Pre-slot vertical throat + entry bore pockets so volumetric sim is physically collision-free
    let mut sk_throat = SketchLayer::new("sk_r1_throat", "Pre-Slot Throat", &setup_id);
    sk_throat.anchor = SketchAnchor::SetupXy {
        setup_id: setup_id.clone(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk_throat.entities.push(SketchEntityEntry {
        id: "e_throat_rect".to_string(),
        name: "Throat Channel".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(bore_x),
            y: ParamLength::from_mm(bore_y),
            width: ParamLength::from_mm(half_len * 2.0 + head_d),
            height: ParamLength::from_mm(throat_w + 1.2),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk_throat.rebuild_regions(None);
    let throat_region_id = sk_throat
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("throat sketch region missing".to_string()))?;

    let mut sk_bore_clear = SketchLayer::new("sk_r1_bore_clear", "Pre-Clear Bore", &setup_id);
    sk_bore_clear.anchor = SketchAnchor::SetupXy {
        setup_id: setup_id.clone(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk_bore_clear.entities.push(SketchEntityEntry {
        id: "e_bore_clear".to_string(),
        name: "Pre-Clear Entry Bore".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(bore_x),
            ParamLength::from_mm(bore_y),
            ParamLength::from_mm(bore_d + 1.5),
        ),
    });
    sk_bore_clear.rebuild_regions(None);
    let bore_clear_region_id = sk_bore_clear
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("pre-clear bore region missing".to_string()))?;

    let mut op_clear_bore = Operation::new(
        "op_r1_clear_bore",
        "Pre-Clear Entry Bore",
        OperationKind::Pocket2D,
    );
    op_clear_bore.tool_id = Some(t_rough_id.clone());
    op_clear_bore.preset_id = t_rough_preset.clone();
    op_clear_bore.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: sk_bore_clear.id.clone(),
        region_id: bore_clear_region_id,
    }];
    op_clear_bore.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_clear_bore.heights.bottom = HeightSpec::new(HeightReference::StockTop, bottom_z - 0.2);
    op_clear_bore.passes.multiple_depths = true;
    op_clear_bore.passes.max_stepdown = ParamLength::from_mm(3.0);
    op_clear_bore.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_clear_bore.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);

    let mut op_clear_throat = Operation::new(
        "op_r1_clear_throat",
        "Pre-Clear T-Slot Throat",
        OperationKind::Pocket2D,
    );
    op_clear_throat.tool_id = Some(t_rough_id);
    op_clear_throat.preset_id = t_rough_preset;
    op_clear_throat.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: sk_throat.id.clone(),
        region_id: throat_region_id,
    }];
    op_clear_throat.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_clear_throat.heights.bottom = HeightSpec::new(HeightReference::StockTop, bottom_z - 0.2);
    op_clear_throat.passes.multiple_depths = true;
    op_clear_throat.passes.max_stepdown = ParamLength::from_mm(3.0);
    op_clear_throat.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_clear_throat.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);

    let new_slot_idx = {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&t_slot);
        project.ensure_tool_embedded(&t_rough);
        project.sketches.push(sk_slot.clone());
        project.sketches.push(sk_throat);
        project.sketches.push(sk_bore_clear);

        let op = &mut project.setups[setup_idx].operations[slot_op_idx];
        op.tool_id = Some(t_slot_id);
        op.preset_id = t_slot_preset;
        op.selections = vec![
            GeometrySelectionItem::SketchEntity {
                sketch_id: sk_slot.id.clone(),
                entity_id: "e_blind_axis".to_string(),
                reverse: false,
                side_flip: false,
            },
            GeometrySelectionItem::SketchRegion {
                sketch_id: sk_slot.id.clone(),
                region_id: bore_region_id,
            },
        ];
        op.heights.top = HeightSpec::new(HeightReference::StockTop, bottom_z + slot_h);
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, bottom_z);
        if let StrategyParams::SlotUndercut(p) = op.strategy_mut() {
            p.mode = SlotUndercutMode::TSlot;
            p.slot_width = ParamLength::from_mm(slot_w);
            p.throat_width = ParamLength::from_mm(throat_w);
            p.slot_height = ParamLength::from_mm(slot_h);
            p.radial_stepover = ParamLength::from_mm(0.75);
            p.axial_stepdown = ParamLength::from_mm(2.2);
            p.finish_allowance = ParamLength::from_mm(0.15);
            p.spring_pass = true;
            p.entry_mode = UndercutEntryMode::EntryBoreCenter;
            p.climb_direction = true;
        }
        // Prepend the two pre-clear pockets before the slot undercut op
        project.setups[setup_idx]
            .operations
            .insert(slot_op_idx, op_clear_throat);
        project.setups[setup_idx]
            .operations
            .insert(slot_op_idx, op_clear_bore);
        slot_op_idx + 2
    };

    world.cursor.active_op_idx = Some(new_slot_idx);
    world.cam_r1.blind_slot_op_idx = Some(new_slot_idx);
    world.cam_r1.blind_slot_bore_center_xy = DVec2::new(bore_x, bore_y);
    world.cam_r1.blind_slot_bottom_z = bottom_z;
    Ok(())
}

/// Verifies a blind T-slot undercut plunges/retracts strictly at `bore_center_xy` and cuts >= 2
/// distinct axial Z levels and >= 2 distinct lateral Y offsets.
pub fn verify_blind_slot_entry_bore_and_multipass(
    tp: &GeneratedToolpath,
    bore_center_xy: DVec2,
    expected_bottom_z: f64,
) -> Result<(), StepError> {
    let mut z_levels = BTreeSet::new();
    let mut y_offsets = BTreeSet::new();
    let mut vertical_moves = 0usize;
    let mut min_z = f64::INFINITY;

    for seg in &tp.segments_wcs {
        let dz = (seg.end_wcs.z - seg.start_wcs.z).abs();
        if dz > 1e-3 {
            vertical_moves += 1;
            let d0 = DVec2::new(seg.start_wcs.x, seg.start_wcs.y).distance(bore_center_xy);
            let d1 = DVec2::new(seg.end_wcs.x, seg.end_wcs.y).distance(bore_center_xy);
            if d0 > 0.25 || d1 > 0.25 {
                return Err(StepError::Assertion(format!(
                    "blind T-slot vertical move outside entry bore center {bore_center_xy:?}: start={:?} end={:?}",
                    seg.start_wcs, seg.end_wcs
                )));
            }
        }
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        ) {
            min_z = min_z.min(seg.start_wcs.z).min(seg.end_wcs.z);
            z_levels.insert((seg.end_wcs.z * 20.0).round() as i64);
            y_offsets.insert((seg.end_wcs.y * 20.0).round() as i64);
        }
    }
    if vertical_moves == 0 {
        return Err(StepError::Assertion(
            "blind T-slot produced 0 vertical plunge/retract moves".to_string(),
        ));
    }
    if z_levels.len() < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 axial Z pass levels for tall blind T-slot, got {}",
            z_levels.len()
        )));
    }
    if y_offsets.len() < 3 {
        return Err(StepError::Assertion(format!(
            "expected >= 3 distinct lateral Y pass offsets for blind T-slot, got {}",
            y_offsets.len()
        )));
    }
    if (min_z - expected_bottom_z).abs() > 0.15 {
        return Err(StepError::Assertion(format!(
            "blind T-slot min cut Z {min_z:.3} != expected bottom Z {expected_bottom_z:.3}"
        )));
    }
    Ok(())
}

fn then_blind_slot_entry_bore_and_multipass(world: &mut BddWorld) -> Result<(), StepError> {
    let op_idx = world
        .cam_r1
        .blind_slot_op_idx
        .ok_or_else(|| StepError::MissingState("cam_r1.blind_slot_op_idx".to_string()))?;
    world.cursor.active_op_idx = Some(op_idx);
    let tp = active_op_toolpath(world, op_idx)?;
    verify_blind_slot_entry_bore_and_multipass(
        &tp,
        world.cam_r1.blind_slot_bore_center_xy,
        world.cam_r1.blind_slot_bottom_z,
    )
}

fn given_blind_slot_without_entry_bore(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, _) = world.cursor.require_op_coords()?;
    let t_slot = slot_mill("r1_blind_reject_mill", 63, 12.0, 4.0, 5.0, 18.0);
    let t_slot_id = t_slot.id.clone();
    let t_slot_preset = t_slot.presets.first().map(|p| p.id.clone());

    let setup_id = {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup = &mut project.setups[setup_idx];
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(80.0),
            depth_y: ParamLength::from_mm(60.0),
            height_z: ParamLength::from_mm(20.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: chip_cam::BoxAnchor27::TOP_CENTER,
        };
        setup.id.clone()
    };

    let mut sk = SketchLayer::new("sk_r1_blind_nobore", "Blind Axis Only", &setup_id);
    sk.anchor = SketchAnchor::SetupXy {
        setup_id: setup_id.clone(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "e_nobore_axis".to_string(),
        name: "Blind Axis".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(ArcPolyline2D {
            segments: vec![ArcSegment2D::Line {
                start: DVec2::new(-18.0, 0.0),
                end: DVec2::new(18.0, 0.0),
            }],
            closed: false,
        }),
    });
    sk.rebuild_regions(None);

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&t_slot);
        project.sketches.push(sk.clone());
    }

    let op = active_op_mut(world)?;
    op.tool_id = Some(t_slot_id);
    op.preset_id = t_slot_preset;
    op.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: sk.id,
        entity_id: "e_nobore_axis".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, -8.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -14.0);
    if let StrategyParams::SlotUndercut(p) = op.strategy_mut() {
        p.mode = SlotUndercutMode::TSlot;
        p.entry_mode = UndercutEntryMode::OpenEnd;
    }
    Ok(())
}

// ── Scenario 3: Explicit 3D edge deburring on bore rim + open chain ──────────────────────────────

fn given_explicit_deburr_bore_and_open_chain(world: &mut BddWorld) -> Result<(), StepError> {
    let (_, op_idx) = world.cursor.require_op_coords()?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;

    // Find top planar face (z max, normal +Z) that has an inner bore loop and an outer perimeter loop
    let top_face = doc
        .faces
        .iter()
        .filter(|f| {
            matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z > 0.9)
                && !f.inner_loops.is_empty()
                && f.outer_loop.is_some()
        })
        .max_by(|a, b| a.aabb_mm.max.z.total_cmp(&b.aabb_mm.max.z))
        .ok_or_else(|| {
            StepError::Execution("top planar face with inner bore loop not found".to_string())
        })?;

    let bore_loop_id = top_face.inner_loops[0];
    let bore_loop = doc
        .brep_loop(bore_loop_id)
        .ok_or_else(|| StepError::Execution("inner bore loop missing".to_string()))?;
    let bore_center_world = bore_loop.signature.centroid_mm;
    let bore_radius = bore_loop
        .edges
        .iter()
        .filter_map(|eu| doc.edge(eu.edge_id))
        .find_map(|e| match e.curve {
            CurveKind::CircleArc { radius_mm, .. } => Some(radius_mm),
            _ => None,
        })
        .unwrap_or(0.5 * (bore_loop.signature.aabb_mm.max.x - bore_loop.signature.aabb_mm.min.x));

    // Also pick one straight top perimeter edge as an explicit OpenChain with lead extension!
    let outer_loop_id = top_face
        .outer_loop
        .ok_or_else(|| StepError::Execution("top face outer_loop missing".to_string()))?;
    let outer_loop = doc
        .brep_loop(outer_loop_id)
        .ok_or_else(|| StepError::Execution("top face outer loop missing".to_string()))?;
    let open_edge_use = outer_loop
        .edges
        .first()
        .copied()
        .ok_or_else(|| StepError::Execution("outer loop has 0 edges".to_string()))?;
    let open_edge = doc
        .edge(open_edge_use.edge_id)
        .ok_or_else(|| StepError::Execution("outer loop edge missing".to_string()))?;
    let open_chain_len = open_edge.length_mm;

    let loop_binding = doc
        .bind_loop(bore_loop_id)
        .ok_or_else(|| StepError::Execution("failed to bind bore loop".to_string()))?;
    let edge_binding = doc
        .bind_edge(open_edge_use.edge_id)
        .ok_or_else(|| StepError::Execution("failed to bind perimeter edge".to_string()))?;
    let body_id = top_face.body_id;

    // Resolve Setup WCS frame so we record expected bore center in Setup WCS
    let bore_center_wcs = {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let display_units = project.display_units;
        let setup = &mut project.setups[world.active_setup_idx];
        let resolved = setup
            .resolve(doc, display_units)
            .map_err(|e| StepError::Execution(format!("resolve setup: {e}")))?;
        let p = resolved.frame.world_to_local_point(bore_center_world);
        DVec2::new(p.x, p.y)
    };

    // Embed a compact 3.0 mm 90° chamfer mill so it cleanly fits inside the Ø5+ mm through-hole bore
    let small_chamfer = chamfer_mill("r1_small_chamfer_3mm", 64, 3.0, 90.0).build();
    let small_chamfer_id = small_chamfer.id.clone();
    let small_chamfer_preset = small_chamfer.presets.first().map(|p| p.id.clone());
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&small_chamfer);
    }

    let op = active_op_mut(world)?;
    op.tool_id = Some(small_chamfer_id);
    op.preset_id = small_chamfer_preset;
    op.selections = vec![
        GeometrySelectionItem::ClosedLoop {
            binding: loop_binding,
            reverse: false,
            side_flip: false,
        },
        GeometrySelectionItem::OpenChain {
            body_id,
            start_edge: edge_binding.clone(),
            end_edge: edge_binding,
            resolved_edges: vec![open_edge_use],
            reverse: false,
            side_flip: false,
        },
    ];
    if let StrategyParams::Deburr3D(p) = op.strategy_mut() {
        p.auto_detect_edges = false;
        p.chamfer_width = ParamLength::from_mm(0.35);
        p.tip_offset = ParamLength::from_mm(0.4);
        p.wall_clearance = ParamLength::from_mm(0.2);
        p.edge_extension = ParamLength::from_mm(1.5);
        p.multiple_passes = 2;
        p.spring_pass = true;
    }

    world.cam_r1.explicit_deburr_op_idx = Some(op_idx);
    world.cam_r1.explicit_deburr_bore_center_xy = bore_center_wcs;
    world.cam_r1.explicit_deburr_bore_radius_mm = bore_radius;
    world.cam_r1.explicit_deburr_open_chain_len_mm = open_chain_len;
    Ok(())
}

/// Verifies explicit 3D deburr traces both a circular bore rim near `bore_center_xy` and a straight
/// perimeter open chain with multiple passes.
pub fn verify_explicit_deburr_bore_and_open_chain(
    tp: &GeneratedToolpath,
    bore_center_xy: DVec2,
    bore_radius_mm: f64,
    open_chain_len_mm: f64,
) -> Result<(), StepError> {
    let mut bore_hits = 0usize;
    let mut outer_hits = 0usize;
    let mut total_cut_len = 0.0_f64;

    for seg in &tp.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        ) {
            total_cut_len += seg.start_wcs.distance(seg.end_wcs);
            let mid = 0.5 * (seg.start_wcs + seg.end_wcs);
            let r = DVec2::new(mid.x, mid.y).distance(bore_center_xy);
            if r <= bore_radius_mm + 2.5 {
                bore_hits += 1;
            } else {
                outer_hits += 1;
            }
        }
    }
    if bore_hits < 6 {
        return Err(StepError::Assertion(format!(
            "explicit 3D deburr expected >= 6 circular bore-rim cutting segments, got {bore_hits}"
        )));
    }
    if outer_hits < 2 {
        return Err(StepError::Assertion(format!(
            "explicit 3D deburr expected >= 2 perimeter open-chain cutting segments, got {outer_hits}"
        )));
    }
    if total_cut_len < open_chain_len_mm {
        return Err(StepError::Assertion(format!(
            "explicit 3D deburr total cut length {total_cut_len:.2} mm < open chain length {open_chain_len_mm:.2} mm"
        )));
    }
    Ok(())
}

fn then_explicit_deburr_traced_cleanly(world: &mut BddWorld) -> Result<(), StepError> {
    let op_idx = world
        .cam_r1
        .explicit_deburr_op_idx
        .ok_or_else(|| StepError::MissingState("cam_r1.explicit_deburr_op_idx".to_string()))?;
    world.cursor.active_op_idx = Some(op_idx);
    let tp = active_op_toolpath(world, op_idx)?;
    verify_explicit_deburr_bore_and_open_chain(
        &tp,
        world.cam_r1.explicit_deburr_bore_center_xy,
        world.cam_r1.explicit_deburr_bore_radius_mm,
        world.cam_r1.explicit_deburr_open_chain_len_mm,
    )
}

// ── Scenarios 4 & 5: Simultaneous 4th-axis spiral coverage ───────────────────────────────────────

fn given_rotary_spiral_coverage_mode(
    world: &mut BddWorld,
    mode: RotarySpiralCoverageMode,
) -> Result<(), StepError> {
    let (_, op_idx) = world.cursor.require_op_coords()?;
    match mode {
        RotarySpiralCoverageMode::PartialSector => {
            // Select an explicit CAD face if available (or explicit axial window if mesh-only)
            let face_sel = world.cad_doc.as_ref().and_then(|doc| {
                doc.faces.first().and_then(|f| {
                    doc.bind_face(f.id)
                        .map(|binding| (GeometrySelectionItem::PlanarFace { binding }, f.aabb_mm))
                })
            });

            let start_deg = world.rng.f64_step("r1_sector_start_deg", 15.0, 45.0, 15.0);
            let span_deg = world.rng.f64_step("r1_sector_span_deg", 120.0, 180.0, 30.0);
            let end_deg = start_deg + span_deg;

            let fallback_u = world.cad_doc.as_ref().map_or((-15.0, 15.0), |d| {
                let span = d.aabb_mm.max.x - d.aabb_mm.min.x;
                let mid = 0.5 * (d.aabb_mm.min.x + d.aabb_mm.max.x);
                (mid - 0.25 * span, mid + 0.25 * span)
            });
            let op = active_op_mut(world)?;
            let u_bounds = if let Some((sel, aabb)) = face_sel {
                op.selections = vec![sel];
                if let StrategyParams::Rotary4AxisSim(p) = op.strategy_mut() {
                    p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
                    p.cut_direction = RotaryCutDirection::ZigZag;
                    p.stepover = ParamLength::from_mm(3.0);
                    p.axial_boundary.axial_boundary_mode =
                        RotaryAxialBoundaryMode::SelectedGeometry;
                    p.axial_boundary.start_angle_deg = start_deg;
                    p.axial_boundary.end_angle_deg = end_deg;
                }
                (aabb.min.x, aabb.max.x)
            } else {
                // Mesh shaft: use ExplicitRange narrowed to central 50% of model
                let (u_lo, u_hi) = fallback_u;
                if let StrategyParams::Rotary4AxisSim(p) = op.strategy_mut() {
                    p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
                    p.cut_direction = RotaryCutDirection::ZigZag;
                    p.stepover = ParamLength::from_mm(3.0);
                    p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ExplicitRange;
                    p.axial_boundary.explicit_u_start = ParamLength::from_mm(u_lo);
                    p.axial_boundary.explicit_u_end = ParamLength::from_mm(u_hi);
                    p.axial_boundary.start_angle_deg = start_deg;
                    p.axial_boundary.end_angle_deg = end_deg;
                }
                (u_lo, u_hi)
            };
            op.passes.multiple_depths = true;
            op.passes.max_stepdown = ParamLength::from_mm(3.5);

            world.cam_r1.spiral_op_idx = Some(op_idx);
            world.cam_r1.spiral_u_bounds = Some(u_bounds);
            world.cam_r1.spiral_angle_bounds_deg = Some((start_deg, end_deg));
        }
        RotarySpiralCoverageMode::FullTurnBoxStock => {
            // Ensure rectangular rotary stock encloses the full model span with square corners to rough
            let model_size = world
                .cad_doc
                .as_ref()
                .map_or(DVec3::new(80.0, 24.0, 24.0), |d| {
                    d.aabb_mm.max - d.aabb_mm.min
                });
            let setup_idx = world.active_setup_idx;
            {
                let project = world
                    .project
                    .as_mut()
                    .ok_or_else(|| StepError::MissingState("project".to_string()))?;
                let cross = model_size.y.max(model_size.z) + 10.0;
                project.setups[setup_idx].stock = StockConfig::FixedBox {
                    width_x: ParamLength::from_mm(model_size.x + 6.0),
                    depth_y: ParamLength::from_mm(cross),
                    height_z: ParamLength::from_mm(cross),
                    xy_align: FixedBoxXyAlign::CenterXy,
                    z_align: FixedBoxZAlign::CenterZ,
                };
            }
            let op = active_op_mut(world)?;
            if let StrategyParams::Rotary4AxisSim(p) = op.strategy_mut() {
                p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
                p.cut_direction = RotaryCutDirection::Climb;
                p.stepover = ParamLength::from_mm(3.5);
                p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ModelBounds;
                p.axial_boundary.start_angle_deg = 0.0;
                p.axial_boundary.end_angle_deg = 360.0;
            }
            op.passes.multiple_depths = true;
            op.passes.max_stepdown = ParamLength::from_mm(3.0);
            world.cam_r1.spiral_op_idx = Some(op_idx);
            world.cam_r1.spiral_u_bounds = None;
            world.cam_r1.spiral_angle_bounds_deg = Some((0.0, 360.0));
        }
    }
    Ok(())
}

/// Verifies partial-sector simultaneous 4th-axis spiral stays within angular sector & emits cutting moves.
pub fn verify_partial_sector_spiral_window(
    tp: &GeneratedToolpath,
    expected_angle_bounds: (f64, f64),
) -> Result<(), StepError> {
    let (lo_deg, hi_deg) = expected_angle_bounds;
    let mut cut_count = 0usize;
    let mut min_a = f64::INFINITY;
    let mut max_a = f64::NEG_INFINITY;

    for seg in &tp.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        ) {
            cut_count += 1;
            min_a = min_a.min(seg.start_rotary_deg).min(seg.end_rotary_deg);
            max_a = max_a.max(seg.start_rotary_deg).max(seg.end_rotary_deg);
        }
    }
    if cut_count < 10 {
        return Err(StepError::Assertion(format!(
            "partial-sector simultaneous spiral generated too few cutting segments: {cut_count}"
        )));
    }
    if min_a < lo_deg - 2.0 || max_a > hi_deg + 2.0 {
        return Err(StepError::Assertion(format!(
            "partial-sector spiral angles [{min_a:.1}°, {max_a:.1}°] exceeded sector [{lo_deg:.1}°, {hi_deg:.1}°]"
        )));
    }
    Ok(())
}

fn then_partial_sector_spiral_honors_window(world: &mut BddWorld) -> Result<(), StepError> {
    let op_idx = world
        .cam_r1
        .spiral_op_idx
        .ok_or_else(|| StepError::MissingState("cam_r1.spiral_op_idx".to_string()))?;
    let angle_bounds = world
        .cam_r1
        .spiral_angle_bounds_deg
        .ok_or_else(|| StepError::MissingState("cam_r1.spiral_angle_bounds_deg".to_string()))?;
    world.cursor.active_op_idx = Some(op_idx);
    let tp = active_op_toolpath(world, op_idx)?;
    verify_partial_sector_spiral_window(&tp, angle_bounds)
}

/// Verifies full-turn rectangular-box-stock simultaneous spiral emits multiple radial roughing depths
/// spanning >= 360° of rotary travel.
pub fn verify_full_turn_box_spiral_multi_radial_passes(
    tp: &GeneratedToolpath,
) -> Result<(), StepError> {
    let mut cut_count = 0usize;
    let mut min_a = f64::INFINITY;
    let mut max_a = f64::NEG_INFINITY;
    let mut min_z = f64::INFINITY;
    let mut max_z = f64::NEG_INFINITY;

    for seg in &tp.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        ) {
            cut_count += 1;
            min_a = min_a.min(seg.start_rotary_deg).min(seg.end_rotary_deg);
            max_a = max_a.max(seg.start_rotary_deg).max(seg.end_rotary_deg);
            min_z = min_z.min(seg.start_wcs.z).min(seg.end_wcs.z);
            max_z = max_z.max(seg.start_wcs.z).max(seg.end_wcs.z);
        }
    }
    if cut_count < 20 {
        return Err(StepError::Assertion(format!(
            "full-turn box-stock spiral generated too few cutting segments: {cut_count}"
        )));
    }
    if max_a - min_a < 350.0 {
        return Err(StepError::Assertion(format!(
            "full-turn spiral angular sweep {:.1}° < 350°",
            max_a - min_a
        )));
    }
    if max_z - min_z < 2.0 {
        return Err(StepError::Assertion(format!(
            "expected multi-depth radial roughing across box corners (ΔZ={:.2} mm < 2.0 mm)",
            max_z - min_z
        )));
    }
    Ok(())
}

fn then_full_turn_box_spiral_multi_radial_passes(world: &mut BddWorld) -> Result<(), StepError> {
    let op_idx = world
        .cam_r1
        .spiral_op_idx
        .ok_or_else(|| StepError::MissingState("cam_r1.spiral_op_idx".to_string()))?;
    world.cursor.active_op_idx = Some(op_idx);
    let tp = active_op_toolpath(world, op_idx)?;
    verify_full_turn_box_spiral_multi_radial_passes(&tp)
}

// ── Scenario 6: Automatic rapid fixture routing over toe clamp ───────────────────────────────────

fn given_intervening_toe_clamp_with_auto_avoid(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup = &mut project.setups[setup_idx];
    setup.auto_avoid_fixtures_on_rapids = true;
    // Keep retract/clearance above default feed height (3 mm) yet well below the 14 mm tall clamp
    setup.heights.clearance = HeightSpec::new(HeightReference::StockTop, 6.0);
    setup.heights.retract = HeightSpec::new(HeightReference::StockTop, 5.0);
    let mut clamp = FixtureBody::default_toe_clamp(
        "fix_r1_center_clamp",
        "Center Bridge Toe Clamp",
        DVec2::new(0.0, 0.0),
        90.0,
    );
    clamp.clearance_margin = ParamLength::from_mm(2.0);
    if let chip_cam::FixtureKind::ToeClamp {
        strap_length,
        strap_width,
        strap_height,
        ..
    } = &mut clamp.kind
    {
        *strap_length = ParamLength::from_mm(26.0);
        *strap_width = ParamLength::from_mm(8.0);
        *strap_height = ParamLength::from_mm(14.0);
    }
    setup.fixtures.push(clamp);
    world.cam_r1.clamp_top_z_wcs = 14.0;
    Ok(())
}

fn given_two_separated_pocket_cavities_across_clamp(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let setup_id = {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.setups[setup_idx].id.clone()
    };

    let mut sk = SketchLayer::new("sk_r1_two_cavities", "Separated Pockets", &setup_id);
    sk.anchor = SketchAnchor::SetupXy {
        setup_id: setup_id.clone(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "e_cav_left".to_string(),
        name: "Left Cavity".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(-24.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(14.0),
            height: ParamLength::from_mm(14.0),
            corner_radius: ParamLength::from_mm(1.0),
            rotation_deg: 0.0,
        },
    });
    sk.entities.push(SketchEntityEntry {
        id: "e_cav_right".to_string(),
        name: "Right Cavity".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(24.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(14.0),
            height: ParamLength::from_mm(14.0),
            corner_radius: ParamLength::from_mm(1.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    let selections: Vec<GeometrySelectionItem> = sk
        .regions
        .iter()
        .map(|r| GeometrySelectionItem::SketchRegion {
            sketch_id: sk.id.clone(),
            region_id: r.id.clone(),
        })
        .collect();
    if selections.len() < 2 {
        return Err(StepError::Execution(format!(
            "expected 2 separated pocket regions, got {}",
            selections.len()
        )));
    }

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.sketches.push(sk);
    }

    let op = active_op_mut(world)?;
    op.selections = selections;
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -2.5);
    world.cam_r1.fixture_bridge_op_idx = Some(op_idx);
    Ok(())
}

/// Verifies that rapid transit crossing X=0 between the left and right cavities lifts strictly
/// above `clamp_top_z_wcs`.
pub fn verify_rapid_fixture_routing_lifted_over_clamp(
    tp: &GeneratedToolpath,
    clamp_top_z_wcs: f64,
) -> Result<(), StepError> {
    let mut max_crossing_z = f64::NEG_INFINITY;
    let mut crossing_count = 0usize;
    let mut cut_count = 0usize;

    for seg in &tp.segments_wcs {
        match seg.motion {
            SegmentMotion3D::Rapid => {
                if (seg.start_wcs.x < -8.0 && seg.end_wcs.x > 8.0)
                    || (seg.start_wcs.x > 8.0 && seg.end_wcs.x < -8.0)
                {
                    crossing_count += 1;
                    max_crossing_z = max_crossing_z.max(seg.start_wcs.z.min(seg.end_wcs.z));
                }
            }
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            } => cut_count += 1,
            _ => {}
        }
    }
    if cut_count == 0 {
        return Err(StepError::Assertion(
            "bridged pocket generated 0 cutting segments".to_string(),
        ));
    }
    if crossing_count == 0 {
        return Err(StepError::Assertion(
            "expected at least 1 rapid bridge crossing between separated cavities".to_string(),
        ));
    }
    if max_crossing_z <= clamp_top_z_wcs {
        return Err(StepError::Assertion(format!(
            "rapid transit crossing Z ({max_crossing_z:.2} mm) did not lift above clamp top ({clamp_top_z_wcs:.2} mm)"
        )));
    }
    Ok(())
}

fn then_rapid_fixture_routing_lifted_over_clamp(world: &mut BddWorld) -> Result<(), StepError> {
    let op_idx = world
        .cam_r1
        .fixture_bridge_op_idx
        .ok_or_else(|| StepError::MissingState("cam_r1.fixture_bridge_op_idx".to_string()))?;
    world.cursor.active_op_idx = Some(op_idx);
    let tp = active_op_toolpath(world, op_idx)?;
    verify_rapid_fixture_routing_lifted_over_clamp(&tp, world.cam_r1.clamp_top_z_wcs)
}

// ── Scenario 7: CAD face avoid region on stepped boss ────────────────────────────────────────────

fn given_cad_face_avoid_region_on_boss(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;

    let boss_face = doc
        .faces
        .iter()
        .filter(|f| matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z > 0.9))
        .max_by(|a, b| a.aabb_mm.max.z.total_cmp(&b.aabb_mm.max.z))
        .ok_or_else(|| StepError::Execution("boss top planar face not found".to_string()))?;
    let face_binding = doc
        .bind_face(boss_face.id)
        .ok_or_else(|| StepError::Execution("failed to bind boss top face".to_string()))?;

    let (boss_min_xy, boss_max_xy, tool_r) = {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let display_units = project.display_units;
        let tid = project.setups[setup_idx].operations[op_idx]
            .tool_id
            .clone()
            .ok_or_else(|| StepError::MissingState("op tool_id".to_string()))?;
        let td = project
            .tool(&tid)
            .map_or(4.0, |t| t.geometry.cutting_diameter_mm());
        let resolved = project.setups[setup_idx]
            .resolve(doc, display_units)
            .map_err(|e| StepError::Execution(format!("resolve setup: {e}")))?;
        let p0 = resolved.frame.world_to_local_point(boss_face.aabb_mm.min);
        let p1 = resolved.frame.world_to_local_point(boss_face.aabb_mm.max);
        (
            DVec2::new(p0.x.min(p1.x), p0.y.min(p1.y)),
            DVec2::new(p0.x.max(p1.x), p0.y.max(p1.y)),
            0.5 * td,
        )
    };

    let mut avoid = SharedAvoidRegion::new("avoid_r1_boss_top", "Protected Boss Top Face");
    avoid.selections.push(GeometrySelectionItem::PlanarFace {
        binding: face_binding,
    });
    avoid.radial_clearance = Some(ParamLength::from_mm(1.5));

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.avoid_regions.push(avoid);
        let op = &mut project.setups[setup_idx].operations[op_idx];
        op.avoid
            .shared_region_ids
            .push("avoid_r1_boss_top".to_string());
    }

    world.cam_r1.avoid_boss_op_idx = Some(op_idx);
    world.cam_r1.avoid_boss_xy_min = boss_min_xy;
    world.cam_r1.avoid_boss_xy_max = boss_max_xy;
    world.cam_r1.avoid_boss_tool_r = tool_r;
    Ok(())
}

/// Verifies 3D parallel finishing passes generate cutting motion outside the boss avoid footprint
/// and never cut inside the interior of the protected boss XY region.
pub fn verify_parallel_3d_clears_cad_face_avoid_region(
    tp: &GeneratedToolpath,
    boss_min_xy: DVec2,
    boss_max_xy: DVec2,
) -> Result<(), StepError> {
    let mut cut_count = 0usize;
    let mut intruding_pts = 0usize;
    let margin = 0.5_f64;

    for seg in &tp.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        ) {
            cut_count += 1;
            let mid = 0.5 * (seg.start_wcs + seg.end_wcs);
            if mid.x > boss_min_xy.x + margin
                && mid.x < boss_max_xy.x - margin
                && mid.y > boss_min_xy.y + margin
                && mid.y < boss_max_xy.y - margin
            {
                intruding_pts += 1;
            }
        }
    }
    if cut_count < 8 {
        return Err(StepError::Assertion(format!(
            "expected >= 8 cutting segments outside boss avoid zone, got {cut_count}"
        )));
    }
    if intruding_pts > 0 {
        return Err(StepError::Assertion(format!(
            "found {intruding_pts} cutting segment midpoint(s) intruding inside protected boss CAD face avoid zone [{boss_min_xy:?}..{boss_max_xy:?}]"
        )));
    }
    Ok(())
}

fn then_parallel_3d_clears_cad_face_avoid_region(world: &mut BddWorld) -> Result<(), StepError> {
    let op_idx = world
        .cam_r1
        .avoid_boss_op_idx
        .ok_or_else(|| StepError::MissingState("cam_r1.avoid_boss_op_idx".to_string()))?;
    world.cursor.active_op_idx = Some(op_idx);
    let tp = active_op_toolpath(world, op_idx)?;
    verify_parallel_3d_clears_cad_face_avoid_region(
        &tp,
        world.cam_r1.avoid_boss_xy_min,
        world.cam_r1.avoid_boss_xy_max,
    )
}

// ── Scenario 8: Aligned fixed-box stock with rotated/translated StockTransform ───────────────────

fn given_aligned_fixed_box_rotated_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let model_size = world
        .cad_doc
        .as_ref()
        .map_or(DVec3::new(60.0, 40.0, 12.0), |d| {
            d.aabb_mm.max - d.aabb_mm.min
        });

    let yaw_deg = world.rng.f64_step("r1_stock_yaw_deg", 10.0, 25.0, 5.0);
    let yaw_rad = yaw_deg.to_radians();
    let rot_proj_x = model_size.x * yaw_rad.cos().abs() + model_size.y * yaw_rad.sin().abs();
    let rot_proj_y = model_size.x * yaw_rad.sin().abs() + model_size.y * yaw_rad.cos().abs();
    let stock_w = (rot_proj_x + world.rng.f64_step("r1_fixed_extra_x", 8.0, 14.0, 2.0)).ceil();
    let stock_d = (rot_proj_y + world.rng.f64_step("r1_fixed_extra_y", 8.0, 14.0, 2.0)).ceil();
    let stock_h = model_size.z + 2.0;

    let stock_xf = StockTransform::IDENTITY
        .rotated_axis_angle_deg(DVec3::Z, yaw_deg)
        .map_err(|e| StepError::Execution(format!("stock rotated_axis_angle_deg: {e}")))?
        .translated_by(DVec3::new(2.0, -1.5, 0.0));

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup = &mut project.setups[setup_idx];
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(stock_w),
        depth_y: ParamLength::from_mm(stock_d),
        height_z: ParamLength::from_mm(stock_h),
        xy_align: FixedBoxXyAlign::PerAxis {
            x: FixedBoxAxisAlign::OffsetFromMin {
                offset: ParamLength::from_mm(3.0),
            },
            y: FixedBoxAxisAlign::OffsetFromMax {
                offset: ParamLength::from_mm(2.5),
            },
        },
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(1.5),
        },
    };
    setup.stock_transform = stock_xf;
    world.cam_r1.fixed_stock_expected_span_xy = (stock_w, stock_d);
    Ok(())
}

/// Verifies facing toolpath spans at least the nominal XY footprint of the rotated fixed-box stock.
pub fn verify_facing_covers_aligned_fixed_box_stock(
    tp: &GeneratedToolpath,
    expected_span_xy: (f64, f64),
) -> Result<(), StepError> {
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut cut_count = 0usize;

    for seg in &tp.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        ) {
            cut_count += 1;
            min_x = min_x.min(seg.start_wcs.x).min(seg.end_wcs.x);
            max_x = max_x.max(seg.start_wcs.x).max(seg.end_wcs.x);
            min_y = min_y.min(seg.start_wcs.y).min(seg.end_wcs.y);
            max_y = max_y.max(seg.start_wcs.y).max(seg.end_wcs.y);
        }
    }
    if cut_count == 0 {
        return Err(StepError::Assertion(
            "aligned fixed-box facing generated 0 cutting segments".to_string(),
        ));
    }
    let span_x = max_x - min_x;
    let span_y = max_y - min_y;
    if span_x < expected_span_xy.0 * 0.85 || span_y < expected_span_xy.1 * 0.70 {
        return Err(StepError::Assertion(format!(
            "facing XY span ({span_x:.1} x {span_y:.1} mm) smaller than aligned fixed-box stock ({:.1} x {:.1} mm)",
            expected_span_xy.0, expected_span_xy.1
        )));
    }
    Ok(())
}

fn then_facing_covers_aligned_fixed_box_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let (_, op_idx) = world.cursor.require_op_coords()?;
    let tp = active_op_toolpath(world, op_idx)?;
    verify_facing_covers_aligned_fixed_box_stock(&tp, world.cam_r1.fixed_stock_expected_span_xy)
}

// ── Scenario 9: Specialty Fusion 360 cutter import ───────────────────────────────────────────────

fn given_specialty_fusion_archive(world: &mut BddWorld) -> Result<(), StepError> {
    let bull_d = world.rng.f64_step("r1_fusion_bull_d", 6.0, 10.0, 2.0);
    let face_d = world.rng.f64_step("r1_fusion_face_d", 25.0, 40.0, 5.0);
    let lolli_d = world.rng.f64_step("r1_fusion_lolli_d", 6.0, 10.0, 2.0);
    let slot_d = world.rng.f64_step("r1_fusion_slot_d", 12.0, 16.0, 2.0);
    let dove_d = world.rng.f64_step("r1_fusion_dove_d", 10.0, 14.0, 2.0);

    let json = format!(
        r#"{{
  "data": [
    {{
      "type": "bull nose end mill",
      "unit": "millimeters",
      "description": "Specialty Bull Nose",
      "guid": "r1-bull-1",
      "geometry": {{ "DC": {bull_d}, "RE": 0.5, "LCF": 18.0, "OAL": 60.0, "SFDM": {bull_d}, "NOF": 4 }},
      "post-process": {{ "number": 11, "clockwise": true, "coolant": "flood" }},
      "start-values": {{
        "presets": [{{
          "guid": "p-bull-al",
          "name": "6061 Aluminum Roughing",
          "n": 14000.0,
          "v_f": 1200.0
        }}]
      }}
    }},
    {{
      "type": "face mill",
      "unit": "millimeters",
      "description": "",
      "guid": "r1-face-2",
      "geometry": {{ "DC": {face_d}, "OD": {face_d}, "RE": 0.4, "LCF": 8.0, "OAL": 45.0, "SFDM": 12.0, "NOF": 4 }},
      "post-process": {{ "number": 12, "comment": "Indexable Shell Mill", "clockwise": false, "coolant": "disabled" }},
      "start-values": {{
        "presets": [{{
          "guid": "p-face-steel",
          "name": "Mild Steel Facing",
          "v_c": 120.0,
          "f_z": 0.08
        }}]
      }}
    }},
    {{
      "type": "lollipop mill",
      "unit": "millimeters",
      "description": "Undercut Lollipop",
      "guid": "r1-lolli-3",
      "geometry": {{ "DC": {lolli_d}, "ND": 3.0, "LN": 18.0, "LB": 22.0, "OAL": 55.0, "NOF": 3 }},
      "post-process": {{ "number": 13, "coolant": "through tool" }}
    }},
    {{
      "type": "t-slot mill",
      "unit": "millimeters",
      "description": "M8 T-Slot Cutter",
      "guid": "r1-slot-4",
      "geometry": {{ "DC": {slot_d}, "LCF": 4.0, "RE": 0.2, "ND": 5.0, "LN": 20.0, "OAL": 60.0, "NOF": 4 }},
      "post-process": {{ "number": 14, "coolant": "air" }}
    }},
    {{
      "type": "dovetail mill",
      "unit": "millimeters",
      "description": "60 deg Dovetail",
      "guid": "r1-dove-5",
      "geometry": {{ "DC": {dove_d}, "TA": 60.0, "LCF": 4.5, "RE": 0.2, "ND": 5.0, "LN": 18.0, "OAL": 55.0, "NOF": 4 }},
      "post-process": {{ "number": 15, "coolant": "mist" }}
    }},
    {{
      "type": "engraving",
      "unit": "millimeters",
      "description": "30 deg V-Engraver",
      "guid": "r1-eng-6",
      "geometry": {{ "DC": 6.0, "TA": 15.0, "TPD": 0.1, "LCF": 10.0, "OAL": 45.0, "NOF": 1 }},
      "post-process": {{ "number": 16, "coolant": "air" }}
    }},
    {{
      "type": "flat end mill",
      "unit": "millimeters",
      "description": "Zero Diameter Invalid Tool",
      "guid": "r1-bad-dc-7",
      "geometry": {{ "DC": 0.0, "LCF": 10.0, "OAL": 45.0, "NOF": 2 }},
      "post-process": {{ "number": 17 }}
    }}
  ]
}}"#
    );

    world.cam_2d.fusion_archive_bytes = build_stored_zip_bytes(&[("tools.json", json.as_bytes())]);
    world.cam_r1.specialty_fusion_expected_tools = 6;
    Ok(())
}

/// Verifies all 6 specialty Fusion 360 cutter geometries, coolant modes, and invalid-diameter warning.
pub fn verify_specialty_fusion_import(
    report: &FusionImportReport,
    expected_tools: usize,
) -> Result<(), StepError> {
    if report.imported_tool_count != expected_tools {
        return Err(StepError::Assertion(format!(
            "expected {expected_tools} imported specialty Fusion tools, got {}",
            report.imported_tool_count
        )));
    }
    let has_bull = report
        .library
        .tools
        .iter()
        .any(|t| matches!(t.geometry, CutterGeometry::BullNoseEndmill { .. }));
    let has_face = report
        .library
        .tools
        .iter()
        .any(|t| matches!(t.geometry, CutterGeometry::FaceMill { .. }));
    let has_lolli = report
        .library
        .tools
        .iter()
        .any(|t| matches!(t.geometry, CutterGeometry::LollipopEndmill { .. }));
    let has_slot = report
        .library
        .tools
        .iter()
        .any(|t| matches!(t.geometry, CutterGeometry::SlotMill { .. }));
    let has_dove = report
        .library
        .tools
        .iter()
        .any(|t| matches!(t.geometry, CutterGeometry::DovetailCutter { .. }));
    let has_chamfer = report
        .library
        .tools
        .iter()
        .any(|t| matches!(t.geometry, CutterGeometry::ChamferMill { .. }));
    if !(has_bull && has_face && has_lolli && has_slot && has_dove && has_chamfer) {
        return Err(StepError::Assertion(format!(
            "missing expected specialty cutter kind(s): bull={has_bull}, face={has_face}, lolli={has_lolli}, slot={has_slot}, dove={has_dove}, chamfer={has_chamfer}"
        )));
    }
    let has_flood = report
        .library
        .tools
        .iter()
        .any(|t| t.default_coolant == CoolantMode::Flood);
    let has_off = report
        .library
        .tools
        .iter()
        .any(|t| t.default_coolant == CoolantMode::Disabled);
    if !(has_flood && has_off) {
        return Err(StepError::Assertion(
            "expected converted Flood and Off coolant modes across imported specialty tools"
                .to_string(),
        ));
    }
    if report.warnings.is_empty() {
        return Err(StepError::Assertion(
            "expected import warning for skipped zero-diameter Fusion tool".to_string(),
        ));
    }
    Ok(())
}

fn then_specialty_fusion_converted_accurately(world: &mut BddWorld) -> Result<(), StepError> {
    let rep = world
        .cam_2d
        .fusion_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cam_2d.fusion_report".to_string()))?;
    verify_specialty_fusion_import(rep, world.cam_r1.specialty_fusion_expected_tools)
}

// ── Scenario 10: Multi-part STEP solid + rotated STL mesh composition ────────────────────────────

fn given_multipart_step_and_rotated_stl_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let step_text = build_parametric_plate_step(
        "r1_part_step.step",
        [34.0, 28.0, 10.0],
        0.0,
        &[(0.0, 0.0, 5.0)],
        &[],
        false,
    )?;
    let step_bytes = step_text.into_bytes();
    let step_doc = load_step_doc("r1_part_step.step", &step_bytes)?;

    let mut mesh_tris = Vec::new();
    push_box_tris(&mut mesh_tris, -12.0, -10.0, 0.0, 12.0, 10.0, 10.0);
    let stl_bytes = encode_binary_stl("r1_part_mesh", &mesh_tris);

    let step_x_shift = -40.0_f64;
    let mesh_x_shift = 24.0_f64;

    let mut project = ProjectDocument::new("R1 Multi-Part Mixed Solid & Mesh");
    project.models.clear();
    project.models.push(ModelEntry {
        id: "model_step".to_string(),
        path: "r1_part_step.step".to_string(),
        sha256: compute_sha256_hex(&step_bytes),
        role: chip_project::ModelRole::Part,
        unit_override: None,
        transform: chip_cad::ModelTransform::IDENTITY,
    });
    project.models.push(ModelEntry {
        id: "model_mesh".to_string(),
        path: "r1_part_mesh.stl".to_string(),
        sha256: compute_sha256_hex(&stl_bytes),
        role: chip_project::ModelRole::Part,
        unit_override: None,
        transform: chip_cad::ModelTransform::IDENTITY,
    });

    let mut setup = Setup::new(
        "setup_multipart_r1",
        "Composed Mixed Setup",
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: chip_cam::BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(2.0),
        side_neg_x: ParamLength::from_mm(2.0),
        side_pos_y: ParamLength::from_mm(2.0),
        side_neg_y: ParamLength::from_mm(2.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.5),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
    setup.part_placements = vec![
        SetupPartPlacement {
            model_id: "model_step".to_string(),
            body_index: None,
            body_name_hint: None,
            included: true,
            transform: SetupModelTransform::with_euler_deg(
                [0.0, 0.0, 15.0],
                [step_x_shift, -14.0, 0.0],
            ),
            ..SetupPartPlacement::default()
        },
        SetupPartPlacement {
            model_id: "model_mesh".to_string(),
            body_index: None,
            body_name_hint: None,
            included: true,
            transform: SetupModelTransform::with_euler_deg(
                [0.0, 0.0, 30.0],
                [mesh_x_shift, 0.0, 0.0],
            ),
            ..SetupPartPlacement::default()
        },
    ];
    project.setups = vec![setup];

    let tool = ball_endmill("r1_ball_4mm", 65, 4.0).build();
    project.ensure_tool_embedded(&tool);

    world.reset_contextual_project();
    world.project = Some(project);
    world.cad_doc = Some(step_doc);
    world.set_primary_model_bytes("r1_part_step.step", step_bytes);
    world.register_model_bytes("r1_part_mesh.stl", stl_bytes);
    world.set_active_setup(0);
    // In StockBoxPoint::TOP_CENTER WCS, STEP sits strictly on the negative-X side and rotated STL
    // sits strictly on the positive-X side of the composed multi-part setup.
    world.cam_r1.composed_step_x_range = (-50.0, -5.0);
    world.cam_r1.composed_mesh_x_range = (5.0, 50.0);
    Ok(())
}

/// Verifies composed multi-part setup toolpath spans cutting moves over BOTH the positioned STEP
/// solid (`step_x_range`) and the rotated triangle mesh (`mesh_x_range`).
pub fn verify_composed_multipart_toolpath_spans_both(
    tp: &GeneratedToolpath,
    step_x_range: (f64, f64),
    mesh_x_range: (f64, f64),
) -> Result<(), StepError> {
    let mut step_hits = 0usize;
    let mut mesh_hits = 0usize;
    for seg in &tp.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        ) {
            let x = 0.5 * (seg.start_wcs.x + seg.end_wcs.x);
            if x >= step_x_range.0 && x <= step_x_range.1 {
                step_hits += 1;
            }
            if x >= mesh_x_range.0 && x <= mesh_x_range.1 {
                mesh_hits += 1;
            }
        }
    }
    if step_hits < 4 {
        return Err(StepError::Assertion(format!(
            "composed multi-part toolpath expected >= 4 cutting segments over STEP solid X{step_x_range:?}, got {step_hits}"
        )));
    }
    if mesh_hits < 4 {
        return Err(StepError::Assertion(format!(
            "composed multi-part toolpath expected >= 4 cutting segments over rotated STL mesh X{mesh_x_range:?}, got {mesh_hits}"
        )));
    }
    Ok(())
}

fn then_composed_multipart_toolpath_spans_both_parts(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (_, op_idx) = world.cursor.require_op_coords()?;
    let tp = active_op_toolpath(world, op_idx)?;
    verify_composed_multipart_toolpath_spans_both(
        &tp,
        world.cam_r1.composed_step_x_range,
        world.cam_r1.composed_mesh_x_range,
    )
}

// ── Scenario 11: STEP face/edge selected-geometry axial-parallel rotary ──────────────────────────

fn given_rotary2linear_step_face_edge_axial_parallel(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;

    let mut selections = Vec::new();
    if let Some(face) = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z > 0.9))
    {
        if let Some(binding) = doc.bind_face(face.id) {
            selections.push(GeometrySelectionItem::PlanarFace { binding });
        }
        if let Some(lid) = face.outer_loop
            && let Some(lp) = doc.brep_loop(lid)
            && let Some(eu) = lp.edges.first().copied()
            && let Some(eb) = doc.bind_edge(eu.edge_id)
        {
            selections.push(GeometrySelectionItem::OpenChain {
                body_id: face.body_id,
                start_edge: eb.clone(),
                end_edge: eb,
                resolved_edges: vec![eu],
                reverse: false,
                side_flip: false,
            });
        }
    }
    if selections.is_empty() {
        return Err(StepError::Execution(
            "expected STEP planar face & edge for rotary window selection".to_string(),
        ));
    }

    let model_size = doc.aabb_mm.max - doc.aabb_mm.min;
    let cyl_d = (model_size.y.hypot(model_size.z) + 6.0).ceil();
    let cyl_l = (model_size.x + 8.0).ceil();
    let start_deg = 30.0_f64;
    let end_deg = 150.0_f64;

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup = &mut project.setups[setup_idx];
        setup.rotary.axis = RotaryAxisKind::XAxis;
        setup.stock = StockConfig::FixedCylinder {
            axis: StockAxis::X,
            diameter: ParamLength::from_mm(cyl_d),
            length: ParamLength::from_mm(cyl_l),
            axial_top_offset: ParamLength::from_mm(0.0),
        };
        let op = &mut setup.operations[op_idx];
        op.selections = selections;
        op.passes.multiple_depths = true;
        op.passes.max_stepdown = ParamLength::from_mm(4.0);
        if let StrategyParams::Rotary2Linear(p) = op.strategy_mut() {
            p.pattern = RotaryPatternMode::AxialParallel;
            p.cut_direction = RotaryCutDirection::Conventional;
            p.stepover = ParamLength::from_mm(5.0);
            p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::SelectedGeometry;
            p.axial_boundary.start_angle_deg = start_deg;
            p.axial_boundary.end_angle_deg = end_deg;
        }
    }

    world.cam_r1.step_rotary_op_idx = Some(op_idx);
    world.cam_r1.step_rotary_angle_bounds_deg = (start_deg, end_deg);
    Ok(())
}

/// Verifies STEP face/edge bounded axial-parallel rotary toolpath emits cutting passes within the
/// configured partial angular sector.
pub fn verify_rotary2linear_step_window(
    tp: &GeneratedToolpath,
    angle_bounds_deg: (f64, f64),
) -> Result<(), StepError> {
    let mut cut_count = 0usize;
    let mut min_a = f64::INFINITY;
    let mut max_a = f64::NEG_INFINITY;
    for seg in &tp.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        ) {
            cut_count += 1;
            min_a = min_a.min(seg.start_rotary_deg).min(seg.end_rotary_deg);
            max_a = max_a.max(seg.start_rotary_deg).max(seg.end_rotary_deg);
        }
    }
    if cut_count < 8 {
        return Err(StepError::Assertion(format!(
            "STEP-bounded axial-parallel rotary generated too few cutting segments: {cut_count}"
        )));
    }
    if min_a < angle_bounds_deg.0 - 2.0 || max_a > angle_bounds_deg.1 + 2.0 {
        return Err(StepError::Assertion(format!(
            "STEP-bounded axial-parallel angles [{min_a:.1}°, {max_a:.1}°] exceeded [{:.1}°, {:.1}°]",
            angle_bounds_deg.0, angle_bounds_deg.1
        )));
    }
    Ok(())
}

fn then_rotary2linear_step_window_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let op_idx = world
        .cam_r1
        .step_rotary_op_idx
        .ok_or_else(|| StepError::MissingState("cam_r1.step_rotary_op_idx".to_string()))?;
    let tp = active_op_toolpath(world, op_idx)?;
    verify_rotary2linear_step_window(&tp, world.cam_r1.step_rotary_angle_bounds_deg)
}

// ── Scenario 12: Y-axis relative cylindrical stock B-axis rotary ─────────────────────────────────

fn given_setup_y_axis_relative_cylindrical_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup = &mut project.setups[setup_idx];
    setup.rotary.axis = RotaryAxisKind::YAxis;
    setup.stock = StockConfig::RelativeCylinder {
        axis: StockAxis::Y,
        radial_offset: ParamLength::from_mm(3.0),
        top_offset: ParamLength::from_mm(2.0),
        bottom_offset: ParamLength::from_mm(2.0),
    };
    Ok(())
}

fn given_rotary2linear_coarse_single_depth_spiral(world: &mut BddWorld) -> Result<(), StepError> {
    let (_, op_idx) = world.cursor.require_op_coords()?;
    let tool_id = {
        let op = active_op_mut(world)?;
        op.passes.multiple_depths = false;
        if let StrategyParams::Rotary2Linear(p) = op.strategy_mut() {
            p.pattern = RotaryPatternMode::ContinuousSpiral;
            p.stepover = ParamLength::from_mm(6.0);
            p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::StockBounds;
            p.axial_boundary.start_angle_deg = 0.0;
            p.axial_boundary.end_angle_deg = 360.0;
        }
        op.tool_id.clone()
    };
    if let Some(ref tid) = tool_id
        && let Some(project) = world.project.as_mut()
        && let Some(tool) = project.tools.iter_mut().find(|t| &t.id == tid)
    {
        // Circumscribed Y-axis relative cylindrical stock around a randomized prismatic block
        // can have a radial depth exceeding the default 30 mm stickout; use long-reach clearance.
        tool.stickout_length_mm = tool.stickout_length_mm.max(60.0);
        if let CutterGeometry::FlatEndmill {
            overall_length_mm, ..
        } = &mut tool.geometry
        {
            *overall_length_mm = overall_length_mm.max(90.0);
        }
    }
    world.cam_r1.y_rotary_op_idx = Some(op_idx);
    Ok(())
}

/// Verifies B-axis (Y-axis) rotary toolpath advances along Y with >= 350° angular sweep.
pub fn verify_b_axis_y_cylinder_rotary(tp: &GeneratedToolpath) -> Result<(), StepError> {
    let mut cut_count = 0usize;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut min_b = f64::INFINITY;
    let mut max_b = f64::NEG_INFINITY;

    for seg in &tp.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        ) {
            cut_count += 1;
            min_y = min_y.min(seg.start_wcs.y).min(seg.end_wcs.y);
            max_y = max_y.max(seg.start_wcs.y).max(seg.end_wcs.y);
            min_b = min_b.min(seg.start_rotary_deg).min(seg.end_rotary_deg);
            max_b = max_b.max(seg.start_rotary_deg).max(seg.end_rotary_deg);
        }
    }
    if cut_count < 10 {
        return Err(StepError::Assertion(format!(
            "B-axis Y-cylinder rotary generated too few cutting segments: {cut_count}"
        )));
    }
    if max_y - min_y < 10.0 {
        return Err(StepError::Assertion(format!(
            "B-axis Y-cylinder rotary axial Y span {:.2} mm < 10.0 mm",
            max_y - min_y
        )));
    }
    if max_b - min_b < 350.0 {
        return Err(StepError::Assertion(format!(
            "B-axis Y-cylinder rotary angular sweep {:.1}° < 350°",
            max_b - min_b
        )));
    }
    Ok(())
}

fn then_b_axis_y_cylinder_rotary_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let op_idx = world
        .cam_r1
        .y_rotary_op_idx
        .ok_or_else(|| StepError::MissingState("cam_r1.y_rotary_op_idx".to_string()))?;
    let tp = active_op_toolpath(world, op_idx)?;
    verify_b_axis_y_cylinder_rotary(&tp)
}
