//! Wave 2.5 Remediation `p45-r1` MCP driver workflows for
//! `behavior/automation/mcp_executor_edge_coverage.feature`.
//!
//! Runs 100% through real `McpSession` (`McpServer<HeadlessMcpBackend>`) JSON-RPC calls over
//! isolated on-disk workspaces, exercising uncovered executor paths in `setups_workholding.rs`,
//! `project_cad.rs`, `tools_profiles.rs`, `backplot.rs`, `sim_parity.rs`, and `ops_pipeline.rs`.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use chip_project::ProjectDocument;
use serde_json::json;

use crate::{
    driver::{
        McpBackplotStockCapture, McpEdgeWorkflowOutcome, McpEdgeWorkflowRequest,
        McpExtendedSimProbesCapture, McpFixtureCatalogEntry, McpProfilesLifecycleCapture,
        McpRotarySetupPoseCapture, McpSketchAuthoringCapture, McpWizardOutcomeEntry,
        TempWorkspacePool,
        mcp::{McpDriver, McpSession},
    },
    registry::StepError,
    steps::params::{McpBackplotStockKind, McpFixtureCatalogKind, McpWorkholdingWizardKind},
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

    /// Dispatches one Wave 2.5 Remediation `p45-r1` MCP workflow request.
    pub(super) fn mcp_execute_edge_workflow_impl(
        &mut self,
        req: McpEdgeWorkflowRequest<'_>,
    ) -> Result<McpEdgeWorkflowOutcome, StepError> {
        match req {
            McpEdgeWorkflowRequest::ConfigureRotaryStockWcsPoses {
                project,
                model_bytes,
            } => Ok(McpEdgeWorkflowOutcome::RotaryStockWcsPoses(
                self.r1_configure_rotary_stock_wcs_poses(project, model_bytes)?,
            )),
            McpEdgeWorkflowRequest::PlaceFixtureCatalog {
                project,
                model_bytes,
                fixture_kind,
            } => Ok(McpEdgeWorkflowOutcome::FixturePlaced(
                self.r1_place_fixture_catalog(project, model_bytes, fixture_kind)?,
            )),
            McpEdgeWorkflowRequest::RunWorkholdingWizard {
                project,
                model_bytes,
                wizard_kind,
            } => Ok(McpEdgeWorkflowOutcome::WizardRan(
                self.r1_run_workholding_wizard(project, model_bytes, wizard_kind)?,
            )),
            McpEdgeWorkflowRequest::AuthorParametricSketches {
                project,
                model_bytes,
            } => Ok(McpEdgeWorkflowOutcome::ParametricSketches(
                self.r1_author_parametric_sketches(project, model_bytes)?,
            )),
            McpEdgeWorkflowRequest::ManageToolsMachinesPosts {
                project,
                model_bytes,
            } => Ok(McpEdgeWorkflowOutcome::ToolsMachinesPosts(
                self.r1_manage_tools_machines_posts(project, model_bytes)?,
            )),
            McpEdgeWorkflowRequest::VerifyBackplotStockKind {
                project,
                model_bytes,
                stock_kind,
            } => Ok(McpEdgeWorkflowOutcome::BackplotVerified(
                self.r1_verify_backplot_stock_kind(project, model_bytes, stock_kind)?,
            )),
            McpEdgeWorkflowRequest::RunExtendedSimulationProbes {
                project,
                model_bytes,
            } => Ok(McpEdgeWorkflowOutcome::ExtendedSimProbes(
                self.r1_run_extended_sim_probes(project, model_bytes)?,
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

    // ── Scenario 1: Rotary setup, stock modes, WCS datums, and part poses ───────────────────────

    fn r1_configure_rotary_stock_wcs_poses(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpRotarySetupPoseCapture, StepError> {
        let (_dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_rotary_pose", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let setup_id = Self::first_setup_id(&mut sess)?;
        let model_id = Self::first_part_model_id(&mut sess)?;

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

        let (bad_rot_err, _) = sess.call_tool(
            "setup_set_rotary",
            json!({ "setup": setup_id, "axis": "invalid_axis" }),
        )?;

        let _ = sess.call_tool_ok(
            "setup_set_stock",
            json!({
                "setup": setup_id,
                "mode": "fixed_box",
                "width_x": 110.0,
                "depth_y": 80.0,
                "height_z": 24.0,
                "stock_rot_xyz_deg": [0.0, 0.0, 15.0],
                "stock_translate_mm": [2.0, -1.0, 0.0],
            }),
        )?;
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

        let mut wcs_modes_applied = 0usize;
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
        wcs_modes_applied += 1;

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
        wcs_modes_applied += 1;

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
            rotary_enabled,
            rotary_axis_updated,
            cylinder_stock_reported,
            wcs_modes_applied,
            model_pose_applied,
            part_pose_applied,
            invalid_rotary_axis_rejected: bad_rot_err,
        })
    }

    // ── Scenario 2: Standard workholding fixture catalog with telemetry & error checks ──────────

    fn r1_place_fixture_catalog(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        fixture_kind: McpFixtureCatalogKind,
    ) -> Result<McpFixtureCatalogEntry, StepError> {
        let (_dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_fixtures", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let setup_id = Self::first_setup_id(&mut sess)?;

        let (resp, invalid_args) = match fixture_kind {
            McpFixtureCatalogKind::LowProfileVise => (
                sess.call_tool_ok(
                    "workholding_add",
                    json!({
                        "setup": setup_id,
                        "kind": "vise",
                        "name": "Inception Vise",
                        "vise_preset": "inception_low_profile",
                        "jaw_mode": "step_smooth_3mm",
                        "clamp_axis": "x",
                        "include_vise_body": true,
                        "margin_mm": 2.5,
                    }),
                )?,
                json!({ "setup": setup_id, "kind": "vise", "vise_preset": "unknown_vise" }),
            ),
            McpFixtureCatalogKind::VBlockPair => (
                sess.call_tool_ok(
                    "workholding_add",
                    json!({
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
                )?,
                json!({ "setup": setup_id, "kind": "vblock", "v_angle_deg": 10.0 }),
            ),
            McpFixtureCatalogKind::MetricParallels => (
                sess.call_tool_ok(
                    "workholding_add",
                    json!({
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
                )?,
                json!({ "setup": setup_id, "kind": "parallels", "preset": "nonexistent_preset" }),
            ),
            McpFixtureCatalogKind::SetupBlockPair => (
                sess.call_tool_ok(
                    "workholding_add",
                    json!({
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
                )?,
                json!({ "setup": setup_id, "kind": "block_123", "orientation": "upside_down" }),
            ),
            McpFixtureCatalogKind::FixturePlateWithPinsAndClamp => {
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
                let clamp_res = sess.call_tool_ok(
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
                )?;
                (
                    clamp_res,
                    json!({ "setup": setup_id, "kind": "plate", "plate_preset": "unknown_plate" }),
                )
            }
            McpFixtureCatalogKind::FourJawRotaryChuck => {
                let _ = sess.call_tool_ok(
                    "setup_set_rotary",
                    json!({ "setup": setup_id, "enabled": true, "axis": "x" }),
                )?;
                let _ = sess.call_tool_ok(
                    "workholding_add",
                    json!({
                        "setup": setup_id,
                        "kind": "spoilboard",
                        "name": "MDF Spoilboard",
                        "thickness_mm": 18.0,
                        "allowed_overcut_mm": 0.5,
                    }),
                )?;
                let _ = sess.call_tool_ok(
                    "workholding_add",
                    json!({
                        "setup": setup_id,
                        "kind": "clamp",
                        "name": "Corner Toe Clamp",
                        "x_mm": 45.0,
                        "y_mm": 35.0,
                    }),
                )?;
                let model_id = Self::first_part_model_id(&mut sess)?;
                let mod_fix = sess.call_tool_ok(
                    "workholding_add",
                    json!({
                        "setup": setup_id,
                        "kind": "model",
                        "model_id": model_id,
                        "name": "Reference Fixture Model",
                        "margin_mm": 2.0,
                    }),
                )?;
                if let Some(mfid) = mod_fix["fixture_id"].as_str() {
                    let _ = sess.call_tool_ok(
                        "workholding_remove",
                        json!({ "setup": setup_id, "fixture": mfid }),
                    )?;
                }
                let _ = sess.call_tool_ok(
                    "setup_set_stock",
                    json!({ "setup": setup_id, "mode": "cylinder", "axis": "x", "diameter_mm": 50.0, "length_mm": 90.0 }),
                )?;
                (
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
                    )?,
                    json!({ "setup": setup_id, "kind": "rotary", "chuck_kind": "six_jaw" }),
                )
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

        let (invalid_input_rejected, _) = sess.call_tool("workholding_add", invalid_args)?;

        Ok(McpFixtureCatalogEntry {
            kind: fixture_kind,
            fixture_id,
            triangle_count,
            has_telemetry_or_plate_fields,
            listed_in_workholding_list,
            invalid_input_rejected,
        })
    }

    // ── Scenario 3: Flip-jig, fixture-plate-flip, and soft-jaws wizards ─────────────────────────

    fn r1_run_workholding_wizard(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        wizard_kind: McpWorkholdingWizardKind,
    ) -> Result<McpWizardOutcomeEntry, StepError> {
        let (dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_wizards", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let setup_id = Self::first_setup_id(&mut sess)?;

        let (resp, pin_or_pocket_verified, exported_stl_files_exist) = match wizard_kind {
            McpWorkholdingWizardKind::FlipJig => {
                let r = sess.call_tool_ok(
                    "workholding_wizard",
                    json!({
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
                )?;
                let ok = r["pin_count"].as_u64().unwrap_or(0) >= 4
                    && r["max_symmetry_error_mm"].as_f64().unwrap_or(99.0) < 0.05;
                (r, ok, true)
            }
            McpWorkholdingWizardKind::FixturePlateFlip => {
                let r = sess.call_tool_ok(
                    "workholding_wizard",
                    json!({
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
                )?;
                let ok = r["pin_grid_coords"]
                    .as_array()
                    .is_some_and(|a| a.len() >= 2)
                    && r["probed_pin_wcs"].as_bool() == Some(true)
                    && r["max_flip_alignment_error_mm"].as_f64().unwrap_or(99.0) < 0.05;
                (r, ok, true)
            }
            McpWorkholdingWizardKind::SoftJaws => {
                let stl_dir = dir.join("soft_jaws_out");
                let r = sess.call_tool_ok(
                    "workholding_wizard",
                    json!({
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
                )?;
                let ok = r["has_both_pockets"].as_bool() == Some(true)
                    && r["fixed_jaw_triangle_count"].as_u64().unwrap_or(0) > 0
                    && r["movable_jaw_triangle_count"].as_u64().unwrap_or(0) > 0;
                let fixed_ok = r["exported_fixed_jaw_stl"]
                    .as_str()
                    .is_some_and(|p| Path::new(p).is_file());
                let mov_ok = r["exported_movable_jaw_stl"]
                    .as_str()
                    .is_some_and(|p| Path::new(p).is_file());
                (r, ok, fixed_ok && mov_ok)
            }
        };

        let (invalid_wizard_rejected, _) = sess.call_tool(
            "workholding_wizard",
            json!({ "wizard": "nonexistent_wizard", "setup": setup_id }),
        )?;

        Ok(McpWizardOutcomeEntry {
            wizard: wizard_kind,
            setup_count_after: resp["setup_count"].as_u64().unwrap_or(0) as usize,
            created_setup_id: resp["created_setup_id"].as_str().map(ToOwned::to_owned),
            pin_or_pocket_verified,
            exported_stl_files_exist,
            invalid_wizard_rejected,
        })
    }

    // ── Scenario 4: Full parametric sketch authoring & edits ────────────────────────────────────

    fn r1_author_parametric_sketches(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSketchAuthoringCapture, StepError> {
        let (_dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_sketches", project, model_bytes)?;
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
        let mut entity_ids: Vec<String> = Vec::new();

        let rect = sess.call_tool_ok(
            "sketch_manage",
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
        )?;
        entity_ids.push(rect["entity_id"].as_str().unwrap_or("rect_1").to_string());
        authored_entity_kinds.insert("rectangle".to_string());

        let circle = sess.call_tool_ok(
            "sketch_manage",
            json!({
                "action": "add_circle",
                "sketch": sk_id,
                "x": 0.0,
                "y": 0.0,
                "diameter": 10.0,
            }),
        )?;
        entity_ids.push(
            circle["entity_id"]
                .as_str()
                .unwrap_or("circle_2")
                .to_string(),
        );
        authored_entity_kinds.insert("circle".to_string());

        let slot = sess.call_tool_ok(
            "sketch_manage",
            json!({
                "action": "add_slot",
                "sketch": sk_id,
                "x": 0.0,
                "y": 18.0,
                "length": 20.0,
                "width": 6.0,
            }),
        )?;
        entity_ids.push(slot["entity_id"].as_str().unwrap_or("slot_3").to_string());
        authored_entity_kinds.insert("slot".to_string());

        let poly = sess.call_tool_ok(
            "sketch_manage",
            json!({
                "action": "add_polygon",
                "sketch": sk_id,
                "x": 25.0,
                "y": 0.0,
                "sides": 6,
                "diameter": 14.0,
                "corner_radius": 1.0,
            }),
        )?;
        entity_ids.push(poly["entity_id"].as_str().unwrap_or("poly_4").to_string());
        authored_entity_kinds.insert("polygon".to_string());

        let pline = sess.call_tool_ok(
            "sketch_manage",
            json!({
                "action": "add_polyline",
                "sketch": sk_id,
                "points": [[-30.0, -5.0], [-25.0, 5.0], [-20.0, -5.0]],
                "closed": true,
            }),
        )?;
        entity_ids.push(
            pline["entity_id"]
                .as_str()
                .unwrap_or("polyline_5")
                .to_string(),
        );
        authored_entity_kinds.insert("polyline".to_string());

        let grid = sess.call_tool_ok(
            "sketch_manage",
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
        )?;
        entity_ids.push(grid["entity_id"].as_str().unwrap_or("grid_6").to_string());
        authored_entity_kinds.insert("linear_grid".to_string());

        let bcd = sess.call_tool_ok(
            "sketch_manage",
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
        )?;
        entity_ids.push(bcd["entity_id"].as_str().unwrap_or("bcd_7").to_string());
        authored_entity_kinds.insert("bolt_circle".to_string());

        let txt = sess.call_tool_ok(
            "sketch_manage",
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
        )?;
        entity_ids.push(txt["entity_id"].as_str().unwrap_or("text_8").to_string());
        authored_entity_kinds.insert("text".to_string());

        let inspected = sess.call_tool_ok(
            "sketch_manage",
            json!({ "action": "inspect", "sketch": sk_id }),
        )?;
        let inspected_entity_count = inspected["entities"].as_array().map_or(0, Vec::len);

        let mut moved_entity_count = 0usize;
        for eid in &entity_ids {
            let mv = sess.call_tool_ok(
                "sketch_manage",
                json!({ "action": "move_entity", "sketch": sk_id, "entity": eid, "dx": 1.0, "dy": 0.5 }),
            )?;
            if mv["moved"].as_bool() == Some(true) {
                moved_entity_count += 1;
            }
        }

        let constr = sess.call_tool_ok(
            "sketch_manage",
            json!({
                "action": "set_construction",
                "sketch": sk_id,
                "entity": entity_ids[1],
                "is_construction": true,
            }),
        )?;
        let construction_toggled = constr["is_construction"].as_bool() == Some(true);

        let rebuilt = sess.call_tool_ok(
            "sketch_manage",
            json!({ "action": "rebuild", "sketch": sk_id }),
        )?;
        let region_count_after_rebuild = rebuilt["region_count"].as_u64().unwrap_or(0) as usize;

        let extracted = sess.call_tool_ok(
            "sketch_manage",
            json!({ "action": "extract_features", "sketch": sk_id, "setup": setup_id }),
        )?;
        let extracted_feature_count = extracted["feature_count"].as_u64().unwrap_or(0) as usize;

        let rem_ent = sess.call_tool_ok(
            "sketch_manage",
            json!({ "action": "remove_entity", "sketch": sk_id, "entity": entity_ids[1] }),
        )?;
        let entity_removed = rem_ent["removed"].as_bool() == Some(true);

        let rem_sk = sess.call_tool_ok(
            "sketch_manage",
            json!({ "action": "remove_sketch", "sketch": sk_id }),
        )?;
        let sketch_removed = rem_sk["removed_sketch_id"].as_str() == Some(sk_id.as_str());

        Ok(McpSketchAuthoringCapture {
            authored_entity_kinds,
            inspected_entity_count,
            moved_entity_count,
            construction_toggled,
            region_count_after_rebuild,
            extracted_feature_count,
            entity_removed,
            sketch_removed,
        })
    }

    // ── Scenario 5: Specialty tools, machines, and post profiles lifecycle ──────────────────────

    fn r1_manage_tools_machines_posts(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpProfilesLifecycleCapture, StepError> {
        let (dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_profiles", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let setup_id = Self::first_setup_id(&mut sess)?;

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
        let _ = sess.call_tool_ok("tools_list", json!({ "scope": "project" }))?;
        let _ = sess.call_tool_ok("tools_list", json!({ "scope": "global" }))?;
        let global_tool_added_and_inspected = g_insp["id"].as_str() == Some(g_tid.as_str());

        let _ = sess.call_tool_ok(
            "tools_manage",
            json!({ "action": "inspect", "scope": "project", "tool": last_tool_id }),
        )?;
        let edited = sess.call_tool_ok(
            "tools_manage",
            json!({
                "action": "edit",
                "tool": last_tool_id,
                "name": "Edited Face Mill",
                "stickout_mm": 35.0,
            }),
        )?;
        let dup = sess.call_tool_ok(
            "tools_manage",
            json!({ "action": "duplicate", "tool": last_tool_id }),
        )?;
        let dup_tid = dup["duplicated_tool_id"].as_str().unwrap_or("").to_string();
        let preset_added = sess.call_tool_ok(
            "tools_manage",
            json!({ "action": "add_preset", "tool": last_tool_id, "material_id": "aluminum-6061-t6" }),
        )?;
        let _ = sess.call_tool_ok("tools_manage", json!({ "action": "sync_from_machine" }))?;
        let tool_edited_duplicated_and_preset_added = edited["updated_tool_id"].as_str()
            == Some(last_tool_id.as_str())
            && !dup_tid.is_empty()
            && preset_added["added_preset_id"].as_str().is_some();

        // Bind last_tool_id to a facing op and prove removal of referenced tool is rejected
        let _ = sess.call_tool_ok(
            "op_add",
            json!({ "setup": setup_id, "strategy": "facing", "tool": last_tool_id }),
        )?;
        let (ref_rm_err, _) = sess.call_tool(
            "tools_manage",
            json!({ "action": "remove", "tool": last_tool_id }),
        )?;
        let _ = sess.call_tool_ok("tools_manage", json!({ "action": "prune_unused" }))?;

        // Machine profile lifecycle: inspect -> clone -> edit -> export -> delete -> import + built-in guard
        let m_list = sess.call_tool_ok("machines_manage", json!({ "action": "list" }))?;
        let builtin_m = m_list["machines"][0]["id"]
            .as_str()
            .unwrap_or("carvera-air")
            .to_string();
        let _ = sess.call_tool_ok(
            "machines_manage",
            json!({ "action": "inspect", "id": builtin_m }),
        )?;
        let (builtin_m_err, _) = sess.call_tool(
            "machines_manage",
            json!({ "action": "edit", "id": builtin_m, "name": "Illegal Edit" }),
        )?;
        let _ = sess.call_tool_ok(
            "machines_manage",
            json!({ "action": "clone", "id": builtin_m, "new_id": "r1-shop-mill", "name": "R1 Shop Mill" }),
        )?;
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
        let m_export_path = dir.join("r1_shop_mill.toml");
        let _ = sess.call_tool_ok(
            "machines_manage",
            json!({ "action": "export", "id": "r1-shop-mill", "path": m_export_path.display().to_string() }),
        )?;
        let _ = sess.call_tool_ok(
            "machines_manage",
            json!({ "action": "delete", "id": "r1-shop-mill" }),
        )?;
        let m_imp = sess.call_tool_ok(
            "machines_manage",
            json!({ "action": "import", "path": m_export_path.display().to_string(), "new_id": "r1-shop-mill-reimported" }),
        )?;
        let machine_clone_edit_export_import_ok = m_edit["updated_machine_id"].as_str()
            == Some("r1-shop-mill")
            && m_imp["imported_machine_id"].as_str() == Some("r1-shop-mill-reimported");

        // Post profile lifecycle: inspect -> clone -> edit -> export -> delete -> import + built-in guard
        let p_list = sess.call_tool_ok("posts_manage", json!({ "action": "list" }))?;
        let builtin_p = p_list["posts"][0]["id"]
            .as_str()
            .unwrap_or("grbl")
            .to_string();
        let _ = sess.call_tool_ok(
            "posts_manage",
            json!({ "action": "inspect", "id": builtin_p }),
        )?;
        let (builtin_p_err, _) = sess.call_tool(
            "posts_manage",
            json!({ "action": "edit", "id": builtin_p, "name": "Illegal Post Edit" }),
        )?;
        let _ = sess.call_tool_ok(
            "posts_manage",
            json!({ "action": "clone", "id": builtin_p, "new_id": "r1-custom-post", "name": "R1 Custom Post" }),
        )?;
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
        let p_export_path = dir.join("r1_custom_post.toml");
        let _ = sess.call_tool_ok(
            "posts_manage",
            json!({ "action": "export", "id": "r1-custom-post", "path": p_export_path.display().to_string() }),
        )?;
        let _ = sess.call_tool_ok(
            "posts_manage",
            json!({ "action": "delete", "id": "r1-custom-post" }),
        )?;
        let p_imp = sess.call_tool_ok(
            "posts_manage",
            json!({ "action": "import", "path": p_export_path.display().to_string() }),
        )?;
        let post_clone_edit_export_import_ok = p_edit["updated_post_id"].as_str()
            == Some("r1-custom-post")
            && p_imp["imported_post_id"].as_str().is_some();

        Ok(McpProfilesLifecycleCapture {
            added_cutter_kinds,
            global_tool_added_and_inspected,
            tool_edited_duplicated_and_preset_added,
            referenced_tool_removal_rejected: ref_rm_err,
            machine_clone_edit_export_import_ok,
            builtin_machine_edit_rejected: builtin_m_err,
            post_clone_edit_export_import_ok,
            builtin_post_edit_rejected: builtin_p_err,
        })
    }

    // ── Scenario 6: External G-code backplot across stock shapes + multi-tool + STL export ──────

    fn r1_verify_backplot_stock_kind(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        stock_kind: McpBackplotStockKind,
    ) -> Result<McpBackplotStockCapture, StepError> {
        let (dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_backplot", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;

        let gcode_multi = "\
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
        let gcode_cyl = "\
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

        let (gcode, tools_val, stock_val, stl_name, rep_name, bad_args) = match stock_kind {
            McpBackplotStockKind::ExplicitBox => (
                gcode_multi,
                json!([
                    { "tool_number": 1, "type": "flat", "diameter_mm": 6.0, "flute_length_mm": 18.0, "stickout_length_mm": 28.0, "shank_diameter_mm": 6.0, "name": "6mm Flat" },
                    { "tool_number": 2, "type": "ball", "diameter_mm": 4.0, "flute_length_mm": 12.0, "name": "4mm Ball" }
                ]),
                json!({ "mode": "box", "min_wcs": [-25.0, -20.0, -10.0], "max_wcs": [25.0, 20.0, 0.0] }),
                "backplot_box.stl",
                "backplot_box_report.json",
                json!({ "gcode_text": gcode_multi, "gcode_path": "dup.nc" }),
            ),
            McpBackplotStockKind::CenteredBox => (
                gcode_multi,
                json!({
                    "T1": { "type": "bull", "diameter_mm": 6.0, "corner_radius_mm": 0.5, "flute_length_mm": 18.0 },
                    "T2": { "type": "chamfer", "diameter_mm": 8.0, "flute_length_mm": 10.0 },
                    "T3": { "type": "drill", "diameter_mm": 5.0, "flute_length_mm": 24.0 }
                }),
                json!({ "mode": "box_centered", "size_mm": [50.0, 40.0, 12.0], "z_top_mm": 0.0 }),
                "backplot_centered.stl",
                "backplot_centered_report.json",
                json!({ "gcode_text": gcode_multi, "stock": { "mode": "pyramid" } }),
            ),
            McpBackplotStockKind::CylindricalBar => (
                gcode_cyl,
                json!([{ "tool_number": 1, "type": "flat", "diameter_mm": 4.0, "flute_length_mm": 14.0 }]),
                json!({ "mode": "cylinder", "axis": "x", "diameter_mm": 26.0, "length_mm": 44.0, "center_wcs": [0.0, 0.0, 0.0] }),
                "backplot_cyl.stl",
                "backplot_cyl_report.json",
                json!({ "gcode_text": gcode_cyl, "tools": [{ "tool_number": 1, "type": "laser", "diameter_mm": 4.0 }] }),
            ),
        };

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

        let (invalid_input_rejected, _) = sess.call_tool("verify_gcode", bad_args)?;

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
            invalid_input_rejected,
        })
    }

    // ── Scenario 7: Extended stock simulation probes, smooth preview, tabs, part-solid, STL ─────

    fn r1_run_extended_sim_probes(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpExtendedSimProbesCapture, StepError> {
        let (dir, cfg_dir, proj_path) =
            self.prepare_r1_workspace("bdd_mcp_r1_sim_probes", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let setup_id = Self::first_setup_id(&mut sess)?;

        let stl_path = dir.join("sim_final_stock.stl");
        let rep_path = dir.join("sim_report.json");
        let rays = json!([
            { "origin": [0.0, 0.0, 20.0], "dir": [0.0, 0.0, -1.0] },
            { "origin": [-40.0, 0.0, -2.0], "dir": [1.0, 0.0, 0.0] }
        ]);

        // 1. Tri-dexel simulation with probe_rays, smooth_preview, STL + report export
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
                "export_stock_stl": stl_path.display().to_string(),
                "report_path": rep_path.display().to_string(),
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
        let exported_stl_triangles =
            s0["exported_stock_stl_triangles"].as_u64().unwrap_or(0) as usize;

        // 2. Heightmap simulation with probe_rays + verify_tabs
        let hf_sim = sess.call_tool_ok(
            "simulate",
            json!({
                "setup": setup_id,
                "engine": "heightmap",
                "backend": "cpu",
                "resolution": "standard",
                "verify_tabs": true,
                "probe_rays": [{ "origin": [0.0, 0.0, 20.0], "dir": [0.0, 0.0, -1.0] }],
            }),
        )?;
        let hf0 = &hf_sim["setups"][0];
        let heightmap_ray_probe_non_empty = hf0["ray_probes"].as_array().is_some_and(|arr| {
            arr.iter()
                .any(|p| p["spans"].as_array().is_some_and(|sp| !sp.is_empty()))
        });
        let verified_tab_count =
            hf0["tab_verification"]["total_tabs"].as_u64().unwrap_or(0) as usize;
        let tabs_passed = hf0["tab_verification"]["passed"].as_bool().unwrap_or(false);
        if !tabs_passed {
            return Err(StepError::Assertion(format!(
                "tab_verification details: {}",
                hf0["tab_verification"]
            )));
        }

        // 3. Part-solid initial stock simulation (`simulate_setup_from_part_solid`)
        let part_sim = sess.call_tool_ok(
            "simulate",
            json!({
                "all_setups": true,
                "initial_stock_from_part": true,
                "backend": "cpu",
                "resolution": "standard",
            }),
        )?;
        let from_part_solid_passed = part_sim["setups"].as_array().is_some_and(|s| !s.is_empty());

        // 4. Fast rotary setup with cylindrical stock for `rotary_u_zones` evaluation
        let mut rot_proj = ProjectDocument::new("R1 Rotary U-Zone Probe");
        let shaft_stl = crate::builders::geometry::build_rotary_shaft_stl(36.0, 11.0, 1.5, 16, 24);
        rot_proj.models.clear();
        rot_proj.models.push(chip_project::ModelEntry {
            id: "shaft_1".to_string(),
            path: "rotary_probe_shaft.stl".to_string(),
            sha256: chip_project::compute_sha256_hex(&shaft_stl),
            role: chip_project::ModelRole::Part,
            unit_override: None,
            transform: chip_cad::ModelTransform::IDENTITY,
        });
        let rot_tool = crate::builders::tools::flat_endmill("r1_rot_flat", 1, 6.0).build();
        let rot_tid = rot_tool.id.clone();
        rot_proj.ensure_tool_embedded(&rot_tool);
        let mut rot_setup = chip_cam::Setup::new(
            "setup_rot_u",
            "Rotary U-Zone",
            chip_cam::WorkOffsetSlot::G54,
        );
        rot_setup.rotary.mode = chip_cam::RotaryDriveMode::Indexed3Plus1;
        rot_setup.rotary.axis = chip_cam::RotaryAxisKind::XAxis;
        rot_setup.stock = chip_cam::StockConfig::FixedCylinder {
            axis: chip_cam::StockAxis::X,
            diameter: chip_math::ParamLength::from_mm(30.0),
            length: chip_math::ParamLength::from_mm(40.0),
            axial_top_offset: chip_math::ParamLength::from_mm(0.0),
        };
        let mut rot_op = chip_cam::Operation::new(
            "op_rot_u",
            "Rotary U-Zone Turn",
            chip_cam::OperationKind::Rotary2Linear,
        );
        rot_op.tool_id = Some(rot_tid);
        rot_op.passes.multiple_depths = false;
        if let chip_cam::StrategyParams::Rotary2Linear(ref mut r2) = *rot_op.strategy_mut() {
            r2.stepover = chip_math::ParamLength::from_mm(6.0);
            r2.axial_boundary.axial_boundary_mode =
                chip_cam::RotaryAxialBoundaryMode::ExplicitRange;
            r2.axial_boundary.explicit_u_start = chip_math::ParamLength::from_mm(-10.0);
            r2.axial_boundary.explicit_u_end = chip_math::ParamLength::from_mm(10.0);
        }
        rot_setup.operations.push(rot_op);
        rot_proj.setups = vec![rot_setup];
        let (_rdir, rcfg, rproj_path) = self.prepare_r1_workspace(
            "bdd_mcp_r1_rotary_uzone",
            &rot_proj,
            Some(("rotary_probe_shaft.stl", &shaft_stl)),
        )?;
        let mut rot_sess = McpSession::start(Some(rproj_path), Some(rcfg), true)?;
        let rot_sim = rot_sess.call_tool_ok(
            "simulate",
            json!({
                "setup": "setup_rot_u",
                "engine": "heightmap",
                "backend": "cpu",
                "resolution": "standard",
                "rotary_u_zones": [{ "u_min_mm": -10.0, "u_max_mm": 10.0 }],
            }),
        )?;
        let rotary_u_zone_count = usize::from(
            rot_sim["setups"][0]
                .get("rotary_zone_metrics")
                .is_some_and(|v| !v.is_null()),
        );

        Ok(McpExtendedSimProbesCapture {
            tridexel_ray_probe_non_empty,
            heightmap_ray_probe_non_empty,
            smooth_preview_reported,
            verified_tab_count,
            tabs_passed,
            from_part_solid_passed,
            exported_stl_triangles,
            exported_stl_exists: stl_path.is_file(),
            report_file_exists: rep_path.is_file(),
            rotary_u_zone_count,
        })
    }
}
