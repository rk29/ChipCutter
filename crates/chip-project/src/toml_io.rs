use std::path::{Component, Path, PathBuf};

use chip_fixtures::is_builtin_asset_uri;
use chip_sketch::{SketchEntity, SketchFontSource};
use chip_tools::ProfileRefError;
use thiserror::Error;

use crate::document::{ProjectDocument, portable_model_path, resolve_model_path};

/// Errors reading or writing a `.chip.toml` project file.
#[derive(Debug, Error)]
pub enum ProjectIoError {
    #[error("I/O error accessing project '{path}': {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to parse `.chip.toml`: {0}")]
    TomlParse(#[from] toml::de::Error),
    #[error("failed to serialize `.chip.toml`: {0}")]
    TomlSerialize(#[from] toml::ser::Error),
    #[error("unsupported `.chip.toml` schema version {found} (max supported: {supported})")]
    UnsupportedSchema { found: u32, supported: u32 },
    #[error(transparent)]
    ProfileRef(#[from] ProfileRefError),
}

impl ProjectDocument {
    /// Serializes this project to deterministic, Git-diff-friendly TOML text.
    pub fn to_toml_string(&self) -> Result<String, ProjectIoError> {
        let mut normalized = self.clone();
        normalized.sort_tools_deterministically();
        Ok(toml::to_string_pretty(&normalized)?)
    }

    /// Parses a `.chip.toml` manifest from TOML text and auto-migrates `schema_version = 1` / `2` -> `3`.
    pub fn from_toml_str(toml_text: &str) -> Result<Self, ProjectIoError> {
        let raw_val: toml::Value = toml::from_str(toml_text)?;
        if raw_val.get("machine_id").is_some() && raw_val.get("machine_file").is_some() {
            return Err(ProjectIoError::ProfileRef(
                ProfileRefError::AmbiguousMachineReference {
                    preset_id: raw_val
                        .get("machine_id")
                        .and_then(toml::Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    file_path: raw_val
                        .get("machine_file")
                        .and_then(toml::Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                },
            ));
        }

        let mut setup_had_post_key: Vec<bool> = Vec::new();
        if let Some(setups_arr) = raw_val.get("setups").and_then(toml::Value::as_array) {
            for (idx, s_val) in setups_arr.iter().enumerate() {
                let has_id = s_val.get("post_profile").is_some();
                let has_file = s_val.get("post_profile_file").is_some();
                if has_id && has_file {
                    let s_label = s_val
                        .get("id")
                        .and_then(toml::Value::as_str)
                        .map_or_else(|| format!("setup #{idx}"), |id| format!("setup '{id}'"));
                    return Err(ProjectIoError::ProfileRef(
                        ProfileRefError::AmbiguousPostReference {
                            context: s_label,
                            preset_id: s_val
                                .get("post_profile")
                                .and_then(toml::Value::as_str)
                                .unwrap_or_default()
                                .to_string(),
                            file_path: s_val
                                .get("post_profile_file")
                                .and_then(toml::Value::as_str)
                                .unwrap_or_default()
                                .to_string(),
                        },
                    ));
                }
                setup_had_post_key.push(has_id || has_file);
            }
        }

        let mut doc: Self = toml::from_str(toml_text)?;
        if doc.schema_version == 0 || doc.schema_version > Self::CURRENT_SCHEMA_VERSION {
            return Err(ProjectIoError::UnsupportedSchema {
                found: doc.schema_version,
                supported: Self::CURRENT_SCHEMA_VERSION,
            });
        }
        if doc.schema_version < Self::CURRENT_SCHEMA_VERSION {
            doc.schema_version = Self::CURRENT_SCHEMA_VERSION;
        }

        // Validate project-level machine reference, optional portable tools_file, and every setup's
        // post-processor reference.
        let _ = doc.machine_ref()?;
        let _ = doc.validate_tools_file()?;
        let project_has_machine_file = doc.machine_file.is_some();
        for (idx, setup) in doc.setups.iter_mut().enumerate() {
            let had_key = setup_had_post_key.get(idx).copied().unwrap_or(false);
            if !had_key && setup.post_profile.is_empty() && setup.post_profile_file.is_none() {
                // Preserve legacy `"grbl"` default unless the project links an external
                // `machine_file` (in which case omitting setup post inherits the machine's post).
                if !project_has_machine_file {
                    setup.post_profile = "grbl".to_string();
                }
            } else if had_key && setup.post_profile_file.is_none() {
                // Explicitly present `post_profile` must be a valid non-path preset ID.
                let _ = chip_tools::validate_preset_id_not_path(&setup.post_profile, "post")?;
            }
            let _ = setup.explicit_post_profile_ref()?;
        }
        // Normalize legacy Milestone 7 `Circle { center_xy }` fields into parametric
        // `center_x` / `center_y` on load so subsequent saves/re-serializations never lose them.
        for sketch in &mut doc.sketches {
            for entry in &mut sketch.entities {
                if let chip_sketch::SketchEntity::Circle {
                    center_x,
                    center_y,
                    center_xy,
                    ..
                } = &mut entry.entity
                    && let Some(legacy) = center_xy.take()
                {
                    *center_x = chip_math::ParamLength::from_mm(legacy.x);
                    *center_y = chip_math::ParamLength::from_mm(legacy.y);
                }
            }
        }
        Ok(doc)
    }

    pub fn load_from_path(path: &Path) -> Result<Self, ProjectIoError> {
        let content = std::fs::read_to_string(path).map_err(|source| ProjectIoError::Io {
            path: path.display().to_string(),
            source,
        })?;
        Self::from_toml_str(&content)
    }

    pub fn save_to_path(&self, path: &Path) -> Result<(), ProjectIoError> {
        let text = self.to_toml_string()?;
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|source| ProjectIoError::Io {
                path: parent.display().to_string(),
                source,
            })?;
        }
        std::fs::write(path, text).map_err(|source| ProjectIoError::Io {
            path: path.display().to_string(),
            source,
        })
    }
}

fn lexically_normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(comp);
                }
            }
            other => out.push(other),
        }
    }
    out
}

/// Resolves `path` to an absolute canonical path when possible, falling back to canonicalizing
/// the deepest existing ancestor and lexically normalizing any remaining relative segments.
fn canonicalize_or_normalize(path: &Path) -> PathBuf {
    if let Ok(canon) = std::fs::canonicalize(path) {
        return canon;
    }
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else if let Ok(cwd) = std::env::current_dir() {
        cwd.join(path)
    } else {
        path.to_path_buf()
    };
    let normalized = lexically_normalize_path(&abs);
    let mut suffix: Vec<std::ffi::OsString> = Vec::new();
    let mut cur = normalized.as_path();
    while !cur.exists() {
        let Some(name) = cur.file_name() else {
            return normalized;
        };
        suffix.push(name.to_os_string());
        let Some(parent) = cur.parent() else {
            return normalized;
        };
        cur = parent;
    }
    let mut base = std::fs::canonicalize(cur).unwrap_or_else(|_| cur.to_path_buf());
    for seg in suffix.into_iter().rev() {
        base.push(seg);
    }
    lexically_normalize_path(&base)
}

fn non_empty_dir(dir: Option<&Path>) -> Option<PathBuf> {
    dir.map(|d| {
        if d.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            d.to_path_buf()
        }
    })
}

fn re_relativize_stored_path(
    stored: &str,
    old_dir_norm: Option<&Path>,
    new_dir_norm: &Path,
    dest_project_file: &Path,
) -> Option<String> {
    if stored.trim().is_empty() || is_builtin_asset_uri(stored) {
        return None;
    }
    let cur = Path::new(stored);
    if cur.is_absolute() {
        let abs_norm = canonicalize_or_normalize(cur);
        return Some(portable_model_path(Some(dest_project_file), &abs_norm));
    }
    let old_dir = old_dir_norm?;
    if old_dir == new_dir_norm {
        return None;
    }
    let resolved = resolve_model_path(Some(old_dir), stored);
    let abs_source = canonicalize_or_normalize(&resolved);
    Some(portable_model_path(Some(dest_project_file), &abs_source))
}

/// Canonical Save / Save As path normalizer across GUI, CLI, and MCP: rewrites absolute and
/// cross-directory relative paths for `doc.models[*].path`, `doc.sketches[*].source_asset.path`,
/// and `SketchFontSource::CustomFile { path, .. }` relative to `new_project_dir`, while leaving
/// `builtin://` URIs untouched.
pub(crate) fn normalize_project_paths_for_save(
    doc: &mut ProjectDocument,
    old_project_dir: Option<&Path>,
    new_project_dir: Option<&Path>,
) {
    let Some(new_dir) = non_empty_dir(new_project_dir) else {
        return;
    };
    let new_dir_norm = canonicalize_or_normalize(&new_dir);
    let old_dir_norm = non_empty_dir(old_project_dir).map(|d| canonicalize_or_normalize(&d));
    let dest_project_file = new_dir_norm.join("project.chip.toml");

    if let Some(ref mut mfile) = doc.machine_file
        && let Some(updated) = re_relativize_stored_path(
            mfile,
            old_dir_norm.as_deref(),
            &new_dir_norm,
            &dest_project_file,
        )
    {
        *mfile = updated;
    }
    if let Some(ref mut tfile) = doc.tools_file
        && let Some(updated) = re_relativize_stored_path(
            tfile,
            old_dir_norm.as_deref(),
            &new_dir_norm,
            &dest_project_file,
        )
    {
        *tfile = updated;
    }
    for setup in &mut doc.setups {
        if let Some(ref mut pfile) = setup.post_profile_file
            && let Some(updated) = re_relativize_stored_path(
                pfile,
                old_dir_norm.as_deref(),
                &new_dir_norm,
                &dest_project_file,
            )
        {
            *pfile = updated;
        }
    }

    for entry in &mut doc.models {
        if let Some(updated) = re_relativize_stored_path(
            &entry.path,
            old_dir_norm.as_deref(),
            &new_dir_norm,
            &dest_project_file,
        ) {
            entry.path = updated;
        }
    }
    for sk in &mut doc.sketches {
        if let Some(asset) = &mut sk.source_asset
            && let Some(updated) = re_relativize_stored_path(
                &asset.path,
                old_dir_norm.as_deref(),
                &new_dir_norm,
                &dest_project_file,
            )
        {
            asset.path = updated;
        }
        for ent in &mut sk.entities {
            if let SketchEntity::Text(txt) = &mut ent.entity
                && let SketchFontSource::CustomFile { path, .. } = &mut txt.font
                && let Some(updated) = re_relativize_stored_path(
                    path,
                    old_dir_norm.as_deref(),
                    &new_dir_norm,
                    &dest_project_file,
                )
            {
                *path = updated;
            }
        }
    }
}
