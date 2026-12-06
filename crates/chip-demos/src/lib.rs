//! Built-in demo/tutorial project builders and unified [`SampleCatalog`] (`chip-demos`).

pub(crate) mod catalog;
mod feature_samples;
mod fixture_plate_flip;
mod milling_2d;
mod rotary_4axis;
mod showcase_samples;
mod surface_3d;
mod tutorials_2d;
mod tutorials_3d;
mod two_sided_vise;
mod undercut_deburr;

pub use catalog::{
    SAMPLE_CATALOG, SampleAssetKind, SampleBuildContext, SampleCatalog, SampleFocusHint, SampleId,
};
pub use feature_samples::*;
pub use fixture_plate_flip::*;
pub use milling_2d::*;
pub use rotary_4axis::*;
pub use showcase_samples::*;
pub use surface_3d::*;
pub use tutorials_2d::*;
pub use tutorials_3d::*;
pub use two_sided_vise::*;
pub use undercut_deburr::*;
