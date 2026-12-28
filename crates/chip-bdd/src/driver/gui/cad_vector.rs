//! CAD (STEP, 3D mesh, transform, associative reload) and 2D vector (DXF, SVG) headless GUI
//! actions.

use std::path::Path;

use chip_cad::{CadDocument, CadError, MeshUnitKind, ModelTransform, is_mesh_path};
use chip_project::ProjectDocument;
use chip_sketch::{
    DxfImportOptions, DxfImportReport, SvgImportOptions, SvgImportReport, VectorImportUnits,
};

use crate::{
    driver::{
        DriverReloadOutcome, TempWorkspacePool,
        gui::{GuiDriver, GuiWorkerPermit},
    },
    registry::StepError,
};

impl GuiDriver {
    pub(super) fn import_step_impl(
        &mut self,
        file_name: &str,
        step_bytes: &[u8],
    ) -> Result<CadDocument, StepError> {
        let dir = self.workspaces.alloc_dir("bdd_gui_step")?;
        let path = TempWorkspacePool::write_file(&dir, file_name, step_bytes)?;
        self.app
            .import_step_headless(&path)
            .map_err(|e| StepError::Execution(format!("GUI STEP import failed: {e}")))
    }

    pub(super) fn attempt_import_step_file_impl(
        &mut self,
        path: &Path,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        Ok(self.app.import_step_headless(path))
    }

    pub(super) fn reload_step_impl(
        &mut self,
        project: &mut ProjectDocument,
        v1_file_name: &str,
        v1_step_bytes: &[u8],
        v2_file_name: &str,
        v2_step_bytes: &[u8],
        _expect_needs_repick: bool,
    ) -> Result<DriverReloadOutcome, StepError> {
        let dir = self.workspaces.alloc_dir("bdd_gui_reload")?;
        let v1_path = TempWorkspacePool::write_file(&dir, v1_file_name, v1_step_bytes)?;
        let v2_path = TempWorkspacePool::write_file(&dir, v2_file_name, v2_step_bytes)?;

        let doc_v1 = self.app.import_step_headless(&v1_path).map_err(|e| {
            StepError::Execution(format!("GUI load Rev 1 STEP '{v1_file_name}': {e}"))
        })?;
        self.install_scene_for_driver(project, &doc_v1, 1, &chip_project::ToolpathCache::new(8), 0);
        self.app.set_project_dir_headless(Some(&dir));

        let _permit = GuiWorkerPermit::acquire();
        let report = self
            .app
            .replace_step_with_rebind_headless(&v2_path)
            .map_err(|e| {
                StepError::Execution(format!("GUI reload Rev 2 STEP '{v2_file_name}': {e}"))
            })?;
        *project = self.app.project().clone();
        let cad_doc = self
            .app
            .effective_cad_doc_and_rev()
            .map(|(doc, _)| doc.clone())
            .ok_or_else(|| {
                StepError::Execution("GUI reload completed with no loaded CAD model".to_string())
            })?;
        Ok(DriverReloadOutcome { cad_doc, report })
    }

    pub(super) fn import_mesh_impl(
        &mut self,
        file_name: &str,
        bytes: &[u8],
        unit_override: Option<MeshUnitKind>,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        let dir = self.workspaces.alloc_dir("bdd_gui_mesh")?;
        let path = TempWorkspacePool::write_file(&dir, file_name, bytes)?;
        Ok(self.app.import_mesh_headless(&path, unit_override))
    }

    pub(super) fn transform_model_impl(
        &mut self,
        model_path: &Path,
        xf: &ModelTransform,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        if let Err(err) = xf.validate() {
            return Ok(Err(err));
        }
        let load_res = if is_mesh_path(model_path) {
            self.app.import_mesh_headless(model_path, None)
        } else {
            self.app.import_step_headless(model_path)
        };
        if let Err(err) = load_res {
            return Ok(Err(err));
        }
        Ok(self.app.apply_model_transform_headless(0, *xf))
    }

    pub(super) fn import_dxf_impl(
        &mut self,
        dxf_bytes: &[u8],
        units: VectorImportUnits,
        join_tol_mm: f64,
    ) -> Result<Result<DxfImportReport, String>, StepError> {
        let opts = DxfImportOptions {
            sketch_id: "sk_dxf_1".to_string(),
            sketch_name: "Imported DXF".to_string(),
            setup_id: "setup_1".to_string(),
            units,
            join_tolerance_mm: join_tol_mm,
            ..DxfImportOptions::default()
        };
        Ok(self.app.import_dxf_headless(dxf_bytes, opts))
    }

    pub(super) fn import_svg_impl(
        &mut self,
        svg_bytes: &[u8],
        dpi: f64,
    ) -> Result<Result<SvgImportReport, String>, StepError> {
        let opts = SvgImportOptions {
            sketch_id: "sk_svg_1".to_string(),
            sketch_name: "Imported SVG".to_string(),
            setup_id: "setup_1".to_string(),
            svg_dpi: dpi,
            ..SvgImportOptions::default()
        };
        Ok(self.app.import_svg_headless(svg_bytes, opts))
    }
}
