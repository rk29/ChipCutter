pub mod advisor;
pub mod author_util;
pub mod bundle_reload_tools;
pub mod generate;
pub mod generate_sample;
pub mod import_2d;
pub mod import_mesh;
pub mod inspect;
pub mod keepout;
pub mod machines;
pub mod mcp;
pub mod measure;
pub mod op;
pub mod op_extras;
pub mod op_toolpath;
pub mod posts;
pub mod project;
pub mod reach;
pub mod setup;
pub mod sketch;
pub mod tools;
pub mod transform_model;
pub mod validate_sim_build;
pub mod verify_gcode;
pub mod workholding;
pub mod workholding_fixtures;
pub mod workholding_manage;
pub mod workholding_plate;

pub use chip_project::reports::{
    BuildFileSummaryJson, BuildSummaryJson, ProjectSimReportJson, RayProbeResultJson, RaySpanJson,
    RotaryZoneMetricsJson, SetupSimReportJson, SmoothPreviewReportJson, TabCheckJson,
    TabVerificationJson,
};
pub use chip_project::{compose_setup_cad_document, load_project_or_chipz, load_project_part_cads};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution};

/// Loads all `ModelRole::Part` models for `proj` and composes the Setup-space `CadDocument` for
/// `setup_idx` (falling back to an empty `CadDocument` for Pure-2D or Setup-less projects).
pub fn load_setup_cad_doc(
    proj: &chip_project::ProjectDocument,
    setup_idx: usize,
    proj_dir: Option<&std::path::Path>,
) -> Result<chip_cad::CadDocument, String> {
    let part_cads = load_project_part_cads(proj, proj_dir)?;
    if proj.setups.is_empty() {
        return Ok(proj
            .primary_part_model()
            .and_then(|m| part_cads.get(&m.id))
            .cloned()
            .unwrap_or_else(chip_cad::CadDocument::empty));
    }
    let idx = setup_idx.min(proj.setups.len().saturating_sub(1));
    Ok(compose_setup_cad_document(proj, idx, &part_cads)?.doc)
}

pub fn parse_sim_resolution(raw: &str) -> Result<SimResolution, String> {
    SimResolution::from_str_loose(raw)
}

pub fn parse_sim_engine(raw: &str) -> Result<SimEngineKind, String> {
    SimEngineKind::from_str_loose(raw)
}

pub fn parse_sim_backend(raw: &str) -> Result<SimComputeBackendChoice, String> {
    SimComputeBackendChoice::from_str_loose(raw)
}
