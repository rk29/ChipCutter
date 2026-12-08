//! Contextual BDD builder state: [`WorldCursor`], [`ModelFeatures`], [`ModelArchetype`],
//! semantic [`SetupTag`] / [`OpTag`] registries, [`OpContextParams`], and [`ContextSimPlan`].
//!
//! Decouples composable Gherkin `Given`/`And` steps from brittle positional indices and
//! hardcoded geometry constants while preserving Rule 1 (`GenCtx`-generated dimensions)
//! and multi-driver (`InProcess`, `CLI`, `GUI`) parity.

use std::collections::BTreeMap;

use chip_math::{DVec2, DVec3};
use chip_sim::{SimEngineKind, SimResolution};

use crate::registry::StepError;

/// Semantic tag identifying a setup created by contextual BDD steps so `When`/`Then` assertions
/// resolve setups by role instead of fragile hardcoded indices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SetupTag {
    Primary,
    Secondary,
    BoxStock,
    CylindricalStock,
    Op1Top,
    Op2Flipped,
}

/// Semantic tag identifying an operation created by contextual BDD steps so `Then` assertions
/// resolve contrasted operations cleanly without relying on positional array indices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OpTag {
    PrimaryRough,
    PrimaryFinish,
    SecondaryFinish,
    ToolInside,
    ToolCenter,
    ToolOutside,
    NegativeOffset,
    FilledHoles,
    UnfilledHoles,
    FullPart,
    RestrictedRegion,
    ClosedPocket,
    OpenPocket,
    OpenPocketAdaptive,
    RestFinish,
    FaultOp,
}

/// Fault class intentionally injected into a contextual operation for crash/gouge verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SimFaultKind {
    RapidBelowStockTop,
    OverTolerancePartGouge,
    ShortStickoutHolderCollision,
    ExceedingFluteDepth,
}

/// Per-operation generated parameters recorded during contextual `Given` construction so `Then`
/// assertions can verify exact `GenCtx`-driven invariants without cross-module state structs.
#[derive(Debug, Clone, Default)]
pub struct OpContextParams {
    pub tool_radius_mm: Option<f64>,
    pub boundary_offset_mm: Option<f64>,
    /// Signed per-side offsets `[x_neg, x_pos, y_neg, y_pos]` for `ModelBoundingBox` boundaries.
    pub per_side_offsets_mm: Option<[f64; 4]>,
    pub region_center_xy_mm: Option<DVec2>,
    pub region_size_xy_mm: Option<DVec2>,
    pub split_x_mm: Option<f64>,
    pub extension_mm: Option<f64>,
    pub open_line_x_span_mm: Option<(f64, f64)>,
    pub stock_half_xy_mm: Option<DVec2>,
    pub cyl_stock_radius_mm: Option<f64>,
    pub rough_stock_to_leave_mm: Option<f64>,
    pub expected_clearance_mm: Option<f64>,
    pub island_half_mm: Option<f64>,
    pub fault_kind: Option<SimFaultKind>,
    pub fault_depth_mm: Option<f64>,
}

/// Declarative simulation plan configured by contextual `Given`/`When` steps and consumed by
/// simulation runners, eliminating ad-hoc cross-module flag peeking.
#[derive(Debug, Clone, Default)]
pub struct ContextSimPlan {
    pub probe_rays: Vec<(DVec3, DVec3)>,
    pub gouge_tolerance_override_mm: Option<f64>,
    pub verify_tabs: bool,
    pub smooth_preview: bool,
    pub surface_finish: bool,
    pub multi_setup: bool,
    pub initial_stock_from_part: bool,
    pub fixture_encroachment_override: bool,
    pub spoilboard_allowed_overcut_mm: Option<f64>,
    pub spoilboard_shallow_overcut_mm: Option<f64>,
    pub preferred_engine: Option<SimEngineKind>,
    pub preferred_resolution: Option<SimResolution>,
}

/// Underlying CAD file format produced by a procedural [`ModelArchetype`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ModelFormat {
    #[default]
    Stl,
    Step,
}

/// Finite Rule-1 equivalence-class catalog of procedural 3D model archetypes used by contextual
/// BDD scenarios (zero magic numbers in `.feature` files; exact dimensions come from `GenCtx`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ModelArchetype {
    CircularDome,
    HollowRing,
    ConcaveWaisted,
    OverhangingWall,
    MachinedPlate,
    LShapedRaisedBoss,
    PocketedPlateWithIsland,
    PrismaticBlock,
}

impl ModelArchetype {
    /// Complete ordered list of all built-in procedural model archetypes.
    pub const ALL: &'static [Self] = &[
        Self::CircularDome,
        Self::HollowRing,
        Self::ConcaveWaisted,
        Self::OverhangingWall,
        Self::MachinedPlate,
        Self::LShapedRaisedBoss,
        Self::PocketedPlateWithIsland,
        Self::PrismaticBlock,
    ];

    /// Canonical `kebab-case` Gherkin token for this archetype.
    #[must_use]
    pub const fn as_kebab_str(self) -> &'static str {
        match self {
            Self::CircularDome => "circular-dome",
            Self::HollowRing => "hollow-ring",
            Self::ConcaveWaisted => "concave-waisted",
            Self::OverhangingWall => "overhanging-wall",
            Self::MachinedPlate => "machined-plate",
            Self::LShapedRaisedBoss => "l-shaped-raised-boss",
            Self::PocketedPlateWithIsland => "pocketed-plate-with-island",
            Self::PrismaticBlock => "prismatic-block",
        }
    }

    /// Parses a `kebab-case` Gherkin token into a [`ModelArchetype`].
    #[must_use]
    pub fn from_kebab_str(token: &str) -> Option<Self> {
        match token {
            "circular-dome" => Some(Self::CircularDome),
            "hollow-ring" => Some(Self::HollowRing),
            "concave-waisted" => Some(Self::ConcaveWaisted),
            "overhanging-wall" => Some(Self::OverhangingWall),
            "machined-plate" => Some(Self::MachinedPlate),
            "l-shaped-raised-boss" => Some(Self::LShapedRaisedBoss),
            "pocketed-plate-with-island" => Some(Self::PocketedPlateWithIsland),
            "prismatic-block" => Some(Self::PrismaticBlock),
            _ => None,
        }
    }

    /// Canonical relative filename materialized on disk for CLI/GUI drivers.
    #[must_use]
    pub const fn default_file_name(self) -> &'static str {
        match self {
            Self::CircularDome => "circular_dome.stl",
            Self::HollowRing => "hollow_ring.stl",
            Self::ConcaveWaisted => "concave_waisted.stl",
            Self::OverhangingWall => "overhanging_wall.stl",
            Self::MachinedPlate => "machined_plate.step",
            Self::LShapedRaisedBoss => "l_shaped_boss.stl",
            Self::PocketedPlateWithIsland => "pocketed_plate_island.step",
            Self::PrismaticBlock => "prismatic_block.step",
        }
    }

    /// File format produced by this archetype.
    #[must_use]
    pub const fn format(self) -> ModelFormat {
        match self {
            Self::MachinedPlate | Self::PocketedPlateWithIsland | Self::PrismaticBlock => {
                ModelFormat::Step
            }
            Self::CircularDome
            | Self::HollowRing
            | Self::ConcaveWaisted
            | Self::OverhangingWall
            | Self::LShapedRaisedBoss => ModelFormat::Stl,
        }
    }
}

/// Generated circular through-hole descriptor in model XY coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThroughHoleDescriptor {
    pub center_xy: DVec2,
    pub radius_mm: f64,
}

/// Structured geometric metadata emitted alongside every procedurally generated model archetype
/// so downstream stock presets, boundaries, sketches, and `Then` assertions auto-size from exact
/// `GenCtx`-driven dimensions without duplicating magic numbers.
#[derive(Debug, Clone, Default)]
pub struct ModelFeatures {
    pub archetype: Option<ModelArchetype>,
    pub file_name: String,
    pub format: ModelFormat,
    pub min_mm: DVec3,
    pub max_mm: DVec3,
    pub size_mm: DVec3,

    pub outer_radius_mm: Option<f64>,
    pub inner_hole_radius_mm: Option<f64>,
    pub base_height_mm: Option<f64>,
    pub bay_depth_mm: Option<f64>,
    pub y_end_mm: Option<f64>,
    pub overhang_z_mm: Option<f64>,
    pub overhang_reach_mm: Option<f64>,
    pub boss_bounds_xy: Option<(DVec2, DVec2)>,
    pub deck_z_mm: Option<f64>,
    pub boss_top_z_mm: Option<f64>,
    pub l_arm_mm: Option<f64>,
    pub island_center_xy: Option<DVec2>,
    pub island_radius_mm: Option<f64>,
    pub pocket_bounds_xy: Option<(DVec2, DVec2)>,
    pub pocket_floor_z_mm: Option<f64>,
    pub through_holes: Vec<ThroughHoleDescriptor>,
}

impl ModelFeatures {
    /// Constructs a baseline [`ModelFeatures`] from an axis-aligned bounding box `[min_mm, max_mm]`.
    #[must_use]
    pub fn from_bounds(
        archetype: Option<ModelArchetype>,
        file_name: impl Into<String>,
        format: ModelFormat,
        min_mm: DVec3,
        max_mm: DVec3,
    ) -> Self {
        Self {
            archetype,
            file_name: file_name.into(),
            format,
            min_mm,
            max_mm,
            size_mm: max_mm - min_mm,
            ..Self::default()
        }
    }

    /// Returns the geometric center of the part AABB in model coordinates.
    #[must_use]
    pub fn center_mm(&self) -> DVec3 {
        0.5 * (self.min_mm + self.max_mm)
    }

    /// Returns the half-extents `(size_x / 2, size_y / 2)` of the part AABB.
    #[must_use]
    pub fn half_size_xy(&self) -> DVec2 {
        DVec2::new(0.5 * self.size_mm.x, 0.5 * self.size_mm.y)
    }
}

/// Active-slot cursor and semantic tag registry carried by `BddWorld` for composable contextual
/// BDD scenarios.
#[derive(Debug, Clone, Default)]
pub struct WorldCursor {
    pub active_model_id: Option<String>,
    pub active_setup_idx: Option<usize>,
    pub active_op_idx: Option<usize>,
    pub active_tool_id: Option<String>,
    pub active_sketch_idx: Option<usize>,
    pub active_fixture_idx: Option<usize>,

    pub model_features: Option<ModelFeatures>,
    pub setup_tags: BTreeMap<SetupTag, usize>,
    pub op_tags: BTreeMap<OpTag, (usize, usize)>,
    pub op_params: BTreeMap<(usize, usize), OpContextParams>,
    pub sim_plan: ContextSimPlan,
}

impl WorldCursor {
    /// Resets all active slots, tags, model features, per-op params, and simulation plan state.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Returns the active setup index or a descriptive [`StepError::MissingState`].
    pub fn require_setup_idx(&self) -> Result<usize, StepError> {
        self.active_setup_idx.ok_or_else(|| {
            StepError::MissingState(
                "no active setup in WorldCursor; add a setup step before configuring operations or modifiers"
                    .to_string(),
            )
        })
    }

    /// Returns `(active_setup_idx, active_op_idx)` or a descriptive [`StepError::MissingState`].
    pub fn require_op_coords(&self) -> Result<(usize, usize), StepError> {
        let setup_idx = self.require_setup_idx()?;
        let op_idx = self.active_op_idx.ok_or_else(|| {
            StepError::MissingState(
                "no active operation in WorldCursor; add an operation step before applying operation modifiers"
                    .to_string(),
            )
        })?;
        Ok((setup_idx, op_idx))
    }

    /// Returns the recorded [`ModelFeatures`] or [`StepError::MissingState`].
    pub fn require_model_features(&self) -> Result<&ModelFeatures, StepError> {
        self.model_features.as_ref().ok_or_else(|| {
            StepError::MissingState(
                "no ModelFeatures recorded in WorldCursor; attach a 3D model archetype first"
                    .to_string(),
            )
        })
    }

    /// Associates semantic `tag` with `setup_idx`.
    pub fn tag_setup(&mut self, tag: SetupTag, setup_idx: usize) {
        self.setup_tags.insert(tag, setup_idx);
    }

    /// Looks up the setup index bound to `tag`.
    pub fn setup_by_tag(&self, tag: SetupTag) -> Result<usize, StepError> {
        self.setup_tags.get(&tag).copied().ok_or_else(|| {
            StepError::MissingState(format!("no setup tagged with SetupTag::{tag:?}"))
        })
    }

    /// Associates semantic `tag` with `(setup_idx, op_idx)`.
    pub fn tag_op(&mut self, tag: OpTag, setup_idx: usize, op_idx: usize) {
        self.op_tags.insert(tag, (setup_idx, op_idx));
    }

    /// Associates semantic `tag` with the currently active operation.
    pub fn tag_active_op(&mut self, tag: OpTag) -> Result<(usize, usize), StepError> {
        let coords = self.require_op_coords()?;
        self.op_tags.insert(tag, coords);
        Ok(coords)
    }

    /// Looks up `(setup_idx, op_idx)` bound to `tag`.
    pub fn op_by_tag(&self, tag: OpTag) -> Result<(usize, usize), StepError> {
        self.op_tags.get(&tag).copied().ok_or_else(|| {
            StepError::MissingState(format!("no operation tagged with OpTag::{tag:?}"))
        })
    }

    /// Stores `params` for operation coordinates `(setup_idx, op_idx)`.
    pub fn set_op_params(&mut self, coords: (usize, usize), params: OpContextParams) {
        self.op_params.insert(coords, params);
    }

    /// Returns a mutable reference to the [`OpContextParams`] for `coords` (inserting defaults if absent).
    pub fn op_params_mut(&mut self, coords: (usize, usize)) -> &mut OpContextParams {
        self.op_params.entry(coords).or_default()
    }

    /// Returns a mutable reference to the [`OpContextParams`] for the currently active operation.
    pub fn active_op_params_mut(&mut self) -> Result<&mut OpContextParams, StepError> {
        let coords = self.require_op_coords()?;
        Ok(self.op_params.entry(coords).or_default())
    }

    /// Returns the [`OpContextParams`] for `coords`, if recorded.
    #[must_use]
    pub fn op_params(&self, coords: (usize, usize)) -> Option<&OpContextParams> {
        self.op_params.get(&coords)
    }

    /// Resolves `tag` and returns its [`OpContextParams`], or [`StepError::MissingState`].
    pub fn op_params_by_tag(&self, tag: OpTag) -> Result<&OpContextParams, StepError> {
        let coords = self.op_by_tag(tag)?;
        self.op_params.get(&coords).ok_or_else(|| {
            StepError::MissingState(format!(
                "no OpContextParams recorded for OpTag::{tag:?} at {coords:?}"
            ))
        })
    }
}
