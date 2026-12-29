//! Driver-neutral request, outcome, snapshot, and world-state DTOs for CAD Model Management,
//! Associative Reload, Persistence (`D8`), and Read-Only Filtered Generation (`D9`) 4-Driver
//! Command Parity.

use std::path::PathBuf;

use chip_cad::MeshUnitKind;
use chip_project::{ModelEntry, ModelRole, ProjectDocument};

use crate::steps::params::{ModelReloadFault, PersistenceGenFault};

/// Immutable snapshot of project models and transforms used to verify rejected model management
/// or reload requests leave model entries completely untouched.
#[derive(Debug, Clone, PartialEq)]
pub struct P58ModelsSnapshot {
    pub models: Vec<ModelEntry>,
}

impl P58ModelsSnapshot {
    /// Captures a snapshot from `project`.
    #[must_use]
    pub fn from_project(project: &ProjectDocument) -> Self {
        Self {
            models: project.models.clone(),
        }
    }
}

/// Observation recorded after submitting a single-fault model management or reload request.
#[derive(Debug, Clone, PartialEq)]
pub struct P58ModelReloadFaultObs {
    pub fault: ModelReloadFault,
    pub rejected: bool,
    pub error_message: String,
    pub before: P58ModelsSnapshot,
    pub after: P58ModelsSnapshot,
}

/// Observation recorded after submitting a single-fault project creation or filtered generation
/// request.
#[derive(Debug, Clone, PartialEq)]
pub struct P58PersistenceGenFaultObs {
    pub fault: PersistenceGenFault,
    pub rejected: bool,
    pub error_message: String,
}

/// Observation recorded after saving a project to a sibling output directory via Save As.
#[derive(Debug, Clone)]
pub struct P58SaveAsObs {
    pub source_dir: PathBuf,
    pub output_dir: PathBuf,
    pub saved_project_path: PathBuf,
    pub reloaded_project: ProjectDocument,
}

/// Observation recorded after running filtered single-operation toolpath generation.
#[derive(Debug, Clone, Default)]
pub struct P58FilteredGenObs {
    pub target_op_id: String,
    pub upstream_op_id: String,
    pub unrelated_op_id: String,
    pub generated_op_ids: Vec<String>,
}

/// Cross-driver D8/D9 command request dispatched through [`crate::driver::BddDriver::models_persistence_command_execute`].
#[derive(Debug, Clone)]
pub enum ModelsPersistenceCommandRequest {
    AddAuxiliaryPartModel {
        file_name: String,
        bytes: Vec<u8>,
        explicit_id: Option<String>,
    },
    RemoveModel {
        model_id: String,
    },
    TranslatePrimaryModel {
        shift_x_mm: f64,
        shift_y_mm: f64,
    },
    UpdatePrimaryModelMetadata {
        role: Option<ModelRole>,
        unit_override: Option<Option<MeshUnitKind>>,
    },
    ReloadPrimaryModelCad {
        file_name: String,
        step_bytes: Vec<u8>,
        allow_needs_repick: bool,
    },
    SubmitInvalidModelReloadFault {
        fault: ModelReloadFault,
        aux_file_name: String,
        aux_bytes: Vec<u8>,
        incompatible_step_name: String,
        incompatible_step_bytes: Vec<u8>,
    },
    CreateNewProjectRotary {
        stock_len_mm: f64,
        stock_diam_mm: f64,
    },
    CreateNewProjectFixedBox {
        box_x_mm: f64,
        box_y_mm: f64,
        box_z_mm: f64,
    },
    SaveProjectAs {
        source_dir: PathBuf,
        output_dir: PathBuf,
        output_file_name: String,
    },
    RunFilteredGeneration {
        target_op_id: String,
    },
    SubmitInvalidPersistenceGenFault {
        fault: PersistenceGenFault,
    },
    RenameSetup {
        setup_idx: usize,
        new_name: String,
    },
    Undo,
}

/// Structured outcome returned by [`crate::driver::BddDriver::models_persistence_command_execute`].
#[derive(Debug, Clone)]
pub enum ModelsPersistenceCommandOutcome {
    ModelAdded {
        model_id: String,
        model_count: usize,
    },
    ModelRemoved {
        model_id: String,
        remaining_models: usize,
    },
    ModelTransformed,
    ModelMetadataUpdated {
        changed: bool,
    },
    ModelReloaded {
        new_sha256: String,
        rebound_dirty_count: usize,
        needs_repick_count: usize,
    },
    ModelReloadFaultObserved(P58ModelReloadFaultObs),
    NewProjectCreated {
        machine_id: String,
    },
    ProjectSavedAs(Box<P58SaveAsObs>),
    FilteredGenerationCompleted {
        generated_op_ids: Vec<String>,
    },
    PersistenceGenFaultObserved(P58PersistenceGenFaultObs),
    SetupRenamed {
        setup_idx: usize,
        new_name: String,
    },
    Undone {
        label: Option<String>,
    },
}

/// Per-scenario state stored on `BddWorld` for D8/D9 command parity scenarios.
#[derive(Debug, Default)]
pub struct ModelsPersistenceCommandsState {
    pub has_pending_undo: bool,
    pub auxiliary_model_id: Option<String>,
    pub prior_removed_model_id: Option<String>,
    pub expected_reload_sha256: Option<String>,
    pub original_primary_sha256: Option<String>,
    pub last_reload_rebound_dirty: Option<usize>,
    pub last_reload_needs_repick: Option<usize>,
    pub last_model_reload_fault: Option<P58ModelReloadFaultObs>,
    pub last_persistence_gen_fault: Option<P58PersistenceGenFaultObs>,
    pub save_as_source_dir: Option<PathBuf>,
    pub save_as_obs: Option<P58SaveAsObs>,
    pub filtered_gen_obs: Option<P58FilteredGenObs>,
    pub original_setup_name: Option<String>,
    pub updated_setup_name: Option<String>,
    pub rotary_machine_id: Option<String>,
    pub fixed_box_machine_id: Option<String>,
}
