//! Shared CAM session state & tool/resource executor (`McpSessionExecutor`).
//!
//! Both [`crate::HeadlessMcpBackend`] (standalone `chipcutter mcp`) and M139's `GuiMcpBackend`
//! (embedded desktop GUI) execute all core CAM tools and resources through this module so
//! schemas, validation, JSON outputs, and diagnostics stay 100% identical.

pub mod backplot;
pub(crate) mod nesting_patterns;
pub(crate) mod ops_pipeline;
pub(crate) mod project_cad;
pub(crate) mod setups_workholding;
pub(crate) mod sim_parity;
pub(crate) mod tools_profiles;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use chip_cad::{CadDocument, EdgeId, FaceId, MeshUnitKind};
use chip_cam::{
    AxisAnchor, BoxAnchor27, GeometrySelectionItem, HeightReference, HeightSpec, WorkOffsetSlot,
};
use chip_machines::{
    GlobalToolCatalog, MachineDefinition, build_global_tool_catalog, builtin_generic_machine,
    load_available_machines_in, resolve_machine_definition_cli_override_in,
    resolve_machine_definition_in,
};
use chip_math::{DisplayUnit, EvalContext, ParamLength};
use chip_project::{
    ProjectDocument, TempExtractGuard, ToolpathCache, compose_setup_cad_document,
    load_project_or_chipz, load_project_part_cads,
};
use chip_tools::{
    ProjectMaterialSelection, Tool, ToolLibrary, builtin_workpiece_material_by_id,
    default_global_tool_library_path, load_user_global_tool_library_from,
    preset_store::chipcutter_config_dir,
};
use serde_json::{Value, json};

use crate::{
    catalog::tool_requires_write,
    protocol::{CallToolResult, McpError, ResourceContent},
    security::require_write_access,
};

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

/// Execution context controlling write-gating, project path, and user config isolation.
#[derive(Debug, Clone, Default)]
pub struct McpSessionContext {
    pub project_path: Option<PathBuf>,
    pub project_dir: Option<PathBuf>,
    pub config_dir: Option<PathBuf>,
    pub allow_write: bool,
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

    /// Returns the user global tool library path (`<config_dir>/tools/default.tools.toml`).
    #[must_use]
    pub fn user_global_tools_path(&self) -> Option<PathBuf> {
        if let Some(cfg) = &self.config_dir {
            Some(cfg.join("tools").join("default.tools.toml"))
        } else {
            default_global_tool_library_path()
        }
    }
}

/// Complete mutable session state owned by [`crate::HeadlessMcpBackend`].
pub struct McpSessionState {
    pub project: ProjectDocument,
    pub assets: LoadedCadAssets,
    pub toolpath_cache: ToolpathCache,
    pub context: McpSessionContext,
    pub(crate) _chipz_temp_guard: Option<TempExtractGuard>,
}

impl McpSessionState {
    /// Creates an empty default session with `allow_write` and optional `config_dir`.
    #[must_use]
    pub fn new(allow_write: bool, config_dir: Option<PathBuf>) -> Self {
        let mut proj = ProjectDocument::new("Untitled MCP Project");
        for t in chip_tools::default_starter_tool_library().tools {
            proj.ensure_tool_embedded(&t);
        }
        Self {
            project: proj,
            assets: LoadedCadAssets::default(),
            toolpath_cache: ToolpathCache::new(256),
            context: McpSessionContext {
                project_path: None,
                project_dir: None,
                config_dir,
                allow_write,
            },
            _chipz_temp_guard: None,
        }
    }

    /// Opens an existing `.chip.toml` or `.chipz` bundle into this session.
    pub fn open_project_path(&mut self, path: &Path) -> Result<(), String> {
        let loaded = load_project_or_chipz(path)
            .map_err(|e| format!("failed to open '{}': {e}", path.display()))?;
        let dir = loaded.dir.map(|d| {
            if d.as_os_str().is_empty() {
                PathBuf::from(".")
            } else {
                d
            }
        });
        if self
            .assets
            .reload_for_project(&loaded.proj, dir.as_deref())
            .is_err()
        {
            self.assets = LoadedCadAssets::default();
        }
        self.project = loaded.proj;
        self.toolpath_cache = ToolpathCache::new(256);
        self.context.project_path = Some(path.to_path_buf());
        self.context.project_dir = dir;
        self._chipz_temp_guard = loaded._guard;
        Ok(())
    }
}

/// Stateless dispatcher executing all 53 core CAM tools and 9 resource endpoints against
/// `(&mut ProjectDocument, &mut LoadedCadAssets, &mut ToolpathCache, &mut McpSessionContext)`.
pub struct McpSessionExecutor;

impl McpSessionExecutor {
    /// Executes a core CAM tool with write-gate enforcement.
    pub fn execute_tool(
        project: &mut ProjectDocument,
        assets: &mut LoadedCadAssets,
        cache: &mut ToolpathCache,
        ctx: &mut McpSessionContext,
        temp_guard: &mut Option<TempExtractGuard>,
        name: &str,
        args: Value,
    ) -> Result<CallToolResult, McpError> {
        if tool_requires_write(name, &args)
            && let Err(denied) = require_write_access(ctx.allow_write, name)
        {
            return Ok(denied);
        }

        let res = match name {
            // Project & Models
            "project_new" => project_cad::tool_project_new(project, assets, cache, ctx, &args),
            "project_open" => {
                project_cad::tool_project_open(project, assets, cache, ctx, temp_guard, &args)
            }
            "project_save" => project_cad::tool_project_save(project, ctx, &args),
            "project_info" => project_cad::tool_project_info(project, ctx),
            "project_set_properties" => {
                project_cad::tool_project_set_properties(project, ctx, &args)
            }
            "project_swap_machine" => project_cad::tool_project_swap_machine(project, ctx, &args),
            "project_models" => {
                project_cad::tool_project_models(project, assets, cache, ctx, &args)
            }

            // CAD, Mesh, Sketch, & Analysis
            "cad_inspect" => project_cad::tool_cad_inspect(project, assets, ctx, &args),
            "cad_import_mesh" => {
                project_cad::tool_cad_import_mesh(project, assets, cache, ctx, &args)
            }
            "cad_import_2d" => project_cad::tool_cad_import_2d(project, assets, cache, ctx, &args),
            "measure" => project_cad::tool_measure(project, assets, ctx, &args),
            "reach_analyze" => project_cad::tool_reach_analyze(project, assets, &args),
            "sketch_list" => project_cad::tool_sketch_list(project),
            "sketch_manage" => project_cad::tool_sketch_manage(project, assets, ctx, &args),

            // Setups, WCS, Stock, & Rotary
            "setup_list" => setups_workholding::tool_setup_list(project),
            "setup_inspect" => setups_workholding::tool_setup_inspect(project, assets, &args),
            "setup_manage" => setups_workholding::tool_setup_manage(project, &args),
            "setup_set_stock" => setups_workholding::tool_setup_set_stock(project, &args),
            "setup_set_wcs" => setups_workholding::tool_setup_set_wcs(project, assets, &args),
            "setup_set_model_pose" => {
                setups_workholding::tool_setup_set_model_pose(project, assets, &args)
            }
            "setup_set_part_pose" => {
                setups_workholding::tool_setup_set_part_pose(project, assets, &args)
            }
            "setup_arrange_parts" => {
                setups_workholding::tool_setup_arrange_parts(project, assets, &args)
            }
            "setup_align_parts" => {
                setups_workholding::tool_setup_align_parts(project, assets, &args)
            }
            "setup_pattern_parts" => {
                nesting_patterns::tool_setup_pattern_parts(project, assets, &args)
            }
            "setup_nest_sheet" => nesting_patterns::tool_setup_nest_sheet(project, assets, &args),
            "setup_set_rotary" => setups_workholding::tool_setup_set_rotary(project, &args),

            // Workholding & Keep-Outs
            "workholding_list" => {
                setups_workholding::tool_workholding_list(project, assets, ctx, &args)
            }
            "workholding_add" => setups_workholding::tool_workholding_add(project, assets, &args),
            "workholding_remove" => setups_workholding::tool_workholding_remove(project, &args),
            "workholding_wizard" => {
                setups_workholding::tool_workholding_wizard(project, assets, ctx, &args)
            }
            "keepout_manage" => setups_workholding::tool_keepout_manage(project, &args),

            // Tools, Materials, Machines, & Posts
            "tools_list" => tools_profiles::tool_tools_list(project, ctx, &args),
            "tools_manage" => tools_profiles::tool_tools_manage(project, ctx, &args),
            "tools_calc" => tools_profiles::tool_tools_calc(&args),
            "tools_match_preset" => tools_profiles::tool_tools_match_preset(project, ctx, &args),
            "materials_list" => tools_profiles::tool_materials_list(),
            "machines_manage" => tools_profiles::tool_machines_manage(ctx, &args),
            "posts_manage" => tools_profiles::tool_posts_manage(ctx, &args),

            // Operations
            "op_list" => ops_pipeline::tool_op_list(project, &args),
            "op_inspect" => ops_pipeline::tool_op_inspect(project, &args),
            "op_add" => ops_pipeline::tool_op_add(project, ctx, &args),
            "op_edit" => ops_pipeline::tool_op_edit(project, ctx, &args),
            "op_select" => ops_pipeline::tool_op_select(project, assets, &args),
            "op_manage" => ops_pipeline::tool_op_manage(project, &args),

            // Advisor, Pipeline, Bundles, & Samples
            "advisor_check" => ops_pipeline::tool_advisor_check(project, assets, ctx, &args),
            "advisor_fix" => ops_pipeline::tool_advisor_fix(project, assets, ctx, &args),
            "validate" => ops_pipeline::tool_validate(project, assets, cache, ctx, &args),
            "generate" => ops_pipeline::tool_generate(project, assets, cache, ctx, &args),
            "simulate" => ops_pipeline::tool_simulate(project, assets, cache, ctx, &args),
            "verify_gcode" => backplot::tool_verify_gcode(project, ctx, &args),
            "build_gcode" => ops_pipeline::tool_build_gcode(project, assets, cache, ctx, &args),
            "bundle_manage" => ops_pipeline::tool_bundle_manage(project, ctx, &args),
            "samples_manage" => {
                project_cad::tool_samples_manage(project, assets, cache, ctx, &args)
            }

            other => {
                return Err(McpError::ToolNotFound(format!(
                    "unknown MCP tool '{other}'"
                )));
            }
        };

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
    match raw.trim().to_ascii_lowercase().as_str() {
        "mm" | "millimeter" | "millimeters" | "metric" => Ok(DisplayUnit::Millimeter),
        "in" | "inch" | "inches" | "imperial" => Ok(DisplayUnit::Inch),
        other => Err(format!("invalid units '{other}'; expected 'mm' or 'in'")),
    }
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

pub(crate) fn parse_wcs_slot(raw: &str) -> Result<WorkOffsetSlot, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "default" | "0" => Ok(WorkOffsetSlot::Default),
        "g54" => Ok(WorkOffsetSlot::G54),
        "g55" => Ok(WorkOffsetSlot::G55),
        "g56" => Ok(WorkOffsetSlot::G56),
        "g57" => Ok(WorkOffsetSlot::G57),
        "g58" => Ok(WorkOffsetSlot::G58),
        "g59" => Ok(WorkOffsetSlot::G59),
        "g59.1" | "g59_1" => Ok(WorkOffsetSlot::G59_1),
        "g59.2" | "g59_2" => Ok(WorkOffsetSlot::G59_2),
        "g59.3" | "g59_3" => Ok(WorkOffsetSlot::G59_3),
        other => Err(format!(
            "invalid WCS slot '{other}'; expected default, g54..g59, or g59.1..g59.3"
        )),
    }
}

pub(crate) fn parse_box_anchor(raw: &str) -> Result<BoxAnchor27, String> {
    let norm = raw.trim().to_ascii_lowercase().replace('-', "_");
    match norm.as_str() {
        "top_center" => Ok(BoxAnchor27::TOP_CENTER),
        "top_front_left" => Ok(BoxAnchor27::TOP_FRONT_LEFT),
        "top_front_right" => Ok(BoxAnchor27 {
            x: AxisAnchor::Max,
            y: AxisAnchor::Min,
            z: AxisAnchor::Max,
        }),
        "top_back_left" => Ok(BoxAnchor27 {
            x: AxisAnchor::Min,
            y: AxisAnchor::Max,
            z: AxisAnchor::Max,
        }),
        "top_back_right" => Ok(BoxAnchor27 {
            x: AxisAnchor::Max,
            y: AxisAnchor::Max,
            z: AxisAnchor::Max,
        }),
        "bottom_center" => Ok(BoxAnchor27 {
            x: AxisAnchor::Center,
            y: AxisAnchor::Center,
            z: AxisAnchor::Min,
        }),
        "bottom_front_left" => Ok(BoxAnchor27::BOTTOM_FRONT_LEFT),
        "center" | "middle_center" => Ok(BoxAnchor27::VOLUMETRIC_CENTER),
        _ => {
            let x = if norm.contains("left") {
                AxisAnchor::Min
            } else if norm.contains("right") {
                AxisAnchor::Max
            } else {
                AxisAnchor::Center
            };
            let y = if norm.contains("front") {
                AxisAnchor::Min
            } else if norm.contains("back") {
                AxisAnchor::Max
            } else {
                AxisAnchor::Center
            };
            let z = if norm.contains("bottom") {
                AxisAnchor::Min
            } else if norm.contains("top") {
                AxisAnchor::Max
            } else {
                AxisAnchor::Center
            };
            Ok(BoxAnchor27 { x, y, z })
        }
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

pub(crate) fn parse_height_spec(raw: &str) -> Result<HeightSpec, String> {
    let s = raw.trim();
    if s.is_empty() {
        return Err("height spec cannot be empty".to_string());
    }
    if let Ok(v) = s.parse::<f64>()
        && v.is_finite()
    {
        return Ok(HeightSpec::new(HeightReference::WcsOrigin, v));
    }
    let lower = s.to_ascii_lowercase();
    let refs: &[(&str, HeightReference)] = &[
        ("setup_clearance", HeightReference::SetupClearance),
        ("setup-clearance", HeightReference::SetupClearance),
        ("setup_retract", HeightReference::SetupRetract),
        ("setup-retract", HeightReference::SetupRetract),
        ("operation_top", HeightReference::OperationTop),
        ("operation-top", HeightReference::OperationTop),
        ("from_selection", HeightReference::FromSelection),
        ("from-selection", HeightReference::FromSelection),
        ("stock_top", HeightReference::StockTop),
        ("stock-top", HeightReference::StockTop),
        ("stock_bottom", HeightReference::StockBottom),
        ("stock-bottom", HeightReference::StockBottom),
        ("model_top", HeightReference::ModelTop),
        ("model-top", HeightReference::ModelTop),
        ("model_bottom", HeightReference::ModelBottom),
        ("model-bottom", HeightReference::ModelBottom),
        ("wcs_origin", HeightReference::WcsOrigin),
        ("wcs-origin", HeightReference::WcsOrigin),
        ("wcs", HeightReference::WcsOrigin),
    ];
    for (prefix, href) in refs {
        if let Some(rest) = lower.strip_prefix(prefix) {
            let rem = rest.trim();
            if rem.is_empty() {
                return Ok(HeightSpec::new(*href, 0.0));
            }
            let offset: f64 = rem
                .parse()
                .map_err(|e| format!("invalid offset '{rem}' in height spec '{s}': {e}"))?;
            return Ok(HeightSpec::new(*href, offset));
        }
    }
    Err(format!(
        "unrecognized height spec '{s}'; expected e.g. 'stock_top', 'stock_top-3', 'stock_bottom', 'model_top', 'from_selection', 'setup_clearance', 'setup_retract', 'operation_top+2', or a numeric WCS Z"
    ))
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
            json!({
                "id": s.id,
                "name": s.name,
                "wcs_slot": s.wcs_slot.label(),
                "post_profile": s.post_profile,
                "operation_count": s.operations.len(),
                "fixture_count": s.fixtures.len(),
                "rotary_mode": format!("{:?}", s.rotary.mode),
                "carryover_from_setup_id": s.carryover_from_setup_id,
            })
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

    json!({
        "schema_version": project.schema_version,
        "project_name": project.project_name,
        "project_path": ctx.project_path.as_ref().map(|p| p.display().to_string()),
        "display_units": format!("{:?}", project.display_units),
        "effective_machine_id": project.effective_machine_id(),
        "workpiece_material_id": mat.id,
        "workpiece_material_name": mat.name,
        "preset_match_summary": preset_match,
        "pure_2d": project.models.iter().all(|m| m.role.is_fixture()),
        "models": models,
        "sketches": sketches,
        "avoid_region_count": project.avoid_regions.len(),
        "tools": tools,
        "setups": setups,
    })
}
