//! Wave 2 high-ROI in-process kernel workflows covering `chip-cam` reach analysis, vertical-wall
//! selection/chaining, resolved stock conversions & raycasts, boundary previews, avoid axial bands,
//! fixture rapid routing, simultaneous 4-axis helical flowline, deburr edge chains, multi-hole
//! thread-mill 2-opt, overhang-guarded waterline, project patterns/material-presets/machine-swap,
//! tool/machine library sessions, rich Fusion imports, multi-body composition, and BVH/RDP queries.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::atomic::AtomicBool,
};

use chip_cad::{
    BodyId, CadDocument, CadKernel as _, MonstertruckKernel, SurfaceKind, inspect_cad_document,
};
use chip_cam::{
    BoundaryPreviewCache, BoundaryPreviewInput, Contour2DParams, Deburr3DParams, FacingParams,
    FixtureBody, FixturePlatePreset, GeneratedToolpath, GeometrySelectionItem, HeightReference,
    HeightSpec, MirrorPlane, Operation, OperationGenRequest, OperationKind, Parallel3DParams,
    PartPatternSpec, PartSelector, Pocket2DParams, RestMachiningMode, Rotary4AxisPattern,
    Rotary4AxisSimParams, RotaryDriveMode, Setup, SharedAvoidRegion, StockAxis, StockConfig,
    StockModeKind, StrategyParams, ThreadMillParams, Waterline3DParams, WorkOffsetSlot,
    analyze_machinability_reach, extract_selection_features_with_sketches,
    generate_operation_toolpath_with_fixtures, resolve_setup_fixtures_parametric,
    route_toolpath_around_fixtures,
};
use chip_fixtures::{
    build_parametric_plate_step, sample_cam_torture_block_step, sample_machined_plate_step,
    sample_overhang_flange_step,
};
use chip_machines::{
    MachineLibraryCommand, MachineLibrarySession, builtin_carvera_air_machine,
    builtin_carvera_machine, builtin_generic_machine,
};
use chip_math::{DVec3, DisplayUnit, ParamLength};
use chip_project::{
    ModelEntry, ModelRole, ProjectCommand, ProjectDocument, ProjectSession, QueryContext,
    SwapToolChoice, compose_setup_cad_document,
};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{
    ALUMINUM_6061_T6_ID, BRASS_C360_ID, CutterGeometry, CutterKind, ProjectMaterialSelection, Tool,
    ToolId, ToolLibrary, ToolLibraryCommand, ToolLibrarySession, import_fusion_library_bytes,
};

use crate::{
    builders::{
        project::fixed_box_stock,
        tools::{ball_endmill, flat_endmill, twist_drill},
    },
    driver::{
        in_process::InProcessDriver,
        tier3_types::{CamEngineeringObs, CamKernelWorkflowRequest},
    },
    registry::StepError,
    steps::{
        common::sketch_layer_all,
        params::{
            AdvancedCamGeometryCase, BoundaryAvoidRoutingCase, LibraryAndKernelCase,
            ProjectCommandWorkflowCase, ReachAnalysisCase, StockConversionRaycastCase,
        },
    },
};

fn load_step(name: &str, step_text: &str) -> Result<CadDocument, StepError> {
    MonstertruckKernel
        .load_step_bytes(
            name,
            step_text.as_bytes(),
            chip_math::DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load STEP '{name}': {e}")))
}

fn specialty_tool(id: &str, num: u32, kind: CutterKind, dia: f64, stickout: f64) -> Tool {
    let geom = CutterGeometry::default_for_kind(kind, dia);
    Tool {
        id: ToolId(id.to_string()),
        tool_number: num,
        length_offset_number: num,
        diameter_offset_number: num,
        name: format!("Tool {id}"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: chip_tools::SpindleDirection::Cw,
        default_coolant: chip_tools::CoolantMode::Disabled,
        stickout_length_mm: stickout.max(geom.flute_length_mm() + 2.0),
        geometry: geom,
        presets: Vec::new(),
    }
}

fn gen_op(
    doc: &CadDocument,
    sketches: &[SketchLayer],
    resolved: &chip_cam::ResolvedSetup,
    op: &Operation,
    tool: &Tool,
    fixtures: &[chip_cam::ResolvedFixtureSolid],
    shared_avoid: &[SharedAvoidRegion],
) -> Result<GeneratedToolpath, StepError> {
    let cancel = AtomicBool::new(false);
    let req = OperationGenRequest {
        doc,
        sketches,
        setup: resolved,
        op,
        tool,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures,
        shared_avoid_regions: shared_avoid,
        cancel: &cancel,
    };
    generate_operation_toolpath_with_fixtures(&req, fixtures, false, None)
        .map_err(|e| StepError::Execution(format!("generate_operation_toolpath: {e}")))
}

fn ok_obs(passed: bool, detail: String, a: f64, b: f64, ca: usize, cb: usize) -> CamEngineeringObs {
    CamEngineeringObs {
        passed_contract: passed,
        detail,
        metric_a: a,
        metric_b: b,
        count_a: ca,
        count_b: cb,
    }
}

fn run_reach_case(case: ReachAnalysisCase) -> Result<CamEngineeringObs, StepError> {
    let (step, name, is_rotary) = match case {
        ReachAnalysisCase::RotaryShaftReach => (
            build_parametric_plate_step(
                "rotary_reach.step",
                [60.0, 22.0, 22.0],
                0.0,
                &[],
                &[],
                false,
            )
            .map_err(|e| StepError::Execution(e.to_string()))?,
            "rotary_reach.step",
            true,
        ),
        _ => (
            sample_cam_torture_block_step().map_err(|e| StepError::Execution(e.to_string()))?,
            "pocket_reach.step",
            false,
        ),
    };
    let doc = load_step(name, &step)?;
    let mut setup = Setup::new("s_reach", "Reach Setup", WorkOffsetSlot::G54);
    if is_rotary {
        setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
        setup.stock = StockConfig::RelativeCylinder {
            axis: StockAxis::X,
            radial_offset: ParamLength::from_mm(2.0),
            top_offset: ParamLength::from_mm(2.0),
            bottom_offset: ParamLength::from_mm(2.0),
        };
    } else {
        setup.stock = StockConfig::RelativeBox {
            side_pos_x: ParamLength::from_mm(2.0),
            side_neg_x: ParamLength::from_mm(2.0),
            side_pos_y: ParamLength::from_mm(2.0),
            side_neg_y: ParamLength::from_mm(2.0),
            symmetric_xy: true,
            top_offset_z: ParamLength::from_mm(0.5),
            bottom_offset_z: ParamLength::from_mm(0.0),
            sheet_thickness_z: ParamLength::from_mm(20.0),
            round_increment_mm: None,
        };
    }
    let resolved = setup
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve reach setup: {e}")))?;

    let tool = match case {
        ReachAnalysisCase::ShortStickoutDeepPocket => flat_endmill("t_short", 1, 6.0)
            .flute_length(3.0)
            .stickout(5.0)
            .overall_length(40.0)
            .build(),
        ReachAnalysisCase::TightCornerOversizedMill => flat_endmill("t_big", 1, 18.0)
            .flute_length(24.0)
            .stickout(32.0)
            .overall_length(60.0)
            .build(),
        ReachAnalysisCase::LongReachTaperedBall => {
            specialty_tool("t_tball", 1, CutterKind::TaperedBallEndmill, 2.0, 32.0)
        }
        ReachAnalysisCase::TwistDrillHoleFit => twist_drill("t_drill_fit", 1, 5.0)
            .flute_length(24.0)
            .stickout(30.0)
            .build(),
        ReachAnalysisCase::RotaryShaftReach => ball_endmill("t_rot_ball", 1, 4.0)
            .flute_length(16.0)
            .stickout(26.0)
            .build(),
    };

    let rep = analyze_machinability_reach(&doc, &[], &setup, &resolved, &tool);
    let hazards = rep.amber_count + rep.crimson_count;
    let passed = match case {
        ReachAnalysisCase::ShortStickoutDeepPocket => {
            rep.flute_exceeded_count + rep.stickout_exceeded_count > 0
                && rep.max_feature_depth_mm > 0.0
        }
        ReachAnalysisCase::TightCornerOversizedMill => {
            rep.tight_corner_count + rep.narrow_slot_count + hazards > 0
        }
        ReachAnalysisCase::LongReachTaperedBall => {
            rep.tool_effective_reach_mm > 0.0 && rep.max_feature_depth_mm >= 0.0
        }
        ReachAnalysisCase::TwistDrillHoleFit => {
            rep.tool_diameter_mm > 4.5 && rep.max_feature_depth_mm >= 0.0
        }
        ReachAnalysisCase::RotaryShaftReach => rep.tool_diameter_mm > 3.5,
    };
    Ok(ok_obs(
        passed,
        format!(
            "case={case:?} depth={:.2} amber={} crimson={} tight={} flute_ex={} stick_ex={}",
            rep.max_feature_depth_mm,
            rep.amber_count,
            rep.crimson_count,
            rep.tight_corner_count,
            rep.flute_exceeded_count,
            rep.stickout_exceeded_count
        ),
        rep.max_feature_depth_mm,
        rep.tool_effective_reach_mm,
        hazards,
        rep.highlight_faces.len() + rep.highlight_edges.len(),
    ))
}

fn run_advanced_cam_case(case: AdvancedCamGeometryCase) -> Result<CamEngineeringObs, StepError> {
    match case {
        AdvancedCamGeometryCase::VerticalWallPocketChain => {
            let step =
                sample_cam_torture_block_step().map_err(|e| StepError::Execution(e.to_string()))?;
            let doc = load_step("pocket_vw.step", &step)?;
            let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
            setup.stock = fixed_box_stock(120.0, 90.0, 25.0, 0.0);
            let resolved = setup
                .resolve(&doc, DisplayUnit::Millimeter)
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let vertical_sels: Vec<GeometrySelectionItem> = doc
                .faces
                .iter()
                .filter(|f| match f.surface {
                    SurfaceKind::Plane { normal, .. } => normal.z.abs() < 0.2,
                    _ => false,
                })
                .take(8)
                .filter_map(|f| {
                    doc.bind_face(f.id)
                        .map(|binding| GeometrySelectionItem::PlanarFace { binding })
                })
                .collect();
            let extracted =
                extract_selection_features_with_sketches(&doc, &[], &resolved, &vertical_sels)
                    .map_err(|e| StepError::Execution(format!("extract vertical walls: {e}")))?;
            let tool = flat_endmill("t_vw", 1, 4.0).stickout(28.0).build();
            let mut op = Operation::new("op_vw", "Vertical Wall Pocket", OperationKind::Pocket2D);
            op.tool_id = Some(tool.id.clone());
            op.selections = vertical_sels;
            op.strategy = Some(StrategyParams::Pocket2D(Pocket2DParams::default()));
            let tp = gen_op(&doc, &[], &resolved, &op, &tool, &[], &[])?;
            Ok(ok_obs(
                !tp.events.is_empty() && !extracted.features.is_empty(),
                format!(
                    "vw_features={}, events={}",
                    extracted.features.len(),
                    tp.events.len()
                ),
                extracted.features.len() as f64,
                tp.events.len() as f64,
                extracted.features.len(),
                tp.events.len(),
            ))
        }
        AdvancedCamGeometryCase::ContourExactBoundaryClip => {
            let step =
                sample_machined_plate_step().map_err(|e| StepError::Execution(e.to_string()))?;
            let doc = load_step("plate_clip.step", &step)?;
            let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
            setup.stock = fixed_box_stock(120.0, 90.0, 20.0, 0.0);
            let mut sk_avoid = SketchLayer::new("sk_av_clip", "Avoid Clip", "s1");
            sk_avoid.entities.push(SketchEntityEntry {
                id: "av_rect".to_string(),
                name: "Avoid Rect".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::Rectangle {
                    x: ParamLength::from_mm(35.0),
                    y: ParamLength::from_mm(0.0),
                    width: ParamLength::from_mm(20.0),
                    height: ParamLength::from_mm(20.0),
                    corner_radius: ParamLength::from_mm(0.0),
                    rotation_deg: 0.0,
                    anchor: RectAnchorMode::Center,
                },
            });
            sk_avoid.rebuild_regions(None);
            let mut sk_contour = SketchLayer::new("sk_cont", "Outer Contour", "s1");
            sk_contour.entities.push(SketchEntityEntry {
                id: "cont_rect".to_string(),
                name: "Outer Rect".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::Rectangle {
                    x: ParamLength::from_mm(0.0),
                    y: ParamLength::from_mm(0.0),
                    width: ParamLength::from_mm(80.0),
                    height: ParamLength::from_mm(50.0),
                    corner_radius: ParamLength::from_mm(4.0),
                    rotation_deg: 0.0,
                    anchor: RectAnchorMode::Center,
                },
            });
            sk_contour.rebuild_regions(None);
            let sketches = vec![sk_avoid, sk_contour];
            let resolved = setup
                .resolve(&doc, DisplayUnit::Millimeter)
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let tool = flat_endmill("t_clip", 1, 6.0).stickout(24.0).build();
            let mut op = Operation::new("op_clip", "Clipped Contour", OperationKind::Contour2D);
            op.tool_id = Some(tool.id.clone());
            op.selections.push(sketch_layer_all("sk_cont"));
            op.avoid.selections.push(sketch_layer_all("sk_av_clip"));
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -2.0);
            op.strategy = Some(StrategyParams::Contour2D(Contour2DParams::default()));
            let tp = gen_op(&doc, &sketches, &resolved, &op, &tool, &[], &[])?;
            Ok(ok_obs(
                !tp.events.is_empty(),
                format!("clipped contour events={}", tp.events.len()),
                tp.events.len() as f64,
                0.0,
                tp.events.len(),
                1,
            ))
        }
        AdvancedCamGeometryCase::RotarySimHelicalFlowline => {
            let step = build_parametric_plate_step(
                "rot_flowline.step",
                [60.0, 22.0, 22.0],
                0.0,
                &[],
                &[],
                false,
            )
            .map_err(|e| StepError::Execution(e.to_string()))?;
            let doc = load_step("rot_flowline.step", &step)?;
            let mut setup = Setup::new("s1", "Rotary Flowline", WorkOffsetSlot::G54);
            setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
            setup.stock = StockConfig::RelativeCylinder {
                axis: StockAxis::X,
                radial_offset: ParamLength::from_mm(2.0),
                top_offset: ParamLength::from_mm(2.0),
                bottom_offset: ParamLength::from_mm(2.0),
            };
            let resolved = setup
                .resolve(&doc, DisplayUnit::Millimeter)
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let tool = ball_endmill("t_flow", 1, 4.0).stickout(28.0).build();
            let mut op =
                Operation::new("op_flow", "Helical Flowline", OperationKind::Rotary4AxisSim);
            op.tool_id = Some(tool.id.clone());
            op.strategy = Some(StrategyParams::Rotary4AxisSim(Rotary4AxisSimParams {
                pattern: Rotary4AxisPattern::HelicalFlowline,
                stepover: ParamLength::from_mm(2.5),
                ..Rotary4AxisSimParams::default()
            }));
            let tp = gen_op(&doc, &[], &resolved, &op, &tool, &[], &[])?;
            Ok(ok_obs(
                tp.events.len() > 20,
                format!("rotary helical flowline events={}", tp.events.len()),
                tp.events.len() as f64,
                0.0,
                tp.events.len(),
                1,
            ))
        }
        AdvancedCamGeometryCase::DeburrExplicitEdgeChains => {
            let step =
                sample_machined_plate_step().map_err(|e| StepError::Execution(e.to_string()))?;
            let doc = load_step("deburr_edges.step", &step)?;
            let mut setup = Setup::new("s1", "Deburr Edges", WorkOffsetSlot::G54);
            setup.stock = fixed_box_stock(120.0, 90.0, 20.0, 0.0);
            let resolved = setup
                .resolve(&doc, DisplayUnit::Millimeter)
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let tool = specialty_tool("t_db_ch", 1, CutterKind::ChamferMill, 6.0, 24.0);
            let loop_sels: Vec<GeometrySelectionItem> = doc
                .edges
                .iter()
                .take(4)
                .filter_map(|e| {
                    doc.bind_edge(e.id)
                        .map(|binding| GeometrySelectionItem::ClosedLoop {
                            binding,
                            reverse: false,
                            side_flip: false,
                        })
                })
                .collect();
            let mut op = Operation::new("op_db", "Deburr Edges", OperationKind::Deburr3D);
            op.tool_id = Some(tool.id.clone());
            op.selections = loop_sels;
            op.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams {
                chamfer_width: ParamLength::from_mm(0.5),
                ..Deburr3DParams::default()
            }));
            let tp = gen_op(&doc, &[], &resolved, &op, &tool, &[], &[])?;
            Ok(ok_obs(
                !tp.events.is_empty(),
                format!("deburr explicit edge events={}", tp.events.len()),
                tp.events.len() as f64,
                0.0,
                tp.events.len(),
                1,
            ))
        }
        AdvancedCamGeometryCase::MultiHoleThreadMill2Opt => {
            let doc = CadDocument::empty();
            let mut setup = Setup::new("s1", "Thread 2Opt", WorkOffsetSlot::G54);
            setup.stock = fixed_box_stock(80.0, 60.0, 15.0, 0.0);
            let mut sk = SketchLayer::new("sk_tm", "Thread Holes", "s1");
            for (i, (x, y)) in [
                (-28.0, -18.0),
                (26.0, 18.0),
                (-24.0, 16.0),
                (22.0, -16.0),
                (0.0, 0.0),
                (10.0, 8.0),
            ]
            .into_iter()
            .enumerate()
            {
                sk.entities.push(SketchEntityEntry {
                    id: format!("th_{i}"),
                    name: format!("TH {i}"),
                    sub_layer: None,
                    is_construction: false,
                    entity: SketchEntity::new_circle(
                        ParamLength::from_mm(x),
                        ParamLength::from_mm(y),
                        ParamLength::from_mm(10.0),
                    ),
                });
            }
            sk.rebuild_regions(None);
            let sketches = vec![sk];
            let resolved = setup
                .resolve(&doc, DisplayUnit::Millimeter)
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let tool = specialty_tool("t_tm2opt", 1, CutterKind::ThreadMill, 6.0, 28.0);
            let mut op = Operation::new("op_tm2", "6-Hole ThreadMill", OperationKind::ThreadMill);
            op.tool_id = Some(tool.id.clone());
            op.selections.push(sketch_layer_all("sk_tm"));
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -8.0);
            op.strategy = Some(StrategyParams::ThreadMill(ThreadMillParams {
                major_diameter: ParamLength::from_mm(10.0),
                pitch: ParamLength::from_mm(1.5),
                ..ThreadMillParams::default()
            }));
            let tp = gen_op(&doc, &sketches, &resolved, &op, &tool, &[], &[])?;
            Ok(ok_obs(
                tp.events.len() > 30,
                format!("6-hole thread mill events={}", tp.events.len()),
                tp.events.len() as f64,
                6.0,
                tp.events.len(),
                6,
            ))
        }
        AdvancedCamGeometryCase::OverhangGuardedWaterline => {
            let step =
                sample_overhang_flange_step().map_err(|e| StepError::Execution(e.to_string()))?;
            let doc = load_step("t_flange_oh.step", &step)?;
            let mut setup = Setup::new("s1", "Overhang WL", WorkOffsetSlot::G54);
            setup.stock = StockConfig::RelativeBox {
                side_pos_x: ParamLength::from_mm(2.0),
                side_neg_x: ParamLength::from_mm(2.0),
                side_pos_y: ParamLength::from_mm(2.0),
                side_neg_y: ParamLength::from_mm(2.0),
                symmetric_xy: true,
                top_offset_z: ParamLength::from_mm(0.5),
                bottom_offset_z: ParamLength::from_mm(0.0),
                sheet_thickness_z: ParamLength::from_mm(20.0),
                round_increment_mm: None,
            };
            let resolved = setup
                .resolve(&doc, DisplayUnit::Millimeter)
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let tool = ball_endmill("t_oh_wl", 1, 6.0).stickout(30.0).build();
            let mut op = Operation::new("op_oh_wl", "Overhang WL", OperationKind::Waterline3D);
            op.tool_id = Some(tool.id.clone());
            op.passes.multiple_depths = true;
            op.passes.max_stepdown = ParamLength::from_mm(3.0);
            op.strategy = Some(StrategyParams::Waterline3D(Waterline3DParams {
                min_stepdown: ParamLength::from_mm(1.5),
                max_cusp_height: ParamLength::from_mm(0.4),
                ..Waterline3DParams::default()
            }));
            let tp = gen_op(&doc, &[], &resolved, &op, &tool, &[], &[])?;
            Ok(ok_obs(
                !tp.events.is_empty(),
                format!("overhang waterline events={}", tp.events.len()),
                tp.events.len() as f64,
                0.0,
                tp.events.len(),
                1,
            ))
        }
        AdvancedCamGeometryCase::IslandRestStockPocket => {
            let doc = CadDocument::empty();
            let mut setup = Setup::new("s1", "Island Rest", WorkOffsetSlot::G54);
            setup.stock = fixed_box_stock(70.0, 50.0, 12.0, 0.0);
            let mut sk = SketchLayer::new("sk_ir", "Pocket With Island", "s1");
            sk.entities.push(SketchEntityEntry {
                id: "outer".to_string(),
                name: "Outer".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::Rectangle {
                    x: ParamLength::from_mm(0.0),
                    y: ParamLength::from_mm(0.0),
                    width: ParamLength::from_mm(46.0),
                    height: ParamLength::from_mm(34.0),
                    corner_radius: ParamLength::from_mm(4.0),
                    rotation_deg: 0.0,
                    anchor: RectAnchorMode::Center,
                },
            });
            sk.entities.push(SketchEntityEntry {
                id: "island".to_string(),
                name: "Island".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::Rectangle {
                    x: ParamLength::from_mm(0.0),
                    y: ParamLength::from_mm(0.0),
                    width: ParamLength::from_mm(12.0),
                    height: ParamLength::from_mm(12.0),
                    corner_radius: ParamLength::from_mm(1.5),
                    rotation_deg: 0.0,
                    anchor: RectAnchorMode::Center,
                },
            });
            sk.rebuild_regions(None);
            let sketches = vec![sk];
            let resolved = setup
                .resolve(&doc, DisplayUnit::Millimeter)
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let tool = flat_endmill("t_rest_sm", 1, 3.0).stickout(20.0).build();
            let mut op = Operation::new("op_ir", "Island Rest Pocket", OperationKind::Pocket2D);
            op.tool_id = Some(tool.id.clone());
            op.selections.push(sketch_layer_all("sk_ir"));
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -4.0);
            op.passes.rest_machining.mode = RestMachiningMode::FromPreviousTool {
                prev_tool_diameter: ParamLength::from_mm(10.0),
                prev_stock_to_leave: ParamLength::from_mm(0.2),
            };
            op.strategy = Some(StrategyParams::Pocket2D(Pocket2DParams {
                stepover: ParamLength::from_mm(1.2),
                ..Pocket2DParams::default()
            }));
            let tp = gen_op(&doc, &sketches, &resolved, &op, &tool, &[], &[])?;
            Ok(ok_obs(
                !tp.events.is_empty(),
                format!("island rest pocket events={}", tp.events.len()),
                tp.events.len() as f64,
                0.0,
                tp.events.len(),
                1,
            ))
        }
    }
}

fn run_stock_raycast_case(
    case: StockConversionRaycastCase,
) -> Result<CamEngineeringObs, StepError> {
    let step = sample_machined_plate_step().map_err(|e| StepError::Execution(e.to_string()))?;
    let doc = load_step("stock_conv.step", &step)?;

    match case {
        StockConversionRaycastCase::RelBoxToAllModes => {
            let mut setup = Setup::new("s1", "RelBox", WorkOffsetSlot::G54);
            setup.stock = StockConfig::RelativeBox {
                side_pos_x: ParamLength::from_mm(4.0),
                side_neg_x: ParamLength::from_mm(2.0),
                side_pos_y: ParamLength::from_mm(3.0),
                side_neg_y: ParamLength::from_mm(3.0),
                symmetric_xy: false,
                top_offset_z: ParamLength::from_mm(1.5),
                bottom_offset_z: ParamLength::from_mm(1.0),
                sheet_thickness_z: ParamLength::from_mm(15.0),
                round_increment_mm: None,
            };
            let rs = setup
                .resolve(&doc, DisplayUnit::Millimeter)
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let fb = setup
                .stock
                .converted_to_mode(StockModeKind::FixedBox, Some(&rs), None, false);
            let rc = fb.converted_to_mode(
                StockModeKind::RelativeCylinder,
                Some(&rs),
                Some(StockAxis::Z),
                false,
            );
            let fc = rc.converted_to_mode(
                StockModeKind::FixedCylinder,
                Some(&rs),
                Some(StockAxis::X),
                false,
            );
            let back = fc.converted_to_mode(StockModeKind::RelativeBox, Some(&rs), None, false);
            let ok = fb.mode_kind() == StockModeKind::FixedBox
                && rc.mode_kind() == StockModeKind::RelativeCylinder
                && fc.mode_kind() == StockModeKind::FixedCylinder
                && back.mode_kind() == StockModeKind::RelativeBox;
            Ok(ok_obs(
                ok,
                "converted RelBox->FixedBox->RelCyl->FixedCyl->RelBox".into(),
                4.0,
                0.0,
                4,
                0,
            ))
        }
        StockConversionRaycastCase::FixedCylToAllModes => {
            let mut setup = Setup::new("s1", "FixedCyl", WorkOffsetSlot::G54);
            setup.stock = StockConfig::FixedCylinder {
                axis: StockAxis::Y,
                diameter: ParamLength::from_mm(90.0),
                length: ParamLength::from_mm(120.0),
                axial_top_offset: ParamLength::from_mm(2.0),
            };
            let rs = setup
                .resolve(&doc, DisplayUnit::Millimeter)
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let fb = setup.stock.converted_to_mode(
                StockModeKind::FixedBox,
                Some(&rs),
                Some(StockAxis::Y),
                false,
            );
            let rb =
                setup
                    .stock
                    .converted_to_mode(StockModeKind::RelativeBox, Some(&rs), None, false);
            let rc = setup.stock.converted_to_mode(
                StockModeKind::RelativeCylinder,
                Some(&rs),
                Some(StockAxis::Y),
                false,
            );
            let fb_from_rc = rc.converted_to_mode(StockModeKind::FixedBox, Some(&rs), None, false);
            let ok = fb.mode_kind() == StockModeKind::FixedBox
                && rb.mode_kind() == StockModeKind::RelativeBox
                && rc.mode_kind() == StockModeKind::RelativeCylinder
                && fb_from_rc.mode_kind() == StockModeKind::FixedBox;
            Ok(ok_obs(
                ok,
                "converted FixedCyl(Y) to all 4 modes".into(),
                4.0,
                0.0,
                4,
                0,
            ))
        }
        StockConversionRaycastCase::RayIntersectBoxAndCyl => {
            let mut hits = 0usize;
            for stock in [
                fixed_box_stock(60.0, 40.0, 20.0, 0.0),
                StockConfig::FixedCylinder {
                    axis: StockAxis::Z,
                    diameter: ParamLength::from_mm(40.0),
                    length: ParamLength::from_mm(30.0),
                    axial_top_offset: ParamLength::from_mm(0.0),
                },
                StockConfig::FixedCylinder {
                    axis: StockAxis::X,
                    diameter: ParamLength::from_mm(40.0),
                    length: ParamLength::from_mm(60.0),
                    axial_top_offset: ParamLength::from_mm(0.0),
                },
                StockConfig::FixedCylinder {
                    axis: StockAxis::Y,
                    diameter: ParamLength::from_mm(40.0),
                    length: ParamLength::from_mm(60.0),
                    axial_top_offset: ParamLength::from_mm(0.0),
                },
            ] {
                let mut s = Setup::new("s_ray", "Ray", WorkOffsetSlot::G54);
                s.stock = stock;
                let rs = s
                    .resolve(&CadDocument::empty(), DisplayUnit::Millimeter)
                    .map_err(|e| StepError::Execution(e.to_string()))?;
                let c = rs.stock.aabb_wcs().center();
                if rs
                    .stock
                    .ray_intersect_wcs(c + DVec3::new(0.0, 0.0, 80.0), DVec3::NEG_Z)
                    .is_some()
                {
                    hits += 1;
                }
                if rs
                    .stock
                    .ray_intersect_wcs(c + DVec3::new(80.0, 0.0, 0.0), DVec3::NEG_X)
                    .is_some()
                {
                    hits += 1;
                }
                if rs
                    .stock
                    .ray_intersect_wcs(c + DVec3::new(200.0, 200.0, 80.0), DVec3::NEG_Z)
                    .is_none()
                {
                    hits += 1;
                }
            }
            Ok(ok_obs(
                hits == 12,
                format!("box+cyl(X/Y/Z) ray checks passed={hits}/12"),
                hits as f64,
                12.0,
                hits,
                12,
            ))
        }
        StockConversionRaycastCase::RayIntersectTiltedStock => {
            let mut s = Setup::new("s_tilt", "Tilted", WorkOffsetSlot::G54);
            s.stock = fixed_box_stock(60.0, 40.0, 20.0, 0.0);
            s.stock_transform.rotate_deg = [15.0, 10.0, 25.0];
            let rs = s
                .resolve(&CadDocument::empty(), DisplayUnit::Millimeter)
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let c = rs.stock.aabb_wcs().center();
            let hit1 = rs
                .stock
                .ray_intersect_wcs(c + DVec3::new(0.0, 0.0, 90.0), DVec3::NEG_Z);
            let miss1 = rs
                .stock
                .ray_intersect_wcs(c + DVec3::new(500.0, 500.0, 90.0), DVec3::NEG_Z);
            let ok = hit1.is_some() && miss1.is_none();
            Ok(ok_obs(
                ok,
                format!("tilted stock hit={hit1:?} miss={miss1:?}"),
                hit1.map_or(0.0, |(t0, _)| t0),
                0.0,
                usize::from(ok),
                1,
            ))
        }
        StockConversionRaycastCase::RotaryStockRadiusProbe => {
            // Square bar rotary clearing exercises `eval_rotary_stock_radius_mm` & `ray_exit_aabb_distance`
            let step_bar = build_parametric_plate_step(
                "rot_bar.step",
                [60.0, 20.0, 20.0],
                0.0,
                &[],
                &[],
                false,
            )
            .map_err(|e| StepError::Execution(e.to_string()))?;
            let bar_doc = load_step("rot_bar.step", &step_bar)?;
            let mut s = Setup::new("s_rot_r", "Rotary Box", WorkOffsetSlot::G54);
            s.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
            s.stock = fixed_box_stock(80.0, 30.0, 30.0, 0.0);
            let rs = s
                .resolve(&bar_doc, DisplayUnit::Millimeter)
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let tool = ball_endmill("t_rb", 1, 6.0).stickout(28.0).build();
            let mut op = Operation::new("op_rb", "Rotary Square", OperationKind::Rotary2Linear);
            op.tool_id = Some(tool.id.clone());
            let tp = gen_op(&bar_doc, &[], &rs, &op, &tool, &[], &[])?;
            Ok(ok_obs(
                !tp.events.is_empty(),
                format!("rotary square-bar events={}", tp.events.len()),
                tp.events.len() as f64,
                0.0,
                tp.events.len(),
                1,
            ))
        }
    }
}

fn run_boundary_avoid_routing_case(
    case: BoundaryAvoidRoutingCase,
) -> Result<CamEngineeringObs, StepError> {
    let step = sample_machined_plate_step().map_err(|e| StepError::Execution(e.to_string()))?;
    let doc = load_step("bnd_plate.step", &step)?;
    let tool = flat_endmill("t_bnd", 1, 6.0).stickout(28.0).build();
    let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
    setup.stock = fixed_box_stock(120.0, 90.0, 20.0, 0.0);
    setup.fixtures.push(FixtureBody::default_vise("v1", "Vise"));
    let resolved = setup
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(e.to_string()))?;
    let fixtures = resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(e.to_string()))?;

    match case {
        BoundaryAvoidRoutingCase::FacingAndPocketPreview => {
            let mut cache = BoundaryPreviewCache::default();
            let mut op_face = Operation::new("op_f", "Face", OperationKind::Facing);
            op_face.tool_id = Some(tool.id.clone());
            op_face.strategy = Some(StrategyParams::Facing(FacingParams::default()));
            let ov1 = cache.get_or_compute(&BoundaryPreviewInput {
                active: true,
                setup_idx: 0,
                op_idx: 0,
                cad_rev: 1,
                frame_geo_sig: 1,
                display_unit: DisplayUnit::Millimeter,
                doc: Some(&doc),
                sketches: &[],
                resolved_setup: &resolved,
                fixtures_frame: &resolved.frame,
                resolved_fixtures: &fixtures,
                shared_avoid_regions: &[],
                op: &op_face,
                active_tool: Some(&tool),
                extracted: None,
            });
            let mut op_pkt = Operation::new("op_p", "Pocket", OperationKind::Pocket2D);
            op_pkt.tool_id = Some(tool.id.clone());
            op_pkt.strategy = Some(StrategyParams::Pocket2D(Pocket2DParams::default()));
            let ov2 = cache.get_or_compute(&BoundaryPreviewInput {
                active: true,
                setup_idx: 0,
                op_idx: 1,
                cad_rev: 1,
                frame_geo_sig: 2,
                display_unit: DisplayUnit::Millimeter,
                doc: Some(&doc),
                sketches: &[],
                resolved_setup: &resolved,
                fixtures_frame: &resolved.frame,
                resolved_fixtures: &fixtures,
                shared_avoid_regions: &[],
                op: &op_pkt,
                active_tool: Some(&tool),
                extracted: None,
            });
            Ok(ok_obs(
                ov1.is_some() || ov2.is_some(),
                format!("facing_ov={}, pocket_ov={}", ov1.is_some(), ov2.is_some()),
                2.0,
                0.0,
                usize::from(ov1.is_some()) + usize::from(ov2.is_some()),
                2,
            ))
        }
        BoundaryAvoidRoutingCase::SurfaceAndRotaryPreview => {
            let mut cache = BoundaryPreviewCache::default();
            let mut op3 = Operation::new("op_3d", "Parallel 3D", OperationKind::Parallel3D);
            op3.tool_id = Some(tool.id.clone());
            op3.strategy = Some(StrategyParams::Parallel3D(Parallel3DParams::default()));
            let ov3 = cache.get_or_compute(&BoundaryPreviewInput {
                active: true,
                setup_idx: 0,
                op_idx: 0,
                cad_rev: 1,
                frame_geo_sig: 3,
                display_unit: DisplayUnit::Millimeter,
                doc: Some(&doc),
                sketches: &[],
                resolved_setup: &resolved,
                fixtures_frame: &resolved.frame,
                resolved_fixtures: &fixtures,
                shared_avoid_regions: &[],
                op: &op3,
                active_tool: Some(&tool),
                extracted: None,
            });
            let mut rsetup = Setup::new("s_rot", "Rotary", WorkOffsetSlot::G54);
            rsetup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
            rsetup.stock = StockConfig::FixedCylinder {
                axis: StockAxis::X,
                diameter: ParamLength::from_mm(30.0),
                length: ParamLength::from_mm(60.0),
                axial_top_offset: ParamLength::from_mm(0.0),
            };
            let rres = rsetup
                .resolve(&CadDocument::empty(), DisplayUnit::Millimeter)
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let mut op_r = Operation::new("op_rot", "Rotary Sim", OperationKind::Rotary4AxisSim);
            op_r.tool_id = Some(tool.id.clone());
            op_r.strategy = Some(StrategyParams::Rotary4AxisSim(
                Rotary4AxisSimParams::default(),
            ));
            let ov_r = cache.get_or_compute(&BoundaryPreviewInput {
                active: true,
                setup_idx: 0,
                op_idx: 1,
                cad_rev: 1,
                frame_geo_sig: 4,
                display_unit: DisplayUnit::Millimeter,
                doc: None,
                sketches: &[],
                resolved_setup: &rres,
                fixtures_frame: &rres.frame,
                resolved_fixtures: &[],
                shared_avoid_regions: &[],
                op: &op_r,
                active_tool: Some(&tool),
                extracted: None,
            });
            Ok(ok_obs(
                ov3.is_some() && ov_r.is_some(),
                format!("3d_ov={}, rotary_ov={}", ov3.is_some(), ov_r.is_some()),
                2.0,
                0.0,
                usize::from(ov3.is_some()) + usize::from(ov_r.is_some()),
                2,
            ))
        }
        BoundaryAvoidRoutingCase::AvoidRegion2DAndFixtures => {
            let mut sk = SketchLayer::new("sk_av", "Avoid", "s1");
            sk.entities.push(SketchEntityEntry {
                id: "av_r".to_string(),
                name: "Avoid Rect".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::Rectangle {
                    x: ParamLength::from_mm(0.0),
                    y: ParamLength::from_mm(0.0),
                    width: ParamLength::from_mm(20.0),
                    height: ParamLength::from_mm(14.0),
                    corner_radius: ParamLength::from_mm(0.0),
                    rotation_deg: 0.0,
                    anchor: RectAnchorMode::Center,
                },
            });
            sk.rebuild_regions(None);
            let mut shared = SharedAvoidRegion::new("sh_av", "Shared Keep-Out");
            shared.selections.push(sketch_layer_all("sk_av"));
            let mut op = Operation::new("op_av", "Avoid Face", OperationKind::Facing);
            op.tool_id = Some(tool.id.clone());
            op.avoid.shared_region_ids.push("sh_av".to_string());
            op.avoid.fixture_ids.push("v1".to_string());
            op.avoid.radial_clearance = ParamLength::from_mm(1.5);
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -1.5);
            let tp = gen_op(&doc, &[sk], &resolved, &op, &tool, &fixtures, &[shared])?;
            Ok(ok_obs(
                !tp.events.is_empty(),
                format!("avoid face events={}", tp.events.len()),
                tp.events.len() as f64,
                0.0,
                tp.events.len(),
                1,
            ))
        }
        BoundaryAvoidRoutingCase::AvoidAxialBandsRotary => {
            let step_bar = build_parametric_plate_step(
                "rot_av.step",
                [60.0, 20.0, 20.0],
                0.0,
                &[],
                &[],
                false,
            )
            .map_err(|e| StepError::Execution(e.to_string()))?;
            let bar_doc = load_step("rot_av.step", &step_bar)?;
            let mut rsetup = Setup::new("s_rot_av", "Rotary Avoid", WorkOffsetSlot::G54);
            rsetup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
            rsetup.stock = StockConfig::RelativeCylinder {
                axis: StockAxis::X,
                radial_offset: ParamLength::from_mm(2.0),
                top_offset: ParamLength::from_mm(2.0),
                bottom_offset: ParamLength::from_mm(2.0),
            };
            rsetup.fixtures.push(FixtureBody::default_rotary_module(
                "rot_mod",
                "Rotary Chuck",
                chip_cam::RotaryFixturePreset::CarveraAir4thAxis,
            ));
            let rres = rsetup
                .resolve(&bar_doc, DisplayUnit::Millimeter)
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let rfix = resolve_setup_fixtures_parametric(&rsetup, &rres, DisplayUnit::Millimeter)
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let mut op = Operation::new("op_rav", "Rotary Avoid", OperationKind::Rotary4AxisSim);
            op.tool_id = Some(tool.id.clone());
            op.avoid.fixture_ids.push("rot_mod".to_string());
            op.avoid.axial_clearance = ParamLength::from_mm(2.0);
            let mut cache = BoundaryPreviewCache::default();
            let ov = cache.get_or_compute(&BoundaryPreviewInput {
                active: true,
                setup_idx: 0,
                op_idx: 0,
                cad_rev: 1,
                frame_geo_sig: 99,
                display_unit: DisplayUnit::Millimeter,
                doc: Some(&bar_doc),
                sketches: &[],
                resolved_setup: &rres,
                fixtures_frame: &rres.frame,
                resolved_fixtures: &rfix,
                shared_avoid_regions: &[],
                op: &op,
                active_tool: Some(&tool),
                extracted: None,
            });
            Ok(ok_obs(
                ov.is_some(),
                format!("rotary axial avoid preview computed={}", ov.is_some()),
                1.0,
                0.0,
                usize::from(ov.is_some()),
                1,
            ))
        }
        BoundaryAvoidRoutingCase::FixtureRapidLiftRouting => {
            let mut s = Setup::new("s_lift", "Lift Setup", WorkOffsetSlot::G54);
            s.stock = fixed_box_stock(100.0, 80.0, 15.0, 0.0);
            s.auto_avoid_fixtures_on_rapids = true;
            s.fixtures.push(FixtureBody {
                id: "clamp_mid".to_string(),
                name: "Mid Clamp".to_string(),
                enabled: true,
                clearance_margin: ParamLength::from_mm(2.0),
                allowed_overcut: ParamLength::from_mm(0.0),
                color_rgba: None,
                kind: chip_cam::FixtureKind::ToeClamp {
                    anchor_xy: [ParamLength::from_mm(0.0), ParamLength::from_mm(0.0)],
                    z_reference: chip_cam::FixtureZRef::StockTop,
                    z_offset: ParamLength::from_mm(0.0),
                    yaw_deg: 0.0,
                    strap_length: ParamLength::from_mm(24.0),
                    strap_width: ParamLength::from_mm(14.0),
                    strap_height: ParamLength::from_mm(12.0),
                    nose_overhang: ParamLength::from_mm(10.0),
                    stud_diameter: ParamLength::from_mm(6.0),
                    stud_height_above_strap: ParamLength::from_mm(8.0),
                },
            });
            let rs = s
                .resolve(&CadDocument::empty(), DisplayUnit::Millimeter)
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let rfix = resolve_setup_fixtures_parametric(&s, &rs, DisplayUnit::Millimeter)
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let mut b = chip_cam::ToolpathBuilder::new("op_lift");
            b.rapid_to(DVec3::new(-40.0, 0.0, 5.0));
            b.rapid_to(DVec3::new(40.0, 0.0, 5.0));
            let mut tp = b.finish();
            let summary =
                route_toolpath_around_fixtures(&mut tp, &tool, &rs, &rfix, true, Some(120.0));
            Ok(ok_obs(
                summary.rapid_lifts_inserted > 0 && summary.max_lifted_z_wcs > 15.0,
                format!(
                    "lifts={}, max_z={:.2}mm",
                    summary.rapid_lifts_inserted, summary.max_lifted_z_wcs
                ),
                summary.max_lifted_z_wcs,
                0.0,
                summary.rapid_lifts_inserted,
                tp.events.len(),
            ))
        }
    }
}

fn run_project_command_case(
    case: ProjectCommandWorkflowCase,
) -> Result<CamEngineeringObs, StepError> {
    let step =
        build_parametric_plate_step("part_cmd.step", [30.0, 20.0, 10.0], 0.0, &[], &[], false)
            .map_err(|e| StepError::Execution(e.to_string()))?;
    let doc = load_step("part_cmd.step", &step)?;

    match case {
        ProjectCommandWorkflowCase::RectangularAndPolarPatterns => {
            let mut proj = ProjectDocument::new("Patterns Project");
            proj.models.push(ModelEntry {
                id: "m1".to_string(),
                path: "part_cmd.step".to_string(),
                sha256: String::new(),
                role: ModelRole::Part,
                unit_override: None,
                transform: chip_cad::ModelTransform::IDENTITY,
            });
            let mut cad_map = BTreeMap::new();
            cad_map.insert("m1".to_string(), doc.clone());
            let qctx = QueryContext::empty()
                .with_primary_cad(&doc)
                .with_cad_docs(&cad_map);
            let mut sess = ProjectSession::new(proj);
            let _ = sess
                .execute_with_context(
                    ProjectCommand::ApplyPartPattern {
                        setup_idx: 0,
                        specs: vec![
                            PartPatternSpec::Rectangular2D {
                                pattern_id: "pat_grid".to_string(),
                                source: PartSelector::whole_model("m1"),
                                count_x: 2,
                                count_y: 2,
                                spacing_x_mm: 40.0,
                                spacing_y_mm: 30.0,
                                alternating_mirror_x: true,
                            },
                            PartPatternSpec::Polar2D {
                                pattern_id: "pat_polar".to_string(),
                                source: PartSelector::whole_model("m1"),
                                count: 3,
                                center_xy_mm: [0.0, 0.0],
                                radius_mm: 55.0,
                                start_angle_deg: 0.0,
                                sweep_deg: 360.0,
                                rotate_instances: true,
                            },
                        ],
                        undo_label: None,
                    },
                    &qctx,
                )
                .map_err(|e| StepError::Execution(format!("ApplyPartPattern: {e}")))?;
            let inst_count = sess.doc().setups[0].part_placements.len();
            Ok(ok_obs(
                inst_count >= 5,
                format!("rectangular+polar placements={inst_count}"),
                inst_count as f64,
                0.0,
                inst_count,
                2,
            ))
        }
        ProjectCommandWorkflowCase::MirrorPartPattern => {
            let mut proj = ProjectDocument::new("Mirror Pattern");
            proj.models.push(ModelEntry {
                id: "m1".to_string(),
                path: "part_cmd.step".to_string(),
                sha256: String::new(),
                role: ModelRole::Part,
                unit_override: None,
                transform: chip_cad::ModelTransform::IDENTITY,
            });
            let mut cad_map = BTreeMap::new();
            cad_map.insert("m1".to_string(), doc.clone());
            let qctx = QueryContext::empty()
                .with_primary_cad(&doc)
                .with_cad_docs(&cad_map);
            let mut sess = ProjectSession::new(proj);
            let _ = sess
                .execute_with_context(
                    ProjectCommand::ApplyPartPattern {
                        setup_idx: 0,
                        specs: vec![PartPatternSpec::Mirror {
                            pattern_id: "pat_mir".to_string(),
                            source: PartSelector::whole_model("m1"),
                            plane: MirrorPlane::Yz,
                            offset_mm: 25.0,
                            keep_original: true,
                        }],
                        undo_label: None,
                    },
                    &qctx,
                )
                .map_err(|e| StepError::Execution(format!("ApplyPartPattern Mirror: {e}")))?;
            let placements = sess.doc().setups[0].part_placements.len();
            Ok(ok_obs(
                placements >= 2,
                format!("mirror placements={placements}"),
                placements as f64,
                0.0,
                placements,
                1,
            ))
        }
        ProjectCommandWorkflowCase::MaterialPresetsAndToolSwap => {
            let mut proj = ProjectDocument::new("Mat & Swap");
            let t1 = flat_endmill("t_swap_1", 1, 6.0).stickout(24.0).build();
            let t_new = flat_endmill("t_swap_new", 2, 6.0).stickout(24.0).build();
            proj.tools = vec![t1.clone()];
            proj.machine_id = Some(builtin_generic_machine().id);
            proj.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));
            let mut op = Operation::new("op_sw", "Face", OperationKind::Facing);
            op.tool_id = Some(t1.id.clone());
            proj.setups[0].operations.push(op);

            let mut sess = ProjectSession::new(proj);
            let _ = sess
                .execute(ProjectCommand::ApplyMatchingMaterialPresets {
                    workpiece_material: Some(ProjectMaterialSelection::builtin(BRASS_C360_ID)),
                    undo_label: None,
                })
                .map_err(|e| StepError::Execution(format!("ApplyMatchingMaterialPresets: {e}")))?;
            let _ = sess
                .execute(ProjectCommand::MaterializeOperationDerivedPreset {
                    setup_idx: 0,
                    op_idx: 0,
                    tool_fallback: None,
                    max_spindle_rpm: Some(18_000.0),
                })
                .map_err(|e| {
                    StepError::Execution(format!("MaterializeOperationDerivedPreset: {e}"))
                })?;
            let mut choices = BTreeMap::new();
            choices.insert(
                t1.id.clone(),
                SwapToolChoice::ReplaceWith {
                    tool: Box::new(t_new.clone()),
                },
            );
            let target_m = builtin_carvera_air_machine();
            let _ = sess
                .execute(ProjectCommand::SwapProjectMachine {
                    target_machine_id: target_m.id.clone(),
                    target_machine_file: None,
                    target_machine_definition: Some(Box::new(target_m)),
                    sync_setups: true,
                    choices,
                    prune_unused: true,
                    undo_label: None,
                })
                .map_err(|e| StepError::Execution(format!("SwapProjectMachine: {e}")))?;
            let swapped_id = sess.doc().setups[0].operations[0]
                .tool_id
                .as_ref()
                .map(|t| t.0.as_str());
            Ok(ok_obs(
                swapped_id == Some("t_swap_new"),
                format!(
                    "swapped tool_id={swapped_id:?}, machine={:?}",
                    sess.doc().machine_id
                ),
                1.0,
                0.0,
                sess.doc().tools.len(),
                1,
            ))
        }
        ProjectCommandWorkflowCase::FixturePlateWorkflowPlan => {
            let mut proj = ProjectDocument::new("Fixture Plate Plan");
            proj.models.push(ModelEntry {
                id: "m1".to_string(),
                path: "part_cmd.step".to_string(),
                sha256: String::new(),
                role: ModelRole::Part,
                unit_override: None,
                transform: chip_cad::ModelTransform::IDENTITY,
            });
            let mut sess = ProjectSession::new(proj);
            let cfg = chip_project::FixturePlateWorkflowConfig {
                plate_preset: FixturePlatePreset::SmwMetric20mm,
                ..chip_project::FixturePlateWorkflowConfig::default()
            };
            let qctx = QueryContext {
                primary_cad: Some(&doc),
                ..QueryContext::empty()
            };
            let _ = sess
                .execute_with_context(
                    ProjectCommand::ApplyFixturePlateWizard {
                        setup_idx: 0,
                        config: Box::new(cfg),
                    },
                    &qctx,
                )
                .map_err(|e| StepError::Execution(format!("ApplyFixturePlateWizard: {e}")))?;
            let setups = sess.doc().setups.len();
            let has_plate = sess.doc().setups.iter().any(|s| !s.fixtures.is_empty());
            Ok(ok_obs(
                setups >= 2 && has_plate,
                format!("fixture plate workflow setups={setups}, has_plate={has_plate}"),
                setups as f64,
                0.0,
                setups,
                usize::from(has_plate),
            ))
        }
        ProjectCommandWorkflowCase::AssociativeCadReloadRebind => {
            let mut proj = ProjectDocument::new("Reload Rebind");
            proj.models.push(ModelEntry {
                id: "m1".to_string(),
                path: "part_cmd.step".to_string(),
                sha256: String::new(),
                role: ModelRole::Part,
                unit_override: None,
                transform: chip_cad::ModelTransform::IDENTITY,
            });
            let mut op = Operation::new("op_rb", "Face Top", OperationKind::Facing);
            if let Some(f) = doc.faces.first()
                && let Some(binding) = doc.bind_face(f.id)
            {
                op.selections
                    .push(GeometrySelectionItem::PlanarFace { binding });
            }
            proj.setups[0].operations.push(op);
            let step2 = build_parametric_plate_step(
                "part_cmd.step",
                [34.0, 22.0, 10.0],
                0.0,
                &[],
                &[],
                false,
            )
            .map_err(|e| StepError::Execution(e.to_string()))?;
            let doc2 = load_step("part_cmd.step", &step2)?;
            let topo2 = chip_cad::TopologyGraph::build(&doc2);
            let mut sess = ProjectSession::new(proj);
            let qctx = QueryContext::empty()
                .with_primary_cad(&doc2)
                .with_reload_topo(&topo2);
            let outcome = sess
                .execute_with_context(
                    ProjectCommand::ReloadModelCad {
                        model_idx: 0,
                        new_sha256: "reloaded_sha".to_string(),
                        new_stored_path: None,
                        allow_needs_repick: true,
                        undo_label: None,
                    },
                    &qctx,
                )
                .map_err(|e| StepError::Execution(format!("ReloadModelCad: {e}")))?;
            let ok = matches!(
                outcome,
                chip_project::CommandOutcome::ModelCadReloaded { .. }
            );
            Ok(ok_obs(
                ok,
                format!("reload outcome={outcome:?}"),
                1.0,
                0.0,
                usize::from(ok),
                1,
            ))
        }
    }
}

fn run_library_kernel_case(case: LibraryAndKernelCase) -> Result<CamEngineeringObs, StepError> {
    match case {
        LibraryAndKernelCase::ToolLibraryCloneAndPreset => {
            let empty_lib = ToolLibrary {
                schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
                name: "Test Global".to_string(),
                tools: Vec::new(),
            };
            let mut sess = ToolLibrarySession::in_memory(empty_lib, BTreeSet::new());
            let _ = sess
                .execute(ToolLibraryCommand::CloneBuiltinTool {
                    source_tool: Box::new(flat_endmill("starter_flat_6mm", 1, 6.0).build()),
                    new_id: Some(ToolId("cloned_6mm".to_string())),
                    new_name: Some("Cloned 6mm".to_string()),
                    new_tool_number: Some(11),
                })
                .map_err(|e| StepError::Execution(format!("CloneBuiltinTool: {e}")))?;
            let preset = chip_tools::CuttingPreset {
                id: "alu_fast".to_string(),
                name: "Alu Fast".to_string(),
                material: "Aluminum".to_string(),
                material_id: Some(ALUMINUM_6061_T6_ID.to_string()),
                spindle_rpm: 16_000.0,
                surface_speed_m_min: 300.0,
                cutting_feed_mm_min: 1_100.0,
                chipload_mm_tooth: 0.023,
                plunge_feed_mm_min: 300.0,
                ramp_feed_mm_min: 500.0,
                lead_feed_mm_min: 800.0,
                default_stepdown_mm: 1.5,
                default_stepover_mm: 2.0,
                optimal_load_mm: Some(1.0),
                coolant_override: None,
            };
            let _ = sess
                .execute(ToolLibraryCommand::UpsertMaterialPreset {
                    tool_id: ToolId("cloned_6mm".to_string()),
                    preset: Box::new(preset),
                })
                .map_err(|e| StepError::Execution(format!("UpsertMaterialPreset: {e}")))?;
            let count = sess.library().tools.len();
            let presets = sess.library().tools[0].presets.len();
            Ok(ok_obs(
                count == 1 && presets >= 1,
                format!("cloned tools={count}, presets={presets}"),
                count as f64,
                presets as f64,
                count,
                presets,
            ))
        }
        LibraryAndKernelCase::MachineLibraryCloneAndTools => {
            let mut sess = MachineLibrarySession::in_memory(vec![
                builtin_generic_machine(),
                builtin_carvera_machine(),
                builtin_carvera_air_machine(),
            ]);
            let _ = sess
                .execute(MachineLibraryCommand::CloneMachine {
                    source_id: "carvera-air".to_string(),
                    new_id: Some("shop-carvera-custom".to_string()),
                    new_name: Some("Shop Carvera".to_string()),
                })
                .map_err(|e| StepError::Execution(format!("CloneMachine: {e}")))?;
            let _ = sess
                .execute(MachineLibraryCommand::UpdatePreferredTools {
                    machine_id: "shop-carvera-custom".to_string(),
                    tools: vec![flat_endmill("shop_t1", 1, 6.0).build()],
                })
                .map_err(|e| StepError::Execution(format!("UpdatePreferredTools: {e}")))?;
            let builtin_rej = sess
                .execute(MachineLibraryCommand::DeleteUserMachine {
                    id: "carvera-air".to_string(),
                })
                .is_err();
            Ok(ok_obs(
                builtin_rej && sess.machines().len() == 4,
                format!(
                    "builtin_delete_rejected={builtin_rej}, machines={}",
                    sess.machines().len()
                ),
                sess.machines().len() as f64,
                0.0,
                sess.machines().len(),
                1,
            ))
        }
        LibraryAndKernelCase::RichFusionSpecialtyCutters => {
            let payload = br#"{"data":[
              {"type":"bull nose end mill","unit":"inches","description":"1/4 Bull","geometry":{"DC":0.25,"RE":0.03,"LCF":0.75,"OAL":2.5,"SFDM":0.25,"NOF":3},"post-process":{"number":1},"start-values":{"presets":[{"name":"Aluminum","n":14000,"v_f":45,"v_f_plunge":15,"v_f_ramp":20,"stepdown":0.08,"stepover":0.1}]}},
              {"type":"chamfer mill","unit":"millimeters","description":"90 Chamfer","geometry":{"DC":6.0,"TPD":0.5,"TA":45.0,"LCF":5.0,"OAL":50.0,"SFDM":6.0,"NOF":2},"post-process":{"number":2}},
              {"type":"face mill","unit":"millimeters","description":"32mm Face","geometry":{"DC":32.0,"RE":0.4,"LCF":8.0,"OAL":45.0,"SFDM":12.0,"NOF":4},"post-process":{"number":3}},
              {"type":"thread mill","unit":"millimeters","description":"M6 Thread","geometry":{"DC":4.8,"ND":3.2,"NL":14.0,"TP":1.0,"NT":3,"TA":30.0,"LCF":3.0,"OAL":50.0,"SFDM":6.0,"NOF":3},"post-process":{"number":4}},
              {"type":"lollipop mill","unit":"millimeters","description":"6mm Lollipop","geometry":{"DC":6.0,"ND":3.0,"NL":18.0,"LCF":5.0,"OAL":55.0,"SFDM":6.0,"NOF":2},"post-process":{"number":5}},
              {"type":"slot mill","unit":"millimeters","description":"12mm Slot","geometry":{"DC":12.0,"ND":5.0,"NL":18.0,"LCF":3.0,"RE":0.2,"OAL":55.0,"SFDM":6.0,"NOF":4},"post-process":{"number":6}},
              {"type":"dovetail mill","unit":"millimeters","description":"60 Dovetail","geometry":{"DC":12.0,"ND":5.0,"NL":18.0,"TA":30.0,"LCF":4.5,"OAL":55.0,"SFDM":6.0,"NOF":4},"post-process":{"number":7}}
            ]}"#;
            let rep = import_fusion_library_bytes(payload, "Rich Fusion")
                .map_err(|e| StepError::Execution(format!("import_fusion_library_bytes: {e}")))?;
            Ok(ok_obs(
                rep.imported_tool_count >= 7,
                format!(
                    "imported={} presets={} warnings={}",
                    rep.imported_tool_count,
                    rep.imported_preset_count,
                    rep.warnings.len()
                ),
                rep.imported_tool_count as f64,
                rep.imported_preset_count as f64,
                rep.imported_tool_count,
                rep.imported_preset_count,
            ))
        }
        LibraryAndKernelCase::MultibodyTopologySubset => {
            let s1 =
                build_parametric_plate_step("b1.step", [40.0, 30.0, 10.0], 0.0, &[], &[], false)
                    .map_err(|e| StepError::Execution(e.to_string()))?;
            let s2 =
                build_parametric_plate_step("b2.step", [25.0, 20.0, 8.0], 0.0, &[], &[], false)
                    .map_err(|e| StepError::Execution(e.to_string()))?;
            let d1 = load_step("b1.step", &s1)?;
            let d2 = load_step("b2.step", &s2)?;
            let mut proj = ProjectDocument::new("Multibody");
            proj.models.push(ModelEntry {
                id: "m1".to_string(),
                path: "b1.step".to_string(),
                sha256: String::new(),
                role: ModelRole::Part,
                unit_override: None,
                transform: chip_cad::ModelTransform::IDENTITY,
            });
            proj.models.push(ModelEntry {
                id: "m2".to_string(),
                path: "b2.step".to_string(),
                sha256: String::new(),
                role: ModelRole::Part,
                unit_override: None,
                transform: chip_cad::ModelTransform {
                    translate_mm: [60.0, 0.0, 0.0],
                    ..chip_cad::ModelTransform::IDENTITY
                },
            });
            proj.setups[0].target_bodies = vec![BodyId(0)];
            let mut cads = BTreeMap::new();
            cads.insert("m1".to_string(), d1);
            cads.insert("m2".to_string(), d2);
            let composed = compose_setup_cad_document(&proj, 0, &cads)
                .map_err(|e| StepError::Execution(format!("compose_setup_cad_document: {e}")))?;
            let insp = inspect_cad_document(&composed.doc, true, None)
                .map_err(|e| StepError::Execution(format!("inspect composed: {e:?}")))?;
            Ok(ok_obs(
                insp.face_count >= 6 && (insp.size_mm[0] - 40.0).abs() <= 1.0,
                format!("subset faces={}, size={:?}", insp.face_count, insp.size_mm),
                insp.size_mm[0],
                insp.face_count as f64,
                insp.face_count,
                1,
            ))
        }
        LibraryAndKernelCase::ConcaveNotchedStepEarcut => {
            let step = build_parametric_plate_step(
                "concave_multi.step",
                [100.0, 70.0, 12.0],
                6.0,
                &[
                    (18.0, 18.0, 4.0),
                    (50.0, 18.0, 4.0),
                    (82.0, 18.0, 4.0),
                    (18.0, 52.0, 4.0),
                    (50.0, 52.0, 4.0),
                    (82.0, 52.0, 4.0),
                    (34.0, 35.0, 5.0),
                    (66.0, 35.0, 5.0),
                ],
                &[(50.0, 35.0, 9.0, 4.5, 6.0)],
                true,
            )
            .map_err(|e| StepError::Execution(e.to_string()))?;
            let doc = load_step("concave_multi.step", &step)?;
            let insp = inspect_cad_document(&doc, true, None)
                .map_err(|e| StepError::Execution(format!("inspect concave STEP: {e:?}")))?;
            Ok(ok_obs(
                insp.cylindrical_face_count >= 9 && insp.face_count >= 16,
                format!(
                    "faces={}, cyl={}, planar={}",
                    insp.face_count, insp.cylindrical_face_count, insp.planar_face_count
                ),
                insp.face_count as f64,
                insp.cylindrical_face_count as f64,
                insp.face_count,
                insp.cylindrical_face_count,
            ))
        }
    }
}

impl InProcessDriver {
    pub(super) fn tier3_run_cam_kernel_workflow_impl(
        &mut self,
        req: CamKernelWorkflowRequest,
    ) -> Result<CamEngineeringObs, StepError> {
        match req {
            CamKernelWorkflowRequest::Reach(c) => run_reach_case(c),
            CamKernelWorkflowRequest::AdvancedCam(c) => run_advanced_cam_case(c),
            CamKernelWorkflowRequest::StockRaycast(c) => run_stock_raycast_case(c),
            CamKernelWorkflowRequest::BoundaryAvoid(c) => run_boundary_avoid_routing_case(c),
            CamKernelWorkflowRequest::ProjectCommand(c) => run_project_command_case(c),
            CamKernelWorkflowRequest::LibraryKernel(c) => run_library_kernel_case(c),
        }
    }
}
