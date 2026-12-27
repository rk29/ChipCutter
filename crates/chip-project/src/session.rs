//! Transactional command-based core session boundary ([`ProjectSession`]) owning a private
//! [`ProjectDocument`] and [`UndoHistory`] (`chip-project`).
//!
//! All migrated Setup Lifecycle, Operation Lifecycle, Setup Configuration (`D1`), Keep-Out Region
//! (`D3`), Operation Configuration / Advisor (`D2`), Workholding / Wizards (`D4`), Part Placement
//! / Pattern / Sheet Nesting (`D5`), 2D Sketches (`D6`), Project Properties / Tools (`D7`), CAD
//! Models / Reload / Persistence (`D8`), and Runtime Pipeline Reconciliation (`D9`) operations
//! execute through [`ProjectSession`], enforcing identical validation, invalidation, path
//! normalization, and atomic Undo/Redo snapshots across desktop GUI, CLI, and MCP.

use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
};

use chip_cad::CadDocument;
use chip_cam::{
    BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, OperationStatus, RotaryAxisKind, RotaryDriveMode,
    StockAxis, StockConfig, WcsOriginMode,
};
use chip_machines::{MachineDefinition, resolve_machine_definition_in};
use chip_math::{DisplayUnit, ParamLength};
use chip_tools::{ProjectMaterialSelection, Tool, default_starter_tool_library};
use serde::{Deserialize, Serialize};

use crate::{
    bundle::{TempExtractGuard, load_project_or_chipz},
    cache::ToolpathCache,
    commands::{execute_project_command, models::validate_model_transform, validate_trimmed_name},
    dispatcher::{BatchGenerationReport, GenerationScope, JobDispatcher},
    document::{ModelEntry, ProjectDocument},
    history::UndoHistory,
    query::{ProjectQuery, QueryContext, QueryError, QueryOutcome, execute_project_query},
    toml_io::{ProjectIoError, normalize_project_paths_for_save},
};

pub use crate::commands::{
    CommandError, CommandOutcome, LayFlatTarget, ModelPosePatch, PartPosePatch, ProjectCommand,
    SelectionEditMode, SelectionTarget, SketchEntityInsert, SwapToolChoice,
};

/// Optional initial stock specification passed to [`NewProjectSpec`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum NewProjectStockSpec {
    /// Fixed-size rectangular box stock (`mm`) with optional explicit Z alignment (`None` honors
    /// the top-aligned default without silently forcing `FixedBoxZAlign::CenterZ`).
    FixedBox {
        width_x_mm: f64,
        depth_y_mm: f64,
        height_z_mm: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        z_align: Option<FixedBoxZAlign>,
    },
    /// Fixed cylindrical stock (`mm`) with optional explicit cylinder axis (`None` aligns with the
    /// target machine's rotary axis when rotary-capable, or `StockAxis::Z` otherwise).
    FixedCylinder {
        diameter_mm: f64,
        length_mm: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        axis: Option<StockAxis>,
    },
    /// Explicit [`StockConfig`] override.
    Custom(StockConfig),
}

/// Canonical specification for creating a new project via [`ProjectSession::create_new`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewProjectSpec {
    /// Project display name (must be non-empty after trimming).
    pub name: String,
    /// Display units (`DisplayUnit::Millimeter` default).
    #[serde(default)]
    pub display_units: DisplayUnit,
    /// Optional target CNC machine ID resolved when `machine_definition` is `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine_id: Option<String>,
    /// Optional pre-resolved [`MachineDefinition`] (e.g., loaded via custom `.machine.toml` path
    /// or GUI machine catalog).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine_definition: Option<Box<MachineDefinition>>,
    /// Optional workpiece stock material selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workpiece_material: Option<ProjectMaterialSelection>,
    /// Initialize a Pure-2D sheet CNC job (`models = []`, `TOP_FRONT_LEFT` WCS).
    #[serde(default)]
    pub pure_2d: bool,
    /// Nominal sheet Z thickness (`mm`) for Pure-2D jobs (defaults to `12.0` mm when `None`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pure_2d_sheet_thickness_mm: Option<f64>,
    /// Optional initial fixed-box, cylindrical, or custom stock override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stock: Option<NewProjectStockSpec>,
    /// Optional explicit starter tools override (defaults to target machine tools when non-empty,
    /// otherwise [`default_starter_tool_library`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starter_tools: Option<Vec<Tool>>,
    /// Explicitly enable 4th-axis rotary mode on the initial setup (also enabled automatically when
    /// `stock` is [`NewProjectStockSpec::FixedCylinder`] on a rotary-capable machine).
    #[serde(default)]
    pub enable_rotary: bool,
    /// Optional user configuration root directory for custom machine lookup when resolving
    /// `machine_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_dir: Option<PathBuf>,
}

impl NewProjectSpec {
    /// Creates a minimal 3D millimeter [`NewProjectSpec`] with `name`.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            display_units: DisplayUnit::Millimeter,
            machine_id: None,
            machine_definition: None,
            workpiece_material: None,
            pure_2d: false,
            pure_2d_sheet_thickness_mm: None,
            stock: None,
            starter_tools: None,
            enable_rotary: false,
            config_dir: None,
        }
    }
}

/// Loaded `.chip.toml` or unpacked `.chipz` [`ProjectSession`] together with its resolved asset
/// base directory and optional [`TempExtractGuard`] cleanup handle.
pub struct OpenedProjectSession {
    pub session: ProjectSession,
    pub dir: Option<PathBuf>,
    pub guard: Option<TempExtractGuard>,
}

impl OpenedProjectSession {
    /// Returns the resolved base directory for loading project-relative CAD/sketch/font assets.
    #[inline]
    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }
}

/// Single authoritative session owner pairing a private [`ProjectDocument`] with [`UndoHistory`].
///
/// Mutating commands go through [`Self::execute`], which validates every precondition before
/// recording an Undo snapshot or mutating `self.doc`. Unmigrated domains can temporarily use the
/// explicitly named `legacy_*_mut()` bridge methods, which are mechanically ratcheted down across
/// migration phases.
#[derive(Debug, Clone)]
pub struct ProjectSession {
    doc: ProjectDocument,
    history: UndoHistory,
}

fn validate_positive_dim(val: f64, label: &str) -> Result<(), CommandError> {
    if !val.is_finite() || val <= 0.0 {
        return Err(CommandError::InvalidStockConfig {
            reason: format!("{label} must be finite and > 0 mm"),
        });
    }
    Ok(())
}

impl ProjectSession {
    /// Creates a new session with the default `100`-step [`UndoHistory`].
    pub fn new(doc: ProjectDocument) -> Self {
        Self {
            doc,
            history: UndoHistory::default(),
        }
    }

    /// Creates a new session with a bounded [`UndoHistory`] of `max_depth` steps.
    pub fn with_history_depth(doc: ProjectDocument, max_depth: usize) -> Self {
        Self {
            doc,
            history: UndoHistory::new(max_depth),
        }
    }

    /// Creates a session from an existing [`ProjectDocument`] and [`UndoHistory`].
    pub fn from_parts(doc: ProjectDocument, history: UndoHistory) -> Self {
        Self { doc, history }
    }

    /// Consumes the session and returns both the owned [`ProjectDocument`] and [`UndoHistory`].
    pub fn into_parts(self) -> (ProjectDocument, UndoHistory) {
        (self.doc, self.history)
    }

    /// Consumes the session and returns the owned [`ProjectDocument`] (e.g., for CLI save/export).
    pub fn into_document(self) -> ProjectDocument {
        self.doc
    }

    /// Validates `spec` and constructs a canonical new 3D or Pure-2D [`ProjectSession`] with
    /// machine defaults (`apply_machine_defaults(&machine, true)`), deterministic starter tools,
    /// and non-overridden fixed-box or cylindrical stock alignment.
    pub fn create_new(spec: NewProjectSpec) -> Result<Self, CommandError> {
        let name = validate_trimmed_name(&spec.name, "project")?;

        let resolved_machine: Option<MachineDefinition> = match spec.machine_definition {
            Some(m) => Some(*m),
            None => match spec.machine_id {
                Some(raw_id) => {
                    let trimmed = raw_id.trim();
                    if trimmed.is_empty() {
                        return Err(CommandError::UnknownMachine { machine_id: raw_id });
                    }
                    let m =
                        resolve_machine_definition_in(trimmed, None, spec.config_dir.as_deref())
                            .map_err(|_| CommandError::UnknownMachine {
                                machine_id: trimmed.to_string(),
                            })?;
                    Some(m)
                }
                None => None,
            },
        };

        if let Some(ref mat) = spec.workpiece_material
            && mat.material_id.trim().is_empty()
        {
            return Err(CommandError::InvalidProperty {
                field: "workpiece_material.material_id",
                reason: "material_id must not be empty".to_string(),
            });
        }

        let starter_tools: Vec<Tool> = match spec.starter_tools {
            Some(tools) => tools,
            None => match &resolved_machine {
                Some(m) if !m.tools.is_empty() => m.tools.clone(),
                _ => default_starter_tool_library().tools,
            },
        };

        let mut doc = if spec.pure_2d {
            let sheet_z = spec.pure_2d_sheet_thickness_mm.unwrap_or(12.0);
            validate_positive_dim(sheet_z, "sheet_thickness_mm")?;
            ProjectDocument::new_pure_2d_sheet(&name, sheet_z, spec.display_units, &starter_tools)
        } else {
            let mut p = ProjectDocument::new(&name);
            p.display_units = spec.display_units;
            for tool in &starter_tools {
                p.ensure_tool_embedded(tool);
            }
            p
        };

        let is_cylindrical = matches!(spec.stock, Some(NewProjectStockSpec::FixedCylinder { .. }));
        let machine_rotary = resolved_machine.as_ref().and_then(|m| m.rotary.as_ref());
        let should_enable_rotary =
            spec.enable_rotary || (is_cylindrical && machine_rotary.is_some());

        let (default_rotary_axis, default_stock_axis) = match machine_rotary {
            Some(rot) if rot.axis.trim().eq_ignore_ascii_case("B") => {
                (RotaryAxisKind::YAxis, StockAxis::Y)
            }
            Some(_) => (RotaryAxisKind::XAxis, StockAxis::X),
            None => (RotaryAxisKind::XAxis, StockAxis::Z),
        };

        if let Some(stock_spec) = spec.stock {
            match stock_spec {
                NewProjectStockSpec::FixedBox {
                    width_x_mm,
                    depth_y_mm,
                    height_z_mm,
                    z_align,
                } => {
                    validate_positive_dim(width_x_mm, "width_x_mm")?;
                    validate_positive_dim(depth_y_mm, "depth_y_mm")?;
                    validate_positive_dim(height_z_mm, "height_z_mm")?;
                    let effective_z_align = z_align.unwrap_or_else(|| {
                        if spec.pure_2d {
                            FixedBoxZAlign::OffsetFromTop {
                                top_allowance: ParamLength::from_mm(0.0),
                            }
                        } else {
                            FixedBoxZAlign::default()
                        }
                    });
                    if let Some(setup) = doc.setups.first_mut() {
                        setup.stock = StockConfig::FixedBox {
                            width_x: ParamLength::from_mm(width_x_mm),
                            depth_y: ParamLength::from_mm(depth_y_mm),
                            height_z: ParamLength::from_mm(height_z_mm),
                            xy_align: FixedBoxXyAlign::CenterXy,
                            z_align: effective_z_align,
                        };
                        if spec.pure_2d {
                            setup.wcs.origin = WcsOriginMode::StockBoxPoint {
                                anchor: BoxAnchor27::TOP_FRONT_LEFT,
                            };
                        }
                    }
                }
                NewProjectStockSpec::FixedCylinder {
                    diameter_mm,
                    length_mm,
                    axis,
                } => {
                    validate_positive_dim(diameter_mm, "diameter_mm")?;
                    validate_positive_dim(length_mm, "length_mm")?;
                    if let Some(setup) = doc.setups.first_mut() {
                        setup.stock = StockConfig::FixedCylinder {
                            axis: axis.unwrap_or(default_stock_axis),
                            diameter: ParamLength::from_mm(diameter_mm),
                            length: ParamLength::from_mm(length_mm),
                            axial_top_offset: ParamLength::from_mm(0.0),
                        };
                    }
                }
                NewProjectStockSpec::Custom(stock_cfg) => {
                    if let Some(setup) = doc.setups.first_mut() {
                        setup.stock = stock_cfg;
                    }
                }
            }
        }

        if should_enable_rotary && let Some(setup) = doc.setups.first_mut() {
            setup.rotary.mode = RotaryDriveMode::Indexed3Plus1;
            setup.rotary.axis = default_rotary_axis;
        }

        if let Some(ref machine) = resolved_machine {
            doc.apply_machine_defaults(machine, true);
        }
        if let Some(mat) = spec.workpiece_material {
            doc.workpiece_material = Some(mat);
        }
        doc.sort_tools_deterministically();

        Ok(Self::new(doc))
    }

    /// Constructs a canonical 3D mesh-backed [`ProjectSession`] with optional target machine
    /// defaults applied and validated transform bounds.
    pub fn from_mesh(
        name: impl Into<String>,
        model: ModelEntry,
        tools: &[Tool],
        machine: Option<&MachineDefinition>,
    ) -> Result<Self, CommandError> {
        let name = validate_trimmed_name(&name.into(), "project")?;
        validate_model_transform(&model.transform)?;
        let effective_tools: Vec<Tool> = if !tools.is_empty() {
            tools.to_vec()
        } else if let Some(m) = machine
            && !m.tools.is_empty()
        {
            m.tools.clone()
        } else {
            default_starter_tool_library().tools
        };
        let mut doc = ProjectDocument::new_from_mesh(name, model, &effective_tools);
        if let Some(m) = machine {
            doc.apply_machine_defaults(m, true);
        }
        doc.sort_tools_deterministically();
        Ok(Self::new(doc))
    }

    /// Constructs a [`ProjectSession`] from a sample [`ProjectDocument`], optionally applying
    /// `machine` defaults and sorting embedded tools deterministically.
    pub fn from_sample(
        mut doc: ProjectDocument,
        machine: Option<&MachineDefinition>,
        sync_setups: bool,
    ) -> Self {
        if let Some(m) = machine {
            doc.apply_machine_defaults(m, sync_setups);
        }
        doc.sort_tools_deterministically();
        Self::new(doc)
    }

    /// Loads a `.chip.toml` project file from `path` into a fresh [`ProjectSession`].
    pub fn open_from_path(path: &Path) -> Result<Self, ProjectIoError> {
        ProjectDocument::load_from_path(path).map(Self::new)
    }

    /// Loads either a plain `.chip.toml` file or a portable `.chipz` bundle into an
    /// [`OpenedProjectSession`] holding the session, normalized asset directory, and optional
    /// temporary extraction [`TempExtractGuard`].
    pub fn open_or_chipz(path: &Path) -> Result<OpenedProjectSession, String> {
        let loaded = load_project_or_chipz(path)?;
        let dir = loaded.dir.map(|d| {
            if d.as_os_str().is_empty() {
                PathBuf::from(".")
            } else {
                d
            }
        });
        Ok(OpenedProjectSession {
            session: Self::new(loaded.proj),
            dir,
            guard: loaded._guard,
        })
    }

    /// Bumps `schema_version` to [`ProjectDocument::CURRENT_SCHEMA_VERSION`], sorts tools
    /// deterministically, normalizes model/sketch/custom-font paths relative to `dest.parent()`,
    /// and writes the `.chip.toml` file atomically without recording any Undo snapshot.
    pub fn save_to_path(
        &mut self,
        dest: &Path,
        old_project_dir: Option<&Path>,
    ) -> Result<(), ProjectIoError> {
        let mut normalized = self.doc.clone();
        normalized.schema_version = ProjectDocument::CURRENT_SCHEMA_VERSION;
        normalized.sort_tools_deterministically();
        normalize_project_paths_for_save(&mut normalized, old_project_dir, dest.parent());
        normalized.save_to_path(dest)?;
        self.doc = normalized;
        Ok(())
    }

    /// Atomically replaces the owned [`ProjectDocument`] and clears all Undo/Redo history.
    pub fn replace_document(&mut self, doc: ProjectDocument) {
        self.doc = doc;
        self.history.clear();
    }

    /// Atomically replaces both the owned [`ProjectDocument`] and [`UndoHistory`].
    pub fn replace_document_with_history(&mut self, doc: ProjectDocument, history: UndoHistory) {
        self.doc = doc;
        self.history = history;
    }

    /// Returns a read-only reference to the owned [`ProjectDocument`].
    #[inline]
    pub fn doc(&self) -> &ProjectDocument {
        &self.doc
    }

    /// Executes a typed read-only measurement or inspection [`ProjectQuery`] against the owned
    /// document and caller-supplied transient runtime [`QueryContext`].
    pub fn query(
        &self,
        query: ProjectQuery,
        ctx: &QueryContext<'_>,
    ) -> Result<QueryOutcome, QueryError> {
        execute_project_query(&self.doc, query, ctx)
    }

    // ── D9: Transient Runtime Status Reconciliation & Toolpath Generation ──────────────────────

    /// Reconciles every operation's transient `#[serde(skip)]` `runtime_status` against `cache`,
    /// `cad_revision`, and currently `in_flight_ops` without touching Undo history.
    pub fn reconcile_runtime_statuses(
        &mut self,
        cache: &ToolpathCache,
        cad_revision: u64,
        in_flight_ops: &HashSet<String>,
    ) {
        cache.reconcile_project_statuses(&mut self.doc, cad_revision, in_flight_ops);
    }

    /// Queues dirty (or targeted) non-suppressed operations onto `dispatcher` without recording
    /// any Undo snapshot.
    pub fn dispatch_operations(
        &mut self,
        dispatcher: &mut JobDispatcher,
        cad_doc: Arc<CadDocument>,
        cad_revision: u64,
        cache: &ToolpathCache,
        only_setup_idx: Option<usize>,
        only_op_id: Option<&str>,
    ) -> usize {
        dispatcher.dispatch_operations(
            &mut self.doc,
            cad_doc,
            cad_revision,
            cache,
            only_setup_idx,
            only_op_id,
        )
    }

    /// Drains completed/failed/cancelled worker events from `dispatcher`, updates `cache`,
    /// advances downstream Rest Machining waves, reconciles transient operation statuses, and
    /// returns human-readable activity log lines without touching Undo history.
    pub fn poll_dispatcher_events(
        &mut self,
        dispatcher: &mut JobDispatcher,
        cache: &mut ToolpathCache,
        cad_revision: u64,
    ) -> Vec<String> {
        dispatcher.poll_events(&mut self.doc, cache, cad_revision)
    }

    /// Synchronously generates all non-suppressed operations against a single `cad_doc` in
    /// topological DAG waves and reconciles transient operation statuses without touching Undo.
    pub fn generate_blocking(
        &mut self,
        cad_doc: &CadDocument,
        project_dir: Option<&Path>,
        cache: &mut ToolpathCache,
        cad_revision: u64,
    ) -> BatchGenerationReport {
        crate::dispatcher::generate_project_blocking_in_dir(
            &mut self.doc,
            cad_doc,
            project_dir,
            cache,
            cad_revision,
        )
    }

    /// Synchronously generates all non-suppressed operations across a multi-model project in
    /// topological DAG waves and reconciles transient operation statuses without touching Undo.
    pub fn generate_blocking_with_parts(
        &mut self,
        part_cads: &BTreeMap<String, CadDocument>,
        project_dir: Option<&Path>,
        cache: &mut ToolpathCache,
        cad_revision: u64,
    ) -> BatchGenerationReport {
        crate::dispatcher::generate_project_blocking_with_parts(
            &mut self.doc,
            part_cads,
            project_dir,
            cache,
            cad_revision,
        )
    }

    /// Synchronously generates operations filtered by read-only `scope` (computing transitive
    /// upstream Rest Machining and carryover-setup dependencies without mutating `op.suppressed`
    /// or touching out-of-scope operations' statuses).
    pub fn generate_blocking_with_parts_filtered(
        &mut self,
        part_cads: &BTreeMap<String, CadDocument>,
        project_dir: Option<&Path>,
        cache: &mut ToolpathCache,
        cad_revision: u64,
        scope: &GenerationScope,
    ) -> BatchGenerationReport {
        crate::dispatcher::generate_project_blocking_with_parts_filtered(
            &mut self.doc,
            part_cads,
            project_dir,
            cache,
            cad_revision,
            scope,
        )
    }

    /// Updates a single operation's transient `#[serde(skip)]` `runtime_status` without modifying
    /// serialized project data or Undo history. Returns `false` if indices are out of range.
    pub fn set_operation_runtime_status(
        &mut self,
        setup_idx: usize,
        op_idx: usize,
        status: OperationStatus,
    ) -> bool {
        let Some(op) = self
            .doc
            .setups
            .get_mut(setup_idx)
            .and_then(|s| s.operations.get_mut(op_idx))
        else {
            return false;
        };
        op.runtime_status = status;
        true
    }

    // ── Undo / Redo ────────────────────────────────────────────────────────────────────────────

    /// Returns `true` if at least one Undo snapshot is available.
    #[inline]
    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    /// Returns `true` if at least one Redo snapshot is available.
    #[inline]
    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// Returns the number of snapshots currently on the Undo stack.
    #[inline]
    pub fn undo_len(&self) -> usize {
        self.history.undo_len()
    }

    /// Returns the number of snapshots currently on the Redo stack.
    #[inline]
    pub fn redo_len(&self) -> usize {
        self.history.redo_len()
    }

    /// Returns the human-readable label of the next Undo action, if any.
    #[inline]
    pub fn peek_undo_label(&self) -> Option<&str> {
        self.history.peek_undo_label()
    }

    /// Returns the human-readable label of the next Redo action, if any.
    #[inline]
    pub fn peek_redo_label(&self) -> Option<&str> {
        self.history.peek_redo_label()
    }

    /// Undoes the most recent edit, returning its action label if an Undo entry existed.
    pub fn undo(&mut self) -> Option<String> {
        self.history.undo(&mut self.doc)
    }

    /// Redoes the most recently undone edit, returning its action label if a Redo entry existed.
    pub fn redo(&mut self) -> Option<String> {
        self.history.redo(&mut self.doc)
    }

    /// Clears both the Undo and Redo stacks without modifying the document.
    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    /// Audited transitional mutable access to [`ProjectDocument`] for domains not yet migrated to
    /// [`ProjectCommand`].
    #[inline]
    pub fn legacy_doc_mut(&mut self) -> &mut ProjectDocument {
        &mut self.doc
    }

    /// Audited transitional mutable access to [`UndoHistory`] for domains not yet migrated to
    /// [`ProjectCommand`].
    #[inline]
    pub fn legacy_history_mut(&mut self) -> &mut UndoHistory {
        &mut self.history
    }

    /// Audited transitional simultaneous mutable access to [`ProjectDocument`] and [`UndoHistory`]
    /// for legacy UI panels that borrow both during the piecewise migration.
    #[inline]
    pub fn legacy_doc_and_history_mut(&mut self) -> (&mut ProjectDocument, &mut UndoHistory) {
        (&mut self.doc, &mut self.history)
    }

    /// Validates and executes `cmd` atomically against the owned document and Undo history using
    /// an empty [`QueryContext`].
    ///
    /// - Failed commands return [`Err`] without modifying `self.doc` or pushing any Undo snapshot.
    /// - True no-op commands return [`Ok`] with `changed: false` and record zero Undo snapshots.
    pub fn execute(&mut self, cmd: ProjectCommand) -> Result<CommandOutcome, CommandError> {
        self.execute_with_context(cmd, &QueryContext::empty())
    }

    /// Validates and executes `cmd` atomically against the owned document, Undo history, and
    /// caller-supplied borrowed runtime [`QueryContext`] (e.g., loaded `CadDocument`s for
    /// workholding wizards, part placement grounding, patterns, 2D sheet nesting, and associative
    /// CAD reload).
    ///
    /// Keeping runtime CAD assets in `ctx` allows [`ProjectCommand`] to remain 100% serializable
    /// without embedding heavy geometry blobs.
    pub fn execute_with_context(
        &mut self,
        cmd: ProjectCommand,
        ctx: &QueryContext<'_>,
    ) -> Result<CommandOutcome, CommandError> {
        execute_project_command(&mut self.doc, &mut self.history, cmd, ctx)
    }
}
