//! Wave 2.5 Remediation `p45-r1` MCP executor BDD steps for
//! `behavior/automation/mcp_executor_edge_coverage.feature`.
//!
//! Routes 100% through `world.driver.mcp_execute_edge_workflow(...)`. Non-MCP drivers
//! (`InProcess`, `Cli`, `Gui`) return `StepError::NotApplicableToDriver` cleanly (the user-mechanism rule).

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
#[derive(Debug, Default)]
pub struct McpRemediationR1State {
    pub rotary_pose: Option<McpRotarySetupPoseCapture>,
    pub placed_fixtures: Vec<McpFixtureCatalogEntry>,
    pub wizard_runs: Vec<McpWizardOutcomeEntry>,
    pub sketch_authoring: Option<McpSketchAuthoringCapture>,
    pub profiles_lifecycle: Option<McpProfilesLifecycleCapture>,
    pub backplot_runs: Vec<McpBackplotStockCapture>,
    pub sim_probes: Option<McpExtendedSimProbesCapture>,
}

/// Registers all `mcp_executor_edge_coverage.feature` step bindings on `reg`.
pub fn register(reg: &mut StepRegistry) {
    reg.when(
        "I configure 4th-axis rotary parameters, cylindrical stock, work coordinate datums, and part poses through local automation",
        when_configure_rotary_stock_wcs_poses,
    );
    reg.then(
        "local automation reports accurate rotary, stock, datum, and part pose settings and rejects invalid rotary axis choices",
        then_rotary_stock_wcs_poses_verified,
    );

    reg.when_param(
        "I place a {kind:McpFixtureCatalogKind} fixture through local automation",
        when_place_fixture_catalog,
    );
    reg.then(
        "local automation lists every placed fixture with valid geometric telemetry and rejects invalid fixture configurations",
        then_fixture_catalog_verified,
    );

    reg.when_param(
        "I run the {wizard:McpWorkholdingWizardKind} workholding wizard through local automation",
        when_run_workholding_wizard,
    );
    reg.then(
        "local automation produces valid two-sided setups, aligned dowel pin layouts, and exported soft-jaw mesh files",
        then_workholding_wizards_verified,
    );

    reg.when(
        "I author, inspect, translate, toggle construction mode on, and remove parametric sketch shapes through local automation",
        when_author_parametric_sketches,
    );
    reg.then(
        "local automation preserves every authored parametric sketch entity and updates closed sketch regions accurately",
        then_parametric_sketches_verified,
    );

    reg.when(
        "I manage specialty cutters, custom machine definitions, and custom post-processor profiles with export and import through local automation",
        when_manage_tools_machines_posts,
    );
    reg.then(
        "local automation persists tool, machine, and post profile changes while protecting built-in profiles from direct edits",
        then_tools_machines_posts_verified,
    );

    reg.when_param(
        "I verify an external G-code program with {stock:McpBackplotStockKind} stock through local automation",
        when_verify_backplot_stock_kind,
    );
    reg.then(
        "local automation verifies every multi-tool external G-code program, exports a non-empty machined stock mesh, and rejects invalid backplot inputs",
        then_backplot_stock_kinds_verified,
    );

    reg.when(
        "I run extended stock simulation probes, smooth preview evaluation, holding-tab checks, and stock mesh export through local automation",
        when_run_extended_sim_probes,
    );
    reg.then(
        "local automation reports consistent stock ray-probe spans, smooth preview metrics, verified holding tabs, and a valid exported stock mesh",
        then_extended_sim_probes_verified,
    );
}

type ProjectAndModelRef<'a> = (
    &'a chip_project::ProjectDocument,
    Option<(&'a str, &'a [u8])>,
);

fn require_project_and_model(world: &BddWorld) -> Result<ProjectAndModelRef<'_>, StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    Ok((project, model_bytes))
}

// ── Scenario 1 ───────────────────────────────────────────────────────────────────────────────────

fn when_configure_rotary_stock_wcs_poses(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = {
        let (project, model_bytes) = require_project_and_model(world)?;
        let project_clone = project.clone();
        let owned_model = model_bytes.map(|(n, b)| (n.to_string(), b.to_vec()));
        let mb = owned_model
            .as_ref()
            .map(|(n, b)| (n.as_str(), b.as_slice()));
        world.driver.mcp_execute_edge_workflow(
            McpEdgeWorkflowRequest::ConfigureRotaryStockWcsPoses {
                project: &project_clone,
                model_bytes: mb,
            },
        )?
    };
    world.mark_driver_exercised();
    match outcome {
        McpEdgeWorkflowOutcome::RotaryStockWcsPoses(cap) => {
            world.mcp_remediation_r1.rotary_pose = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected MCP outcome for rotary/pose workflow: {other:?}"
        ))),
    }
}

/// Verifies Scenario 1 rotary setup, cylinder stock, WCS modes, and part poses.
pub fn verify_mcp_rotary_stock_wcs_poses(cap: &McpRotarySetupPoseCapture) -> Result<(), StepError> {
    if !cap.rotary_enabled || !cap.rotary_axis_updated {
        return Err(StepError::Assertion(format!(
            "rotary configuration did not enable/update rotary axis: {cap:?}"
        )));
    }
    if !cap.cylinder_stock_reported {
        return Err(StepError::Assertion(
            "setup_inspect did not report cylindrical stock after setup_set_stock(cylinder)"
                .to_string(),
        ));
    }
    if cap.wcs_modes_applied < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 WCS modes applied, got {}",
            cap.wcs_modes_applied
        )));
    }
    if !cap.model_pose_applied || !cap.part_pose_applied {
        return Err(StepError::Assertion(format!(
            "model/part pose did not apply cleanly: {cap:?}"
        )));
    }
    if !cap.invalid_rotary_axis_rejected {
        return Err(StepError::Assertion(
            "invalid rotary axis was not rejected by setup_set_rotary".to_string(),
        ));
    }
    Ok(())
}

fn then_rotary_stock_wcs_poses_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_remediation_r1
        .rotary_pose
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mcp_remediation_r1.rotary_pose".to_string()))?;
    verify_mcp_rotary_stock_wcs_poses(cap)
}

// ── Scenario 2 ───────────────────────────────────────────────────────────────────────────────────

fn when_place_fixture_catalog(
    world: &mut BddWorld,
    kind: McpFixtureCatalogKind,
) -> Result<(), StepError> {
    let outcome = {
        let (project, model_bytes) = require_project_and_model(world)?;
        let project_clone = project.clone();
        let owned_model = model_bytes.map(|(n, b)| (n.to_string(), b.to_vec()));
        let mb = owned_model
            .as_ref()
            .map(|(n, b)| (n.as_str(), b.as_slice()));
        world
            .driver
            .mcp_execute_edge_workflow(McpEdgeWorkflowRequest::PlaceFixtureCatalog {
                project: &project_clone,
                model_bytes: mb,
                fixture_kind: kind,
            })?
    };
    world.mark_driver_exercised();
    match outcome {
        McpEdgeWorkflowOutcome::FixturePlaced(entry) => {
            world.mcp_remediation_r1.placed_fixtures.push(entry);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected MCP outcome for fixture catalog: {other:?}"
        ))),
    }
}

/// Verifies Scenario 2 placed fixtures, geometric telemetry, listing, and error rejections.
pub fn verify_mcp_fixture_catalog(entries: &[McpFixtureCatalogEntry]) -> Result<(), StepError> {
    if entries.len() < 6 {
        return Err(StepError::Assertion(format!(
            "expected all 6 standard fixture classes placed, got {}",
            entries.len()
        )));
    }
    for e in entries {
        if e.fixture_id.trim().is_empty()
            || !e.has_telemetry_or_plate_fields
            || !e.listed_in_workholding_list
            || !e.invalid_input_rejected
        {
            return Err(StepError::Assertion(format!(
                "fixture catalog entry failed verification: {e:?}"
            )));
        }
    }
    Ok(())
}

fn then_fixture_catalog_verified(world: &mut BddWorld) -> Result<(), StepError> {
    verify_mcp_fixture_catalog(&world.mcp_remediation_r1.placed_fixtures)
}

// ── Scenario 3 ───────────────────────────────────────────────────────────────────────────────────

fn when_run_workholding_wizard(
    world: &mut BddWorld,
    wizard: McpWorkholdingWizardKind,
) -> Result<(), StepError> {
    let outcome = {
        let (project, model_bytes) = require_project_and_model(world)?;
        let project_clone = project.clone();
        let owned_model = model_bytes.map(|(n, b)| (n.to_string(), b.to_vec()));
        let mb = owned_model
            .as_ref()
            .map(|(n, b)| (n.as_str(), b.as_slice()));
        world
            .driver
            .mcp_execute_edge_workflow(McpEdgeWorkflowRequest::RunWorkholdingWizard {
                project: &project_clone,
                model_bytes: mb,
                wizard_kind: wizard,
            })?
    };
    world.mark_driver_exercised();
    match outcome {
        McpEdgeWorkflowOutcome::WizardRan(entry) => {
            world.mcp_remediation_r1.wizard_runs.push(entry);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected MCP outcome for workholding wizard: {other:?}"
        ))),
    }
}

/// Verifies Scenario 3 workholding wizards created setups, aligned pins/pockets, and STL exports.
pub fn verify_mcp_workholding_wizards(entries: &[McpWizardOutcomeEntry]) -> Result<(), StepError> {
    if entries.len() < 3 {
        return Err(StepError::Assertion(format!(
            "expected all 3 workholding wizards executed, got {}",
            entries.len()
        )));
    }
    for e in entries {
        if e.setup_count_after < 2
            || e.created_setup_id.as_deref().unwrap_or("").is_empty()
            || !e.pin_or_pocket_verified
            || !e.exported_stl_files_exist
            || !e.invalid_wizard_rejected
        {
            return Err(StepError::Assertion(format!(
                "workholding wizard entry failed verification: {e:?}"
            )));
        }
    }
    Ok(())
}

fn then_workholding_wizards_verified(world: &mut BddWorld) -> Result<(), StepError> {
    verify_mcp_workholding_wizards(&world.mcp_remediation_r1.wizard_runs)
}

// ── Scenario 4 ───────────────────────────────────────────────────────────────────────────────────

fn when_author_parametric_sketches(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = {
        let (project, model_bytes) = require_project_and_model(world)?;
        let project_clone = project.clone();
        let owned_model = model_bytes.map(|(n, b)| (n.to_string(), b.to_vec()));
        let mb = owned_model
            .as_ref()
            .map(|(n, b)| (n.as_str(), b.as_slice()));
        world.driver.mcp_execute_edge_workflow(
            McpEdgeWorkflowRequest::AuthorParametricSketches {
                project: &project_clone,
                model_bytes: mb,
            },
        )?
    };
    world.mark_driver_exercised();
    match outcome {
        McpEdgeWorkflowOutcome::ParametricSketches(cap) => {
            world.mcp_remediation_r1.sketch_authoring = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected MCP outcome for parametric sketches: {other:?}"
        ))),
    }
}

/// Verifies Scenario 4 parametric sketch authoring across all entity shapes & edits.
pub fn verify_mcp_parametric_sketches(cap: &McpSketchAuthoringCapture) -> Result<(), StepError> {
    if cap.authored_entity_kinds.len() < 8 || cap.inspected_entity_count < 8 {
        return Err(StepError::Assertion(format!(
            "expected >= 8 distinct sketch entity kinds authored & inspected: {cap:?}"
        )));
    }
    if cap.moved_entity_count < 8 || !cap.construction_toggled {
        return Err(StepError::Assertion(format!(
            "expected all 8 sketch entities moved and construction mode toggled: {cap:?}"
        )));
    }
    if cap.region_count_after_rebuild == 0
        || cap.extracted_feature_count == 0
        || !cap.entity_removed
        || !cap.sketch_removed
    {
        return Err(StepError::Assertion(format!(
            "sketch rebuild/extract/removal check failed: {cap:?}"
        )));
    }
    Ok(())
}

fn then_parametric_sketches_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_remediation_r1
        .sketch_authoring
        .as_ref()
        .ok_or_else(|| {
            StepError::MissingState("mcp_remediation_r1.sketch_authoring".to_string())
        })?;
    verify_mcp_parametric_sketches(cap)
}

// ── Scenario 5 ───────────────────────────────────────────────────────────────────────────────────

fn when_manage_tools_machines_posts(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = {
        let (project, model_bytes) = require_project_and_model(world)?;
        let project_clone = project.clone();
        let owned_model = model_bytes.map(|(n, b)| (n.to_string(), b.to_vec()));
        let mb = owned_model
            .as_ref()
            .map(|(n, b)| (n.as_str(), b.as_slice()));
        world.driver.mcp_execute_edge_workflow(
            McpEdgeWorkflowRequest::ManageToolsMachinesPosts {
                project: &project_clone,
                model_bytes: mb,
            },
        )?
    };
    world.mark_driver_exercised();
    match outcome {
        McpEdgeWorkflowOutcome::ToolsMachinesPosts(cap) => {
            world.mcp_remediation_r1.profiles_lifecycle = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected MCP outcome for profiles lifecycle: {other:?}"
        ))),
    }
}

/// Verifies Scenario 5 tool, machine, and post profile CRUD + built-in protection.
pub fn verify_mcp_tools_machines_posts(cap: &McpProfilesLifecycleCapture) -> Result<(), StepError> {
    if cap.added_cutter_kinds.len() < 5
        || !cap.global_tool_added_and_inspected
        || !cap.tool_edited_duplicated_and_preset_added
        || !cap.referenced_tool_removal_rejected
    {
        return Err(StepError::Assertion(format!(
            "tool library lifecycle verification failed: {cap:?}"
        )));
    }
    if !cap.machine_clone_edit_export_import_ok || !cap.builtin_machine_edit_rejected {
        return Err(StepError::Assertion(format!(
            "machine profile lifecycle/guard verification failed: {cap:?}"
        )));
    }
    if !cap.post_clone_edit_export_import_ok || !cap.builtin_post_edit_rejected {
        return Err(StepError::Assertion(format!(
            "post profile lifecycle/guard verification failed: {cap:?}"
        )));
    }
    Ok(())
}

fn then_tools_machines_posts_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_remediation_r1
        .profiles_lifecycle
        .as_ref()
        .ok_or_else(|| {
            StepError::MissingState("mcp_remediation_r1.profiles_lifecycle".to_string())
        })?;
    verify_mcp_tools_machines_posts(cap)
}

// ── Scenario 6 ───────────────────────────────────────────────────────────────────────────────────

fn when_verify_backplot_stock_kind(
    world: &mut BddWorld,
    stock: McpBackplotStockKind,
) -> Result<(), StepError> {
    let outcome = {
        let (project, model_bytes) = require_project_and_model(world)?;
        let project_clone = project.clone();
        let owned_model = model_bytes.map(|(n, b)| (n.to_string(), b.to_vec()));
        let mb = owned_model
            .as_ref()
            .map(|(n, b)| (n.as_str(), b.as_slice()));
        world
            .driver
            .mcp_execute_edge_workflow(McpEdgeWorkflowRequest::VerifyBackplotStockKind {
                project: &project_clone,
                model_bytes: mb,
                stock_kind: stock,
            })?
    };
    world.mark_driver_exercised();
    match outcome {
        McpEdgeWorkflowOutcome::BackplotVerified(cap) => {
            world.mcp_remediation_r1.backplot_runs.push(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected MCP outcome for backplot verification: {other:?}"
        ))),
    }
}

/// Verifies Scenario 6 multi-tool backplot runs across stock shapes + STL export + error checks.
pub fn verify_mcp_backplot_stock_kinds(runs: &[McpBackplotStockCapture]) -> Result<(), StepError> {
    if runs.len() < 3 {
        return Err(StepError::Assertion(format!(
            "expected all 3 backplot stock shapes verified, got {}",
            runs.len()
        )));
    }
    for r in runs {
        let expected_kind = match r.stock_kind {
            McpBackplotStockKind::ExplicitBox | McpBackplotStockKind::CenteredBox => "box",
            McpBackplotStockKind::CylindricalBar => "cylinder",
        };
        if !r.passed
            || r.resolved_stock_kind != expected_kind
            || r.resolved_tool_count == 0
            || r.exported_stl_triangles == 0
            || !r.exported_stl_exists
            || !r.report_file_exists
            || !r.invalid_input_rejected
        {
            return Err(StepError::Assertion(format!(
                "backplot stock run failed verification (expected kind='{expected_kind}'): {r:?}"
            )));
        }
    }
    Ok(())
}

fn then_backplot_stock_kinds_verified(world: &mut BddWorld) -> Result<(), StepError> {
    verify_mcp_backplot_stock_kinds(&world.mcp_remediation_r1.backplot_runs)
}

// ── Scenario 7 ───────────────────────────────────────────────────────────────────────────────────

fn when_run_extended_sim_probes(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = {
        let (project, model_bytes) = require_project_and_model(world)?;
        let project_clone = project.clone();
        let owned_model = model_bytes.map(|(n, b)| (n.to_string(), b.to_vec()));
        let mb = owned_model
            .as_ref()
            .map(|(n, b)| (n.as_str(), b.as_slice()));
        world.driver.mcp_execute_edge_workflow(
            McpEdgeWorkflowRequest::RunExtendedSimulationProbes {
                project: &project_clone,
                model_bytes: mb,
            },
        )?
    };
    world.mark_driver_exercised();
    match outcome {
        McpEdgeWorkflowOutcome::ExtendedSimProbes(cap) => {
            world.mcp_remediation_r1.sim_probes = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected MCP outcome for extended sim probes: {other:?}"
        ))),
    }
}

/// Verifies Scenario 7 tri-dexel & heightmap ray probes, smooth preview, tabs, STL export, rotary u-zones.
pub fn verify_mcp_extended_sim_probes(cap: &McpExtendedSimProbesCapture) -> Result<(), StepError> {
    if !cap.tridexel_ray_probe_non_empty || !cap.heightmap_ray_probe_non_empty {
        return Err(StepError::Assertion(format!(
            "expected non-empty ray probes on both tri-dexel and heightmap engines: {cap:?}"
        )));
    }
    if !cap.smooth_preview_reported
        || cap.verified_tab_count == 0
        || !cap.tabs_passed
        || !cap.from_part_solid_passed
    {
        return Err(StepError::Assertion(format!(
            "smooth preview, tab verification, or part-solid sim check failed: {cap:?}"
        )));
    }
    if cap.exported_stl_triangles == 0
        || !cap.exported_stl_exists
        || !cap.report_file_exists
        || cap.rotary_u_zone_count == 0
    {
        return Err(StepError::Assertion(format!(
            "exported STL, report file, or rotary u-zone metrics missing: {cap:?}"
        )));
    }
    Ok(())
}

fn then_extended_sim_probes_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_remediation_r1
        .sim_probes
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mcp_remediation_r1.sim_probes".to_string()))?;
    verify_mcp_extended_sim_probes(cap)
}
