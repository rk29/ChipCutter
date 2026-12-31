//! Wave 2 CLI driver implementations for specialty cutter `tools edit`, `setup set-wcs`,
//! `sketch move-entity`, `setup workholding`, and rich `op edit` flags.

use chip_cam::{
    FixtureBody, FixtureGridPattern, FixtureKind, FixturePlatePin, FixturePlatePreset, FixtureZRef,
    GridCoord, Operation, OperationKind,
};
use chip_fixtures::sample_machined_plate_step;
use chip_math::{DisplayUnit, ParamLength};
use chip_project::{ModelEntry, ModelRole, ProjectDocument};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{CutterGeometry, CutterKind, Tool, ToolId};

use crate::{
    builders::tools::flat_endmill,
    driver::{
        TempWorkspacePool,
        cli::{CliDriver, cli_error_text, run_cli},
        tier3_types::{CamEngineeringObs, SurfaceEditRequest},
    },
    registry::StepError,
    steps::params::{
        SurfaceCutterEditKind, SurfaceUndercutCutterEditKind, SurfaceWcsOrSketchEditMode,
        SurfaceWorkholdingOrOpAction,
    },
};

fn build_tool_for_kind(id: &str, kind: CutterKind, dia: f64) -> Tool {
    let geom = CutterGeometry::default_for_kind(kind, dia);
    Tool {
        id: ToolId(id.to_string()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: format!("Edit {id}"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: chip_tools::SpindleDirection::Cw,
        default_coolant: chip_tools::CoolantMode::Disabled,
        stickout_length_mm: geom.default_stickout_length_mm().max(30.0),
        geometry: geom,
        presets: Vec::new(),
    }
}

fn obs(passed: bool, detail: String, metric_a: f64, count_a: usize) -> CamEngineeringObs {
    CamEngineeringObs {
        passed_contract: passed,
        detail,
        metric_a,
        metric_b: 0.0,
        count_a,
        count_b: 0,
    }
}

fn run_cli_ok(args: &[String], label: &str) -> Result<String, StepError> {
    let out = run_cli(args);
    if !out.success() {
        return Err(StepError::Execution(format!(
            "CLI `{label}` failed: {}",
            cli_error_text(&out)
        )));
    }
    Ok(out.stdout)
}

impl CliDriver {
    pub(super) fn tier3_run_surface_edit_impl(
        &mut self,
        req: SurfaceEditRequest,
    ) -> Result<CamEngineeringObs, StepError> {
        let dir = self.alloc_workspace("bdd_cli_t3_edit")?;
        let proj_path = dir.join("job.chip.toml");
        let proj_arg = proj_path.to_string_lossy().into_owned();

        match req {
            SurfaceEditRequest::PrimaryCutter(c) => {
                let (kind, dia, extra_flags): (CutterKind, f64, Vec<&str>) = match c {
                    SurfaceCutterEditKind::FlatEndmill => (
                        CutterKind::FlatEndmill,
                        6.0,
                        vec![
                            "--diameter",
                            "8.0",
                            "--flutes",
                            "4",
                            "--flute-length",
                            "22.0",
                            "--overall-length",
                            "60.0",
                            "--shank-diameter",
                            "8.0",
                            "--stickout",
                            "32.0",
                            "--name",
                            "Edited Flat",
                        ],
                    ),
                    SurfaceCutterEditKind::BullNose => (
                        CutterKind::BullNoseEndmill,
                        8.0,
                        vec![
                            "--diameter",
                            "10.0",
                            "--corner-radius",
                            "1.5",
                            "--flutes",
                            "4",
                            "--flute-length",
                            "24.0",
                        ],
                    ),
                    SurfaceCutterEditKind::TaperedBall => (
                        CutterKind::TaperedBallEndmill,
                        2.0,
                        vec![
                            "--tip-diameter",
                            "3.0",
                            "--taper-angle",
                            "6.0",
                            "--flute-length",
                            "24.0",
                            "--shank-diameter",
                            "8.0",
                        ],
                    ),
                    SurfaceCutterEditKind::ChamferMill => (
                        CutterKind::ChamferMill,
                        6.0,
                        vec![
                            "--diameter",
                            "8.0",
                            "--tip-diameter",
                            "1.0",
                            "--included-angle",
                            "60.0",
                            "--flutes",
                            "3",
                        ],
                    ),
                    SurfaceCutterEditKind::TwistDrill => (
                        CutterKind::TwistDrill,
                        5.0,
                        vec![
                            "--diameter",
                            "6.5",
                            "--included-angle",
                            "135.0",
                            "--flute-length",
                            "40.0",
                            "--overall-length",
                            "75.0",
                            "--stickout",
                            "48.0",
                        ],
                    ),
                    SurfaceCutterEditKind::FaceMill => (
                        CutterKind::FaceMill,
                        32.0,
                        vec![
                            "--diameter",
                            "34.0",
                            "--corner-radius",
                            "0.8",
                            "--flutes",
                            "5",
                            "--flute-length",
                            "8.0",
                        ],
                    ),
                    SurfaceCutterEditKind::ThreadMill => (
                        CutterKind::ThreadMill,
                        6.0,
                        vec![
                            "--diameter",
                            "8.0",
                            "--flute-length",
                            "5.0",
                            "--overall-length",
                            "55.0",
                            "--flutes",
                            "3",
                        ],
                    ),
                    SurfaceCutterEditKind::LollipopEndmill => (
                        CutterKind::LollipopEndmill,
                        6.0,
                        vec![
                            "--diameter",
                            "8.0",
                            "--flute-length",
                            "7.0",
                            "--overall-length",
                            "55.0",
                            "--flutes",
                            "4",
                        ],
                    ),
                };
                let mut proj = ProjectDocument::new("CLI Tool Edit");
                proj.tools = vec![build_tool_for_kind("t_edit", kind, dia)];
                proj.save_to_path(&proj_path)
                    .map_err(|e| StepError::Execution(e.to_string()))?;

                let mut args = vec![
                    "tools".to_string(),
                    "edit".to_string(),
                    "t_edit".to_string(),
                    "--project".to_string(),
                    proj_arg,
                ];
                args.extend(extra_flags.into_iter().map(String::from));
                run_cli_ok(&args, "tools edit")?;

                let reloaded = ProjectDocument::load_from_path(&proj_path)
                    .map_err(|e| StepError::Execution(e.to_string()))?;
                let new_d = reloaded.tools[0].geometry.cutting_diameter_mm();
                Ok(obs(
                    (new_d - dia).abs() > 0.25,
                    format!("CLI edited {c:?} dia {dia} -> {new_d}"),
                    new_d,
                    1,
                ))
            }
            SurfaceEditRequest::UndercutCutter(c) => {
                let (kind, dia, extra_flags): (CutterKind, f64, Vec<&str>) = match c {
                    SurfaceUndercutCutterEditKind::SlotMill => (
                        CutterKind::SlotMill,
                        12.0,
                        vec![
                            "--diameter",
                            "14.0",
                            "--flute-length",
                            "3.5",
                            "--corner-radius",
                            "0.3",
                            "--overall-length",
                            "58.0",
                        ],
                    ),
                    SurfaceUndercutCutterEditKind::DovetailCutter => (
                        CutterKind::DovetailCutter,
                        12.0,
                        vec![
                            "--diameter",
                            "14.0",
                            "--flute-length",
                            "5.0",
                            "--overall-length",
                            "58.0",
                            "--flutes",
                            "4",
                        ],
                    ),
                };
                let mut proj = ProjectDocument::new("CLI Undercut Edit");
                proj.tools = vec![build_tool_for_kind("t_edit_uc", kind, dia)];
                proj.save_to_path(&proj_path)
                    .map_err(|e| StepError::Execution(e.to_string()))?;

                let mut args = vec![
                    "tools".to_string(),
                    "edit".to_string(),
                    "t_edit_uc".to_string(),
                    "--project".to_string(),
                    proj_arg,
                ];
                args.extend(extra_flags.into_iter().map(String::from));
                run_cli_ok(&args, "tools edit undercut")?;

                let reloaded = ProjectDocument::load_from_path(&proj_path)
                    .map_err(|e| StepError::Execution(e.to_string()))?;
                let new_d = reloaded.tools[0].geometry.cutting_diameter_mm();
                Ok(obs(
                    (new_d - dia).abs() > 0.25,
                    format!("CLI edited undercut {c:?} dia {dia} -> {new_d}"),
                    new_d,
                    1,
                ))
            }
            SurfaceEditRequest::WcsOrSketch(mode) => {
                let step = sample_machined_plate_step()
                    .map_err(|e| StepError::Execution(e.to_string()))?;
                TempWorkspacePool::write_file(&dir, "plate.step", step.as_bytes())?;
                let mut proj = ProjectDocument::new("CLI WCS & Sketch");
                proj.models.push(ModelEntry {
                    id: "m1".to_string(),
                    path: "plate.step".to_string(),
                    sha256: String::new(),
                    role: ModelRole::Part,
                    unit_override: None,
                    transform: chip_cad::ModelTransform::IDENTITY,
                });
                let mut sk = SketchLayer::new("sk_mv", "Move Sketch", &proj.setups[0].id);
                sk.entities.push(SketchEntityEntry {
                    id: "c_mv".to_string(),
                    name: "Circle".to_string(),
                    sub_layer: None,
                    is_construction: false,
                    entity: SketchEntity::new_circle(
                        ParamLength::from_mm(5.0),
                        ParamLength::from_mm(5.0),
                        ParamLength::from_mm(10.0),
                    ),
                });
                sk.rebuild_regions(None);
                proj.sketches.push(sk);
                proj.setups[0].fixtures.push(FixtureBody {
                    id: "plate_wcs".to_string(),
                    name: "Plate".to_string(),
                    enabled: true,
                    clearance_margin: ParamLength::from_mm(2.0),
                    allowed_overcut: ParamLength::from_mm(0.0),
                    color_rgba: None,
                    kind: FixtureKind::FixturePlate {
                        preset: FixturePlatePreset::SmwMetric20mm,
                        z_top_ref: FixtureZRef::StockBottom,
                        hole_pattern: FixtureGridPattern::AlternatingCheckerboard,
                        grid_pitch: ParamLength::from_mm(20.0),
                        origin_xy_wcs: [ParamLength::from_mm(0.0), ParamLength::from_mm(0.0)],
                        z_offset: ParamLength::from_mm(0.0),
                        plate_width_x: ParamLength::from_mm(200.0),
                        plate_depth_y: ParamLength::from_mm(150.0),
                        plate_thickness: ParamLength::from_mm(12.0),
                        threaded_hole_dia: ParamLength::from_mm(6.0),
                        dowel_hole_dia: ParamLength::from_mm(6.0),
                        pins: vec![FixturePlatePin::new(
                            "pin_datum",
                            "Datum Pin",
                            GridCoord { col: 1, row: 0 },
                            6.0,
                            10.0,
                            true,
                        )],
                        clamps: Vec::new(),
                    },
                });
                proj.save_to_path(&proj_path)
                    .map_err(|e| StepError::Execution(e.to_string()))?;

                let steps: Vec<(Vec<String>, &str)> = match mode {
                    SurfaceWcsOrSketchEditMode::WcsModelBoxAnchor => vec![(
                        cli_args!("setup" "set-wcs" proj_arg "--origin" "model-box-point" "--anchor" "top-center" "--slot" "g55"),
                        "setup set-wcs model-box",
                    )],
                    SurfaceWcsOrSketchEditMode::WcsSelectZXFlipped => vec![(
                        cli_args!("setup" "set-wcs" proj_arg "--align" "select-z-x" "--z-face" "0" "--flip-z" "true" "--clock-90" "1" "--clock-deg" "15"),
                        "setup set-wcs select-z-x",
                    )],
                    SurfaceWcsOrSketchEditMode::WcsXyPlaneClocked => vec![(
                        cli_args!("setup" "set-wcs" proj_arg "--align" "select-xy-plane" "--z-face" "0" "--clock-90" "2"),
                        "setup set-wcs xy-plane",
                    )],
                    SurfaceWcsOrSketchEditMode::WcsCadFeatureOrigin => vec![(
                        cli_args!("setup" "set-wcs" proj_arg "--origin" "selected-feature" "--feature" "edge-mid:0"),
                        "setup set-wcs cad-feature",
                    )],
                    SurfaceWcsOrSketchEditMode::WcsFixtureDatumPin => vec![(
                        cli_args!("setup" "set-wcs" proj_arg "--origin" "fixture-pin" "--fixture" "plate_wcs" "--pin" "pin_datum" "--z-datum" "stock-top"),
                        "setup set-wcs fixture-pin",
                    )],
                    SurfaceWcsOrSketchEditMode::SketchMoveDeltaAndAbs => vec![
                        (
                            cli_args!("sketch" "move-entity" proj_arg "--sketch" "sk_mv" "--entity" "c_mv" "--dx" "12.5" "--dy" "-4.0"),
                            "sketch move-entity delta",
                        ),
                        (
                            cli_args!("sketch" "move-entity" proj_arg "--sketch" "sk_mv" "--entity" "c_mv" "--to-x" "25mm" "--to-y" "15mm"),
                            "sketch move-entity abs",
                        ),
                    ],
                };
                for (args, label) in steps {
                    run_cli_ok(&args, label)?;
                }
                let reloaded = ProjectDocument::load_from_path(&proj_path)
                    .map_err(|e| StepError::Execution(e.to_string()))?;
                Ok(obs(
                    !reloaded.setups.is_empty(),
                    format!("CLI applied {mode:?}"),
                    1.0,
                    1,
                ))
            }
            SurfaceEditRequest::WorkholdingOrOp(action) => {
                let step = sample_machined_plate_step()
                    .map_err(|e| StepError::Execution(e.to_string()))?;
                TempWorkspacePool::write_file(&dir, "plate.step", step.as_bytes())?;
                let mut proj = ProjectDocument::new("CLI Workholding & Op");
                proj.models.push(ModelEntry {
                    id: "m1".to_string(),
                    path: "plate.step".to_string(),
                    sha256: String::new(),
                    role: ModelRole::Part,
                    unit_override: None,
                    transform: chip_cad::ModelTransform::IDENTITY,
                });
                let tool = flat_endmill("t_op_e", 1, 6.0).stickout(28.0).build();
                proj.tools = vec![tool.clone()];
                let mut op = Operation::new("op_e", "Edit Pocket", OperationKind::Pocket2D);
                op.tool_id = Some(tool.id.clone());
                proj.setups[0].operations.push(op);
                proj.save_to_path(&proj_path)
                    .map_err(|e| StepError::Execution(e.to_string()))?;

                let steps: Vec<(Vec<String>, &str)> = match action {
                    SurfaceWorkholdingOrOpAction::WorkholdingViseAndClamp => vec![
                        (
                            cli_args!("workholding" "add-vise" proj_arg "--jaw-width" "110" "--grip-depth" "4.5"),
                            "workholding add-vise",
                        ),
                        (
                            cli_args!("workholding" "add-clamp" proj_arg "--x" "35" "--y" "0" "--yaw" "180"),
                            "workholding add-clamp",
                        ),
                    ],
                    SurfaceWorkholdingOrOpAction::WorkholdingFixturePlate => vec![(
                        cli_args!("workholding" "add-plate" proj_arg "--preset" "smw-20mm"),
                        "workholding add-plate",
                    )],
                    SurfaceWorkholdingOrOpAction::WorkholdingRotaryModule => vec![(
                        cli_args!("workholding" "add-rotary" proj_arg),
                        "workholding add-rotary",
                    )],
                    SurfaceWorkholdingOrOpAction::WorkholdingRemoveFixture => vec![
                        (
                            cli_args!("workholding" "add-vise" proj_arg "--name" "TempVise"),
                            "workholding add-vise",
                        ),
                        (
                            cli_args!("workholding" "remove" proj_arg "--id" "0"),
                            "workholding remove",
                        ),
                    ],
                    SurfaceWorkholdingOrOpAction::OpConfigureRichParams => vec![(
                        cli_args!("op" "edit" proj_arg "--op" "0" "--stepdown" "1.5" "--stepover" "2.2" "--rpm" "14000" "--feed" "950" "--plunge-feed" "280" "--stock-radial" "0.2" "--stock-axial" "0.1" "--multiple-depths" "true"),
                        "op edit rich",
                    )],
                };
                for (args, label) in steps {
                    run_cli_ok(&args, label)?;
                }
                let reloaded = ProjectDocument::load_from_path(&proj_path)
                    .map_err(|e| StepError::Execution(e.to_string()))?;
                let count = reloaded.setups[0].fixtures.len();
                let ok = match action {
                    SurfaceWorkholdingOrOpAction::WorkholdingRemoveFixture => count == 0,
                    SurfaceWorkholdingOrOpAction::OpConfigureRichParams => {
                        reloaded.setups[0].operations[0].feed_overrides.spindle_rpm
                            == Some(14_000.0)
                    }
                    _ => count >= 1,
                };
                Ok(obs(
                    ok,
                    format!("CLI action={action:?} fixtures={count}"),
                    count as f64,
                    count,
                ))
            }
        }
    }
}
