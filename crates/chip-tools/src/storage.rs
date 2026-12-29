use std::collections::BTreeSet;
use std::path::Path;
#[cfg(feature = "user-config")]
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static ATOMIC_WRITE_SEQ: AtomicU64 = AtomicU64::new(0);

/// Writes `content` atomically to `path` via a unique sibling temporary file + rename.
pub(crate) fn write_file_atomic(path: &Path, content: &str) -> Result<(), ToolStorageError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|source| ToolStorageError::Io {
            path: parent.display().to_string(),
            source,
        })?;
    }
    let seq = ATOMIC_WRITE_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("library.toml");
    let tmp_name = format!(".{file_name}.tmp.{}.{seq}", std::process::id());
    let tmp_path = path.with_file_name(tmp_name);
    std::fs::write(&tmp_path, content).map_err(|source| ToolStorageError::Io {
        path: tmp_path.display().to_string(),
        source,
    })?;
    if let Err(rename_err) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(ToolStorageError::Io {
            path: path.display().to_string(),
            source: rename_err,
        });
    }
    Ok(())
}

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[cfg(feature = "user-config")]
use crate::preset_store::chipcutter_config_dir;
use crate::{
    builtin::default_starter_tool_library,
    model::{Tool, ToolId, ToolValidationError},
};

/// Errors reading, validating, or saving a `.tools.toml` library.
#[derive(Debug, Error)]
pub enum ToolStorageError {
    #[error("I/O error accessing tool library '{path}': {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to parse `.tools.toml`: {0}")]
    TomlParse(#[from] toml::de::Error),
    #[error("failed to serialize `.tools.toml`: {0}")]
    TomlSerialize(#[from] toml::ser::Error),
    #[error("unsupported tool library schema version {found} (max supported: {supported})")]
    UnsupportedSchema { found: u32, supported: u32 },
    #[error(transparent)]
    Validation(#[from] ToolValidationError),
}

/// Serializable `.tools.toml` collection of [`Tool`]s.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolLibrary {
    pub schema_version: u32,
    pub name: String,
    #[serde(default)]
    pub tools: Vec<Tool>,
}

impl Default for ToolLibrary {
    fn default() -> Self {
        default_starter_tool_library()
    }
}

impl ToolLibrary {
    pub const CURRENT_SCHEMA_VERSION: u32 = 1;

    pub fn tool(&self, id: &ToolId) -> Option<&Tool> {
        self.tools.iter().find(|t| &t.id == id)
    }

    pub fn tool_mut(&mut self, id: &ToolId) -> Option<&mut Tool> {
        self.tools.iter_mut().find(|t| &t.id == id)
    }

    /// Sorts tools deterministically by `(tool_number, id)` for clean `git diff` output.
    pub fn sort_deterministically(&mut self) {
        self.tools.sort_by(|a, b| {
            a.tool_number
                .cmp(&b.tool_number)
                .then_with(|| a.id.cmp(&b.id))
        });
    }

    pub fn validate_all(&self) -> Result<(), ToolStorageError> {
        if self.schema_version > Self::CURRENT_SCHEMA_VERSION {
            return Err(ToolStorageError::UnsupportedSchema {
                found: self.schema_version,
                supported: Self::CURRENT_SCHEMA_VERSION,
            });
        }
        for tool in &self.tools {
            tool.validate()?;
        }
        Ok(())
    }

    pub fn to_toml_string(&self) -> Result<String, ToolStorageError> {
        let mut sorted = self.clone();
        sorted.sort_deterministically();
        Ok(toml::to_string_pretty(&sorted)?)
    }

    pub fn from_toml_str(text: &str) -> Result<Self, ToolStorageError> {
        let lib: Self = toml::from_str(text)?;
        lib.validate_all()?;
        Ok(lib)
    }

    pub fn load_from_path(path: &Path) -> Result<Self, ToolStorageError> {
        let content = std::fs::read_to_string(path).map_err(|source| ToolStorageError::Io {
            path: path.display().to_string(),
            source,
        })?;
        Self::from_toml_str(&content)
    }

    pub fn save_to_path(&self, path: &Path) -> Result<(), ToolStorageError> {
        self.validate_all()?;
        let text = self.to_toml_string()?;
        write_file_atomic(path, &text)
    }
}

/// Loads the user's global `.tools.toml` from `path`, returning an empty user library when the
/// file does not exist yet.
pub fn load_user_global_tool_library_from(path: &Path) -> Result<ToolLibrary, ToolStorageError> {
    if !path.exists() {
        return Ok(ToolLibrary {
            schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
            name: "User Global Tools".to_string(),
            tools: Vec::new(),
        });
    }
    ToolLibrary::load_from_path(path)
}

/// Persists only user-owned tools (excluding any tool IDs in `builtin_ids`) to `path` so
/// compiled-in built-in tools stay read-only and upgrade-safe (`AGENTS.md` §2.8).
pub fn save_user_global_tool_library_to(
    lib: &ToolLibrary,
    path: &Path,
    builtin_ids: &BTreeSet<ToolId>,
) -> Result<(), ToolStorageError> {
    let user_only = ToolLibrary {
        schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
        name: if lib.name.trim().is_empty() {
            "User Global Tools".to_string()
        } else {
            lib.name.clone()
        },
        tools: lib
            .tools
            .iter()
            .filter(|t| !builtin_ids.contains(&t.id))
            .cloned()
            .collect(),
    };
    user_only.save_to_path(path)
}

/// Returns the default OS user configuration path for the global ChipCutter tool library
/// (e.g., `~/.config/chipcutter/default.tools.toml` on Linux).
#[cfg(feature = "user-config")]
pub fn default_global_tool_library_path() -> Option<PathBuf> {
    chipcutter_config_dir().map(|base| base.join("default.tools.toml"))
}

/// Loads the user's persisted global `.tools.toml` if present on disk, returning `None` when no
/// user library file exists yet or if it cannot be parsed.
#[cfg(feature = "user-config")]
pub fn load_user_global_tool_library() -> Option<ToolLibrary> {
    let path = default_global_tool_library_path()?;
    if !path.exists() {
        return None;
    }
    ToolLibrary::load_from_path(&path).ok()
}

/// Persists only user-owned tools (excluding any tool IDs in `builtin_ids`) to the default OS
/// user global tool library path (`default.tools.toml`).
#[cfg(feature = "user-config")]
pub fn save_user_global_tool_library(
    lib: &ToolLibrary,
    builtin_ids: &BTreeSet<ToolId>,
) -> Result<PathBuf, ToolStorageError> {
    let path = default_global_tool_library_path().ok_or_else(|| ToolStorageError::Io {
        path: "default.tools.toml".to_string(),
        source: std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "could not determine OS user configuration directory for global tool library",
        ),
    })?;
    save_user_global_tool_library_to(lib, &path, builtin_ids)?;
    Ok(path)
}

/// Loads the user's global `.tools.toml` if present, otherwise initializes and returns the
/// built-in starter library.
#[cfg(feature = "user-config")]
pub fn load_or_default_global_library() -> ToolLibrary {
    if let Some(lib) = load_user_global_tool_library() {
        return lib;
    }
    default_starter_tool_library()
}
