//! Phase 52 (`p52-m5`) `InProcessDriver` implementations for prismatic STL import and 2.5D feature
//! summary inspection.

use std::collections::BTreeMap;

use chip_cad::{MeshImportOptions, load_mesh_cad_document};
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};
use chip_tools::default_starter_tool_library;

use super::InProcessDriver;
use crate::{
    driver::mesh_features_vcarve_types::{
        MeshFeaturesVcarveOutcome, MeshFeaturesVcarveRequest, summarize_cad_doc_25d_features,
    },
    registry::StepError,
};

impl InProcessDriver {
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
            } => {
                let cad_doc =
                    load_mesh_cad_document(&file_name, &stl_bytes, &MeshImportOptions::default())
                        .map_err(|e| {
                        StepError::Execution(format!("in-process import STL '{file_name}': {e}"))
                    })?;
                let sha = compute_sha256_hex(&stl_bytes);
                let entry = ModelEntry::new("model_1", &file_name, sha);
                let tools = default_starter_tool_library().tools;
                *project = ProjectDocument::new_from_mesh("Imported STL Project", entry, &tools);
                Ok(MeshFeaturesVcarveOutcome::PrismaticStlImported {
                    cad_doc: Box::new(cad_doc),
                })
            }
            MeshFeaturesVcarveRequest::InspectImportedMeshSummary {
                file_name,
                stl_bytes,
            } => {
                let cad_doc =
                    load_mesh_cad_document(&file_name, &stl_bytes, &MeshImportOptions::default())
                        .map_err(|e| {
                        StepError::Execution(format!("in-process inspect STL '{file_name}': {e}"))
                    })?;
                let summary = summarize_cad_doc_25d_features(&cad_doc);
                Ok(MeshFeaturesVcarveOutcome::MeshFeatureSummary(summary))
            }
        }
    }
}
