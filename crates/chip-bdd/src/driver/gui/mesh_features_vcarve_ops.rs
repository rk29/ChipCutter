//! Phase 52 (`p52-m5`) `GuiDriver` implementations exercising headless `ChipCutterApp` STL import
//! and real rendered `WorkspacePane::Inspector` Entity Inspector frames (zero `.project_mut()`,
//! zero `in_process` delegation).

use std::collections::BTreeMap;

use chip_cad::MeshUnitKind;
use chip_gui::{WorkspacePane, panels::InspectorFocus};
use chip_project::ProjectDocument;

use super::GuiDriver;
use crate::{
    builders::gui_harness::{collect_texts, find_exotic_glyph_violations, pump_ui_frame},
    driver::{
        TempWorkspacePool,
        mesh_features_vcarve_types::{
            MeshFeaturesVcarveOutcome, MeshFeaturesVcarveRequest, summarize_cad_doc_25d_features,
        },
    },
    registry::StepError,
};

const INSPECTOR_SCREEN: egui::Vec2 = egui::vec2(480.0, 960.0);
const STABILITY_FRAMES: usize = 10;

fn collect_texts_and_bounds(shapes: &[egui::epaint::ClippedShape]) -> (Vec<String>, egui::Rect) {
    fn visit(shape: &egui::Shape, bounds: &mut egui::Rect) {
        match shape {
            egui::Shape::Text(ts) => {
                *bounds = bounds.union(ts.visual_bounding_rect());
            }
            egui::Shape::Vec(v) => {
                for s in v {
                    visit(s, bounds);
                }
            }
            _ => {}
        }
    }
    let mut texts = Vec::new();
    let mut bounds = egui::Rect::NOTHING;
    for cs in shapes {
        collect_texts(&cs.shape, &mut texts);
        visit(&cs.shape, &mut bounds);
    }
    (texts, bounds)
}

impl GuiDriver {
    pub(super) fn p52_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        _model_files: &BTreeMap<String, Vec<u8>>,
        req: MeshFeaturesVcarveRequest,
    ) -> Result<MeshFeaturesVcarveOutcome, StepError> {
        match req {
            MeshFeaturesVcarveRequest::ImportPrismaticStl {
                file_name,
                stl_bytes,
            } => {
                let dir = self.workspaces.alloc_dir("bdd_gui_p52_stl")?;
                let stl_path = TempWorkspacePool::write_file(&dir, &file_name, &stl_bytes)?;
                let cad_doc = self
                    .app
                    .import_mesh_headless(&stl_path, Some(MeshUnitKind::Millimeter))
                    .map_err(|e| {
                        StepError::Execution(format!("GUI import STL '{file_name}': {e}"))
                    })?;
                *project = self.app.project().clone();
                Ok(MeshFeaturesVcarveOutcome::PrismaticStlImported {
                    cad_doc: Box::new(cad_doc),
                })
            }
            MeshFeaturesVcarveRequest::InspectImportedMeshSummary {
                file_name,
                stl_bytes,
            } => {
                if self.app.effective_cad_doc_and_rev().is_none() {
                    let dir = self.workspaces.alloc_dir("bdd_gui_p52_insp")?;
                    let stl_path = TempWorkspacePool::write_file(&dir, &file_name, &stl_bytes)?;
                    let _ = self
                        .app
                        .import_mesh_headless(&stl_path, Some(MeshUnitKind::Millimeter))
                        .map_err(|e| {
                            StepError::Execution(format!("GUI import STL '{file_name}': {e}"))
                        })?;
                }

                self.app.set_inspector_focus(InspectorFocus::CadEntity);
                let mut settled_bounds: Option<egui::Rect> = None;
                let mut last_texts = Vec::new();
                for frame in 0..STABILITY_FRAMES {
                    let t = 0.1 + (frame as f64) * 0.016;
                    let shapes = pump_ui_frame(&self.ctx, INSPECTOR_SCREEN, t, vec![], |ui| {
                        self.app
                            .render_headless_single_pane(ui, WorkspacePane::Inspector);
                    });
                    let (texts, bounds) = collect_texts_and_bounds(&shapes);
                    if frame >= 2 {
                        if let Some(base) = settled_bounds {
                            if (bounds.width() - base.width()).abs() > 1.0
                                || (bounds.height() - base.height()).abs() > 1.0
                            {
                                return Err(StepError::Assertion(format!(
                                    "GUI Entity Inspector layout drifted on frame {frame}: {:?} vs {:?}",
                                    bounds.size(),
                                    base.size()
                                )));
                            }
                        } else {
                            settled_bounds = Some(bounds);
                        }
                    }
                    if frame + 1 == STABILITY_FRAMES {
                        last_texts = texts;
                    }
                }

                let glyph_violations = find_exotic_glyph_violations(&last_texts);
                if !glyph_violations.is_empty() {
                    return Err(StepError::Assertion(format!(
                        "GUI Entity Inspector rendered forbidden exotic glyphs: {glyph_violations:?}"
                    )));
                }

                let joined = last_texts.join("\n");
                for expected_label in [
                    "Extracted 2.5D Features",
                    "Planar Faces:",
                    "Internal Holes:",
                    "External Bosses:",
                    "Selectable Edges:",
                ] {
                    if !joined.contains(expected_label) {
                        return Err(StepError::Assertion(format!(
                            "GUI Entity Inspector missing expected 2.5D section label '{expected_label}' in rendered output:\n{joined}"
                        )));
                    }
                }

                let (doc, _) = self.app.effective_cad_doc_and_rev().ok_or_else(|| {
                    StepError::Execution(
                        "GUI app has no active CAD document after STL import".into(),
                    )
                })?;
                let mut summary = summarize_cad_doc_25d_features(doc);
                summary.inspector_rendered_text = Some(joined);
                Ok(MeshFeaturesVcarveOutcome::MeshFeatureSummary(summary))
            }
        }
    }
}
