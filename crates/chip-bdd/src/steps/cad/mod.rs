//! CAD, STEP/mesh import, non-destructive model transforms, unit conversion, and geometry
//! measurement BDD steps (`behavior/cad/*.feature`).

mod import;
mod mesh_and_transforms;
pub mod mesh_codec_syntax;
pub mod mesh_edge_cases;
pub mod mesh_formats;
pub mod multi_body_step;
mod state;
pub mod step_surfaces_extra;
pub mod step_topology;
pub mod step_units_bores_measure_faults;
mod units_measure;

use crate::registry::StepRegistry;

pub use crate::builders::geometry::build_parametric_plate_step;
#[cfg(test)]
pub use import::{
    STEP_STRAY_BOUND_TOL_MM, STEP_Z_BOUND_TOL_MM, verify_step_bores_and_no_stray_artifacts,
    verify_step_vertical_bounds,
};
#[cfg(test)]
pub use state::CadMeasureScenarioState;
pub use state::CadState;
pub(crate) use state::TempDiskFile;

/// Registers all CAD, mesh import, transform, unit, and measurement BDD steps on `reg`.
pub fn register(reg: &mut StepRegistry) {
    import::register(reg);
    mesh_and_transforms::register(reg);
    mesh_codec_syntax::register(reg);
    mesh_edge_cases::register(reg);
    mesh_formats::register(reg);
    multi_body_step::register(reg);
    step_surfaces_extra::register(reg);
    step_topology::register(reg);
    step_units_bores_measure_faults::register(reg);
    units_measure::register(reg);
}
