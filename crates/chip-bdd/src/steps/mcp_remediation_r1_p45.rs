//! Decomposed MCP executor BDD steps for
//! `behavior/automation/mcp_executor_edge_coverage.feature`.
//!
//! Routes 100% through `world.driver.mcp_execute_edge_workflow(...)`. Non-MCP drivers
//! (`InProcess`, `Cli`, `Gui`) return `StepError::NotApplicableToDriver`.

use crate::{
    driver::{
        McpBackplotStockCapture, McpEdgeWorkflowOutcome, McpEdgeWorkflowRequest,
        McpExtendedSimProbesCapture, McpFixtureCatalogEntry, McpProfilesLifecycleCapture,
        McpRotarySetupPoseCapture, McpSketchAuthoringCapture, McpWizardOutcomeEntry,
    },
    registry::{StepError, StepRegistry},
    steps::params::{McpBackplotStockKind, McpFixtureCatalogKind, McpWorkholdingWizardKind},
    world::BddWorld,
};

/// Mutable per-scenario state slot on [`BddWorld`] for `mcp_executor_edge_coverage.feature`.
#[derive(Debug, Clone, Default)]
pub struct McpRemediationR1State {
    pub rotary_pose: Option<McpRotarySetupPoseCapture>,
    pub placed_fixtures: Vec<McpFixtureCatalogEntry>,
    pub wizard_runs: Vec<McpWizardOutcomeEntry>,
    pub sketch_authoring: Option<McpSketchAuthoringCapture>,
    pub profiles_lifecycle: Option<McpProfilesLifecycleCapture>,
    pub backplot_runs: Vec<McpBackplotStockCapture>,
    pub sim_probes: Option<McpExtendedSimProbesCapture>,
    pub last_rejection: Option<(bool, String)>,
}

/// Registers all `mcp_executor_edge_coverage.feature` step bindings on `reg`.
pub fn register(reg: &mut StepRegistry) {
    // ── Rotary, WCS, Poses ───────────────────────────────────────────────────────────────────────
    reg.when(
        "I configure a 4th-axis B-axis rotary setup with cylindrical stock through local automation",
        when_configure_rotary_and_cylinder,
    );
    reg.then(
        "setup inspection reports rotary mode enabled on the Y axis and cylindrical stock bounds",
        then_rotary_and_cylinder_verified,
    );

    reg.when(
        "I configure stock-box and model-box WCS datums through local automation",
        when_configure_wcs_datums,
    );
    reg.then(
        "local automation applies both work coordinate datum modes",
        then_wcs_datums_verified,
    );

    reg.when(
        "I configure rigid setup model and per-part poses through local automation",
        when_configure_rigid_poses,
    );
    reg.then(
        "local automation reports an updated model transform and at least 1 part placement",
        then_rigid_poses_verified,
    );

    reg.when(
        "I submit an invalid rotary axis identifier through local automation",
        when_reject_invalid_rotary_axis,
    );
    reg.then(
        "local automation returns a structured error for the invalid rotary axis",
        then_invalid_rotary_axis_rejected,
    );

    // ── Fixtures ─────────────────────────────────────────────────────────────────────────────────
    reg.when_param(
        "I place a {kind:McpFixtureCatalogKind} fixture through local automation",
        when_place_fixture_catalog,
    );
    reg.then_param(
        "local automation lists the placed {kind:McpFixtureCatalogKind} fixture with geometric telemetry",
        then_single_fixture_verified,
    );

    reg.when(
        "I submit an invalid workholding fixture configuration through local automation",
        when_reject_invalid_fixture,
    );
    reg.then(
        "local automation returns a structured error for the invalid workholding fixture",
        then_last_rejection_observed,
    );

    // ── Workholding Wizards ──────────────────────────────────────────────────────────────────────
    reg.when_param(
        "I run the {wizard:McpWorkholdingWizardKind} workholding wizard through local automation",
        when_run_workholding_wizard,
    );
    reg.then_param(
        "the {wizard:McpWorkholdingWizardKind} workholding wizard creates a second setup with verified geometry and exports",
        then_single_wizard_verified,
    );

    reg.when(
        "I submit an unknown workholding wizard identifier through local automation",
        when_reject_unknown_wizard,
    );
    reg.then(
        "local automation returns a structured error for the unknown workholding wizard",
        then_last_rejection_observed,
    );

    // ── Parametric Sketches ──────────────────────────────────────────────────────────────────────
    reg.when(
        "I author parametric sketch primitives and rebuild regions through local automation",
        when_author_sketch_primitives,
    );
    reg.then(
        "local automation reports all 8 authored sketch entities and at least 1 closed region",
        then_sketch_primitives_verified,
    );

    reg.when(
        "I translate, toggle construction mode on, and remove a sketch entity through local automation",
        when_edit_sketch_entities,
    );
    reg.then(
        "the edited entity moves, toggles construction state, and is removed from the sketch",
        then_sketch_edits_verified,
    );

    // ── Specialty Cutters & Profiles ─────────────────────────────────────────────────────────────
    reg.when(
        "I add and edit specialty cutters through local automation",
        when_manage_specialty_cutters,
    );
    reg.then(
        "all 5 specialty cutters, global cutter inspection, duplicate, and material preset persist",
        then_specialty_cutters_verified,
    );

    reg.when(
        "I clone, edit, and round-trip a custom machine profile through local automation",
        when_manage_custom_machine_profile,
    );
    reg.then(
        "the custom machine profile updates and re-imports under the target ID",
        then_custom_machine_profile_verified,
    );

    reg.when(
        "I clone, edit, and round-trip a custom post profile through local automation",
        when_manage_custom_post_profile,
    );
    reg.then(
        "the custom post profile updates and re-imports with a non-empty ID",
        then_custom_post_profile_verified,
    );

    reg.when(
        "I attempt to edit built-in machine and post profiles through local automation",
        when_reject_builtin_profile_edits,
    );
    reg.then(
        "local automation refuses direct edits to both built-in machine and post profiles",
        then_builtin_profile_edits_refused,
    );

    // ── External G-Code Backplot ─────────────────────────────────────────────────────────────────
    reg.when_param(
        "I verify an external G-code program with {stock:McpBackplotStockKind} stock through local automation",
        when_verify_backplot_stock_kind,
    );
    reg.then_param(
        "local automation passes backplot verification for {stock:McpBackplotStockKind} stock and exports a non-empty stock STL",
        then_single_backplot_verified,
    );

    reg.when(
        "I submit an invalid stock mode to G-code backplot verification through local automation",
        when_reject_invalid_backplot,
    );
    reg.then(
        "local automation returns a structured error for the invalid backplot stock mode",
        then_last_rejection_observed,
    );

    // ── Extended Stock Simulation Probes, Holding Tabs, and STL Export ───────────────────────────
    reg.when(
        "I run stock simulation with ray probes and smooth preview through local automation",
        when_sim_ray_probes_smooth,
    );
    reg.then(
        "local automation reports non-empty ray-probe spans and smooth preview metrics",
        then_sim_ray_probes_smooth_verified,
    );

    reg.when(
        "I run holding-tab bridge verification through local automation",
        when_sim_holding_tabs,
    );
    reg.then(
        "local automation reports at least 1 verified holding tab with passing bridge checks",
        then_sim_holding_tabs_verified,
    );

    reg.when(
        "I export the simulated stock mesh and report through local automation",
        when_sim_export_stock_stl,
    );
    reg.then(
        "local automation writes the stock STL file with positive triangle count and a report file",
        then_sim_export_stock_stl_verified,
    );
}

// ── Helper Dispatch ──────────────────────────────────────────────────────────────────────────────

fn run_edge_workflow<F>(
    world: &mut BddWorld,
    build_req: F,
) -> Result<McpEdgeWorkflowOutcome, StepError>
where
    F: for<'a> FnOnce(
        &'a chip_project::ProjectDocument,
        Option<(&'a str, &'a [u8])>,
    ) -> McpEdgeWorkflowRequest<'a>,
{
    let project_clone = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let owned_model = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.clone(), b.clone()));
    let mb = owned_model
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let req = build_req(&project_clone, mb);
    let outcome = world.driver.mcp_execute_edge_workflow(req)?;
    world.mark_driver_exercised();
    Ok(outcome)
}

// ── When Steps ───────────────────────────────────────────────────────────────────────────────────

fn when_configure_rotary_and_cylinder(world: &mut BddWorld) -> Result<(), StepError> {
    match run_edge_workflow(world, |project, model_bytes| {
        McpEdgeWorkflowRequest::ConfigureRotaryAndCylinderStock {
            project,
            model_bytes,
        }
    })? {
        McpEdgeWorkflowOutcome::RotaryStockWcsPoses(cap) => {
            world.mcp_remediation_r1.rotary_pose = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected outcome: {other:?}"
        ))),
    }
}

fn when_configure_wcs_datums(world: &mut BddWorld) -> Result<(), StepError> {
    match run_edge_workflow(world, |project, model_bytes| {
        McpEdgeWorkflowRequest::ConfigureWcsDatums {
            project,
            model_bytes,
        }
    })? {
        McpEdgeWorkflowOutcome::RotaryStockWcsPoses(cap) => {
            world.mcp_remediation_r1.rotary_pose = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected outcome: {other:?}"
        ))),
    }
}

fn when_configure_rigid_poses(world: &mut BddWorld) -> Result<(), StepError> {
    match run_edge_workflow(world, |project, model_bytes| {
        McpEdgeWorkflowRequest::ConfigureRigidPoses {
            project,
            model_bytes,
        }
    })? {
        McpEdgeWorkflowOutcome::RotaryStockWcsPoses(cap) => {
            world.mcp_remediation_r1.rotary_pose = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected outcome: {other:?}"
        ))),
    }
}

fn when_reject_invalid_rotary_axis(world: &mut BddWorld) -> Result<(), StepError> {
    match run_edge_workflow(world, |project, model_bytes| {
        McpEdgeWorkflowRequest::RejectInvalidRotaryAxis {
            project,
            model_bytes,
        }
    })? {
        McpEdgeWorkflowOutcome::RotaryStockWcsPoses(cap) => {
            world.mcp_remediation_r1.rotary_pose = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected outcome: {other:?}"
        ))),
    }
}

fn when_place_fixture_catalog(
    world: &mut BddWorld,
    kind: McpFixtureCatalogKind,
) -> Result<(), StepError> {
    match run_edge_workflow(world, |project, model_bytes| {
        McpEdgeWorkflowRequest::PlaceFixtureCatalog {
            project,
            model_bytes,
            fixture_kind: kind,
        }
    })? {
        McpEdgeWorkflowOutcome::FixturePlaced(entry) => {
            world.mcp_remediation_r1.placed_fixtures.push(entry);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected outcome: {other:?}"
        ))),
    }
}

fn when_reject_invalid_fixture(world: &mut BddWorld) -> Result<(), StepError> {
    match run_edge_workflow(world, |project, model_bytes| {
        McpEdgeWorkflowRequest::RejectInvalidFixture {
            project,
            model_bytes,
        }
    })? {
        McpEdgeWorkflowOutcome::RejectionObserved { rejected, detail } => {
            world.mcp_remediation_r1.last_rejection = Some((rejected, detail));
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected outcome: {other:?}"
        ))),
    }
}

fn when_run_workholding_wizard(
    world: &mut BddWorld,
    wizard: McpWorkholdingWizardKind,
) -> Result<(), StepError> {
    match run_edge_workflow(world, |project, model_bytes| {
        McpEdgeWorkflowRequest::RunWorkholdingWizard {
            project,
            model_bytes,
            wizard_kind: wizard,
        }
    })? {
        McpEdgeWorkflowOutcome::WizardRan(entry) => {
            world.mcp_remediation_r1.wizard_runs.push(entry);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected outcome: {other:?}"
        ))),
    }
}

fn when_reject_unknown_wizard(world: &mut BddWorld) -> Result<(), StepError> {
    match run_edge_workflow(world, |project, model_bytes| {
        McpEdgeWorkflowRequest::RejectUnknownWizard {
            project,
            model_bytes,
        }
    })? {
        McpEdgeWorkflowOutcome::RejectionObserved { rejected, detail } => {
            world.mcp_remediation_r1.last_rejection = Some((rejected, detail));
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected outcome: {other:?}"
        ))),
    }
}

fn when_author_sketch_primitives(world: &mut BddWorld) -> Result<(), StepError> {
    match run_edge_workflow(world, |project, model_bytes| {
        McpEdgeWorkflowRequest::AuthorSketchPrimitives {
            project,
            model_bytes,
        }
    })? {
        McpEdgeWorkflowOutcome::ParametricSketches(cap) => {
            world.mcp_remediation_r1.sketch_authoring = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected outcome: {other:?}"
        ))),
    }
}

fn when_edit_sketch_entities(world: &mut BddWorld) -> Result<(), StepError> {
    match run_edge_workflow(world, |project, model_bytes| {
        McpEdgeWorkflowRequest::EditSketchEntities {
            project,
            model_bytes,
        }
    })? {
        McpEdgeWorkflowOutcome::ParametricSketches(cap) => {
            world.mcp_remediation_r1.sketch_authoring = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected outcome: {other:?}"
        ))),
    }
}

fn when_manage_specialty_cutters(world: &mut BddWorld) -> Result<(), StepError> {
    match run_edge_workflow(world, |project, model_bytes| {
        McpEdgeWorkflowRequest::ManageSpecialtyCutters {
            project,
            model_bytes,
        }
    })? {
        McpEdgeWorkflowOutcome::ToolsMachinesPosts(cap) => {
            world.mcp_remediation_r1.profiles_lifecycle = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected outcome: {other:?}"
        ))),
    }
}

fn when_manage_custom_machine_profile(world: &mut BddWorld) -> Result<(), StepError> {
    match run_edge_workflow(world, |project, model_bytes| {
        McpEdgeWorkflowRequest::ManageCustomMachineProfile {
            project,
            model_bytes,
        }
    })? {
        McpEdgeWorkflowOutcome::ToolsMachinesPosts(cap) => {
            world.mcp_remediation_r1.profiles_lifecycle = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected outcome: {other:?}"
        ))),
    }
}

fn when_manage_custom_post_profile(world: &mut BddWorld) -> Result<(), StepError> {
    match run_edge_workflow(world, |project, model_bytes| {
        McpEdgeWorkflowRequest::ManageCustomPostProfile {
            project,
            model_bytes,
        }
    })? {
        McpEdgeWorkflowOutcome::ToolsMachinesPosts(cap) => {
            world.mcp_remediation_r1.profiles_lifecycle = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected outcome: {other:?}"
        ))),
    }
}

fn when_reject_builtin_profile_edits(world: &mut BddWorld) -> Result<(), StepError> {
    match run_edge_workflow(world, |project, model_bytes| {
        McpEdgeWorkflowRequest::RejectBuiltinProfileEdits {
            project,
            model_bytes,
        }
    })? {
        McpEdgeWorkflowOutcome::ToolsMachinesPosts(cap) => {
            world.mcp_remediation_r1.profiles_lifecycle = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected outcome: {other:?}"
        ))),
    }
}

fn when_verify_backplot_stock_kind(
    world: &mut BddWorld,
    stock: McpBackplotStockKind,
) -> Result<(), StepError> {
    match run_edge_workflow(world, |project, model_bytes| {
        McpEdgeWorkflowRequest::VerifyBackplotStockKind {
            project,
            model_bytes,
            stock_kind: stock,
        }
    })? {
        McpEdgeWorkflowOutcome::BackplotVerified(cap) => {
            world.mcp_remediation_r1.backplot_runs.push(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected outcome: {other:?}"
        ))),
    }
}

fn when_reject_invalid_backplot(world: &mut BddWorld) -> Result<(), StepError> {
    match run_edge_workflow(world, |project, model_bytes| {
        McpEdgeWorkflowRequest::RejectInvalidBackplotInput {
            project,
            model_bytes,
        }
    })? {
        McpEdgeWorkflowOutcome::RejectionObserved { rejected, detail } => {
            world.mcp_remediation_r1.last_rejection = Some((rejected, detail));
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected outcome: {other:?}"
        ))),
    }
}

fn when_sim_ray_probes_smooth(world: &mut BddWorld) -> Result<(), StepError> {
    match run_edge_workflow(world, |project, model_bytes| {
        McpEdgeWorkflowRequest::SimRayProbesAndSmoothPreview {
            project,
            model_bytes,
        }
    })? {
        McpEdgeWorkflowOutcome::ExtendedSimProbes(cap) => {
            world.mcp_remediation_r1.sim_probes = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected outcome: {other:?}"
        ))),
    }
}

fn when_sim_holding_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    match run_edge_workflow(world, |project, model_bytes| {
        McpEdgeWorkflowRequest::SimHoldingTabVerification {
            project,
            model_bytes,
        }
    })? {
        McpEdgeWorkflowOutcome::ExtendedSimProbes(cap) => {
            world.mcp_remediation_r1.sim_probes = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected outcome: {other:?}"
        ))),
    }
}

fn when_sim_export_stock_stl(world: &mut BddWorld) -> Result<(), StepError> {
    match run_edge_workflow(world, |project, model_bytes| {
        McpEdgeWorkflowRequest::SimExportMachinedStockStl {
            project,
            model_bytes,
        }
    })? {
        McpEdgeWorkflowOutcome::ExtendedSimProbes(cap) => {
            world.mcp_remediation_r1.sim_probes = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected outcome: {other:?}"
        ))),
    }
}

// ── Public Focused Pure Verifiers ────────────────────────────────────────────────────────────────

pub fn verify_mcp_rotary_and_cylinder(cap: &McpRotarySetupPoseCapture) -> Result<(), StepError> {
    if !cap.rotary_enabled || !cap.rotary_axis_updated || !cap.cylinder_stock_reported {
        return Err(StepError::Assertion(format!(
            "rotary/cylinder check failed: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_mcp_wcs_datums(cap: &McpRotarySetupPoseCapture) -> Result<(), StepError> {
    if cap.wcs_modes_applied < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 WCS modes applied, got {}",
            cap.wcs_modes_applied
        )));
    }
    Ok(())
}

pub fn verify_mcp_rigid_poses(cap: &McpRotarySetupPoseCapture) -> Result<(), StepError> {
    if !cap.model_pose_applied || !cap.part_pose_applied {
        return Err(StepError::Assertion(format!(
            "model/part pose check failed: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_mcp_invalid_rotary_axis_rejected(
    cap: &McpRotarySetupPoseCapture,
) -> Result<(), StepError> {
    if !cap.invalid_rotary_axis_rejected {
        return Err(StepError::Assertion(
            "invalid rotary axis was not rejected by setup_set_rotary".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_mcp_single_fixture(
    kind: McpFixtureCatalogKind,
    entry: &McpFixtureCatalogEntry,
) -> Result<(), StepError> {
    if entry.kind != kind
        || entry.fixture_id.trim().is_empty()
        || !entry.has_telemetry_or_plate_fields
        || !entry.listed_in_workholding_list
    {
        return Err(StepError::Assertion(format!(
            "fixture catalog entry failed verification for {kind:?}: {entry:?}"
        )));
    }
    Ok(())
}

pub fn verify_mcp_single_wizard(
    wizard: McpWorkholdingWizardKind,
    entry: &McpWizardOutcomeEntry,
) -> Result<(), StepError> {
    if entry.wizard != wizard
        || entry.setup_count_after < 2
        || entry.created_setup_id.as_deref().unwrap_or("").is_empty()
        || !entry.pin_or_pocket_verified
        || !entry.exported_stl_files_exist
    {
        return Err(StepError::Assertion(format!(
            "workholding wizard entry failed verification for {wizard:?}: {entry:?}"
        )));
    }
    Ok(())
}

pub fn verify_mcp_sketch_primitives(cap: &McpSketchAuthoringCapture) -> Result<(), StepError> {
    if cap.authored_entity_kinds.len() < 8
        || cap.inspected_entity_count < 8
        || cap.region_count_after_rebuild == 0
    {
        return Err(StepError::Assertion(format!(
            "expected >= 8 authored sketch entities and >= 1 closed region: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_mcp_sketch_edits(cap: &McpSketchAuthoringCapture) -> Result<(), StepError> {
    if cap.moved_entity_count == 0
        || !cap.construction_toggled
        || cap.extracted_feature_count == 0
        || !cap.entity_removed
        || !cap.sketch_removed
    {
        return Err(StepError::Assertion(format!(
            "sketch edit/toggle/extract/remove failed: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_mcp_specialty_cutters(cap: &McpProfilesLifecycleCapture) -> Result<(), StepError> {
    if cap.added_cutter_kinds.len() < 5
        || !cap.global_tool_added_and_inspected
        || !cap.tool_edited_duplicated_and_preset_added
    {
        return Err(StepError::Assertion(format!(
            "specialty cutter verification failed: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_mcp_custom_machine_profile(
    cap: &McpProfilesLifecycleCapture,
) -> Result<(), StepError> {
    if !cap.machine_clone_edit_export_import_ok {
        return Err(StepError::Assertion(
            "custom machine profile clone/edit/export/import failed".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_mcp_custom_post_profile(cap: &McpProfilesLifecycleCapture) -> Result<(), StepError> {
    if !cap.post_clone_edit_export_import_ok {
        return Err(StepError::Assertion(
            "custom post profile clone/edit/export/import failed".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_mcp_builtin_profile_edits_refused(
    cap: &McpProfilesLifecycleCapture,
) -> Result<(), StepError> {
    if !cap.builtin_machine_edit_rejected || !cap.builtin_post_edit_rejected {
        return Err(StepError::Assertion(format!(
            "expected built-in machine & post edits to be refused: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_mcp_single_backplot(
    stock: McpBackplotStockKind,
    r: &McpBackplotStockCapture,
) -> Result<(), StepError> {
    let expected_kind = match stock {
        McpBackplotStockKind::ExplicitBox | McpBackplotStockKind::CenteredBox => "box",
        McpBackplotStockKind::CylindricalBar => "cylinder",
    };
    if r.stock_kind != stock
        || !r.passed
        || r.resolved_stock_kind != expected_kind
        || r.resolved_tool_count == 0
        || r.exported_stl_triangles == 0
        || !r.exported_stl_exists
        || !r.report_file_exists
    {
        return Err(StepError::Assertion(format!(
            "backplot stock run failed (expected kind='{expected_kind}'): {r:?}"
        )));
    }
    Ok(())
}

pub fn verify_mcp_sim_ray_probes_smooth(
    cap: &McpExtendedSimProbesCapture,
) -> Result<(), StepError> {
    if !cap.tridexel_ray_probe_non_empty
        || !cap.heightmap_ray_probe_non_empty
        || !cap.smooth_preview_reported
    {
        return Err(StepError::Assertion(format!(
            "expected non-empty ray probes on both engines and smooth preview metrics: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_mcp_sim_holding_tabs(cap: &McpExtendedSimProbesCapture) -> Result<(), StepError> {
    if cap.verified_tab_count == 0 || !cap.tabs_passed {
        return Err(StepError::Assertion(format!(
            "holding-tab bridge verification failed: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_mcp_sim_export_stock_stl(cap: &McpExtendedSimProbesCapture) -> Result<(), StepError> {
    if cap.exported_stl_triangles == 0 || !cap.exported_stl_exists || !cap.report_file_exists {
        return Err(StepError::Assertion(format!(
            "machined stock STL or report export failed: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_mcp_rejection_observed(rejected: bool, detail: &str) -> Result<(), StepError> {
    if !rejected || detail.trim().is_empty() {
        return Err(StepError::Assertion(format!(
            "expected structured rejection error, got rejected={rejected} detail='{detail}'"
        )));
    }
    Ok(())
}

// ── Backwards-Compatible Aggregate Verifiers (used by existing p45_r1_negative_tests.rs) ─────────

#[cfg(test)]
pub fn verify_mcp_rotary_stock_wcs_poses(cap: &McpRotarySetupPoseCapture) -> Result<(), StepError> {
    verify_mcp_rotary_and_cylinder(cap)?;
    verify_mcp_wcs_datums(cap)?;
    verify_mcp_rigid_poses(cap)?;
    verify_mcp_invalid_rotary_axis_rejected(cap)
}

#[cfg(test)]
pub fn verify_mcp_fixture_catalog(entries: &[McpFixtureCatalogEntry]) -> Result<(), StepError> {
    if entries.len() < 6 {
        return Err(StepError::Assertion(format!(
            "expected all 6 standard fixture classes placed, got {}",
            entries.len()
        )));
    }
    for e in entries {
        verify_mcp_single_fixture(e.kind, e)?;
        if !e.invalid_input_rejected {
            return Err(StepError::Assertion(format!(
                "fixture invalid input not rejected: {e:?}"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_mcp_workholding_wizards(entries: &[McpWizardOutcomeEntry]) -> Result<(), StepError> {
    if entries.len() < 3 {
        return Err(StepError::Assertion(format!(
            "expected all 3 workholding wizards executed, got {}",
            entries.len()
        )));
    }
    for e in entries {
        verify_mcp_single_wizard(e.wizard, e)?;
        if !e.invalid_wizard_rejected {
            return Err(StepError::Assertion(format!(
                "invalid wizard not rejected: {e:?}"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_mcp_parametric_sketches(cap: &McpSketchAuthoringCapture) -> Result<(), StepError> {
    verify_mcp_sketch_primitives(cap)?;
    if cap.moved_entity_count < 8 {
        return Err(StepError::Assertion(format!(
            "expected >= 8 moved entities, got {}",
            cap.moved_entity_count
        )));
    }
    verify_mcp_sketch_edits(cap)
}

#[cfg(test)]
pub fn verify_mcp_tools_machines_posts(cap: &McpProfilesLifecycleCapture) -> Result<(), StepError> {
    verify_mcp_specialty_cutters(cap)?;
    if !cap.referenced_tool_removal_rejected {
        return Err(StepError::Assertion(
            "referenced tool removal was not rejected".to_string(),
        ));
    }
    verify_mcp_custom_machine_profile(cap)?;
    verify_mcp_custom_post_profile(cap)?;
    verify_mcp_builtin_profile_edits_refused(cap)
}

#[cfg(test)]
pub fn verify_mcp_backplot_stock_kinds(runs: &[McpBackplotStockCapture]) -> Result<(), StepError> {
    if runs.len() < 3 {
        return Err(StepError::Assertion(format!(
            "expected all 3 backplot stock shapes verified, got {}",
            runs.len()
        )));
    }
    for r in runs {
        verify_mcp_single_backplot(r.stock_kind, r)?;
        if !r.invalid_input_rejected {
            return Err(StepError::Assertion(format!(
                "invalid backplot input not rejected: {r:?}"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_mcp_extended_sim_probes(cap: &McpExtendedSimProbesCapture) -> Result<(), StepError> {
    verify_mcp_sim_ray_probes_smooth(cap)?;
    verify_mcp_sim_holding_tabs(cap)?;
    if !cap.from_part_solid_passed || cap.rotary_u_zone_count == 0 {
        return Err(StepError::Assertion(format!(
            "part-solid sim or rotary u-zone metrics missing: {cap:?}"
        )));
    }
    verify_mcp_sim_export_stock_stl(cap)
}

// ── Then Steps (strictly read-only) ──────────────────────────────────────────────────────────────

fn then_rotary_and_cylinder_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_remediation_r1
        .rotary_pose
        .clone()
        .ok_or_else(|| StepError::MissingState("mcp_remediation_r1.rotary_pose".to_string()))?;
    world.record_observation(
        "rotary_cylinder",
        format!(
            "rotary={} axis_ok={} cyl={}",
            cap.rotary_enabled, cap.rotary_axis_updated, cap.cylinder_stock_reported
        ),
    );
    verify_mcp_rotary_and_cylinder(&cap)
}

fn then_wcs_datums_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_remediation_r1
        .rotary_pose
        .clone()
        .ok_or_else(|| StepError::MissingState("mcp_remediation_r1.rotary_pose".to_string()))?;
    world.record_observation("wcs_modes_applied", cap.wcs_modes_applied.to_string());
    verify_mcp_wcs_datums(&cap)
}

fn then_rigid_poses_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_remediation_r1
        .rotary_pose
        .clone()
        .ok_or_else(|| StepError::MissingState("mcp_remediation_r1.rotary_pose".to_string()))?;
    world.record_observation(
        "rigid_poses",
        format!(
            "model={} part={}",
            cap.model_pose_applied, cap.part_pose_applied
        ),
    );
    verify_mcp_rigid_poses(&cap)
}

fn then_invalid_rotary_axis_rejected(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_remediation_r1
        .rotary_pose
        .clone()
        .ok_or_else(|| StepError::MissingState("mcp_remediation_r1.rotary_pose".to_string()))?;
    world.record_observation(
        "invalid_rotary_axis_rejected",
        cap.invalid_rotary_axis_rejected.to_string(),
    );
    verify_mcp_invalid_rotary_axis_rejected(&cap)
}

fn then_single_fixture_verified(
    world: &mut BddWorld,
    kind: McpFixtureCatalogKind,
) -> Result<(), StepError> {
    let entry = world
        .mcp_remediation_r1
        .placed_fixtures
        .iter()
        .find(|e| e.kind == kind)
        .cloned()
        .ok_or_else(|| StepError::Assertion(format!("missing fixture capture for {kind:?}")))?;
    world.record_observation(
        "placed_fixture",
        format!("id={} tris={}", entry.fixture_id, entry.triangle_count),
    );
    verify_mcp_single_fixture(kind, &entry)
}

fn then_single_wizard_verified(
    world: &mut BddWorld,
    wizard: McpWorkholdingWizardKind,
) -> Result<(), StepError> {
    let entry = world
        .mcp_remediation_r1
        .wizard_runs
        .iter()
        .find(|e| e.wizard == wizard)
        .cloned()
        .ok_or_else(|| StepError::Assertion(format!("missing wizard capture for {wizard:?}")))?;
    world.record_observation(
        "wizard_result",
        format!(
            "setups={} created={:?} stl_ok={}",
            entry.setup_count_after, entry.created_setup_id, entry.exported_stl_files_exist
        ),
    );
    verify_mcp_single_wizard(wizard, &entry)
}

fn then_sketch_primitives_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_remediation_r1
        .sketch_authoring
        .clone()
        .ok_or_else(|| {
            StepError::MissingState("mcp_remediation_r1.sketch_authoring".to_string())
        })?;
    world.record_observation(
        "sketch_primitives",
        format!(
            "entities={} regions={}",
            cap.inspected_entity_count, cap.region_count_after_rebuild
        ),
    );
    verify_mcp_sketch_primitives(&cap)
}

fn then_sketch_edits_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_remediation_r1
        .sketch_authoring
        .clone()
        .ok_or_else(|| {
            StepError::MissingState("mcp_remediation_r1.sketch_authoring".to_string())
        })?;
    world.record_observation(
        "sketch_edits",
        format!(
            "moved={} construction={} removed={}",
            cap.moved_entity_count, cap.construction_toggled, cap.entity_removed
        ),
    );
    verify_mcp_sketch_edits(&cap)
}

fn then_specialty_cutters_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_remediation_r1
        .profiles_lifecycle
        .clone()
        .ok_or_else(|| {
            StepError::MissingState("mcp_remediation_r1.profiles_lifecycle".to_string())
        })?;
    world.record_observation(
        "specialty_cutters",
        cap.added_cutter_kinds.len().to_string(),
    );
    verify_mcp_specialty_cutters(&cap)
}

fn then_custom_machine_profile_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_remediation_r1
        .profiles_lifecycle
        .clone()
        .ok_or_else(|| {
            StepError::MissingState("mcp_remediation_r1.profiles_lifecycle".to_string())
        })?;
    world.record_observation(
        "machine_profile_roundtrip",
        cap.machine_clone_edit_export_import_ok.to_string(),
    );
    verify_mcp_custom_machine_profile(&cap)
}

fn then_custom_post_profile_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_remediation_r1
        .profiles_lifecycle
        .clone()
        .ok_or_else(|| {
            StepError::MissingState("mcp_remediation_r1.profiles_lifecycle".to_string())
        })?;
    world.record_observation(
        "post_profile_roundtrip",
        cap.post_clone_edit_export_import_ok.to_string(),
    );
    verify_mcp_custom_post_profile(&cap)
}

fn then_builtin_profile_edits_refused(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_remediation_r1
        .profiles_lifecycle
        .clone()
        .ok_or_else(|| {
            StepError::MissingState("mcp_remediation_r1.profiles_lifecycle".to_string())
        })?;
    world.record_observation(
        "builtin_edits_refused",
        format!(
            "machine={} post={}",
            cap.builtin_machine_edit_rejected, cap.builtin_post_edit_rejected
        ),
    );
    verify_mcp_builtin_profile_edits_refused(&cap)
}

fn then_single_backplot_verified(
    world: &mut BddWorld,
    stock: McpBackplotStockKind,
) -> Result<(), StepError> {
    let entry = world
        .mcp_remediation_r1
        .backplot_runs
        .iter()
        .find(|r| r.stock_kind == stock)
        .cloned()
        .ok_or_else(|| StepError::Assertion(format!("missing backplot run for {stock:?}")))?;
    world.record_observation(
        "backplot_run",
        format!(
            "passed={} kind={} stl_tris={}",
            entry.passed, entry.resolved_stock_kind, entry.exported_stl_triangles
        ),
    );
    verify_mcp_single_backplot(stock, &entry)
}

fn then_sim_ray_probes_smooth_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_remediation_r1
        .sim_probes
        .clone()
        .ok_or_else(|| StepError::MissingState("mcp_remediation_r1.sim_probes".to_string()))?;
    world.record_observation(
        "sim_ray_probes",
        format!(
            "td={} hf={} smooth={}",
            cap.tridexel_ray_probe_non_empty,
            cap.heightmap_ray_probe_non_empty,
            cap.smooth_preview_reported
        ),
    );
    verify_mcp_sim_ray_probes_smooth(&cap)
}

fn then_sim_holding_tabs_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_remediation_r1
        .sim_probes
        .clone()
        .ok_or_else(|| StepError::MissingState("mcp_remediation_r1.sim_probes".to_string()))?;
    world.record_observation(
        "sim_holding_tabs",
        format!("tabs={} passed={}", cap.verified_tab_count, cap.tabs_passed),
    );
    verify_mcp_sim_holding_tabs(&cap)
}

fn then_sim_export_stock_stl_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_remediation_r1
        .sim_probes
        .clone()
        .ok_or_else(|| StepError::MissingState("mcp_remediation_r1.sim_probes".to_string()))?;
    world.record_observation(
        "sim_stock_stl",
        format!(
            "tris={} stl={} report={}",
            cap.exported_stl_triangles, cap.exported_stl_exists, cap.report_file_exists
        ),
    );
    verify_mcp_sim_export_stock_stl(&cap)
}

fn then_last_rejection_observed(world: &mut BddWorld) -> Result<(), StepError> {
    let (rejected, detail) = world
        .mcp_remediation_r1
        .last_rejection
        .clone()
        .ok_or_else(|| StepError::MissingState("mcp_remediation_r1.last_rejection".to_string()))?;
    world.record_observation("mcp_rejection", format!("rejected={rejected}"));
    verify_mcp_rejection_observed(rejected, &detail)
}
