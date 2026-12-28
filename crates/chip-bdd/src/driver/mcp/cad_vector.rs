//! CAD (STEP, 3D mesh, transform, associative reload, multi-model pose) and 2D vector (DXF, SVG)
//! MCP driver implementations.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

use chip_cad::{
    CadDocument, CadError, MeshUnitKind, ModelTransform, PartKey, load_model_entry_cad_doc,
};
use chip_cam::{OperationStatus, SetupModelTransform};
use chip_math::{DVec2, MM_PER_INCH};
use chip_project::{
    CadReloadReport, ModelEntry, OperationReloadOutcome, ProjectDocument, compute_sha256_hex,
    load_primary_cad_for_project,
};
use chip_sketch::{DxfImportReport, SvgImportReport, VectorImportUnits};
use serde_json::{Value, json};

use crate::{
    driver::{
        DriverReloadOutcome, TempWorkspacePool,
        mcp::{
            McpDriver, McpSession, error_payload_text,
            json_dto::{mesh_unit_mcp_arg, vector_units_mcp_arg},
            setup_id_at,
        },
    },
    registry::StepError,
};

impl McpDriver {
    pub(super) fn import_step_impl(
        &mut self,
        file_name: &str,
        step_bytes: &[u8],
    ) -> Result<CadDocument, StepError> {
        let dir = self.alloc_workspace("bdd_mcp_step_inspect")?;
        let cfg_dir = dir.join("cfg");
        fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let step_path = TempWorkspacePool::write_file(&dir, file_name, step_bytes)?;

        let mut session = McpSession::start(None, Some(cfg_dir), true)?;
        let val = session.call_tool_ok(
            "cad_inspect",
            json!({ "path": step_path.display().to_string() }),
        )?;
        let doc = load_model_entry_cad_doc(&step_path, None)
            .map_err(|e| StepError::Execution(format!("reload inspected STEP: {e}")))?;
        let json_bodies = val["bodies"].as_array().ok_or_else(|| {
            StepError::Assertion("MCP `cad_inspect` missing `bodies` array".to_string())
        })?;
        if json_bodies.len() != doc.bodies.len() {
            return Err(StepError::Assertion(format!(
                "MCP `cad_inspect` reported {} bodies, expected {}",
                json_bodies.len(),
                doc.bodies.len()
            )));
        }
        Ok(doc)
    }

    pub(super) fn attempt_import_step_file_impl(
        &mut self,
        path: &Path,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        let cfg_dir = self.alloc_config_dir("bdd_mcp_step_attempt")?;
        let mut session = McpSession::start(None, Some(cfg_dir), true)?;
        let (is_err, payload) =
            session.call_tool("cad_inspect", json!({ "path": path.display().to_string() }))?;
        if !is_err {
            let doc = load_model_entry_cad_doc(path, None)
                .map_err(|e| StepError::Execution(format!("load inspected STEP: {e}")))?;
            return Ok(Ok(doc));
        }
        let err_text = error_payload_text(&payload);
        let lower = err_text.to_ascii_lowercase();
        let mapped = if lower.contains("empty") {
            CadError::EmptyInput
        } else if lower.contains("no geometry") || lower.contains("no solid") {
            CadError::NoGeometry
        } else {
            CadError::StepParse(err_text)
        };
        Ok(Err(mapped))
    }

    pub(super) fn reload_step_impl(
        &mut self,
        project: &mut ProjectDocument,
        v1_file_name: &str,
        v1_step_bytes: &[u8],
        v2_file_name: &str,
        v2_step_bytes: &[u8],
        expect_needs_repick: bool,
    ) -> Result<DriverReloadOutcome, StepError> {
        let (dir, _proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_reload_step",
            project,
            Some((v1_file_name, v1_step_bytes)),
            None,
        )?;
        let v2_path = TempWorkspacePool::write_file(&dir, v2_file_name, v2_step_bytes)?;

        // 1. Always try strict reload first (`allow_needs_repick: false`).
        let (strict_err, strict_payload) = session.call_tool(
            "project_models",
            json!({
                "action": "reload",
                "path": v2_path.display().to_string(),
                "allow_needs_repick": false,
            }),
        )?;

        let payload = if expect_needs_repick {
            if !strict_err {
                return Err(StepError::Assertion(format!(
                    "MCP `project_models(reload)` with allow_needs_repick=false must fail when a bound feature is removed: {strict_payload}"
                )));
            }
            session.call_tool_ok(
                "project_models",
                json!({
                    "action": "reload",
                    "path": v2_path.display().to_string(),
                    "allow_needs_repick": true,
                }),
            )?
        } else {
            if strict_err {
                return Err(StepError::Execution(format!(
                    "MCP `project_models(reload)` failed unexpectedly: {}",
                    error_payload_text(&strict_payload)
                )));
            }
            strict_payload
        };

        let mut reloaded_proj = session.read_project_manifest()?;
        let outcomes: Vec<OperationReloadOutcome> =
            serde_json::from_value(payload["operation_outcomes"].clone()).map_err(|e| {
                StepError::Assertion(format!(
                    "parse `operation_outcomes` from MCP reload: {e}\npayload: {payload}"
                ))
            })?;
        let setup_wcs_warnings: Vec<String> =
            serde_json::from_value(payload["setup_wcs_warnings"].clone()).unwrap_or_default();
        let report = CadReloadReport {
            model_id: payload["model_id"].as_str().unwrap_or_default().to_string(),
            new_sha256: compute_sha256_hex(v2_step_bytes),
            rebound_dirty_count: payload["rebound_dirty_count"].as_u64().unwrap_or(0) as usize,
            needs_repick_count: payload["needs_repick_count"].as_u64().unwrap_or(0) as usize,
            operation_outcomes: outcomes.clone(),
            setup_wcs_warnings,
        };
        apply_reload_statuses(&mut reloaded_proj, &outcomes, None);

        let doc_v2 = load_model_entry_cad_doc(&v2_path, None)
            .map_err(|e| StepError::Execution(format!("load Rev 2 STEP after MCP reload: {e}")))?;

        *project = reloaded_proj;
        Ok(DriverReloadOutcome {
            cad_doc: doc_v2,
            report,
        })
    }

    pub(super) fn import_mesh_impl(
        &mut self,
        file_name: &str,
        bytes: &[u8],
        unit_override: Option<MeshUnitKind>,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        let dir = self.alloc_workspace("bdd_mcp_mesh_import")?;
        let cfg_dir = dir.join("cfg");
        fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let mesh_path = TempWorkspacePool::write_file(&dir, file_name, bytes)?;
        let proj_path = dir.join("mesh_job.chip.toml");

        let mut session = McpSession::start(None, Some(cfg_dir), true)?;
        let mut import_args = json!({
            "path": mesh_path.display().to_string(),
            "replace_project": true,
        });
        if let Some(u) = mesh_unit_mcp_arg(unit_override)
            && let Some(obj) = import_args.as_object_mut()
        {
            obj.insert("unit_override".to_string(), json!(u));
        }

        let (is_err, payload) = session.call_tool("cad_import_mesh", import_args)?;
        if is_err {
            let msg = error_payload_text(&payload);
            let lower = msg.to_ascii_lowercase();
            let err = if lower.contains("exceeds maximum")
                || lower.contains("too large")
                || lower.contains("entry limit")
            {
                CadError::ArchiveTooLarge {
                    limit_bytes: 128 * 1024 * 1024,
                }
            } else if lower.contains("unsafe")
                || lower.contains("traversal")
                || lower.contains("escape")
                || lower.contains("..")
            {
                CadError::UnsafeArchivePath { entry_path: msg }
            } else if lower.contains("empty") {
                CadError::EmptyInput
            } else if lower.contains("no geometry") || lower.contains("no triangles") {
                CadError::NoGeometry
            } else {
                CadError::MeshParse {
                    format: "mesh",
                    detail: msg,
                }
            };
            return Ok(Err(err));
        }

        // Exercise `cad_inspect`, `project_save`, and `validate` through MCP.
        let mut insp_args = json!({ "path": mesh_path.display().to_string() });
        if let Some(u) = mesh_unit_mcp_arg(unit_override)
            && let Some(obj) = insp_args.as_object_mut()
        {
            obj.insert("unit_override".to_string(), json!(u));
        }
        let _ = session.call_tool_ok("cad_inspect", insp_args)?;
        let _ = session.call_tool_ok(
            "project_save",
            json!({ "output_path": proj_path.display().to_string() }),
        )?;
        let val = session.call_tool_ok("validate", json!({}))?;
        if val["passed"].as_bool() != Some(true) {
            return Err(StepError::Assertion(format!(
                "MCP `validate` failed on imported mesh project: {val}"
            )));
        }

        let proj = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload saved mesh project: {e}")))?;
        if proj.schema_version != ProjectDocument::CURRENT_SCHEMA_VERSION {
            return Err(StepError::Assertion(format!(
                "MCP project_save wrote schema_version {}, expected {}",
                proj.schema_version,
                ProjectDocument::CURRENT_SCHEMA_VERSION
            )));
        }
        let doc = load_primary_cad_for_project(&proj, Some(&dir)).map_err(|e| {
            StepError::Execution(format!("load primary CAD from mesh project: {e}"))
        })?;
        Ok(Ok(doc))
    }

    pub(super) fn transform_model_impl(
        &mut self,
        model_path: &Path,
        xf: &ModelTransform,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        let dir = self.alloc_workspace("bdd_mcp_transform_model")?;
        let cfg_dir = dir.join("cfg");
        fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let raw_bytes = fs::read(model_path).map_err(|e| {
            StepError::Execution(format!("read source model '{}': {e}", model_path.display()))
        })?;
        let sha = compute_sha256_hex(&raw_bytes);

        let mut proj = ProjectDocument::new("MCP Transform Model Job");
        proj.models.push(ModelEntry::new(
            "model_1",
            model_path.to_string_lossy().into_owned(),
            &sha,
        ));
        let proj_path = dir.join("transform_job.chip.toml");
        proj.save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save transform job: {e}")))?;

        let mut session = McpSession::start(Some(proj_path.clone()), Some(cfg_dir), true)?;
        let (is_err, payload) = session.call_tool(
            "project_models",
            json!({
                "action": "transform",
                "model_id": "model_1",
                "rot_xyz_deg": xf.rotate_deg,
                "scale_xyz": xf.scale,
                "translate_mm": xf.translate_mm,
                "mirror_x": xf.mirror_x,
            }),
        )?;
        if is_err {
            return Ok(Err(CadError::InvalidTransform(error_payload_text(
                &payload,
            ))));
        }

        let val = session.call_tool_ok("validate", json!({}))?;
        if val["passed"].as_bool() != Some(true) {
            return Err(StepError::Assertion(format!(
                "MCP `validate` failed on transformed project: {val}"
            )));
        }

        let _ = session.call_tool_ok("project_save", json!({}))?;
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload transformed project: {e}")))?;
        let doc = load_primary_cad_for_project(&reloaded, Some(&dir)).map_err(|e| {
            StepError::Execution(format!("load transformed primary CAD from project: {e}"))
        })?;

        // Verify `reset: true` restores identity and omits `[models.transform]` from saved TOML.
        let _ = session.call_tool_ok(
            "project_models",
            json!({ "action": "transform", "model_id": "model_1", "reset": true }),
        )?;
        let reset_path = dir.join("transform_reset.chip.toml");
        let _ = session.call_tool_ok(
            "project_save",
            json!({ "output_path": reset_path.display().to_string() }),
        )?;
        let reset_proj = ProjectDocument::load_from_path(&reset_path)
            .map_err(|e| StepError::Execution(format!("reload reset project: {e}")))?;
        if reset_proj.models[0].transform != ModelTransform::IDENTITY {
            return Err(StepError::Assertion(format!(
                "MCP project_models(transform, reset=true) did not restore identity: {:?}",
                reset_proj.models[0].transform
            )));
        }
        let raw_reset_toml = fs::read_to_string(&reset_path)
            .map_err(|e| StepError::Execution(format!("read reset TOML: {e}")))?;
        if raw_reset_toml.contains("[models.transform]")
            || raw_reset_toml.contains("rotate_deg")
            || raw_reset_toml.contains("translate_mm")
        {
            return Err(StepError::Assertion(
                "identity transform should be omitted from TOML after MCP reset".to_string(),
            ));
        }

        Ok(Ok(doc))
    }

    pub(super) fn import_dxf_impl(
        &mut self,
        dxf_bytes: &[u8],
        units: VectorImportUnits,
        join_tol_mm: f64,
    ) -> Result<Result<DxfImportReport, String>, StepError> {
        let dir = self.alloc_workspace("bdd_mcp_import_dxf")?;
        let cfg_dir = dir.join("cfg");
        fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let dxf_path = TempWorkspacePool::write_file(&dir, "input.dxf", dxf_bytes)?;

        let mut session = McpSession::start(None, Some(cfg_dir), true)?;
        let units_arg = vector_units_mcp_arg(units);
        let (is_err, payload) = session.call_tool(
            "cad_import_2d",
            json!({
                "path": dxf_path.display().to_string(),
                "units": units_arg,
                "join_tol_mm": join_tol_mm,
                "new_project": true,
            }),
        )?;
        if is_err {
            return Ok(Err(error_payload_text(&payload)));
        }

        let proj = session.read_project_manifest()?;
        let sketch = proj.sketches.into_iter().next().ok_or_else(|| {
            StepError::Assertion("MCP `cad_import_2d` wrote 0 sketches for DXF".to_string())
        })?;
        let available_layers: Vec<String> = payload["available_layers"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let detected_dxf_units = payload["detected_dxf_units"]
            .as_str()
            .unwrap_or(units_arg)
            .to_string();
        let unit_scale_to_mm = payload["unit_scale_to_mm"].as_f64().unwrap_or(match units {
            VectorImportUnits::Inches => MM_PER_INCH,
            VectorImportUnits::Centimeters => 10.0,
            _ => 1.0,
        });
        Ok(Ok(DxfImportReport {
            sketch,
            detected_dxf_units,
            unit_scale_to_mm,
            available_layers,
        }))
    }

    pub(super) fn import_svg_impl(
        &mut self,
        svg_bytes: &[u8],
        dpi: f64,
    ) -> Result<Result<SvgImportReport, String>, StepError> {
        let dir = self.alloc_workspace("bdd_mcp_import_svg")?;
        let cfg_dir = dir.join("cfg");
        fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let svg_path = TempWorkspacePool::write_file(&dir, "input.svg", svg_bytes)?;

        let mut session = McpSession::start(None, Some(cfg_dir), true)?;
        let (is_err, payload) = session.call_tool(
            "cad_import_2d",
            json!({
                "path": svg_path.display().to_string(),
                "svg_dpi": dpi,
                "new_project": true,
            }),
        )?;
        if is_err {
            return Ok(Err(error_payload_text(&payload)));
        }

        let proj = session.read_project_manifest()?;
        let sketch_id = proj.sketches.first().map(|s| s.id.clone()).ok_or_else(|| {
            StepError::Assertion("MCP `cad_import_2d` wrote 0 sketches for SVG".to_string())
        })?;
        let canvas_size_mm = payload["canvas_size_mm"]
            .as_array()
            .and_then(|a| {
                if a.len() == 2 {
                    Some(DVec2::new(a[0].as_f64()?, a[1].as_f64()?))
                } else {
                    None
                }
            })
            .unwrap_or_else(|| {
                match chip_project::ProjectSession::new(proj.clone()).query(
                    chip_project::ProjectQuery::InspectSketch {
                        sketch_id: sketch_id.clone(),
                        measure_pair: None,
                        setup_idx: None,
                    },
                    &chip_project::QueryContext::empty(),
                ) {
                    Ok(chip_project::QueryOutcome::SketchInspection(rep)) if rep.has_geometry => {
                        DVec2::new(rep.aabb_max_xy[0], rep.aabb_max_xy[1])
                    }
                    _ => DVec2::ZERO,
                }
            });
        let sketch = proj.sketches.into_iter().next().ok_or_else(|| {
            StepError::Assertion("MCP `cad_import_2d` wrote 0 sketches for SVG".to_string())
        })?;
        let scale_description = payload["scale_description"]
            .as_str()
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| format!("{dpi:.0} DPI"));

        Ok(Ok(SvgImportReport {
            sketch,
            scale_description,
            canvas_size_mm,
        }))
    }

    pub(super) fn set_setup_part_pose_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        part_key: &PartKey,
        included: Option<bool>,
        transform: Option<SetupModelTransform>,
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<(), StepError> {
        let setup_id = setup_id_at(project, setup_idx)?;
        let (_dir, _proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_set_part_pose",
            project,
            None,
            Some(model_files),
        )?;
        let part_arg = match part_key.body_index {
            Some(bi) => format!("{}:{bi}", part_key.model_id),
            None => part_key.model_id.clone(),
        };
        let mut args = json!({
            "setup": setup_id,
            "part": part_arg,
        });
        if let Some(obj) = args.as_object_mut() {
            if let Some(inc) = included {
                obj.insert("included".to_string(), json!(inc));
            }
            if let Some(xf) = transform {
                obj.insert("translate_mm".to_string(), json!(xf.translate_mm));
                obj.insert("rotate_deg".to_string(), json!(xf.rotate_deg));
            }
        }
        let _ = session.call_tool_ok("setup_set_part_pose", args)?;
        *project = session.read_project_manifest()?;
        Ok(())
    }

    pub(super) fn reload_project_model_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_id: &str,
        v2_file_name: &str,
        v2_bytes: &[u8],
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<DriverReloadOutcome, StepError> {
        let prior_statuses: BTreeMap<(String, String), OperationStatus> = project
            .setups
            .iter()
            .flat_map(|s| {
                s.operations
                    .iter()
                    .map(move |o| ((s.id.clone(), o.id.clone()), o.runtime_status.clone()))
            })
            .collect();
        let (dir, _proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_reload_model",
            project,
            None,
            Some(model_files),
        )?;
        let v2_path = TempWorkspacePool::write_file(&dir, v2_file_name, v2_bytes)?;
        let payload = session.call_tool_ok(
            "project_models",
            json!({
                "action": "reload",
                "model_id": model_id,
                "path": v2_path.display().to_string(),
                "allow_needs_repick": false,
            }),
        )?;

        let mut reloaded_proj = session.read_project_manifest()?;
        let outcomes: Vec<OperationReloadOutcome> = serde_json::from_value(
            payload["operation_outcomes"].clone(),
        )
        .map_err(|e| {
            StepError::Assertion(format!(
                "parse `operation_outcomes` from MCP reload_project_model: {e}\npayload: {payload}"
            ))
        })?;
        let setup_wcs_warnings: Vec<String> =
            serde_json::from_value(payload["setup_wcs_warnings"].clone()).unwrap_or_default();
        let report = CadReloadReport {
            model_id: model_id.to_string(),
            new_sha256: compute_sha256_hex(v2_bytes),
            rebound_dirty_count: payload["rebound_dirty_count"].as_u64().unwrap_or(0) as usize,
            needs_repick_count: payload["needs_repick_count"].as_u64().unwrap_or(0) as usize,
            operation_outcomes: outcomes.clone(),
            setup_wcs_warnings,
        };
        apply_reload_statuses(&mut reloaded_proj, &outcomes, Some(&prior_statuses));

        *project = reloaded_proj;
        let unit_override = project.model_by_id(model_id).and_then(|m| m.unit_override);
        let doc = chip_cad::load_model_bytes_cad_doc(v2_file_name, v2_bytes, unit_override)
            .map_err(|e| {
                StepError::Execution(format!("load reloaded model '{v2_file_name}': {e}"))
            })?;
        Ok(DriverReloadOutcome {
            cad_doc: doc,
            report,
        })
    }
}

fn apply_reload_statuses(
    reloaded_proj: &mut ProjectDocument,
    outcomes: &[OperationReloadOutcome],
    prior_statuses: Option<&BTreeMap<(String, String), OperationStatus>>,
) {
    let mut rebound_op_ids = BTreeSet::new();
    let mut repick_reasons: BTreeMap<String, String> = BTreeMap::new();
    for out in outcomes {
        match out {
            OperationReloadOutcome::ReboundDirty { op_id, .. } => {
                rebound_op_ids.insert(op_id.clone());
            }
            OperationReloadOutcome::NeedsRepick { op_id, reason, .. } => {
                repick_reasons.insert(op_id.clone(), reason.clone());
            }
            OperationReloadOutcome::SuppressedSkipped { .. } => {}
        }
    }
    for setup in &mut reloaded_proj.setups {
        for op in &mut setup.operations {
            if let Some(reason) = repick_reasons.get(&op.id) {
                op.runtime_status = OperationStatus::NeedsRepick {
                    message: reason.clone(),
                };
            } else if rebound_op_ids.contains(&op.id) {
                op.runtime_status = OperationStatus::Dirty;
            } else if let Some(priors) = prior_statuses
                && let Some(prev) = priors.get(&(setup.id.clone(), op.id.clone()))
            {
                op.runtime_status = prev.clone();
            }
        }
    }
}
