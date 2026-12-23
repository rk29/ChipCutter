use chip_math::EvalContext;
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, Tool, ToolId, WorkpieceMaterialProfile,
    derive_preset_for_material, is_auto_material_preset_id,
};
use serde::{Deserialize, Serialize};

use crate::{
    heights::OperationHeights,
    params::{
        AvoidRegionConfig, LinkingParams, MachiningBoundaryConfig, PassesParams, StrategyParams,
    },
    rotary::OperationRotaryMode,
    selection::GeometrySelectionItem,
};

/// High-level CAM operation classes used to validate cutter compatibility (`04-tool-library.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolOperationClass {
    Facing,
    Contour2D,
    Pocket2D,
    Drill,
    HelicalBore,
    Chamfer,
    Trace,
    VCarve,
    VCarveFlatClearance,
    Waterline3D,
    Adaptive3D,
    Parallel3D,
    Scallop3D,
    Pencil3D,
    Rotary2Linear,
    Rotary4AxisSim,
    ThreadMill,
    Deburr3D,
    SlotUndercut,
    Dovetail,
    Undercut3D,
}

/// Checks whether a [`CutterGeometry`] is valid for `op_class` per `04-tool-library.md`.
pub fn cutter_supports_operation(geom: &CutterGeometry, op_class: ToolOperationClass) -> bool {
    match geom {
        CutterGeometry::FlatEndmill { .. } => matches!(
            op_class,
            ToolOperationClass::Facing
                | ToolOperationClass::Contour2D
                | ToolOperationClass::Pocket2D
                | ToolOperationClass::HelicalBore
                | ToolOperationClass::Trace
                | ToolOperationClass::VCarveFlatClearance
                | ToolOperationClass::Waterline3D
                | ToolOperationClass::Adaptive3D
                | ToolOperationClass::Parallel3D
                | ToolOperationClass::Scallop3D
                | ToolOperationClass::Pencil3D
                | ToolOperationClass::Rotary2Linear
                | ToolOperationClass::Rotary4AxisSim
                | ToolOperationClass::SlotUndercut
        ),
        CutterGeometry::BullNoseEndmill { .. } => matches!(
            op_class,
            ToolOperationClass::Facing
                | ToolOperationClass::Contour2D
                | ToolOperationClass::Pocket2D
                | ToolOperationClass::HelicalBore
                | ToolOperationClass::Trace
                | ToolOperationClass::Waterline3D
                | ToolOperationClass::Adaptive3D
                | ToolOperationClass::Parallel3D
                | ToolOperationClass::Scallop3D
                | ToolOperationClass::Pencil3D
                | ToolOperationClass::Rotary2Linear
                | ToolOperationClass::Rotary4AxisSim
        ),
        CutterGeometry::BallEndmill { .. } | CutterGeometry::TaperedBallEndmill { .. } => matches!(
            op_class,
            ToolOperationClass::Contour2D
                | ToolOperationClass::Pocket2D
                | ToolOperationClass::Trace
                | ToolOperationClass::Waterline3D
                | ToolOperationClass::Adaptive3D
                | ToolOperationClass::Parallel3D
                | ToolOperationClass::Scallop3D
                | ToolOperationClass::Pencil3D
                | ToolOperationClass::Rotary2Linear
                | ToolOperationClass::Rotary4AxisSim
                | ToolOperationClass::Deburr3D
        ),
        CutterGeometry::ChamferMill {
            included_angle_deg, ..
        } => match op_class {
            ToolOperationClass::VCarve => (5.0..=160.0).contains(included_angle_deg),
            ToolOperationClass::Chamfer
            | ToolOperationClass::Trace
            | ToolOperationClass::Drill
            | ToolOperationClass::Parallel3D
            | ToolOperationClass::Pencil3D
            | ToolOperationClass::Rotary2Linear
            | ToolOperationClass::Rotary4AxisSim
            | ToolOperationClass::Deburr3D => true,
            _ => false,
        },
        CutterGeometry::TwistDrill { .. } => matches!(op_class, ToolOperationClass::Drill),
        CutterGeometry::FaceMill { .. } => matches!(
            op_class,
            ToolOperationClass::Facing | ToolOperationClass::Contour2D
        ),
        CutterGeometry::ThreadMill { .. } => matches!(op_class, ToolOperationClass::ThreadMill),
        CutterGeometry::LollipopEndmill { .. } => matches!(
            op_class,
            ToolOperationClass::Deburr3D | ToolOperationClass::Undercut3D
        ),
        CutterGeometry::SlotMill { .. } => matches!(op_class, ToolOperationClass::SlotUndercut),
        CutterGeometry::DovetailCutter { .. } => matches!(op_class, ToolOperationClass::Dovetail),
    }
}

/// Supported 2.5D and 3-axis CAM operation types (`05-operations.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationKind {
    Facing,
    #[serde(rename = "contour_2d")]
    Contour2D,
    #[serde(rename = "pocket_2d")]
    Pocket2D,
    DrillBore,
    ChamferTrace,
    #[serde(rename = "vcarve")]
    VCarve,
    #[serde(rename = "waterline_3d")]
    Waterline3D,
    #[serde(rename = "adaptive_3d")]
    Adaptive3D,
    #[serde(rename = "parallel_3d")]
    Parallel3D,
    #[serde(rename = "scallop_3d")]
    Scallop3D,
    #[serde(rename = "pencil_3d")]
    Pencil3D,
    #[serde(rename = "deburr_3d")]
    Deburr3D,
    #[serde(rename = "rotary_2linear")]
    Rotary2Linear,
    #[serde(rename = "rotary_4axis_sim")]
    Rotary4AxisSim,
    #[serde(rename = "thread_mill")]
    ThreadMill,
    #[serde(rename = "slot_undercut")]
    SlotUndercut,
    #[serde(rename = "dovetail")]
    Dovetail,
    #[serde(rename = "undercut_3d")]
    Undercut3D,
}

impl OperationKind {
    pub const ALL: [Self; 18] = [
        Self::Facing,
        Self::Contour2D,
        Self::Pocket2D,
        Self::DrillBore,
        Self::ThreadMill,
        Self::SlotUndercut,
        Self::Dovetail,
        Self::ChamferTrace,
        Self::VCarve,
        Self::Adaptive3D,
        Self::Waterline3D,
        Self::Parallel3D,
        Self::Scallop3D,
        Self::Pencil3D,
        Self::Deburr3D,
        Self::Undercut3D,
        Self::Rotary2Linear,
        Self::Rotary4AxisSim,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Facing => "Facing",
            Self::Contour2D => "2D Contour / Profile",
            Self::Pocket2D => "2D Pocket",
            Self::DrillBore => "Drill / Helical Bore",
            Self::ThreadMill => "Thread Mill",
            Self::SlotUndercut => "Slot / Keyway / T-Slot",
            Self::Dovetail => "Dovetail Slot / Rail",
            Self::ChamferTrace => "Edge Chamfer / Trace",
            Self::VCarve => "V-Carve / Bevel Inlay",
            Self::Waterline3D => "3D Waterline / Z-Level",
            Self::Adaptive3D => "3D Adaptive Roughing",
            Self::Parallel3D => "3D Parallel Finishing",
            Self::Scallop3D => "3D Constant-Scallop",
            Self::Pencil3D => "3D Pencil Cleanup",
            Self::Deburr3D => "3D Edge Deburr / Chamfer",
            Self::Undercut3D => "3D Lollipop Undercut",
            Self::Rotary2Linear => "4th-Axis Rotary Surfacing",
            Self::Rotary4AxisSim => "Simultaneous 4-Axis (X+Y+Z+A)",
        }
    }

    pub const fn default_name(self) -> &'static str {
        match self {
            Self::Facing => "Face Top",
            Self::Contour2D => "2D Profile",
            Self::Pocket2D => "2D Pocket",
            Self::DrillBore => "Holes / Bore",
            Self::ThreadMill => "Thread Mill",
            Self::SlotUndercut => "T-Slot / Keyway",
            Self::Dovetail => "Dovetail",
            Self::ChamferTrace => "Edge Chamfer",
            Self::VCarve => "V-Carve",
            Self::Waterline3D => "3D Waterline",
            Self::Adaptive3D => "3D Adaptive",
            Self::Parallel3D => "3D Parallel",
            Self::Scallop3D => "3D Scallop",
            Self::Pencil3D => "3D Pencil",
            Self::Deburr3D => "3D Deburr",
            Self::Undercut3D => "3D Undercut",
            Self::Rotary2Linear => "4th-Axis Rotary",
            Self::Rotary4AxisSim => "Simultaneous 4-Axis",
        }
    }

    /// Returns `true` for 3-axis surface or 4th-axis rotary operations operating on the full 3D model / mesh.
    pub const fn is_3d_surface(self) -> bool {
        matches!(
            self,
            Self::Waterline3D
                | Self::Adaptive3D
                | Self::Parallel3D
                | Self::Scallop3D
                | Self::Pencil3D
                | Self::Deburr3D
                | Self::Undercut3D
                | Self::Rotary2Linear
                | Self::Rotary4AxisSim
        )
    }

    /// Returns `true` for native 4th-axis rotary machining strategies.
    pub const fn is_rotary_native(self) -> bool {
        matches!(self, Self::Rotary2Linear | Self::Rotary4AxisSim)
    }

    /// Parses a strategy slug into `(OperationKind, is_adaptive_2d)` using the canonical unified
    /// alias table shared across CLI and MCP.
    pub fn parse_with_adaptive_flag(raw: &str) -> Result<(Self, bool), String> {
        let norm = raw.trim().to_ascii_lowercase().replace('-', "_");
        match norm.as_str() {
            "facing" | "face" => Ok((Self::Facing, false)),
            "contour_2d" | "contour2d" | "2d_contour" | "2dcontour" | "contour" | "profile" => {
                Ok((Self::Contour2D, false))
            }
            "pocket_2d" | "pocket2d" | "2d_pocket" | "2dpocket" | "pocket" => {
                Ok((Self::Pocket2D, false))
            }
            "adaptive_2d" | "adaptive2d" | "2d_adaptive" | "2dadaptive" | "adaptive" => {
                Ok((Self::Pocket2D, true))
            }
            "drill_bore" | "drill" | "bore" | "helical_bore" => Ok((Self::DrillBore, false)),
            "chamfer_trace" | "chamfer" | "trace" => Ok((Self::ChamferTrace, false)),
            "vcarve" | "v_carve" => Ok((Self::VCarve, false)),
            "waterline_3d" | "waterline3d" | "3d_waterline" | "3dwaterline" | "waterline" => {
                Ok((Self::Waterline3D, false))
            }
            "adaptive_3d" | "adaptive3d" | "3d_adaptive" | "3dadaptive" => {
                Ok((Self::Adaptive3D, false))
            }
            "parallel_3d" | "parallel3d" | "3d_parallel" | "3dparallel" | "parallel" => {
                Ok((Self::Parallel3D, false))
            }
            "scallop_3d" | "scallop3d" | "3d_scallop" | "3dscallop" | "scallop" => {
                Ok((Self::Scallop3D, false))
            }
            "pencil_3d" | "pencil3d" | "3d_pencil" | "3dpencil" | "pencil" => {
                Ok((Self::Pencil3D, false))
            }
            "deburr_3d" | "deburr3d" | "3d_deburr" | "3ddeburr" | "deburr" => {
                Ok((Self::Deburr3D, false))
            }
            "rotary_2linear" | "rotary_2_linear" | "rotary2linear" => {
                Ok((Self::Rotary2Linear, false))
            }
            "rotary_4axis_sim" | "rotary_4_axis_sim" | "rotary_4axis" | "rotary_4_axis"
            | "rotary4axissim" => Ok((Self::Rotary4AxisSim, false)),
            "thread_mill" | "threadmill" | "thread" => Ok((Self::ThreadMill, false)),
            "slot_undercut" | "slot" | "t_slot" | "tslot" | "keyway" => {
                Ok((Self::SlotUndercut, false))
            }
            "dovetail" => Ok((Self::Dovetail, false)),
            "undercut_3d" | "undercut3d" | "3d_undercut" | "3dundercut" | "lollipop" => {
                Ok((Self::Undercut3D, false))
            }
            other => Err(format!(
                "unknown strategy '{other}'; expected one of: facing, contour-2d, pocket-2d, adaptive-2d, drill-bore, chamfer-trace, vcarve, waterline-3d, adaptive-3d, parallel-3d, scallop-3d, pencil-3d, deburr-3d, rotary-2linear, rotary-4axis-sim, thread-mill, slot-undercut, dovetail, undercut-3d"
            )),
        }
    }

    /// Parses any canonical operation strategy slug or documented alias into an [`OperationKind`].
    pub fn parse_slug(raw: &str) -> Result<Self, String> {
        Self::parse_with_adaptive_flag(raw).map(|(kind, _)| kind)
    }

    pub fn is_compatible_with_tool(self, tool: &Tool) -> bool {
        let g = &tool.geometry;
        match self {
            Self::Facing => cutter_supports_operation(g, ToolOperationClass::Facing),
            Self::Contour2D => cutter_supports_operation(g, ToolOperationClass::Contour2D),
            Self::Pocket2D => cutter_supports_operation(g, ToolOperationClass::Pocket2D),
            Self::DrillBore => {
                cutter_supports_operation(g, ToolOperationClass::Drill)
                    || cutter_supports_operation(g, ToolOperationClass::HelicalBore)
            }
            Self::ChamferTrace => {
                cutter_supports_operation(g, ToolOperationClass::Chamfer)
                    || cutter_supports_operation(g, ToolOperationClass::Trace)
            }
            Self::VCarve => cutter_supports_operation(g, ToolOperationClass::VCarve),
            Self::Waterline3D => cutter_supports_operation(g, ToolOperationClass::Waterline3D),
            Self::Adaptive3D => cutter_supports_operation(g, ToolOperationClass::Adaptive3D),
            Self::Parallel3D => cutter_supports_operation(g, ToolOperationClass::Parallel3D),
            Self::Scallop3D => cutter_supports_operation(g, ToolOperationClass::Scallop3D),
            Self::Pencil3D => cutter_supports_operation(g, ToolOperationClass::Pencil3D),
            Self::Deburr3D => cutter_supports_operation(g, ToolOperationClass::Deburr3D),
            Self::Rotary2Linear => cutter_supports_operation(g, ToolOperationClass::Rotary2Linear),
            Self::Rotary4AxisSim => {
                cutter_supports_operation(g, ToolOperationClass::Rotary4AxisSim)
            }
            Self::ThreadMill => cutter_supports_operation(g, ToolOperationClass::ThreadMill),
            Self::SlotUndercut => cutter_supports_operation(g, ToolOperationClass::SlotUndercut),
            Self::Dovetail => cutter_supports_operation(g, ToolOperationClass::Dovetail),
            Self::Undercut3D => cutter_supports_operation(g, ToolOperationClass::Undercut3D),
        }
    }
}

/// Runtime dirty/clean lifecycle state of an [`Operation`] (`05-operations.md` & `08-ui-viewport.md`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum OperationStatus {
    #[default]
    Dirty,
    Generating,
    Clean,
    Error {
        message: String,
    },
    NeedsRepick {
        message: String,
    },
}

/// Optional per-operation overrides on top of a [`Tool`]'s [`CuttingPreset`] (`04-tool-library.md`).
/// Any `None` field inherits dynamically from the selected preset; `Some(val)` marks an explicit override.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct OperationFeedOverrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spindle_rpm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cutting_feed_mm_min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead_feed_mm_min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ramp_feed_mm_min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plunge_feed_mm_min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stepdown_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stepover_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coolant: Option<CoolantMode>,
}

impl OperationFeedOverrides {
    pub fn is_all_inherited(&self) -> bool {
        self.spindle_rpm.is_none()
            && self.cutting_feed_mm_min.is_none()
            && self.lead_feed_mm_min.is_none()
            && self.ramp_feed_mm_min.is_none()
            && self.plunge_feed_mm_min.is_none()
            && self.stepdown_mm.is_none()
            && self.stepover_mm.is_none()
            && self.coolant.is_none()
    }

    pub fn clear_all(&mut self) {
        *self = Self::default();
    }
}

/// Resolved cutting parameters combining a [`Tool`] + [`CuttingPreset`] + [`OperationFeedOverrides`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EffectiveCuttingParams {
    pub spindle_rpm: f64,
    pub cutting_feed_mm_min: f64,
    pub lead_feed_mm_min: f64,
    pub ramp_feed_mm_min: f64,
    pub plunge_feed_mm_min: f64,
    pub stepdown_mm: f64,
    pub stepover_mm: f64,
    pub coolant: CoolantMode,
}

/// Parametric 2.5D machining operation belonging to a [`crate::setup::Setup`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Operation {
    pub id: String,
    pub name: String,
    pub kind: OperationKind,
    #[serde(default)]
    pub suppressed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_id: Option<ToolId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_id: Option<String>,
    #[serde(default)]
    pub feed_overrides: OperationFeedOverrides,
    #[serde(default)]
    pub selections: Vec<GeometrySelectionItem>,
    #[serde(default)]
    pub heights: OperationHeights,
    #[serde(default)]
    pub passes: PassesParams,
    #[serde(default)]
    pub linking: LinkingParams,
    #[serde(default, skip_serializing_if = "AvoidRegionConfig::is_empty")]
    pub avoid: AvoidRegionConfig,
    #[serde(default, skip_serializing_if = "OperationRotaryMode::is_none")]
    pub rotary: OperationRotaryMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy: Option<StrategyParams>,
    #[serde(skip)]
    pub runtime_status: OperationStatus,
}

impl Operation {
    pub fn new(id: impl Into<String>, name: impl Into<String>, kind: OperationKind) -> Self {
        let mut heights = OperationHeights::default();
        let mut passes = PassesParams::default();
        match kind {
            OperationKind::Adaptive3D => {
                heights.top =
                    crate::heights::HeightSpec::new(crate::heights::HeightReference::StockTop, 0.0);
                heights.bottom = crate::heights::HeightSpec::new(
                    crate::heights::HeightReference::ModelBottom,
                    0.0,
                );
                passes.max_stepdown = chip_math::ParamLength::from_mm(5.0);
                passes.stock_to_leave_radial = chip_math::ParamLength::from_mm(0.5);
                passes.stock_to_leave_axial = chip_math::ParamLength::from_mm(0.3);
            }
            OperationKind::Waterline3D => {
                heights.top =
                    crate::heights::HeightSpec::new(crate::heights::HeightReference::ModelTop, 0.0);
                heights.bottom = crate::heights::HeightSpec::new(
                    crate::heights::HeightReference::ModelBottom,
                    0.0,
                );
                passes.max_stepdown = chip_math::ParamLength::from_mm(1.25);
            }
            OperationKind::Parallel3D
            | OperationKind::Scallop3D
            | OperationKind::Pencil3D
            | OperationKind::Deburr3D
            | OperationKind::Undercut3D => {
                heights.top =
                    crate::heights::HeightSpec::new(crate::heights::HeightReference::ModelTop, 0.0);
                heights.bottom = crate::heights::HeightSpec::new(
                    crate::heights::HeightReference::ModelBottom,
                    0.0,
                );
                passes.multiple_depths = false;
                passes.stock_to_leave_radial = chip_math::ParamLength::from_mm(0.0);
                passes.stock_to_leave_axial = chip_math::ParamLength::from_mm(0.0);
            }
            OperationKind::Rotary2Linear | OperationKind::Rotary4AxisSim => {
                heights.top =
                    crate::heights::HeightSpec::new(crate::heights::HeightReference::StockTop, 0.0);
                heights.bottom = crate::heights::HeightSpec::new(
                    crate::heights::HeightReference::ModelBottom,
                    0.0,
                );
                passes.multiple_depths = true;
                passes.max_stepdown = chip_math::ParamLength::from_mm(3.0);
                passes.stock_to_leave_radial = chip_math::ParamLength::from_mm(0.0);
                passes.stock_to_leave_axial = chip_math::ParamLength::from_mm(0.0);
            }
            OperationKind::ThreadMill | OperationKind::SlotUndercut | OperationKind::Dovetail => {
                passes.multiple_depths = false;
                passes.stock_to_leave_radial = chip_math::ParamLength::from_mm(0.0);
                passes.stock_to_leave_axial = chip_math::ParamLength::from_mm(0.0);
            }
            _ => {}
        }
        let mut strategy = StrategyParams::default_for_kind(kind);
        if let StrategyParams::DrillBore(p) = &mut strategy {
            p.bore_inner_arc_feed_comp = true;
        }
        Self {
            id: id.into(),
            name: name.into(),
            kind,
            suppressed: false,
            tool_id: None,
            preset_id: None,
            feed_overrides: OperationFeedOverrides::default(),
            selections: Vec::new(),
            heights,
            passes,
            linking: LinkingParams::default(),
            avoid: AvoidRegionConfig::default(),
            rotary: OperationRotaryMode::None,
            strategy: Some(strategy),
            runtime_status: OperationStatus::Dirty,
        }
    }

    /// Creates a **2D Adaptive Clearing** operation (`OperationKind::Pocket2D` pre-configured
    /// with `PocketStrategyKind::Adaptive`, deep axial engagement `tool_d * 1.5`, and `tool_d * 0.20` radial load).
    pub fn new_adaptive_2d(id: impl Into<String>, name: impl Into<String>) -> Self {
        let mut op = Self::new(id, name, OperationKind::Pocket2D);
        op.passes.max_stepdown = chip_math::ParamLength {
            expr: Some("tool_d * 1.5".to_string()),
            value_mm: 9.0,
        };
        op.strategy = Some(StrategyParams::Pocket2D(crate::params::Pocket2DParams {
            strategy: crate::params::PocketStrategyKind::Adaptive(
                crate::params::AdaptiveClearingParams::default(),
            ),
            ..crate::params::Pocket2DParams::default()
        }));
        op
    }

    /// Returns `true` when this operation is a `2D Pocket` using `PocketStrategyKind::Adaptive`.
    pub fn is_adaptive_2d(&self) -> bool {
        matches!(
            &self.strategy,
            Some(StrategyParams::Pocket2D(p))
                if matches!(p.strategy, crate::params::PocketStrategyKind::Adaptive(_))
        )
    }

    /// Returns `true` when 2.5D Rest Machining is enabled on this operation.
    pub fn has_rest_machining(&self) -> bool {
        !self.passes.rest_machining.is_disabled()
    }

    /// Returns the optional secondary Flat Area Clearance [`ToolId`] when `self` is a two-stage `VCarve` op.
    pub fn clearing_tool_id(&self) -> Option<&ToolId> {
        match &self.strategy {
            Some(StrategyParams::VCarve(p)) => p.clearing_tool_id.as_ref(),
            _ => None,
        }
    }

    /// Returns the shared 4th-axis rotary axial/angular boundary config for native rotary operations.
    pub fn rotary_axial_boundary(&self) -> Option<&crate::params::RotaryAxialBoundaryConfig> {
        match &self.strategy {
            Some(StrategyParams::Rotary2Linear(p)) => Some(&p.axial_boundary),
            Some(StrategyParams::Rotary4AxisSim(p)) => Some(&p.axial_boundary),
            _ => None,
        }
    }

    /// Returns mutable access to the shared 4th-axis rotary axial/angular boundary config
    /// for native rotary operations (initializing default strategy params if absent).
    pub fn rotary_axial_boundary_mut(
        &mut self,
    ) -> Option<&mut crate::params::RotaryAxialBoundaryConfig> {
        if !self.kind.is_rotary_native() {
            return None;
        }
        match self.strategy_mut() {
            StrategyParams::Rotary2Linear(p) => Some(&mut p.axial_boundary),
            StrategyParams::Rotary4AxisSim(p) => Some(&mut p.axial_boundary),
            _ => None,
        }
    }

    pub fn mark_dirty(&mut self) {
        self.runtime_status = OperationStatus::Dirty;
    }

    /// Returns concrete [`StrategyParams`] matching `self.kind` (falling back to defaults when loading M2 files).
    pub fn resolved_strategy(&self) -> StrategyParams {
        match &self.strategy {
            Some(s) => {
                let mut clone = s.clone();
                clone.ensure_matches_kind(self.kind);
                clone
            }
            None => StrategyParams::default_for_kind(self.kind),
        }
    }

    /// Mutable access to [`StrategyParams`], initializing defaults if absent or mismatched with `self.kind`.
    pub fn strategy_mut(&mut self) -> &mut StrategyParams {
        let s = self
            .strategy
            .get_or_insert_with(|| StrategyParams::default_for_kind(self.kind));
        s.ensure_matches_kind(self.kind);
        s
    }

    /// Returns the shared 2D XY machining boundary config for `Facing`, 3-axis surface, undercut,
    /// and 3D deburr operations (`None` for other 2.5D and 4th-axis rotary strategies).
    pub fn machining_boundary(&self) -> Option<&MachiningBoundaryConfig> {
        self.strategy
            .as_ref()
            .and_then(StrategyParams::machining_boundary)
    }

    /// Mutable access to the shared 2D XY machining boundary config (initializing default
    /// strategy params if absent or mismatched with `self.kind`).
    pub fn machining_boundary_mut(&mut self) -> Option<&mut MachiningBoundaryConfig> {
        self.strategy_mut().machining_boundary_mut()
    }

    /// Re-evaluates all inline parameter formulas (`heights`, `passes`, `linking`, `avoid`, `strategy`) under `ctx`.
    pub fn reevaluate_all(&mut self, ctx: &EvalContext) {
        self.heights.reevaluate(ctx);
        self.passes.reevaluate(ctx);
        self.linking.reevaluate(ctx);
        self.avoid.reevaluate(ctx);
        self.rotary.reevaluate(ctx);
        if let Some(s) = &mut self.strategy {
            s.reevaluate(ctx);
        }
    }

    /// Resolves effective feeds, speeds, stepdown, stepover, and coolant from `tool` + `preset_id` + `feed_overrides`.
    pub fn effective_cutting_params(&self, tool: &Tool) -> EffectiveCuttingParams {
        let preset: Option<&CuttingPreset> = self
            .preset_id
            .as_deref()
            .and_then(|pid| tool.presets.iter().find(|p| p.id == pid))
            .or_else(|| tool.presets.first());

        match preset {
            Some(p) => self.apply_overrides_to_preset(p, tool),
            None => {
                let d = tool.geometry.cutting_diameter_mm();
                EffectiveCuttingParams {
                    spindle_rpm: self.feed_overrides.spindle_rpm.unwrap_or(10_000.0),
                    cutting_feed_mm_min: self.feed_overrides.cutting_feed_mm_min.unwrap_or(800.0),
                    lead_feed_mm_min: self.feed_overrides.lead_feed_mm_min.unwrap_or(640.0),
                    ramp_feed_mm_min: self.feed_overrides.ramp_feed_mm_min.unwrap_or(400.0),
                    plunge_feed_mm_min: self.feed_overrides.plunge_feed_mm_min.unwrap_or(260.0),
                    stepdown_mm: self.feed_overrides.stepdown_mm.unwrap_or(0.5 * d),
                    stepover_mm: self.feed_overrides.stepover_mm.unwrap_or(0.4 * d),
                    coolant: self.feed_overrides.coolant.unwrap_or(tool.default_coolant),
                }
            }
        }
    }

    /// Resolves effective cutting parameters with workpiece material and optional active machine
    /// spindle ceiling context.
    ///
    /// - When `self.preset_id` is [`chip_tools::AUTO_MATERIAL_PRESET_ID`], synthesizes the baseline
    ///   via [`chip_tools::derive_preset_for_material`] and applies `self.feed_overrides` identically
    ///   to concrete presets.
    /// - For all concrete presets (and `None`), delegates directly to
    ///   [`Self::effective_cutting_params`] to preserve 100% golden G-code parity.
    pub fn effective_cutting_params_with_material(
        &self,
        tool: &Tool,
        material: &WorkpieceMaterialProfile,
        machine_max_rpm: Option<f64>,
    ) -> EffectiveCuttingParams {
        if is_auto_material_preset_id(self.preset_id.as_deref()) {
            let derived = derive_preset_for_material(tool, material, machine_max_rpm);
            return self.apply_overrides_to_preset(&derived, tool);
        }
        self.effective_cutting_params(tool)
    }

    fn apply_overrides_to_preset(
        &self,
        preset: &CuttingPreset,
        tool: &Tool,
    ) -> EffectiveCuttingParams {
        EffectiveCuttingParams {
            spindle_rpm: self
                .feed_overrides
                .spindle_rpm
                .unwrap_or(preset.spindle_rpm),
            cutting_feed_mm_min: self
                .feed_overrides
                .cutting_feed_mm_min
                .unwrap_or(preset.cutting_feed_mm_min),
            lead_feed_mm_min: self
                .feed_overrides
                .lead_feed_mm_min
                .unwrap_or(preset.lead_feed_mm_min),
            ramp_feed_mm_min: self
                .feed_overrides
                .ramp_feed_mm_min
                .unwrap_or(preset.ramp_feed_mm_min),
            plunge_feed_mm_min: self
                .feed_overrides
                .plunge_feed_mm_min
                .unwrap_or(preset.plunge_feed_mm_min),
            stepdown_mm: self
                .feed_overrides
                .stepdown_mm
                .unwrap_or(preset.default_stepdown_mm),
            stepover_mm: self
                .feed_overrides
                .stepover_mm
                .unwrap_or(preset.default_stepover_mm),
            coolant: self
                .feed_overrides
                .coolant
                .or(preset.coolant_override)
                .unwrap_or(tool.default_coolant),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_tools::{CutterGeometry, default_starter_tool_library, starter_undercut_tools};

    use super::*;

    #[test]
    fn cutter_operation_compatibility_covers_thread_mill_and_undercut_tools() {
        let starter_default = default_starter_tool_library();
        let tm = starter_default
            .tools
            .iter()
            .find(|t| matches!(t.geometry, CutterGeometry::ThreadMill { .. }))
            .unwrap();
        assert!(cutter_supports_operation(
            &tm.geometry,
            ToolOperationClass::ThreadMill
        ));
        assert!(!cutter_supports_operation(
            &tm.geometry,
            ToolOperationClass::Pocket2D
        ));

        let undercuts = starter_undercut_tools();
        let lolli = &undercuts[0];
        let slot = &undercuts[1];
        let dove = &undercuts[2];

        assert!(cutter_supports_operation(
            &lolli.geometry,
            ToolOperationClass::Deburr3D
        ));
        assert!(cutter_supports_operation(
            &lolli.geometry,
            ToolOperationClass::Undercut3D
        ));
        assert!(!cutter_supports_operation(
            &lolli.geometry,
            ToolOperationClass::Dovetail
        ));
        assert!(cutter_supports_operation(
            &slot.geometry,
            ToolOperationClass::SlotUndercut
        ));
        assert!(!cutter_supports_operation(
            &slot.geometry,
            ToolOperationClass::Undercut3D
        ));
        assert!(cutter_supports_operation(
            &dove.geometry,
            ToolOperationClass::Dovetail
        ));
        assert!(!cutter_supports_operation(
            &dove.geometry,
            ToolOperationClass::SlotUndercut
        ));

        // Flat endmill also supports SlotUndercut; Ball & Chamfer support Deburr3D
        assert!(cutter_supports_operation(
            &starter_default.tools[0].geometry,
            ToolOperationClass::SlotUndercut
        ));
        assert!(cutter_supports_operation(
            &starter_default.tools[3].geometry,
            ToolOperationClass::Deburr3D
        ));
        assert!(cutter_supports_operation(
            &starter_default.tools[4].geometry,
            ToolOperationClass::Deburr3D
        ));
    }

    #[test]
    fn auto_material_preset_tracks_material_machine_rpm_preserves_overrides_and_passes_advisor() {
        use chip_machines::builtin_generic_machine;
        use chip_math::DisplayUnit;
        use chip_tools::{
            ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, AUTO_MATERIAL_PRESET_ID, BRASS_C360_ID,
            HARDWOOD_PLYWOOD_ID, MILD_STEEL_1018_ID, builtin_workpiece_material_by_id,
        };

        use crate::machinability_advisor::{
            MachinabilityCheckKind, OperationMachinabilityContext, analyze_operation_machinability,
        };

        let starter = default_starter_tool_library();
        let flat6 = &starter.tools[0];
        let al6061 = builtin_workpiece_material_by_id(ALUMINUM_6061_T6_ID).unwrap();
        let steel = builtin_workpiece_material_by_id(MILD_STEEL_1018_ID).unwrap();
        let wood = builtin_workpiece_material_by_id(HARDWOOD_PLYWOOD_ID).unwrap();

        // 1. Concrete preset preserves 100% golden parity across material switches
        let mut concrete_op = Operation::new("op_conc", "Concrete Op", OperationKind::Pocket2D);
        concrete_op.tool_id = Some(flat6.id.clone());
        concrete_op.preset_id = Some("al6061_rough".to_string());
        assert_eq!(
            concrete_op.effective_cutting_params_with_material(flat6, &steel, Some(15_000.0)),
            concrete_op.effective_cutting_params(flat6)
        );

        // 2. Auto preset dynamically adapts to material & spindle ceiling, preserving overrides
        let mut auto_op = Operation::new("op_auto", "Auto Op", OperationKind::Pocket2D);
        auto_op.tool_id = Some(flat6.id.clone());
        auto_op.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());

        let p_al_24k =
            auto_op.effective_cutting_params_with_material(flat6, &al6061, Some(24_000.0));
        let p_steel_24k =
            auto_op.effective_cutting_params_with_material(flat6, &steel, Some(24_000.0));
        let p_wood_15k =
            auto_op.effective_cutting_params_with_material(flat6, &wood, Some(15_000.0));
        let p_wood_24k =
            auto_op.effective_cutting_params_with_material(flat6, &wood, Some(24_000.0));

        assert!(p_steel_24k.spindle_rpm < p_al_24k.spindle_rpm);
        assert!(p_steel_24k.cutting_feed_mm_min < p_al_24k.cutting_feed_mm_min);
        assert_eq!(p_steel_24k.coolant, CoolantMode::Flood);
        assert_eq!(p_wood_24k.coolant, CoolantMode::Disabled);
        assert!(p_wood_15k.spindle_rpm <= 15_000.0 + 1e-9);
        assert!(p_wood_15k.spindle_rpm < p_wood_24k.spindle_rpm);

        // Explicit feed overrides win over derived defaults across material switches
        auto_op.feed_overrides.spindle_rpm = Some(11_500.0);
        auto_op.feed_overrides.coolant = Some(CoolantMode::Mist);
        let p_ov = auto_op.effective_cutting_params_with_material(flat6, &steel, Some(24_000.0));
        assert!((p_ov.spindle_rpm - 11_500.0).abs() < 1e-9);
        assert_eq!(p_ov.coolant, CoolantMode::Mist);
        assert!((p_ov.cutting_feed_mm_min - p_steel_24k.cutting_feed_mm_min).abs() < 1e-9);

        // 3. Machinability Advisor evaluates AUTO_MATERIAL_PRESET_ID cleanly without rubbing/overload
        let machine = builtin_generic_machine();
        auto_op.feed_overrides.clear_all();
        for mat_id in [
            ALUMINUM_6061_T6_ID,
            ALUMINUM_6063_T5_ID,
            BRASS_C360_ID,
            HARDWOOD_PLYWOOD_ID,
            MILD_STEEL_1018_ID,
        ] {
            let mat = builtin_workpiece_material_by_id(mat_id).unwrap();
            let derived = auto_op.effective_cutting_params_with_material(
                flat6,
                &mat,
                Some(machine.spindle.max_rpm),
            );
            auto_op.passes.max_stepdown = chip_math::ParamLength::from_mm(derived.stepdown_mm);
            if let Some(StrategyParams::Pocket2D(ref mut pp)) = auto_op.strategy {
                pp.stepover = chip_math::ParamLength::from_mm(derived.stepover_mm);
            }
            let report = analyze_operation_machinability(
                &auto_op,
                Some(flat6),
                &OperationMachinabilityContext {
                    setup_id: "s1",
                    setup_name: "Setup 1",
                    resolved_setup: None,
                    cad_doc: None,
                    sketches: &[],
                    material: &mat,
                    machine: &machine,
                    display_unit: DisplayUnit::Millimeter,
                    preceding_rotary_allowance_mm: None,
                },
            );
            assert!(
                !report.findings.iter().any(|f| matches!(
                    f.kind,
                    MachinabilityCheckKind::ThinChipRubbingWeld
                        | MachinabilityCheckKind::ChiploadOverload
                )),
                "unexpected rubbing/overload finding for {mat_id}: {:?}",
                report.findings
            );
        }
    }

    #[test]
    fn operation_kind_parse_slug_unifies_all_strategies_and_rejects_unknown() {
        let cases = [
            ("facing", OperationKind::Facing, false),
            ("face", OperationKind::Facing, false),
            ("contour-2d", OperationKind::Contour2D, false),
            ("2d-contour", OperationKind::Contour2D, false),
            ("pocket_2d", OperationKind::Pocket2D, false),
            ("2d-pocket", OperationKind::Pocket2D, false),
            ("adaptive-2d", OperationKind::Pocket2D, true),
            ("2d-adaptive", OperationKind::Pocket2D, true),
            ("drill-bore", OperationKind::DrillBore, false),
            ("chamfer-trace", OperationKind::ChamferTrace, false),
            ("v-carve", OperationKind::VCarve, false),
            ("waterline-3d", OperationKind::Waterline3D, false),
            ("3d-waterline", OperationKind::Waterline3D, false),
            ("adaptive-3d", OperationKind::Adaptive3D, false),
            ("3d-adaptive", OperationKind::Adaptive3D, false),
            ("parallel-3d", OperationKind::Parallel3D, false),
            ("scallop-3d", OperationKind::Scallop3D, false),
            ("pencil-3d", OperationKind::Pencil3D, false),
            ("3d-pencil", OperationKind::Pencil3D, false),
            ("deburr-3d", OperationKind::Deburr3D, false),
            ("rotary-2linear", OperationKind::Rotary2Linear, false),
            ("rotary-2-linear", OperationKind::Rotary2Linear, false),
            ("rotary-4axis-sim", OperationKind::Rotary4AxisSim, false),
            ("rotary-4-axis-sim", OperationKind::Rotary4AxisSim, false),
            ("thread-mill", OperationKind::ThreadMill, false),
            ("slot-undercut", OperationKind::SlotUndercut, false),
            ("dovetail", OperationKind::Dovetail, false),
            ("undercut-3d", OperationKind::Undercut3D, false),
        ];
        for (slug, kind, is_adaptive_2d) in cases {
            assert_eq!(
                OperationKind::parse_with_adaptive_flag(slug).unwrap(),
                (kind, is_adaptive_2d),
                "mismatch for {slug}"
            );
            assert_eq!(OperationKind::parse_slug(slug).unwrap(), kind);
        }
        for bad in ["", "5axis-swarf", "unknown-op"] {
            assert!(OperationKind::parse_slug(bad).is_err());
        }
    }
}
