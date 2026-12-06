//! Shared starter-project, stock configuration, and operation builders reused across
//! `driver/` and `steps/`.

use chip_cad::CadDocument;
use chip_cam::{
    BoxAnchor27, FacingParams, FixedBoxXyAlign, FixedBoxZAlign, HeightReference, HeightSpec,
    Operation, OperationKind, OperationStatus, Setup, StockAxis, StockConfig, StrategyParams,
    WcsOriginMode,
};
use chip_machines::builtin_carvera_machine;
use chip_math::ParamLength;
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};
use chip_sketch::SketchLayer;
use chip_tools::{
    ALUMINUM_6063_T5_ID, ProjectMaterialSelection, Tool, ToolId, default_starter_tool_library,
};

use crate::{
    builders::geometry::{build_block_step_and_doc, build_block_step_and_doc_named},
    registry::StepError,
    world::BddWorld,
};

// ── 1. Stock Configuration Helpers ───────────────────────────────────────────────────────────────

/// Builds a symmetric-XY [`StockConfig::RelativeBox`] with an explicit `sheet_thickness_z`.
#[must_use]
pub fn relative_box_stock_with_sheet(
    margin_xy: f64,
    margin_top: f64,
    margin_bot: f64,
    sheet_thickness_z: f64,
) -> StockConfig {
    StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(margin_xy),
        side_neg_x: ParamLength::from_mm(margin_xy),
        side_pos_y: ParamLength::from_mm(margin_xy),
        side_neg_y: ParamLength::from_mm(margin_xy),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(margin_top),
        bottom_offset_z: ParamLength::from_mm(margin_bot),
        sheet_thickness_z: ParamLength::from_mm(sheet_thickness_z),
        round_increment_mm: None,
    }
}

/// Builds a symmetric-XY [`StockConfig::RelativeBox`] (default `sheet_thickness_z = 12.0 mm`).
#[must_use]
pub fn relative_box_stock(margin_xy: f64, margin_top: f64, margin_bot: f64) -> StockConfig {
    relative_box_stock_with_sheet(margin_xy, margin_top, margin_bot, 12.0)
}

/// Builds a center-XY [`StockConfig::FixedBox`] with the given dimensions and top allowance.
#[must_use]
pub fn fixed_box_stock(
    width_x: f64,
    depth_y: f64,
    height_z: f64,
    top_allowance_z: f64,
) -> StockConfig {
    StockConfig::FixedBox {
        width_x: ParamLength::from_mm(width_x),
        depth_y: ParamLength::from_mm(depth_y),
        height_z: ParamLength::from_mm(height_z),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(top_allowance_z),
        },
    }
}

/// Builds a [`StockConfig::FixedCylinder`] along `axis` with the given diameter, length, and
/// axial top offset.
#[must_use]
pub fn fixed_cylinder_stock(
    axis: StockAxis,
    diameter: f64,
    length: f64,
    axial_top_offset: f64,
) -> StockConfig {
    StockConfig::FixedCylinder {
        axis,
        diameter: ParamLength::from_mm(diameter),
        length: ParamLength::from_mm(length),
        axial_top_offset: ParamLength::from_mm(axial_top_offset),
    }
}

// ── 2. Operation Builders ────────────────────────────────────────────────────────────────────────

/// Builds a [`OperationKind::Facing`] operation from `StockTop(0)` down to `ModelTop(0)` with the
/// specified `tool_id`, `max_stepdown`, and `stepover`.
#[must_use]
pub fn facing_op(id: &str, name: &str, tool_id: ToolId, stepdown: f64, stepover: f64) -> Operation {
    let mut op = Operation::new(id, name, OperationKind::Facing);
    op.tool_id = Some(tool_id);
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.passes.max_stepdown = ParamLength::from_mm(stepdown);
    op.strategy = Some(StrategyParams::Facing(FacingParams {
        stepover: ParamLength::from_mm(stepover),
        ..FacingParams::default()
    }));
    op
}

/// Builds a [`OperationKind::Pocket2D`] operation assigned to `tool_id`.
#[must_use]
pub fn pocket_op(id: &str, name: &str, tool_id: ToolId) -> Operation {
    let mut op = Operation::new(id, name, OperationKind::Pocket2D);
    op.tool_id = Some(tool_id);
    op
}

/// Builds a [`OperationKind::Contour2D`] operation assigned to `tool_id`.
#[must_use]
pub fn contour_op(id: &str, name: &str, tool_id: ToolId) -> Operation {
    let mut op = Operation::new(id, name, OperationKind::Contour2D);
    op.tool_id = Some(tool_id);
    op
}

/// Builds a [`OperationKind::Adaptive3D`] roughing operation assigned to `tool_id` with
/// `max_stepdown` configured.
#[must_use]
pub fn adaptive_3d_op(id: &str, name: &str, tool_id: ToolId, stepdown: f64) -> Operation {
    let mut op = Operation::new(id, name, OperationKind::Adaptive3D);
    op.tool_id = Some(tool_id);
    op.passes.max_stepdown = ParamLength::from_mm(stepdown);
    op
}

// ── 3. Fluent ProjectBuilder ─────────────────────────────────────────────────────────────────────

/// Fluent builder for constructing single- or multi-setup [`ProjectDocument`] fixtures cleanly.
pub struct ProjectBuilder {
    project: ProjectDocument,
}

impl ProjectBuilder {
    /// Creates a new builder starting from `ProjectDocument::new(name)`.
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self {
            project: ProjectDocument::new(name),
        }
    }

    /// Sets the project's active machine ID.
    #[must_use]
    pub fn machine_id(mut self, machine_id: impl Into<String>) -> Self {
        self.project.machine_id = Some(machine_id.into());
        self
    }

    /// Sets the project's built-in workpiece material selection.
    #[must_use]
    pub fn builtin_material(mut self, material_id: &str) -> Self {
        self.project.workpiece_material = Some(ProjectMaterialSelection::builtin(material_id));
        self
    }

    /// Embeds all tools from [`default_starter_tool_library`].
    #[must_use]
    pub fn with_starter_tools(mut self) -> Self {
        for t in &default_starter_tool_library().tools {
            self.project.ensure_tool_embedded(t);
        }
        self
    }

    /// Embeds a single [`Tool`] into the project.
    #[must_use]
    pub fn with_tool(mut self, tool: &Tool) -> Self {
        self.project.ensure_tool_embedded(tool);
        self
    }

    /// Appends a [`ModelEntry`] computed from `bytes`.
    #[must_use]
    pub fn with_model_bytes(mut self, model_id: &str, filename: &str, bytes: &[u8]) -> Self {
        let sha = compute_sha256_hex(bytes);
        self.project
            .models
            .push(ModelEntry::new(model_id, filename, &sha));
        self
    }

    /// Configures Setup 0's stock.
    #[must_use]
    pub fn with_setup_stock(mut self, stock: StockConfig) -> Self {
        if let Some(setup) = self.project.setups.first_mut() {
            setup.stock = stock;
        }
        self
    }

    /// Configures Setup 0's WCS origin.
    #[must_use]
    pub fn with_setup_wcs_origin(mut self, origin: WcsOriginMode) -> Self {
        if let Some(setup) = self.project.setups.first_mut() {
            setup.wcs.origin = origin;
        }
        self
    }

    /// Appends an [`Operation`] to Setup 0.
    #[must_use]
    pub fn with_operation(mut self, op: Operation) -> Self {
        if let Some(setup) = self.project.setups.first_mut() {
            setup.operations.push(op);
        }
        self
    }

    /// Consumes the builder and returns the configured [`ProjectDocument`].
    #[must_use]
    pub fn build(self) -> ProjectDocument {
        self.project
    }
}

// ── 4. Starter Plate & Single-Setup Project Helpers ──────────────────────────────────────────────

/// Builds a parametric rectangular plate STEP (`lx × ly × lz`), parses its [`CadDocument`],
/// embeds the starter tool library, and attaches the model to Setup 1.
pub fn build_plate_project_and_doc_named(
    project_name: &str,
    model_filename: &str,
    lx: f64,
    ly: f64,
    lz: f64,
) -> Result<(ProjectDocument, CadDocument, Vec<u8>), StepError> {
    let (step, doc) = build_block_step_and_doc_named(model_filename, lx, ly, lz)?;
    let project = ProjectBuilder::new(project_name)
        .with_model_bytes("part_model_1", model_filename, step.as_bytes())
        .with_starter_tools()
        .build();
    Ok((project, doc, step.into_bytes()))
}

/// Builds a parametric rectangular plate project + [`CadDocument`] + STEP bytes using the default
/// `"part.step"` model filename.
pub fn build_plate_project_and_doc(
    name: &str,
    lx: f64,
    ly: f64,
    lz: f64,
) -> Result<(ProjectDocument, CadDocument, Vec<u8>), StepError> {
    let (step, doc) = build_block_step_and_doc(lx, ly, lz)?;
    let project = ProjectBuilder::new(name)
        .with_model_bytes("model_part", "part.step", step.as_bytes())
        .with_starter_tools()
        .build();
    Ok((project, doc, step.into_bytes()))
}

/// Builds a parametric plate project + [`CadDocument`] + STEP bytes with Setup 0 WCS anchored at
/// [`BoxAnchor27::TOP_CENTER`] and a symmetric-XY relative-box stock.
pub fn build_plate_project_with_stock(
    project_name: &str,
    model_filename: &str,
    size_xyz: [f64; 3],
    xy_margin: f64,
    top_extra: f64,
    bottom_extra: f64,
) -> Result<(ProjectDocument, CadDocument, Vec<u8>), StepError> {
    let [lx, ly, lz] = size_xyz;
    let (mut project, doc, step_bytes) =
        build_plate_project_and_doc_named(project_name, model_filename, lx, ly, lz)?;
    project.setups[0].wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    project.setups[0].stock = relative_box_stock_with_sheet(
        xy_margin,
        top_extra,
        bottom_extra,
        lz + top_extra + bottom_extra,
    );
    Ok((project, doc, step_bytes))
}

/// Builds a [`ProjectDocument`] bound to `model_file`/`bytes` with a single `setup`, and
/// registers the model bytes on `world.primary_model_bytes`.
#[must_use]
pub fn project_with_model(
    world: &mut BddWorld,
    name: &str,
    model_file: &str,
    bytes: &[u8],
    setup: Setup,
) -> ProjectDocument {
    let mut project = ProjectDocument::new(name);
    let sha = compute_sha256_hex(bytes);
    project
        .models
        .push(ModelEntry::new("model_1", model_file, &sha));
    world.set_primary_model_bytes(model_file, bytes.to_vec());
    project.setups = vec![setup];
    project
}

/// Builds a standalone single-setup [`ProjectDocument`] with optional model entry, sketches,
/// embedded tools, and operations.
#[must_use]
pub fn make_single_setup_project(
    name: &str,
    model_file: Option<(&str, &[u8])>,
    setup: Setup,
    sketches: Vec<SketchLayer>,
    tools: Vec<Tool>,
    ops: Vec<Operation>,
) -> ProjectDocument {
    let mut project = ProjectDocument::new(name);
    if let Some((fname, bytes)) = model_file {
        let sha = compute_sha256_hex(bytes);
        project.models.push(ModelEntry::new("model_1", fname, &sha));
    }
    for t in &tools {
        project.ensure_tool_embedded(t);
    }
    let mut s = setup;
    s.operations = ops;
    project.setups = vec![s];
    project.sketches = sketches;
    project
}

/// Builds the 2-operation `"6063 Extrusion Bracket"` preset-matching fixture shared across
/// `InProcessDriver`, `CliDriver`, and `GuiDriver` material workflow tests.
pub fn build_extrusion_bracket_preset_project(
    expected_doc_rpm: f64,
    expected_doc_feed: f64,
    mark_clean: bool,
) -> Result<ProjectDocument, StepError> {
    let carvera = builtin_carvera_machine();
    let t1 = carvera
        .tools
        .iter()
        .find(|t| t.tool_number == 1)
        .ok_or_else(|| StepError::Execution("carvera T1 missing".to_string()))?;
    let t2 = carvera
        .tools
        .iter()
        .find(|t| t.tool_number == 2)
        .ok_or_else(|| StepError::Execution("carvera T2 missing".to_string()))?;

    let mut dop1 = pocket_op("op1", "Pocket 1", t1.id.clone());
    dop1.preset_id = Some("carvera_atc_al6061".to_string());
    dop1.feed_overrides.spindle_rpm = Some(expected_doc_rpm);
    dop1.feed_overrides.cutting_feed_mm_min = Some(expected_doc_feed);
    if mark_clean {
        dop1.runtime_status = OperationStatus::Clean;
    }

    let mut dop2 = contour_op("op2", "Contour 1", t2.id.clone());
    dop2.preset_id = Some("carvera_atc_al6063_deep".to_string());
    if mark_clean {
        dop2.runtime_status = OperationStatus::Clean;
    }

    Ok(ProjectBuilder::new("6063 Extrusion Bracket")
        .builtin_material(ALUMINUM_6063_T5_ID)
        .with_tool(t1)
        .with_tool(t2)
        .with_operation(dop1)
        .with_operation(dop2)
        .build())
}
