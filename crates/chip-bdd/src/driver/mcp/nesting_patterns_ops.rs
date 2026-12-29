//! Phase 47 (`p47-m6`) `McpDriver` implementations exercising real `chip-mcp` JSON-RPC tools
//! (`setup_pattern_parts`, `setup_nest_sheet`, `validate(physics=true)`).

use std::collections::BTreeMap;

use chip_cam::{GrainDirectionRule, MirrorPlane, PartPatternSpec, SheetNestReport};
use chip_machines::{builtin_generic_machine, resolve_machine_definition};
use chip_project::ProjectDocument;
use serde_json::{Value, json};

use super::{McpDriver, json_dto::ValidateReportMcpJson, machine_mcp_arg};
use crate::{
    driver::{
        in_process::nesting_patterns_ops::{
            assemble_sample_audit_record, build_sheet_nest_outcome, find_setup_idx_p47,
            summarize_composed_setup_parts,
        },
        load_part_cads_from_files,
        nesting_patterns_types::{
            NestingPatternsOutcome, NestingPatternsRequest, P47ClearPatternOutcome,
            P47PatternOutcome, P47RejectedRequestOutcome,
        },
    },
    registry::StepError,
};

fn build_pattern_mcp_args(setup_id: &str, spec: &PartPatternSpec) -> Value {
    match spec {
        PartPatternSpec::Rectangular2D {
            pattern_id,
            source,
            count_x,
            count_y,
            spacing_x_mm,
            spacing_y_mm,
            alternating_mirror_x,
        } => json!({
            "setup": setup_id,
            "action": "apply",
            "mode": "rect",
            "pattern_id": pattern_id,
            "source_part": source.to_selector_string(),
            "count_x": count_x,
            "count_y": count_y,
            "spacing_x_mm": spacing_x_mm,
            "spacing_y_mm": spacing_y_mm,
            "alternating_mirror_x": alternating_mirror_x,
        }),
        PartPatternSpec::Polar2D {
            pattern_id,
            source,
            count,
            center_xy_mm,
            radius_mm,
            start_angle_deg,
            sweep_deg,
            rotate_instances,
        } => json!({
            "setup": setup_id,
            "action": "apply",
            "mode": "polar",
            "pattern_id": pattern_id,
            "source_part": source.to_selector_string(),
            "count": count,
            "center_xy_mm": [center_xy_mm[0], center_xy_mm[1]],
            "radius_mm": radius_mm,
            "start_angle_deg": start_angle_deg,
            "sweep_deg": sweep_deg,
            "rotate_instances": rotate_instances,
        }),
        PartPatternSpec::Mirror {
            pattern_id,
            source,
            plane,
            offset_mm,
            keep_original,
        } => json!({
            "setup": setup_id,
            "action": "apply",
            "mode": "mirror",
            "pattern_id": pattern_id,
            "source_part": source.to_selector_string(),
            "mirror_plane": match plane {
                MirrorPlane::Yz => "yz",
                MirrorPlane::Xz => "xz",
            },
            "offset_mm": offset_mm,
            "keep_original": keep_original,
        }),
    }
}

fn build_nest_mcp_args(setup_id: &str, spec: &chip_cam::SheetNestSpec) -> Value {
    let (grain_rule, angle_step_deg) = match spec.grain_rule {
        GrainDirectionRule::Locked0 => ("locked", None),
        GrainDirectionRule::GrainParallel0Or180 => ("parallel", None),
        GrainDirectionRule::Orthogonal90 => ("orthogonal", None),
        GrainDirectionRule::FreeAngleStep { step_deg } => ("free", Some(step_deg)),
    };
    let quantities: Vec<Value> = spec
        .quantities
        .iter()
        .map(|q| {
            json!({
                "part": q.part.to_selector_string(),
                "quantity": q.quantity,
            })
        })
        .collect();
    let mut obj = serde_json::Map::new();
    obj.insert("setup".into(), json!(setup_id));
    obj.insert("sheet_width_mm".into(), json!(spec.sheet_width_mm));
    obj.insert("sheet_height_mm".into(), json!(spec.sheet_height_mm));
    obj.insert("border_margin_mm".into(), json!(spec.border_margin_mm));
    obj.insert("part_spacing_mm".into(), json!(spec.part_spacing_mm));
    if let Some(td) = spec.tool_diameter_mm {
        obj.insert("tool_diameter_mm".into(), json!(td));
    }
    obj.insert("grain_rule".into(), json!(grain_rule));
    if let Some(step) = angle_step_deg {
        obj.insert("angle_step_deg".into(), json!(step));
    }
    obj.insert("allow_mirror".into(), json!(spec.allow_mirror));
    obj.insert("sync_stock".into(), json!(spec.sync_stock));
    if !quantities.is_empty() {
        obj.insert("quantities".into(), Value::Array(quantities));
    }
    Value::Object(obj)
}

impl McpDriver {
    pub(super) fn p47_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: NestingPatternsRequest,
    ) -> Result<NestingPatternsOutcome, StepError> {
        match req {
            NestingPatternsRequest::ApplyPartPattern { setup_id, spec } => {
                self.mcp_apply_part_pattern(project, model_files, &setup_id, &spec)
            }
            NestingPatternsRequest::ClearPartPattern {
                setup_id,
                pattern_id,
            } => self.mcp_clear_part_pattern(project, model_files, &setup_id, pattern_id),
            NestingPatternsRequest::AttemptInvalidPartPattern { setup_id, spec } => {
                self.mcp_attempt_invalid_part_pattern(project, model_files, &setup_id, &spec)
            }
            NestingPatternsRequest::NestSheet { setup_id, spec } => {
                self.mcp_nest_sheet(project, model_files, &setup_id, &spec)
            }
            NestingPatternsRequest::AttemptInvalidSheetNest { setup_id, spec } => {
                self.mcp_attempt_invalid_sheet_nest(project, model_files, &setup_id, &spec)
            }
            NestingPatternsRequest::AuditSample { slug, project_dir } => {
                self.mcp_audit_sample(project, model_files, &slug, project_dir)
            }
        }
    }

    fn mcp_apply_part_pattern(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_id: &str,
        spec: &PartPatternSpec,
    ) -> Result<NestingPatternsOutcome, StepError> {
        let extra = (!model_files.is_empty()).then_some(model_files);
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p47_pat", project, None, extra)?;
        let val = session.call_tool_ok(
            "setup_pattern_parts",
            build_pattern_mcp_args(setup_id, spec),
        )?;
        let pattern_id = val["pattern_id"].as_str().unwrap_or_default().to_string();
        let _ = session.call_tool_ok("project_save", json!({}))?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        let setup_idx = find_setup_idx_p47(project, setup_id)?;
        let part_cads = load_part_cads_from_files(project, model_files)?;
        let (composed_parts, all_outward_normals_valid) =
            summarize_composed_setup_parts(project, setup_idx, &part_cads)?;
        Ok(NestingPatternsOutcome::PatternApplied(P47PatternOutcome {
            pattern_id,
            placements: project.setups[setup_idx].part_placements.clone(),
            composed_parts,
            all_outward_normals_valid,
        }))
    }

    fn mcp_clear_part_pattern(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_id: &str,
        pattern_id: Option<String>,
    ) -> Result<NestingPatternsOutcome, StepError> {
        let extra = (!model_files.is_empty()).then_some(model_files);
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p47_clr", project, None, extra)?;
        let mut args = json!({
            "setup": setup_id,
            "action": "clear",
        });
        if let Some(pid) = pattern_id
            && let Some(obj) = args.as_object_mut()
        {
            obj.insert("pattern_id".into(), json!(pid));
        }
        let val = session.call_tool_ok("setup_pattern_parts", args)?;
        let removed = val["removed_instance_count"].as_u64().unwrap_or(0) as usize;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        let setup_idx = find_setup_idx_p47(project, setup_id)?;
        Ok(NestingPatternsOutcome::PatternCleared(
            P47ClearPatternOutcome {
                removed_instance_count: removed,
                remaining_placements: project.setups[setup_idx].part_placements.clone(),
            },
        ))
    }

    fn mcp_attempt_invalid_part_pattern(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_id: &str,
        spec: &PartPatternSpec,
    ) -> Result<NestingPatternsOutcome, StepError> {
        let extra = (!model_files.is_empty()).then_some(model_files);
        let setup_idx = find_setup_idx_p47(project, setup_id)?;
        let before = project.setups[setup_idx].part_placements.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p47_badp", project, None, extra)?;
        let res = session.call_tool_ok(
            "setup_pattern_parts",
            build_pattern_mcp_args(setup_id, spec),
        );
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        let after = reloaded.setups[setup_idx].part_placements.clone();
        match res {
            Ok(_) => Ok(NestingPatternsOutcome::Rejected(
                P47RejectedRequestOutcome {
                    rejected: false,
                    error_message: String::new(),
                    placements_unchanged: before == after,
                },
            )),
            Err(e) => Ok(NestingPatternsOutcome::Rejected(
                P47RejectedRequestOutcome {
                    rejected: true,
                    error_message: e.to_string(),
                    placements_unchanged: before == after,
                },
            )),
        }
    }

    fn mcp_nest_sheet(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_id: &str,
        spec: &chip_cam::SheetNestSpec,
    ) -> Result<NestingPatternsOutcome, StepError> {
        let extra = (!model_files.is_empty()).then_some(model_files);
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p47_nest", project, None, extra)?;
        let val = session.call_tool_ok("setup_nest_sheet", build_nest_mcp_args(setup_id, spec))?;
        let report: SheetNestReport = serde_json::from_value(val)
            .map_err(|e| StepError::Assertion(format!("parse MCP setup_nest_sheet report: {e}")))?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        let setup_idx = find_setup_idx_p47(project, setup_id)?;
        let part_cads = load_part_cads_from_files(project, model_files)?;
        Ok(NestingPatternsOutcome::SheetNested(
            build_sheet_nest_outcome(project, setup_idx, &part_cads, report),
        ))
    }

    fn mcp_attempt_invalid_sheet_nest(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_id: &str,
        spec: &chip_cam::SheetNestSpec,
    ) -> Result<NestingPatternsOutcome, StepError> {
        let extra = (!model_files.is_empty()).then_some(model_files);
        let setup_idx = find_setup_idx_p47(project, setup_id)?;
        let before = project.setups[setup_idx].part_placements.clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p47_badn", project, None, extra)?;
        let res = session.call_tool_ok("setup_nest_sheet", build_nest_mcp_args(setup_id, spec));
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        let after = reloaded.setups[setup_idx].part_placements.clone();
        match res {
            Ok(_) => Ok(NestingPatternsOutcome::Rejected(
                P47RejectedRequestOutcome {
                    rejected: false,
                    error_message: String::new(),
                    placements_unchanged: before == after,
                },
            )),
            Err(e) => Ok(NestingPatternsOutcome::Rejected(
                P47RejectedRequestOutcome {
                    rejected: true,
                    error_message: e.to_string(),
                    placements_unchanged: before == after,
                },
            )),
        }
    }

    fn mcp_audit_sample(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        slug: &str,
        project_dir: Option<std::path::PathBuf>,
    ) -> Result<NestingPatternsOutcome, StepError> {
        let mut merged_files = model_files.clone();
        if let Some(src_dir) = project_dir.as_deref()
            && let Ok(entries) = std::fs::read_dir(src_dir)
        {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file()
                    && let Some(fname) = p.file_name().and_then(|s| s.to_str())
                    && fname != "project.chip.toml"
                    && !merged_files.contains_key(fname)
                    && let Ok(bytes) = std::fs::read(&p)
                {
                    merged_files.insert(fname.to_string(), bytes);
                }
            }
        }
        let merged_extra = (!merged_files.is_empty()).then_some(&merged_files);
        let (dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p47_smp", project, None, merged_extra)?;
        let machine = resolve_machine_definition(project.effective_machine_id(), None)
            .unwrap_or_else(|_| builtin_generic_machine());
        let machine_arg = machine_mcp_arg(&dir, &machine, "p47_sample_audit")?;
        let parsed: ValidateReportMcpJson = session.call_tool_typed(
            "validate",
            json!({ "machine": machine_arg, "physics": true }),
        )?;
        let val_report = chip_project::ProjectValidationReport {
            diagnostics: parsed.diagnostics,
        };
        let mach_report = parsed.physics.ok_or_else(|| {
            StepError::Assertion(format!(
                "MCP validate(physics=true) omitted physics report for sample '{slug}'"
            ))
        })?;
        let part_cads = if model_files.is_empty() {
            BTreeMap::new()
        } else {
            load_part_cads_from_files(project, model_files).unwrap_or_default()
        };
        let primary_cad = project
            .primary_part_model()
            .and_then(|m| part_cads.get(&m.id));
        Ok(NestingPatternsOutcome::SampleAudited(
            assemble_sample_audit_record(slug, project, &val_report, &mach_report, primary_cad),
        ))
    }
}
