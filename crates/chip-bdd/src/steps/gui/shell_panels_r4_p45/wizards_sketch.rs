//! Step bindings and pure the reusable step-library rule verifiers for
//! `behavior/gui/workholding_wizards_and_sketch_editor.feature`.

use crate::{
    builders::gui_harness::verify_modal_stability_report,
    driver::{
        GuiR4ImportModalsCapture, GuiR4Outcome, GuiR4Request, GuiR4SketchEditorCapture,
        GuiR4WorkholdingWizardCapture,
    },
    registry::{StepError, StepRegistry},
    steps::params::GuiWorkholdingWizard,
    world::BddWorld,
};

use super::dispatch_r4;

pub(super) fn register(reg: &mut StepRegistry) {
    reg.when_param(
        "I open, configure, and apply the {wizard:GuiWorkholdingWizard} workholding wizard",
        when_run_workholding_wizard,
    );
    reg.when(
        "I edit all 2D sketch primitive types, typography modes, layers, construction flags, and quick operations in the Sketch Inspector",
        when_run_sketch_editor,
    );
    reg.when(
        "I preview and commit a 2D vector drawing and a 3D triangle mesh in their import modals",
        when_run_import_modals,
    );

    reg.then_param(
        "the {wizard:GuiWorkholdingWizard} workholding wizard preview and applied setups are valid, stable, and undoable",
        then_verify_workholding_wizard,
    );
    reg.then(
        "every 2D sketch primitive editor, typography control, snap grid, and quick operation updates regions cleanly",
        then_verify_sketch_editor,
    );
    reg.then(
        "both import modals maintain stable layout and commit the previewed sketch and 3D mesh into the workspace",
        then_verify_import_modals,
    );
}

// ── When Steps ───────────────────────────────────────────────────────────────────────────────────

fn when_run_workholding_wizard(
    world: &mut BddWorld,
    wizard: GuiWorkholdingWizard,
) -> Result<(), StepError> {
    let GuiR4Outcome::WorkholdingWizard(cap) =
        dispatch_r4(world, GuiR4Request::WorkholdingWizard(wizard))?
    else {
        return Err(StepError::Execution("unexpected GuiR4Outcome".to_string()));
    };
    world.gui_state.shell_panels_r4.workholding_wizard = Some(cap);
    Ok(())
}

fn when_run_sketch_editor(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiR4Outcome::SketchEditorAllEntities(cap) =
        dispatch_r4(world, GuiR4Request::SketchEditorAllEntities)?
    else {
        return Err(StepError::Execution("unexpected GuiR4Outcome".to_string()));
    };
    world.gui_state.shell_panels_r4.sketch_editor = Some(cap);
    Ok(())
}

fn when_run_import_modals(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiR4Outcome::ImportModalsPreview(cap) =
        dispatch_r4(world, GuiR4Request::ImportModalsPreview)?
    else {
        return Err(StepError::Execution("unexpected GuiR4Outcome".to_string()));
    };
    world.gui_state.shell_panels_r4.import_modals = Some(cap);
    Ok(())
}

// ── Pure Verifiers (public for negative unit tests) ───────────────────────────────────────

pub fn verify_r4_workholding_wizard(
    cap: &GuiR4WorkholdingWizardCapture,
    expected_wizard: GuiWorkholdingWizard,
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
    if cap.setups_after_undo != cap.setups_before {
        return Err(StepError::Assertion(format!(
            "workholding wizard {:?} Undo did not restore setup count: before={} after_undo={}",
            cap.wizard, cap.setups_before, cap.setups_after_undo
        )));
    }
    Ok(())
}

pub fn verify_r4_sketch_editor(cap: &GuiR4SketchEditorCapture) -> Result<(), StepError> {
    if cap.entity_kinds_rendered < 9 || cap.text_typography_modes_rendered < 2 {
        return Err(StepError::Assertion(format!(
            "incomplete sketch entity editor coverage: entity_kinds={} typography_modes={}",
            cap.entity_kinds_rendered, cap.text_typography_modes_rendered
        )));
    }
    if !cap.snap_grid_toggled
        || !cap.construction_role_toggled
        || !cap.sub_layer_edited
        || cap.quick_primitives_added < 5
        || cap.quick_ops_created < 5
        || !cap.look_at_sketch_triggered
        || !cap.regions_rebuilt_non_empty
    {
        return Err(StepError::Assertion(format!(
            "sketch inspector edits failed: snap={} const={} layer={} quick_prims={} quick_ops={} look_at={} regions={}",
            cap.snap_grid_toggled,
            cap.construction_role_toggled,
            cap.sub_layer_edited,
            cap.quick_primitives_added,
            cap.quick_ops_created,
            cap.look_at_sketch_triggered,
            cap.regions_rebuilt_non_empty
        )));
    }
    if cap.frames_audited < 9 || !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "sketch inspector ASCII/frame audit failed: frames={} glyphs={:?}",
            cap.frames_audited, cap.exotic_glyph_violations
        )));
    }
    Ok(())
}

pub fn verify_r4_import_modals(cap: &GuiR4ImportModalsCapture) -> Result<(), StepError> {
    let vec_rep = cap.vector_modal_stability.as_ref().ok_or_else(|| {
        StepError::Assertion("missing Vector Import modal stability report".to_string())
    })?;
    verify_modal_stability_report("Vector Import Modal", vec_rep)?;
    let mesh_rep = cap.mesh_modal_stability.as_ref().ok_or_else(|| {
        StepError::Assertion("missing Mesh Import modal stability report".to_string())
    })?;
    verify_modal_stability_report("Mesh Import Modal", mesh_rep)?;

    if !cap.vector_layers_previewed
        || cap.vector_imported_sketch_count == 0
        || !cap.mesh_units_and_up_axis_previewed
        || cap.mesh_imported_triangle_count == 0
    {
        return Err(StepError::Assertion(format!(
            "import modal commit failed: vec_preview={} vec_sketches={} mesh_preview={} mesh_tris={}",
            cap.vector_layers_previewed,
            cap.vector_imported_sketch_count,
            cap.mesh_units_and_up_axis_previewed,
            cap.mesh_imported_triangle_count
        )));
    }
    Ok(())
}

// ── Then Steps ───────────────────────────────────────────────────────────────────────────────────

fn then_verify_workholding_wizard(
    world: &mut BddWorld,
    wizard: GuiWorkholdingWizard,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .workholding_wizard
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.workholding_wizard".to_string()))?;
    verify_r4_workholding_wizard(cap, wizard)
}

fn then_verify_sketch_editor(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .sketch_editor
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.sketch_editor".to_string()))?;
    verify_r4_sketch_editor(cap)
}

fn then_verify_import_modals(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .import_modals
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.import_modals".to_string()))?;
    verify_r4_import_modals(cap)
}
