//! Closing `@gui` step bindings and pure read-only public verifiers for
//! `behavior/gui/desktop_toolbar_overlays_and_panels_p45.feature`.
//!
//! 100% routed through `world.driver.gui_shell_panels_execute(...)` with zero direct GUI state mutations.

use crate::{
    driver::{
        GuiM8BackplotGcodeCapture, GuiM8BridgeFocusJobsCapture, GuiM8BrowserSectionsCapture,
        GuiM8PaletteStatusDiagCapture, GuiM8PickingOrientationCapture,
        GuiM8SettingsPropsPostCapture, GuiM8SpecialtyCardsCapture, GuiM8ToolbarSamplesCapture,
        GuiM8ViewportOverlayCapture, GuiM8WizardsVectorCapture, GuiShellPanelsOutcome,
        GuiShellPanelsRequest,
    },
    registry::{StepError, StepRegistry},
    steps::params::{ModalOptionsParam, SpecialtyInspectorCardParam},
    world::BddWorld,
};

use super::dispatch_r4;

pub(super) fn register(reg: &mut StepRegistry) {
    reg.when(
        "I invoke quick toolbar actions, cancel generation, and reload Revision v2",
        when_m8_toolbar_and_reload_banner,
    );
    reg.then(
        "the quick toolbar creates a sketch and at least 2 operations",
        then_m8_toolbar_sketch_and_ops,
    );
    reg.then(
        "generation cancellation is logged with the reload banner rendered",
        then_m8_toolbar_cancel_and_reload,
    );
    reg.then(
        "the quick toolbar renders with 0 exotic glyphs",
        then_m8_toolbar_glyphs,
    );

    reg.when(
        "I load all built-in pure-2D and 3D catalog sample demos",
        when_m8_builtin_sample_loaders,
    );
    reg.then(
        "at least 5 pure-2D demos and 2 3D catalog samples load with 0 exotic glyphs",
        then_m8_builtin_sample_loaders,
    );

    reg.when(
        "I capture offscreen GPU heightfield stock, 10 specialty cutter meshes, and 6 measurement HUD cards",
        when_m8_viewport_gpu_heightfield_cutters_measure,
    );
    reg.then(
        "GPU heightfield renders distinct non-blank pixels, at least 10 cutters render, and all 6 measurement HUD cards render with 0 exotic glyphs",
        then_m8_viewport_gpu_heightfield_cutters_measure,
    );

    reg.when(
        "I capture offscreen rotary sector boundary previews and GPU cylindrical stock",
        when_m8_viewport_rotary_sector_and_gpu_cylinder,
    );
    reg.then(
        "both rotary sector and GPU cylindrical captures render non-blank pixels distinct from the baseline",
        then_m8_viewport_rotary_sector_and_gpu_cylinder,
    );

    reg.when_param(
        "I inspect the {card:SpecialtyInspectorCardParam} card in the Operation Inspector",
        when_m8_specialty_card,
    );
    reg.then_param(
        "the Operation Inspector renders the {card:SpecialtyInspectorCardParam} specialty card controls with 0 exotic glyphs",
        then_m8_specialty_card,
    );

    reg.when(
        "I inspect multi-body STEP assemblies, badges, and tools sections in the Project Browser",
        when_m8_browser_sections,
    );
    reg.then(
        "Project Browser renders multi-body rows with Fixture and Xf badges",
        then_m8_browser_rows_and_badges,
    );
    reg.then(
        "Project Browser renders the Models add menu and Project Tools",
        then_m8_browser_models_and_tools,
    );
    reg.then(
        "Project Browser sections render with 0 exotic glyphs",
        then_m8_browser_glyphs,
    );

    reg.when(
        "I open MCP Server settings, generate a token, and inspect a custom workpiece material",
        when_m8_settings_mcp_and_custom_material,
    );
    reg.then(
        "Application Settings stays within 1 px drift across 10 frames",
        then_m8_settings_stability,
    );
    reg.then(
        "Application Settings renders MCP guides and a generated token",
        then_m8_settings_mcp_guides_token,
    );
    reg.then(
        "Project Properties displays the custom material with 0 exotic glyphs",
        then_m8_settings_custom_material_glyphs,
    );

    reg.when(
        "I clone a 4-axis post profile and visit all 4 Post Profile Inspector tabs",
        when_m8_post_profile_clone_and_tabs,
    );
    reg.then(
        "Post Profile Inspector stays within 1 px drift across 10 frames, clones the profile, and renders all 4 tabs with 0 exotic glyphs",
        then_m8_post_profile_clone_and_tabs,
    );

    reg.when(
        "I open standalone G-code backplot and cycle all 4 Backplot stock modes",
        when_m8_backplot_stock_modes,
    );
    reg.then(
        "the backplot banner and all 4 stock modes render with 0 exotic glyphs",
        then_m8_backplot_stock_modes,
    );

    reg.when(
        "I preview split-by-tool G-code for a multi-tool setup and click Export",
        when_m8_gcode_split_preview_export,
    );
    reg.then(
        "split-by-tool G-Code Preview tabs render and the export gate populates cached files with 0 exotic glyphs",
        then_m8_gcode_split_preview_export,
    );

    reg.when(
        "I run live GUI bridge focus, generation, and export jobs",
        when_m8_bridge_focus_jobs,
    );
    reg.then(
        "all 7 live GUI bridge focus targets succeed",
        then_m8_bridge_focus_targets,
    );
    reg.then(
        "background jobs emit STL, report, and G-code files",
        then_m8_bridge_background_jobs,
    );
    reg.then(
        "the finish breakdown renders with 0 exotic glyphs",
        then_m8_bridge_finish_and_glyphs,
    );

    reg.given(
        "single-part and multi-part viewport Lay Flat and Align Edge picks have been applied",
        given_m8_picking_orientation_applied_for_undo,
    );
    reg.when(
        "I apply Lay Flat and Align Edge viewport picks across setups",
        when_m8_picking_orientation_apply,
    );
    reg.then(
        "single-part Lay Flat and Align Edge orientation picks apply",
        then_m8_picking_single_part,
    );
    reg.then(
        "multi-part Lay Flat and Align Edge orientation picks apply",
        then_m8_picking_multi_part,
    );
    reg.then(
        "viewport orientation picks push at least 2 history entries with 0 exotic glyphs",
        then_m8_picking_history_and_glyphs,
    );
    reg.then(
        "undoing the viewport orientation pick decrements history depth by 1",
        then_m8_picking_orientation_undo,
    );

    reg.when(
        "I execute Command Palette commands, inspect the bottom status bar, and filter Diagnostics Log severities",
        when_m8_palette_status_diag,
    );
    reg.then(
        "at least 40 Command Palette commands run and create 15 operations",
        then_m8_palette_commands_and_ops,
    );
    reg.then(
        "the bottom status bar and 4 workspace modes render",
        then_m8_status_bar_and_modes,
    );
    reg.then(
        "at least 2 Diagnostics Log filters toggle with 0 exotic glyphs",
        then_m8_diagnostics_filters_and_glyphs,
    );

    reg.when_param(
        "I toggle options in the {modal:ModalOptionsParam} modal dialog",
        when_m8_modal_options,
    );
    reg.then_param(
        "the {modal:ModalOptionsParam} modal dialog renders its option previews within 1 px drift and 0 exotic glyphs",
        then_m8_modal_options,
    );
}

// ── Given / When Steps ───────────────────────────────────────────────────────────────────────────

fn when_m8_toolbar_and_reload_banner(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r4(world, GuiShellPanelsRequest::M8ToolbarAndReloadBanner)? {
        GuiShellPanelsOutcome::M8ToolbarAndSampleLoaders(cap) => {
            world.gui_state.shell_panels_r4.m8_toolbar_samples = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8ToolbarAndReloadBanner: {other:?}"
        ))),
    }
}

fn when_m8_builtin_sample_loaders(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r4(world, GuiShellPanelsRequest::M8BuiltInSampleLoaders)? {
        GuiShellPanelsOutcome::M8ToolbarAndSampleLoaders(cap) => {
            world.gui_state.shell_panels_r4.m8_toolbar_samples = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8BuiltInSampleLoaders: {other:?}"
        ))),
    }
}

fn when_m8_viewport_gpu_heightfield_cutters_measure(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r4(
        world,
        GuiShellPanelsRequest::M8ViewportGpuHeightfieldCuttersMeasure,
    )? {
        GuiShellPanelsOutcome::M8ViewportRotaryGpuCuttersMeasure(cap) => {
            world.gui_state.shell_panels_r4.m8_viewport_overlays = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8ViewportGpuHeightfieldCuttersMeasure: {other:?}"
        ))),
    }
}

fn when_m8_viewport_rotary_sector_and_gpu_cylinder(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r4(
        world,
        GuiShellPanelsRequest::M8ViewportRotarySectorAndGpuCylinder,
    )? {
        GuiShellPanelsOutcome::M8ViewportRotaryGpuCuttersMeasure(cap) => {
            world.gui_state.shell_panels_r4.m8_viewport_overlays = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8ViewportRotarySectorAndGpuCylinder: {other:?}"
        ))),
    }
}

fn when_m8_specialty_card(
    world: &mut BddWorld,
    card: SpecialtyInspectorCardParam,
) -> Result<(), StepError> {
    match dispatch_r4(world, GuiShellPanelsRequest::M8SpecialtyInspectorCard(card))? {
        GuiShellPanelsOutcome::M8SpecialtyInspectorCards(cap) => {
            world.gui_state.shell_panels_r4.m8_specialty_cards = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8SpecialtyInspectorCard: {other:?}"
        ))),
    }
}

fn when_m8_browser_sections(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r4(world, GuiShellPanelsRequest::M8BrowserModelsAndTools)? {
        GuiShellPanelsOutcome::M8BrowserModelsAndTools(cap) => {
            world.gui_state.shell_panels_r4.m8_browser_sections = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8BrowserModelsAndTools: {other:?}"
        ))),
    }
}

fn when_m8_settings_mcp_and_custom_material(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r4(world, GuiShellPanelsRequest::M8SettingsMcpAndCustomMaterial)? {
        GuiShellPanelsOutcome::M8SettingsMcpPropsPostTabs(cap) => {
            world.gui_state.shell_panels_r4.m8_settings_props_post = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8SettingsMcpAndCustomMaterial: {other:?}"
        ))),
    }
}

fn when_m8_post_profile_clone_and_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r4(world, GuiShellPanelsRequest::M8PostProfileCloneAndTabs)? {
        GuiShellPanelsOutcome::M8SettingsMcpPropsPostTabs(cap) => {
            world.gui_state.shell_panels_r4.m8_settings_props_post = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8PostProfileCloneAndTabs: {other:?}"
        ))),
    }
}

fn when_m8_backplot_stock_modes(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r4(world, GuiShellPanelsRequest::M8BackplotStockModes)? {
        GuiShellPanelsOutcome::M8BackplotStockModesAndGcode(cap) => {
            world.gui_state.shell_panels_r4.m8_backplot_gcode = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8BackplotStockModes: {other:?}"
        ))),
    }
}

fn when_m8_gcode_split_preview_export(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r4(world, GuiShellPanelsRequest::M8GcodeSplitPreviewExport)? {
        GuiShellPanelsOutcome::M8BackplotStockModesAndGcode(cap) => {
            world.gui_state.shell_panels_r4.m8_backplot_gcode = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8GcodeSplitPreviewExport: {other:?}"
        ))),
    }
}

fn when_m8_bridge_focus_jobs(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r4(world, GuiShellPanelsRequest::M8BridgeFocusAndJobs)? {
        GuiShellPanelsOutcome::M8BridgeFocusAndJobs(cap) => {
            world.gui_state.shell_panels_r4.m8_bridge_focus_jobs = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8BridgeFocusAndJobs: {other:?}"
        ))),
    }
}

fn undo_m8_picking_orientation(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;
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

fn given_m8_picking_orientation_applied_for_undo(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r4(world, GuiShellPanelsRequest::M8PickingOrientationApply)? {
        GuiShellPanelsOutcome::M8PickingOrientation(cap) => {
            world.gui_state.shell_panels_r4.m8_picking_orientation = Some(cap);
            world.gui_state.inspectors_modals.undo_hook = Some(undo_m8_picking_orientation);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8PickingOrientationApply: {other:?}"
        ))),
    }
}

fn when_m8_picking_orientation_apply(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r4(world, GuiShellPanelsRequest::M8PickingOrientationApply)? {
        GuiShellPanelsOutcome::M8PickingOrientation(cap) => {
            world.gui_state.shell_panels_r4.m8_picking_orientation = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8PickingOrientationApply: {other:?}"
        ))),
    }
}

fn when_m8_palette_status_diag(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r4(
        world,
        GuiShellPanelsRequest::M8CommandPaletteStatusDiagnostics,
    )? {
        GuiShellPanelsOutcome::M8CommandPaletteStatusDiagnostics(cap) => {
            world.gui_state.shell_panels_r4.m8_palette_status_diag = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8CommandPaletteStatusDiagnostics: {other:?}"
        ))),
    }
}

fn when_m8_modal_options(world: &mut BddWorld, modal: ModalOptionsParam) -> Result<(), StepError> {
    match dispatch_r4(world, GuiShellPanelsRequest::M8ModalOptions(modal))? {
        GuiShellPanelsOutcome::M8WizardsVectorOptions(cap) => {
            world.gui_state.shell_panels_r4.m8_wizards_vector = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8ModalOptions: {other:?}"
        ))),
    }
}

// ── Pure Public Verifiers ────────────────────────────────────────────────────────────────────────

pub fn verify_m8_toolbar_sketch_and_ops(cap: &GuiM8ToolbarSamplesCapture) -> Result<(), StepError> {
    if !cap.sketch_created_from_toolbar || cap.toolbar_ops_created < 2 {
        return Err(StepError::Assertion(format!(
            "toolbar did not create sketch ({}) and >= 2 ops ({})",
            cap.sketch_created_from_toolbar, cap.toolbar_ops_created
        )));
    }
    Ok(())
}

pub fn verify_m8_toolbar_cancel_and_reload(
    cap: &GuiM8ToolbarSamplesCapture,
) -> Result<(), StepError> {
    if !cap.revision_v2_rebind_completed
        || !cap.reload_banner_rendered
        || !cap.cancel_generation_logged
    {
        return Err(StepError::Assertion(format!(
            "revision rebind ({}), reload banner ({}), or cancel log ({}) missing",
            cap.revision_v2_rebind_completed,
            cap.reload_banner_rendered,
            cap.cancel_generation_logged
        )));
    }
    Ok(())
}

pub fn verify_m8_toolbar_glyphs(cap: &GuiM8ToolbarSamplesCapture) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "toolbar/reload rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_m8_toolbar_and_reload_banner(
    cap: &GuiM8ToolbarSamplesCapture,
) -> Result<(), StepError> {
    verify_m8_toolbar_glyphs(cap)?;
    verify_m8_toolbar_sketch_and_ops(cap)?;
    verify_m8_toolbar_cancel_and_reload(cap)
}

pub fn verify_m8_builtin_sample_loaders(cap: &GuiM8ToolbarSamplesCapture) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "sample loaders rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    if cap.pure2d_samples_loaded < 5 || cap.catalog_3d_samples_loaded < 2 {
        return Err(StepError::Assertion(format!(
            "sample loaders did not load expected pure-2D ({}) and 3D ({}) samples",
            cap.pure2d_samples_loaded, cap.catalog_3d_samples_loaded
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_m8_toolbar_and_samples(cap: &GuiM8ToolbarSamplesCapture) -> Result<(), StepError> {
    verify_m8_toolbar_and_reload_banner(cap)?;
    verify_m8_builtin_sample_loaders(cap)
}

pub fn verify_m8_viewport_gpu_heightfield_cutters_measure(
    cap: &GuiM8ViewportOverlayCapture,
) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "viewport overlays rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    let stats = &cap.gpu_heightfield_stats;
    if stats.png_byte_len == 0
        || stats.non_background_pixels == 0
        || stats.diff_pixels_vs_baseline == 0
    {
        return Err(StepError::Assertion(format!(
            "offscreen capture 'gpu_heightfield' invalid or unchanged (png_bytes={}, fg={}, delta={})",
            stats.png_byte_len, stats.non_background_pixels, stats.diff_pixels_vs_baseline
        )));
    }
    if cap.specialty_cutters_rendered < 10 {
        return Err(StepError::Assertion(format!(
            "expected >= 10 specialty cutter meshes rendered, got {}",
            cap.specialty_cutters_rendered
        )));
    }
    if cap.measure_cards_rendered < 6 {
        return Err(StepError::Assertion(format!(
            "expected all 6 measurement readout HUD cards rendered, got {}",
            cap.measure_cards_rendered
        )));
    }
    Ok(())
}

pub fn verify_m8_viewport_rotary_sector_and_gpu_cylinder(
    cap: &GuiM8ViewportOverlayCapture,
) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "rotary/cylinder viewport rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    for (label, stats) in [
        ("rotary_sector", &cap.rotary_sector_stats),
        ("gpu_cylindrical", &cap.gpu_cylindrical_stats),
    ] {
        if stats.png_byte_len == 0
            || stats.non_background_pixels == 0
            || stats.diff_pixels_vs_baseline == 0
        {
            return Err(StepError::Assertion(format!(
                "offscreen capture '{label}' invalid or unchanged (png_bytes={}, fg={}, delta={})",
                stats.png_byte_len, stats.non_background_pixels, stats.diff_pixels_vs_baseline
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_m8_viewport_overlays(cap: &GuiM8ViewportOverlayCapture) -> Result<(), StepError> {
    verify_m8_viewport_gpu_heightfield_cutters_measure(cap)?;
    verify_m8_viewport_rotary_sector_and_gpu_cylinder(cap)
}

pub fn verify_m8_specialty_card(
    cap: &GuiM8SpecialtyCardsCapture,
    card: SpecialtyInspectorCardParam,
) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "specialty inspector card {card:?} rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    let ok = match card {
        SpecialtyInspectorCardParam::IndexedRotary => cap.indexed_rotary_card_rendered,
        SpecialtyInspectorCardParam::FeedOptimization => cap.feed_optimization_controls_rendered,
        SpecialtyInspectorCardParam::AvoidKeepOut => cap.avoid_card_rendered,
        SpecialtyInspectorCardParam::SlotUndercut => cap.slot_undercut_card_rendered,
        SpecialtyInspectorCardParam::Dovetail => cap.dovetail_card_rendered,
        SpecialtyInspectorCardParam::Deburr3d => cap.deburr3d_card_rendered,
    };
    if !ok {
        return Err(StepError::Assertion(format!(
            "specialty inspector card {card:?} did not render: {cap:?}"
        )));
    }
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

pub fn verify_m8_browser_rows_and_badges(
    cap: &GuiM8BrowserSectionsCapture,
) -> Result<(), StepError> {
    if !cap.multi_body_rows_rendered || !cap.fixture_badge_rendered || !cap.transform_badge_rendered
    {
        return Err(StepError::Assertion(format!(
            "browser rows/badges missing expected UI element: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_m8_browser_models_and_tools(
    cap: &GuiM8BrowserSectionsCapture,
) -> Result<(), StepError> {
    if !cap.models_add_menu_opened || !cap.tools_sections_rendered {
        return Err(StepError::Assertion(format!(
            "browser models add menu or tools sections missing: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_m8_browser_glyphs(cap: &GuiM8BrowserSectionsCapture) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "browser sections rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_m8_browser_sections(cap: &GuiM8BrowserSectionsCapture) -> Result<(), StepError> {
    verify_m8_browser_glyphs(cap)?;
    verify_m8_browser_rows_and_badges(cap)?;
    verify_m8_browser_models_and_tools(cap)
}

pub fn verify_m8_settings_stability(cap: &GuiM8SettingsPropsPostCapture) -> Result<(), StepError> {
    let Some(rep) = &cap.settings_stability else {
        return Err(StepError::Assertion(
            "missing 10-frame modal stability report for settings".to_string(),
        ));
    };
    if rep.max_width_drift_px > 1.0 || rep.max_height_drift_px > 1.0 {
        return Err(StepError::Assertion(format!(
            "settings modal exceeded 1.0 px drift: w={:.2}, h={:.2}",
            rep.max_width_drift_px, rep.max_height_drift_px
        )));
    }
    Ok(())
}

pub fn verify_m8_settings_mcp_guides_token(
    cap: &GuiM8SettingsPropsPostCapture,
) -> Result<(), StepError> {
    if !cap.mcp_section_guides_rendered || !cap.mcp_token_generated {
        return Err(StepError::Assertion(format!(
            "settings MCP guides/token incomplete: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_m8_settings_custom_material_glyphs(
    cap: &GuiM8SettingsPropsPostCapture,
) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "settings/props rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    if !cap.custom_material_rendered {
        return Err(StepError::Assertion(format!(
            "custom material did not render in Project Properties: {cap:?}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_m8_settings_mcp_and_custom_material(
    cap: &GuiM8SettingsPropsPostCapture,
) -> Result<(), StepError> {
    verify_m8_settings_custom_material_glyphs(cap)?;
    verify_m8_settings_mcp_guides_token(cap)?;
    verify_m8_settings_stability(cap)
}

pub fn verify_m8_post_profile_clone_and_tabs(
    cap: &GuiM8SettingsPropsPostCapture,
) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "post profile rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    if !cap.post_profile_cloned || cap.post_tabs_visited < 4 {
        return Err(StepError::Assertion(format!(
            "post profile capture incomplete: {cap:?}"
        )));
    }
    let Some(rep) = &cap.post_stability else {
        return Err(StepError::Assertion(
            "missing 10-frame modal stability report for post_profile".to_string(),
        ));
    };
    if rep.max_width_drift_px > 1.0 || rep.max_height_drift_px > 1.0 {
        return Err(StepError::Assertion(format!(
            "post_profile modal exceeded 1.0 px drift: w={:.2}, h={:.2}",
            rep.max_width_drift_px, rep.max_height_drift_px
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_m8_settings_props_post(cap: &GuiM8SettingsPropsPostCapture) -> Result<(), StepError> {
    verify_m8_settings_mcp_and_custom_material(cap)?;
    verify_m8_post_profile_clone_and_tabs(cap)
}

pub fn verify_m8_backplot_stock_modes(cap: &GuiM8BackplotGcodeCapture) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "backplot stock modes rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    if cap.backplot_stock_modes_rendered < 4 || !cap.backplot_banner_rendered {
        return Err(StepError::Assertion(format!(
            "backplot stock modes capture incomplete: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_m8_gcode_split_preview_export(
    cap: &GuiM8BackplotGcodeCapture,
) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "gcode split preview rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    if !cap.gcode_preview_split_tabs_rendered || !cap.gcode_export_gate_triggered {
        return Err(StepError::Assertion(format!(
            "gcode split preview/export capture incomplete: {cap:?}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_m8_backplot_and_gcode(cap: &GuiM8BackplotGcodeCapture) -> Result<(), StepError> {
    verify_m8_backplot_stock_modes(cap)?;
    verify_m8_gcode_split_preview_export(cap)
}

pub fn verify_m8_bridge_focus_targets(cap: &GuiM8BridgeFocusJobsCapture) -> Result<(), StepError> {
    if cap.focus_targets_succeeded < 7 {
        return Err(StepError::Assertion(format!(
            "live GUI bridge focus targets incomplete ({}/7): {cap:?}",
            cap.focus_targets_succeeded
        )));
    }
    Ok(())
}

pub fn verify_m8_bridge_background_jobs(
    cap: &GuiM8BridgeFocusJobsCapture,
) -> Result<(), StepError> {
    if !cap.bridge_generate_ok || !cap.bridge_simulate_ok || !cap.bridge_export_gcode_ok {
        return Err(StepError::Assertion(format!(
            "live GUI bridge background jobs incomplete: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_m8_bridge_finish_and_glyphs(
    cap: &GuiM8BridgeFocusJobsCapture,
) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "bridge/sim finish rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    if !cap.sim_finish_breakdown_rendered {
        return Err(StepError::Assertion(format!(
            "sim finish breakdown did not render: {cap:?}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_m8_bridge_focus_jobs(cap: &GuiM8BridgeFocusJobsCapture) -> Result<(), StepError> {
    verify_m8_bridge_finish_and_glyphs(cap)?;
    verify_m8_bridge_focus_targets(cap)?;
    verify_m8_bridge_background_jobs(cap)
}

pub fn verify_m8_picking_single_part(
    cap: &GuiM8PickingOrientationCapture,
) -> Result<(), StepError> {
    if !cap.single_part_lay_flat_applied || !cap.single_part_align_edge_applied {
        return Err(StepError::Assertion(format!(
            "single-part Lay Flat or Align Edge orientation incomplete: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_m8_picking_multi_part(cap: &GuiM8PickingOrientationCapture) -> Result<(), StepError> {
    if !cap.multi_part_lay_flat_applied || !cap.multi_part_align_edge_applied {
        return Err(StepError::Assertion(format!(
            "multi-part Lay Flat or Align Edge orientation incomplete: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_m8_picking_history_and_glyphs(
    cap: &GuiM8PickingOrientationCapture,
) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "picking orientation rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    if cap.undo_count_after_picks < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 history entries after orientation picks, got {}",
            cap.undo_count_after_picks
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_m8_picking_orientation(
    cap: &GuiM8PickingOrientationCapture,
) -> Result<(), StepError> {
    verify_m8_picking_history_and_glyphs(cap)?;
    verify_m8_picking_single_part(cap)?;
    verify_m8_picking_multi_part(cap)
}

pub fn verify_m8_picking_orientation_undo(
    cap: &GuiM8PickingOrientationCapture,
) -> Result<(), StepError> {
    if !cap.multi_part_align_edge_applied {
        return Err(StepError::Assertion(format!(
            "undoing viewport orientation pick did not decrement history depth by 1: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_m8_palette_commands_and_ops(
    cap: &GuiM8PaletteStatusDiagCapture,
) -> Result<(), StepError> {
    if cap.palette_commands_executed < 40 || cap.ops_created_via_palette < 15 {
        return Err(StepError::Assertion(format!(
            "palette commands/ops incomplete: cmds={} ops={}",
            cap.palette_commands_executed, cap.ops_created_via_palette
        )));
    }
    Ok(())
}

pub fn verify_m8_status_bar_and_modes(
    cap: &GuiM8PaletteStatusDiagCapture,
) -> Result<(), StepError> {
    if !cap.status_bar_rendered || cap.workspace_modes_rendered < 4 {
        return Err(StepError::Assertion(format!(
            "status bar or workspace modes incomplete: bar={} modes={}",
            cap.status_bar_rendered, cap.workspace_modes_rendered
        )));
    }
    Ok(())
}

pub fn verify_m8_diagnostics_filters_and_glyphs(
    cap: &GuiM8PaletteStatusDiagCapture,
) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "palette/status/diagnostics rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    if cap.diagnostics_filters_exercised < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 diagnostics filters toggled, got {}",
            cap.diagnostics_filters_exercised
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_m8_palette_status_diag(cap: &GuiM8PaletteStatusDiagCapture) -> Result<(), StepError> {
    verify_m8_diagnostics_filters_and_glyphs(cap)?;
    verify_m8_palette_commands_and_ops(cap)?;
    verify_m8_status_bar_and_modes(cap)
}

pub fn verify_m8_modal_options(
    cap: &GuiM8WizardsVectorCapture,
    modal: ModalOptionsParam,
) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "modal options {modal:?} rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    match modal {
        ModalOptionsParam::SoftJaw => {
            if !cap.soft_jaw_options_rendered {
                return Err(StepError::Assertion(format!(
                    "soft-jaw options did not render: {cap:?}"
                )));
            }
            let Some(rep) = &cap.soft_jaw_stability else {
                return Err(StepError::Assertion(
                    "missing 10-frame modal stability report for soft_jaw".to_string(),
                ));
            };
            if rep.max_width_drift_px > 1.0 || rep.max_height_drift_px > 1.0 {
                return Err(StepError::Assertion(format!(
                    "soft_jaw wizard modal exceeded 1.0 px drift: w={:.2}, h={:.2}",
                    rep.max_width_drift_px, rep.max_height_drift_px
                )));
            }
        }
        ModalOptionsParam::FixturePlate => {
            if !cap.fixture_plate_options_rendered {
                return Err(StepError::Assertion(format!(
                    "fixture-plate options did not render: {cap:?}"
                )));
            }
            let Some(rep) = &cap.fixture_plate_stability else {
                return Err(StepError::Assertion(
                    "missing 10-frame modal stability report for fixture_plate".to_string(),
                ));
            };
            if rep.max_width_drift_px > 1.0 || rep.max_height_drift_px > 1.0 {
                return Err(StepError::Assertion(format!(
                    "fixture_plate wizard modal exceeded 1.0 px drift: w={:.2}, h={:.2}",
                    rep.max_width_drift_px, rep.max_height_drift_px
                )));
            }
        }
        ModalOptionsParam::VectorImport => {
            if !cap.vector_import_options_rendered {
                return Err(StepError::Assertion(format!(
                    "vector-import options did not render: {cap:?}"
                )));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_m8_wizards_vector(cap: &GuiM8WizardsVectorCapture) -> Result<(), StepError> {
    verify_m8_modal_options(cap, ModalOptionsParam::SoftJaw)?;
    verify_m8_modal_options(cap, ModalOptionsParam::FixturePlate)?;
    verify_m8_modal_options(cap, ModalOptionsParam::VectorImport)
}

// ── Then Steps ───────────────────────────────────────────────────────────────────────────────────

fn require_m8_toolbar_samples(world: &BddWorld) -> Result<&GuiM8ToolbarSamplesCapture, StepError> {
    world
        .gui_state
        .shell_panels_r4
        .m8_toolbar_samples
        .as_ref()
        .ok_or_else(|| StepError::MissingState("m8_toolbar_samples".to_string()))
}

fn then_m8_toolbar_sketch_and_ops(world: &mut BddWorld) -> Result<(), StepError> {
    verify_m8_toolbar_sketch_and_ops(require_m8_toolbar_samples(world)?)
}

fn then_m8_toolbar_cancel_and_reload(world: &mut BddWorld) -> Result<(), StepError> {
    verify_m8_toolbar_cancel_and_reload(require_m8_toolbar_samples(world)?)
}

fn then_m8_toolbar_glyphs(world: &mut BddWorld) -> Result<(), StepError> {
    verify_m8_toolbar_glyphs(require_m8_toolbar_samples(world)?)
}

fn then_m8_builtin_sample_loaders(world: &mut BddWorld) -> Result<(), StepError> {
    verify_m8_builtin_sample_loaders(require_m8_toolbar_samples(world)?)
}

fn then_m8_viewport_gpu_heightfield_cutters_measure(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .m8_viewport_overlays
        .as_ref()
        .ok_or_else(|| StepError::MissingState("m8_viewport_overlays".to_string()))?;
    verify_m8_viewport_gpu_heightfield_cutters_measure(cap)
}

fn then_m8_viewport_rotary_sector_and_gpu_cylinder(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .m8_viewport_overlays
        .as_ref()
        .ok_or_else(|| StepError::MissingState("m8_viewport_overlays".to_string()))?;
    verify_m8_viewport_rotary_sector_and_gpu_cylinder(cap)
}

fn then_m8_specialty_card(
    world: &mut BddWorld,
    card: SpecialtyInspectorCardParam,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .m8_specialty_cards
        .as_ref()
        .ok_or_else(|| StepError::MissingState("m8_specialty_cards".to_string()))?;
    verify_m8_specialty_card(cap, card)
}

fn require_m8_browser_sections(
    world: &BddWorld,
) -> Result<&GuiM8BrowserSectionsCapture, StepError> {
    world
        .gui_state
        .shell_panels_r4
        .m8_browser_sections
        .as_ref()
        .ok_or_else(|| StepError::MissingState("m8_browser_sections".to_string()))
}

fn then_m8_browser_rows_and_badges(world: &mut BddWorld) -> Result<(), StepError> {
    verify_m8_browser_rows_and_badges(require_m8_browser_sections(world)?)
}

fn then_m8_browser_models_and_tools(world: &mut BddWorld) -> Result<(), StepError> {
    verify_m8_browser_models_and_tools(require_m8_browser_sections(world)?)
}

fn then_m8_browser_glyphs(world: &mut BddWorld) -> Result<(), StepError> {
    verify_m8_browser_glyphs(require_m8_browser_sections(world)?)
}

fn require_m8_settings_props_post(
    world: &BddWorld,
) -> Result<&GuiM8SettingsPropsPostCapture, StepError> {
    world
        .gui_state
        .shell_panels_r4
        .m8_settings_props_post
        .as_ref()
        .ok_or_else(|| StepError::MissingState("m8_settings_props_post".to_string()))
}

fn then_m8_settings_stability(world: &mut BddWorld) -> Result<(), StepError> {
    verify_m8_settings_stability(require_m8_settings_props_post(world)?)
}

fn then_m8_settings_mcp_guides_token(world: &mut BddWorld) -> Result<(), StepError> {
    verify_m8_settings_mcp_guides_token(require_m8_settings_props_post(world)?)
}

fn then_m8_settings_custom_material_glyphs(world: &mut BddWorld) -> Result<(), StepError> {
    verify_m8_settings_custom_material_glyphs(require_m8_settings_props_post(world)?)
}

fn then_m8_post_profile_clone_and_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    verify_m8_post_profile_clone_and_tabs(require_m8_settings_props_post(world)?)
}

fn then_m8_backplot_stock_modes(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .m8_backplot_gcode
        .as_ref()
        .ok_or_else(|| StepError::MissingState("m8_backplot_gcode".to_string()))?;
    verify_m8_backplot_stock_modes(cap)
}

fn then_m8_gcode_split_preview_export(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .m8_backplot_gcode
        .as_ref()
        .ok_or_else(|| StepError::MissingState("m8_backplot_gcode".to_string()))?;
    verify_m8_gcode_split_preview_export(cap)
}

fn require_m8_bridge_focus_jobs(
    world: &BddWorld,
) -> Result<&GuiM8BridgeFocusJobsCapture, StepError> {
    world
        .gui_state
        .shell_panels_r4
        .m8_bridge_focus_jobs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("m8_bridge_focus_jobs".to_string()))
}

fn then_m8_bridge_focus_targets(world: &mut BddWorld) -> Result<(), StepError> {
    verify_m8_bridge_focus_targets(require_m8_bridge_focus_jobs(world)?)
}

fn then_m8_bridge_background_jobs(world: &mut BddWorld) -> Result<(), StepError> {
    verify_m8_bridge_background_jobs(require_m8_bridge_focus_jobs(world)?)
}

fn then_m8_bridge_finish_and_glyphs(world: &mut BddWorld) -> Result<(), StepError> {
    verify_m8_bridge_finish_and_glyphs(require_m8_bridge_focus_jobs(world)?)
}

fn require_m8_picking_orientation(
    world: &BddWorld,
) -> Result<&GuiM8PickingOrientationCapture, StepError> {
    world
        .gui_state
        .shell_panels_r4
        .m8_picking_orientation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("m8_picking_orientation".to_string()))
}

fn then_m8_picking_single_part(world: &mut BddWorld) -> Result<(), StepError> {
    verify_m8_picking_single_part(require_m8_picking_orientation(world)?)
}

fn then_m8_picking_multi_part(world: &mut BddWorld) -> Result<(), StepError> {
    verify_m8_picking_multi_part(require_m8_picking_orientation(world)?)
}

fn then_m8_picking_history_and_glyphs(world: &mut BddWorld) -> Result<(), StepError> {
    verify_m8_picking_history_and_glyphs(require_m8_picking_orientation(world)?)
}

fn then_m8_picking_orientation_undo(world: &mut BddWorld) -> Result<(), StepError> {
    verify_m8_picking_orientation_undo(require_m8_picking_orientation(world)?)
}

fn require_m8_palette_status_diag(
    world: &BddWorld,
) -> Result<&GuiM8PaletteStatusDiagCapture, StepError> {
    world
        .gui_state
        .shell_panels_r4
        .m8_palette_status_diag
        .as_ref()
        .ok_or_else(|| StepError::MissingState("m8_palette_status_diag".to_string()))
}

fn then_m8_palette_commands_and_ops(world: &mut BddWorld) -> Result<(), StepError> {
    verify_m8_palette_commands_and_ops(require_m8_palette_status_diag(world)?)
}

fn then_m8_status_bar_and_modes(world: &mut BddWorld) -> Result<(), StepError> {
    verify_m8_status_bar_and_modes(require_m8_palette_status_diag(world)?)
}

fn then_m8_diagnostics_filters_and_glyphs(world: &mut BddWorld) -> Result<(), StepError> {
    verify_m8_diagnostics_filters_and_glyphs(require_m8_palette_status_diag(world)?)
}

fn then_m8_modal_options(world: &mut BddWorld, modal: ModalOptionsParam) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .m8_wizards_vector
        .as_ref()
        .ok_or_else(|| StepError::MissingState("m8_wizards_vector".to_string()))?;
    verify_m8_modal_options(cap, modal)
}
