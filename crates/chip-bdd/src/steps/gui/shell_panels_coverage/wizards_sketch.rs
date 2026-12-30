//! Step bindings and pure read-only verifiers for
//! `behavior/gui/workholding_wizards_and_sketch_editor.feature`.

use super::dispatch_r4;
use crate::{
    builders::gui_harness::verify_modal_stability_report,
    driver::{
        GuiR4ImportModalsCapture, GuiR4SketchEditorCapture, GuiR4WorkholdingWizardCapture,
        GuiShellPanelsRequest as Req,
    },
    registry::{StepError, StepRegistry},
    steps::params::{ImportDialogFormatParam, WorkholdingWizardKind},
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given_param(
        "the {wizard:WorkholdingWizardKind} workholding wizard has been applied to the project",
        |w: &mut BddWorld, wizard: WorkholdingWizardKind| {
            dispatch_r4(w, Req::WorkholdingWizardApply(wizard))?;
            w.gui_state.inspectors_modals.undo_hook = Some(undo_r4_workholding_wizard);
            Ok(())
        },
    );
    reg.when_param(
        "I open, configure, and apply the {wizard:WorkholdingWizardKind} workholding wizard",
        |w: &mut BddWorld, wizard: WorkholdingWizardKind| {
            dispatch_r4(w, Req::WorkholdingWizardApply(wizard))
        },
    );
    reg.when(
        "I inspect all 9 sketch entity editors, toggle controls, and invoke Look At Sketch",
        |w| dispatch_r4(w, Req::SketchEditorEntitiesAndControls),
    );
    reg.when(
        "I add 6 quick sketch primitives and create 5 quick CAM operations in the Sketch Inspector",
        |w| dispatch_r4(w, Req::SketchEditorQuickPrimitivesAndOps),
    );
    reg.when_param(
        "I preview and commit a {format:ImportDialogFormatParam} asset in its import modal",
        |w: &mut BddWorld, format: ImportDialogFormatParam| {
            dispatch_r4(w, Req::ImportModalPreviewSingle(format))
        },
    );

    reg.then_param(
        "the {wizard:WorkholdingWizardKind} workholding wizard stays within 1 px drift across 10 frames, renders its preview banner, adds setups, and closes",
        |w: &mut BddWorld, wizard: WorkholdingWizardKind| {
            let cap = require_state!(w.gui_state.shell_panels_r4.workholding_wizard.as_ref());
            verify_r4_workholding_wizard_apply(cap, wizard)
        },
    );
    reg.then_param(
        "undoing the {wizard:WorkholdingWizardKind} workholding wizard restores the setup count prior to apply",
        |w: &mut BddWorld, wizard: WorkholdingWizardKind| {
            let cap = require_state!(w.gui_state.shell_panels_r4.workholding_wizard.as_ref());
            verify_r4_workholding_wizard_undo(cap, wizard)
        },
    );
    reg.then(
        "all 9 sketch entity editors and 2 typography modes render",
        then_slot!(gui_state.shell_panels_r4.sketch_editor => verify_r4_sketch_entity_editors_rendered),
    );
    reg.then(
        "sketch snap grid, construction role, and Look At Sketch update",
        then_slot!(gui_state.shell_panels_r4.sketch_editor => verify_r4_sketch_controls_toggled),
    );
    reg.then(
        "the Sketch Inspector renders with 0 exotic glyphs",
        then_slot!(gui_state.shell_panels_r4.sketch_editor => verify_r4_sketch_editor_glyphs),
    );
    reg.then(
        "at least 5 quick sketch primitives and 5 quick operations are added",
        then_slot!(gui_state.shell_panels_r4.sketch_editor => verify_r4_sketch_quick_items_added),
    );
    reg.then(
        "rebuilt sketch regions are non-empty",
        then_slot!(gui_state.shell_panels_r4.sketch_editor => verify_r4_sketch_regions_non_empty),
    );
    reg.then(
        "quick sketch authoring renders with 0 exotic glyphs",
        then_slot!(gui_state.shell_panels_r4.sketch_editor => verify_r4_sketch_quick_glyphs),
    );
    reg.then_param(
        "the {format:ImportDialogFormatParam} import modal stays within 1 px drift across 10 frames, previews metadata, and commits imported geometry",
        |w: &mut BddWorld, format: ImportDialogFormatParam| {
            let cap = require_state!(w.gui_state.shell_panels_r4.import_modals.as_ref());
            verify_r4_import_modal_single(cap, format)
        },
    );
}

fn undo_r4_workholding_wizard(world: &mut BddWorld) -> Result<(), StepError> {
    let app = require_state!(world.gui_state.app.as_mut(), "open desktop workspace app");
    let _ = app.undo_headless();
    let setups_after_undo = app.project().setups.len();
    if let Some(cap) = world.gui_state.shell_panels_r4.workholding_wizard.as_mut() {
        cap.setups_after_undo = setups_after_undo;
    }
    Ok(())
}

// ── Pure Verifiers (public for negative unit tests) ──────────────────────────────────────────────

define_capture_verifiers! {
    pub fn verify_r4_sketch_entity_editors_rendered(cap: &GuiR4SketchEditorCapture) =>
        cap.entity_kinds_rendered >= 9 && cap.text_typography_modes_rendered >= 2,
        "incomplete sketch entity editor coverage: entity_kinds={} typography_modes={}",
        cap.entity_kinds_rendered, cap.text_typography_modes_rendered;
    pub fn verify_r4_sketch_controls_toggled(cap: &GuiR4SketchEditorCapture) =>
        cap.snap_grid_toggled
            && cap.construction_role_toggled
            && cap.sub_layer_edited
            && cap.look_at_sketch_triggered,
        "sketch entity/control edits failed: {cap:?}";
    pub fn verify_r4_sketch_editor_glyphs(cap: &GuiR4SketchEditorCapture) =>
        cap.frames_audited >= 9 && cap.exotic_glyph_violations.is_empty(),
        "sketch inspector ASCII/frame audit failed: frames={} glyphs={:?}",
        cap.frames_audited, cap.exotic_glyph_violations;
    pub fn verify_r4_sketch_quick_items_added(cap: &GuiR4SketchEditorCapture) =>
        cap.quick_primitives_added >= 5 && cap.quick_ops_created >= 5,
        "sketch quick primitives/ops count failed: quick_prims={} quick_ops={}",
        cap.quick_primitives_added, cap.quick_ops_created;
    pub fn verify_r4_sketch_regions_non_empty(cap: &GuiR4SketchEditorCapture) =>
        cap.regions_rebuilt_non_empty, "rebuilt sketch regions were empty";
    pub fn verify_r4_sketch_quick_glyphs(cap: &GuiR4SketchEditorCapture) =>
        cap.frames_audited >= 10 && cap.exotic_glyph_violations.is_empty(),
        "quick sketch authoring ASCII/frame audit failed: frames={} glyphs={:?}",
        cap.frames_audited, cap.exotic_glyph_violations;
}

define_composite_verifiers! {
    #[cfg(test)]
    pub fn verify_r4_sketch_editor_entities_and_controls(cap: &GuiR4SketchEditorCapture) => [
        verify_r4_sketch_entity_editors_rendered,
        verify_r4_sketch_controls_toggled,
        verify_r4_sketch_editor_glyphs,
    ];
    #[cfg(test)]
    pub fn verify_r4_sketch_editor_quick_primitives_and_ops(cap: &GuiR4SketchEditorCapture) => [
        verify_r4_sketch_quick_items_added,
        verify_r4_sketch_regions_non_empty,
        verify_r4_sketch_quick_glyphs,
    ];
    #[cfg(test)]
    pub fn verify_r4_sketch_editor(cap: &GuiR4SketchEditorCapture) => [
        verify_r4_sketch_editor_entities_and_controls,
        verify_r4_sketch_quick_items_added,
        verify_r4_sketch_regions_non_empty,
    ];
}

pub fn verify_r4_workholding_wizard_apply(
    cap: &GuiR4WorkholdingWizardCapture,
    expected_wizard: WorkholdingWizardKind,
) -> Result<(), StepError> {
    ensure_step!(
        cap.wizard == expected_wizard,
        "wizard kind mismatch: expected {expected_wizard:?}, got {:?}",
        cap.wizard
    );
    let rep = require_step!(
        cap.modal_stability.as_ref(),
        "missing workholding wizard modal stability report"
    );
    verify_modal_stability_report("Workholding Wizard", rep)?;
    ensure_step!(
        cap.preview_banner_rendered
            && cap.modal_closed_on_apply
            && cap.setups_after_apply > cap.setups_before
            && cap.fixtures_or_sketches_added,
        "workholding wizard {:?} apply failed: {cap:?}",
        cap.wizard
    );
    Ok(())
}

pub fn verify_r4_workholding_wizard_undo(
    cap: &GuiR4WorkholdingWizardCapture,
    expected_wizard: WorkholdingWizardKind,
) -> Result<(), StepError> {
    ensure_step!(
        cap.wizard == expected_wizard
            && cap.setups_after_apply > cap.setups_before
            && cap.setups_after_undo == cap.setups_before,
        "workholding wizard {:?} Undo failed: before={} apply={} undo={}",
        cap.wizard,
        cap.setups_before,
        cap.setups_after_apply,
        cap.setups_after_undo
    );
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

pub fn verify_r4_import_modal_single(
    cap: &GuiR4ImportModalsCapture,
    format: ImportDialogFormatParam,
) -> Result<(), StepError> {
    match format {
        ImportDialogFormatParam::Vector => {
            let rep = require_step!(
                cap.vector_modal_stability.as_ref(),
                "missing Vector Import modal stability report"
            );
            verify_modal_stability_report("Vector Import Modal", rep)?;
            ensure_step!(
                cap.vector_layers_previewed && cap.vector_imported_sketch_count != 0,
                "vector import modal commit failed: {cap:?}"
            );
        }
        ImportDialogFormatParam::Mesh => {
            let rep = require_step!(
                cap.mesh_modal_stability.as_ref(),
                "missing Mesh Import modal stability report"
            );
            verify_modal_stability_report("Mesh Import Modal", rep)?;
            ensure_step!(
                cap.mesh_units_and_up_axis_previewed && cap.mesh_imported_triangle_count != 0,
                "mesh import modal commit failed: {cap:?}"
            );
        }
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r4_import_modals(cap: &GuiR4ImportModalsCapture) -> Result<(), StepError> {
    verify_r4_import_modal_single(cap, ImportDialogFormatParam::Vector)?;
    verify_r4_import_modal_single(cap, ImportDialogFormatParam::Mesh)
}
