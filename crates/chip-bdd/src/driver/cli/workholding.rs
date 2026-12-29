//! Workholding, flip-jig, soft-jaw, modular fixture plate, and probed pin WCS CLI actions.

use std::fs;

use chip_cad::{CadDocument, MeshImportOptions, load_mesh_bytes};
use chip_cam::{
    Block123Layout, Block123Orientation, Block123Standard, FixtureZRef, GridCoord,
    InceptionJawMode, ParallelsPreset, ParallelsSpec, PinWcsZDatum, SetupBlock123Spec, VBlockAxis,
    VBlockSeatMode, VBlockSpec, VBlockStockProfile, ViseClampAxis, VisePreset,
};
use chip_math::DVec2;
use chip_project::{
    FixturePlateWorkflowConfig, FlipAxis, FlipJigConfig, FlipJigPinCount, ModelEntry,
    ProjectDocument, ProjectValidationReport, SoftJawBoltPattern, SoftJawConfig,
    compute_sha256_hex,
};

use crate::{
    driver::{
        DriverFixturePlateRequest, DriverFixturePlateSummary, DriverFlipJigOutcome, DriverKind,
        DriverPlateFlipOutcome, DriverProbedPinDatum, DriverSoftJawOutcome, TempWorkspacePool,
        cli::{
            CliDriver,
            json_dto::{
                AddPlateCliJson, PlateFlipWizardCliJson, ValidateReportCliJson,
                parse_flip_jig_metrics_from_stdout, parse_pin_centers_from_flip_jig_stdout,
                pin_z_datum_cli_arg, plate_preset_cli_arg,
            },
            parse_cli_json, reload_project, require_model_bytes, run_cli, run_cli_json, run_cli_ok,
            setup_id_at,
        },
        in_process::build_fixture_plate_summary,
        unsupported,
    },
    registry::StepError,
};

impl CliDriver {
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

        // Add the fixture-role model entry & imported model fixture alongside CLI-added vise/clamp/spoilboard.
        let dir = self.alloc_workspace("bdd_cli_workholding")?;
        let part_rel = project
            .primary_part_model()
            .map_or(model_name, |m| m.path.as_str());
        TempWorkspacePool::write_file(&dir, part_rel, model_bytes)?;

        // Write a real STEP file for the fixture-role model so `chipcutter validate` & `workholding list` pass cleanly.
        let fix_sha = compute_sha256_hex(model_bytes);
        TempWorkspacePool::write_file(&dir, "tombstone_fixture.step", model_bytes)?;
        project.models.push(ModelEntry::new_fixture(
            fixture_model_id,
            "tombstone_fixture.step",
            &fix_sha,
        ));
        project.setups[0]
            .fixtures
            .push(chip_cam::FixtureBody::default_imported_model(
                "fix_imported",
                "Imported Tombstone",
                fixture_model_id,
            ));

        let proj_path = dir.join("workholding.chip.toml");
        project
            .save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save workholding project: {e}")))?;
        let proj_arg = proj_path.to_string_lossy();

        // 1. `chipcutter workholding add-vise`
        run_cli_ok(
            &[
                "workholding",
                "add-vise",
                &proj_arg,
                "--name",
                "Shop Vise",
                "--axis",
                "y",
                "--jaw-width",
                "120",
                "--grip-depth",
                "5",
                "--parallels",
            ],
            "workholding add-vise",
        )?;

        // 2. `chipcutter workholding add-clamp`
        let clamp_x = clamp_xy.x.to_string();
        let clamp_y = clamp_xy.y.to_string();
        run_cli_ok(
            &[
                "workholding",
                "add-clamp",
                &proj_arg,
                "--name",
                "Outer Toe Clamp",
                "--x",
                &clamp_x,
                "--y",
                &clamp_y,
                "--yaw",
                "0",
            ],
            "workholding add-clamp",
        )?;

        // 3. `chipcutter workholding add-spoilboard`
        run_cli_ok(
            &[
                "workholding",
                "add-spoilboard",
                &proj_arg,
                "--name",
                "Sacrificial Spoilboard",
                "--thickness",
                "18",
                "--margin-xy",
                "30",
                "--allowed-overcut",
                "0.5",
            ],
            "workholding add-spoilboard",
        )?;

        // 4. `chipcutter workholding list` — verify all 4 fixtures & WCS AABB appear in CLI output.
        let list_out = run_cli_ok(&["workholding", "list", &proj_arg], "workholding list")?;
        for needle in [
            "4 fixture(s)",
            "Shop Vise",
            "Outer Toe Clamp",
            "Sacrificial Spoilboard",
            "WCS AABB",
        ] {
            if !list_out.stdout.contains(needle) {
                return Err(StepError::Assertion(format!(
                    "`workholding list` stdout missing '{needle}':\n{}",
                    list_out.stdout
                )));
            }
        }

        // 5. `chipcutter validate --json`
        let val_out = run_cli(&["validate", &proj_arg, "--json"]);
        let val_json: ValidateReportCliJson =
            parse_cli_json(&val_out, "validate --json (workholding)")?;
        if val_out.success() != val_json.passed {
            return Err(StepError::Assertion(format!(
                "CLI validate exit code {} disagrees with JSON passed={}",
                val_out.exit_code, val_json.passed
            )));
        }

        *project = reload_project(&proj_path, "workholding project")?;
        Ok(ProjectValidationReport {
            diagnostics: val_json.diagnostics,
        })
    }

    pub(super) fn run_flip_jig_wizard_impl(
        &mut self,
        project: &ProjectDocument,
        cad_doc: &CadDocument,
        part_step_bytes: Option<(&str, &[u8])>,
        config: &FlipJigConfig,
    ) -> Result<DriverFlipJigOutcome, StepError> {
        let (model_name, bytes) = require_model_bytes(part_step_bytes, "run_flip_jig_wizard")?;
        let (dir, proj_path) = self.write_project_and_optional_model(
            "bdd_cli_flip_jig",
            project,
            Some((model_name, bytes)),
        )?;
        let out_proj_path = dir.join("with_flip_jig.chip.toml");

        let axis_str = match config.flip_axis {
            FlipAxis::XAxis => "x",
            FlipAxis::YAxis => "y",
        };
        let count_str = match config.pin_count {
            FlipJigPinCount::TwoOnAxis => "2",
            FlipJigPinCount::FourSymmetric => "4",
        };
        let proj_arg = proj_path.to_string_lossy();
        let out_arg = out_proj_path.to_string_lossy();
        let pin_dia = config.pin_diameter_mm.to_string();
        let pin_clear = config.pin_fit_clearance_mm.to_string();
        let poka_yoke = config.poka_yoke_offset_mm.to_string();
        let edge_margin = config.edge_margin_mm.to_string();

        let out = run_cli_ok(
            &[
                "workholding",
                "flip-jig",
                &proj_arg,
                "--axis",
                axis_str,
                "--pin-dia",
                &pin_dia,
                "--pin-clearance",
                &pin_clear,
                "--count",
                count_str,
                "--poka-yoke",
                &poka_yoke,
                "--edge-margin",
                &edge_margin,
                "-o",
                &out_arg,
            ],
            "workholding flip-jig",
        )?;

        let reloaded = reload_project(&out_proj_path, "flip-jig project")?;
        let stdout_pin_centers = parse_pin_centers_from_flip_jig_stdout(&out.stdout);
        let (max_symmetry_error_mm, min_part_clearance_mm) =
            parse_flip_jig_metrics_from_stdout(&out.stdout);

        let setup2_flip =
            reloaded.setups.get(1).cloned().ok_or_else(|| {
                StepError::Assertion("flip-jig did not create Setup 2".to_string())
            })?;
        let pin_sketch = reloaded
            .sketches
            .iter()
            .find(|s| {
                s.name.to_ascii_lowercase().contains("pin")
                    || s.id.to_ascii_lowercase().contains("pin")
            })
            .or_else(|| reloaded.sketches.last());
        let pin_sketch_entity_count = pin_sketch.map_or(0, |s| s.entities.len());
        let sketch_pin_centers: Vec<DVec2> = pin_sketch
            .map(|s| {
                s.entities
                    .iter()
                    .filter_map(|e| e.entity.circle_center_mm())
                    .collect()
            })
            .unwrap_or_default();
        if !sketch_pin_centers.is_empty() && sketch_pin_centers.len() != stdout_pin_centers.len() {
            return Err(StepError::Assertion(format!(
                "flip-jig stdout pin count ({}) disagrees with saved sketch circles ({})",
                stdout_pin_centers.len(),
                sketch_pin_centers.len()
            )));
        }
        let pin_centers = if sketch_pin_centers.is_empty() {
            stdout_pin_centers
        } else {
            sketch_pin_centers
        };

        // Derive the realized flip centerline from the persisted pin circles' perpendicular midpoint
        // (matching `FlipJigPlan::flip_centerline_mm` to IEEE-754 precision; any asymmetry in the
        // pin set still fails both the CLI-reported `max_symmetry_error_mm` and pairwise mirroring).
        let flip_centerline_mm = if pin_centers.is_empty() {
            let qctx = chip_project::QueryContext::empty().with_primary_cad(cad_doc);
            let rep = match chip_project::ProjectSession::new(reloaded.clone())
                .query(
                    chip_project::ProjectQuery::InspectSetup { setup_idx: 0 },
                    &qctx,
                )
                .map_err(|e| StepError::Execution(format!("resolve setup 1 for centerline: {e}")))?
            {
                chip_project::QueryOutcome::SetupInspection(rep) => rep,
                _ => {
                    return Err(StepError::Execution(
                        "unexpected QueryOutcome for InspectSetup".to_string(),
                    ));
                }
            };
            let part_cx = 0.5 * (rep.model_aabb_min_wcs[0] + rep.model_aabb_max_wcs[0]);
            let part_cy = 0.5 * (rep.model_aabb_min_wcs[1] + rep.model_aabb_max_wcs[1]);
            match config.flip_axis {
                FlipAxis::XAxis => part_cy,
                FlipAxis::YAxis => part_cx,
            }
        } else {
            let mut v_min = f64::INFINITY;
            let mut v_max = f64::NEG_INFINITY;
            for pt in &pin_centers {
                let v = match config.flip_axis {
                    FlipAxis::XAxis => pt.y,
                    FlipAxis::YAxis => pt.x,
                };
                v_min = v_min.min(v);
                v_max = v_max.max(v);
            }
            0.5 * (v_min + v_max)
        };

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
        let (dir, proj_path) = self.write_project_and_optional_model(
            "bdd_cli_soft_jaws",
            project,
            Some((model_name, bytes)),
        )?;
        let out_proj_path = dir.join("with_soft_jaws.chip.toml");
        let stl_dir = dir.join("soft_jaw_stls");

        let axis_str = match config.clamp_axis {
            chip_cam::ViseClampAxis::Y => "y",
            chip_cam::ViseClampAxis::X => "x",
        };
        let bolt_str = match config.mounting_bolt_pattern {
            SoftJawBoltPattern::None => "none",
            SoftJawBoltPattern::Kurt6Inch => "kurt6",
            SoftJawBoltPattern::Milo4Inch => "milo4",
            SoftJawBoltPattern::CarveraModVise => "carvera",
            SoftJawBoltPattern::InceptionLowProfile => "inception",
            SoftJawBoltPattern::Custom { .. } => {
                return Err(unsupported(
                    DriverKind::Cli,
                    "run_soft_jaw_wizard (custom bolt pattern)",
                ));
            }
        };

        let proj_arg = proj_path.to_string_lossy();
        let out_arg = out_proj_path.to_string_lossy();
        let stl_arg = stl_dir.to_string_lossy();
        let jaw_w = config.jaw_width_mm.to_string();
        let jaw_d = config.jaw_depth_mm.to_string();
        let jaw_h = config.jaw_height_mm.to_string();
        let jaw_gap = config.jaw_gap_mm.to_string();
        let grip_d = config.grip_depth_mm.to_string();
        let clear = config.part_clearance_mm.to_string();
        let relief = config.corner_relief_radius_mm.to_string();

        run_cli_ok(
            &[
                "workholding",
                "soft-jaws",
                &proj_arg,
                "--axis",
                axis_str,
                "--jaw-width",
                &jaw_w,
                "--jaw-depth",
                &jaw_d,
                "--jaw-height",
                &jaw_h,
                "--jaw-gap",
                &jaw_gap,
                "--grip-depth",
                &grip_d,
                "--clearance",
                &clear,
                "--corner-relief",
                &relief,
                "--bolt-pattern",
                bolt_str,
                "--add-setup",
                "-o",
                &out_arg,
                "--export-stl-dir",
                &stl_arg,
            ],
            "workholding soft-jaws",
        )?;

        let reloaded = reload_project(&out_proj_path, "soft-jaws project")?;
        let machining_setup = reloaded.setups.get(1).cloned();
        let pocket_sketch = reloaded.sketches.last().cloned();
        let has_both_pockets = pocket_sketch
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
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_fixture_plate", project, model_bytes)?;
        let setup_id = setup_id_at(project, setup_idx)?;
        let preset_arg = plate_preset_cli_arg(req.preset);
        let proj_arg = proj_path.to_string_lossy();

        let added: AddPlateCliJson = run_cli_json(
            &[
                "workholding",
                "add-plate",
                &proj_arg,
                "--preset",
                preset_arg,
                "--setup",
                &setup_id,
                "--json",
            ],
            "workholding add-plate --json",
        )?;
        let plate_id = added.fixture_id;

        let (invalid_pin_rejected, invalid_clamp_rejected) =
            probe_invalid_plate_hardware_cli(&proj_arg, &setup_id, &plate_id, req);

        attach_plate_pins_and_clamps_cli(&proj_arg, &setup_id, &plate_id, req)?;

        let val_out = run_cli(&["validate", &proj_arg, "--json"]);
        let val_json: ValidateReportCliJson =
            parse_cli_json(&val_out, "validate --json (fixture plate)")?;

        let reloaded = reload_project(&proj_path, "after fixture plate")?;
        let f_idx = reloaded.setups[setup_idx]
            .fixtures
            .iter()
            .position(|f| f.id == plate_id)
            .ok_or_else(|| {
                StepError::Assertion(format!(
                    "fixture plate '{plate_id}' missing from reloaded project"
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
                diagnostics: val_json.diagnostics,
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
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_probed_wcs", project, model_bytes)?;
        let setup_id = setup_id_at(project, setup_idx)?;
        let proj_arg = proj_path.to_string_lossy();
        let emit_arg = if emit_probe_datum_macro {
            "true"
        } else {
            "false"
        };

        let mut args = vec![
            "setup",
            "set-wcs",
            &proj_arg,
            "--setup",
            &setup_id,
            "--emit-probe-macro",
            emit_arg,
            "--json",
        ];
        if let Some((fixture_id, pin_id, z_datum)) = anchor_to_pin {
            args.extend([
                "--origin",
                "fixture-pin",
                "--fixture",
                fixture_id,
                "--pin",
                pin_id,
                "--z-datum",
                pin_z_datum_cli_arg(z_datum),
            ]);
        }
        run_cli_ok(&args, "setup set-wcs")?;

        *project = reload_project(&proj_path, "after set-wcs")?;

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
            .map_err(|e| StepError::Execution(format!("CLI setup inspect failed: {e}")))?;
        let datum = insp.probed_pin_datum.ok_or_else(|| {
            StepError::Assertion(
                "`setup inspect --json` missing probed_pin_datum summary".to_string(),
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
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_plate_flip", project, model_bytes)?;
        let setup_id = setup_id_at(project, setup_idx)?;
        let proj_arg = proj_path.to_string_lossy();

        let axis_str = match config.flip_axis {
            FlipAxis::XAxis => "x",
            FlipAxis::YAxis => "y",
        };
        let pin_count_str = match config.pin_count {
            FlipJigPinCount::TwoOnAxis => "2",
            FlipJigPinCount::FourSymmetric => "4",
        };
        let bool_arg = |b: bool| if b { "true" } else { "false" };
        let pin_dia = config.pin_diameter_mm.to_string();
        let pin_prot = config.pin_protrusion_mm.to_string();
        let pin_depth = config.pin_bore_depth_mm.to_string();
        let clamp_count = config.clamp_count.to_string();

        let parsed: PlateFlipWizardCliJson = run_cli_json(
            &[
                "workholding",
                "plate-flip-wizard",
                &proj_arg,
                "--setup",
                &setup_id,
                "--preset",
                plate_preset_cli_arg(config.plate_preset),
                "--flip-axis",
                axis_str,
                "--pin-count",
                pin_count_str,
                "--pin-dia",
                &pin_dia,
                "--pin-protrusion",
                &pin_prot,
                "--pin-depth",
                &pin_depth,
                "--clamp-count",
                &clamp_count,
                "--include-vise-prep",
                bool_arg(config.include_vise_prep_setup),
                "--probed-pin-wcs",
                bool_arg(config.anchor_wcs_to_reference_pin),
                "--z-datum",
                pin_z_datum_cli_arg(config.z_datum),
                "--localized-facing",
                bool_arg(config.include_localized_facing),
                "--perimeter-tabs",
                bool_arg(config.include_perimeter_tabs),
                "--emit-probe-macro",
                bool_arg(config.emit_probe_datum_macro),
                "--json",
            ],
            "workholding plate-flip-wizard --json",
        )?;

        *project = reload_project(&proj_path, "after plate-flip-wizard")?;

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
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_vise_preset", project, model_bytes)?;
        let setup_id = setup_id_at(project, setup_idx)?;
        let proj_arg = proj_path.to_string_lossy();
        let preset_arg = match preset {
            VisePreset::Generic => "generic",
            VisePreset::InceptionLowProfile => "inception-low-profile",
        };
        let jaw_mode_arg = match jaw_mode {
            InceptionJawMode::Serrated => "serrated",
            InceptionJawMode::StepSmooth3mm => "step-smooth-3mm",
        };
        run_cli_ok(
            &[
                "workholding",
                "add-vise",
                &proj_arg,
                "--setup",
                &setup_id,
                "--preset",
                preset_arg,
                "--jaw-mode",
                jaw_mode_arg,
                "--json",
            ],
            "workholding add-vise --preset",
        )?;
        *project = reload_project(&proj_path, "after workholding add-vise")?;
        project.setups[setup_idx]
            .fixtures
            .len()
            .checked_sub(1)
            .ok_or_else(|| StepError::Assertion("add-vise did not persist a fixture".to_string()))
    }

    pub(super) fn add_vblock_fixture_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        spec: &VBlockSpec,
    ) -> Result<usize, StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_vblock", project, model_bytes)?;
        let setup_id = setup_id_at(project, setup_idx)?;
        let proj_arg = proj_path.to_string_lossy();
        let axis = match spec.axis {
            VBlockAxis::X => "x",
            VBlockAxis::Y => "y",
        };
        let v_angle = spec.v_angle_deg.to_string();
        let width = spec.block_width.value_mm.to_string();
        let length = spec.block_length.value_mm.to_string();
        let height = spec.block_height.value_mm.to_string();
        let groove_depth = spec.groove_depth.value_mm.to_string();
        let pair_count = spec.pair_count.to_string();
        let pair_spacing = spec.pair_spacing.value_mm.to_string();
        let stock_profile = match spec.stock_profile {
            VBlockStockProfile::RoundBar => "round",
            VBlockStockProfile::SquareOnDiamond => "square-diamond",
        };
        let seat_mode = match spec.seat_mode {
            VBlockSeatMode::AutoSeatStock => "auto",
            VBlockSeatMode::ExplicitZ => "explicit-z",
        };
        let bridge_clamp = if spec.include_bridge_clamp {
            "true"
        } else {
            "false"
        };
        let offset_x = spec.center_offset_xy[0].value_mm.to_string();
        let offset_y = spec.center_offset_xy[1].value_mm.to_string();
        let z_ref = fixture_z_ref_cli_arg(spec.z_ref);
        let z_offset = spec.z_offset.value_mm.to_string();

        run_cli_ok(
            &[
                "workholding",
                "add-vblock",
                &proj_arg,
                "--setup",
                &setup_id,
                "--axis",
                axis,
                "--v-angle",
                &v_angle,
                "--width",
                &width,
                "--length",
                &length,
                "--height",
                &height,
                "--groove-depth",
                &groove_depth,
                "--pair-count",
                &pair_count,
                "--pair-spacing",
                &pair_spacing,
                "--stock-profile",
                stock_profile,
                "--seat-mode",
                seat_mode,
                "--bridge-clamp",
                bridge_clamp,
                "--offset-x",
                &offset_x,
                "--offset-y",
                &offset_y,
                "--z-ref",
                z_ref,
                "--z-offset",
                &z_offset,
                "--json",
            ],
            "workholding add-vblock",
        )?;
        *project = reload_project(&proj_path, "after workholding add-vblock")?;
        project.setups[setup_idx]
            .fixtures
            .len()
            .checked_sub(1)
            .ok_or_else(|| StepError::Assertion("add-vblock did not persist a fixture".to_string()))
    }

    pub(super) fn add_parallels_fixture_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        spec: &ParallelsSpec,
    ) -> Result<usize, StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_parallels", project, model_bytes)?;
        let setup_id = setup_id_at(project, setup_idx)?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let preset = match spec.preset {
            ParallelsPreset::ThinEighthInch => "thin-eighth",
            ParallelsPreset::Thin3mm => "thin-3mm",
            ParallelsPreset::HeavyQuarterInch => "heavy-quarter",
            ParallelsPreset::Heavy6mm => "heavy-6mm",
            ParallelsPreset::Custom => "custom",
        };
        let axis = match spec.clamp_axis {
            ViseClampAxis::Y => "y",
            ViseClampAxis::X => "x",
        };
        let width = spec.parallel_width.value_mm.to_string();
        let height = spec.parallel_height.value_mm.to_string();
        let length = spec.parallel_length.value_mm.to_string();
        let auto_space = if spec.auto_space_to_stock {
            "true"
        } else {
            "false"
        };
        let spacing = spec.explicit_spacing.value_mm.to_string();
        let z_ref = fixture_z_ref_cli_arg(spec.z_top_ref);
        let z_offset = spec.z_offset.value_mm.to_string();

        let mut argv: Vec<&str> = vec![
            "workholding",
            "add-parallels",
            &proj_arg,
            "--setup",
            &setup_id,
            "--preset",
            preset,
            "--axis",
            axis,
            "--width",
            &width,
            "--height",
            &height,
            "--length",
            &length,
            "--auto-space",
            auto_space,
            "--z-ref",
            z_ref,
            "--z-offset",
            &z_offset,
            "--json",
        ];
        if !spec.auto_space_to_stock {
            argv.push("--spacing");
            argv.push(&spacing);
        }

        run_cli_ok(&argv, "workholding add-parallels")?;
        *project = reload_project(&proj_path, "after workholding add-parallels")?;
        project.setups[setup_idx]
            .fixtures
            .len()
            .checked_sub(1)
            .ok_or_else(|| {
                StepError::Assertion("add-parallels did not persist a fixture".to_string())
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
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_block123", project, model_bytes)?;
        let setup_id = setup_id_at(project, setup_idx)?;
        let proj_arg = proj_path.to_string_lossy();
        let standard = match spec.standard {
            Block123Standard::Imperial123 => "imperial",
            Block123Standard::Metric255075 => "metric",
        };
        let orientation = match spec.orientation {
            Block123Orientation::Flat1Up => "1-up",
            Block123Orientation::OnEdge2Up => "2-up",
            Block123Orientation::Standing3Up => "3-up",
        };
        let layout = match spec.layout {
            Block123Layout::RiserPair => "riser-pair",
            Block123Layout::Single => "single",
            Block123Layout::EndStop => "end-stop",
        };
        let x = spec.anchor_xy[0].value_mm.to_string();
        let y = spec.anchor_xy[1].value_mm.to_string();
        let pair_spacing = spec.pair_spacing.value_mm.to_string();
        let yaw = spec.yaw_deg.to_string();
        let z_ref = fixture_z_ref_cli_arg(spec.z_ref);
        let z_offset = spec.z_offset.value_mm.to_string();

        run_cli_ok(
            &[
                "workholding",
                "add-block-123",
                &proj_arg,
                "--setup",
                &setup_id,
                "--standard",
                standard,
                "--orientation",
                orientation,
                "--layout",
                layout,
                "--x",
                &x,
                "--y",
                &y,
                "--pair-spacing",
                &pair_spacing,
                "--yaw",
                &yaw,
                "--z-ref",
                z_ref,
                "--z-offset",
                &z_offset,
                "--json",
            ],
            "workholding add-block-123",
        )?;
        *project = reload_project(&proj_path, "after workholding add-block-123")?;
        project.setups[setup_idx]
            .fixtures
            .len()
            .checked_sub(1)
            .ok_or_else(|| {
                StepError::Assertion("add-block-123 did not persist a fixture".to_string())
            })
    }
}

fn probe_invalid_plate_hardware_cli(
    proj_arg: &str,
    setup_id: &str,
    plate_id: &str,
    req: &DriverFixturePlateRequest,
) -> (bool, bool) {
    let invalid_pin_rejected = if let Some(bad_grid) = req.invalid_pin_grid {
        let grid_arg = format!("{},{}", bad_grid.col, bad_grid.row);
        !run_cli(&[
            "workholding",
            "add-pin",
            proj_arg,
            "--fixture",
            plate_id,
            "--grid",
            &grid_arg,
            "--setup",
            setup_id,
            "--json",
        ])
        .success()
    } else {
        false
    };

    let invalid_clamp_rejected = if let Some(bad_grid) = req.invalid_clamp_grid {
        let grid_arg = format!("{},{}", bad_grid.col, bad_grid.row);
        !run_cli(&[
            "workholding",
            "add-plate-clamp",
            proj_arg,
            "--fixture",
            plate_id,
            "--grid",
            &grid_arg,
            "--setup",
            setup_id,
            "--json",
        ])
        .success()
    } else {
        false
    };
    (invalid_pin_rejected, invalid_clamp_rejected)
}

fn attach_plate_pins_and_clamps_cli(
    proj_arg: &str,
    setup_id: &str,
    plate_id: &str,
    req: &DriverFixturePlateRequest,
) -> Result<(), StepError> {
    for pin in &req.pins {
        let grid_arg = format!("{},{}", pin.grid.col, pin.grid.row);
        let dia_arg = pin.diameter.value_mm.to_string();
        let prot_arg = pin.protrusion.value_mm.to_string();
        let mut args = vec![
            "workholding",
            "add-pin",
            proj_arg,
            "--fixture",
            plate_id,
            "--grid",
            &grid_arg,
            "--diameter",
            &dia_arg,
            "--protrusion",
            &prot_arg,
            "--name",
            &pin.name,
            "--setup",
            setup_id,
            "--json",
        ];
        if pin.is_reference_datum {
            args.push("--reference-datum");
        }
        if req.snap_to_nearest_valid {
            args.push("--snap");
        }
        run_cli_ok(&args, &format!("workholding add-pin '{}'", pin.name))?;
    }

    for clamp in &req.clamps {
        let grid_arg = format!("{},{}", clamp.bolt_grid.col, clamp.bolt_grid.row);
        let yaw_arg = clamp.yaw_deg.to_string();
        let strap_arg = format!(
            "{}x{}x{}",
            clamp.strap_length.value_mm, clamp.strap_width.value_mm, clamp.strap_height.value_mm
        );
        let nose_arg = clamp.nose_overhang.value_mm.to_string();
        let mut args = vec![
            "workholding",
            "add-plate-clamp",
            proj_arg,
            "--fixture",
            plate_id,
            "--grid",
            &grid_arg,
            "--yaw",
            &yaw_arg,
            "--strap",
            &strap_arg,
            "--nose",
            &nose_arg,
            "--name",
            &clamp.name,
            "--setup",
            setup_id,
            "--json",
        ];
        if req.snap_to_nearest_valid {
            args.push("--snap");
        }
        run_cli_ok(
            &args,
            &format!("workholding add-plate-clamp '{}'", clamp.name),
        )?;
    }
    Ok(())
}

fn fixture_z_ref_cli_arg(z_ref: FixtureZRef) -> &'static str {
    match z_ref {
        FixtureZRef::StockTop => "stock_top",
        FixtureZRef::StockBottom => "stock_bottom",
        FixtureZRef::WcsOrigin => "wcs_origin",
    }
}
