//! Scoped temporary workspace pool and multi-model CAD loading helpers shared across BDD drivers.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use chip_cad::CadDocument;
use chip_project::{ProjectDocument, TempExtractGuard, create_private_temp_extract_dir};

use crate::registry::StepError;

/// Scoped temporary workspace pool shared by filesystem-backed BDD drivers ([`super::CliDriver`],
/// [`super::GuiDriver`], [`super::McpDriver`]). Every directory allocated through
/// [`Self::alloc_dir`] is tracked by a [`TempExtractGuard`] and automatically cleaned up when the
/// owning driver is dropped.
#[derive(Debug, Default)]
pub(crate) struct TempWorkspacePool {
    guards: Vec<TempExtractGuard>,
}

impl TempWorkspacePool {
    /// Allocates a fresh private temporary directory with `prefix` and registers it for cleanup.
    pub(crate) fn alloc_dir(&mut self, prefix: &str) -> Result<PathBuf, StepError> {
        let dir = create_private_temp_extract_dir(prefix).map_err(|e| {
            StepError::Execution(format!("create private temp dir '{prefix}': {e}"))
        })?;
        self.guards.push(TempExtractGuard::new(dir.clone()));
        Ok(dir)
    }

    /// Writes `bytes` to `dir.join(rel)`, creating parent directories as needed, and returns the
    /// resulting file path.
    pub(crate) fn write_file(dir: &Path, rel: &str, bytes: &[u8]) -> Result<PathBuf, StepError> {
        let path = dir.join(rel);
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|e| {
                StepError::Execution(format!("create dir '{}': {e}", parent.display()))
            })?;
        }
        fs::write(&path, bytes)
            .map_err(|e| StepError::Execution(format!("write file '{}': {e}", path.display())))?;
        Ok(path)
    }

    /// Number of tracked temporary workspaces currently owned by this pool.
    #[must_use]
    pub(crate) fn len(&self) -> usize {
        self.guards.len()
    }
}

/// Returns `true` when `project` has multiple `ModelRole::Part` models or any Setup with explicit
/// `part_placements`, requiring multi-part composition (`compose_setup_cad_document`).
#[must_use]
pub(crate) fn project_uses_multimodel_composition(project: &ProjectDocument) -> bool {
    project.models.iter().filter(|m| m.role.is_part()).count() > 1
        || project.setups.iter().any(|s| !s.part_placements.is_empty())
}

/// Parses every `ModelRole::Part` model in `project` whose `path` is present in `files` into a
/// `model_id -> CadDocument` map (applying each `ModelEntry`'s `unit_override` and `transform`).
pub(crate) fn load_part_cads_from_files(
    project: &ProjectDocument,
    files: &BTreeMap<String, Vec<u8>>,
) -> Result<BTreeMap<String, CadDocument>, StepError> {
    let mut out = BTreeMap::new();
    for entry in &project.models {
        if !entry.role.is_part() {
            continue;
        }
        let bytes = files
            .get(&entry.path)
            .or_else(|| {
                let fname = Path::new(&entry.path).file_name()?.to_str()?;
                files.get(fname)
            })
            .ok_or_else(|| {
                StepError::MissingState(format!(
                    "model file '{}' for part '{}' not found in BddWorld.model_files",
                    entry.path, entry.id
                ))
            })?;
        let mut doc = chip_cad::load_model_bytes_cad_doc(&entry.path, bytes, entry.unit_override)
            .map_err(|e| {
            StepError::Execution(format!("load part '{}' ('{}'): {e}", entry.id, entry.path))
        })?;
        if !entry.transform.is_identity() {
            doc = doc.transformed(&entry.transform);
        }
        out.insert(entry.id.clone(), doc);
    }
    Ok(out)
}

/// Parses every `ModelRole::Fixture` model in `project` whose `path` is present in `files` into a
/// `model_id -> CadDocument` map (applying each `ModelEntry`'s `unit_override` and `transform`).
pub(crate) fn load_fixture_cads_from_files(
    project: &ProjectDocument,
    files: &BTreeMap<String, Vec<u8>>,
) -> Result<BTreeMap<String, CadDocument>, StepError> {
    let mut out = BTreeMap::new();
    for entry in project.fixture_models() {
        let Some(bytes) = files.get(&entry.path).or_else(|| {
            let fname = Path::new(&entry.path).file_name()?.to_str()?;
            files.get(fname)
        }) else {
            continue;
        };
        let mut doc = chip_cad::load_model_bytes_cad_doc(&entry.path, bytes, entry.unit_override)
            .map_err(|e| {
            StepError::Execution(format!(
                "load fixture '{}' ('{}'): {e}",
                entry.id, entry.path
            ))
        })?;
        if !entry.transform.is_identity() {
            doc = doc.transformed(&entry.transform);
        }
        out.insert(entry.id.clone(), doc);
    }
    Ok(out)
}
