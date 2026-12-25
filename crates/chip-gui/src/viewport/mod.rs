pub mod gizmos;
mod gpu_types;
pub mod highlight;
pub mod overlays;
pub mod pipeline;
pub mod scene_builders;
#[cfg(feature = "gpu-compute")]
pub(crate) mod sim_gpu_render;
pub mod stock_caliper_overlay;
pub mod tool_mesh;
pub mod toolpath_instances;

pub use highlight::{
    FixtureVisualMesh, HighlightState, MeasureSourceMode, MeasureToolState, ProbedPinDatumVisual,
    SimStockRenderSource, SketchLayerVisual, StockCaliperMode, StockCaliperState,
    ToolpathRenderEntry, ZPlaneVisual,
};
pub use overlays::{
    GuidanceHudAction, MeasureCardAction, ViewportHudAction, Wcs27PtOverlayTarget,
    draw_measure_hover_label, draw_measure_readout_card, draw_part_gizmo_drag_hud,
    draw_probed_pin_callout_overlay, draw_reach_legend_overlay, draw_sim_heatmap_legend_overlay,
    draw_view_cube_overlay, draw_viewport_bottom_hud, draw_viewport_guidance_hud,
    draw_wcs_origin_27pt_overlay,
};
pub use pipeline::{
    ViewportRenderer, encode_rgba_to_png, render_offscreen_rgba_headless,
    render_offscreen_rgba_on_device,
};
#[cfg(feature = "gpu-compute")]
pub use sim_gpu_render::GpuStockRenderHandle;
pub use stock_caliper_overlay::{StockCaliperOverlayAction, draw_stock_caliper_overlay_card};
pub use tool_mesh::{SimToolMesh, build_cutter_assembly_mesh};
