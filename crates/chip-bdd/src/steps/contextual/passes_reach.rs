//! Contextual `Given` pass modifiers for overhang avoidance, undercut/thread-milling verification,
//! and tool reach / Machinability Advisor comparison scenarios (`cam_boundaries`, `keepout_reach`).

use chip_cad::{CadDocument, MeshImportOptions, SurfaceKind, load_mesh_cad_document};
use chip_cam::{
    BoxAnchor27, Deburr3DParams, DovetailMode, DovetailParams, GeometrySelectionItem,
    HeightReference, HeightSpec, HoleMachiningMode, Operation, OperationKind, Setup,
    SlotUndercutMode, SlotUndercutParams, SlotUndercutPreset, StrategyParams, ThreadCutDirection,
    ThreadFormKind, ThreadHandedness, ThreadMillParams, Undercut3DParams, UndercutEntryMode,
    WcsOriginMode, WorkOffsetSlot,
};
use chip_machines::{
    builtin_carvera_air_machine, builtin_carvera_z1_machine, builtin_milo_1_5_machine,
};
use chip_math::{DVec2, DVec3, DisplayUnit, ParamLength};
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};
use chip_sketch::{
    RectAnchorMode, SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef,
};
use chip_tools::{
    ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, CutterGeometry, ProjectMaterialSelection,
    starter_dovetail_60deg_12mm, starter_lollipop_6mm, starter_tslot_12mm,
};

use crate::{
    builders::{
        geometry::{box_stl_bytes, open_polyline},
        project::fixed_box_stock,
        tools::{flat_endmill, lollipop_endmill, twist_drill},
        world_context::{active_op_mut, active_setup_mut},
    },
    registry::StepError,
    steps::{
        cam_boundaries::BoundaryGenWarnKind,
        keepout_reach::{
            AdvisorHelicalBoreState, AdvisorMachineSlot, AdvisorPowerDepthState,
            ReachCornerHoleState, ReachDepthNeckState,
        },
        params::OpPassModifier,
    },
    world::BddWorld,
};

/// Dispatches overhang/undercut/thread-verify/reach-advisor [`OpPassModifier`] variants.
pub(super) fn apply_reach_pass_modifier(
    world: &mut BddWorld,
    modifier: OpPassModifier,
) -> Result<(), StepError> {
    match modifier {
        OpPassModifier::OverhangAvoidanceComparison => apply_overhang_avoidance_comparison(world),
        OpPassModifier::AutoDetectSharpUpperEdges => apply_auto_detect_sharp_upper_edges(world),
        OpPassModifier::PositiveNeckClearance => apply_positive_neck_clearance(world),
        OpPassModifier::PilotHoleThroughPlate => apply_pilot_hole_through_plate(world),
        OpPassModifier::PreDrilledInternalThread => apply_pre_drilled_internal_thread(world),
        OpPassModifier::ThreadMillFaultTarget => apply_thread_mill_fault_target(world),
        OpPassModifier::MissingPreslotUndercut => apply_missing_preslot_undercut(world),
        OpPassModifier::ReachCornerAndHoleComparison => {
            apply_reach_corner_and_hole_comparison(world)
        }
        OpPassModifier::ReachDeepPocketComparison => apply_reach_deep_pocket_comparison(world),
        OpPassModifier::ExcessiveDepthRouterFacing => apply_excessive_depth_router_facing(world),
        OpPassModifier::HeavySlottingPowerComparison => {
            apply_heavy_slotting_power_comparison(world)
        }
        OpPassModifier::UncompensatedDeepHelicalBore => {
            apply_uncompensated_deep_helical_bore(world)
        }
        other => Err(StepError::InvalidParameter(format!(
            "unsupported reach/verify pass modifier `{other:?}`"
        ))),
    }
}

fn apply_overhang_avoidance_comparison(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    // Clone Setup 0 (`avoid_model_overhangs = true`) into Setup 1 (`avoid_model_overhangs = false`)
    // along with its shelf sketch so both warning and avoidance setups run side-by-side.
    let safe_setup_id = project.setups[setup_idx].id.clone();
    let warn_setup_id = format!("{safe_setup_id}_warn");
    let mut warn_setup = project.setups[setup_idx].clone();
    warn_setup.id = warn_setup_id.clone();
    warn_setup.name = "Bridge Overhang Warnings".to_string();

    let safe_sk_id = format!("sk_bridge_{}", setup_idx + 1);
    let warn_sk_id = format!("{safe_sk_id}_warn");
    if let Some(safe_sk) = project
        .sketches
        .iter()
        .find(|s| s.id == safe_sk_id)
        .cloned()
    {
        let mut warn_sk = safe_sk;
        warn_sk.id = warn_sk_id.clone();
        warn_sk.anchor = SketchAnchor::SetupXy {
            setup_id: warn_setup_id.clone(),
            plane_ref: SketchPlaneRef::WcsOrigin,
            z_offset: ParamLength::from_mm(4.0),
        };
        project.sketches.push(warn_sk);
    }

    for (idx, op) in warn_setup.operations.iter_mut().enumerate() {
        op.id = format!("op_bridge_warn_{}", idx + 1);
        op.passes.avoid_model_overhangs = false;
        for sel in &mut op.selections {
            if let GeometrySelectionItem::SketchEntity { sketch_id, .. } = sel
                && *sketch_id == safe_sk_id
            {
                *sketch_id = warn_sk_id.clone();
            }
        }
    }

    project.setups.push(warn_setup);
    world.cam_boundaries.boundary_gen_warn = Some(BoundaryGenWarnKind::OverhangBridge25d);
    Ok(())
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
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let resolved = project.setups[setup_idx]
            .resolve_immutable(doc, DisplayUnit::Millimeter)
            .map_err(|e| StepError::Execution(format!("resolve auto-deburr setup: {e}")))?;
        resolved.model_aabb_wcs.max.z
    };

    let op = active_op_mut(world)?;
    op.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams {
        chamfer_width: ParamLength::from_mm(chamfer_w),
        tip_offset: ParamLength::from_mm(tip_off),
        wall_clearance: ParamLength::from_mm(0.15),
        auto_detect_edges: true,
        min_dihedral_angle_deg: 15.0,
        exclude_vertical_edges: true,
        ..Deburr3DParams::default()
    }));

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

    let op = active_op_mut(world)?;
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

    world.cam_boundaries.lollipop_wall_len_x_mm = len_x;
    world.cam_boundaries.lollipop_lip_y_mm = 20.0;
    world.cam_boundaries.lollipop_r_sphere_mm = r_sphere;
    world.cam_boundaries.lollipop_r_neck_mm = r_neck;
    world.cam_boundaries.lollipop_neck_clr_mm = neck_clr;

    // Declarative volumetric probe ray verifying overhanging roof preservation at Z=18.
    let mid_x = 0.5 * len_x;
    world.cursor.sim_plan.probe_rays = vec![(DVec3::new(mid_x, -100.0, 18.0), DVec3::Y)];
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
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&drill_8);
    }

    let op = active_op_mut(world)?;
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

    let op = active_op_mut(world)?;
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
        .project
        .as_ref()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| s.operations.get(op_idx))
        .map(|o| o.kind)
        .ok_or_else(|| StepError::MissingState("active undercut op".to_string()))?;

    // On the first missing-preslot undercut op, materialize the solid STL block + centered stock.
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
            let setup = active_setup_mut(world)?;
            setup.wcs.origin = WcsOriginMode::StockBoxPoint {
                anchor: BoxAnchor27::TOP_CENTER,
            };
            setup.stock = fixed_box_stock(lx, ly, lz, 0.0);
            setup.id.clone()
        };
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.models.push(ModelEntry::new(
            "model_solid_undercut",
            "solid_undercut_block.stl",
            &sha,
        ));
        (half_x, setup_id)
    } else {
        let (lx, sid) = world
            .project
            .as_ref()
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
                let project = world
                    .project
                    .as_mut()
                    .ok_or_else(|| StepError::MissingState("project".to_string()))?;
                project.sketches.push(sk);
                project.ensure_tool_embedded(&tslot_tool);
            }
            let op = active_op_mut(world)?;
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
                let project = world
                    .project
                    .as_mut()
                    .ok_or_else(|| StepError::MissingState("project".to_string()))?;
                project.sketches.push(sk);
                project.ensure_tool_embedded(&dovetail_tool);
            }
            let op = active_op_mut(world)?;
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

fn apply_reach_corner_and_hole_comparison(world: &mut BddWorld) -> Result<(), StepError> {
    let features = world.cursor.require_model_features()?.clone();
    let fillet_r = features.fillet_radius_mm.unwrap_or(2.0);
    let fillet_face_id = features
        .fillet_face_id
        .ok_or_else(|| StepError::MissingState("ModelFeatures.fillet_face_id".to_string()))?;
    let big_d = 2.0 * fillet_r + world.rng.f64_step("big_extra_d_mm", 1.5, 2.5, 0.5);
    let small_d = (2.0 * fillet_r - 0.8).max(1.5);
    let hole_d = 2.0 * fillet_r;

    let doc_3d = world
        .cad_doc
        .clone()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let step_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(_, b)| b.clone())
        .ok_or_else(|| StepError::MissingState("primary_model_bytes".to_string()))?;
    let setup_idx = world.cursor.require_setup_idx()?;
    let setup_3d = world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(setup_idx))
        .cloned()
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    let rs_3d = setup_3d
        .resolve_immutable(&doc_3d, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve 3d reach setup: {e}")))?;

    let mut sk = SketchLayer::new("sk_1", "Panel", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "r1".to_string(),
        name: "Pocket".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::FrontLeft,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(50.0),
            height: ParamLength::from_mm(30.0),
            corner_radius: ParamLength::from_mm(fillet_r),
            rotation_deg: 0.0,
        },
    });
    sk.entities.push(SketchEntityEntry {
        id: "c1".to_string(),
        name: "Small Hole".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(25.0),
            ParamLength::from_mm(15.0),
            ParamLength::from_mm(hole_d),
        ),
    });

    let setup_2d = Setup::new("setup_1", "Pure 2D", WorkOffsetSlot::G54);
    let rs_2d = setup_2d
        .resolve_with_sketches(
            &CadDocument::empty(),
            &[sk.clone()],
            DisplayUnit::Millimeter,
        )
        .map_err(|e| StepError::Execution(format!("resolve 2d reach setup: {e}")))?;

    let big_tool = flat_endmill("big_flat", 1, big_d)
        .flute_length(18.0)
        .stickout(25.0)
        .build();
    let small_tool = flat_endmill("small_flat", 2, small_d)
        .flute_length(18.0)
        .stickout(25.0)
        .build();

    world.keepout_reach.reach_corner_hole = Some(ReachCornerHoleState {
        doc_3d,
        step_bytes,
        fillet_face_id,
        setup_3d,
        rs_3d,
        sketch_2d: sk,
        setup_2d,
        rs_2d,
        fillet_r_mm: fillet_r,
        big_tool,
        small_tool,
        res_3d_big: None,
        res_3d_small: None,
        res_2d_big: None,
        res_2d_small: None,
    });
    Ok(())
}

fn apply_reach_deep_pocket_comparison(world: &mut BddWorld) -> Result<(), StepError> {
    let features = world.cursor.require_model_features()?.clone();
    let depth = features.pocket_depth_mm.unwrap_or(18.0);
    let doc = world
        .cad_doc
        .clone()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let step_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(_, b)| b.clone())
        .ok_or_else(|| StepError::MissingState("primary_model_bytes".to_string()))?;
    let setup_idx = world.cursor.require_setup_idx()?;
    let setup = world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(setup_idx))
        .cloned()
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    let rs = setup
        .resolve_immutable(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve deep pocket reach setup: {e}")))?;

    let short_flute = flat_endmill("short_flute", 1, 6.0)
        .flute_length(depth - 5.0)
        .stickout(depth + 6.0)
        .build();
    let short_stickout = flat_endmill("short_stick", 2, 6.0)
        .flute_length(depth - 5.0)
        .stickout(depth - 3.0)
        .build();
    let relieved = lollipop_endmill("relieved_neck", 2, 6.0, 4.0, 5.0, depth + 2.5, depth + 7.0);

    world.keepout_reach.reach_depth_neck = Some(ReachDepthNeckState {
        doc,
        step_bytes,
        setup,
        rs,
        pocket_depth_mm: depth,
        short_flute_tool: short_flute,
        short_stickout_tool: short_stickout,
        relieved_tool: relieved,
        res_flute: None,
        res_stickout: None,
        res_relieved: None,
    });
    Ok(())
}

fn apply_excessive_depth_router_facing(world: &mut BddWorld) -> Result<(), StepError> {
    let air = builtin_carvera_air_machine();
    let z1 = builtin_carvera_z1_machine();
    let milo = builtin_milo_1_5_machine();

    let agg_stepdown = world.rng.f64_step("agg_facing_stepdown_mm", 4.1, 4.8, 0.1);
    let agg_stepover = world
        .rng
        .f64_step("agg_facing_stepover_mm", 0.50, 0.60, 0.02);
    let red_stepdown = world
        .rng
        .f64_step("red_facing_stepdown_mm", 1.8, 2.05, 0.05);
    let red_stepover = world
        .rng
        .f64_step("red_facing_stepover_mm", 0.26, 0.30, 0.02);

    let t2 = air
        .tools
        .iter()
        .find(|t| t.tool_number == 2)
        .ok_or_else(|| StepError::Execution("Carvera Air missing T2".to_string()))?
        .clone();
    let mut facing_proj = ProjectDocument::new("Facing Deflection");
    facing_proj.machine_id = Some(air.id.clone());
    facing_proj.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6063_T5_ID));
    facing_proj.tools = vec![t2.clone()];
    facing_proj.setups[0].wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    facing_proj.setups[0].stock = fixed_box_stock(80.0, 25.0, 20.2, 0.0);
    let mut op_face = Operation::new("op_face", "Face Stock", OperationKind::Facing);
    op_face.tool_id = Some(t2.id.clone());
    op_face.preset_id = Some("carvera_al6061_deep".to_string());
    op_face.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_face.heights.bottom = HeightSpec::new(HeightReference::StockTop, -8.08);
    op_face.passes.max_stepdown = ParamLength::from_mm(agg_stepdown);
    if let StrategyParams::Facing(p) = op_face.strategy_mut() {
        p.stepover = ParamLength::from_mm(agg_stepover);
    }
    facing_proj.setups[0].operations.push(op_face);

    world.keepout_reach.advisor_power_depth = Some(AdvisorPowerDepthState {
        air,
        z1,
        milo,
        active_slot: AdvisorMachineSlot::FacingInitial,
        facing_proj,
        reduced_stepdown_mm: red_stepdown,
        reduced_stepover_mm: red_stepover,
        slotting_proj: ProjectDocument::new("Heavy Slotting"),
        rep_face_bad: None,
        rep_face_ok: None,
        rep_z1: None,
        rep_milo: None,
    });
    Ok(())
}

fn apply_heavy_slotting_power_comparison(world: &mut BddWorld) -> Result<(), StepError> {
    let slot_stepdown = world.rng.f64_step("slot_stepdown_mm", 2.8, 3.6, 0.2);
    let slot_feed = world.rng.f64_step("slot_feed_mm_min", 780.0, 880.0, 20.0);

    let st = world
        .keepout_reach
        .advisor_power_depth
        .as_mut()
        .ok_or_else(|| StepError::MissingState("advisor_power_depth".to_string()))?;
    let em6 = st
        .milo
        .tools
        .iter()
        .find(|t| t.tool_number == 1)
        .ok_or_else(|| StepError::Execution("Milo missing T1".to_string()))?
        .clone();
    let mut slotting_proj = ProjectDocument::new("Heavy Slotting");
    slotting_proj.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));
    slotting_proj.tools = vec![em6.clone()];
    let mut op_slot = Operation::new("op_slot", "Full Slot", OperationKind::Contour2D);
    op_slot.tool_id = Some(em6.id.clone());
    op_slot.feed_overrides.spindle_rpm = Some(12_000.0);
    op_slot.feed_overrides.cutting_feed_mm_min = Some(slot_feed);
    op_slot.passes.max_stepdown = ParamLength::from_mm(slot_stepdown);
    slotting_proj.setups[0].operations.push(op_slot);
    st.slotting_proj = slotting_proj;
    Ok(())
}

fn apply_uncompensated_deep_helical_bore(world: &mut BddWorld) -> Result<(), StepError> {
    let machine = builtin_carvera_air_machine();
    let t2 = machine
        .tools
        .iter()
        .find(|t| t.tool_number == 2)
        .ok_or_else(|| StepError::Execution("Carvera Air missing T2".to_string()))?
        .clone();

    let bore_d = world.rng.f64_step("bore_diam_mm", 4.8, 5.2, 0.1);
    let bore_depth = world.rng.f64_step("bore_depth_mm", 19.6, 21.6, 0.4);

    let mut sk = SketchLayer::new("sk_holes", "Holes", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "c1".to_string(),
        name: "Deep Hole".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(bore_d),
        ),
    });

    let mut setup = Setup::new("setup_1", "Deep Bore Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = fixed_box_stock(40.0, 40.0, bore_depth, 0.0);

    let mut op = Operation::new("op_bore_bad", "Deep Helical Bore", OperationKind::DrillBore);
    op.tool_id = Some(t2.id.clone());
    op.preset_id = Some("carvera_al6061_deep".to_string());
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -bore_depth);
    op.selections.push(GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_holes".to_string(),
        entity_id: "c1".to_string(),
        reverse: false,
        side_flip: false,
    });
    if let StrategyParams::DrillBore(p) = op.strategy_mut() {
        p.mode = HoleMachiningMode::HelicalBore;
        p.bore_finish_pass = true;
        p.bore_inner_arc_feed_comp = false;
        p.bore_chip_clear_depth = None;
    }
    setup.operations = vec![op];

    let mut project = ProjectDocument::new("Deep Helical Bore Advisor");
    project.machine_id = Some(machine.id.clone());
    project.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6063_T5_ID));
    project.tools = machine.tools.clone();
    project.setups = vec![setup];
    project.sketches = vec![sk];

    world.keepout_reach.advisor_helical_bore = Some(AdvisorHelicalBoreState {
        machine,
        project,
        rep_initial: None,
        rep_fixed: None,
    });
    Ok(())
}
