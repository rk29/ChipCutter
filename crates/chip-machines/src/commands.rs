//! Typed machine library commands and session executor (`chip-machines`).
//!
//! Keeps user `.machine.toml` profile management separate from `ProjectCommand`, enforcing
//! compiled-in read-only protection, `MachineDefinition::validate()` + `validate_machine_id()`
//! pre-mutation checks, unique custom ID allocation, and atomic disk persistence when backed by
//! a user directory.

use std::path::{Path, PathBuf};

use chip_tools::Tool;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::builtin_machines::CARVERA_Z1_MACHINE_ID;
use crate::machine::{
    MachineDefinition, MachineStorageError, allocate_unique_custom_machine_id,
    clone_machine_definition, delete_user_machine_in, import_machine_from_path_in,
    is_builtin_machine_id, load_available_machines_in, save_user_machine_in, validate_machine_id,
};

/// Errors raised when validating or executing a [`MachineLibraryCommand`].
#[derive(Debug, Error)]
pub enum MachineLibraryError {
    #[error(
        "built-in machine definition '{id}' is strictly read-only; clone it to create an editable custom machine"
    )]
    BuiltInReadOnly { id: String },
    #[error(
        "invalid machine id '{id}': must be non-empty and contain only lowercase ASCII letters, digits, '-', '_', or '.'"
    )]
    InvalidMachineId { id: String },
    #[error("machine definition '{id}' was not found")]
    MachineNotFound { id: String },
    #[error("custom machine '{id}' already exists")]
    MachineAlreadyExists { id: String },
    #[error(transparent)]
    Storage(#[from] MachineStorageError),
}

impl MachineLibraryError {
    fn from_storage(err: MachineStorageError) -> Self {
        match err {
            MachineStorageError::BuiltInReadOnly { id } => Self::BuiltInReadOnly { id },
            MachineStorageError::InvalidMachineId { id } => Self::InvalidMachineId { id },
            MachineStorageError::UnknownMachine { id_or_path } => {
                Self::MachineNotFound { id: id_or_path }
            }
            MachineStorageError::MachineAlreadyExists { id } => Self::MachineAlreadyExists { id },
            other => Self::Storage(other),
        }
    }
}

/// Typed mutation commands for user custom [`MachineDefinition`] profiles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum MachineLibraryCommand {
    /// Validates and persists a custom user machine profile (rejecting built-in IDs).
    SaveUserMachine { machine: Box<MachineDefinition> },
    /// Clones any built-in or custom machine into a new editable custom user machine.
    CloneMachine {
        source_id: String,
        new_id: Option<String>,
        new_name: Option<String>,
    },
    /// Deletes a custom user machine profile by ID (rejecting built-in IDs).
    DeleteUserMachine { id: String },
    /// Validates and imports a `.machine.toml` file into the custom user machine store.
    ImportMachine {
        source_path: PathBuf,
        id_override: Option<String>,
    },
    /// Replaces and sorts the preferred starter tool set on a custom user machine.
    UpdatePreferredTools {
        machine_id: String,
        tools: Vec<Tool>,
    },
}

/// Structured result produced by [`MachineLibrarySession::execute`].
#[derive(Debug, Clone, PartialEq)]
pub enum MachineLibraryOutcome {
    MachineSaved {
        machine: Box<MachineDefinition>,
        created: bool,
        persisted_path: Option<PathBuf>,
    },
    MachineCloned {
        source_id: String,
        machine: Box<MachineDefinition>,
        persisted_path: Option<PathBuf>,
    },
    MachineDeleted {
        id: String,
        remaining_machines: usize,
    },
    MachineImported {
        machine: Box<MachineDefinition>,
        persisted_path: Option<PathBuf>,
    },
    PreferredToolsUpdated {
        machine_id: String,
        tool_count: usize,
        persisted_path: Option<PathBuf>,
    },
}

/// Command-driven session owning the discovered machine roster (read-only built-ins + editable
/// user machines) and optional user config persistence directory (`None` = in-memory mode).
#[derive(Debug, Clone)]
pub struct MachineLibrarySession {
    machines: Vec<MachineDefinition>,
    user_dir: Option<PathBuf>,
}

impl MachineLibrarySession {
    /// Creates an in-memory session (never touches disk on `execute`), ideal for headless runs
    /// and isolated unit/BDD tests.
    pub fn in_memory(machines: Vec<MachineDefinition>) -> Self {
        Self {
            machines,
            user_dir: None,
        }
    }

    /// Creates a disk-backed session persisting custom machines inside `user_dir`.
    pub fn with_user_dir(machines: Vec<MachineDefinition>, user_dir: PathBuf) -> Self {
        Self {
            machines,
            user_dir: Some(user_dir),
        }
    }

    /// Discovers built-in and custom machines from `user_dir` / `extra_search_dir`.
    pub fn load(user_dir: Option<PathBuf>, extra_search_dir: Option<&Path>) -> Self {
        let machines = load_available_machines_in(user_dir.as_deref(), extra_search_dir);
        Self { machines, user_dir }
    }

    pub fn machines(&self) -> &[MachineDefinition] {
        &self.machines
    }

    pub fn user_dir(&self) -> Option<&Path> {
        self.user_dir.as_deref()
    }

    pub fn set_user_dir(&mut self, user_dir: Option<PathBuf>) {
        self.user_dir = user_dir;
    }

    pub fn find(&self, id: &str) -> Option<&MachineDefinition> {
        let needle = id.trim();
        self.machines
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(needle))
            .or_else(|| {
                if needle.eq_ignore_ascii_case("makera-z1") {
                    self.machines
                        .iter()
                        .find(|m| m.id.eq_ignore_ascii_case(CARVERA_Z1_MACHINE_ID))
                } else {
                    None
                }
            })
    }

    fn existing_ids(&self) -> Vec<String> {
        self.machines.iter().map(|m| m.id.clone()).collect()
    }

    fn upsert_in_memory(&mut self, machine: MachineDefinition) -> bool {
        if let Some(slot) = self
            .machines
            .iter_mut()
            .find(|m| !m.is_builtin && m.id.eq_ignore_ascii_case(&machine.id))
        {
            *slot = machine;
            false
        } else {
            self.machines.push(machine);
            true
        }
    }

    /// Executes a typed [`MachineLibraryCommand`], enforcing built-in read-only protection,
    /// full validation, and persistence before committing to the in-memory roster.
    pub fn execute(
        &mut self,
        cmd: MachineLibraryCommand,
    ) -> Result<MachineLibraryOutcome, MachineLibraryError> {
        match cmd {
            MachineLibraryCommand::SaveUserMachine { machine } => {
                let mut candidate = *machine;
                if candidate.is_builtin || is_builtin_machine_id(&candidate.id) {
                    return Err(MachineLibraryError::BuiltInReadOnly { id: candidate.id });
                }
                validate_machine_id(&candidate.id).map_err(MachineLibraryError::from_storage)?;
                candidate.is_builtin = false;
                candidate.sort_tools_deterministically();
                candidate
                    .validate()
                    .map_err(MachineLibraryError::from_storage)?;

                let persisted_path = if let Some(dir) = &self.user_dir {
                    Some(
                        save_user_machine_in(&candidate, dir)
                            .map_err(MachineLibraryError::from_storage)?,
                    )
                } else {
                    None
                };

                let created = self.upsert_in_memory(candidate.clone());
                Ok(MachineLibraryOutcome::MachineSaved {
                    machine: Box::new(candidate),
                    created,
                    persisted_path,
                })
            }
            MachineLibraryCommand::CloneMachine {
                source_id,
                new_id,
                new_name,
            } => {
                let source = self.find(&source_id).cloned().ok_or_else(|| {
                    MachineLibraryError::MachineNotFound {
                        id: source_id.clone(),
                    }
                })?;
                let existing = self.existing_ids();
                let resolved_id = match new_id {
                    Some(explicit) => {
                        validate_machine_id(&explicit)
                            .map_err(MachineLibraryError::from_storage)?;
                        if is_builtin_machine_id(&explicit) {
                            return Err(MachineLibraryError::BuiltInReadOnly { id: explicit });
                        }
                        if existing.iter().any(|e| e.eq_ignore_ascii_case(&explicit)) {
                            return Err(MachineLibraryError::MachineAlreadyExists { id: explicit });
                        }
                        explicit
                    }
                    None => allocate_unique_custom_machine_id(&source.id, &existing),
                };
                let resolved_name = match new_name {
                    Some(n) if !n.trim().is_empty() => n.trim().to_string(),
                    _ => format!("{} (Custom)", source.name),
                };
                let cloned = clone_machine_definition(&source, &resolved_id, &resolved_name)
                    .map_err(MachineLibraryError::from_storage)?;

                let persisted_path = if let Some(dir) = &self.user_dir {
                    Some(
                        save_user_machine_in(&cloned, dir)
                            .map_err(MachineLibraryError::from_storage)?,
                    )
                } else {
                    None
                };

                let _ = self.upsert_in_memory(cloned.clone());
                Ok(MachineLibraryOutcome::MachineCloned {
                    source_id: source.id,
                    machine: Box::new(cloned),
                    persisted_path,
                })
            }
            MachineLibraryCommand::DeleteUserMachine { id } => {
                validate_machine_id(&id).map_err(MachineLibraryError::from_storage)?;
                if is_builtin_machine_id(&id) {
                    return Err(MachineLibraryError::BuiltInReadOnly { id });
                }
                if let Some(dir) = &self.user_dir {
                    delete_user_machine_in(&id, dir).map_err(MachineLibraryError::from_storage)?;
                } else if !self
                    .machines
                    .iter()
                    .any(|m| !m.is_builtin && m.id.eq_ignore_ascii_case(&id))
                {
                    return Err(MachineLibraryError::MachineNotFound { id });
                }
                self.machines
                    .retain(|m| m.is_builtin || !m.id.eq_ignore_ascii_case(&id));
                Ok(MachineLibraryOutcome::MachineDeleted {
                    id,
                    remaining_machines: self.machines.len(),
                })
            }
            MachineLibraryCommand::ImportMachine {
                source_path,
                id_override,
            } => {
                let existing = self.existing_ids();
                let (imported, persisted_path) = if let Some(dir) = &self.user_dir {
                    let imp = import_machine_from_path_in(
                        &source_path,
                        dir,
                        &existing,
                        id_override.as_deref(),
                    )
                    .map_err(MachineLibraryError::from_storage)?;
                    let path = dir.join(format!("{}.machine.toml", imp.id));
                    (imp, Some(path))
                } else {
                    let mut imp = MachineDefinition::load_from_path(&source_path)
                        .map_err(MachineLibraryError::from_storage)?;
                    imp.is_builtin = false;
                    if let Some(custom_id) = id_override {
                        validate_machine_id(&custom_id)
                            .map_err(MachineLibraryError::from_storage)?;
                        if is_builtin_machine_id(&custom_id) {
                            return Err(MachineLibraryError::BuiltInReadOnly { id: custom_id });
                        }
                        if existing.iter().any(|e| e.eq_ignore_ascii_case(&custom_id)) {
                            return Err(MachineLibraryError::MachineAlreadyExists {
                                id: custom_id,
                            });
                        }
                        imp.id = custom_id;
                    } else {
                        imp.id = allocate_unique_custom_machine_id(&imp.id, &existing);
                    }
                    imp.validate().map_err(MachineLibraryError::from_storage)?;
                    (imp, None)
                };
                let _ = self.upsert_in_memory(imported.clone());
                Ok(MachineLibraryOutcome::MachineImported {
                    machine: Box::new(imported),
                    persisted_path,
                })
            }
            MachineLibraryCommand::UpdatePreferredTools { machine_id, tools } => {
                validate_machine_id(&machine_id).map_err(MachineLibraryError::from_storage)?;
                if is_builtin_machine_id(&machine_id) {
                    return Err(MachineLibraryError::BuiltInReadOnly { id: machine_id });
                }
                let Some(existing) = self
                    .machines
                    .iter()
                    .find(|m| m.id.eq_ignore_ascii_case(&machine_id))
                    .cloned()
                else {
                    return Err(MachineLibraryError::MachineNotFound { id: machine_id });
                };
                if existing.is_builtin {
                    return Err(MachineLibraryError::BuiltInReadOnly { id: existing.id });
                }
                let mut candidate = existing;
                candidate.tools = tools;
                candidate.sort_tools_deterministically();
                candidate
                    .validate()
                    .map_err(MachineLibraryError::from_storage)?;
                let persisted_path = if let Some(dir) = &self.user_dir {
                    Some(
                        save_user_machine_in(&candidate, dir)
                            .map_err(MachineLibraryError::from_storage)?,
                    )
                } else {
                    None
                };
                let tool_count = candidate.tools.len();
                let updated_id = candidate.id.clone();
                let _ = self.upsert_in_memory(candidate);
                Ok(MachineLibraryOutcome::PreferredToolsUpdated {
                    machine_id: updated_id,
                    tool_count,
                    persisted_path,
                })
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::machine::{
        builtin_generic_machine, builtin_machine_definitions, export_machine_to_path,
    };

    #[test]
    fn machine_library_session_rejects_builtin_mutations_and_invalid_definitions() {
        let mut session = MachineLibrarySession::in_memory(builtin_machine_definitions());

        let generic = builtin_generic_machine();
        assert!(matches!(
            session.execute(MachineLibraryCommand::SaveUserMachine {
                machine: Box::new(generic.clone()),
            }),
            Err(MachineLibraryError::BuiltInReadOnly { .. })
        ));
        assert!(matches!(
            session.execute(MachineLibraryCommand::DeleteUserMachine {
                id: "generic".to_string(),
            }),
            Err(MachineLibraryError::BuiltInReadOnly { .. })
        ));
        assert!(matches!(
            session.execute(MachineLibraryCommand::UpdatePreferredTools {
                machine_id: "carvera".to_string(),
                tools: Vec::new(),
            }),
            Err(MachineLibraryError::BuiltInReadOnly { .. })
        ));
        assert!(matches!(
            session.execute(MachineLibraryCommand::CloneMachine {
                source_id: "generic".to_string(),
                new_id: Some("carvera".to_string()),
                new_name: None,
            }),
            Err(MachineLibraryError::BuiltInReadOnly { .. })
        ));

        let mut bad = generic;
        bad.id = "bad-machine".to_string();
        bad.is_builtin = false;
        bad.travel_mm.x_mm = 0.0;
        assert!(matches!(
            session.execute(MachineLibraryCommand::SaveUserMachine {
                machine: Box::new(bad),
            }),
            Err(MachineLibraryError::Storage(
                MachineStorageError::Validation { .. }
            ))
        ));
    }

    #[test]
    fn machine_library_session_clone_save_preferred_tools_import_delete_persists() {
        let tmp = std::env::temp_dir().join(format!(
            "chip_machines_cmd_session_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        let user_dir = tmp.join("machines");

        let mut session = MachineLibrarySession::load(Some(user_dir.clone()), None);
        let cloned = match session
            .execute(MachineLibraryCommand::CloneMachine {
                source_id: "generic".to_string(),
                new_id: None,
                new_name: Some("Shop Mill Custom".to_string()),
            })
            .unwrap()
        {
            MachineLibraryOutcome::MachineCloned {
                machine,
                persisted_path,
                ..
            } => {
                assert!(persisted_path.unwrap().exists());
                *machine
            }
            other => panic!("unexpected outcome: {other:?}"),
        };
        assert_eq!(cloned.id, "generic-custom");

        // Update specs and preferred tools
        let mut edited = cloned.clone();
        edited.travel_mm.x_mm = 620.0;
        session
            .execute(MachineLibraryCommand::SaveUserMachine {
                machine: Box::new(edited.clone()),
            })
            .unwrap();
        let trimmed_tools = edited.tools.iter().take(2).cloned().collect::<Vec<_>>();
        session
            .execute(MachineLibraryCommand::UpdatePreferredTools {
                machine_id: edited.id.clone(),
                tools: trimmed_tools.clone(),
            })
            .unwrap();

        // Reload and verify persisted edits
        let reloaded = MachineLibrarySession::load(Some(user_dir.clone()), None);
        let m = reloaded.find("generic-custom").unwrap();
        assert!((m.travel_mm.x_mm - 620.0).abs() < 1e-6);
        assert_eq!(m.tools.len(), trimmed_tools.len());

        // Export & import auto-allocates unique ID
        let share_file = tmp.join("share.machine.toml");
        export_machine_to_path(m, &share_file).unwrap();
        let imp = match session
            .execute(MachineLibraryCommand::ImportMachine {
                source_path: share_file,
                id_override: None,
            })
            .unwrap()
        {
            MachineLibraryOutcome::MachineImported { machine, .. } => *machine,
            other => panic!("unexpected outcome: {other:?}"),
        };
        assert_ne!(imp.id, "generic-custom");
        assert!(!imp.is_builtin);

        // Delete custom machine
        session
            .execute(MachineLibraryCommand::DeleteUserMachine {
                id: "generic-custom".to_string(),
            })
            .unwrap();
        assert!(session.find("generic-custom").is_none());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
