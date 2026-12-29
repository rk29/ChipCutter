//! Step bindings and pure read-only verifiers for
//! `behavior/gui/workholding_wizards_and_sketch_editor.feature`.

use crate::{
    builders::gui_harness::verify_modal_stability_report,
    driver::{
        GuiR4ImportModalsCapture, GuiR4SketchEditorCapture, GuiR4WorkholdingWizardCapture,
        GuiShellPanelsOutcome, GuiShellPanelsRequest,
    },
    registry::{StepError, StepRegistry},
    steps::params::{ImportDialogFormatParam, WorkholdingWizardKind},
    world::BddWorld,
};

use super::dispatch_r4;

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given_param(
        "the {wizard:WorkholdingWizardKind} workholding wizard has been applied to the project",
        given_workholding_wizard_applied,
    );
    reg.when_param(
        "I open, configure, and apply the {wizard:WorkholdingWizardKind} workholding wizard",
        when_run_workholding_wizard_apply,
    );
    reg.when(
        "I inspect all 9 sketch entity editors, toggle controls, and invoke Look At Sketch",
        when_run_sketch_editor_entities_and_controls,
    );
    reg.when(
        "I add 6 quick sketch primitives and create 5 quick CAM operations in the Sketch Inspector",
        when_run_sketch_editor_quick_primitives_and_ops,
    );
    reg.when_param(
        "I preview and commit a {format:ImportDialogFormatParam} asset in its import modal",
        when_run_import_modal_preview_single,
    );

    reg.then_param(
        "the {wizard:WorkholdingWizardKind} workholding wizard stays within 1 px drift across 10 frames, renders its preview banner, adds setups, and closes",
        then_verify_workholding_wizard_apply,
    );
    reg.then_param(
        "undoing the {wizard:WorkholdingWizardKind} workholding wizard restores the setup count prior to apply",
        then_verify_workholding_wizard_undo,
    );
    reg.then(
        "all 9 sketch entity editors and 2 typography modes render",
        then_verify_sketch_entity_editors_rendered,
    );
    reg.then(
        "sketch snap grid, construction role, and Look At Sketch update",
        then_verify_sketch_controls_toggled,
    );
    reg.then(
        "the Sketch Inspector renders with 0 exotic glyphs",
        then_verify_sketch_editor_glyphs,
    );
    reg.then(
        "at least 5 quick sketch primitives and 5 quick operations are added",
        then_verify_sketch_quick_items_added,
    );
    reg.then(
        "rebuilt sketch regions are non-empty",
        then_verify_sketch_regions_non_empty,
    );
    reg.then(
        "quick sketch authoring renders with 0 exotic glyphs",
        then_verify_sketch_quick_glyphs,
    );
    reg.then_param(
        "the {format:ImportDialogFormatParam} import modal stays within 1 px drift across 10 frames, previews metadata, and commits imported geometry",
        then_verify_import_modal_single,
    );
}

// ── Given / When Steps ───────────────────────────────────────────────────────────────────────────

fn undo_r4_workholding_wizard(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;
    let _ = app.undo_headless();
    let setups_after_undo = app.project().setups.len();
    if let Some(cap) = world.gui_state.shell_panels_r4.workholding_wizard.as_mut() {
        cap.setups_after_undo = setups_after_undo;
    }
    Ok(())
}

fn given_workholding_wizard_applied(
    world: &mut BddWorld,
    wizard: WorkholdingWizardKind,
) -> Result<(), StepError> {
    let GuiShellPanelsOutcome::WorkholdingWizard(cap) =
        dispatch_r4(world, GuiShellPanelsRequest::WorkholdingWizardApply(wizard))?
    else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.workholding_wizard = Some(cap);
    world.gui_state.inspectors_modals.undo_hook = Some(undo_r4_workholding_wizard);
    Ok(())
}

fn when_run_workholding_wizard_apply(
    world: &mut BddWorld,
    wizard: WorkholdingWizardKind,
) -> Result<(), StepError> {
    let GuiShellPanelsOutcome::WorkholdingWizard(cap) =
        dispatch_r4(world, GuiShellPanelsRequest::WorkholdingWizardApply(wizard))?
    else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.workholding_wizard = Some(cap);
    Ok(())
}

fn when_run_sketch_editor_entities_and_controls(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiShellPanelsOutcome::SketchEditorAllEntities(cap) = dispatch_r4(
        world,
        GuiShellPanelsRequest::SketchEditorEntitiesAndControls,
    )?
    else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.sketch_editor = Some(cap);
    Ok(())
}

fn when_run_sketch_editor_quick_primitives_and_ops(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiShellPanelsOutcome::SketchEditorAllEntities(cap) = dispatch_r4(
        world,
        GuiShellPanelsRequest::SketchEditorQuickPrimitivesAndOps,
    )?
    else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.sketch_editor = Some(cap);
    Ok(())
}

fn when_run_import_modal_preview_single(
    world: &mut BddWorld,
    format: ImportDialogFormatParam,
) -> Result<(), StepError> {
    let GuiShellPanelsOutcome::ImportModalsPreview(cap) = dispatch_r4(
        world,
        GuiShellPanelsRequest::ImportModalPreviewSingle(format),
    )?
    else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.import_modals = Some(cap);
    Ok(())
}

// ── Pure Verifiers (public for negative unit tests) ──────────────────────────────────────────────

pub fn verify_r4_workholding_wizard_apply(
    cap: &GuiR4WorkholdingWizardCapture,
    expected_wizard: WorkholdingWizardKind,
) -> Result<(), StepError> {
    if cap.wizard != expected_wizard {
        return Err(StepError::Assertion(format!(
            "wizard kind mismatch: expected {expected_wizard:?}, got {:?}",
            cap.wizard
        )));
    }
    let rep = cap.modal_stability.as_ref().ok_or_else(|| {
        StepError::Assertion("missing workholding wizard modal stability report".to_string())
    })?;
    verify_modal_stability_report("Workholding Wizard", rep)?;
    if !cap.preview_banner_rendered
        || !cap.modal_closed_on_apply
        || cap.setups_after_apply <= cap.setups_before
        || !cap.fixtures_or_sketches_added
    {
        return Err(StepError::Assertion(format!(
            "workholding wizard {:?} apply failed: preview={} closed={} setups={}->{} added_items={}",
            cap.wizard,
            cap.preview_banner_rendered,
            cap.modal_closed_on_apply,
            cap.setups_before,
            cap.setups_after_apply,
            cap.fixtures_or_sketches_added
        )));
    }
    Ok(())
}

pub fn verify_r4_workholding_wizard_undo(
    cap: &GuiR4WorkholdingWizardCapture,
    expected_wizard: WorkholdingWizardKind,
) -> Result<(), StepError> {
    if cap.wizard != expected_wizard {
        return Err(StepError::Assertion(format!(
            "wizard kind mismatch: expected {expected_wizard:?}, got {:?}",
            cap.wizard
        )));
    }
    if cap.setups_after_apply <= cap.setups_before {
        return Err(StepError::Assertion(format!(
            "workholding wizard {:?} did not add setups before undo: before={} after_apply={}",
            cap.wizard, cap.setups_before, cap.setups_after_apply
        )));
    }
    if cap.setups_after_undo != cap.setups_before {
        return Err(StepError::Assertion(format!(
            "workholding wizard {:?} Undo did not restore setup count: before={} after_undo={}",
            cap.wizard, cap.setups_before, cap.setups_after_undo
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r4_workholding_wizard(
    cap: &GuiR4WorkholdingWizardCapture,
    expected_wizard: WorkholdingWizardKind,
) -> Result<(), StepError> {
    verify_r4_workholding_wizard_apply(cap, expected_wizard)?;
    verify_r4_workholding_wizard_undo(cap, expected_wizard)
}

pub fn verify_r4_sketch_entity_editors_rendered(
    cap: &GuiR4SketchEditorCapture,
) -> Result<(), StepError> {
    if cap.entity_kinds_rendered < 9 || cap.text_typography_modes_rendered < 2 {
        return Err(StepError::Assertion(format!(
            "incomplete sketch entity editor coverage: entity_kinds={} typography_modes={}",
            cap.entity_kinds_rendered, cap.text_typography_modes_rendered
        )));
    }
    Ok(())
}

pub fn verify_r4_sketch_controls_toggled(cap: &GuiR4SketchEditorCapture) -> Result<(), StepError> {
    if !cap.snap_grid_toggled
        || !cap.construction_role_toggled
        || !cap.sub_layer_edited
        || !cap.look_at_sketch_triggered
    {
        return Err(StepError::Assertion(format!(
            "sketch entity/control edits failed: snap={} const={} layer={} look_at={}",
            cap.snap_grid_toggled,
            cap.construction_role_toggled,
            cap.sub_layer_edited,
            cap.look_at_sketch_triggered
        )));
    }
    Ok(())
}

pub fn verify_r4_sketch_editor_glyphs(cap: &GuiR4SketchEditorCapture) -> Result<(), StepError> {
    if cap.frames_audited < 9 || !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "sketch inspector ASCII/frame audit failed: frames={} glyphs={:?}",
            cap.frames_audited, cap.exotic_glyph_violations
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r4_sketch_editor_entities_and_controls(
    cap: &GuiR4SketchEditorCapture,
) -> Result<(), StepError> {
    verify_r4_sketch_entity_editors_rendered(cap)?;
    verify_r4_sketch_controls_toggled(cap)?;
    verify_r4_sketch_editor_glyphs(cap)
}

pub fn verify_r4_sketch_quick_items_added(cap: &GuiR4SketchEditorCapture) -> Result<(), StepError> {
    if cap.quick_primitives_added < 5 || cap.quick_ops_created < 5 {
        return Err(StepError::Assertion(format!(
            "sketch quick primitives/ops count failed: quick_prims={} quick_ops={}",
            cap.quick_primitives_added, cap.quick_ops_created
        )));
    }
    Ok(())
}

pub fn verify_r4_sketch_regions_non_empty(cap: &GuiR4SketchEditorCapture) -> Result<(), StepError> {
    if !cap.regions_rebuilt_non_empty {
        return Err(StepError::Assertion(
            "rebuilt sketch regions were empty".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_r4_sketch_quick_glyphs(cap: &GuiR4SketchEditorCapture) -> Result<(), StepError> {
    if cap.frames_audited < 10 || !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "quick sketch authoring ASCII/frame audit failed: frames={} glyphs={:?}",
            cap.frames_audited, cap.exotic_glyph_violations
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r4_sketch_editor_quick_primitives_and_ops(
    cap: &GuiR4SketchEditorCapture,
) -> Result<(), StepError> {
    verify_r4_sketch_quick_items_added(cap)?;
    verify_r4_sketch_regions_non_empty(cap)?;
    verify_r4_sketch_quick_glyphs(cap)
}

#[cfg(test)]
pub fn verify_r4_sketch_editor(cap: &GuiR4SketchEditorCapture) -> Result<(), StepError> {
    verify_r4_sketch_editor_entities_and_controls(cap)?;
    if cap.quick_primitives_added < 5 || cap.quick_ops_created < 5 || !cap.regions_rebuilt_non_empty
    {
        return Err(StepError::Assertion(format!(
            "sketch quick primitives/ops failed: quick_prims={} quick_ops={} regions={}",
            cap.quick_primitives_added, cap.quick_ops_created, cap.regions_rebuilt_non_empty
        )));
    }
    Ok(())
}

pub fn verify_r4_import_modal_single(
    cap: &GuiR4ImportModalsCapture,
    format: ImportDialogFormatParam,
) -> Result<(), StepError> {
    match format {
        ImportDialogFormatParam::Vector => {
            let vec_rep = cap.vector_modal_stability.as_ref().ok_or_else(|| {
                StepError::Assertion("missing Vector Import modal stability report".to_string())
            })?;
            verify_modal_stability_report("Vector Import Modal", vec_rep)?;
            if !cap.vector_layers_previewed || cap.vector_imported_sketch_count == 0 {
                return Err(StepError::Assertion(format!(
                    "vector import modal commit failed: vec_preview={} vec_sketches={}",
                    cap.vector_layers_previewed, cap.vector_imported_sketch_count
                )));
            }
        }
        ImportDialogFormatParam::Mesh => {
            let mesh_rep = cap.mesh_modal_stability.as_ref().ok_or_else(|| {
                StepError::Assertion("missing Mesh Import modal stability report".to_string())
            })?;
            verify_modal_stability_report("Mesh Import Modal", mesh_rep)?;
            if !cap.mesh_units_and_up_axis_previewed || cap.mesh_imported_triangle_count == 0 {
                return Err(StepError::Assertion(format!(
                    "mesh import modal commit failed: mesh_preview={} mesh_tris={}",
                    cap.mesh_units_and_up_axis_previewed, cap.mesh_imported_triangle_count
                )));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r4_import_modals(cap: &GuiR4ImportModalsCapture) -> Result<(), StepError> {
    verify_r4_import_modal_single(cap, ImportDialogFormatParam::Vector)?;
    verify_r4_import_modal_single(cap, ImportDialogFormatParam::Mesh)
}

// ── Then Steps ───────────────────────────────────────────────────────────────────────────────────

fn then_verify_workholding_wizard_apply(
    world: &mut BddWorld,
    wizard: WorkholdingWizardKind,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .workholding_wizard
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.workholding_wizard".to_string()))?;
    verify_r4_workholding_wizard_apply(cap, wizard)
}

fn then_verify_workholding_wizard_undo(
    world: &mut BddWorld,
    wizard: WorkholdingWizardKind,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .workholding_wizard
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.workholding_wizard".to_string()))?;
    verify_r4_workholding_wizard_undo(cap, wizard)
}

fn require_sketch_editor(world: &BddWorld) -> Result<&GuiR4SketchEditorCapture, StepError> {
    world
        .gui_state
        .shell_panels_r4
        .sketch_editor
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.sketch_editor".to_string()))
}

fn then_verify_sketch_entity_editors_rendered(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_sketch_entity_editors_rendered(require_sketch_editor(world)?)
}

fn then_verify_sketch_controls_toggled(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_sketch_controls_toggled(require_sketch_editor(world)?)
}

fn then_verify_sketch_editor_glyphs(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_sketch_editor_glyphs(require_sketch_editor(world)?)
}

fn then_verify_sketch_quick_items_added(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_sketch_quick_items_added(require_sketch_editor(world)?)
}

fn then_verify_sketch_regions_non_empty(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_sketch_regions_non_empty(require_sketch_editor(world)?)
}

fn then_verify_sketch_quick_glyphs(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_sketch_quick_glyphs(require_sketch_editor(world)?)
}

fn then_verify_import_modal_single(
    world: &mut BddWorld,
    format: ImportDialogFormatParam,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .import_modals
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.import_modals".to_string()))?;
    verify_r4_import_modal_single(cap, format)
}
