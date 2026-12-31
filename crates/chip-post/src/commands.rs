//! Typed post-processor profile library commands and session executor (`chip-post`).
//!
//! Keeps user `.post.toml` profile management separate from `ProjectCommand`, enforcing
//! compiled-in read-only protection, profile ID / arc / dialect parameter validation before
//! mutating state, and atomic disk persistence via `save_user_post_profile_in` /
//! `delete_user_post_profile_in` when backed by a user directory.

use std::path::{Path, PathBuf};

use chip_tools::{POST_FILE_SUFFIX, validate_explicit_profile_file_arg};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::profile::{
    PostError, PostProfile, PostProfileSource, allocate_unique_custom_post_id, clone_post_profile,
    delete_user_post_profile_in, export_post_profile_to_path, import_post_profile_from_path_in,
    is_builtin_post_id, load_available_post_profiles_in, save_user_post_profile_in,
    validate_post_id,
};

/// Errors raised when validating or executing a [`PostProfileCommand`].
#[derive(Debug, Clone, PartialEq, Error)]
pub enum PostProfileError {
    #[error(
        "built-in post-processor profile '{id}' is strictly read-only; clone it to a custom ID first"
    )]
    BuiltInReadOnly { id: String },
    #[error("invalid post-processor profile id '{id}'")]
    InvalidProfileId { id: String },
    #[error("post-processor profile '{id}' was not found")]
    ProfileNotFound { id: String },
    #[error("custom post-processor profile '{id}' already exists")]
    ProfileAlreadyExists { id: String },
    #[error("invalid post-processor profile '{id}': {message}")]
    Validation { id: String, message: String },
    #[error(transparent)]
    Post(#[from] PostError),
}

impl PostProfileError {
    fn from_post_err(err: PostError) -> Self {
        match err {
            PostError::BuiltInReadOnly { id } => Self::BuiltInReadOnly { id },
            PostError::InvalidProfileId { id } => Self::InvalidProfileId { id },
            PostError::UnknownProfile { id_or_path } => Self::ProfileNotFound { id: id_or_path },
            PostError::Validation { id, message } => Self::Validation { id, message },
            other => Self::Post(other),
        }
    }
}

/// Typed mutation commands for user custom [`PostProfile`] definitions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PostProfileCommand {
    /// Validates and persists a custom user post profile (rejecting built-in IDs).
    SaveUserPostProfile { profile: Box<PostProfile> },
    /// Clones any built-in or custom post profile into a new editable custom user profile.
    ClonePostProfile {
        source_id: String,
        new_id: Option<String>,
        new_name: Option<String>,
    },
    /// Deletes a custom user post profile by ID (rejecting built-in IDs).
    DeleteUserPostProfile { id: String },
    /// Validates and imports a `.post.toml` file into the custom user post profile store.
    ImportPostProfile { source_path: PathBuf },
    /// Validates and saves a post-processor profile directly to an explicit `.post.toml` path.
    SavePostProfileToFile {
        profile: Box<PostProfile>,
        target_path: PathBuf,
    },
}

/// Structured result produced by [`PostProfileSession::execute`].
#[derive(Debug, Clone, PartialEq)]
pub enum PostProfileOutcome {
    ProfileSaved {
        profile: Box<PostProfile>,
        created: bool,
        persisted_path: Option<PathBuf>,
    },
    ProfileCloned {
        source_id: String,
        profile: Box<PostProfile>,
        persisted_path: Option<PathBuf>,
    },
    ProfileDeleted {
        id: String,
        remaining_profiles: usize,
    },
    ProfileImported {
        profile: Box<PostProfile>,
        persisted_path: Option<PathBuf>,
    },
    ProfileSavedToFile {
        profile: Box<PostProfile>,
        target_path: PathBuf,
    },
}

/// Command-driven session owning the discovered post-profile roster (read-only built-ins +
/// editable custom user profiles) and optional user config persistence directory (`None` = in-memory).
#[derive(Debug, Clone)]
pub struct PostProfileSession {
    profiles: Vec<PostProfile>,
    user_dir: Option<PathBuf>,
}

impl PostProfileSession {
    /// Creates an in-memory session (never touches disk on `execute`).
    pub fn in_memory(profiles: Vec<PostProfile>) -> Self {
        Self {
            profiles,
            user_dir: None,
        }
    }

    /// Creates a disk-backed session persisting custom `.post.toml` files inside `user_dir`.
    pub fn with_user_dir(profiles: Vec<PostProfile>, user_dir: PathBuf) -> Self {
        Self {
            profiles,
            user_dir: Some(user_dir),
        }
    }

    /// Discovers built-in and custom post profiles from `user_dir` / `extra_search_dir`.
    pub fn load(user_dir: Option<PathBuf>, extra_search_dir: Option<&Path>) -> Self {
        let profiles = load_available_post_profiles_in(user_dir.as_deref(), extra_search_dir);
        Self { profiles, user_dir }
    }

    pub fn profiles(&self) -> &[PostProfile] {
        &self.profiles
    }

    pub fn user_dir(&self) -> Option<&Path> {
        self.user_dir.as_deref()
    }

    pub fn set_user_dir(&mut self, user_dir: Option<PathBuf>) {
        self.user_dir = user_dir;
    }

    pub fn find(&self, id: &str) -> Option<&PostProfile> {
        let needle = id.trim();
        self.profiles
            .iter()
            .find(|p| p.id.eq_ignore_ascii_case(needle))
    }

    fn existing_ids(&self) -> Vec<String> {
        self.profiles.iter().map(|p| p.id.clone()).collect()
    }

    fn upsert_in_memory(&mut self, profile: PostProfile) -> bool {
        if let Some(slot) = self
            .profiles
            .iter_mut()
            .find(|p| !p.is_builtin && p.id.eq_ignore_ascii_case(&profile.id))
        {
            *slot = profile;
            false
        } else {
            self.profiles.push(profile);
            true
        }
    }

    /// Executes a typed [`PostProfileCommand`], enforcing built-in read-only protection,
    /// full dialect/arc validation, and atomic disk persistence before committing.
    pub fn execute(
        &mut self,
        cmd: PostProfileCommand,
    ) -> Result<PostProfileOutcome, PostProfileError> {
        match cmd {
            PostProfileCommand::SaveUserPostProfile { profile } => {
                let mut candidate = *profile;
                if candidate.is_builtin || is_builtin_post_id(&candidate.id) {
                    return Err(PostProfileError::BuiltInReadOnly { id: candidate.id });
                }
                candidate
                    .validate()
                    .map_err(PostProfileError::from_post_err)?;
                candidate.is_builtin = false;
                candidate.source = PostProfileSource::UserConfig;

                let persisted_path = if let Some(dir) = &self.user_dir {
                    Some(
                        save_user_post_profile_in(&candidate, dir)
                            .map_err(PostProfileError::from_post_err)?,
                    )
                } else {
                    None
                };

                let created = self.upsert_in_memory(candidate.clone());
                Ok(PostProfileOutcome::ProfileSaved {
                    profile: Box::new(candidate),
                    created,
                    persisted_path,
                })
            }
            PostProfileCommand::ClonePostProfile {
                source_id,
                new_id,
                new_name,
            } => {
                let source = self.find(&source_id).cloned().ok_or_else(|| {
                    PostProfileError::ProfileNotFound {
                        id: source_id.clone(),
                    }
                })?;
                let existing = self.existing_ids();
                let resolved_id = match new_id {
                    Some(explicit) => {
                        validate_post_id(&explicit).map_err(PostProfileError::from_post_err)?;
                        if is_builtin_post_id(&explicit) {
                            return Err(PostProfileError::BuiltInReadOnly { id: explicit });
                        }
                        if existing.iter().any(|e| e.eq_ignore_ascii_case(&explicit)) {
                            return Err(PostProfileError::ProfileAlreadyExists { id: explicit });
                        }
                        explicit
                    }
                    None => allocate_unique_custom_post_id(&source.id, &existing),
                };
                let resolved_name = match new_name {
                    Some(n) if !n.trim().is_empty() => n.trim().to_string(),
                    _ => format!("{} (Custom)", source.name),
                };
                let cloned = clone_post_profile(&source, &resolved_id, &resolved_name)
                    .map_err(PostProfileError::from_post_err)?;
                cloned.validate().map_err(PostProfileError::from_post_err)?;

                let persisted_path = if let Some(dir) = &self.user_dir {
                    Some(
                        save_user_post_profile_in(&cloned, dir)
                            .map_err(PostProfileError::from_post_err)?,
                    )
                } else {
                    None
                };

                let _ = self.upsert_in_memory(cloned.clone());
                Ok(PostProfileOutcome::ProfileCloned {
                    source_id: source.id,
                    profile: Box::new(cloned),
                    persisted_path,
                })
            }
            PostProfileCommand::DeleteUserPostProfile { id } => {
                validate_post_id(&id).map_err(PostProfileError::from_post_err)?;
                if is_builtin_post_id(&id) {
                    return Err(PostProfileError::BuiltInReadOnly { id });
                }
                if let Some(dir) = &self.user_dir {
                    delete_user_post_profile_in(&id, dir)
                        .map_err(PostProfileError::from_post_err)?;
                } else if !self
                    .profiles
                    .iter()
                    .any(|p| !p.is_builtin && p.id.eq_ignore_ascii_case(&id))
                {
                    return Err(PostProfileError::ProfileNotFound { id });
                }
                self.profiles
                    .retain(|p| p.is_builtin || !p.id.eq_ignore_ascii_case(&id));
                Ok(PostProfileOutcome::ProfileDeleted {
                    id,
                    remaining_profiles: self.profiles.len(),
                })
            }
            PostProfileCommand::ImportPostProfile { source_path } => {
                let existing = self.existing_ids();
                let (imported, persisted_path) = if let Some(dir) = &self.user_dir {
                    let imp = import_post_profile_from_path_in(&source_path, dir, &existing)
                        .map_err(PostProfileError::from_post_err)?;
                    if let Err(err) = imp.validate() {
                        let _ = delete_user_post_profile_in(&imp.id, dir);
                        return Err(PostProfileError::from_post_err(err));
                    }
                    let path = dir.join(format!("{}.post.toml", imp.id));
                    (imp, Some(path))
                } else {
                    let mut imp = PostProfile::load_from_path(&source_path)
                        .map_err(PostProfileError::from_post_err)?;
                    imp.is_builtin = false;
                    imp.source = PostProfileSource::UserConfig;
                    imp.id = allocate_unique_custom_post_id(&imp.id, &existing);
                    imp.validate().map_err(PostProfileError::from_post_err)?;
                    (imp, None)
                };
                let _ = self.upsert_in_memory(imported.clone());
                Ok(PostProfileOutcome::ProfileImported {
                    profile: Box::new(imported),
                    persisted_path,
                })
            }
            PostProfileCommand::SavePostProfileToFile {
                profile,
                target_path,
            } => {
                let mut candidate = *profile;
                let path_str = target_path.to_string_lossy();
                validate_explicit_profile_file_arg(&path_str, POST_FILE_SUFFIX, "post").map_err(
                    |e| PostProfileError::Validation {
                        id: candidate.id.clone(),
                        message: e.to_string(),
                    },
                )?;
                candidate
                    .validate()
                    .map_err(PostProfileError::from_post_err)?;
                candidate.is_builtin = false;
                candidate.source = PostProfileSource::ExplicitFile;
                export_post_profile_to_path(&candidate, &target_path)
                    .map_err(PostProfileError::from_post_err)?;
                Ok(PostProfileOutcome::ProfileSavedToFile {
                    profile: Box::new(candidate),
                    target_path,
                })
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::profile::{builtin_post_profiles, export_post_profile_to_path};

    #[test]
    fn all_builtin_post_profiles_pass_validation() {
        for prof in builtin_post_profiles() {
            prof.validate()
                .unwrap_or_else(|e| panic!("builtin '{}' failed validate(): {e}", prof.id));
        }
    }

    #[test]
    fn post_profile_session_rejects_builtin_mutations_and_invalid_params() {
        let mut session = PostProfileSession::in_memory(builtin_post_profiles());
        let grbl = session.find("grbl").unwrap().clone();

        assert!(matches!(
            session.execute(PostProfileCommand::SaveUserPostProfile {
                profile: Box::new(grbl.clone()),
            }),
            Err(PostProfileError::BuiltInReadOnly { .. })
        ));
        assert!(matches!(
            session.execute(PostProfileCommand::DeleteUserPostProfile {
                id: "grbl".to_string(),
            }),
            Err(PostProfileError::BuiltInReadOnly { .. })
        ));
        assert!(matches!(
            session.execute(PostProfileCommand::ClonePostProfile {
                source_id: "grbl".to_string(),
                new_id: Some("linuxcnc".to_string()),
                new_name: None,
            }),
            Err(PostProfileError::BuiltInReadOnly { .. })
        ));

        let mut bad = grbl;
        bad.id = "custom_bad_arc".to_string();
        bad.is_builtin = false;
        bad.max_arc_sweep_deg = 0.0;
        assert!(matches!(
            session.execute(PostProfileCommand::SaveUserPostProfile {
                profile: Box::new(bad),
            }),
            Err(PostProfileError::Validation { .. })
        ));
    }

    #[test]
    fn post_profile_session_clone_save_import_delete_persists() {
        let tmp =
            std::env::temp_dir().join(format!("chip_post_cmd_session_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let user_dir = tmp.join("posts");

        let mut session = PostProfileSession::load(Some(user_dir.clone()), None);
        let cloned = match session
            .execute(PostProfileCommand::ClonePostProfile {
                source_id: "grbl".to_string(),
                new_id: None,
                new_name: Some("Shop GRBL Custom".to_string()),
            })
            .unwrap()
        {
            PostProfileOutcome::ProfileCloned {
                profile,
                persisted_path,
                ..
            } => {
                assert!(persisted_path.unwrap().exists());
                *profile
            }
            other => panic!("unexpected outcome: {other:?}"),
        };
        assert_eq!(cloned.id, "grbl_custom");

        let mut edited = cloned;
        edited.coord_decimals = 4;
        session
            .execute(PostProfileCommand::SaveUserPostProfile {
                profile: Box::new(edited.clone()),
            })
            .unwrap();

        let reloaded = PostProfileSession::load(Some(user_dir.clone()), None);
        assert_eq!(reloaded.find("grbl_custom").unwrap().coord_decimals, 4);

        let share_file = tmp.join("share.post.toml");
        export_post_profile_to_path(&edited, &share_file).unwrap();
        let imp = match session
            .execute(PostProfileCommand::ImportPostProfile {
                source_path: share_file,
            })
            .unwrap()
        {
            PostProfileOutcome::ProfileImported { profile, .. } => *profile,
            other => panic!("unexpected outcome: {other:?}"),
        };
        assert_ne!(imp.id, "grbl_custom");

        session
            .execute(PostProfileCommand::DeleteUserPostProfile {
                id: "grbl_custom".to_string(),
            })
            .unwrap();
        assert!(session.find("grbl_custom").is_none());

        // SavePostProfileToFile accepts .post.toml and rejects wrong extension
        let ext_post = tmp.join("shop_portable.post.toml");
        session
            .execute(PostProfileCommand::SavePostProfileToFile {
                profile: Box::new(edited.clone()),
                target_path: ext_post.clone(),
            })
            .unwrap();
        assert!(ext_post.exists());
        let bad_ext = session.execute(PostProfileCommand::SavePostProfileToFile {
            profile: Box::new(edited),
            target_path: tmp.join("wrong.toml"),
        });
        assert!(bad_ext.is_err());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
