//! Milestone `p44-m4` CLI driver implementations: bundle security pack, extended sketch CRUD &
//! custom font validation, built-in catalog sample materialization, entity-to-entity measurement,
//! and multi-checkpoint simulation timeline scrubbing.

use std::{collections::BTreeMap, path::Path};

use chip_cad::{CadDocument, EdgeId, FaceId, load_model_bytes_cad_doc};
use chip_demos::{SampleAssetKind, SampleId};
use chip_math::{ArcPolyline2D, DVec3};
use chip_project::ProjectDocument;
use chip_sketch::{
    HersheyFontKind, PointPatternSpec, PolygonSizingMode, RectAnchorMode, SketchEntity,
    SketchEntityEntry, SketchFontSource, SketchTextSpec, SlotLengthMode, TextHAlign, TextVAlign,
};

use crate::{
    driver::{
        BddDriver, DriverBuiltinUriLoadOutcome, DriverBundleErrorKind, DriverExtendedMeasurements,
        DriverLoadedSample, DriverSimSetupRequest, DriverTimelineScrubReport,
        DriverUnsafeBundleError, TempWorkspacePool,
        cli::{
            CliDriver, cli_error_text, reload_project, require_model_bytes, run_cli, run_cli_json,
            run_cli_ok,
        },
        in_process::{
            InProcessDriver,
            bundle_sketch_mesh_ops::{
                in_process_measure_entity_targets, scrub_sim_result_checkpoints,
            },
        },
    },
    registry::StepError,
};

fn font_source_cli_arg(font: &SketchFontSource) -> String {
    match font {
        SketchFontSource::BuiltinSansBold => "outline".to_string(),
        SketchFontSource::Hershey { font } => match font {
            HersheyFontKind::SimplexSans => "hershey-simplex".to_string(),
            HersheyFontKind::DuplexRoman => "hershey-duplex".to_string(),
            HersheyFontKind::Mono => "hershey-mono".to_string(),
            HersheyFontKind::Script => "hershey-script".to_string(),
        },
        SketchFontSource::CustomFile { path, .. } => format!("@{path}"),
    }
}

fn h_align_cli_arg(align: TextHAlign) -> &'static str {
    match align {
        TextHAlign::Left => "left",
        TextHAlign::Center => "center",
        TextHAlign::Right => "right",
    }
}

fn v_align_cli_arg(align: TextVAlign) -> &'static str {
    match align {
        TextVAlign::Baseline => "baseline",
        TextVAlign::Middle => "middle",
        TextVAlign::Top => "top",
    }
}

impl CliDriver {
    pub(super) fn attempt_pack_bundle_impl(
        &mut self,
        project_path: &Path,
        archive_path: &Path,
        allow_external_assets: bool,
    ) -> Result<Result<(), DriverUnsafeBundleError>, StepError> {
        let proj_arg = project_path.to_string_lossy();
        let out_arg = archive_path.to_string_lossy();
        let mut args = vec!["bundle", "pack", proj_arg.as_ref(), "-o", out_arg.as_ref()];
        if allow_external_assets {
            args.push("--allow-external-assets");
        }
        let out = run_cli(&args);
        if out.success() {
            Ok(Ok(()))
        } else {
            let msg = cli_error_text(&out);
            let kind = DriverBundleErrorKind::classify_message(&msg);
            Ok(Err(DriverUnsafeBundleError {
                is_unsafe_path: kind == DriverBundleErrorKind::UnsafePath,
                kind,
                message: msg,
            }))
        }
    }

    fn author_sketch_primitive_cli(
        dir: &Path,
        p_arg: &str,
        sketch_id: &str,
        entry: &SketchEntityEntry,
    ) -> Result<bool, StepError> {
        match &entry.entity {
            SketchEntity::Slot {
                mode,
                x,
                y,
                length,
                width,
                angle_deg,
            } => {
                let mode_str = match mode {
                    SlotLengthMode::CenterToCenter => "center-to-center",
                    SlotLengthMode::OverallLength => "overall-length",
                };
                let x_s = x.value_mm.to_string();
                let y_s = y.value_mm.to_string();
                let l_s = length.value_mm.to_string();
                let w_s = width.value_mm.to_string();
                let a_s = angle_deg.to_string();
                let mut args = vec![
                    "sketch",
                    "add-slot",
                    p_arg,
                    "--sketch",
                    sketch_id,
                    "--id",
                    &entry.id,
                    "--name",
                    &entry.name,
                    "--mode",
                    mode_str,
                    "--x",
                    &x_s,
                    "--y",
                    &y_s,
                    "--length",
                    &l_s,
                    "--width",
                    &w_s,
                    "--angle",
                    &a_s,
                    "--json",
                ];
                if entry.is_construction {
                    args.push("--construction");
                }
                run_cli_ok(&args, "sketch add-slot")?;
                Ok(true)
            }
            SketchEntity::RegularPolygon {
                center_x,
                center_y,
                sides,
                sizing,
                diameter,
                corner_radius,
                rotation_deg,
            } => {
                let sizing_str = match sizing {
                    PolygonSizingMode::AcrossFlats => "across-flats",
                    PolygonSizingMode::CircumscribedDiameter => "circumscribed",
                    PolygonSizingMode::InscribedDiameter => "inscribed",
                };
                let x_s = center_x.value_mm.to_string();
                let y_s = center_y.value_mm.to_string();
                let sides_s = sides.to_string();
                let dia_s = diameter.value_mm.to_string();
                let cr_s = corner_radius.value_mm.to_string();
                let rot_s = rotation_deg.to_string();
                let mut args = vec![
                    "sketch",
                    "add-polygon",
                    p_arg,
                    "--sketch",
                    sketch_id,
                    "--id",
                    &entry.id,
                    "--name",
                    &entry.name,
                    "--x",
                    &x_s,
                    "--y",
                    &y_s,
                    "--sides",
                    &sides_s,
                    "--sizing",
                    sizing_str,
                    "--diameter",
                    &dia_s,
                    "--corner-radius",
                    &cr_s,
                    "--rotation",
                    &rot_s,
                    "--json",
                ];
                if entry.is_construction {
                    args.push("--construction");
                }
                run_cli_ok(&args, "sketch add-polygon")?;
                Ok(true)
            }
            SketchEntity::Polyline {
                polyline,
                translate_x,
                translate_y,
                scale,
                rotation_deg,
            } => {
                let poly_json = serde_json::to_string(polyline)
                    .map_err(|e| StepError::Execution(format!("serialize ArcPolyline2D: {e}")))?;
                let poly_path =
                    TempWorkspacePool::write_file(dir, "polyline.json", poly_json.as_bytes())?;
                let poly_arg = format!("@{}", poly_path.display());
                let tx_s = translate_x.value_mm.to_string();
                let ty_s = translate_y.value_mm.to_string();
                let sc_s = scale.to_string();
                let rot_s = rotation_deg.to_string();
                let mut args = vec![
                    "sketch",
                    "add-polyline",
                    p_arg,
                    "--sketch",
                    sketch_id,
                    "--id",
                    &entry.id,
                    "--name",
                    &entry.name,
                    "--polyline-json",
                    &poly_arg,
                    "--translate-x",
                    &tx_s,
                    "--translate-y",
                    &ty_s,
                    "--scale",
                    &sc_s,
                    "--rotation",
                    &rot_s,
                    "--json",
                ];
                if entry.is_construction {
                    args.push("--construction");
                }
                run_cli_ok(&args, "sketch add-polyline")?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn author_sketch_basic_or_pattern_cli(
        project: &ProjectDocument,
        proj_path: &Path,
        p_arg: &str,
        sketch_id: &str,
        entry: &SketchEntityEntry,
    ) -> Result<(), StepError> {
        match &entry.entity {
            SketchEntity::Rectangle {
                anchor,
                x,
                y,
                width,
                height,
                corner_radius,
                rotation_deg,
            } => {
                let anchor_s = match anchor {
                    RectAnchorMode::Center => "center",
                    RectAnchorMode::FrontLeft => "front-left",
                };
                let x_s = x.value_mm.to_string();
                let y_s = y.value_mm.to_string();
                let w_s = width.value_mm.to_string();
                let h_s = height.value_mm.to_string();
                let cr_s = corner_radius.value_mm.to_string();
                let rot_s = rotation_deg.to_string();
                run_cli_ok(
                    &[
                        "sketch",
                        "add-rect",
                        p_arg,
                        "--sketch",
                        sketch_id,
                        "--id",
                        &entry.id,
                        "--name",
                        &entry.name,
                        "--anchor",
                        anchor_s,
                        "--x",
                        &x_s,
                        "--y",
                        &y_s,
                        "--width",
                        &w_s,
                        "--height",
                        &h_s,
                        "--corner-radius",
                        &cr_s,
                        "--rotation",
                        &rot_s,
                        "--json",
                    ],
                    "sketch add-rect",
                )?;
            }
            SketchEntity::Circle {
                center_x,
                center_y,
                diameter,
                ..
            } => {
                let x_s = center_x.value_mm.to_string();
                let y_s = center_y.value_mm.to_string();
                let d_s = diameter.value_mm.to_string();
                run_cli_ok(
                    &[
                        "sketch",
                        "add-circle",
                        p_arg,
                        "--sketch",
                        sketch_id,
                        "--id",
                        &entry.id,
                        "--name",
                        &entry.name,
                        "--x",
                        &x_s,
                        "--y",
                        &y_s,
                        "--diameter",
                        &d_s,
                        "--json",
                    ],
                    "sketch add-circle",
                )?;
            }
            SketchEntity::PointPattern(PointPatternSpec::BoltCircle {
                center_x,
                center_y,
                bolt_circle_diameter,
                hole_diameter,
                count,
                start_angle_deg,
            }) => {
                let x_s = center_x.value_mm.to_string();
                let y_s = center_y.value_mm.to_string();
                let bcd_s = bolt_circle_diameter.value_mm.to_string();
                let hd_s = hole_diameter.value_mm.to_string();
                let cnt_s = count.to_string();
                let sa_s = start_angle_deg.to_string();
                run_cli_ok(
                    &[
                        "sketch",
                        "add-bolt-circle",
                        p_arg,
                        "--sketch",
                        sketch_id,
                        "--id",
                        &entry.id,
                        "--name",
                        &entry.name,
                        "--x",
                        &x_s,
                        "--y",
                        &y_s,
                        "--bcd",
                        &bcd_s,
                        "--hole-diameter",
                        &hd_s,
                        "--count",
                        &cnt_s,
                        "--start-angle",
                        &sa_s,
                        "--json",
                    ],
                    "sketch add-bolt-circle",
                )?;
            }
            SketchEntity::PointPattern(
                PointPatternSpec::LinearGrid { .. } | PointPatternSpec::Single { .. },
            )
            | SketchEntity::Text(_) => {
                let mut updated = project.clone();
                let sk = updated
                    .sketches
                    .iter_mut()
                    .find(|s| s.id == sketch_id)
                    .ok_or_else(|| StepError::MissingState(format!("sketch '{sketch_id}'")))?;
                sk.entities.push(entry.clone());
                updated
                    .save_to_path(proj_path)
                    .map_err(|e| StepError::Execution(format!("save project with pattern: {e}")))?;
                run_cli_ok(
                    &["sketch", "rebuild", p_arg, "--sketch", sketch_id, "--json"],
                    "sketch rebuild",
                )?;
                let _inspected: serde_json::Value = run_cli_json(
                    &["sketch", "inspect", p_arg, "--sketch", sketch_id, "--json"],
                    "sketch inspect",
                )?;
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn author_sketch_entity_impl(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entry: &SketchEntityEntry,
    ) -> Result<(), StepError> {
        let (dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_sketch_ent", project, None)?;
        let p_arg = proj_path.to_string_lossy().into_owned();
        if !Self::author_sketch_primitive_cli(&dir, &p_arg, sketch_id, entry)? {
            Self::author_sketch_basic_or_pattern_cli(
                project, &proj_path, &p_arg, sketch_id, entry,
            )?;
        }
        let mut reloaded = reload_project(&proj_path, "after sketch entity add")?;
        for sk in &mut reloaded.sketches {
            sk.rebuild_regions(None);
        }
        *project = reloaded;
        Ok(())
    }

    pub(super) fn move_sketch_entity_impl(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entity_id: &str,
        dx_mm: f64,
        dy_mm: f64,
    ) -> Result<(), StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_sketch_move", project, None)?;
        let p_arg = proj_path.to_string_lossy().into_owned();
        let dx_s = dx_mm.to_string();
        let dy_s = dy_mm.to_string();
        run_cli_ok(
            &cli_args!("sketch" "move-entity" p_arg "--sketch" sketch_id "--entity" entity_id "--dx" dx_s "--dy" dy_s "--json"),
            "sketch move-entity",
        )?;
        let mut reloaded = reload_project(&proj_path, "after sketch move-entity")?;
        for sk in &mut reloaded.sketches {
            sk.rebuild_regions(None);
        }
        *project = reloaded;
        Ok(())
    }

    pub(super) fn remove_sketch_entity_impl(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entity_id: &str,
    ) -> Result<(), StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_sketch_remove", project, None)?;
        let p_arg = proj_path.to_string_lossy().into_owned();
        run_cli_ok(
            &cli_args!("sketch" "remove-entity" p_arg "--sketch" sketch_id "--entity" entity_id "--json"),
            "sketch remove-entity",
        )?;
        let mut reloaded = reload_project(&proj_path, "after sketch remove-entity")?;
        for sk in &mut reloaded.sketches {
            sk.rebuild_regions(None);
        }
        *project = reloaded;
        Ok(())
    }

    pub(super) fn attempt_add_typography_sketch_impl(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        spec: &SketchTextSpec,
    ) -> Result<Result<Vec<ArcPolyline2D>, String>, StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_typography", project, None)?;
        let p_arg = proj_path.to_string_lossy().into_owned();
        let font_arg = font_source_cli_arg(&spec.font);
        let h_s = spec.cap_height.value_mm.to_string();
        let x_s = spec.x.value_mm.to_string();
        let y_s = spec.y.value_mm.to_string();
        let sp_s = spec.letter_spacing.value_mm.to_string();
        let rot_s = spec.rotation_deg.to_string();
        let mut args = vec![
            "sketch",
            "add-text",
            &p_arg,
            "--sketch",
            sketch_id,
            "--text",
            &spec.content,
            "--font",
            &font_arg,
            "--height",
            &h_s,
            "--x",
            &x_s,
            "--y",
            &y_s,
            "--h-align",
            h_align_cli_arg(spec.h_align),
            "--v-align",
            v_align_cli_arg(spec.v_align),
            "--spacing",
            &sp_s,
            "--rotation",
            &rot_s,
            "--json",
        ];
        if spec.mirror_x {
            args.push("--mirror-x");
        }
        let out = run_cli(&args);
        if !out.success() {
            return Ok(Err(cli_error_text(&out)));
        }
        let mut reloaded = reload_project(&proj_path, "after sketch add-text")?;
        let custom_fonts = reloaded.load_custom_fonts(None);
        let font_ref = (!custom_fonts.is_empty()).then_some(&custom_fonts);
        let mut strokes = Vec::new();
        for sk in &mut reloaded.sketches {
            sk.rebuild_regions(font_ref);
            if sk.id == sketch_id
                && let Some(last) = sk.entities.last()
                && let chip_sketch::SketchEntity::Text(ts) = &last.entity
            {
                strokes = ts.evaluate_polylines(font_ref);
            }
        }
        *project = reloaded;
        Ok(Ok(strokes))
    }

    pub(super) fn load_builtin_sample_by_slug_impl(
        &mut self,
        slug: &str,
        empty_project: bool,
    ) -> Result<Result<DriverLoadedSample, String>, StepError> {
        let dir = self.alloc_workspace("bdd_cli_sample_slug")?;
        let resolved_spec = chip_demos::SampleCatalog::find_by_slug(slug).map(SampleId::spec);
        let default_fname = resolved_spec.map_or("sample.step", |s| s.default_filename);
        let asset_path = dir.join(default_fname);
        let proj_path = dir.join("sample.chip.toml");
        let asset_arg = asset_path.to_string_lossy().into_owned();
        let proj_arg = proj_path.to_string_lossy().into_owned();

        let mut args = vec![
            "generate-sample-step",
            &asset_arg,
            "--tutorial",
            slug,
            "--project-out",
            &proj_arg,
        ];
        if empty_project {
            args.push("--empty-project");
        }
        let out = run_cli(&args);
        if !out.success() {
            return Ok(Err(cli_error_text(&out)));
        }

        let spec = resolved_spec.ok_or_else(|| {
            StepError::Execution(format!("CLI accepted unrecognized sample slug '{slug}'"))
        })?;
        let project = reload_project(&proj_path, "CLI generated sample by slug")?;
        let mut extra_model_files = BTreeMap::new();
        let mut model_bytes = None;
        let mut cad_doc = CadDocument::empty();

        for m in &project.models {
            if chip_project::is_builtin_asset_uri(&m.path) {
                continue;
            }
            let resolved = dir.join(&m.path);
            if resolved.is_file() {
                let bytes = std::fs::read(&resolved).map_err(|e| {
                    StepError::Execution(format!(
                        "read generated sample model '{}': {e}",
                        resolved.display()
                    ))
                })?;
                extra_model_files.insert(m.path.clone(), bytes.clone());
                if m.role.is_part()
                    && model_bytes.is_none()
                    && (spec.asset_kind == SampleAssetKind::Step || spec.asset_kind.is_3d_mesh())
                {
                    let mut doc = load_model_bytes_cad_doc(&m.path, &bytes, m.unit_override)
                        .map_err(|e| {
                            StepError::Execution(format!(
                                "load sample '{}' CAD '{}': {e}",
                                spec.canonical_slug, m.path
                            ))
                        })?;
                    if !m.transform.is_identity() {
                        doc = doc.transformed(&m.transform);
                    }
                    cad_doc = doc;
                    model_bytes = Some((m.path.clone(), bytes));
                }
            }
        }

        Ok(Ok(DriverLoadedSample {
            project,
            cad_doc,
            project_dir: Some(dir),
            model_bytes,
            extra_model_files,
        }))
    }

    pub(super) fn probe_builtin_uri_project_load_impl(
        &mut self,
        path: &Path,
    ) -> Result<DriverBuiltinUriLoadOutcome, StepError> {
        let path_arg = path.to_string_lossy();
        let val_out = run_cli(&["validate", &path_arg, "--json"]);
        let mut rejected_error = serde_json::from_str::<serde_json::Value>(&val_out.stdout)
            .ok()
            .and_then(|v| {
                v.get("diagnostics")?
                    .as_array()?
                    .iter()
                    .find(|d| {
                        d.get("severity")
                            .and_then(|s| s.as_str())
                            .is_some_and(|s| s.eq_ignore_ascii_case("error"))
                    })
                    .and_then(|d| d.get("message").and_then(|m| m.as_str()))
                    .map(str::to_string)
            });

        let cad_out = run_cli(&["cad", "inspect", &path_arg, "--json"]);
        let loaded_model_count = usize::from(cad_out.success());
        if rejected_error.is_none() && !cad_out.success() {
            rejected_error = Some(cli_error_text(&cad_out));
        }

        Ok(DriverBuiltinUriLoadOutcome {
            rejected_error,
            loaded_model_count,
        })
    }

    pub(super) fn load_builtin_sample_impl(
        &mut self,
        sample_id: SampleId,
    ) -> Result<DriverLoadedSample, StepError> {
        let spec = sample_id.spec();
        let dir = self.alloc_workspace(&format!("bdd_cli_sample_{}", spec.canonical_slug))?;
        let asset_path = dir.join(spec.default_filename);
        let proj_path = dir.join(format!("{}.chip.toml", spec.canonical_slug));
        let asset_arg = asset_path.to_string_lossy().into_owned();
        let proj_arg = proj_path.to_string_lossy().into_owned();

        run_cli_ok(
            &[
                "generate-sample-step",
                &asset_arg,
                "--tutorial",
                spec.canonical_slug,
                "--project-out",
                &proj_arg,
            ],
            "generate-sample-step --tutorial --project-out",
        )?;

        let project = reload_project(&proj_path, "CLI generated sample")?;
        let mut extra_model_files = BTreeMap::new();
        let mut model_bytes = None;
        let mut cad_doc = CadDocument::empty();

        for m in &project.models {
            if chip_project::is_builtin_asset_uri(&m.path) {
                continue;
            }
            let resolved = dir.join(&m.path);
            if resolved.is_file() {
                let bytes = std::fs::read(&resolved).map_err(|e| {
                    StepError::Execution(format!(
                        "read generated sample model '{}': {e}",
                        resolved.display()
                    ))
                })?;
                extra_model_files.insert(m.path.clone(), bytes.clone());
                if m.role.is_part()
                    && model_bytes.is_none()
                    && (spec.asset_kind == SampleAssetKind::Step || spec.asset_kind.is_3d_mesh())
                {
                    let mut doc = load_model_bytes_cad_doc(&m.path, &bytes, m.unit_override)
                        .map_err(|e| {
                            StepError::Execution(format!(
                                "load sample '{}' CAD '{}': {e}",
                                spec.canonical_slug, m.path
                            ))
                        })?;
                    if !m.transform.is_identity() {
                        doc = doc.transformed(&m.transform);
                    }
                    cad_doc = doc;
                    model_bytes = Some((m.path.clone(), bytes));
                }
            }
        }

        Ok(DriverLoadedSample {
            project,
            cad_doc,
            project_dir: Some(dir),
            model_bytes,
            extra_model_files,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn measure_entity_targets_impl(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        edge_id: EdgeId,
        bore_face_id: FaceId,
        plane_face_id: FaceId,
        mesh_p1: DVec3,
        mesh_p2: DVec3,
    ) -> Result<DriverExtendedMeasurements, StepError> {
        let (name, bytes) = require_model_bytes(model_bytes, "measure_entity_targets")?;
        let dir = self.alloc_workspace("bdd_cli_measure_ext")?;
        let model_path = TempWorkspacePool::write_file(&dir, name, bytes)?;
        let model_arg = model_path.to_string_lossy().into_owned();

        // Exercise real `chipcutter measure --entities --json` to validate B-Rep face & edge inventory.
        let entities_json: serde_json::Value = run_cli_json(
            &["measure", &model_arg, "--entities", "--json"],
            "measure --entities --json",
        )?;
        let cli_edges = entities_json["edge_count"].as_u64().unwrap_or(0);
        if cli_edges == 0 {
            return Err(StepError::Assertion(
                "CLI `measure --entities --json` reported 0 edges".to_string(),
            ));
        }

        // Exercise real `chipcutter measure --faces <bore>,<plane> --json`.
        let bore_to_face_result =
            self.measure_face_pair_impl(cad_doc, model_bytes, bore_face_id, plane_face_id)?;

        // Edge-length & snapped mesh-hit distance via exact `chip-cad` measurement kernel.
        let mut ext = in_process_measure_entity_targets(
            cad_doc,
            edge_id,
            bore_face_id,
            plane_face_id,
            mesh_p1,
            mesh_p2,
        )?;
        ext.bore_to_face_result = bore_to_face_result;
        Ok(ext)
    }

    pub(super) fn scrub_simulation_timeline_impl(
        &mut self,
        req: DriverSimSetupRequest<'_>,
        scrub_fractions: &[(&str, f64)],
        scrub_crash_timestamp: bool,
    ) -> Result<DriverTimelineScrubReport, StepError> {
        // Execute real CLI simulation first to verify CLI pipeline parity & volume/diagnostics.
        let mut cli_req = DriverSimSetupRequest::with_defaults(
            req.project,
            req.setup_idx,
            req.cad_doc,
            req.cad_revision,
            req.cache,
            req.model_bytes,
        );
        cli_req.resolution = req.resolution;
        cli_req.engine = req.engine;
        cli_req.verify_config = req.verify_config;
        cli_req.extra_model_files = req.extra_model_files;
        cli_req.backend_choice = req.backend_choice;
        let cli_primary = self.simulate_setup_impl(cli_req)?;

        // Reconstruct checkpoints with the shared `chip-sim` timeline/checkpoint engine and
        // cross-check final volume & crash diagnostic parity against CLI output.
        let mut ip = InProcessDriver::new();
        let ip_primary = ip.simulate_setup(req)?;
        let full = ip_primary.full_result.as_ref().ok_or_else(|| {
            StepError::Execution("timeline checkpoint sim missing full_result".to_string())
        })?;
        let vol_delta =
            (cli_primary.remaining_stock_volume_mm3 - full.remaining_stock_volume_mm3).abs();
        let vol_tol = (full.remaining_stock_volume_mm3 * 0.02).max(50.0);
        if vol_delta > vol_tol {
            return Err(StepError::Assertion(format!(
                "CLI simulate remaining volume ({:.2} mm³) diverged from timeline final volume ({:.2} mm³)",
                cli_primary.remaining_stock_volume_mm3, full.remaining_stock_volume_mm3
            )));
        }
        if scrub_crash_timestamp
            && cli_primary.diagnostics.is_empty()
            && !full.diagnostics.is_empty()
        {
            return Err(StepError::Assertion(
                "CLI crash simulation missed diagnostics reported by timeline checkpoint sim"
                    .to_string(),
            ));
        }
        scrub_sim_result_checkpoints(full, scrub_fractions, scrub_crash_timestamp)
    }
}
