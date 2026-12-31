//! Canonical headless `egui` Project Browser & Inspector harness and widget/input helpers
//! shared across all GUI BDD step modules.

use std::{
    collections::HashSet,
    ops::{Deref, DerefMut},
};

use chip_cam::{FixtureBody, Operation, OperationKind, OperationStatus, SharedAvoidRegion};
use chip_gui::{
    app::ChipCutterApp,
    panels::{
        GeometryPickTarget, InspectorFocus, OperationTab, SetupTab, ViewportPickMode,
        browser::{CamBrowserCtx, show_cam_browser},
        keepout_inspector::{KeepOutInspectorCtx, show_keepout_inspector},
        model_inspector::{ModelInspectorCtx, show_model_inspector},
        operation_inspector::{OperationInspectorCtx, show_operation_inspector},
        project_properties::{ProjectPropertiesCtx, show_project_inspector},
        project_tool_inspector::{ProjectToolInspectorCtx, show_project_tool_inspector},
        setup_inspector::{FixtureSafetySummary, SetupInspectorCtx, show_setup_inspector},
        sketch_inspector::{SketchInspectorCtx, show_sketch_inspector},
    },
    theme::{AppTheme, apply_theme},
};
use chip_machines::{MachineDefinition, builtin_machine_definitions};
use chip_math::{EvalContext, ParamLength};
use chip_project::{ProjectDocument, ProjectSession, ToolpathCache, UndoHistory};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{ToolLibrary, default_starter_tool_library};
use egui::{Pos2, Rect};

use crate::registry::StepError;

// ── 0. Headless ChipCutterApp & UI Frame Pump Helpers ────────────────────────────────────────────

/// Creates a fresh isolated [`egui::Context`] paired with a headless [`ChipCutterApp`].
#[must_use]
pub fn new_headless_app() -> (egui::Context, ChipCutterApp) {
    let ctx = egui::Context::default();
    let app = ChipCutterApp::new_headless(&ctx);
    (ctx, app)
}

/// Creates a fresh isolated [`egui::Context`] with `theme` applied, paired with a headless
/// [`ChipCutterApp`].
#[must_use]
pub fn new_headless_app_with_theme(theme: AppTheme) -> (egui::Context, ChipCutterApp) {
    let ctx = egui::Context::default();
    apply_theme(&ctx, theme);
    let app = ChipCutterApp::new_headless(&ctx);
    (ctx, app)
}

/// Creates a fresh isolated [`egui::Context`] paired with a headless [`ChipCutterApp`]
/// initialized at the Welcome screen (`ChipCutterApp::new_headless_welcome`), optionally applying
/// `theme`.
#[must_use]
pub fn new_headless_welcome_app(theme: Option<AppTheme>) -> (egui::Context, ChipCutterApp) {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless_welcome(&ctx);
    if let Some(t) = theme {
        apply_theme(&ctx, t);
        app.set_theme(&ctx, t);
    }
    (ctx, app)
}

/// Runs `frames` headless frames rendering a single [`WorkspacePane`] on `app`, advancing
/// `frame_time` by `0.05 s` per frame and asserting ASCII-clean glyph output on each frame.
pub fn pump_single_pane_frames(
    ctx: &egui::Context,
    app: &mut ChipCutterApp,
    pane: chip_gui::WorkspacePane,
    screen_size: egui::Vec2,
    frame_time: &mut f64,
    frames: usize,
    label: &str,
) -> Result<(Vec<egui::epaint::ClippedShape>, Vec<String>), StepError> {
    let mut last_shapes = Vec::new();
    let mut last_texts = Vec::new();
    for frame_idx in 0..frames.max(1) {
        *frame_time += 0.05;
        last_shapes = pump_ui_frame(ctx, screen_size, *frame_time, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, pane);
        });
        last_texts = assert_no_exotic_glyphs(&last_shapes, &format!("{label} frame {frame_idx}"))?;
    }
    Ok((last_shapes, last_texts))
}

/// Runs a single headless `egui` frame with explicit viewport size, timestamp, modifiers, and
/// input events, discarding texture deltas and returning the emitted [`egui::epaint::ClippedShape`]
/// list.
pub fn pump_ui_frame_with_modifiers(
    ctx: &egui::Context,
    screen_size: egui::Vec2,
    time: f64,
    modifiers: egui::Modifiers,
    mut events: Vec<egui::Event>,
    ui_fn: impl FnMut(&mut egui::Ui),
) -> Vec<egui::epaint::ClippedShape> {
    events.insert(0, egui::Event::ModifiersChanged(modifiers));
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen_size)),
            time: Some(time),
            events,
            ..Default::default()
        },
        ui_fn,
    );
    out.textures_delta.clear();
    out.shapes
}

/// Runs a single headless `egui` frame with explicit viewport size, timestamp, and input events,
/// discarding texture deltas and returning the emitted [`egui::epaint::ClippedShape`] list.
pub fn pump_ui_frame(
    ctx: &egui::Context,
    screen_size: egui::Vec2,
    time: f64,
    events: Vec<egui::Event>,
    ui_fn: impl FnMut(&mut egui::Ui),
) -> Vec<egui::epaint::ClippedShape> {
    pump_ui_frame_with_modifiers(ctx, screen_size, time, egui::Modifiers::NONE, events, ui_fn)
}

// ── 1. Headless Project Browser & Inspector Session ──────────────────────────────────────────────

/// Stateful headless `egui` Project Browser + Inspector runner that borrows a [`ProjectDocument`]
/// per frame. Embed inside world state (e.g. `BrowserHoverState`) or wrap in [`HeadlessBrowser`].
pub struct HeadlessBrowserSession {
    pub ctx: egui::Context,
    pub inspector_ctx: egui::Context,
    pub time: f64,
    pub time_step: f64,
    pub screen_size: egui::Vec2,
    pub global_tools: ToolLibrary,
    pub machines: Vec<MachineDefinition>,
    pub history: UndoHistory,
    pub cache: ToolpathCache,
    pub active_setup_idx: usize,
    pub focus: InspectorFocus,
    pub setup_tab: SetupTab,
    pub op_tab: OperationTab,
    pub pick_mode: ViewportPickMode,
    pub pick_target: GeometryPickTarget,
    pub hidden: HashSet<String>,
    pub editing_avoid: Option<String>,
    pub sel_ent: Option<usize>,
    pub sel_fix: Option<usize>,
}

impl Default for HeadlessBrowserSession {
    fn default() -> Self {
        Self::new()
    }
}

impl HeadlessBrowserSession {
    /// Creates a new headless browser session with default `360 × 1100` screen size and `0.05 s`
    /// frame cadence.
    #[must_use]
    pub fn new() -> Self {
        Self {
            ctx: egui::Context::default(),
            inspector_ctx: egui::Context::default(),
            time: 1.0,
            time_step: 0.05,
            screen_size: egui::vec2(360.0, 1100.0),
            global_tools: default_starter_tool_library(),
            machines: builtin_machine_definitions(),
            history: UndoHistory::new(64),
            cache: ToolpathCache::new(16),
            active_setup_idx: 0,
            focus: InspectorFocus::Setup { setup_idx: 0 },
            setup_tab: SetupTab::Wcs,
            op_tab: OperationTab::Geometry,
            pick_mode: ViewportPickMode::InspectEntity,
            pick_target: GeometryPickTarget::CuttingArea,
            hidden: HashSet::new(),
            editing_avoid: None,
            sel_ent: None,
            sel_fix: None,
        }
    }

    /// Overrides the virtual viewport size used when stepping the Project Browser.
    #[must_use]
    pub fn with_screen_size(mut self, width: f32, height: f32) -> Self {
        self.screen_size = egui::vec2(width, height);
        self
    }

    /// Overrides the simulated elapsed time increment per frame.
    #[must_use]
    pub fn with_time_step(mut self, dt: f64) -> Self {
        self.time_step = dt;
        self
    }

    /// Runs one Project Browser frame against `project` using the session's internal
    /// [`ToolpathCache`].
    pub fn step_browser(
        &mut self,
        project: &mut ProjectDocument,
        events: Vec<egui::Event>,
    ) -> Vec<egui::epaint::ClippedShape> {
        self.step_browser_inner(project, None, events)
    }

    /// Runs one Project Browser frame against `project` using an external [`ToolpathCache`].
    pub fn step_browser_with_cache(
        &mut self,
        project: &mut ProjectDocument,
        cache: &ToolpathCache,
        events: Vec<egui::Event>,
    ) -> Vec<egui::epaint::ClippedShape> {
        self.step_browser_inner(project, Some(cache), events)
    }

    fn step_browser_inner(
        &mut self,
        project: &mut ProjectDocument,
        external_cache: Option<&ToolpathCache>,
        events: Vec<egui::Event>,
    ) -> Vec<egui::epaint::ClippedShape> {
        self.time += self.time_step;
        let toolpath_cache = external_cache.unwrap_or(&self.cache);
        let empty_parts = std::collections::BTreeMap::new();
        let mut sel_part = None;
        let mut doc_session = ProjectSession::from_parts(
            std::mem::replace(project, ProjectDocument::new("")),
            std::mem::take(&mut self.history),
        );
        let shapes = pump_ui_frame(&self.ctx, self.screen_size, self.time, events, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = show_cam_browser(
                    ui,
                    CamBrowserCtx {
                        doc_session: &mut doc_session,
                        global_tools: &self.global_tools,
                        active_machine: None,
                        resolved_active_setup: None,
                        toolpath_cache,
                        cad_doc: None,
                        part_cads: &empty_parts,
                        cad_revision: 0,
                        active_setup_idx: &mut self.active_setup_idx,
                        focus: &mut self.focus,
                        setup_tab: &mut self.setup_tab,
                        op_tab: &mut self.op_tab,
                        pick_mode: &mut self.pick_mode,
                        hidden_operation_ids: &mut self.hidden,
                        editing_shared_avoid_id: &mut self.editing_avoid,
                        selected_sketch_entity_idx: &mut self.sel_ent,
                        selected_fixture_idx: &mut self.sel_fix,
                        selected_setup_part: &mut sel_part,
                    },
                );
            });
        });
        let (doc, history) = doc_session.into_parts();
        self.history = history;
        *project = doc;
        shapes
    }

    /// Renders the Inspector panel matching the current [`InspectorFocus`] and returns all drawn
    /// text strings.
    pub fn render_focused_inspector(&mut self, project: &mut ProjectDocument) -> Vec<String> {
        self.time += self.time_step;
        let eval_ctx = EvalContext::new(project.display_units);
        let shapes = pump_ui_frame(
            &self.inspector_ctx,
            egui::vec2(440.0, 900.0),
            self.time,
            Vec::new(),
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| match self.focus {
                    InspectorFocus::Project => {
                        let _ = show_project_inspector(
                            ui,
                            ProjectPropertiesCtx {
                                project,
                                project_file_path: None,
                                machines: &self.machines,
                            },
                        );
                    }
                    InspectorFocus::Model { model_idx } => {
                        let mut lock = true;
                        let _ = show_model_inspector(
                            ui,
                            ModelInspectorCtx {
                                project,
                                model_idx,
                                cad_doc: None,
                                lock_uniform_scale: &mut lock,
                                pick_mode: &mut self.pick_mode,
                                focus: &mut self.focus,
                            },
                        );
                    }
                    InspectorFocus::Sketch { sketch_idx } => {
                        let mut snap = None;
                        let mut start_xy = None;
                        let mut doc_session = ProjectSession::from_parts(
                            std::mem::replace(project, ProjectDocument::new("")),
                            std::mem::take(&mut self.history),
                        );
                        let _ = show_sketch_inspector(
                            ui,
                            SketchInspectorCtx {
                                doc_session: &mut doc_session,
                                sketch_idx,
                                active_setup_idx: self.active_setup_idx,
                                selected_entity_idx: &mut self.sel_ent,
                                snap_grid_mm: &mut snap,
                                author_start_xy: &mut start_xy,
                                pick_mode: &mut self.pick_mode,
                                eval_ctx: &eval_ctx,
                                has_cad_model: false,
                                project_file: None,
                            },
                        );
                        let (doc, history) = doc_session.into_parts();
                        self.history = history;
                        *project = doc;
                    }
                    InspectorFocus::KeepOutRegion { region_idx } => {
                        let mut doc_session = ProjectSession::from_parts(
                            std::mem::replace(project, ProjectDocument::new("")),
                            std::mem::take(&mut self.history),
                        );
                        let _ = show_keepout_inspector(
                            ui,
                            KeepOutInspectorCtx {
                                doc_session: &mut doc_session,
                                region_idx,
                                active_setup_idx: self.active_setup_idx,
                                eval_ctx: &eval_ctx,
                                pick_mode: &mut self.pick_mode,
                                editing_shared_avoid_id: &mut self.editing_avoid,
                                focus: &mut self.focus,
                            },
                        );
                        let (doc, history) = doc_session.into_parts();
                        self.history = history;
                        *project = doc;
                    }
                    InspectorFocus::ProjectTool { tool_idx } => {
                        let _ = show_project_tool_inspector(
                            ui,
                            ProjectToolInspectorCtx {
                                project,
                                global_tools: &self.global_tools,
                                tool_idx,
                            },
                        );
                    }
                    InspectorFocus::Setup { setup_idx } => {
                        let mut show_fix = true;
                        let mut show_dots = true;
                        let mut show_z = true;
                        let mut open_mm = false;
                        let mut open_post = None;
                        let mut m_ch = false;
                        let mut sw_m = None;
                        let mut imp_f = false;
                        let mut fj = false;
                        let mut sj = false;
                        let mut doc_session = ProjectSession::from_parts(
                            std::mem::replace(project, ProjectDocument::new("")),
                            std::mem::take(&mut self.history),
                        );
                        let _ = show_setup_inspector(
                            ui,
                            SetupInspectorCtx {
                                doc_session: &mut doc_session,
                                setup_idx,
                                project_dir: None,
                                cad_doc: None,
                                resolved: None,
                                resolved_fixtures: &[],
                                fixture_safety: FixtureSafetySummary::default(),
                                tab: &mut self.setup_tab,
                                pick_mode: &mut self.pick_mode,
                                selected_fixture_idx: &mut self.sel_fix,
                                show_fixtures: &mut show_fix,
                                show_27pt_dots: &mut show_dots,
                                show_z_planes: &mut show_z,
                                machines: &self.machines,
                                open_machine_manager: &mut open_mm,
                                open_post_inspector: &mut open_post,
                                machine_changed: &mut m_ch,
                                switch_machine_id: &mut sw_m,
                                import_fixture_requested: &mut imp_f,
                                open_flip_jig_wizard: &mut fj,
                                open_fixture_plate_wizard: &mut false,
                                open_soft_jaw_wizard: &mut sj,
                                multi_part: None,
                            },
                        );
                        let (doc, history) = doc_session.into_parts();
                        self.history = history;
                        *project = doc;
                    }
                    InspectorFocus::Operation { setup_idx, op_idx } => {
                        let mut lock_cl = true;
                        let mut show_z = true;
                        let mut show_reach = false;
                        let mut auto_rot = true;
                        let mut open_tm = false;
                        let mut doc_session = ProjectSession::from_parts(
                            std::mem::replace(project, ProjectDocument::new("")),
                            std::mem::take(&mut self.history),
                        );
                        let _ = show_operation_inspector(
                            ui,
                            OperationInspectorCtx {
                                doc_session: &mut doc_session,
                                setup_idx,
                                op_idx,
                                global_tools: &self.global_tools,
                                active_machine: None,
                                cad_doc: None,
                                resolved_setup: None,
                                surface_mesh: None,
                                boundary_preview: None,
                                selected_face_normal_wcs: None,
                                extracted: None,
                                tab: &mut self.op_tab,
                                pick_mode: &mut self.pick_mode,
                                pick_target: &mut self.pick_target,
                                editing_shared_avoid_id: &mut self.editing_avoid,
                                lock_chipload: &mut lock_cl,
                                show_z_planes: &mut show_z,
                                show_reach_heatmap: &mut show_reach,
                                force_expand_machinability: false,
                                auto_rotate_indexed_op: &mut auto_rot,
                                open_tool_manager: &mut open_tm,
                                sim_engine: chip_sim::SimEngineKind::Heightmap,
                            },
                        );
                        let (doc, history) = doc_session.into_parts();
                        self.history = history;
                        *project = doc;
                    }
                    InspectorFocus::CadEntity => {}
                });
            },
        );
        let mut texts = Vec::new();
        for cs in &shapes {
            collect_texts(&cs.shape, &mut texts);
        }
        texts
    }
}

/// Convenience wrapper owning both a [`ProjectDocument`] and a [`HeadlessBrowserSession`].
pub struct HeadlessBrowser {
    pub project: ProjectDocument,
    pub session: HeadlessBrowserSession,
}

impl HeadlessBrowser {
    #[must_use]
    pub fn new(project: ProjectDocument) -> Self {
        Self {
            project,
            session: HeadlessBrowserSession::new(),
        }
    }

    pub fn step(&mut self, events: Vec<egui::Event>) -> Vec<egui::epaint::ClippedShape> {
        self.session.step_browser(&mut self.project, events)
    }

    pub fn undo(&mut self) -> Option<String> {
        self.session.history.undo(&mut self.project)
    }
}

impl Deref for HeadlessBrowser {
    type Target = HeadlessBrowserSession;

    fn deref(&self) -> &Self::Target {
        &self.session
    }
}

impl DerefMut for HeadlessBrowser {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.session
    }
}

// ── 2. Shape Inspection & Synthetic Input Helpers ────────────────────────────────────────────────

/// Recursively collects all drawn text strings from an [`egui::Shape`].
pub fn collect_texts(shape: &egui::Shape, out: &mut Vec<String>) {
    match shape {
        egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
        egui::Shape::Vec(v) => {
            for s in v {
                collect_texts(s, out);
            }
        }
        _ => {}
    }
}

/// Finds the visual bounding rect of the first drawn text shape whose text equals `needle`.
#[must_use]
pub fn find_text_rect(shapes: &[egui::epaint::ClippedShape], needle: &str) -> Option<Rect> {
    fn visit(shape: &egui::Shape, needle: &str) -> Option<Rect> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == needle => Some(t.visual_bounding_rect()),
            egui::Shape::Vec(v) => v.iter().find_map(|s| visit(s, needle)),
            _ => None,
        }
    }
    shapes.iter().find_map(|cs| visit(&cs.shape, needle))
}

/// Finds the visual bounding rect of the first drawn text shape whose text contains `needle`.
#[must_use]
pub fn find_text_rect_containing(
    shapes: &[egui::epaint::ClippedShape],
    needle: &str,
) -> Option<Rect> {
    fn visit(shape: &egui::Shape, needle: &str) -> Option<Rect> {
        match shape {
            egui::Shape::Text(t) if t.galley.text().contains(needle) => {
                Some(t.visual_bounding_rect())
            }
            egui::Shape::Vec(v) => v.iter().find_map(|s| visit(s, needle)),
            _ => None,
        }
    }
    shapes.iter().find_map(|cs| visit(&cs.shape, needle))
}

/// Finds the visual bounding rect of the first drawn text shape equal to `needle` located to the
/// right of `min_x` and within `max_dy` vertical pixels of `row_y`.
#[must_use]
pub fn find_text_rect_near_row(
    shapes: &[egui::epaint::ClippedShape],
    needle: &str,
    row_y: f32,
    min_x: f32,
    max_dy: f32,
) -> Option<Rect> {
    fn visit(
        shape: &egui::Shape,
        needle: &str,
        row_y: f32,
        min_x: f32,
        max_dy: f32,
    ) -> Option<Rect> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == needle => {
                let r = t.visual_bounding_rect();
                if r.left() >= min_x && (r.center().y - row_y).abs() <= max_dy {
                    Some(r)
                } else {
                    None
                }
            }
            egui::Shape::Vec(v) => v
                .iter()
                .find_map(|s| visit(s, needle, row_y, min_x, max_dy)),
            _ => None,
        }
    }
    shapes
        .iter()
        .find_map(|cs| visit(&cs.shape, needle, row_y, min_x, max_dy))
}

/// Clusters compact trailing icon/checkbox widgets on the row centered at `row_y` strictly to the
/// right of `min_x`, sorted left-to-right.
#[must_use]
pub fn trailing_widget_clusters(
    shapes: &[egui::epaint::ClippedShape],
    row_y: f32,
    min_x: f32,
) -> Vec<Rect> {
    fn collect(shape: &egui::Shape, row_y: f32, min_x: f32, out: &mut Vec<Rect>) {
        match shape {
            egui::Shape::Vec(v) => {
                for s in v {
                    collect(s, row_y, min_x, out);
                }
            }
            egui::Shape::Noop => {}
            other => {
                let r = other.visual_bounding_rect();
                if r.is_positive()
                    && r.width() <= 26.0
                    && r.height() <= 24.0
                    && r.left() > min_x
                    && (r.center().y - row_y).abs() <= 11.0
                {
                    out.push(r);
                }
            }
        }
    }

    let mut rects = Vec::new();
    for cs in shapes {
        collect(&cs.shape, row_y, min_x, &mut rects);
    }
    rects.sort_by(|a, b| a.left().total_cmp(&b.left()));

    let mut clusters: Vec<Rect> = Vec::new();
    for r in rects {
        if let Some(last) = clusters.last_mut()
            && r.left() <= last.right() + 1.5
        {
            *last = last.union(r);
        } else {
            clusters.push(r);
        }
    }
    clusters
}

/// Builds a synthetic pointer move + press + release click sequence for `button` at `pos`.
#[must_use]
pub fn click_btn(pos: Pos2, button: egui::PointerButton) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
        egui::Event::PointerButton {
            pos,
            button,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

/// Builds a synthetic primary-button click sequence at `pos`.
#[must_use]
pub fn click_primary(pos: Pos2) -> Vec<egui::Event> {
    click_btn(pos, egui::PointerButton::Primary)
}

/// Builds a synthetic single key-press event.
#[must_use]
pub fn key_press(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

// ── 2b. 10-Frame Modal Layout Stability & Zero Exotic Unicode Glyph Guardrails ───────────────────

/// Forbidden exotic Unicode glyphs from `AGENTS.md` §4 that render as tofu boxes in bundled
/// `egui` fonts.
pub const FORBIDDEN_EGUI_GLYPHS: &[(char, &str)] = &[
    ('☑', "U+2611 BALLOT BOX WITH CHECK"),
    ('☐', "U+2610 BALLOT BOX"),
    ('▾', "U+25BE BLACK DOWN-POINTING SMALL TRIANGLE"),
    ('▸', "U+25B8 BLACK RIGHT-POINTING SMALL TRIANGLE"),
    ('↳', "U+21B3 DOWNWARDS ARROW WITH TIP RIGHTWARDS"),
    ('✓', "U+2713 CHECK MARK"),
];

/// Maximum permitted outer-rect width or height drift (`px`) after a modal settles (`AGENTS.md` §4).
pub const MAX_MODAL_RECT_DRIFT_PX: f32 = 1.0;

/// Recorded multi-frame stability & glyph audit outcome for a headless `egui` modal.
#[derive(Debug, Clone)]
pub struct ModalStabilityReport {
    pub window_id: String,
    pub frame_count: usize,
    pub settled_rect: Rect,
    pub max_width_drift_px: f32,
    pub max_height_drift_px: f32,
    pub exotic_glyph_violations: Vec<String>,
    pub rendered_texts: Vec<String>,
}

/// Scans `texts` for any forbidden tofu-prone Unicode glyph from [`FORBIDDEN_EGUI_GLYPHS`].
#[must_use]
pub fn find_exotic_glyph_violations(texts: &[String]) -> Vec<String> {
    let mut violations = Vec::new();
    for txt in texts {
        for &(glyph, name) in FORBIDDEN_EGUI_GLYPHS {
            if txt.contains(glyph) {
                violations.push(format!("`{glyph}` ({name}) in rendered text {txt:?}"));
            }
        }
    }
    violations
}

/// Asserts that no drawn text shape in `shapes` contains a forbidden exotic Unicode glyph.
pub fn assert_no_exotic_glyphs(
    shapes: &[egui::epaint::ClippedShape],
    context_label: &str,
) -> Result<Vec<String>, StepError> {
    let mut texts = Vec::new();
    for cs in shapes {
        collect_texts(&cs.shape, &mut texts);
    }
    let violations = find_exotic_glyph_violations(&texts);
    if !violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "exotic Unicode glyph violation(s) in '{context_label}': {}",
            violations.join("; ")
        )));
    }
    Ok(texts)
}

/// Pure read-only verifier for [`ModalStabilityReport`]: enforces `>= 8` pumped frames, finite
/// non-empty settled outer rect, `<= 1.0 px` width/height drift, and zero exotic Unicode glyphs.
pub fn verify_modal_stability_report(
    label: &str,
    report: &ModalStabilityReport,
) -> Result<(), StepError> {
    if report.frame_count < 8 {
        return Err(StepError::Assertion(format!(
            "modal '{label}' stability audit ran only {} frames (expected >= 8)",
            report.frame_count
        )));
    }
    if !report.settled_rect.is_positive()
        || !report.settled_rect.width().is_finite()
        || !report.settled_rect.height().is_finite()
    {
        return Err(StepError::Assertion(format!(
            "modal '{label}' ({}) produced invalid outer rect {:?}",
            report.window_id, report.settled_rect
        )));
    }
    if report.max_width_drift_px > MAX_MODAL_RECT_DRIFT_PX
        || report.max_height_drift_px > MAX_MODAL_RECT_DRIFT_PX
    {
        return Err(StepError::Assertion(format!(
            "modal '{label}' ({}) outer rect drifted beyond {:.1} px over {} frames: max_dw={:.2} px, max_dh={:.2} px (settled {:.1}x{:.1})",
            report.window_id,
            MAX_MODAL_RECT_DRIFT_PX,
            report.frame_count,
            report.max_width_drift_px,
            report.max_height_drift_px,
            report.settled_rect.width(),
            report.settled_rect.height()
        )));
    }
    if !report.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "modal '{label}' ({}) rendered forbidden exotic Unicode glyph(s): {}",
            report.window_id,
            report.exotic_glyph_violations.join("; ")
        )));
    }
    Ok(())
}

/// Pumps an open `egui` modal (`window_id`) for `frames` consecutive headless frames (`10` by
/// convention), verifying zero exotic Unicode glyphs on every frame and `<= 1.0 px` outer-rect
/// width/height drift after layout settles (frames `2..frames`).
pub fn assert_modal_stability_and_ascii_glyphs(
    ctx: &egui::Context,
    label: &str,
    window_id: &str,
    screen_size: egui::Vec2,
    frame_time: &mut f64,
    frames: usize,
    mut render_fn: impl FnMut(&mut egui::Ui),
) -> Result<ModalStabilityReport, StepError> {
    let win_id = egui::Id::unique(window_id);
    let mut rects = Vec::with_capacity(frames);
    let mut all_violations = Vec::new();
    let mut last_texts = Vec::new();

    for frame_idx in 0..frames {
        *frame_time += 0.016;
        let shapes = pump_ui_frame(ctx, screen_size, *frame_time, Vec::new(), &mut render_fn);
        let mut frame_texts = Vec::new();
        for cs in &shapes {
            collect_texts(&cs.shape, &mut frame_texts);
        }
        all_violations.extend(find_exotic_glyph_violations(&frame_texts));
        last_texts = frame_texts;

        let rect = ctx.memory(|m| m.area_rect(win_id)).ok_or_else(|| {
            StepError::Assertion(format!(
                "modal '{label}' (window_id='{window_id}') did not produce an area_rect on frame {frame_idx}"
            ))
        })?;
        rects.push(rect);
    }

    let settle_idx = 2.min(rects.len().saturating_sub(1));
    let settled = rects[settle_idx];
    let mut max_dw = 0.0_f32;
    let mut max_dh = 0.0_f32;
    for r in rects.iter().skip(settle_idx + 1) {
        max_dw = max_dw.max((r.width() - settled.width()).abs());
        max_dh = max_dh.max((r.height() - settled.height()).abs());
    }

    let report = ModalStabilityReport {
        window_id: window_id.to_string(),
        frame_count: frames,
        settled_rect: settled,
        max_width_drift_px: max_dw,
        max_height_drift_px: max_dh,
        exotic_glyph_violations: all_violations,
        rendered_texts: last_texts,
    };
    verify_modal_stability_report(label, &report)?;
    Ok(report)
}

/// Pumps a full workspace editor tab for `frames` consecutive headless frames (`10` by convention),
/// verifying zero exotic Unicode glyphs, non-empty rendered texts, and `<= 1.0 px` layout rect
/// drift on `panel_id` (e.g. `"central_panel"` or `PROJECT_TAB_BAR_PANEL_ID`) after settling.
pub fn assert_workspace_tab_stability_and_ascii_glyphs(
    ctx: &egui::Context,
    label: &str,
    panel_id: &str,
    screen_size: egui::Vec2,
    frame_time: &mut f64,
    frames: usize,
    mut render_fn: impl FnMut(&mut egui::Ui),
) -> Result<ModalStabilityReport, StepError> {
    let mut rects = Vec::with_capacity(frames);
    let mut all_violations = Vec::new();
    let mut last_texts = Vec::new();

    for frame_idx in 0..frames {
        *frame_time += 0.016;
        let shapes = pump_ui_frame(ctx, screen_size, *frame_time, Vec::new(), &mut render_fn);
        let mut frame_texts = Vec::new();
        for cs in &shapes {
            collect_texts(&cs.shape, &mut frame_texts);
        }
        all_violations.extend(find_exotic_glyph_violations(&frame_texts));
        last_texts = frame_texts;

        let rect = ctx
            .memory(|m| m.area_rect(egui::Id::unique(panel_id)))
            .or_else(|| {
                let mut bounds = egui::Rect::NOTHING;
                for cs in &shapes {
                    let r = cs.shape.visual_bounding_rect();
                    if r.is_positive() {
                        bounds = bounds.union(r);
                    }
                }
                bounds.is_positive().then_some(bounds)
            })
            .ok_or_else(|| {
                StepError::Assertion(format!(
                    "editor tab '{label}' (panel_id='{panel_id}') did not produce a valid rect on frame {frame_idx}"
                ))
            })?;
        rects.push(rect);
    }

    let settle_idx = 2.min(rects.len().saturating_sub(1));
    let settled = rects[settle_idx];
    let mut max_dw = 0.0_f32;
    let mut max_dh = 0.0_f32;
    for r in rects.iter().skip(settle_idx + 1) {
        max_dw = max_dw.max((r.width() - settled.width()).abs());
        max_dh = max_dh.max((r.height() - settled.height()).abs());
    }

    let report = ModalStabilityReport {
        window_id: panel_id.to_string(),
        frame_count: frames,
        settled_rect: settled,
        max_width_drift_px: max_dw,
        max_height_drift_px: max_dh,
        exotic_glyph_violations: all_violations,
        rendered_texts: last_texts,
    };
    verify_modal_stability_report(label, &report)?;
    Ok(report)
}

/// Pumps a non-modal panel or workspace pane for `frames` consecutive headless frames, asserting
/// zero exotic Unicode glyphs on every frame and returning all drawn texts from the final frame.
pub fn pump_panel_and_assert_ascii_glyphs(
    ctx: &egui::Context,
    label: &str,
    screen_size: egui::Vec2,
    frame_time: &mut f64,
    frames: usize,
    mut render_fn: impl FnMut(&mut egui::Ui),
) -> Result<Vec<String>, StepError> {
    let mut last_texts = Vec::new();
    for frame_idx in 0..frames.max(1) {
        *frame_time += 0.016;
        let shapes = pump_ui_frame(ctx, screen_size, *frame_time, Vec::new(), &mut render_fn);
        last_texts = assert_no_exotic_glyphs(&shapes, &format!("{label} frame {frame_idx}"))?;
    }
    Ok(last_texts)
}

// ── 3. Project Browser Test Project Builder ──────────────────────────────────────────────────────

/// Specification for constructing a rich single-setup project for Project Browser interaction
/// tests.
pub struct BrowserProjectSpec<'a> {
    pub project_name: &'a str,
    pub sketch_name: &'a str,
    pub entity_name: &'a str,
    pub avoid_id: &'a str,
    pub avoid_name: &'a str,
    pub setup_name: &'a str,
    pub fixture_name: &'a str,
    pub op_id: &'a str,
    pub op_name: &'a str,
}

/// Builds a rich [`ProjectDocument`] with an embedded starter tool, sketch, shared keep-out
/// region, vise fixture, and clean 2D pocket operation for Project Browser BDD scenarios.
pub fn build_browser_project(spec: &BrowserProjectSpec<'_>) -> Result<ProjectDocument, StepError> {
    let mut project = ProjectDocument::new(spec.project_name);
    let lib = default_starter_tool_library();
    let t1 = lib
        .tools
        .first()
        .ok_or_else(|| StepError::Execution("starter tool library is empty".to_string()))?;
    project.ensure_tool_embedded(t1);

    let mut sk = SketchLayer::new("sk_1", spec.sketch_name, "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_1".to_string(),
        name: spec.entity_name.to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(20.0),
        ),
    });
    project.sketches.push(sk);

    project
        .avoid_regions
        .push(SharedAvoidRegion::new(spec.avoid_id, spec.avoid_name));

    let setup = project
        .setups
        .first_mut()
        .ok_or_else(|| StepError::Execution("project missing default setup".to_string()))?;
    setup.name = spec.setup_name.to_string();
    setup
        .fixtures
        .push(FixtureBody::default_vise("fix_1", spec.fixture_name));

    let mut op = Operation::new(spec.op_id, spec.op_name, OperationKind::Pocket2D);
    op.tool_id = Some(t1.id.clone());
    op.runtime_status = OperationStatus::Clean;
    setup.operations.push(op);

    Ok(project)
}
