//! Headless `egui` rendering, widget lookup, click/combo/menu/right-click/value-edit helpers for
//! Wave 2.5 Remediation `p45-r3`.

use std::sync::atomic::{AtomicU64, Ordering};

use chip_cad::CadDocument;
use chip_fixtures::sample_machined_plate_step;
use chip_gui::{WorkspacePane, app::ChipCutterApp};
use egui::{Pos2, Rect};

use crate::{
    builders::gui_harness::{
        assert_no_exotic_glyphs, click_btn, click_primary, collect_texts, key_press, pump_ui_frame,
    },
    registry::StepError,
};

static TMP_SEQ_R3: AtomicU64 = AtomicU64::new(1);

/// Renders either a single tiled [`WorkspacePane`] or open primary/overlay modals inside a
/// headless `egui` session while checking every frame for exotic Unicode glyph regressions.
pub(super) struct UiDriver<'a> {
    pub app: &'a mut ChipCutterApp,
    pub ctx: &'a egui::Context,
    pub screen_size: egui::Vec2,
    pub frame_time: f64,
    pub frames_audited: usize,
    pub last_shapes: Vec<egui::epaint::ClippedShape>,
    mode: RenderSurface,
}

#[derive(Clone, Copy)]
enum RenderSurface {
    Pane(WorkspacePane),
    Modals,
}

impl<'a> UiDriver<'a> {
    pub fn inspector(app: &'a mut ChipCutterApp, ctx: &'a egui::Context) -> Self {
        let frame_time = ctx.input(|i| i.time).max(10.0);
        Self {
            app,
            ctx,
            screen_size: egui::vec2(520.0, 2800.0),
            frame_time,
            frames_audited: 0,
            last_shapes: Vec::new(),
            mode: RenderSurface::Pane(WorkspacePane::Inspector),
        }
    }

    pub fn browser(app: &'a mut ChipCutterApp, ctx: &'a egui::Context) -> Self {
        let frame_time = ctx.input(|i| i.time).max(10.0);
        Self {
            app,
            ctx,
            screen_size: egui::vec2(440.0, 2600.0),
            frame_time,
            frames_audited: 0,
            last_shapes: Vec::new(),
            mode: RenderSurface::Pane(WorkspacePane::CamBrowser),
        }
    }

    pub fn modals(app: &'a mut ChipCutterApp, ctx: &'a egui::Context) -> Self {
        let frame_time = ctx.input(|i| i.time).max(10.0);
        Self {
            app,
            ctx,
            screen_size: egui::vec2(1280.0, 960.0),
            frame_time,
            frames_audited: 0,
            last_shapes: Vec::new(),
            mode: RenderSurface::Modals,
        }
    }

    /// Focuses `setup_idx` on `tab` and returns a settled Inspector [`UiDriver`].
    pub fn setup_tab(
        app: &'a mut ChipCutterApp,
        ctx: &'a egui::Context,
        setup_idx: usize,
        tab: chip_gui::panels::SetupTab,
        label: &str,
    ) -> Result<Self, StepError> {
        app.set_active_setup_idx(setup_idx);
        app.set_inspector_focus(chip_gui::panels::InspectorFocus::Setup { setup_idx });
        app.set_setup_tab(tab);
        let mut ui = Self::inspector(app, ctx);
        let _ = ui.settle(2, label)?;
        Ok(ui)
    }

    /// Focuses `(setup_idx, op_idx)` on `tab` and returns a settled Inspector [`UiDriver`].
    pub fn op_tab(
        app: &'a mut ChipCutterApp,
        ctx: &'a egui::Context,
        setup_idx: usize,
        op_idx: usize,
        tab: chip_gui::panels::OperationTab,
        label: &str,
    ) -> Result<Self, StepError> {
        let mut ui = Self::inspector(app, ctx);
        ui.focus_op_tab(setup_idx, op_idx, tab, label)?;
        Ok(ui)
    }

    /// Switches an existing Inspector [`UiDriver`] to `(setup_idx, op_idx)` on `tab` and settles.
    pub fn focus_op_tab(
        &mut self,
        setup_idx: usize,
        op_idx: usize,
        tab: chip_gui::panels::OperationTab,
        label: &str,
    ) -> Result<(), StepError> {
        self.app.set_active_setup_idx(setup_idx);
        self.app
            .set_inspector_focus(chip_gui::panels::InspectorFocus::Operation { setup_idx, op_idx });
        self.app.set_operation_tab(tab);
        let _ = self.settle(2, label)?;
        Ok(())
    }

    /// Cycles through `(from_label, to_label)` exact combo-box transitions and returns how many
    /// succeeded.
    pub fn cycle_combos(&mut self, transitions: &[(&str, &str)]) -> Result<usize, StepError> {
        let mut count = 0usize;
        for &(from, to) in transitions {
            if self.select_combo_exact(from, to)? {
                count += 1;
            }
        }
        Ok(count)
    }

    pub fn step(
        &mut self,
        events: Vec<egui::Event>,
        label: &str,
    ) -> Result<Vec<String>, StepError> {
        self.frame_time += 0.032;
        let mode = self.mode;
        let app = &mut *self.app;
        let shapes =
            pump_ui_frame(
                self.ctx,
                self.screen_size,
                self.frame_time,
                events,
                |ui| match mode {
                    RenderSurface::Pane(pane) => app.render_headless_single_pane(ui, pane),
                    RenderSurface::Modals => {
                        let ctx = ui.ctx().clone();
                        app.render_headless_modals_frame(&ctx);
                    }
                },
            );
        let texts = assert_no_exotic_glyphs(&shapes, label)?;
        self.frames_audited += 1;
        self.last_shapes = shapes;
        Ok(texts)
    }

    pub fn settle(&mut self, n: usize, label: &str) -> Result<Vec<String>, StepError> {
        let mut last = Vec::new();
        for _ in 0..n.max(1) {
            last = self.step(Vec::new(), label)?;
        }
        Ok(last)
    }

    pub fn texts(&self) -> Vec<String> {
        let mut out = Vec::new();
        for cs in &self.last_shapes {
            collect_texts(&cs.shape, &mut out);
        }
        out
    }

    pub fn has_text_containing(&self, needle: &str) -> bool {
        self.texts().iter().any(|t| t.contains(needle))
    }

    pub fn click_exact(&mut self, needle: &str) -> Result<bool, StepError> {
        if self.last_shapes.is_empty() {
            let _ = self.settle(2, needle)?;
        }
        let Some(rect) = find_visible_text_rect(&self.last_shapes, needle, false) else {
            return Ok(false);
        };
        let _ = self.step(click_primary(rect.center()), needle)?;
        let _ = self.settle(1, needle)?;
        Ok(true)
    }

    pub fn click_exact_last(&mut self, needle: &str) -> Result<bool, StepError> {
        if self.last_shapes.is_empty() {
            let _ = self.settle(2, needle)?;
        }
        let Some(rect) = find_visible_text_rect(&self.last_shapes, needle, true) else {
            return Ok(false);
        };
        let _ = self.step(click_primary(rect.center()), needle)?;
        let _ = self.settle(1, needle)?;
        Ok(true)
    }

    pub fn click_containing(&mut self, needle: &str) -> Result<bool, StepError> {
        if self.last_shapes.is_empty() {
            let _ = self.settle(2, needle)?;
        }
        let Some(rect) = find_visible_text_rect_containing(&self.last_shapes, needle, false) else {
            return Ok(false);
        };
        let _ = self.step(click_primary(rect.center()), needle)?;
        let _ = self.settle(1, needle)?;
        Ok(true)
    }

    pub fn click_containing_last(&mut self, needle: &str) -> Result<bool, StepError> {
        if self.last_shapes.is_empty() {
            let _ = self.settle(2, needle)?;
        }
        let Some(rect) = find_visible_text_rect_containing(&self.last_shapes, needle, true) else {
            return Ok(false);
        };
        let _ = self.step(click_primary(rect.center()), needle)?;
        let _ = self.settle(1, needle)?;
        Ok(true)
    }

    pub fn click_pos(&mut self, pos: Pos2, label: &str) -> Result<(), StepError> {
        let _ = self.step(click_primary(pos), label)?;
        let _ = self.settle(1, label)?;
        Ok(())
    }

    /// Searches an open ComboBox popup for `needle` (exact or substring), scrolling the popup via
    /// mouse wheel if the option lies below the initial 200 px popup viewport.
    fn scroll_popup_to_find(
        &mut self,
        trig: Rect,
        needle: &str,
        exact: bool,
    ) -> Result<Option<Rect>, StepError> {
        let lookup = |shapes: &[egui::epaint::ClippedShape]| {
            if exact {
                find_visible_text_rect(shapes, needle, true)
            } else {
                find_visible_text_rect_containing(shapes, needle, true)
            }
        };
        if let Some(opt) = lookup(&self.last_shapes) {
            return Ok(Some(opt));
        }
        // Pick a scroll point strictly inside the open ComboBox popup: try below the trigger when
        // there is ample room beneath it, and also above the trigger in case egui flipped a tall
        // ComboBox popup upward near the bottom of the screen/modal.
        let x = trig.center().x.clamp(20.0, self.screen_size.x - 20.0);
        let below_pt = egui::pos2(x, (trig.bottom() + 60.0).min(self.screen_size.y - 20.0));
        let above_pt = egui::pos2(x, (trig.top() - 60.0).max(20.0));
        let scroll_pts = if trig.bottom() + 360.0 > self.screen_size.y && trig.top() > 140.0 {
            [above_pt, below_pt]
        } else {
            [below_pt, above_pt]
        };
        for popup_pt in scroll_pts {
            for (delta_y, steps) in [(-150.0f32, 24usize), (240.0f32, 24usize)] {
                for _ in 0..steps {
                    let _ = self.step(
                        vec![
                            egui::Event::PointerMoved(popup_pt),
                            egui::Event::MouseWheel {
                                unit: egui::MouseWheelUnit::Point,
                                delta: egui::vec2(0.0, delta_y),
                                phase: egui::TouchPhase::Move,
                                source: egui::MouseWheelSource::Unknown,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                        "scroll_combo_popup",
                    )?;
                    let _ = self.settle(1, "scroll_combo_popup_settle")?;
                    if let Some(opt) = lookup(&self.last_shapes) {
                        return Ok(Some(opt));
                    }
                }
            }
        }
        Ok(None)
    }

    /// Opens an `egui::ComboBox` or `menu_button` identified by `trigger_text` (exact match),
    /// renders one popup frame (scrolling if needed), then clicks the last painted matching
    /// `option_text`.
    pub fn select_combo_exact(
        &mut self,
        trigger_text: &str,
        option_text: &str,
    ) -> Result<bool, StepError> {
        let _ = self.settle(1, trigger_text)?;
        let Some(trig) = find_visible_text_rect(&self.last_shapes, trigger_text, false) else {
            return Ok(false);
        };
        let _ = self.step(click_primary(trig.center()), trigger_text)?;
        let _ = self.settle(1, option_text)?;
        let Some(opt) = self.scroll_popup_to_find(trig, option_text, true)? else {
            // Close popup by clicking trigger again (avoid Escape which can close modals).
            let _ = self.step(click_primary(trig.center()), "dismiss_combo")?;
            let _ = self.settle(1, "dismiss_combo")?;
            return Ok(false);
        };
        let _ = self.step(click_primary(opt.center()), option_text)?;
        let _ = self.settle(1, option_text)?;
        Ok(true)
    }

    /// Opens an `egui::ComboBox` identified by `trigger_containing` (substring match), renders one
    /// popup frame (scrolling if needed), then clicks the last painted item containing
    /// `option_containing`.
    pub fn select_combo_containing(
        &mut self,
        trigger_containing: &str,
        option_containing: &str,
    ) -> Result<bool, StepError> {
        let _ = self.settle(1, trigger_containing)?;
        let Some(trig) =
            find_visible_text_rect_containing(&self.last_shapes, trigger_containing, false)
        else {
            return Ok(false);
        };
        let _ = self.step(click_primary(trig.center()), trigger_containing)?;
        let _ = self.settle(1, option_containing)?;
        let Some(opt) = self.scroll_popup_to_find(trig, option_containing, false)? else {
            let _ = self.step(click_primary(trig.center()), "dismiss_combo")?;
            let _ = self.settle(1, "dismiss_combo")?;
            return Ok(false);
        };
        let _ = self.step(click_primary(opt.center()), option_containing)?;
        let _ = self.settle(1, option_containing)?;
        Ok(true)
    }

    /// Opens a combo box located in the same horizontal row to the right of `row_label` (exact),
    /// scrolling the popup if needed, then selects the last visible option containing
    /// `option_containing`.
    pub fn select_row_combo_containing(
        &mut self,
        row_label: &str,
        option_containing: &str,
    ) -> Result<bool, StepError> {
        let _ = self.settle(1, row_label)?;
        let Some(lbl_rect) = find_visible_text_rect(&self.last_shapes, row_label, false) else {
            return Ok(false);
        };
        let Some(val_rect) = find_first_text_right_of(&self.last_shapes, lbl_rect) else {
            return Ok(false);
        };
        let _ = self.step(click_primary(val_rect.center()), row_label)?;
        let _ = self.settle(1, option_containing)?;
        let Some(opt) = self.scroll_popup_to_find(val_rect, option_containing, false)? else {
            let _ = self.step(click_primary(val_rect.center()), "dismiss_row_combo")?;
            let _ = self.settle(1, "dismiss_row_combo")?;
            return Ok(false);
        };
        let _ = self.step(click_primary(opt.center()), option_containing)?;
        let _ = self.settle(1, option_containing)?;
        Ok(true)
    }

    /// Edits a `DragValue` or `TextEdit` widget located on the same row to the right of `row_label`
    /// by clicking it, selecting all, typing `new_value`, and pressing Enter.
    pub fn edit_row_value(&mut self, row_label: &str, new_value: &str) -> Result<bool, StepError> {
        let _ = self.settle(1, row_label)?;
        let Some(lbl_rect) = find_visible_text_rect(&self.last_shapes, row_label, false) else {
            return Ok(false);
        };
        let Some(val_rect) = find_first_text_right_of(&self.last_shapes, lbl_rect) else {
            return Ok(false);
        };
        // Click once to enter text edit mode on DragValue / focus TextEdit.
        let _ = self.step(click_primary(val_rect.center()), row_label)?;
        let _ = self.step(
            vec![
                key_press(egui::Key::A, egui::Modifiers::COMMAND),
                key_press(egui::Key::Backspace, egui::Modifiers::NONE),
                egui::Event::Text(new_value.to_string()),
                key_press(egui::Key::Enter, egui::Modifiers::NONE),
            ],
            row_label,
        )?;
        let _ = self.settle(1, row_label)?;
        Ok(true)
    }

    /// Clicks the button/widget on the same horizontal row to the right of `row_label` whose text
    /// matches `btn_text` (exact).
    pub fn click_right_of_row_exact(
        &mut self,
        row_label: &str,
        btn_text: &str,
    ) -> Result<bool, StepError> {
        let _ = self.settle(1, row_label)?;
        let Some(lbl_rect) = find_visible_text_rect(&self.last_shapes, row_label, false) else {
            return Ok(false);
        };
        let Some(btn_rect) = find_text_right_of_matching(&self.last_shapes, lbl_rect, btn_text)
        else {
            return Ok(false);
        };
        let _ = self.step(click_primary(btn_rect.center()), btn_text)?;
        let _ = self.settle(1, btn_text)?;
        Ok(true)
    }

    /// Right-clicks a row containing `row_needle` and clicks a context menu item matching
    /// `menu_item_exact`.
    pub fn context_menu_click(
        &mut self,
        row_needle: &str,
        menu_item_exact: &str,
    ) -> Result<bool, StepError> {
        let _ = self.settle(1, row_needle)?;
        let Some(row_rect) =
            find_visible_text_rect_containing(&self.last_shapes, row_needle, false)
        else {
            return Ok(false);
        };
        let _ = self.step(
            click_btn(row_rect.center(), egui::PointerButton::Secondary),
            row_needle,
        )?;
        let _ = self.settle(1, menu_item_exact)?;
        let Some(item_rect) = find_visible_text_rect(&self.last_shapes, menu_item_exact, true)
        else {
            let _ = self.step(
                vec![key_press(egui::Key::Escape, egui::Modifiers::NONE)],
                "dismiss_ctx_menu",
            )?;
            return Ok(false);
        };
        let _ = self.step(click_primary(item_rect.center()), menu_item_exact)?;
        let _ = self.settle(1, menu_item_exact)?;
        Ok(true)
    }

    /// Right-clicks a row containing `row_needle`, hovers `submenu_exact`, and clicks `item_exact`.
    pub fn context_submenu_click(
        &mut self,
        row_needle: &str,
        submenu_exact: &str,
        item_exact: &str,
    ) -> Result<bool, StepError> {
        let _ = self.settle(1, row_needle)?;
        let Some(row_rect) =
            find_visible_text_rect_containing(&self.last_shapes, row_needle, false)
        else {
            return Ok(false);
        };
        let _ = self.step(
            click_btn(row_rect.center(), egui::PointerButton::Secondary),
            row_needle,
        )?;
        let _ = self.settle(1, submenu_exact)?;
        let Some(sub_rect) = find_visible_text_rect(&self.last_shapes, submenu_exact, true) else {
            let _ = self.step(
                vec![key_press(egui::Key::Escape, egui::Modifiers::NONE)],
                "dismiss_ctx_sub",
            )?;
            return Ok(false);
        };
        let _ = self.step(
            vec![egui::Event::PointerMoved(sub_rect.center())],
            submenu_exact,
        )?;
        let _ = self.settle(1, item_exact)?;
        let Some(item_rect) = find_visible_text_rect(&self.last_shapes, item_exact, true) else {
            let _ = self.step(
                vec![key_press(egui::Key::Escape, egui::Modifiers::NONE)],
                "dismiss_ctx_sub_item",
            )?;
            return Ok(false);
        };
        let _ = self.step(click_primary(item_rect.center()), item_exact)?;
        let _ = self.settle(1, item_exact)?;
        Ok(true)
    }

    /// Right-clicks a row containing `row_needle`, hovers `sub1`, then hovers `sub2`, then clicks
    /// `item_exact` (3-level nested Project Browser context menu).
    pub fn context_submenu2_click(
        &mut self,
        row_needle: &str,
        sub1: &str,
        sub2: &str,
        item_exact: &str,
    ) -> Result<bool, StepError> {
        let _ = self.settle(1, row_needle)?;
        let Some(row_rect) =
            find_visible_text_rect_containing(&self.last_shapes, row_needle, false)
        else {
            return Ok(false);
        };
        let _ = self.step(
            click_btn(row_rect.center(), egui::PointerButton::Secondary),
            row_needle,
        )?;
        let _ = self.settle(1, sub1)?;
        let Some(s1_rect) = find_visible_text_rect(&self.last_shapes, sub1, true) else {
            let _ = self.step(
                vec![key_press(egui::Key::Escape, egui::Modifiers::NONE)],
                "dismiss_ctx_sub1",
            )?;
            return Ok(false);
        };
        let _ = self.step(vec![egui::Event::PointerMoved(s1_rect.center())], sub1)?;
        let _ = self.settle(1, sub2)?;
        let Some(s2_rect) = find_visible_text_rect(&self.last_shapes, sub2, true) else {
            let _ = self.step(
                vec![key_press(egui::Key::Escape, egui::Modifiers::NONE)],
                "dismiss_ctx_sub2",
            )?;
            return Ok(false);
        };
        let _ = self.step(vec![egui::Event::PointerMoved(s2_rect.center())], sub2)?;
        let _ = self.settle(1, item_exact)?;
        let Some(item_rect) = find_visible_text_rect(&self.last_shapes, item_exact, true) else {
            let _ = self.step(
                vec![key_press(egui::Key::Escape, egui::Modifiers::NONE)],
                "dismiss_ctx_sub2_item",
            )?;
            return Ok(false);
        };
        let _ = self.step(click_primary(item_rect.center()), item_exact)?;
        let _ = self.settle(1, item_exact)?;
        Ok(true)
    }
}

// ── Shape Query Helpers ──────────────────────────────────────────────────────────────────────────

pub(super) fn find_visible_text_rect(
    shapes: &[egui::epaint::ClippedShape],
    needle: &str,
    take_last: bool,
) -> Option<Rect> {
    fn visit(shape: &egui::Shape, clip: Rect, needle: &str, out: &mut Vec<Rect>) {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == needle => {
                let r = t.visual_bounding_rect();
                if r.is_positive() && clip.intersects(r) {
                    out.push(r);
                }
            }
            egui::Shape::Vec(v) => {
                for s in v {
                    visit(s, clip, needle, out);
                }
            }
            _ => {}
        }
    }
    let mut hits = Vec::new();
    for cs in shapes {
        visit(&cs.shape, cs.clip_rect, needle, &mut hits);
    }
    if take_last {
        hits.pop()
    } else {
        hits.into_iter().next()
    }
}

pub(super) fn find_visible_text_rect_containing(
    shapes: &[egui::epaint::ClippedShape],
    needle: &str,
    take_last: bool,
) -> Option<Rect> {
    fn visit(shape: &egui::Shape, clip: Rect, needle: &str, out: &mut Vec<Rect>) {
        match shape {
            egui::Shape::Text(t) if t.galley.text().contains(needle) => {
                let r = t.visual_bounding_rect();
                if r.is_positive() && clip.intersects(r) {
                    out.push(r);
                }
            }
            egui::Shape::Vec(v) => {
                for s in v {
                    visit(s, clip, needle, out);
                }
            }
            _ => {}
        }
    }
    let mut hits = Vec::new();
    for cs in shapes {
        visit(&cs.shape, cs.clip_rect, needle, &mut hits);
    }
    if take_last {
        hits.pop()
    } else {
        hits.into_iter().next()
    }
}

pub(super) fn find_first_text_right_of(
    shapes: &[egui::epaint::ClippedShape],
    anchor: Rect,
) -> Option<Rect> {
    fn visit(shape: &egui::Shape, clip: Rect, anchor: Rect, out: &mut Vec<Rect>) {
        match shape {
            egui::Shape::Text(t) => {
                let r = t.visual_bounding_rect();
                if r.is_positive()
                    && clip.intersects(r)
                    && r.left() > anchor.right() + 4.0
                    && (r.center().y - anchor.center().y).abs() <= 12.0
                {
                    out.push(r);
                }
            }
            egui::Shape::Vec(v) => {
                for s in v {
                    visit(s, clip, anchor, out);
                }
            }
            _ => {}
        }
    }
    let mut hits = Vec::new();
    for cs in shapes {
        visit(&cs.shape, cs.clip_rect, anchor, &mut hits);
    }
    hits.sort_by(|a, b| a.left().total_cmp(&b.left()));
    hits.into_iter().next()
}

pub(super) fn find_text_right_of_matching(
    shapes: &[egui::epaint::ClippedShape],
    anchor: Rect,
    needle: &str,
) -> Option<Rect> {
    fn visit(shape: &egui::Shape, clip: Rect, anchor: Rect, needle: &str, out: &mut Vec<Rect>) {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == needle => {
                let r = t.visual_bounding_rect();
                if r.is_positive()
                    && clip.intersects(r)
                    && r.left() > anchor.right() + 2.0
                    && (r.center().y - anchor.center().y).abs() <= 14.0
                {
                    out.push(r);
                }
            }
            egui::Shape::Vec(v) => {
                for s in v {
                    visit(s, clip, anchor, needle, out);
                }
            }
            _ => {}
        }
    }
    let mut hits = Vec::new();
    for cs in shapes {
        visit(&cs.shape, cs.clip_rect, anchor, needle, &mut hits);
    }
    hits.sort_by(|a, b| a.left().total_cmp(&b.left()));
    hits.into_iter().next()
}

/// Imports a real parametric STEP plate solid (with planar faces, straight edges, and cylindrical
/// through-holes) into `app` via a temp file that is immediately cleaned up.
pub(super) fn import_plate_step_into_app(
    app: &mut ChipCutterApp,
    tag: &str,
) -> Result<CadDocument, StepError> {
    let seq = TMP_SEQ_R3.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "chip_bdd_r3_{tag}_{}_{seq}.step",
        std::process::id()
    ));
    let step_txt = sample_machined_plate_step()
        .map_err(|e| StepError::Execution(format!("generate sample STEP plate: {e}")))?;
    std::fs::write(&path, step_txt)
        .map_err(|e| StepError::Execution(format!("write temp STEP file: {e}")))?;
    let res = app.import_step_headless(&path);
    let _ = std::fs::remove_file(&path);
    res.map_err(|e| StepError::Execution(format!("import_step_headless failed: {e}")))
}
