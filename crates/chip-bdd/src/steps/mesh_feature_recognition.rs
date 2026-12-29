//! Phase 52 (`p52-m5`) BDD steps for STL triangle-mesh 2.5D feature extraction, cross-surface
//! inspection, direct 2.5D CAM execution, vertical-face STL synergy, and rotated + patterned
//! STL hole drilling (`mesh_25d_feature_extraction.feature`).

use std::collections::BTreeMap;

use chip_cad::{FaceId, MeshUnitKind, SurfaceKind};
use chip_cam::{
    AxisAnchor, BoxAnchor27, DrillBoreParams, DrillCycleKind, GeometrySelectionItem,
    HeightReference, HeightSpec, Operation, OperationKind, PartPatternSpec, PartSelector,
    PocketBoundaryMode, PocketPassOrder, PocketStrategyKind, Setup, SetupModelTransform,
    SetupPartPlacement, StockConfig, StrategyParams, WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{DisplayUnit, ParamLength};
use chip_project::{
    CommandOutcome, ModelEntry, ProjectCommand, ProjectDocument, compose_setup_cad_document,
    compute_sha256_hex,
};
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId,
};

use crate::{
    builders::prismatic_mesh_geometry::{
        build_prismatic_feature_inspection_stl, build_prismatic_pocket_and_holes_stl,
        build_rounded_end_bar_stl,
    },
    driver::mesh_features_vcarve_types::{
        MeshFeaturesVcarveOutcome, MeshFeaturesVcarveRequest, P52ProbeSpec,
        verify_mesh_summary_closed_outer_silhouette, verify_mesh_summary_external_boss_dia,
    },
    registry::{StepError, StepRegistry},
    steps::{
        measurement_toolpath_inspector::query_toolpath_inspection_ok,
        params::{MeshCamCutter, MeshCamStrategy},
        vertical_face_pocket::{configure_convex_bar_end_pocket_op, make_p52_flat_endmill},
    },
    template::StepArgs,
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    // Prismatic STL import & cross-surface feature summary inspection
    reg.given_template(
        "a prismatic STL triangle mesh file on disk with a top flat plane, a pocket floor, an internal cylindrical hole of diameter {bore_dia:VarNum} mm, and an external cylindrical boss of diameter {boss_dia:VarNum} mm",
        given_prismatic_stl_file_on_disk,
    );
    reg.when(
        "I import the prismatic STL mesh into the project",
        when_import_prismatic_stl_mesh,
    );
    reg.when(
        "I inspect the imported model feature summary",
        when_inspect_imported_model_feature_summary,
    );
    reg.then_template(
        "the model feature summary reports at least {min_planes:usize} planar horizontal faces",
        then_summary_reports_min_horizontal_planes,
    );
    reg.then_template(
        "the model feature summary reports an internal cylindrical hole of diameter {dia:VarNum} mm within 0.05 mm",
        then_summary_reports_internal_hole_dia,
    );
    reg.then_template(
        "the model feature summary reports an external cylindrical boss of diameter {dia:VarNum} mm within 0.05 mm",
        then_summary_reports_external_boss_dia,
    );
    reg.then(
        "the model feature summary reports a closed outer silhouette with selectable edges",
        then_summary_reports_closed_outer_silhouette,
    );

    // Scenario Outline 2: 2.5D CAM directly on imported prismatic STL mesh
    reg.given(
        "an imported prismatic-pocket-and-holes STL triangle mesh model",
        given_imported_prismatic_pocket_and_holes_stl,
    );
    reg.given_template(
        "a {strategy:MeshCamStrategy} operation targeting the detected STL mesh feature with a {cutter:MeshCamCutter} cutter",
        given_stl_mesh_cam_operation,
    );
    reg.then_param(
        "the {strategy:MeshCamStrategy} operation on the STL mesh generates a non-empty cutting toolpath",
        then_stl_op_generates_non_empty_toolpath,
    );
    reg.then(
        "simulated stock matches the targeted STL mesh feature region within geometric tolerance",
        then_simulated_stock_matches_stl_feature,
    );

    // STL rounded-end bar + vertical-face open pocket synergy
    reg.given(
        "an imported rounded-end-bar STL triangle mesh model",
        given_imported_rounded_end_bar_stl,
    );
    reg.given(
        "a 2d-pocket operation with a flat-endmill cutter selecting the detected convex vertical cylindrical end face",
        given_pocket_selecting_detected_stl_convex_end_face,
    );

    // Rotated + patterned STL hole drilling
    reg.given_template(
        "a 3-axis setup with a 90-degree rotated placement and a 2-column rectangular pattern spaced {pitch_x:VarNum} mm along X",
        given_rotated_and_patterned_stl_setup,
    );
    reg.given(
        "a drill-bore operation targeting the detected STL mesh cylindrical holes with a twist-drill cutter",
        given_drill_bore_targeting_stl_holes,
    );
    reg.then_template(
        "the drill-bore toolpath drills matching holes on both patterned STL instances spaced {pitch_x:VarNum} mm apart within 0.05 mm",
        then_patterned_drill_spacing_matches,
    );
}

fn make_face_mill(id: &str, tool_number: u32, diameter_mm: f64) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("{diameter_mm:.1}mm Face Mill"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: 30.0,
        geometry: CutterGeometry::FaceMill {
            cutting_diameter_mm: diameter_mm,
            outside_diameter_mm: diameter_mm + 2.0,
            corner_radius_mm: 0.4,
            flute_length_mm: 10.0,
            overall_length_mm: 45.0,
            shank_diameter_mm: 12.0,
            flutes: 4,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "p52_face_al",
            name: "Al",
            material: "Al",
            diameter_mm,
            flutes: 4,
            surface_speed_m_min: 240.0,
            chipload_mm_tooth: 0.05,
            default_stepdown_mm: 2.0,
            default_stepover_mm: diameter_mm * 0.65,
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

fn make_twist_drill(id: &str, tool_number: u32, diameter_mm: f64) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("{diameter_mm:.1}mm Twist Drill"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm: 32.0,
        geometry: CutterGeometry::TwistDrill {
            diameter_mm,
            flute_length_mm: 28.0,
            overall_length_mm: 65.0,
            shank_diameter_mm: diameter_mm,
            point_angle_deg: 118.0,
            flutes: 2,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "p52_drill_al",
            name: "Al",
            material: "Al",
            diameter_mm,
            flutes: 2,
            surface_speed_m_min: 90.0,
            chipload_mm_tooth: 0.06,
            default_stepdown_mm: diameter_mm * 0.75,
            default_stepover_mm: diameter_mm,
            coolant_override: Some(CoolantMode::Flood),
        })],
    }
}

fn given_prismatic_stl_file_on_disk(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let bore_dia = args.var_num("bore_dia")?;
    let boss_dia = args.var_num("boss_dia")?;
    let stl_bytes = build_prismatic_feature_inspection_stl(bore_dia, boss_dia);
    world.reset_contextual_project();
    world.mesh_features_vcarve.pending_stl_file =
        Some(("p52_prismatic_inspect.stl".to_string(), stl_bytes));
    world.mesh_features_vcarve.mesh_feature_summary = None;
    world.record_observation("stl_bore_dia_mm", format!("{bore_dia:.3}"));
    world.record_observation("stl_boss_dia_mm", format!("{boss_dia:.3}"));
    Ok(())
}

fn when_import_prismatic_stl_mesh(world: &mut BddWorld) -> Result<(), StepError> {
    let (file_name, stl_bytes) = world
        .mesh_features_vcarve
        .pending_stl_file
        .clone()
        .ok_or_else(|| StepError::MissingState("pending_stl_file".to_string()))?;
    let mut project = world
        .take_project_doc()
        .unwrap_or_else(|| ProjectDocument::new("P52 STL Import"));
    let outcome = world.driver.mesh_features_vcarve_execute(
        &mut project,
        &world.model_files,
        MeshFeaturesVcarveRequest::ImportPrismaticStl {
            file_name: file_name.clone(),
            stl_bytes: stl_bytes.clone(),
        },
    )?;
    world.mark_driver_exercised();
    let MeshFeaturesVcarveOutcome::PrismaticStlImported { cad_doc } = outcome else {
        return Err(StepError::Execution(
            "mesh_features_vcarve_execute(ImportPrismaticStl) returned unexpected outcome"
                .to_string(),
        ));
    };
    world.install_project(project);
    world.cad_doc = Some(*cad_doc);
    world.set_primary_model_bytes(file_name, stl_bytes);
    Ok(())
}

fn when_inspect_imported_model_feature_summary(world: &mut BddWorld) -> Result<(), StepError> {
    let (file_name, stl_bytes) = world
        .mesh_features_vcarve
        .pending_stl_file
        .clone()
        .or_else(|| world.primary_model_bytes.clone())
        .ok_or_else(|| StepError::MissingState("imported STL file bytes".to_string()))?;
    let mut project = world
        .take_project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let outcome = world.driver.mesh_features_vcarve_execute(
        &mut project,
        &world.model_files,
        MeshFeaturesVcarveRequest::InspectImportedMeshSummary {
            file_name,
            stl_bytes,
        },
    )?;
    world.mark_driver_exercised();
    world.install_project(project);
    let MeshFeaturesVcarveOutcome::MeshFeatureSummary(summary) = outcome else {
        return Err(StepError::Execution(
            "mesh_features_vcarve_execute(InspectImportedMeshSummary) returned unexpected outcome"
                .to_string(),
        ));
    };
    world.record_observation(
        "mesh_horiz_planes",
        format!("{}", summary.horizontal_planar_faces),
    );
    world.record_observation(
        "mesh_internal_holes_mm",
        format!("{:?}", summary.internal_hole_diameters_mm),
    );
    world.record_observation(
        "mesh_external_bosses_mm",
        format!("{:?}", summary.external_boss_diameters_mm),
    );
    world.mesh_features_vcarve.mesh_feature_summary = Some(summary);
    Ok(())
}

fn query_mesh_cad_inspection(
    world: &mut BddWorld,
) -> Result<crate::driver::measurement_queries_types::CadModelInspectionReport, StepError> {
    world
        .query_with_driver(|drv, env| drv.query_cad_inspection(env, None, true, None))?
        .map_err(|e| StepError::Assertion(format!("STL query_cad_inspection failed: {e}")))
}

fn then_summary_reports_min_horizontal_planes(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let min_planes: usize = args.usize("min_planes")?;
    let rep = query_mesh_cad_inspection(world)?;
    let horiz_planes = rep.faces_topology.as_ref().map_or(0, |faces| {
        faces
            .iter()
            .filter(|f| f.surface_kind == "plane" && f.normal_or_axis[2].abs() >= 0.99)
            .count()
    });
    if horiz_planes < min_planes {
        return Err(StepError::Assertion(format!(
            "expected at least {min_planes} horizontal planar faces in STL inspection report, got {horiz_planes} (total planar={})",
            rep.planar_face_count
        )));
    }
    Ok(())
}

fn then_summary_reports_internal_hole_dia(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let dia = args.var_num("dia")?;
    let rep = query_mesh_cad_inspection(world)?;
    let matched = rep
        .logical_coaxial_holes
        .iter()
        .any(|h| (h.diameter_mm - dia).abs() <= 0.05);
    if !matched {
        let diams: Vec<f64> = rep
            .logical_coaxial_holes
            .iter()
            .map(|h| h.diameter_mm)
            .collect();
        return Err(StepError::Assertion(format!(
            "expected internal cylindrical hole diameter {dia:.3} mm +/- 0.05 mm, got {diams:?}"
        )));
    }
    Ok(())
}

fn then_summary_reports_external_boss_dia(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let dia = args.var_num("dia")?;
    let rep = query_mesh_cad_inspection(world)?;
    if rep.external_cylindrical_face_count == 0 {
        return Err(StepError::Assertion(
            "expected at least one external cylindrical boss face in STL inspection report".into(),
        ));
    }
    let summary = world
        .mesh_features_vcarve
        .mesh_feature_summary
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mesh_feature_summary".to_string()))?;
    verify_mesh_summary_external_boss_dia(summary, dia, 0.05)
}

fn then_summary_reports_closed_outer_silhouette(world: &mut BddWorld) -> Result<(), StepError> {
    let rep = query_mesh_cad_inspection(world)?;
    if rep.edge_count == 0 || rep.face_count == 0 {
        return Err(StepError::Assertion(format!(
            "expected closed outer silhouette with selectable edges, got face_count={}, edge_count={}",
            rep.face_count, rep.edge_count
        )));
    }
    let summary = world
        .mesh_features_vcarve
        .mesh_feature_summary
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mesh_feature_summary".to_string()))?;
    verify_mesh_summary_closed_outer_silhouette(summary)
}

fn attach_imported_stl_model(
    world: &mut BddWorld,
    file_name: &str,
    stl_bytes: Vec<u8>,
) -> Result<(), StepError> {
    let doc = world
        .driver
        .import_mesh(file_name, &stl_bytes, Some(MeshUnitKind::Millimeter))?
        .map_err(|e| StepError::Execution(format!("import STL '{file_name}': {e}")))?;
    world.mark_driver_exercised();

    let sha = compute_sha256_hex(&stl_bytes);
    world.reset_contextual_project();
    let mut project = world.edit_contextual_project();
    let mut entry = ModelEntry::new("model_1", file_name, &sha);
    entry.unit_override = Some(MeshUnitKind::Millimeter);
    project.models.push(entry);

    drop(project);
    world.set_primary_model_bytes(file_name, stl_bytes);
    world.cad_doc = Some(doc);
    world.cursor.active_model_id = Some("model_1".to_string());
    world.mesh_features_vcarve.mesh_cam_probes.clear();
    world.mesh_features_vcarve.vertical_wall_probes.clear();
    Ok(())
}

fn given_imported_prismatic_pocket_and_holes_stl(world: &mut BddWorld) -> Result<(), StepError> {
    let stl = build_prismatic_pocket_and_holes_stl();
    attach_imported_stl_model(world, "prismatic_pocket_and_holes.stl", stl)
}

fn given_imported_rounded_end_bar_stl(world: &mut BddWorld) -> Result<(), StepError> {
    let stl = build_rounded_end_bar_stl();
    attach_imported_stl_model(world, "rounded_end_bar.stl", stl)
}

fn given_stl_mesh_cam_operation(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let strategy: MeshCamStrategy = args.param("strategy")?;
    let cutter: MeshCamCutter = args.param("cutter")?;
    let doc = world
        .cad_doc
        .clone()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;

    let tool = match cutter {
        MeshCamCutter::FaceMill => make_face_mill("p52_stl_fm25", 1, 25.0),
        MeshCamCutter::FlatEndmill => make_p52_flat_endmill("p52_stl_em6", 1, 6.0),
        MeshCamCutter::TwistDrill => make_twist_drill("p52_stl_dr8", 1, 8.0),
    };

    let active_setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    project.ensure_tool_embedded(&tool);

    let setup = project
        .setups
        .get_mut(active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Min,
            y: AxisAnchor::Min,
            z: AxisAnchor::Min,
        },
    };
    let (xy_margin, top_margin) = match strategy {
        MeshCamStrategy::Facing => (1.0, 1.5),
        MeshCamStrategy::Contour2D => (5.0, 0.0),
        MeshCamStrategy::Pocket2D | MeshCamStrategy::DrillBore => (1.0, 0.0),
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(xy_margin),
        side_neg_x: ParamLength::from_mm(xy_margin),
        side_pos_y: ParamLength::from_mm(xy_margin),
        side_neg_y: ParamLength::from_mm(xy_margin),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(top_margin),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(16.0),
        round_increment_mm: None,
    };

    let op_id = format!(
        "op_p52_stl_{}",
        strategy.operation_kind().label().replace(' ', "_")
    );
    let mut op = Operation::new(&op_id, "STL 2.5D Op", strategy.operation_kind());
    op.tool_id = Some(tool.id.clone());
    op.preset_id = tool.presets.first().map(|p| p.id.clone());

    let probes: Vec<P52ProbeSpec> = match strategy {
        MeshCamStrategy::Facing => {
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
            op.passes.multiple_depths = false;
            vec![
                P52ProbeSpec {
                    label: "faced top deck center".to_string(),
                    x_wcs: 30.0,
                    y_wcs: 18.0,
                    z_start_wcs: 22.0,
                    expect_cleared_below_z: Some(16.25),
                    expect_intact_above_z: Some(15.75),
                },
                P52ProbeSpec {
                    label: "faced top deck corner".to_string(),
                    x_wcs: 55.0,
                    y_wcs: 32.0,
                    z_start_wcs: 22.0,
                    expect_cleared_below_z: Some(16.25),
                    expect_intact_above_z: Some(15.75),
                },
            ]
        }
        MeshCamStrategy::Pocket2D => {
            let floor_fid: FaceId = doc
                .faces
                .iter()
                .find(|f| {
                    matches!(
                        f.surface,
                        SurfaceKind::Plane { origin_mm, normal }
                        if normal.z > 0.99 && (origin_mm.z - 10.0).abs() < 0.1
                    )
                })
                .ok_or_else(|| {
                    StepError::Execution(
                        "STL missing Z=10 horizontal pocket floor face".to_string(),
                    )
                })?
                .id;
            let binding = doc
                .bind_face(floor_fid)
                .ok_or_else(|| StepError::Execution("bind STL pocket floor failed".to_string()))?;
            op.selections
                .push(GeometrySelectionItem::PlanarFace { binding });
            op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
            op.passes.multiple_depths = true;
            op.passes.max_stepdown = ParamLength::from_mm(3.5);
            op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
            op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
            if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
                p.boundary_mode = PocketBoundaryMode::SelectedPockets;
                p.strategy = PocketStrategyKind::ContourParallel;
                p.pass_order = PocketPassOrder::Auto;
                p.finish_wall_pass = true;
            }
            vec![
                P52ProbeSpec {
                    label: "pocket interior floor".to_string(),
                    x_wcs: 16.0,
                    y_wcs: 18.0,
                    z_start_wcs: 22.0,
                    expect_cleared_below_z: Some(10.25),
                    expect_intact_above_z: Some(9.75),
                },
                P52ProbeSpec {
                    label: "deck outside pocket intact".to_string(),
                    x_wcs: 46.0,
                    y_wcs: 18.0,
                    z_start_wcs: 22.0,
                    expect_cleared_below_z: None,
                    expect_intact_above_z: Some(15.75),
                },
            ]
        }
        MeshCamStrategy::Contour2D => {
            op.selections
                .push(GeometrySelectionItem::PartOuterSilhouettes {
                    part_keys: Vec::new(),
                });
            op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
            op.passes.multiple_depths = true;
            op.passes.max_stepdown = ParamLength::from_mm(6.0);
            op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
            op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
            vec![
                P52ProbeSpec {
                    label: "outer silhouette kerf cleared (+X)".to_string(),
                    x_wcs: 62.5,
                    y_wcs: 18.0,
                    z_start_wcs: 22.0,
                    expect_cleared_below_z: Some(0.35),
                    expect_intact_above_z: None,
                },
                P52ProbeSpec {
                    label: "outer silhouette kerf cleared (-Y)".to_string(),
                    x_wcs: 30.0,
                    y_wcs: -2.5,
                    z_start_wcs: 22.0,
                    expect_cleared_below_z: Some(0.35),
                    expect_intact_above_z: None,
                },
                P52ProbeSpec {
                    label: "part deck intact".to_string(),
                    x_wcs: 30.0,
                    y_wcs: 18.0,
                    z_start_wcs: 22.0,
                    expect_cleared_below_z: None,
                    expect_intact_above_z: Some(15.75),
                },
            ]
        }
        MeshCamStrategy::DrillBore => {
            let hole_fid: FaceId = doc
                .faces
                .iter()
                .find(|f| {
                    matches!(
                        f.surface,
                        SurfaceKind::Cylinder {
                            is_internal: true,
                            radius_mm,
                            ..
                        } if (radius_mm * 2.0 - 8.0).abs() < 0.08
                    )
                })
                .ok_or_else(|| {
                    StepError::Execution("STL missing D=8.0 mm internal cylindrical hole".into())
                })?
                .id;
            let binding = doc
                .bind_face(hole_fid)
                .ok_or_else(|| StepError::Execution("bind STL hole face failed".to_string()))?;
            op.selections
                .push(GeometrySelectionItem::CylindricalHole { binding });
            op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
            op.strategy = Some(StrategyParams::DrillBore(DrillBoreParams {
                cycle_kind: DrillCycleKind::DeepPeck,
                ..DrillBoreParams::default()
            }));
            vec![
                P52ProbeSpec {
                    label: "drilled D8 hole center cleared".to_string(),
                    x_wcs: 46.0,
                    y_wcs: 9.0,
                    z_start_wcs: 22.0,
                    expect_cleared_below_z: Some(1.0),
                    expect_intact_above_z: None,
                },
                P52ProbeSpec {
                    label: "adjacent deck intact".to_string(),
                    x_wcs: 36.0,
                    y_wcs: 9.0,
                    z_start_wcs: 22.0,
                    expect_cleared_below_z: None,
                    expect_intact_above_z: Some(15.75),
                },
            ]
        }
    };

    setup.operations = vec![op];
    drop(project);
    world.cursor.active_op_idx = Some(0);
    world.mesh_features_vcarve.mesh_cam_strategy = Some(strategy);
    world.mesh_features_vcarve.mesh_cam_op_id = Some(op_id);
    world.mesh_features_vcarve.mesh_cam_probes = probes;
    Ok(())
}

fn then_stl_op_generates_non_empty_toolpath(
    world: &mut BddWorld,
    strategy: MeshCamStrategy,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let op_idx = {
        let project = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup = project
            .setups
            .get(setup_idx)
            .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
        let op_id = world
            .mesh_features_vcarve
            .mesh_cam_op_id
            .as_deref()
            .or_else(|| setup.operations.first().map(|o| o.id.as_str()))
            .ok_or_else(|| StepError::MissingState("mesh_cam_op_id".to_string()))?;
        setup
            .operations
            .iter()
            .position(|o| o.id == op_id)
            .ok_or_else(|| StepError::MissingState(format!("operation '{op_id}'")))?
    };
    let summary = world
        .query_with_driver(|drv, env| drv.query_toolpath_summary(env, setup_idx, Some(op_idx)))?
        .map_err(|e| StepError::Assertion(format!("query STL toolpath summary failed: {e}")))?;
    let op_sum = summary.operations.first().ok_or_else(|| {
        StepError::Assertion("toolpath summary returned 0 operations".to_string())
    })?;
    let non_rapid = op_sum.segment_count.saturating_sub(op_sum.rapid_move_count);
    if non_rapid == 0 || op_sum.cutting_distance_mm <= 1e-3 {
        return Err(StepError::Assertion(format!(
            "expected non-empty cutting toolpath for STL {strategy:?} operation, got {non_rapid} non-rapid segs ({:.4} mm)",
            op_sum.cutting_distance_mm
        )));
    }
    Ok(())
}

fn then_simulated_stock_matches_stl_feature(world: &mut BddWorld) -> Result<(), StepError> {
    let probes = world.mesh_features_vcarve.mesh_cam_probes.clone();
    let _ = crate::steps::vertical_face_pocket::probe_and_verify_p52_stock_probes(world, &probes)?;
    Ok(())
}

fn given_pocket_selecting_detected_stl_convex_end_face(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    configure_convex_bar_end_pocket_op(world, true)
}

fn given_rotated_and_patterned_stl_setup(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let pitch_x = args.var_num("pitch_x")?;
    let doc = world
        .cad_doc
        .clone()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;

    let mut setup = Setup::new(
        "setup_p52_pat",
        "Rotated Pattern STL Setup",
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Min,
            y: AxisAnchor::Min,
            z: AxisAnchor::Min,
        },
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(2.0),
        side_neg_x: ParamLength::from_mm(2.0),
        side_pos_y: ParamLength::from_mm(2.0),
        side_neg_y: ParamLength::from_mm(2.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(16.0),
        round_increment_mm: None,
    };

    let mut base_placement = SetupPartPlacement::new("model_1");
    base_placement.transform =
        SetupModelTransform::with_euler_deg([0.0, 0.0, 90.0], [0.0, 0.0, 0.0]);
    setup.part_placements = vec![base_placement];

    {
        let mut project = world.edit_project_doc()?;
        project.setups = vec![setup];
    }

    let mut part_cads = BTreeMap::new();
    part_cads.insert("model_1".to_string(), doc);

    let outcome = world.execute_project_command_with_context(ProjectCommand::ApplyPartPattern {
        setup_idx: 0,
        specs: vec![PartPatternSpec::Rectangular2D {
            pattern_id: "pat_p52_1".to_string(),
            source: PartSelector::whole_model("model_1"),
            count_x: 2,
            count_y: 1,
            spacing_x_mm: pitch_x,
            spacing_y_mm: 0.0,
            alternating_mirror_x: false,
        }],
        undo_label: None,
    })?;
    let pat_rep = match outcome {
        CommandOutcome::PartPatternApplied { mut reports, .. } => reports.remove(0),
        other => {
            return Err(StepError::Execution(format!(
                "unexpected ApplyPartPattern outcome: {other:?}"
            )));
        }
    };
    if pat_rep.derived_count != 1 {
        return Err(StepError::Execution(format!(
            "expected 1 derived STL pattern instance, got {}",
            pat_rep.derived_count
        )));
    }

    let project_ref = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let composed = compose_setup_cad_document(project_ref, 0, &part_cads)
        .map_err(|e| StepError::Execution(format!("compose patterned STL setup: {e}")))?;
    world.cad_doc = Some(composed.doc);
    world.set_active_setup(0);
    world.mesh_features_vcarve.patterned_pitch_x_mm = Some(pitch_x);
    world.record_observation("stl_pattern_pitch_x_mm", format!("{pitch_x:.3}"));
    Ok(())
}

fn given_drill_bore_targeting_stl_holes(world: &mut BddWorld) -> Result<(), StepError> {
    let part_cads = crate::driver::load_part_cads_from_files(
        world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?,
        &world.model_files,
    )?;
    let source_doc = part_cads
        .get("model_1")
        .ok_or_else(|| StepError::MissingState("source STL model_1".to_string()))?;

    let hole6_fid: FaceId = source_doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    is_internal: true,
                    radius_mm,
                    ..
                } if (radius_mm * 2.0 - 6.0).abs() < 0.08
            )
        })
        .ok_or_else(|| {
            StepError::Execution("source STL missing D=6.0 mm blind cylindrical hole".to_string())
        })?
        .id;
    let binding = source_doc
        .bind_face_for_model(Some("model_1"), hole6_fid)
        .ok_or_else(|| StepError::Execution("bind model-local STL hole failed".to_string()))?;

    let drill = make_twist_drill("p52_pat_dr6", 1, 6.0);
    let mut op = Operation::new(
        "op_p52_pat_drill",
        "Drill Patterned STL Holes",
        OperationKind::DrillBore,
    );
    op.tool_id = Some(drill.id.clone());
    op.preset_id = Some("p52_drill_al".to_string());
    op.selections
        .push(GeometrySelectionItem::CylindricalHole { binding });
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);

    let active_setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    project.ensure_tool_embedded(&drill);
    let setup = project
        .setups
        .get_mut(active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    setup.operations = vec![op];
    drop(project);
    world.cursor.active_op_idx = Some(0);
    world.mesh_features_vcarve.patterned_drill_op_id = Some("op_p52_pat_drill".to_string());
    Ok(())
}

fn then_patterned_drill_spacing_matches(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let pitch_x = args.var_num("pitch_x")?;
    let setup_idx = world.active_setup_idx;
    let op_idx = {
        let project = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup = project
            .setups
            .get(setup_idx)
            .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
        let op_id = world
            .mesh_features_vcarve
            .patterned_drill_op_id
            .as_deref()
            .or_else(|| setup.operations.first().map(|o| o.id.as_str()))
            .ok_or_else(|| StepError::MissingState("patterned_drill_op_id".to_string()))?;
        setup
            .operations
            .iter()
            .position(|o| o.id == op_id)
            .ok_or_else(|| StepError::MissingState(format!("operation '{op_id}'")))?
    };
    let rep = query_toolpath_inspection_ok(world, setup_idx, op_idx, false)?;
    if rep.summary.drill_cycle_count < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 patterned drill cycles, got {}",
            rep.summary.drill_cycle_count
        )));
    }
    let span_x = rep.summary.bounds_max_wcs[0] - rep.summary.bounds_min_wcs[0];
    if (span_x - pitch_x).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "patterned drill hole X spacing {span_x:.3} mm != expected pitch_x={pitch_x:.3} mm (tol=0.05 mm)"
        )));
    }
    world.record_observation("patterned_drill.span_x_mm", format!("{span_x:.3}"));
    Ok(())
}
