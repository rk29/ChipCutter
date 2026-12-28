//! CAD Model Management, Associative Reload, Persistence (`D8`), and Read-Only Filtered
//! Generation (`D9`) 4-Driver Command Parity BDD Steps.

pub mod models_and_reload;
pub mod persistence_and_generation;

use crate::registry::StepRegistry;

/// Registers all D8/D9 model management, reload, persistence, and filtered generation steps.
pub fn register(reg: &mut StepRegistry) {
    models_and_reload::register(reg);
    persistence_and_generation::register(reg);
}
