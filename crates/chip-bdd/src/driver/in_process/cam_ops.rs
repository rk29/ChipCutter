//! Fusion tool import, CAM generation, operation editing, setup resolution, parametric sketch
//! authoring, typography, and shared keepout in-process actions.

use chip_cad::CadDocument;
use chip_cam::{
    CamError, GeometrySelectionItem, OperationStatus, ResolvedSetup,
    extract_selection_features_with_sketches,
};
use chip_math::{ArcPolyline2D, DisplayUnit, ParamLength};
use chip_project::{
    ProjectCommand, ProjectDocument, ProjectSession, generate_project_blocking,
    generate_project_blocking_with_parts,
};
use chip_sketch::{
    PointPatternSpec, RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer, SketchTextSpec,
};
use chip_tools::{FusionImportError, FusionImportReport, import_fusion_library_bytes};

use crate::{
    driver::{
        DriverGenerateOutcome, DriverGenerateRequest, DriverParametricSketchSpec,
        in_process::InProcessDriver,
    },
    registry::StepError,
};

impl InProcessDriver {
    pub(super) fn import_fusion_tools_impl(
        &mut self,
        _file_ext: &str,
        raw_bytes: &[u8],
        lib_name: &str,
    ) -> Result<Result<FusionImportReport, FusionImportError>, StepError> {
        Ok(import_fusion_library_bytes(raw_bytes, lib_name))
    }

    pub(super) fn generate_project_impl(
        &mut self,
        req: DriverGenerateRequest<'_>,
    ) -> Result<DriverGenerateOutcome, StepError> {
        let orig_suppressed: Vec<Vec<bool>> = req
            .project
            .setups
            .iter()
            .map(|s| s.operations.iter().map(|o| o.suppressed).collect())
            .collect();
        let has_filter = req.setup_filter.is_some() || req.op_filter.is_some();
        if has_filter {
            for (s_idx, setup) in req.project.setups.iter_mut().enumerate() {
                let s_match = req.setup_filter.is_none_or(|sf| {
                    sf.eq_ignore_ascii_case(&setup.id)
                        || sf.eq_ignore_ascii_case(&setup.name)
                        || sf.parse::<usize>().is_ok_and(|i| i == s_idx)
                });
                for op in &mut setup.operations {
                    let o_match = s_match
                        && req.op_filter.is_none_or(|of| {
                            of.eq_ignore_ascii_case(&op.id) || of.eq_ignore_ascii_case(&op.name)
                        });
                    if !o_match {
                        op.suppressed = true;
                    }
                }
            }
        }

        let has_fixture_models = req.project.fixture_models().next().is_some();
        let fixture_workspace_guard =
            if has_fixture_models && let Some(files) = req.extra_model_files {
                let mut pool = crate::driver::TempWorkspacePool::default();
                let dir = pool.alloc_dir("bdd_inproc_fixtures")?;
                for (name, bytes) in files {
                    let _ = crate::driver::TempWorkspacePool::write_file(&dir, name, bytes)?;
                }
                Some((pool, dir))
            } else {
                None
            };
        let project_dir = fixture_workspace_guard.as_ref().map(|(_, d)| d.as_path());

        let batch = if crate::driver::project_uses_multimodel_composition(req.project)
            && let Some(files) = req.extra_model_files
        {
            let part_cads = crate::driver::load_part_cads_from_files(req.project, files)?;
            generate_project_blocking_with_parts(
                req.project,
                &part_cads,
                project_dir,
                req.cache,
                req.cad_revision,
            )
        } else if project_dir.is_some() {
            let mut part_cads = std::collections::BTreeMap::new();
            let primary_id = req
                .project
                .primary_part_model()
                .map_or_else(|| "model_1".to_string(), |m| m.id.clone());
            part_cads.insert(primary_id, req.cad_doc.clone());
            generate_project_blocking_with_parts(
                req.project,
                &part_cads,
                project_dir,
                req.cache,
                req.cad_revision,
            )
        } else {
            generate_project_blocking(req.project, req.cad_doc, req.cache, req.cad_revision)
        };
        drop(fixture_workspace_guard);

        if has_filter {
            for (s_idx, setup) in req.project.setups.iter_mut().enumerate() {
                for (o_idx, op) in setup.operations.iter_mut().enumerate() {
                    op.suppressed = orig_suppressed[s_idx][o_idx];
                }
            }
        }

        Ok(DriverGenerateOutcome {
            generated: batch.generated,
            errors: batch.errors,
        })
    }

    pub(super) fn suppress_operation_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_id: &str,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(), StepError> {
        let setup = project
            .setups
            .get_mut(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
        let op = setup
            .operations
            .iter_mut()
            .find(|o| o.id == op_id)
            .ok_or_else(|| StepError::MissingState(format!("op '{op_id}'")))?;
        op.suppressed = true;
        Ok(())
    }

    pub(super) fn edit_operation_stepdown_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_id: &str,
        stepdown_mm: f64,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<Vec<String>, StepError> {
        let setup = project
            .setups
            .get(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
        let op_idx = setup
            .operations
            .iter()
            .position(|o| o.id == op_id)
            .ok_or_else(|| StepError::MissingState(format!("op '{op_id}'")))?;
        let mut updated = setup.operations[op_idx].clone();
        updated.passes.max_stepdown = ParamLength::from_mm(stepdown_mm);
        let mut session = ProjectSession::from_parts(
            std::mem::replace(project, ProjectDocument::new("")),
            std::mem::take(&mut self.undo_history),
        );
        let res = session.execute(ProjectCommand::UpdateOperationConfig {
            setup_idx,
            op_idx,
            operation: Box::new(updated),
            undo_label: Some("Edit Operation Stepdown".to_string()),
            embed_tools: Vec::new(),
        });
        self.undo_history = std::mem::take(session.legacy_history_mut());
        *project = session.into_document();
        res.map_err(|e| StepError::Execution(format!("UpdateOperationConfig failed: {e}")))?;
        let dirty_ids = project.setups[setup_idx]
            .operations
            .iter()
            .filter(|o| o.runtime_status == OperationStatus::Dirty)
            .map(|o| o.id.clone())
            .collect();
        Ok(dirty_ids)
    }

    pub(super) fn resolve_setup_impl(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<ResolvedSetup, StepError> {
        let setup = project
            .setups
            .get(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
        setup
            .resolve_with_sketches(cad_doc, &project.sketches, project.display_units)
            .map_err(|e| StepError::Execution(format!("resolve_setup failed: {e}")))
    }

    pub(super) fn author_parametric_sketch_impl(
        &mut self,
        project: &mut ProjectDocument,
        spec: &DriverParametricSketchSpec,
    ) -> Result<(), StepError> {
        let setup = project
            .setups
            .iter()
            .find(|s| s.id == spec.setup_id)
            .ok_or_else(|| StepError::MissingState(spec.setup_id.clone()))?;
        let empty = CadDocument::empty();
        let resolved = setup
            .resolve_immutable(&empty, DisplayUnit::Millimeter)
            .map_err(|e| StepError::Execution(format!("resolve pure-2D setup: {e}")))?;
        let eval_ctx = resolved.eval_context(DisplayUnit::Millimeter);
        let parse_len = |expr: &str| -> Result<ParamLength, StepError> {
            ParamLength::parse(expr, &eval_ctx)
                .map_err(|e| StepError::Execution(format!("parse formula '{expr}': {e}")))
        };

        let mut sketch = SketchLayer::new(&spec.sketch_id, &spec.sketch_name, &spec.setup_id);
        sketch.entities.push(SketchEntityEntry {
            id: spec.rect_entity_id.clone(),
            name: "Stock-Linked Perimeter".to_string(),
            sub_layer: Some("PERIMETER".to_string()),
            is_construction: false,
            entity: SketchEntity::Rectangle {
                anchor: RectAnchorMode::Center,
                x: parse_len("stock_x / 2")?,
                y: parse_len("stock_y / 2")?,
                width: parse_len(&format!("stock_x - {}", spec.margin_mm))?,
                height: parse_len(&format!("stock_y - {}", spec.margin_mm))?,
                corner_radius: ParamLength::from_mm(spec.corner_radius_mm),
                rotation_deg: 0.0,
            },
        });
        sketch.entities.push(SketchEntityEntry {
            id: spec.pattern_entity_id.clone(),
            name: "Bolt Circle".to_string(),
            sub_layer: Some("HOLES".to_string()),
            is_construction: false,
            entity: SketchEntity::PointPattern(PointPatternSpec::BoltCircle {
                center_x: parse_len("stock_x / 2")?,
                center_y: parse_len("stock_y / 2")?,
                bolt_circle_diameter: ParamLength::from_mm(spec.bolt_circle_dia_mm),
                hole_diameter: ParamLength::from_mm(spec.hole_dia_mm),
                count: spec.hole_count,
                start_angle_deg: spec.start_angle_deg,
            }),
        });
        sketch.reevaluate(&eval_ctx);
        sketch.rebuild_regions(None);
        project.sketches.push(sketch);
        Ok(())
    }

    pub(super) fn set_sketch_entity_construction_impl(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entity_id: &str,
        is_construction: bool,
    ) -> Result<(), StepError> {
        let sk = project
            .sketches
            .iter_mut()
            .find(|s| s.id == sketch_id)
            .ok_or_else(|| StepError::MissingState(sketch_id.to_string()))?;
        let ent = sk
            .entities
            .iter_mut()
            .find(|e| e.id == entity_id)
            .ok_or_else(|| StepError::MissingState(entity_id.to_string()))?;
        ent.is_construction = is_construction;
        sk.rebuild_regions(None);
        Ok(())
    }

    pub(super) fn extract_sketch_features_impl(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        sketch_id: &str,
        region_id: &str,
    ) -> Result<Result<(), CamError>, StepError> {
        let setup = project
            .setups
            .get(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
        let resolved = setup
            .resolve_with_sketches(cad_doc, &project.sketches, project.display_units)
            .map_err(|e| StepError::Execution(format!("resolve setup for sketch extract: {e}")))?;
        let sel = GeometrySelectionItem::SketchRegion {
            sketch_id: sketch_id.to_string(),
            region_id: region_id.to_string(),
        };
        match extract_selection_features_with_sketches(
            cad_doc,
            &project.sketches,
            &resolved,
            &[sel],
        ) {
            Ok(_) => Ok(Ok(())),
            Err(err) => Ok(Err(err)),
        }
    }

    pub(super) fn add_typography_sketch_impl(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        spec: &SketchTextSpec,
    ) -> Result<Vec<ArcPolyline2D>, StepError> {
        let sk = project
            .sketches
            .iter_mut()
            .find(|s| s.id == sketch_id)
            .ok_or_else(|| StepError::MissingState(sketch_id.to_string()))?;
        let strokes = spec.evaluate_polylines(None);
        sk.entities.push(SketchEntityEntry {
            id: format!("ent_text_{}", sk.entities.len() + 1),
            name: "Typography".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Text(spec.clone()),
        });
        sk.rebuild_regions(None);
        Ok(strokes)
    }

    pub(super) fn link_shared_keepout_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        keepout_id: &str,
        op_ids: &[String],
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(), StepError> {
        let setup = project
            .setups
            .get_mut(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
        for op_id in op_ids {
            if let Some(op) = setup.operations.iter_mut().find(|o| &o.id == op_id)
                && !op.avoid.shared_region_ids.iter().any(|id| id == keepout_id)
            {
                op.avoid.shared_region_ids.push(keepout_id.to_string());
            }
        }
        Ok(())
    }
}
