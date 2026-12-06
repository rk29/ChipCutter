//! Headless `egui` Project Browser harness and geometry/input helpers.

use std::collections::HashSet;

use chip_cam::{FixtureBody, Operation, OperationKind, OperationStatus, SharedAvoidRegion};
use chip_gui::panels::{
    InspectorFocus, OperationTab, SetupTab, ViewportPickMode,
    browser::{CamBrowserCtx, show_cam_browser},
};
use chip_math::ParamLength;
use chip_project::{ProjectDocument, ToolpathCache, UndoHistory};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::default_starter_tool_library;
use egui::{Pos2, Rect};

use crate::registry::StepError;

// ════════════════════════════════════════════════════════════════════════════════════════════════
// Headless Project Browser Harness & Helpers
// ════════════════════════════════════════════════════════════════════════════════════════════════

pub(super) struct HeadlessBrowser {
    pub(super) ctx: egui::Context,
    pub(super) time: f64,
    pub(super) project: ProjectDocument,
    pub(super) global_tools: chip_tools::ToolLibrary,
    pub(super) history: UndoHistory,
    pub(super) cache: ToolpathCache,
    pub(super) active_setup_idx: usize,
    pub(super) focus: InspectorFocus,
    pub(super) setup_tab: SetupTab,
    pub(super) op_tab: OperationTab,
    pub(super) pick_mode: ViewportPickMode,
    pub(super) hidden: HashSet<String>,
    pub(super) editing_avoid: Option<String>,
    pub(super) sel_ent: Option<usize>,
    pub(super) sel_fix: Option<usize>,
}

impl HeadlessBrowser {
    pub(super) fn new(project: ProjectDocument) -> Self {
        Self {
            ctx: egui::Context::default(),
            time: 1.0,
            project,
            global_tools: default_starter_tool_library(),
            history: UndoHistory::new(64),
            cache: ToolpathCache::new(16),
            active_setup_idx: 0,
            focus: InspectorFocus::Setup { setup_idx: 0 },
            setup_tab: SetupTab::Wcs,
            op_tab: OperationTab::Geometry,
            pick_mode: ViewportPickMode::InspectEntity,
            hidden: HashSet::new(),
            editing_avoid: None,
            sel_ent: None,
            sel_fix: None,
        }
    }

    pub(super) fn step(&mut self, events: Vec<egui::Event>) -> Vec<egui::epaint::ClippedShape> {
        self.time += 0.05;
        let mut out = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(360.0, 1100.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = show_cam_browser(
                        ui,
                        CamBrowserCtx {
                            project: &mut self.project,
                            global_tools: &self.global_tools,
                            active_machine: None,
                            resolved_active_setup: None,
                            history: &mut self.history,
                            toolpath_cache: &self.cache,
                            cad_doc: None,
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
                        },
                    );
                });
            },
        );
        out.textures_delta.clear();
        out.shapes
    }
}

pub(super) fn find_text_rect(shapes: &[egui::epaint::ClippedShape], needle: &str) -> Option<Rect> {
    fn visit(shape: &egui::Shape, needle: &str) -> Option<Rect> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == needle => Some(t.visual_bounding_rect()),
            egui::Shape::Vec(v) => v.iter().find_map(|s| visit(s, needle)),
            _ => None,
        }
    }
    shapes.iter().find_map(|cs| visit(&cs.shape, needle))
}

pub(super) fn find_text_rect_containing(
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

pub(super) fn trailing_widget_clusters(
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

pub(super) fn click_btn(pos: Pos2, button: egui::PointerButton) -> Vec<egui::Event> {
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

pub(super) fn key_press(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

pub(super) struct BrowserProjectSpec<'a> {
    pub(super) project_name: &'a str,
    pub(super) sketch_name: &'a str,
    pub(super) entity_name: &'a str,
    pub(super) avoid_id: &'a str,
    pub(super) avoid_name: &'a str,
    pub(super) setup_name: &'a str,
    pub(super) fixture_name: &'a str,
    pub(super) op_id: &'a str,
    pub(super) op_name: &'a str,
}

pub(super) fn build_browser_project(
    spec: &BrowserProjectSpec<'_>,
) -> Result<ProjectDocument, StepError> {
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
