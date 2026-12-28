//! CAD (STEP, 3D mesh, transform, associative reload) and 2D vector (DXF, SVG) in-process actions.

use std::path::Path;

use chip_cad::{
    CadDocument, CadError, CadKernel, MeshImportOptions, MeshUnitKind, ModelTransform,
    MonstertruckKernel, TopologyGraph, load_mesh_cad_document, load_model_entry_cad_doc,
    load_model_entry_cad_doc_transformed,
};
use chip_math::DEFAULT_TESS_CHORD_TOL_MM;
use chip_project::{
    CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession, QueryContext,
    compute_sha256_hex,
};
use chip_sketch::{
    DxfImportOptions, DxfImportReport, SvgImportOptions, SvgImportReport, VectorImportUnits,
    import_dxf_bytes, import_svg_bytes,
};

use crate::{
    driver::{DriverReloadOutcome, in_process::InProcessDriver},
    registry::StepError,
};

impl InProcessDriver {
    pub(super) fn import_step_impl(
        &mut self,
        file_name: &str,
        step_bytes: &[u8],
    ) -> Result<CadDocument, StepError> {
        MonstertruckKernel
            .load_step_bytes(file_name, step_bytes, DEFAULT_TESS_CHORD_TOL_MM)
            .map_err(|e| StepError::Execution(format!("STEP import failed: {e}")))
    }

    pub(super) fn attempt_import_step_file_impl(
        &mut self,
        path: &Path,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        Ok(load_model_entry_cad_doc(path, None))
    }

    pub(super) fn reload_step_impl(
        &mut self,
        project: &mut ProjectDocument,
        _v1_file_name: &str,
        _v1_step_bytes: &[u8],
        v2_file_name: &str,
        v2_step_bytes: &[u8],
        _expect_needs_repick: bool,
    ) -> Result<DriverReloadOutcome, StepError> {
        let doc_v2 = MonstertruckKernel
            .load_step_bytes(v2_file_name, v2_step_bytes, DEFAULT_TESS_CHORD_TOL_MM)
            .map_err(|e| StepError::Execution(format!("load Rev 2 STEP '{v2_file_name}': {e}")))?;
        let topo_v2 = TopologyGraph::build(&doc_v2);
        let sha_v2 = compute_sha256_hex(v2_step_bytes);
        let mut session = ProjectSession::from_parts(
            std::mem::replace(project, ProjectDocument::new("")),
            std::mem::take(&mut self.undo_history),
        );
        let mut qctx = QueryContext::empty();
        qctx.primary_cad = Some(&doc_v2);
        qctx.reload_topo = Some(&topo_v2);
        let res = session.execute_with_context(
            ProjectCommand::ReloadModelCad {
                model_idx: 0,
                new_sha256: sha_v2,
                new_stored_path: Some(v2_file_name.to_string()),
                allow_needs_repick: true,
                undo_label: Some("Reload STEP Model".to_string()),
            },
            &qctx,
        );
        let (doc, history) = session.into_parts();
        *project = doc;
        self.undo_history = history;
        let report = match res {
            Ok(CommandOutcome::ModelCadReloaded { report, .. }) => report,
            Ok(other) => {
                return Err(StepError::Execution(format!(
                    "unexpected ReloadModelCad outcome: {other:?}"
                )));
            }
            Err(e) => {
                return Err(StepError::Execution(format!("ReloadModelCad failed: {e}")));
            }
        };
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
        Ok(load_mesh_cad_document(
            file_name,
            bytes,
            &MeshImportOptions {
                unit_override,
                ..MeshImportOptions::default()
            },
        ))
    }

    pub(super) fn transform_model_impl(
        &mut self,
        model_path: &Path,
        xf: &ModelTransform,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        Ok(load_model_entry_cad_doc_transformed(model_path, None, xf))
    }

    pub(super) fn import_dxf_impl(
        &mut self,
        dxf_bytes: &[u8],
        units: VectorImportUnits,
        join_tol_mm: f64,
    ) -> Result<Result<DxfImportReport, String>, StepError> {
        Ok(import_dxf_bytes(
            dxf_bytes,
            &DxfImportOptions {
                sketch_id: "sk_dxf_1".to_string(),
                sketch_name: "Imported DXF".to_string(),
                setup_id: "setup_1".to_string(),
                units,
                join_tolerance_mm: join_tol_mm,
                ..DxfImportOptions::default()
            },
        )
        .map_err(|e| e.to_string()))
    }

    pub(super) fn import_svg_impl(
        &mut self,
        svg_bytes: &[u8],
        dpi: f64,
    ) -> Result<Result<SvgImportReport, String>, StepError> {
        Ok(import_svg_bytes(
            svg_bytes,
            &SvgImportOptions {
                sketch_id: "sk_svg_1".to_string(),
                sketch_name: "Imported SVG".to_string(),
                setup_id: "setup_1".to_string(),
                svg_dpi: dpi,
                ..SvgImportOptions::default()
            },
        )
        .map_err(|e| e.to_string()))
    }
}
