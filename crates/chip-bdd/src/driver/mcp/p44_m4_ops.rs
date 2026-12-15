//! Milestone `p44-m4` MCP driver implementations: bundle security pack, extended sketch CRUD &
//! custom font validation, built-in catalog sample materialization, entity-to-entity measurement,
//! and multi-checkpoint simulation timeline scrubbing.

use std::{collections::BTreeMap, path::Path};

use chip_cad::{CadDocument, EdgeId, FaceId, load_model_bytes_cad_doc};
use chip_demos::{SampleAssetKind, SampleId};
use chip_math::{ArcPolyline2D, DVec3};
use chip_project::ProjectDocument;
use chip_sketch::{
    HersheyFontKind, PointPatternSpec, RectAnchorMode, SketchEntity, SketchEntityEntry,
    SketchFontSource, SketchTextSpec, TextHAlign, TextVAlign,
};
use serde_json::json;

use crate::{
    driver::{
        BddDriver, DriverBundleErrorKind, DriverExtendedMeasurements, DriverLoadedSample,
        DriverSimSetupRequest, DriverTimelineScrubReport, DriverUnsafeBundleError,
        TempWorkspacePool,
        in_process::{
            InProcessDriver,
            p44_m4_ops::{in_process_measure_entity_targets, scrub_sim_result_checkpoints},
        },
        mcp::{McpDriver, McpSession, error_payload_text, require_model_bytes},
    },
    registry::StepError,
};

fn font_source_mcp_arg(font: &SketchFontSource) -> String {
    match font {
        SketchFontSource::BuiltinSansBold => "sans_bold".to_string(),
        SketchFontSource::Hershey { font } => match font {
            HersheyFontKind::SimplexSans => "hershey_simplex".to_string(),
            HersheyFontKind::DuplexRoman => "hershey_duplex".to_string(),
            HersheyFontKind::Mono => "hershey_mono".to_string(),
            HersheyFontKind::Script => "hershey_script".to_string(),
        },
        SketchFontSource::CustomFile { path, .. } => format!("@{path}"),
    }
}

fn h_align_mcp_arg(align: TextHAlign) -> &'static str {
    match align {
        TextHAlign::Left => "left",
        TextHAlign::Center => "center",
        TextHAlign::Right => "right",
    }
}

fn v_align_mcp_arg(align: TextVAlign) -> &'static str {
    match align {
        TextVAlign::Baseline => "baseline",
        TextVAlign::Middle => "middle",
        TextVAlign::Top => "top",
    }
}

impl McpDriver {
    pub(super) fn attempt_pack_bundle_impl(
        &mut self,
        project_path: &Path,
        archive_path: &Path,
        allow_external_assets: bool,
    ) -> Result<Result<(), DriverUnsafeBundleError>, StepError> {
        let cfg_dir = self.alloc_config_dir("bdd_mcp_pack_bundle")?;
        let mut session = McpSession::start(None, Some(cfg_dir), true)?;
        let (is_err, payload) = session.call_tool(
            "bundle_manage",
            json!({
                "action": "pack",
                "source_path": project_path.display().to_string(),
                "output_path": archive_path.display().to_string(),
                "allow_external_assets": allow_external_assets,
            }),
        )?;
        if !is_err {
            Ok(Ok(()))
        } else {
            let msg = error_payload_text(&payload);
            let kind = DriverBundleErrorKind::classify_message(&msg);
            Ok(Err(DriverUnsafeBundleError {
                is_unsafe_path: kind == DriverBundleErrorKind::UnsafePath,
                kind,
                message: msg,
            }))
        }
    }

    pub(super) fn author_sketch_entity_impl(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entry: &SketchEntityEntry,
    ) -> Result<(), StepError> {
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_sketch_ent", project, None, None)?;

        match &entry.entity {
            SketchEntity::Slot {
                x,
                y,
                length,
                width,
                ..
            } => {
                let _ = session.call_tool_ok(
                    "sketch_manage",
                    json!({
                        "action": "add_slot",
                        "sketch": sketch_id,
                        "id": entry.id,
                        "name": entry.name,
                        "x": x.value_mm,
                        "y": y.value_mm,
                        "length": length.value_mm,
                        "width": width.value_mm,
                    }),
                )?;
            }
            SketchEntity::RegularPolygon {
                center_x,
                center_y,
                sides,
                diameter,
                corner_radius,
                ..
            } => {
                let _ = session.call_tool_ok(
                    "sketch_manage",
                    json!({
                        "action": "add_polygon",
                        "sketch": sketch_id,
                        "id": entry.id,
                        "name": entry.name,
                        "x": center_x.value_mm,
                        "y": center_y.value_mm,
                        "sides": sides,
                        "diameter": diameter.value_mm,
                        "corner_radius": corner_radius.value_mm,
                    }),
                )?;
            }
            SketchEntity::Polyline { polyline, .. } => {
                let poly_val = serde_json::to_value(polyline)
                    .map_err(|e| StepError::Execution(format!("serialize ArcPolyline2D: {e}")))?;
                let _ = session.call_tool_ok(
                    "sketch_manage",
                    json!({
                        "action": "add_polyline",
                        "sketch": sketch_id,
                        "id": entry.id,
                        "name": entry.name,
                        "polyline": poly_val,
                    }),
                )?;
            }
            SketchEntity::PointPattern(PointPatternSpec::LinearGrid {
                origin_x,
                origin_y,
                count_x,
                count_y,
                spacing_x,
                spacing_y,
                angle_deg,
                hole_diameter,
            }) => {
                let _ = session.call_tool_ok(
                    "sketch_manage",
                    json!({
                        "action": "add_linear_grid",
                        "sketch": sketch_id,
                        "id": entry.id,
                        "name": entry.name,
                        "x": origin_x.value_mm,
                        "y": origin_y.value_mm,
                        "count_x": count_x,
                        "count_y": count_y,
                        "spacing_x": spacing_x.value_mm,
                        "spacing_y": spacing_y.value_mm,
                        "angle_deg": angle_deg,
                        "hole_diameter": hole_diameter.value_mm,
                    }),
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
                let _ = session.call_tool_ok(
                    "sketch_manage",
                    json!({
                        "action": "add_bolt_circle",
                        "sketch": sketch_id,
                        "id": entry.id,
                        "name": entry.name,
                        "x": center_x.value_mm,
                        "y": center_y.value_mm,
                        "bcd": bolt_circle_diameter.value_mm,
                        "hole_diameter": hole_diameter.value_mm,
                        "count": count,
                        "start_angle_deg": start_angle_deg,
                    }),
                )?;
            }
            SketchEntity::Rectangle {
                anchor,
                x,
                y,
                width,
                height,
                corner_radius,
                ..
            } => {
                let anchor_s = match anchor {
                    RectAnchorMode::Center => "center",
                    RectAnchorMode::FrontLeft => "front_left",
                };
                let _ = session.call_tool_ok(
                    "sketch_manage",
                    json!({
                        "action": "add_rect",
                        "sketch": sketch_id,
                        "id": entry.id,
                        "name": entry.name,
                        "anchor": anchor_s,
                        "x": x.value_mm,
                        "y": y.value_mm,
                        "width": width.value_mm,
                        "height": height.value_mm,
                        "corner_radius": corner_radius.value_mm,
                    }),
                )?;
            }
            SketchEntity::Circle {
                center_x,
                center_y,
                diameter,
                ..
            } => {
                let _ = session.call_tool_ok(
                    "sketch_manage",
                    json!({
                        "action": "add_circle",
                        "sketch": sketch_id,
                        "id": entry.id,
                        "name": entry.name,
                        "x": center_x.value_mm,
                        "y": center_y.value_mm,
                        "diameter": diameter.value_mm,
                    }),
                )?;
            }
            SketchEntity::PointPattern(PointPatternSpec::Single { .. }) | SketchEntity::Text(_) => {
                return Err(StepError::Execution(format!(
                    "unexpected entity variant in MCP author_sketch_entity: {:?}",
                    entry.entity
                )));
            }
        }

        let mut reloaded = session.read_project_manifest()?;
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
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_sketch_move", project, None, None)?;
        let _ = session.call_tool_ok(
            "sketch_manage",
            json!({
                "action": "move_entity",
                "sketch": sketch_id,
                "entity": entity_id,
                "dx": dx_mm,
                "dy": dy_mm,
            }),
        )?;
        let mut reloaded = session.read_project_manifest()?;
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
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_sketch_remove", project, None, None)?;
        let _ = session.call_tool_ok(
            "sketch_manage",
            json!({
                "action": "remove_entity",
                "sketch": sketch_id,
                "entity": entity_id,
            }),
        )?;
        let mut reloaded = session.read_project_manifest()?;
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
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_typography", project, None, None)?;
        let (is_err, payload) = session.call_tool(
            "sketch_manage",
            json!({
                "action": "add_text",
                "sketch": sketch_id,
                "text": spec.content,
                "font": font_source_mcp_arg(&spec.font),
                "height": spec.cap_height.value_mm,
                "x": spec.x.value_mm,
                "y": spec.y.value_mm,
                "h_align": h_align_mcp_arg(spec.h_align),
                "v_align": v_align_mcp_arg(spec.v_align),
                "rotation_deg": spec.rotation_deg,
                "letter_spacing": spec.letter_spacing.value_mm,
                "mirror_x": spec.mirror_x,
            }),
        )?;
        if is_err {
            return Ok(Err(error_payload_text(&payload)));
        }
        let mut reloaded = session.read_project_manifest()?;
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

    pub(super) fn load_builtin_sample_impl(
        &mut self,
        sample_id: SampleId,
    ) -> Result<DriverLoadedSample, StepError> {
        let spec = sample_id.spec();
        let cfg_dir = self.alloc_config_dir(&format!("bdd_mcp_sample_{}", spec.canonical_slug))?;
        let mut session = McpSession::start(None, Some(cfg_dir), true)?;
        let _ = session.call_tool_ok(
            "samples_manage",
            json!({
                "action": "load",
                "slug": spec.canonical_slug,
            }),
        )?;
        let project = session.read_project_manifest()?;

        let mut extra_model_files = BTreeMap::new();
        let mut model_bytes = None;
        let mut cad_doc = CadDocument::empty();

        if let Ok(Some(raw)) = sample_id.generate_asset_bytes() {
            let fname = project
                .primary_part_model()
                .map_or_else(|| spec.default_filename.to_string(), |m| m.path.clone());
            if !chip_project::is_builtin_asset_uri(&fname) {
                extra_model_files.insert(fname.clone(), raw.clone());
            }
            if spec.asset_kind == SampleAssetKind::Step || spec.asset_kind.is_3d_mesh() {
                let mut doc =
                    load_model_bytes_cad_doc(spec.default_filename, &raw, None).map_err(|e| {
                        StepError::Execution(format!(
                            "load MCP sample '{}' CAD: {e}",
                            spec.canonical_slug
                        ))
                    })?;
                if let Some(m) = project.primary_part_model()
                    && !m.transform.is_identity()
                {
                    doc = doc.transformed(&m.transform);
                }
                cad_doc = doc;
                model_bytes = Some((fname, raw));
            }
        }
        if let Ok(fixtures) = sample_id.generate_fixture_assets() {
            for (_id, fname, bytes) in fixtures {
                extra_model_files.insert(fname, bytes);
            }
        }

        Ok(DriverLoadedSample {
            project,
            cad_doc,
            project_dir: None,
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
        let dir = self.alloc_workspace("bdd_mcp_measure_ext")?;
        let cfg_dir = dir.join("cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let model_path = TempWorkspacePool::write_file(&dir, name, bytes)?;

        let mut session = McpSession::start(None, Some(cfg_dir), true)?;
        let entities_payload = session.call_tool_ok(
            "measure",
            json!({
                "mode": "entities",
                "path": model_path.display().to_string(),
            }),
        )?;
        let mcp_edges = entities_payload["edge_count"].as_u64().unwrap_or(0);
        if mcp_edges == 0 {
            return Err(StepError::Assertion(
                "MCP `measure` (entities) reported 0 edges".to_string(),
            ));
        }

        let bore_to_face_result =
            self.measure_face_pair_impl(cad_doc, model_bytes, bore_face_id, plane_face_id)?;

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
        crash_req: Option<DriverSimSetupRequest<'_>>,
    ) -> Result<DriverTimelineScrubReport, StepError> {
        // Execute real MCP simulation first to verify MCP pipeline parity & volume/diagnostics.
        let mut mcp_req = DriverSimSetupRequest::new(
            req.project,
            req.setup_idx,
            req.cad_doc,
            req.cad_revision,
            req.cache,
            req.model_bytes,
            req.resolution,
            req.engine,
            req.verify_config,
        );
        mcp_req.extra_model_files = req.extra_model_files;
        mcp_req.backend_choice = req.backend_choice;
        let mcp_primary = self.simulate_setup_impl(mcp_req)?;
        let mcp_crash_count = match crash_req.as_ref() {
            Some(creq) => {
                let mut mcp_creq = DriverSimSetupRequest::new(
                    creq.project,
                    creq.setup_idx,
                    creq.cad_doc,
                    creq.cad_revision,
                    creq.cache,
                    creq.model_bytes,
                    creq.resolution,
                    creq.engine,
                    creq.verify_config,
                );
                mcp_creq.extra_model_files = creq.extra_model_files;
                mcp_creq.backend_choice = creq.backend_choice;
                let res = self.simulate_setup_impl(mcp_creq)?;
                Some(res.diagnostics.len())
            }
            None => None,
        };

        let mut ip = InProcessDriver::new();
        let ip_primary = ip.simulate_setup(req)?;
        let full = ip_primary.full_result.as_ref().ok_or_else(|| {
            StepError::Execution("timeline checkpoint sim missing full_result".to_string())
        })?;
        let vol_delta =
            (mcp_primary.remaining_stock_volume_mm3 - full.remaining_stock_volume_mm3).abs();
        let vol_tol = (full.remaining_stock_volume_mm3 * 0.02).max(50.0);
        if vol_delta > vol_tol {
            return Err(StepError::Assertion(format!(
                "MCP simulate remaining volume ({:.2} mm³) diverged from timeline final volume ({:.2} mm³)",
                mcp_primary.remaining_stock_volume_mm3, full.remaining_stock_volume_mm3
            )));
        }
        let ip_crash = match crash_req {
            Some(creq) => Some(ip.simulate_setup(creq)?),
            None => None,
        };
        let crash_full = ip_crash.as_ref().and_then(|r| r.full_result.as_ref());
        if let (Some(mcp_n), Some(cf)) = (mcp_crash_count, crash_full)
            && mcp_n == 0
            && !cf.diagnostics.is_empty()
        {
            return Err(StepError::Assertion(
                "MCP crash simulation missed diagnostics reported by timeline checkpoint sim"
                    .to_string(),
            ));
        }
        scrub_sim_result_checkpoints(full, scrub_fractions, crash_full)
    }
}
