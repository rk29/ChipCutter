//! 4-Driver BDD step bindings (`InProcess`, `CLI`, `GUI`, `MCP`) for
//! `behavior/simulation/standalone_gcode_backplot.feature` (`p42-m5`, `p44-m1`).

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use chip_cad::{CadDocument, encode_binary_stl, load_model_bytes_cad_doc};
use chip_cli::run_from_args;
use chip_gcode::{ParseDiagnosticKind, ParseSeverity, UnitsFallback};
use chip_gui::{
    app::{ChipCutterApp, WorkspaceMode},
    panels::gcode_preview::show_backplot_gcode_preview_ui,
};
use chip_math::DVec3;
use chip_mcp::{
    HeadlessMcpBackend, HeadlessMcpConfig, JsonRpcId, JsonRpcRequest, McpDispatchOutcome, McpServer,
};
use chip_project::{
    BackplotRequest, BackplotStockSource, BackplotStockSpec, BackplotToolBinding,
    BackplotToolSource, run_gcode_backplot,
};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimIssueKind, SimResolution, SimSeverity};
use serde_json::{Value, json};

use crate::{
    driver::DriverKind,
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Normalized parse diagnostic record returned uniformly by `InProcess`, `CLI`, and `GUI` drivers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackplotParseDiagObs {
    pub line: usize,
    pub severity: ParseSeverity,
    pub kind: ParseDiagnosticKind,
    pub message: String,
    pub raw_line: String,
}

/// Normalized simulation diagnostic record returned uniformly by `InProcess`, `CLI`, and `GUI` drivers.
#[derive(Debug, Clone, PartialEq)]
pub struct BackplotSimDiagObs {
    pub severity: SimSeverity,
    pub kind: SimIssueKind,
    pub source_line: Option<usize>,
    pub source_gcode: Option<String>,
    pub location_wcs: DVec3,
    pub message: String,
}

/// Unified outcome of running standalone external G-code backplot across any [`DriverKind`].
#[derive(Debug, Clone)]
pub struct BackplotRunObservation {
    pub label: String,
    pub passed: bool,
    pub initial_units: UnitsFallback,
    pub detected_rotary_axis: Option<char>,
    pub total_segments: usize,
    pub section_count: usize,
    pub tool_numbers_used: Vec<u32>,
    pub stock_source: BackplotStockSource,
    pub header_tool_numbers: Vec<u32>,
    pub removed_volume_mm3: f64,
    pub critical_error_count: usize,
    pub warning_count: usize,
    pub parse_diagnostics: Vec<BackplotParseDiagObs>,
    pub sim_diagnostics: Vec<BackplotSimDiagObs>,
}

/// Captured GUI synchronization observation for Scenario 7.
#[derive(Debug, Clone)]
pub struct BackplotGuiSyncObservation {
    pub expected_diag_line: usize,
    pub expected_picked_line: usize,
    pub diag_active_line: Option<usize>,
    pub picked_active_line: Option<usize>,
    pub diag_cutter_tip_wcs: Option<DVec3>,
    pub picked_cutter_tip_wcs: Option<DVec3>,
    pub expected_diag_tip_wcs: DVec3,
    pub expected_picked_tip_wcs: DVec3,
    pub preview_highlighted_diag_line: bool,
    pub preview_highlighted_picked_line: bool,
    pub project_unmutated: bool,
}

/// Pending external G-code case prepared by `Given` steps.
#[derive(Debug, Clone)]
pub struct PendingBackplotProgram {
    pub label: String,
    pub gcode_text: String,
    pub expected_units: Option<UnitsFallback>,
    pub expected_rotary_axis: Option<char>,
}

/// Scenario state carried on [`crate::steps::simulation::SimulationState`] for standalone G-code backplot.
#[derive(Debug, Default)]
pub struct StandaloneBackplotBddState {
    pub pending_programs: Vec<PendingBackplotProgram>,
    pub tool_overrides: BTreeMap<u32, BackplotToolBinding>,
    pub cli_tool_specs: Vec<String>,
    pub target_stl_bytes: Option<Vec<u8>>,
    pub target_attached: bool,
    pub opened: bool,
    pub expected_rapid_crash_line: Option<usize>,
    pub expected_target_gouge_line: Option<usize>,
    pub expected_flute_reach_lines: Vec<usize>,
    pub expected_holder_collision_lines: Vec<usize>,
    pub expected_unsafe_plunge_lines: Vec<usize>,
    pub expected_unsupported_lines: Vec<usize>,
    pub expected_malformed_arc_lines: Vec<usize>,
    pub expected_extended_faults: Vec<(usize, ParseDiagnosticKind)>,
    pub expected_header_tool_numbers: Vec<u32>,
    pub expected_section_count: usize,
    pub oversized_gcode_file: Option<crate::steps::cad::TempDiskFile>,
    pub oversized_open_err: Option<String>,
    pub single_observation: Option<BackplotRunObservation>,
    pub batch_observations: Vec<(PendingBackplotProgram, BackplotRunObservation)>,
    pub gui_crash_line: Option<usize>,
    pub gui_other_line: Option<usize>,
    pub gui_initial_project_name: Option<String>,
    pub gui_initial_project_dirty: Option<bool>,
    pub gui_sync_obs: Option<BackplotGuiSyncObservation>,
}

/// Registers all standalone external G-code backplot steps on `reg`.
pub fn register(reg: &mut StepRegistry) {
    // Given
    reg.given(
        "an external G-code file containing a valid multi-pass cutting program",
        given_valid_multipass_gcode,
    );
    reg.given(
        "an external G-code file containing a rapid traverse plunging into uncut stock",
        given_rapid_crash_gcode,
    );
    reg.given(
        "an external G-code file containing a cutting pass that encroaches into a reference 3D part model",
        given_target_gouge_gcode,
    );
    reg.given(
        "the reference 3D part model is attached for standalone verification",
        given_attach_reference_target_model,
    );
    reg.given(
        "an external G-code file containing a deep cut, a holder intrusion, and an unsafe vertical plunge",
        given_reach_holder_plunge_gcode,
    );
    reg.given(
        "configured cutter geometry with finite flute length, stickout, and tool holder dimensions",
        given_finite_flute_stickout_cutter,
    );
    reg.given(
        "valid external G-code programs covering imperial inch units, circular arcs, canned drilling cycles, and 4th-axis rotary machining",
        given_valid_diverse_gcode_programs,
    );
    reg.given(
        "an external G-code file containing unsupported controller codes and malformed arc geometry",
        given_unsupported_and_malformed_arc_gcode,
    );
    reg.given(
        "standalone backplot mode has loaded an external G-code file with verification diagnostics",
        given_gui_backplot_loaded_with_diagnostics,
    );

    // When
    reg.when(
        "I open the external G-code file in standalone backplot mode",
        when_open_external_gcode_in_backplot_mode,
    );
    reg.when(
        "I run standalone volumetric stock simulation against auto-sized raw stock",
        when_run_standalone_volumetric_sim,
    );
    reg.when(
        "I run standalone volumetric stock simulation across each external G-code program",
        when_run_standalone_sim_across_all_programs,
    );
    reg.when(
        "I select a crash diagnostic and pick another G-code line in standalone backplot mode",
        when_select_diag_and_pick_line_in_gui_backplot,
    );

    // Then
    reg.then(
        "standalone stock simulation removes material along the programmed cutting passes",
        then_removes_material_along_passes,
    );
    reg.then(
        "standalone G-code verification reports zero critical crashes or collisions",
        then_reports_zero_critical_crashes,
    );
    reg.then(
        "standalone G-code verification reports a critical rapid-crash diagnostic",
        then_reports_critical_rapid_crash,
    );
    reg.then(
        "the rapid-crash diagnostic reports the exact offending G-code line number",
        then_rapid_crash_has_exact_line,
    );
    reg.then(
        "standalone G-code verification reports a critical target-part-gouge diagnostic",
        then_reports_critical_target_gouge,
    );
    reg.then(
        "the target-part-gouge diagnostic reports the exact offending G-code line number",
        then_target_gouge_has_exact_line,
    );
    reg.then(
        "standalone G-code verification reports flute-reach, tool-holder-collision, and unsafe-plunge diagnostics",
        then_reports_flute_holder_plunge_diagnostics,
    );
    reg.then(
        "every reported hazard diagnostic identifies its exact offending G-code line number",
        then_every_hazard_has_exact_line,
    );
    reg.then(
        "each program backplots its programmed geometry accurately in the active unit and axis system",
        then_each_program_backplots_accurately,
    );
    reg.then(
        "standalone G-code verification reports zero critical crashes or collisions for every valid program",
        then_zero_critical_crashes_for_every_program,
    );
    reg.then(
        "the G-code loader surfaces explicit line-numbered diagnostics for every unsupported code and malformed arc",
        then_loader_surfaces_unsupported_and_malformed_diags,
    );
    reg.then(
        "no unsupported code or malformed arc is silently ignored",
        then_no_unsupported_or_malformed_silently_ignored,
    );
    reg.then(
        "the 3D viewport simulation cutter position synchronizes to the selected move",
        then_gui_cutter_synchronizes_to_selected_move,
    );
    reg.then(
        "the active G-code line is highlighted to match the selected diagnostic and move",
        then_gui_active_line_highlighted,
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// Helpers: STL generator & 3-driver backplot runner
// ─────────────────────────────────────────────────────────────────────────────

fn build_box_stl_bytes(min: [f64; 3], max: [f64; 3]) -> Vec<u8> {
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    let p = |x, y, z| DVec3::new(x, y, z);
    let tris = vec![
        [p(x0, y0, z0), p(x1, y1, z0), p(x1, y0, z0)],
        [p(x0, y0, z0), p(x0, y1, z0), p(x1, y1, z0)],
        [p(x0, y0, z1), p(x1, y0, z1), p(x1, y1, z1)],
        [p(x0, y0, z1), p(x1, y1, z1), p(x0, y1, z1)],
        [p(x0, y0, z0), p(x1, y0, z0), p(x1, y0, z1)],
        [p(x0, y0, z0), p(x1, y0, z1), p(x0, y0, z1)],
        [p(x0, y1, z0), p(x1, y1, z1), p(x1, y1, z0)],
        [p(x0, y1, z0), p(x0, y1, z1), p(x1, y1, z1)],
        [p(x0, y0, z0), p(x0, y0, z1), p(x0, y1, z1)],
        [p(x0, y0, z0), p(x0, y1, z1), p(x0, y1, z0)],
        [p(x1, y0, z0), p(x1, y1, z1), p(x1, y0, z1)],
        [p(x1, y0, z0), p(x1, y1, z0), p(x1, y1, z1)],
    ];
    encode_binary_stl("bdd_ref_target", &tris)
}

struct ScopedTempDir(PathBuf);

impl ScopedTempDir {
    fn new(tag: &str) -> Result<Self, StepError> {
        let id = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "chipbdd_backplot_{tag}_{}_{id}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir)
            .map_err(|e| StepError::Execution(format!("failed to create temp dir: {e}")))?;
        Ok(Self(dir))
    }
}

impl Drop for ScopedTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn observe_backplot_report(
    label: &str,
    rep: &chip_project::BackplotReport,
) -> BackplotRunObservation {
    let parse_diagnostics: Vec<BackplotParseDiagObs> = rep
        .parse_diagnostics
        .iter()
        .map(|d| BackplotParseDiagObs {
            line: d.line,
            severity: d.severity,
            kind: d.kind,
            message: d.message.clone(),
            raw_line: d.raw_line.clone(),
        })
        .collect();
    let (removed_volume_mm3, sim_crit, sim_warn, sim_diagnostics) =
        if let Some(sim) = &rep.sim_result {
            let counts = sim.diagnostic_counts();
            let diags = sim
                .diagnostics
                .iter()
                .map(|d| BackplotSimDiagObs {
                    severity: d.severity,
                    kind: d.kind,
                    source_line: d.source_line,
                    source_gcode: d.source_gcode.clone(),
                    location_wcs: d.location_wcs,
                    message: d.message.clone(),
                })
                .collect();
            (
                (sim.initial_stock_volume_mm3 - sim.remaining_stock_volume_mm3).max(0.0),
                counts.critical_errors,
                counts.warnings,
                diags,
            )
        } else {
            (0.0, 0, 0, Vec::new())
        };
    let fallback_warns = rep
        .resolved_tools
        .values()
        .filter(|r| r.warning.is_some())
        .count();
    let header_tool_numbers: Vec<u32> = rep
        .resolved_tools
        .values()
        .filter(|r| r.source == BackplotToolSource::HeaderComment)
        .map(|r| r.tool_number)
        .collect();
    BackplotRunObservation {
        label: label.to_string(),
        passed: rep.passed,
        initial_units: rep.parsed.initial_units,
        detected_rotary_axis: rep.parsed.detected_rotary_axis,
        total_segments: rep.parsed.total_segments,
        section_count: rep.parsed.sections.len(),
        tool_numbers_used: rep.parsed.tool_numbers_used.clone(),
        stock_source: rep.resolved_stock.source,
        header_tool_numbers,
        removed_volume_mm3,
        critical_error_count: rep.parsed.error_count()
            + sim_crit
            + usize::from(rep.sim_error.is_some()),
        warning_count: rep.parsed.warning_count()
            + rep.machine_warnings.len()
            + fallback_warns
            + sim_warn,
        parse_diagnostics,
        sim_diagnostics,
    }
}

fn execute_backplot_through_driver(
    world: &mut BddWorld,
    prog: &PendingBackplotProgram,
    tool_overrides: &BTreeMap<u32, BackplotToolBinding>,
    cli_tool_specs: &[String],
    target_stl_bytes: Option<&[u8]>,
) -> Result<BackplotRunObservation, StepError> {
    world.mark_driver_exercised();
    match world.driver_kind {
        DriverKind::InProcess => {
            let mut req = BackplotRequest::new(prog.gcode_text.clone());
            req.source_name = Some(prog.label.clone());
            req.tool_overrides = tool_overrides.clone();
            req.stock = BackplotStockSpec::default();
            req.engine = SimEngineKind::TriDexel;
            req.backend_choice = SimComputeBackendChoice::Cpu;
            req.resolution = SimResolution::Standard;
            if let Some(bytes) = target_stl_bytes {
                let doc: CadDocument = load_model_bytes_cad_doc("ref_target.stl", bytes, None)
                    .map_err(|e| StepError::Execution(format!("load ref STL: {e}")))?;
                req.target_cad = Some(Arc::new(doc));
            }
            let rep = run_gcode_backplot(&req)
                .map_err(|e| StepError::Execution(format!("in-process backplot failed: {e}")))?;
            Ok(observe_backplot_report(&prog.label, &rep))
        }
        DriverKind::Cli => {
            let tmp = ScopedTempDir::new("cli")?;
            let nc_path = tmp.0.join(format!("{}.nc", prog.label.replace(' ', "_")));
            std::fs::write(&nc_path, &prog.gcode_text)
                .map_err(|e| StepError::Execution(format!("write temp G-code: {e}")))?;

            let mut argv: Vec<String> = vec![
                "chipcutter".to_string(),
                "verify-gcode".to_string(),
                nc_path.display().to_string(),
                "--engine".to_string(),
                "tri-dexel".to_string(),
                "--backend".to_string(),
                "cpu".to_string(),
                "--json".to_string(),
            ];
            for spec in cli_tool_specs {
                argv.push("--tool".to_string());
                argv.push(spec.clone());
            }
            let target_path = if let Some(bytes) = target_stl_bytes {
                let p = tmp.0.join("ref_target.stl");
                std::fs::write(&p, bytes)
                    .map_err(|e| StepError::Execution(format!("write temp STL: {e}")))?;
                argv.push("--target".to_string());
                argv.push(p.display().to_string());
                Some(p)
            } else {
                None
            };
            let _keep = &target_path;

            let out = run_from_args(argv);
            let json: Value = serde_json::from_str(&out.stdout).map_err(|e| {
                StepError::Execution(format!(
                    "verify-gcode --json returned non-JSON (exit={}): {e}\nstdout={}\nstderr={}",
                    out.exit_code, out.stdout, out.stderr
                ))
            })?;
            parse_cli_json_observation(&prog.label, &json, out.exit_code)
        }
        DriverKind::Gui => {
            let tmp = ScopedTempDir::new("gui")?;
            let nc_path = tmp.0.join(format!("{}.nc", prog.label.replace(' ', "_")));
            std::fs::write(&nc_path, &prog.gcode_text)
                .map_err(|e| StepError::Execution(format!("write temp G-code: {e}")))?;

            let ctx = egui::Context::default();
            let mut app = ChipCutterApp::new_headless(&ctx);
            let initial_name = app.project().project_name.clone();
            let initial_dirty = app.is_project_dirty();

            app.backplot_mut().engine = SimEngineKind::TriDexel;
            app.backplot_mut().backend_choice = SimComputeBackendChoice::Cpu;
            app.backplot_mut().resolution = SimResolution::Standard;
            app.open_gcode_backplot_file(&nc_path, &ctx)
                .map_err(StepError::Execution)?;

            if !tool_overrides.is_empty() || target_stl_bytes.is_some() {
                app.backplot_mut().tool_overrides = tool_overrides.clone();
                if let Some(bytes) = target_stl_bytes {
                    let stl_p = tmp.0.join("ref_target.stl");
                    std::fs::write(&stl_p, bytes)
                        .map_err(|e| StepError::Execution(format!("write temp STL: {e}")))?;
                    app.load_backplot_target_cad_file(&stl_p)
                        .map_err(StepError::Execution)?;
                }
                app.trigger_backplot_reverify(&ctx);
            }

            if !app.wait_for_backplot_idle(&ctx, Duration::from_secs(30)) {
                return Err(StepError::Execution(
                    "GUI backplot worker timed out".to_string(),
                ));
            }
            if app.workspace_mode() != WorkspaceMode::GCodeBackplot {
                return Err(StepError::Assertion(
                    "GUI must be in WorkspaceMode::GCodeBackplot".to_string(),
                ));
            }
            if app.project().project_name != initial_name || app.is_project_dirty() != initial_dirty
            {
                return Err(StepError::Assertion(
                    "GUI backplot mode must never mutate or dirty the active CAM project"
                        .to_string(),
                ));
            }
            let rep = app.backplot().last_report.as_ref().ok_or_else(|| {
                StepError::Execution("GUI backplot produced no BackplotReport".to_string())
            })?;
            Ok(observe_backplot_report(&prog.label, rep))
        }
        DriverKind::Mcp => {
            let tmp = ScopedTempDir::new("mcp")?;
            let nc_name = format!("{}.nc", prog.label.replace(' ', "_"));
            let nc_path = tmp.0.join(&nc_name);
            std::fs::write(&nc_path, &prog.gcode_text)
                .map_err(|e| StepError::Execution(format!("write temp G-code: {e}")))?;

            let mut args = json!({
                "gcode_path": nc_name,
                "engine": "tri-dexel",
                "backend": "cpu",
                "resolution": "standard",
            });
            if let Some(obj) = args.as_object_mut() {
                if !tool_overrides.is_empty() {
                    let tools_arr: Vec<Value> = tool_overrides
                        .iter()
                        .map(|(&tnum, binding)| match binding {
                            BackplotToolBinding::Spec {
                                diameter_mm,
                                flute_length_mm,
                                stickout_length_mm,
                                shank_diameter_mm,
                                corner_radius_mm,
                                is_ball,
                                is_drill,
                                is_chamfer,
                                name,
                            } => {
                                let kind = if *is_ball {
                                    "ball"
                                } else if *is_drill {
                                    "drill"
                                } else if *is_chamfer {
                                    "chamfer"
                                } else if corner_radius_mm.is_some_and(|r| r > 0.0) {
                                    "bull"
                                } else {
                                    "flat"
                                };
                                let mut entry = serde_json::Map::new();
                                entry.insert("tool_number".to_string(), json!(tnum));
                                entry.insert("diameter_mm".to_string(), json!(diameter_mm));
                                entry.insert("type".to_string(), json!(kind));
                                if let Some(v) = flute_length_mm {
                                    entry.insert("flute_length_mm".to_string(), json!(v));
                                }
                                if let Some(v) = stickout_length_mm {
                                    entry.insert("stickout_length_mm".to_string(), json!(v));
                                }
                                if let Some(v) = shank_diameter_mm {
                                    entry.insert("shank_diameter_mm".to_string(), json!(v));
                                }
                                if let Some(v) = corner_radius_mm {
                                    entry.insert("corner_radius_mm".to_string(), json!(v));
                                }
                                if let Some(n) = name {
                                    entry.insert("name".to_string(), json!(n));
                                }
                                Value::Object(entry)
                            }
                            BackplotToolBinding::Tool(t) => {
                                let kind = match t.geometry {
                                    chip_tools::CutterGeometry::BallEndmill { .. } => "ball",
                                    chip_tools::CutterGeometry::TwistDrill { .. } => "drill",
                                    chip_tools::CutterGeometry::ChamferMill { .. } => "chamfer",
                                    chip_tools::CutterGeometry::BullNoseEndmill { .. } => "bull",
                                    _ => "flat",
                                };
                                let mut entry = serde_json::Map::new();
                                entry.insert("tool_number".to_string(), json!(tnum));
                                entry.insert(
                                    "diameter_mm".to_string(),
                                    json!(t.geometry.cutting_diameter_mm()),
                                );
                                entry.insert(
                                    "flute_length_mm".to_string(),
                                    json!(t.geometry.flute_length_mm()),
                                );
                                entry.insert(
                                    "stickout_length_mm".to_string(),
                                    json!(t.stickout_length_mm),
                                );
                                entry.insert("type".to_string(), json!(kind));
                                entry.insert("name".to_string(), json!(t.name));
                                Value::Object(entry)
                            }
                        })
                        .collect();
                    obj.insert("tools".to_string(), Value::Array(tools_arr));
                }
                if let Some(bytes) = target_stl_bytes {
                    let target_name = "ref_target.stl";
                    let p = tmp.0.join(target_name);
                    std::fs::write(&p, bytes)
                        .map_err(|e| StepError::Execution(format!("write temp STL: {e}")))?;
                    obj.insert("target_path".to_string(), json!(target_name));
                }
            }

            let cfg_dir = tmp.0.join("_cfg");
            let mut backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
                initial_project: None,
                config_dir: Some(cfg_dir),
                allow_write: false,
            })
            .map_err(|e| StepError::Execution(format!("init MCP backplot backend: {e}")))?;
            backend.state_mut().context.project_dir = Some(tmp.0.clone());
            let mut server = McpServer::new(backend);
            let req = JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(JsonRpcId::Number(1)),
                method: "tools/call".to_string(),
                params: Some(json!({
                    "name": "verify_gcode",
                    "arguments": args,
                })),
            };
            let resp = match server.handle_request(req) {
                McpDispatchOutcome::Response(r) => r,
                McpDispatchOutcome::NotificationAccepted => {
                    return Err(StepError::Execution(
                        "MCP verify_gcode returned no JSON-RPC response".to_string(),
                    ));
                }
            };
            if let Some(err) = resp.error {
                return Err(StepError::Execution(format!(
                    "MCP verify_gcode JSON-RPC error: {} ({})",
                    err.message, err.code
                )));
            }
            let result = resp.result.ok_or_else(|| {
                StepError::Execution("MCP verify_gcode missing 'result'".to_string())
            })?;
            let is_err = result
                .get("isError")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let text = result["content"]
                .as_array()
                .and_then(|arr| arr.first())
                .and_then(|c| c.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if is_err {
                return Err(StepError::Execution(format!(
                    "MCP verify_gcode tool error: {text}"
                )));
            }
            let payload: Value = serde_json::from_str(text).map_err(|e| {
                StepError::Execution(format!("MCP verify_gcode returned non-JSON: {e}\n{text}"))
            })?;
            let exit_code = if payload["passed"].as_bool().unwrap_or(false) {
                0
            } else {
                1
            };
            parse_cli_json_observation(&prog.label, &payload, exit_code)
        }
    }
}

fn parse_cli_json_observation(
    label: &str,
    json: &Value,
    exit_code: u8,
) -> Result<BackplotRunObservation, StepError> {
    let passed = json["passed"]
        .as_bool()
        .ok_or_else(|| StepError::Execution("missing 'passed' bool in CLI JSON".to_string()))?;
    if passed && exit_code != 0 {
        return Err(StepError::Assertion(format!(
            "CLI verify-gcode reported passed=true but exited {exit_code}"
        )));
    }
    if !passed && exit_code == 0 {
        return Err(StepError::Assertion(
            "CLI verify-gcode reported passed=false but exited 0".to_string(),
        ));
    }

    let initial_units = match json["parse_summary"]["initial_units"].as_str() {
        Some("in") => UnitsFallback::Inches,
        _ => UnitsFallback::Millimeters,
    };
    let detected_rotary_axis = json["parse_summary"]["detected_rotary_axis"]
        .as_str()
        .and_then(|s| s.chars().next());
    let total_segments = json["parse_summary"]["total_segments"]
        .as_u64()
        .unwrap_or(0) as usize;
    let section_count = json["parse_summary"]["section_count"].as_u64().unwrap_or(0) as usize;
    let tool_numbers_used: Vec<u32> = json["parse_summary"]["tool_numbers_used"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_u64().map(|n| n as u32))
                .collect()
        })
        .unwrap_or_default();
    let stock_source: BackplotStockSource =
        serde_json::from_value(json["resolved_stock"]["source"].clone())
            .unwrap_or(BackplotStockSource::AutoFitFromToolpath);
    let header_tool_numbers: Vec<u32> = json["resolved_tools"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let src: BackplotToolSource =
                        serde_json::from_value(item["source"].clone()).ok()?;
                    (src == BackplotToolSource::HeaderComment)
                        .then(|| item["tool_number"].as_u64().map(|n| n as u32))
                        .flatten()
                })
                .collect()
        })
        .unwrap_or_default();
    let removed_volume_mm3 = json["removed_volume_mm3"].as_f64().unwrap_or(0.0);
    let critical_error_count = json["critical_error_count"].as_u64().unwrap_or(0) as usize;
    let warning_count = json["warning_count"].as_u64().unwrap_or(0) as usize;

    let mut parse_diagnostics = Vec::new();
    if let Some(arr) = json["parse_diagnostics"].as_array() {
        for item in arr {
            let diag: chip_gcode::ParseDiagnostic = serde_json::from_value(item.clone())
                .map_err(|e| StepError::Execution(format!("invalid ParseDiagnostic JSON: {e}")))?;
            parse_diagnostics.push(BackplotParseDiagObs {
                line: diag.line,
                severity: diag.severity,
                kind: diag.kind,
                message: diag.message,
                raw_line: diag.raw_line,
            });
        }
    }

    let mut sim_diagnostics = Vec::new();
    if let Some(arr) = json["diagnostics"].as_array() {
        for item in arr {
            let diag: chip_sim::SimDiagnostic = serde_json::from_value(item.clone())
                .map_err(|e| StepError::Execution(format!("invalid SimDiagnostic JSON: {e}")))?;
            sim_diagnostics.push(BackplotSimDiagObs {
                severity: diag.severity,
                kind: diag.kind,
                source_line: diag.source_line,
                source_gcode: diag.source_gcode,
                location_wcs: diag.location_wcs,
                message: diag.message,
            });
        }
    }

    Ok(BackplotRunObservation {
        label: label.to_string(),
        passed,
        initial_units,
        detected_rotary_axis,
        total_segments,
        section_count,
        tool_numbers_used,
        stock_source,
        header_tool_numbers,
        removed_volume_mm3,
        critical_error_count,
        warning_count,
        parse_diagnostics,
        sim_diagnostics,
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// Given steps
// ─────────────────────────────────────────────────────────────────────────────

fn given_valid_multipass_gcode(world: &mut BddWorld) -> Result<(), StepError> {
    world.simulation.backplot = StandaloneBackplotBddState::default();
    let len_x = world.rng.f64_step("bp_valid_len_x", 28.0, 48.0, 2.0);
    let len_y = world.rng.f64_step("bp_valid_len_y", 16.0, 28.0, 2.0);
    let depth1 = world.rng.f64_step("bp_valid_d1", 1.5, 2.5, 0.5);
    let depth2 = depth1 + world.rng.f64_step("bp_valid_d2_inc", 1.5, 2.5, 0.5);

    let gcode = format!(
        "\
(T1 D=6.0 CR=0. - ZMIN=-{depth2:.2} - flat end mill)
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z15
G0 X0 Y0 Z2
G1 Z-{depth1:.2} F300
G1 X{len_x:.2} Y0 F800
G1 X{len_x:.2} Y{len_y:.2}
G1 X0 Y{len_y:.2}
G1 X0 Y0
G1 Z-{depth2:.2} F300
G1 X{len_x:.2} Y0 F800
G1 X{len_x:.2} Y{len_y:.2}
G0 Z15
M5
M30
"
    );
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: "valid_multipass".to_string(),
            gcode_text: gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        });
    Ok(())
}

fn given_rapid_crash_gcode(world: &mut BddWorld) -> Result<(), StepError> {
    world.simulation.backplot = StandaloneBackplotBddState::default();
    let crash_x = world.rng.f64_step("bp_crash_x", 24.0, 38.0, 2.0);
    let crash_y = world.rng.f64_step("bp_crash_y", 8.0, 18.0, 2.0);
    let crash_z = -world.rng.f64_step("bp_crash_z", 3.5, 6.0, 0.5);

    // Exact 1-based line 8 is the offending G0 rapid plunge into uncut stock.
    let gcode = format!(
        "\
(T1 D=6.0 CR=0. - flat end mill)
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z15
G1 Z-2.0 F300
G1 X18.0 Y0 F800
G0 X{crash_x:.2} Y{crash_y:.2} Z{crash_z:.2}
G0 Z15
M5
M30
"
    );
    world.simulation.backplot.expected_rapid_crash_line = Some(8);
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: "rapid_crash".to_string(),
            gcode_text: gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        });
    Ok(())
}

fn given_target_gouge_gcode(world: &mut BddWorld) -> Result<(), StepError> {
    world.simulation.backplot = StandaloneBackplotBddState::default();
    let part_w = world.rng.f64_step("bp_target_w", 36.0, 44.0, 2.0);
    let part_h = world.rng.f64_step("bp_target_h", 36.0, 44.0, 2.0);
    // Reference 3D part spans [0..part_w] x [0..part_h] x [-12..-2].
    world.simulation.backplot.target_stl_bytes = Some(build_box_stl_bytes(
        [0.0, 0.0, -12.0],
        [part_w, part_h, -2.0],
    ));

    // Plunge cleanly OUTSIDE the part at X=-10, then line 8 cuts horizontally straight into the part at Z=-6!
    let mid_y = 0.5 * part_h;
    let gouge_end_x = 0.65 * part_w;
    let gcode = format!(
        "\
(T1 D=6.0 CR=0. - flat end mill)
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X-10.0 Y{mid_y:.2} Z15
G0 X-10.0 Y{mid_y:.2} Z2
G1 Z-6.0 F300
G1 X{gouge_end_x:.2} Y{mid_y:.2} F600
G0 Z15
M5
M30
"
    );
    world.simulation.backplot.expected_target_gouge_line = Some(8);
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: "target_gouge".to_string(),
            gcode_text: gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        });
    Ok(())
}

fn given_attach_reference_target_model(world: &mut BddWorld) -> Result<(), StepError> {
    if world.simulation.backplot.target_stl_bytes.is_none() {
        return Err(StepError::MissingState(
            "reference 3D target model bytes not prepared".to_string(),
        ));
    }
    world.simulation.backplot.target_attached = true;
    Ok(())
}

fn given_reach_holder_plunge_gcode(world: &mut BddWorld) -> Result<(), StepError> {
    world.simulation.backplot = StandaloneBackplotBddState::default();
    // Single program with 3 distinct offending zones (configured T1: dia=4, flute=6, stickout=10):
    // - Line 7: vertical plunge straight into uncut stock to Z=-7.5 (exceeds max_safe_plunge_depth=6.0 -> UnsafeVerticalPlunge)
    // - Line 10-11: ramped deep cut to Z=-8.0 (exceeds flute 6mm -> FluteLengthExceeded, < stickout 10mm)
    // - Line 12-13: ramped deep cut to Z=-14.0 (exceeds stickout 10mm -> HolderCollision)
    let gcode = "\
( Stock:        X=80.000  Y=60.000  Z=25.000 mm )
( WCS Zero:     Stock Top Front-Left )
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X15 Y45 Z10
G1 Z-7.5 F200
G0 Z10
G0 X15 Y20 Z10
G1 X30 Y20 Z-8.0 F400
G1 X42 Y20 Z-8.0 F600
G1 X54 Y20 Z-14.0 F400
G1 X66 Y20 Z-14.0 F600
G0 Z15
M5
M30
"
    .to_string();

    world.simulation.backplot.expected_unsafe_plunge_lines = vec![7];
    world.simulation.backplot.expected_flute_reach_lines = vec![7, 10, 11, 12, 13];
    world.simulation.backplot.expected_holder_collision_lines = vec![12, 13];
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: "reach_holder_plunge".to_string(),
            gcode_text: gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        });
    Ok(())
}

fn given_finite_flute_stickout_cutter(world: &mut BddWorld) -> Result<(), StepError> {
    world.simulation.backplot.tool_overrides.insert(
        1,
        BackplotToolBinding::Spec {
            diameter_mm: 4.0,
            flute_length_mm: Some(6.0),
            stickout_length_mm: Some(10.0),
            shank_diameter_mm: Some(4.0),
            corner_radius_mm: None,
            is_ball: false,
            is_drill: false,
            is_chamfer: false,
            name: Some("T1 4mm Short-Flute Endmill".to_string()),
        },
    );
    world
        .simulation
        .backplot
        .cli_tool_specs
        .push("T1=flat:4:flute=6:stickout=10:shank=4".to_string());
    Ok(())
}

fn given_valid_diverse_gcode_programs(world: &mut BddWorld) -> Result<(), StepError> {
    world.simulation.backplot = StandaloneBackplotBddState::default();

    // 1. Imperial inch G20 program
    let inch_gcode = "\
(T1 D=0.25 CR=0. - flat end mill)
G90 G20 G17 G54
T1 M6
S10000 M3
G0 X0 Y0 Z0.5
G0 X0 Y0 Z0.1
G1 Z-0.1 F10.0
G1 X1.5 Y0 F30.0
G1 X1.5 Y1.0
G1 X0 Y1.0
G1 X0 Y0
G0 Z0.5
M5
M30
"
    .to_string();

    // 2. Circular arc G2/G3 program
    let arc_gcode = "\
(T1 D=6.0 CR=0. - flat end mill)
G90 G21 G17 G91.1 G54
T1 M6
S12000 M3
G0 X10 Y0 Z15
G0 X10 Y0 Z2
G1 Z-2.0 F300
G3 X0 Y10 I-10 J0 F800
G3 X-10 Y0 R10
G2 X0 Y-10 R10
G0 Z15
M5
M30
"
    .to_string();

    // 3. Canned drilling cycle G83 program
    let drill_gcode = "\
(T1 D=5.0 - twist drill)
G90 G21 G17 G54
T1 M6
S6000 M3
G0 X0 Y0 Z15
G98 G83 X10 Y10 Z-8.0 R2.0 Q2.5 F200
X25 Y10
X40 Y10
G80
G0 Z15
M5
M30
"
    .to_string();

    // 4. 4th-axis rotary A-axis program
    let rotary_gcode = "\
( Stock:        Cyl(X) D=40.000  L=80.000 mm )
( Rotary 4th:   A-Axis (X) | Continuous | Clearance R=25mm )
( Tools Used: )
(   T1: 6mm 6mm Flat Endmill [Stickout: 25mm] )
G90 G94 G17 G21 G54
T1 M6
S12000 M3
G0 X-20 Y0 Z25 A0
G0 X-20 Y0 Z22
G1 Z18 F300
G93
G1 X20 A90 F10.0
G94
G0 Z25
M5
M30
"
    .to_string();

    world.simulation.backplot.pending_programs = vec![
        PendingBackplotProgram {
            label: "imperial_inch".to_string(),
            gcode_text: inch_gcode,
            expected_units: Some(UnitsFallback::Inches),
            expected_rotary_axis: None,
        },
        PendingBackplotProgram {
            label: "circular_arcs".to_string(),
            gcode_text: arc_gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        },
        PendingBackplotProgram {
            label: "canned_drilling".to_string(),
            gcode_text: drill_gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        },
        PendingBackplotProgram {
            label: "rotary_4axis".to_string(),
            gcode_text: rotary_gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: Some('A'),
        },
    ];
    Ok(())
}

fn given_unsupported_and_malformed_arc_gcode(world: &mut BddWorld) -> Result<(), StepError> {
    world.simulation.backplot = StandaloneBackplotBddState::default();
    // Exact 1-based lines:
    // 2: G41 D1 (UnsupportedCode)
    // 3: G92 X0 Y0 (UnsupportedCode)
    // 4: M98 P1000 (UnsupportedCode)
    // 8: G2 X100 Y0 R10 (MalformedArc: radius too small for chord)
    // 9: G2 X20 Y0 I5 J0 R5 (MalformedArc: conflicting IJK and R)
    let gcode = "\
G90 G21 G17 G54
G41 D1
G92 X0 Y0
M98 P1000
S12000 M3
G0 X10 Y0 Z10
G1 Z-1 F300
G2 X100 Y0 R10
G2 X20 Y0 I5 J0 R5
M5
M30
"
    .to_string();
    world.simulation.backplot.expected_unsupported_lines = vec![2, 3, 4];
    world.simulation.backplot.expected_malformed_arc_lines = vec![8, 9];
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: "unsupported_and_malformed".to_string(),
            gcode_text: gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        });
    Ok(())
}

fn given_gui_backplot_loaded_with_diagnostics(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("standalone_backplot_gui_sync")?;
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("open desktop workspace ctx".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;

    let init_name = app.project().project_name.clone();
    let init_dirty = app.is_project_dirty();

    // Line 7: clean cut to X20; Line 8: rapid crash into stock at X32 Y12 Z-4
    let gcode = "\
(T1 D=6.0 CR=0. - flat end mill)
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z15
G1 Z-2.0 F300
G1 X20.0 Y0 F800
G0 X32.0 Y12.0 Z-4.0
G0 Z15
M5
M30
"
    .to_string();

    app.backplot_mut().engine = SimEngineKind::TriDexel;
    app.backplot_mut().backend_choice = SimComputeBackendChoice::Cpu;
    app.open_gcode_backplot_text("gui_sync_diag.nc".to_string(), None, gcode, &ctx);
    if !app.wait_for_backplot_idle(&ctx, Duration::from_secs(30)) {
        return Err(StepError::Execution(
            "GUI backplot worker timed out during setup".to_string(),
        ));
    }

    world.simulation.backplot = StandaloneBackplotBddState {
        gui_crash_line: Some(8),
        gui_other_line: Some(7),
        gui_initial_project_name: Some(init_name),
        gui_initial_project_dirty: Some(init_dirty),
        ..Default::default()
    };
    Ok(())
}

// ─────────────────────────────────────────────────────────────────────────────
// When steps
// ─────────────────────────────────────────────────────────────────────────────

fn when_open_external_gcode_in_backplot_mode(world: &mut BddWorld) -> Result<(), StepError> {
    if world.simulation.backplot.pending_programs.is_empty() {
        return Err(StepError::MissingState(
            "no pending external G-code program to open".to_string(),
        ));
    }
    world.simulation.backplot.opened = true;

    // For loader-only scenarios (Scenario 6 & extended fault Scenario 13, which don't have a
    // separate simulation When step), execute through the active driver immediately so parse
    // diagnostics are populated.
    if !world
        .simulation
        .backplot
        .expected_unsupported_lines
        .is_empty()
        || !world
            .simulation
            .backplot
            .expected_malformed_arc_lines
            .is_empty()
        || !world
            .simulation
            .backplot
            .expected_extended_faults
            .is_empty()
    {
        let prog = world.simulation.backplot.pending_programs[0].clone();
        let overrides = world.simulation.backplot.tool_overrides.clone();
        let cli_tools = world.simulation.backplot.cli_tool_specs.clone();
        let obs = execute_backplot_through_driver(world, &prog, &overrides, &cli_tools, None)?;
        world.simulation.backplot.single_observation = Some(obs);
    }
    Ok(())
}

fn when_run_standalone_volumetric_sim(world: &mut BddWorld) -> Result<(), StepError> {
    if !world.simulation.backplot.opened {
        return Err(StepError::MissingState(
            "external G-code file must be opened in backplot mode first".to_string(),
        ));
    }
    let prog = world
        .simulation
        .backplot
        .pending_programs
        .first()
        .cloned()
        .ok_or_else(|| StepError::MissingState("missing pending G-code program".to_string()))?;
    let overrides = world.simulation.backplot.tool_overrides.clone();
    let cli_tools = world.simulation.backplot.cli_tool_specs.clone();
    let target_bytes = if world.simulation.backplot.target_attached {
        world.simulation.backplot.target_stl_bytes.clone()
    } else {
        None
    };

    let obs = execute_backplot_through_driver(
        world,
        &prog,
        &overrides,
        &cli_tools,
        target_bytes.as_deref(),
    )?;
    world.simulation.backplot.single_observation = Some(obs);
    Ok(())
}

fn when_run_standalone_sim_across_all_programs(world: &mut BddWorld) -> Result<(), StepError> {
    let programs = world.simulation.backplot.pending_programs.clone();
    if programs.is_empty() {
        return Err(StepError::MissingState(
            "no pending external G-code programs".to_string(),
        ));
    }
    let overrides = world.simulation.backplot.tool_overrides.clone();
    let cli_tools = world.simulation.backplot.cli_tool_specs.clone();
    let mut results = Vec::with_capacity(programs.len());
    for prog in programs {
        let obs = execute_backplot_through_driver(world, &prog, &overrides, &cli_tools, None)?;
        results.push((prog, obs));
    }
    world.simulation.backplot.batch_observations = results;
    Ok(())
}

fn when_select_diag_and_pick_line_in_gui_backplot(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("select_backplot_diag_and_pick_line")?;
    let expected_diag_line = world
        .simulation
        .backplot
        .gui_crash_line
        .ok_or_else(|| StepError::MissingState("missing gui_crash_line".to_string()))?;
    let expected_picked_line = world
        .simulation
        .backplot
        .gui_other_line
        .ok_or_else(|| StepError::MissingState("missing gui_other_line".to_string()))?;
    let init_name = world
        .simulation
        .backplot
        .gui_initial_project_name
        .clone()
        .unwrap_or_default();
    let init_dirty = world
        .simulation
        .backplot
        .gui_initial_project_dirty
        .unwrap_or(false);

    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("open desktop workspace ctx".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;

    let rep = app
        .backplot()
        .last_report
        .clone()
        .ok_or_else(|| StepError::MissingState("missing backplot report in GUI".to_string()))?;
    let sim = rep
        .sim_result
        .as_ref()
        .ok_or_else(|| StepError::MissingState("missing sim_result in GUI backplot".to_string()))?;
    let crash_diag = sim
        .diagnostics
        .iter()
        .find(|d| d.kind == SimIssueKind::RapidIntoStock)
        .cloned()
        .ok_or_else(|| StepError::Assertion("expected RapidIntoStock diagnostic".to_string()))?;

    let expected_diag_tip_wcs = sim
        .timeline
        .sample_at_time(crash_diag.timeline_time_sec)
        .map(|s| s.tip_pos_wcs)
        .ok_or_else(|| {
            StepError::Execution("failed to sample crash diagnostic time".to_string())
        })?;
    let picked_time = sim
        .timeline
        .first_time_for_source_line(expected_picked_line)
        .ok_or_else(|| {
            StepError::Execution(format!(
                "no timeline span for picked line {expected_picked_line}"
            ))
        })?;
    let expected_picked_tip_wcs = sim
        .timeline
        .sample_at_time(picked_time)
        .map(|s| s.tip_pos_wcs)
        .ok_or_else(|| StepError::Execution("failed to sample picked line time".to_string()))?;

    // 1. Select crash diagnostic & render G-Code Preview frame
    app.jump_to_backplot_diagnostic(&crash_diag);
    let diag_active_line = app.backplot().active_line;
    let diag_cutter_tip_wcs = app.backplot().active_cutter_tip_wcs();
    let preview_highlighted_diag_line =
        render_preview_contains_active_line(&ctx, app, expected_diag_line);

    // 2. Pick another G-code line & render G-Code Preview frame
    app.jump_to_backplot_line(expected_picked_line);
    let picked_active_line = app.backplot().active_line;
    let picked_cutter_tip_wcs = app.backplot().active_cutter_tip_wcs();
    let preview_highlighted_picked_line =
        render_preview_contains_active_line(&ctx, app, expected_picked_line);

    let project_unmutated =
        app.project().project_name == init_name && app.is_project_dirty() == init_dirty;

    world.simulation.backplot.gui_sync_obs = Some(BackplotGuiSyncObservation {
        expected_diag_line,
        expected_picked_line,
        diag_active_line,
        picked_active_line,
        diag_cutter_tip_wcs,
        picked_cutter_tip_wcs,
        expected_diag_tip_wcs,
        expected_picked_tip_wcs,
        preview_highlighted_diag_line,
        preview_highlighted_picked_line,
        project_unmutated,
    });
    Ok(())
}

fn render_preview_contains_active_line(
    ctx: &egui::Context,
    app: &mut ChipCutterApp,
    line: usize,
) -> bool {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 500.0));
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = show_backplot_gcode_preview_ui(ui, app.backplot_mut());
            });
        },
    );
    out.textures_delta.clear();
    let expected_header = format!("Active: Line {line}");
    let mut found = false;
    fn scan(shape: &egui::Shape, needle: &str, found: &mut bool) {
        match shape {
            egui::Shape::Text(ts) => {
                if ts.galley.text().contains(needle) {
                    *found = true;
                }
            }
            egui::Shape::Vec(v) => {
                for s in v {
                    scan(s, needle, found);
                }
            }
            _ => {}
        }
    }
    for cs in &out.shapes {
        scan(&cs.shape, &expected_header, &mut found);
    }
    found
}

// ─────────────────────────────────────────────────────────────────────────────
// Pure Rule 4 verifiers (independently unit-tested with negative tests!)
// ─────────────────────────────────────────────────────────────────────────────

pub fn verify_backplot_material_removed(obs: &BackplotRunObservation) -> Result<(), StepError> {
    if obs.total_segments == 0 {
        return Err(StepError::Assertion(format!(
            "backplot '{}' produced 0 motion segments",
            obs.label
        )));
    }
    if obs.removed_volume_mm3 <= 1.0 {
        return Err(StepError::Assertion(format!(
            "backplot '{}' removed insufficient stock volume ({:.3} mm^3 <= 1.0 mm^3)",
            obs.label, obs.removed_volume_mm3
        )));
    }
    Ok(())
}

pub fn verify_backplot_zero_critical_crashes(
    obs: &BackplotRunObservation,
) -> Result<(), StepError> {
    if !obs.passed || obs.critical_error_count > 0 {
        return Err(StepError::Assertion(format!(
            "backplot '{}' expected 0 critical crashes and passed=true, got passed={}, critical_error_count={}, sim_diags={:?}",
            obs.label, obs.passed, obs.critical_error_count, obs.sim_diagnostics
        )));
    }
    Ok(())
}

pub fn verify_backplot_critical_kind_present(
    obs: &BackplotRunObservation,
    kind: SimIssueKind,
) -> Result<(), StepError> {
    if obs.passed {
        return Err(StepError::Assertion(format!(
            "backplot '{}' must fail when {:?} occurs",
            obs.label, kind
        )));
    }
    let found = obs
        .sim_diagnostics
        .iter()
        .any(|d| d.kind == kind && d.severity == SimSeverity::CriticalError);
    if !found {
        return Err(StepError::Assertion(format!(
            "backplot '{}' missing critical {:?} diagnostic (got {:?})",
            obs.label, kind, obs.sim_diagnostics
        )));
    }
    Ok(())
}

pub fn verify_backplot_diagnostic_exact_line(
    obs: &BackplotRunObservation,
    kind: SimIssueKind,
    allowed_lines: &[usize],
) -> Result<(), StepError> {
    let matching: Vec<&BackplotSimDiagObs> = obs
        .sim_diagnostics
        .iter()
        .filter(|d| d.kind == kind)
        .collect();
    if matching.is_empty() {
        return Err(StepError::Assertion(format!(
            "backplot '{}' has no {:?} diagnostic to check line number",
            obs.label, kind
        )));
    }
    let hit = matching
        .iter()
        .any(|d| d.source_line.is_some_and(|ln| allowed_lines.contains(&ln)));
    if !hit {
        let got: Vec<Option<usize>> = matching.iter().map(|d| d.source_line).collect();
        return Err(StepError::Assertion(format!(
            "backplot '{}' {:?} expected source_line in {:?}, got {:?}",
            obs.label, kind, allowed_lines, got
        )));
    }
    Ok(())
}

pub fn verify_backplot_flute_holder_plunge_present(
    obs: &BackplotRunObservation,
) -> Result<(), StepError> {
    for required in [
        SimIssueKind::FluteLengthExceeded,
        SimIssueKind::HolderCollision,
        SimIssueKind::UnsafeVerticalPlunge,
    ] {
        if !obs.sim_diagnostics.iter().any(|d| d.kind == required) {
            return Err(StepError::Assertion(format!(
                "backplot '{}' missing {:?} diagnostic (got {:?})",
                obs.label, required, obs.sim_diagnostics
            )));
        }
    }
    Ok(())
}

pub fn verify_backplot_diverse_program_accuracy(
    batch: &[(PendingBackplotProgram, BackplotRunObservation)],
) -> Result<(), StepError> {
    if batch.len() < 4 {
        return Err(StepError::Assertion(format!(
            "expected at least 4 diverse programs, got {}",
            batch.len()
        )));
    }
    for (prog, obs) in batch {
        if let Some(exp_u) = prog.expected_units
            && obs.initial_units != exp_u
        {
            return Err(StepError::Assertion(format!(
                "program '{}' expected initial units {:?}, got {:?}",
                prog.label, exp_u, obs.initial_units
            )));
        }
        if prog.expected_rotary_axis != obs.detected_rotary_axis {
            return Err(StepError::Assertion(format!(
                "program '{}' expected rotary axis {:?}, got {:?}",
                prog.label, prog.expected_rotary_axis, obs.detected_rotary_axis
            )));
        }
        verify_backplot_material_removed(obs)?;
    }
    Ok(())
}

pub fn verify_backplot_unsupported_and_malformed_diagnostics(
    obs: &BackplotRunObservation,
    expected_unsupported_lines: &[usize],
    expected_malformed_arc_lines: &[usize],
) -> Result<(), StepError> {
    if obs.passed {
        return Err(StepError::Assertion(
            "program with unsupported codes & malformed arcs must not pass".to_string(),
        ));
    }
    for &ln in expected_unsupported_lines {
        let found = obs.parse_diagnostics.iter().any(|d| {
            d.line == ln
                && d.severity == ParseSeverity::Error
                && d.kind == ParseDiagnosticKind::UnsupportedCode
        });
        if !found {
            return Err(StepError::Assertion(format!(
                "missing UnsupportedCode error diagnostic on line {ln} (got {:?})",
                obs.parse_diagnostics
            )));
        }
    }
    for &ln in expected_malformed_arc_lines {
        let found = obs.parse_diagnostics.iter().any(|d| {
            d.line == ln
                && d.severity == ParseSeverity::Error
                && d.kind == ParseDiagnosticKind::MalformedArc
        });
        if !found {
            return Err(StepError::Assertion(format!(
                "missing MalformedArc error diagnostic on line {ln} (got {:?})",
                obs.parse_diagnostics
            )));
        }
    }
    Ok(())
}

pub fn verify_backplot_gui_cutter_sync(obs: &BackplotGuiSyncObservation) -> Result<(), StepError> {
    if !obs.project_unmutated {
        return Err(StepError::Assertion(
            "standalone backplot mode must not mutate or dirty the open CAM project".to_string(),
        ));
    }
    let diag_tip = obs.diag_cutter_tip_wcs.ok_or_else(|| {
        StepError::Assertion("missing 3D cutter tip after selecting crash diagnostic".to_string())
    })?;
    let picked_tip = obs.picked_cutter_tip_wcs.ok_or_else(|| {
        StepError::Assertion("missing 3D cutter tip after picking G-code line".to_string())
    })?;
    if (diag_tip - obs.expected_diag_tip_wcs).length() > 0.25 {
        return Err(StepError::Assertion(format!(
            "cutter tip after selecting diagnostic ({diag_tip:?}) did not match expected ({:?})",
            obs.expected_diag_tip_wcs
        )));
    }
    if (picked_tip - obs.expected_picked_tip_wcs).length() > 0.25 {
        return Err(StepError::Assertion(format!(
            "cutter tip after picking line ({picked_tip:?}) did not match expected ({:?})",
            obs.expected_picked_tip_wcs
        )));
    }
    if (picked_tip - diag_tip).length() <= 1e-3 {
        return Err(StepError::Assertion(
            "3D cutter position did not change between distinct diagnostic and picked lines"
                .to_string(),
        ));
    }
    Ok(())
}

pub fn verify_backplot_gui_line_highlight(
    obs: &BackplotGuiSyncObservation,
) -> Result<(), StepError> {
    if obs.diag_active_line != Some(obs.expected_diag_line) {
        return Err(StepError::Assertion(format!(
            "active line after diagnostic jump expected {:?}, got {:?}",
            Some(obs.expected_diag_line),
            obs.diag_active_line
        )));
    }
    if obs.picked_active_line != Some(obs.expected_picked_line) {
        return Err(StepError::Assertion(format!(
            "active line after picking line expected {:?}, got {:?}",
            Some(obs.expected_picked_line),
            obs.picked_active_line
        )));
    }
    if !obs.preview_highlighted_diag_line || !obs.preview_highlighted_picked_line {
        return Err(StepError::Assertion(format!(
            "G-Code Preview did not highlight active lines (diag={}, picked={})",
            obs.preview_highlighted_diag_line, obs.preview_highlighted_picked_line
        )));
    }
    Ok(())
}

// ─────────────────────────────────────────────────────────────────────────────
// Then steps
// ─────────────────────────────────────────────────────────────────────────────

fn require_single_obs(world: &BddWorld) -> Result<&BackplotRunObservation, StepError> {
    world
        .simulation
        .backplot
        .single_observation
        .as_ref()
        .ok_or_else(|| {
            StepError::MissingState("missing standalone backplot observation".to_string())
        })
}

fn then_removes_material_along_passes(world: &mut BddWorld) -> Result<(), StepError> {
    verify_backplot_material_removed(require_single_obs(world)?)
}

fn then_reports_zero_critical_crashes(world: &mut BddWorld) -> Result<(), StepError> {
    verify_backplot_zero_critical_crashes(require_single_obs(world)?)
}

fn then_reports_critical_rapid_crash(world: &mut BddWorld) -> Result<(), StepError> {
    verify_backplot_critical_kind_present(require_single_obs(world)?, SimIssueKind::RapidIntoStock)
}

fn then_rapid_crash_has_exact_line(world: &mut BddWorld) -> Result<(), StepError> {
    let ln = world
        .simulation
        .backplot
        .expected_rapid_crash_line
        .ok_or_else(|| StepError::MissingState("expected_rapid_crash_line".to_string()))?;
    verify_backplot_diagnostic_exact_line(
        require_single_obs(world)?,
        SimIssueKind::RapidIntoStock,
        &[ln],
    )
}

fn then_reports_critical_target_gouge(world: &mut BddWorld) -> Result<(), StepError> {
    verify_backplot_critical_kind_present(
        require_single_obs(world)?,
        SimIssueKind::TargetModelGouge,
    )
}

fn then_target_gouge_has_exact_line(world: &mut BddWorld) -> Result<(), StepError> {
    let ln = world
        .simulation
        .backplot
        .expected_target_gouge_line
        .ok_or_else(|| StepError::MissingState("expected_target_gouge_line".to_string()))?;
    verify_backplot_diagnostic_exact_line(
        require_single_obs(world)?,
        SimIssueKind::TargetModelGouge,
        &[ln],
    )
}

fn then_reports_flute_holder_plunge_diagnostics(world: &mut BddWorld) -> Result<(), StepError> {
    verify_backplot_flute_holder_plunge_present(require_single_obs(world)?)
}

fn then_every_hazard_has_exact_line(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = require_single_obs(world)?;
    verify_backplot_diagnostic_exact_line(
        obs,
        SimIssueKind::FluteLengthExceeded,
        &world.simulation.backplot.expected_flute_reach_lines,
    )?;
    verify_backplot_diagnostic_exact_line(
        obs,
        SimIssueKind::HolderCollision,
        &world.simulation.backplot.expected_holder_collision_lines,
    )?;
    verify_backplot_diagnostic_exact_line(
        obs,
        SimIssueKind::UnsafeVerticalPlunge,
        &world.simulation.backplot.expected_unsafe_plunge_lines,
    )
}

fn then_each_program_backplots_accurately(world: &mut BddWorld) -> Result<(), StepError> {
    verify_backplot_diverse_program_accuracy(&world.simulation.backplot.batch_observations)
}

fn then_zero_critical_crashes_for_every_program(world: &mut BddWorld) -> Result<(), StepError> {
    if world.simulation.backplot.batch_observations.is_empty() {
        return Err(StepError::MissingState(
            "missing batch backplot observations".to_string(),
        ));
    }
    for (_, obs) in &world.simulation.backplot.batch_observations {
        verify_backplot_zero_critical_crashes(obs)?;
    }
    Ok(())
}

fn then_loader_surfaces_unsupported_and_malformed_diags(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let obs = require_single_obs(world)?;
    verify_backplot_unsupported_and_malformed_diagnostics(
        obs,
        &world.simulation.backplot.expected_unsupported_lines,
        &world.simulation.backplot.expected_malformed_arc_lines,
    )
}

fn then_no_unsupported_or_malformed_silently_ignored(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let obs = require_single_obs(world)?;
    let expected_total = world.simulation.backplot.expected_unsupported_lines.len()
        + world.simulation.backplot.expected_malformed_arc_lines.len();
    let actual_total = obs
        .parse_diagnostics
        .iter()
        .filter(|d| {
            d.severity == ParseSeverity::Error
                && matches!(
                    d.kind,
                    ParseDiagnosticKind::UnsupportedCode | ParseDiagnosticKind::MalformedArc
                )
        })
        .count();
    if actual_total < expected_total {
        return Err(StepError::Assertion(format!(
            "expected at least {expected_total} unsupported/malformed error diagnostics, got {actual_total}"
        )));
    }
    Ok(())
}

fn then_gui_cutter_synchronizes_to_selected_move(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .simulation
        .backplot
        .gui_sync_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("missing gui_sync_obs".to_string()))?;
    verify_backplot_gui_cutter_sync(obs)
}

fn then_gui_active_line_highlighted(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .simulation
        .backplot
        .gui_sync_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("missing gui_sync_obs".to_string()))?;
    verify_backplot_gui_line_highlight(obs)
}
