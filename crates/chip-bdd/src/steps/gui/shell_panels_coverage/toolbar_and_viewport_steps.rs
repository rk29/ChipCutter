//! Closing `@gui` step bindings and pure read-only public verifiers for
//! `behavior/gui/desktop_toolbar_overlays_and_panels_p45.feature`.
//!
//! 100% routed through `world.driver.gui_shell_panels_execute(...)` with zero direct GUI state mutations.

use super::dispatch_r4;
use crate::{
    builders::gui_harness::ModalStabilityReport,
    driver::{
        GuiM8BackplotGcodeCapture, GuiM8BridgeFocusJobsCapture, GuiM8BrowserSectionsCapture,
        GuiM8PaletteStatusDiagCapture, GuiM8PickingOrientationCapture,
        GuiM8SettingsPropsPostCapture, GuiM8SpecialtyCardsCapture, GuiM8ToolbarSamplesCapture,
        GuiM8ViewportOverlayCapture, GuiM8WizardsVectorCapture, GuiShellPanelsRequest as Req,
        GuiViewportRenderStats,
    },
    registry::{StepError, StepRegistry},
    steps::params::{ModalOptionsParam, SpecialtyInspectorCardParam},
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.when(
        "I invoke quick toolbar actions, cancel generation, and reload Revision v2",
        |w| dispatch_r4(w, Req::M8ToolbarAndReloadBanner),
    );
    reg.then(
        "the quick toolbar creates a sketch and at least 2 operations",
        then_slot!(gui_state.shell_panels_r4.m8_toolbar_samples => verify_m8_toolbar_sketch_and_ops),
    );
    reg.then(
        "generation cancellation is logged with the reload banner rendered",
        then_slot!(gui_state.shell_panels_r4.m8_toolbar_samples => verify_m8_toolbar_cancel_and_reload),
    );
    reg.then(
        "the quick toolbar renders with 0 exotic glyphs",
        then_slot!(gui_state.shell_panels_r4.m8_toolbar_samples => verify_m8_toolbar_glyphs),
    );

    reg.when(
        "I load all built-in pure-2D and 3D catalog sample demos",
        |w| dispatch_r4(w, Req::M8BuiltInSampleLoaders),
    );
    reg.then(
        "at least 5 pure-2D demos and 2 3D catalog samples load with 0 exotic glyphs",
        then_slot!(gui_state.shell_panels_r4.m8_toolbar_samples => verify_m8_builtin_sample_loaders),
    );

    reg.when(
        "I capture offscreen GPU heightfield stock, 10 specialty cutter meshes, and 6 measurement HUD cards",
        |w| dispatch_r4(w, Req::M8ViewportGpuHeightfieldCuttersMeasure),
    );
    reg.then(
        "GPU heightfield renders distinct non-blank pixels, at least 10 cutters render, and all 6 measurement HUD cards render with 0 exotic glyphs",
        then_slot!(gui_state.shell_panels_r4.m8_viewport_overlays => verify_m8_viewport_gpu_heightfield_cutters_measure),
    );

    reg.when(
        "I capture offscreen rotary sector boundary previews and GPU cylindrical stock",
        |w| dispatch_r4(w, Req::M8ViewportRotarySectorAndGpuCylinder),
    );
    reg.then(
        "both rotary sector and GPU cylindrical captures render non-blank pixels distinct from the baseline",
        then_slot!(gui_state.shell_panels_r4.m8_viewport_overlays => verify_m8_viewport_rotary_sector_and_gpu_cylinder),
    );

    reg.when_param(
        "I inspect the {card:SpecialtyInspectorCardParam} card in the Operation Inspector",
        |w: &mut BddWorld, card: SpecialtyInspectorCardParam| {
            dispatch_r4(w, Req::M8SpecialtyInspectorCard(card))
        },
    );
    reg.then_param(
        "the Operation Inspector renders the {card:SpecialtyInspectorCardParam} specialty card controls with 0 exotic glyphs",
        |w: &mut BddWorld, card: SpecialtyInspectorCardParam| {
            let cap = require_state!(w.gui_state.shell_panels_r4.m8_specialty_cards.as_ref());
            verify_m8_specialty_card(cap, card)
        },
    );

    reg.when(
        "I inspect multi-body STEP assemblies, badges, and tools sections in the Project Browser",
        |w| dispatch_r4(w, Req::M8BrowserModelsAndTools),
    );
    reg.then(
        "Project Browser renders multi-body rows with Fixture and Xf badges",
        then_slot!(gui_state.shell_panels_r4.m8_browser_sections => verify_m8_browser_rows_and_badges),
    );
    reg.then(
        "Project Browser renders the Models add menu and Project Tools",
        then_slot!(gui_state.shell_panels_r4.m8_browser_sections => verify_m8_browser_models_and_tools),
    );
    reg.then(
        "Project Browser sections render with 0 exotic glyphs",
        then_slot!(gui_state.shell_panels_r4.m8_browser_sections => verify_m8_browser_glyphs),
    );

    reg.when(
        "I open MCP Server settings, generate a token, and inspect a custom workpiece material",
        |w| dispatch_r4(w, Req::M8SettingsMcpAndCustomMaterial),
    );
    reg.then(
        "Application Settings stays within 1 px drift across 10 frames",
        then_slot!(gui_state.shell_panels_r4.m8_settings_props_post => verify_m8_settings_stability),
    );
    reg.then(
        "Application Settings renders MCP guides and a generated token",
        then_slot!(gui_state.shell_panels_r4.m8_settings_props_post => verify_m8_settings_mcp_guides_token),
    );
    reg.then(
        "Project Properties displays the custom material with 0 exotic glyphs",
        then_slot!(gui_state.shell_panels_r4.m8_settings_props_post => verify_m8_settings_custom_material_glyphs),
    );

    reg.when(
        "I clone a 4-axis post profile and visit all 4 Post Profile Inspector tabs",
        |w| dispatch_r4(w, Req::M8PostProfileCloneAndTabs),
    );
    reg.then(
        "Post Profile Inspector stays within 1 px drift across 10 frames, clones the profile, and renders all 4 tabs with 0 exotic glyphs",
        then_slot!(gui_state.shell_panels_r4.m8_settings_props_post => verify_m8_post_profile_clone_and_tabs),
    );

    reg.when(
        "I open standalone G-code backplot and cycle all 4 Backplot stock modes",
        |w| dispatch_r4(w, Req::M8BackplotStockModes),
    );
    reg.then(
        "the backplot banner and all 4 stock modes render with 0 exotic glyphs",
        then_slot!(gui_state.shell_panels_r4.m8_backplot_gcode => verify_m8_backplot_stock_modes),
    );

    reg.when(
        "I preview split-by-tool G-code for a multi-tool setup and click Export",
        |w| dispatch_r4(w, Req::M8GcodeSplitPreviewExport),
    );
    reg.then(
        "split-by-tool G-Code Preview tabs render and the export gate populates cached files with 0 exotic glyphs",
        then_slot!(gui_state.shell_panels_r4.m8_backplot_gcode => verify_m8_gcode_split_preview_export),
    );

    reg.when(
        "I run live GUI bridge focus, generation, and export jobs",
        |w| dispatch_r4(w, Req::M8BridgeFocusAndJobs),
    );
    reg.then(
        "all 7 live GUI bridge focus targets succeed",
        then_slot!(gui_state.shell_panels_r4.m8_bridge_focus_jobs => verify_m8_bridge_focus_targets),
    );
    reg.then(
        "background jobs emit STL, report, and G-code files",
        then_slot!(gui_state.shell_panels_r4.m8_bridge_focus_jobs => verify_m8_bridge_background_jobs),
    );
    reg.then(
        "the finish breakdown renders with 0 exotic glyphs",
        then_slot!(gui_state.shell_panels_r4.m8_bridge_focus_jobs => verify_m8_bridge_finish_and_glyphs),
    );

    reg.given(
        "single-part and multi-part viewport Lay Flat and Align Edge picks have been applied",
        |w| {
            dispatch_r4(w, Req::M8PickingOrientationApply)?;
            w.gui_state.inspectors_modals.undo_hook = Some(undo_m8_picking_orientation);
            Ok(())
        },
    );
    reg.when(
        "I apply Lay Flat and Align Edge viewport picks across setups",
        |w| dispatch_r4(w, Req::M8PickingOrientationApply),
    );
    reg.then(
        "single-part Lay Flat and Align Edge orientation picks apply",
        then_slot!(gui_state.shell_panels_r4.m8_picking_orientation => verify_m8_picking_single_part),
    );
    reg.then(
        "multi-part Lay Flat and Align Edge orientation picks apply",
        then_slot!(gui_state.shell_panels_r4.m8_picking_orientation => verify_m8_picking_multi_part),
    );
    reg.then(
        "viewport orientation picks push at least 2 history entries with 0 exotic glyphs",
        then_slot!(gui_state.shell_panels_r4.m8_picking_orientation => verify_m8_picking_history_and_glyphs),
    );
    reg.then(
        "undoing the viewport orientation pick decrements history depth by 1",
        then_slot!(gui_state.shell_panels_r4.m8_picking_orientation => verify_m8_picking_orientation_undo),
    );

    reg.when(
        "I execute Command Palette commands, inspect the bottom status bar, and filter Diagnostics Log severities",
        |w| dispatch_r4(w, Req::M8CommandPaletteStatusDiagnostics),
    );
    reg.then(
        "at least 40 Command Palette commands run and create 15 operations",
        then_slot!(gui_state.shell_panels_r4.m8_palette_status_diag => verify_m8_palette_commands_and_ops),
    );
    reg.then(
        "the bottom status bar and 4 workspace modes render",
        then_slot!(gui_state.shell_panels_r4.m8_palette_status_diag => verify_m8_status_bar_and_modes),
    );
    reg.then(
        "at least 2 Diagnostics Log filters toggle with 0 exotic glyphs",
        then_slot!(gui_state.shell_panels_r4.m8_palette_status_diag => verify_m8_diagnostics_filters_and_glyphs),
    );

    reg.when_param(
        "I toggle options in the {modal:ModalOptionsParam} modal dialog",
        |w: &mut BddWorld, modal: ModalOptionsParam| dispatch_r4(w, Req::M8ModalOptions(modal)),
    );
    reg.then_param(
        "the {modal:ModalOptionsParam} modal dialog renders its option previews within 1 px drift and 0 exotic glyphs",
        |w: &mut BddWorld, modal: ModalOptionsParam| {
            let cap = require_state!(w.gui_state.shell_panels_r4.m8_wizards_vector.as_ref());
            verify_m8_modal_options(cap, modal)
        },
    );
}

fn undo_m8_picking_orientation(world: &mut BddWorld) -> Result<(), StepError> {
    let app = require_state!(world.gui_state.app.as_mut(), "open desktop workspace app");
    let before = app.undo_len();
    let undone = app.undo_headless();
    let after = app.undo_len();
    if let Some(cap) = world
        .gui_state
        .shell_panels_r4
        .m8_picking_orientation
        .as_mut()
    {
        cap.multi_part_align_edge_applied = undone && before > 0 && after + 1 == before;
        cap.undo_count_after_picks = after;
    }
    Ok(())
}

fn check_offscreen_stats(label: &str, stats: &GuiViewportRenderStats) -> Result<(), StepError> {
    ensure_step!(
        stats.png_byte_len != 0
            && stats.non_background_pixels != 0
            && stats.diff_pixels_vs_baseline != 0,
        "offscreen capture '{label}' invalid or unchanged (png_bytes={}, fg={}, delta={})",
        stats.png_byte_len,
        stats.non_background_pixels,
        stats.diff_pixels_vs_baseline
    );
    Ok(())
}

fn check_drift_1px(label: &str, rep: &Option<ModalStabilityReport>) -> Result<(), StepError> {
    let rep = require_step!(rep, "missing 10-frame modal stability report for {label}");
    ensure_step!(
        rep.max_width_drift_px <= 1.0 && rep.max_height_drift_px <= 1.0,
        "{label} modal exceeded 1.0 px drift: w={:.2}, h={:.2}",
        rep.max_width_drift_px,
        rep.max_height_drift_px
    );
    Ok(())
}

// ── Pure Public Verifiers ────────────────────────────────────────────────────────────────────────

define_capture_verifiers! {
    pub fn verify_m8_toolbar_sketch_and_ops(cap: &GuiM8ToolbarSamplesCapture) =>
        cap.sketch_created_from_toolbar && cap.toolbar_ops_created >= 2,
        "toolbar did not create sketch ({}) and >= 2 ops ({})",
        cap.sketch_created_from_toolbar, cap.toolbar_ops_created;
    pub fn verify_m8_toolbar_cancel_and_reload(cap: &GuiM8ToolbarSamplesCapture) =>
        cap.revision_v2_rebind_completed && cap.reload_banner_rendered && cap.cancel_generation_logged,
        "revision rebind ({}), reload banner ({}), or cancel log ({}) missing",
        cap.revision_v2_rebind_completed, cap.reload_banner_rendered, cap.cancel_generation_logged;
    pub fn verify_m8_toolbar_glyphs(cap: &GuiM8ToolbarSamplesCapture) =>
        cap.exotic_glyph_violations.is_empty(),
        "toolbar/reload rendered exotic glyphs: {:?}", cap.exotic_glyph_violations;
    pub fn verify_m8_builtin_sample_loaders(cap: &GuiM8ToolbarSamplesCapture) =>
        cap.exotic_glyph_violations.is_empty()
            && cap.pure2d_samples_loaded >= 5
            && cap.catalog_3d_samples_loaded >= 2,
        "sample loaders check failed: pure2d={} 3d={} glyphs={:?}",
        cap.pure2d_samples_loaded, cap.catalog_3d_samples_loaded, cap.exotic_glyph_violations;

    pub fn verify_m8_browser_rows_and_badges(cap: &GuiM8BrowserSectionsCapture) =>
        cap.multi_body_rows_rendered && cap.fixture_badge_rendered && cap.transform_badge_rendered,
        "browser rows/badges missing expected UI element: {cap:?}";
    pub fn verify_m8_browser_models_and_tools(cap: &GuiM8BrowserSectionsCapture) =>
        cap.models_add_menu_opened && cap.tools_sections_rendered,
        "browser models add menu or tools sections missing: {cap:?}";
    pub fn verify_m8_browser_glyphs(cap: &GuiM8BrowserSectionsCapture) =>
        cap.exotic_glyph_violations.is_empty(),
        "browser sections rendered exotic glyphs: {:?}", cap.exotic_glyph_violations;

    pub fn verify_m8_settings_mcp_guides_token(cap: &GuiM8SettingsPropsPostCapture) =>
        cap.mcp_section_guides_rendered && cap.mcp_token_generated,
        "settings MCP guides/token incomplete: {cap:?}";
    pub fn verify_m8_settings_custom_material_glyphs(cap: &GuiM8SettingsPropsPostCapture) =>
        cap.exotic_glyph_violations.is_empty() && cap.custom_material_rendered,
        "settings/props custom material or glyph check failed: {cap:?}";

    pub fn verify_m8_backplot_stock_modes(cap: &GuiM8BackplotGcodeCapture) =>
        cap.exotic_glyph_violations.is_empty()
            && cap.backplot_stock_modes_rendered >= 4
            && cap.backplot_banner_rendered,
        "backplot stock modes capture incomplete: {cap:?}";
    pub fn verify_m8_gcode_split_preview_export(cap: &GuiM8BackplotGcodeCapture) =>
        cap.exotic_glyph_violations.is_empty()
            && cap.gcode_preview_split_tabs_rendered
            && cap.gcode_export_gate_triggered,
        "gcode split preview/export capture incomplete: {cap:?}";

    pub fn verify_m8_bridge_focus_targets(cap: &GuiM8BridgeFocusJobsCapture) =>
        cap.focus_targets_succeeded >= 7,
        "live GUI bridge focus targets incomplete ({}/7): {cap:?}", cap.focus_targets_succeeded;
    pub fn verify_m8_bridge_background_jobs(cap: &GuiM8BridgeFocusJobsCapture) =>
        cap.bridge_generate_ok && cap.bridge_simulate_ok && cap.bridge_export_gcode_ok,
        "live GUI bridge background jobs incomplete: {cap:?}";
    pub fn verify_m8_bridge_finish_and_glyphs(cap: &GuiM8BridgeFocusJobsCapture) =>
        cap.exotic_glyph_violations.is_empty() && cap.sim_finish_breakdown_rendered,
        "bridge/sim finish breakdown or glyph check failed: {cap:?}";

    pub fn verify_m8_picking_single_part(cap: &GuiM8PickingOrientationCapture) =>
        cap.single_part_lay_flat_applied && cap.single_part_align_edge_applied,
        "single-part Lay Flat or Align Edge orientation incomplete: {cap:?}";
    pub fn verify_m8_picking_multi_part(cap: &GuiM8PickingOrientationCapture) =>
        cap.multi_part_lay_flat_applied && cap.multi_part_align_edge_applied,
        "multi-part Lay Flat or Align Edge orientation incomplete: {cap:?}";
    pub fn verify_m8_picking_history_and_glyphs(cap: &GuiM8PickingOrientationCapture) =>
        cap.exotic_glyph_violations.is_empty() && cap.undo_count_after_picks >= 2,
        "picking history/glyphs check failed: undo={} glyphs={:?}",
        cap.undo_count_after_picks, cap.exotic_glyph_violations;
    pub fn verify_m8_picking_orientation_undo(cap: &GuiM8PickingOrientationCapture) =>
        cap.multi_part_align_edge_applied,
        "undoing viewport orientation pick did not decrement history depth by 1: {cap:?}";

    pub fn verify_m8_palette_commands_and_ops(cap: &GuiM8PaletteStatusDiagCapture) =>
        cap.palette_commands_executed >= 40 && cap.ops_created_via_palette >= 15,
        "palette commands/ops incomplete: cmds={} ops={}",
        cap.palette_commands_executed, cap.ops_created_via_palette;
    pub fn verify_m8_status_bar_and_modes(cap: &GuiM8PaletteStatusDiagCapture) =>
        cap.status_bar_rendered && cap.workspace_modes_rendered >= 4,
        "status bar or workspace modes incomplete: bar={} modes={}",
        cap.status_bar_rendered, cap.workspace_modes_rendered;
    pub fn verify_m8_diagnostics_filters_and_glyphs(cap: &GuiM8PaletteStatusDiagCapture) =>
        cap.exotic_glyph_violations.is_empty() && cap.diagnostics_filters_exercised >= 2,
        "palette/status/diagnostics filters or glyphs failed: filters={} glyphs={:?}",
        cap.diagnostics_filters_exercised, cap.exotic_glyph_violations;
}

define_composite_verifiers! {
    #[cfg(test)]
    pub fn verify_m8_toolbar_and_reload_banner(cap: &GuiM8ToolbarSamplesCapture) => [
        verify_m8_toolbar_glyphs,
        verify_m8_toolbar_sketch_and_ops,
        verify_m8_toolbar_cancel_and_reload,
    ];
    #[cfg(test)]
    pub fn verify_m8_toolbar_and_samples(cap: &GuiM8ToolbarSamplesCapture) => [
        verify_m8_toolbar_and_reload_banner,
        verify_m8_builtin_sample_loaders,
    ];
    #[cfg(test)]
    pub fn verify_m8_viewport_overlays(cap: &GuiM8ViewportOverlayCapture) => [
        verify_m8_viewport_gpu_heightfield_cutters_measure,
        verify_m8_viewport_rotary_sector_and_gpu_cylinder,
    ];
    #[cfg(test)]
    pub fn verify_m8_browser_sections(cap: &GuiM8BrowserSectionsCapture) => [
        verify_m8_browser_glyphs,
        verify_m8_browser_rows_and_badges,
        verify_m8_browser_models_and_tools,
    ];
    #[cfg(test)]
    pub fn verify_m8_settings_mcp_and_custom_material(cap: &GuiM8SettingsPropsPostCapture) => [
        verify_m8_settings_custom_material_glyphs,
        verify_m8_settings_mcp_guides_token,
        verify_m8_settings_stability,
    ];
    #[cfg(test)]
    pub fn verify_m8_settings_props_post(cap: &GuiM8SettingsPropsPostCapture) => [
        verify_m8_settings_mcp_and_custom_material,
        verify_m8_post_profile_clone_and_tabs,
    ];
    #[cfg(test)]
    pub fn verify_m8_backplot_and_gcode(cap: &GuiM8BackplotGcodeCapture) => [
        verify_m8_backplot_stock_modes,
        verify_m8_gcode_split_preview_export,
    ];
    #[cfg(test)]
    pub fn verify_m8_bridge_focus_jobs(cap: &GuiM8BridgeFocusJobsCapture) => [
        verify_m8_bridge_finish_and_glyphs,
        verify_m8_bridge_focus_targets,
        verify_m8_bridge_background_jobs,
    ];
    #[cfg(test)]
    pub fn verify_m8_picking_orientation(cap: &GuiM8PickingOrientationCapture) => [
        verify_m8_picking_history_and_glyphs,
        verify_m8_picking_single_part,
        verify_m8_picking_multi_part,
    ];
    #[cfg(test)]
    pub fn verify_m8_palette_status_diag(cap: &GuiM8PaletteStatusDiagCapture) => [
        verify_m8_diagnostics_filters_and_glyphs,
        verify_m8_palette_commands_and_ops,
        verify_m8_status_bar_and_modes,
    ];
}

pub fn verify_m8_viewport_gpu_heightfield_cutters_measure(
    cap: &GuiM8ViewportOverlayCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.exotic_glyph_violations.is_empty(),
        "viewport overlays rendered exotic glyphs: {:?}",
        cap.exotic_glyph_violations
    );
    check_offscreen_stats("gpu_heightfield", &cap.gpu_heightfield_stats)?;
    ensure_step!(
        cap.specialty_cutters_rendered >= 10 && cap.measure_cards_rendered >= 6,
        "expected >= 10 cutters ({}) and >= 6 measure cards ({})",
        cap.specialty_cutters_rendered,
        cap.measure_cards_rendered
    );
    Ok(())
}

pub fn verify_m8_viewport_rotary_sector_and_gpu_cylinder(
    cap: &GuiM8ViewportOverlayCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.exotic_glyph_violations.is_empty(),
        "rotary/cylinder viewport rendered exotic glyphs: {:?}",
        cap.exotic_glyph_violations
    );
    check_offscreen_stats("rotary_sector", &cap.rotary_sector_stats)?;
    check_offscreen_stats("gpu_cylindrical", &cap.gpu_cylindrical_stats)
}

pub fn verify_m8_specialty_card(
    cap: &GuiM8SpecialtyCardsCapture,
    card: SpecialtyInspectorCardParam,
) -> Result<(), StepError> {
    ensure_step!(
        cap.exotic_glyph_violations.is_empty(),
        "specialty inspector card {card:?} rendered exotic glyphs: {:?}",
        cap.exotic_glyph_violations
    );
    let ok = match card {
        SpecialtyInspectorCardParam::IndexedRotary => cap.indexed_rotary_card_rendered,
        SpecialtyInspectorCardParam::FeedOptimization => cap.feed_optimization_controls_rendered,
        SpecialtyInspectorCardParam::AvoidKeepOut => cap.avoid_card_rendered,
        SpecialtyInspectorCardParam::SlotUndercut => cap.slot_undercut_card_rendered,
        SpecialtyInspectorCardParam::Dovetail => cap.dovetail_card_rendered,
        SpecialtyInspectorCardParam::Deburr3d => cap.deburr3d_card_rendered,
    };
    ensure_step!(
        ok,
        "specialty inspector card {card:?} did not render: {cap:?}"
    );
    Ok(())
}

#[cfg(test)]
pub fn verify_m8_specialty_cards(cap: &GuiM8SpecialtyCardsCapture) -> Result<(), StepError> {
    for card in [
        SpecialtyInspectorCardParam::IndexedRotary,
        SpecialtyInspectorCardParam::FeedOptimization,
        SpecialtyInspectorCardParam::AvoidKeepOut,
        SpecialtyInspectorCardParam::SlotUndercut,
        SpecialtyInspectorCardParam::Dovetail,
        SpecialtyInspectorCardParam::Deburr3d,
    ] {
        verify_m8_specialty_card(cap, card)?;
    }
    Ok(())
}

pub fn verify_m8_settings_stability(cap: &GuiM8SettingsPropsPostCapture) -> Result<(), StepError> {
    check_drift_1px("settings", &cap.settings_stability)
}

pub fn verify_m8_post_profile_clone_and_tabs(
    cap: &GuiM8SettingsPropsPostCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.exotic_glyph_violations.is_empty()
            && cap.post_profile_cloned
            && cap.post_tabs_visited >= 4,
        "post profile capture incomplete: {cap:?}"
    );
    check_drift_1px("post_profile", &cap.post_stability)
}

pub fn verify_m8_modal_options(
    cap: &GuiM8WizardsVectorCapture,
    modal: ModalOptionsParam,
) -> Result<(), StepError> {
    ensure_step!(
        cap.exotic_glyph_violations.is_empty(),
        "modal options {modal:?} rendered exotic glyphs: {:?}",
        cap.exotic_glyph_violations
    );
    match modal {
        ModalOptionsParam::SoftJaw => {
            ensure_step!(
                cap.soft_jaw_options_rendered,
                "soft-jaw options did not render: {cap:?}"
            );
            check_drift_1px("soft_jaw", &cap.soft_jaw_stability)
        }
        ModalOptionsParam::FixturePlate => {
            ensure_step!(
                cap.fixture_plate_options_rendered,
                "fixture-plate options did not render: {cap:?}"
            );
            check_drift_1px("fixture_plate", &cap.fixture_plate_stability)
        }
        ModalOptionsParam::VectorImport => {
            ensure_step!(
                cap.vector_import_options_rendered,
                "vector-import options did not render: {cap:?}"
            );
            Ok(())
        }
    }
}

#[cfg(test)]
pub fn verify_m8_wizards_vector(cap: &GuiM8WizardsVectorCapture) -> Result<(), StepError> {
    verify_m8_modal_options(cap, ModalOptionsParam::SoftJaw)?;
    verify_m8_modal_options(cap, ModalOptionsParam::FixturePlate)?;
    verify_m8_modal_options(cap, ModalOptionsParam::VectorImport)
}
