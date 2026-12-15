//! Tool-library import, CAM toolpath generation, operation edits/suppression, setup resolution,
//! parametric/typography sketches, and shared keep-out MCP driver implementations.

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
use serde_json::{Value, json};

use crate::{
    driver::{
        DriverGenerateOutcome, DriverGenerateRequest, DriverParametricSketchSpec,
        TempWorkspacePool,
        mcp::{
            McpDriver, McpSession, error_payload_text,
            json_dto::{
                ClBundleMcpJson, SetupInspectMcpJson, hershey_mcp_name, synthetic_fusion_json_error,
            },
            require_project_model_bytes, setup_id_at,
        },
    },
    registry::StepError,
};

impl McpDriver {
    pub(super) fn import_fusion_tools_impl(
        &mut self,
        file_ext: &str,
        raw_bytes: &[u8],
        lib_name: &str,
    ) -> Result<Result<FusionImportReport, FusionImportError>, StepError> {
        let dir = self.alloc_workspace("bdd_mcp_fusion_import")?;
        let cfg_dir = dir.join("cfg");
        fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let in_path =
            TempWorkspacePool::write_file(&dir, &format!("fusion_lib.{file_ext}"), raw_bytes)?;

        let mut session = McpSession::start(None, Some(cfg_dir), true)?;
        let (is_err, payload) = session.call_tool(
            "tools_manage",
            json!({
                "action": "import_fusion",
                "fusion_path": in_path.display().to_string(),
                "name": lib_name,
            }),
        )?;
        if is_err {
            let msg = error_payload_text(&payload);
            let lower = msg.to_ascii_lowercase();
            if lower.contains("unsafe") || lower.contains("traversal") || lower.contains("..") {
                return Ok(Err(FusionImportError::UnsafeArchiveEntry {
                    entry_path: msg,
                }));
            }
            return Ok(Err(synthetic_fusion_json_error()));
        }

        let library: ToolLibrary =
            serde_json::from_value(payload["library"].clone()).map_err(|e| {
                StepError::Assertion(format!(
                    "parse MCP import_fusion library: {e}\npayload: {payload}"
                ))
            })?;
        let warnings: Vec<String> = payload["warnings"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let imported_tool_count = library.tools.len();
        let imported_preset_count: usize = library.tools.iter().map(|t| t.presets.len()).sum();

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
        let (dir, _proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_generate",
            req.project,
            req.model_bytes,
            req.extra_model_files,
        )?;
        let cl_path = dir.join("generated_cl.json");

        let mut args = json!({
            "emit_cl_path": cl_path.display().to_string(),
        });
        if let Some(obj) = args.as_object_mut() {
            if let Some(sf) = req.setup_filter {
                obj.insert("setup".to_string(), json!(sf));
            }
            if let Some(of) = req.op_filter {
                obj.insert("op".to_string(), json!(of));
            }
        }
        let payload = session.call_tool_ok("generate", args)?;

        let mut generated = Vec::new();
        if cl_path.exists() {
            let cl_raw = fs::read_to_string(&cl_path).map_err(|e| {
                StepError::Assertion(format!(
                    "read MCP emitted CL bundle '{}': {e}",
                    cl_path.display()
                ))
            })?;
            let bundle: ClBundleMcpJson = serde_json::from_str(&cl_raw).map_err(|e| {
                StepError::Assertion(format!("parse MCP emitted CL bundle JSON: {e}"))
            })?;

            for setup in &mut req.project.setups {
                let setup_id = setup.id.clone();
                let setup_name = setup.name.clone();
                for op in &mut setup.operations {
                    let op_id = op.id.clone();
                    let op_name = op.name.clone();
                    let found = bundle
                        .operations
                        .get(&format!("{setup_id}/{op_id}"))
                        .or_else(|| bundle.operations.get(&op_id));
                    if let Some(cl_op) = found {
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

        let errors: Vec<(String, String)> = payload["errors"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        if let Some(pair) = item.as_array()
                            && pair.len() == 2
                        {
                            Some((pair[0].as_str()?.to_string(), pair[1].as_str()?.to_string()))
                        } else {
                            None
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();

        Ok(DriverGenerateOutcome { generated, errors })
    }

    pub(super) fn suppress_operation_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_id: &str,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(), StepError> {
        let setup_id = setup_id_at(project, setup_idx)?;
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_op_suppress", project, model_bytes, None)?;
        let _ = session.call_tool_ok(
            "op_manage",
            json!({ "action": "suppress", "setup": setup_id, "op": op_id }),
        )?;
        *project = session.read_project_manifest()?;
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
        let setup_id = setup_id_at(project, setup_idx)?;
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_op_edit", project, model_bytes, None)?;
        let payload = session.call_tool_ok(
            "op_edit",
            json!({
                "setup": setup_id,
                "op": op_id,
                "stepdown": stepdown_mm.to_string(),
            }),
        )?;
        let invalidated_op_ids: Vec<String> = payload["invalidated_op_ids"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let mut reloaded = session.read_project_manifest()?;
        if let Some(setup) = reloaded.setups.get_mut(setup_idx) {
            for op in &mut setup.operations {
                if invalidated_op_ids.iter().any(|id| id == &op.id) {
                    op.runtime_status = OperationStatus::Dirty;
                } else {
                    op.runtime_status = OperationStatus::Clean;
                }
            }
        }
        *project = reloaded;
        Ok(invalidated_op_ids)
    }

    pub(super) fn resolve_setup_impl(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<ResolvedSetup, StepError> {
        require_project_model_bytes(project, model_bytes, None, "resolve_setup")?;
        let setup_id = setup_id_at(project, setup_idx)?;
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_setup_inspect", project, model_bytes, None)?;
        let parsed: SetupInspectMcpJson =
            session.call_tool_typed("setup_inspect", json!({ "setup": setup_id }))?;
        let res = parsed.resolved.ok_or_else(|| {
            StepError::Assertion(format!(
                "MCP `setup_inspect` for '{setup_id}' omitted `resolved` block"
            ))
        })?;
        let v3 = |a: [f64; 3]| DVec3::new(a[0], a[1], a[2]);
        let stock_aabb = Aabb3::new(v3(res.stock_aabb_min_wcs), v3(res.stock_aabb_max_wcs));
        let model_aabb = Aabb3::new(v3(res.model_aabb_min_wcs), v3(res.model_aabb_max_wcs));
        let rotary = res.rotary_envelope.map(|r| ResolvedRotaryConfig {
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
            tailstock_tip_u_mm: r.tailstock_tip_u_mm,
            unwind_mode: r.unwind_mode,
        });
        let stock = if let Some(cyl) = res.stock_cylinder {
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

        let fixture_plate_wcs_shift_xy_mm = if let Some(ref datum) = res.probed_pin_datum
            && datum.wcs_anchored_to_pin
        {
            DVec2::new(stock_aabb.center().x, stock_aabb.center().y)
        } else {
            DVec2::ZERO
        };

        Ok(ResolvedSetup {
            frame: RigidFrame3 {
                origin_mm: v3(res.wcs_frame.origin_mm),
                x_axis: v3(res.wcs_frame.x_axis),
                y_axis: v3(res.wcs_frame.y_axis),
                z_axis: v3(res.wcs_frame.z_axis),
            },
            model_pose: RigidFrame3::IDENTITY,
            model_aabb_wcs: model_aabb,
            stock,
            rotary,
            clearance_z_wcs: res.clearance_z_wcs,
            retract_z_wcs: res.retract_z_wcs,
            fixture_plate_wcs_shift_xy_mm,
            probed_pin_datum: res.probed_pin_datum,
        })
    }

    pub(super) fn author_parametric_sketch_impl(
        &mut self,
        project: &mut ProjectDocument,
        spec: &DriverParametricSketchSpec,
    ) -> Result<(), StepError> {
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_param_sketch", project, None, None)?;
        let _ = session.call_tool_ok(
            "sketch_manage",
            json!({
                "action": "create",
                "id": spec.sketch_id,
                "name": spec.sketch_name,
                "setup": spec.setup_id,
            }),
        )?;

        let width_expr = format!("stock_x - {}", spec.margin_mm);
        let height_expr = format!("stock_y - {}", spec.margin_mm);
        let _ = session.call_tool_ok(
            "sketch_manage",
            json!({
                "action": "add_rect",
                "sketch": spec.sketch_id,
                "id": spec.rect_entity_id,
                "name": "Stock-Linked Perimeter",
                "sub_layer": "PERIMETER",
                "anchor": "center",
                "x": "stock_x / 2",
                "y": "stock_y / 2",
                "width": width_expr,
                "height": height_expr,
                "corner_radius": spec.corner_radius_mm,
            }),
        )?;

        let _ = session.call_tool_ok(
            "sketch_manage",
            json!({
                "action": "add_bolt_circle",
                "sketch": spec.sketch_id,
                "id": spec.pattern_entity_id,
                "name": "Bolt Circle",
                "sub_layer": "HOLES",
                "x": "stock_x / 2",
                "y": "stock_y / 2",
                "bcd": spec.bolt_circle_dia_mm,
                "hole_diameter": spec.hole_dia_mm,
                "count": spec.hole_count,
                "start_angle_deg": spec.start_angle_deg,
            }),
        )?;

        let mut reloaded = session.read_project_manifest()?;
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
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_sketch_constr", project, None, None)?;
        let _ = session.call_tool_ok(
            "sketch_manage",
            json!({
                "action": "set_construction",
                "sketch": sketch_id,
                "entity": entity_id,
                "is_construction": is_construction,
            }),
        )?;
        let mut reloaded = session.read_project_manifest()?;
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
        let setup_id = setup_id_at(project, setup_idx)?;
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_sketch_extract", project, model_bytes, None)?;
        let payload = session.call_tool_ok(
            "sketch_manage",
            json!({
                "action": "extract_features",
                "sketch": sketch_id,
                "setup": setup_id,
            }),
        )?;
        if payload["aligned"].as_bool() == Some(false)
            && payload["error_kind"].as_str() == Some("sketch_not_aligned_with_setup_z")
        {
            let cos_z = payload["cos_z"].as_f64().unwrap_or(0.0);
            return Ok(Err(CamError::SketchNotAlignedWithSetupZ {
                sketch_name: sketch_id.to_string(),
                cos_z,
            }));
        }
        Ok(Ok(()))
    }

    pub(super) fn add_typography_sketch_impl(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        spec: &SketchTextSpec,
    ) -> Result<Vec<ArcPolyline2D>, StepError> {
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_sketch_text", project, None, None)?;
        let font_arg = match &spec.font {
            SketchFontSource::BuiltinSansBold => "sans_bold".to_string(),
            SketchFontSource::Hershey { font } => hershey_mcp_name(*font).to_string(),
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
        let _ = session.call_tool_ok(
            "sketch_manage",
            json!({
                "action": "add_text",
                "sketch": sketch_id,
                "text": spec.content,
                "font": font_arg,
                "height": spec.cap_height.value_mm,
                "x": spec.x.value_mm,
                "y": spec.y.value_mm,
                "h_align": h_align,
                "v_align": v_align,
            }),
        )?;

        let mut reloaded = session.read_project_manifest()?;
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
        let setup_id = setup_id_at(project, setup_idx)?;
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_keepout_link", project, model_bytes, None)?;
        for op_id in op_ids {
            let _ = session.call_tool_ok(
                "keepout_manage",
                json!({
                    "action": "link",
                    "id": keepout_id,
                    "op": op_id,
                    "setup": setup_id,
                }),
            )?;
        }
        *project = session.read_project_manifest()?;
        Ok(())
    }
}
