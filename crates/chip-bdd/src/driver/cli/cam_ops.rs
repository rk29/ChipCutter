//! Tool-library import, CAM toolpath generation, operation edits/suppression, setup resolution,
//! parametric/typography sketches, and shared keep-out CLI actions.

use std::{fs, sync::Arc};

use chip_cad::CadDocument;
use chip_cam::{
    CamError, OperationStatus, ResolvedRotaryConfig, ResolvedSetup, ResolvedStockGeometry,
    RotaryAxisKind, StockAxis,
};
use chip_math::{Aabb3, ArcPolyline2D, DVec2, DVec3, RigidFrame3};
use chip_project::{ProjectDocument, compute_operation_input_hash};
use chip_sketch::{SketchFontSource, SketchTextSpec, TextHAlign, TextVAlign};
use chip_tools::{FusionImportError, FusionImportReport, ToolLibrary};

use crate::{
    driver::{
        DriverGenerateOutcome, DriverGenerateRequest, DriverParametricSketchSpec,
        TempWorkspacePool,
        cli::{
            CliDriver, cli_error_text,
            json_dto::{
                ClExportBundleCliJson, GenerateReportCliJson, OpEditCliJson, SetupInspectCliJson,
                SketchExtractMisalignedCliJson, hershey_cli_name, synthetic_json_error,
            },
            parse_cli_json, reload_project, require_project_model_bytes, run_cli, run_cli_json,
            run_cli_ok, setup_id_at,
        },
    },
    registry::StepError,
};

impl CliDriver {
    pub(super) fn import_fusion_tools_impl(
        &mut self,
        file_ext: &str,
        raw_bytes: &[u8],
        lib_name: &str,
    ) -> Result<Result<FusionImportReport, FusionImportError>, StepError> {
        let dir = self.alloc_workspace("bdd_cli_fusion_import")?;
        let in_path =
            TempWorkspacePool::write_file(&dir, &format!("fusion_lib.{file_ext}"), raw_bytes)?;
        let out_path = dir.join("imported.tools.toml");

        let in_arg = in_path.to_string_lossy();
        let out_arg = out_path.to_string_lossy();
        let out = run_cli(&[
            "tools",
            "import-fusion",
            &in_arg,
            "-o",
            &out_arg,
            "--name",
            lib_name,
        ]);
        if !out.success() {
            let msg = cli_error_text(&out);
            let lower = msg.to_ascii_lowercase();
            if lower.contains("unsafe") || lower.contains("traversal") || lower.contains("..") {
                return Ok(Err(FusionImportError::UnsafeArchiveEntry {
                    entry_path: msg,
                }));
            }
            return Ok(Err(synthetic_json_error()));
        }

        let library = ToolLibrary::load_from_path(&out_path)
            .map_err(|e| StepError::Execution(format!("load exported .tools.toml: {e}")))?;
        let imported_tool_count = library.tools.len();
        let imported_preset_count: usize = library.tools.iter().map(|t| t.presets.len()).sum();
        let warnings: Vec<String> = out
            .stdout
            .lines()
            .filter_map(|l| {
                l.trim()
                    .strip_prefix("[WARN]")
                    .map(|r| r.trim().to_string())
            })
            .collect();

        Ok(Ok(FusionImportReport {
            library,
            imported_tool_count,
            imported_preset_count,
            warnings,
        }))
    }

    pub(super) fn generate_project_impl(
        &mut self,
        req: DriverGenerateRequest<'_>,
    ) -> Result<DriverGenerateOutcome, StepError> {
        require_project_model_bytes(
            req.project,
            req.model_bytes,
            req.extra_model_files,
            "generate_project",
        )?;
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_cli_generate",
            req.project,
            req.model_bytes,
            req.extra_model_files,
        )?;
        let cl_path = dir.join("generated_cl.json");
        let proj_arg = proj_path.to_string_lossy();
        let cl_arg = cl_path.to_string_lossy();

        let mut args = vec![
            "generate",
            proj_arg.as_ref(),
            "--emit-cl",
            cl_arg.as_ref(),
            "--json",
        ];
        if let Some(sf) = req.setup_filter {
            args.push("--setup");
            args.push(sf);
        }
        if let Some(of) = req.op_filter {
            args.push("--op");
            args.push(of);
        }

        let out = run_cli(&args);
        let parsed: GenerateReportCliJson = parse_cli_json(&out, "generate --json")?;
        if out.success() != parsed.passed {
            return Err(StepError::Assertion(format!(
                "`chipcutter generate --json` exit_code={} disagrees with passed={}",
                out.exit_code, parsed.passed
            )));
        }

        let mut generated = Vec::new();
        if cl_path.exists() {
            let cl_raw = fs::read_to_string(&cl_path).map_err(|e| {
                StepError::Assertion(format!(
                    "read emitted CL bundle '{}': {e}",
                    cl_path.display()
                ))
            })?;
            let bundle: ClExportBundleCliJson = serde_json::from_str(&cl_raw)
                .map_err(|e| StepError::Assertion(format!("parse emitted CL bundle JSON: {e}")))?;

            for setup in &mut req.project.setups {
                let setup_name = setup.name.clone();
                for op in &mut setup.operations {
                    let op_id = op.id.clone();
                    let op_name = op.name.clone();
                    if let Some(cl_op) = bundle.operations.get(&op_id) {
                        let tp_arc = Arc::new(cl_op.toolpath.clone());
                        op.runtime_status = OperationStatus::Clean;
                        generated.push((
                            format!("Setup '{setup_name}' -> Op '{op_name}'"),
                            op_id,
                            tp_arc,
                        ));
                    }
                }
            }

            // Insert generated toolpaths into `req.cache` keyed by current input hash.
            for (s_idx, setup) in req.project.setups.iter().enumerate() {
                for (o_idx, op) in setup.operations.iter().enumerate() {
                    if let Some((_, _, tp_arc)) = generated.iter().find(|(_, id, _)| id == &op.id)
                        && let Some(hash) = compute_operation_input_hash(
                            req.project,
                            s_idx,
                            o_idx,
                            req.cad_revision,
                        )
                        && req.cache.get(&op.id, hash).is_none()
                    {
                        req.cache.insert(op.id.clone(), hash, Arc::clone(tp_arc));
                    }
                }
            }
        }

        let errors: Vec<(String, String)> = parsed
            .errors
            .into_iter()
            .map(|e| (e.scope, e.message))
            .collect();

        Ok(DriverGenerateOutcome { generated, errors })
    }

    pub(super) fn suppress_operation_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_id: &str,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(), StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_op_suppress", project, model_bytes)?;
        let setup_id = setup_id_at(project, setup_idx)?;
        let proj_arg = proj_path.to_string_lossy();

        run_cli_ok(
            &[
                "op", "suppress", &proj_arg, "--setup", &setup_id, "--op", op_id, "--json",
            ],
            "op suppress",
        )?;
        *project = reload_project(&proj_path, "after op suppress")?;
        Ok(())
    }

    pub(super) fn edit_operation_stepdown_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_id: &str,
        stepdown_mm: f64,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<Vec<String>, StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_op_edit", project, model_bytes)?;
        let setup_id = setup_id_at(project, setup_idx)?;
        let proj_arg = proj_path.to_string_lossy();
        let stepdown_arg = stepdown_mm.to_string();

        let parsed: OpEditCliJson = run_cli_json(
            &[
                "op",
                "edit",
                &proj_arg,
                "--setup",
                &setup_id,
                "--op",
                op_id,
                "--stepdown",
                &stepdown_arg,
                "--json",
            ],
            "op edit --json",
        )?;
        let mut reloaded = reload_project(&proj_path, "after op edit")?;
        if let Some(setup) = reloaded.setups.get_mut(setup_idx) {
            for op in &mut setup.operations {
                if parsed.invalidated_op_ids.iter().any(|id| id == &op.id) {
                    op.runtime_status = OperationStatus::Dirty;
                } else {
                    op.runtime_status = OperationStatus::Clean;
                }
            }
        }
        *project = reloaded;
        Ok(parsed.invalidated_op_ids)
    }

    pub(super) fn resolve_setup_impl(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<ResolvedSetup, StepError> {
        require_project_model_bytes(project, model_bytes, None, "resolve_setup")?;
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_setup_inspect", project, model_bytes)?;
        let setup_id = setup_id_at(project, setup_idx)?;
        let proj_arg = proj_path.to_string_lossy();

        let parsed: SetupInspectCliJson = run_cli_json(
            &[
                "setup", "inspect", &proj_arg, "--setup", &setup_id, "--json",
            ],
            "setup inspect --json",
        )?;
        let v3 = |a: [f64; 3]| DVec3::new(a[0], a[1], a[2]);
        let stock_aabb = Aabb3::new(v3(parsed.stock_aabb_wcs.min), v3(parsed.stock_aabb_wcs.max));
        let model_aabb = Aabb3::new(v3(parsed.model_aabb_wcs.min), v3(parsed.model_aabb_wcs.max));
        let rotary = parsed.rotary_envelope.map(|r| ResolvedRotaryConfig {
            mode: r.mode,
            axis: r.axis,
            direction: r.direction,
            axis_letter: r.axis_letter,
            center_wcs: v3(r.center_wcs),
            stock_u_min: r.stock_u_min_mm,
            stock_u_max: r.stock_u_max_mm,
            stock_outer_radius_mm: r.stock_outer_radius_mm,
            clearance_radius_mm: r.clearance_radius_mm,
            chuck_end_positive: r.chuck_end_positive,
            chuck_u_min: r.chuck_u_min_mm,
            chuck_u_max: r.chuck_u_max_mm,
            chuck_radius_mm: r.chuck_radius_mm,
            tailstock_tip_u_mm: None,
            unwind_mode: r.unwind_mode,
        });
        let stock = if let Some(cyl) = parsed.stock_cylinder {
            ResolvedStockGeometry::Cylinder {
                axis: cyl.axis,
                center_wcs: v3(cyl.center_wcs),
                axis_dir_wcs: cyl.axis.unit_vec(),
                radius_mm: cyl.radius_mm,
                min_axial_mm: cyl.min_axial_mm,
                max_axial_mm: cyl.max_axial_mm,
                aabb_wcs: stock_aabb,
            }
        } else if let Some(ref rot) = rotary {
            let axis = match rot.axis {
                RotaryAxisKind::XAxis => StockAxis::X,
                RotaryAxisKind::YAxis => StockAxis::Y,
                RotaryAxisKind::ZAxis => StockAxis::Z,
            };
            ResolvedStockGeometry::Cylinder {
                axis,
                center_wcs: stock_aabb.center(),
                axis_dir_wcs: axis.unit_vec(),
                radius_mm: rot.stock_outer_radius_mm,
                min_axial_mm: rot.stock_u_min,
                max_axial_mm: rot.stock_u_max,
                aabb_wcs: stock_aabb,
            }
        } else {
            ResolvedStockGeometry::axis_aligned_box(stock_aabb)
        };

        let fixture_plate_wcs_shift_xy_mm = if let Some(ref datum) = parsed.probed_pin_datum
            && datum.wcs_anchored_to_pin
        {
            DVec2::new(stock_aabb.center().x, stock_aabb.center().y)
        } else {
            DVec2::ZERO
        };

        Ok(ResolvedSetup {
            frame: RigidFrame3 {
                origin_mm: v3(parsed.wcs_frame.origin_world_mm),
                x_axis: v3(parsed.wcs_frame.x_axis),
                y_axis: v3(parsed.wcs_frame.y_axis),
                z_axis: v3(parsed.wcs_frame.z_axis),
            },
            model_pose: RigidFrame3::IDENTITY,
            model_aabb_wcs: model_aabb,
            stock,
            rotary,
            clearance_z_wcs: parsed.clearance_z_wcs,
            retract_z_wcs: parsed.retract_z_wcs,
            fixture_plate_wcs_shift_xy_mm,
            probed_pin_datum: parsed.probed_pin_datum,
        })
    }

    pub(super) fn author_parametric_sketch_impl(
        &mut self,
        project: &mut ProjectDocument,
        spec: &DriverParametricSketchSpec,
    ) -> Result<(), StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_param_sketch", project, None)?;
        let p_arg = proj_path.to_string_lossy();

        run_cli_ok(
            &[
                "sketch",
                "create",
                &p_arg,
                "--name",
                &spec.sketch_name,
                "--id",
                &spec.sketch_id,
                "--setup",
                &spec.setup_id,
                "--json",
            ],
            "sketch create",
        )?;

        let width_expr = format!("stock_x - {}", spec.margin_mm);
        let height_expr = format!("stock_y - {}", spec.margin_mm);
        let corner_r = spec.corner_radius_mm.to_string();
        run_cli_ok(
            &[
                "sketch",
                "add-rect",
                &p_arg,
                "--sketch",
                &spec.sketch_id,
                "--id",
                &spec.rect_entity_id,
                "--name",
                "Stock-Linked Perimeter",
                "--sub-layer",
                "PERIMETER",
                "--anchor",
                "center",
                "--x",
                "stock_x / 2",
                "--y",
                "stock_y / 2",
                "--width",
                &width_expr,
                "--height",
                &height_expr,
                "--corner-radius",
                &corner_r,
                "--json",
            ],
            "sketch add-rect",
        )?;

        let bcd_arg = spec.bolt_circle_dia_mm.to_string();
        let hole_dia = spec.hole_dia_mm.to_string();
        let hole_cnt = spec.hole_count.to_string();
        let start_ang = spec.start_angle_deg.to_string();
        run_cli_ok(
            &[
                "sketch",
                "add-bolt-circle",
                &p_arg,
                "--sketch",
                &spec.sketch_id,
                "--id",
                &spec.pattern_entity_id,
                "--name",
                "Bolt Circle",
                "--sub-layer",
                "HOLES",
                "--x",
                "stock_x / 2",
                "--y",
                "stock_y / 2",
                "--bcd",
                &bcd_arg,
                "--hole-diameter",
                &hole_dia,
                "--count",
                &hole_cnt,
                "--start-angle",
                &start_ang,
                "--json",
            ],
            "sketch add-bolt-circle",
        )?;

        let mut reloaded = reload_project(&proj_path, "parametric sketch project")?;
        for sk in &mut reloaded.sketches {
            sk.rebuild_regions(None);
        }
        *project = reloaded;
        Ok(())
    }

    pub(super) fn set_sketch_entity_construction_impl(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entity_id: &str,
        is_construction: bool,
    ) -> Result<(), StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_sketch_constr", project, None)?;
        let proj_arg = proj_path.to_string_lossy();
        let val_arg = if is_construction { "true" } else { "false" };

        run_cli_ok(
            &[
                "sketch",
                "set-construction",
                &proj_arg,
                "--sketch",
                sketch_id,
                "--entity",
                entity_id,
                "--value",
                val_arg,
                "--json",
            ],
            "sketch set-construction",
        )?;

        let mut reloaded = reload_project(&proj_path, "construction sketch project")?;
        for sk in &mut reloaded.sketches {
            sk.rebuild_regions(None);
        }
        *project = reloaded;
        Ok(())
    }

    pub(super) fn extract_sketch_features_impl(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        sketch_id: &str,
        _region_id: &str,
    ) -> Result<Result<(), CamError>, StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_sketch_extract", project, model_bytes)?;
        let setup_id = setup_id_at(project, setup_idx)?;
        let proj_arg = proj_path.to_string_lossy();

        let out = run_cli(&[
            "sketch",
            "extract-features",
            &proj_arg,
            "--sketch",
            sketch_id,
            "--setup",
            &setup_id,
            "--json",
        ]);
        if out.success() {
            return Ok(Ok(()));
        }
        if let Ok(mis) = serde_json::from_str::<SketchExtractMisalignedCliJson>(&out.stdout)
            && !mis.aligned
            && mis.error_kind == "sketch_not_aligned_with_setup_z"
        {
            return Ok(Err(CamError::SketchNotAlignedWithSetupZ {
                sketch_name: sketch_id.to_string(),
                cos_z: mis.cos_z,
            }));
        }
        Err(StepError::Execution(format!(
            "`sketch extract-features` failed unexpectedly (exit {}):\nstdout: {}\nstderr: {}",
            out.exit_code, out.stdout, out.stderr
        )))
    }

    pub(super) fn add_typography_sketch_impl(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        spec: &SketchTextSpec,
    ) -> Result<Vec<ArcPolyline2D>, StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_sketch_text", project, None)?;
        let proj_arg = proj_path.to_string_lossy();
        let font_arg = match &spec.font {
            SketchFontSource::BuiltinSansBold => "outline".to_string(),
            SketchFontSource::Hershey { font } => hershey_cli_name(*font).to_string(),
            SketchFontSource::CustomFile { path, .. } => format!("@{path}"),
        };
        let h_align = match spec.h_align {
            TextHAlign::Left => "left",
            TextHAlign::Center => "center",
            TextHAlign::Right => "right",
        };
        let v_align = match spec.v_align {
            TextVAlign::Baseline => "baseline",
            TextVAlign::Middle => "middle",
            TextVAlign::Top => "top",
        };
        let height_arg = spec.cap_height.value_mm.to_string();
        let x_arg = spec.x.value_mm.to_string();
        let y_arg = spec.y.value_mm.to_string();

        run_cli_ok(
            &[
                "sketch",
                "add-text",
                &proj_arg,
                "--sketch",
                sketch_id,
                "--text",
                &spec.content,
                "--font",
                &font_arg,
                "--height",
                &height_arg,
                "--x",
                &x_arg,
                "--y",
                &y_arg,
                "--h-align",
                h_align,
                "--v-align",
                v_align,
                "--json",
            ],
            "sketch add-text",
        )?;

        let mut reloaded = reload_project(&proj_path, "typography project")?;
        let mut strokes = Vec::new();
        for sk in &mut reloaded.sketches {
            sk.rebuild_regions(None);
            if sk.id == sketch_id
                && let Some(last) = sk.entities.last()
                && let chip_sketch::SketchEntity::Text(ts) = &last.entity
            {
                strokes = ts.evaluate_polylines(None);
            }
        }
        *project = reloaded;
        Ok(strokes)
    }

    pub(super) fn link_shared_keepout_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        keepout_id: &str,
        op_ids: &[String],
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(), StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_keepout_link", project, model_bytes)?;
        let setup_id = setup_id_at(project, setup_idx)?;
        let proj_arg = proj_path.to_string_lossy();

        for op_id in op_ids {
            run_cli_ok(
                &[
                    "keepout", "link", &proj_arg, "--id", keepout_id, "--op", op_id, "--setup",
                    &setup_id, "--json",
                ],
                &format!("keepout link ({op_id})"),
            )?;
        }
        *project = reload_project(&proj_path, "after keepout link")?;
        Ok(())
    }
}
