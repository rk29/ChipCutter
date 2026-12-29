//! Phase 52 (`p52-m5`) `CliDriver` implementations exercising real `chipcutter project add-model`
//! and `chipcutter inspect --json` subcommands on imported prismatic STL meshes.

use std::collections::BTreeMap;

use chip_cad::{MeshImportOptions, load_mesh_cad_document};
use chip_project::ProjectDocument;
use serde::Deserialize;

use super::{CliDriver, TempWorkspacePool, parse_cli_json, run_cli_ok};
use crate::{
    driver::mesh_features_vcarve_types::{
        MeshFeaturesVcarveOutcome, MeshFeaturesVcarveRequest, P52MeshFeatureSummaryObs,
    },
    registry::StepError,
};

#[derive(Debug, Deserialize)]
struct CliAddModelResp {
    id: String,
    faces: usize,
}

#[derive(Debug, Deserialize)]
struct CliMeshCylinderJson {
    diameter_mm: f64,
}

#[derive(Debug, Deserialize)]
struct CliMeshInspectResp {
    planar_faces: usize,
    horizontal_planar_faces: usize,
    vertical_planar_faces: usize,
    loop_count: usize,
    edge_count: usize,
    internal_holes: Vec<CliMeshCylinderJson>,
    external_cylinders: Vec<CliMeshCylinderJson>,
}

impl CliDriver {
    pub(super) fn p52_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        _model_files: &BTreeMap<String, Vec<u8>>,
        req: MeshFeaturesVcarveRequest,
    ) -> Result<MeshFeaturesVcarveOutcome, StepError> {
        match req {
            MeshFeaturesVcarveRequest::ImportPrismaticStl {
                file_name,
                stl_bytes,
            } => self.cli_import_prismatic_stl(project, &file_name, &stl_bytes),
            MeshFeaturesVcarveRequest::InspectImportedMeshSummary {
                file_name,
                stl_bytes,
            } => self.cli_inspect_imported_mesh(&file_name, &stl_bytes),
        }
    }

    fn cli_import_prismatic_stl(
        &mut self,
        project: &mut ProjectDocument,
        file_name: &str,
        stl_bytes: &[u8],
    ) -> Result<MeshFeaturesVcarveOutcome, StepError> {
        let dir = self.workspaces.alloc_dir("bdd_cli_p52_stl")?;
        let stl_path = TempWorkspacePool::write_file(&dir, file_name, stl_bytes)?;
        let proj_path = dir.join("project.chip.toml");
        project
            .save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save CLI project: {e}")))?;

        let proj_arg = proj_path.to_string_lossy().to_string();
        let stl_arg = stl_path.to_string_lossy().to_string();
        let out = run_cli_ok(
            &[
                "project",
                "add-model",
                &proj_arg,
                &stl_arg,
                "--role",
                "part",
                "--mesh-units",
                "mm",
                "--json",
            ],
            "project add-model (STL)",
        )?;
        let resp: CliAddModelResp = parse_cli_json(&out, "project add-model --json")?;
        if resp.id.is_empty() || resp.faces == 0 {
            return Err(StepError::Assertion(format!(
                "CLI project add-model returned unexpected STL summary: id='{}', faces={}",
                resp.id, resp.faces
            )));
        }

        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let cad_doc = load_mesh_cad_document(file_name, stl_bytes, &MeshImportOptions::default())
            .map_err(|e| {
            StepError::Execution(format!("load imported STL '{file_name}': {e}"))
        })?;
        Ok(MeshFeaturesVcarveOutcome::PrismaticStlImported {
            cad_doc: Box::new(cad_doc),
        })
    }

    fn cli_inspect_imported_mesh(
        &mut self,
        file_name: &str,
        stl_bytes: &[u8],
    ) -> Result<MeshFeaturesVcarveOutcome, StepError> {
        let dir = self.workspaces.alloc_dir("bdd_cli_p52_insp")?;
        let stl_path = TempWorkspacePool::write_file(&dir, file_name, stl_bytes)?;
        let stl_arg = stl_path.to_string_lossy().to_string();

        let out = run_cli_ok(
            &["inspect", &stl_arg, "--mesh-units", "mm", "--json"],
            "inspect STL --json",
        )?;
        let resp: CliMeshInspectResp = parse_cli_json(&out, "inspect STL --json")?;
        let summary = P52MeshFeatureSummaryObs {
            planar_faces: resp.planar_faces,
            horizontal_planar_faces: resp.horizontal_planar_faces,
            vertical_planar_faces: resp.vertical_planar_faces,
            internal_hole_diameters_mm: resp
                .internal_holes
                .into_iter()
                .map(|h| h.diameter_mm)
                .collect(),
            external_boss_diameters_mm: resp
                .external_cylinders
                .into_iter()
                .map(|c| c.diameter_mm)
                .collect(),
            loop_count: resp.loop_count,
            edge_count: resp.edge_count,
            has_closed_outer_silhouette: resp.loop_count > 0 && resp.edge_count > 0,
            inspector_rendered_text: None,
        };
        Ok(MeshFeaturesVcarveOutcome::MeshFeatureSummary(summary))
    }
}
