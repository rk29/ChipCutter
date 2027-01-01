//! Shared CAM session state & tool/resource executor (`McpSessionExecutor`).
//!
//! Both [`crate::HeadlessMcpBackend`] (standalone `chipcutter mcp`) and embedded desktop `GuiMcpBackend`
//! (embedded desktop GUI) execute all core CAM tools and resources through this module so
//! schemas, validation, JSON outputs, and diagnostics stay 100% identical.

pub mod backplot;
pub(crate) mod inspect_measure;
pub(crate) mod keepout_setup_config;
#[cfg(test)]
mod models_persistence_tests;
pub(crate) mod nesting_patterns;
pub(crate) mod op_config_advisor;
pub(crate) mod ops_pipeline;
pub(crate) mod project_cad;
#[cfg(test)]
mod project_tools_tests;
pub(crate) mod setups_workholding;
pub(crate) mod sim_parity;
pub(crate) mod sketches;
#[cfg(test)]
mod sketches_tests;
pub(crate) mod tools_profiles;
pub(crate) mod workholding_helpers;

use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
};

use chip_cad::{CadDocument, EdgeId, FaceId, MeshUnitKind};
use chip_cam::GeometrySelectionItem;
use chip_machines::{
    GlobalToolCatalog, MachineDefinition, build_global_tool_catalog, builtin_generic_machine,
    load_available_machines_in, resolve_machine_definition_cli_override_in,
    resolve_machine_definition_in,
};
use chip_math::{DisplayUnit, EvalContext, ParamLength};
use chip_project::{
    NewProjectSpec, ProjectDocument, ProjectSession, QueryContext, TempExtractGuard, ToolpathCache,
    compose_setup_cad_document, load_project_part_cads,
};
use chip_sim::SetupSimulationResult;
use chip_sketch::CustomFontMap;
use chip_tools::{
    ProjectMaterialSelection, Tool, ToolLibrary, builtin_workpiece_material_by_id,
    default_global_tool_library_path, load_user_global_tool_library_from,
    preset_store::chipcutter_config_dir,
};
use serde_json::{Value, json};

use crate::protocol::{CallToolResult, McpError, ResourceContent};

/// In-memory loaded CAD/mesh assets paired with a monotonic revision counter for [`ToolpathCache`].
#[derive(Debug)]
pub struct LoadedCadAssets {
    pub part_cads: BTreeMap<String, CadDocument>,
    pub primary_model_id: Option<String>,
    empty_fallback: CadDocument,
    pub cad_revision: u64,
    pub fixture_cads: BTreeMap<String, CadDocument>,
}

impl Default for LoadedCadAssets {
    fn default() -> Self {
        Self {
            part_cads: BTreeMap::new(),
            primary_model_id: None,
            empty_fallback: CadDocument::empty(),
            cad_revision: 0,
            fixture_cads: BTreeMap::new(),
        }
    }
}

impl LoadedCadAssets {
    /// Returns the primary `ModelRole::Part` CAD document (or an empty document for Pure-2D jobs).
    #[must_use]
    pub fn primary_cad(&self) -> &CadDocument {
        if let Some(ref pid) = self.primary_model_id
            && let Some(doc) = self.part_cads.get(pid)
        {
            return doc;
        }
        self.part_cads
            .values()
            .next()
            .unwrap_or(&self.empty_fallback)
    }

    /// Replaces the primary CAD document and advances `cad_revision`.
    pub fn set_primary(&mut self, doc: CadDocument) {
        let key = self
            .primary_model_id
            .clone()
            .unwrap_or_else(|| "model_1".to_string());
        self.primary_model_id = Some(key.clone());
        self.part_cads.insert(key, doc);
        self.cad_revision = self.cad_revision.saturating_add(1).max(1);
    }

    /// Inserts or replaces a loaded part CAD document by `model_id` and advances `cad_revision`.
    pub fn set_part(&mut self, model_id: impl Into<String>, doc: CadDocument) {
        let key = model_id.into();
        if self.primary_model_id.is_none() {
            self.primary_model_id = Some(key.clone());
        }
        self.part_cads.insert(key, doc);
        self.cad_revision = self.cad_revision.saturating_add(1).max(1);
    }

    /// Removes a loaded part CAD document by `model_id` and advances `cad_revision`.
    pub fn remove_part(&mut self, model_id: &str) {
        self.part_cads.remove(model_id);
        if self.primary_model_id.as_deref() == Some(model_id) {
            self.primary_model_id = self.part_cads.keys().next().cloned();
        }
        self.cad_revision = self.cad_revision.saturating_add(1).max(1);
    }

    /// Composes the effective Setup-space [`CadDocument`] for `project.setups[setup_idx]`.
    pub fn composed_setup_cad(
        &self,
        project: &ProjectDocument,
        setup_idx: usize,
    ) -> Result<CadDocument, String> {
        if project.setups.is_empty() {
            return Ok(self.primary_cad().clone());
        }
        let idx = setup_idx.min(project.setups.len().saturating_sub(1));
        compose_setup_cad_document(project, idx, &self.part_cads).map(|c| c.doc)
    }

    /// Reloads all part & fixture CAD assets from disk or `builtin://sample/...` URIs for `project`.
    pub fn reload_for_project(
        &mut self,
        project: &ProjectDocument,
        project_dir: Option<&Path>,
    ) -> Result<(), String> {
        let parts = load_project_part_cads(project, project_dir)
            .map_err(|e| format!("failed to load project part CAD models: {e}"))?;
        self.part_cads = parts;
        self.primary_model_id = project.primary_part_model().map(|m| m.id.clone());
        self.fixture_cads = project.load_fixture_cad_documents(project_dir);
        self.cad_revision = self.cad_revision.saturating_add(1).max(1);
        Ok(())
    }
}

/// Execution context tracking active project path and user config isolation.
#[derive(Debug, Clone, Default)]
pub struct McpSessionContext {
    pub project_path: Option<PathBuf>,
    pub project_dir: Option<PathBuf>,
    pub config_dir: Option<PathBuf>,
}

impl McpSessionContext {
    /// Returns the effective ChipCutter user configuration root directory (`--config-dir`,
    /// `CHIPCUTTER_CONFIG_DIR`, or OS user config dir).
    #[must_use]
    pub fn effective_config_dir(&self) -> Option<PathBuf> {
        self.config_dir.clone().or_else(chipcutter_config_dir)
    }

    /// Returns the user machines subdirectory (`<config_dir>/machines`).
    #[must_use]
    pub fn user_machines_dir(&self) -> Option<PathBuf> {
        self.effective_config_dir().map(|d| d.join("machines"))
    }

    /// Returns the user posts subdirectory (`<config_dir>/posts`).
    #[must_use]
    pub fn user_posts_dir(&self) -> Option<PathBuf> {
        self.effective_config_dir().map(|d| d.join("posts"))
    }

    /// Returns the user global tool library path (`<config_dir>/default.tools.toml`).
    #[must_use]
    pub fn user_global_tools_path(&self) -> Option<PathBuf> {
        if let Some(cfg) = &self.config_dir {
            Some(cfg.join("default.tools.toml"))
        } else {
            default_global_tool_library_path()
        }
    }
}

/// Complete mutable session state owned by [`crate::HeadlessMcpBackend`].
pub struct McpSessionState {
    pub session: ProjectSession,
    pub assets: LoadedCadAssets,
    pub toolpath_cache: ToolpathCache,
    /// Per-setup cached simulation results keyed by `Setup.id`, populated by `simulate` and
    /// invalidated automatically whenever project/setup/operation/stock/WCS/geometry state mutates.
    pub sim_results: BTreeMap<String, SetupSimulationResult>,
    pub context: McpSessionContext,
    pub(crate) _chipz_temp_guard: Option<TempExtractGuard>,
}

impl McpSessionState {
    /// Creates an empty default session with optional `config_dir`.
    #[must_use]
    pub fn new(config_dir: Option<PathBuf>) -> Self {
        let session = ProjectSession::create_new(NewProjectSpec::new("Untitled MCP Project"))
            .unwrap_or_else(|_| ProjectSession::new(ProjectDocument::new("Untitled MCP Project")));
        Self {
            session,
            assets: LoadedCadAssets::default(),
            toolpath_cache: ToolpathCache::new(256),
            sim_results: BTreeMap::new(),
            context: McpSessionContext {
                project_path: None,
                project_dir: None,
                config_dir,
            },
            _chipz_temp_guard: None,
        }
    }

    /// Returns a read-only reference to the active [`ProjectDocument`].
    #[must_use]
    pub fn project(&self) -> &ProjectDocument {
        self.session.doc()
    }

    /// Opens an existing `.chip.toml` or `.chipz` bundle into this session.
    pub fn open_project_path(&mut self, path: &Path) -> Result<(), String> {
        let opened = ProjectSession::open_or_chipz(path)
            .map_err(|e| format!("failed to open '{}': {e}", path.display()))?;
        if self
            .assets
            .reload_for_project(opened.session.doc(), opened.dir())
            .is_err()
        {
            self.assets = LoadedCadAssets::default();
        }
        self.session
            .replace_document(opened.session.into_document());
        self.toolpath_cache = ToolpathCache::new(256);
        self.sim_results.clear();
        self.context.project_path = Some(path.to_path_buf());
        self.context.project_dir = opened.dir;
        self._chipz_temp_guard = opened.guard;
        Ok(())
    }
}

/// Computes the set of setup IDs (starting from `seed_setup_id`) transitively impacted by a setup
/// or operation mutation via `carryover_from_setup_id`.
fn collect_setup_and_carryover_dependents(
    project: &ProjectDocument,
    seed_setup_id: &str,
) -> Vec<String> {
    let mut visited = Vec::new();
    let mut queue = VecDeque::new();
    visited.push(seed_setup_id.to_string());
    queue.push_back(seed_setup_id.to_string());
    while let Some(cur) = queue.pop_front() {
        for s in &project.setups {
            if s.carryover_from_setup_id.as_deref() == Some(cur.as_str())
                && !visited.iter().any(|v| v == &s.id)
            {
                visited.push(s.id.clone());
                queue.push_back(s.id.clone());
            }
        }
    }
    visited
}

enum SimInvalidationPlan {
    None,
    All,
    Setups(Vec<String>),
}

fn plan_sim_invalidation(
    project: &ProjectDocument,
    name: &str,
    args: &Value,
) -> SimInvalidationPlan {
    let action = arg_str(args, "action").unwrap_or("");
    match name {
        "project_new" | "project_open" => SimInvalidationPlan::All,
        "samples_manage" if action.eq_ignore_ascii_case("load") => SimInvalidationPlan::All,
        "project_set_properties" | "cad_import_mesh" | "cad_import_2d" | "workholding_wizard" => {
            SimInvalidationPlan::All
        }
        "project_swap_machine" if !arg_bool(args, "dry_run").unwrap_or(false) => {
            SimInvalidationPlan::All
        }
        "project_models" if !action.eq_ignore_ascii_case("list") => SimInvalidationPlan::All,
        "sketch_manage" if !matches!(action, "list" | "inspect" | "extract_features") => {
            SimInvalidationPlan::All
        }
        "keepout_manage" if !action.eq_ignore_ascii_case("list") => SimInvalidationPlan::All,
        "tools_manage" if !matches!(action, "list" | "inspect") => SimInvalidationPlan::All,
        "advisor_fix" => {
            if let Some(sf) = arg_str(args, "setup")
                && let Ok(si) = find_setup_index(project, Some(sf))
            {
                SimInvalidationPlan::Setups(collect_setup_and_carryover_dependents(
                    project,
                    &project.setups[si].id,
                ))
            } else {
                SimInvalidationPlan::All
            }
        }
        "setup_manage" => {
            if matches!(
                action,
                "remove" | "reorder" | "set_target_bodies" | "set_carryover"
            ) {
                if let Ok(si) = find_setup_index(project, arg_str(args, "setup")) {
                    SimInvalidationPlan::Setups(collect_setup_and_carryover_dependents(
                        project,
                        &project.setups[si].id,
                    ))
                } else {
                    SimInvalidationPlan::All
                }
            } else {
                SimInvalidationPlan::None
            }
        }
        "op_add" => {
            if let Ok(si) = find_setup_index(project, arg_str(args, "setup")) {
                SimInvalidationPlan::Setups(collect_setup_and_carryover_dependents(
                    project,
                    &project.setups[si].id,
                ))
            } else {
                SimInvalidationPlan::All
            }
        }
        "op_edit" | "op_select" | "op_manage" => {
            if let Some(op_sel) = arg_str(args, "op")
                && let Ok((si, _)) = find_op_indices(project, op_sel, arg_str(args, "setup"))
            {
                SimInvalidationPlan::Setups(collect_setup_and_carryover_dependents(
                    project,
                    &project.setups[si].id,
                ))
            } else {
                SimInvalidationPlan::All
            }
        }
        "setup_set_stock"
        | "setup_set_wcs"
        | "setup_set_model_pose"
        | "setup_set_part_pose"
        | "setup_arrange_parts"
        | "setup_align_parts"
        | "setup_pattern_parts"
        | "setup_nest_sheet"
        | "setup_set_rotary"
        | "workholding_add"
        | "workholding_remove" => {
            if name == "setup_pattern_parts" && action.eq_ignore_ascii_case("list") {
                return SimInvalidationPlan::None;
            }
            let sf = arg_str(args, "setup").or_else(|| arg_str(args, "setup_id"));
            if let Ok(si) = find_setup_index(project, sf) {
                SimInvalidationPlan::Setups(collect_setup_and_carryover_dependents(
                    project,
                    &project.setups[si].id,
                ))
            } else {
                SimInvalidationPlan::All
            }
        }
        _ => SimInvalidationPlan::None,
    }
}

/// Stateless dispatcher executing all 56 core CAM tools and 9 resource endpoints against
/// `(&mut ProjectSession, &mut LoadedCadAssets, &mut ToolpathCache, &mut BTreeMap<String, SetupSimulationResult>, &mut McpSessionContext)`.
pub struct McpSessionExecutor;

impl McpSessionExecutor {
    /// Backward-compatible entrypoint executing a core CAM tool without an external simulation
    /// cache (uses a transient empty per-call cache). Prefer [`Self::execute_tool_in_session_with_sim`]
    /// when a stateful session simulation cache is available.
    pub fn execute_tool_in_session(
        session: &mut ProjectSession,
        assets: &mut LoadedCadAssets,
        cache: &mut ToolpathCache,
        ctx: &mut McpSessionContext,
        temp_guard: &mut Option<TempExtractGuard>,
        name: &str,
        args: Value,
    ) -> Result<CallToolResult, McpError> {
        let mut transient_sim = BTreeMap::new();
        Self::execute_tool_in_session_with_sim(
            session,
            assets,
            cache,
            &mut transient_sim,
            ctx,
            temp_guard,
            name,
            args,
        )
    }

    /// Executes a core CAM tool against a [`ProjectSession`] and per-setup simulation cache
    /// (`sim_results`).
    ///
    /// All 56 core CAM tools execute strictly through [`ProjectSession`] (`execute`,
    /// `execute_with_context`, `query`, D8 lifecycle/persistence APIs, and D9 runtime generation
    /// APIs) with zero direct document mutation escape hatches.
    #[allow(clippy::too_many_arguments)]
    pub fn execute_tool_in_session_with_sim(
        session: &mut ProjectSession,
        assets: &mut LoadedCadAssets,
        cache: &mut ToolpathCache,
        sim_results: &mut BTreeMap<String, SetupSimulationResult>,
        ctx: &mut McpSessionContext,
        temp_guard: &mut Option<TempExtractGuard>,
        name: &str,
        args: Value,
    ) -> Result<CallToolResult, McpError> {
        let inv_plan = plan_sim_invalidation(session.doc(), name, &args);
        let simulate_query_only =
            name == "simulate" && arg_bool(&args, "query_only").unwrap_or(false);

        enum PostQueryStage {
            Done(Result<Value, String>),
            GenerateSummary(chip_project::BatchGenerationReport),
            SimulateSummary(ops_pipeline::SimulateRunMeta),
        }

        let stage = match name {
            // Migrated Setup Lifecycle, Operation Lifecycle, D1 Setup Config, D3 Keep-Outs, & D2 Op Config/Advisor tools
            "setup_manage" => {
                PostQueryStage::Done(keepout_setup_config::tool_setup_manage(session, &args))
            }
            "setup_set_stock" => {
                PostQueryStage::Done(keepout_setup_config::tool_setup_set_stock(session, &args))
            }
            "setup_set_wcs" => PostQueryStage::Done(keepout_setup_config::tool_setup_set_wcs(
                session, assets, &args,
            )),
            "setup_set_rotary" => {
                PostQueryStage::Done(keepout_setup_config::tool_setup_set_rotary(session, &args))
            }
            "keepout_manage" => {
                PostQueryStage::Done(keepout_setup_config::tool_keepout_manage(session, &args))
            }
            "op_add" => PostQueryStage::Done(op_config_advisor::tool_op_add(session, ctx, &args)),
            "op_edit" => PostQueryStage::Done(op_config_advisor::tool_op_edit(session, ctx, &args)),
            "op_select" => {
                PostQueryStage::Done(op_config_advisor::tool_op_select(session, assets, &args))
            }
            "op_manage" => {
                PostQueryStage::Done(op_config_advisor::tool_op_manage(session, ctx, &args))
            }
            "advisor_fix" => PostQueryStage::Done(op_config_advisor::tool_advisor_fix(
                session, assets, ctx, &args,
            )),

            // Migrated D4 Workholding & Wizards + D5 Part Placement, Patterns, & Nesting tools
            "setup_set_model_pose" => PostQueryStage::Done(
                setups_workholding::tool_setup_set_model_pose(session, assets, &args),
            ),
            "setup_set_part_pose" => PostQueryStage::Done(
                setups_workholding::tool_setup_set_part_pose(session, assets, &args),
            ),
            "setup_arrange_parts" => PostQueryStage::Done(
                setups_workholding::tool_setup_arrange_parts(session, assets, &args),
            ),
            "setup_align_parts" => PostQueryStage::Done(
                setups_workholding::tool_setup_align_parts(session, assets, &args),
            ),
            "setup_pattern_parts" => PostQueryStage::Done(
                nesting_patterns::tool_setup_pattern_parts(session, assets, &args),
            ),
            "setup_nest_sheet" => PostQueryStage::Done(nesting_patterns::tool_setup_nest_sheet(
                session, assets, &args,
            )),
            "workholding_add" => PostQueryStage::Done(setups_workholding::tool_workholding_add(
                session, assets, &args,
            )),
            "workholding_remove" => {
                PostQueryStage::Done(setups_workholding::tool_workholding_remove(session, &args))
            }
            "workholding_wizard" => PostQueryStage::Done(
                setups_workholding::tool_workholding_wizard(session, assets, ctx, &args),
            ),

            // Migrated D7 Project Properties, Tool Library, Material Presets, & Machine Swap + D6 2D Sketches tools
            "project_set_properties" => PostQueryStage::Done(
                project_cad::tool_project_set_properties(session, assets, ctx, &args),
            ),
            "project_swap_machine" => PostQueryStage::Done(project_cad::tool_project_swap_machine(
                session, assets, ctx, &args,
            )),
            "tools_manage" => PostQueryStage::Done(tools_profiles::tool_tools_manage(
                session, assets, ctx, &args,
            )),
            "cad_import_2d" => PostQueryStage::Done(sketches::tool_cad_import_2d(
                session, assets, cache, ctx, &args,
            )),
            "sketch_manage" => {
                PostQueryStage::Done(sketches::tool_sketch_manage(session, assets, ctx, &args))
            }

            // Read-only tools (never need mutable document access)
            "project_info" => {
                PostQueryStage::Done(project_cad::tool_project_info(session.doc(), ctx))
            }
            "cad_inspect" => PostQueryStage::Done(inspect_measure::tool_cad_inspect(
                session, assets, ctx, &args,
            )),
            "measure" => PostQueryStage::Done(inspect_measure::tool_measure(
                session,
                assets,
                cache,
                sim_results,
                ctx,
                &args,
            )),
            "toolpath_inspect" => PostQueryStage::Done(inspect_measure::tool_toolpath_inspect(
                session, assets, cache, ctx, &args,
            )),
            "sketch_inspect" => PostQueryStage::Done(inspect_measure::tool_sketch_inspect(
                session, assets, ctx, &args,
            )),
            "tools_inspect" => {
                PostQueryStage::Done(inspect_measure::tool_tools_inspect(session, ctx, &args))
            }
            "reach_analyze" => PostQueryStage::Done(inspect_measure::tool_reach_analyze(
                session.doc(),
                assets,
                &args,
            )),
            "sketch_list" => PostQueryStage::Done(sketches::tool_sketch_list(session.doc())),
            "setup_list" => {
                PostQueryStage::Done(setups_workholding::tool_setup_list(session.doc()))
            }
            "setup_inspect" => PostQueryStage::Done(setups_workholding::tool_setup_inspect(
                session, assets, ctx, &args,
            )),
            "workholding_list" => PostQueryStage::Done(setups_workholding::tool_workholding_list(
                session.doc(),
                assets,
                ctx,
                &args,
            )),
            "tools_list" => {
                PostQueryStage::Done(tools_profiles::tool_tools_list(session.doc(), ctx, &args))
            }
            "tools_calc" => PostQueryStage::Done(tools_profiles::tool_tools_calc(&args)),
            "tools_match_preset" => PostQueryStage::Done(tools_profiles::tool_tools_match_preset(
                session.doc(),
                ctx,
                &args,
            )),
            "materials_list" => PostQueryStage::Done(tools_profiles::tool_materials_list()),
            "machines_manage" => {
                PostQueryStage::Done(tools_profiles::tool_machines_manage(ctx, &args))
            }
            "posts_manage" => PostQueryStage::Done(tools_profiles::tool_posts_manage(ctx, &args)),
            "op_list" => PostQueryStage::Done(ops_pipeline::tool_op_list(session.doc(), &args)),
            "op_inspect" => {
                PostQueryStage::Done(ops_pipeline::tool_op_inspect(session.doc(), &args))
            }
            "advisor_check" => PostQueryStage::Done(ops_pipeline::tool_advisor_check(
                session.doc(),
                assets,
                ctx,
                &args,
            )),
            "verify_gcode" => {
                PostQueryStage::Done(backplot::tool_verify_gcode(session.doc(), ctx, &args))
            }
            "bundle_manage" => {
                PostQueryStage::Done(ops_pipeline::tool_bundle_manage(session.doc(), ctx, &args))
            }
            "simulate" if simulate_query_only => {
                PostQueryStage::Done(ops_pipeline::tool_simulate_query_only(
                    session,
                    assets,
                    cache,
                    sim_results,
                    ctx,
                    &args,
                ))
            }

            // Migrated D8 Project Lifecycle, Persistence, Models, Reload, & Samples tools
            "project_new" => PostQueryStage::Done(project_cad::tool_project_new(
                session, assets, cache, ctx, temp_guard, &args,
            )),
            "project_open" => PostQueryStage::Done(project_cad::tool_project_open(
                session, assets, cache, ctx, temp_guard, &args,
            )),
            "project_save" => {
                PostQueryStage::Done(project_cad::tool_project_save(session, ctx, &args))
            }
            "project_models" => PostQueryStage::Done(project_cad::tool_project_models(
                session, assets, cache, ctx, &args,
            )),
            "cad_import_mesh" => PostQueryStage::Done(project_cad::tool_cad_import_mesh(
                session, assets, cache, ctx, temp_guard, &args,
            )),
            "samples_manage" => PostQueryStage::Done(project_cad::tool_samples_manage(
                session, assets, cache, ctx, temp_guard, &args,
            )),

            // Migrated D9 Runtime Pipeline tools
            "validate" => PostQueryStage::Done(ops_pipeline::tool_validate(
                session, assets, cache, ctx, &args,
            )),
            "generate" => {
                match ops_pipeline::exec_generate_mutation(session, assets, cache, ctx, &args) {
                    Ok(rep) => PostQueryStage::GenerateSummary(rep),
                    Err(e) => PostQueryStage::Done(Err(e)),
                }
            }
            "simulate" => match ops_pipeline::exec_simulate_mutation(
                session,
                assets,
                cache,
                sim_results,
                ctx,
                &args,
            ) {
                Ok(meta) => PostQueryStage::SimulateSummary(meta),
                Err(e) => PostQueryStage::Done(Err(e)),
            },
            "build_gcode" => PostQueryStage::Done(ops_pipeline::tool_build_gcode(
                session, assets, cache, ctx, &args,
            )),

            other => {
                return Err(McpError::ToolNotFound(format!(
                    "unknown MCP tool '{other}'"
                )));
            }
        };

        let res = match stage {
            PostQueryStage::Done(r) => r,
            PostQueryStage::GenerateSummary(rep) => {
                ops_pipeline::build_generate_response(session, assets, cache, &args, rep)
            }
            PostQueryStage::SimulateSummary(meta) => ops_pipeline::build_simulate_response(
                session,
                assets,
                cache,
                sim_results,
                ctx,
                &args,
                meta,
            ),
        };

        if res.is_ok() {
            match inv_plan {
                SimInvalidationPlan::None => {}
                SimInvalidationPlan::All => sim_results.clear(),
                SimInvalidationPlan::Setups(ids) => {
                    for id in ids {
                        sim_results.remove(&id);
                    }
                    sim_results.retain(|k, _| session.doc().setups.iter().any(|s| s.id == *k));
                }
            }
        }

        match res {
            Ok(val) => CallToolResult::json(&val),
            Err(domain_err) => Ok(CallToolResult::error(domain_err)),
        }
    }

    /// Reads any of the 7 core static resources or 2 parameterized resource templates.
    pub fn read_resource(
        project: &ProjectDocument,
        assets: &LoadedCadAssets,
        ctx: &McpSessionContext,
        uri: &str,
    ) -> Result<ResourceContent, McpError> {
        ops_pipeline::read_core_resource(project, assets, ctx, uri)
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Shared argument parsing & lookup helpers
// ─────────────────────────────────────────────────────────────────────────────

pub(crate) fn build_command_query_context<'a>(
    assets: &'a LoadedCadAssets,
    ctx: &'a McpSessionContext,
    tool_library: Option<&'a ToolLibrary>,
    custom_fonts: Option<&'a CustomFontMap>,
) -> QueryContext<'a> {
    let mut qctx = QueryContext::empty()
        .with_primary_cad(assets.primary_cad())
        .with_cad_docs(&assets.part_cads);
    if let Some(lib) = tool_library {
        qctx = qctx.with_tool_library(lib);
    }
    if let Some(fonts) = custom_fonts {
        qctx = qctx.with_custom_fonts(fonts);
    }
    if let Some(dir) = ctx.project_dir.as_deref() {
        qctx = qctx.with_project_dir(dir);
    }
    qctx
}

pub(crate) fn arg_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

pub(crate) fn req_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    arg_str(args, key).ok_or_else(|| format!("missing required string argument '{key}'"))
}

pub(crate) fn arg_f64(args: &Value, key: &str) -> Option<f64> {
    args.get(key)
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
}

pub(crate) fn arg_u32(args: &Value, key: &str) -> Option<u32> {
    args.get(key)
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
}

pub(crate) fn arg_usize(args: &Value, key: &str) -> Option<usize> {
    args.get(key)
        .and_then(Value::as_u64)
        .and_then(|v| usize::try_from(v).ok())
}

pub(crate) fn arg_bool(args: &Value, key: &str) -> Option<bool> {
    args.get(key).and_then(Value::as_bool)
}

pub(crate) fn arg_param_length(
    args: &Value,
    key: &str,
    ctx: &EvalContext,
) -> Result<Option<ParamLength>, String> {
    let Some(val) = args.get(key) else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    if let Some(num) = val.as_f64() {
        if !num.is_finite() {
            return Err(format!("'{key}' must be a finite number"));
        }
        return Ok(Some(ParamLength::from_mm(num)));
    }
    if let Some(s) = val.as_str() {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        return parse_param_length(trimmed, ctx).map(Some);
    }
    Err(format!(
        "'{key}' must be a finite number or expression string"
    ))
}

pub(crate) fn arg_vec3(args: &Value, key: &str) -> Result<Option<[f64; 3]>, String> {
    let Some(val) = args.get(key) else {
        return Ok(None);
    };
    let arr = val
        .as_array()
        .ok_or_else(|| format!("'{key}' must be a 3-element number array [x, y, z]"))?;
    if arr.len() != 3 {
        return Err(format!("'{key}' must have exactly 3 elements"));
    }
    let mut out = [0.0; 3];
    for (i, item) in arr.iter().enumerate() {
        let v = item
            .as_f64()
            .filter(|x| x.is_finite())
            .ok_or_else(|| format!("'{key}[{i}]' must be a finite number"))?;
        out[i] = v;
    }
    Ok(Some(out))
}

pub(crate) fn find_setup_index(
    project: &ProjectDocument,
    filter: Option<&str>,
) -> Result<usize, String> {
    if project.setups.is_empty() {
        return Err("project contains no setups".to_string());
    }
    let Some(raw) = filter.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(0);
    };
    if let Ok(idx) = raw.parse::<usize>()
        && idx < project.setups.len()
    {
        return Ok(idx);
    }
    project
        .setups
        .iter()
        .position(|s| s.id.eq_ignore_ascii_case(raw) || s.name.eq_ignore_ascii_case(raw))
        .ok_or_else(|| format!("setup '{raw}' not found in project"))
}

pub(crate) fn find_op_indices(
    project: &ProjectDocument,
    op_filter: &str,
    setup_filter: Option<&str>,
) -> Result<(usize, usize), String> {
    let raw = op_filter.trim();
    if raw.is_empty() {
        return Err("operation selector must not be empty".to_string());
    }
    let setups: Vec<usize> = if let Some(sf) = setup_filter {
        vec![find_setup_index(project, Some(sf))?]
    } else {
        (0..project.setups.len()).collect()
    };

    for &si in &setups {
        if let Some(oi) = project.setups[si]
            .operations
            .iter()
            .position(|o| o.id.eq_ignore_ascii_case(raw))
        {
            return Ok((si, oi));
        }
    }
    for &si in &setups {
        if let Some(oi) = project.setups[si]
            .operations
            .iter()
            .position(|o| o.name.eq_ignore_ascii_case(raw))
        {
            return Ok((si, oi));
        }
    }
    if setups.len() == 1
        && let Ok(oi) = raw.parse::<usize>()
    {
        let si = setups[0];
        if oi < project.setups[si].operations.len() {
            return Ok((si, oi));
        }
    }
    Err(format!("operation '{raw}' not found in project"))
}

pub(crate) fn find_sketch_index(project: &ProjectDocument, filter: &str) -> Result<usize, String> {
    let raw = filter.trim();
    if let Some(i) = project
        .sketches
        .iter()
        .position(|s| s.id.eq_ignore_ascii_case(raw) || s.name.eq_ignore_ascii_case(raw))
    {
        return Ok(i);
    }
    if let Ok(i) = raw.parse::<usize>()
        && i < project.sketches.len()
    {
        return Ok(i);
    }
    Err(format!("sketch '{raw}' not found in project"))
}

pub(crate) fn find_avoid_index(project: &ProjectDocument, filter: &str) -> Result<usize, String> {
    let raw = filter.trim();
    if let Some(i) = project
        .avoid_regions
        .iter()
        .position(|r| r.id.eq_ignore_ascii_case(raw) || r.name.eq_ignore_ascii_case(raw))
    {
        return Ok(i);
    }
    if let Ok(i) = raw.parse::<usize>()
        && i < project.avoid_regions.len()
    {
        return Ok(i);
    }
    Err(format!("keep-out region '{raw}' not found in project"))
}

pub(crate) fn find_tool_by_filter<'a>(tools: &'a [Tool], filter: &str) -> Option<&'a Tool> {
    let f = filter.trim();
    if let Some(t) = tools.iter().find(|t| t.id.0.eq_ignore_ascii_case(f)) {
        return Some(t);
    }
    let num_str = f
        .strip_prefix('T')
        .or_else(|| f.strip_prefix('t'))
        .unwrap_or(f);
    if let Ok(num) = num_str.parse::<u32>()
        && let Some(t) = tools.iter().find(|t| t.tool_number == num)
    {
        return Some(t);
    }
    tools.iter().find(|t| t.name.eq_ignore_ascii_case(f))
}

pub(crate) fn parse_display_unit(raw: &str) -> Result<DisplayUnit, String> {
    DisplayUnit::parse(raw)
}

pub(crate) fn parse_mesh_unit(raw: &str) -> Result<MeshUnitKind, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "mm" | "millimeter" => Ok(MeshUnitKind::Millimeter),
        "in" | "inch" => Ok(MeshUnitKind::Inch),
        "cm" | "centimeter" => Ok(MeshUnitKind::Centimeter),
        "m" | "meter" => Ok(MeshUnitKind::Meter),
        other => Err(format!(
            "invalid mesh unit '{other}'; expected 'mm', 'in', 'cm', or 'm'"
        )),
    }
}

pub(crate) fn parse_material_selection(raw: &str) -> ProjectMaterialSelection {
    let trimmed = raw.trim();
    if let Some(m) = builtin_workpiece_material_by_id(trimmed) {
        ProjectMaterialSelection::builtin(m.id)
    } else {
        ProjectMaterialSelection::custom(trimmed.to_string(), 1.2, 800.0, 0.01)
    }
}

pub(crate) fn parse_param_length(raw: &str, ctx: &EvalContext) -> Result<ParamLength, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("empty length expression".to_string());
    }
    if let Ok(v) = trimmed.parse::<f64>()
        && v.is_finite()
    {
        return Ok(ParamLength::from_mm(v));
    }
    match ParamLength::parse(trimmed, ctx) {
        Ok(p) => Ok(p),
        Err(_) => {
            let mut probe = ctx.clone();
            for (k, v) in [
                ("tool_d", 6.0),
                ("tool_r", 3.0),
                ("flute_len", 18.0),
                ("stock_x", 100.0),
                ("stock_y", 100.0),
                ("stock_z", 20.0),
            ] {
                if probe.get_var(k).is_none() {
                    probe.set_var(k, v);
                }
            }
            ParamLength::parse(trimmed, &probe)
                .map_err(|e| format!("invalid length expression '{trimmed}': {e}"))
        }
    }
}

pub(crate) fn resolve_machine_for_session(
    project: &ProjectDocument,
    ctx: &McpSessionContext,
    override_id: Option<&str>,
) -> Result<MachineDefinition, String> {
    let user_dir = ctx.user_machines_dir();
    if let Some(id_or_path) = override_id {
        return resolve_machine_definition_cli_override_in(
            id_or_path,
            user_dir.as_deref(),
            ctx.project_dir.as_deref(),
        )
        .map_err(|e| format!("failed to resolve machine '{id_or_path}': {e}"));
    }
    if project.machine_file.is_some() {
        return chip_project::resolve_project_machine_in(
            project,
            ctx.project_dir.as_deref(),
            user_dir.as_deref(),
        )
        .map(|rm| rm.machine)
        .map_err(|e| e.to_string());
    }
    let mid = project.effective_machine_id();
    Ok(
        resolve_machine_definition_in(mid, user_dir.as_deref(), ctx.project_dir.as_deref())
            .unwrap_or_else(|_| builtin_generic_machine()),
    )
}

pub(crate) fn load_global_catalog_for_session(
    ctx: &McpSessionContext,
    active_machine_id: Option<&str>,
) -> GlobalToolCatalog {
    let machines = load_available_machines_in(
        ctx.user_machines_dir().as_deref(),
        ctx.project_dir.as_deref(),
    );
    let user_lib: Option<ToolLibrary> = ctx
        .user_global_tools_path()
        .and_then(|p| load_user_global_tool_library_from(&p).ok());
    build_global_tool_catalog(user_lib.as_ref(), &machines, active_machine_id)
}

pub(crate) fn merge_json_value(dst: &mut Value, patch: &Value) {
    match (dst, patch) {
        (Value::Object(dst_map), Value::Object(patch_map)) => {
            for (k, v) in patch_map {
                merge_json_value(dst_map.entry(k.clone()).or_insert(Value::Null), v);
            }
        }
        (dst_slot, patch_val) => {
            *dst_slot = patch_val.clone();
        }
    }
}

pub(crate) fn build_sketch_selections(
    project: &ProjectDocument,
    selectors: &[String],
) -> Result<Vec<GeometrySelectionItem>, String> {
    let mut items = Vec::new();
    for sel in selectors {
        let trimmed = sel.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parts: Vec<&str> = trimmed.split('/').collect();
        match parts.as_slice() {
            [sk_id] => {
                let si = find_sketch_index(project, sk_id)?;
                items.push(GeometrySelectionItem::SketchLayerAll {
                    sketch_id: project.sketches[si].id.clone(),
                    sub_layer: None,
                    reverse: false,
                    side_flip: false,
                });
            }
            [sk_id, kind, item_id] if kind.eq_ignore_ascii_case("entity") => {
                let si = find_sketch_index(project, sk_id)?;
                let sk = &project.sketches[si];
                let ent = sk
                    .entities
                    .iter()
                    .find(|e| {
                        e.id.eq_ignore_ascii_case(item_id) || e.name.eq_ignore_ascii_case(item_id)
                    })
                    .ok_or_else(|| format!("entity '{item_id}' not found in sketch '{}'", sk.id))?;
                items.push(GeometrySelectionItem::SketchEntity {
                    sketch_id: sk.id.clone(),
                    entity_id: ent.id.clone(),
                    reverse: false,
                    side_flip: false,
                });
            }
            [sk_id, kind, item_id] if kind.eq_ignore_ascii_case("region") => {
                let si = find_sketch_index(project, sk_id)?;
                let sk = &project.sketches[si];
                let reg = sk
                    .regions
                    .iter()
                    .find(|r| r.id.eq_ignore_ascii_case(item_id))
                    .ok_or_else(|| format!("region '{item_id}' not found in sketch '{}'", sk.id))?;
                items.push(GeometrySelectionItem::SketchRegion {
                    sketch_id: sk.id.clone(),
                    region_id: reg.id.clone(),
                });
            }
            _ => {
                return Err(format!(
                    "invalid sketch selector '{trimmed}'; expected '<sketch_id>', '<sketch_id>/entity/<id>', or '<sketch_id>/region/<id>'"
                ));
            }
        }
    }
    Ok(items)
}

pub(crate) fn build_cad_selections(
    cad: &CadDocument,
    faces: &[u32],
    holes: &[u32],
    edges: &[u32],
) -> Result<Vec<GeometrySelectionItem>, String> {
    let mut items = Vec::new();
    for &fid in faces {
        let binding = cad
            .bind_face(FaceId(fid))
            .ok_or_else(|| format!("planar face #{fid} not found in loaded CAD model"))?;
        items.push(GeometrySelectionItem::PlanarFace { binding });
    }
    for &hid in holes {
        let binding = cad
            .bind_face(FaceId(hid))
            .ok_or_else(|| format!("cylindrical hole face #{hid} not found in loaded CAD model"))?;
        items.push(GeometrySelectionItem::CylindricalHole { binding });
    }
    for &eid in edges {
        let binding = cad
            .bind_edge(EdgeId(eid))
            .ok_or_else(|| format!("edge #{eid} not found in loaded CAD model"))?;
        let body_id = cad
            .edge(EdgeId(eid))
            .map(|e| e.body_id)
            .unwrap_or(chip_cad::BodyId(0));
        items.push(GeometrySelectionItem::OpenChain {
            body_id,
            start_edge: binding.clone(),
            end_edge: binding,
            resolved_edges: vec![chip_cad::OrientedEdgeUse {
                edge_id: EdgeId(eid),
                forward: true,
            }],
            reverse: false,
            side_flip: false,
        });
    }
    Ok(items)
}

pub(crate) fn project_summary_json(project: &ProjectDocument, ctx: &McpSessionContext) -> Value {
    let mat = project.effective_workpiece_material();
    let preset_match = project.preset_match_summary();
    let setups: Vec<Value> = project
        .setups
        .iter()
        .map(|s| {
            let mut setup_json = json!({
                "id": s.id,
                "name": s.name,
                "wcs_slot": s.wcs_slot.label(),
                "post_profile": s.post_profile,
                "operation_count": s.operations.len(),
                "fixture_count": s.fixtures.len(),
                "rotary_mode": format!("{:?}", s.rotary.mode),
                "carryover_from_setup_id": s.carryover_from_setup_id,
            });
            if let Some(pf) = s.post_profile_file.as_deref()
                && let Some(obj) = setup_json.as_object_mut()
            {
                obj.insert("post_profile_file".to_string(), json!(pf));
            }
            setup_json
        })
        .collect();
    let models: Vec<Value> = project
        .models
        .iter()
        .map(|m| {
            json!({
                "id": m.id,
                "path": m.path,
                "role": m.role,
                "sha256": m.sha256,
            })
        })
        .collect();
    let sketches: Vec<Value> = project
        .sketches
        .iter()
        .map(|sk| {
            json!({
                "id": sk.id,
                "name": sk.name,
                "entity_count": sk.entities.len(),
                "region_count": sk.regions.len(),
            })
        })
        .collect();
    let tools: Vec<Value> = project
        .tools
        .iter()
        .map(|t| {
            json!({
                "id": t.id.0,
                "tool_number": t.tool_number,
                "name": t.name,
                "diameter_mm": t.geometry.cutting_diameter_mm(),
                "preset_count": t.presets.len(),
            })
        })
        .collect();

    let active_mid = project.effective_machine_id();
    let drift_catalog = load_global_catalog_for_session(ctx, Some(active_mid));
    let active_machine = resolve_machine_for_session(project, ctx, None).ok();
    let drift = chip_project::detect_machine_library_drift(
        project,
        &drift_catalog.library,
        active_machine.as_ref(),
    );
    let mut payload = json!({
        "schema_version": project.schema_version,
        "project_name": project.project_name,
        "project_path": ctx.project_path.as_ref().map(|p| p.display().to_string()),
        "display_units": format!("{:?}", project.display_units),
        "effective_machine_id": active_machine
            .as_ref()
            .map(|m| m.id.as_str())
            .unwrap_or(active_mid),
        "workpiece_material_id": mat.id,
        "workpiece_material_name": mat.name,
        "preset_match_summary": preset_match,
        "pure_2d": project.models.iter().all(|m| m.role.is_fixture()),
        "models": models,
        "sketches": sketches,
        "avoid_region_count": project.avoid_regions.len(),
        "tools": tools,
        "setups": setups,
    });
    if let Some(mf) = project.machine_file.as_deref()
        && let Some(obj) = payload.as_object_mut()
    {
        obj.insert("machine_file".to_string(), json!(mf));
    }
    if let Some(tf) = project.tools_file.as_deref()
        && let Some(obj) = payload.as_object_mut()
    {
        obj.insert("tools_file".to_string(), json!(tf));
        if let Ok(resolved) =
            chip_project::resolve_project_tools(project, ctx.project_dir.as_deref())
            && let Some(lib) = resolved.linked_library
        {
            let linked_rows: Vec<Value> = lib
                .tools
                .iter()
                .map(|t| {
                    json!({
                        "id": t.id.0,
                        "tool_number": t.tool_number,
                        "name": t.name,
                        "diameter_mm": t.geometry.cutting_diameter_mm(),
                    })
                })
                .collect();
            obj.insert("linked_tools".to_string(), Value::Array(linked_rows));
        }
    }
    if !drift.is_empty()
        && let Some(obj) = payload.as_object_mut()
    {
        obj.insert("machine_library_drift".to_string(), json!(drift));
    }
    payload
}
