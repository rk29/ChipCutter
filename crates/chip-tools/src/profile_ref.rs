//! Strongly typed, zero-ambiguity machine and post-processor profile references (`chip-tools`).
//!
//! Enforces strict separation between internal preset identifiers (`PresetId`) and explicit
//! external profile file paths (`File`) across TOML persistence, CLI flags, MCP tool schemas,
//! and desktop GUI controls — never heuristically probing the filesystem to guess whether a
//! string is an ID or a path.

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Canonical filename suffix required for external machine definition files.
pub const MACHINE_FILE_SUFFIX: &str = ".machine.toml";

/// Canonical filename suffix required for external post-processor profile files.
pub const POST_FILE_SUFFIX: &str = ".post.toml";

/// Canonical filename suffix required for external portable tool library files.
pub const TOOLS_FILE_SUFFIX: &str = ".tools.toml";

/// Structured validation errors raised when parsing, constructing, or resolving [`MachineRef`]
/// and [`PostProfileRef`] values.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProfileRefError {
    #[error(
        "ambiguous machine reference: both machine_id ('{preset_id}') and machine_file ('{file_path}') were specified; specify exactly one"
    )]
    AmbiguousMachineReference {
        preset_id: String,
        file_path: String,
    },
    #[error(
        "ambiguous post-processor reference in {context}: both preset identifier ('{preset_id}') and external file ('{file_path}') were specified; specify exactly one"
    )]
    AmbiguousPostReference {
        context: String,
        preset_id: String,
        file_path: String,
    },
    #[error("invalid {kind} preset identifier '{value}': {reason}")]
    InvalidPresetId {
        kind: &'static str,
        value: String,
        reason: String,
    },
    #[error(
        "path-like value '{value}' is not allowed in {kind} preset identifier; use the explicit external file reference field/flag instead"
    )]
    PathInPresetId { kind: &'static str, value: String },
    #[error("invalid {kind} profile file '{path}': must end with '{expected_suffix}'")]
    InvalidProfileFileExtension {
        kind: &'static str,
        path: String,
        expected_suffix: &'static str,
    },
    #[error("unsafe {kind} profile file path '{path}': {reason}")]
    UnsafeProfilePath {
        kind: &'static str,
        path: String,
        reason: String,
    },
}

/// Strongly typed CNC machine reference distinguishing an internal library/built-in preset ID
/// from an explicit external `.machine.toml` file path.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum MachineRef {
    /// Internal built-in or OS user-library identifier (e.g. `"carvera"`).
    PresetId(String),
    /// Explicit `.machine.toml` file path resolved relative to the owning `.chip.toml`.
    File(String),
}

impl MachineRef {
    /// Validates and constructs a [`Self::PresetId`] reference.
    pub fn preset_id(id: impl AsRef<str>) -> Result<Self, ProfileRefError> {
        validate_preset_id_not_path(id.as_ref(), "machine").map(Self::PresetId)
    }

    /// Validates and constructs a [`Self::File`] reference (strict relative path, no `..` escape).
    pub fn file(path: impl AsRef<str>) -> Result<Self, ProfileRefError> {
        validate_relative_profile_file_path(path.as_ref(), MACHINE_FILE_SUFFIX, "machine")
            .map(Self::File)
    }

    /// Validates and constructs a [`Self::File`] reference for an explicit operator CLI/MCP file
    /// argument (permits absolute filesystem paths while still requiring `.machine.toml` suffix
    /// and rejecting control characters / NUL).
    pub fn explicit_file_arg(path: impl AsRef<str>) -> Result<Self, ProfileRefError> {
        validate_explicit_profile_file_arg(path.as_ref(), MACHINE_FILE_SUFFIX, "machine")
            .map(Self::File)
    }

    /// Parses mutually exclusive `(machine_id, machine_file)` raw fields.
    ///
    /// Returns `Err(ProfileRefError::AmbiguousMachineReference)` whenever both are present.
    pub fn from_raw_fields(
        machine_id: Option<&str>,
        machine_file: Option<&str>,
    ) -> Result<Option<Self>, ProfileRefError> {
        match (machine_id, machine_file) {
            (Some(id), Some(file)) => Err(ProfileRefError::AmbiguousMachineReference {
                preset_id: id.to_string(),
                file_path: file.to_string(),
            }),
            (Some(id), None) => Self::preset_id(id).map(Some),
            (None, Some(file)) => Self::file(file).map(Some),
            (None, None) => Ok(None),
        }
    }

    /// Validates this reference against strict stored-reference rules.
    pub fn validate(&self) -> Result<(), ProfileRefError> {
        match self {
            Self::PresetId(id) => validate_preset_id_not_path(id, "machine").map(|_| ()),
            Self::File(path) => {
                validate_relative_profile_file_path(path, MACHINE_FILE_SUFFIX, "machine")
                    .map(|_| ())
            }
        }
    }

    /// Returns a human-readable display string for logs and diagnostics.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::PresetId(id) | Self::File(id) => id.as_str(),
        }
    }
}

/// Strongly typed post-processor profile reference distinguishing an internal library/built-in
/// preset ID from an explicit external `.post.toml` file path.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum PostProfileRef {
    /// Internal built-in or OS user-library identifier (e.g. `"grbl"`, `"carvera"`).
    PresetId(String),
    /// Explicit `.post.toml` file path resolved relative to the owning `.machine.toml` or `.chip.toml`.
    File(String),
}

impl PostProfileRef {
    /// Validates and constructs a [`Self::PresetId`] reference.
    pub fn preset_id(id: impl AsRef<str>) -> Result<Self, ProfileRefError> {
        validate_preset_id_not_path(id.as_ref(), "post").map(Self::PresetId)
    }

    /// Validates and constructs a [`Self::File`] reference for a project/setup root (strict
    /// relative path with zero `..` parent traversal).
    pub fn file(path: impl AsRef<str>) -> Result<Self, ProfileRefError> {
        validate_relative_profile_file_path(path.as_ref(), POST_FILE_SUFFIX, "post").map(Self::File)
    }

    /// Validates and constructs a [`Self::File`] reference stored inside a `.machine.toml` file
    /// (permits a bounded single-directory relative hop such as `../posts/shop.post.toml`,
    /// checked against the archive/project containment root at resolution time).
    pub fn file_from_machine(path: impl AsRef<str>) -> Result<Self, ProfileRefError> {
        validate_machine_relative_post_file_path(path.as_ref()).map(Self::File)
    }

    /// Validates and constructs a [`Self::File`] reference for an explicit operator CLI/MCP file
    /// argument (permits absolute filesystem paths while still requiring `.post.toml` suffix and
    /// rejecting control characters / NUL).
    pub fn explicit_file_arg(path: impl AsRef<str>) -> Result<Self, ProfileRefError> {
        validate_explicit_profile_file_arg(path.as_ref(), POST_FILE_SUFFIX, "post").map(Self::File)
    }

    /// Parses mutually exclusive `(preset_id, file_path)` raw fields.
    ///
    /// Returns `Err(ProfileRefError::AmbiguousPostReference)` whenever both are present.
    pub fn from_raw_fields(
        context: &str,
        preset_id: Option<&str>,
        file_path: Option<&str>,
        allow_machine_parent_hop: bool,
    ) -> Result<Option<Self>, ProfileRefError> {
        match (preset_id, file_path) {
            (Some(id), Some(file)) => Err(ProfileRefError::AmbiguousPostReference {
                context: context.to_string(),
                preset_id: id.to_string(),
                file_path: file.to_string(),
            }),
            (Some(id), None) => Self::preset_id(id).map(Some),
            (None, Some(file)) => {
                if allow_machine_parent_hop {
                    Self::file_from_machine(file).map(Some)
                } else {
                    Self::file(file).map(Some)
                }
            }
            (None, None) => Ok(None),
        }
    }

    /// Validates this reference against strict project-root rules (no `..` traversal).
    pub fn validate(&self) -> Result<(), ProfileRefError> {
        match self {
            Self::PresetId(id) => validate_preset_id_not_path(id, "post").map(|_| ()),
            Self::File(path) => {
                validate_relative_profile_file_path(path, POST_FILE_SUFFIX, "post").map(|_| ())
            }
        }
    }

    /// Validates this reference using machine-file rules (permits `../posts/<name>.post.toml`).
    pub fn validate_for_machine(&self) -> Result<(), ProfileRefError> {
        match self {
            Self::PresetId(id) => validate_preset_id_not_path(id, "post").map(|_| ()),
            Self::File(path) => validate_machine_relative_post_file_path(path).map(|_| ()),
        }
    }

    /// Returns a human-readable display string for logs and diagnostics.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::PresetId(id) | Self::File(id) => id.as_str(),
        }
    }
}

/// Validates that `id` is a non-empty preset identifier and does NOT look like a file path
/// (rejecting `/`, `\`, `..`, `.post.toml`, `.machine.toml`, and ASCII control characters).
pub fn validate_preset_id_not_path(
    id: &str,
    kind: &'static str,
) -> Result<String, ProfileRefError> {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return Err(ProfileRefError::InvalidPresetId {
            kind,
            value: id.to_string(),
            reason: "preset identifier cannot be empty".to_string(),
        });
    }
    if trimmed.chars().any(char::is_control) {
        return Err(ProfileRefError::InvalidPresetId {
            kind,
            value: id.to_string(),
            reason: "preset identifier cannot contain ASCII control characters".to_string(),
        });
    }
    let lower = trimmed.to_ascii_lowercase();
    if trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || lower.ends_with(POST_FILE_SUFFIX)
        || lower.ends_with(MACHINE_FILE_SUFFIX)
    {
        return Err(ProfileRefError::PathInPresetId {
            kind,
            value: trimmed.to_string(),
        });
    }
    Ok(trimmed.to_string())
}

fn check_common_profile_file_syntax(
    raw: &str,
    required_suffix: &'static str,
    kind: &'static str,
) -> Result<String, ProfileRefError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ProfileRefError::UnsafeProfilePath {
            kind,
            path: raw.to_string(),
            reason: "profile file path cannot be empty".to_string(),
        });
    }
    if trimmed.chars().any(char::is_control) {
        return Err(ProfileRefError::UnsafeProfilePath {
            kind,
            path: raw.to_string(),
            reason: "profile file path contains control or NUL characters".to_string(),
        });
    }
    let lower = trimmed.to_ascii_lowercase();
    if !lower.ends_with(required_suffix) || lower.len() <= required_suffix.len() {
        return Err(ProfileRefError::InvalidProfileFileExtension {
            kind,
            path: trimmed.to_string(),
            expected_suffix: required_suffix,
        });
    }
    Ok(trimmed.to_string())
}

fn has_windows_drive_prefix(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// Validates a strict relative profile file path stored in `.chip.toml` (requires `required_suffix`,
/// rejects absolute paths, Windows drive prefixes, backslashes, NUL/control bytes, and any `..`
/// parent directory traversal).
pub fn validate_relative_profile_file_path(
    path: &str,
    required_suffix: &'static str,
    kind: &'static str,
) -> Result<String, ProfileRefError> {
    let trimmed = check_common_profile_file_syntax(path, required_suffix, kind)?;
    if trimmed.contains('\\') || has_windows_drive_prefix(&trimmed) || trimmed.starts_with('/') {
        return Err(ProfileRefError::UnsafeProfilePath {
            kind,
            path: trimmed,
            reason: "profile file reference must be a relative POSIX path without drive prefix or leading slash".to_string(),
        });
    }
    let p = Path::new(&trimmed);
    if p.is_absolute() {
        return Err(ProfileRefError::UnsafeProfilePath {
            kind,
            path: trimmed,
            reason: "absolute paths are not permitted in portable profile references".to_string(),
        });
    }
    let mut normal_count = 0usize;
    for comp in p.components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(_) => normal_count += 1,
            Component::ParentDir => {
                return Err(ProfileRefError::UnsafeProfilePath {
                    kind,
                    path: trimmed,
                    reason: "parent directory traversal ('..') is not permitted in profile file reference".to_string(),
                });
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(ProfileRefError::UnsafeProfilePath {
                    kind,
                    path: trimmed,
                    reason: "root or drive prefix is not permitted in profile file reference"
                        .to_string(),
                });
            }
        }
    }
    if normal_count == 0 {
        return Err(ProfileRefError::UnsafeProfilePath {
            kind,
            path: trimmed,
            reason: "profile file path has no filename component".to_string(),
        });
    }
    Ok(trimmed)
}

/// Validates a `.post.toml` path stored inside a `.machine.toml` definition (for example
/// `"posts/shop.post.toml"` or `"../posts/shop.post.toml"` from `machines/shop.machine.toml`).
///
/// Rejects absolute paths, drive prefixes, backslashes, control characters, wrong extensions,
/// and parent-directory hops deeper than one level (`..` depth `< -1`). When resolving against a
/// project or `.chipz` archive root, callers MUST additionally enforce containment via
/// [`resolve_contained_profile_path`].
pub fn validate_machine_relative_post_file_path(path: &str) -> Result<String, ProfileRefError> {
    let trimmed = check_common_profile_file_syntax(path, POST_FILE_SUFFIX, "post")?;
    if trimmed.contains('\\') || has_windows_drive_prefix(&trimmed) || trimmed.starts_with('/') {
        return Err(ProfileRefError::UnsafeProfilePath {
            kind: "post",
            path: trimmed,
            reason: "machine post file reference must be a relative POSIX path".to_string(),
        });
    }
    let p = Path::new(&trimmed);
    if p.is_absolute() {
        return Err(ProfileRefError::UnsafeProfilePath {
            kind: "post",
            path: trimmed,
            reason: "absolute paths are not permitted in machine post file references".to_string(),
        });
    }
    let mut depth: i32 = 0;
    let mut normal_count = 0usize;
    for comp in p.components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(_) => {
                depth += 1;
                normal_count += 1;
            }
            Component::ParentDir => {
                depth -= 1;
                if depth < -1 {
                    return Err(ProfileRefError::UnsafeProfilePath {
                        kind: "post",
                        path: trimmed,
                        reason:
                            "parent directory traversal ('..') escapes permitted shop/archive root"
                                .to_string(),
                    });
                }
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(ProfileRefError::UnsafeProfilePath {
                    kind: "post",
                    path: trimmed,
                    reason: "root or drive prefix is not permitted in machine post file references"
                        .to_string(),
                });
            }
        }
    }
    if normal_count == 0 {
        return Err(ProfileRefError::UnsafeProfilePath {
            kind: "post",
            path: trimmed,
            reason: "profile file path has no filename component".to_string(),
        });
    }
    Ok(trimmed)
}

/// Validates an explicit CLI or MCP operator file argument (permits absolute paths on disk while
/// requiring `required_suffix` and rejecting empty strings and ASCII control characters).
pub fn validate_explicit_profile_file_arg(
    path: &str,
    required_suffix: &'static str,
    kind: &'static str,
) -> Result<String, ProfileRefError> {
    check_common_profile_file_syntax(path, required_suffix, kind)
}

/// Validates a strict relative `.tools.toml` file reference stored in `.chip.toml`
/// (rejecting absolute paths, backslashes, control characters, wrong extensions, and `..`).
pub fn validate_relative_tools_file_path(path: &str) -> Result<String, ProfileRefError> {
    validate_relative_profile_file_path(path, TOOLS_FILE_SUFFIX, "tools")
}

/// Validates an explicit `.tools.toml` file path argument (permits absolute paths on disk while
/// enforcing `.tools.toml` suffix and rejecting empty/control characters).
pub fn validate_explicit_tools_file_arg(path: &str) -> Result<String, ProfileRefError> {
    validate_explicit_profile_file_arg(path, TOOLS_FILE_SUFFIX, "tools")
}

/// Lexically normalizes a path without hitting the filesystem (collapsing `.` and `..`).
#[must_use]
pub fn lexically_normalize_profile_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                let popped = matches!(out.components().next_back(), Some(Component::Normal(_)));
                if popped {
                    out.pop();
                } else {
                    out.push(comp);
                }
            }
            other => out.push(other),
        }
    }
    out
}

/// Resolves a relative profile file path `rel_path` against `base_dir`, enforcing suffix validity
/// and strict containment within `containment_root` (when provided) both lexically and after
/// canonicalizing existing paths (blocking symlink and `..` escapes).
pub fn resolve_contained_profile_path(
    base_dir: &Path,
    rel_path: &str,
    containment_root: Option<&Path>,
    required_suffix: &'static str,
    kind: &'static str,
    allow_parent_within_root: bool,
) -> Result<PathBuf, ProfileRefError> {
    let validated = if allow_parent_within_root && required_suffix == POST_FILE_SUFFIX {
        validate_machine_relative_post_file_path(rel_path)?
    } else {
        validate_relative_profile_file_path(rel_path, required_suffix, kind)?
    };

    let base_norm = lexically_normalize_profile_path(base_dir);
    let candidate = lexically_normalize_profile_path(&base_norm.join(&validated));

    if let Some(root) = containment_root {
        let root_norm = lexically_normalize_profile_path(root);
        if !candidate.starts_with(&root_norm) {
            return Err(ProfileRefError::UnsafeProfilePath {
                kind,
                path: validated,
                reason: format!(
                    "resolved path escapes containment root '{}'",
                    root.display()
                ),
            });
        }
        if candidate.exists()
            && let (Ok(canon_root), Ok(canon_cand)) = (
                std::fs::canonicalize(root),
                std::fs::canonicalize(&candidate),
            )
            && !canon_cand.starts_with(&canon_root)
        {
            return Err(ProfileRefError::UnsafeProfilePath {
                kind,
                path: validated,
                reason: format!(
                    "canonical path escapes containment root '{}'",
                    root.display()
                ),
            });
        }
    }

    Ok(candidate)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn preset_id_rejects_paths_and_extensions() {
        assert_eq!(
            MachineRef::preset_id("carvera").unwrap(),
            MachineRef::PresetId("carvera".to_string())
        );
        assert_eq!(
            PostProfileRef::preset_id("grblhal_atc").unwrap(),
            PostProfileRef::PresetId("grblhal_atc".to_string())
        );
        for bad in [
            "machines/shop.machine.toml",
            "posts/shop.post.toml",
            "shop.post.toml",
            "shop.machine.toml",
            "../grbl",
            "dir\\grbl",
            "dir/grbl",
        ] {
            assert!(
                matches!(
                    validate_preset_id_not_path(bad, "post"),
                    Err(ProfileRefError::PathInPresetId { .. })
                ),
                "expected PathInPresetId for '{bad}'"
            );
        }
        assert!(matches!(
            validate_preset_id_not_path("   ", "machine"),
            Err(ProfileRefError::InvalidPresetId { .. })
        ));
    }

    #[test]
    fn file_ref_enforces_extensions_and_rejects_traversal() {
        assert_eq!(
            MachineRef::file("machines/shop.machine.toml").unwrap(),
            MachineRef::File("machines/shop.machine.toml".to_string())
        );
        assert_eq!(
            PostProfileRef::file("posts/shop.post.toml").unwrap(),
            PostProfileRef::File("posts/shop.post.toml".to_string())
        );
        assert!(matches!(
            PostProfileRef::file("posts/shop.machine.toml"),
            Err(ProfileRefError::InvalidProfileFileExtension { .. })
        ));
        assert!(matches!(
            MachineRef::file("machines/shop.post.toml"),
            Err(ProfileRefError::InvalidProfileFileExtension { .. })
        ));
        assert!(matches!(
            PostProfileRef::file("../escape.post.toml"),
            Err(ProfileRefError::UnsafeProfilePath { .. })
        ));
        assert!(matches!(
            MachineRef::file("/etc/evil.machine.toml"),
            Err(ProfileRefError::UnsafeProfilePath { .. })
        ));
        assert!(matches!(
            PostProfileRef::file("posts/bad\0.post.toml"),
            Err(ProfileRefError::UnsafeProfilePath { .. })
        ));
    }

    #[test]
    fn mutual_exclusion_rejects_dual_preset_and_file() {
        assert!(matches!(
            MachineRef::from_raw_fields(Some("carvera"), Some("machines/shop.machine.toml")),
            Err(ProfileRefError::AmbiguousMachineReference { .. })
        ));
        assert!(matches!(
            PostProfileRef::from_raw_fields(
                "setup",
                Some("grbl"),
                Some("posts/shop.post.toml"),
                false,
            ),
            Err(ProfileRefError::AmbiguousPostReference { .. })
        ));
    }

    #[test]
    fn contained_resolution_allows_sibling_posts_from_machines_and_blocks_escape() {
        let root = Path::new("/shop/job");
        let machines_dir = root.join("machines");
        let ok = resolve_contained_profile_path(
            &machines_dir,
            "../posts/shop.post.toml",
            Some(root),
            POST_FILE_SUFFIX,
            "post",
            true,
        )
        .unwrap();
        assert_eq!(ok, Path::new("/shop/job/posts/shop.post.toml"));

        let escape = resolve_contained_profile_path(
            &machines_dir,
            "../../outside.post.toml",
            Some(root),
            POST_FILE_SUFFIX,
            "post",
            true,
        );
        assert!(matches!(
            escape,
            Err(ProfileRefError::UnsafeProfilePath { .. })
        ));

        let root_escape = resolve_contained_profile_path(
            root,
            "../outside.post.toml",
            Some(root),
            POST_FILE_SUFFIX,
            "post",
            true,
        );
        assert!(matches!(
            root_escape,
            Err(ProfileRefError::UnsafeProfilePath { .. })
        ));
    }
}
