//! BDD step bindings and pure read-only verifiers for
//! `behavior/gui/machine_tab_save_as_and_diagram_clarity.feature` (`p64-m6`).
//!
//! Drives real headless `egui` Operation Inspector, Setup Inspector, top MenuBar submenus,
//! single-document `[M]` / `[P]` tabs, first-time `Save -> Save As`, and the bounded
//! Apply-to-Setups confirmation modal via [`ChipCutterApp`].

use std::{path::PathBuf, sync::Arc};

use chip_cad::CadDocument;
use chip_cam::{
    BoxAnchor27, ChamferSourceMode, Operation, OperationKind, OperationStatus, Setup, StockConfig,
    StrategyParams, WcsOriginMode, WorkOffsetSlot,
};
use chip_gui::{
    WorkspacePane,
    app::{ChipCutterApp, TabKind},
    panels::{
        InspectorFocus, OperationTab, SetupTab,
        machine_manager::apply_to_setups_modal::FORKED_MACHINE_APPLY_WINDOW_ID,
    },
    theme::{AppTheme, ThemeTokens, apply_theme},
};
use chip_machines::{builtin_generic_machine, clone_machine_definition, export_machine_to_path};
use chip_math::{DisplayUnit, ParamLength};
use chip_post::{builtin_post_profiles, clone_post_profile, export_post_profile_to_path};
use chip_project::{
    ProjectDocument, TempExtractGuard, ToolpathCache, create_private_temp_extract_dir,
};
use chip_tools::{CutterGeometry, Tool, ToolId, default_starter_tool_library};
use egui::{Color32, Event, Pos2, Rect, Vec2};

use crate::{
    builders::gui_harness::{
        assert_modal_stability_and_ascii_glyphs, assert_no_exotic_glyphs,
        assert_workspace_tab_stability_and_ascii_glyphs, click_primary, collect_texts,
        find_text_rect, find_text_rect_containing, pump_ui_frame,
    },
    registry::{StepError, StepRegistry},
    steps::{
        gui::machine_post_editor_tabs::MachinePostTabsCapture,
        params::{
            ForkedMachineApplyChoiceParam, ProfileDocTabKind, ProfileMenuTargetParam,
            WorkspaceThemeKind,
        },
    },
    world::BddWorld,
};

const INSPECTOR_SCREEN: Vec2 = egui::vec2(440.0, 2400.0);
const WORKSPACE_SCREEN: Vec2 = egui::vec2(1280.0, 1400.0);
const STABILITY_FRAMES: usize = 10;
const TITLE_CUT_ENGAGEMENT: &str = "Cut Engagement & Stepdown";

/// Consolidated read-only capture for all `machine_tab_save_as_and_diagram_clarity.feature` scenarios.
#[derive(Debug, Clone, Default)]
pub struct MachineTabAndDiagramClarityCapture {
    pub frame_time: f64,
    // Cut Engagement diagram inspection
    pub diagram_texts: Vec<String>,
    pub diagram_height_px: f32,
    pub diagram_height_drift_px: f32,
    pub diagram_frames_measured: usize,
    pub diagram_missing_glyph_count: usize,
    pub measured_bevel_angle_deg: Option<f64>,
    pub measured_cutter_flank_angle_deg: Option<f64>,
    pub cutter_flank_flush_err_px: f32,
    pub finish_band_rendered: bool,
    pub finish_band_below_roughing: bool,
    // Submenu & single-document tab inspection
    pub custom_machine_disk_path: Option<PathBuf>,
    pub custom_post_disk_path: Option<PathBuf>,
    pub active_kind: Option<TabKind>,
    pub active_profile_id: String,
    pub active_file_path: Option<PathBuf>,
    pub expected_setup_machine_id: String,
    pub sidebar_absent: bool,
    pub tab_stability_drift_px: f32,
    pub tab_stability_frames: usize,
    // Setup Inspector Target CNC Machine row
    pub setup_has_edit_btn: bool,
    pub setup_has_link_machine_btn: bool,
    pub setup_has_manage_machines_btn: bool,
    // First-time Save -> Save As
    pub active_project_dir: Option<PathBuf>,
    pub save_as_opened: bool,
    pub save_as_default_dir: Option<PathBuf>,
    pub saved_file_path: Option<PathBuf>,
    pub saved_file_exists_on_disk: bool,
    pub header_displays_saved_path: bool,
    pub tab_has_unsaved_indicator: bool,
    pub tab_is_dirty: bool,
    // Forked built-in machine Apply-to-Setups confirmation dialog
    pub forked_original_builtin_id: String,
    pub forked_saved_machine_id: String,
    pub affected_setup_names: Vec<String>,
    pub apply_modal_opened: bool,
    pub apply_modal_listed_setups: Vec<String>,
    pub apply_modal_drift_px: f32,
    pub apply_modal_frames: usize,
    pub apply_modal_closed_after: bool,
    pub project_machine_id_after: String,
    pub project_machine_file_after: Option<String>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    // ── Given ─────────────────────────────────────────────────────────────────────────────────
    reg.given_template(
        "the workspace contains a Chamfer operation configured with bevel angle {angle:VarNum} degrees and a matching chamfer mill",
        given_chamfer_op_with_bevel_angle,
    );
    reg.given_template(
        "the workspace contains a Facing operation with a finish stepdown of {finish_step:VarNum} mm",
        given_facing_op_with_finish_stepdown,
    );
    reg.given(
        "saved custom machine and post-processor files exist on disk",
        given_saved_custom_profile_files_on_disk,
    );
    reg.given(
        "the Setup Inspector is displaying the active setup target machine",
        given_setup_inspector_displaying_target_machine,
    );
    reg.given_param(
        "an unsaved forked {kind:ProfileDocTabKind} document tab displaying the Unsaved path badge is active",
        given_unsaved_forked_profile_tab_with_project_dir,
    );
    reg.given(
        "an open desktop workspace with two setups assigned to the same built-in machine",
        given_workspace_with_two_setups_on_builtin_machine,
    );
    reg.given(
        "an unsaved forked copy of that built-in machine is open in a machine definition tab",
        given_unsaved_forked_copy_of_setup_builtin_machine,
    );

    // ── When ──────────────────────────────────────────────────────────────────────────────────
    reg.when(
        "I inspect the cut engagement diagram on the Passes tab",
        when_inspect_cut_engagement_diagram,
    );
    reg.when_param(
        "I inspect the cut engagement diagram on the Passes tab in {theme:WorkspaceThemeKind} theme",
        when_inspect_cut_engagement_diagram_in_theme,
    );
    reg.when_param(
        "I select {target:ProfileMenuTargetParam} from the profile manager submenu",
        when_select_profile_menu_target,
    );
    reg.when(
        "I inspect the Target CNC Machine section in the Setup Inspector",
        when_inspect_setup_target_machine_section,
    );
    reg.when(
        "I click the Edit button on Target CNC Machine in the Setup Inspector",
        when_click_edit_on_setup_target_machine,
    );
    reg.when_param(
        "I invoke Save on the active unsaved {kind:ProfileDocTabKind} document tab and confirm the Save As file path",
        when_invoke_save_on_unsaved_profile_tab,
    );
    reg.when_param(
        "I save the forked machine tab to a custom file and choose {choice:ForkedMachineApplyChoiceParam} in the Apply-to-Setups dialog",
        when_save_forked_machine_and_resolve_apply_modal,
    );

    // ── Then ──────────────────────────────────────────────────────────────────────────────────
    reg.then_template(
        "the cut engagement diagram draws the chamfer bevel at {angle:VarNum} degrees within 0.5 degrees",
        |w, args| {
            let angle = args.var_num("angle")?;
            verify_chamfer_bevel_angle(&w.gui_state.diagram_and_machine_tabs, angle)
        },
    );
    reg.then(
        "the tapered cutter flank sits flush along the chamfer bevel slope",
        |w| verify_tapered_cutter_flank_flush(&w.gui_state.diagram_and_machine_tabs),
    );
    reg.then(
        "the cut engagement diagram stays within 1 px drift across 10 frames",
        |w| verify_cut_engagement_diagram_stability(&w.gui_state.diagram_and_machine_tabs),
    );
    reg.then(
        "the cut engagement diagram displays plain-English Stepdown and Stepover labels",
        |w| verify_plain_english_stepdown_stepover_labels(&w.gui_state.diagram_and_machine_tabs),
    );
    reg.then(
        "the cut engagement diagram omits ap and ae shorthand text",
        |w| verify_omits_ap_ae_shorthand(&w.gui_state.diagram_and_machine_tabs),
    );
    reg.then(
        "the cut engagement diagram renders zero missing glyphs",
        |w| verify_diagram_zero_missing_glyphs(&w.gui_state.diagram_and_machine_tabs),
    );
    reg.then(
        "the cut engagement diagram renders a distinct finish-pass band at the bottom of the stepdown stack",
        |w| verify_finish_pass_band_rendered(&w.gui_state.diagram_and_machine_tabs),
    );
    reg.then_template(
        "the cut engagement diagram readout includes the {finish_step:VarNum} mm finish stepdown",
        |w, args| {
            let finish_step = args.var_num("finish_step")?;
            verify_finish_stepdown_readout(&w.gui_state.diagram_and_machine_tabs, finish_step)
        },
    );
    reg.then_param(
        "the active workspace tab displays the requested {target:ProfileMenuTargetParam} profile document",
        |w, target| {
            verify_active_tab_matches_menu_target(&w.gui_state.diagram_and_machine_tabs, target)
        },
    );
    reg.then(
        "the active profile document tab omits the left preset library sidebar",
        |w| verify_profile_tab_omits_sidebar(&w.gui_state.diagram_and_machine_tabs),
    );
    reg.then(
        "the active profile document tab stays within 1 px drift across 10 frames",
        |w| verify_profile_tab_stability(&w.gui_state.diagram_and_machine_tabs),
    );
    reg.then(
        "the Setup Inspector Target CNC Machine row displays the Edit button",
        |w| verify_setup_has_edit_button(&w.gui_state.diagram_and_machine_tabs),
    );
    reg.then(
        "the Setup Inspector Target CNC Machine row displays the Link .machine.toml File button",
        |w| verify_setup_has_link_machine_button(&w.gui_state.diagram_and_machine_tabs),
    );
    reg.then(
        "the Setup Inspector omits the Manage Machines button",
        |w| verify_setup_omits_manage_machines_button(&w.gui_state.diagram_and_machine_tabs),
    );
    reg.then(
        "the active workspace tab displays the selected setup machine definition",
        |w| verify_active_tab_matches_setup_machine(&w.gui_state.diagram_and_machine_tabs),
    );
    reg.then(
        "the active machine definition tab omits the left preset library sidebar",
        |w| verify_profile_tab_omits_sidebar(&w.gui_state.diagram_and_machine_tabs),
    );
    reg.then_param(
        "the active {kind:ProfileDocTabKind} tab header displays the Unsaved path indicator",
        |w, kind| verify_unsaved_path_indicator_shown(&w.gui_state.machine_post_tabs, kind),
    );
    reg.then_param(
        "the active {kind:ProfileDocTabKind} document tab is marked dirty",
        |w, kind| verify_profile_tab_marked_dirty(&w.gui_state.machine_post_tabs, kind),
    );
    reg.then(
        "the Save As dialog opens defaulting to the active project directory",
        |w| verify_save_as_defaulted_to_project_dir(&w.gui_state.diagram_and_machine_tabs),
    );
    reg.then_param(
        "the saved {kind:ProfileDocTabKind} file exists on disk at the chosen path",
        |w, kind| verify_saved_profile_exists_on_disk(&w.gui_state.diagram_and_machine_tabs, kind),
    );
    reg.then_param(
        "the active {kind:ProfileDocTabKind} tab header displays the saved file path",
        |w, kind| verify_header_displays_saved_path(&w.gui_state.diagram_and_machine_tabs, kind),
    );
    reg.then_param(
        "the active {kind:ProfileDocTabKind} document tab has no unsaved indicator",
        |w, kind| {
            verify_no_unsaved_indicator_after_save(&w.gui_state.diagram_and_machine_tabs, kind)
        },
    );
    reg.then(
        "the Apply-to-Setups confirmation dialog lists every affected setup by name within 1 px drift",
        |w| verify_apply_modal_lists_setups_within_drift(&w.gui_state.diagram_and_machine_tabs),
    );
    reg.then_param(
        "the affected setups machine assignment matches {choice:ForkedMachineApplyChoiceParam}",
        |w, choice| {
            verify_affected_setups_machine_assignment(&w.gui_state.diagram_and_machine_tabs, choice)
        },
    );
}

// ── Geometry & Shape Extraction Helpers ──────────────────────────────────────────────────────────

fn require_ctx(world: &BddWorld) -> Result<egui::Context, StepError> {
    world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("gui_state.app_ctx".to_string()))
}

fn next_ft(world: &mut BddWorld) -> f64 {
    let ft = world.gui_state.diagram_and_machine_tabs.frame_time.max(1.0) + 0.05;
    world.gui_state.diagram_and_machine_tabs.frame_time = ft;
    ft
}

fn collect_painted_rects(shapes: &[egui::epaint::ClippedShape]) -> Vec<(Rect, Color32)> {
    fn visit(shape: &egui::Shape, out: &mut Vec<(Rect, Color32)>) {
        match shape {
            egui::Shape::Rect(r) => out.push((r.rect, r.fill)),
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

fn collect_painted_segments(shapes: &[egui::epaint::ClippedShape]) -> Vec<(Pos2, Pos2, Color32)> {
    fn visit(shape: &egui::Shape, out: &mut Vec<(Pos2, Pos2, Color32)>) {
        match shape {
            egui::Shape::LineSegment { points, stroke } => {
                out.push((points[0], points[1], stroke.color));
            }
            egui::Shape::Path(p) => {
                if let egui::epaint::ColorMode::Solid(col) = p.stroke.color {
                    for win in p.points.windows(2) {
                        out.push((win[0], win[1], col));
                    }
                }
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

fn find_enclosing_diagram_rect(
    shapes: &[egui::epaint::ClippedShape],
    title_rect: Rect,
) -> Option<Rect> {
    let probe = title_rect.center();
    collect_painted_rects(shapes)
        .into_iter()
        .map(|(r, _)| r)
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

fn has_sidebar_texts(texts: &[String]) -> bool {
    texts.iter().any(|t| {
        t == "Hide Library"
            || t == "Show Library"
            || t.starts_with("Machine Library (")
            || t.starts_with("Post Library (")
    })
}

fn pump_workspace(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    events: Vec<Event>,
) -> Result<(Vec<egui::epaint::ClippedShape>, Vec<String>), StepError> {
    *ft += 0.05;
    let shapes = pump_ui_frame(ctx, WORKSPACE_SCREEN, *ft, events, |ui| {
        app.render_headless_workspace_frame(ui);
    });
    let texts = assert_no_exotic_glyphs(&shapes, "p64_m6_workspace")?;
    Ok((shapes, texts))
}

fn click_workspace_label(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    label: &str,
) -> Result<Vec<String>, StepError> {
    let (shapes, texts_before) = pump_workspace(app, ctx, ft, Vec::new())?;
    let rect = find_text_rect(&shapes, label)
        .or_else(|| find_text_rect_containing(&shapes, label))
        .ok_or_else(|| {
            let sample: Vec<&str> = texts_before
                .iter()
                .filter(|t| {
                    t.contains("Post")
                        || t.contains("Machine")
                        || t.contains("Load")
                        || t.contains("Current")
                        || t.contains("LinuxCNC")
                })
                .map(String::as_str)
                .take(20)
                .collect();
            StepError::Assertion(format!(
                "workspace frame missing clickable control '{label}' (related rendered texts: {sample:?})"
            ))
        })?;
    let (_, texts) = pump_workspace(app, ctx, ft, click_primary(rect.center()))?;
    let (_, settled) = pump_workspace(app, ctx, ft, Vec::new())?;
    Ok(if settled.is_empty() { texts } else { settled })
}

fn build_box_setup(id: &str, name: &str) -> Setup {
    let mut setup = Setup::new(id, name, WorkOffsetSlot::G54);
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
    setup
}

fn starter_flat_tool() -> Tool {
    let lib = default_starter_tool_library();
    lib.tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .cloned()
        .unwrap_or_else(|| lib.tools[0].clone())
}

// ── Given Steps ──────────────────────────────────────────────────────────────────────────────────

fn given_chamfer_op_with_bevel_angle(
    world: &mut BddWorld,
    args: &crate::template::StepArgs,
) -> Result<(), StepError> {
    world.require_gui("given_chamfer_op_with_bevel_angle")?;
    let angle = args.var_num("angle")?;
    let app = require_state!(world.gui_state.app.as_mut(), "app");

    let mut chamfer_tool = starter_flat_tool();
    chamfer_tool.id = ToolId("chamfer_p64m6".to_string());
    chamfer_tool.name = format!("Chamfer Mill {:.1} deg", 2.0 * angle);
    chamfer_tool.geometry = CutterGeometry::ChamferMill {
        diameter_mm: 10.0,
        tip_diameter_mm: 0.5,
        included_angle_deg: 2.0 * angle,
        flute_length_mm: 12.0,
        overall_length_mm: 50.0,
        shank_diameter_mm: 10.0,
        flutes: 2,
    };

    let mut project = ProjectDocument::new("p64_m6_chamfer_diagram");
    project.display_units = DisplayUnit::Millimeter;
    project.tools = vec![chamfer_tool.clone()];
    let mut setup = build_box_setup("setup_chamfer", "Setup 1");
    let mut op = Operation::new("op_chamfer", "Edge Chamfer", OperationKind::ChamferTrace);
    op.tool_id = Some(chamfer_tool.id);
    op.runtime_status = OperationStatus::Clean;
    if let StrategyParams::ChamferTrace(p) = op.strategy_mut() {
        p.chamfer_source = ChamferSourceMode::SharpEdge {
            width: ParamLength::from_mm(1.0),
        };
    }
    setup.operations.push(op);
    project.setups = vec![setup];

    app.install_headless_scene(
        project,
        Arc::new(CadDocument::empty()),
        1,
        ToolpathCache::new(4),
        0,
    );
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 0,
    });
    app.set_operation_tab(OperationTab::Passes);
    world.gui_state.diagram_and_machine_tabs = MachineTabAndDiagramClarityCapture {
        frame_time: 1.0,
        ..Default::default()
    };
    Ok(())
}

fn given_facing_op_with_finish_stepdown(
    world: &mut BddWorld,
    args: &crate::template::StepArgs,
) -> Result<(), StepError> {
    world.require_gui("given_facing_op_with_finish_stepdown")?;
    let finish_step = args.var_num("finish_step")?;
    let app = require_state!(world.gui_state.app.as_mut(), "app");

    let tool = starter_flat_tool();
    let mut project = ProjectDocument::new("p64_m6_facing_finish");
    project.display_units = DisplayUnit::Millimeter;
    project.tools = vec![tool.clone()];
    let mut setup = build_box_setup("setup_facing", "Setup 1");
    let mut op = Operation::new("op_facing", "Top Facing", OperationKind::Facing);
    op.tool_id = Some(tool.id);
    op.runtime_status = OperationStatus::Clean;
    if let StrategyParams::Facing(p) = op.strategy_mut() {
        p.finishing_stepdown = Some(ParamLength::from_mm(finish_step));
    }
    setup.operations.push(op);
    project.setups = vec![setup];

    app.install_headless_scene(
        project,
        Arc::new(CadDocument::empty()),
        1,
        ToolpathCache::new(4),
        0,
    );
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 0,
    });
    app.set_operation_tab(OperationTab::Passes);
    world.gui_state.diagram_and_machine_tabs = MachineTabAndDiagramClarityCapture {
        frame_time: 1.0,
        ..Default::default()
    };
    Ok(())
}

fn given_saved_custom_profile_files_on_disk(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_saved_custom_profile_files_on_disk")?;
    let tmp_dir = create_private_temp_extract_dir("p64_m6_submenu_files")
        .map_err(|e| StepError::Execution(format!("temp dir: {e}")))?;
    world
        .project_state
        .temp_guards
        .push(TempExtractGuard::new(tmp_dir.clone()));

    let m_path = tmp_dir.join("shop_submenu.machine.toml");
    let custom_m = clone_machine_definition(
        &builtin_generic_machine(),
        "shop_submenu_mill",
        "Shop Submenu Mill",
    )
    .map_err(|e| StepError::Execution(format!("clone machine: {e}")))?;
    export_machine_to_path(&custom_m, &m_path)
        .map_err(|e| StepError::Execution(format!("export machine: {e}")))?;

    let p_path = tmp_dir.join("shop_submenu.post.toml");
    let grbl = builtin_post_profiles()
        .into_iter()
        .find(|p| p.id == "grbl")
        .ok_or_else(|| StepError::Execution("missing builtin grbl post".to_string()))?;
    let custom_p = clone_post_profile(&grbl, "shop_submenu_post", "Shop Submenu Post")
        .map_err(|e| StepError::Execution(format!("clone post: {e}")))?;
    export_post_profile_to_path(&custom_p, &p_path)
        .map_err(|e| StepError::Execution(format!("export post: {e}")))?;

    world
        .gui_state
        .diagram_and_machine_tabs
        .custom_machine_disk_path = Some(m_path);
    world
        .gui_state
        .diagram_and_machine_tabs
        .custom_post_disk_path = Some(p_path);
    Ok(())
}

fn given_setup_inspector_displaying_target_machine(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_setup_inspector_displaying_target_machine")?;
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Wcs);
    let expected_mid = app.project().effective_machine_id().to_string();
    world
        .gui_state
        .diagram_and_machine_tabs
        .expected_setup_machine_id = expected_mid;
    Ok(())
}

fn given_unsaved_forked_profile_tab_with_project_dir(
    world: &mut BddWorld,
    kind: ProfileDocTabKind,
) -> Result<(), StepError> {
    world.require_gui("given_unsaved_forked_profile_tab_with_project_dir")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);

    let proj_dir = create_private_temp_extract_dir("p64_m6_save_as_proj")
        .map_err(|e| StepError::Execution(format!("temp dir: {e}")))?;
    world
        .project_state
        .temp_guards
        .push(TempExtractGuard::new(proj_dir.clone()));

    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.save_project_headless(&proj_dir.join("active_job.chip.toml"))
        .map_err(|e| StepError::Execution(format!("save project: {e}")))?;

    match kind {
        ProfileDocTabKind::MachineDefinition => {
            let _ = app.open_machine_editor_tab(Some("carvera-air"));
            let texts = click_workspace_label(app, &ctx, &mut ft, "Machine has fixed toolsetter")?;
            ensure_step!(
                texts.iter().any(|t| t == "Path: Unsaved"),
                "expected unsaved forked machine tab to display 'Path: Unsaved' badge"
            );
        }
        ProfileDocTabKind::PostProcessor => {
            let _ = app.open_post_editor_tab(Some("grbl"));
            let texts = click_workspace_label(app, &ctx, &mut ft, "Suppress trailing zeros")?;
            ensure_step!(
                texts.iter().any(|t| t == "Path: Unsaved"),
                "expected unsaved forked post tab to display 'Path: Unsaved' badge"
            );
        }
    }

    let cap = &mut world.gui_state.diagram_and_machine_tabs;
    cap.frame_time = ft;
    cap.active_project_dir = Some(proj_dir);
    Ok(())
}

fn given_workspace_with_two_setups_on_builtin_machine(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("given_workspace_with_two_setups_on_builtin_machine")?;
    let theme = if world.rng.usize_range("p64m6_apply_theme_light", 0, 1) == 1 {
        AppTheme::Light
    } else {
        AppTheme::Dark
    };
    let (ctx, mut app) = world.open_desktop_session(Some(theme))?;

    let proj_dir = create_private_temp_extract_dir("p64_m6_apply_setups")
        .map_err(|e| StepError::Execution(format!("temp dir: {e}")))?;
    world
        .project_state
        .temp_guards
        .push(TempExtractGuard::new(proj_dir.clone()));

    let mut project = ProjectDocument::new("Two Setup Bracket");
    project.display_units = DisplayUnit::Millimeter;
    project.machine_id = Some("carvera-air".to_string());
    project.machine_file = None;
    project.setups = vec![
        build_box_setup("setup_top", "Setup 1 - Top"),
        build_box_setup("setup_flip", "Setup 2 - Flip"),
    ];
    app.install_headless_scene(
        project,
        Arc::new(CadDocument::empty()),
        1,
        ToolpathCache::new(4),
        0,
    );
    app.save_project_headless(&proj_dir.join("two_setup_bracket.chip.toml"))
        .map_err(|e| StepError::Execution(format!("save project: {e}")))?;

    world.gui_state.app_ctx = Some(ctx);
    world.gui_state.app = Some(app);
    world.gui_state.diagram_and_machine_tabs = MachineTabAndDiagramClarityCapture {
        frame_time: 1.0,
        active_project_dir: Some(proj_dir),
        forked_original_builtin_id: "carvera-air".to_string(),
        affected_setup_names: vec!["Setup 1 - Top".to_string(), "Setup 2 - Flip".to_string()],
        ..Default::default()
    };
    Ok(())
}

fn given_unsaved_forked_copy_of_setup_builtin_machine(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("given_unsaved_forked_copy_of_setup_builtin_machine")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let orig_id = world
        .gui_state
        .diagram_and_machine_tabs
        .forked_original_builtin_id
        .clone();
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    let _ = app.open_machine_editor_tab(Some(&orig_id));
    let _ = click_workspace_label(app, &ctx, &mut ft, "Machine has fixed toolsetter")?;
    let mt = require_state!(app.active_machine_tab(), "active machine tab");
    ensure_step!(
        mt.forked_from_builtin_id.as_deref() == Some(orig_id.as_str()),
        "expected active machine tab to record forked_from_builtin_id={orig_id:?}, got {:?}",
        mt.forked_from_builtin_id
    );
    world.gui_state.diagram_and_machine_tabs.frame_time = ft;
    Ok(())
}

// ── When Steps ───────────────────────────────────────────────────────────────────────────────────

fn inspect_cut_engagement_diagram_core(
    world: &mut BddWorld,
    theme_override: Option<WorkspaceThemeKind>,
) -> Result<(), StepError> {
    world.require_gui("inspect_cut_engagement_diagram_core")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");

    if let Some(theme) = theme_override {
        let app_theme = match theme {
            WorkspaceThemeKind::Light => AppTheme::Light,
            WorkspaceThemeKind::Dark => AppTheme::Dark,
        };
        app.set_theme(&ctx, app_theme);
        apply_theme(&ctx, app_theme);
    }
    let tok = ThemeTokens::from_ctx(&ctx);

    let mut heights = Vec::with_capacity(STABILITY_FRAMES);
    let mut last_shapes = Vec::new();
    let mut last_rect = Rect::NOTHING;
    let mut max_missing = 0usize;

    for _ in 0..STABILITY_FRAMES {
        ft += 0.05;
        let shapes = pump_ui_frame(&ctx, INSPECTOR_SCREEN, ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::Inspector);
        });
        max_missing = max_missing.max(count_missing_glyphs(&shapes));
        let title_rect = find_text_rect(&shapes, TITLE_CUT_ENGAGEMENT).ok_or_else(|| {
            StepError::Assertion(format!(
                "missing '{TITLE_CUT_ENGAGEMENT}' diagram on Passes tab"
            ))
        })?;
        let diag_rect = find_enclosing_diagram_rect(&shapes, title_rect).ok_or_else(|| {
            StepError::Assertion(format!(
                "missing painted canvas rect enclosing '{TITLE_CUT_ENGAGEMENT}'"
            ))
        })?;
        heights.push(diag_rect.height());
        last_rect = diag_rect;
        last_shapes = shapes;
    }

    let base_h = heights[1];
    let drift = heights
        .iter()
        .skip(2)
        .fold(0.0_f32, |acc, &h| acc.max((h - base_h).abs()));

    // Collect text readouts strictly inside the Cut Engagement diagram rectangle.
    let diagram_texts: Vec<String> = collect_text_rects(&last_shapes)
        .into_iter()
        .filter(|(_, r)| last_rect.contains(r.center()))
        .map(|(t, _)| t)
        .collect();

    // Extract chamfer bevel & tapered V-cutter flank geometry from painted egui shapes.
    let mid_x = last_rect.center().x;
    let segments = collect_painted_segments(&last_shapes);
    let bevel_seg = segments.iter().copied().find(|&(a, b, col)| {
        col == tok.warn_fg
            && last_rect.contains(a)
            && last_rect.contains(b)
            && a.x >= mid_x
            && b.x >= mid_x
            && (b.x - a.x).abs() > 2.0
            && (b.y - a.y).abs() > 2.0
    });
    let measured_bevel_angle_deg = bevel_seg.map(|(a, b, _)| {
        let dx = (b.x - a.x).abs() as f64;
        let dy = (b.y - a.y).abs() as f64;
        dx.atan2(dy).to_degrees()
    });

    // Left tapered cutter flank slopes down-right (top-left -> tip at bottom-right).
    let cutter_left_flank = segments.iter().copied().find(|&(a, b, col)| {
        if col != tok.accent
            || !last_rect.contains(a)
            || !last_rect.contains(b)
            || a.x < mid_x
            || b.x < mid_x
        {
            return false;
        }
        let (top, bot) = if a.y < b.y { (a, b) } else { (b, a) };
        bot.y - top.y > 4.0 && bot.x - top.x > 1.0
    });
    let (measured_cutter_flank_angle_deg, cutter_flank_flush_err_px) =
        match (bevel_seg, cutter_left_flank) {
            (Some((b0, b1, _)), Some((c0, c1, _))) => {
                let (top, bot) = if c0.y < c1.y { (c0, c1) } else { (c1, c0) };
                let dv = bot - top;
                let angle = ((dv.x as f64).abs().atan2((dv.y as f64).abs())).to_degrees();
                let dir = dv.normalized();
                let err0 = {
                    let rel = b0 - top;
                    (rel.x * dir.y - rel.y * dir.x).abs()
                };
                let err1 = {
                    let rel = b1 - top;
                    (rel.x * dir.y - rel.y * dir.x).abs()
                };
                (Some(angle), err0.max(err1))
            }
            _ => (None, f32::INFINITY),
        };

    // Extract finish-pass band (clean_bg fill + clean_fg bottom line below gcode_feed rough lines).
    let rough_max_y = segments
        .iter()
        .filter(|&&(a, b, col)| {
            col == tok.gcode_feed
                && last_rect.contains(a)
                && last_rect.contains(b)
                && a.x <= mid_x
                && b.x <= mid_x
                && (a.y - b.y).abs() < 0.5
        })
        .map(|&(a, _, _)| a.y)
        .fold(f32::NEG_INFINITY, f32::max);

    let finish_rect = collect_painted_rects(&last_shapes)
        .into_iter()
        .find(|&(r, fill)| {
            fill == tok.clean_bg
                && last_rect.contains(r.center())
                && r.center().x <= mid_x
                && r.height() >= 4.0
                && r.width() >= 10.0
        })
        .map(|(r, _)| r);

    let finish_line_ok = finish_rect.is_some_and(|fr| {
        segments.iter().any(|&(a, b, col)| {
            col == tok.clean_fg
                && last_rect.contains(a)
                && last_rect.contains(b)
                && (a.y - fr.bottom()).abs() <= 1.0
                && (b.y - fr.bottom()).abs() <= 1.0
        })
    });
    let finish_band_rendered = finish_rect.is_some() && finish_line_ok;
    let finish_band_below_roughing =
        finish_rect.is_some_and(|fr| rough_max_y.is_finite() && fr.top() >= rough_max_y - 1.0);

    let cap = &mut world.gui_state.diagram_and_machine_tabs;
    cap.frame_time = ft;
    cap.diagram_texts = diagram_texts;
    cap.diagram_height_px = base_h;
    cap.diagram_height_drift_px = drift;
    cap.diagram_frames_measured = heights.len();
    cap.diagram_missing_glyph_count = max_missing;
    cap.measured_bevel_angle_deg = measured_bevel_angle_deg;
    cap.measured_cutter_flank_angle_deg = measured_cutter_flank_angle_deg;
    cap.cutter_flank_flush_err_px = cutter_flank_flush_err_px;
    cap.finish_band_rendered = finish_band_rendered;
    cap.finish_band_below_roughing = finish_band_below_roughing;
    Ok(())
}

fn when_inspect_cut_engagement_diagram(world: &mut BddWorld) -> Result<(), StepError> {
    inspect_cut_engagement_diagram_core(world, None)
}

fn when_inspect_cut_engagement_diagram_in_theme(
    world: &mut BddWorld,
    theme: WorkspaceThemeKind,
) -> Result<(), StepError> {
    inspect_cut_engagement_diagram_core(world, Some(theme))
}

fn when_select_profile_menu_target(
    world: &mut BddWorld,
    target: ProfileMenuTargetParam,
) -> Result<(), StepError> {
    world.require_gui("when_select_profile_menu_target")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let custom_m_path = world
        .gui_state
        .diagram_and_machine_tabs
        .custom_machine_disk_path
        .clone();
    let custom_p_path = world
        .gui_state
        .diagram_and_machine_tabs
        .custom_post_disk_path
        .clone();

    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.close_all_modals();

    match target {
        ProfileMenuTargetParam::CurrentMachine => {
            let _ = click_workspace_label(app, &ctx, &mut ft, "Setup")?;
            let _ = click_workspace_label(app, &ctx, &mut ft, "Machine Manager")?;
            let _ = click_workspace_label(app, &ctx, &mut ft, "Current Machine (")?;
        }
        ProfileMenuTargetParam::BuiltinMachine => {
            let _ = click_workspace_label(app, &ctx, &mut ft, "Setup")?;
            let _ = click_workspace_label(app, &ctx, &mut ft, "Machine Manager")?;
            let _ = click_workspace_label(app, &ctx, &mut ft, "Carvera")?;
        }
        ProfileMenuTargetParam::LoadMachineFile => {
            let path = custom_m_path
                .ok_or_else(|| StepError::MissingState("custom_machine_disk_path".to_string()))?;
            app.queue_headless_file_dialog_response(Some(path));
            let _ = click_workspace_label(app, &ctx, &mut ft, "Setup")?;
            let _ = click_workspace_label(app, &ctx, &mut ft, "Machine Manager")?;
            let _ =
                click_workspace_label(app, &ctx, &mut ft, "Load Machine File (.machine.toml)...")?;
        }
        ProfileMenuTargetParam::CurrentPost => {
            let _ = click_workspace_label(app, &ctx, &mut ft, "Post")?;
            let _ = click_workspace_label(app, &ctx, &mut ft, "Post-Processor")?;
            let _ = click_workspace_label(app, &ctx, &mut ft, "Current Post (")?;
        }
        ProfileMenuTargetParam::BuiltinPost => {
            let _ = click_workspace_label(app, &ctx, &mut ft, "Post")?;
            let _ = click_workspace_label(app, &ctx, &mut ft, "Post-Processor")?;
            let _ = click_workspace_label(app, &ctx, &mut ft, "LinuxCNC (RS274NGC) [Built-In]")?;
        }
        ProfileMenuTargetParam::LoadPostFile => {
            let path = custom_p_path
                .ok_or_else(|| StepError::MissingState("custom_post_disk_path".to_string()))?;
            app.queue_headless_file_dialog_response(Some(path));
            let _ = click_workspace_label(app, &ctx, &mut ft, "Post")?;
            let _ = click_workspace_label(app, &ctx, &mut ft, "Post-Processor")?;
            let _ = click_workspace_label(app, &ctx, &mut ft, "Load Post File (.post.toml)...")?;
        }
    }

    let stability = assert_workspace_tab_stability_and_ascii_glyphs(
        &ctx,
        "profile_submenu_tab",
        "central_panel",
        WORKSPACE_SCREEN,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_workspace_frame(ui),
    )?;
    let (_, texts) = pump_workspace(app, &ctx, &mut ft, Vec::new())?;

    let active_kind = app.active_tab_kind();
    let (active_profile_id, active_file_path) = match active_kind {
        Some(TabKind::MachineDefinition) => app.active_machine_tab().map_or_else(
            || (String::new(), None),
            |t| (t.machine.id.clone(), t.file_path.clone()),
        ),
        Some(TabKind::PostProfile) => app.active_post_tab().map_or_else(
            || (String::new(), None),
            |t| (t.profile.id.clone(), t.file_path.clone()),
        ),
        _ => (String::new(), None),
    };

    let cap = &mut world.gui_state.diagram_and_machine_tabs;
    cap.frame_time = ft;
    cap.active_kind = active_kind;
    cap.active_profile_id = active_profile_id;
    cap.active_file_path = active_file_path;
    cap.sidebar_absent = !has_sidebar_texts(&texts);
    cap.tab_stability_drift_px = stability.max_height_drift_px;
    cap.tab_stability_frames = stability.frame_count;
    Ok(())
}

fn when_inspect_setup_target_machine_section(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_inspect_setup_target_machine_section")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");

    ft += 0.05;
    let shapes = pump_ui_frame(&ctx, INSPECTOR_SCREEN, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::Inspector);
    });
    let texts = assert_no_exotic_glyphs(&shapes, "setup_inspector_target_machine")?;

    let cap = &mut world.gui_state.diagram_and_machine_tabs;
    cap.frame_time = ft;
    cap.setup_has_edit_btn = texts.iter().any(|t| t == "Edit");
    cap.setup_has_link_machine_btn = texts.iter().any(|t| t == "Link .machine.toml File...");
    cap.setup_has_manage_machines_btn = texts.iter().any(|t| t.contains("Manage Machines"));
    Ok(())
}

fn when_click_edit_on_setup_target_machine(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_click_edit_on_setup_target_machine")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");

    let (shapes, _) = pump_workspace(app, &ctx, &mut ft, Vec::new())?;
    let apply_rect = find_text_rect(&shapes, "Apply Defaults").ok_or_else(|| {
        StepError::Assertion("missing 'Apply Defaults' anchor in Setup Inspector".to_string())
    })?;
    let edit_rect = collect_text_rects(&shapes)
        .into_iter()
        .filter(|(t, r)| t == "Edit" && (r.center().y - apply_rect.center().y).abs() < 28.0)
        .map(|(_, r)| r)
        .next()
        .ok_or_else(|| {
            StepError::Assertion(
                "missing 'Edit' button beside 'Apply Defaults' in Setup Inspector".to_string(),
            )
        })?;
    let _ = pump_workspace(app, &ctx, &mut ft, click_primary(edit_rect.center()))?;
    let (_, texts) = pump_workspace(app, &ctx, &mut ft, Vec::new())?;

    let active_kind = app.active_tab_kind();
    let active_profile_id = app
        .active_machine_tab()
        .map(|t| t.machine.id.clone())
        .unwrap_or_default();

    let cap = &mut world.gui_state.diagram_and_machine_tabs;
    cap.frame_time = ft;
    cap.active_kind = active_kind;
    cap.active_profile_id = active_profile_id;
    cap.sidebar_absent = !has_sidebar_texts(&texts);
    Ok(())
}

fn when_invoke_save_on_unsaved_profile_tab(
    world: &mut BddWorld,
    kind: ProfileDocTabKind,
) -> Result<(), StepError> {
    world.require_gui("when_invoke_save_on_unsaved_profile_tab")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let proj_dir = world
        .gui_state
        .diagram_and_machine_tabs
        .active_project_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("active_project_dir".to_string()))?;
    let chosen_dest = match kind {
        ProfileDocTabKind::MachineDefinition => proj_dir.join("first_save_custom.machine.toml"),
        ProfileDocTabKind::PostProcessor => proj_dir.join("first_save_custom.post.toml"),
    };

    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.clear_last_file_dialog_record();
    app.queue_headless_file_dialog_response(Some(chosen_dest.clone()));
    let texts = click_workspace_label(app, &ctx, &mut ft, "Save (Ctrl+S)")?;

    let record = app.last_file_dialog_record().cloned();
    let (saved_path, tab_is_dirty) = match kind {
        ProfileDocTabKind::MachineDefinition => app
            .active_machine_tab()
            .map_or((None, true), |t| (t.file_path.clone(), t.is_dirty())),
        ProfileDocTabKind::PostProcessor => app
            .active_post_tab()
            .map_or((None, true), |t| (t.file_path.clone(), t.is_dirty())),
    };
    let expected_badge = format!("[File: {}]", chosen_dest.display());

    let cap = &mut world.gui_state.diagram_and_machine_tabs;
    cap.frame_time = ft;
    cap.active_kind = app.active_tab_kind();
    cap.save_as_opened = record.as_ref().is_some_and(|r| r.is_save);
    cap.save_as_default_dir = record.and_then(|r| r.default_dir);
    cap.saved_file_path = saved_path;
    cap.saved_file_exists_on_disk = chosen_dest.exists();
    cap.header_displays_saved_path = texts
        .iter()
        .any(|t| t == &expected_badge || t.contains(&chosen_dest.display().to_string()));
    cap.tab_has_unsaved_indicator = texts
        .iter()
        .any(|t| t == "Path: Unsaved" || t == "Unsaved *");
    cap.tab_is_dirty = tab_is_dirty;
    Ok(())
}

fn when_save_forked_machine_and_resolve_apply_modal(
    world: &mut BddWorld,
    choice: ForkedMachineApplyChoiceParam,
) -> Result<(), StepError> {
    world.require_gui("when_save_forked_machine_and_resolve_apply_modal")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let proj_dir = world
        .gui_state
        .diagram_and_machine_tabs
        .active_project_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("active_project_dir".to_string()))?;
    let expected_setups = world
        .gui_state
        .diagram_and_machine_tabs
        .affected_setup_names
        .clone();
    let dest = proj_dir.join("forked_3018_custom.machine.toml");

    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.queue_headless_file_dialog_response(Some(dest));
    let _ = click_workspace_label(app, &ctx, &mut ft, "Save (Ctrl+S)")?;

    let saved_id = app
        .active_machine_tab()
        .map(|t| t.machine.id.clone())
        .unwrap_or_default();
    let modal_opened = app.pending_forked_machine_apply().is_some();

    let stability = assert_modal_stability_and_ascii_glyphs(
        &ctx,
        "Apply Custom Machine to Setups",
        FORKED_MACHINE_APPLY_WINDOW_ID,
        WORKSPACE_SCREEN,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_workspace_frame(ui),
    )?;
    let (_, modal_texts) = pump_workspace(app, &ctx, &mut ft, Vec::new())?;
    let listed_setups: Vec<String> = expected_setups
        .iter()
        .filter(|name| modal_texts.iter().any(|t| t.contains(name.as_str())))
        .cloned()
        .collect();

    let btn_label = match choice {
        ForkedMachineApplyChoiceParam::ApplyToListedSetups => "Apply to Listed Setups",
        ForkedMachineApplyChoiceParam::KeepCurrentMachine => "Keep Current Machine",
    };
    let _ = click_workspace_label(app, &ctx, &mut ft, btn_label)?;
    let modal_closed = app.pending_forked_machine_apply().is_none();

    // Switch back to the CAM project tab to inspect the resulting machine assignment on its setups.
    let cam_tab_id = app
        .tab_summaries()
        .into_iter()
        .find(|s| s.kind == TabKind::CamProject)
        .map(|s| chip_gui::app::TabId(s.tab_id));
    if let Some(tid) = cam_tab_id {
        let _ = app.switch_to_tab(tid);
    }
    let proj_machine_id = app.project().effective_machine_id().to_string();
    let proj_machine_file = app.project().machine_file.clone();

    let cap = &mut world.gui_state.diagram_and_machine_tabs;
    cap.frame_time = ft;
    cap.forked_saved_machine_id = saved_id;
    cap.apply_modal_opened = modal_opened;
    cap.apply_modal_listed_setups = listed_setups;
    cap.apply_modal_drift_px = stability.max_height_drift_px;
    cap.apply_modal_frames = stability.frame_count;
    cap.apply_modal_closed_after = modal_closed;
    cap.project_machine_id_after = proj_machine_id;
    cap.project_machine_file_after = proj_machine_file;
    Ok(())
}

// ── Pure Read-Only Verifiers (Backed by `assert_rejects_mutations!`) ─────────────────────────────

pub fn verify_chamfer_bevel_angle(
    cap: &MachineTabAndDiagramClarityCapture,
    expected_deg: f64,
) -> Result<(), StepError> {
    let actual = require_step!(
        cap.measured_bevel_angle_deg,
        "Cut Engagement diagram did not render a measurable chamfer bevel segment"
    );
    ensure_step!(
        (actual - expected_deg).abs() <= 0.5,
        "expected chamfer bevel angle {expected_deg:.2} deg (+/-0.5 deg), got {actual:.2} deg"
    );
    Ok(())
}

pub fn verify_tapered_cutter_flank_flush(
    cap: &MachineTabAndDiagramClarityCapture,
) -> Result<(), StepError> {
    let bevel_ang = require_step!(
        cap.measured_bevel_angle_deg,
        "missing chamfer bevel angle measurement"
    );
    let flank_ang = require_step!(
        cap.measured_cutter_flank_angle_deg,
        "missing blue tapered V-cutter flank measurement"
    );
    ensure_step!(
        (flank_ang - bevel_ang).abs() <= 0.5,
        "cutter flank angle ({flank_ang:.2} deg) does not match chamfer bevel ({bevel_ang:.2} deg)"
    );
    ensure_step!(
        cap.cutter_flank_flush_err_px.is_finite() && cap.cutter_flank_flush_err_px <= 0.5,
        "tapered cutter flank is not flush with chamfer bevel (perp error {:.3} px > 0.5 px)",
        cap.cutter_flank_flush_err_px
    );
    Ok(())
}

pub fn verify_cut_engagement_diagram_stability(
    cap: &MachineTabAndDiagramClarityCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.diagram_frames_measured >= STABILITY_FRAMES
            && cap.diagram_height_px > 50.0
            && cap.diagram_height_drift_px <= 1.0,
        "Cut Engagement diagram failed 10-frame stability (frames={}, height={:.2}, drift={:.2})",
        cap.diagram_frames_measured,
        cap.diagram_height_px,
        cap.diagram_height_drift_px
    );
    Ok(())
}

pub fn verify_plain_english_stepdown_stepover_labels(
    cap: &MachineTabAndDiagramClarityCapture,
) -> Result<(), StepError> {
    let has_stepdown = cap.diagram_texts.iter().any(|t| t.contains("Stepdown"));
    let has_stepover = cap.diagram_texts.iter().any(|t| t.contains("Stepover"));
    ensure_step!(
        has_stepdown && has_stepover,
        "expected plain-English 'Stepdown' and 'Stepover' labels, got {:?}",
        cap.diagram_texts
    );
    Ok(())
}

pub fn verify_omits_ap_ae_shorthand(
    cap: &MachineTabAndDiagramClarityCapture,
) -> Result<(), StepError> {
    ensure_step!(
        !cap.diagram_texts.is_empty(),
        "expected non-empty Cut Engagement diagram readouts"
    );
    let offending: Vec<&String> = cap
        .diagram_texts
        .iter()
        .filter(|t| t.contains("ap ") || t.contains("ae ") || t.contains("ae/D"))
        .collect();
    ensure_step!(
        offending.is_empty(),
        "Cut Engagement diagram still contains ap/ae shorthand: {offending:?}"
    );
    Ok(())
}

pub fn verify_diagram_zero_missing_glyphs(
    cap: &MachineTabAndDiagramClarityCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.diagram_frames_measured >= 1 && cap.diagram_missing_glyph_count == 0,
        "Cut Engagement diagram rendered {} missing glyph(s) across {} frame(s)",
        cap.diagram_missing_glyph_count,
        cap.diagram_frames_measured
    );
    Ok(())
}

pub fn verify_finish_pass_band_rendered(
    cap: &MachineTabAndDiagramClarityCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.finish_band_rendered && cap.finish_band_below_roughing,
        "expected distinct finish-pass band at bottom of stepdown stack (rendered={}, below_roughing={})",
        cap.finish_band_rendered,
        cap.finish_band_below_roughing
    );
    Ok(())
}

pub fn verify_finish_stepdown_readout(
    cap: &MachineTabAndDiagramClarityCapture,
    finish_step_mm: f64,
) -> Result<(), StepError> {
    let expected = format!("Finish {finish_step_mm:.2} mm");
    ensure_step!(
        cap.diagram_texts.iter().any(|t| t.contains(&expected)),
        "expected Cut Engagement readout containing '{expected}', got {:?}",
        cap.diagram_texts
    );
    Ok(())
}

pub fn verify_active_tab_matches_menu_target(
    cap: &MachineTabAndDiagramClarityCapture,
    target: ProfileMenuTargetParam,
) -> Result<(), StepError> {
    match target {
        ProfileMenuTargetParam::CurrentMachine => {
            ensure_step!(
                cap.active_kind == Some(TabKind::MachineDefinition)
                    && !cap.active_profile_id.is_empty(),
                "expected active MachineDefinition tab for Current Machine, got kind={:?} id={:?}",
                cap.active_kind,
                cap.active_profile_id
            );
        }
        ProfileMenuTargetParam::BuiltinMachine => {
            ensure_step!(
                cap.active_kind == Some(TabKind::MachineDefinition)
                    && cap
                        .active_profile_id
                        .to_ascii_lowercase()
                        .contains("carvera"),
                "expected Carvera built-in MachineDefinition tab, got kind={:?} id={:?}",
                cap.active_kind,
                cap.active_profile_id
            );
        }
        ProfileMenuTargetParam::LoadMachineFile => {
            ensure_step!(
                cap.active_kind == Some(TabKind::MachineDefinition)
                    && cap.active_profile_id == "shop_submenu_mill"
                    && cap.active_file_path.is_some(),
                "expected loaded custom .machine.toml tab, got kind={:?} id={:?} path={:?}",
                cap.active_kind,
                cap.active_profile_id,
                cap.active_file_path
            );
        }
        ProfileMenuTargetParam::CurrentPost => {
            ensure_step!(
                cap.active_kind == Some(TabKind::PostProfile) && !cap.active_profile_id.is_empty(),
                "expected active PostProfile tab for Current Post, got kind={:?} id={:?}",
                cap.active_kind,
                cap.active_profile_id
            );
        }
        ProfileMenuTargetParam::BuiltinPost => {
            ensure_step!(
                cap.active_kind == Some(TabKind::PostProfile)
                    && cap
                        .active_profile_id
                        .to_ascii_lowercase()
                        .contains("linuxcnc"),
                "expected LinuxCNC built-in PostProfile tab, got kind={:?} id={:?}",
                cap.active_kind,
                cap.active_profile_id
            );
        }
        ProfileMenuTargetParam::LoadPostFile => {
            ensure_step!(
                cap.active_kind == Some(TabKind::PostProfile)
                    && cap.active_profile_id == "shop_submenu_post"
                    && cap.active_file_path.is_some(),
                "expected loaded custom .post.toml tab, got kind={:?} id={:?} path={:?}",
                cap.active_kind,
                cap.active_profile_id,
                cap.active_file_path
            );
        }
    }
    Ok(())
}

pub fn verify_profile_tab_omits_sidebar(
    cap: &MachineTabAndDiagramClarityCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.sidebar_absent,
        "expected single-document profile tab to omit left preset library sidebar"
    );
    Ok(())
}

pub fn verify_profile_tab_stability(
    cap: &MachineTabAndDiagramClarityCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.tab_stability_frames >= STABILITY_FRAMES && cap.tab_stability_drift_px <= 1.0,
        "profile document tab failed 10-frame stability (frames={}, drift={:.2} px)",
        cap.tab_stability_frames,
        cap.tab_stability_drift_px
    );
    Ok(())
}

pub fn verify_setup_has_edit_button(
    cap: &MachineTabAndDiagramClarityCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.setup_has_edit_btn,
        "Setup Inspector Target CNC Machine row did not display the 'Edit' button"
    );
    Ok(())
}

pub fn verify_setup_has_link_machine_button(
    cap: &MachineTabAndDiagramClarityCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.setup_has_link_machine_btn,
        "Setup Inspector Target CNC Machine row did not display 'Link .machine.toml File...'"
    );
    Ok(())
}

pub fn verify_setup_omits_manage_machines_button(
    cap: &MachineTabAndDiagramClarityCapture,
) -> Result<(), StepError> {
    ensure_step!(
        !cap.setup_has_manage_machines_btn,
        "Setup Inspector must omit the legacy 'Manage Machines' button"
    );
    Ok(())
}

pub fn verify_active_tab_matches_setup_machine(
    cap: &MachineTabAndDiagramClarityCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.active_kind == Some(TabKind::MachineDefinition)
            && !cap.expected_setup_machine_id.is_empty()
            && cap
                .active_profile_id
                .eq_ignore_ascii_case(&cap.expected_setup_machine_id),
        "expected active tab for setup machine '{}', got kind={:?} id='{}'",
        cap.expected_setup_machine_id,
        cap.active_kind,
        cap.active_profile_id
    );
    Ok(())
}

pub fn verify_unsaved_path_indicator_shown(
    cap: &MachinePostTabsCapture,
    kind: ProfileDocTabKind,
) -> Result<(), StepError> {
    let expected = match kind {
        ProfileDocTabKind::MachineDefinition => TabKind::MachineDefinition,
        ProfileDocTabKind::PostProcessor => TabKind::PostProfile,
    };
    ensure_step!(
        cap.active_kind == Some(expected) && cap.unsaved_path_indicator_visible,
        "expected active {:?} tab header to display 'Path: Unsaved' indicator (kind={:?}, visible={})",
        expected,
        cap.active_kind,
        cap.unsaved_path_indicator_visible
    );
    Ok(())
}

pub fn verify_profile_tab_marked_dirty(
    cap: &MachinePostTabsCapture,
    kind: ProfileDocTabKind,
) -> Result<(), StepError> {
    let expected = match kind {
        ProfileDocTabKind::MachineDefinition => TabKind::MachineDefinition,
        ProfileDocTabKind::PostProcessor => TabKind::PostProfile,
    };
    ensure_step!(
        cap.active_kind == Some(expected) && cap.tab_is_dirty,
        "expected active {:?} document tab to be marked dirty (kind={:?}, dirty={})",
        expected,
        cap.active_kind,
        cap.tab_is_dirty
    );
    Ok(())
}

pub fn verify_save_as_defaulted_to_project_dir(
    cap: &MachineTabAndDiagramClarityCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.save_as_opened
            && cap.active_project_dir.is_some()
            && cap.save_as_default_dir == cap.active_project_dir,
        "expected Save As dialog defaulting to active project dir {:?}, got opened={} default_dir={:?}",
        cap.active_project_dir,
        cap.save_as_opened,
        cap.save_as_default_dir
    );
    Ok(())
}

pub fn verify_saved_profile_exists_on_disk(
    cap: &MachineTabAndDiagramClarityCapture,
    kind: ProfileDocTabKind,
) -> Result<(), StepError> {
    let expected_suffix = match kind {
        ProfileDocTabKind::MachineDefinition => ".machine.toml",
        ProfileDocTabKind::PostProcessor => ".post.toml",
    };
    let path = require_step!(
        cap.saved_file_path.as_ref(),
        "expected saved profile file path after Save As"
    );
    ensure_step!(
        cap.saved_file_exists_on_disk
            && path
                .to_string_lossy()
                .to_ascii_lowercase()
                .ends_with(expected_suffix),
        "expected saved {expected_suffix} file to exist on disk at {}",
        path.display()
    );
    Ok(())
}

pub fn verify_header_displays_saved_path(
    cap: &MachineTabAndDiagramClarityCapture,
    kind: ProfileDocTabKind,
) -> Result<(), StepError> {
    let expected = match kind {
        ProfileDocTabKind::MachineDefinition => TabKind::MachineDefinition,
        ProfileDocTabKind::PostProcessor => TabKind::PostProfile,
    };
    ensure_step!(
        cap.active_kind == Some(expected) && cap.header_displays_saved_path,
        "expected active {:?} tab header to display saved file path (kind={:?}, displayed={})",
        expected,
        cap.active_kind,
        cap.header_displays_saved_path
    );
    Ok(())
}

pub fn verify_no_unsaved_indicator_after_save(
    cap: &MachineTabAndDiagramClarityCapture,
    kind: ProfileDocTabKind,
) -> Result<(), StepError> {
    let expected = match kind {
        ProfileDocTabKind::MachineDefinition => TabKind::MachineDefinition,
        ProfileDocTabKind::PostProcessor => TabKind::PostProfile,
    };
    ensure_step!(
        cap.active_kind == Some(expected) && !cap.tab_has_unsaved_indicator && !cap.tab_is_dirty,
        "expected clean saved {:?} tab with no unsaved indicator (kind={:?}, indicator={}, dirty={})",
        expected,
        cap.active_kind,
        cap.tab_has_unsaved_indicator,
        cap.tab_is_dirty
    );
    Ok(())
}

pub fn verify_apply_modal_lists_setups_within_drift(
    cap: &MachineTabAndDiagramClarityCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.apply_modal_opened
            && cap.apply_modal_closed_after
            && cap.apply_modal_frames >= STABILITY_FRAMES
            && cap.apply_modal_drift_px <= 1.0,
        "Apply-to-Setups dialog failed open/close/drift check (opened={}, closed={}, frames={}, drift={:.2})",
        cap.apply_modal_opened,
        cap.apply_modal_closed_after,
        cap.apply_modal_frames,
        cap.apply_modal_drift_px
    );
    ensure_step!(
        !cap.affected_setup_names.is_empty()
            && cap
                .affected_setup_names
                .iter()
                .all(|s| cap.apply_modal_listed_setups.contains(s)),
        "Apply-to-Setups dialog did not list every affected setup: expected {:?}, saw {:?}",
        cap.affected_setup_names,
        cap.apply_modal_listed_setups
    );
    Ok(())
}

pub fn verify_affected_setups_machine_assignment(
    cap: &MachineTabAndDiagramClarityCapture,
    choice: ForkedMachineApplyChoiceParam,
) -> Result<(), StepError> {
    match choice {
        ForkedMachineApplyChoiceParam::ApplyToListedSetups => {
            let applied_file = cap
                .project_machine_file_after
                .as_deref()
                .is_some_and(|f| f.ends_with(".machine.toml"));
            let applied_id = !cap.forked_saved_machine_id.is_empty()
                && cap
                    .project_machine_id_after
                    .eq_ignore_ascii_case(&cap.forked_saved_machine_id);
            ensure_step!(
                applied_file || applied_id,
                "expected Apply to Listed Setups to assign custom machine '{}' / file, got id='{}' file={:?}",
                cap.forked_saved_machine_id,
                cap.project_machine_id_after,
                cap.project_machine_file_after
            );
        }
        ForkedMachineApplyChoiceParam::KeepCurrentMachine => {
            ensure_step!(
                cap.project_machine_file_after.is_none()
                    && !cap.forked_original_builtin_id.is_empty()
                    && cap
                        .project_machine_id_after
                        .eq_ignore_ascii_case(&cap.forked_original_builtin_id),
                "expected Keep Current Machine to retain built-in '{}', got id='{}' file={:?}",
                cap.forked_original_builtin_id,
                cap.project_machine_id_after,
                cap.project_machine_file_after
            );
        }
    }
    Ok(())
}
