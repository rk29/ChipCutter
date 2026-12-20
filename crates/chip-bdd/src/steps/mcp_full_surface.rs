//! Decomposed, driver-routed BDD step bindings for
//! `behavior/automation/mcp_full_surface_and_resources.feature`.
//!
//! Routes all MCP surface scenarios through `world.driver.mcp_*` (`McpDriver` executes atomic
//! `<= 5`-call MCP workflows; `InProcess`, `Cli`, and `Gui` return
//! `StepError::NotApplicableToDriver`). Live desktop `@gui` scenarios execute over `GuiMcpLiveSession`.

use chip_cam::FixtureBody;
use chip_mcp::catalog::resources::{
    URI_MACHINES, URI_MATERIALS, URI_POSTS, URI_PROJECT_MANIFEST, URI_PROJECT_SUMMARY, URI_SAMPLES,
    URI_TEMPLATE_OPERATION, URI_TEMPLATE_SETUP, URI_TOOLS_GLOBAL,
};

#[cfg(test)]
pub use crate::driver::McpDomainToolsCapture;
pub use crate::driver::{
    McpPromptsCapture, McpReadOnlySecurityCapture, McpResourcesCapture, McpStdioTransportCapture,
    McpSurfaceAction, McpSurfaceActionCapture,
};
use crate::{
    registry::{StepError, StepRegistry},
    steps::params::McpResourceKind,
    world::BddWorld,
};

/// Required project/CAD/measure/reach/sample tools (retained for existing negative tests).
#[cfg(test)]
pub const REQUIRED_PROJECT_CAD_REACH_TOOLS: &[&str] = &[
    "project_info",
    "project_new",
    "project_open",
    "project_save",
    "project_models",
    "project_swap_machine",
    "cad_inspect",
    "measure",
    "reach_analyze",
    "samples_manage",
];

/// Required catalog/tool/operation/advisor/backplot/bundle/validate tools (retained for tests).
#[cfg(test)]
pub const REQUIRED_TOOLS_OPS_ADVISOR_BACKPLOT_TOOLS: &[&str] = &[
    "materials_list",
    "machines_manage",
    "posts_manage",
    "tools_list",
    "tools_manage",
    "op_add",
    "op_list",
    "op_inspect",
    "op_edit",
    "op_select",
    "op_manage",
    "advisor_check",
    "verify_gcode",
    "bundle_manage",
    "validate",
];

/// Required static resource URIs (`7`).
pub const REQUIRED_STATIC_RESOURCE_URIS: &[&str] = &[
    URI_PROJECT_MANIFEST,
    URI_PROJECT_SUMMARY,
    URI_MATERIALS,
    URI_MACHINES,
    URI_POSTS,
    URI_TOOLS_GLOBAL,
    URI_SAMPLES,
];

/// Required resource template URIs (`2`).
pub const REQUIRED_RESOURCE_TEMPLATE_URIS: &[&str] = &[URI_TEMPLATE_SETUP, URI_TEMPLATE_OPERATION];

/// Required guided machinist prompt names (`4`).
pub const REQUIRED_GUIDED_PROMPT_NAMES: &[&str] = &[
    "setup-new-part",
    "diagnose-machinability",
    "verify-and-post",
    "two-sided-flip-setup",
];

/// Captured outcome of live desktop focus/select/part-framing MCP tools.
#[derive(Debug, Clone, Default)]
pub struct McpGuiFocusCapture {
    pub focus_item_ok: bool,
    pub select_model_ok: bool,
    pub focus_setup_part_ok: bool,
    pub target_model_id: String,
    pub reported_model_id: String,
    pub gizmo_enabled: bool,
}

/// Captured outcome of live desktop `gui_open_gcode_backplot` MCP tool.
#[derive(Debug, Clone, Default)]
pub struct McpGuiBackplotCapture {
    pub in_backplot_mode: bool,
    pub report_passed: bool,
    pub removed_volume_mm3: f64,
    pub project_unmutated: bool,
}

/// Mutable state for `behavior/automation/mcp_full_surface_and_resources.feature`.
#[derive(Debug, Clone, Default)]
pub struct McpFullSurfaceState {
    pub readonly_mode_requested: bool,
    pub surface_action: Option<McpSurfaceActionCapture>,
    pub resources: McpResourcesCapture,
    pub prompts: McpPromptsCapture,
    pub readonly_security: McpReadOnlySecurityCapture,
    pub stdio_transport: McpStdioTransportCapture,
    pub gui_focus: Option<McpGuiFocusCapture>,
    pub gui_backplot: Option<McpGuiBackplotCapture>,
}

/// Registers step templates and verifiers for `mcp_full_surface_and_resources.feature`.
pub fn register(reg: &mut StepRegistry) {
    reg.given(
        "the local automation server is running in read-only mode",
        given_local_automation_server_readonly_mode,
    );
    reg.given(
        "a vise fixture exists on the primary setup",
        given_vise_fixture_exists_on_primary_setup,
    );
    reg.given(
        "a packed automation project bundle exists on disk",
        given_packed_automation_bundle_exists,
    );

    reg.when("I create a pure-2D project through local automation", |w| {
        run_surface_action(w, McpSurfaceAction::ProjectNewPure2d)
    });
    reg.when("I save the active project through local automation", |w| {
        run_surface_action(w, McpSurfaceAction::ProjectSave)
    });
    reg.when(
        "I swap the project machine to milo-1.5 through local automation",
        |w| run_surface_action(w, McpSurfaceAction::ProjectSwapMachine),
    );
    reg.when(
        "I inspect the project model through local automation",
        |w| run_surface_action(w, McpSurfaceAction::CadInspect),
    );
    reg.when("I measure model entities through local automation", |w| {
        run_surface_action(w, McpSurfaceAction::MeasureEntities)
    });
    reg.when("I run reach analysis through local automation", |w| {
        run_surface_action(w, McpSurfaceAction::ReachAnalysis)
    });
    reg.when("I list built-in samples through local automation", |w| {
        run_surface_action(w, McpSurfaceAction::SampleCatalogList)
    });
    reg.when(
        "I inspect the primary setup through local automation",
        |w| run_surface_action(w, McpSurfaceAction::SetupInspect),
    );
    reg.when(
        "I duplicate the primary setup through local automation",
        |w| run_surface_action(w, McpSurfaceAction::SetupDuplicate),
    );
    reg.when(
        "I rename the secondary setup to Temp Setup 2 through local automation",
        |w| run_surface_action(w, McpSurfaceAction::SetupRenameSecondary),
    );
    reg.when(
        "I remove the secondary setup through local automation",
        |w| run_surface_action(w, McpSurfaceAction::SetupRemoveSecondary),
    );
    reg.when(
        "I create a rectangular sketch through local automation",
        |w| run_surface_action(w, McpSurfaceAction::SketchCreateAndList),
    );
    reg.when("I add a vise fixture through local automation", |w| {
        run_surface_action(w, McpSurfaceAction::WorkholdingViseAdd)
    });
    reg.when("I remove the vise fixture through local automation", |w| {
        run_surface_action(w, McpSurfaceAction::WorkholdingViseRemove)
    });
    reg.when("I add a keep-out region through local automation", |w| {
        run_surface_action(w, McpSurfaceAction::KeepoutAdd)
    });
    reg.when(
        "I remove the keep-out region through local automation",
        |w| run_surface_action(w, McpSurfaceAction::KeepoutRemove),
    );
    reg.when("I list shop catalogs through local automation", |w| {
        run_surface_action(w, McpSurfaceAction::ShopCatalogsList)
    });
    reg.when("I add a project tool through local automation", |w| {
        run_surface_action(w, McpSurfaceAction::ProjectToolAdd)
    });
    reg.when(
        "I remove the spare project tool through local automation",
        |w| run_surface_action(w, McpSurfaceAction::ProjectToolRemoveSpare),
    );
    reg.when(
        "I create a facing operation through local automation",
        |w| run_surface_action(w, McpSurfaceAction::OperationAddFacing),
    );
    reg.when(
        "I edit the facing operation through local automation",
        |w| run_surface_action(w, McpSurfaceAction::OperationEditFacing),
    );
    reg.when(
        "I remove the facing operation through local automation",
        |w| run_surface_action(w, McpSurfaceAction::OperationRemoveFacing),
    );
    reg.when(
        "I run the machinability advisor check through local automation",
        |w| run_surface_action(w, McpSurfaceAction::AdvisorAndValidate),
    );
    reg.when(
        "I verify a valid G-code program through local automation",
        |w| run_surface_action(w, McpSurfaceAction::VerifyGcodeValid),
    );
    reg.when(
        "I pack a portable project bundle through local automation",
        |w| run_surface_action(w, McpSurfaceAction::BundlePack),
    );
    reg.when(
        "I unpack the portable project bundle through local automation",
        |w| run_surface_action(w, McpSurfaceAction::BundleUnpack),
    );
    reg.when_param(
        "I read the {kind:McpResourceKind} automation resource",
        when_read_automation_resource,
    );
    reg.when(
        "I request the guided-machining-templates automation prompt",
        when_request_guided_machining_templates_prompt,
    );
    reg.when(
        "I attempt mutating tool calls against the read-only automation server",
        when_attempt_mutating_calls_readonly,
    );
    reg.when(
        "I request path-traversal and out-of-workspace files through the automation server",
        when_request_path_traversal_readonly,
    );
    reg.when(
        "I send read-only inspection queries over the standard-IO automation transport",
        when_send_readonly_stdio_queries,
    );
    reg.when(
        "I focus the browser item, select the target model, and frame the setup part through desktop automation",
        when_run_gui_focus_workflow,
    );
    reg.when(
        "I open the external G-code in backplot mode through desktop automation",
        when_run_gui_backplot_workflow,
    );

    reg.then(
        "the created pure-2D automation project exists on disk",
        |w| check_surface(w, "mcp_project_new", &["project_new"]),
    );
    reg.then("local automation confirms the project saved", |w| {
        check_surface(w, "mcp_project_save", &["project_save"])
    });
    reg.then(
        "local automation reports swapped target machine ID milo-1.5",
        |w| check_surface(w, "mcp_project_swap", &["project_swap_machine"]),
    );
    reg.then(
        "local automation CAD inspection reports a positive face count",
        then_cad_inspect_positive_faces,
    );
    reg.then(
        "local automation reports a non-empty project model list",
        then_project_model_list_non_empty,
    );
    reg.then(
        "local automation entity measurement reports a positive face count",
        |w| check_surface(w, "mcp_measure", &["measure"]),
    );
    reg.then("reach analysis reports a positive tool diameter", |w| {
        check_surface(w, "mcp_reach", &["reach_analyze"])
    });
    reg.then(
        "the sample catalog reports at least 1 built-in sample",
        |w| check_surface(w, "mcp_samples", &["samples_manage"]),
    );
    reg.then(
        "local automation setup inspection reports a WCS frame",
        |w| check_surface(w, "mcp_setup_inspect", &["setup_list", "setup_inspect"]),
    );
    reg.then("local automation setup listing contains 2 setups", |w| {
        check_surface(w, "mcp_setup_dup", &["setup_manage", "setup_list"])
    });
    reg.then(
        "local automation setup listing shows setup name Temp Setup 2",
        |w| check_surface(w, "mcp_setup_rename", &["setup_manage", "setup_list"]),
    );
    reg.then("local automation setup listing contains 1 setup", |w| {
        check_surface(w, "mcp_setup_remove", &["setup_manage", "setup_list"])
    });
    reg.then("sketch listing includes the created sketch ID", |w| {
        check_surface(w, "mcp_sketch", &["sketch_manage", "sketch_list"])
    });
    reg.then(
        "local automation workholding listing includes the added vise fixture ID",
        |w| check_surface(w, "mcp_vise_add", &["workholding_add", "workholding_list"]),
    );
    reg.then(
        "local automation workholding listing contains 0 fixtures",
        |w| {
            check_surface(
                w,
                "mcp_vise_remove",
                &["workholding_remove", "workholding_list"],
            )
        },
    );
    reg.then(
        "local automation keep-out listing includes the added keep-out ID",
        |w| check_surface(w, "mcp_keepout_add", &["keepout_manage"]),
    );
    reg.then(
        "local automation keep-out listing contains 0 keep-out regions",
        |w| check_surface(w, "mcp_keepout_remove", &["keepout_manage"]),
    );
    reg.then(
        "local automation lists at least 13 materials",
        then_catalog_lists_materials,
    );
    reg.then(
        "local automation lists built-in machines and post-processors",
        then_catalog_lists_machines_and_posts,
    );
    reg.then(
        "local automation project tool listing includes the added tool ID",
        |w| check_surface(w, "mcp_tool_add", &["tools_manage", "tools_list"]),
    );
    reg.then(
        "the spare project tool is absent from local automation tool listing",
        |w| check_surface(w, "mcp_tool_remove", &["tools_manage", "tools_list"]),
    );
    reg.then(
        "local automation operation inspection matches the created facing operation ID",
        |w| check_surface(w, "mcp_op_add", &["op_add", "op_inspect"]),
    );
    reg.then(
        "local automation operation inspection reflects the edited facing operation name",
        |w| check_surface(w, "mcp_op_edit", &["op_edit", "op_select", "op_inspect"]),
    );
    reg.then(
        "local automation operation listing contains 0 operations",
        |w| check_surface(w, "mcp_op_remove", &["op_manage", "op_list"]),
    );
    reg.then(
        "the machinability advisor returns a structured report",
        then_advisor_returns_report,
    );
    reg.then("automation G-code verification reports passed true", |w| {
        check_surface(w, "mcp_verify_gcode", &["verify_gcode"])
    });
    reg.then("the packed automation bundle archive exists on disk", |w| {
        check_surface(w, "mcp_bundle_pack", &["bundle_manage"])
    });
    reg.then(
        "the unpacked portable bundle writes a valid project manifest on disk",
        |w| check_surface(w, "mcp_bundle_unpack", &["bundle_manage"]),
    );
    reg.then(
        "every automation resource returns structured project, catalog, setup, and operation data",
        then_every_automation_resource_returns_structured_data,
    );
    reg.then(
        "every guided machining prompt template returns non-empty messages containing caller parameters",
        then_every_guided_prompt_resolves_with_params,
    );
    reg.then(
        "mutating tool calls are refused with write-enable guidance",
        then_readonly_mutations_refused_atomic,
    );
    reg.then(
        "out-of-workspace file paths are refused",
        then_path_traversal_refused_atomic,
    );
    reg.then(
        "the read-only automation project manifest is unchanged",
        then_readonly_manifest_unchanged,
    );
    reg.then(
        "standard-IO automation transport returns matching project names and catalog counts",
        then_stdio_transport_returns_consistent_results,
    );
    reg.then(
        "the desktop workspace focuses the requested browser item, selects the target model, and frames the setup part",
        then_desktop_focuses_item_model_and_setup_part,
    );
    reg.then(
        "the desktop workspace opens the external G-code program in standalone backplot mode with positive removed volume",
        then_desktop_opens_external_gcode_in_backplot_mode,
    );
}

// ── Given ────────────────────────────────────────────────────────────────────────────────────────

fn given_local_automation_server_readonly_mode(world: &mut BddWorld) -> Result<(), StepError> {
    world.mcp_automation.full_surface.readonly_mode_requested = true;
    Ok(())
}

fn given_vise_fixture_exists_on_primary_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup = project
        .setups
        .first_mut()
        .ok_or_else(|| StepError::MissingState("primary setup".to_string()))?;
    setup
        .fixtures
        .push(FixtureBody::default_vise("fix_vise_mcp", "Workflow Vise"));
    Ok(())
}

fn given_packed_automation_bundle_exists(world: &mut BddWorld) -> Result<(), StepError> {
    run_surface_action(world, McpSurfaceAction::BundleSeedPacked)
}

// ── Shared Surface Dispatcher ────────────────────────────────────────────────────────────────────

fn run_surface_action(world: &mut BddWorld, action: McpSurfaceAction) -> Result<(), StepError> {
    let project = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let cap = world
        .driver
        .mcp_run_surface_action(action, &project, model_bytes)?;
    world.mark_driver_exercised();
    if let Some(report) = cap.validation_report.clone() {
        world.cam_2d.validation_report = Some(report);
    }
    if let Some(sec) = cap.readonly_security.clone() {
        world.mcp_automation.full_surface.readonly_security = sec;
    }
    world.mcp_automation.full_surface.surface_action = Some(cap);
    Ok(())
}

// ── When Steps ───────────────────────────────────────────────────────────────────────────────────

fn when_read_automation_resource(
    world: &mut BddWorld,
    kind: McpResourceKind,
) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let mut acc = world.mcp_automation.full_surface.resources.clone();
    world
        .driver
        .mcp_read_resources(kind, project, model_bytes, &mut acc)?;
    world.mark_driver_exercised();
    world.mcp_automation.full_surface.resources = acc;
    Ok(())
}

fn when_request_guided_machining_templates_prompt(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let cap = world.driver.mcp_get_guided_prompts(project, model_bytes)?;
    world.mark_driver_exercised();
    world.mcp_automation.full_surface.prompts = cap;
    Ok(())
}

fn when_attempt_mutating_calls_readonly(world: &mut BddWorld) -> Result<(), StepError> {
    if !world.mcp_automation.full_surface.readonly_mode_requested {
        return Err(StepError::MissingState(
            "read-only local automation server mode".to_string(),
        ));
    }
    run_surface_action(world, McpSurfaceAction::ProbeReadOnlyMutations)
}

fn when_request_path_traversal_readonly(world: &mut BddWorld) -> Result<(), StepError> {
    if !world.mcp_automation.full_surface.readonly_mode_requested {
        return Err(StepError::MissingState(
            "read-only local automation server mode".to_string(),
        ));
    }
    run_surface_action(world, McpSurfaceAction::ProbePathTraversalEscapes)
}

fn when_send_readonly_stdio_queries(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let cap = world
        .driver
        .mcp_run_readonly_stdio_queries(project, model_bytes)?;
    world.mark_driver_exercised();
    world.mcp_automation.full_surface.stdio_transport = cap;
    Ok(())
}

fn when_run_gui_focus_workflow(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("gui_focus_and_select")?;
    let live = world
        .mcp_automation
        .gui_live_session
        .as_mut()
        .ok_or_else(|| StepError::MissingState("gui_live_session".to_string()))?;
    let focus_cap = live.run_focus_and_select_workflow()?;
    world.mcp_automation.full_surface.gui_focus = Some(focus_cap);
    world.mark_driver_exercised();
    Ok(())
}

fn when_run_gui_backplot_workflow(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("gui_open_gcode_backplot")?;
    let gcode_text = world
        .simulation
        .backplot
        .pending_programs
        .first()
        .map(|p| p.gcode_text.clone())
        .ok_or_else(|| {
            StepError::MissingState("simulation.backplot.pending_programs[0]".to_string())
        })?;
    let live = world
        .mcp_automation
        .gui_live_session
        .as_mut()
        .ok_or_else(|| StepError::MissingState("gui_live_session".to_string()))?;
    let bp_cap = live.run_open_gcode_backplot(&gcode_text)?;
    world.mcp_automation.full_surface.gui_backplot = Some(bp_cap);
    world.mark_driver_exercised();
    Ok(())
}

// ── Public Pure Verifiers ────────────────────────────────────────────────────────────────────────

/// Verifies a single focused MCP surface action capture against its required tools and pass flag.
pub fn verify_mcp_surface_action_capture(
    cap: &McpSurfaceActionCapture,
    required_tools: &[&str],
) -> Result<(), StepError> {
    let missing: Vec<&str> = required_tools
        .iter()
        .copied()
        .filter(|t| !cap.completed_tools.contains(*t))
        .collect();
    if !missing.is_empty() {
        return Err(StepError::Assertion(format!(
            "MCP surface action did not execute required tools: {missing:?}"
        )));
    }
    if !cap.passed {
        return Err(StepError::Assertion(format!(
            "MCP surface action failed concrete verification: {}",
            cap.detail
        )));
    }
    Ok(())
}

/// Verifies CAD inspection reports a positive face count.
pub fn verify_mcp_cad_inspect_faces(cap: &McpSurfaceActionCapture) -> Result<(), StepError> {
    if !cap.completed_tools.contains("cad_inspect") || cap.cad_face_count == 0 {
        return Err(StepError::Assertion(format!(
            "MCP CAD inspection must report > 0 faces, got {} ({})",
            cap.cad_face_count, cap.detail
        )));
    }
    Ok(())
}

/// Verifies project model listing is non-empty.
pub fn verify_mcp_project_model_list(cap: &McpSurfaceActionCapture) -> Result<(), StepError> {
    if !cap.completed_tools.contains("project_models") || cap.model_count == 0 {
        return Err(StepError::Assertion(format!(
            "MCP project_models must list > 0 models, got {} ({})",
            cap.model_count, cap.detail
        )));
    }
    Ok(())
}

/// Verifies materials catalog lists at least 13 built-in materials.
pub fn verify_mcp_catalog_materials(cap: &McpSurfaceActionCapture) -> Result<(), StepError> {
    if !cap.completed_tools.contains("materials_list") || cap.material_count < 13 {
        return Err(StepError::Assertion(format!(
            "MCP materials_list must list >= 13 materials, got {}",
            cap.material_count
        )));
    }
    Ok(())
}

/// Verifies machine and post-processor catalogs are non-empty.
pub fn verify_mcp_catalog_machines_and_posts(
    cap: &McpSurfaceActionCapture,
) -> Result<(), StepError> {
    if !cap.completed_tools.contains("machines_manage")
        || !cap.completed_tools.contains("posts_manage")
        || cap.machine_count == 0
        || cap.post_count == 0
    {
        return Err(StepError::Assertion(format!(
            "MCP machine/post catalogs must be non-empty (machines={}, posts={})",
            cap.machine_count, cap.post_count
        )));
    }
    Ok(())
}

/// Verifies advisor_check returned a structured report object.
pub fn verify_mcp_advisor_report(cap: &McpSurfaceActionCapture) -> Result<(), StepError> {
    if !cap.completed_tools.contains("advisor_check") || !cap.advisor_ok {
        return Err(StepError::Assertion(format!(
            "MCP advisor_check did not return a structured report: {}",
            cap.detail
        )));
    }
    Ok(())
}

/// Verifies read-only mutation refusal with write-enable guidance (atomic check).
pub fn verify_readonly_mutations_refused_only(
    cap: &McpReadOnlySecurityCapture,
) -> Result<(), StepError> {
    if !cap.mutating_calls_refused {
        return Err(StepError::Assertion(
            "read-only automation server must refuse mutating tool calls".to_string(),
        ));
    }
    if !cap.refused_with_write_guidance {
        return Err(StepError::Assertion(
            "read-only rejection must include write-enable guidance".to_string(),
        ));
    }
    Ok(())
}

/// Verifies path-traversal and out-of-workspace file requests are refused (atomic check).
pub fn verify_path_traversal_refused_only(
    cap: &McpReadOnlySecurityCapture,
) -> Result<(), StepError> {
    if !cap.traversal_path_refused || !cap.sibling_escape_path_refused {
        return Err(StepError::Assertion(format!(
            "out-of-workspace path requests must be refused (traversal_refused={}, sibling_refused={})",
            cap.traversal_path_refused, cap.sibling_escape_path_refused
        )));
    }
    Ok(())
}

/// Verifies the read-only automation project manifest remained unchanged.
pub fn verify_readonly_manifest_unchanged(
    cap: &McpReadOnlySecurityCapture,
) -> Result<(), StepError> {
    if !cap.project_unmodified {
        return Err(StepError::Assertion(
            "project manifest was modified despite read-only enforcement".to_string(),
        ));
    }
    Ok(())
}

/// Verifies read-only mutation refusal with write-enable guidance and unmodified project.
#[cfg(test)]
pub fn verify_readonly_mutations_refused(
    cap: &McpReadOnlySecurityCapture,
) -> Result<(), StepError> {
    verify_readonly_mutations_refused_only(cap)?;
    verify_readonly_manifest_unchanged(cap)
}

/// Verifies path-traversal and out-of-workspace file requests are refused without mutating state.
#[cfg(test)]
pub fn verify_path_traversal_refused(cap: &McpReadOnlySecurityCapture) -> Result<(), StepError> {
    verify_path_traversal_refused_only(cap)?;
    verify_readonly_manifest_unchanged(cap)
}

/// Verifies a domain tool group capture (retained for existing negative tests).
#[cfg(test)]
pub fn verify_domain_tools_capture(
    cap: &McpDomainToolsCapture,
    required_tools: &[&str],
    require_backplot_and_bundle: bool,
) -> Result<(), StepError> {
    let missing: Vec<&str> = required_tools
        .iter()
        .copied()
        .filter(|t| !cap.completed_tools.contains(*t))
        .collect();
    if !missing.is_empty() {
        return Err(StepError::Assertion(format!(
            "domain automation workflow did not exercise required MCP tools: {missing:?}"
        )));
    }
    if require_backplot_and_bundle {
        if !cap.verify_gcode_passed {
            return Err(StepError::Assertion(
                "MCP verify_gcode tool did not report passed=true".to_string(),
            ));
        }
        if !cap.bundle_unpacked_exists {
            return Err(StepError::Assertion(
                "MCP bundle_manage pack/unpack did not produce an unpacked project manifest"
                    .to_string(),
            ));
        }
    }
    if !cap.project_valid {
        return Err(StepError::Assertion(
            "project did not remain valid after domain MCP tool workflow".to_string(),
        ));
    }
    Ok(())
}

/// Verifies MCP resource catalog & read capture.
pub fn verify_mcp_resources_capture(cap: &McpResourcesCapture) -> Result<(), StepError> {
    for &uri in REQUIRED_STATIC_RESOURCE_URIS {
        if !cap.listed_static_uris.contains(uri) {
            return Err(StepError::Assertion(format!(
                "resources/list missing static resource URI '{uri}'"
            )));
        }
        if !cap.read_static_uris.contains(uri) {
            return Err(StepError::Assertion(format!(
                "static resource URI '{uri}' was not read"
            )));
        }
    }
    for &tpl in REQUIRED_RESOURCE_TEMPLATE_URIS {
        if !cap.listed_template_uris.contains(tpl) {
            return Err(StepError::Assertion(format!(
                "resources/templates/list missing template URI '{tpl}'"
            )));
        }
    }
    if !cap.manifest_parsed_ok {
        return Err(StepError::Assertion(
            "chipcutter://project/manifest did not parse as a valid ProjectDocument".to_string(),
        ));
    }
    if !cap.summary_has_project_name {
        return Err(StepError::Assertion(
            "chipcutter://project/summary missing non-empty project_name".to_string(),
        ));
    }
    if cap.material_count < 13
        || cap.machine_count == 0
        || cap.post_count == 0
        || cap.global_tool_count == 0
        || cap.sample_count == 0
    {
        return Err(StepError::Assertion(format!(
            "catalog resource counts incomplete: materials={}, machines={}, posts={}, global_tools={}, samples={}",
            cap.material_count,
            cap.machine_count,
            cap.post_count,
            cap.global_tool_count,
            cap.sample_count,
        )));
    }
    if !cap.setup_resource_id_matched || !cap.operation_resource_id_matched {
        return Err(StepError::Assertion(format!(
            "parameterized setup/operation resource read mismatch: setup_ok={}, op_ok={}",
            cap.setup_resource_id_matched, cap.operation_resource_id_matched
        )));
    }
    Ok(())
}

/// Verifies guided machinist prompt capture.
pub fn verify_mcp_prompts_capture(cap: &McpPromptsCapture) -> Result<(), StepError> {
    for &name in REQUIRED_GUIDED_PROMPT_NAMES {
        if !cap.listed_prompt_names.contains(name) {
            return Err(StepError::Assertion(format!(
                "prompts/list missing required guided prompt '{name}'"
            )));
        }
        let rendered = cap
            .rendered_prompt_messages
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, body)| body.as_str())
            .unwrap_or("");
        if rendered.trim().is_empty() {
            return Err(StepError::Assertion(format!(
                "guided prompt '{name}' rendered an empty message"
            )));
        }
    }
    if !cap.parameter_echo_checks_passed {
        return Err(StepError::Assertion(
            "one or more guided prompt messages omitted caller-supplied parameters".to_string(),
        ));
    }
    Ok(())
}

/// Verifies combined read-only security & workspace-escape capture.
#[cfg(test)]
pub fn verify_readonly_security_capture(cap: &McpReadOnlySecurityCapture) -> Result<(), StepError> {
    verify_readonly_mutations_refused(cap)?;
    verify_path_traversal_refused(cap)
}

/// Verifies `stdio` transport capture.
pub fn verify_stdio_transport_capture(cap: &McpStdioTransportCapture) -> Result<(), StepError> {
    if !cap.initialize_ok {
        return Err(StepError::Assertion(
            "stdio MCP initialize handshake did not return serverInfo and protocolVersion"
                .to_string(),
        ));
    }
    if cap.tools_count < 40 || cap.resources_count < 7 || cap.prompts_count < 4 {
        return Err(StepError::Assertion(format!(
            "stdio catalog counts too small: tools={}, resources={}, prompts={}",
            cap.tools_count, cap.resources_count, cap.prompts_count
        )));
    }
    if cap.expected_project_name.trim().is_empty()
        || cap.project_info_name != cap.expected_project_name
        || cap.summary_resource_name != cap.expected_project_name
    {
        return Err(StepError::Assertion(format!(
            "stdio project inspection mismatch: expected='{}', project_info='{}', summary='{}'",
            cap.expected_project_name, cap.project_info_name, cap.summary_resource_name
        )));
    }
    Ok(())
}

/// Verifies live desktop focus/select/setup-part capture.
pub fn verify_gui_focus_and_model_capture(cap: &McpGuiFocusCapture) -> Result<(), StepError> {
    if !cap.focus_item_ok {
        return Err(StepError::Assertion(
            "gui_focus_item did not focus the requested Project Browser operation item".to_string(),
        ));
    }
    if !cap.select_model_ok {
        return Err(StepError::Assertion(
            "gui_select_model did not select the target 3D model in desktop Inspector".to_string(),
        ));
    }
    if !cap.focus_setup_part_ok
        || cap.target_model_id.is_empty()
        || cap.reported_model_id != cap.target_model_id
        || !cap.gizmo_enabled
    {
        return Err(StepError::Assertion(format!(
            "gui_focus_setup_part failed: ok={}, target='{}', reported='{}', gizmo_enabled={}",
            cap.focus_setup_part_ok, cap.target_model_id, cap.reported_model_id, cap.gizmo_enabled
        )));
    }
    Ok(())
}

/// Verifies live desktop standalone backplot capture.
pub fn verify_gui_backplot_capture(cap: &McpGuiBackplotCapture) -> Result<(), StepError> {
    if !cap.in_backplot_mode {
        return Err(StepError::Assertion(
            "desktop workspace did not switch into WorkspaceMode::GCodeBackplot".to_string(),
        ));
    }
    if !cap.report_passed {
        return Err(StepError::Assertion(
            "standalone backplot report did not pass for valid multi-pass external G-code"
                .to_string(),
        ));
    }
    if cap.removed_volume_mm3 <= 0.0 {
        return Err(StepError::Assertion(format!(
            "standalone backplot removed_volume_mm3 must be > 0, got {}",
            cap.removed_volume_mm3
        )));
    }
    if !cap.project_unmutated {
        return Err(StepError::Assertion(
            "gui_open_gcode_backplot mutated or dirtied the active CAM project".to_string(),
        ));
    }
    Ok(())
}

// ── Then Steps (strictly read-only) ──────────────────────────────────────────────────────────────

fn check_surface(world: &mut BddWorld, label: &str, required: &[&str]) -> Result<(), StepError> {
    let cap = world
        .mcp_automation
        .full_surface
        .surface_action
        .clone()
        .ok_or_else(|| StepError::MissingState("mcp_full_surface.surface_action".to_string()))?;
    world.record_observation(label, cap.detail.clone());
    verify_mcp_surface_action_capture(&cap, required)
}

fn then_cad_inspect_positive_faces(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_automation
        .full_surface
        .surface_action
        .clone()
        .ok_or_else(|| StepError::MissingState("mcp_full_surface.surface_action".to_string()))?;
    world.record_observation("mcp_cad_faces", cap.cad_face_count.to_string());
    verify_mcp_cad_inspect_faces(&cap)
}

fn then_project_model_list_non_empty(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_automation
        .full_surface
        .surface_action
        .clone()
        .ok_or_else(|| StepError::MissingState("mcp_full_surface.surface_action".to_string()))?;
    world.record_observation("mcp_model_count", cap.model_count.to_string());
    verify_mcp_project_model_list(&cap)
}

fn then_catalog_lists_materials(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_automation
        .full_surface
        .surface_action
        .clone()
        .ok_or_else(|| StepError::MissingState("mcp_full_surface.surface_action".to_string()))?;
    world.record_observation("mcp_materials", cap.material_count.to_string());
    verify_mcp_catalog_materials(&cap)
}

fn then_catalog_lists_machines_and_posts(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_automation
        .full_surface
        .surface_action
        .clone()
        .ok_or_else(|| StepError::MissingState("mcp_full_surface.surface_action".to_string()))?;
    world.record_observation(
        "mcp_machines_posts",
        format!("machines={} posts={}", cap.machine_count, cap.post_count),
    );
    verify_mcp_catalog_machines_and_posts(&cap)
}

fn then_advisor_returns_report(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_automation
        .full_surface
        .surface_action
        .clone()
        .ok_or_else(|| StepError::MissingState("mcp_full_surface.surface_action".to_string()))?;
    world.record_observation("mcp_advisor_ok", cap.advisor_ok.to_string());
    verify_mcp_advisor_report(&cap)
}

fn then_every_automation_resource_returns_structured_data(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world.mcp_automation.full_surface.resources.clone();
    world.record_observation(
        "mcp_resources",
        format!(
            "static={} templates={} materials={}",
            cap.read_static_uris.len(),
            cap.listed_template_uris.len(),
            cap.material_count
        ),
    );
    verify_mcp_resources_capture(&cap)
}

fn then_every_guided_prompt_resolves_with_params(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world.mcp_automation.full_surface.prompts.clone();
    world.record_observation(
        "mcp_prompts",
        format!("rendered={}", cap.rendered_prompt_messages.len()),
    );
    verify_mcp_prompts_capture(&cap)
}

fn then_readonly_mutations_refused_atomic(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world.mcp_automation.full_surface.readonly_security.clone();
    world.record_observation(
        "readonly_mutations_refused",
        format!(
            "refused={} guidance={}",
            cap.mutating_calls_refused, cap.refused_with_write_guidance
        ),
    );
    verify_readonly_mutations_refused_only(&cap)
}

fn then_path_traversal_refused_atomic(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world.mcp_automation.full_surface.readonly_security.clone();
    world.record_observation(
        "path_traversal_refused",
        format!(
            "traversal={} sibling={}",
            cap.traversal_path_refused, cap.sibling_escape_path_refused
        ),
    );
    verify_path_traversal_refused_only(&cap)
}

fn then_readonly_manifest_unchanged(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world.mcp_automation.full_surface.readonly_security.clone();
    world.record_observation(
        "readonly_manifest_unchanged",
        cap.project_unmodified.to_string(),
    );
    verify_readonly_manifest_unchanged(&cap)
}

fn then_stdio_transport_returns_consistent_results(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world.mcp_automation.full_surface.stdio_transport.clone();
    world.record_observation(
        "stdio_transport",
        format!(
            "tools={} resources={} prompts={} project={}",
            cap.tools_count, cap.resources_count, cap.prompts_count, cap.project_info_name
        ),
    );
    verify_stdio_transport_capture(&cap)
}

fn then_desktop_focuses_item_model_and_setup_part(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("gui_focus_and_select")?;
    let cap = world
        .mcp_automation
        .full_surface
        .gui_focus
        .clone()
        .ok_or_else(|| StepError::MissingState("mcp_full_surface.gui_focus".to_string()))?;
    world.record_observation(
        "gui_focus",
        format!(
            "model={} gizmo={}",
            cap.reported_model_id, cap.gizmo_enabled
        ),
    );
    verify_gui_focus_and_model_capture(&cap)
}

fn then_desktop_opens_external_gcode_in_backplot_mode(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("gui_open_gcode_backplot")?;
    let cap = world
        .mcp_automation
        .full_surface
        .gui_backplot
        .clone()
        .ok_or_else(|| StepError::MissingState("mcp_full_surface.gui_backplot".to_string()))?;
    world.record_observation(
        "gui_backplot",
        format!(
            "passed={} removed_mm3={:.2} unmutated={}",
            cap.report_passed, cap.removed_volume_mm3, cap.project_unmutated
        ),
    );
    verify_gui_backplot_capture(&cap)
}
