//! CAD (STEP, 3D mesh, transform, associative reload) and 2D vector (DXF, SVG) CLI actions.

use std::{fs, path::Path};

use chip_cad::{CadDocument, CadError, MeshUnitKind, ModelTransform, load_model_entry_cad_doc};
use chip_cam::OperationStatus;
use chip_math::{DVec2, MM_PER_INCH};
use chip_project::{
    CadReloadReport, ModelEntry, OperationReloadOutcome, ProjectDocument, compute_sha256_hex,
    load_primary_cad_for_project,
};
use chip_sketch::{DxfImportReport, SvgImportReport, VectorImportUnits};

use crate::{
    driver::{
        DriverReloadOutcome, TempWorkspacePool,
        cli::{
            CliDriver, cli_error_text,
            json_dto::{mesh_unit_cli_arg, parse_layers_from_inspect_stdout, vector_units_cli_arg},
            reload_project, run_cli, run_cli_ok,
        },
    },
    registry::StepError,
};

impl CliDriver {
    pub(super) fn import_step_impl(
        &mut self,
        file_name: &str,
        step_bytes: &[u8],
    ) -> Result<CadDocument, StepError> {
        let dir = self.alloc_workspace("bdd_cli_step_inspect")?;
        let step_path = TempWorkspacePool::write_file(&dir, file_name, step_bytes)?;
        let step_arg = step_path.to_string_lossy();

        let out = run_cli_ok(&["inspect", &step_arg], "inspect")?;
        if !out.stdout.contains("=== ChipCutter STEP Inspection ===")
            || !out.stdout.contains("Bounding Box:")
        {
            return Err(StepError::Assertion(format!(
                "`chipcutter inspect` output missing STEP inspection headers:\n{}",
                out.stdout
            )));
        }
        let doc = load_model_entry_cad_doc(&step_path, None)
            .map_err(|e| StepError::Execution(format!("reload inspected STEP: {e}")))?;
        // Verify JSON inspection exposes every solid body for multi-body / assembly STEP files.
        let json_out = run_cli_ok(&["inspect", &step_arg, "--json"], "inspect --json")?;
        let val: serde_json::Value = serde_json::from_str(&json_out.stdout)
            .map_err(|e| StepError::Assertion(format!("parse `inspect --json`: {e}")))?;
        let json_bodies = val["bodies"].as_array().ok_or_else(|| {
            StepError::Assertion("`inspect --json` missing `bodies` array".into())
        })?;
        if json_bodies.len() != doc.bodies.len() {
            return Err(StepError::Assertion(format!(
                "`inspect --json` reported {} bodies, expected {}",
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
        let path_arg = path.to_string_lossy();
        let out = run_cli(&["inspect", &path_arg]);
        if out.success() {
            let doc = load_model_entry_cad_doc(path, None)
                .map_err(|e| StepError::Execution(format!("load inspected STEP: {e}")))?;
            return Ok(Ok(doc));
        }
        let err_text = cli_error_text(&out);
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
        let dir = self.alloc_workspace("bdd_cli_reload_step")?;
        TempWorkspacePool::write_file(&dir, v1_file_name, v1_step_bytes)?;
        let v2_path = TempWorkspacePool::write_file(&dir, v2_file_name, v2_step_bytes)?;
        let proj_v1_path = dir.join("job_v1.chip.toml");
        let proj_v2_path = dir.join("job_v2.chip.toml");

        project
            .save_to_path(&proj_v1_path)
            .map_err(|e| StepError::Execution(format!("save v1 project for CLI reload: {e}")))?;

        let v1_arg = proj_v1_path.to_string_lossy();
        let v2_step_arg = v2_path.to_string_lossy();
        let v2_proj_arg = proj_v2_path.to_string_lossy();

        // 1. Always execute strict `chipcutter reload-step` (without `--allow-needs-repick`) first.
        let strict_out = run_cli(&[
            "reload-step",
            &v1_arg,
            "--step",
            &v2_step_arg,
            "-o",
            &v2_proj_arg,
        ]);

        let effective_stdout = if expect_needs_repick {
            if strict_out.success() {
                return Err(StepError::Assertion(format!(
                    "`chipcutter reload-step` without `--allow-needs-repick` must exit non-zero when a bound feature is removed:\nstdout:\n{}",
                    strict_out.stdout
                )));
            }
            // 2. Re-run with `--allow-needs-repick` and verify exit 0 + `[REPICK! ]` output.
            run_cli_ok(
                &[
                    "reload-step",
                    &v1_arg,
                    "--step",
                    &v2_step_arg,
                    "-o",
                    &v2_proj_arg,
                    "--allow-needs-repick",
                ],
                "reload-step --allow-needs-repick",
            )?
            .stdout
        } else {
            if !strict_out.success() {
                return Err(StepError::Execution(format!(
                    "`chipcutter reload-step` failed unexpectedly (exit {}):\nstdout: {}\nstderr: {}",
                    strict_out.exit_code, strict_out.stdout, strict_out.stderr
                )));
            }
            strict_out.stdout
        };

        let mut reloaded_proj = reload_project(&proj_v2_path, "updated project after reload-step")?;

        // Reconstruct `CadReloadReport` and transient `OperationStatus` directly from CLI stdout lines.
        let mut report = CadReloadReport::default();
        for line in effective_stdout.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("[REBOUND ]") {
                let rest = rest.trim();
                let (setup_name, op_part) = rest.split_once("->").unwrap_or(("", rest));
                let setup_name = setup_name.trim().to_string();
                let op_name = op_part
                    .split('(')
                    .next()
                    .unwrap_or(op_part)
                    .trim()
                    .to_string();
                let op_id = reloaded_proj
                    .setups
                    .iter()
                    .flat_map(|s| s.operations.iter())
                    .find(|o| o.name == op_name)
                    .map(|o| o.id.clone())
                    .unwrap_or_default();
                report.rebound_dirty_count += 1;
                report
                    .operation_outcomes
                    .push(OperationReloadOutcome::ReboundDirty {
                        setup_name,
                        op_id,
                        op_name,
                        updated_indices: 1,
                    });
            } else if let Some(rest) = trimmed.strip_prefix("[REPICK! ]") {
                let rest = rest.trim();
                let (setup_name, op_and_reason) = rest.split_once("->").unwrap_or(("", rest));
                let setup_name = setup_name.trim().to_string();
                let (op_name_raw, reason_raw) = op_and_reason
                    .split_once(':')
                    .unwrap_or((op_and_reason, "feature missing"));
                let op_name = op_name_raw.trim().to_string();
                let reason = reason_raw.trim().to_string();
                let mut found_id = String::new();
                for s in &mut reloaded_proj.setups {
                    for o in &mut s.operations {
                        if o.name == op_name {
                            found_id = o.id.clone();
                            o.runtime_status = OperationStatus::NeedsRepick {
                                message: reason.clone(),
                            };
                        }
                    }
                }
                report.needs_repick_count += 1;
                report
                    .operation_outcomes
                    .push(OperationReloadOutcome::NeedsRepick {
                        setup_name,
                        op_id: found_id,
                        op_name,
                        reason,
                    });
            }
        }

        let doc_v2 = load_model_entry_cad_doc(&v2_path, None)
            .map_err(|e| StepError::Execution(format!("load Rev 2 STEP after CLI reload: {e}")))?;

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
        let dir = self.alloc_workspace("bdd_cli_mesh_import")?;
        let mesh_path = TempWorkspacePool::write_file(&dir, file_name, bytes)?;
        let proj_path = dir.join("mesh_job.chip.toml");

        let mesh_arg = mesh_path.to_string_lossy();
        let proj_arg = proj_path.to_string_lossy();
        let unit_arg = mesh_unit_cli_arg(unit_override);

        let imp_out = run_cli(&[
            "import-mesh",
            &mesh_arg,
            "-o",
            &proj_arg,
            "--mesh-units",
            unit_arg,
        ]);

        if !imp_out.success() {
            let msg = cli_error_text(&imp_out);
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

        // Also exercise `chipcutter inspect` and `chipcutter validate` on the imported mesh project.
        let insp_out = run_cli(&["inspect", &mesh_arg, "--mesh-units", unit_arg]);
        if !insp_out.success()
            || !insp_out
                .stdout
                .contains("=== ChipCutter 3D Mesh Inspection ===")
        {
            return Err(StepError::Assertion(format!(
                "`chipcutter inspect` failed on imported mesh (exit {}):\nstdout: {}\nstderr: {}",
                insp_out.exit_code, insp_out.stdout, insp_out.stderr
            )));
        }

        let val_out = run_cli(&["validate", &proj_arg]);
        if !val_out.success() {
            return Err(StepError::Assertion(format!(
                "`chipcutter validate` failed on imported mesh project (exit {}):\nstdout: {}\nstderr: {}",
                val_out.exit_code, val_out.stdout, val_out.stderr
            )));
        }

        let proj = reload_project(&proj_path, "imported mesh project")?;
        if proj.schema_version != ProjectDocument::CURRENT_SCHEMA_VERSION {
            return Err(StepError::Assertion(format!(
                "import-mesh wrote schema_version {}, expected {}",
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
        let dir = self.alloc_workspace("bdd_cli_transform_model")?;
        let raw_bytes = fs::read(model_path).map_err(|e| {
            StepError::Execution(format!("read source model '{}': {e}", model_path.display()))
        })?;
        let sha = compute_sha256_hex(&raw_bytes);

        // Reference `model_path` directly by absolute path so we prove CLI never mutates source on disk.
        let mut proj = ProjectDocument::new("CLI Transform Model Job");
        proj.models.push(ModelEntry::new(
            "model_1",
            model_path.to_string_lossy().into_owned(),
            &sha,
        ));
        let proj_path = dir.join("transform_job.chip.toml");
        proj.save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save transform job: {e}")))?;

        let proj_arg = proj_path.to_string_lossy();
        let rot_x = xf.rotate_deg[0].to_string();
        let rot_y = xf.rotate_deg[1].to_string();
        let rot_z = xf.rotate_deg[2].to_string();
        let scale_x = format!("--scale-x={}", xf.scale[0]);
        let scale_y = format!("--scale-y={}", xf.scale[1]);
        let scale_z = format!("--scale-z={}", xf.scale[2]);
        let move_x = xf.translate_mm[0].to_string();
        let move_y = xf.translate_mm[1].to_string();
        let move_z = xf.translate_mm[2].to_string();

        let mut cli_args: Vec<&str> = vec![
            "transform-model",
            &proj_arg,
            "--rot-x",
            &rot_x,
            "--rot-y",
            &rot_y,
            "--rot-z",
            &rot_z,
            &scale_x,
            &scale_y,
            &scale_z,
            "--move-x",
            &move_x,
            "--move-y",
            &move_y,
            "--move-z",
            &move_z,
        ];
        if xf.mirror_x {
            cli_args.push("--mirror-x");
        }
        let out = run_cli(&cli_args);

        if !out.success() {
            return Ok(Err(CadError::InvalidTransform(cli_error_text(&out))));
        }

        // Verify `chipcutter validate` passes on the transformed project.
        let val_out = run_cli(&["validate", &proj_arg]);
        if !val_out.success() {
            return Err(StepError::Assertion(format!(
                "`chipcutter validate` failed on transformed project (exit {}):\nstdout: {}\nstderr: {}",
                val_out.exit_code, val_out.stdout, val_out.stderr
            )));
        }

        let reloaded = reload_project(&proj_path, "transformed project")?;
        let doc = load_primary_cad_for_project(&reloaded, Some(&dir)).map_err(|e| {
            StepError::Execution(format!("load transformed primary CAD from project: {e}"))
        })?;

        // Also verify `transform-model --reset` resets cleanly to identity and omits `transform` from TOML.
        let reset_path = dir.join("transform_reset.chip.toml");
        let reset_arg = reset_path.to_string_lossy();
        let rst_out = run_cli(&["transform-model", &proj_arg, "-o", &reset_arg, "--reset"]);
        if !rst_out.success() {
            return Err(StepError::Assertion(format!(
                "`chipcutter transform-model --reset` failed:\nstderr: {}",
                rst_out.stderr
            )));
        }
        let reset_proj = reload_project(&reset_path, "reset project")?;
        if reset_proj.models[0].transform != ModelTransform::IDENTITY {
            return Err(StepError::Assertion(format!(
                "transform-model --reset did not restore identity transform: {:?}",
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
                "identity transform should be omitted from TOML after `transform-model --reset`"
                    .to_string(),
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
        let dir = self.alloc_workspace("bdd_cli_import_dxf")?;
        let dxf_path = TempWorkspacePool::write_file(&dir, "input.dxf", dxf_bytes)?;
        let proj_path = dir.join("dxf_job.chip.toml");

        let dxf_arg = dxf_path.to_string_lossy();
        let proj_arg = proj_path.to_string_lossy();
        let units_arg = vector_units_cli_arg(units);
        let tol_arg = join_tol_mm.to_string();

        let imp_out = run_cli(&[
            "import-2d",
            &dxf_arg,
            "-o",
            &proj_arg,
            "--units",
            units_arg,
            "--join-tol",
            &tol_arg,
        ]);
        if !imp_out.success() {
            return Ok(Err(cli_error_text(&imp_out)));
        }

        let insp_out = run_cli(&["inspect", &dxf_arg, "--join-tol", &tol_arg]);
        if !insp_out.success() || !insp_out.stdout.contains("AutoCAD DXF") {
            return Err(StepError::Assertion(format!(
                "`chipcutter inspect` failed on DXF (exit {}):\nstdout: {}\nstderr: {}",
                insp_out.exit_code, insp_out.stdout, insp_out.stderr
            )));
        }

        let proj = reload_project(&proj_path, "imported DXF project")?;
        let sketch = proj.sketches.into_iter().next().ok_or_else(|| {
            StepError::Assertion("`chipcutter import-2d` wrote 0 sketches for DXF".to_string())
        })?;
        let available_layers = parse_layers_from_inspect_stdout(&insp_out.stdout);
        let unit_scale_to_mm = match units {
            VectorImportUnits::Inches => MM_PER_INCH,
            VectorImportUnits::Centimeters => 10.0,
            _ => 1.0,
        };
        Ok(Ok(DxfImportReport {
            sketch,
            detected_dxf_units: units_arg.to_string(),
            unit_scale_to_mm,
            available_layers,
        }))
    }

    pub(super) fn import_svg_impl(
        &mut self,
        svg_bytes: &[u8],
        dpi: f64,
    ) -> Result<Result<SvgImportReport, String>, StepError> {
        let dir = self.alloc_workspace("bdd_cli_import_svg")?;
        let svg_path = TempWorkspacePool::write_file(&dir, "input.svg", svg_bytes)?;
        let proj_path = dir.join("svg_job.chip.toml");

        let svg_arg = svg_path.to_string_lossy();
        let proj_arg = proj_path.to_string_lossy();
        let dpi_arg = dpi.to_string();

        let imp_out = run_cli(&[
            "import-2d",
            &svg_arg,
            "-o",
            &proj_arg,
            "--svg-dpi",
            &dpi_arg,
        ]);
        if !imp_out.success() {
            return Ok(Err(cli_error_text(&imp_out)));
        }

        let insp_out = run_cli(&["inspect", &svg_arg, "--svg-dpi", &dpi_arg]);
        if !insp_out.success() || !insp_out.stdout.contains("W3C SVG") {
            return Err(StepError::Assertion(format!(
                "`chipcutter inspect` failed on SVG (exit {}):\nstdout: {}\nstderr: {}",
                insp_out.exit_code, insp_out.stdout, insp_out.stderr
            )));
        }
        let dpi_tag = format!("{dpi:.0} DPI");
        if !insp_out.stdout.contains(&dpi_tag) {
            return Err(StepError::Assertion(format!(
                "`chipcutter inspect --svg-dpi {dpi}` output missing '{dpi_tag}':\n{}",
                insp_out.stdout
            )));
        }

        let proj = reload_project(&proj_path, "imported SVG project")?;
        let sketch_id = proj.sketches.first().map(|s| s.id.clone()).ok_or_else(|| {
            StepError::Assertion("`chipcutter import-2d` wrote 0 sketches for SVG".to_string())
        })?;

        // Read the SVG viewBox/width/height scaled by `25.4 / dpi` for canvas_size_mm consistency.
        let canvas_size_mm = extract_svg_canvas_mm(svg_bytes, dpi).unwrap_or_else(|| {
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
            StepError::Assertion("`chipcutter import-2d` wrote 0 sketches for SVG".to_string())
        })?;

        Ok(Ok(SvgImportReport {
            sketch,
            scale_description: dpi_tag,
            canvas_size_mm,
        }))
    }
}

fn extract_svg_canvas_mm(svg_bytes: &[u8], dpi: f64) -> Option<DVec2> {
    let text = std::str::from_utf8(svg_bytes).ok()?;
    let w = extract_xml_attr_f64(text, "width")?;
    let h = extract_xml_attr_f64(text, "height")?;
    let scale = MM_PER_INCH / dpi;
    Some(DVec2::new(w * scale, h * scale))
}

fn extract_xml_attr_f64(xml: &str, attr: &str) -> Option<f64> {
    let pat = format!("{attr}=\"");
    let start = xml.find(&pat)? + pat.len();
    let end = xml[start..].find('"')?;
    xml[start..start + end].trim().parse::<f64>().ok()
}
