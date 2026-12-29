//! Sketch Inspector and interactive sketch authoring BDD steps.

use chip_gui::{
    WorkspacePane,
    panels::{InspectorFocus, SketchAuthorTool, ViewportPickMode},
};
use chip_math::{DVec3, ParamLength, Ray3};
use chip_project::ProjectDocument;
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};

use super::{SketchAuthoringCapture, next_frame_time, require_app_and_ctx};
use crate::{
    builders::gui_harness::pump_panel_and_assert_ascii_glyphs, registry::StepError, world::BddWorld,
};

// ── Sketch Inspector & Interactive Authoring ─────────────────────────────────────────

fn install_sketch_project_for_inspector(world: &mut BddWorld) -> Result<usize, StepError> {
    let project_from_browser = world.project_doc().cloned().unwrap_or_else(|| {
        let mut p = ProjectDocument::new("Sketch Authoring Job");
        let mut sk = SketchLayer::new("sk_auth", "Authoring Sketch", "setup_1");
        sk.entities.push(SketchEntityEntry {
            id: "ent_0".to_string(),
            name: "Initial Circle".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::new_circle(
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(16.0),
            ),
        });
        p.sketches.push(sk);
        p
    });
    let sketch_idx = world
        .browser_hover
        .as_ref()
        .map_or(0, |b| b.sketch_idx)
        .min(project_from_browser.sketches.len().saturating_sub(1));

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.install_headless_project_only(project_from_browser, None, 0);
    app.set_inspector_focus(InspectorFocus::Sketch { sketch_idx });
    app.set_selected_sketch_entity_idx(Some(0));
    Ok(sketch_idx)
}

pub(super) fn when_author_snapped_sketch_entities(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_author_snapped_sketch_entities")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let sketch_idx = install_sketch_project_for_inspector(world)?;

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.set_sketch_snap_grid_mm(Some(5.0));

    let initial_entity_count = app.project().sketches[sketch_idx].entities.len();

    let down_ray = |x: f64, y: f64| Ray3 {
        origin: DVec3::new(x, y, 50.0),
        dir: DVec3::new(0.0, 0.0, -1.0),
    };

    type TwoClickToolCase = (SketchAuthorTool, (f64, f64), (f64, f64));
    let two_click_tools: &[TwoClickToolCase] = &[
        (SketchAuthorTool::Rectangle, (19.8, 20.1), (40.2, 34.9)),
        (SketchAuthorTool::Circle, (-15.1, 14.9), (-4.8, 15.2)),
        (SketchAuthorTool::Slot, (0.2, -20.1), (20.1, -19.8)),
        (SketchAuthorTool::Polygon, (-25.2, -15.1), (-14.9, -15.0)),
        (SketchAuthorTool::BoltCircle, (39.9, -10.2), (50.1, -10.0)),
    ];
    for &(tool, p0, p1) in two_click_tools {
        app.set_pick_mode(ViewportPickMode::SketchAuthor { sketch_idx, tool });
        app.trigger_sketch_author_click_headless(
            sketch_idx,
            tool,
            down_ray(p0.0, p0.1),
            0.25,
            true,
            false,
        );
        app.trigger_sketch_author_click_headless(
            sketch_idx,
            tool,
            down_ray(0.5 * (p0.0 + p1.0), 0.5 * (p0.1 + p1.1)),
            0.25,
            false,
            false,
        );
        app.trigger_sketch_author_click_headless(
            sketch_idx,
            tool,
            down_ray(p1.0, p1.1),
            0.25,
            true,
            false,
        );
    }
    app.set_pick_mode(ViewportPickMode::SketchAuthor {
        sketch_idx,
        tool: SketchAuthorTool::PlaceText,
    });
    app.trigger_sketch_author_click_headless(
        sketch_idx,
        SketchAuthorTool::PlaceText,
        down_ray(5.1, 35.2),
        0.25,
        true,
        false,
    );

    let authored_entity_count = app.project().sketches[sketch_idx].entities.len();
    let snapped_coords_aligned =
        app.project().sketches[sketch_idx]
            .entities
            .iter()
            .any(|e| match &e.entity {
                SketchEntity::Rectangle { width, height, .. } => {
                    (width.value_mm - 20.0).abs() < 1e-6 && (height.value_mm - 15.0).abs() < 1e-6
                }
                _ => false,
            });

    let mut inspector_rendered_cleanly = true;
    for ent_idx in 0..authored_entity_count {
        app.set_selected_sketch_entity_idx(Some(ent_idx));
        let texts = pump_panel_and_assert_ascii_glyphs(
            &ctx,
            &format!("sketch_inspector_ent_{ent_idx}"),
            egui::vec2(460.0, 1600.0),
            &mut ft,
            2,
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
        )?;
        if texts.is_empty() {
            inspector_rendered_cleanly = false;
        }
    }

    world.gui_state.inspectors_modals.frame_time = ft;
    world.gui_state.inspectors_modals.sketch_authoring = Some(SketchAuthoringCapture {
        initial_entity_count,
        authored_entity_count,
        snapped_coords_aligned,
        entity_property_edited: false,
        construction_toggled: false,
        inspector_rendered_cleanly,
    });
    Ok(())
}

pub(super) fn when_rename_sketch_entity_in_inspector(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("when_rename_sketch_entity_in_inspector")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let sketch_idx = install_sketch_project_for_inspector(world)?;

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let initial_entity_count = app.project().sketches[sketch_idx].entities.len();
    app.rename_sketch_entity_headless(sketch_idx, 0, "Edited Datum Bore".to_string())
        .map_err(StepError::Execution)?;
    let entity_property_edited = app.project().sketches[sketch_idx]
        .entities
        .first()
        .is_some_and(|e| e.name == "Edited Datum Bore");
    let texts = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "sketch_inspector_after_rename",
        egui::vec2(460.0, 1600.0),
        &mut ft,
        2,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
    )?;

    world.gui_state.inspectors_modals.frame_time = ft;
    world.gui_state.inspectors_modals.sketch_authoring = Some(SketchAuthoringCapture {
        initial_entity_count,
        authored_entity_count: initial_entity_count,
        snapped_coords_aligned: false,
        entity_property_edited,
        construction_toggled: false,
        inspector_rendered_cleanly: !texts.is_empty(),
    });
    Ok(())
}

pub(super) fn when_toggle_sketch_entity_construction(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("when_toggle_sketch_entity_construction")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let sketch_idx = install_sketch_project_for_inspector(world)?;

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let initial_entity_count = app.project().sketches[sketch_idx].entities.len();
    app.set_sketch_entity_construction_headless(sketch_idx, 0, true)
        .map_err(StepError::Execution)?;
    let construction_toggled = app.project().sketches[sketch_idx].entities[0].is_construction;
    let texts = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "sketch_inspector_after_construction",
        egui::vec2(460.0, 1600.0),
        &mut ft,
        2,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
    )?;

    world.gui_state.inspectors_modals.frame_time = ft;
    world.gui_state.inspectors_modals.sketch_authoring = Some(SketchAuthoringCapture {
        initial_entity_count,
        authored_entity_count: initial_entity_count,
        snapped_coords_aligned: false,
        entity_property_edited: false,
        construction_toggled,
        inspector_rendered_cleanly: !texts.is_empty(),
    });
    Ok(())
}

/// Pure read-only verifier for snapped 2D sketch authoring.
pub fn verify_sketch_snapped_authoring(cap: &SketchAuthoringCapture) -> Result<(), StepError> {
    if cap.authored_entity_count < cap.initial_entity_count + 6 {
        return Err(StepError::Assertion(format!(
            "expected >= 6 interactively authored sketch entities, initial={}, authored={}",
            cap.initial_entity_count, cap.authored_entity_count
        )));
    }
    if !cap.snapped_coords_aligned || !cap.inspector_rendered_cleanly {
        return Err(StepError::Assertion(format!(
            "Sketch Inspector snapped authoring or render check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Sketch Inspector entity rename.
pub fn verify_sketch_entity_renamed(cap: &SketchAuthoringCapture) -> Result<(), StepError> {
    if !cap.entity_property_edited || !cap.inspector_rendered_cleanly {
        return Err(StepError::Assertion(format!(
            "Sketch Inspector rename check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Sketch Inspector construction toggle.
pub fn verify_sketch_construction_toggled(cap: &SketchAuthoringCapture) -> Result<(), StepError> {
    if !cap.construction_toggled || !cap.inspector_rendered_cleanly {
        return Err(StepError::Assertion(format!(
            "Sketch Inspector construction toggle check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_sketch_authoring_capture(cap: &SketchAuthoringCapture) -> Result<(), StepError> {
    verify_sketch_snapped_authoring(cap)?;
    verify_sketch_entity_renamed(cap)?;
    verify_sketch_construction_toggled(cap)
}

pub(super) fn then_verify_sketch_snapped_authoring(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .sketch_authoring
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketch_authoring".to_string()))?;
    verify_sketch_snapped_authoring(cap)
}

pub(super) fn then_verify_sketch_entity_renamed(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .sketch_authoring
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketch_authoring".to_string()))?;
    verify_sketch_entity_renamed(cap)
}

pub(super) fn then_verify_sketch_construction_toggled(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .sketch_authoring
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketch_authoring".to_string()))?;
    verify_sketch_construction_toggled(cap)
}
