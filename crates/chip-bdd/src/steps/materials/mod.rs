//! BDD steps and state for workpiece material selection and cutting preset matching.

mod presets;
mod state;

use crate::registry::StepRegistry;

pub(crate) use presets::{
    then_undo_restores_prior_cutting_preset, when_invoke_undo_to_restore_prior_cutting_preset,
};
pub use state::MaterialsState;

/// Registers all workpiece material and preset-matching BDD steps on `reg`.
pub fn register(reg: &mut StepRegistry) {
    presets::register(reg);
}
