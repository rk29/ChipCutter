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
    BoxAnchor27, CamError, ExtractedSelectionSummary, FixedBoxXyAlign, FixedBoxZAlign, FixtureKind,
    GeneratedToolpath, GeometrySelectionItem, OperationStatus, ReachAnalysisResult, RotaryAxisKind,
    RotaryDriveMode, StockAxis, StockConfig, WcsOriginMode, analyze_machinability_reach,
    extract_selection_features_with_sketches, resolve_setup_fixtures,
    resolve_sketch_world_frame_with_doc,
};
use chip_machines::{MachineDefinition, resolve_machine_definition_in};
use chip_math::{Aabb2, DVec2, DVec3, DisplayUnit, ParamLength, RigidFrame3};
use chip_sim::{
    MachineKinematicsConfig, SetupSimulationInput, SetupSimulationResult, SimComputeBackendChoice,
    SimEngineKind, SimOperationInput, SimResolution, SimVerificationConfig, TriDexelStock,
    extract_tridexel_target_from_cad, run_setup_simulation, stock_shape_spec_from_cam,
};
use chip_tools::{ProjectMaterialSelection, Tool, default_starter_tool_library};
use serde::{Deserialize, Serialize};

use crate::{
    bundle::{TempExtractGuard, load_project_or_chipz},
    cache::ToolpathCache,
    commands::{execute_project_command, models::validate_model_transform, validate_trimmed_name},
    dispatcher::{BatchGenerationReport, GenerationScope, JobDispatcher},
    document::{ModelEntry, ProjectDocument},
    history::UndoHistory,
    pipeline::{collect_ready_setup_operations, resolve_setup_kinematics},
    query::{
        ProjectQuery, QueryContext, QueryError, QueryOutcome, execute_project_query, get_setup,
        resolve_effective_cad_for_setup,
    },
    toml_io::{ProjectIoError, normalize_project_paths_for_save},
};

pub use crate::commands::{
    CommandError, CommandOutcome, LayFlatTarget, ModelPosePatch, PartPosePatch, ProjectCommand,
    SelectionEditMode, SelectionTarget, SketchEntityInsert, SwapToolChoice,
    UpdateProjectPropertiesBuilder,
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
    /// Optional explicit relative external `.machine.toml` path (mutually exclusive with
    /// `machine_id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine_file: Option<String>,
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
            machine_file: None,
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

/// Read-only Setup-resolved 2D sketch frame and region bounds readout returned by
/// [`ProjectSession::extract_setup_sketch_regions`].
#[derive(Debug, Clone, PartialEq)]
pub struct SetupSketchRegionsReadout {
    /// Resolved Setup WCS frame (`local` = Setup WCS, `world` = CAD world).
    pub setup_wcs_frame: RigidFrame3,
    /// Resolved Sketch world frame (`local` = Sketch XY, `world` = CAD world).
    pub sketch_world_frame: RigidFrame3,
    /// Number of closed 2D regions currently built on the sketch.
    pub region_count: usize,
    /// Union XY bounding box `(min_xy, max_xy)` of all closed sketch regions in Sketch local
    /// coordinates (`mm`).
    pub regions_bounds_local_xy_mm: Option<([f64; 2], [f64; 2])>,
    /// Union XY bounding box `(min_xy, max_xy)` of all closed sketch regions projected into Setup
    /// WCS coordinates (`mm`).
    pub regions_bounds_wcs_xy_mm: Option<([f64; 2], [f64; 2])>,
}

/// Request options for read-only override simulation via
/// [`ProjectSession::simulate_setup_with_overrides`].
#[derive(Clone, Copy)]
pub struct SetupSimOverrideRequest<'a> {
    pub setup_idx: usize,
    pub resolution: SimResolution,
    pub engine: SimEngineKind,
    pub backend_choice: SimComputeBackendChoice,
    pub verify_config: SimVerificationConfig,
    pub evaluate_surface_finish: bool,
    /// Optional kinematics override (`None` resolves canonically via `resolve_setup_kinematics`).
    pub kinematics: Option<MachineKinematicsConfig>,
    /// Optional synthetic `(op_id, toolpath)` overrides replacing cached operation toolpaths.
    pub cl_override: Option<&'a [(String, GeneratedToolpath)]>,
    /// When `true`, initializes a `TriDexel` starting stock directly from the target CAD part
    /// solid instead of the raw setup stock box/cylinder.
    pub initial_stock_from_part: bool,
}

impl<'a> SetupSimOverrideRequest<'a> {
    /// Creates a [`SetupSimOverrideRequest`] with `Standard` resolution, `Heightmap` engine,
    /// `Cpu` backend, and default verification tolerances.
    pub fn new(setup_idx: usize) -> Self {
        Self {
            setup_idx,
            resolution: SimResolution::Standard,
            engine: SimEngineKind::Heightmap,
            backend_choice: SimComputeBackendChoice::Cpu,
            verify_config: SimVerificationConfig::default(),
            evaluate_surface_finish: false,
            kinematics: None,
            cl_override: None,
            initial_stock_from_part: false,
        }
    }
}

/// Single authoritative session owner pairing a private [`ProjectDocument`] with [`UndoHistory`].
///
/// All mutating project operations execute through [`Self::execute`] / [`Self::execute_with_context`]
/// or the canonical D8/D9 lifecycle, persistence, and runtime-status methods on [`ProjectSession`],
/// enforcing identical validation, invalidation, path normalization, and atomic Undo/Redo snapshots
/// across desktop GUI, CLI, and MCP with zero raw mutable document escape hatches.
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

        let explicit_machine_ref = chip_tools::MachineRef::from_raw_fields(
            spec.machine_id.as_deref(),
            spec.machine_file.as_deref(),
        )?;
        let resolved_machine: Option<MachineDefinition> = match spec.machine_definition {
            Some(m) => Some(*m),
            None => match &explicit_machine_ref {
                Some(chip_tools::MachineRef::PresetId(id)) => {
                    let m = resolve_machine_definition_in(id, None, spec.config_dir.as_deref())
                        .map_err(|_| CommandError::UnknownMachine {
                            machine_id: id.clone(),
                        })?;
                    Some(m)
                }
                Some(mref @ chip_tools::MachineRef::File(_)) => {
                    let rm = crate::profile_resolution::resolve_machine_ref_in(
                        mref, None, None, false,
                    )
                    .map_err(|e| match e {
                        crate::profile_resolution::ProfileResolutionError::ProfileRef(pr) => {
                            CommandError::ProfileRef(pr)
                        }
                        crate::profile_resolution::ProfileResolutionError::MissingExternalProfileFile {
                            kind,
                            path,
                            ..
                        } => CommandError::MissingExternalProfileFile { kind, path },
                        other => CommandError::InvalidProperty {
                            field: "machine_file",
                            reason: other.to_string(),
                        },
                    })?;
                    Some(rm.machine)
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
            let mref = explicit_machine_ref
                .unwrap_or_else(|| chip_tools::MachineRef::PresetId(machine.id.clone()));
            doc.apply_machine_defaults_with_ref(machine, mref, true);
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

    // ── Read-Only Setup Analysis, Feature Extraction, & Override Simulation Helpers ────────────

    /// Resolves `setup_idx` read-only against `ctx` and runs `chip_cam::analyze_machinability_reach`
    /// for `tool` without mutating the document or Undo history.
    pub fn analyze_setup_reach(
        &self,
        setup_idx: usize,
        tool: &Tool,
        ctx: &QueryContext<'_>,
    ) -> Result<ReachAnalysisResult, QueryError> {
        let setup = get_setup(&self.doc, setup_idx)?;
        let cad = resolve_effective_cad_for_setup(&self.doc, setup_idx, ctx);
        let resolved = setup
            .resolve_with_sketches(&cad, &self.doc.sketches, self.doc.display_units)
            .map_err(|e| QueryError::SetupResolutionFailed {
                setup_id: setup.id.clone(),
                reason: e.to_string(),
            })?;
        Ok(analyze_machinability_reach(
            &cad,
            &self.doc.sketches,
            setup,
            &resolved,
            tool,
        ))
    }

    /// Resolves `setup_idx` read-only against `ctx` and extracts 2.5D CAM features for explicit
    /// `selections` without mutating the document or Undo history.
    pub fn extract_selection_features(
        &self,
        setup_idx: usize,
        selections: &[GeometrySelectionItem],
        ctx: &QueryContext<'_>,
    ) -> Result<Result<ExtractedSelectionSummary, CamError>, QueryError> {
        let setup = get_setup(&self.doc, setup_idx)?;
        let cad = resolve_effective_cad_for_setup(&self.doc, setup_idx, ctx);
        let resolved = setup
            .resolve_with_sketches(&cad, &self.doc.sketches, self.doc.display_units)
            .map_err(|e| QueryError::SetupResolutionFailed {
                setup_id: setup.id.clone(),
                reason: e.to_string(),
            })?;
        Ok(extract_selection_features_with_sketches(
            &cad,
            &self.doc.sketches,
            &resolved,
            selections,
        ))
    }

    /// Resolves `setup_idx` read-only against `ctx` and extracts 2.5D CAM features for the
    /// configured selections of operation `op_idx` without mutating the document or Undo history.
    pub fn extract_operation_selection_features(
        &self,
        setup_idx: usize,
        op_idx: usize,
        ctx: &QueryContext<'_>,
    ) -> Result<Result<ExtractedSelectionSummary, CamError>, QueryError> {
        let setup = get_setup(&self.doc, setup_idx)?;
        let op_count = setup.operations.len();
        let op = setup
            .operations
            .get(op_idx)
            .ok_or(QueryError::OperationOutOfRange {
                setup_idx,
                op_idx,
                op_count,
            })?;
        self.extract_selection_features(setup_idx, &op.selections, ctx)
    }

    /// Resolves `setup_idx` and `sketch_id` read-only against `ctx`, returning the Setup WCS
    /// frame, the Sketch world frame, and the exact union XY bounds of closed sketch regions in
    /// both Sketch local and Setup WCS coordinates without mutating the document or Undo history.
    pub fn extract_setup_sketch_regions(
        &self,
        setup_idx: usize,
        sketch_id: &str,
        ctx: &QueryContext<'_>,
    ) -> Result<SetupSketchRegionsReadout, QueryError> {
        let setup = get_setup(&self.doc, setup_idx)?;
        let sketch = self
            .doc
            .sketches
            .iter()
            .find(|s| s.id == sketch_id)
            .ok_or_else(|| QueryError::SketchNotFound {
                sketch_id: sketch_id.to_string(),
            })?;
        let cad = resolve_effective_cad_for_setup(&self.doc, setup_idx, ctx);
        let resolved = setup
            .resolve_with_sketches(&cad, &self.doc.sketches, self.doc.display_units)
            .map_err(|e| QueryError::SetupResolutionFailed {
                setup_id: setup.id.clone(),
                reason: e.to_string(),
            })?;
        let sketch_world_frame = resolve_sketch_world_frame_with_doc(&cad, sketch, &resolved);

        let mut local_acc = Aabb2::EMPTY;
        let mut wcs_acc = Aabb2::EMPTY;
        for reg in &sketch.regions {
            let bb = reg.outer_ccw.exact_aabb();
            if !bb.is_valid() {
                continue;
            }
            local_acc = local_acc.union(&bb);
            for corner in [
                DVec3::new(bb.min.x, bb.min.y, 0.0),
                DVec3::new(bb.max.x, bb.min.y, 0.0),
                DVec3::new(bb.max.x, bb.max.y, 0.0),
                DVec3::new(bb.min.x, bb.max.y, 0.0),
            ] {
                let world_pt = sketch_world_frame.local_to_world_point(corner);
                let wcs_pt = resolved.frame.world_to_local_point(world_pt);
                wcs_acc.extend_point(DVec2::new(wcs_pt.x, wcs_pt.y));
            }
        }

        let regions_bounds_local_xy_mm = local_acc.is_valid().then_some((
            [local_acc.min.x, local_acc.min.y],
            [local_acc.max.x, local_acc.max.y],
        ));
        let regions_bounds_wcs_xy_mm = wcs_acc.is_valid().then_some((
            [wcs_acc.min.x, wcs_acc.min.y],
            [wcs_acc.max.x, wcs_acc.max.y],
        ));

        Ok(SetupSketchRegionsReadout {
            setup_wcs_frame: resolved.wcs_frame_posed(),
            sketch_world_frame,
            region_count: sketch.regions.len(),
            regions_bounds_local_xy_mm,
            regions_bounds_wcs_xy_mm,
        })
    }

    /// Runs read-only stock simulation for `req.setup_idx` with optional synthetic CL overrides,
    /// machined-part initial `TriDexel` stock, and resolved setup fixtures without mutating the
    /// document or Undo history.
    pub fn simulate_setup_with_overrides(
        &self,
        req: &SetupSimOverrideRequest<'_>,
        ctx: &QueryContext<'_>,
    ) -> Result<SetupSimulationResult, String> {
        let setup = self
            .doc
            .setups
            .get(req.setup_idx)
            .ok_or_else(|| format!("setup index {} out of range", req.setup_idx))?;
        let cad = resolve_effective_cad_for_setup(&self.doc, req.setup_idx, ctx);
        let resolved = setup
            .resolve_with_sketches(&cad, &self.doc.sketches, self.doc.display_units)
            .map_err(|e| format!("resolve setup '{}': {e}", setup.id))?;

        let fixture_docs: BTreeMap<String, CadDocument> = if setup
            .fixtures
            .iter()
            .any(|f| f.enabled && matches!(f.kind, FixtureKind::ImportedModel { .. }))
        {
            self.doc.load_fixture_cad_documents(ctx.project_dir)
        } else {
            BTreeMap::new()
        };
        let resolved_fixtures = if setup.fixtures.iter().any(|f| f.enabled) {
            resolve_setup_fixtures(setup, &resolved, self.doc.display_units, |id| {
                fixture_docs.get(id)
            })
            .map_err(|e| format!("resolve fixtures for setup '{}': {e}", setup.id))?
        } else {
            Vec::new()
        };

        let init_stock: Option<TriDexelStock> = if req.initial_stock_from_part {
            let template = TriDexelStock::from_stock_spec(
                &stock_shape_spec_from_cam(&resolved.stock),
                req.resolution,
            )
            .map_err(|e| format!("build TriDexel template: {e}"))?;
            let extracted =
                extract_tridexel_target_from_cad(&cad, &resolved, &setup.target_bodies, &template)
                    .ok_or_else(|| "extract machined part stock failed".to_string())?;
            Some(extracted)
        } else {
            None
        };

        let ready_ops = if req.cl_override.is_none() {
            ctx.toolpath_cache
                .map(|cache| {
                    collect_ready_setup_operations(
                        &self.doc,
                        req.setup_idx,
                        cache,
                        ctx.cad_revision,
                    )
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        let mut sim_ops: Vec<SimOperationInput<'_>> = Vec::new();
        if let Some(cl_ops) = req.cl_override {
            sim_ops.reserve(cl_ops.len());
            for (op_id, tp) in cl_ops {
                let op = setup
                    .operations
                    .iter()
                    .find(|o| &o.id == op_id)
                    .ok_or_else(|| {
                        format!("operation '{op_id}' not found in setup '{}'", setup.id)
                    })?;
                let tid = op
                    .tool_id
                    .as_ref()
                    .ok_or_else(|| format!("operation '{op_id}' has no tool assigned"))?;
                let tool = self
                    .doc
                    .tool(tid)
                    .or_else(|| {
                        ctx.tool_library
                            .and_then(|lib| lib.tools.iter().find(|t| &t.id == tid))
                    })
                    .ok_or_else(|| format!("tool '{}' not found in project", tid.0))?;
                sim_ops.push(SimOperationInput::from_operation(op, tool, tp));
            }
        } else if !ready_ops.is_empty() {
            sim_ops.extend(ready_ops.iter().map(|item| {
                SimOperationInput::from_operation(item.op, item.tool, item.toolpath.as_ref())
            }));
        } else if let Some(direct) = ctx.direct_toolpaths {
            for op in setup.operations.iter().filter(|o| !o.suppressed) {
                if let Some(tid) = op.tool_id.as_ref()
                    && let Some(tool) = self.doc.tool(tid).or_else(|| {
                        ctx.tool_library
                            .and_then(|lib| lib.tools.iter().find(|t| &t.id == tid))
                    })
                    && let Some(tp) = direct.get(&op.id)
                {
                    sim_ops.push(SimOperationInput::from_operation(op, tool, tp.as_ref()));
                }
            }
        }

        let material = self.doc.effective_workpiece_material();
        let mut input = SetupSimulationInput::new(&cad, &resolved, &sim_ops);
        input.target_bodies = &setup.target_bodies;
        input.fixtures = &resolved_fixtures;
        input.resolution = req.resolution;
        input.engine = if init_stock.is_some() {
            SimEngineKind::TriDexel
        } else {
            req.engine
        };
        input.backend_choice = req.backend_choice;
        input.verify_config = req.verify_config;
        input.kinematics = req
            .kinematics
            .unwrap_or_else(|| resolve_setup_kinematics(&self.doc, req.setup_idx, ctx.project_dir));
        input.initial_stock = init_stock.as_ref();
        input.evaluate_surface_finish = req.evaluate_surface_finish;
        input.workpiece_material = Some(&material);
        run_setup_simulation(&input).map_err(|e| format!("override setup simulation failed: {e}"))
    }

    /// Returns the resolved stock bottom Z coordinate (`mm`) in Setup WCS for `setup_idx` without
    /// mutating the document or Undo history.
    pub fn setup_stock_bottom_z_wcs(
        &self,
        setup_idx: usize,
        ctx: &QueryContext<'_>,
    ) -> Result<f64, QueryError> {
        let report = crate::query::setup::handle_inspect_setup(&self.doc, ctx, setup_idx)?;
        Ok(report.stock_aabb_min_wcs[2])
    }

    /// Returns the resolved stock bottom Z coordinate (`mm`) transformed into Setup-posed World
    /// coordinates for `setup_idx` without mutating the document or Undo history.
    pub fn setup_stock_bottom_z_world(
        &self,
        setup_idx: usize,
        ctx: &QueryContext<'_>,
    ) -> Result<f64, QueryError> {
        let report = crate::query::setup::handle_inspect_setup(&self.doc, ctx, setup_idx)?;
        let frame = RigidFrame3 {
            origin_mm: DVec3::from_array(report.wcs_origin_world_mm),
            x_axis: DVec3::from_array(report.wcs_x_axis),
            y_axis: DVec3::from_array(report.wcs_y_axis),
            z_axis: DVec3::from_array(report.wcs_z_axis),
        };
        Ok(frame
            .local_to_world_point(DVec3::new(0.0, 0.0, report.stock_aabb_min_wcs[2]))
            .z)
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
        match project_dir {
            Some(dir) => crate::dispatcher::generate_project_blocking_in_dir(
                &mut self.doc,
                cad_doc,
                Some(dir),
                cache,
                cad_revision,
            ),
            None => crate::dispatcher::generate_project_blocking(
                &mut self.doc,
                cad_doc,
                cache,
                cad_revision,
            ),
        }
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
