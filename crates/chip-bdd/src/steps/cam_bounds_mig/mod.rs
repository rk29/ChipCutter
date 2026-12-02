//! Migrated BDD steps for 2.5D/3D Machining Boundaries, Overhang & Reach Protection,
//! and Undercut / 3D Deburr / Thread-Milling Verification (`Rule 1`–`Rule 7`).
//!
//! Zero `unsafe`, zero `.unwrap()`, zero `.expect()` across all step implementations and
//! negative assertion unit tests.

mod bounds_25d;
mod bounds_3d_regions;
mod bounds_3d_silhouette;
mod geometry;
mod overhang_clearance;
mod state;
mod undercut_thread_sim;
mod verify;

use crate::registry::StepRegistry;

pub use state::CamBoundsMigState;
pub use verify::*;

/// Registers all migrated boundary, overhang, and undercut/thread-verification BDD steps.
pub fn register(reg: &mut StepRegistry) {
    bounds_3d_silhouette::register(reg);
    bounds_3d_regions::register(reg);
    bounds_25d::register(reg);
    overhang_clearance::register(reg);
    undercut_thread_sim::register(reg);
}
