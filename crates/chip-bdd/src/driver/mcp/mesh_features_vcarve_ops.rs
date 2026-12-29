//! Phase 52 (`p52-m5`) `McpDriver` implementations exercising real `chip-mcp` JSON-RPC tools
//! (`cad_import_mesh`, `cad_inspect`).

use std::collections::BTreeMap;

use chip_cad::{MeshImportOptions, load_mesh_cad_document};
use chip_project::ProjectDocument;
use serde_json::{Value, json};

use super::McpDriver;
use crate::{
    driver::{
        TempWorkspacePool,
        mesh_features_vcarve_types::{
            MeshFeaturesVcarveOutcome, MeshFeaturesVcarveRequest, P52MeshFeatureSummaryObs,
        },
    },
    registry::StepError,
};

fn parse_mcp_diameters(arr: Option<&Vec<Value>>) -> Vec<f64> {
    arr.map(|items| {
        items
            .iter()
            .filter_map(|v| v["diameter_mm"].as_f64())
            .collect()
    })
    .unwrap_or_default()
}

impl McpDriver {
    pub(super) fn p52_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: MeshFeaturesVcarveRequest,
    ) -> Result<MeshFeaturesVcarveOutcome, StepError> {
        match req {
            MeshFeaturesVcarveRequest::ImportPrismaticStl {
                file_name,
                stl_bytes,
            } => self.mcp_import_prismatic_stl(project, model_files, &file_name, &stl_bytes),
            MeshFeaturesVcarveRequest::InspectImportedMeshSummary {
                file_name,
                stl_bytes,
            } => self.mcp_inspect_imported_mesh(project, model_files, &file_name, &stl_bytes),
        }
    }

    fn mcp_import_prismatic_stl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        file_name: &str,
        stl_bytes: &[u8],
    ) -> Result<MeshFeaturesVcarveOutcome, StepError> {
        let (dir, proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_p52_stl",
            project,
            None,
            (!model_files.is_empty()).then_some(model_files),
        )?;
        let stl_path = TempWorkspacePool::write_file(&dir, file_name, stl_bytes)?;
        let resp = session.call_tool_ok(
            "cad_import_mesh",
            json!({
                "path": stl_path.to_string_lossy(),
                "unit_override": "mm",
                "replace_project": true,
            }),
        )?;
        let face_count = resp["imported"]["face_count"]
            .as_u64()
            .or_else(|| resp["cad"]["face_count"].as_u64())
            .or_else(|| resp["face_count"].as_u64())
            .unwrap_or(0);
        if face_count == 0 {
            return Err(StepError::Assertion(format!(
                "MCP cad_import_mesh returned zero extracted faces: {resp}"
            )));
        }
        let _ = session.call_tool_ok(
            "project_save",
            json!({ "path": proj_path.to_string_lossy() }),
        )?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        let cad_doc = load_mesh_cad_document(file_name, stl_bytes, &MeshImportOptions::default())
            .map_err(|e| {
            StepError::Execution(format!("load imported STL '{file_name}': {e}"))
        })?;
        Ok(MeshFeaturesVcarveOutcome::PrismaticStlImported {
            cad_doc: Box::new(cad_doc),
        })
    }

    fn mcp_inspect_imported_mesh(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        file_name: &str,
        stl_bytes: &[u8],
    ) -> Result<MeshFeaturesVcarveOutcome, StepError> {
        let mut files = model_files.clone();
        files
            .entry(file_name.to_string())
            .or_insert_with(|| stl_bytes.to_vec());
        let (_dir, _proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_p52_insp",
            project,
            Some((file_name, stl_bytes)),
            Some(&files),
        )?;
        let resp = session.call_tool_ok("cad_inspect", json!({}))?;
        let loop_count = resp["loop_count"].as_u64().unwrap_or(0) as usize;
        let edge_count = resp["edge_count"].as_u64().unwrap_or(0) as usize;
        let summary = P52MeshFeatureSummaryObs {
            planar_faces: resp["planar_face_count"].as_u64().unwrap_or(0) as usize,
            horizontal_planar_faces: resp["horizontal_planar_face_count"].as_u64().unwrap_or(0)
                as usize,
            vertical_planar_faces: resp["vertical_planar_face_count"].as_u64().unwrap_or(0)
                as usize,
            internal_hole_diameters_mm: parse_mcp_diameters(resp["internal_holes"].as_array()),
            external_boss_diameters_mm: parse_mcp_diameters(resp["external_cylinders"].as_array()),
            loop_count,
            edge_count,
            has_closed_outer_silhouette: loop_count > 0 && edge_count > 0,
            inspector_rendered_text: None,
        };
        Ok(MeshFeaturesVcarveOutcome::MeshFeatureSummary(summary))
    }
}
