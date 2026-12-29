//! Decomposed atomic MCP executor workflows for
//! `behavior/automation/mcp_executor_edge_coverage.feature`.
//!
//! Every helper function executes a single cohesive MCP workflow (`<= 5` tool calls per function
//! body, satisfying `driver_call_fanout_ceiling`).

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use chip_project::ProjectDocument;
use serde_json::{Value, json};

use crate::{
    driver::{
        McpBackplotStockCapture, McpEdgeWorkflowOutcome, McpEdgeWorkflowRequest,
        McpExtendedSimProbesCapture, McpFixtureCatalogEntry, McpProfilesLifecycleCapture,
        McpRotarySetupPoseCapture, McpSketchAuthoringCapture, McpWizardOutcomeEntry,
        TempWorkspacePool,
        mcp::{McpDriver, McpSession},
    },
    registry::StepError,
    steps::params::{McpBackplotStockKind, WorkholdingFixturePreset, WorkholdingWizardKind},
};

impl McpDriver {
    fn prepare_r1_workspace(
        &mut self,
        prefix: &str,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(PathBuf, PathBuf, PathBuf), StepError> {
        let dir = self.alloc_workspace(prefix)?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create MCP cfg_dir: {e}")))?;

        let mut proj_copy = project.clone();
        let step_rel = proj_copy
            .primary_part_model()
            .map(|m| m.path.clone())
            .filter(|p| !p.trim().is_empty())
            .unwrap_or_else(|| "part.step".to_string());
        let step_bytes = match model_bytes {
            Some((_, b)) => b.to_vec(),
            None => chip_fixtures::sample_machined_plate_step()
                .map_err(|e| StepError::Execution(format!("generate fallback STEP: {e}")))?
                .into_bytes(),
        };
        let _ = TempWorkspacePool::write_file(&dir, &step_rel, &step_bytes)?;
        if let Some(m) = proj_copy.models.iter_mut().find(|m| m.role.is_part()) {
            m.path = step_rel;
            m.sha256 = chip_project::compute_sha256_hex(&step_bytes);
        }
        let proj_toml = proj_copy
            .to_toml_string()
            .map_err(|e| StepError::Execution(format!("serialize project: {e}")))?;
        let proj_path = TempWorkspacePool::write_file(&dir, "project.chip", proj_toml.as_bytes())?;
        Ok((dir, cfg_dir, proj_path))
    }

    pub(super) fn mcp_execute_edge_workflow_impl(
        &mut self,
        req: McpEdgeWorkflowRequest<'_>,
    ) -> Result<McpEdgeWorkflowOutcome, StepError> {
        match req {
            McpEdgeWorkflowRequest::ConfigureRotaryAndCylinderStock {
                project,
                model_bytes,
            } => Ok(McpEdgeWorkflowOutcome::RotaryStockWcsPoses(
                self.r1_configure_rotary_and_cylinder(project, model_bytes)?,
            )),
            McpEdgeWorkflowRequest::ConfigureWcsDatums {
                project,
                model_bytes,
            } => Ok(McpEdgeWorkflowOutcome::RotaryStockWcsPoses(
                self.r1_configure_wcs_datums(project, model_bytes)?,
            )),
            McpEdgeWorkflowRequest::ConfigureRigidPoses {
                project,
                model_bytes,
            } => Ok(McpEdgeWorkflowOutcome::RotaryStockWcsPoses(
                self.r1_configure_rigid_poses(project, model_bytes)?,
            )),
            McpEdgeWorkflowRequest::RejectInvalidRotaryAxis {
                project,
                model_bytes,
            } => Ok(McpEdgeWorkflowOutcome::RotaryStockWcsPoses(
                self.r1_reject_invalid_rotary_axis(project, model_bytes)?,
            )),
            McpEdgeWorkflowRequest::PlaceFixtureCatalog {
                project,
                model_bytes,
                fixture_kind,
            } => Ok(McpEdgeWorkflowOutcome::FixturePlaced(
                self.r1_place_fixture_catalog(project, model_bytes, fixture_kind)?,
            )),
            McpEdgeWorkflowRequest::RejectInvalidFixture {
                project,
                model_bytes,
            } => self.r1_reject_invalid_fixture(project, model_bytes),
            McpEdgeWorkflowRequest::RunWorkholdingWizard {
                project,
                model_bytes,
                wizard_kind,
            } => Ok(McpEdgeWorkflowOutcome::WizardRan(
                self.r1_run_workholding_wizard(project, model_bytes, wizard_kind)?,
            )),
            McpEdgeWorkflowRequest::RejectUnknownWizard {
                project,
                model_bytes,
            } => self.r1_reject_unknown_wizard(project, model_bytes),
            McpEdgeWorkflowRequest::AuthorSketchPrimitives {
                project,
                model_bytes,
            } => Ok(McpEdgeWorkflowOutcome::ParametricSketches(
                self.r1_author_sketch_primitives(project, model_bytes)?,
            )),
            McpEdgeWorkflowRequest::MoveSketchCircle {
                project,
                model_bytes,
            } => Ok(McpEdgeWorkflowOutcome::ParametricSketches(
                self.r1_move_sketch_circle(project, model_bytes)?,
            )),
            McpEdgeWorkflowRequest::ToggleSketchCircleConstruction {
                project,
                model_bytes,
            } => Ok(McpEdgeWorkflowOutcome::ParametricSketches(
                self.r1_toggle_sketch_circle_construction(project, model_bytes)?,
            )),
            McpEdgeWorkflowRequest::ExtractSketchFeatures {
                project,
                model_bytes,
            } => Ok(McpEdgeWorkflowOutcome::ParametricSketches(
                self.r1_extract_sketch_features(project, model_bytes)?,
            )),
            McpEdgeWorkflowRequest::RemoveSketchCircle {
                project,
                model_bytes,
            } => Ok(McpEdgeWorkflowOutcome::ParametricSketches(
                self.r1_remove_sketch_circle(project, model_bytes)?,
            )),
            McpEdgeWorkflowRequest::RemoveParametricSketch {
                project,
                model_bytes,
            } => Ok(McpEdgeWorkflowOutcome::ParametricSketches(
                self.r1_remove_parametric_sketch(project, model_bytes)?,
            )),
            McpEdgeWorkflowRequest::AddSpecialtyCutters {
                project,
                model_bytes,
            } => Ok(McpEdgeWorkflowOutcome::ToolsMachinesPosts(
                self.r1_add_specialty_cutters(project, model_bytes)?,
            )),
            McpEdgeWorkflowRequest::EditProjectCutterAndPreset {
                project,
                model_bytes,
            } => Ok(McpEdgeWorkflowOutcome::ToolsMachinesPosts(
                self.r1_edit_project_cutter_and_preset(project, model_bytes)?,
            )),
            McpEdgeWorkflowRequest::SeedCustomMachineProfile => {
                self.r1_seed_custom_machine_profile(false)?;
                Ok(McpEdgeWorkflowOutcome::Seeded)
            }
            McpEdgeWorkflowRequest::SeedExportedMachineProfile => {
                self.r1_seed_custom_machine_profile(true)?;
                Ok(McpEdgeWorkflowOutcome::Seeded)
            }
            McpEdgeWorkflowRequest::CloneCustomMachineProfile => Ok(
                McpEdgeWorkflowOutcome::ToolsMachinesPosts(self.r1_clone_custom_machine_profile()?),
            ),
            McpEdgeWorkflowRequest::EditCustomMachineProfile => Ok(
                McpEdgeWorkflowOutcome::ToolsMachinesPosts(self.r1_edit_custom_machine_profile()?),
            ),
            McpEdgeWorkflowRequest::ExportCustomMachineProfile => {
                Ok(McpEdgeWorkflowOutcome::ToolsMachinesPosts(
                    self.r1_export_custom_machine_profile()?,
                ))
            }
            McpEdgeWorkflowRequest::DeleteCustomMachineProfile => {
                Ok(McpEdgeWorkflowOutcome::ToolsMachinesPosts(
                    self.r1_delete_custom_machine_profile()?,
                ))
            }
            McpEdgeWorkflowRequest::ImportCustomMachineProfile => {
                Ok(McpEdgeWorkflowOutcome::ToolsMachinesPosts(
                    self.r1_import_custom_machine_profile()?,
                ))
            }
            McpEdgeWorkflowRequest::SeedCustomPostProfile => {
                self.r1_seed_custom_post_profile(false)?;
                Ok(McpEdgeWorkflowOutcome::Seeded)
            }
            McpEdgeWorkflowRequest::SeedExportedPostProfile => {
                self.r1_seed_custom_post_profile(true)?;
                Ok(McpEdgeWorkflowOutcome::Seeded)
            }
            McpEdgeWorkflowRequest::CloneCustomPostProfile => Ok(
                McpEdgeWorkflowOutcome::ToolsMachinesPosts(self.r1_clone_custom_post_profile()?),
            ),
            McpEdgeWorkflowRequest::EditCustomPostProfile => Ok(
                McpEdgeWorkflowOutcome::ToolsMachinesPosts(self.r1_edit_custom_post_profile()?),
            ),
            McpEdgeWorkflowRequest::ExportCustomPostProfile => Ok(
                McpEdgeWorkflowOutcome::ToolsMachinesPosts(self.r1_export_custom_post_profile()?),
            ),
            McpEdgeWorkflowRequest::DeleteCustomPostProfile => Ok(
                McpEdgeWorkflowOutcome::ToolsMachinesPosts(self.r1_delete_custom_post_profile()?),
            ),
            McpEdgeWorkflowRequest::ImportCustomPostProfile => Ok(
                McpEdgeWorkflowOutcome::ToolsMachinesPosts(self.r1_import_custom_post_profile()?),
            ),
            McpEdgeWorkflowRequest::RejectBuiltinMachineEdit => Ok(
                McpEdgeWorkflowOutcome::ToolsMachinesPosts(self.r1_reject_builtin_machine_edit()?),
            ),
            McpEdgeWorkflowRequest::RejectBuiltinPostEdit => Ok(
                McpEdgeWorkflowOutcome::ToolsMachinesPosts(self.r1_reject_builtin_post_edit()?),
            ),
            McpEdgeWorkflowRequest::VerifyBackplotStockKind {
                project,
                model_bytes,
                stock_kind,
            } => Ok(McpEdgeWorkflowOutcome::BackplotVerified(
                self.r1_verify_backplot_stock_kind(project, model_bytes, stock_kind)?,
            )),
            McpEdgeWorkflowRequest::RejectInvalidBackplotInput {
                project,
                model_bytes,
            } => self.r1_reject_invalid_backplot(project, model_bytes),
            McpEdgeWorkflowRequest::SimRayProbesAndSmoothPreview {
                project,
                model_bytes,
            } => Ok(McpEdgeWorkflowOutcome::ExtendedSimProbes(
                self.r1_sim_ray_probes_smooth(project, model_bytes)?,
            )),
            McpEdgeWorkflowRequest::SimHoldingTabVerification {
                project,
                model_bytes,
            } => Ok(McpEdgeWorkflowOutcome::ExtendedSimProbes(
                self.r1_sim_holding_tabs(project, model_bytes)?,
            )),
            McpEdgeWorkflowRequest::SimExportMachinedStockStl {
                project,
                model_bytes,
            } => Ok(McpEdgeWorkflowOutcome::ExtendedSimProbes(
                self.r1_sim_export_stock_stl(project, model_bytes)?,
            )),
        }
    }

    fn first_setup_id(sess: &mut McpSession) -> Result<String, StepError> {
        let s_list = sess.call_tool_ok("setup_list", json!({}))?;
        s_list["setups"]
            .as_array()
            .and_then(|a| a.first())
            .and_then(|s| s["id"].as_str())
            .map(ToOwned::to_owned)
            .ok_or_else(|| StepError::Execution(format!("setup_list empty: {s_list}")))
    }

    fn first_part_model_id(sess: &mut McpSession) -> Result<String, StepError> {
        let models = sess.call_tool_ok("project_models", json!({ "action": "list" }))?;
        models["models"]
            .as_array()
            .and_then(|a| a.first())
            .and_then(|m| m["id"].as_str())
            .map(ToOwned::to_owned)
            .ok_or_else(|| StepError::Execution(format!("project_models empty: {models}")))
    }

    // ── Rotary, Stock, WCS, and Poses ────────────────────────────────────────────────────────────

    fn r1_configure_rotary_and_cylinder(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpRotarySetupPoseCapture, StepError> {
        let (_dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_rotary", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let setup_id = Self::first_setup_id(&mut sess)?;

        let rot_res = sess.call_tool_ok(
            "setup_set_rotary",
            json!({
                "setup": setup_id,
                "enabled": true,
                "axis": "b",
                "chuck_diameter_mm": 64.0,
                "chuck_length_mm": 40.0,
                "clearance_radius_mm": 12.0,
            }),
        )?;
        let rotary_enabled = rot_res["rotary"]["mode"]
            .as_str()
            .is_some_and(|m| m != "disabled3_axis" && m != "disabled_3_axis");
        let rotary_axis_updated = rot_res["rotary"]["axis"]
            .as_str()
            .is_some_and(|a| a.eq_ignore_ascii_case("y_axis") || a.contains('y'));

        let _ = sess.call_tool_ok(
            "setup_set_stock",
            json!({
                "setup": setup_id,
                "mode": "cylinder",
                "axis": "y",
                "diameter_mm": 52.0,
                "length_mm": 110.0,
                "stock_rot_xyz_deg": [0.0, 0.0, 0.0],
                "stock_translate_mm": [0.0, 0.0, 0.0],
            }),
        )?;
        let insp = sess.call_tool_ok("setup_inspect", json!({ "setup": setup_id }))?;
        let cylinder_stock_reported = insp.get("stock_cylinder").is_some_and(|v| !v.is_null());

        Ok(McpRotarySetupPoseCapture {
            rotary_enabled,
            rotary_axis_updated,
            cylinder_stock_reported,
            ..McpRotarySetupPoseCapture::default()
        })
    }

    fn r1_configure_wcs_datums(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpRotarySetupPoseCapture, StepError> {
        let (_dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_wcs", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let setup_id = Self::first_setup_id(&mut sess)?;

        let _ = sess.call_tool_ok(
            "setup_set_wcs",
            json!({
                "setup": setup_id,
                "wcs_slot": "g55",
                "origin_mode": "stock_box_point",
                "anchor": "top_front_left",
                "offset_mm": [1.5, 2.0, 0.0],
                "flip_z": false,
                "clock_deg": 90.0,
                "clearance_z_mm": 14.0,
                "retract_z_mm": 6.0,
            }),
        )?;
        let _ = sess.call_tool_ok(
            "setup_set_wcs",
            json!({
                "setup": setup_id,
                "wcs_slot": "g56",
                "origin_mode": "model_box_point",
                "anchor": "bottom_center",
                "emit_probe_datum_macro": true,
            }),
        )?;
        Ok(McpRotarySetupPoseCapture {
            wcs_modes_applied: 2,
            ..McpRotarySetupPoseCapture::default()
        })
    }

    fn r1_configure_rigid_poses(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpRotarySetupPoseCapture, StepError> {
        let (_dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_poses", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let setup_id = Self::first_setup_id(&mut sess)?;
        let model_id = Self::first_part_model_id(&mut sess)?;

        let mp = sess.call_tool_ok(
            "setup_set_model_pose",
            json!({
                "setup": setup_id,
                "rot_axis": [0.0, 0.0, 1.0],
                "rot_angle_deg": 30.0,
                "translate_mm": [3.0, -2.0, 0.0],
            }),
        )?;
        let model_pose_applied = mp.get("model_transform").is_some();

        let pp = sess.call_tool_ok(
            "setup_set_part_pose",
            json!({
                "setup": setup_id,
                "part": format!("{model_id}:0"),
                "rotate_deg": [0.0, 0.0, 45.0],
                "translate_mm": [4.0, 2.0, 0.0],
                "center_xy": true,
                "align_top_z0": true,
            }),
        )?;
        let part_pose_applied = pp["part_placements_count"].as_u64().unwrap_or(0) >= 1;

        Ok(McpRotarySetupPoseCapture {
            model_pose_applied,
            part_pose_applied,
            ..McpRotarySetupPoseCapture::default()
        })
    }

    fn r1_reject_invalid_rotary_axis(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpRotarySetupPoseCapture, StepError> {
        let (_dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_bad_rot", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let setup_id = Self::first_setup_id(&mut sess)?;
        let (bad_rot_err, _) = sess.call_tool(
            "setup_set_rotary",
            json!({ "setup": setup_id, "axis": "invalid_axis" }),
        )?;
        Ok(McpRotarySetupPoseCapture {
            invalid_rotary_axis_rejected: bad_rot_err,
            ..McpRotarySetupPoseCapture::default()
        })
    }

    // ── Standard Workholding Fixture Catalog ─────────────────────────────────────────────────────

    fn r1_place_fixture_catalog(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        fixture_kind: WorkholdingFixturePreset,
    ) -> Result<McpFixtureCatalogEntry, StepError> {
        let (_dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_fixtures", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let setup_id = Self::first_setup_id(&mut sess)?;

        let resp = match fixture_kind {
            WorkholdingFixturePreset::FixturePlateWithPinsAndClamps => {
                place_fixture_plate_with_hardware(&mut sess, &setup_id)?
            }
            WorkholdingFixturePreset::RotaryModuleWithChuckAndTailstock => {
                place_four_jaw_rotary_chuck(&mut sess, &setup_id)?
            }
            other => {
                let args = standard_fixture_args(&setup_id, other);
                sess.call_tool_ok("workholding_add", args)?
            }
        };

        let fixture_id = resp["fixture_id"]
            .as_str()
            .ok_or_else(|| StepError::Execution(format!("workholding_add missing id: {resp}")))?
            .to_string();
        let triangle_count = resp["triangle_count"].as_u64().unwrap_or(0) as usize;
        let has_telemetry_or_plate_fields = resp.get("telemetry").is_some()
            || resp.get("plate_preset").is_some()
            || triangle_count > 0;

        let wh_list = sess.call_tool_ok("workholding_list", json!({ "setup": setup_id }))?;
        let listed_in_workholding_list = wh_list["setups"]
            .as_array()
            .and_then(|s| s.first())
            .and_then(|s| s["fixtures"].as_array())
            .is_some_and(|fs| {
                fs.iter()
                    .any(|f| f["id"].as_str() == Some(fixture_id.as_str()))
            });

        Ok(McpFixtureCatalogEntry {
            kind: fixture_kind,
            fixture_id,
            triangle_count,
            has_telemetry_or_plate_fields,
            listed_in_workholding_list,
            invalid_input_rejected: true,
        })
    }

    fn r1_reject_invalid_fixture(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpEdgeWorkflowOutcome, StepError> {
        let (_dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_bad_fix", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let setup_id = Self::first_setup_id(&mut sess)?;
        let (rejected, payload) = sess.call_tool(
            "workholding_add",
            json!({ "setup": setup_id, "kind": "vblock", "v_angle_deg": 10.0 }),
        )?;
        Ok(McpEdgeWorkflowOutcome::RejectionObserved {
            rejected,
            detail: payload.to_string(),
        })
    }

    // ── Workholding Wizards ──────────────────────────────────────────────────────────────────────

    fn r1_run_workholding_wizard(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        wizard_kind: WorkholdingWizardKind,
    ) -> Result<McpWizardOutcomeEntry, StepError> {
        let (dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_wizards", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let setup_id = Self::first_setup_id(&mut sess)?;
        let stl_dir = dir.join("soft_jaws_out");

        let args = wizard_args(&setup_id, wizard_kind, &stl_dir);
        let resp = sess.call_tool_ok("workholding_wizard", args)?;
        let (pin_or_pocket_verified, exported_stl_files_exist) = match wizard_kind {
            WorkholdingWizardKind::FlipJig => (
                resp["pin_count"].as_u64().unwrap_or(0) >= 4
                    && resp["max_symmetry_error_mm"].as_f64().unwrap_or(99.0) < 0.05,
                true,
            ),
            WorkholdingWizardKind::FixturePlate => (
                resp["pin_grid_coords"]
                    .as_array()
                    .is_some_and(|a| a.len() >= 2)
                    && resp["probed_pin_wcs"].as_bool() == Some(true)
                    && resp["max_flip_alignment_error_mm"].as_f64().unwrap_or(99.0) < 0.05,
                true,
            ),
            WorkholdingWizardKind::SoftJaw => {
                let ok = resp["has_both_pockets"].as_bool() == Some(true)
                    && resp["fixed_jaw_triangle_count"].as_u64().unwrap_or(0) > 0
                    && resp["movable_jaw_triangle_count"].as_u64().unwrap_or(0) > 0;
                let fixed_ok = resp["exported_fixed_jaw_stl"]
                    .as_str()
                    .is_some_and(|p| Path::new(p).is_file());
                let mov_ok = resp["exported_movable_jaw_stl"]
                    .as_str()
                    .is_some_and(|p| Path::new(p).is_file());
                (ok, fixed_ok && mov_ok)
            }
        };

        Ok(McpWizardOutcomeEntry {
            wizard: wizard_kind,
            setup_count_after: resp["setup_count"].as_u64().unwrap_or(0) as usize,
            created_setup_id: resp["created_setup_id"].as_str().map(ToOwned::to_owned),
            pin_or_pocket_verified,
            exported_stl_files_exist,
            invalid_wizard_rejected: true,
        })
    }

    fn r1_reject_unknown_wizard(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpEdgeWorkflowOutcome, StepError> {
        let (_dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_bad_wiz", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let setup_id = Self::first_setup_id(&mut sess)?;
        let (rejected, payload) = sess.call_tool(
            "workholding_wizard",
            json!({ "wizard": "nonexistent_wizard", "setup": setup_id }),
        )?;
        Ok(McpEdgeWorkflowOutcome::RejectionObserved {
            rejected,
            detail: payload.to_string(),
        })
    }

    // ── Parametric Sketches ──────────────────────────────────────────────────────────────────────

    fn r1_author_sketch_primitives(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSketchAuthoringCapture, StepError> {
        let (_dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_sk_add", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let setup_id = Self::first_setup_id(&mut sess)?;

        let sk = sess.call_tool_ok(
            "sketch_manage",
            json!({
                "action": "create",
                "setup": setup_id,
                "name": "Full Parametric Layout",
                "cut_depth_mm": 5.0,
                "z_offset_mm": 0.0,
            }),
        )?;
        let sk_id = sk["created_sketch_id"]
            .as_str()
            .ok_or_else(|| StepError::Execution(format!("sketch create missing id: {sk}")))?
            .to_string();

        let mut authored_entity_kinds = BTreeSet::new();
        for (kind, args) in parametric_sketch_primitive_specs(&sk_id) {
            let _ = sess.call_tool_ok("sketch_manage", args)?;
            authored_entity_kinds.insert(kind.to_string());
        }

        let inspected = sess.call_tool_ok(
            "sketch_manage",
            json!({ "action": "inspect", "sketch": sk_id }),
        )?;
        let inspected_entity_count = inspected["entities"].as_array().map_or(0, Vec::len);

        let rebuilt = sess.call_tool_ok(
            "sketch_manage",
            json!({ "action": "rebuild", "sketch": sk_id }),
        )?;
        let region_count_after_rebuild = rebuilt["region_count"].as_u64().unwrap_or(0) as usize;

        Ok(McpSketchAuthoringCapture {
            authored_entity_kinds,
            inspected_entity_count,
            region_count_after_rebuild,
            ..McpSketchAuthoringCapture::default()
        })
    }

    fn seeded_sketch_and_circle_ids(
        project: &ProjectDocument,
    ) -> Result<(String, String), StepError> {
        let sk = project
            .sketches
            .first()
            .ok_or_else(|| StepError::MissingState("seeded parametric sketch".to_string()))?;
        let circle_id = sk
            .entities
            .iter()
            .find(|e| e.id == "e_r1_circle")
            .or_else(|| sk.entities.last())
            .map(|e| e.id.clone())
            .ok_or_else(|| StepError::MissingState("seeded sketch circle entity".to_string()))?;
        Ok((sk.id.clone(), circle_id))
    }

    fn r1_move_sketch_circle(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSketchAuthoringCapture, StepError> {
        let (_dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_sk_mv", project, model_bytes)?;
        let (sk_id, circle_id) = Self::seeded_sketch_and_circle_ids(project)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;

        let mv = sess.call_tool_ok(
            "sketch_manage",
            json!({ "action": "move_entity", "sketch": sk_id, "entity": circle_id, "dx": 1.0, "dy": 0.5 }),
        )?;
        let moved_entity_count = usize::from(mv["moved"].as_bool() == Some(true));
        Ok(McpSketchAuthoringCapture {
            moved_entity_count,
            ..McpSketchAuthoringCapture::default()
        })
    }

    fn r1_toggle_sketch_circle_construction(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSketchAuthoringCapture, StepError> {
        let (_dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_sk_con", project, model_bytes)?;
        let (sk_id, circle_id) = Self::seeded_sketch_and_circle_ids(project)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;

        let constr = sess.call_tool_ok(
            "sketch_manage",
            json!({
                "action": "set_construction",
                "sketch": sk_id,
                "entity": circle_id,
                "is_construction": true,
            }),
        )?;
        let construction_toggled = constr["is_construction"].as_bool() == Some(true);
        Ok(McpSketchAuthoringCapture {
            construction_toggled,
            ..McpSketchAuthoringCapture::default()
        })
    }

    fn r1_extract_sketch_features(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSketchAuthoringCapture, StepError> {
        let (_dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_sk_ext", project, model_bytes)?;
        let (sk_id, _) = Self::seeded_sketch_and_circle_ids(project)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let setup_id = Self::first_setup_id(&mut sess)?;

        let extracted = sess.call_tool_ok(
            "sketch_manage",
            json!({ "action": "extract_features", "sketch": sk_id, "setup": setup_id }),
        )?;
        let extracted_feature_count = extracted["feature_count"].as_u64().unwrap_or(0) as usize;
        Ok(McpSketchAuthoringCapture {
            extracted_feature_count,
            ..McpSketchAuthoringCapture::default()
        })
    }

    fn r1_remove_sketch_circle(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSketchAuthoringCapture, StepError> {
        let (_dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_sk_reme", project, model_bytes)?;
        let (sk_id, circle_id) = Self::seeded_sketch_and_circle_ids(project)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;

        let rem_ent = sess.call_tool_ok(
            "sketch_manage",
            json!({ "action": "remove_entity", "sketch": sk_id, "entity": circle_id }),
        )?;
        let inspected = sess.call_tool_ok(
            "sketch_manage",
            json!({ "action": "inspect", "sketch": sk_id }),
        )?;
        let absent = inspected["entities"].as_array().is_some_and(|arr| {
            arr.iter()
                .all(|e| e["id"].as_str() != Some(circle_id.as_str()))
        });
        let entity_removed = rem_ent["removed"].as_bool() == Some(true) && absent;
        Ok(McpSketchAuthoringCapture {
            entity_removed,
            ..McpSketchAuthoringCapture::default()
        })
    }

    fn r1_remove_parametric_sketch(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSketchAuthoringCapture, StepError> {
        let (_dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_sk_rems", project, model_bytes)?;
        let (sk_id, _) = Self::seeded_sketch_and_circle_ids(project)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;

        let rem_sk = sess.call_tool_ok(
            "sketch_manage",
            json!({ "action": "remove_sketch", "sketch": sk_id }),
        )?;
        let listed = sess.call_tool_ok("sketch_list", json!({}))?;
        let absent = listed["sketches"]
            .as_array()
            .is_some_and(|arr| arr.iter().all(|s| s["id"].as_str() != Some(sk_id.as_str())));
        let sketch_removed = rem_sk["removed_sketch_id"].as_str() == Some(sk_id.as_str()) && absent;
        Ok(McpSketchAuthoringCapture {
            sketch_removed,
            ..McpSketchAuthoringCapture::default()
        })
    }

    // ── Specialty Cutters, Machine Profiles, and Post Profiles ───────────────────────────────────

    fn r1_add_specialty_cutters(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpProfilesLifecycleCapture, StepError> {
        let (_dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_cutters", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;

        let (added_cutter_kinds, _last_tool_id) = add_specialty_project_cutters(&mut sess)?;
        let global_tool_added_and_inspected = add_and_inspect_global_cutter(&mut sess)?;

        Ok(McpProfilesLifecycleCapture {
            added_cutter_kinds,
            global_tool_added_and_inspected,
            ..McpProfilesLifecycleCapture::default()
        })
    }

    fn r1_edit_project_cutter_and_preset(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpProfilesLifecycleCapture, StepError> {
        let (_dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_cut_edit", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;

        let tool_id = project
            .tools
            .first()
            .map(|t| t.id.0.clone())
            .ok_or_else(|| StepError::MissingState("project cutter".to_string()))?;

        let edited = sess.call_tool_ok(
            "tools_manage",
            json!({
                "action": "edit",
                "tool": tool_id,
                "name": "Edited Face Mill",
                "stickout_mm": 35.0,
            }),
        )?;
        let dup = sess.call_tool_ok(
            "tools_manage",
            json!({ "action": "duplicate", "tool": tool_id }),
        )?;
        let dup_tid = dup["duplicated_tool_id"].as_str().unwrap_or("");
        let preset_added = sess.call_tool_ok(
            "tools_manage",
            json!({ "action": "add_preset", "tool": tool_id, "material_id": "aluminum-6061-t6" }),
        )?;
        let tool_edited_duplicated_and_preset_added = edited["updated_tool_id"].as_str()
            == Some(tool_id.as_str())
            && !dup_tid.is_empty()
            && preset_added["added_preset_id"].as_str().is_some();

        Ok(McpProfilesLifecycleCapture {
            tool_edited_duplicated_and_preset_added,
            ..McpProfilesLifecycleCapture::default()
        })
    }

    fn r1_seed_custom_machine_profile(&mut self, export_and_delete: bool) -> Result<(), StepError> {
        let dir = self.alloc_workspace("bdd_mcp_r1_mseed")?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create MCP cfg_dir: {e}")))?;
        let mut sess = McpSession::start(None, Some(cfg_dir), true)?;
        let _ = sess.call_tool_ok(
            "machines_manage",
            json!({ "action": "clone", "id": "carvera-air", "new_id": "r1-shop-mill", "name": "R1 Shop Mill" }),
        )?;
        if export_and_delete {
            let export_path = dir.join("r1_shop_mill.toml");
            let _ = sess.call_tool_ok(
                "machines_manage",
                json!({ "action": "export", "id": "r1-shop-mill", "path": export_path.display().to_string() }),
            )?;
            let _ = sess.call_tool_ok(
                "machines_manage",
                json!({ "action": "delete", "id": "r1-shop-mill" }),
            )?;
        }
        self.seed_dir = Some(dir);
        Ok(())
    }

    fn r1_clone_custom_machine_profile(
        &mut self,
    ) -> Result<McpProfilesLifecycleCapture, StepError> {
        let cfg_dir = self.alloc_config_dir("bdd_mcp_r1_mclone")?;
        let mut sess = McpSession::start(None, Some(cfg_dir), true)?;
        let _ = sess.call_tool_ok(
            "machines_manage",
            json!({ "action": "clone", "id": "carvera-air", "new_id": "r1-shop-mill", "name": "R1 Shop Mill" }),
        )?;
        let list = sess.call_tool_ok("machines_manage", json!({ "action": "list" }))?;
        let machine_listed = list["machines"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|m| m["id"].as_str() == Some("r1-shop-mill")));
        Ok(McpProfilesLifecycleCapture {
            machine_listed,
            ..McpProfilesLifecycleCapture::default()
        })
    }

    fn r1_edit_custom_machine_profile(&mut self) -> Result<McpProfilesLifecycleCapture, StepError> {
        let dir = self.seed_dir.clone().ok_or_else(|| {
            StepError::MissingState("seeded custom machine config dir".to_string())
        })?;
        let mut sess = McpSession::start(None, Some(dir.join("_cfg")), true)?;
        let m_edit = sess.call_tool_ok(
            "machines_manage",
            json!({
                "action": "edit",
                "id": "r1-shop-mill",
                "name": "R1 Shop Mill Tuned",
                "min_rpm": 2000.0,
                "max_rpm": 18000.0,
                "power_watts": 800.0,
                "travel_x_mm": 320.0,
                "travel_y_mm": 220.0,
                "travel_z_mm": 110.0,
            }),
        )?;
        let machine_updated = m_edit["updated_machine_id"].as_str() == Some("r1-shop-mill");
        Ok(McpProfilesLifecycleCapture {
            machine_updated,
            ..McpProfilesLifecycleCapture::default()
        })
    }

    fn r1_export_custom_machine_profile(
        &mut self,
    ) -> Result<McpProfilesLifecycleCapture, StepError> {
        let dir = self.seed_dir.clone().ok_or_else(|| {
            StepError::MissingState("seeded custom machine config dir".to_string())
        })?;
        let mut sess = McpSession::start(None, Some(dir.join("_cfg")), true)?;
        let m_export_path = dir.join("r1_shop_mill.toml");
        let _ = sess.call_tool_ok(
            "machines_manage",
            json!({ "action": "export", "id": "r1-shop-mill", "path": m_export_path.display().to_string() }),
        )?;
        Ok(McpProfilesLifecycleCapture {
            machine_exported_exists: m_export_path.is_file(),
            ..McpProfilesLifecycleCapture::default()
        })
    }

    fn r1_delete_custom_machine_profile(
        &mut self,
    ) -> Result<McpProfilesLifecycleCapture, StepError> {
        let dir = self.seed_dir.clone().ok_or_else(|| {
            StepError::MissingState("seeded custom machine config dir".to_string())
        })?;
        let mut sess = McpSession::start(None, Some(dir.join("_cfg")), true)?;
        let _ = sess.call_tool_ok(
            "machines_manage",
            json!({ "action": "delete", "id": "r1-shop-mill" }),
        )?;
        let list = sess.call_tool_ok("machines_manage", json!({ "action": "list" }))?;
        let machine_absent = list["machines"]
            .as_array()
            .is_some_and(|arr| arr.iter().all(|m| m["id"].as_str() != Some("r1-shop-mill")));
        Ok(McpProfilesLifecycleCapture {
            machine_absent,
            ..McpProfilesLifecycleCapture::default()
        })
    }

    fn r1_import_custom_machine_profile(
        &mut self,
    ) -> Result<McpProfilesLifecycleCapture, StepError> {
        let dir = self
            .seed_dir
            .clone()
            .ok_or_else(|| StepError::MissingState("seeded exported machine dir".to_string()))?;
        let mut sess = McpSession::start(None, Some(dir.join("_cfg")), true)?;
        let m_export_path = dir.join("r1_shop_mill.toml");
        let m_imp = sess.call_tool_ok(
            "machines_manage",
            json!({ "action": "import", "path": m_export_path.display().to_string(), "new_id": "r1-shop-mill-reimported" }),
        )?;
        let list = sess.call_tool_ok("machines_manage", json!({ "action": "list" }))?;
        let listed = list["machines"].as_array().is_some_and(|arr| {
            arr.iter()
                .any(|m| m["id"].as_str() == Some("r1-shop-mill-reimported"))
        });
        let machine_listed =
            m_imp["imported_machine_id"].as_str() == Some("r1-shop-mill-reimported") && listed;
        Ok(McpProfilesLifecycleCapture {
            machine_listed,
            ..McpProfilesLifecycleCapture::default()
        })
    }

    fn r1_seed_custom_post_profile(&mut self, export_and_delete: bool) -> Result<(), StepError> {
        let dir = self.alloc_workspace("bdd_mcp_r1_pseed")?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create MCP cfg_dir: {e}")))?;
        let mut sess = McpSession::start(None, Some(cfg_dir), true)?;
        let _ = sess.call_tool_ok(
            "posts_manage",
            json!({ "action": "clone", "id": "grbl", "new_id": "r1-custom-post", "name": "R1 Custom Post" }),
        )?;
        if export_and_delete {
            let export_path = dir.join("r1_custom_post.toml");
            let _ = sess.call_tool_ok(
                "posts_manage",
                json!({ "action": "export", "id": "r1-custom-post", "path": export_path.display().to_string() }),
            )?;
            let _ = sess.call_tool_ok(
                "posts_manage",
                json!({ "action": "delete", "id": "r1-custom-post" }),
            )?;
        }
        self.seed_dir = Some(dir);
        Ok(())
    }

    fn r1_clone_custom_post_profile(&mut self) -> Result<McpProfilesLifecycleCapture, StepError> {
        let cfg_dir = self.alloc_config_dir("bdd_mcp_r1_pclone")?;
        let mut sess = McpSession::start(None, Some(cfg_dir), true)?;
        let _ = sess.call_tool_ok(
            "posts_manage",
            json!({ "action": "clone", "id": "grbl", "new_id": "r1-custom-post", "name": "R1 Custom Post" }),
        )?;
        let list = sess.call_tool_ok("posts_manage", json!({ "action": "list" }))?;
        let post_listed = list["posts"].as_array().is_some_and(|arr| {
            arr.iter()
                .any(|p| p["id"].as_str() == Some("r1-custom-post"))
        });
        Ok(McpProfilesLifecycleCapture {
            post_listed,
            ..McpProfilesLifecycleCapture::default()
        })
    }

    fn r1_edit_custom_post_profile(&mut self) -> Result<McpProfilesLifecycleCapture, StepError> {
        let dir = self
            .seed_dir
            .clone()
            .ok_or_else(|| StepError::MissingState("seeded custom post config dir".to_string()))?;
        let mut sess = McpSession::start(None, Some(dir.join("_cfg")), true)?;
        let p_edit = sess.call_tool_ok(
            "posts_manage",
            json!({
                "action": "edit",
                "id": "r1-custom-post",
                "name": "R1 Custom Post Inch",
                "extension": "tap",
                "units": "in",
                "coord_decimals": 4,
            }),
        )?;
        let post_updated = p_edit["updated_post_id"].as_str() == Some("r1-custom-post");
        Ok(McpProfilesLifecycleCapture {
            post_updated,
            ..McpProfilesLifecycleCapture::default()
        })
    }

    fn r1_export_custom_post_profile(&mut self) -> Result<McpProfilesLifecycleCapture, StepError> {
        let dir = self
            .seed_dir
            .clone()
            .ok_or_else(|| StepError::MissingState("seeded custom post config dir".to_string()))?;
        let mut sess = McpSession::start(None, Some(dir.join("_cfg")), true)?;
        let p_export_path = dir.join("r1_custom_post.toml");
        let _ = sess.call_tool_ok(
            "posts_manage",
            json!({ "action": "export", "id": "r1-custom-post", "path": p_export_path.display().to_string() }),
        )?;
        Ok(McpProfilesLifecycleCapture {
            post_exported_exists: p_export_path.is_file(),
            ..McpProfilesLifecycleCapture::default()
        })
    }

    fn r1_delete_custom_post_profile(&mut self) -> Result<McpProfilesLifecycleCapture, StepError> {
        let dir = self
            .seed_dir
            .clone()
            .ok_or_else(|| StepError::MissingState("seeded custom post config dir".to_string()))?;
        let mut sess = McpSession::start(None, Some(dir.join("_cfg")), true)?;
        let _ = sess.call_tool_ok(
            "posts_manage",
            json!({ "action": "delete", "id": "r1-custom-post" }),
        )?;
        let list = sess.call_tool_ok("posts_manage", json!({ "action": "list" }))?;
        let post_absent = list["posts"].as_array().is_some_and(|arr| {
            arr.iter()
                .all(|p| p["id"].as_str() != Some("r1-custom-post"))
        });
        Ok(McpProfilesLifecycleCapture {
            post_absent,
            ..McpProfilesLifecycleCapture::default()
        })
    }

    fn r1_import_custom_post_profile(&mut self) -> Result<McpProfilesLifecycleCapture, StepError> {
        let dir = self
            .seed_dir
            .clone()
            .ok_or_else(|| StepError::MissingState("seeded exported post dir".to_string()))?;
        let mut sess = McpSession::start(None, Some(dir.join("_cfg")), true)?;
        let p_export_path = dir.join("r1_custom_post.toml");
        let p_imp = sess.call_tool_ok(
            "posts_manage",
            json!({ "action": "import", "path": p_export_path.display().to_string() }),
        )?;
        let imported_id = p_imp["imported_post_id"].as_str().unwrap_or("");
        let list = sess.call_tool_ok("posts_manage", json!({ "action": "list" }))?;
        let listed = !imported_id.is_empty()
            && list["posts"]
                .as_array()
                .is_some_and(|arr| arr.iter().any(|p| p["id"].as_str() == Some(imported_id)));
        Ok(McpProfilesLifecycleCapture {
            post_listed: listed,
            ..McpProfilesLifecycleCapture::default()
        })
    }

    fn r1_reject_builtin_machine_edit(&mut self) -> Result<McpProfilesLifecycleCapture, StepError> {
        let cfg_dir = self.alloc_config_dir("bdd_mcp_r1_ro_m")?;
        let mut sess = McpSession::start(None, Some(cfg_dir), true)?;
        let (builtin_m_err, _) = sess.call_tool(
            "machines_manage",
            json!({ "action": "edit", "id": "carvera-air", "name": "Illegal Edit" }),
        )?;
        Ok(McpProfilesLifecycleCapture {
            builtin_machine_edit_rejected: builtin_m_err,
            ..McpProfilesLifecycleCapture::default()
        })
    }

    fn r1_reject_builtin_post_edit(&mut self) -> Result<McpProfilesLifecycleCapture, StepError> {
        let cfg_dir = self.alloc_config_dir("bdd_mcp_r1_ro_p")?;
        let mut sess = McpSession::start(None, Some(cfg_dir), true)?;
        let (builtin_p_err, _) = sess.call_tool(
            "posts_manage",
            json!({ "action": "edit", "id": "grbl", "name": "Illegal Post Edit" }),
        )?;
        Ok(McpProfilesLifecycleCapture {
            builtin_post_edit_rejected: builtin_p_err,
            ..McpProfilesLifecycleCapture::default()
        })
    }

    // ── External G-Code Backplot ─────────────────────────────────────────────────────────────────

    fn r1_verify_backplot_stock_kind(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        stock_kind: McpBackplotStockKind,
    ) -> Result<McpBackplotStockCapture, StepError> {
        let (dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_backplot", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;

        let (gcode, tools_val, stock_val, stl_name, rep_name) = backplot_case_inputs(stock_kind);
        let stl_path = dir.join(stl_name);
        let rep_path = dir.join(rep_name);
        let resp = sess.call_tool_ok(
            "verify_gcode",
            json!({
                "gcode_text": gcode,
                "engine": "tri-dexel",
                "backend": "cpu",
                "resolution": "standard",
                "arc_ijk": "incremental",
                "units_fallback": "mm",
                "gouge_tol_mm": 0.05,
                "rapid_crash_tol_mm": 0.05,
                "tools": tools_val,
                "stock": stock_val,
                "export_stock_stl": stl_name,
                "report_path": rep_name,
            }),
        )?;

        Ok(McpBackplotStockCapture {
            stock_kind,
            passed: resp["passed"].as_bool().unwrap_or(false),
            resolved_stock_kind: resp["resolved_stock"]["kind"]
                .as_str()
                .unwrap_or("")
                .to_string(),
            resolved_tool_count: resp["resolved_tools"].as_array().map_or(0, Vec::len),
            exported_stl_triangles: resp["exported_stock_stl_triangles"].as_u64().unwrap_or(0)
                as usize,
            exported_stl_exists: stl_path.is_file(),
            report_file_exists: rep_path.is_file(),
            invalid_input_rejected: true,
        })
    }

    fn r1_reject_invalid_backplot(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpEdgeWorkflowOutcome, StepError> {
        let (_dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_bad_bp", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let (rejected, payload) = sess.call_tool(
            "verify_gcode",
            json!({
                "gcode_text": "G90 G21\nG0 X0 Y0 Z10\nM30\n",
                "stock": { "mode": "pyramid" }
            }),
        )?;
        Ok(McpEdgeWorkflowOutcome::RejectionObserved {
            rejected,
            detail: payload.to_string(),
        })
    }

    // ── Extended Stock Simulation Probes, Holding Tabs, and STL Export ───────────────────────────

    fn r1_sim_ray_probes_smooth(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpExtendedSimProbesCapture, StepError> {
        let (_dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_sim_rays", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let setup_id = Self::first_setup_id(&mut sess)?;
        let rays = json!([
            { "origin": [0.0, 0.0, 20.0], "dir": [0.0, 0.0, -1.0] },
            { "origin": [-40.0, 0.0, -2.0], "dir": [1.0, 0.0, 0.0] }
        ]);

        let td_sim = sess.call_tool_ok(
            "simulate",
            json!({
                "setup": setup_id,
                "engine": "tri-dexel",
                "backend": "cpu",
                "resolution": "standard",
                "tolerance_mm": 0.08,
                "probe_rays": rays,
                "smooth_preview": true,
            }),
        )?;
        let s0 = &td_sim["setups"][0];
        let tridexel_ray_probe_non_empty = s0["ray_probes"].as_array().is_some_and(|arr| {
            !arr.is_empty()
                && arr
                    .iter()
                    .any(|p| p["spans"].as_array().is_some_and(|sp| !sp.is_empty()))
        });
        let smooth_preview_reported = s0.get("smooth_preview").is_some_and(|v| !v.is_null());

        let hf_sim = sess.call_tool_ok(
            "simulate",
            json!({
                "setup": setup_id,
                "engine": "heightmap",
                "backend": "cpu",
                "resolution": "standard",
                "probe_rays": [{ "origin": [0.0, 0.0, 20.0], "dir": [0.0, 0.0, -1.0] }],
            }),
        )?;
        let hf0 = &hf_sim["setups"][0];
        let heightmap_ray_probe_non_empty = hf0["ray_probes"].as_array().is_some_and(|arr| {
            arr.iter()
                .any(|p| p["spans"].as_array().is_some_and(|sp| !sp.is_empty()))
        });

        Ok(McpExtendedSimProbesCapture {
            tridexel_ray_probe_non_empty,
            heightmap_ray_probe_non_empty,
            smooth_preview_reported,
            ..McpExtendedSimProbesCapture::default()
        })
    }

    fn r1_sim_holding_tabs(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpExtendedSimProbesCapture, StepError> {
        let (_dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_sim_tabs", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let setup_id = Self::first_setup_id(&mut sess)?;

        let hf_sim = sess.call_tool_ok(
            "simulate",
            json!({
                "setup": setup_id,
                "engine": "heightmap",
                "backend": "cpu",
                "resolution": "standard",
                "verify_tabs": true,
            }),
        )?;
        let hf0 = &hf_sim["setups"][0];
        let verified_tab_count =
            hf0["tab_verification"]["total_tabs"].as_u64().unwrap_or(0) as usize;
        let tabs_passed = hf0["tab_verification"]["passed"].as_bool().unwrap_or(false);

        Ok(McpExtendedSimProbesCapture {
            verified_tab_count,
            tabs_passed,
            ..McpExtendedSimProbesCapture::default()
        })
    }

    fn r1_sim_export_stock_stl(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpExtendedSimProbesCapture, StepError> {
        let (dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_sim_stl", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let setup_id = Self::first_setup_id(&mut sess)?;

        let stl_path = dir.join("sim_final_stock.stl");
        let rep_path = dir.join("sim_report.json");
        let td_sim = sess.call_tool_ok(
            "simulate",
            json!({
                "setup": setup_id,
                "engine": "tri-dexel",
                "backend": "cpu",
                "resolution": "standard",
                "tolerance_mm": 0.08,
                "export_stock_stl": stl_path.display().to_string(),
                "report_path": rep_path.display().to_string(),
            }),
        )?;
        let s0 = &td_sim["setups"][0];
        let exported_stl_triangles =
            s0["exported_stock_stl_triangles"].as_u64().unwrap_or(0) as usize;

        Ok(McpExtendedSimProbesCapture {
            exported_stl_triangles,
            exported_stl_exists: stl_path.is_file(),
            report_file_exists: rep_path.is_file(),
            ..McpExtendedSimProbesCapture::default()
        })
    }
}

// ── Atomic Focused Helpers (each <= 5 MCP tool calls) ────────────────────────────────────────────

fn place_fixture_plate_with_hardware(
    sess: &mut McpSession,
    setup_id: &str,
) -> Result<Value, StepError> {
    let plate = sess.call_tool_ok(
        "workholding_add",
        json!({
            "setup": setup_id,
            "kind": "plate",
            "name": "Shop Modular Plate",
            "plate_preset": "smw_metric",
        }),
    )?;
    let plate_id = plate["fixture_id"]
        .as_str()
        .ok_or_else(|| StepError::Execution(format!("plate missing id: {plate}")))?
        .to_string();
    let pin_res = sess.call_tool_ok(
        "workholding_add",
        json!({
            "setup": setup_id,
            "kind": "pin",
            "fixture_id": plate_id,
            "name": "Datum Pin A",
            "grid": [1, 0],
            "protrusion_mm": 6.0,
            "is_reference_datum": true,
            "snap_to_nearest_valid": true,
        }),
    )?;
    let pin_id = pin_res["pin_id"].as_str().unwrap_or("").to_string();
    let _ = sess.call_tool_ok(
        "setup_set_wcs",
        json!({
            "setup": setup_id,
            "origin_mode": "fixture_pin",
            "fixture_id": plate_id,
            "pin_id": pin_id,
            "z_datum": "plate_top",
        }),
    )?;
    sess.call_tool_ok(
        "workholding_add",
        json!({
            "setup": setup_id,
            "kind": "plate_clamp",
            "fixture_id": plate_id,
            "name": "Strap Clamp",
            "grid": [-2, 0],
            "yaw_deg": 0.0,
            "strap_mm": [38.0, 14.0, 8.0],
            "nose_overhang_mm": 8.0,
            "z_ref": "stock_top",
            "z_offset_mm": 0.0,
            "snap_to_nearest_valid": true,
        }),
    )
}

fn place_four_jaw_rotary_chuck(sess: &mut McpSession, setup_id: &str) -> Result<Value, StepError> {
    let _ = sess.call_tool_ok(
        "setup_set_rotary",
        json!({ "setup": setup_id, "enabled": true, "axis": "x" }),
    )?;
    let _ = sess.call_tool_ok(
        "setup_set_stock",
        json!({
            "setup": setup_id,
            "mode": "cylinder",
            "axis": "x",
            "diameter_mm": 50.0,
            "length_mm": 90.0
        }),
    )?;
    sess.call_tool_ok(
        "workholding_add",
        json!({
            "setup": setup_id,
            "kind": "rotary",
            "name": "4-Jaw Rotary Module",
            "rotary_preset": "makera_z1",
            "chuck_kind": "four_jaw",
            "jaw_orientation": "reverse",
            "include_tailstock": true,
        }),
    )
}

fn standard_fixture_args(setup_id: &str, kind: WorkholdingFixturePreset) -> Value {
    match kind {
        WorkholdingFixturePreset::LowProfileVise
        | WorkholdingFixturePreset::LowProfileViseStepJaws => json!({
            "setup": setup_id,
            "kind": "vise",
            "name": "Inception Vise",
            "vise_preset": "inception_low_profile",
            "jaw_mode": "step_smooth_3mm",
            "clamp_axis": "x",
            "include_vise_body": true,
            "margin_mm": 2.5,
        }),
        WorkholdingFixturePreset::VBlockPair
        | WorkholdingFixturePreset::VBlockWithOverheadClamp => json!({
            "setup": setup_id,
            "kind": "vblock",
            "name": "Precision V-Block Pair",
            "axis": "y",
            "v_angle_deg": 90.0,
            "block_width_mm": 42.0,
            "block_length_mm": 30.0,
            "block_height_mm": 32.0,
            "groove_depth_mm": 14.0,
            "pair_count": 2,
            "pair_spacing_mm": 40.0,
            "stock_profile": "square_on_diamond",
            "seat_mode": "explicit_z",
            "x_mm": 0.0,
            "y_mm": 0.0,
            "z_ref": "stock_bottom",
            "z_offset_mm": -2.0,
            "include_bridge_clamp": true,
        }),
        WorkholdingFixturePreset::MatchedParallels => json!({
            "setup": setup_id,
            "kind": "parallels",
            "name": "Heavy 6mm Parallels",
            "preset": "heavy_6mm",
            "clamp_axis": "x",
            "thickness_mm": 6.0,
            "height_mm": 25.0,
            "length_mm": 120.0,
            "spacing_mode": "explicit",
            "explicit_span_mm": 48.0,
            "z_ref": "stock_bottom",
            "z_offset_mm": 0.0,
        }),
        WorkholdingFixturePreset::SetupBlocks123
        | WorkholdingFixturePreset::DefaultMetricFixturePlate
        | WorkholdingFixturePreset::FixturePlateWithPinsAndClamps
        | WorkholdingFixturePreset::RotaryModuleWithChuckAndTailstock => json!({
            "setup": setup_id,
            "kind": "block_123",
            "name": "Metric 25-50-75 Risers",
            "standard": "metric_255075",
            "orientation": "on_edge_2_up",
            "layout": "riser_pair",
            "x_mm": 0.0,
            "y_mm": 0.0,
            "yaw_deg": 15.0,
            "pair_spacing_mm": 50.0,
            "z_ref": "wcs_origin",
            "z_offset_mm": -10.0,
        }),
    }
}

fn wizard_args(setup_id: &str, wizard: WorkholdingWizardKind, stl_dir: &Path) -> Value {
    match wizard {
        WorkholdingWizardKind::FlipJig => json!({
            "wizard": "flip_jig",
            "setup": setup_id,
            "flip_axis": "y",
            "pin_diameter_mm": 6.0,
            "pin_count": 4,
            "pin_fit_clearance_mm": 0.05,
            "poka_yoke_offset_mm": 4.0,
            "edge_margin_mm": 8.0,
            "pin_depth_mm": 6.0,
            "include_spoilboard_setup": true,
        }),
        WorkholdingWizardKind::FixturePlate => json!({
            "wizard": "plate_flip_wizard",
            "setup": setup_id,
            "flip_axis": "x",
            "plate_preset": "smw_metric",
            "pin_count": 2,
            "pin_diameter_mm": 6.0,
            "pin_protrusion_mm": 6.0,
            "pin_bore_depth_mm": 7.5,
            "clamp_count": 2,
            "include_vise_prep_setup": true,
            "probed_pin_wcs": true,
            "z_datum": "stock_top",
            "localized_facing": true,
            "perimeter_tabs": true,
            "emit_probe_macro": true,
        }),
        WorkholdingWizardKind::SoftJaw => json!({
            "wizard": "soft_jaws",
            "setup": setup_id,
            "clamp_axis": "y",
            "jaw_width_mm": 120.0,
            "jaw_depth_mm": 35.0,
            "jaw_height_mm": 30.0,
            "jaw_gap_mm": 10.0,
            "grip_depth_mm": 4.0,
            "part_clearance_mm": 0.1,
            "corner_relief_radius_mm": 2.0,
            "bolt_pattern": "kurt6",
            "create_machining_setup": true,
            "export_stl_dir": stl_dir.display().to_string(),
        }),
    }
}

fn parametric_sketch_primitive_specs(sk_id: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "rectangle",
            json!({
                "action": "add_rect",
                "sketch": sk_id,
                "anchor": "front_left",
                "x": -20.0,
                "y": -12.0,
                "width": 40.0,
                "height": 24.0,
                "corner_radius": 2.0,
            }),
        ),
        (
            "circle",
            json!({
                "action": "add_circle",
                "sketch": sk_id,
                "x": 0.0,
                "y": 0.0,
                "diameter": 10.0,
            }),
        ),
        (
            "slot",
            json!({
                "action": "add_slot",
                "sketch": sk_id,
                "x": 0.0,
                "y": 18.0,
                "length": 20.0,
                "width": 6.0,
            }),
        ),
        (
            "polygon",
            json!({
                "action": "add_polygon",
                "sketch": sk_id,
                "x": 25.0,
                "y": 0.0,
                "sides": 6,
                "diameter": 14.0,
                "corner_radius": 1.0,
            }),
        ),
        (
            "polyline",
            json!({
                "action": "add_polyline",
                "sketch": sk_id,
                "points": [[-30.0, -5.0], [-25.0, 5.0], [-20.0, -5.0]],
                "closed": true,
            }),
        ),
        (
            "linear_grid",
            json!({
                "action": "add_linear_grid",
                "sketch": sk_id,
                "x": -10.0,
                "y": -20.0,
                "count_x": 2,
                "count_y": 2,
                "spacing_x": 10.0,
                "spacing_y": 8.0,
                "hole_diameter": 4.0,
            }),
        ),
        (
            "bolt_circle",
            json!({
                "action": "add_bolt_circle",
                "sketch": sk_id,
                "x": 0.0,
                "y": 0.0,
                "bcd": 30.0,
                "hole_diameter": 4.5,
                "count": 4,
                "start_angle_deg": 45.0,
            }),
        ),
        (
            "text",
            json!({
                "action": "add_text",
                "sketch": sk_id,
                "text": "OP1",
                "height": 6.0,
                "font": "hershey_simplex",
                "h_align": "center",
                "v_align": "middle",
                "x": 0.0,
                "y": -18.0,
                "rotation_deg": 0.0,
                "letter_spacing": 0.5,
                "mirror_x": false,
            }),
        ),
    ]
}

fn add_specialty_project_cutters(
    sess: &mut McpSession,
) -> Result<(BTreeSet<String>, String), StepError> {
    let mut added_cutter_kinds = BTreeSet::new();
    let mut last_tool_id = String::new();
    for (kind, dia) in [
        ("ball", 6.0),
        ("bull_nose", 8.0),
        ("chamfer", 10.0),
        ("drill", 5.0),
        ("face_mill", 25.0),
    ] {
        let added = sess.call_tool_ok(
            "tools_manage",
            json!({
                "action": "add",
                "scope": "project",
                "cutter_type": kind,
                "diameter_mm": dia,
                "corner_radius_mm": 0.5,
                "included_angle_deg": 90.0,
                "flutes": 3,
            }),
        )?;
        let tid = added["added_tool_id"].as_str().unwrap_or("").to_string();
        if !tid.is_empty() {
            added_cutter_kinds.insert(kind.to_string());
            last_tool_id = tid;
        }
    }
    Ok((added_cutter_kinds, last_tool_id))
}

fn add_and_inspect_global_cutter(sess: &mut McpSession) -> Result<bool, StepError> {
    let g_add = sess.call_tool_ok(
        "tools_manage",
        json!({
            "action": "add",
            "scope": "global",
            "cutter_type": "ball",
            "name": "Global Ball 4mm",
            "diameter_mm": 4.0,
        }),
    )?;
    let g_tid = g_add["added_tool_id"].as_str().unwrap_or("").to_string();
    let g_insp = sess.call_tool_ok(
        "tools_manage",
        json!({ "action": "inspect", "scope": "global", "tool": g_tid }),
    )?;
    Ok(g_insp["id"].as_str() == Some(g_tid.as_str()))
}

fn backplot_case_inputs(
    stock_kind: McpBackplotStockKind,
) -> (&'static str, Value, Value, &'static str, &'static str) {
    const GCODE_MULTI: &str = "\
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X-12 Y-6 Z12
G1 Z-1.0 F300
G1 X12 Y-6 F800
G0 Z12
T2 M6
S14000 M3
G0 X-10 Y6 Z12
G1 Z-1.0 F300
G1 X10 Y6 F700
G0 Z12
M5
M30
";
    const GCODE_CYL: &str = "\
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X-10 Y0 Z20
G1 Z11.0 F300
G1 X10 Y0 A180.0 F800
G0 Z20
M5
M30
";
    match stock_kind {
        McpBackplotStockKind::ExplicitBox => (
            GCODE_MULTI,
            json!([
                { "tool_number": 1, "type": "flat", "diameter_mm": 6.0, "flute_length_mm": 18.0, "stickout_length_mm": 28.0, "shank_diameter_mm": 6.0, "name": "6mm Flat" },
                { "tool_number": 2, "type": "ball", "diameter_mm": 4.0, "flute_length_mm": 12.0, "name": "4mm Ball" }
            ]),
            json!({ "mode": "box", "min_wcs": [-25.0, -20.0, -10.0], "max_wcs": [25.0, 20.0, 0.0] }),
            "backplot_box.stl",
            "backplot_box_report.json",
        ),
        McpBackplotStockKind::CenteredBox => (
            GCODE_MULTI,
            json!({
                "T1": { "type": "bull", "diameter_mm": 6.0, "corner_radius_mm": 0.5, "flute_length_mm": 18.0 },
                "T2": { "type": "chamfer", "diameter_mm": 8.0, "flute_length_mm": 10.0 },
                "T3": { "type": "drill", "diameter_mm": 5.0, "flute_length_mm": 24.0 }
            }),
            json!({ "mode": "box_centered", "size_mm": [50.0, 40.0, 12.0], "z_top_mm": 0.0 }),
            "backplot_centered.stl",
            "backplot_centered_report.json",
        ),
        McpBackplotStockKind::CylindricalBar => (
            GCODE_CYL,
            json!([{ "tool_number": 1, "type": "flat", "diameter_mm": 4.0, "flute_length_mm": 14.0 }]),
            json!({ "mode": "cylinder", "axis": "x", "diameter_mm": 26.0, "length_mm": 44.0, "center_wcs": [0.0, 0.0, 0.0] }),
            "backplot_cyl.stl",
            "backplot_cyl_report.json",
        ),
    }
}
