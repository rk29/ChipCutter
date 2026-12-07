//! Overhang & Reach Protection BDD steps (Scenarios 15–18):
//! Wider-shank reach limits, limited-stickout holder clearance limits,
//! overhanging bridge 2.5D warning vs avoidance, and standard prismatic bracket zero false warnings.

use chip_cad::{MeshImportOptions, SurfaceKind, find_same_diameter_holes, load_mesh_cad_document};
use chip_cam::{
    AxisAnchor, BoxAnchor27, ChamferSourceMode, ChamferTraceMode, ContourCompensation,
    GeometrySelectionItem, HeightReference, HeightSpec, HoleMachiningMode, MachiningBoundaryMode,
    Operation, OperationKind, PocketStrategyKind, Setup, StockConfig, StrategyParams,
    ToolContainmentMode, WcsOriginMode, WorkOffsetSlot,
};
use chip_fixtures::sample_multi_feature_bracket_step;
use chip_math::ParamLength;
use chip_sim::SimIssueKind;
use chip_sketch::{
    RectAnchorMode, SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef,
};
use chip_tools::{CutterGeometry, default_starter_tool_library};

use super::{
    geometry::{build_overhanging_t_flange_stl, build_stepped_overhanging_bridge_stl},
    verify::{verify_diagnostics_have_none_of_kinds, verify_toolpath_has_warning_containing},
};
use crate::{
    registry::{StepError, StepRegistry},
    steps::common::{
        cached_toolpath, find_starter_flat_endmill, flat_endmill, project_with_model, twist_drill,
    },
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given(
        "a setup with an overhanging T-flange part machined by 3D Adaptive roughing and 3D waterline operations using a reduced-flute wider-shank cutter",
        given_overhang_tflange_wider_shank,
    );
    reg.then(
        "both 3-axis operations emit reach-limit warnings",
        then_both_3axis_ops_emit_reach_limit_warnings,
    );
    reg.then(
        "volumetric stock simulation reports zero shank rubs",
        then_volumetric_sim_reports_zero_shank_rubs,
    );

    reg.given(
        "a setup with a tall overhanging T-flange part machined by 3D Adaptive roughing and 3D waterline operations using a limited-stickout cutter",
        given_overhang_tflange_limited_stickout,
    );

    reg.given(
        "a setup with an overhanging bridge part and lower-shelf facing, pocket, contour, and drilling operations comparing default overhang warnings against overhang avoidance",
        given_overhang_bridge_25d_ops,
    );
    reg.then(
        "the overhang-avoiding 2.5D operations generate safe passes and skip occluded holes",
        then_overhang_bridge_avoiding_25d_skips_occluded,
    );
    reg.then(
        "volumetric stock simulation reports zero target-part gouges or holder collisions",
        then_volumetric_sim_reports_zero_gouges_or_holder_collisions,
    );

    reg.given(
        "a setup with a standard non-overhanging prismatic bracket configured with facing, pocket, contour, drilling, and edge chamfering operations",
        given_prismatic_bracket_25d_ops,
    );
    reg.then(
        "none of the standard prismatic 2.5D operations emit false overhang warnings",
        then_prismatic_bracket_emits_zero_overhang_warnings,
    );
}

// ── Wider-Shank Overhang Reach Limits ────────────────────────────────────────────────────────────

fn then_both_3axis_ops_emit_reach_limit_warnings(world: &mut BddWorld) -> Result<(), StepError> {
    match world.cam_boundaries.overhang_reach_warn {
        Some(super::OverhangReachWarnKind::Shank) => then_overhang_wider_shank_warns(world),
        Some(super::OverhangReachWarnKind::Holder) => then_overhang_limited_stickout_warns(world),
        None => Err(StepError::MissingState("overhang_reach_warn".to_string())),
    }
}

fn given_overhang_tflange_wider_shank(world: &mut BddWorld) -> Result<(), StepError> {
    world.cam_boundaries.overhang_reach_warn = Some(super::OverhangReachWarnKind::Shank);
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

    let tool = flat_endmill("t_reduced", 1, 4.0)
        .flute_length(8.0)
        .shank_diameter(8.0)
        .stickout(18.0)
        .build();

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

    let mut project = project_with_model(world, "T-Flange Shank", "t_flange.stl", &stl, setup);
    project.ensure_tool_embedded(&tool);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    Ok(())
}

fn then_overhang_wider_shank_warns(world: &mut BddWorld) -> Result<(), StepError> {
    let tp_adap = cached_toolpath(world, 0, 0, "op_adap3d")?;
    let tp_wl = cached_toolpath(world, 0, 1, "op_wl3d")?;
    verify_toolpath_has_warning_containing(
        &tp_adap,
        &["Reach-limit", "shank"],
        "Adaptive3D shank reach",
    )?;
    verify_toolpath_has_warning_containing(
        &tp_wl,
        &["Reach-limit", "shank"],
        "Waterline3D shank reach",
    )
}

fn then_volumetric_sim_reports_zero_shank_rubs(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    verify_diagnostics_have_none_of_kinds(
        &sim.diagnostics,
        &[SimIssueKind::FluteLengthExceeded],
        "Wider-shank Adaptive3D + Waterline3D",
    )
}

// ── Limited-Stickout Holder Clearance Limits ─────────────────────────────────────────────────────

fn given_overhang_tflange_limited_stickout(world: &mut BddWorld) -> Result<(), StepError> {
    world.cam_boundaries.overhang_reach_warn = Some(super::OverhangReachWarnKind::Holder);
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

    let tool = flat_endmill("t_holder_test", 3, 6.0)
        .flute_length(14.0)
        .stickout(18.0)
        .build();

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

    let mut project =
        project_with_model(world, "T-Flange Holder", "t_flange_tall.stl", &stl, setup);
    project.ensure_tool_embedded(&tool);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    Ok(())
}

fn then_overhang_limited_stickout_warns(world: &mut BddWorld) -> Result<(), StepError> {
    let tp_adap = cached_toolpath(world, 0, 0, "op_adap_h")?;
    let tp_wl = cached_toolpath(world, 0, 1, "op_wl_h")?;
    verify_toolpath_has_warning_containing(
        &tp_adap,
        &["Reach-limit", "holder"],
        "Adaptive3D holder reach",
    )?;
    verify_toolpath_has_warning_containing(
        &tp_wl,
        &["Reach-limit", "holder"],
        "Waterline3D holder reach",
    )
}

// ── 2.5D Operations Beneath Overhanging Bridge ───────────────────────────────────────────────────

fn given_overhang_bridge_25d_ops(world: &mut BddWorld) -> Result<(), StepError> {
    world.cam_boundaries.boundary_gen_warn = Some(super::BoundaryGenWarnKind::OverhangBridge25d);
    let bridge_half_y = world.rng.f64_step("bridge_half_y_mm", 4.5, 5.5, 0.5);
    let clear_hole_y = bridge_half_y + 6.5;

    let stl = build_stepped_overhanging_bridge_stl(bridge_half_y);
    let doc = load_mesh_cad_document("bridge_overhang.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load bridge STL: {e}")))?;

    let flat_4 = flat_endmill("t_flat4", 1, 4.0)
        .flute_length(18.0)
        .stickout(28.0)
        .build();
    let drill_4 = twist_drill("t_drill4", 2, 4.0).flute_length(20.0).build();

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

    let mut project = project_with_model(
        world,
        "Bridge Overhang",
        "bridge_overhang.stl",
        &stl,
        setup_safe,
    );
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

pub(super) fn then_overhang_bridge_default_25d_warns(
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
        let tp = cached_toolpath(world, 1, idx, label)?;
        verify_toolpath_has_warning_containing(&tp, needles, label)?;
    }
    Ok(())
}

fn then_overhang_bridge_avoiding_25d_skips_occluded(world: &mut BddWorld) -> Result<(), StepError> {
    // Setup 0 (avoid=true): non-empty safe toolpaths + DrillBore skips occluded hole
    for (idx, label) in [
        (0, "Facing safe"),
        (1, "Pocket2D safe"),
        (2, "Contour2D safe"),
    ] {
        let tp = cached_toolpath(world, 0, idx, label)?;
        if tp.segments_wcs.is_empty() {
            return Err(StepError::Assertion(format!(
                "{label}: expected non-empty overhang-avoiding toolpath"
            )));
        }
    }
    let tp_drill_safe = cached_toolpath(world, 0, 3, "DrillBore safe")?;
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
    Ok(())
}

fn then_volumetric_sim_reports_zero_gouges_or_holder_collisions(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    verify_diagnostics_have_none_of_kinds(
        &sim.diagnostics,
        &[
            SimIssueKind::TargetModelGouge,
            SimIssueKind::HolderCollision,
        ],
        "2.5D overhang-avoiding ops beneath bridge",
    )
}

// ── Standard Prismatic Bracket Emits Zero False Overhang Warnings ────────────────────────────────

fn given_prismatic_bracket_25d_ops(world: &mut BddWorld) -> Result<(), StepError> {
    let side_allow = world.rng.f64_step("bracket_side_allow_mm", 1.5, 3.0, 0.5);
    let top_allow = world.rng.f64_step("bracket_top_allow_mm", 0.5, 1.5, 0.5);

    let step = sample_multi_feature_bracket_step(false)
        .map_err(|e| StepError::Execution(format!("build prismatic bracket STEP: {e}")))?;
    let doc = crate::steps::common::load_step_doc("bracket.step", step.as_bytes())?;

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

    let flat_6 = find_starter_flat_endmill(5.8, 6.2)?;
    let starter = default_starter_tool_library();
    let chamfer_tool = starter
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::ChamferMill { .. }))
        .ok_or_else(|| StepError::Execution("missing starter ChamferMill".to_string()))?
        .clone();
    let drill_6 = twist_drill("t_drill_6", 8, 6.0).flute_length(24.0).build();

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

    let mut project = project_with_model(
        world,
        "Prismatic Bracket",
        "bracket.step",
        step.as_bytes(),
        setup,
    );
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
        let tp = cached_toolpath(world, 0, idx, label)?;
        if tp.warnings.iter().any(|w| w.contains("overhanging")) {
            return Err(StepError::Assertion(format!(
                "Normal prismatic {label} emitted false overhang warning: {:?}",
                tp.warnings
            )));
        }
    }
    Ok(())
}
