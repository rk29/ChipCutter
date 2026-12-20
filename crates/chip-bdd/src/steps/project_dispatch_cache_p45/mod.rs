//! Modular `chip-project` BDD steps (`behavior/project/background_dispatch_cache_and_validation.feature`):
//! - `cache.rs`: Background `JobDispatcher` generation, cancellation, selective cache reuse & keep-out regeneration
//! - `backplot.rs`: Standalone backplot explicit stock/tool-library bindings, machine limit warnings & rotary auto-fit
//! - `validation.rs`: Single-fault validation rules, pure-2D reordering, batch G-code export & keep-out/plate edits

mod backplot;
mod cache;
mod validation;

use std::sync::Arc;

use chip_cam::GeneratedToolpath;

pub use backplot::{BackplotBindingObservation, BackplotMachineLimitsObservation};
#[cfg(test)]
pub use backplot::{
    verify_backplot_explicit_stock_and_tool_library, verify_backplot_machine_warnings,
    verify_backplot_machine_warnings_and_rotary_autofit, verify_backplot_rotary_autofit,
    verify_backplot_single_stock_binding,
};
pub use cache::SelectiveRegenObservation;
#[cfg(test)]
pub use cache::{
    CachedOpSnapshot, verify_background_cancel_clean, verify_background_generation_completed,
    verify_keepout_regenerated_affected_ops, verify_selective_single_op_cache_reuse,
};
pub use validation::{
    BatchExportObservation, KeepoutPlateMutationObservation, Pure2DReorderObservation,
};
#[cfg(test)]
pub use validation::{
    verify_batch_export_all_setups, verify_detached_shared_keepout_unlinked,
    verify_fixture_plate_hardware_mutations, verify_keepout_and_plate_mutations,
    verify_keepout_promote_and_detach, verify_op_links_promoted_shared_keepout,
    verify_op_restores_local_keepout_selections, verify_plate_clamp_yaw,
    verify_plate_datum_pin_protrusion, verify_plate_stop_pin_absent,
    verify_promoted_shared_keepout_present, verify_pure_2d_reordered_sequence,
    verify_validation_fault_reported,
};

use crate::{
    driver::{DriverBackgroundCancelOutcome, DriverBackgroundGenOutcome},
    registry::StepRegistry,
};

/// Scenario state for `behavior/project/background_dispatch_cache_and_validation.feature`.
#[derive(Debug, Clone, Default)]
pub struct ProjectDispatchCacheP45State {
    pub bg_gen_outcome: Option<DriverBackgroundGenOutcome>,
    pub bg_cancel_outcome: Option<DriverBackgroundCancelOutcome>,
    pub bg_cancel_prior_op0_tp: Option<Arc<GeneratedToolpath>>,
    pub selective_regen: Option<SelectiveRegenObservation>,
    pub backplot_binding: Option<BackplotBindingObservation>,
    pub pure_2d_reorder: Option<Pure2DReorderObservation>,
    pub batch_export: Option<BatchExportObservation>,
    pub backplot_machine_limits: Option<BackplotMachineLimitsObservation>,
    pub keepout_plate_mutation: Option<KeepoutPlateMutationObservation>,
}

/// Registers all project dispatch, cache, validation, backplot binding, and pure-2D steps.
pub fn register(reg: &mut StepRegistry) {
    cache::register(reg);
    backplot::register(reg);
    validation::register(reg);
}
