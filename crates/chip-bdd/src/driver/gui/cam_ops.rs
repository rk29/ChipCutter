//! Fusion tool import, CAM generation, operation editing, setup resolution, parametric sketch
//! authoring, typography, and shared keepout headless GUI actions.

use chip_cad::CadDocument;
use chip_cam::{CamError, ResolvedSetup};
use chip_math::{ArcPolyline2D, DisplayUnit, ParamLength};
use chip_project::{ProjectDocument, ToolpathCache};
use chip_sketch::{
    PointPatternSpec, RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer, SketchTextSpec,
};
use chip_tools::{FusionImportError, FusionImportReport};

use crate::{
    driver::{
        DriverGenerateOutcome, DriverGenerateRequest, DriverParametricSketchSpec,
        gui::{GuiDriver, GuiWorkerPermit, HEADLESS_GUI_TIMEOUT},
    },
    registry::StepError,
};

impl GuiDriver {
    pub(super) fn import_fusion_tools_impl(
        &mut self,
        file_ext: &str,
        raw_bytes: &[u8],
        lib_name: &str,
    ) -> Result<Result<FusionImportReport, FusionImportError>, StepError> {
        Ok(self
            .app
            .import_fusion_tools_headless(file_ext, raw_bytes, lib_name))
    }

    pub(super) fn generate_project_impl(
        &mut self,
        req: DriverGenerateRequest<'_>,
    ) -> Result<DriverGenerateOutcome, StepError> {
        self.install_scene_or_multimodel_for_driver(
            req.project,
            req.cad_doc,
            req.cad_revision,
            req.cache,
            0,
            req.extra_model_files,
        )?;
        let _permit = GuiWorkerPermit::acquire();
        let out = self
            .app
            .generate_filtered_and_wait_headless(
                &self.ctx,
                req.setup_filter,
                req.op_filter,
                HEADLESS_GUI_TIMEOUT,
            )
            .map_err(|e| StepError::Execution(format!("GUI generate_project failed: {e}")))?;
        *req.project = self.app.project().clone();
        *req.cache = self.app.toolpath_cache().clone();
        for (s_idx, setup) in req.project.setups.iter().enumerate() {
            for (o_idx, op) in setup.operations.iter().enumerate() {
                if let Some((_, _, tp)) = out.generated.iter().find(|(_, id, _)| id == &op.id)
                    && let Some(hash) = chip_project::compute_operation_input_hash(
                        req.project,
                        s_idx,
                        o_idx,
                        req.cad_revision,
                    )
                {
                    req.cache
                        .insert(op.id.clone(), hash, std::sync::Arc::clone(tp));
                }
            }
        }
        Ok(DriverGenerateOutcome {
            generated: out.generated,
            errors: out.errors,
        })
    }

    pub(super) fn suppress_operation_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_id: &str,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(), StepError> {
        self.app
            .install_headless_project_only(project.clone(), None, setup_idx);
        self.app
            .suppress_operation_headless(setup_idx, op_id)
            .map_err(StepError::Execution)?;
        *project = self.app.project().clone();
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
        self.app
            .install_headless_project_only(project.clone(), None, setup_idx);
        let dirty_ids = self
            .app
            .edit_operation_stepdown_headless(setup_idx, op_id, stepdown_mm)
            .map_err(StepError::Execution)?;
        *project = self.app.project().clone();
        Ok(dirty_ids)
    }

    pub(super) fn resolve_setup_impl(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<ResolvedSetup, StepError> {
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(16), setup_idx);
        self.app
            .resolve_active_setup_headless()
            .map_err(|e| StepError::Execution(format!("GUI resolve_setup failed: {e}")))
    }

    pub(super) fn author_parametric_sketch_impl(
        &mut self,
        project: &mut ProjectDocument,
        spec: &DriverParametricSketchSpec,
    ) -> Result<(), StepError> {
        let setup_idx = project
            .setups
            .iter()
            .position(|s| s.id == spec.setup_id)
            .ok_or_else(|| StepError::MissingState(spec.setup_id.clone()))?;
        self.install_scene_for_driver(
            project,
            &CadDocument::empty(),
            0,
            &ToolpathCache::new(16),
            setup_idx,
        );
        let resolved = self
            .app
            .resolve_active_setup_headless()
            .map_err(|e| StepError::Execution(format!("GUI resolve pure-2D setup: {e}")))?;
        let eval_ctx = resolved.eval_context(DisplayUnit::Millimeter);
        let parse_len = |expr: &str| -> Result<ParamLength, StepError> {
            ParamLength::parse(expr, &eval_ctx)
                .map_err(|e| StepError::Execution(format!("parse formula '{expr}': {e}")))
        };

        let sketch = SketchLayer::new(&spec.sketch_id, &spec.sketch_name, &spec.setup_id);
        let sk_idx = self.app.add_sketch_headless(sketch);

        self.app
            .add_sketch_entity_headless(
                sk_idx,
                SketchEntityEntry {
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
                },
            )
            .map_err(StepError::Execution)?;

        self.app
            .add_sketch_entity_headless(
                sk_idx,
                SketchEntityEntry {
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
                },
            )
            .map_err(StepError::Execution)?;

        *project = self.app.project().clone();
        Ok(())
    }

    pub(super) fn set_sketch_entity_construction_impl(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entity_id: &str,
        is_construction: bool,
    ) -> Result<(), StepError> {
        self.app
            .install_headless_project_only(project.clone(), None, 0);
        let sk_idx = self
            .app
            .project()
            .sketches
            .iter()
            .position(|s| s.id == sketch_id)
            .ok_or_else(|| StepError::MissingState(sketch_id.to_string()))?;
        let ent_idx = self.app.project().sketches[sk_idx]
            .entities
            .iter()
            .position(|e| e.id == entity_id)
            .ok_or_else(|| StepError::MissingState(entity_id.to_string()))?;
        self.app
            .set_sketch_entity_construction_headless(sk_idx, ent_idx, is_construction)
            .map_err(StepError::Execution)?;
        *project = self.app.project().clone();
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
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(16), setup_idx);
        Ok(self
            .app
            .extract_sketch_features_headless(setup_idx, sketch_id, region_id))
    }

    pub(super) fn add_typography_sketch_impl(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        spec: &SketchTextSpec,
    ) -> Result<Vec<ArcPolyline2D>, StepError> {
        self.app
            .install_headless_project_only(project.clone(), None, 0);
        let strokes = self
            .app
            .add_typography_to_sketch_headless(sketch_id, spec.clone())
            .map_err(StepError::Execution)?;
        *project = self.app.project().clone();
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
        self.app
            .install_headless_project_only(project.clone(), None, setup_idx);
        for op_id in op_ids {
            if let Some(op_idx) = self
                .app
                .project()
                .setups
                .get(setup_idx)
                .and_then(|s| s.operations.iter().position(|o| &o.id == op_id))
            {
                self.app
                    .link_shared_keepout_headless(setup_idx, op_idx, keepout_id)
                    .map_err(StepError::Execution)?;
            }
        }
        *project = self.app.project().clone();
        Ok(())
    }
}
