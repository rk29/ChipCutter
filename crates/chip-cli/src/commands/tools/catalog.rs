//! Tool store persistence, global catalog loading, and parsing/lookup helpers.

use std::path::{Path, PathBuf};

use chip_machines::{
    GlobalToolCatalog, build_global_tool_catalog, builtin_global_tool_ids, load_available_machines,
    load_available_machines_in, resolve_machine_definition_cli_override_in,
};
use chip_project::{CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession, QueryContext};
use chip_tools::{
    CoolantMode, CuttingPreset, SpindleDirection, Tool, ToolId, ToolLibrary, ToolLibraryCommand,
    ToolLibraryOutcome, ToolLibrarySession, default_global_tool_library_path,
};

use crate::commands::author_util::save_project_to_dest;

pub(super) type ToolStoreMutation<T> =
    Result<(T, PathBuf, Vec<String>, Vec<String>), Box<dyn std::error::Error>>;

pub(super) enum ToolStore {
    Project {
        source: PathBuf,
        output: Option<PathBuf>,
        session: Box<ProjectSession>,
    },
    Global {
        path: PathBuf,
        session: Box<ToolLibrarySession>,
        catalog: Box<GlobalToolCatalog>,
        config_dir: Option<PathBuf>,
    },
}

impl ToolStore {
    fn rebuild_global_catalog(
        session: &ToolLibrarySession,
        config_dir: Option<&Path>,
    ) -> GlobalToolCatalog {
        let machines = if let Some(dir) = config_dir {
            let user_machines = dir.join("machines");
            load_available_machines_in(Some(&user_machines), Some(dir))
        } else {
            load_available_machines(None)
        };
        build_global_tool_catalog(Some(session.library()), &machines, None)
    }

    pub(super) fn open_for_write(
        project: Option<PathBuf>,
        config_dir: Option<PathBuf>,
        output: Option<PathBuf>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        if let Some(proj_path) = project {
            let doc = ProjectDocument::load_from_path(&proj_path)?;
            Ok(Self::Project {
                source: proj_path,
                output,
                session: Box::new(ProjectSession::new(doc)),
            })
        } else {
            let source_path = resolve_global_library_path(config_dir.as_deref())?;
            let dest_path = output.unwrap_or_else(|| source_path.clone());
            let builtins = builtin_global_tool_ids();
            let mut session = ToolLibrarySession::load_or_empty(source_path, builtins)?;
            session.set_storage_path(Some(dest_path.clone()));
            let catalog = Self::rebuild_global_catalog(&session, config_dir.as_deref());
            Ok(Self::Global {
                path: dest_path,
                session: Box::new(session),
                catalog: Box::new(catalog),
                config_dir,
            })
        }
    }

    pub(super) fn tools(&self) -> &[Tool] {
        match self {
            Self::Project { session, .. } => &session.doc().tools,
            Self::Global { catalog, .. } => &catalog.library.tools,
        }
    }

    pub(super) fn effective_machine_id(&self) -> Option<&str> {
        match self {
            Self::Project { session, .. } => Some(session.doc().effective_machine_id()),
            Self::Global { .. } => None,
        }
    }

    pub(super) fn add_tool(
        &mut self,
        tool: Tool,
    ) -> Result<(Tool, PathBuf), Box<dyn std::error::Error>> {
        match self {
            Self::Project {
                source,
                output,
                session,
            } => {
                let mut qctx = QueryContext::empty();
                if let Some(dir) = source.parent() {
                    qctx = qctx.with_project_dir(dir);
                }
                let added_id = match session.execute_with_context(
                    ProjectCommand::AddProjectTool {
                        tool: Box::new(tool),
                        undo_label: None,
                    },
                    &qctx,
                )? {
                    CommandOutcome::ProjectToolAdded { tool_id, .. } => tool_id,
                    _ => return Err("unexpected command outcome for AddProjectTool".into()),
                };
                let saved_tool =
                    session.doc().tool(&added_id).cloned().ok_or_else(|| {
                        format!("added tool '{}' missing from project", added_id.0)
                    })?;
                let dest = save_project_to_dest(session.doc(), source, output.clone())?;
                Ok((saved_tool, dest))
            }
            Self::Global {
                path,
                session,
                catalog,
                config_dir,
            } => {
                let outcome = session.execute(ToolLibraryCommand::UpsertTool {
                    tool: Box::new(tool.clone()),
                })?;
                let persisted = match outcome {
                    ToolLibraryOutcome::ToolUpserted { persisted_path, .. } => {
                        persisted_path.unwrap_or_else(|| path.clone())
                    }
                    _ => path.clone(),
                };
                **catalog = Self::rebuild_global_catalog(session, config_dir.as_deref());
                let saved = session.library().tool(&tool.id).cloned().unwrap_or(tool);
                Ok((saved, persisted))
            }
        }
    }

    pub(super) fn update_tool(
        &mut self,
        _idx: usize,
        original_tool_id: ToolId,
        edited: Tool,
    ) -> ToolStoreMutation<Tool> {
        match self {
            Self::Project {
                source,
                output,
                session,
            } => {
                let mut qctx = QueryContext::empty();
                if let Some(dir) = source.parent() {
                    qctx = qctx.with_project_dir(dir);
                }
                let (saved_id, inv_setups, inv_ops) = match session.execute_with_context(
                    ProjectCommand::UpdateProjectTool {
                        tool_id: original_tool_id,
                        tool: Box::new(edited),
                        undo_label: None,
                        undo_coalesce_key: None,
                    },
                    &qctx,
                )? {
                    CommandOutcome::ProjectToolUpdated {
                        new_tool_id,
                        invalidated_setup_ids,
                        invalidated_op_ids,
                        ..
                    } => (new_tool_id, invalidated_setup_ids, invalidated_op_ids),
                    _ => return Err("unexpected command outcome for UpdateProjectTool".into()),
                };
                let saved_tool =
                    session.doc().tool(&saved_id).cloned().ok_or_else(|| {
                        format!("updated tool '{}' missing from project", saved_id.0)
                    })?;
                let dest = save_project_to_dest(session.doc(), source, output.clone())?;
                Ok((saved_tool, dest, inv_setups, inv_ops))
            }
            Self::Global {
                path,
                session,
                catalog,
                config_dir,
            } => {
                if original_tool_id != edited.id {
                    let _ = session.execute(ToolLibraryCommand::RenameTool {
                        tool_id: original_tool_id,
                        new_id: Some(edited.id.clone()),
                        new_name: Some(edited.name.clone()),
                    })?;
                }
                let outcome = session.execute(ToolLibraryCommand::UpsertTool {
                    tool: Box::new(edited.clone()),
                })?;
                let persisted = match outcome {
                    ToolLibraryOutcome::ToolUpserted { persisted_path, .. } => {
                        persisted_path.unwrap_or_else(|| path.clone())
                    }
                    _ => path.clone(),
                };
                **catalog = Self::rebuild_global_catalog(session, config_dir.as_deref());
                let saved = session
                    .library()
                    .tool(&edited.id)
                    .cloned()
                    .unwrap_or(edited);
                Ok((saved, persisted, Vec::new(), Vec::new()))
            }
        }
    }

    pub(super) fn duplicate_tool(
        &mut self,
        src_idx: usize,
        source_id: ToolId,
        new_id: Option<String>,
        new_name: Option<String>,
        new_number: Option<u32>,
    ) -> Result<(Tool, PathBuf), Box<dyn std::error::Error>> {
        match self {
            Self::Project {
                source,
                output,
                session,
            } => {
                let mut qctx = QueryContext::empty();
                if let Some(dir) = source.parent() {
                    qctx = qctx.with_project_dir(dir);
                }
                let created_id = match session.execute_with_context(
                    ProjectCommand::DuplicateProjectTool {
                        tool_id: source_id,
                        new_id: new_id.map(ToolId),
                        new_name,
                        new_tool_number: new_number,
                    },
                    &qctx,
                )? {
                    CommandOutcome::ProjectToolDuplicated { new_tool_id, .. } => new_tool_id,
                    _ => return Err("unexpected command outcome for DuplicateProjectTool".into()),
                };
                let saved_tool = session.doc().tool(&created_id).cloned().ok_or_else(|| {
                    format!("duplicated tool '{}' missing from project", created_id.0)
                })?;
                let dest = save_project_to_dest(session.doc(), source, output.clone())?;
                Ok((saved_tool, dest))
            }
            Self::Global {
                path,
                session,
                catalog,
                config_dir,
            } => {
                let src = catalog.library.tools[src_idx].clone();
                let target_num =
                    new_number.unwrap_or_else(|| next_tool_number(&catalog.library.tools));
                let target_name = new_name.unwrap_or_else(|| format!("{} (Copy)", src.name));
                let outcome = session.execute(ToolLibraryCommand::CloneBuiltinTool {
                    source_tool: Box::new(src),
                    new_id: new_id.map(ToolId),
                    new_name: Some(target_name),
                    new_tool_number: Some(target_num),
                })?;
                let (created_id, persisted) = match outcome {
                    ToolLibraryOutcome::ToolCloned {
                        new_tool_id,
                        persisted_path,
                        ..
                    } => (new_tool_id, persisted_path.unwrap_or_else(|| path.clone())),
                    _ => return Err("unexpected command outcome for CloneBuiltinTool".into()),
                };
                **catalog = Self::rebuild_global_catalog(session, config_dir.as_deref());
                let saved = session
                    .library()
                    .tool(&created_id)
                    .cloned()
                    .ok_or_else(|| {
                        format!("cloned tool '{}' missing from global library", created_id.0)
                    })?;
                Ok((saved, persisted))
            }
        }
    }

    pub(super) fn remove_tool(
        &mut self,
        _idx: usize,
        tool_id: ToolId,
        force: bool,
    ) -> ToolStoreMutation<usize> {
        match self {
            Self::Project {
                source,
                output,
                session,
            } => {
                let mut qctx = QueryContext::empty();
                if let Some(dir) = source.parent() {
                    qctx = qctx.with_project_dir(dir);
                }
                let (remaining, inv_setups, inv_ops) = match session.execute_with_context(
                    ProjectCommand::RemoveProjectTool { tool_id, force },
                    &qctx,
                )? {
                    CommandOutcome::ProjectToolRemoved {
                        remaining_tools,
                        invalidated_setup_ids,
                        invalidated_op_ids,
                        ..
                    } => (remaining_tools, invalidated_setup_ids, invalidated_op_ids),
                    _ => return Err("unexpected command outcome for RemoveProjectTool".into()),
                };
                let dest = save_project_to_dest(session.doc(), source, output.clone())?;
                Ok((remaining, dest, inv_setups, inv_ops))
            }
            Self::Global {
                path,
                session,
                catalog,
                config_dir,
            } => {
                let outcome = session.execute(ToolLibraryCommand::DeleteTool { tool_id })?;
                let (remaining, persisted) = match outcome {
                    ToolLibraryOutcome::ToolDeleted {
                        remaining_tools,
                        persisted_path,
                        ..
                    } => (
                        remaining_tools,
                        persisted_path.unwrap_or_else(|| path.clone()),
                    ),
                    _ => return Err("unexpected command outcome for DeleteTool".into()),
                };
                **catalog = Self::rebuild_global_catalog(session, config_dir.as_deref());
                Ok((remaining, persisted, Vec::new(), Vec::new()))
            }
        }
    }

    pub(super) fn upsert_preset(
        &mut self,
        _idx: usize,
        tool_id: ToolId,
        preset: CuttingPreset,
    ) -> ToolStoreMutation<CuttingPreset> {
        match self {
            Self::Project {
                source,
                output,
                session,
            } => {
                let mut qctx = QueryContext::empty();
                if let Some(dir) = source.parent() {
                    qctx = qctx.with_project_dir(dir);
                }
                let (saved_pid, inv_setups, inv_ops) = match session.execute_with_context(
                    ProjectCommand::UpsertProjectToolPreset {
                        tool_id: tool_id.clone(),
                        preset: Box::new(preset.clone()),
                        undo_label: None,
                    },
                    &qctx,
                )? {
                    CommandOutcome::ProjectToolPresetUpserted {
                        preset_id,
                        invalidated_setup_ids,
                        invalidated_op_ids,
                        ..
                    } => (preset_id, invalidated_setup_ids, invalidated_op_ids),
                    _ => {
                        return Err("unexpected command outcome for UpsertProjectToolPreset".into());
                    }
                };
                let saved_preset = session
                    .doc()
                    .tool(&tool_id)
                    .and_then(|t| t.presets.iter().find(|p| p.id == saved_pid))
                    .cloned()
                    .unwrap_or(preset);
                let dest = save_project_to_dest(session.doc(), source, output.clone())?;
                Ok((saved_preset, dest, inv_setups, inv_ops))
            }
            Self::Global {
                path,
                session,
                catalog,
                config_dir,
            } => {
                let outcome = session.execute(ToolLibraryCommand::UpsertMaterialPreset {
                    tool_id: tool_id.clone(),
                    preset: Box::new(preset.clone()),
                })?;
                let persisted = match outcome {
                    ToolLibraryOutcome::MaterialPresetUpserted { persisted_path, .. } => {
                        persisted_path.unwrap_or_else(|| path.clone())
                    }
                    _ => path.clone(),
                };
                **catalog = Self::rebuild_global_catalog(session, config_dir.as_deref());
                Ok((preset, persisted, Vec::new(), Vec::new()))
            }
        }
    }

    pub(super) fn delete_preset(
        &mut self,
        _idx: usize,
        tool_id: ToolId,
        _preset_idx: usize,
        preset_id: String,
    ) -> Result<(String, usize, PathBuf), Box<dyn std::error::Error>> {
        match self {
            Self::Project {
                source,
                output,
                session,
            } => {
                let mut qctx = QueryContext::empty();
                if let Some(dir) = source.parent() {
                    qctx = qctx.with_project_dir(dir);
                }
                let removed_id = match session.execute_with_context(
                    ProjectCommand::RemoveProjectToolPreset {
                        tool_id: tool_id.clone(),
                        preset_id,
                    },
                    &qctx,
                )? {
                    CommandOutcome::ProjectToolPresetRemoved { preset_id, .. } => preset_id,
                    _ => {
                        return Err("unexpected command outcome for RemoveProjectToolPreset".into());
                    }
                };
                let remaining = session.doc().tool(&tool_id).map_or(0, |t| t.presets.len());
                let dest = save_project_to_dest(session.doc(), source, output.clone())?;
                Ok((removed_id, remaining, dest))
            }
            Self::Global {
                path,
                session,
                catalog,
                config_dir,
            } => {
                let outcome = session
                    .execute(ToolLibraryCommand::DeleteMaterialPreset { tool_id, preset_id })?;
                let (removed_id, remaining, persisted) = match outcome {
                    ToolLibraryOutcome::MaterialPresetDeleted {
                        preset_id,
                        remaining_presets,
                        persisted_path,
                        ..
                    } => (
                        preset_id,
                        remaining_presets,
                        persisted_path.unwrap_or_else(|| path.clone()),
                    ),
                    _ => return Err("unexpected command outcome for DeleteMaterialPreset".into()),
                };
                **catalog = Self::rebuild_global_catalog(session, config_dir.as_deref());
                Ok((removed_id, remaining, persisted))
            }
        }
    }
}

fn resolve_global_library_path(config_dir: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(dir) = config_dir {
        Ok(dir.join("default.tools.toml"))
    } else {
        default_global_tool_library_path().ok_or_else(|| {
            "unable to determine OS user config directory; pass --config-dir <dir> or --project <proj>".to_string()
        })
    }
}

fn load_user_tool_library_for_cli(config_dir: Option<&Path>) -> Option<ToolLibrary> {
    if let Some(dir) = config_dir {
        let default_path = dir.join("default.tools.toml");
        if default_path.exists() {
            return ToolLibrary::load_from_path(&default_path).ok();
        }
        let alt_path = dir.join("tools.toml");
        if alt_path.exists() {
            return ToolLibrary::load_from_path(&alt_path).ok();
        }
        None
    } else {
        default_global_tool_library_path()
            .filter(|p| p.exists())
            .and_then(|p| ToolLibrary::load_from_path(&p).ok())
    }
}

/// Loads the unified [`GlobalToolCatalog`] (user global library + all built-in tools across starter
/// libraries and built-in machines), tagging preferred tools for `active_machine_id`.
pub(crate) fn load_cli_global_tool_catalog(
    config_dir: Option<&Path>,
    active_machine_id: Option<&str>,
    project_dir: Option<&Path>,
) -> GlobalToolCatalog {
    let user_lib = load_user_tool_library_for_cli(config_dir);
    let machines = if let Some(dir) = config_dir {
        let user_machines = dir.join("machines");
        load_available_machines_in(Some(&user_machines), project_dir.or(Some(dir)))
    } else {
        load_available_machines(project_dir)
    };
    build_global_tool_catalog(user_lib.as_ref(), &machines, active_machine_id)
}

/// Loads the unified [`GlobalToolCatalog`] anchored on an explicit `--machine` ID or `.machine.toml`
/// path (returning an error if the machine specification cannot be resolved).
pub(super) fn load_cli_global_tool_catalog_for_machine(
    machine_spec: Option<&str>,
    config_dir: Option<&Path>,
    project_dir: Option<&Path>,
) -> Result<(GlobalToolCatalog, Option<chip_machines::MachineDefinition>), Box<dyn std::error::Error>>
{
    let user_lib = load_user_tool_library_for_cli(config_dir);
    let user_machines_dir = config_dir.map(|d| d.join("machines"));
    let mut machines = if let Some(ref udir) = user_machines_dir {
        load_available_machines_in(Some(udir.as_path()), project_dir.or(config_dir))
    } else {
        load_available_machines(project_dir)
    };

    let resolved_machine = if let Some(spec) = machine_spec {
        let m = resolve_machine_definition_cli_override_in(
            spec,
            user_machines_dir.as_deref(),
            project_dir.or(config_dir),
        )?;
        if let Some(slot) = machines
            .iter_mut()
            .find(|existing| existing.id.eq_ignore_ascii_case(&m.id))
        {
            *slot = m.clone();
        } else {
            machines.push(m.clone());
        }
        Some(m)
    } else {
        None
    };

    let active_id = resolved_machine.as_ref().map(|m| m.id.as_str());
    let catalog = build_global_tool_catalog(user_lib.as_ref(), &machines, active_id);
    Ok((catalog, resolved_machine))
}

/// Resolves a tool inside a [`GlobalToolCatalog`] by exact ID first, then by tool number or display
/// name preferring the active machine's preferred tools before falling back to all global tools.
pub(crate) fn find_tool_in_global_catalog<'a>(
    catalog: &'a GlobalToolCatalog,
    filter: &str,
) -> Option<&'a Tool> {
    let f = filter.trim();
    if f.is_empty() {
        return None;
    }
    if let Some(t) = catalog
        .library
        .tools
        .iter()
        .find(|t| t.id.0.eq_ignore_ascii_case(f))
    {
        return Some(t);
    }
    let preferred = catalog.preferred_tools();
    let num_str = f
        .strip_prefix('T')
        .or_else(|| f.strip_prefix('t'))
        .unwrap_or(f);
    if let Ok(num) = num_str.parse::<u32>() {
        if let Some(t) = preferred.iter().copied().find(|t| t.tool_number == num) {
            return Some(t);
        }
        if let Some(t) = catalog.library.tools.iter().find(|t| t.tool_number == num) {
            return Some(t);
        }
    }
    if let Some(t) = preferred
        .iter()
        .copied()
        .find(|t| t.name.eq_ignore_ascii_case(f))
    {
        return Some(t);
    }
    catalog
        .library
        .tools
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case(f))
}

pub(super) fn parse_spindle_dir(raw: &str) -> Result<SpindleDirection, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "cw" | "m3" => Ok(SpindleDirection::Cw),
        "ccw" | "m4" => Ok(SpindleDirection::Ccw),
        other => Err(format!("invalid --spindle '{other}'; expected cw or ccw")),
    }
}

pub(super) fn parse_coolant_mode(raw: &str) -> Result<CoolantMode, String> {
    match raw.trim().to_ascii_lowercase().replace('_', "-").as_str() {
        "disabled" | "off" | "none" | "m9" => Ok(CoolantMode::Disabled),
        "flood" | "m8" => Ok(CoolantMode::Flood),
        "mist" | "m7" => Ok(CoolantMode::Mist),
        "air" | "air-blast" | "airblast" => Ok(CoolantMode::AirBlast),
        other => Err(format!(
            "invalid --coolant '{other}'; expected disabled, flood, mist, or air-blast"
        )),
    }
}

pub(super) fn find_tool_index(tools: &[Tool], filter: &str) -> Result<usize, String> {
    let f = filter.trim();
    if let Some(i) = tools.iter().position(|t| t.id.0.eq_ignore_ascii_case(f)) {
        return Ok(i);
    }
    let num_str = f
        .strip_prefix('T')
        .or_else(|| f.strip_prefix('t'))
        .unwrap_or(f);
    if let Ok(num) = num_str.parse::<u32>()
        && let Some(i) = tools.iter().position(|t| t.tool_number == num)
    {
        return Ok(i);
    }
    tools
        .iter()
        .position(|t| t.name.eq_ignore_ascii_case(f))
        .ok_or_else(|| format!("no tool matched '{filter}'"))
}

pub(super) fn next_tool_number(tools: &[Tool]) -> u32 {
    let mut n = 1u32;
    while tools.iter().any(|t| t.tool_number == n) {
        n += 1;
    }
    n
}

pub(super) fn next_tool_id(tools: &[Tool], prefix: &str, num: u32) -> String {
    let base = format!("t{num}_{prefix}");
    if !tools.iter().any(|t| t.id.0 == base) {
        return base;
    }
    let mut k = 2usize;
    loop {
        let cand = format!("{base}_{k}");
        if !tools.iter().any(|t| t.id.0 == cand) {
            return cand;
        }
        k += 1;
    }
}
