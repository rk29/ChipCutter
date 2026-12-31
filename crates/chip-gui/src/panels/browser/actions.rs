use std::path::Path;

use chip_cad::CadDocument;
use chip_cam::{
    Block123Layout, FixtureBody, FixtureKind, InceptionJawMode, Operation, OperationKind,
    ParallelsSpec, Setup, SetupBlock123Spec, VisePreset,
};
use chip_math::{DVec2, DVec3};
pub use chip_project::QuickFixturePreset;
use chip_project::{
    CommandOutcome, ModelEntry, ProjectCommand, ProjectDocument, ProjectSession, QueryContext,
    SketchEntityInsert,
};
use chip_tools::ToolId;

use crate::panels::{InspectorFocus, OperationTab, SetupTab, ViewportPickMode};

/// High-level UI actions emitted by the CAM Browser pane.
#[derive(Debug, Clone)]
pub enum BrowserAction {
    OpenProjectProperties,
    OpenToolLibrary { select_tool_id: Option<ToolId> },
    OpenStepDialog,
    AddPartModelDialog,
    OpenMeshImportModal { browse_file: bool },
    OpenVectorImportModal { browse_file: bool },
    ReloadStepModel,
    ReplaceStepDialog,
    ReloadModelById(String),
    ReplaceModelById(String),
    RemoveModel(usize),
    OpenSampleGallery,
    NewSetupXySketch,
    StartPickSketchHostFace,
    LookAtSketch(usize),
    AlignCameraToActiveSetup,
    OpenFlipJigWizard(usize),
    OpenFixturePlateWizard(usize),
    OpenSoftJawWizard(usize),
    GenerateSetup(usize),
    GenerateSingleOp { setup_idx: usize, op_id: String },
    InvalidateFrameCache,
    Log(String),
}

/// Valid 2D Sketch entity types insertable from a Sketch node's `Add Entity ->` context submenu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SketchEntityPreset {
    Rectangle,
    Circle,
    Slot,
    HexPolygon,
    BoltCircle,
    CamText,
}

impl SketchEntityPreset {
    pub const ALL: [Self; 6] = [
        Self::Rectangle,
        Self::Circle,
        Self::Slot,
        Self::HexPolygon,
        Self::BoltCircle,
        Self::CamText,
    ];

    pub const fn menu_label(self) -> &'static str {
        match self {
            Self::Rectangle => "Rectangle",
            Self::Circle => "Circle",
            Self::Slot => "Slot",
            Self::HexPolygon => "Hex / Polygon",
            Self::BoltCircle => "Bolt Circle",
            Self::CamText => "CAM Text",
        }
    }

    pub const fn spec_index(self) -> (u8, Option<&'static str>) {
        match self {
            Self::Rectangle => (0, None),
            Self::Circle => (1, None),
            Self::Slot => (2, None),
            Self::HexPolygon => (3, None),
            Self::BoltCircle => (4, Some("HOLES")),
            Self::CamText => (5, None),
        }
    }
}

/// Valid operation kinds insertable from a Setup node's categorized `Add Operation ->` submenu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddOperationPreset {
    Adaptive2D,
    Standard(OperationKind),
}

impl AddOperationPreset {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Adaptive2D => "2D Adaptive Clearing",
            Self::Standard(k) => k.label(),
        }
    }
}

/// Formats an estimated operation cycle time into a compact browser badge (`42s`, `1m12s`, `1h04m`).
pub fn format_compact_cycle_time(seconds: f64) -> String {
    if !seconds.is_finite() || seconds <= 0.0 {
        return "0s".to_string();
    }
    let total = seconds.round().max(1.0) as u64;
    if total < 60 {
        format!("{total}s")
    } else if total < 3_600 {
        format!("{}m{:02}s", total / 60, total % 60)
    } else {
        format!("{}h{:02}m", total / 3_600, (total % 3_600) / 60)
    }
}

pub(super) fn format_operation_badge(
    project: &ProjectDocument,
    op: &Operation,
    est_time_sec: Option<f64>,
) -> Option<String> {
    let primary_t = op
        .tool_id
        .as_ref()
        .and_then(|id| project.tool(id))
        .map(|t| t.tool_number);
    let clearing_t = op
        .clearing_tool_id()
        .and_then(|id| project.tool(id))
        .map(|t| t.tool_number);

    let tool_part = match (clearing_t, primary_t) {
        (Some(ct), Some(pt)) if ct != pt => Some(format!("T{ct}+T{pt}")),
        (_, Some(pt)) => Some(format!("T{pt}")),
        _ => None,
    };

    match (tool_part, est_time_sec) {
        (Some(tp), Some(sec)) => Some(format!("{tp} | {}", format_compact_cycle_time(sec))),
        (Some(tp), None) => Some(tp),
        (None, Some(sec)) => Some(format_compact_cycle_time(sec)),
        (None, None) => None,
    }
}

/// Builds a default [`FixtureBody`] for `preset` with an empty ID so [`ProjectCommand::AddFixture`]
/// allocates the canonical collision-free fixture ID.
pub(super) fn build_quick_fixture_body(setup: &Setup, preset: QuickFixturePreset) -> FixtureBody {
    let count = |pred: fn(&FixtureKind) -> bool| -> usize {
        setup.fixtures.iter().filter(|f| pred(&f.kind)).count() + 1
    };
    match preset {
        QuickFixturePreset::VisePreset(vise_preset) if vise_preset != VisePreset::Generic => {
            let n = count(|k| matches!(k, FixtureKind::ViseJaws { .. }));
            let name = if n == 1 {
                vise_preset.short_name().to_string()
            } else {
                format!("{} {n}", vise_preset.short_name())
            };
            FixtureBody::default_vise_preset(
                String::new(),
                name,
                vise_preset,
                InceptionJawMode::Serrated,
            )
        }
        QuickFixturePreset::ViseJaws | QuickFixturePreset::VisePreset(_) => {
            let n = count(|k| matches!(k, FixtureKind::ViseJaws { .. }));
            FixtureBody::default_vise(String::new(), format!("Machinist Vise {n}"))
        }
        QuickFixturePreset::VBlock => {
            let n = count(|k| matches!(k, FixtureKind::VBlock(_)));
            let name = if n == 1 {
                "Precision V-Block".to_string()
            } else {
                format!("Precision V-Block {n}")
            };
            let mut body = FixtureBody::default_vblock(String::new(), name);
            body.kind = FixtureKind::VBlock(Box::default());
            body
        }
        QuickFixturePreset::ParallelsPair => {
            let spec = ParallelsSpec::default();
            let n = count(|k| matches!(k, FixtureKind::ParallelsPair(_)));
            let name = if n == 1 {
                spec.preset.short_name().to_string()
            } else {
                format!("{} {n}", spec.preset.short_name())
            };
            let mut body = FixtureBody::default_parallels_pair(String::new(), name, spec.preset);
            body.kind = FixtureKind::ParallelsPair(Box::new(spec));
            body
        }
        QuickFixturePreset::SetupBlock123 => {
            let spec = SetupBlock123Spec::default();
            let n = count(|k| matches!(k, FixtureKind::SetupBlock123(_)));
            let base = if spec.layout == Block123Layout::RiserPair {
                "1-2-3 Setup Blocks"
            } else {
                "1-2-3 Setup Block"
            };
            let name = if n == 1 {
                base.to_string()
            } else {
                format!("{base} {n}")
            };
            let mut body = FixtureBody::default_setup_block_123(String::new(), name);
            body.kind = FixtureKind::SetupBlock123(Box::new(spec));
            body
        }
        QuickFixturePreset::ToeClamp => {
            let n = count(|k| matches!(k, FixtureKind::ToeClamp { .. }));
            let yaw = ((n - 1) % 4) as f64 * 90.0;
            FixtureBody::default_toe_clamp(
                String::new(),
                format!("Toe Clamp {n}"),
                DVec2::new(40.0, 0.0),
                yaw,
            )
        }
        QuickFixturePreset::Spoilboard => {
            FixtureBody::default_spoilboard(String::new(), "MDF Spoilboard")
        }
        QuickFixturePreset::BoxKeepOut => {
            let n = count(|k| matches!(k, FixtureKind::BoxKeepOut { .. }));
            FixtureBody::default_box_keepout(
                String::new(),
                format!("Keep-Out Box {n}"),
                DVec3::new(50.0, 0.0, 0.0),
            )
        }
        QuickFixturePreset::CylinderKeepOut => {
            let n = count(|k| matches!(k, FixtureKind::CylinderKeepOut { .. }));
            FixtureBody::default_cylinder_keepout(
                String::new(),
                format!("Keep-Out Pin {n}"),
                DVec2::new(-30.0, 30.0),
                -15.0,
                10.0,
            )
        }
        QuickFixturePreset::FixturePlate(plate_preset) => {
            let n = count(|k| matches!(k, FixtureKind::FixturePlate { .. }));
            let name = if n == 1 {
                plate_preset.short_name().to_string()
            } else {
                format!("{} {n}", plate_preset.short_name())
            };
            FixtureBody::default_fixture_plate(String::new(), name, plate_preset)
        }
        QuickFixturePreset::RotaryModule(rotary_preset) => {
            let n = count(|k| matches!(k, FixtureKind::RotaryModule(_)));
            let name = if n == 1 {
                rotary_preset.short_name().to_string()
            } else {
                format!("{} {n}", rotary_preset.short_name())
            };
            let mut body = FixtureBody::default_rotary_module(String::new(), name, rotary_preset);
            if setup.rotary.is_enabled()
                && let FixtureKind::RotaryModule(rot) = &mut body.kind
            {
                rot.axis = setup.rotary.axis;
                rot.chuck_end_positive = setup.rotary.chuck_end_positive;
                rot.center_offset_wcs = setup.rotary.center_offset_wcs.clone();
            }
            body
        }
    }
}

/// Returns the default interactive 3D picking mode for an operation on `tab`.
pub fn default_pick_mode_for_op(
    setup_idx: usize,
    op_idx: usize,
    kind: OperationKind,
    tab: OperationTab,
) -> ViewportPickMode {
    if tab != OperationTab::Geometry {
        return ViewportPickMode::InspectEntity;
    }
    match kind {
        OperationKind::Facing
        | OperationKind::Pocket2D
        | OperationKind::VCarve
        | OperationKind::SlotUndercut
        | OperationKind::Dovetail => ViewportPickMode::OpPlanarFaces { setup_idx, op_idx },
        OperationKind::Contour2D | OperationKind::ChamferTrace | OperationKind::Deburr3D => {
            ViewportPickMode::OpClosedLoops { setup_idx, op_idx }
        }
        OperationKind::DrillBore | OperationKind::ThreadMill => {
            ViewportPickMode::OpCylindricalHoles { setup_idx, op_idx }
        }
        OperationKind::Adaptive3D
        | OperationKind::Waterline3D
        | OperationKind::Parallel3D
        | OperationKind::Scallop3D
        | OperationKind::Pencil3D
        | OperationKind::Undercut3D
        | OperationKind::Rotary2Linear
        | OperationKind::Rotary4AxisSim => ViewportPickMode::InspectEntity,
    }
}

/// Resolves a concise display name for a [`ModelEntry`] row in the Project Tree.
pub(super) fn model_display_name(
    entry: &ModelEntry,
    cad_doc: Option<&CadDocument>,
    is_primary: bool,
) -> String {
    if is_primary
        && let Some(doc) = cad_doc
        && !doc.source_name.trim().is_empty()
    {
        return doc.source_name.clone();
    }
    Path::new(&entry.path)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(entry.id.as_str())
        .to_string()
}

/// Creates and activates a new clamping Setup in `doc_session`, recording an atomic Undo snapshot.
pub(super) fn add_new_setup(
    doc_session: &mut ProjectSession,
    active_setup_idx: &mut usize,
    focus: &mut InspectorFocus,
    setup_tab: &mut SetupTab,
    pick_mode: &mut ViewportPickMode,
) -> BrowserAction {
    match doc_session.execute(ProjectCommand::AddSetup {
        name: None,
        work_offset: None,
        explicit_id: None,
        post_profile: None,
        post_profile_file: None,
    }) {
        Ok(CommandOutcome::SetupAdded {
            setup_idx,
            wcs_slot,
            ..
        }) => {
            let name = doc_session
                .doc()
                .setups
                .get(setup_idx)
                .map_or_else(|| format!("Setup {}", setup_idx + 1), |s| s.name.clone());
            *active_setup_idx = setup_idx;
            *focus = InspectorFocus::Setup { setup_idx };
            *setup_tab = SetupTab::Wcs;
            *pick_mode = ViewportPickMode::InspectEntity;
            BrowserAction::Log(format!("Created {name} ({}).", wcs_slot.label()))
        }
        Ok(_) => BrowserAction::InvalidateFrameCache,
        Err(err) => BrowserAction::Log(format!("Add Setup failed: {err}")),
    }
}

/// Inserts a preset entity into `doc_session.doc().sketches[sketch_idx]`, rebuilds regions, and
/// dirties dependent operations via [`ProjectCommand::AddSketchEntity`].
pub(super) fn add_sketch_entity_preset(
    doc_session: &mut ProjectSession,
    qctx: &QueryContext<'_>,
    sketch_idx: usize,
    preset: SketchEntityPreset,
) -> Option<usize> {
    let (spec, sub_layer) = preset.spec_index();
    let Ok(CommandOutcome::SketchEntityAdded { entity_idx, .. }) = doc_session
        .execute_with_context(
            ProjectCommand::AddSketchEntity {
                sketch_idx,
                entity: SketchEntityInsert::Preset {
                    spec,
                    sub_layer: sub_layer.map(str::to_string),
                },
                undo_label: Some(format!("Add Sketch {}", preset.menu_label())),
            },
            qctx,
        )
    else {
        return None;
    };
    Some(entity_idx)
}
