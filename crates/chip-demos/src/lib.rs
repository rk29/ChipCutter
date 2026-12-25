//! Built-in demo/tutorial project builders and unified [`SampleCatalog`] (`chip-demos`).

pub(crate) mod catalog;
mod feature_samples;
mod fixture_plate_flip;
mod milling_2d;
mod nesting_patterns_samples;
mod rotary_4axis;
mod showcase_samples;
mod surface_3d;
mod tutorials_2d;
mod tutorials_3d;
mod two_sided_vise;
mod undercut_deburr;
mod vertical_wall_stl_samples;

pub use catalog::{
    GALLERY_CATALOG, SAMPLE_CATALOG, SampleAssetKind, SampleBuildContext, SampleCatalog,
    SampleCategory, SampleFocusHint, SampleGalleryMeta, SampleId, SampleSpec,
};
pub use feature_samples::*;
pub use fixture_plate_flip::*;
pub use milling_2d::*;
pub use nesting_patterns_samples::*;
pub use rotary_4axis::*;
pub use showcase_samples::*;
pub use surface_3d::*;
pub use tutorials_2d::*;
pub use tutorials_3d::*;
pub use two_sided_vise::*;
pub use undercut_deburr::*;
pub use vertical_wall_stl_samples::*;

/// Selects the best cutting preset ID on `tool` for workpiece material `mat`,
/// preferring an authored [`chip_tools::PresetMatchQuality::Exact`] or
/// [`chip_tools::PresetMatchQuality::FamilyFallback`] preset and falling back to
/// [`chip_tools::AUTO_MATERIAL_PRESET_ID`] whenever no authored preset matches.
pub(crate) fn best_preset_id_for_material(
    tool: &chip_tools::Tool,
    mat: &chip_tools::WorkpieceMaterialProfile,
) -> Option<String> {
    match chip_tools::match_best_preset_with_quality(tool, mat) {
        Some(best) if best.quality != chip_tools::PresetMatchQuality::Mismatch => {
            Some(best.preset.id.clone())
        }
        _ => Some(chip_tools::AUTO_MATERIAL_PRESET_ID.to_string()),
    }
}

/// Resolves `tool_id` in `proj` and returns its best cutting preset ID for
/// `proj.effective_workpiece_material()`.
pub(crate) fn best_preset_id_for_tool_id(
    proj: &chip_project::ProjectDocument,
    tool_id: Option<&chip_tools::ToolId>,
) -> Option<String> {
    let tid = tool_id?;
    let tool = proj.tool(tid)?;
    let mat = proj.effective_workpiece_material();
    best_preset_id_for_material(tool, &mat)
}
