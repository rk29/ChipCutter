//! Canonical JSON CL-data export bundle (`--emit-cl` / `emit_cl_path`) shared by CLI,
//! Standalone MCP, and Embedded GUI MCP.

use std::collections::BTreeMap;

use chip_cam::GeneratedToolpath;
use serde::{Deserialize, Serialize};

/// Structured CL-data export bundle written by `generate --emit-cl <path>` and MCP
/// `generate(emit_cl_path=...)`.
///
/// Operations in [`Self::operations`] are keyed canonically by `"{setup_id}/{op_id}"` via
/// [`Self::op_key`] so multi-setup projects with identical operation IDs never collide.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClExportBundle {
    pub schema_version: u32,
    pub project_name: String,
    #[serde(default)]
    pub setups: Vec<ClExportSetup>,
    pub operations: BTreeMap<String, ClExportOperation>,
}

impl ClExportBundle {
    /// Current canonical CL-export JSON schema version.
    pub const CURRENT_SCHEMA_VERSION: u32 = 1;

    /// Returns the unambiguous canonical operation map key `"{setup_id}/{op_id}"`.
    #[must_use]
    pub fn op_key(setup_id: &str, op_id: &str) -> String {
        format!("{setup_id}/{op_id}")
    }

    /// Creates an empty [`ClExportBundle`] stamped with [`Self::CURRENT_SCHEMA_VERSION`].
    #[must_use]
    pub fn new(project_name: impl Into<String>) -> Self {
        Self {
            schema_version: Self::CURRENT_SCHEMA_VERSION,
            project_name: project_name.into(),
            setups: Vec::new(),
            operations: BTreeMap::new(),
        }
    }

    /// Appends a [`ClExportSetup`] manifest entry to [`Self::setups`].
    pub fn push_setup(&mut self, setup: ClExportSetup) {
        self.setups.push(setup);
    }

    /// Inserts `operation` under its canonical `"{setup_id}/{op_id}"` key and returns that key.
    pub fn insert_operation(&mut self, operation: ClExportOperation) -> String {
        let key = Self::op_key(&operation.setup_id, &operation.op_id);
        self.operations.insert(key.clone(), operation);
        key
    }

    /// Looks up an operation by `(setup_id, op_id)`, checking canonical `"{setup_id}/{op_id}"`
    /// first and falling back to legacy bare `op_id` keys for backwards-compatible reading.
    #[must_use]
    pub fn find_operation(&self, setup_id: &str, op_id: &str) -> Option<&ClExportOperation> {
        let canonical = Self::op_key(setup_id, op_id);
        self.operations
            .get(&canonical)
            .or_else(|| self.operations.get(op_id))
            .or_else(|| {
                self.operations
                    .values()
                    .find(|entry| entry.setup_id == setup_id && entry.op_id == op_id)
            })
            .or_else(|| self.operations.values().find(|entry| entry.op_id == op_id))
    }
}

/// Setup manifest entry inside [`ClExportBundle`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClExportSetup {
    pub setup_id: String,
    pub setup_name: String,
    pub operation_ids: Vec<String>,
}

/// Per-operation CL toolpath entry inside [`ClExportBundle::operations`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClExportOperation {
    pub setup_id: String,
    #[serde(default)]
    pub setup_name: String,
    pub op_id: String,
    #[serde(default)]
    pub op_name: String,
    #[serde(default)]
    pub op_kind: String,
    pub toolpath: GeneratedToolpath,
}
