//! Milestone `p45-m8` closing `@gui` step bindings and the reusable step-library rule public verifiers for
//! `behavior/gui/desktop_toolbar_overlays_and_panels_p45.feature`.
//!
//! 100% routed through `world.driver.gui_r4_execute(...)` with zero direct GUI state mutations
//! and strict the reusable step-library rule public verifiers for all 7 `Then` steps.

use crate::{
    driver::{
        GuiM8BackplotGcodeCapture, GuiM8BridgeFocusJobsCapture, GuiM8BrowserSectionsCapture,
        GuiM8PaletteStatusDiagCapture, GuiM8PickingOrientationCapture,
        GuiM8SettingsPropsPostCapture, GuiM8SpecialtyCardsCapture, GuiM8ToolbarSamplesCapture,
        GuiM8ViewportOverlayCapture, GuiM8WizardsVectorCapture, GuiR4Outcome, GuiR4Request,
    },
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

use super::dispatch_r4;

pub(super) fn register(reg: &mut StepRegistry) {
    reg.when(
        "I exercise the desktop quick toolbar actions, revision reload banner, and pure-2D and 3D sample loaders",
        when_m8_toolbar_and_samples,
    );
    reg.then(
        "the desktop quick toolbar actions, revision reload banner, and built-in sample loaders succeed with zero exotic glyphs",
        then_m8_toolbar_and_samples,
    );

    reg.when(
        "I render rotary sector boundary previews, GPU heightfield and cylindrical stock, specialty cutter assemblies, and exact measurement HUD cards",
        when_m8_viewport_overlays,
    );
    reg.then(
        "the offscreen viewport renders distinct rotary sector, GPU stock, cutter assembly, and measurement readout visuals cleanly",
        then_m8_viewport_overlays,
    );

    reg.when(
        "I inspect indexed rotary, slot undercut, dovetail, 3D deburr, and feedrate-optimization cards in the Operation Inspector",
        when_m8_specialty_cards,
    );
    reg.then(
        "the Operation Inspector specialty and feed-optimization cards render controls and warnings cleanly with zero exotic glyphs",
        then_m8_specialty_cards,
    );

    reg.when(
        "I inspect multi-body STEP assemblies, fixture and transform badges, and preferred versus other tools in the Project Browser",
        when_m8_browser_sections,
    );
    reg.then(
        "the Project Browser models and tools sections render every assembly body, badge, and tool group cleanly",
        then_m8_browser_sections,
    );

    reg.when(
        "I configure MCP server settings, edit custom workpiece materials in Project Properties, and inspect all Post Profile tabs",
        when_m8_settings_props_post,
    );
    reg.then(
        "MCP server configuration, custom material properties, and cloned Post Profile tab edits apply cleanly with stable modals",
        then_m8_settings_props_post,
    );

    reg.when(
        "I switch standalone Backplot stock modes between auto, fixed box, fixed bounds, and cylinder and exercise G-Code Preview controls",
        when_m8_backplot_and_gcode,
    );
    reg.then(
        "standalone Backplot stock modes and G-Code Preview controls update cleanly with zero exotic glyphs",
        then_m8_backplot_and_gcode,
    );

    reg.when(
        "I focus every workspace entity kind and run live GUI bridge generation, simulation, and export jobs",
        when_m8_bridge_focus_jobs,
    );
    reg.then(
        "the live GUI automation bridge focuses every entity kind and completes background jobs cleanly",
        then_m8_bridge_focus_jobs,
    );

    reg.when(
        "I apply viewport Lay Flat face picks and Align Edge picks across single-part and multi-part setups",
        when_m8_picking_orientation,
    );
    reg.then(
        "single-part and multi-part setup orientations update with atomic undo and zero exotic glyphs",
        then_m8_picking_orientation,
    );

    reg.when(
        "I execute Command Palette operations and view toggles, inspect bottom status bar controls, and filter Diagnostics Log severities",
        when_m8_palette_status_diag,
    );
    reg.then(
        "Command Palette commands, bottom status bar controls, and Diagnostics Log filtering respond cleanly with zero exotic glyphs",
        then_m8_palette_status_diag,
    );

    reg.when(
        "I toggle Soft Jaw, Fixture Plate, and Vector Import modal options across metric, imperial, and DXF or SVG modes",
        when_m8_wizards_vector,
    );
    reg.then(
        "Soft Jaw, Fixture Plate, and Vector Import modals update previews with stable layout and zero exotic glyphs",
        then_m8_wizards_vector,
    );
}

// ── When steps ───────────────────────────────────────────────────────────────────────────────────

fn when_m8_toolbar_and_samples(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r4(world, GuiR4Request::M8ToolbarAndSampleLoaders)? {
        GuiR4Outcome::M8ToolbarAndSampleLoaders(cap) => {
            world.gui_state.shell_panels_r4.m8_toolbar_samples = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8ToolbarAndSampleLoaders: {other:?}"
        ))),
    }
}

fn when_m8_viewport_overlays(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r4(world, GuiR4Request::M8ViewportRotaryGpuCuttersMeasure)? {
        GuiR4Outcome::M8ViewportRotaryGpuCuttersMeasure(cap) => {
            world.gui_state.shell_panels_r4.m8_viewport_overlays = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8ViewportRotaryGpuCuttersMeasure: {other:?}"
        ))),
    }
}

fn when_m8_specialty_cards(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r4(world, GuiR4Request::M8SpecialtyInspectorCards)? {
        GuiR4Outcome::M8SpecialtyInspectorCards(cap) => {
            world.gui_state.shell_panels_r4.m8_specialty_cards = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8SpecialtyInspectorCards: {other:?}"
        ))),
    }
}

fn when_m8_browser_sections(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r4(world, GuiR4Request::M8BrowserModelsAndTools)? {
        GuiR4Outcome::M8BrowserModelsAndTools(cap) => {
            world.gui_state.shell_panels_r4.m8_browser_sections = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8BrowserModelsAndTools: {other:?}"
        ))),
    }
}

fn when_m8_settings_props_post(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r4(world, GuiR4Request::M8SettingsMcpPropsPostTabs)? {
        GuiR4Outcome::M8SettingsMcpPropsPostTabs(cap) => {
            world.gui_state.shell_panels_r4.m8_settings_props_post = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8SettingsMcpPropsPostTabs: {other:?}"
        ))),
    }
}

fn when_m8_backplot_and_gcode(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r4(world, GuiR4Request::M8BackplotStockModesAndGcode)? {
        GuiR4Outcome::M8BackplotStockModesAndGcode(cap) => {
            world.gui_state.shell_panels_r4.m8_backplot_gcode = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8BackplotStockModesAndGcode: {other:?}"
        ))),
    }
}

fn when_m8_bridge_focus_jobs(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r4(world, GuiR4Request::M8BridgeFocusAndJobs)? {
        GuiR4Outcome::M8BridgeFocusAndJobs(cap) => {
            world.gui_state.shell_panels_r4.m8_bridge_focus_jobs = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8BridgeFocusAndJobs: {other:?}"
        ))),
    }
}

// ── Pure the reusable step-library rule Public Verifiers & Then Steps ────────────────────────────────────────────────────

pub fn verify_m8_toolbar_and_samples(cap: &GuiM8ToolbarSamplesCapture) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "toolbar/samples rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    if !cap.sketch_created_from_toolbar || cap.toolbar_ops_created < 2 {
        return Err(StepError::Assertion(format!(
            "toolbar did not create sketch ({}) and >= 2 ops ({})",
            cap.sketch_created_from_toolbar, cap.toolbar_ops_created
        )));
    }
    if cap.pure2d_samples_loaded < 5 || cap.catalog_3d_samples_loaded < 2 {
        return Err(StepError::Assertion(format!(
            "sample loaders did not load expected pure-2D ({}) and 3D ({}) samples",
            cap.pure2d_samples_loaded, cap.catalog_3d_samples_loaded
        )));
    }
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

pub fn verify_m8_viewport_overlays(cap: &GuiM8ViewportOverlayCapture) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "viewport overlays rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    for (label, stats) in [
        ("rotary_sector", &cap.rotary_sector_stats),
        ("gpu_heightfield", &cap.gpu_heightfield_stats),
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

pub fn verify_m8_specialty_cards(cap: &GuiM8SpecialtyCardsCapture) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "specialty inspector cards rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    if !cap.indexed_rotary_card_rendered
        || !cap.feed_optimization_controls_rendered
        || !cap.slot_undercut_card_rendered
        || !cap.dovetail_card_rendered
        || !cap.deburr3d_card_rendered
        || !cap.avoid_card_rendered
    {
        return Err(StepError::Assertion(format!(
            "one or more specialty inspector cards did not render: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_m8_browser_sections(cap: &GuiM8BrowserSectionsCapture) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "browser sections rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    if !cap.multi_body_rows_rendered
        || !cap.fixture_badge_rendered
        || !cap.transform_badge_rendered
        || !cap.models_add_menu_opened
        || !cap.tools_sections_rendered
    {
        return Err(StepError::Assertion(format!(
            "browser models/tools section missing expected UI element: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_m8_settings_props_post(cap: &GuiM8SettingsPropsPostCapture) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "settings/props/post rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    if !cap.mcp_section_guides_rendered
        || !cap.mcp_token_generated
        || !cap.custom_material_rendered
        || !cap.post_profile_cloned
        || cap.post_tabs_visited < 4
    {
        return Err(StepError::Assertion(format!(
            "settings/props/post capture incomplete: {cap:?}"
        )));
    }
    for (name, stab) in [
        ("settings", &cap.settings_stability),
        ("post_profile", &cap.post_stability),
    ] {
        let Some(rep) = stab else {
            return Err(StepError::Assertion(format!(
                "missing 10-frame modal stability report for {name}"
            )));
        };
        if rep.max_width_drift_px > 1.0 || rep.max_height_drift_px > 1.0 {
            return Err(StepError::Assertion(format!(
                "{name} modal exceeded 1.0 px drift: w={:.2}, h={:.2}",
                rep.max_width_drift_px, rep.max_height_drift_px
            )));
        }
    }
    Ok(())
}

pub fn verify_m8_backplot_and_gcode(cap: &GuiM8BackplotGcodeCapture) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "backplot/gcode rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    if cap.backplot_stock_modes_rendered < 4
        || !cap.backplot_banner_rendered
        || !cap.gcode_preview_split_tabs_rendered
        || !cap.gcode_export_gate_triggered
    {
        return Err(StepError::Assertion(format!(
            "backplot/gcode capture incomplete: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_m8_bridge_focus_jobs(cap: &GuiM8BridgeFocusJobsCapture) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "bridge/sim finish rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    if cap.focus_targets_succeeded < 7
        || !cap.bridge_generate_ok
        || !cap.bridge_simulate_ok
        || !cap.bridge_export_gcode_ok
        || !cap.sim_finish_breakdown_rendered
    {
        return Err(StepError::Assertion(format!(
            "live GUI bridge focus/jobs capture incomplete: {cap:?}"
        )));
    }
    Ok(())
}

fn then_m8_toolbar_and_samples(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .m8_toolbar_samples
        .as_ref()
        .ok_or_else(|| StepError::MissingState("m8_toolbar_samples".to_string()))?;
    verify_m8_toolbar_and_samples(cap)
}

fn then_m8_viewport_overlays(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .m8_viewport_overlays
        .as_ref()
        .ok_or_else(|| StepError::MissingState("m8_viewport_overlays".to_string()))?;
    verify_m8_viewport_overlays(cap)
}

fn then_m8_specialty_cards(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .m8_specialty_cards
        .as_ref()
        .ok_or_else(|| StepError::MissingState("m8_specialty_cards".to_string()))?;
    verify_m8_specialty_cards(cap)
}

fn then_m8_browser_sections(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .m8_browser_sections
        .as_ref()
        .ok_or_else(|| StepError::MissingState("m8_browser_sections".to_string()))?;
    verify_m8_browser_sections(cap)
}

fn then_m8_settings_props_post(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .m8_settings_props_post
        .as_ref()
        .ok_or_else(|| StepError::MissingState("m8_settings_props_post".to_string()))?;
    verify_m8_settings_props_post(cap)
}

fn then_m8_backplot_and_gcode(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .m8_backplot_gcode
        .as_ref()
        .ok_or_else(|| StepError::MissingState("m8_backplot_gcode".to_string()))?;
    verify_m8_backplot_and_gcode(cap)
}

fn then_m8_bridge_focus_jobs(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .m8_bridge_focus_jobs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("m8_bridge_focus_jobs".to_string()))?;
    verify_m8_bridge_focus_jobs(cap)
}

fn when_m8_picking_orientation(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r4(world, GuiR4Request::M8PickingOrientation)? {
        GuiR4Outcome::M8PickingOrientation(cap) => {
            world.gui_state.shell_panels_r4.m8_picking_orientation = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8PickingOrientation: {other:?}"
        ))),
    }
}

fn when_m8_palette_status_diag(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r4(world, GuiR4Request::M8CommandPaletteStatusDiagnostics)? {
        GuiR4Outcome::M8CommandPaletteStatusDiagnostics(cap) => {
            world.gui_state.shell_panels_r4.m8_palette_status_diag = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8CommandPaletteStatusDiagnostics: {other:?}"
        ))),
    }
}

fn when_m8_wizards_vector(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r4(world, GuiR4Request::M8WizardsVectorOptions)? {
        GuiR4Outcome::M8WizardsVectorOptions(cap) => {
            world.gui_state.shell_panels_r4.m8_wizards_vector = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected gui_r4 outcome for M8WizardsVectorOptions: {other:?}"
        ))),
    }
}

pub fn verify_m8_picking_orientation(
    cap: &GuiM8PickingOrientationCapture,
) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "picking orientation rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    if !cap.single_part_lay_flat_applied
        || !cap.single_part_align_edge_applied
        || !cap.multi_part_lay_flat_applied
        || !cap.multi_part_align_edge_applied
        || cap.undo_count_after_picks < 2
    {
        return Err(StepError::Assertion(format!(
            "single/multi-part Lay Flat or Align Edge orientation incomplete: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_m8_palette_status_diag(cap: &GuiM8PaletteStatusDiagCapture) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "palette/status/diagnostics rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    if cap.palette_commands_executed < 40
        || cap.ops_created_via_palette < 15
        || !cap.status_bar_rendered
        || cap.diagnostics_filters_exercised < 2
        || cap.workspace_modes_rendered < 4
    {
        return Err(StepError::Assertion(format!(
            "palette/status/diagnostics capture incomplete: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_m8_wizards_vector(cap: &GuiM8WizardsVectorCapture) -> Result<(), StepError> {
    if !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "wizards/vector modals rendered exotic glyphs: {:?}",
            cap.exotic_glyph_violations
        )));
    }
    if !cap.soft_jaw_options_rendered
        || !cap.fixture_plate_options_rendered
        || !cap.vector_import_options_rendered
    {
        return Err(StepError::Assertion(format!(
            "wizards/vector options capture incomplete: {cap:?}"
        )));
    }
    for (name, stab) in [
        ("soft_jaw", &cap.soft_jaw_stability),
        ("fixture_plate", &cap.fixture_plate_stability),
    ] {
        let Some(rep) = stab else {
            return Err(StepError::Assertion(format!(
                "missing 10-frame modal stability report for {name}"
            )));
        };
        if rep.max_width_drift_px > 1.0 || rep.max_height_drift_px > 1.0 {
            return Err(StepError::Assertion(format!(
                "{name} wizard modal exceeded 1.0 px drift: w={:.2}, h={:.2}",
                rep.max_width_drift_px, rep.max_height_drift_px
            )));
        }
    }
    Ok(())
}

fn then_m8_picking_orientation(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .m8_picking_orientation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("m8_picking_orientation".to_string()))?;
    verify_m8_picking_orientation(cap)
}

fn then_m8_palette_status_diag(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .m8_palette_status_diag
        .as_ref()
        .ok_or_else(|| StepError::MissingState("m8_palette_status_diag".to_string()))?;
    verify_m8_palette_status_diag(cap)
}

fn then_m8_wizards_vector(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .m8_wizards_vector
        .as_ref()
        .ok_or_else(|| StepError::MissingState("m8_wizards_vector".to_string()))?;
    verify_m8_wizards_vector(cap)
}
