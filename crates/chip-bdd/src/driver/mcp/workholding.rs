//! Workholding, flip-jig, soft-jaw, modular fixture plate, probed pin WCS, V-block, parallels,
//! and 1-2-3 setup block MCP driver implementations.

use std::fs;

use chip_cad::{CadDocument, MeshImportOptions, load_mesh_bytes};
use chip_cam::{
    Block123Layout, Block123Orientation, Block123Standard, FixtureZRef, GridCoord,
    InceptionJawMode, ParallelsPreset, ParallelsSpec, PinWcsZDatum, SetupBlock123Spec, VBlockAxis,
    VBlockSeatMode, VBlockSpec, VBlockStockProfile, ViseClampAxis, VisePreset,
};
use chip_math::DVec2;
use chip_project::{
    FixturePlateWorkflowConfig, FlipAxis, FlipJigConfig, FlipJigPinCount, ProjectDocument,
    ProjectValidationReport, SoftJawBoltPattern, SoftJawConfig,
};
use serde_json::{Value, json};

use crate::{
    driver::{
        DriverFixturePlateRequest, DriverFixturePlateSummary, DriverFlipJigOutcome, DriverKind,
        DriverPlateFlipOutcome, DriverProbedPinDatum, DriverSoftJawOutcome, TempWorkspacePool,
        in_process::build_fixture_plate_summary,
        mcp::{
            McpDriver,
            json_dto::{
                PlateFlipWizardMcpJson, ValidateReportMcpJson, pin_z_datum_mcp_arg,
                plate_preset_mcp_arg,
            },
            require_model_bytes, setup_id_at,
        },
        unsupported,
    },
    registry::StepError,
};

impl McpDriver {
    pub(super) fn add_workholding_fixtures_impl(
        &mut self,
        project: &mut ProjectDocument,
        _cad_doc: &CadDocument,
        part_step_bytes: Option<(&str, &[u8])>,
        clamp_xy: DVec2,
        fixture_model_id: &str,
    ) -> Result<ProjectValidationReport, StepError> {
        let (model_name, model_bytes) =
            require_model_bytes(part_step_bytes, "add_workholding_fixtures")?;
        let (dir, _proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_workholding",
            project,
            Some((model_name, model_bytes)),
            None,
        )?;

        let fix_step_path =
            TempWorkspacePool::write_file(&dir, "tombstone_fixture.step", model_bytes)?;
        add_standard_workholding_fixtures_mcp(
            &mut session,
            fixture_model_id,
            &fix_step_path,
            clamp_xy,
        )?;

        let listed = session.call_tool_ok("workholding_list", json!({}))?;
        let fixtures = listed["setups"][0]["fixtures"].as_array().ok_or_else(|| {
            StepError::Assertion(format!("MCP `workholding_list` missing fixtures: {listed}"))
        })?;
        if fixtures.len() != 4 {
            return Err(StepError::Assertion(format!(
                "MCP `workholding_list` expected 4 fixtures, got {}",
                fixtures.len()
            )));
        }

        let val: ValidateReportMcpJson = session.call_tool_typed("validate", json!({}))?;
        *project = session.read_project_manifest()?;
        Ok(ProjectValidationReport {
            diagnostics: val.diagnostics,
        })
    }

    pub(super) fn run_flip_jig_wizard_impl(
        &mut self,
        project: &ProjectDocument,
        _cad_doc: &CadDocument,
        part_step_bytes: Option<(&str, &[u8])>,
        config: &FlipJigConfig,
    ) -> Result<DriverFlipJigOutcome, StepError> {
        let (model_name, bytes) = require_model_bytes(part_step_bytes, "run_flip_jig_wizard")?;
        let (_dir, _proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_flip_jig",
            project,
            Some((model_name, bytes)),
            None,
        )?;
        let axis_str = match config.flip_axis {
            FlipAxis::XAxis => "x",
            FlipAxis::YAxis => "y",
        };
        let pin_count = match config.pin_count {
            FlipJigPinCount::TwoOnAxis => 2u32,
            FlipJigPinCount::FourSymmetric => 4u32,
        };
        let payload = session.call_tool_ok(
            "workholding_wizard",
            json!({
                "wizard": "flip_jig",
                "flip_axis": axis_str,
                "pin_diameter_mm": config.pin_diameter_mm,
                "pin_fit_clearance_mm": config.pin_fit_clearance_mm,
                "pin_count": pin_count,
                "poka_yoke_offset_mm": config.poka_yoke_offset_mm,
                "edge_margin_mm": config.edge_margin_mm,
                "pin_depth_mm": config.stock_pin_depth_mm,
                "include_spoilboard_setup": config.include_spoilboard_setup,
            }),
        )?;

        let reloaded = session.read_project_manifest()?;
        let setup2_flip = reloaded.setups.get(1).cloned().ok_or_else(|| {
            StepError::Assertion("MCP flip_jig did not create Setup 2".to_string())
        })?;
        let pin_centers: Vec<DVec2> = payload["pin_centers_setup1_wcs"]
            .as_array()
            .ok_or_else(|| {
                StepError::Assertion(format!(
                    "MCP flip_jig missing pin_centers_setup1_wcs: {payload}"
                ))
            })?
            .iter()
            .filter_map(|p| {
                let arr = p.as_array()?;
                Some(DVec2::new(arr.first()?.as_f64()?, arr.get(1)?.as_f64()?))
            })
            .collect();
        let flip_centerline_mm = payload["flip_centerline_mm"].as_f64().unwrap_or(0.0);
        let min_part_clearance_mm = payload["min_part_clearance_mm"].as_f64().unwrap_or(0.0);
        let max_symmetry_error_mm = payload["max_symmetry_error_mm"].as_f64().unwrap_or(0.0);
        let pin_sketch_entity_count =
            payload["pin_sketch_entity_count"].as_u64().unwrap_or(0) as usize;

        Ok(DriverFlipJigOutcome {
            plan: None,
            pin_centers_setup1_wcs: pin_centers,
            flip_axis: config.flip_axis,
            flip_centerline_mm,
            min_part_clearance_mm,
            max_symmetry_error_mm,
            pin_sketch_entity_count,
            setup2_flip,
        })
    }

    pub(super) fn run_soft_jaw_wizard_impl(
        &mut self,
        project: &ProjectDocument,
        _cad_doc: &CadDocument,
        part_step_bytes: Option<(&str, &[u8])>,
        config: &SoftJawConfig,
    ) -> Result<DriverSoftJawOutcome, StepError> {
        let (model_name, bytes) = require_model_bytes(part_step_bytes, "run_soft_jaw_wizard")?;
        let (dir, _proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_soft_jaws",
            project,
            Some((model_name, bytes)),
            None,
        )?;
        let stl_dir = dir.join("soft_jaw_stls");
        let axis_str = match config.clamp_axis {
            ViseClampAxis::Y => "y",
            ViseClampAxis::X => "x",
        };
        let bolt_str = match config.mounting_bolt_pattern {
            SoftJawBoltPattern::None => "none",
            SoftJawBoltPattern::Kurt6Inch => "kurt6",
            SoftJawBoltPattern::Milo4Inch => "milo4",
            SoftJawBoltPattern::CarveraModVise => "carvera",
            SoftJawBoltPattern::InceptionLowProfile => "inception_low_profile",
            SoftJawBoltPattern::Custom { .. } => {
                return Err(unsupported(
                    DriverKind::Mcp,
                    "run_soft_jaw_wizard (custom bolt pattern)",
                ));
            }
        };

        let payload = session.call_tool_ok(
            "workholding_wizard",
            json!({
                "wizard": "soft_jaws",
                "clamp_axis": axis_str,
                "jaw_width_mm": config.jaw_width_mm,
                "jaw_depth_mm": config.jaw_depth_mm,
                "jaw_height_mm": config.jaw_height_mm,
                "jaw_gap_mm": config.jaw_gap_mm,
                "grip_depth_mm": config.grip_depth_mm,
                "part_clearance_mm": config.part_clearance_mm,
                "corner_relief_radius_mm": config.corner_relief_radius_mm,
                "bolt_pattern": bolt_str,
                "create_machining_setup": true,
                "export_stl_dir": stl_dir.display().to_string(),
            }),
        )?;

        let reloaded = session.read_project_manifest()?;
        let machining_setup = reloaded.setups.get(1).cloned();
        let pocket_sketch = reloaded.sketches.last().cloned();
        let has_both_pockets = payload["has_both_pockets"].as_bool().unwrap_or(false)
            || pocket_sketch
                .as_ref()
                .is_some_and(|sk| sk.regions.len() >= 2 || sk.entities.len() >= 2);

        let fixed_bytes = fs::read(stl_dir.join("fixed_jaw.stl"))
            .map_err(|e| StepError::Assertion(format!("missing exported fixed_jaw.stl: {e}")))?;
        let movable_bytes = fs::read(stl_dir.join("movable_jaw.stl"))
            .map_err(|e| StepError::Assertion(format!("missing exported movable_jaw.stl: {e}")))?;

        let fixed_mesh =
            load_mesh_bytes("fixed_jaw.stl", &fixed_bytes, &MeshImportOptions::default())
                .map_err(|e| StepError::Assertion(format!("load exported fixed_jaw.stl: {e}")))?;
        let movable_mesh = load_mesh_bytes(
            "movable_jaw.stl",
            &movable_bytes,
            &MeshImportOptions::default(),
        )
        .map_err(|e| StepError::Assertion(format!("load exported movable_jaw.stl: {e}")))?;

        Ok(DriverSoftJawOutcome {
            plan: None,
            machining_setup,
            pocket_sketch,
            has_both_pockets,
            fixed_jaw_stl: Some(fixed_bytes),
            movable_jaw_stl: Some(movable_bytes),
            fixed_jaw_triangle_count: fixed_mesh.diagnostics.valid_triangle_count,
            movable_jaw_triangle_count: movable_mesh.diagnostics.valid_triangle_count,
        })
    }

    pub(super) fn add_fixture_plate_with_hardware_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        req: &DriverFixturePlateRequest,
    ) -> Result<DriverFixturePlateSummary, StepError> {
        let setup_id = setup_id_at(project, setup_idx)?;
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_fixture_plate", project, model_bytes, None)?;
        let added = session.call_tool_ok(
            "workholding_add",
            json!({
                "kind": "plate",
                "setup": setup_id,
                "plate_preset": plate_preset_mcp_arg(req.preset),
            }),
        )?;
        let plate_id = added["fixture_id"]
            .as_str()
            .ok_or_else(|| StepError::Assertion(format!("add plate missing fixture_id: {added}")))?
            .to_string();

        let invalid_pin_rejected = if let Some(bad_grid) = req.invalid_pin_grid {
            let (is_err, _) = session.call_tool(
                "workholding_add",
                json!({
                    "kind": "pin",
                    "setup": setup_id,
                    "fixture_id": plate_id,
                    "grid": [bad_grid.col, bad_grid.row],
                    "snap_to_nearest_valid": false,
                }),
            )?;
            is_err
        } else {
            false
        };

        let invalid_clamp_rejected = if let Some(bad_grid) = req.invalid_clamp_grid {
            let (is_err, _) = session.call_tool(
                "workholding_add",
                json!({
                    "kind": "plate_clamp",
                    "setup": setup_id,
                    "fixture_id": plate_id,
                    "grid": [bad_grid.col, bad_grid.row],
                    "snap_to_nearest_valid": false,
                }),
            )?;
            is_err
        } else {
            false
        };

        for pin in &req.pins {
            let _ = session.call_tool_ok(
                "workholding_add",
                json!({
                    "kind": "pin",
                    "setup": setup_id,
                    "fixture_id": plate_id,
                    "grid": [pin.grid.col, pin.grid.row],
                    "diameter_mm": pin.diameter.value_mm,
                    "protrusion_mm": pin.protrusion.value_mm,
                    "name": pin.name,
                    "is_reference_datum": pin.is_reference_datum,
                    "snap_to_nearest_valid": req.snap_to_nearest_valid,
                }),
            )?;
        }

        for clamp in &req.clamps {
            let _ = session.call_tool_ok(
                "workholding_add",
                json!({
                    "kind": "plate_clamp",
                    "setup": setup_id,
                    "fixture_id": plate_id,
                    "grid": [clamp.bolt_grid.col, clamp.bolt_grid.row],
                    "yaw_deg": clamp.yaw_deg,
                    "strap_mm": [
                        clamp.strap_length.value_mm,
                        clamp.strap_width.value_mm,
                        clamp.strap_height.value_mm,
                    ],
                    "nose_overhang_mm": clamp.nose_overhang.value_mm,
                    "name": clamp.name,
                    "snap_to_nearest_valid": req.snap_to_nearest_valid,
                }),
            )?;
        }

        let val: ValidateReportMcpJson = session.call_tool_typed("validate", json!({}))?;
        let reloaded = session.read_project_manifest()?;
        let f_idx = reloaded.setups[setup_idx]
            .fixtures
            .iter()
            .position(|f| f.id == plate_id)
            .ok_or_else(|| {
                StepError::Assertion(format!(
                    "fixture plate '{plate_id}' missing from MCP reloaded project"
                ))
            })?;
        *project = reloaded;
        build_fixture_plate_summary(
            project,
            setup_idx,
            f_idx,
            invalid_pin_rejected,
            invalid_clamp_rejected,
            ProjectValidationReport {
                diagnostics: val.diagnostics,
            },
        )
    }

    pub(super) fn set_probed_pin_wcs_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        anchor_to_pin: Option<(&str, &str, PinWcsZDatum)>,
        emit_probe_datum_macro: bool,
    ) -> Result<DriverProbedPinDatum, StepError> {
        let setup_id = setup_id_at(project, setup_idx)?;
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_probed_wcs", project, model_bytes, None)?;

        let mut args = json!({
            "setup": setup_id,
            "emit_probe_datum_macro": emit_probe_datum_macro,
        });
        if let Some((fixture_id, pin_id, z_datum)) = anchor_to_pin
            && let Some(obj) = args.as_object_mut()
        {
            obj.insert("origin_mode".to_string(), json!("fixture_pin"));
            obj.insert("fixture_id".to_string(), json!(fixture_id));
            obj.insert("pin_id".to_string(), json!(pin_id));
            obj.insert("z_datum".to_string(), json!(pin_z_datum_mcp_arg(z_datum)));
        }
        let _ = session.call_tool_ok("setup_set_wcs", args)?;
        *project = session.read_project_manifest()?;

        let empty_files = std::collections::BTreeMap::new();
        let empty_cache = chip_project::ToolpathCache::new(1);
        let env = crate::driver::measurement_queries_types::DriverQueryEnv {
            project: Some(project),
            cad_doc: Some(cad_doc),
            primary_model_bytes: model_bytes,
            model_files: &empty_files,
            cad_revision: 1,
            toolpath_cache: &empty_cache,
            sim_results: &[],
            tool_library: None,
            project_dir: None,
            has_simulated_setup: false,
        };
        let insp = self
            .query_setup_inspection_impl(&env, setup_idx)?
            .map_err(|e| StepError::Execution(format!("MCP setup inspect failed: {e}")))?;
        let datum = insp.probed_pin_datum.ok_or_else(|| {
            StepError::Assertion(
                "MCP `setup_inspect` missing `probed_pin_datum` summary".to_string(),
            )
        })?;
        Ok(DriverProbedPinDatum {
            datum,
            emit_probe_datum_macro: project.setups[setup_idx].emit_probe_datum_macro,
        })
    }

    pub(super) fn run_fixture_plate_flip_wizard_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        config: &FixturePlateWorkflowConfig,
    ) -> Result<DriverPlateFlipOutcome, StepError> {
        let setup_id = setup_id_at(project, setup_idx)?;
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_plate_flip", project, model_bytes, None)?;

        let axis_str = match config.flip_axis {
            FlipAxis::XAxis => "x",
            FlipAxis::YAxis => "y",
        };
        let pin_count = match config.pin_count {
            FlipJigPinCount::TwoOnAxis => 2u32,
            FlipJigPinCount::FourSymmetric => 4u32,
        };
        let parsed: PlateFlipWizardMcpJson = session.call_tool_typed(
            "workholding_wizard",
            json!({
                "wizard": "plate_flip_wizard",
                "setup": setup_id,
                "plate_preset": plate_preset_mcp_arg(config.plate_preset),
                "flip_axis": axis_str,
                "pin_count": pin_count,
                "pin_diameter_mm": config.pin_diameter_mm,
                "pin_protrusion_mm": config.pin_protrusion_mm,
                "pin_bore_depth_mm": config.pin_bore_depth_mm,
                "clamp_count": config.clamp_count,
                "include_vise_prep_setup": config.include_vise_prep_setup,
                "anchor_wcs_to_reference_pin": config.anchor_wcs_to_reference_pin,
                "z_datum": pin_z_datum_mcp_arg(config.z_datum),
                "include_localized_facing": config.include_localized_facing,
                "include_perimeter_tabs": config.include_perimeter_tabs,
                "emit_probe_datum_macro": config.emit_probe_datum_macro,
            }),
        )?;

        *project = session.read_project_manifest()?;
        let to_coords = |v: Vec<[i32; 2]>| -> Vec<GridCoord> {
            v.into_iter().map(|[c, r]| GridCoord::new(c, r)).collect()
        };
        Ok(DriverPlateFlipOutcome {
            preset: parsed.preset,
            grid_pitch_mm: parsed.grid_pitch_mm,
            pin_spacing_mm: parsed.pin_spacing_mm,
            max_flip_alignment_error_mm: parsed.max_flip_alignment_error_mm,
            pin_grid_coords: to_coords(parsed.pin_grid_coords),
            setup2_pin_grid_coords: to_coords(parsed.setup2_pin_grid_coords),
            clamp_grid_coords: to_coords(parsed.clamp_grid_coords),
            vise_prep_setup_idx: parsed.vise_prep_setup_idx,
            setup1_idx: parsed.setup1_idx,
            setup2_idx: parsed.setup2_idx,
            probed_pin_wcs: parsed.probed_pin_wcs,
            emit_probe_macro: parsed.emit_probe_macro,
        })
    }

    pub(super) fn add_vise_preset_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        preset: VisePreset,
        jaw_mode: InceptionJawMode,
    ) -> Result<usize, StepError> {
        let setup_id = setup_id_at(project, setup_idx)?;
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_vise_preset", project, model_bytes, None)?;
        let preset_arg = match preset {
            VisePreset::Generic => "generic",
            VisePreset::InceptionLowProfile => "inception_low_profile",
        };
        let jaw_mode_arg = match jaw_mode {
            InceptionJawMode::Serrated => "serrated",
            InceptionJawMode::StepSmooth3mm => "step_smooth_3mm",
        };
        let _ = session.call_tool_ok(
            "workholding_add",
            json!({
                "kind": "vise",
                "setup": setup_id,
                "vise_preset": preset_arg,
                "jaw_mode": jaw_mode_arg,
            }),
        )?;
        *project = session.read_project_manifest()?;
        project.setups[setup_idx]
            .fixtures
            .len()
            .checked_sub(1)
            .ok_or_else(|| {
                StepError::Assertion(
                    "MCP workholding_add(vise) did not persist fixture".to_string(),
                )
            })
    }

    pub(super) fn add_vblock_fixture_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        spec: &VBlockSpec,
    ) -> Result<usize, StepError> {
        let setup_id = setup_id_at(project, setup_idx)?;
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_vblock", project, model_bytes, None)?;
        let mut args = json!({
            "kind": "vblock",
            "setup": setup_id,
            "axis": match spec.axis { VBlockAxis::X => "x", VBlockAxis::Y => "y" },
            "v_angle_deg": spec.v_angle_deg,
            "block_width_mm": spec.block_width.value_mm,
            "block_length_mm": spec.block_length.value_mm,
            "block_height_mm": spec.block_height.value_mm,
            "groove_depth_mm": spec.groove_depth.value_mm,
            "pair_count": spec.pair_count,
            "stock_profile": match spec.stock_profile {
                VBlockStockProfile::RoundBar => "round_bar",
                VBlockStockProfile::SquareOnDiamond => "square_on_diamond",
            },
            "seat_mode": match spec.seat_mode {
                VBlockSeatMode::AutoSeatStock => "auto_seat_stock",
                VBlockSeatMode::ExplicitZ => "explicit_z",
            },
            "include_bridge_clamp": spec.include_bridge_clamp,
            "x_mm": spec.center_offset_xy[0].value_mm,
            "y_mm": spec.center_offset_xy[1].value_mm,
            "z_ref": fixture_z_ref_mcp_arg(spec.z_ref),
            "z_offset_mm": spec.z_offset.value_mm,
        });
        if spec.pair_spacing.value_mm > 0.0
            && let Some(obj) = args.as_object_mut()
        {
            obj.insert(
                "pair_spacing_mm".to_string(),
                Value::from(spec.pair_spacing.value_mm),
            );
        }
        let _ = session.call_tool_ok("workholding_add", args)?;
        *project = session.read_project_manifest()?;
        project.setups[setup_idx]
            .fixtures
            .len()
            .checked_sub(1)
            .ok_or_else(|| {
                StepError::Assertion(
                    "MCP workholding_add(vblock) did not persist fixture".to_string(),
                )
            })
    }

    pub(super) fn add_parallels_fixture_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        spec: &ParallelsSpec,
    ) -> Result<usize, StepError> {
        let setup_id = setup_id_at(project, setup_idx)?;
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_parallels", project, model_bytes, None)?;
        let preset = match spec.preset {
            ParallelsPreset::ThinEighthInch => "thin_eighth_inch",
            ParallelsPreset::Thin3mm => "thin_3mm",
            ParallelsPreset::HeavyQuarterInch => "heavy_quarter_inch",
            ParallelsPreset::Heavy6mm => "heavy_6mm",
            ParallelsPreset::Custom => "custom",
        };
        let mut args = json!({
            "kind": "parallels",
            "setup": setup_id,
            "preset": preset,
            "clamp_axis": match spec.clamp_axis { ViseClampAxis::Y => "y", ViseClampAxis::X => "x" },
            "thickness_mm": spec.parallel_width.value_mm,
            "height_mm": spec.parallel_height.value_mm,
            "length_mm": spec.parallel_length.value_mm,
            "spacing_mode": if spec.auto_space_to_stock { "auto" } else { "explicit" },
            "z_ref": fixture_z_ref_mcp_arg(spec.z_top_ref),
            "z_offset_mm": spec.z_offset.value_mm,
        });
        if !spec.auto_space_to_stock
            && let Some(obj) = args.as_object_mut()
        {
            obj.insert(
                "explicit_span_mm".to_string(),
                json!(spec.explicit_spacing.value_mm),
            );
        }
        let _ = session.call_tool_ok("workholding_add", args)?;
        *project = session.read_project_manifest()?;
        project.setups[setup_idx]
            .fixtures
            .len()
            .checked_sub(1)
            .ok_or_else(|| {
                StepError::Assertion(
                    "MCP workholding_add(parallels) did not persist fixture".to_string(),
                )
            })
    }

    pub(super) fn add_block123_fixture_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        spec: &SetupBlock123Spec,
    ) -> Result<usize, StepError> {
        let setup_id = setup_id_at(project, setup_idx)?;
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_block123", project, model_bytes, None)?;
        let mut args = json!({
            "kind": "block_123",
            "setup": setup_id,
            "standard": match spec.standard {
                Block123Standard::Imperial123 => "imperial_123",
                Block123Standard::Metric255075 => "metric_255075",
            },
            "orientation": match spec.orientation {
                Block123Orientation::Flat1Up => "flat_1_up",
                Block123Orientation::OnEdge2Up => "on_edge_2_up",
                Block123Orientation::Standing3Up => "standing_3_up",
            },
            "layout": match spec.layout {
                Block123Layout::RiserPair => "riser_pair",
                Block123Layout::Single => "single",
                Block123Layout::EndStop => "end_stop",
            },
            "x_mm": spec.anchor_xy[0].value_mm,
            "y_mm": spec.anchor_xy[1].value_mm,
            "yaw_deg": spec.yaw_deg,
            "z_ref": fixture_z_ref_mcp_arg(spec.z_ref),
            "z_offset_mm": spec.z_offset.value_mm,
        });
        if spec.pair_spacing.value_mm > 0.0
            && let Some(obj) = args.as_object_mut()
        {
            obj.insert(
                "pair_spacing_mm".to_string(),
                json!(spec.pair_spacing.value_mm),
            );
        }
        let _ = session.call_tool_ok("workholding_add", args)?;
        *project = session.read_project_manifest()?;
        project.setups[setup_idx]
            .fixtures
            .len()
            .checked_sub(1)
            .ok_or_else(|| {
                StepError::Assertion(
                    "MCP workholding_add(block_123) did not persist fixture".to_string(),
                )
            })
    }
}

fn add_standard_workholding_fixtures_mcp(
    session: &mut crate::driver::mcp::McpSession,
    fixture_model_id: &str,
    fix_step_path: &std::path::Path,
    clamp_xy: DVec2,
) -> Result<(), StepError> {
    let _ = session.call_tool_ok(
        "project_models",
        json!({
            "action": "add",
            "model_id": fixture_model_id,
            "path": fix_step_path.display().to_string(),
            "role": "fixture",
        }),
    )?;
    let _ = session.call_tool_ok(
        "workholding_add",
        json!({
            "kind": "model",
            "model_id": fixture_model_id,
            "name": "Imported Tombstone",
        }),
    )?;
    let _ = session.call_tool_ok(
        "workholding_add",
        json!({
            "kind": "vise",
            "name": "Shop Vise",
            "clamp_axis": "y",
        }),
    )?;
    let _ = session.call_tool_ok(
        "workholding_add",
        json!({
            "kind": "clamp",
            "name": "Outer Toe Clamp",
            "x_mm": clamp_xy.x,
            "y_mm": clamp_xy.y,
        }),
    )?;
    let _ = session.call_tool_ok(
        "workholding_add",
        json!({
            "kind": "spoilboard",
            "name": "Sacrificial Spoilboard",
            "thickness_mm": 18.0,
            "allowed_overcut_mm": 0.5,
        }),
    )?;
    Ok(())
}

fn fixture_z_ref_mcp_arg(z_ref: FixtureZRef) -> &'static str {
    match z_ref {
        FixtureZRef::StockTop => "stock_top",
        FixtureZRef::StockBottom => "stock_bottom",
        FixtureZRef::WcsOrigin => "wcs_origin",
    }
}
