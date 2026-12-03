//! Desktop GUI crate for ChipCutter (`eframe` + `wgpu` + `egui_tiles`).

pub mod app;
pub(crate) mod camera;
pub mod capture;
pub(crate) mod layout;
pub mod panels;
pub mod prefs;
pub mod theme;
pub(crate) mod viewport;
pub(crate) mod widgets;

pub use viewport::ViewportRenderer;
pub use widgets::ExpressionInput;
