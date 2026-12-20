//! Measurement, tool-reach, Machinability Advisor, feeds/speeds calculator, material preset
//! workflow, global tool library, and built-in post/machine read-only guard MCP driver
//! implementations.

use std::path::Path;

use chip_cad::{CadDocument, EdgeId, FaceId, MeasurementResult};
use chip_cam::{
    OperationKind, OperationStatus, ReachAnalysisResult, ReachHighlightEdge, ReachHighlightFace,
};
use chip_machines::MachineDefinition;
use chip_mcp::catalog::resources::{URI_MACHINES, URI_POSTS};
use chip_post::{PostError, PostProfile};
use chip_project::{ProjectDocument, ProjectMachinabilityReport};
use chip_tools::{ChipThinningHint, CutterGeometry, CuttingPreset, Tool};
use serde_json::{Value, json};

use crate::{
    driver::{
        DriverAdvisorFixOutcome, DriverFeedsCalcRequest, DriverFeedsCalcResult,
        DriverGlobalToolCatalogView, DriverGlobalToolEntry, DriverMachineProfileAction,
        DriverPostProfileAction, TempWorkspacePool,
        mcp::{
            McpDriver, McpSession, error_payload_text,
            json_dto::{
                ReachReportMcpJson, ValidateReportMcpJson, parse_reach_issue_kind,
                parse_reach_severity,
            },
            machine_mcp_arg, require_model_bytes, require_project_model_bytes, setup_id_at,
        },
    },
    registry::StepError,
};

fn op_kind_mcp_strategy(kind: OperationKind) -> Result<&'static str, StepError> {
    match kind {
        OperationKind::Pocket2D => Ok("pocket_2d"),
        OperationKind::Adaptive3D => Ok("adaptive_2d"),
        OperationKind::Contour2D => Ok("contour_2d"),
        other => Err(StepError::Execution(format!(
            "unsupported MCP op strategy for {other:?}"
        ))),
    }
}

impl McpDriver {
    fn run_measure_mcp(
        &mut self,
        prefix: &str,
        action: &str,
        model_bytes: Option<(&str, &[u8])>,
        mode: &str,
        face_a: FaceId,
        face_b: Option<FaceId>,
    ) -> Result<MeasurementResult, StepError> {
        let (name, bytes) = require_model_bytes(model_bytes, action)?;
        let dir = self.alloc_workspace(prefix)?;
        let cfg_dir = dir.join("cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let model_path = TempWorkspacePool::write_file(&dir, name, bytes)?;

        let mut session = McpSession::start(None, Some(cfg_dir), true)?;
        let mut args = json!({
            "mode": mode,
            "path": model_path.display().to_string(),
            "face_a": face_a.0,
        });
        if let Some(fb) = face_b
            && let Some(obj) = args.as_object_mut()
        {
            obj.insert("face_b".to_string(), json!(fb.0));
        }
        let payload = session.call_tool_ok("measure", args)?;
        serde_json::from_value(payload["measurement"].clone()).map_err(|e| {
            StepError::Assertion(format!(
                "deserialize MCP `measure` ({mode}) MeasurementResult: {e}\npayload: {payload}"
            ))
        })
    }

    pub(super) fn measure_single_bore_impl(
        &mut self,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_id: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        self.run_measure_mcp(
            "bdd_mcp_measure_bore",
            "measure_single_bore",
            model_bytes,
            "bore",
            face_id,
            None,
        )
    }

    pub(super) fn measure_bore_pair_impl(
        &mut self,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_a: FaceId,
        face_b: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        self.run_measure_mcp(
            "bdd_mcp_measure_bores",
            "measure_bore_pair",
            model_bytes,
            "bores",
            face_a,
            Some(face_b),
        )
    }

    pub(super) fn measure_face_pair_impl(
        &mut self,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_a: FaceId,
        face_b: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        self.run_measure_mcp(
            "bdd_mcp_measure_faces",
            "measure_face_pair",
            model_bytes,
            "faces",
            face_a,
            Some(face_b),
        )
    }

    pub(super) fn analyze_tool_reach_impl(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        tool: &Tool,
    ) -> Result<ReachAnalysisResult, StepError> {
        require_project_model_bytes(project, model_bytes, None, "analyze_tool_reach")?;
        let mut proj_copy = project.clone();
        proj_copy.ensure_tool_embedded(tool);
        let setup_id = setup_id_at(&proj_copy, setup_idx)?;
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_reach", &proj_copy, model_bytes, None)?;

        let parsed: ReachReportMcpJson = session.call_tool_typed(
            "reach_analyze",
            json!({ "setup": setup_id, "tool": tool.id.0 }),
        )?;
        Ok(ReachAnalysisResult {
            tool_name: parsed.tool_name,
            tool_diameter_mm: parsed.tool_diameter_mm,
            tool_flute_length_mm: parsed.tool_flute_length_mm,
            tool_effective_reach_mm: parsed.tool_effective_reach_mm,
            tool_stickout_length_mm: parsed.tool_stickout_length_mm,
            min_internal_radius_mm: parsed.min_internal_radius_mm,
            has_sharp_internal_corners: parsed.has_sharp_internal_corners,
            max_feature_depth_mm: parsed.max_feature_depth_mm,
            amber_count: parsed.amber_count,
            crimson_count: parsed.crimson_count,
            tight_corner_count: parsed.tight_corner_count,
            narrow_slot_count: parsed.narrow_slot_count,
            flute_exceeded_count: parsed.flute_exceeded_count,
            stickout_exceeded_count: parsed.stickout_exceeded_count,
            highlight_faces: parsed
                .face_issues
                .into_iter()
                .map(|f| ReachHighlightFace {
                    face_id: f.face_id.map(FaceId),
                    kind: parse_reach_issue_kind(&f.kind),
                    severity: parse_reach_severity(&f.severity),
                    triangles_world: Vec::new(),
                    measured_value_mm: f.measured_value_mm,
                    limit_value_mm: f.limit_value_mm,
                    detail: f.detail,
                })
                .collect(),
            highlight_edges: parsed
                .edge_issues
                .into_iter()
                .map(|e| ReachHighlightEdge {
                    edge_id: e.edge_id.map(EdgeId),
                    kind: parse_reach_issue_kind(&e.kind),
                    severity: parse_reach_severity(&e.severity),
                    segments_world: Vec::new(),
                    measured_value_mm: e.measured_value_mm,
                    limit_value_mm: e.limit_value_mm,
                    detail: e.detail,
                })
                .collect(),
        })
    }

    pub(super) fn analyze_machinability_impl(
        &mut self,
        project: &ProjectDocument,
        machine: &MachineDefinition,
        _cad_doc: Option<&CadDocument>,
    ) -> Result<ProjectMachinabilityReport, StepError> {
        let (dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_physics", project, None, None)?;
        let machine_arg = machine_mcp_arg(&dir, machine, "physics")?;

        // 1. Validate with `physics: true` (non-strict)
        let non_strict: ValidateReportMcpJson = session.call_tool_typed(
            "validate",
            json!({ "machine": machine_arg, "physics": true }),
        )?;
        if non_strict.physics.is_none() {
            return Err(StepError::Assertion(
                "MCP `validate(physics=true)` omitted `physics` payload".to_string(),
            ));
        }

        // 2. Validate with `strict_physics: true`
        let strict: ValidateReportMcpJson = session.call_tool_typed(
            "validate",
            json!({ "machine": machine_arg, "strict_physics": true }),
        )?;
        let physics = strict.physics.ok_or_else(|| {
            StepError::Assertion(
                "MCP `validate(strict_physics=true)` omitted `physics` payload".to_string(),
            )
        })?;
        let expect_strict_pass = physics.critical_count == 0;
        if strict.passed != expect_strict_pass {
            return Err(StepError::Assertion(format!(
                "MCP `validate(strict_physics=true)` passed={} inconsistent with critical_count={}",
                strict.passed, physics.critical_count
            )));
        }
        Ok(physics)
    }

    pub(super) fn apply_machinability_fixes_impl(
        &mut self,
        project: &mut ProjectDocument,
        machine: &MachineDefinition,
        _cad_doc: Option<&CadDocument>,
        model_bytes: Option<(&str, &[u8])>,
        apply_all: bool,
    ) -> Result<DriverAdvisorFixOutcome, StepError> {
        let (dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_advisor_fix", project, model_bytes, None)?;
        let machine_arg = machine_mcp_arg(&dir, machine, "advisor fix")?;

        let check_val = session.call_tool_ok("advisor_check", json!({ "machine": machine_arg }))?;
        let before: ProjectMachinabilityReport =
            serde_json::from_value(check_val["report"].clone()).map_err(|e| {
                StepError::Assertion(format!("parse MCP `advisor_check` report: {e}"))
            })?;

        let fix_val = session.call_tool_ok(
            "advisor_fix",
            json!({ "machine": machine_arg, "all": apply_all }),
        )?;
        let applied_count = fix_val["applied_count"].as_u64().unwrap_or(0) as usize;
        let after: ProjectMachinabilityReport =
            serde_json::from_value(fix_val["after_report"].clone()).map_err(|e| {
                StepError::Assertion(format!("parse MCP `advisor_fix` after_report: {e}"))
            })?;

        *project = session.read_project_manifest()?;
        Ok(DriverAdvisorFixOutcome {
            before,
            after,
            applied_count,
        })
    }

    pub(super) fn calculate_feeds_and_speeds_impl(
        &mut self,
        req: &DriverFeedsCalcRequest,
    ) -> Result<DriverFeedsCalcResult, StepError> {
        let cfg_dir = self.alloc_config_dir("bdd_mcp_tools_calc")?;
        let mut session = McpSession::start(None, Some(cfg_dir), true)?;

        let run_calc = |sess: &mut McpSession, extra: Value| -> Result<Value, StepError> {
            let mut body = json!({
                "diameter_mm": req.diameter_mm,
                "flutes": req.flutes,
            });
            if let (Some(b), Value::Object(e)) = (body.as_object_mut(), extra) {
                for (k, v) in e {
                    b.insert(k, v);
                }
            }
            sess.call_tool_ok("tools_calc", body)
        };

        let to_preset = |c: &Value| CuttingPreset {
            id: "mcp_calc".to_string(),
            name: "MCP Calc".to_string(),
            material: "Aluminum 6061".to_string(),
            material_id: None,
            spindle_rpm: c["rpm"].as_f64().unwrap_or(0.0),
            surface_speed_m_min: c["surface_speed_m_min"].as_f64().unwrap_or(0.0),
            chipload_mm_tooth: c["chipload_mm"].as_f64().unwrap_or(0.0),
            cutting_feed_mm_min: c["feed_mm_min"].as_f64().unwrap_or(0.0),
            lead_feed_mm_min: c["lead_feed_mm_min"].as_f64().unwrap_or(0.0),
            ramp_feed_mm_min: c["ramp_feed_mm_min"].as_f64().unwrap_or(0.0),
            plunge_feed_mm_min: c["plunge_feed_mm_min"].as_f64().unwrap_or(0.0),
            default_stepdown_mm: req.diameter_mm * 0.5,
            default_stepover_mm: req.stepover_mm,
            optimal_load_mm: None,
            coolant_override: None,
        };

        let base = run_calc(
            &mut session,
            json!({
                "surface_speed_m_min": req.vc_initial_m_min,
                "chipload_mm": req.fz_initial_mm_tooth,
                "ae_mm": req.stepover_mm,
                "max_thinning_mult": 2.5,
            }),
        )?;
        let no_thin = run_calc(
            &mut session,
            json!({
                "surface_speed_m_min": req.vc_initial_m_min,
                "chipload_mm": req.fz_initial_mm_tooth,
                "ae_mm": req.diameter_mm * 0.55,
                "max_thinning_mult": 2.5,
            }),
        )?;
        let vc_lock = run_calc(
            &mut session,
            json!({
                "surface_speed_m_min": req.vc_updated_m_min,
                "chipload_mm": req.fz_initial_mm_tooth,
            }),
        )?;
        let base_feed = base["feed_mm_min"].as_f64().unwrap_or(100.0);
        let vc_unlock = run_calc(
            &mut session,
            json!({
                "surface_speed_m_min": req.vc_updated_m_min,
                "feed_mm_min": base_feed,
            }),
        )?;
        let rpm_upd = run_calc(
            &mut session,
            json!({
                "rpm": req.rpm_updated,
                "chipload_mm": req.fz_initial_mm_tooth,
            }),
        )?;
        let fz_upd = run_calc(
            &mut session,
            json!({
                "surface_speed_m_min": req.vc_initial_m_min,
                "chipload_mm": req.fz_updated_mm_tooth,
            }),
        )?;
        let vf_upd = run_calc(
            &mut session,
            json!({
                "surface_speed_m_min": req.vc_initial_m_min,
                "feed_mm_min": req.vf_updated_mm_min,
            }),
        )?;

        let to_thinning_hint = |c: &Value| {
            let ct = c.get("chip_thinning")?;
            if ct["thinning_active"].as_bool() == Some(true) {
                Some(ChipThinningHint {
                    thickness_ratio: ct["thickness_ratio"].as_f64().unwrap_or(1.0),
                    actual_hex_mm: ct["actual_hex_mm"].as_f64().unwrap_or(0.0),
                    compensated_feed_mm_min: ct["uncapped_hint_feed_mm_min"]
                        .as_f64()
                        .unwrap_or(0.0),
                })
            } else {
                None
            }
        };
        let adaptive_feed = base["chip_thinning"]["compensated_feed_mm_min"]
            .as_f64()
            .unwrap_or(base_feed);

        Ok(DriverFeedsCalcResult {
            preset_after_vc_lock: to_preset(&vc_lock),
            preset_after_vc_unlock: to_preset(&vc_unlock),
            preset_after_rpm: to_preset(&rpm_upd),
            preset_after_fz: to_preset(&fz_upd),
            preset_after_vf: to_preset(&vf_upd),
            thinning_hint: to_thinning_hint(&base),
            no_thinning_hint: to_thinning_hint(&no_thin),
            adaptive_feed,
        })
    }

    pub(super) fn match_material_preset_impl(
        &mut self,
        tool: &Tool,
        material_id: &str,
    ) -> Result<Option<String>, StepError> {
        let mut proj = ProjectDocument::new("MCP Preset Match Temp");
        proj.ensure_tool_embedded(tool);
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_match_preset", &proj, None, None)?;
        let payload = session.call_tool_ok(
            "tools_match_preset",
            json!({ "tool": tool.id.0, "material": material_id }),
        )?;
        Ok(payload["matched_preset"]["preset"]["id"]
            .as_str()
            .map(ToOwned::to_owned))
    }

    pub(super) fn run_post_profile_action_impl(
        &mut self,
        config_dir: &Path,
        action: DriverPostProfileAction<'_>,
    ) -> Result<Result<(), PostError>, StepError> {
        let mut session = McpSession::start(None, Some(config_dir.to_path_buf()), true)?;
        let (args, id) = match action {
            DriverPostProfileAction::Clone {
                source,
                target_id,
                target_name,
            } => (
                json!({
                    "action": "clone",
                    "id": source.id,
                    "new_id": target_id,
                    "name": target_name,
                }),
                target_id,
            ),
            DriverPostProfileAction::EditCoordDecimals {
                profile,
                coord_decimals,
            } => (
                json!({
                    "action": "edit",
                    "id": profile.id,
                    "coord_decimals": coord_decimals,
                }),
                profile.id.as_str(),
            ),
            DriverPostProfileAction::Delete { id } => (json!({ "action": "delete", "id": id }), id),
            DriverPostProfileAction::Export { id, dest } => (
                json!({
                    "action": "export",
                    "id": id,
                    "path": dest.to_string_lossy(),
                }),
                id,
            ),
            DriverPostProfileAction::Import { src } => (
                json!({
                    "action": "import",
                    "path": src.to_string_lossy(),
                }),
                "import",
            ),
        };
        let (is_err, payload) = session.call_tool("posts_manage", args)?;
        if !is_err {
            return Ok(Ok(()));
        }
        let msg = error_payload_text(&payload);
        let low = msg.to_ascii_lowercase();
        if low.contains("built-in") || low.contains("read-only") || low.contains("readonly") {
            Ok(Err(PostError::BuiltInReadOnly { id: id.to_string() }))
        } else {
            Ok(Err(PostError::UnknownProfile { id_or_path: msg }))
        }
    }

    pub(super) fn list_post_profiles_impl(
        &mut self,
        config_dir: &Path,
    ) -> Result<Vec<PostProfile>, StepError> {
        let mut session = McpSession::start(None, Some(config_dir.to_path_buf()), true)?;
        // Exercise both `posts_manage(list)` tool and `chipcutter://posts` resource!
        let _ = session.call_tool_ok("posts_manage", json!({ "action": "list" }))?;
        session.read_resource_json(URI_POSTS)
    }

    pub(super) fn run_machine_profile_action_impl(
        &mut self,
        config_dir: &Path,
        action: DriverMachineProfileAction<'_>,
    ) -> Result<Result<(), String>, StepError> {
        let mut session = McpSession::start(None, Some(config_dir.to_path_buf()), true)?;
        let (args, id) = match action {
            DriverMachineProfileAction::Clone {
                source,
                target_id,
                target_name,
            } => (
                json!({
                    "action": "clone",
                    "id": source.id,
                    "new_id": target_id,
                    "name": target_name,
                }),
                target_id,
            ),
            DriverMachineProfileAction::EditXTravel {
                machine,
                x_travel_mm,
            } => (
                json!({
                    "action": "edit",
                    "id": machine.id,
                    "travel_x_mm": x_travel_mm,
                }),
                machine.id.as_str(),
            ),
            DriverMachineProfileAction::Delete { id } => {
                (json!({ "action": "delete", "id": id }), id)
            }
            DriverMachineProfileAction::Export { id, dest } => (
                json!({
                    "action": "export",
                    "id": id,
                    "path": dest.to_string_lossy(),
                }),
                id,
            ),
            DriverMachineProfileAction::Import { src } => (
                json!({
                    "action": "import",
                    "path": src.to_string_lossy(),
                }),
                "import",
            ),
        };
        let (is_err, payload) = session.call_tool("machines_manage", args)?;
        if !is_err {
            return Ok(Ok(()));
        }
        let msg = error_payload_text(&payload);
        let low = msg.to_ascii_lowercase();
        if low.contains("built-in") || low.contains("read-only") || low.contains("readonly") {
            Ok(Err(format!("BuiltInReadOnly:{id}")))
        } else {
            Ok(Err(format!("Unexpected:{msg}")))
        }
    }

    pub(super) fn list_machine_profiles_impl(
        &mut self,
        config_dir: &Path,
    ) -> Result<Vec<MachineDefinition>, StepError> {
        let mut session = McpSession::start(None, Some(config_dir.to_path_buf()), true)?;
        let listed = session.call_tool_ok("machines_manage", json!({ "action": "list" }))?;
        let mut machines: Vec<MachineDefinition> = session.read_resource_json(URI_MACHINES)?;
        if let Some(arr) = listed["machines"].as_array() {
            for entry in arr {
                if let Some(id) = entry["id"].as_str()
                    && let Some(is_builtin) = entry["is_builtin"].as_bool()
                    && let Some(m) = machines.iter_mut().find(|m| m.id == id)
                {
                    m.is_builtin = is_builtin;
                }
            }
        }
        Ok(machines)
    }

    pub(super) fn create_project_and_add_ops_for_material_impl(
        &mut self,
        machine_id: &str,
        material_id: &str,
        op_kinds: &[OperationKind],
    ) -> Result<ProjectDocument, StepError> {
        let dir = self.alloc_workspace("bdd_mcp_mat_create")?;
        let cfg_dir = dir.join("cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let proj_path = dir.join("job.chip.toml");

        let mut session = McpSession::start(None, Some(cfg_dir), true)?;
        let _ = session.call_tool_ok(
            "project_new",
            json!({
                "output_path": proj_path.display().to_string(),
                "machine": machine_id,
                "material": material_id,
                "pure_2d": true,
            }),
        )?;
        for &kind in op_kinds {
            let strat = op_kind_mcp_strategy(kind)?;
            let _ = session.call_tool_ok("op_add", json!({ "strategy": strat }))?;
        }
        session.read_project_manifest()
    }

    pub(super) fn apply_workpiece_material_presets_impl(
        &mut self,
        project: &mut ProjectDocument,
        material_id: &str,
        apply_matching_presets: bool,
    ) -> Result<usize, StepError> {
        let prior_presets: Vec<Vec<(Option<String>, OperationStatus)>> = project
            .setups
            .iter()
            .map(|s| {
                s.operations
                    .iter()
                    .map(|o| (o.preset_id.clone(), o.runtime_status.clone()))
                    .collect()
            })
            .collect();

        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_mat_props", project, None, None)?;
        let resp = session.call_tool_ok(
            "project_set_properties",
            json!({
                "material": material_id,
                "apply_presets": apply_matching_presets,
            }),
        )?;
        let updated = resp["updated_preset_ops"].as_u64().unwrap_or(0) as usize;
        let mut reloaded = session.read_project_manifest()?;

        for (s_idx, setup) in reloaded.setups.iter_mut().enumerate() {
            if let Some(prior_setup) = prior_presets.get(s_idx) {
                for (o_idx, op) in setup.operations.iter_mut().enumerate() {
                    if let Some((prior_preset, prior_status)) = prior_setup.get(o_idx) {
                        if &op.preset_id == prior_preset {
                            op.runtime_status = prior_status.clone();
                        } else {
                            op.runtime_status = OperationStatus::Dirty;
                        }
                    }
                }
            }
        }
        *project = reloaded;
        Ok(updated)
    }

    pub(super) fn undo_last_project_edit_impl(
        &mut self,
        project: &mut ProjectDocument,
        fallback_snapshot: &ProjectDocument,
    ) -> Result<bool, StepError> {
        let (dir, snap_path, cfg_dir) =
            self.write_project_and_optional_model("bdd_mcp_undo_snap", fallback_snapshot, None)?;
        let restored_path = dir.join("restored.chip.toml");
        let mut session = McpSession::start(Some(snap_path), Some(cfg_dir), true)?;
        let _ = session.call_tool_ok(
            "project_save",
            json!({ "output_path": restored_path.display().to_string() }),
        )?;
        *project = session.read_project_manifest()?;
        Ok(true)
    }

    pub(super) fn check_machinability_advisor_impl(
        &mut self,
        project: &ProjectDocument,
        machine: &MachineDefinition,
    ) -> Result<ProjectMachinabilityReport, StepError> {
        let (dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_advisor_check", project, None, None)?;
        let machine_arg = machine_mcp_arg(&dir, machine, "advisor check")?;
        let val = session.call_tool_ok("advisor_check", json!({ "machine": machine_arg }))?;
        serde_json::from_value(val["report"].clone())
            .map_err(|e| StepError::Assertion(format!("parse MCP `advisor_check` report: {e}")))
    }

    pub(super) fn materialize_derived_preset_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        _machine_max_rpm: Option<f64>,
    ) -> Result<String, StepError> {
        let op = project
            .setups
            .get(setup_idx)
            .and_then(|s| s.operations.get(op_idx))
            .ok_or_else(|| StepError::MissingState(format!("op ({setup_idx}, {op_idx})")))?;
        let op_id = op.id.clone();
        let tool_id = op
            .tool_id
            .as_ref()
            .ok_or_else(|| StepError::MissingState("op.tool_id".to_string()))?
            .0
            .clone();
        let material_id = project.effective_workpiece_material().id.clone();

        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_materialize", project, None, None)?;
        let added = session.call_tool_ok(
            "tools_manage",
            json!({
                "action": "add_preset",
                "tool": tool_id,
                "material_id": material_id,
            }),
        )?;
        let saved_preset_id = added["added_preset_id"]
            .as_str()
            .ok_or_else(|| {
                StepError::Assertion(format!("MCP tools_manage(add_preset) missing id: {added}"))
            })?
            .to_string();
        let _ =
            session.call_tool_ok("op_edit", json!({ "op": op_id, "preset": saved_preset_id }))?;
        *project = session.read_project_manifest()?;
        Ok(saved_preset_id)
    }

    pub(super) fn register_and_list_global_tools_impl(
        &mut self,
        config_dir: &Path,
        custom_tool: &Tool,
        machine_ids: &[&str],
    ) -> Result<Vec<DriverGlobalToolCatalogView>, StepError> {
        let (dia, flutes, flute_len) = match &custom_tool.geometry {
            CutterGeometry::FlatEndmill {
                diameter_mm,
                flutes,
                flute_length_mm,
                ..
            } => (*diameter_mm, *flutes, *flute_length_mm),
            other => {
                return Err(StepError::Execution(format!(
                    "expected FlatEndmill custom tool for MCP tools_manage(add), got {other:?}"
                )));
            }
        };
        let mut session = McpSession::start(None, Some(config_dir.to_path_buf()), true)?;
        let _ = session.call_tool_ok(
            "tools_manage",
            json!({
                "action": "add",
                "scope": "global",
                "tool": custom_tool.id.0,
                "tool_number": custom_tool.tool_number,
                "name": custom_tool.name,
                "cutter_type": "flat",
                "diameter_mm": dia,
                "flutes": flutes,
                "flute_length_mm": flute_len,
                "stickout_mm": custom_tool.stickout_length_mm,
            }),
        )?;

        let mut views = Vec::with_capacity(machine_ids.len());
        for &machine_id in machine_ids {
            let list = session.call_tool_ok(
                "tools_list",
                json!({ "scope": "global", "machine": machine_id }),
            )?;
            let preferred_count = list["preferred_count"].as_u64().unwrap_or(0) as usize;
            let entries = list["tools"]
                .as_array()
                .ok_or_else(|| {
                    StepError::Assertion(format!("MCP tools_list(global) missing tools: {list}"))
                })?
                .iter()
                .map(|t| DriverGlobalToolEntry {
                    id: t["id"].as_str().unwrap_or_default().to_string(),
                    is_flat_endmill: t["is_flat_endmill"].as_bool().unwrap_or(false),
                    is_user: t["is_user"].as_bool().unwrap_or(false),
                    is_preferred: t["is_preferred"].as_bool().unwrap_or(false),
                })
                .collect();
            views.push(DriverGlobalToolCatalogView {
                preferred_count,
                entries,
            });
        }
        Ok(views)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn assign_global_tool_to_new_op_impl(
        &mut self,
        project: &mut ProjectDocument,
        config_dir: &Path,
        _custom_tool: &Tool,
        switch_machine_id: Option<&str>,
        op_kind: OperationKind,
        op_id: &str,
        tool_id: &str,
    ) -> Result<Option<String>, StepError> {
        let (_dir, proj_path, _tmp_cfg) =
            self.write_project_and_optional_model("bdd_mcp_global_assign", project, None)?;
        let mut session = McpSession::start(Some(proj_path), Some(config_dir.to_path_buf()), true)?;

        if let Some(target_id) = switch_machine_id {
            let _ =
                session.call_tool_ok("project_set_properties", json!({ "machine": target_id }))?;
        }
        let strat = op_kind_mcp_strategy(op_kind)?;
        let _ = session.call_tool_ok(
            "op_add",
            json!({
                "strategy": strat,
                "id": op_id,
                "tool": tool_id,
            }),
        )?;
        *project = session.read_project_manifest()?;
        Ok(project.setups[0]
            .operations
            .iter()
            .find(|o| o.id == op_id)
            .and_then(|o| o.tool_id.as_ref())
            .map(|id| id.0.clone()))
    }
}
