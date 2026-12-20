//! Headless Offscreen `wgpu` 3D Viewport & All-7-Gizmos BDD step bindings
//! (`behavior/gui/viewport_capture_and_gizmo_rendering.feature`, Phase 45 Milestone `p45-m6`,
//! Lever B).
//!
//! Routes 100% through `world.driver.gui_viewport_*` (`GuiDriver` & `InProcessDriver` render real
//! offscreen `wgpu` PNG frames via `ChipCutterApp::capture_viewport_offscreen_headless`;
//! `CliDriver` & `McpDriver` return `NotApplicableToDriver`). Zero direct internal GUI state
//! mutations or secondary app instances appear here.

use crate::{
    driver::{GuiViewportCaptureAudit, GuiViewportRenderStats},
    registry::{StepError, StepRegistry},
    steps::params::ViewportCaptureScene,
    world::BddWorld,
};

/// Minimum non-background pixel ratio (`0.5%`) required for a rendered scene to count as non-blank.
pub const MIN_FOREGROUND_PIXEL_RATIO: f64 = 0.005;
/// Minimum distinct 4-bit-quantized RGB colors required for a genuine shaded 3D render.
pub const MIN_DISTINCT_QUANTIZED_COLORS: usize = 6;
/// Minimum changed pixels vs. baseline required when toggling fixtures/toolpaths/overlays/gizmos.
pub const MIN_DIFF_PIXELS_VS_BASELINE: usize = 80;

/// Per-scenario capture state carried on [`super::GuiState`] for
/// `viewport_capture_and_gizmo_rendering.feature`.
#[derive(Debug, Default)]
pub struct ViewportCaptureStateP45 {
    pub audit: Option<GuiViewportCaptureAudit>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given(
        "the workspace contains an imported 3D model, raw stock, and enabled fixtures",
        given_workspace_has_part_stock_and_fixtures,
    );
    reg.given(
        "the workspace contains generated toolpaths and completed stock simulation results",
        given_workspace_has_toolpaths_and_simulation,
    );
    reg.given(
        "the workspace contains machining boundaries, keep-out regions, reach analysis, and an active measurement",
        given_workspace_has_boundaries_keepouts_reach_measure,
    );
    reg.given(
        "the workspace contains a placed part, a 4th-axis rotary setup, and an active 2D sketch",
        given_workspace_has_placed_part_rotary_and_sketch,
    );

    reg.when_param(
        "I capture a shaded 3D viewport snapshot for {scene:ViewportCaptureScene}",
        when_capture_shaded_viewport_snapshot,
    );

    reg.then(
        "the captured 3D viewport snapshot contains a non-blank shaded render of the part, stock, origin triad, and fixtures",
        then_snapshot_renders_part_stock_triad_and_fixtures,
    );
    reg.then(
        "the captured 3D viewport snapshot contains a non-blank shaded render with changed pixels over baseline for cutting passes, cutter assembly, and simulated stock",
        then_snapshot_renders_toolpaths_cutter_and_sim_stock,
    );
    reg.then(
        "the captured 3D viewport snapshot contains a non-blank shaded render with changed pixels over baseline for boundaries, keep-out volume, reach shading, and measurement overlay",
        then_snapshot_renders_boundaries_keepouts_reach_measure,
    );
    reg.then(
        "the captured 3D viewport snapshot contains a non-blank shaded render with changed pixels over baseline for part transform handle, triad, rotary axis, and 2D sketch guides",
        then_snapshot_renders_transform_wcs_rotary_and_sketch,
    );
}

// ── Given / When Steps (100% routed through BddDriver) ───────────────────────────────────────────

fn prepare_scene(world: &mut BddWorld, scene: ViewportCaptureScene) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("open desktop workspace ctx".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;
    world.driver.gui_viewport_prepare_scene(app, &ctx, scene)?;
    world.mark_driver_exercised();
    Ok(())
}

fn given_workspace_has_part_stock_and_fixtures(world: &mut BddWorld) -> Result<(), StepError> {
    prepare_scene(world, ViewportCaptureScene::PartStockAndFixtures)
}

fn given_workspace_has_toolpaths_and_simulation(world: &mut BddWorld) -> Result<(), StepError> {
    prepare_scene(
        world,
        ViewportCaptureScene::ToolpathsCutterAndSimulatedStock,
    )
}

fn given_workspace_has_boundaries_keepouts_reach_measure(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    prepare_scene(
        world,
        ViewportCaptureScene::BoundariesKeepoutsReachAndMeasure,
    )
}

fn given_workspace_has_placed_part_rotary_and_sketch(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    prepare_scene(
        world,
        ViewportCaptureScene::TransformWcsRotaryAndSketchGuides,
    )
}

fn when_capture_shaded_viewport_snapshot(
    world: &mut BddWorld,
    scene: ViewportCaptureScene,
) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("open desktop workspace ctx".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;
    let audit = world.driver.gui_viewport_capture_scene(app, &ctx, scene)?;
    world.mark_driver_exercised();
    world.gui_state.viewport_capture_p45.audit = Some(audit);
    Ok(())
}

// ── Pure Verifiers (public for negative unit testing) ─────────────────────────────────────

/// Verifies generic rendered RGBA/PNG invariants: valid dimensions, non-blank foreground pixel
/// ratio, shaded color diversity, and measurable pixel delta against baseline.
pub fn verify_render_stats_non_blank_and_distinct(
    stats: &GuiViewportRenderStats,
    label: &str,
    require_baseline_delta: bool,
) -> Result<(), StepError> {
    if stats.width < 64
        || stats.height < 64
        || stats.decoded_width != stats.width
        || stats.decoded_height != stats.height
        || stats.png_byte_len < 64
        || stats.total_pixels == 0
    {
        return Err(StepError::Assertion(format!(
            "{label}: invalid decoded PNG dimensions/size (req={}x{}, decoded={}x{}, png_bytes={})",
            stats.width,
            stats.height,
            stats.decoded_width,
            stats.decoded_height,
            stats.png_byte_len
        )));
    }
    let fg_ratio = stats.non_background_pixels as f64 / stats.total_pixels as f64;
    if fg_ratio < MIN_FOREGROUND_PIXEL_RATIO {
        return Err(StepError::Assertion(format!(
            "{label}: rendered frame appears blank/uniform (foreground ratio {:.4} < {:.4}, non_bg={}/{})",
            fg_ratio, MIN_FOREGROUND_PIXEL_RATIO, stats.non_background_pixels, stats.total_pixels
        )));
    }
    if stats.distinct_quantized_colors < MIN_DISTINCT_QUANTIZED_COLORS {
        return Err(StepError::Assertion(format!(
            "{label}: rendered frame lacks shaded color diversity ({} distinct quantized colors < {})",
            stats.distinct_quantized_colors, MIN_DISTINCT_QUANTIZED_COLORS
        )));
    }
    if require_baseline_delta
        && (stats.diff_pixels_vs_baseline < MIN_DIFF_PIXELS_VS_BASELINE
            || stats.mean_abs_rgb_delta_vs_baseline <= 0.05)
    {
        return Err(StepError::Assertion(format!(
            "{label}: rendered frame did not differ measurably from baseline (diff_px={} < {}, mean_rgb_delta={:.4})",
            stats.diff_pixels_vs_baseline,
            MIN_DIFF_PIXELS_VS_BASELINE,
            stats.mean_abs_rgb_delta_vs_baseline
        )));
    }
    Ok(())
}

/// Verifies Scene 1 (`part-stock-and-fixtures`).
pub fn verify_part_stock_fixtures_capture(
    audit: &GuiViewportCaptureAudit,
) -> Result<(), StepError> {
    if audit.scene != ViewportCaptureScene::PartStockAndFixtures {
        return Err(StepError::Assertion(format!(
            "expected PartStockAndFixtures scene audit, got {:?}",
            audit.scene
        )));
    }
    verify_render_stats_non_blank_and_distinct(&audit.primary, "part-stock-and-fixtures", true)?;
    if !audit.has_stock_visual || audit.fixture_count == 0 || audit.fixture_triangle_count == 0 {
        return Err(StepError::Assertion(format!(
            "expected stock visual and non-empty fixture geometry: stock={} fixtures={} tris={}",
            audit.has_stock_visual, audit.fixture_count, audit.fixture_triangle_count
        )));
    }
    Ok(())
}

/// Verifies Scene 2 (`toolpaths-cutter-and-simulated-stock`).
pub fn verify_toolpaths_cutter_sim_capture(
    audit: &GuiViewportCaptureAudit,
) -> Result<(), StepError> {
    if audit.scene != ViewportCaptureScene::ToolpathsCutterAndSimulatedStock {
        return Err(StepError::Assertion(format!(
            "expected ToolpathsCutterAndSimulatedStock scene audit, got {:?}",
            audit.scene
        )));
    }
    verify_render_stats_non_blank_and_distinct(
        &audit.primary,
        "toolpaths-cutter-and-simulated-stock",
        true,
    )?;
    if audit.toolpath_entry_count == 0 || !audit.has_sim_stock_source || !audit.has_sim_cutter_mesh
    {
        return Err(StepError::Assertion(format!(
            "expected toolpaths, simulated stock, and 3D cutter mesh: toolpaths={} sim_stock={} cutter={}",
            audit.toolpath_entry_count, audit.has_sim_stock_source, audit.has_sim_cutter_mesh
        )));
    }
    Ok(())
}

/// Verifies Scene 3 (`boundaries-keepouts-reach-and-measure`).
pub fn verify_boundaries_keepouts_reach_measure_capture(
    audit: &GuiViewportCaptureAudit,
) -> Result<(), StepError> {
    if audit.scene != ViewportCaptureScene::BoundariesKeepoutsReachAndMeasure {
        return Err(StepError::Assertion(format!(
            "expected BoundariesKeepoutsReachAndMeasure scene audit, got {:?}",
            audit.scene
        )));
    }
    verify_render_stats_non_blank_and_distinct(
        &audit.primary,
        "boundaries-keepouts-reach-and-measure",
        true,
    )?;
    if let Some(sec) = &audit.secondary {
        verify_render_stats_non_blank_and_distinct(sec, "z-planes-secondary", true)?;
    }
    if !audit.has_boundary_preview
        || !audit.has_keepout_regions
        || !audit.has_reach_analysis
        || !audit.has_measure_state
        || !audit.has_tab_marker
    {
        return Err(StepError::Assertion(format!(
            "missing machining overlay state: boundary={} keepouts={} reach={} measure={} tab={}",
            audit.has_boundary_preview,
            audit.has_keepout_regions,
            audit.has_reach_analysis,
            audit.has_measure_state,
            audit.has_tab_marker
        )));
    }
    Ok(())
}

/// Verifies Scene 4 (`transform-wcs-rotary-and-sketch-guides`).
pub fn verify_transform_wcs_rotary_sketch_capture(
    audit: &GuiViewportCaptureAudit,
) -> Result<(), StepError> {
    if audit.scene != ViewportCaptureScene::TransformWcsRotaryAndSketchGuides {
        return Err(StepError::Assertion(format!(
            "expected TransformWcsRotaryAndSketchGuides scene audit, got {:?}",
            audit.scene
        )));
    }
    verify_render_stats_non_blank_and_distinct(
        &audit.primary,
        "transform-wcs-rotary-and-sketch-guides (translate)",
        true,
    )?;
    let sec = audit.secondary.as_ref().ok_or_else(|| {
        StepError::Assertion("missing secondary Rotate-gizmo viewport capture".to_string())
    })?;
    verify_render_stats_non_blank_and_distinct(
        sec,
        "transform-wcs-rotary-and-sketch-guides (rotate)",
        true,
    )?;
    if !audit.has_part_transform_gizmo || !audit.has_rotary_gizmo || audit.sketch_visual_count == 0
    {
        return Err(StepError::Assertion(format!(
            "missing interactive guide state: part_gizmo={} rotary={} sketches={}",
            audit.has_part_transform_gizmo, audit.has_rotary_gizmo, audit.sketch_visual_count
        )));
    }
    Ok(())
}

// ── Then Steps ───────────────────────────────────────────────────────────────────────────────────

fn then_snapshot_renders_part_stock_triad_and_fixtures(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let audit = world
        .gui_state
        .viewport_capture_p45
        .audit
        .as_ref()
        .ok_or_else(|| StepError::MissingState("viewport_capture_p45.audit".to_string()))?;
    verify_part_stock_fixtures_capture(audit)
}

fn then_snapshot_renders_toolpaths_cutter_and_sim_stock(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let audit = world
        .gui_state
        .viewport_capture_p45
        .audit
        .as_ref()
        .ok_or_else(|| StepError::MissingState("viewport_capture_p45.audit".to_string()))?;
    verify_toolpaths_cutter_sim_capture(audit)
}

fn then_snapshot_renders_boundaries_keepouts_reach_measure(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let audit = world
        .gui_state
        .viewport_capture_p45
        .audit
        .as_ref()
        .ok_or_else(|| StepError::MissingState("viewport_capture_p45.audit".to_string()))?;
    verify_boundaries_keepouts_reach_measure_capture(audit)
}

fn then_snapshot_renders_transform_wcs_rotary_and_sketch(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let audit = world
        .gui_state
        .viewport_capture_p45
        .audit
        .as_ref()
        .ok_or_else(|| StepError::MissingState("viewport_capture_p45.audit".to_string()))?;
    verify_transform_wcs_rotary_sketch_capture(audit)
}
