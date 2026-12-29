//! Phase 50 (`p50-m6`) `McpDriver` implementations exercising real `chip-mcp` JSON-RPC tools
//! (`project_models`, `setup_inspect`, `tools_manage`, `op_edit`, `setup_set_wcs`,
//! `samples_manage`, `workholding_add`).

use std::collections::{BTreeMap, BTreeSet};

use chip_demos::{GALLERY_CATALOG, SAMPLE_CATALOG, SampleCatalog};
use chip_project::ProjectDocument;
use chip_tools::Tool;
use serde_json::json;

use super::McpDriver;
use crate::{
    driver::{
        DriverKind, TempWorkspacePool,
        cross_surface_parity_types::{
            CrossSurfaceParityOutcome, CrossSurfaceParityRequest, P50ParamRejectOutcome,
            P50SampleCatalogObs, P50SecondPartImportObs, extract_effective_stepover_mm,
        },
        not_applicable,
    },
    registry::StepError,
    steps::params::{DefaultCutterKind, InvalidCamParamKind},
};

impl McpDriver {
    pub(super) fn p50_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: CrossSurfaceParityRequest,
    ) -> Result<CrossSurfaceParityOutcome, StepError> {
        match req {
            CrossSurfaceParityRequest::ImportSecondPartModel {
                file_name,
                step_bytes,
            } => self.mcp_import_second_part_model(project, model_files, &file_name, &step_bytes),
            CrossSurfaceParityRequest::AddDefaultCutter {
                cutter,
                diameter_mm,
            } => self.mcp_add_default_cutter(project, cutter, diameter_mm),
            CrossSurfaceParityRequest::SetOperationStepover {
                setup_idx,
                op_idx,
                strategy: _,
                stepover_mm,
            } => self.mcp_set_operation_stepover(
                project,
                model_files,
                setup_idx,
                op_idx,
                stepover_mm,
            ),
            CrossSurfaceParityRequest::SubmitInvalidParam { kind } => {
                self.mcp_submit_invalid_param(project, model_files, kind)
            }
            CrossSurfaceParityRequest::QuerySampleCatalogSlugs => {
                self.mcp_query_sample_catalog_slugs(project)
            }
            CrossSurfaceParityRequest::DuplicateBlock123Fixture { .. } => Err(not_applicable(
                DriverKind::Mcp,
                "fixture duplication is a desktop GUI / in-process mutation with no MCP duplicate tool",
            )),
            CrossSurfaceParityRequest::AddOutOfRangePlateClamp {
                setup_idx,
                fixture_idx,
                strap_length_mm,
                nose_overhang_mm,
            } => self.mcp_add_out_of_range_plate_clamp(
                project,
                model_files,
                setup_idx,
                fixture_idx,
                strap_length_mm,
                nose_overhang_mm,
            ),
        }
    }

    fn mcp_import_second_part_model(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        file_name: &str,
        step_bytes: &[u8],
    ) -> Result<CrossSurfaceParityOutcome, StepError> {
        let (dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p50_addm", project, None, Some(model_files))?;
        let m2_path = TempWorkspacePool::write_file(&dir, file_name, step_bytes)?;
        let add_resp = session.call_tool_ok(
            "project_models",
            json!({
                "action": "add",
                "path": m2_path.to_string_lossy(),
                "role": "part",
            }),
        )?;
        let second_id = add_resp["added"]["id"]
            .as_str()
            .or_else(|| add_resp["id"].as_str())
            .or_else(|| add_resp["model_id"].as_str())
            .ok_or_else(|| {
                StepError::Assertion(format!(
                    "MCP project_models(add) missing model id: {add_resp}"
                ))
            })?
            .to_string();

        let inspect_resp = session.call_tool_ok("setup_inspect", json!({ "setup": "0" }))?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;

        let placement_list_included = inspect_resp["part_placements"]
            .as_array()
            .or_else(|| inspect_resp["parts"].as_array())
            .and_then(|arr| {
                arr.iter()
                    .find(|p| p["model_id"].as_str() == Some(second_id.as_str()))
            })
            .and_then(|p| p["included"].as_bool());

        let mut all_files = model_files.clone();
        all_files.insert(file_name.to_string(), step_bytes.to_vec());
        let part_cads = crate::driver::load_part_cads_from_files(project, &all_files)?;
        let effective_included = project
            .effective_setup_part_placements(0, &part_cads)
            .iter()
            .find(|p| p.model_id == second_id)
            .map(|p| p.included);

        Ok(CrossSurfaceParityOutcome::SecondPartImported(
            P50SecondPartImportObs {
                second_model_id: second_id,
                effective_included,
                placement_list_included: placement_list_included.or(effective_included),
            },
        ))
    }

    fn mcp_add_default_cutter(
        &mut self,
        project: &mut ProjectDocument,
        cutter: DefaultCutterKind,
        diameter_mm: f64,
    ) -> Result<CrossSurfaceParityOutcome, StepError> {
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p50_tool", project, None, None)?;
        let resp = session.call_tool_ok(
            "tools_manage",
            json!({
                "action": "add",
                "scope": "project",
                "cutter_type": cutter.cli_mcp_slug(),
                "diameter_mm": diameter_mm,
            }),
        )?;
        let added_id = resp["added_tool_id"]
            .as_str()
            .ok_or_else(|| StepError::Assertion("MCP tools_manage missing added_tool_id".into()))?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        let tool: Tool = project
            .tools
            .iter()
            .find(|t| t.id.0 == added_id)
            .cloned()
            .ok_or_else(|| {
                StepError::Assertion(format!(
                    "added default tool '{added_id}' missing from reloaded MCP project"
                ))
            })?;
        Ok(CrossSurfaceParityOutcome::DefaultCutterAdded(tool))
    }

    fn mcp_set_operation_stepover(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        op_idx: usize,
        stepover_mm: f64,
    ) -> Result<CrossSurfaceParityOutcome, StepError> {
        let (_dir, proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_p50_so",
            project,
            None,
            (!model_files.is_empty()).then_some(model_files),
        )?;
        let _ = session.call_tool_ok(
            "op_edit",
            json!({
                "setup": setup_idx.to_string(),
                "op": op_idx.to_string(),
                "stepover": format!("{stepover_mm:.4}"),
            }),
        )?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        let op = project
            .setups
            .get(setup_idx)
            .and_then(|s| s.operations.get(op_idx))
            .ok_or_else(|| StepError::MissingState("reloaded MCP operation".into()))?;
        let effective_stepover_mm = extract_effective_stepover_mm(op).ok_or_else(|| {
            StepError::Assertion("missing effective stepover after MCP edit".into())
        })?;
        Ok(CrossSurfaceParityOutcome::OperationStepoverUpdated {
            effective_stepover_mm,
        })
    }

    fn mcp_submit_invalid_param(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        kind: InvalidCamParamKind,
    ) -> Result<CrossSurfaceParityOutcome, StepError> {
        let (_dir, _proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_p50_badp",
            project,
            None,
            (!model_files.is_empty()).then_some(model_files),
        )?;
        let res = match kind {
            InvalidCamParamKind::StockAnchor => session.call_tool_ok(
                "setup_set_wcs",
                json!({
                    "setup": "0",
                    "origin": "stock_box_point",
                    "anchor": "totally_invalid_anchor",
                }),
            ),
            InvalidCamParamKind::HeightExpression => session.call_tool_ok(
                "op_edit",
                json!({
                    "setup": "0",
                    "op": "0",
                    "bottom": "not_a_valid_height_ref",
                }),
            ),
            InvalidCamParamKind::CutterKind => session.call_tool_ok(
                "tools_manage",
                json!({
                    "action": "add",
                    "scope": "project",
                    "cutter_type": "bogus_cutter_type",
                    "diameter_mm": 6.0,
                }),
            ),
            InvalidCamParamKind::NonPositiveRpm => session.call_tool_ok(
                "op_edit",
                json!({
                    "setup": "0",
                    "op": "0",
                    "rpm": 0.0,
                }),
            ),
        };
        match res {
            Ok(_) => Ok(CrossSurfaceParityOutcome::InvalidParamRejected(
                P50ParamRejectOutcome {
                    kind,
                    rejected: false,
                    error_message: String::new(),
                },
            )),
            Err(e) => Ok(CrossSurfaceParityOutcome::InvalidParamRejected(
                P50ParamRejectOutcome {
                    kind,
                    rejected: true,
                    error_message: e.to_string(),
                },
            )),
        }
    }

    fn mcp_query_sample_catalog_slugs(
        &mut self,
        project: &ProjectDocument,
    ) -> Result<CrossSurfaceParityOutcome, StepError> {
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p50_samples", project, None, None)?;
        let resp = session.call_tool_ok("samples_manage", json!({ "action": "list" }))?;
        let arr = resp["samples"].as_array().ok_or_else(|| {
            StepError::Assertion("MCP samples_manage(list) missing samples array".into())
        })?;

        let mut mcp_slugs = BTreeSet::new();
        let mut drift_errors = Vec::new();
        let mut aliases_checked = 0usize;
        let mut all_aliases_resolved = true;

        for item in arr {
            let Some(slug) = item["slug"].as_str() else {
                drift_errors.push("MCP sample item missing slug".to_string());
                continue;
            };
            if !mcp_slugs.insert(slug.to_string()) {
                drift_errors.push(format!("duplicate MCP sample slug '{slug}'"));
            }
            let Some(id) = SampleCatalog::find_by_slug(slug) else {
                drift_errors.push(format!(
                    "MCP sample slug '{slug}' not found in SampleCatalog"
                ));
                continue;
            };
            if let Some(aliases) = item["aliases"].as_array() {
                for a in aliases {
                    if let Some(alias) = a.as_str() {
                        aliases_checked += 1;
                        if SampleCatalog::find_by_slug(alias) != Some(id) {
                            all_aliases_resolved = false;
                            drift_errors
                                .push(format!("MCP alias '{alias}' did not resolve to '{slug}'"));
                        }
                    }
                }
            }
        }

        let mut seen_gallery = BTreeSet::new();
        for g in GALLERY_CATALOG {
            let slug = g.id.spec().canonical_slug;
            if !seen_gallery.insert(slug) {
                drift_errors.push(format!("duplicate gallery slug '{slug}'"));
            }
            if !mcp_slugs.contains(slug) {
                drift_errors.push(format!(
                    "MCP samples_manage(list) missing canonical gallery slug '{slug}'"
                ));
            }
        }

        Ok(CrossSurfaceParityOutcome::SampleCatalogQueried(
            P50SampleCatalogObs {
                gallery_count: GALLERY_CATALOG.len(),
                canonical_slug_count: SAMPLE_CATALOG.len(),
                unique_canonical_slugs: seen_gallery.len(),
                aliases_checked,
                all_aliases_resolved,
                drift_errors,
            },
        ))
    }

    fn mcp_add_out_of_range_plate_clamp(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        fixture_idx: usize,
        strap_length_mm: f64,
        nose_overhang_mm: f64,
    ) -> Result<CrossSurfaceParityOutcome, StepError> {
        let fixture_id = project
            .setups
            .get(setup_idx)
            .and_then(|s| s.fixtures.get(fixture_idx))
            .map(|f| f.id.clone())
            .ok_or_else(|| StepError::MissingState("fixture plate".into()))?;
        let (_dir, proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_p50_clamp",
            project,
            None,
            (!model_files.is_empty()).then_some(model_files),
        )?;
        let _ = session.call_tool_ok(
            "workholding_add",
            json!({
                "setup": setup_idx.to_string(),
                "kind": "plate_clamp",
                "fixture": fixture_id,
                "grid": [0, 0],
                "strap_length_mm": strap_length_mm,
                "strap_width_mm": 16.0,
                "strap_height_mm": 10.0,
                "nose_overhang_mm": nose_overhang_mm,
                "snap": true,
            }),
        )?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        let clamp_count = match &project.setups[setup_idx].fixtures[fixture_idx].kind {
            chip_cam::FixtureKind::FixturePlate { clamps, .. } => clamps.len(),
            _ => 0,
        };
        Ok(CrossSurfaceParityOutcome::OutOfRangePlateClampAdded { clamp_count })
    }
}
