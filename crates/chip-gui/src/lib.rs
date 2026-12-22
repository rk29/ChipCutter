//! Desktop GUI crate for ChipCutter (`eframe` + `wgpu` + `egui_tiles`).

pub mod app;
pub mod camera;
pub mod capture;
pub(crate) mod layout;
pub mod panels;
pub mod prefs;
pub mod theme;
pub(crate) mod viewport;
pub(crate) mod widgets;

pub use layout::{WorkspaceLayoutShares, WorkspacePane};
pub use viewport::gizmos::{
    PartGizmoMode, PartGizmoPivotMode, PartTransformGizmoState, gizmo_arm_length_mm,
    part_transform::GizmoHandle,
};
pub use viewport::{SimToolMesh, ViewportRenderer, build_cutter_assembly_mesh, encode_rgba_to_png};
pub use widgets::ExpressionInput;
