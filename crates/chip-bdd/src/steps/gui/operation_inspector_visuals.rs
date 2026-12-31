//! BDD step bindings and pure read-only verifiers for
//! `behavior/gui/friendly_operation_inspector_visuals.feature` (`p64-m4`).
//!
//! Drives real headless `egui` Operation Inspector frames via [`ChipCutterApp`] to verify:
//! - Pinned Operation Summary & Health Strip above all 5 tabs (`Tool | Geometry | Heights | Passes | Linking`)
//! - Clickable assigned tool chip navigation to `[Tool]`
//! - All 4 procedural `ThemeTokens`-only `egui::Painter` diagrams across Dark & Light themes
//!   with non-zero dimensions, `<= 1.0 px` 10-frame height drift, and zero missing glyphs
//! - Strategy-first `[Passes]` card ordering ahead of `Depth Passes & Stock to Leave`
//! - Progressive disclosure: default-collapsed secondary cards, click-to-expand with `<= 1.0 px`
//!   10-frame stability, and auto-expansion when explicitly configured.

use std::sync::Arc;

use chip_cad::CadDocument;
use chip_cam::{
    BoxAnchor27, MotionRole, Operation, OperationKind, OperationRotaryMode, OperationStatus,
    RestMachiningMode, RotaryConfig, RotaryDriveMode, Setup, StockConfig, StrategyParams,
    ToolpathBuilder, WcsOriginMode, WorkOffsetSlot,
};
use chip_gui::{
    WorkspacePane,
    app::ChipCutterApp,
    panels::{InspectorFocus, OperationTab},
    theme::{AppTheme, apply_theme},
};
use chip_math::{DVec3, DisplayUnit, ParamLength};
use chip_project::{ProjectDocument, ToolpathCache, compute_operation_input_hash};
use chip_tools::{CutterGeometry, Tool, default_starter_tool_library};
use egui::{Pos2, Rect, Vec2};

use crate::{
    builders::gui_harness::{
        assert_no_exotic_glyphs, click_primary, collect_texts, find_text_rect,
        find_text_rect_containing, pump_ui_frame,
    },
    registry::{StepError, StepRegistry},
    steps::params::{
        OpInspectorDiagramKind, OpInspectorSectionKind, OpInspectorTabParam, WorkspaceThemeKind,
    },
    world::BddWorld,
};

const INSPECTOR_SCREEN: Vec2 = egui::vec2(440.0, 2400.0);
const STABILITY_FRAMES: usize = 10;

/// Consolidated read-only capture for all `friendly_operation_inspector_visuals.feature` scenarios.
#[derive(Debug, Clone, Default)]
pub struct OperationInspectorVisualsCapture {
    pub frame_time: f64,
    // Summary strip observations
    pub active_tab: Option<OperationTab>,
    pub summary_strip_rect: Option<Rect>,
    pub tab_bar_rect: Option<Rect>,
    pub status_badge_text: String,
    pub status_badge_rect: Option<Rect>,
    pub tool_chip_text: String,
    pub tool_chip_rect: Option<Rect>,
    pub telemetry_line_text: String,
    pub telemetry_line_rect: Option<Rect>,
    // Tool chip navigation
    pub tab_before_click: Option<OperationTab>,
    pub tab_after_click: Option<OperationTab>,
    pub tool_chip_clicked: bool,
    // Diagram inspection
    pub inspected_diagram: Option<OpInspectorDiagramKind>,
    pub inspected_theme: Option<WorkspaceThemeKind>,
    pub diagram_title_seen: bool,
    pub diagram_width_px: f32,
    pub diagram_height_px: f32,
    pub diagram_height_drift_px: f32,
    pub missing_glyph_count: usize,
    pub frames_measured: usize,
    // Passes tab card ordering
    pub strategy_card_rect: Option<Rect>,
    pub depth_passes_card_rect: Option<Rect>,
    // Progressive disclosure
    pub inspected_section: Option<OpInspectorSectionKind>,
    pub section_header_visible: bool,
    pub section_body_visible_initially: bool,
    pub section_header_clicked: bool,
    pub section_body_visible_after_expand: bool,
    pub inspector_max_drift_px: f32,
}

pub(super) fn register(reg: &mut StepRegistry) {
    // ── Given ─────────────────────────────────────────────────────────────────────────────────
    reg.given(
        "the workspace contains a setup with a selected milling operation",
        |world| {
            seed_milling_operation_workspace(world, OperationKind::Pocket2D, OperationTab::Tool)
        },
    );
    reg.given(
        "the workspace contains a setup with a selected milling operation on the Passes tab",
        |world| {
            seed_milling_operation_workspace(world, OperationKind::Pocket2D, OperationTab::Passes)
        },
    );
    reg.given_param(
        "the workspace contains an operation configured for the {diagram_kind:OpInspectorDiagramKind} diagram",
        given_operation_for_diagram,
    );
    reg.given(
        "the workspace contains a setup with a selected 2D Pocket operation",
        |world| {
            seed_milling_operation_workspace(world, OperationKind::Pocket2D, OperationTab::Passes)
        },
    );
    reg.given(
        "the workspace contains a setup with a default milling operation",
        given_default_milling_operation,
    );
    reg.given_param(
        "the workspace contains an operation with {section_kind:OpInspectorSectionKind} explicitly configured",
        given_operation_with_configured_section,
    );

    // ── When ──────────────────────────────────────────────────────────────────────────────────
    reg.when_param(
        "I select the {tab:OpInspectorTabParam} tab in the Operation Inspector",
        when_select_op_inspector_tab,
    );
    reg.when(
        "I click the assigned tool chip in the Operation Summary Strip",
        when_click_assigned_tool_chip_in_summary_strip,
    );
    reg.when_template(
        "I inspect the {diagram_kind:OpInspectorDiagramKind} diagram in the Operation Inspector in {theme:WorkspaceThemeKind} theme",
        when_inspect_diagram_in_theme,
    );
    reg.when(
        "I inspect the vertical card order of the Passes tab in the Operation Inspector",
        when_inspect_passes_vertical_card_order,
    );
    reg.when_param(
        "I open the tab containing the {section_kind:OpInspectorSectionKind} section in the Operation Inspector",
        when_open_tab_for_section,
    );
    reg.when_param(
        "I expand the {section_kind:OpInspectorSectionKind} disclosure card in the Operation Inspector",
        when_expand_disclosure_card,
    );

    // ── Then ──────────────────────────────────────────────────────────────────────────────────
    reg.then(
        "the pinned Operation Summary and Health Strip is rendered above the tab bar",
        |world| verify_summary_strip_rendered_above_tab_bar(&world.gui_state.op_inspector_visuals),
    );
    reg.then(
        "the summary strip displays the operation status badge",
        |world| verify_summary_strip_status_badge(&world.gui_state.op_inspector_visuals),
    );
    reg.then(
        "the summary strip displays the assigned tool chip and cut telemetry",
        |world| verify_summary_strip_tool_chip_and_telemetry(&world.gui_state.op_inspector_visuals),
    );
    reg.then(
        "the Operation Inspector active tab switches to the Tool tab",
        |world| verify_active_tab_switched_to_tool(&world.gui_state.op_inspector_visuals),
    );
    reg.then_param(
        "the {diagram_kind:OpInspectorDiagramKind} diagram renders with non-zero dimensions and height drift within 1 px across 10 frames",
        |world, diagram_kind: OpInspectorDiagramKind| {
            verify_diagram_dimensions_and_drift(
                &world.gui_state.op_inspector_visuals,
                diagram_kind,
            )
        },
    );
    reg.then_param(
        "the {diagram_kind:OpInspectorDiagramKind} diagram renders zero missing glyphs",
        |world, diagram_kind: OpInspectorDiagramKind| {
            verify_diagram_zero_missing_glyphs(&world.gui_state.op_inspector_visuals, diagram_kind)
        },
    );
    reg.then(
        "the strategy-specific primary card appears above Depth Passes and Stock to Leave",
        |world| verify_strategy_card_above_depth_passes(&world.gui_state.op_inspector_visuals),
    );
    reg.then_param(
        "the {section_kind:OpInspectorSectionKind} disclosure card starts in the collapsed state",
        |world, section_kind: OpInspectorSectionKind| {
            verify_section_starts_collapsed(&world.gui_state.op_inspector_visuals, section_kind)
        },
    );
    reg.then_param(
        "the {section_kind:OpInspectorSectionKind} disclosure card transitions to the expanded state with visible controls",
        |world, section_kind: OpInspectorSectionKind| {
            verify_section_expanded_with_visible_controls(
                &world.gui_state.op_inspector_visuals,
                section_kind,
            )
        },
    );
    reg.then_param(
        "the {section_kind:OpInspectorSectionKind} disclosure card starts in the expanded state",
        |world, section_kind: OpInspectorSectionKind| {
            verify_section_starts_expanded(&world.gui_state.op_inspector_visuals, section_kind)
        },
    );
}

// ── Scene Builders & Helpers ─────────────────────────────────────────────────────────────────────

fn to_gui_tab(tab: OpInspectorTabParam) -> OperationTab {
    match tab {
        OpInspectorTabParam::Tool => OperationTab::Tool,
        OpInspectorTabParam::Geometry => OperationTab::Geometry,
        OpInspectorTabParam::Heights => OperationTab::Heights,
        OpInspectorTabParam::Passes => OperationTab::Passes,
        OpInspectorTabParam::Linking => OperationTab::Linking,
    }
}

fn tab_label(tab: OpInspectorTabParam) -> &'static str {
    match tab {
        OpInspectorTabParam::Tool => "Tool",
        OpInspectorTabParam::Geometry => "Geometry",
        OpInspectorTabParam::Heights => "Heights",
        OpInspectorTabParam::Passes => "Passes",
        OpInspectorTabParam::Linking => "Linking",
    }
}

fn diagram_tab_and_title(kind: OpInspectorDiagramKind) -> (OperationTab, &'static str) {
    match kind {
        OpInspectorDiagramKind::ZHeightClearanceStack => {
            (OperationTab::Heights, "Z-Height Clearance Stack")
        }
        OpInspectorDiagramKind::RotaryRadialClearanceStack => {
            (OperationTab::Heights, "Rotary Radial Clearance Stack")
        }
        OpInspectorDiagramKind::CutEngagementStepdown => {
            (OperationTab::Passes, "Cut Engagement & Stepdown")
        }
        OpInspectorDiagramKind::SpindleLoadDeflectionBars => {
            (OperationTab::Tool, "Spindle Load & Tip Deflection")
        }
        OpInspectorDiagramKind::EntryLeadInSchematic => {
            (OperationTab::Linking, "Entry & Lead-In Schematic")
        }
    }
}

fn section_spec(kind: OpInspectorSectionKind) -> (OperationTab, &'static str, &'static str) {
    match kind {
        OpInspectorSectionKind::AdvancedFeeds => (
            OperationTab::Tool,
            "Advanced Feeds & Overrides",
            "Lead Feed",
        ),
        OpInspectorSectionKind::RestMachining => {
            (OperationTab::Passes, "2.5D Rest Machining", "Rest Mode")
        }
        OpInspectorSectionKind::RotaryIndexing => (
            OperationTab::Passes,
            "4th-Axis Indexing / Wrapping",
            "Rotary Mode",
        ),
        OpInspectorSectionKind::HoldingTabs => {
            (OperationTab::Passes, "Holding Tabs", "Tab Profile")
        }
        OpInspectorSectionKind::ToolpathClearanceInspector => (
            OperationTab::Passes,
            "Toolpath Geometry & Clearance Inspector",
            "Cutting Bounds (WCS)",
        ),
    }
}

fn starter_flat_tool() -> Tool {
    let lib = default_starter_tool_library();
    lib.tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .cloned()
        .unwrap_or_else(|| lib.tools[0].clone())
}

fn starter_ball_tool() -> Tool {
    let lib = default_starter_tool_library();
    lib.tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::BallEndmill { .. }))
        .cloned()
        .unwrap_or_else(|| lib.tools[0].clone())
}

fn build_box_setup(enable_rotary: bool) -> Setup {
    let mut setup = Setup::new("setup_p64m4", "Setup 1", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(100.0),
        depth_y: ParamLength::from_mm(80.0),
        height_z: ParamLength::from_mm(20.0),
        xy_align: chip_cam::FixedBoxXyAlign::CenterXy,
        z_align: chip_cam::FixedBoxZAlign::CenterZ,
    };
    if enable_rotary {
        setup.rotary = RotaryConfig {
            mode: RotaryDriveMode::Simultaneous4Axis,
            ..RotaryConfig::default()
        };
    }
    setup
}

fn build_sample_toolpath_cache(project: &ProjectDocument, op_id: &str) -> ToolpathCache {
    let mut cache = ToolpathCache::new(8);
    let mut b = ToolpathBuilder::new(op_id);
    b.rapid_to(DVec3::new(-20.0, -10.0, 10.0));
    b.linear_to(DVec3::new(-20.0, -10.0, -2.0), 250.0, MotionRole::Plunge);
    b.linear_to(DVec3::new(20.0, -10.0, -2.0), 800.0, MotionRole::Cut);
    b.linear_to(DVec3::new(20.0, 10.0, -2.0), 800.0, MotionRole::Cut);
    b.linear_to(DVec3::new(-20.0, 10.0, -2.0), 800.0, MotionRole::Cut);
    b.linear_to(DVec3::new(-20.0, -10.0, -2.0), 800.0, MotionRole::Cut);
    b.rapid_to(DVec3::new(-20.0, -10.0, 10.0));
    let tp = Arc::new(b.finish());
    if let Some(hk) = compute_operation_input_hash(project, 0, 0, 1) {
        cache.insert(op_id.to_string(), hk, tp);
    }
    cache
}

fn install_op_scene(
    world: &mut BddWorld,
    project: ProjectDocument,
    cache: ToolpathCache,
    initial_tab: OperationTab,
) -> Result<(), StepError> {
    let app = require_exec!(
        world.gui_state.app.as_mut(),
        "missing open desktop workspace app"
    );
    app.install_headless_scene(project, Arc::new(CadDocument::empty()), 1, cache, 0);
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 0,
    });
    app.set_operation_tab(initial_tab);
    world.gui_state.op_inspector_visuals = OperationInspectorVisualsCapture {
        frame_time: 1.0,
        ..Default::default()
    };
    Ok(())
}

fn seed_milling_operation_workspace(
    world: &mut BddWorld,
    kind: OperationKind,
    initial_tab: OperationTab,
) -> Result<(), StepError> {
    let tool = starter_flat_tool();
    let mut project = ProjectDocument::new("p64_m4_milling");
    project.display_units = DisplayUnit::Millimeter;
    project.tools = vec![tool.clone()];
    let mut setup = build_box_setup(false);
    let mut op = Operation::new("op_p64m4_main", "Pocket Roughing", kind);
    op.tool_id = Some(tool.id);
    op.runtime_status = OperationStatus::Clean;
    setup.operations.push(op);
    project.setups = vec![setup];
    let cache = build_sample_toolpath_cache(&project, "op_p64m4_main");
    install_op_scene(world, project, cache, initial_tab)
}

fn given_operation_for_diagram(
    world: &mut BddWorld,
    diagram_kind: OpInspectorDiagramKind,
) -> Result<(), StepError> {
    let is_rotary = diagram_kind == OpInspectorDiagramKind::RotaryRadialClearanceStack;
    let tool = if is_rotary {
        starter_ball_tool()
    } else {
        starter_flat_tool()
    };
    let mut project = ProjectDocument::new("p64_m4_diagram");
    project.display_units = DisplayUnit::Millimeter;
    project.tools = vec![tool.clone()];
    let mut setup = build_box_setup(is_rotary);
    let op_kind = if is_rotary {
        OperationKind::Rotary4AxisSim
    } else {
        OperationKind::Pocket2D
    };
    let mut op = Operation::new("op_p64m4_diag", "Diagram Op", op_kind);
    op.tool_id = Some(tool.id);
    op.runtime_status = OperationStatus::Clean;
    setup.operations.push(op);
    project.setups = vec![setup];
    let cache = build_sample_toolpath_cache(&project, "op_p64m4_diag");
    let (tab, _) = diagram_tab_and_title(diagram_kind);
    install_op_scene(world, project, cache, tab)
}

fn given_default_milling_operation(world: &mut BddWorld) -> Result<(), StepError> {
    let tool = starter_flat_tool();
    let mut project = ProjectDocument::new("p64_m4_default_disclosure");
    project.display_units = DisplayUnit::Millimeter;
    project.tools = vec![tool.clone()];
    // Enable 4th-axis rotary on setup while keeping op.rotary == None so all 5 secondary
    // disclosure cards (advanced-feeds, rest-machining, rotary-indexing, holding-tabs,
    // toolpath-clearance-inspector) render cleanly on this single default Contour2D operation.
    let mut setup = build_box_setup(true);
    let mut op = Operation::new(
        "op_p64m4_default",
        "Default Contour",
        OperationKind::Contour2D,
    );
    op.tool_id = Some(tool.id);
    op.runtime_status = OperationStatus::Clean;
    setup.operations.push(op);
    project.setups = vec![setup];
    let cache = build_sample_toolpath_cache(&project, "op_p64m4_default");
    install_op_scene(world, project, cache, OperationTab::Tool)
}

fn given_operation_with_configured_section(
    world: &mut BddWorld,
    section_kind: OpInspectorSectionKind,
) -> Result<(), StepError> {
    let tool = starter_flat_tool();
    let mut project = ProjectDocument::new("p64_m4_configured_disclosure");
    project.display_units = DisplayUnit::Millimeter;
    project.tools = vec![tool.clone()];
    let mut setup = build_box_setup(true);
    let op_id = format!("op_p64m4_cfg_{}", section_kind.as_str());
    let mut op = Operation::new(&op_id, "Configured Contour", OperationKind::Contour2D);
    op.tool_id = Some(tool.id);
    op.runtime_status = OperationStatus::Clean;

    match section_kind {
        OpInspectorSectionKind::AdvancedFeeds => {
            op.feed_overrides.plunge_feed_mm_min = Some(320.0);
        }
        OpInspectorSectionKind::RestMachining => {
            op.passes.rest_machining.mode = RestMachiningMode::FromPreviousTool {
                prev_tool_diameter: ParamLength::from_mm(12.0),
                prev_stock_to_leave: ParamLength::from_mm(0.0),
            };
        }
        OpInspectorSectionKind::RotaryIndexing => {
            op.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg: 90.0 };
        }
        OpInspectorSectionKind::HoldingTabs => {
            if let StrategyParams::Contour2D(p) = op.strategy_mut() {
                p.tabs.enabled = true;
            }
        }
        OpInspectorSectionKind::ToolpathClearanceInspector => {}
    }

    setup.operations.push(op);
    project.setups = vec![setup];
    let cache = build_sample_toolpath_cache(&project, &op_id);
    install_op_scene(world, project, cache, OperationTab::Tool)
}

fn step_inspector(
    ctx: &egui::Context,
    app: &mut ChipCutterApp,
    frame_time: &mut f64,
    events: Vec<egui::Event>,
    label: &str,
) -> Result<Vec<egui::epaint::ClippedShape>, StepError> {
    *frame_time += 0.032;
    let shapes = pump_ui_frame(ctx, INSPECTOR_SCREEN, *frame_time, events, |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::Inspector);
    });
    let _ = assert_no_exotic_glyphs(&shapes, label)?;
    Ok(shapes)
}

fn collect_text_rects(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, Rect)> {
    fn visit(shape: &egui::Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            egui::Shape::Text(t) => {
                out.push((t.galley.text().to_owned(), t.visual_bounding_rect()));
            }
            egui::Shape::Vec(v) => {
                for s in v {
                    visit(s, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in shapes {
        visit(&cs.shape, &mut out);
    }
    out
}

fn collect_painted_rects(shapes: &[egui::epaint::ClippedShape]) -> Vec<Rect> {
    fn visit(shape: &egui::Shape, out: &mut Vec<Rect>) {
        match shape {
            egui::Shape::Rect(r) => out.push(r.rect),
            egui::Shape::Vec(v) => {
                for s in v {
                    visit(s, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in shapes {
        visit(&cs.shape, &mut out);
    }
    out
}

/// Finds the smallest painted `egui::Shape::Rect` enclosing `title_rect` that represents a
/// procedural diagram canvas (`width >= 100.0`, `height >= 50.0`).
fn find_enclosing_diagram_rect(
    shapes: &[egui::epaint::ClippedShape],
    title_rect: Rect,
) -> Option<Rect> {
    let probe = title_rect.center();
    collect_painted_rects(shapes)
        .into_iter()
        .filter(|r| {
            r.width() >= 100.0 && r.height() >= 50.0 && r.height() <= 240.0 && r.contains(probe)
        })
        .min_by(|a, b| {
            (a.width() * a.height())
                .partial_cmp(&(b.width() * b.height()))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
}

fn count_missing_glyphs(shapes: &[egui::epaint::ClippedShape]) -> usize {
    const FORBIDDEN: &[char] = &['\u{FFFD}', '☑', '☐', '▾', '▸', '↳', '✓'];
    let mut texts = Vec::new();
    for cs in shapes {
        collect_texts(&cs.shape, &mut texts);
    }
    texts
        .iter()
        .flat_map(|s| s.chars())
        .filter(|c| FORBIDDEN.contains(c))
        .count()
}

fn measure_10_frame_text_drift(
    ctx: &egui::Context,
    app: &mut ChipCutterApp,
    frame_time: &mut f64,
    label: &str,
) -> Result<(f32, usize), StepError> {
    let mut frame_rects: Vec<Vec<(String, Rect)>> = Vec::with_capacity(STABILITY_FRAMES);
    for idx in 0..STABILITY_FRAMES {
        let shapes = step_inspector(ctx, app, frame_time, Vec::new(), &format!("{label}_{idx}"))?;
        frame_rects.push(collect_text_rects(&shapes));
    }
    let baseline = &frame_rects[1];
    let mut max_drift = 0.0_f32;
    for rects in frame_rects.iter().skip(2) {
        if rects.len() != baseline.len() {
            max_drift = max_drift.max(999.0);
            continue;
        }
        for ((l0, r0), (l1, r1)) in baseline.iter().zip(rects.iter()) {
            if l0 != l1 {
                max_drift = max_drift.max(999.0);
            } else {
                max_drift = max_drift
                    .max((r0.min.x - r1.min.x).abs())
                    .max((r0.min.y - r1.min.y).abs());
            }
        }
    }
    Ok((max_drift, frame_rects.len()))
}

fn section_body_visible(
    shapes: &[egui::epaint::ClippedShape],
    kind: OpInspectorSectionKind,
) -> bool {
    let (_, header, body_marker) = section_spec(kind);
    let rects = collect_text_rects(shapes);
    match kind {
        OpInspectorSectionKind::HoldingTabs => {
            // Collapsed Holding Tabs renders only the single section header `"Holding Tabs"`.
            // Expanded Holding Tabs renders the inner `"Holding Tabs"` toggle row (and `"Tab Profile"` when enabled).
            let header_hits = rects.iter().filter(|(t, _)| t == header).count();
            header_hits >= 2 || rects.iter().any(|(t, _)| t.contains(body_marker))
        }
        _ => rects.iter().any(|(t, _)| t.contains(body_marker)),
    }
}

// ── When Steps ───────────────────────────────────────────────────────────────────────────────────

fn when_select_op_inspector_tab(
    world: &mut BddWorld,
    tab: OpInspectorTabParam,
) -> Result<(), StepError> {
    let ctx = require_exec!(world.gui_state.app_ctx.clone(), "missing app_ctx");
    let app = require_exec!(world.gui_state.app.as_mut(), "missing app");
    let cap = &mut world.gui_state.op_inspector_visuals;

    // Render initial settled frame, then click the requested Operation Inspector tab button.
    let _ = step_inspector(&ctx, app, &mut cap.frame_time, Vec::new(), "tab_warmup")?;
    let shapes0 = step_inspector(&ctx, app, &mut cap.frame_time, Vec::new(), "tab_before")?;
    let target_lbl = tab_label(tab);
    let tab_btn = require_step!(
        find_text_rect(&shapes0, target_lbl),
        "Operation Inspector tab button '{target_lbl}' not rendered"
    );
    let _ = step_inspector(
        &ctx,
        app,
        &mut cap.frame_time,
        click_primary(tab_btn.center()),
        "click_op_tab",
    )?;
    let shapes = step_inspector(&ctx, app, &mut cap.frame_time, Vec::new(), "tab_after")?;

    let tab_bar_rect = ["Tool", "Geometry", "Heights", "Passes", "Linking"]
        .into_iter()
        .filter_map(|lbl| find_text_rect(&shapes, lbl))
        .fold(None::<Rect>, |acc, r| Some(acc.map_or(r, |a| a.union(r))));

    let text_rects = collect_text_rects(&shapes);
    let status_hit = text_rects.iter().find(|(t, r)| {
        matches!(
            t.as_str(),
            "Clean" | "Dirty" | "Needs Re-Pick" | "Error" | "WARN" | "CRITICAL" | "Suppressed"
        ) && tab_bar_rect.is_some_and(|tb| r.max.y <= tb.min.y + 2.0)
    });
    let tool_hit = text_rects.iter().find(|(t, r)| {
        (t.starts_with('T') && t.contains("mm") || t == "No Tool")
            && tab_bar_rect.is_some_and(|tb| r.max.y <= tb.min.y + 2.0)
    });
    let telemetry_hit = text_rects.iter().find(|(t, r)| {
        t.contains("RPM") && tab_bar_rect.is_some_and(|tb| r.max.y <= tb.min.y + 2.0)
    });

    let strip_rect = [
        status_hit.map(|(_, r)| *r),
        tool_hit.map(|(_, r)| *r),
        telemetry_hit.map(|(_, r)| *r),
    ]
    .into_iter()
    .flatten()
    .fold(None::<Rect>, |acc, r| Some(acc.map_or(r, |a| a.union(r))));

    cap.active_tab = Some(to_gui_tab(tab));
    cap.tab_bar_rect = tab_bar_rect;
    cap.summary_strip_rect = strip_rect;
    if let Some((txt, r)) = status_hit {
        cap.status_badge_text = txt.clone();
        cap.status_badge_rect = Some(*r);
    }
    if let Some((txt, r)) = tool_hit {
        cap.tool_chip_text = txt.clone();
        cap.tool_chip_rect = Some(*r);
    }
    if let Some((txt, r)) = telemetry_hit {
        cap.telemetry_line_text = txt.clone();
        cap.telemetry_line_rect = Some(*r);
    }
    Ok(())
}

fn when_click_assigned_tool_chip_in_summary_strip(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = require_exec!(world.gui_state.app_ctx.clone(), "missing app_ctx");
    let app = require_exec!(world.gui_state.app.as_mut(), "missing app");
    let cap = &mut world.gui_state.op_inspector_visuals;

    cap.tab_before_click = Some(app.active_operation_tab());
    let _ = step_inspector(&ctx, app, &mut cap.frame_time, Vec::new(), "chip_warmup")?;
    let shapes = step_inspector(&ctx, app, &mut cap.frame_time, Vec::new(), "chip_before")?;
    let tab_bar_y = find_text_rect(&shapes, "Tool")
        .map(|r| r.min.y)
        .unwrap_or(f32::INFINITY);

    let chip_rect = collect_text_rects(&shapes)
        .into_iter()
        .find(|(t, r)| {
            (t.starts_with('T') && t.contains("mm") || t == "No Tool") && r.max.y <= tab_bar_y + 2.0
        })
        .map(|(_, r)| r);
    let chip = require_step!(
        chip_rect,
        "assigned tool chip not found above Operation Inspector tab bar"
    );

    let _ = step_inspector(
        &ctx,
        app,
        &mut cap.frame_time,
        click_primary(chip.center()),
        "click_tool_chip",
    )?;
    let _ = step_inspector(&ctx, app, &mut cap.frame_time, Vec::new(), "chip_after")?;

    cap.tool_chip_clicked = true;
    cap.tab_after_click = Some(app.active_operation_tab());
    Ok(())
}

fn when_inspect_diagram_in_theme(
    world: &mut BddWorld,
    args: &crate::template::StepArgs,
) -> Result<(), StepError> {
    let diagram_kind = args.param::<OpInspectorDiagramKind>("diagram_kind")?;
    let theme_param = args.param::<WorkspaceThemeKind>("theme")?;
    let app_theme = match theme_param {
        WorkspaceThemeKind::Dark => AppTheme::Dark,
        WorkspaceThemeKind::Light => AppTheme::Light,
    };

    let ctx = require_exec!(world.gui_state.app_ctx.clone(), "missing app_ctx");
    let app = require_exec!(world.gui_state.app.as_mut(), "missing app");
    let cap = &mut world.gui_state.op_inspector_visuals;

    apply_theme(&ctx, app_theme);
    app.set_theme(&ctx, app_theme);
    let (target_tab, title) = diagram_tab_and_title(diagram_kind);
    app.set_operation_tab(target_tab);

    let mut frame_rects: Vec<Rect> = Vec::with_capacity(STABILITY_FRAMES);
    let mut missing = 0usize;
    let mut saw_title = false;
    for f_idx in 0..STABILITY_FRAMES {
        let shapes = step_inspector(
            &ctx,
            app,
            &mut cap.frame_time,
            Vec::new(),
            &format!("diag_{}_{f_idx}", diagram_kind.as_str()),
        )?;
        missing += count_missing_glyphs(&shapes);
        if let Some(title_rect) = find_text_rect(&shapes, title) {
            saw_title = true;
            if let Some(frame_rect) = find_enclosing_diagram_rect(&shapes, title_rect) {
                frame_rects.push(frame_rect);
            }
        }
    }

    let (width, height, drift) = if frame_rects.len() >= 2 {
        let base = frame_rects[1];
        let max_dh = frame_rects
            .iter()
            .skip(2)
            .map(|r| (r.height() - base.height()).abs())
            .fold(0.0_f32, f32::max);
        (base.width(), base.height(), max_dh)
    } else if let Some(first) = frame_rects.first() {
        (first.width(), first.height(), 999.0)
    } else {
        (0.0, 0.0, 999.0)
    };

    cap.inspected_diagram = Some(diagram_kind);
    cap.inspected_theme = Some(theme_param);
    cap.diagram_title_seen = saw_title;
    cap.diagram_width_px = width;
    cap.diagram_height_px = height;
    cap.diagram_height_drift_px = drift;
    cap.missing_glyph_count = missing;
    cap.frames_measured = STABILITY_FRAMES;
    Ok(())
}

fn when_inspect_passes_vertical_card_order(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = require_exec!(world.gui_state.app_ctx.clone(), "missing app_ctx");
    let app = require_exec!(world.gui_state.app.as_mut(), "missing app");
    let cap = &mut world.gui_state.op_inspector_visuals;

    app.set_operation_tab(OperationTab::Passes);
    let _ = step_inspector(&ctx, app, &mut cap.frame_time, Vec::new(), "order_warmup")?;
    let shapes = step_inspector(&ctx, app, &mut cap.frame_time, Vec::new(), "order_measure")?;

    cap.strategy_card_rect = find_text_rect(&shapes, "2D Pocket Strategy");
    cap.depth_passes_card_rect = find_text_rect(&shapes, "Depth Passes & Stock to Leave");
    Ok(())
}

fn when_open_tab_for_section(
    world: &mut BddWorld,
    section_kind: OpInspectorSectionKind,
) -> Result<(), StepError> {
    let ctx = require_exec!(world.gui_state.app_ctx.clone(), "missing app_ctx");
    let app = require_exec!(world.gui_state.app.as_mut(), "missing app");
    let cap = &mut world.gui_state.op_inspector_visuals;

    let (target_tab, header, _) = section_spec(section_kind);
    app.set_operation_tab(target_tab);
    let _ = step_inspector(&ctx, app, &mut cap.frame_time, Vec::new(), "sec_warmup")?;
    let shapes = step_inspector(&ctx, app, &mut cap.frame_time, Vec::new(), "sec_inspect")?;

    cap.inspected_section = Some(section_kind);
    cap.section_header_visible = find_text_rect(&shapes, header).is_some()
        || find_text_rect_containing(&shapes, header).is_some();
    cap.section_body_visible_initially = section_body_visible(&shapes, section_kind);
    Ok(())
}

fn when_expand_disclosure_card(
    world: &mut BddWorld,
    section_kind: OpInspectorSectionKind,
) -> Result<(), StepError> {
    let ctx = require_exec!(world.gui_state.app_ctx.clone(), "missing app_ctx");
    let app = require_exec!(world.gui_state.app.as_mut(), "missing app");
    let cap = &mut world.gui_state.op_inspector_visuals;

    let (target_tab, header, _) = section_spec(section_kind);
    app.set_operation_tab(target_tab);
    let _ = step_inspector(&ctx, app, &mut cap.frame_time, Vec::new(), "exp_warmup")?;
    let before = step_inspector(&ctx, app, &mut cap.frame_time, Vec::new(), "exp_before")?;

    let initial_body = section_body_visible(&before, section_kind);
    let hdr_rect =
        find_text_rect(&before, header).or_else(|| find_text_rect_containing(&before, header));
    let hdr = require_step!(
        hdr_rect,
        "disclosure header '{header}' not visible on {target_tab:?}"
    );

    let _ = step_inspector(
        &ctx,
        app,
        &mut cap.frame_time,
        click_primary(hdr.center()),
        "click_disclosure_header",
    )?;
    let after = step_inspector(&ctx, app, &mut cap.frame_time, Vec::new(), "exp_after")?;
    let expanded_body = section_body_visible(&after, section_kind);

    let (max_drift, frames) = measure_10_frame_text_drift(
        &ctx,
        app,
        &mut cap.frame_time,
        &format!("exp_drift_{}", section_kind.as_str()),
    )?;

    cap.inspected_section = Some(section_kind);
    cap.section_header_visible = true;
    cap.section_body_visible_initially = initial_body;
    cap.section_header_clicked = true;
    cap.section_body_visible_after_expand = expanded_body;
    cap.inspector_max_drift_px = max_drift;
    cap.frames_measured = frames;
    Ok(())
}

// ── Pure Read-Only Verifiers (Backed by `negative_tests/operation_inspector_visuals.rs`) ─────────

pub fn verify_summary_strip_rendered_above_tab_bar(
    cap: &OperationInspectorVisualsCapture,
) -> Result<(), StepError> {
    let strip = require_step!(
        cap.summary_strip_rect,
        "pinned Operation Summary and Health Strip was not rendered"
    );
    let tabs = require_step!(
        cap.tab_bar_rect,
        "Operation Inspector tab bar was not rendered"
    );
    ensure_step!(
        strip.width() > 40.0 && strip.height() > 16.0,
        "Operation Summary Strip dimensions are degenerate: {strip:?}"
    );
    ensure_step!(
        strip.min.y < tabs.min.y && strip.max.y <= tabs.min.y + 2.0,
        "expected Summary Strip ({strip:?}) strictly above tab bar ({tabs:?})"
    );
    Ok(())
}

pub fn verify_summary_strip_status_badge(
    cap: &OperationInspectorVisualsCapture,
) -> Result<(), StepError> {
    let badge_rect = require_step!(
        cap.status_badge_rect,
        "summary strip status badge rect not captured"
    );
    let tabs = require_step!(cap.tab_bar_rect, "tab bar rect not captured");
    ensure_step!(
        matches!(
            cap.status_badge_text.as_str(),
            "Clean" | "Dirty" | "Needs Re-Pick" | "Error" | "WARN" | "CRITICAL" | "Suppressed"
        ),
        "unexpected status badge label in summary strip: {:?}",
        cap.status_badge_text
    );
    ensure_step!(
        badge_rect.width() > 10.0 && badge_rect.max.y <= tabs.min.y + 2.0,
        "status badge rect {badge_rect:?} must sit above tab bar {tabs:?}"
    );
    Ok(())
}

pub fn verify_summary_strip_tool_chip_and_telemetry(
    cap: &OperationInspectorVisualsCapture,
) -> Result<(), StepError> {
    let tool_rect = require_step!(cap.tool_chip_rect, "assigned tool chip rect not captured");
    let tel_rect = require_step!(cap.telemetry_line_rect, "cut telemetry rect not captured");
    let tabs = require_step!(cap.tab_bar_rect, "tab bar rect not captured");
    ensure_step!(
        (cap.tool_chip_text.starts_with('T') && cap.tool_chip_text.contains("mm"))
            || cap.tool_chip_text == "No Tool",
        "unexpected assigned tool chip text: {:?}",
        cap.tool_chip_text
    );
    ensure_step!(
        cap.telemetry_line_text.contains("RPM")
            && (cap.telemetry_line_text.contains("mm/min")
                || cap.telemetry_line_text.contains("ipm"))
            && (cap.telemetry_line_text.contains("Z ") || cap.telemetry_line_text.contains("R ")),
        "cut telemetry must display RPM, feedrate, and Z/R range; got {:?}",
        cap.telemetry_line_text
    );
    ensure_step!(
        tool_rect.width() > 16.0
            && tel_rect.width() > 40.0
            && tool_rect.max.y <= tabs.min.y + 2.0
            && tel_rect.max.y <= tabs.min.y + 2.0,
        "tool chip ({tool_rect:?}) and telemetry ({tel_rect:?}) must appear above tab bar ({tabs:?})"
    );
    Ok(())
}

pub fn verify_active_tab_switched_to_tool(
    cap: &OperationInspectorVisualsCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.tool_chip_clicked,
        "assigned tool chip click was not performed"
    );
    ensure_step!(
        cap.tab_before_click == Some(OperationTab::Passes),
        "expected starting tab to be Passes, got {:?}",
        cap.tab_before_click
    );
    ensure_step!(
        cap.tab_after_click == Some(OperationTab::Tool),
        "expected active tab to switch to Tool after clicking tool chip, got {:?}",
        cap.tab_after_click
    );
    Ok(())
}

pub fn verify_diagram_dimensions_and_drift(
    cap: &OperationInspectorVisualsCapture,
    diagram_kind: OpInspectorDiagramKind,
) -> Result<(), StepError> {
    ensure_step!(
        cap.inspected_diagram == Some(diagram_kind),
        "expected inspected diagram {diagram_kind:?}, got {:?}",
        cap.inspected_diagram
    );
    ensure_step!(
        cap.diagram_title_seen,
        "procedural diagram {diagram_kind:?} title was not rendered"
    );
    ensure_step!(
        cap.frames_measured >= STABILITY_FRAMES,
        "expected at least {STABILITY_FRAMES} frames measured, got {}",
        cap.frames_measured
    );
    ensure_step!(
        cap.diagram_width_px >= 100.0 && cap.diagram_height_px >= 60.0,
        "procedural diagram {diagram_kind:?} dimensions too small: {}x{} px",
        cap.diagram_width_px,
        cap.diagram_height_px
    );
    ensure_step!(
        cap.diagram_height_drift_px <= 1.0,
        "procedural diagram {diagram_kind:?} height drifted {:.2} px (> 1.0 px) across {} frames",
        cap.diagram_height_drift_px,
        cap.frames_measured
    );
    Ok(())
}

pub fn verify_diagram_zero_missing_glyphs(
    cap: &OperationInspectorVisualsCapture,
    diagram_kind: OpInspectorDiagramKind,
) -> Result<(), StepError> {
    ensure_step!(
        cap.inspected_diagram == Some(diagram_kind),
        "expected inspected diagram {diagram_kind:?}, got {:?}",
        cap.inspected_diagram
    );
    ensure_step!(
        cap.frames_measured >= STABILITY_FRAMES,
        "expected at least {STABILITY_FRAMES} frames checked for glyphs, got {}",
        cap.frames_measured
    );
    ensure_step!(
        cap.missing_glyph_count == 0,
        "procedural diagram {diagram_kind:?} rendered {} missing/exotic glyphs",
        cap.missing_glyph_count
    );
    Ok(())
}

pub fn verify_strategy_card_above_depth_passes(
    cap: &OperationInspectorVisualsCapture,
) -> Result<(), StepError> {
    let strat = require_step!(
        cap.strategy_card_rect,
        "strategy-specific primary card heading not rendered on Passes tab"
    );
    let depth = require_step!(
        cap.depth_passes_card_rect,
        "Depth Passes & Stock to Leave card heading not rendered on Passes tab"
    );
    ensure_step!(
        strat.min.y < depth.min.y,
        "expected strategy primary card (y={:.1}) above Depth Passes & Stock to Leave (y={:.1})",
        strat.min.y,
        depth.min.y
    );
    Ok(())
}

pub fn verify_section_starts_collapsed(
    cap: &OperationInspectorVisualsCapture,
    section_kind: OpInspectorSectionKind,
) -> Result<(), StepError> {
    ensure_step!(
        cap.inspected_section == Some(section_kind),
        "expected inspected section {section_kind:?}, got {:?}",
        cap.inspected_section
    );
    ensure_step!(
        cap.section_header_visible,
        "disclosure header for {section_kind:?} was not visible"
    );
    ensure_step!(
        !cap.section_body_visible_initially,
        "unconfigured {section_kind:?} disclosure card must start collapsed, but body controls were visible"
    );
    Ok(())
}

pub fn verify_section_expanded_with_visible_controls(
    cap: &OperationInspectorVisualsCapture,
    section_kind: OpInspectorSectionKind,
) -> Result<(), StepError> {
    ensure_step!(
        cap.inspected_section == Some(section_kind),
        "expected inspected section {section_kind:?}, got {:?}",
        cap.inspected_section
    );
    ensure_step!(
        cap.section_header_visible && cap.section_header_clicked,
        "disclosure header for {section_kind:?} was not clicked"
    );
    ensure_step!(
        !cap.section_body_visible_initially,
        "{section_kind:?} card must start collapsed prior to expansion"
    );
    ensure_step!(
        cap.section_body_visible_after_expand,
        "expanding {section_kind:?} disclosure card must reveal its inner controls"
    );
    Ok(())
}

pub fn verify_inspector_10_frame_drift(
    cap: &OperationInspectorVisualsCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.frames_measured >= STABILITY_FRAMES,
        "expected at least {STABILITY_FRAMES} frames measured for drift, got {}",
        cap.frames_measured
    );
    ensure_step!(
        cap.inspector_max_drift_px <= 1.0,
        "Operation Inspector drifted {:.2} px (> 1.0 px) across {} frames",
        cap.inspector_max_drift_px,
        cap.frames_measured
    );
    Ok(())
}

pub fn verify_section_starts_expanded(
    cap: &OperationInspectorVisualsCapture,
    section_kind: OpInspectorSectionKind,
) -> Result<(), StepError> {
    ensure_step!(
        cap.inspected_section == Some(section_kind),
        "expected inspected section {section_kind:?}, got {:?}",
        cap.inspected_section
    );
    ensure_step!(
        cap.section_header_visible,
        "disclosure header for {section_kind:?} was not visible"
    );
    ensure_step!(
        cap.section_body_visible_initially,
        "configured {section_kind:?} disclosure card must auto-expand on open"
    );
    Ok(())
}

// Keep `Pos2` imported for potential future geometry helpers only if needed; avoid unused import.
const _: fn(f32, f32) -> Pos2 = Pos2::new;
