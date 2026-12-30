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
    McpPromptsCapture, McpResourcesCapture, McpStdioTransportCapture, McpSurfaceAction,
    McpSurfaceActionCapture, McpWorkspaceEscapeCapture,
};
use crate::{
    registry::{StepError, StepRegistry},
    steps::params::{
        McpFixtureKeepoutToolAction, McpOpBundleAction, McpProjectQueryAction, McpResourceKind,
        McpSetupCatalogAction,
    },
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
    pub surface_action: Option<McpSurfaceActionCapture>,
    pub resources: McpResourcesCapture,
    pub prompts: McpPromptsCapture,
    pub workspace_escape: McpWorkspaceEscapeCapture,
    pub stdio_transport: McpStdioTransportCapture,
    pub gui_focus: Option<McpGuiFocusCapture>,
    pub gui_backplot: Option<McpGuiBackplotCapture>,
}

/// Registers step templates and verifiers for `mcp_full_surface_and_resources.feature`.
pub fn register(reg: &mut StepRegistry) {
    reg.given(
        "a vise fixture exists on the primary setup",
        given_vise_fixture_exists_on_primary_setup,
    );
    reg.given(
        "a packed automation project bundle exists on disk",
        |world| run_surface_action(world, McpSurfaceAction::BundleSeedPacked),
    );

    reg.when_param(
        "I run automation project action {action:McpProjectQueryAction}",
        |w, action: McpProjectQueryAction| {
            run_surface_action(
                w,
                match action {
                    McpProjectQueryAction::ProjectNewPure2d => McpSurfaceAction::ProjectNewPure2d,
                    McpProjectQueryAction::ProjectSave => McpSurfaceAction::ProjectSave,
                    McpProjectQueryAction::ProjectSwapMilo => McpSurfaceAction::ProjectSwapMachine,
                    McpProjectQueryAction::MeasureEntities => McpSurfaceAction::MeasureEntities,
                    McpProjectQueryAction::ReachAnalysis => McpSurfaceAction::ReachAnalysis,
                },
            )
        },
    );
    reg.then_param(
        "local automation confirms project action {action:McpProjectQueryAction}",
        |w, action: McpProjectQueryAction| {
            let (k, req): (&str, &[&str]) = match action {
                McpProjectQueryAction::ProjectNewPure2d => ("mcp_project_new", &["project_new"]),
                McpProjectQueryAction::ProjectSave => ("mcp_project_save", &["project_save"]),
                McpProjectQueryAction::ProjectSwapMilo => {
                    ("mcp_project_swap", &["project_swap_machine"])
                }
                McpProjectQueryAction::MeasureEntities => ("mcp_measure", &["measure"]),
                McpProjectQueryAction::ReachAnalysis => ("mcp_reach", &["reach_analyze"]),
            };
            check_surface(w, k, req)
        },
    );
    reg.when(
        "I inspect the project model through local automation",
        |w| run_surface_action(w, McpSurfaceAction::CadInspect),
    );
    reg.when_param(
        "I run automation setup or catalog action {action:McpSetupCatalogAction}",
        |w, action: McpSetupCatalogAction| {
            run_surface_action(
                w,
                match action {
                    McpSetupCatalogAction::SetupInspect => McpSurfaceAction::SetupInspect,
                    McpSetupCatalogAction::SetupDuplicate => McpSurfaceAction::SetupDuplicate,
                    McpSetupCatalogAction::SetupRenameSecondary => {
                        McpSurfaceAction::SetupRenameSecondary
                    }
                    McpSetupCatalogAction::SetupRemoveSecondary => {
                        McpSurfaceAction::SetupRemoveSecondary
                    }
                    McpSetupCatalogAction::SketchCreate => McpSurfaceAction::SketchCreateAndList,
                    McpSetupCatalogAction::SampleCatalogList => McpSurfaceAction::SampleCatalogList,
                },
            )
        },
    );
    reg.then_param(
        "local automation confirms setup or catalog action {action:McpSetupCatalogAction}",
        |w, action: McpSetupCatalogAction| {
            let (k, req): (&str, &[&str]) = match action {
                McpSetupCatalogAction::SetupInspect => {
                    ("mcp_setup_inspect", &["setup_list", "setup_inspect"])
                }
                McpSetupCatalogAction::SetupDuplicate => {
                    ("mcp_setup_dup", &["setup_manage", "setup_list"])
                }
                McpSetupCatalogAction::SetupRenameSecondary => {
                    ("mcp_setup_rename", &["setup_manage", "setup_list"])
                }
                McpSetupCatalogAction::SetupRemoveSecondary => {
                    ("mcp_setup_remove", &["setup_manage", "setup_list"])
                }
                McpSetupCatalogAction::SketchCreate => {
                    ("mcp_sketch", &["sketch_manage", "sketch_list"])
                }
                McpSetupCatalogAction::SampleCatalogList => ("mcp_samples", &["samples_manage"]),
            };
            check_surface(w, k, req)
        },
    );
    reg.when_param(
        "I run automation fixture or tool action {action:McpFixtureKeepoutToolAction}",
        |w, action: McpFixtureKeepoutToolAction| {
            run_surface_action(
                w,
                match action {
                    McpFixtureKeepoutToolAction::ViseAdd => McpSurfaceAction::WorkholdingViseAdd,
                    McpFixtureKeepoutToolAction::ViseRemove => {
                        McpSurfaceAction::WorkholdingViseRemove
                    }
                    McpFixtureKeepoutToolAction::KeepoutAdd => McpSurfaceAction::KeepoutAdd,
                    McpFixtureKeepoutToolAction::KeepoutRemove => McpSurfaceAction::KeepoutRemove,
                    McpFixtureKeepoutToolAction::ToolAdd => McpSurfaceAction::ProjectToolAdd,
                    McpFixtureKeepoutToolAction::ToolRemoveSpare => {
                        McpSurfaceAction::ProjectToolRemoveSpare
                    }
                },
            )
        },
    );
    reg.then_param(
        "local automation confirms fixture or tool action {action:McpFixtureKeepoutToolAction}",
        |w, action: McpFixtureKeepoutToolAction| {
            let (k, req): (&str, &[&str]) = match action {
                McpFixtureKeepoutToolAction::ViseAdd => {
                    ("mcp_vise_add", &["workholding_add", "workholding_list"])
                }
                McpFixtureKeepoutToolAction::ViseRemove => (
                    "mcp_vise_remove",
                    &["workholding_remove", "workholding_list"],
                ),
                McpFixtureKeepoutToolAction::KeepoutAdd => ("mcp_keepout_add", &["keepout_manage"]),
                McpFixtureKeepoutToolAction::KeepoutRemove => {
                    ("mcp_keepout_remove", &["keepout_manage"])
                }
                McpFixtureKeepoutToolAction::ToolAdd => {
                    ("mcp_tool_add", &["tools_manage", "tools_list"])
                }
                McpFixtureKeepoutToolAction::ToolRemoveSpare => {
                    ("mcp_tool_remove", &["tools_manage", "tools_list"])
                }
            };
            check_surface(w, k, req)
        },
    );
    reg.when("I list shop catalogs through local automation", |w| {
        run_surface_action(w, McpSurfaceAction::ShopCatalogsList)
    });
    reg.when_param(
        "I run automation operation or bundle action {action:McpOpBundleAction}",
        |w, action: McpOpBundleAction| {
            run_surface_action(
                w,
                match action {
                    McpOpBundleAction::OpAddFacing => McpSurfaceAction::OperationAddFacing,
                    McpOpBundleAction::OpEditFacing => McpSurfaceAction::OperationEditFacing,
                    McpOpBundleAction::OpRemoveFacing => McpSurfaceAction::OperationRemoveFacing,
                    McpOpBundleAction::VerifyGcodeValid => McpSurfaceAction::VerifyGcodeValid,
                    McpOpBundleAction::BundlePack => McpSurfaceAction::BundlePack,
                    McpOpBundleAction::BundleUnpack => McpSurfaceAction::BundleUnpack,
                },
            )
        },
    );
    reg.then_param(
        "local automation confirms operation or bundle action {action:McpOpBundleAction}",
        |w, action: McpOpBundleAction| {
            let (k, req): (&str, &[&str]) = match action {
                McpOpBundleAction::OpAddFacing => ("mcp_op_add", &["op_add", "op_inspect"]),
                McpOpBundleAction::OpEditFacing => {
                    ("mcp_op_edit", &["op_edit", "op_select", "op_inspect"])
                }
                McpOpBundleAction::OpRemoveFacing => ("mcp_op_remove", &["op_manage", "op_list"]),
                McpOpBundleAction::VerifyGcodeValid => ("mcp_verify_gcode", &["verify_gcode"]),
                McpOpBundleAction::BundlePack => ("mcp_bundle_pack", &["bundle_manage"]),
                McpOpBundleAction::BundleUnpack => ("mcp_bundle_unpack", &["bundle_manage"]),
            };
            check_surface(w, k, req)
        },
    );
    reg.when(
        "I run the machinability advisor check through local automation",
        |w| run_surface_action(w, McpSurfaceAction::AdvisorAndValidate),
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
        "I request path-traversal and out-of-workspace files through the automation server",
        |world| run_surface_action(world, McpSurfaceAction::ProbePathTraversalEscapes),
    );
    reg.when(
        "I send inspection queries over the standard-IO automation transport",
        when_send_stdio_queries,
    );
    reg.when(
        "I navigate desktop selection targets through desktop automation",
        when_run_gui_focus_workflow,
    );
    reg.when(
        "I open the external G-code in backplot mode through desktop automation",
        when_run_gui_backplot_workflow,
    );

    reg.then(
        "local automation CAD inspection reports a positive face count",
        then_slot!(mcp_automation.full_surface.surface_action, obs: "mcp_cad_faces" => |cap| cap.cad_face_count.to_string(), verify_mcp_cad_inspect_faces),
    );
    reg.then(
        "local automation reports a non-empty project model list",
        then_slot!(mcp_automation.full_surface.surface_action, obs: "mcp_model_count" => |cap| cap.model_count.to_string(), verify_mcp_project_model_list),
    );
    reg.then(
        "local automation lists at least 13 materials",
        then_slot!(mcp_automation.full_surface.surface_action, obs: "mcp_materials" => |cap| cap.material_count.to_string(), verify_mcp_catalog_materials),
    );
    reg.then(
        "local automation lists built-in machines and post-processors",
        then_catalog_lists_machines_and_posts,
    );
    reg.then(
        "the machinability advisor returns a structured report",
        then_slot!(mcp_automation.full_surface.surface_action, obs: "mcp_advisor_ok" => |cap| cap.advisor_ok.to_string(), verify_mcp_advisor_report),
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
        "out-of-workspace file paths are refused",
        then_path_traversal_refused_atomic,
    );
    reg.then(
        "the automation project manifest is unchanged",
        then_automation_manifest_unchanged,
    );
    reg.then(
        "standard-IO automation transport returns matching project names and catalog counts",
        then_stdio_transport_returns_consistent_results,
    );
    reg.then(
        "the desktop workspace focuses the requested browser item",
        |world| {
            world.require_gui("gui_focus_item")?;
            let cap = require_state!(world.mcp_automation.full_surface.gui_focus.clone());
            verify_gui_focus_item_ok(&cap)
        },
    );
    reg.then("the desktop workspace selects the target model", |world| {
        world.require_gui("gui_select_model")?;
        let cap = require_state!(world.mcp_automation.full_surface.gui_focus.clone());
        verify_gui_select_model_ok(&cap)
    });
    reg.then(
        "the desktop workspace frames the setup part",
        then_desktop_frames_setup_part,
    );
    reg.then(
        "the desktop workspace opens the external G-code program in standalone backplot mode with positive removed volume",
        then_desktop_opens_external_gcode_in_backplot_mode,
    );
}

// ── Given ────────────────────────────────────────────────────────────────────────────────────────

fn given_vise_fixture_exists_on_primary_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world.edit_project_doc()?;
    let setup = require_state!(project.setups.first_mut(), "primary setup");
    setup
        .fixtures
        .push(FixtureBody::default_vise("fix_vise_mcp", "Workflow Vise"));
    Ok(())
}

// ── Shared Surface Dispatcher ────────────────────────────────────────────────────────────────────

fn run_surface_action(world: &mut BddWorld, action: McpSurfaceAction) -> Result<(), StepError> {
    let project = require_state!(world.project_doc().cloned(), "project");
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
    if let Some(sec) = cap.workspace_escape.clone() {
        world.mcp_automation.full_surface.workspace_escape = sec;
    }
    world.mcp_automation.full_surface.surface_action = Some(cap);
    Ok(())
}

// ── When Steps ───────────────────────────────────────────────────────────────────────────────────

fn when_read_automation_resource(
    world: &mut BddWorld,
    kind: McpResourceKind,
) -> Result<(), StepError> {
    let project = require_state!(world.project_doc().cloned(), "project");
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let mut acc = world.mcp_automation.full_surface.resources.clone();
    world
        .driver
        .mcp_read_resources(kind, &project, model_bytes, &mut acc)?;
    world.mark_driver_exercised();
    world.mcp_automation.full_surface.resources = acc;
    Ok(())
}

fn when_request_guided_machining_templates_prompt(world: &mut BddWorld) -> Result<(), StepError> {
    let project = require_state!(world.project_doc().cloned(), "project");
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let cap = world.driver.mcp_get_guided_prompts(&project, model_bytes)?;
    world.mark_driver_exercised();
    world.mcp_automation.full_surface.prompts = cap;
    Ok(())
}

fn when_send_stdio_queries(world: &mut BddWorld) -> Result<(), StepError> {
    let project = require_state!(world.project_doc().cloned(), "project");
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let cap = world.driver.mcp_run_stdio_queries(&project, model_bytes)?;
    world.mark_driver_exercised();
    world.mcp_automation.full_surface.stdio_transport = cap;
    Ok(())
}

fn when_run_gui_focus_workflow(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("gui_focus_and_select")?;
    let live = require_state!(world.mcp_automation.gui_live_session.as_mut());
    let focus_cap = live.run_focus_and_select_workflow()?;
    world.mcp_automation.full_surface.gui_focus = Some(focus_cap);
    world.mark_driver_exercised();
    Ok(())
}

fn when_run_gui_backplot_workflow(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("gui_open_gcode_backplot")?;
    let gcode_text = require_state!(
        world
            .simulation
            .backplot
            .pending_programs
            .first()
            .map(|p| p.gcode_text.clone())
    );
    let live = require_state!(world.mcp_automation.gui_live_session.as_mut());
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
    ensure_step!(
        missing.is_empty(),
        "MCP surface action did not execute required tools: {missing:?}"
    );
    ensure_step!(
        cap.passed,
        "MCP surface action failed concrete verification: {}",
        cap.detail
    );
    Ok(())
}

define_capture_verifiers! {
    pub fn verify_mcp_cad_inspect_faces(cap: &McpSurfaceActionCapture) => cap.completed_tools.contains("cad_inspect") && cap.cad_face_count != 0, "MCP CAD inspection must report > 0 faces, got {} ({})",
        cap.cad_face_count,
        cap.detail;
    pub fn verify_mcp_project_model_list(cap: &McpSurfaceActionCapture) => cap.completed_tools.contains("project_models") && cap.model_count != 0, "MCP project_models must list > 0 models, got {} ({})",
        cap.model_count,
        cap.detail;
    pub fn verify_mcp_catalog_materials(cap: &McpSurfaceActionCapture) => cap.completed_tools.contains("materials_list") && cap.material_count >= 13, "MCP materials_list must list >= 13 materials, got {}",
        cap.material_count;
    pub fn verify_mcp_catalog_machines_and_posts(cap: &McpSurfaceActionCapture) => cap.completed_tools.contains("machines_manage")
            && cap.completed_tools.contains("posts_manage")
            && cap.machine_count != 0
            && cap.post_count != 0, "MCP machine/post catalogs must be non-empty (machines={}, posts={})",
        cap.machine_count,
        cap.post_count;
    pub fn verify_mcp_advisor_report(cap: &McpSurfaceActionCapture) => cap.completed_tools.contains("advisor_check") && cap.advisor_ok, "MCP advisor_check did not return a structured report: {}",
        cap.detail;
    pub fn verify_path_traversal_refused_only(cap: &McpWorkspaceEscapeCapture) => cap.traversal_path_refused && cap.sibling_escape_path_refused, "out-of-workspace path requests must be refused (traversal_refused={}, sibling_refused={})",
        cap.traversal_path_refused,
        cap.sibling_escape_path_refused;
    pub fn verify_automation_manifest_unchanged(cap: &McpWorkspaceEscapeCapture) => cap.project_unmodified, "project manifest was unexpectedly modified after rejected path-traversal request";
}

define_composite_verifiers! {
    #[cfg(test)]
    pub fn verify_path_traversal_refused(cap: &McpWorkspaceEscapeCapture) => [verify_path_traversal_refused_only, verify_automation_manifest_unchanged];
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
    ensure_step!(
        missing.is_empty(),
        "domain automation workflow did not exercise required MCP tools: {missing:?}"
    );
    if require_backplot_and_bundle {
        ensure_step!(
            cap.verify_gcode_passed,
            "MCP verify_gcode tool did not report passed=true"
        );
        ensure_step!(
            cap.bundle_unpacked_exists,
            "MCP bundle_manage pack/unpack did not produce an unpacked project manifest"
        );
    }
    ensure_step!(
        cap.project_valid,
        "project did not remain valid after domain MCP tool workflow"
    );
    Ok(())
}

/// Verifies MCP resource catalog & read capture.
pub fn verify_mcp_resources_capture(cap: &McpResourcesCapture) -> Result<(), StepError> {
    for &uri in REQUIRED_STATIC_RESOURCE_URIS {
        ensure_step!(
            cap.listed_static_uris.contains(uri),
            "resources/list missing static resource URI '{uri}'"
        );
        ensure_step!(
            cap.read_static_uris.contains(uri),
            "static resource URI '{uri}' was not read"
        );
    }
    for &tpl in REQUIRED_RESOURCE_TEMPLATE_URIS {
        ensure_step!(
            cap.listed_template_uris.contains(tpl),
            "resources/templates/list missing template URI '{tpl}'"
        );
    }
    ensure_step!(
        cap.manifest_parsed_ok,
        "chipcutter://project/manifest did not parse as a valid ProjectDocument"
    );
    ensure_step!(
        cap.summary_has_project_name,
        "chipcutter://project/summary missing non-empty project_name"
    );
    ensure_step!(
        cap.material_count >= 13
            && cap.machine_count != 0
            && cap.post_count != 0
            && cap.global_tool_count != 0
            && cap.sample_count != 0,
        "catalog resource counts incomplete: materials={}, machines={}, posts={}, global_tools={}, samples={}",
        cap.material_count,
        cap.machine_count,
        cap.post_count,
        cap.global_tool_count,
        cap.sample_count
    );
    ensure_step!(
        cap.setup_resource_id_matched && cap.operation_resource_id_matched,
        "parameterized setup/operation resource read mismatch: setup_ok={}, op_ok={}",
        cap.setup_resource_id_matched,
        cap.operation_resource_id_matched
    );
    Ok(())
}

/// Verifies guided machinist prompt capture.
pub fn verify_mcp_prompts_capture(cap: &McpPromptsCapture) -> Result<(), StepError> {
    for &name in REQUIRED_GUIDED_PROMPT_NAMES {
        ensure_step!(
            cap.listed_prompt_names.contains(name),
            "prompts/list missing required guided prompt '{name}'"
        );
        let rendered = cap
            .rendered_prompt_messages
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, body)| body.as_str())
            .unwrap_or("");
        ensure_step!(
            !rendered.trim().is_empty(),
            "guided prompt '{name}' rendered an empty message"
        );
    }
    ensure_step!(
        cap.parameter_echo_checks_passed,
        "one or more guided prompt messages omitted caller-supplied parameters"
    );
    Ok(())
}

define_multi_verifiers! {
    pub fn verify_stdio_transport_capture(cap: &McpStdioTransportCapture) {
        cap.initialize_ok => "stdio MCP initialize handshake did not return serverInfo and protocolVersion";
        cap.tools_count >= 40 && cap.resources_count >= 7 && cap.prompts_count >= 4 => "stdio catalog counts too small: tools={}, resources={}, prompts={}",
        cap.tools_count,
        cap.resources_count,
        cap.prompts_count;
        !cap.expected_project_name.trim().is_empty()
            && cap.project_info_name == cap.expected_project_name
            && cap.summary_resource_name == cap.expected_project_name => "stdio project inspection mismatch: expected='{}', project_info='{}', summary='{}'",
        cap.expected_project_name,
        cap.project_info_name,
        cap.summary_resource_name;
    }
}

define_capture_verifiers! {
    pub fn verify_gui_focus_item_ok(cap: &McpGuiFocusCapture) => cap.focus_item_ok, "gui_focus_item did not focus the requested Project Browser operation item";
    pub fn verify_gui_select_model_ok(cap: &McpGuiFocusCapture) => cap.select_model_ok, "gui_select_model did not select the target 3D model in desktop Inspector";
    pub fn verify_gui_frame_setup_part_ok(cap: &McpGuiFocusCapture) => cap.focus_setup_part_ok
            && !cap.target_model_id.is_empty()
            && cap.reported_model_id == cap.target_model_id
            && cap.gizmo_enabled, "gui_focus_setup_part failed: ok={}, target='{}', reported='{}', gizmo_enabled={}",
        cap.focus_setup_part_ok,
        cap.target_model_id,
        cap.reported_model_id,
        cap.gizmo_enabled;
}

define_composite_verifiers! {
    #[cfg(test)]
    pub fn verify_gui_focus_and_model_capture(cap: &McpGuiFocusCapture) => [verify_gui_focus_item_ok, verify_gui_select_model_ok, verify_gui_frame_setup_part_ok];
}

define_multi_verifiers! {
    pub fn verify_gui_backplot_capture(cap: &McpGuiBackplotCapture) {
        cap.in_backplot_mode => "desktop workspace did not switch into WorkspaceMode::GCodeBackplot";
        cap.report_passed => "standalone backplot report did not pass for valid multi-pass external G-code";
        cap.removed_volume_mm3 > 0.0 => "standalone backplot removed_volume_mm3 must be > 0, got {}",
        cap.removed_volume_mm3;
        cap.project_unmutated => "gui_open_gcode_backplot mutated or dirtied the active CAM project";
    }
}

// ── Then Steps (strictly read-only) ──────────────────────────────────────────────────────────────

fn check_surface(world: &mut BddWorld, label: &str, required: &[&str]) -> Result<(), StepError> {
    let cap = require_state!(world.mcp_automation.full_surface.surface_action.clone());
    world.record_observation(label, cap.detail.clone());
    verify_mcp_surface_action_capture(&cap, required)
}

fn then_catalog_lists_machines_and_posts(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = require_state!(world.mcp_automation.full_surface.surface_action.clone());
    world.record_observation(
        "mcp_machines_posts",
        format!("machines={} posts={}", cap.machine_count, cap.post_count),
    );
    verify_mcp_catalog_machines_and_posts(&cap)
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

fn then_path_traversal_refused_atomic(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world.mcp_automation.full_surface.workspace_escape.clone();
    world.record_observation(
        "path_traversal_refused",
        format!(
            "traversal={} sibling={}",
            cap.traversal_path_refused, cap.sibling_escape_path_refused
        ),
    );
    verify_path_traversal_refused_only(&cap)
}

fn then_automation_manifest_unchanged(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world.mcp_automation.full_surface.workspace_escape.clone();
    world.record_observation(
        "automation_manifest_unchanged",
        cap.project_unmodified.to_string(),
    );
    verify_automation_manifest_unchanged(&cap)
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

fn then_desktop_frames_setup_part(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("gui_focus_setup_part")?;
    let cap = require_state!(world.mcp_automation.full_surface.gui_focus.clone());
    world.record_observation(
        "gui_focus",
        format!(
            "model={} gizmo={}",
            cap.reported_model_id, cap.gizmo_enabled
        ),
    );
    verify_gui_frame_setup_part_ok(&cap)
}

fn then_desktop_opens_external_gcode_in_backplot_mode(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("gui_open_gcode_backplot")?;
    let cap = require_state!(world.mcp_automation.full_surface.gui_backplot.clone());
    world.record_observation(
        "gui_backplot",
        format!(
            "passed={} removed_mm3={:.2} unmutated={}",
            cap.report_passed, cap.removed_volume_mm3, cap.project_unmutated
        ),
    );
    verify_gui_backplot_capture(&cap)
}
