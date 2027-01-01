//! Typed global tool library commands and session executor (`chip-tools`).
//!
//! Keeps user/global tool library mutations separate from `ProjectCommand`, enforcing
//! compiled-in read-only protection, cutter geometry and cutting-preset validation before
//! mutating state, deterministic sorting, and atomic disk persistence when storage-backed.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    builtin::{default_starter_tool_library, starter_undercut_tools},
    feeds_speeds::CuttingPreset,
    model::{Tool, ToolId, ToolValidationError},
    profile_ref::{ProfileRefError, validate_explicit_tools_file_arg},
    storage::{
        ToolLibrary, ToolStorageError, load_user_global_tool_library_from,
        save_user_global_tool_library_to,
    },
};

/// Errors raised when validating or executing a [`ToolLibraryCommand`].
#[derive(Debug, Error)]
pub enum ToolLibraryError {
    #[error(
        "built-in tool '{tool_id}' is strictly read-only; clone it to a custom tool ID before editing"
    )]
    BuiltInReadOnly { tool_id: ToolId },
    #[error("tool '{tool_id}' was not found in the user global tool library")]
    ToolNotFound { tool_id: ToolId },
    #[error("tool '{tool_id}' already exists in the user global tool library")]
    ToolAlreadyExists { tool_id: ToolId },
    #[error("material preset '{preset_id}' was not found on tool '{tool_id}'")]
    PresetNotFound { tool_id: ToolId, preset_id: String },
    #[error("invalid material preset '{preset_id}' on tool '{tool_id}': {message}")]
    InvalidPreset {
        tool_id: ToolId,
        preset_id: String,
        message: String,
    },
    #[error("invalid tool rename: {message}")]
    InvalidRename { message: String },
    #[error(transparent)]
    Validation(#[from] ToolValidationError),
    #[error(transparent)]
    Storage(#[from] ToolStorageError),
    #[error(transparent)]
    ProfileRef(#[from] ProfileRefError),
}

/// Typed mutation commands for the user's global [`ToolLibrary`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ToolLibraryCommand {
    /// Inserts or replaces a user-owned tool after validating its geometry and presets.
    UpsertTool { tool: Box<Tool> },
    /// Deletes a user-owned tool by ID. Built-in IDs are rejected.
    DeleteTool { tool_id: ToolId },
    /// Renames a user-owned tool's display name and/or stable ID.
    RenameTool {
        tool_id: ToolId,
        new_id: Option<ToolId>,
        new_name: Option<String>,
    },
    /// Inserts or updates a material [`CuttingPreset`] on a user-owned tool.
    UpsertMaterialPreset {
        tool_id: ToolId,
        preset: Box<CuttingPreset>,
    },
    /// Deletes a material [`CuttingPreset`] by ID from a user-owned tool.
    DeleteMaterialPreset { tool_id: ToolId, preset_id: String },
    /// Imports a batch of tools into the user global library, skipping built-in IDs.
    ImportTools {
        tools: Vec<Tool>,
        overwrite_existing: bool,
    },
    /// Clones a built-in (or user) tool into a new editable user-owned tool with a unique ID.
    CloneBuiltinTool {
        source_tool: Box<Tool>,
        new_id: Option<ToolId>,
        new_name: Option<String>,
        new_tool_number: Option<u32>,
    },
    /// Validates and saves a [`ToolLibrary`] atomically to an explicit `.tools.toml` file path.
    SaveToolLibraryToFile {
        library: Box<ToolLibrary>,
        target_path: PathBuf,
    },
    /// Loads and validates a `.tools.toml` file from disk without mutating built-in starter tools.
    LoadToolLibraryFromFile { source_path: PathBuf },
}

/// Structured result produced by [`ToolLibrarySession::execute`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ToolLibraryOutcome {
    ToolUpserted {
        tool_id: ToolId,
        created: bool,
        persisted_path: Option<PathBuf>,
    },
    ToolDeleted {
        tool_id: ToolId,
        remaining_tools: usize,
        persisted_path: Option<PathBuf>,
    },
    ToolRenamed {
        old_tool_id: ToolId,
        new_tool_id: ToolId,
        name: String,
        persisted_path: Option<PathBuf>,
    },
    MaterialPresetUpserted {
        tool_id: ToolId,
        preset_id: String,
        created: bool,
        persisted_path: Option<PathBuf>,
    },
    MaterialPresetDeleted {
        tool_id: ToolId,
        preset_id: String,
        remaining_presets: usize,
        persisted_path: Option<PathBuf>,
    },
    ToolsImported {
        imported_ids: Vec<ToolId>,
        skipped_ids: Vec<ToolId>,
        persisted_path: Option<PathBuf>,
    },
    ToolCloned {
        source_tool_id: ToolId,
        new_tool_id: ToolId,
        persisted_path: Option<PathBuf>,
    },
    ToolLibrarySavedToFile {
        library: Box<ToolLibrary>,
        target_path: PathBuf,
    },
    ToolLibraryLoadedFromFile {
        library: Box<ToolLibrary>,
        source_path: PathBuf,
    },
}

/// Validates a single [`CuttingPreset`] before mutating a tool in the global library.
pub fn validate_cutting_preset(
    tool_id: &ToolId,
    preset: &CuttingPreset,
) -> Result<(), ToolLibraryError> {
    let pid = preset.id.trim();
    if pid.is_empty() {
        return Err(ToolLibraryError::InvalidPreset {
            tool_id: tool_id.clone(),
            preset_id: preset.id.clone(),
            message: "preset id cannot be empty".to_string(),
        });
    }
    if preset.name.trim().is_empty() {
        return Err(ToolLibraryError::InvalidPreset {
            tool_id: tool_id.clone(),
            preset_id: preset.id.clone(),
            message: "preset name cannot be empty".to_string(),
        });
    }
    if !preset.spindle_rpm.is_finite() || preset.spindle_rpm <= 0.0 {
        return Err(ToolLibraryError::InvalidPreset {
            tool_id: tool_id.clone(),
            preset_id: preset.id.clone(),
            message: "spindle_rpm must be finite and > 0".to_string(),
        });
    }
    if !preset.surface_speed_m_min.is_finite() || preset.surface_speed_m_min < 0.0 {
        return Err(ToolLibraryError::InvalidPreset {
            tool_id: tool_id.clone(),
            preset_id: preset.id.clone(),
            message: "surface_speed_m_min must be finite and >= 0".to_string(),
        });
    }
    if !preset.cutting_feed_mm_min.is_finite() || preset.cutting_feed_mm_min <= 0.0 {
        return Err(ToolLibraryError::InvalidPreset {
            tool_id: tool_id.clone(),
            preset_id: preset.id.clone(),
            message: "cutting_feed_mm_min must be finite and > 0".to_string(),
        });
    }
    if !preset.chipload_mm_tooth.is_finite() || preset.chipload_mm_tooth < 0.0 {
        return Err(ToolLibraryError::InvalidPreset {
            tool_id: tool_id.clone(),
            preset_id: preset.id.clone(),
            message: "chipload_mm_tooth must be finite and >= 0".to_string(),
        });
    }
    if !preset.lead_feed_mm_min.is_finite()
        || preset.lead_feed_mm_min < 0.0
        || !preset.ramp_feed_mm_min.is_finite()
        || preset.ramp_feed_mm_min < 0.0
        || !preset.plunge_feed_mm_min.is_finite()
        || preset.plunge_feed_mm_min <= 0.0
    {
        return Err(ToolLibraryError::InvalidPreset {
            tool_id: tool_id.clone(),
            preset_id: preset.id.clone(),
            message: "lead/ramp feeds must be finite >= 0 and plunge_feed_mm_min must be > 0"
                .to_string(),
        });
    }
    if !preset.default_stepdown_mm.is_finite()
        || preset.default_stepdown_mm <= 0.0
        || !preset.default_stepover_mm.is_finite()
        || preset.default_stepover_mm <= 0.0
    {
        return Err(ToolLibraryError::InvalidPreset {
            tool_id: tool_id.clone(),
            preset_id: preset.id.clone(),
            message: "default_stepdown_mm and default_stepover_mm must be finite and > 0"
                .to_string(),
        });
    }
    if let Some(opt) = preset.optimal_load_mm
        && (!opt.is_finite() || opt <= 0.0)
    {
        return Err(ToolLibraryError::InvalidPreset {
            tool_id: tool_id.clone(),
            preset_id: preset.id.clone(),
            message: "optimal_load_mm must be finite and > 0".to_string(),
        });
    }
    Ok(())
}

fn validate_tool_and_presets(tool: &Tool) -> Result<(), ToolLibraryError> {
    tool.validate()?;
    for preset in &tool.presets {
        validate_cutting_preset(&tool.id, preset)?;
    }
    Ok(())
}

/// Command-driven session owning the user's global [`ToolLibrary`], protected built-in tool IDs,
/// and optional atomic persistence path (in-memory when `storage_path` is `None`).
#[derive(Debug, Clone)]
pub struct ToolLibrarySession {
    library: ToolLibrary,
    builtin_ids: BTreeSet<ToolId>,
    storage_path: Option<PathBuf>,
}

impl ToolLibrarySession {
    /// Returns the baseline built-in tool IDs compiled directly into `chip-tools` (starter shop
    /// tools + starter undercut tools). Callers with access to `chip-machines` should prefer
    /// `chip_machines::builtin_global_tool_ids()` to also include built-in machine starter tools.
    pub fn default_builtin_ids() -> BTreeSet<ToolId> {
        let mut ids = BTreeSet::new();
        for tool in default_starter_tool_library().tools {
            ids.insert(tool.id);
        }
        for tool in starter_undercut_tools() {
            ids.insert(tool.id);
        }
        ids
    }

    /// Creates an in-memory session (never touches disk on `execute`), ideal for headless runs
    /// and isolated unit/BDD tests.
    pub fn in_memory(mut library: ToolLibrary, builtin_ids: BTreeSet<ToolId>) -> Self {
        library.tools.retain(|t| !builtin_ids.contains(&t.id));
        library.sort_deterministically();
        Self {
            library,
            builtin_ids,
            storage_path: None,
        }
    }

    /// Creates a disk-backed session persisting atomically to `storage_path` after every mutation.
    pub fn with_storage(
        mut library: ToolLibrary,
        builtin_ids: BTreeSet<ToolId>,
        storage_path: PathBuf,
    ) -> Self {
        library.tools.retain(|t| !builtin_ids.contains(&t.id));
        library.sort_deterministically();
        Self {
            library,
            builtin_ids,
            storage_path: Some(storage_path),
        }
    }

    /// Loads the user global library from `storage_path` (or starts empty if the file does not
    /// yet exist), filtering out any reserved built-in IDs and persisting atomically on edits.
    pub fn load_or_empty(
        storage_path: PathBuf,
        builtin_ids: BTreeSet<ToolId>,
    ) -> Result<Self, ToolLibraryError> {
        let library = load_user_global_tool_library_from(&storage_path)?;
        Ok(Self::with_storage(library, builtin_ids, storage_path))
    }

    pub fn library(&self) -> &ToolLibrary {
        &self.library
    }

    pub fn builtin_ids(&self) -> &BTreeSet<ToolId> {
        &self.builtin_ids
    }

    pub fn storage_path(&self) -> Option<&Path> {
        self.storage_path.as_deref()
    }

    pub fn set_storage_path(&mut self, storage_path: Option<PathBuf>) {
        self.storage_path = storage_path;
    }

    pub fn is_builtin(&self, id: &ToolId) -> bool {
        self.builtin_ids
            .iter()
            .any(|b| b.0.eq_ignore_ascii_case(&id.0))
    }

    fn check_not_builtin(&self, id: &ToolId) -> Result<(), ToolLibraryError> {
        if self.is_builtin(id) {
            return Err(ToolLibraryError::BuiltInReadOnly {
                tool_id: id.clone(),
            });
        }
        Ok(())
    }

    fn persist_candidate(
        &self,
        candidate: &ToolLibrary,
    ) -> Result<Option<PathBuf>, ToolLibraryError> {
        let Some(path) = &self.storage_path else {
            return Ok(None);
        };
        save_user_global_tool_library_to(candidate, path, &self.builtin_ids)?;
        Ok(Some(path.clone()))
    }

    fn allocate_unique_id(&self, base_slug: &str) -> ToolId {
        let clean = base_slug.trim();
        let base = if clean.is_empty() {
            "user_custom_tool"
        } else {
            clean
        };
        let is_taken = |cand: &str| {
            self.builtin_ids
                .iter()
                .any(|b| b.0.eq_ignore_ascii_case(cand))
                || self
                    .library
                    .tools
                    .iter()
                    .any(|t| t.id.0.eq_ignore_ascii_case(cand))
        };
        if !is_taken(base) {
            return ToolId(base.to_string());
        }
        for n in 2..10_000 {
            let cand = format!("{base}_{n}");
            if !is_taken(&cand) {
                return ToolId(cand);
            }
        }
        ToolId(format!("{base}_custom"))
    }

    fn next_tool_number(&self, seed_min: u32) -> u32 {
        let mut n = seed_min.max(1);
        while self.library.tools.iter().any(|t| t.tool_number == n) {
            n += 1;
        }
        n
    }

    /// Executes a typed [`ToolLibraryCommand`] atomically: validates preconditions and persists
    /// (when storage-backed) before committing the mutated library state.
    pub fn execute(
        &mut self,
        cmd: ToolLibraryCommand,
    ) -> Result<ToolLibraryOutcome, ToolLibraryError> {
        match cmd {
            ToolLibraryCommand::UpsertTool { tool } => {
                self.check_not_builtin(&tool.id)?;
                validate_tool_and_presets(&tool)?;
                let mut next = self.library.clone();
                let created = if let Some(slot) = next.tool_mut(&tool.id) {
                    *slot = *tool.clone();
                    false
                } else {
                    next.tools.push(*tool.clone());
                    true
                };
                next.sort_deterministically();
                let persisted_path = self.persist_candidate(&next)?;
                self.library = next;
                Ok(ToolLibraryOutcome::ToolUpserted {
                    tool_id: tool.id,
                    created,
                    persisted_path,
                })
            }
            ToolLibraryCommand::DeleteTool { tool_id } => {
                self.check_not_builtin(&tool_id)?;
                let idx = self
                    .library
                    .tools
                    .iter()
                    .position(|t| t.id == tool_id)
                    .ok_or_else(|| ToolLibraryError::ToolNotFound {
                        tool_id: tool_id.clone(),
                    })?;
                let mut next = self.library.clone();
                next.tools.remove(idx);
                next.sort_deterministically();
                let remaining_tools = next.tools.len();
                let persisted_path = self.persist_candidate(&next)?;
                self.library = next;
                Ok(ToolLibraryOutcome::ToolDeleted {
                    tool_id,
                    remaining_tools,
                    persisted_path,
                })
            }
            ToolLibraryCommand::RenameTool {
                tool_id,
                new_id,
                new_name,
            } => {
                self.check_not_builtin(&tool_id)?;
                let idx = self
                    .library
                    .tools
                    .iter()
                    .position(|t| t.id == tool_id)
                    .ok_or_else(|| ToolLibraryError::ToolNotFound {
                        tool_id: tool_id.clone(),
                    })?;
                if new_id.is_none() && new_name.is_none() {
                    return Err(ToolLibraryError::InvalidRename {
                        message: "at least one of new_id or new_name must be provided".to_string(),
                    });
                }
                let mut next = self.library.clone();
                let target_id = match new_id {
                    Some(nid) => {
                        if nid.0.trim().is_empty() {
                            return Err(ToolLibraryError::InvalidRename {
                                message: "new_id cannot be empty".to_string(),
                            });
                        }
                        self.check_not_builtin(&nid)?;
                        if nid != tool_id
                            && next
                                .tools
                                .iter()
                                .any(|t| t.id.0.eq_ignore_ascii_case(&nid.0))
                        {
                            return Err(ToolLibraryError::ToolAlreadyExists { tool_id: nid });
                        }
                        nid
                    }
                    None => tool_id.clone(),
                };
                if let Some(ref name) = new_name
                    && name.trim().is_empty()
                {
                    return Err(ToolLibraryError::InvalidRename {
                        message: "new_name cannot be empty".to_string(),
                    });
                }
                next.tools[idx].id = target_id.clone();
                if let Some(name) = new_name {
                    next.tools[idx].name = name;
                }
                let final_name = next.tools[idx].name.clone();
                validate_tool_and_presets(&next.tools[idx])?;
                next.sort_deterministically();
                let persisted_path = self.persist_candidate(&next)?;
                self.library = next;
                Ok(ToolLibraryOutcome::ToolRenamed {
                    old_tool_id: tool_id,
                    new_tool_id: target_id,
                    name: final_name,
                    persisted_path,
                })
            }
            ToolLibraryCommand::UpsertMaterialPreset { tool_id, preset } => {
                self.check_not_builtin(&tool_id)?;
                validate_cutting_preset(&tool_id, &preset)?;
                let idx = self
                    .library
                    .tools
                    .iter()
                    .position(|t| t.id == tool_id)
                    .ok_or_else(|| ToolLibraryError::ToolNotFound {
                        tool_id: tool_id.clone(),
                    })?;
                let mut next = self.library.clone();
                let preset_id = preset.id.clone();
                let created = if let Some(slot) = next.tools[idx]
                    .presets
                    .iter_mut()
                    .find(|p| p.id == preset_id)
                {
                    *slot = *preset;
                    false
                } else {
                    next.tools[idx].presets.push(*preset);
                    true
                };
                validate_tool_and_presets(&next.tools[idx])?;
                next.sort_deterministically();
                let persisted_path = self.persist_candidate(&next)?;
                self.library = next;
                Ok(ToolLibraryOutcome::MaterialPresetUpserted {
                    tool_id,
                    preset_id,
                    created,
                    persisted_path,
                })
            }
            ToolLibraryCommand::DeleteMaterialPreset { tool_id, preset_id } => {
                self.check_not_builtin(&tool_id)?;
                let idx = self
                    .library
                    .tools
                    .iter()
                    .position(|t| t.id == tool_id)
                    .ok_or_else(|| ToolLibraryError::ToolNotFound {
                        tool_id: tool_id.clone(),
                    })?;
                let p_idx = self.library.tools[idx]
                    .presets
                    .iter()
                    .position(|p| p.id == preset_id)
                    .ok_or_else(|| ToolLibraryError::PresetNotFound {
                        tool_id: tool_id.clone(),
                        preset_id: preset_id.clone(),
                    })?;
                let mut next = self.library.clone();
                next.tools[idx].presets.remove(p_idx);
                let remaining_presets = next.tools[idx].presets.len();
                next.sort_deterministically();
                let persisted_path = self.persist_candidate(&next)?;
                self.library = next;
                Ok(ToolLibraryOutcome::MaterialPresetDeleted {
                    tool_id,
                    preset_id,
                    remaining_presets,
                    persisted_path,
                })
            }
            ToolLibraryCommand::ImportTools {
                tools,
                overwrite_existing,
            } => {
                let mut next = self.library.clone();
                let mut imported_ids = Vec::new();
                let mut skipped_ids = Vec::new();
                for tool in tools {
                    if self.is_builtin(&tool.id) {
                        skipped_ids.push(tool.id);
                        continue;
                    }
                    validate_tool_and_presets(&tool)?;
                    if let Some(slot) = next.tool_mut(&tool.id) {
                        if overwrite_existing {
                            *slot = tool.clone();
                            imported_ids.push(tool.id);
                        } else {
                            skipped_ids.push(tool.id);
                        }
                    } else {
                        imported_ids.push(tool.id.clone());
                        next.tools.push(tool);
                    }
                }
                next.sort_deterministically();
                let persisted_path = self.persist_candidate(&next)?;
                self.library = next;
                Ok(ToolLibraryOutcome::ToolsImported {
                    imported_ids,
                    skipped_ids,
                    persisted_path,
                })
            }
            ToolLibraryCommand::CloneBuiltinTool {
                source_tool,
                new_id,
                new_name,
                new_tool_number,
            } => {
                let source_tool_id = source_tool.id.clone();
                let num = new_tool_number.unwrap_or_else(|| {
                    let max_existing = self
                        .library
                        .tools
                        .iter()
                        .map(|t| t.tool_number)
                        .max()
                        .unwrap_or(0)
                        .max(source_tool.tool_number);
                    self.next_tool_number(max_existing + 1)
                });
                let target_id = match new_id {
                    Some(explicit) => {
                        if explicit.0.trim().is_empty() {
                            return Err(ToolLibraryError::InvalidRename {
                                message: "cloned tool new_id cannot be empty".to_string(),
                            });
                        }
                        self.check_not_builtin(&explicit)?;
                        if self
                            .library
                            .tools
                            .iter()
                            .any(|t| t.id.0.eq_ignore_ascii_case(&explicit.0))
                        {
                            return Err(ToolLibraryError::ToolAlreadyExists { tool_id: explicit });
                        }
                        explicit
                    }
                    None => {
                        let base_slug = format!("user_{}_copy_t{num}", source_tool_id.0);
                        self.allocate_unique_id(&base_slug)
                    }
                };
                let mut cloned = *source_tool;
                cloned.id = target_id.clone();
                cloned.tool_number = num;
                cloned.length_offset_number = num;
                cloned.diameter_offset_number = num;
                cloned.name = match new_name {
                    Some(n) if !n.trim().is_empty() => n,
                    _ => format!("{} (Custom)", cloned.name),
                };
                validate_tool_and_presets(&cloned)?;
                let mut next = self.library.clone();
                next.tools.push(cloned);
                next.sort_deterministically();
                let persisted_path = self.persist_candidate(&next)?;
                self.library = next;
                Ok(ToolLibraryOutcome::ToolCloned {
                    source_tool_id,
                    new_tool_id: target_id,
                    persisted_path,
                })
            }
            ToolLibraryCommand::SaveToolLibraryToFile {
                library,
                target_path,
            } => {
                let path_str = target_path.to_string_lossy();
                let _ = validate_explicit_tools_file_arg(&path_str)?;
                let mut candidate = *library;
                if candidate.schema_version == 0 {
                    candidate.schema_version = ToolLibrary::CURRENT_SCHEMA_VERSION;
                }
                if candidate.name.trim().is_empty() {
                    candidate.name = target_path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .and_then(|s| s.strip_suffix(".tools.toml"))
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or("Custom Tool Library")
                        .to_string();
                }
                candidate.validate_all()?;
                for tool in &candidate.tools {
                    validate_tool_and_presets(tool)?;
                }
                candidate.sort_deterministically();
                candidate.save_to_path(&target_path)?;
                Ok(ToolLibraryOutcome::ToolLibrarySavedToFile {
                    library: Box::new(candidate),
                    target_path,
                })
            }
            ToolLibraryCommand::LoadToolLibraryFromFile { source_path } => {
                let path_str = source_path.to_string_lossy();
                let _ = validate_explicit_tools_file_arg(&path_str)?;
                let mut loaded = ToolLibrary::load_from_path(&source_path)?;
                for tool in &loaded.tools {
                    validate_tool_and_presets(tool)?;
                }
                loaded.sort_deterministically();
                Ok(ToolLibraryOutcome::ToolLibraryLoadedFromFile {
                    library: Box::new(loaded),
                    source_path,
                })
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::{
        feeds_speeds::SurfaceSpeedPresetSpec,
        model::{CoolantMode, CutterGeometry, SpindleDirection},
    };
    use chip_math::DisplayUnit;

    fn sample_custom_tool(id: &str, num: u32, diam: f64) -> Tool {
        let mut t = Tool {
            id: ToolId(id.to_string()),
            tool_number: num,
            length_offset_number: num,
            diameter_offset_number: num,
            name: format!("Custom {diam}mm Flat"),
            vendor: Some("Shop".to_string()),
            product_id: None,
            native_unit: DisplayUnit::Millimeter,
            spindle_direction: SpindleDirection::Cw,
            default_coolant: CoolantMode::Flood,
            stickout_length_mm: 24.0,
            geometry: CutterGeometry::FlatEndmill {
                diameter_mm: diam,
                flute_length_mm: 16.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: diam,
                flutes: 3,
            },
            presets: Vec::new(),
        };
        t.presets
            .push(CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
                id: "alu_rough",
                name: "Aluminum Roughing",
                material: "Aluminum 6061-T6",
                diameter_mm: diam,
                flutes: 3,
                surface_speed_m_min: 200.0,
                chipload_mm_tooth: 0.04,
                default_stepdown_mm: 2.0,
                default_stepover_mm: 2.0,
                coolant_override: Some(CoolantMode::Mist),
            }));
        t
    }

    #[test]
    fn tool_library_session_rejects_builtin_mutations_and_invalid_geometry() {
        let builtins = ToolLibrarySession::default_builtin_ids();
        let starter = default_starter_tool_library();
        let builtin_tool = starter.tools[0].clone();
        let mut session = ToolLibrarySession::in_memory(
            ToolLibrary {
                schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
                name: "User Global Tools".to_string(),
                tools: Vec::new(),
            },
            builtins,
        );

        assert!(matches!(
            session.execute(ToolLibraryCommand::UpsertTool {
                tool: Box::new(builtin_tool.clone()),
            }),
            Err(ToolLibraryError::BuiltInReadOnly { .. })
        ));
        assert!(matches!(
            session.execute(ToolLibraryCommand::DeleteTool {
                tool_id: builtin_tool.id.clone(),
            }),
            Err(ToolLibraryError::BuiltInReadOnly { .. })
        ));

        let mut bad_tool = sample_custom_tool("user_bad", 99, -2.0);
        assert!(matches!(
            session.execute(ToolLibraryCommand::UpsertTool {
                tool: Box::new(bad_tool.clone()),
            }),
            Err(ToolLibraryError::Validation(_))
        ));
        bad_tool.geometry = CutterGeometry::FlatEndmill {
            diameter_mm: 6.0,
            flute_length_mm: 16.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: 6.0,
            flutes: 3,
        };
        bad_tool.presets[0].spindle_rpm = 0.0;
        assert!(matches!(
            session.execute(ToolLibraryCommand::UpsertTool {
                tool: Box::new(bad_tool),
            }),
            Err(ToolLibraryError::InvalidPreset { .. })
        ));
        assert!(session.library().tools.is_empty());
    }

    #[test]
    fn tool_library_session_crud_clone_import_and_atomic_persistence() {
        let tmp = std::env::temp_dir().join(format!(
            "chip_tools_cmd_session_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        let path = tmp.join("default.tools.toml");

        let builtins = ToolLibrarySession::default_builtin_ids();
        let starter = default_starter_tool_library();
        let builtin_tool = starter.tools[0].clone();

        let mut session =
            ToolLibrarySession::load_or_empty(path.clone(), builtins.clone()).unwrap();

        // Clone a built-in tool into user library
        let clone_out = session
            .execute(ToolLibraryCommand::CloneBuiltinTool {
                source_tool: Box::new(builtin_tool.clone()),
                new_id: Some(ToolId("user_cloned_flat".to_string())),
                new_name: Some("My Custom Flat".to_string()),
                new_tool_number: Some(42),
            })
            .unwrap();
        assert!(matches!(
            clone_out,
            ToolLibraryOutcome::ToolCloned {
                ref new_tool_id,
                persisted_path: Some(_),
                ..
            } if new_tool_id.0 == "user_cloned_flat"
        ));

        // Upsert & Rename & Preset CRUD
        let custom = sample_custom_tool("user_6mm", 12, 6.0);
        session
            .execute(ToolLibraryCommand::UpsertTool {
                tool: Box::new(custom),
            })
            .unwrap();

        let preset = CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "delrin_finish",
            name: "Delrin Finishing",
            material: "Acetal / Delrin",
            diameter_mm: 6.0,
            flutes: 3,
            surface_speed_m_min: 250.0,
            chipload_mm_tooth: 0.05,
            default_stepdown_mm: 3.0,
            default_stepover_mm: 1.5,
            coolant_override: Some(CoolantMode::AirBlast),
        });
        session
            .execute(ToolLibraryCommand::UpsertMaterialPreset {
                tool_id: ToolId("user_6mm".to_string()),
                preset: Box::new(preset),
            })
            .unwrap();
        assert_eq!(
            session
                .library()
                .tool(&ToolId("user_6mm".to_string()))
                .unwrap()
                .presets
                .len(),
            2
        );

        session
            .execute(ToolLibraryCommand::DeleteMaterialPreset {
                tool_id: ToolId("user_6mm".to_string()),
                preset_id: "delrin_finish".to_string(),
            })
            .unwrap();
        assert_eq!(
            session
                .library()
                .tool(&ToolId("user_6mm".to_string()))
                .unwrap()
                .presets
                .len(),
            1
        );

        session
            .execute(ToolLibraryCommand::RenameTool {
                tool_id: ToolId("user_6mm".to_string()),
                new_id: Some(ToolId("user_6mm_renamed".to_string())),
                new_name: Some("Renamed 6mm".to_string()),
            })
            .unwrap();
        assert!(
            session
                .library()
                .tool(&ToolId("user_6mm".to_string()))
                .is_none()
        );
        assert_eq!(
            session
                .library()
                .tool(&ToolId("user_6mm_renamed".to_string()))
                .unwrap()
                .name,
            "Renamed 6mm"
        );

        // Import batch skips built-in tool IDs and imports custom tools
        let imp = session
            .execute(ToolLibraryCommand::ImportTools {
                tools: vec![
                    builtin_tool.clone(),
                    sample_custom_tool("user_8mm", 18, 8.0),
                ],
                overwrite_existing: false,
            })
            .unwrap();
        match imp {
            ToolLibraryOutcome::ToolsImported {
                imported_ids,
                skipped_ids,
                ..
            } => {
                assert_eq!(imported_ids, vec![ToolId("user_8mm".to_string())]);
                assert_eq!(skipped_ids, vec![builtin_tool.id.clone()]);
            }
            other => panic!("unexpected outcome: {other:?}"),
        }

        // Reload from disk and verify deterministic persistence
        let reloaded = ToolLibrarySession::load_or_empty(path.clone(), builtins).unwrap();
        assert_eq!(reloaded.library().tools.len(), 3);
        assert_eq!(reloaded.library().tools[0].tool_number, 12);
        assert_eq!(reloaded.library().tools[1].tool_number, 18);
        assert_eq!(reloaded.library().tools[2].tool_number, 42);

        // Delete one custom tool
        session
            .execute(ToolLibraryCommand::DeleteTool {
                tool_id: ToolId("user_8mm".to_string()),
            })
            .unwrap();
        assert_eq!(session.library().tools.len(), 2);

        // SaveToolLibraryToFile + LoadToolLibraryFromFile round-trip and suffix validation
        let ext_path = tmp.join("shop_portable.tools.toml");
        let saved_out = session
            .execute(ToolLibraryCommand::SaveToolLibraryToFile {
                library: Box::new(ToolLibrary {
                    schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
                    name: "Shop Portable".to_string(),
                    tools: vec![sample_custom_tool("shop_10mm", 25, 10.0)],
                }),
                target_path: ext_path.clone(),
            })
            .unwrap();
        assert!(matches!(
            saved_out,
            ToolLibraryOutcome::ToolLibrarySavedToFile { ref target_path, .. } if target_path == &ext_path
        ));
        assert!(ext_path.is_file());

        let loaded_out = session
            .execute(ToolLibraryCommand::LoadToolLibraryFromFile {
                source_path: ext_path.clone(),
            })
            .unwrap();
        match loaded_out {
            ToolLibraryOutcome::ToolLibraryLoadedFromFile {
                library,
                source_path,
            } => {
                assert_eq!(source_path, ext_path);
                assert_eq!(library.name, "Shop Portable");
                assert_eq!(library.tools.len(), 1);
                assert_eq!(library.tools[0].id.0, "shop_10mm");
            }
            other => panic!("unexpected outcome: {other:?}"),
        }

        // Wrong extension rejected
        let bad_ext = session.execute(ToolLibraryCommand::SaveToolLibraryToFile {
            library: Box::new(ToolLibrary {
                schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
                name: "Bad".to_string(),
                tools: vec![sample_custom_tool("shop_bad_ext", 26, 6.0)],
            }),
            target_path: tmp.join("wrong.toml"),
        });
        assert!(matches!(
            bad_ext,
            Err(ToolLibraryError::ProfileRef(
                ProfileRefError::InvalidProfileFileExtension { .. }
            ))
        ));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
