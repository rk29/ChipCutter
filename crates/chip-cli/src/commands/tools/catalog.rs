//! Tool store persistence, global catalog loading, and parsing/lookup helpers.

use std::path::{Path, PathBuf};

use chip_machines::{
    GlobalToolCatalog, build_global_tool_catalog, load_available_machines,
    load_available_machines_in, resolve_machine_definition_cli_override_in,
};
use chip_project::ProjectDocument;
use chip_tools::{
    CoolantMode, SpindleDirection, Tool, ToolId, ToolLibrary, default_global_tool_library_path,
    default_starter_tool_library,
};

use crate::commands::author_util::save_project_to_dest;

pub(super) enum ToolStore {
    Project {
        source: PathBuf,
        output: Option<PathBuf>,
        doc: Box<ProjectDocument>,
    },
    Global {
        path: PathBuf,
        lib: ToolLibrary,
    },
}

impl ToolStore {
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
                doc: Box::new(doc),
            })
        } else {
            let path = resolve_global_library_path(config_dir.as_deref())?;
            let lib = if path.exists() {
                ToolLibrary::load_from_path(&path)?
            } else {
                default_starter_tool_library()
            };
            Ok(Self::Global {
                path: output.unwrap_or(path),
                lib,
            })
        }
    }

    pub(super) fn tools(&self) -> &[Tool] {
        match self {
            Self::Project { doc, .. } => &doc.tools,
            Self::Global { lib, .. } => &lib.tools,
        }
    }

    pub(super) fn tools_mut(&mut self) -> &mut Vec<Tool> {
        match self {
            Self::Project { doc, .. } => &mut doc.tools,
            Self::Global { lib, .. } => &mut lib.tools,
        }
    }

    pub(super) fn sort_and_save(&mut self) -> Result<PathBuf, Box<dyn std::error::Error>> {
        match self {
            Self::Project {
                source,
                output,
                doc,
            } => {
                doc.sort_tools_deterministically();
                save_project_to_dest(doc, source, output.clone())
            }
            Self::Global { path, lib } => {
                lib.sort_deterministically();
                lib.save_to_path(path)?;
                Ok(path.clone())
            }
        }
    }

    pub(super) fn mark_ops_dirty_for_tool(&mut self, tool_id: &ToolId) {
        if let Self::Project { doc, .. } = self {
            for setup in &mut doc.setups {
                for op in &mut setup.operations {
                    if op.tool_id.as_ref() == Some(tool_id)
                        || op.clearing_tool_id() == Some(tool_id)
                    {
                        op.mark_dirty();
                    }
                }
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
