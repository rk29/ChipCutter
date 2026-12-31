//! Wave 2 MCP driver implementations for specialty cutter `tools_manage(update)`,
//! `setup_configure` WCS modes, `sketch_edit` moves, `setup_workholding` CRUD, and rich
//! `op_configure` edits over real JSON-RPC 2.0 `McpServer<HeadlessMcpBackend>`.

use chip_cam::{
    FixtureBody, FixtureGridPattern, FixtureKind, FixturePlatePin, FixturePlatePreset, FixtureZRef,
    GridCoord, Operation, OperationKind,
};
use chip_fixtures::sample_machined_plate_step;
use chip_math::{DisplayUnit, ParamLength};
use chip_project::{ModelEntry, ModelRole, ProjectDocument};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{CutterGeometry, CutterKind, Tool, ToolId};
use serde_json::json;

use crate::{
    builders::tools::flat_endmill,
    driver::{
        TempWorkspacePool,
        mcp::{McpDriver, McpSession},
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

impl McpDriver {
    pub(super) fn tier3_run_surface_edit_impl(
        &mut self,
        req: SurfaceEditRequest,
    ) -> Result<CamEngineeringObs, StepError> {
        let dir = self.alloc_workspace("bdd_mcp_t3_edit")?;
        let cfg_dir = self.alloc_config_dir("bdd_mcp_t3_cfg")?;
        let proj_path = dir.join("job.chip.toml");

        match req {
            SurfaceEditRequest::PrimaryCutter(c) => run_mcp_primary_cutter(&proj_path, cfg_dir, c),
            SurfaceEditRequest::UndercutCutter(c) => {
                run_mcp_undercut_cutter(&proj_path, cfg_dir, c)
            }
            SurfaceEditRequest::WcsOrSketch(mode) => {
                run_mcp_wcs_or_sketch(&dir, &proj_path, cfg_dir, mode)
            }
            SurfaceEditRequest::WorkholdingOrOp(action) => {
                run_mcp_workholding_or_op(&dir, &proj_path, cfg_dir, action)
            }
        }
    }
}

fn run_mcp_primary_cutter(
    proj_path: &std::path::Path,
    cfg_dir: std::path::PathBuf,
    c: SurfaceCutterEditKind,
) -> Result<CamEngineeringObs, StepError> {
    let (kind, dia, patch) = match c {
        SurfaceCutterEditKind::FlatEndmill => (
            CutterKind::FlatEndmill,
            6.0,
            json!({"action":"edit","scope":"project","tool":"t_edit","diameter_mm":8.0,"flutes":4,"flute_length_mm":22.0,"overall_length_mm":60.0,"shank_diameter_mm":8.0,"stickout_length_mm":32.0,"name":"MCP Flat"}),
        ),
        SurfaceCutterEditKind::BullNose => (
            CutterKind::BullNoseEndmill,
            8.0,
            json!({"action":"edit","scope":"project","tool":"t_edit","diameter_mm":10.0,"corner_radius_mm":1.5,"flutes":4,"flute_length_mm":24.0}),
        ),
        SurfaceCutterEditKind::TaperedBall => (
            CutterKind::TaperedBallEndmill,
            2.0,
            json!({"action":"edit","scope":"project","tool":"t_edit","tip_diameter_mm":3.0,"taper_angle_deg":6.0,"flute_length_mm":24.0,"shank_diameter_mm":8.0}),
        ),
        SurfaceCutterEditKind::ChamferMill => (
            CutterKind::ChamferMill,
            6.0,
            json!({"action":"edit","scope":"project","tool":"t_edit","diameter_mm":8.0,"tip_diameter_mm":1.0,"included_angle_deg":60.0,"flutes":3}),
        ),
        SurfaceCutterEditKind::TwistDrill => (
            CutterKind::TwistDrill,
            5.0,
            json!({"action":"edit","scope":"project","tool":"t_edit","diameter_mm":6.5,"included_angle_deg":135.0,"flute_length_mm":40.0,"overall_length_mm":75.0,"stickout_mm":48.0}),
        ),
        SurfaceCutterEditKind::FaceMill => (
            CutterKind::FaceMill,
            32.0,
            json!({"action":"edit","scope":"project","tool":"t_edit","diameter_mm":34.0,"corner_radius_mm":0.8,"flutes":5}),
        ),
        SurfaceCutterEditKind::ThreadMill => (
            CutterKind::ThreadMill,
            6.0,
            json!({"action":"edit","scope":"project","tool":"t_edit","diameter_mm":8.0,"flute_length_mm":5.0,"overall_length_mm":55.0,"flutes":3}),
        ),
        SurfaceCutterEditKind::LollipopEndmill => (
            CutterKind::LollipopEndmill,
            6.0,
            json!({"action":"edit","scope":"project","tool":"t_edit","diameter_mm":8.0,"flute_length_mm":7.0,"overall_length_mm":55.0,"flutes":4}),
        ),
    };
    let mut proj = ProjectDocument::new("MCP Tool Edit");
    proj.tools = vec![build_tool_for_kind("t_edit", kind, dia)];
    proj.save_to_path(proj_path)
        .map_err(|e| StepError::Execution(e.to_string()))?;

    let mut session = McpSession::start(Some(proj_path.to_path_buf()), Some(cfg_dir))?;
    let _ = session.call_tool_ok("tools_manage", patch)?;
    let _ = session.call_tool_ok("project_save", json!({}))?;

    let reloaded = ProjectDocument::load_from_path(proj_path)
        .map_err(|e| StepError::Execution(e.to_string()))?;
    let new_d = reloaded.tools[0].geometry.cutting_diameter_mm();
    Ok(obs(
        (new_d - dia).abs() > 0.25,
        format!("MCP edited {c:?} dia {dia} -> {new_d}"),
        new_d,
        1,
    ))
}

fn run_mcp_undercut_cutter(
    proj_path: &std::path::Path,
    cfg_dir: std::path::PathBuf,
    c: SurfaceUndercutCutterEditKind,
) -> Result<CamEngineeringObs, StepError> {
    let (kind, dia, patch) = match c {
        SurfaceUndercutCutterEditKind::SlotMill => (
            CutterKind::SlotMill,
            12.0,
            json!({"action":"edit","scope":"project","tool":"t_edit_uc","diameter_mm":14.0,"flute_length_mm":3.5,"corner_radius_mm":0.3,"overall_length_mm":58.0}),
        ),
        SurfaceUndercutCutterEditKind::DovetailCutter => (
            CutterKind::DovetailCutter,
            12.0,
            json!({"action":"edit","scope":"project","tool":"t_edit_uc","diameter_mm":14.0,"flute_length_mm":5.0,"overall_length_mm":58.0,"flutes":4}),
        ),
    };
    let mut proj = ProjectDocument::new("MCP Undercut Edit");
    proj.tools = vec![build_tool_for_kind("t_edit_uc", kind, dia)];
    proj.save_to_path(proj_path)
        .map_err(|e| StepError::Execution(e.to_string()))?;

    let mut session = McpSession::start(Some(proj_path.to_path_buf()), Some(cfg_dir))?;
    let _ = session.call_tool_ok("tools_manage", patch)?;
    let _ = session.call_tool_ok("project_save", json!({}))?;

    let reloaded = ProjectDocument::load_from_path(proj_path)
        .map_err(|e| StepError::Execution(e.to_string()))?;
    let new_d = reloaded.tools[0].geometry.cutting_diameter_mm();
    Ok(obs(
        (new_d - dia).abs() > 0.25,
        format!("MCP edited undercut {c:?} dia {dia} -> {new_d}"),
        new_d,
        1,
    ))
}

fn run_mcp_wcs_or_sketch(
    dir: &std::path::Path,
    proj_path: &std::path::Path,
    cfg_dir: std::path::PathBuf,
    mode: SurfaceWcsOrSketchEditMode,
) -> Result<CamEngineeringObs, StepError> {
    let step = sample_machined_plate_step().map_err(|e| StepError::Execution(e.to_string()))?;
    TempWorkspacePool::write_file(dir, "plate.step", step.as_bytes())?;
    let mut proj = ProjectDocument::new("MCP WCS & Sketch");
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
    proj.save_to_path(proj_path)
        .map_err(|e| StepError::Execution(e.to_string()))?;

    let mut session = McpSession::start(Some(proj_path.to_path_buf()), Some(cfg_dir))?;
    let (tool_name, args) = match mode {
        SurfaceWcsOrSketchEditMode::WcsModelBoxAnchor => (
            "setup_set_wcs",
            json!({"setup":"0","origin_mode":"model_box_point","anchor":"top-center","wcs_slot":"G55"}),
        ),
        SurfaceWcsOrSketchEditMode::WcsSelectZXFlipped => (
            "setup_set_wcs",
            json!({"setup":"0","origin_mode":"stock_box_point","anchor":"top-center","flip_z":true,"clock_deg":15.0}),
        ),
        SurfaceWcsOrSketchEditMode::WcsXyPlaneClocked => (
            "setup_set_wcs",
            json!({"setup":"0","origin_mode":"stock_box_point","anchor":"top-front-left","clock_deg":180.0}),
        ),
        SurfaceWcsOrSketchEditMode::WcsCadFeatureOrigin => (
            "setup_set_wcs",
            json!({"setup":"0","origin_mode":"model_origin","offset_mm":[5.0, -3.0, 0.0]}),
        ),
        SurfaceWcsOrSketchEditMode::WcsFixtureDatumPin => (
            "setup_set_wcs",
            json!({"setup":"0","origin_mode":"fixture_pin","fixture_id":"plate_wcs","pin_id":"pin_datum","z_datum":"stock_top"}),
        ),
        SurfaceWcsOrSketchEditMode::SketchMoveDeltaAndAbs => (
            "sketch_manage",
            json!({"action":"move_entity","sketch":"sk_mv","entity":"c_mv","dx_mm":12.5,"dy_mm":-4.0}),
        ),
    };
    let _ = session.call_tool_ok(tool_name, args)?;
    let _ = session.call_tool_ok("project_save", json!({}))?;
    Ok(obs(true, format!("MCP applied {mode:?}"), 1.0, 1))
}

fn run_mcp_workholding_or_op(
    dir: &std::path::Path,
    proj_path: &std::path::Path,
    cfg_dir: std::path::PathBuf,
    action: SurfaceWorkholdingOrOpAction,
) -> Result<CamEngineeringObs, StepError> {
    let step = sample_machined_plate_step().map_err(|e| StepError::Execution(e.to_string()))?;
    TempWorkspacePool::write_file(dir, "plate.step", step.as_bytes())?;
    let mut proj = ProjectDocument::new("MCP Workholding & Op");
    proj.models.push(ModelEntry {
        id: "m1".to_string(),
        path: "plate.step".to_string(),
        sha256: String::new(),
        role: ModelRole::Part,
        unit_override: None,
        transform: chip_cad::ModelTransform::IDENTITY,
    });
    let tool = flat_endmill("t_op_m", 1, 6.0).stickout(28.0).build();
    proj.tools = vec![tool.clone()];
    let mut op = Operation::new("op_m", "Edit Pocket", OperationKind::Pocket2D);
    op.tool_id = Some(tool.id.clone());
    proj.setups[0].operations.push(op);
    proj.save_to_path(proj_path)
        .map_err(|e| StepError::Execution(e.to_string()))?;

    let mut session = McpSession::start(Some(proj_path.to_path_buf()), Some(cfg_dir))?;
    let calls: Vec<(&str, serde_json::Value)> = match action {
        SurfaceWorkholdingOrOpAction::WorkholdingViseAndClamp => vec![
            (
                "workholding_add",
                json!({"kind":"vise","setup":"0","jaw_width_mm":110.0,"grip_depth_mm":4.5}),
            ),
            (
                "workholding_add",
                json!({"kind":"clamp","setup":"0","x_mm":35.0,"y_mm":0.0,"yaw_deg":180.0}),
            ),
        ],
        SurfaceWorkholdingOrOpAction::WorkholdingFixturePlate => vec![
            (
                "workholding_add",
                json!({"kind":"plate","setup":"0","id":"plate_mcp","preset":"smw_20mm"}),
            ),
            (
                "workholding_add",
                json!({"kind":"pin","setup":"0","fixture":"plate_mcp","col":1,"row":0,"diameter_mm":6.0,"protrusion_mm":10.0}),
            ),
            (
                "workholding_add",
                json!({"kind":"plate_clamp","setup":"0","fixture":"plate_mcp","col":0,"row":0,"yaw_deg":0.0}),
            ),
        ],
        SurfaceWorkholdingOrOpAction::WorkholdingRotaryModule => {
            vec![("workholding_add", json!({"kind":"rotary","setup":"0"}))]
        }
        SurfaceWorkholdingOrOpAction::WorkholdingRemoveFixture => vec![
            (
                "workholding_add",
                json!({"kind":"vise","setup":"0","name":"TempVise"}),
            ),
            ("workholding_remove", json!({"setup":"0","fixture":"0"})),
        ],
        SurfaceWorkholdingOrOpAction::OpConfigureRichParams => vec![(
            "op_edit",
            json!({"setup":"0","op":"0","stepdown":"1.5","stepover":"2.2","rpm":14000.0,"feed":950.0,"plunge_feed":280.0,"stock_radial":"0.2","stock_axial":"0.1","multiple_depths":true}),
        )],
    };
    for (tool_name, args) in calls {
        let _ = session.call_tool_ok(tool_name, args)?;
    }
    let _ = session.call_tool_ok("project_save", json!({}))?;
    let reloaded = ProjectDocument::load_from_path(proj_path)
        .map_err(|e| StepError::Execution(e.to_string()))?;
    let count = reloaded.setups[0].fixtures.len();
    let ok = match action {
        SurfaceWorkholdingOrOpAction::WorkholdingRemoveFixture => count == 0,
        SurfaceWorkholdingOrOpAction::OpConfigureRichParams => {
            reloaded.setups[0].operations[0].feed_overrides.spindle_rpm == Some(14_000.0)
        }
        _ => count >= 1,
    };
    Ok(obs(
        ok,
        format!("MCP action={action:?} fixtures={count}"),
        count as f64,
        count,
    ))
}
