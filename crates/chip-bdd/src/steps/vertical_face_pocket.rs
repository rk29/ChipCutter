//! Phase 52 (`p52-m5`) BDD steps for open 2D Pocket / 2D Adaptive clearing from a single vertical
//! planar, convex cylindrical, or concave cylindrical face (`open_pocket_vertical_face.feature`).

use chip_cad::{CadKernel, FaceId, MonstertruckKernel, SurfaceKind};
use chip_cam::{
    AdaptiveClearingParams, AxisAnchor, BoxAnchor27, DetectedEntryMode, FixedBoxXyAlign,
    FixedBoxZAlign, GeometrySelectionItem, HeightReference, HeightSpec, Operation, OperationKind,
    PocketBoundaryMode, PocketPassOrder, PocketStrategyKind, Setup, StockConfig, StrategyParams,
    WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DisplayUnit, ParamLength};
use chip_project::{ModelEntry, compute_sha256_hex};
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId,
};

use crate::{
    builders::prismatic_mesh_geometry::{
        build_open_cylindrical_notch_step, build_rounded_end_bar_step,
        build_sloped_chamfer_block_step, build_vertical_step_block_step,
    },
    driver::{
        measurement_queries_types::{
            StockCaliperProbe, StockCaliperReport, stock_ray_report_to_driver_probe,
        },
        mesh_features_vcarve_types::{
            P52ProbeSpec, verify_simulated_stock_probes,
            verify_unsupported_pocket_face_orientation_error,
        },
    },
    registry::{StepError, StepRegistry},
    steps::{
        measurement_toolpath_inspector::query_toolpath_inspection_ok,
        params::{VerticalWallOpKind, VerticalWallStrategy},
    },
    template::StepArgs,
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    reg.given(
        "a vertical-step-block 3D model",
        given_vertical_step_block_model,
    );
    reg.given_template(
        "a 3-axis setup with rectangular-box stock extending {overhang:VarNum} mm past the vertical wall",
        given_setup_stock_extending_overhang,
    );
    reg.given(
        "a 2d-pocket operation with a flat-endmill cutter selecting the single vertical planar face",
        given_pocket_selecting_vertical_planar_face,
    );
    reg.given(
        "a rounded-end-bar 3D model",
        given_rounded_end_bar_step_model,
    );
    reg.given(
        "a 3-axis setup with rectangular-box stock enclosing the bar",
        given_setup_stock_enclosing_bar,
    );
    reg.given_param(
        "a {op:VerticalWallOpKind} operation with a flat-endmill cutter selecting the single convex vertical cylindrical end face",
        given_op_selecting_convex_bar_end_face,
    );
    reg.given_param(
        "the operation uses {strategy:VerticalWallStrategy}",
        given_op_uses_vertical_wall_strategy,
    );
    reg.given(
        "an open-cylindrical-notch 3D model",
        given_open_cylindrical_notch_model,
    );
    reg.given(
        "a 2d-pocket operation with a flat-endmill cutter selecting the single concave vertical cylindrical notch face",
        given_pocket_selecting_concave_notch_face,
    );
    reg.given(
        "a sloped-chamfer-block 3D model",
        given_sloped_chamfer_block_model,
    );
    reg.given(
        "a 2d-pocket operation with a flat-endmill cutter selecting the sloped face",
        given_pocket_selecting_sloped_face,
    );

    // Shared vertical-face open pocket Then assertions (reused by STL synergy scenario too)
    reg.then(
        "the vertical-face open pocket enters from free air outside the stock boundary",
        then_vertical_pocket_enters_from_free_air,
    );
    reg.then_template(
        "simulated stock removes the {overhang:VarNum} mm air-side stock margin down to the vertical wall bottom height",
        then_stock_removes_overhang_margin,
    );
    reg.then(
        "simulated stock removes both rectangular bar-end corners past arc tangency with zero residual corner cusps",
        then_stock_removes_bar_end_corners_zero_cusps,
    );
    reg.then(
        "simulated stock clears the concave cylindrical notch cavity down to its floor height",
        then_stock_clears_concave_notch_cavity,
    );
    reg.then(
        "toolpath generation fails with an unsupported-pocket-face-orientation CAM error",
        then_gen_fails_unsupported_pocket_face_orientation,
    );
}

pub(crate) fn make_p52_flat_endmill(id: &str, tool_number: u32, diameter_mm: f64) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("{diameter_mm:.1}mm Flat Endmill"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: 28.0,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm,
            flute_length_mm: 22.0,
            overall_length_mm: 60.0,
            shank_diameter_mm: diameter_mm,
            flutes: 3,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "p52_al",
            name: "Al",
            material: "Al",
            diameter_mm,
            flutes: 3,
            surface_speed_m_min: 220.0,
            chipload_mm_tooth: 0.04,
            default_stepdown_mm: 6.0,
            default_stepover_mm: diameter_mm * 0.45,
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

fn attach_step_model_to_world(
    world: &mut BddWorld,
    file_name: &str,
    step_text: String,
) -> Result<(), StepError> {
    let bytes = step_text.into_bytes();
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, &bytes, DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load STEP '{file_name}': {e}")))?;
    let sha = compute_sha256_hex(&bytes);
    world.reset_contextual_project();
    let mut project = world.edit_contextual_project();
    project
        .models
        .push(ModelEntry::new("model_p52_1", file_name, &sha));
    drop(project);
    world.set_primary_model_bytes(file_name, bytes);
    world.cad_doc = Some(doc);
    world.cursor.active_model_id = Some("model_p52_1".to_string());
    world.mesh_features_vcarve.vertical_wall_probes.clear();
    world.mesh_features_vcarve.vertical_wall_op_id = None;
    Ok(())
}

pub(crate) fn register_vertical_probes_on_sim_plan(
    world: &mut BddWorld,
    probes: Vec<P52ProbeSpec>,
) {
    world.mesh_features_vcarve.vertical_wall_probes = probes;
}

pub(crate) fn probe_and_verify_p52_stock_probes(
    world: &mut BddWorld,
    probes: &[P52ProbeSpec],
) -> Result<f64, StepError> {
    let setup_idx = world.active_setup_idx;
    let metrics = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| StepError::Assertion(format!("query simulation metrics failed: {e}")))?;

    let mut ray_results = Vec::with_capacity(probes.len());
    for spec in probes {
        let rep = world
            .query_with_driver(|drv, env| {
                drv.probe_simulated_stock(
                    env,
                    setup_idx,
                    StockCaliperProbe::Ray {
                        origin_wcs: [spec.x_wcs, spec.y_wcs, spec.z_start_wcs],
                        dir_wcs: [0.0, 0.0, -1.0],
                    },
                )
            })?
            .map_err(|e| {
                StepError::Assertion(format!("stock caliper ray '{}' failed: {e}", spec.label))
            })?;
        let StockCaliperReport::Ray(ray) = rep else {
            return Err(StepError::Assertion(
                "expected StockCaliperReport::Ray from probe_simulated_stock".into(),
            ));
        };
        ray_results.push(stock_ray_report_to_driver_probe(&ray));
    }

    let mut synthetic_sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?
        .clone_summary();
    synthetic_sim.removed_volume_mm3 = metrics.removed_volume_mm3;
    synthetic_sim.ray_probes = ray_results;
    verify_simulated_stock_probes(&synthetic_sim, probes)?;
    Ok(metrics.removed_volume_mm3)
}

fn given_vertical_step_block_model(world: &mut BddWorld) -> Result<(), StepError> {
    let overhang = world.vars.get_f64("overhang").unwrap_or(10.0);
    let step = build_vertical_step_block_step(overhang)?;
    attach_step_model_to_world(world, "vertical_step_block.step", step)?;
    world.record_observation("vertical_step_overhang_mm", format!("{overhang:.3}"));
    Ok(())
}

fn given_setup_stock_extending_overhang(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let overhang = args.var_num("overhang")?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let total_x = 20.0 + overhang;

    let mut setup = Setup::new("setup_p52_step", "Vertical Step Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Min,
            y: AxisAnchor::Center,
            z: AxisAnchor::Min,
        },
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(total_x),
        depth_y: ParamLength::from_mm(40.0),
        height_z: ParamLength::from_mm(20.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromBottom {
            bottom_allowance: ParamLength::from_mm(0.0),
        },
    };
    let resolved = setup
        .resolve(doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve step setup: {e}")))?;
    let stock_aabb = resolved.stock.aabb_wcs();

    let mut project = world.edit_project_doc()?;
    project.setups = vec![setup];
    drop(project);
    world.set_active_setup(0);
    world.mesh_features_vcarve.vertical_wall_stock_aabb_wcs = Some(stock_aabb);
    Ok(())
}

fn given_pocket_selecting_vertical_planar_face(world: &mut BddWorld) -> Result<(), StepError> {
    let overhang = world.vars.get_f64("overhang").unwrap_or(10.0);
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let wall_fid: FaceId = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.x > 0.99 && (origin_mm.x - 20.0).abs() < 0.05
            )
        })
        .ok_or_else(|| {
            StepError::Execution("vertical-step-block missing +X vertical face at X=20".to_string())
        })?
        .id;
    let binding = doc
        .bind_face(wall_fid)
        .ok_or_else(|| StepError::Execution("bind vertical planar face failed".to_string()))?;

    let tool = make_p52_flat_endmill("p52_vw_em6", 1, 6.0);
    let mut op = Operation::new(
        "op_p52_vw_planar",
        "Vertical Planar Open Pocket",
        OperationKind::Pocket2D,
    );
    op.tool_id = Some(tool.id.clone());
    op.preset_id = Some("p52_al".to_string());
    op.selections
        .push(GeometrySelectionItem::PlanarFace { binding });
    op.heights.top = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(5.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.pass_order = PocketPassOrder::Auto;
        p.finish_wall_pass = true;
    }

    let active_setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    project.ensure_tool_embedded(&tool);
    let setup = project
        .setups
        .get_mut(active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    setup.operations = vec![op];
    drop(project);
    world.cursor.active_op_idx = Some(0);
    world.mesh_features_vcarve.vertical_wall_op_id = Some("op_p52_vw_planar".to_string());
    world.mesh_features_vcarve.vertical_wall_tool_radius_mm = Some(3.0);

    // Probes: air-side margin [20..20+overhang] cleared down to Z=10; upper step [0..20] intact at Z=20.
    let probes = vec![
        P52ProbeSpec {
            label: "air-side near wall".to_string(),
            x_wcs: 20.0 + (overhang * 0.35).max(1.5),
            y_wcs: 0.0,
            z_start_wcs: 25.0,
            expect_cleared_below_z: Some(10.3),
            expect_intact_above_z: Some(9.7),
        },
        P52ProbeSpec {
            label: "air-side far overhang".to_string(),
            x_wcs: 20.0 + (overhang - 1.2).max(2.0),
            y_wcs: 10.0,
            z_start_wcs: 25.0,
            expect_cleared_below_z: Some(10.3),
            expect_intact_above_z: Some(9.7),
        },
        P52ProbeSpec {
            label: "upper step solid intact".to_string(),
            x_wcs: 10.0,
            y_wcs: 0.0,
            z_start_wcs: 25.0,
            expect_cleared_below_z: None,
            expect_intact_above_z: Some(19.75),
        },
    ];
    register_vertical_probes_on_sim_plan(world, probes);
    Ok(())
}

fn given_rounded_end_bar_step_model(world: &mut BddWorld) -> Result<(), StepError> {
    let step = build_rounded_end_bar_step();
    attach_step_model_to_world(world, "rounded_end_bar.step", step)
}

pub(crate) fn given_setup_stock_enclosing_bar(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let sz = doc.aabb_mm.size();

    let mut setup = Setup::new("setup_p52_bar", "Rounded Bar Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Min,
            y: AxisAnchor::Center,
            z: AxisAnchor::Min,
        },
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(sz.x),
        depth_y: ParamLength::from_mm(sz.y),
        height_z: ParamLength::from_mm(sz.z),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromBottom {
            bottom_allowance: ParamLength::from_mm(0.0),
        },
    };
    let resolved = setup
        .resolve(doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve rounded bar setup: {e}")))?;
    let stock_aabb = resolved.stock.aabb_wcs();

    let mut project = world.edit_project_doc()?;
    project.setups = vec![setup];
    drop(project);
    world.set_active_setup(0);
    world.mesh_features_vcarve.vertical_wall_stock_aabb_wcs = Some(stock_aabb);
    Ok(())
}

pub(crate) fn configure_convex_bar_end_pocket_op(
    world: &mut BddWorld,
    use_adaptive: bool,
) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let cyl_fid: FaceId = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    is_internal: false,
                    ..
                }
            )
        })
        .ok_or_else(|| {
            StepError::Execution("rounded-end-bar missing convex cylindrical end face".to_string())
        })?
        .id;
    let binding = doc
        .bind_face(cyl_fid)
        .ok_or_else(|| StepError::Execution("bind convex cylinder face failed".to_string()))?;

    let tool = make_p52_flat_endmill("p52_bar_em6", 1, 6.0);
    let mut op = Operation::new("op_p52_bar_end", "Round Bar End", OperationKind::Pocket2D);
    op.tool_id = Some(tool.id.clone());
    op.preset_id = Some("p52_al".to_string());
    op.selections
        .push(GeometrySelectionItem::PlanarFace { binding });
    op.heights.top = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(6.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.strategy = if use_adaptive {
            PocketStrategyKind::Adaptive(AdaptiveClearingParams {
                optimal_load: ParamLength::from_mm(1.8),
                ..AdaptiveClearingParams::default()
            })
        } else {
            PocketStrategyKind::ContourParallel
        };
        p.pass_order = PocketPassOrder::Auto;
        p.finish_wall_pass = true;
    }

    let active_setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    project.ensure_tool_embedded(&tool);
    let setup = project
        .setups
        .get_mut(active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    setup.operations = vec![op];
    drop(project);
    world.cursor.active_op_idx = Some(0);
    world.mesh_features_vcarve.vertical_wall_op_id = Some("op_p52_bar_end".to_string());
    world.mesh_features_vcarve.vertical_wall_tool_radius_mm = Some(3.0);

    // Bar WCS is X=[0..55], Y=[-15..15], Z=[0..12] with R=15 convex end centered at (40, 0).
    let probes = vec![
        P52ProbeSpec {
            label: "NE corner outside arc".to_string(),
            x_wcs: 53.5,
            y_wcs: 13.5,
            z_start_wcs: 18.0,
            expect_cleared_below_z: Some(0.35),
            expect_intact_above_z: None,
        },
        P52ProbeSpec {
            label: "SE corner outside arc".to_string(),
            x_wcs: 53.5,
            y_wcs: -13.5,
            z_start_wcs: 18.0,
            expect_cleared_below_z: Some(0.35),
            expect_intact_above_z: None,
        },
        P52ProbeSpec {
            label: "North tangency corner cusp zone".to_string(),
            x_wcs: 43.5,
            y_wcs: 14.8,
            z_start_wcs: 18.0,
            expect_cleared_below_z: Some(0.35),
            expect_intact_above_z: None,
        },
        P52ProbeSpec {
            label: "South tangency corner cusp zone".to_string(),
            x_wcs: 43.5,
            y_wcs: -14.8,
            z_start_wcs: 18.0,
            expect_cleared_below_z: Some(0.35),
            expect_intact_above_z: None,
        },
        P52ProbeSpec {
            label: "Bar interior intact".to_string(),
            x_wcs: 40.0,
            y_wcs: 0.0,
            z_start_wcs: 18.0,
            expect_cleared_below_z: None,
            expect_intact_above_z: Some(11.75),
        },
    ];
    register_vertical_probes_on_sim_plan(world, probes);
    Ok(())
}

fn given_op_selecting_convex_bar_end_face(
    world: &mut BddWorld,
    op_kind: VerticalWallOpKind,
) -> Result<(), StepError> {
    configure_convex_bar_end_pocket_op(world, matches!(op_kind, VerticalWallOpKind::Adaptive2D))
}

fn given_op_uses_vertical_wall_strategy(
    world: &mut BddWorld,
    strategy: VerticalWallStrategy,
) -> Result<(), StepError> {
    let active_setup_idx = world.active_setup_idx;
    let op_idx = world.cursor.active_op_idx.unwrap_or(0);
    let mut project = world.edit_project_doc()?;
    let setup = project
        .setups
        .get_mut(active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    let op = setup
        .operations
        .get_mut(op_idx)
        .ok_or_else(|| StepError::MissingState("active operation".to_string()))?;

    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.strategy = match strategy {
            VerticalWallStrategy::Contour => PocketStrategyKind::ContourParallel,
            VerticalWallStrategy::ZigZag => PocketStrategyKind::ZigZag {
                pass_angle_deg: 0.0,
            },
            VerticalWallStrategy::Adaptive => {
                PocketStrategyKind::Adaptive(AdaptiveClearingParams {
                    optimal_load: ParamLength::from_mm(1.8),
                    ..AdaptiveClearingParams::default()
                })
            }
        };
    }
    drop(project);
    world.record_observation("vertical_wall_strategy", format!("{strategy:?}"));
    Ok(())
}

fn given_open_cylindrical_notch_model(world: &mut BddWorld) -> Result<(), StepError> {
    let step = build_open_cylindrical_notch_step();
    attach_step_model_to_world(world, "open_cylindrical_notch.step", step)
}

fn given_pocket_selecting_concave_notch_face(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .clone()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let notch_fid: FaceId = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    is_internal: true,
                    ..
                }
            )
        })
        .ok_or_else(|| {
            StepError::Execution("open-cylindrical-notch missing concave cylindrical face".into())
        })?
        .id;
    let binding = doc
        .bind_face(notch_fid)
        .ok_or_else(|| StepError::Execution("bind concave notch face failed".to_string()))?;

    let tool = make_p52_flat_endmill("p52_notch_em6", 1, 6.0);
    let active_setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    project.ensure_tool_embedded(&tool);

    let setup = project
        .setups
        .get_mut(active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    // Normalize box stock tightly around the notch block so the open notch mouth is flush with stock +X.
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Min,
            y: AxisAnchor::Center,
            z: AxisAnchor::Min,
        },
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(50.0),
        depth_y: ParamLength::from_mm(50.0),
        height_z: ParamLength::from_mm(12.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromBottom {
            bottom_allowance: ParamLength::from_mm(0.0),
        },
    };

    let resolved = setup
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve notch setup: {e}")))?;
    let stock_aabb = resolved.stock.aabb_wcs();

    let mut op = Operation::new(
        "op_p52_notch",
        "Concave Notch Open Pocket",
        OperationKind::Pocket2D,
    );
    op.tool_id = Some(tool.id.clone());
    op.preset_id = Some("p52_al".to_string());
    op.selections
        .push(GeometrySelectionItem::PlanarFace { binding });
    op.heights.top = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(6.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.pass_order = PocketPassOrder::Auto;
        p.finish_wall_pass = true;
    }
    setup.operations = vec![op];
    drop(project);
    world.cursor.active_op_idx = Some(0);
    world.mesh_features_vcarve.vertical_wall_op_id = Some("op_p52_notch".to_string());
    world.mesh_features_vcarve.vertical_wall_stock_aabb_wcs = Some(stock_aabb);
    world.mesh_features_vcarve.vertical_wall_tool_radius_mm = Some(3.0);

    // Notch cavity: disk centered at (50, 0), R = 10, floor at Z = 0; surrounding block at Z = 12.
    let probes = vec![
        P52ProbeSpec {
            label: "notch center cavity".to_string(),
            x_wcs: 46.0,
            y_wcs: 0.0,
            z_start_wcs: 18.0,
            expect_cleared_below_z: Some(0.35),
            expect_intact_above_z: None,
        },
        P52ProbeSpec {
            label: "notch mouth interior".to_string(),
            x_wcs: 48.5,
            y_wcs: 4.5,
            z_start_wcs: 18.0,
            expect_cleared_below_z: Some(0.35),
            expect_intact_above_z: None,
        },
        P52ProbeSpec {
            label: "surrounding block intact".to_string(),
            x_wcs: 25.0,
            y_wcs: 0.0,
            z_start_wcs: 18.0,
            expect_cleared_below_z: None,
            expect_intact_above_z: Some(11.75),
        },
    ];
    register_vertical_probes_on_sim_plan(world, probes);
    Ok(())
}

fn given_sloped_chamfer_block_model(world: &mut BddWorld) -> Result<(), StepError> {
    let step = build_sloped_chamfer_block_step()?;
    attach_step_model_to_world(world, "sloped_chamfer_block.step", step)
}

fn given_pocket_selecting_sloped_face(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let sloped_fid: FaceId = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { normal, .. }
                if normal.z.abs() > 0.4 && normal.z.abs() < 0.85
            )
        })
        .ok_or_else(|| {
            StepError::Execution("sloped-chamfer-block missing 45-degree sloped planar face".into())
        })?
        .id;
    let binding = doc
        .bind_face(sloped_fid)
        .ok_or_else(|| StepError::Execution("bind sloped face failed".to_string()))?;

    let tool = make_p52_flat_endmill("p52_sloped_em6", 1, 6.0);
    let mut op = Operation::new(
        "op_p52_sloped",
        "Sloped Face Pocket",
        OperationKind::Pocket2D,
    );
    op.tool_id = Some(tool.id.clone());
    op.preset_id = Some("p52_al".to_string());
    op.selections
        .push(GeometrySelectionItem::PlanarFace { binding });

    let active_setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    project.ensure_tool_embedded(&tool);
    let setup = project
        .setups
        .get_mut(active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    setup.operations = vec![op];
    drop(project);
    world.cursor.active_op_idx = Some(0);
    Ok(())
}

fn active_vertical_wall_op_idx(world: &BddWorld) -> Result<usize, StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup = project
        .setups
        .get(world.active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    let op_id = world
        .mesh_features_vcarve
        .vertical_wall_op_id
        .as_deref()
        .or_else(|| setup.operations.first().map(|o| o.id.as_str()))
        .ok_or_else(|| StepError::MissingState("vertical_wall_op_id".to_string()))?;
    setup
        .operations
        .iter()
        .position(|o| o.id == op_id)
        .ok_or_else(|| StepError::MissingState(format!("operation '{op_id}'")))
}

fn then_vertical_pocket_enters_from_free_air(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let op_idx = active_vertical_wall_op_idx(world)?;
    let stock_aabb = world
        .mesh_features_vcarve
        .vertical_wall_stock_aabb_wcs
        .ok_or_else(|| StepError::MissingState("vertical_wall_stock_aabb_wcs".to_string()))?;
    let rep = query_toolpath_inspection_ok(world, setup_idx, op_idx, false)?;
    if rep.summary.segment_count == 0
        || rep.summary.cut_move_count + rep.summary.finish_cut_move_count == 0
    {
        return Err(StepError::Assertion(
            "vertical-face open pocket produced zero cutting moves".to_string(),
        ));
    }
    let outside_stock = rep
        .detected_entry_modes
        .contains(&DetectedEntryMode::OpenAir)
        || rep.stock_max_outside_xy_mm > 0.1
        || rep.summary.bounds_min_wcs[0] < stock_aabb.min.x - 0.1
        || rep.summary.bounds_max_wcs[0] > stock_aabb.max.x + 0.1
        || rep.summary.bounds_min_wcs[1] < stock_aabb.min.y - 0.1
        || rep.summary.bounds_max_wcs[1] > stock_aabb.max.y + 0.1;
    if !outside_stock {
        return Err(StepError::Assertion(format!(
            "vertical-face open pocket did not enter from free air outside stock bounds {:?} (modes={:?}, stock_max_outside={:.2})",
            stock_aabb, rep.detected_entry_modes, rep.stock_max_outside_xy_mm
        )));
    }
    Ok(())
}

fn then_stock_removes_overhang_margin(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let overhang = args.var_num("overhang")?;
    let probes = world.mesh_features_vcarve.vertical_wall_probes.clone();
    let removed_vol = probe_and_verify_p52_stock_probes(world, &probes)?;
    // Expected removed margin volume >= 50% of (overhang * 40 * 10) mm^3.
    let min_expected_vol = overhang * 40.0 * 10.0 * 0.5;
    if removed_vol < min_expected_vol {
        return Err(StepError::Assertion(format!(
            "removed volume {removed_vol:.1} mm^3 is below expected overhang margin removal >= {min_expected_vol:.1} mm^3 (overhang={overhang:.2} mm)"
        )));
    }
    Ok(())
}

fn then_stock_removes_bar_end_corners_zero_cusps(world: &mut BddWorld) -> Result<(), StepError> {
    let probes = world.mesh_features_vcarve.vertical_wall_probes.clone();
    let _ = probe_and_verify_p52_stock_probes(world, &probes)?;
    Ok(())
}

fn then_stock_clears_concave_notch_cavity(world: &mut BddWorld) -> Result<(), StepError> {
    let probes = world.mesh_features_vcarve.vertical_wall_probes.clone();
    let _ = probe_and_verify_p52_stock_probes(world, &probes)?;
    Ok(())
}

fn then_gen_fails_unsupported_pocket_face_orientation(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    verify_unsupported_pocket_face_orientation_error(&world.cam_2d.last_gen_errors)
}
