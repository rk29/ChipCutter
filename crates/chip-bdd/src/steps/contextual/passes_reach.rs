//! Contextual `Given` pass modifiers for 3D edge deburring, lollipop neck clearance,
//! and undercut / thread-milling verification (`cam_boundaries`).

use chip_cad::{MeshImportOptions, SurfaceKind, load_mesh_cad_document};
use chip_cam::{
    BoxAnchor27, Deburr3DParams, DovetailMode, DovetailParams, GeometrySelectionItem,
    HeightReference, HeightSpec, OperationKind, SlotUndercutMode, SlotUndercutParams,
    SlotUndercutPreset, StrategyParams, ThreadCutDirection, ThreadFormKind, ThreadHandedness,
    ThreadMillParams, Undercut3DParams, UndercutEntryMode, WcsOriginMode,
};
use chip_math::{DVec2, DisplayUnit, ParamLength};
use chip_project::{ModelEntry, compute_sha256_hex};
use chip_sketch::{SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef};
use chip_tools::{
    CutterGeometry, starter_dovetail_60deg_12mm, starter_lollipop_6mm, starter_tslot_12mm,
};

use crate::{
    builders::{
        geometry::{box_stl_bytes, open_polyline},
        project::fixed_box_stock,
        tools::twist_drill,
        world_context::{active_op_mut, active_setup_mut},
    },
    registry::StepError,
    steps::params::{DrillingThreadingModifier, UndercutDeburrModifier},
    world::BddWorld,
};

/// Dispatches drilling/thread-mill reach [`DrillingThreadingModifier`] variants.
pub(super) fn apply_drilling_threading_reach_modifier(
    world: &mut BddWorld,
    modifier: DrillingThreadingModifier,
) -> Result<(), StepError> {
    match modifier {
        DrillingThreadingModifier::PilotHoleThroughPlate => apply_pilot_hole_through_plate(world),
        DrillingThreadingModifier::PreDrilledInternalThread => {
            apply_pre_drilled_internal_thread(world)
        }
        DrillingThreadingModifier::ThreadMillFaultTarget => apply_thread_mill_fault_target(world),
        other => Err(StepError::InvalidParameter(format!(
            "unsupported reach drilling/threading modifier `{other:?}`"
        ))),
    }
}

/// Dispatches deburr/undercut reach [`UndercutDeburrModifier`] variants.
pub(super) fn apply_undercut_deburr_reach_modifier(
    world: &mut BddWorld,
    modifier: UndercutDeburrModifier,
) -> Result<(), StepError> {
    match modifier {
        UndercutDeburrModifier::AutoDetectSharpUpperEdges => {
            apply_auto_detect_sharp_upper_edges(world)
        }
        UndercutDeburrModifier::PositiveNeckClearance => apply_positive_neck_clearance(world),
        UndercutDeburrModifier::MissingPreslotUndercut => apply_missing_preslot_undercut(world),
        other => Err(StepError::InvalidParameter(format!(
            "unsupported reach undercut/deburr modifier `{other:?}`"
        ))),
    }
}

fn apply_auto_detect_sharp_upper_edges(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let chamfer_w = world.rng.f64_step("auto_deb_w_mm", 0.4, 0.6, 0.1);
    let tip_off = world.rng.f64_step("auto_deb_tip_off_mm", 0.6, 0.9, 0.1);

    let top_z = {
        let doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
        let project = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let resolved = project.setups[setup_idx]
            .resolve_immutable(doc, DisplayUnit::Millimeter)
            .map_err(|e| StepError::Execution(format!("resolve auto-deburr setup: {e}")))?;
        resolved.model_aabb_wcs.max.z
    };

    let mut op = active_op_mut(world)?;
    op.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams {
        chamfer_width: ParamLength::from_mm(chamfer_w),
        tip_offset: ParamLength::from_mm(tip_off),
        wall_clearance: ParamLength::from_mm(0.15),
        auto_detect_edges: true,
        min_dihedral_angle_deg: 15.0,
        exclude_vertical_edges: true,
        ..Deburr3DParams::default()
    }));

    drop(op);
    world.cam_boundaries.auto_deburr_expected_z_mm = top_z - chamfer_w - tip_off;
    Ok(())
}

fn apply_positive_neck_clearance(world: &mut BddWorld) -> Result<(), StepError> {
    let features = world.cursor.require_model_features()?.clone();
    let len_x = features.size_mm.x;
    let neck_clr = world.rng.f64_step("lolli_neck_clr_mm", 0.20, 0.35, 0.05);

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

    let mut op = active_op_mut(world)?;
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

    drop(op);
    world.cursor.sim_plan.undercut_roof_verification =
        crate::context::UndercutRoofVerification::Lollipop;
    world.cam_boundaries.lollipop_wall_len_x_mm = len_x;
    world.cam_boundaries.lollipop_lip_y_mm = 20.0;
    world.cam_boundaries.lollipop_r_sphere_mm = r_sphere;
    world.cam_boundaries.lollipop_r_neck_mm = r_neck;
    world.cam_boundaries.lollipop_neck_clr_mm = neck_clr;
    Ok(())
}

fn find_machined_plate_8mm_hole(world: &BddWorld) -> Result<GeometrySelectionItem, StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let hole_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(f.surface, SurfaceKind::Cylinder { radius_mm, .. } if (radius_mm - 4.0).abs() < 0.05)
        })
        .ok_or_else(|| {
            StepError::Execution("missing Ø8mm cylindrical bore in sample plate".to_string())
        })?;
    let binding = doc
        .bind_face(hole_face.id)
        .ok_or_else(|| StepError::Execution("failed to bind Ø8mm bore face".to_string()))?;
    Ok(GeometrySelectionItem::CylindricalHole { binding })
}

fn apply_pilot_hole_through_plate(world: &mut BddWorld) -> Result<(), StepError> {
    let hole_sel = find_machined_plate_8mm_hole(world)?;
    let drill_8 = twist_drill("ctx_pilot_drill_8", 6, 8.0)
        .flute_length(28.0)
        .build();
    let drill_id = drill_8.id.clone();
    let drill_preset = drill_8.presets.first().map(|p| p.id.clone());

    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&drill_8);
    }

    let mut op = active_op_mut(world)?;
    op.tool_id = Some(drill_id);
    op.preset_id = drill_preset;
    op.selections = vec![hole_sel];
    op.heights.bottom = HeightSpec::new(HeightReference::StockBottom, -3.5);
    Ok(())
}

fn apply_pre_drilled_internal_thread(world: &mut BddWorld) -> Result<(), StepError> {
    let hole_sel = find_machined_plate_8mm_hole(world)?;
    let thread_depth = world.rng.f64_step("tm_depth_mm", 8.5, 11.5, 1.0);
    let radial_passes = world.rng.u32_range("tm_radial_passes", 1, 2);

    let mut op = active_op_mut(world)?;
    op.selections = vec![hole_sel];
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -thread_depth);
    op.strategy = Some(StrategyParams::ThreadMill(ThreadMillParams {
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
    Ok(())
}

fn apply_thread_mill_fault_target(world: &mut BddWorld) -> Result<(), StepError> {
    world.cam_boundaries.tm_fault_no_pilot_z_mm =
        -world.rng.f64_step("tm_no_pilot_depth_mm", 7.0, 9.5, 0.5);
    world.cam_boundaries.tm_fault_too_deep_z_mm =
        -world.rng.f64_step("tm_too_deep_depth_mm", 17.5, 19.5, 0.5);
    world.cam_boundaries.tm_no_pilot_sims.clear();
    world.cam_boundaries.tm_too_deep_sims.clear();
    Ok(())
}

fn apply_missing_preslot_undercut(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let op_kind = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| s.operations.get(op_idx))
        .map(|o| o.kind)
        .ok_or_else(|| StepError::MissingState("active undercut op".to_string()))?;

    // Materialize the solid STL block + centered stock.
    let (half_x, setup_id) = if world.primary_model_bytes.is_none() {
        let lx = world.rng.f64_step("nopre_lx_mm", 68.0, 84.0, 4.0);
        let ly = world.rng.f64_step("nopre_ly_mm", 60.0, 72.0, 4.0);
        let lz = world.rng.f64_step("nopre_lz_mm", 22.0, 28.0, 2.0);
        let half_x = 0.5 * lx;

        let stl = box_stl_bytes(-half_x, -0.5 * ly, -lz, half_x, 0.5 * ly, 0.0);
        let doc = load_mesh_cad_document(
            "solid_undercut_block.stl",
            &stl,
            &MeshImportOptions::default(),
        )
        .map_err(|e| StepError::Execution(format!("load solid block STL: {e}")))?;
        let sha = compute_sha256_hex(&stl);
        world.set_primary_model_bytes("solid_undercut_block.stl", stl);
        world.cad_doc = Some(doc);

        let setup_id = {
            let mut setup = active_setup_mut(world)?;
            setup.wcs.origin = WcsOriginMode::StockBoxPoint {
                anchor: BoxAnchor27::TOP_CENTER,
            };
            setup.stock = fixed_box_stock(lx, ly, lz, 0.0);
            setup.id.clone()
        };
        let mut project = world.edit_project_doc()?;
        project.models.push(ModelEntry::new(
            "model_solid_undercut",
            "solid_undercut_block.stl",
            &sha,
        ));
        (half_x, setup_id)
    } else {
        let (lx, sid) = world
            .project_doc()
            .and_then(|p| p.setups.get(setup_idx))
            .map(|s| {
                let lx = match &s.stock {
                    chip_cam::StockConfig::FixedBox { width_x, .. } => width_x.value_mm,
                    _ => 76.0,
                };
                (lx, s.id.clone())
            })
            .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
        (0.5 * lx, sid)
    };

    let sk_id = format!("sk_nopre_{}_{}", setup_idx + 1, op_idx + 1);
    let y_line = if op_kind == OperationKind::SlotUndercut {
        -14.0
    } else {
        14.0
    };
    let mut sk = SketchLayer::new(&sk_id, "Undercut Centerline", &setup_id);
    sk.anchor = SketchAnchor::SetupXy {
        setup_id: setup_id.clone(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "e_axis".to_string(),
        name: "Undercut Centerline".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(-half_x, y_line),
            DVec2::new(half_x, y_line),
        ])),
    });
    sk.rebuild_regions(None);

    match op_kind {
        OperationKind::SlotUndercut => {
            let tslot_tool = starter_tslot_12mm();
            let tool_id = tslot_tool.id.clone();
            {
                let mut project = world.edit_project_doc()?;
                project.sketches.push(sk);
                project.ensure_tool_embedded(&tslot_tool);
            }
            let mut op = active_op_mut(world)?;
            op.id = "op_tslot_no_preslot".to_string();
            op.tool_id = Some(tool_id);
            op.selections = vec![GeometrySelectionItem::SketchEntity {
                sketch_id: sk_id,
                entity_id: "e_axis".to_string(),
                reverse: false,
                side_flip: false,
            }];
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -13.0);
            op.strategy = Some(StrategyParams::SlotUndercut(SlotUndercutParams {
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
            Ok(())
        }
        OperationKind::Dovetail => {
            let dovetail_tool = starter_dovetail_60deg_12mm();
            let tool_id = dovetail_tool.id.clone();
            {
                let mut project = world.edit_project_doc()?;
                project.sketches.push(sk);
                project.ensure_tool_embedded(&dovetail_tool);
            }
            let mut op = active_op_mut(world)?;
            op.id = "op_dovetail_no_preslot".to_string();
            op.tool_id = Some(tool_id);
            op.selections = vec![GeometrySelectionItem::SketchEntity {
                sketch_id: sk_id,
                entity_id: "e_axis".to_string(),
                reverse: false,
                side_flip: false,
            }];
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -10.0);
            op.strategy = Some(StrategyParams::Dovetail(DovetailParams {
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
            Ok(())
        }
        other => Err(StepError::InvalidParameter(format!(
            "missing-preslot-undercut requires slot-undercut or dovetail, got `{other:?}`"
        ))),
    }
}
