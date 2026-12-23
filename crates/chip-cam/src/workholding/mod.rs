//! 3D Workholding fixtures, vises, toe/strap clamps, spoilboards, keep-out zones, and imported
//! fixture solids (`chip-cam`).
//!
//! All geometry is computed in exact `f64` millimeters in Setup WCS coordinates, producing
//! watertight [`TriMesh3D`] meshes with [`chip_bvh::FlatBvh`] spatial indexes and exact 2D XY
//! [`RegionSet2D`] keep-out footprints—strictly UI-agnostic with zero `egui`/`wgpu` dependencies.

mod catalog_mesh;
mod catalog_model;
mod mesh_gen;
mod model;
mod plate_grid;
#[cfg(test)]
mod tests_catalog;

pub use catalog_model::{
    Block123Layout, Block123Orientation, Block123Standard, InceptionJawMode,
    ParallelsElevationSummary, ParallelsPreset, ParallelsSpec, SetupBlock123Spec, VBlockAxis,
    VBlockSeatMode, VBlockSeatingSummary, VBlockSpec, VBlockStockProfile, VisePreset,
    VisePresetDims,
};

#[cfg(test)]
pub use mesh_gen::resolve_fixture_body;
pub use mesh_gen::{
    resolve_fixture_body_for_stock, resolve_fixture_body_with_plate_shift, resolve_setup_fixtures,
    resolve_setup_fixtures_parametric,
};
pub use model::{
    CLAMP_NOSE_OVERHANG_MARGIN_MM, FixtureBody, FixtureGridHoleKind, FixtureGridPattern,
    FixtureKind, FixturePlateClamp, FixturePlateGridOverlay, FixturePlatePin, FixturePlatePreset,
    FixtureZRef, GridCoord, ResolvedFixtureSolid, RotaryChuckKind, RotaryFixturePreset,
    RotaryJawOrientation, RotaryModulePlacement, RotaryModuleSpec, RotaryPresetDims, ViseClampAxis,
    ViseFixedSide, WorkholdingValidationIssue, WorkholdingValidationSeverity,
};
pub use plate_grid::{
    FixturePlateClampFootprint2D, FixturePlateSlotIssue, FixturePlateSlotIssueKind,
    grid_coord_to_xy_mm, hole_kind_at, nearest_grid_coord_of_kind, validate_fixture_plate_slots,
};
#[cfg(test)]
pub use plate_grid::{enumerate_plate_grid_holes, snap_xy_to_grid};

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
