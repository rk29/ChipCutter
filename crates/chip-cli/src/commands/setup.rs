//! `chipcutter setup` — Setup creation, inspection, stock, WCS, model pose, rotary, post, and target body authoring
//! (`list`, `inspect`, `add`, `duplicate`, `remove`, `reorder`, `set-stock`, `set-wcs`, `set-model-pose`,
//! `set-rotary`, `set-post`, `set-target-bodies`).

use std::path::PathBuf;

use chip_cad::{BodyId, EdgeId, FaceId};
use chip_cam::{
    BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, FixtureKind, PinWcsZDatum, ProbedPinDatumSummary,
    ResolvedRotaryConfig, ResolvedSetup, ResolvedStockGeometry, RotaryAxisKind, RotaryDirection,
    RotaryDriveMode, RotaryUnwindMode, SetupModelTransform, StockAxis, StockConfig, StockTransform,
    WcsAxisRef, WcsFeaturePointRef, WcsOrientationMode, WcsOriginMode,
};
use chip_math::{DVec3, EvalContext, ParamLength};
use chip_project::{
    ProjectDocument, add_setup_in_project, duplicate_setup_in_project,
    move_setup_to_slot_in_project,
};
use clap::{Args, Subcommand};
use serde::Serialize;

use crate::{
    commands::{
        author_util::{
            dest_index_to_slot, find_setup_index, parse_box_anchor, parse_param_length_deferred,
            parse_param_vec2, parse_param_vec3, parse_u32_csv, parse_wcs_slot, print_json,
            save_project_to_dest,
        },
        load_primary_cad_for_project, load_project_or_chipz,
        workholding_plate::{
            FixturePlateDetailsJson, build_fixture_plate_details_json, find_fixture_plate_index,
            parse_pin_z_datum,
        },
    },
    io::CliExitCode,
};

#[derive(Debug, Subcommand)]
pub enum SetupCommands {
    /// List all Setups configured in a project.
    List(Box<SetupListArgs>),
    /// Inspect resolved WCS origin/axes, raw stock AABB, target part AABB, fixtures, and rotary envelope.
    Inspect(Box<SetupInspectArgs>),
    /// Add a new clamping Setup to a project.
    Add(Box<SetupAddArgs>),
    /// Duplicate an existing Setup immediately after it with a unique ID and dirty cloned operations.
    Duplicate(Box<SetupDuplicateArgs>),
    /// Remove a Setup from a project (updating any carryover references).
    Remove(Box<SetupRemoveArgs>),
    /// Reorder a Setup to a target 0-based index (propagating carryover dirty invalidation).
    Reorder(Box<SetupReorderArgs>),
    /// Configure stock geometry (`relative-box`, `fixed-box`, `relative-cylinder`, `fixed-cylinder`) and carryover.
    #[command(name = "set-stock")]
    SetStock(Box<SetupSetStockArgs>),
    /// Configure Setup WCS orientation, origin anchor, offsets, axis flips, and Z clocking.
    #[command(name = "set-wcs")]
    SetWcs(Box<SetupSetWcsArgs>),
    /// Orient and position the 3D CAD model independently for a single Setup (rigid SE(3) pose).
    #[command(name = "set-model-pose")]
    SetModelPose(Box<SetupSetModelPoseArgs>),
    /// Configure 4th-axis rotary kinematics (drive mode, axis, chuck dimensions, clearance, unwind).
    #[command(name = "set-rotary")]
    SetRotary(Box<SetupSetRotaryArgs>),
    /// Set a Setup's target post-processor profile ID.
    #[command(name = "set-post")]
    SetPost(Box<SetupSetPostArgs>),
    /// Set explicit target CAD body IDs for a Setup (`all`/`clear` resets to all part bodies).
    #[command(name = "set-target-bodies")]
    SetTargetBodies(Box<SetupSetTargetBodiesArgs>),
}

#[derive(Debug, Args)]
pub struct SetupListArgs {
    /// Path to `.chip.toml` project file or `.chipz` bundle.
    pub project: PathBuf,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SetupInspectArgs {
    /// Path to `.chip.toml` project file or `.chipz` bundle.
    pub project: PathBuf,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SetupAddArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Optional explicit Setup display name.
    #[arg(long)]
    pub name: Option<String>,
    /// Optional explicit unique Setup ID.
    #[arg(long)]
    pub id: Option<String>,
    /// Optional work offset slot (`g54`..`g59`).
    #[arg(long)]
    pub wcs_slot: Option<String>,
    /// Optional post-processor profile ID override.
    #[arg(long)]
    pub post: Option<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SetupDuplicateArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Source Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional custom name for the duplicated Setup.
    #[arg(long)]
    pub name: Option<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SetupRemoveArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Setup to remove (0-based index, ID, or name).
    #[arg(long)]
    pub setup: String,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SetupReorderArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Setup to move (0-based index, ID, or name).
    #[arg(long)]
    pub setup: String,
    /// Destination 0-based index (`0..setups.len()`).
    #[arg(long)]
    pub to: usize,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SetupSetStockArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Stock geometry mode (`relative-box`, `fixed-box`, `relative-cylinder`, `fixed-cylinder`).
    #[arg(long)]
    pub mode: Option<String>,
    /// RelativeBox `+X` (and symmetric `-X`) side allowance (`mm` or expression).
    #[arg(long)]
    pub side_x: Option<String>,
    /// RelativeBox `-X` side allowance (disables `symmetric_xy`).
    #[arg(long)]
    pub side_neg_x: Option<String>,
    /// RelativeBox `+Y` (and symmetric `-Y`) side allowance (`mm` or expression).
    #[arg(long)]
    pub side_y: Option<String>,
    /// RelativeBox `-Y` side allowance (disables `symmetric_xy`).
    #[arg(long)]
    pub side_neg_y: Option<String>,
    /// RelativeBox / RelativeCylinder top Z/axial allowance (`mm` or expression).
    #[arg(long)]
    pub top_offset: Option<String>,
    /// RelativeBox / RelativeCylinder bottom Z/axial allowance (`mm` or expression).
    #[arg(long)]
    pub bottom_offset: Option<String>,
    /// RelativeBox Pure-2D nominal sheet thickness Z (`mm` or expression).
    #[arg(long)]
    pub sheet_thickness: Option<String>,
    /// RelativeBox round-up stock dimension increment (`mm`; `0` disables rounding).
    #[arg(long)]
    pub round_increment: Option<f64>,
    /// FixedBox width along X (`mm` or expression).
    #[arg(long)]
    pub x: Option<String>,
    /// FixedBox depth along Y (`mm` or expression).
    #[arg(long)]
    pub y: Option<String>,
    /// FixedBox height along Z (`mm` or expression).
    #[arg(long)]
    pub z: Option<String>,
    /// FixedBox XY alignment (`center` or `front-left`).
    #[arg(long)]
    pub xy_align: Option<String>,
    /// FixedBox `front-left` X offset (`mm` or expression).
    #[arg(long, allow_hyphen_values = true)]
    pub xy_dx: Option<String>,
    /// FixedBox `front-left` Y offset (`mm` or expression).
    #[arg(long, allow_hyphen_values = true)]
    pub xy_dy: Option<String>,
    /// FixedBox Z alignment (`top`, `bottom`, or `center`).
    #[arg(long)]
    pub z_align: Option<String>,
    /// FixedBox Z allowance for `top` or `bottom` alignment (`mm` or expression).
    #[arg(long, allow_hyphen_values = true)]
    pub z_allowance: Option<String>,
    /// Cylindrical stock axis (`x`, `y`, or `z`).
    #[arg(long)]
    pub axis: Option<String>,
    /// RelativeCylinder radial allowance (`mm` or expression).
    #[arg(long)]
    pub radial_offset: Option<String>,
    /// FixedCylinder outer diameter (`mm` or expression).
    #[arg(long)]
    pub diameter: Option<String>,
    /// FixedCylinder axial length (`mm` or expression).
    #[arg(long)]
    pub length: Option<String>,
    /// FixedCylinder axial top allowance (`mm` or expression).
    #[arg(long, allow_hyphen_values = true)]
    pub axial_top_offset: Option<String>,
    /// Carry over machined stock from an upstream Setup ID (pass `none` to clear).
    #[arg(long)]
    pub carryover_from: Option<String>,
    /// Set stock X Euler rotation angle (`deg`) about nominal stock center in Setup WCS.
    #[arg(long, allow_hyphen_values = true)]
    pub rot_x: Option<f64>,
    /// Set stock Y Euler rotation angle (`deg`) about nominal stock center in Setup WCS.
    #[arg(long, allow_hyphen_values = true)]
    pub rot_y: Option<f64>,
    /// Set stock Z Euler rotation angle (`deg`) about nominal stock center in Setup WCS.
    #[arg(long, allow_hyphen_values = true)]
    pub rot_z: Option<f64>,
    /// Arbitrary 3D stock rotation axis `x,y,z` in Setup WCS (used together with `--rot-angle`).
    #[arg(long, allow_hyphen_values = true)]
    pub rot_axis: Option<String>,
    /// Rotation angle in degrees around `--rot-axis`.
    #[arg(long, allow_hyphen_values = true)]
    pub rot_angle: Option<f64>,
    /// Set stock X translation (`mm`) in Setup WCS.
    #[arg(long, allow_hyphen_values = true)]
    pub move_x: Option<f64>,
    /// Set stock Y translation (`mm`) in Setup WCS.
    #[arg(long, allow_hyphen_values = true)]
    pub move_y: Option<f64>,
    /// Set stock Z translation (`mm`) in Setup WCS.
    #[arg(long, allow_hyphen_values = true)]
    pub move_z: Option<f64>,
    /// Reset `Setup.stock_transform` to identity before applying any other transform flags.
    #[arg(long)]
    pub reset_transform: bool,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SetupSetWcsArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// WCS origin mode (`stock-box-point`, `model-box-point`, `selected-feature`, `fixture-pin`).
    #[arg(long)]
    pub origin: Option<String>,
    /// 27-point box anchor (e.g. `top-front-left`, `top-center`, `bottom-front-left`, `volumetric-center`, or `min,min,max`).
    #[arg(long)]
    pub anchor: Option<String>,
    /// Selected CAD feature origin (`edge-start:N`, `edge-mid:N`, `edge-end:N`, `circle-center:N`, `hole-top:N`, `hole-bottom:N`).
    #[arg(long)]
    pub feature: Option<String>,
    /// Fixture plate ID, name, or 0-based index (used with `--origin fixture-pin`).
    #[arg(long)]
    pub fixture: Option<String>,
    /// Dowel pin ID, name, or 0-based index on `--fixture` (used with `--origin fixture-pin`).
    #[arg(long)]
    pub pin: Option<String>,
    /// Z zero elevation datum for `--origin fixture-pin` (`stock-top`, `plate-top`, `pin-top`, `stock-bottom`).
    #[arg(long)]
    pub z_datum: Option<String>,
    /// Emit opt-in G-code probing macro header for the active reference datum pin (`true`/`false`).
    #[arg(long, num_args = 0..=1, default_missing_value = "true")]
    pub emit_probe_macro: Option<bool>,
    /// WCS orientation alignment mode (`model`, `selected-face-edge`, `select-z-x`, `select-xy-plane`).
    #[arg(long)]
    pub align: Option<String>,
    /// Face ID defining WCS `+Z` normal (used with `selected-face-edge`, `select-z-x`, or `select-xy-plane`).
    #[arg(long)]
    pub z_face: Option<u32>,
    /// Edge ID defining WCS `+Z` direction (used with `select-z-x`).
    #[arg(long)]
    pub z_edge: Option<u32>,
    /// Face ID defining WCS `+X` axis hint (used with `select-z-x`).
    #[arg(long)]
    pub x_face: Option<u32>,
    /// Edge ID defining WCS `+X` axis hint (used with `selected-face-edge`, `select-z-x`, or `select-xy-plane`).
    #[arg(long)]
    pub x_edge: Option<u32>,
    /// Additional signed WCS origin offset `x,y,z` (`mm` or expressions).
    #[arg(long, allow_hyphen_values = true)]
    pub offset: Option<String>,
    /// Flip WCS Z axis 180° (`--flip-z` or `--flip-z false`).
    #[arg(long, num_args = 0..=1, default_missing_value = "true")]
    pub flip_z: Option<bool>,
    /// Flip WCS X axis 180° (`--flip-x` or `--flip-x false`).
    #[arg(long, num_args = 0..=1, default_missing_value = "true")]
    pub flip_x: Option<bool>,
    /// Quarter-turn Z clocking steps (`0`, `1`, `2`, `3`).
    #[arg(long)]
    pub clock_90: Option<u8>,
    /// Arbitrary Z-axis rotation clocking in degrees (`extra_z_rot_deg`).
    #[arg(long, allow_hyphen_values = true)]
    pub clock_deg: Option<f64>,
    /// Optional work offset slot update (`g54`..`g59`).
    #[arg(long)]
    pub slot: Option<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SetupSetModelPoseArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Set X Euler rotation angle (`deg`).
    #[arg(long, allow_hyphen_values = true)]
    pub rot_x: Option<f64>,
    /// Set Y Euler rotation angle (`deg`).
    #[arg(long, allow_hyphen_values = true)]
    pub rot_y: Option<f64>,
    /// Set Z Euler rotation angle (`deg`).
    #[arg(long, allow_hyphen_values = true)]
    pub rot_z: Option<f64>,
    /// Arbitrary 3D rotation axis `x,y,z` (used together with `--rot-angle`).
    #[arg(long, allow_hyphen_values = true)]
    pub rot_axis: Option<String>,
    /// Rotation angle in degrees around `--rot-axis`.
    #[arg(long, allow_hyphen_values = true)]
    pub rot_angle: Option<f64>,
    /// Set X translation (`mm`).
    #[arg(long, allow_hyphen_values = true)]
    pub move_x: Option<f64>,
    /// Set Y translation (`mm`).
    #[arg(long, allow_hyphen_values = true)]
    pub move_y: Option<f64>,
    /// Set Z translation (`mm`).
    #[arg(long, allow_hyphen_values = true)]
    pub move_z: Option<f64>,
    /// Apply `+90° X` (`Y-Up -> Z-Up`) world rotation around posed model center.
    #[arg(long)]
    pub y_up_to_z_up: bool,
    /// Center posed XY bounds on `(0, 0)`.
    #[arg(long)]
    pub center_xy: bool,
    /// Drop posed bottom (`min Z`) to `Z = 0`.
    #[arg(long, conflicts_with = "align_top_z0")]
    pub drop_z0: bool,
    /// Align posed top (`max Z`) to `Z = 0`.
    #[arg(long, conflicts_with = "drop_z0")]
    pub align_top_z0: bool,
    /// Reset per-Setup model pose to identity before applying any other flags.
    #[arg(long)]
    pub reset: bool,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SetupSetRotaryArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Rotary drive mode (`disabled`, `2-linear`, `indexed`, `simultaneous`).
    #[arg(long)]
    pub mode: Option<String>,
    /// Rotary axis (`a`/`x`, `b`/`y`, `c`/`z`).
    #[arg(long)]
    pub axis: Option<String>,
    /// Positive angular rotation polarity (`ccw`/`right-hand` or `cw`/`left-hand`).
    #[arg(long)]
    pub direction: Option<String>,
    /// Explicit G-code rotary axis letter override (`A`, `B`, `C`, or `auto` to clear).
    #[arg(long)]
    pub axis_letter: Option<String>,
    /// Centerline perpendicular WCS offset `a,b` (`mm` or expressions).
    #[arg(long, allow_hyphen_values = true)]
    pub center_offset: Option<String>,
    /// Rotary chuck outer diameter (`mm` or expression).
    #[arg(long)]
    pub chuck_diameter: Option<String>,
    /// Rotary chuck jaw axial length (`mm` or expression).
    #[arg(long)]
    pub chuck_length: Option<String>,
    /// Which stock end holds the rotary chuck (`negative`/`-` or `positive`/`+`).
    #[arg(long)]
    pub chuck_side: Option<String>,
    /// Extra radial clearance outside stock outer radius for safe indexing (`mm` or expression).
    #[arg(long, alias = "clearance-offset")]
    pub clearance_radius: Option<String>,
    /// Angular unwind policy (`continuous`, `shortest`, `positive`).
    #[arg(long)]
    pub unwind: Option<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SetupSetPostArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Target post-processor profile ID (e.g. `grbl`, `linuxcnc`, `fanuc`, `haas_ngc`).
    #[arg(long)]
    pub post: String,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SetupSetTargetBodiesArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Comma-separated target body IDs (e.g. `0,1`), or `all`/`clear` to target all part bodies.
    #[arg(long)]
    pub bodies: String,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Serialize)]
struct AabbJson {
    min: [f64; 3],
    max: [f64; 3],
    size: [f64; 3],
}

impl From<chip_math::Aabb3> for AabbJson {
    fn from(a: chip_math::Aabb3) -> Self {
        let s = a.size();
        Self {
            min: [a.min.x, a.min.y, a.min.z],
            max: [a.max.x, a.max.y, a.max.z],
            size: [s.x, s.y, s.z],
        }
    }
}

#[derive(Debug, Serialize)]
struct FrameJson {
    origin_world_mm: [f64; 3],
    x_axis: [f64; 3],
    y_axis: [f64; 3],
    z_axis: [f64; 3],
}

#[derive(Debug, Serialize)]
struct RotaryEnvelopeJson {
    mode: RotaryDriveMode,
    axis: RotaryAxisKind,
    direction: RotaryDirection,
    axis_letter: char,
    center_wcs: [f64; 3],
    stock_u_min_mm: f64,
    stock_u_max_mm: f64,
    stock_outer_radius_mm: f64,
    clearance_radius_mm: f64,
    chuck_end_positive: bool,
    chuck_u_min_mm: f64,
    chuck_u_max_mm: f64,
    chuck_radius_mm: f64,
    unwind_mode: RotaryUnwindMode,
}

impl From<ResolvedRotaryConfig> for RotaryEnvelopeJson {
    fn from(r: ResolvedRotaryConfig) -> Self {
        Self {
            mode: r.mode,
            axis: r.axis,
            direction: r.direction,
            axis_letter: r.axis_letter,
            center_wcs: [r.center_wcs.x, r.center_wcs.y, r.center_wcs.z],
            stock_u_min_mm: r.stock_u_min,
            stock_u_max_mm: r.stock_u_max,
            stock_outer_radius_mm: r.stock_outer_radius_mm,
            clearance_radius_mm: r.clearance_radius_mm,
            chuck_end_positive: r.chuck_end_positive,
            chuck_u_min_mm: r.chuck_u_min,
            chuck_u_max_mm: r.chuck_u_max,
            chuck_radius_mm: r.chuck_radius_mm,
            unwind_mode: r.unwind_mode,
        }
    }
}

#[derive(Debug, Serialize)]
struct StockCylinderJson {
    axis: StockAxis,
    center_wcs: [f64; 3],
    axis_dir_wcs: [f64; 3],
    radius_mm: f64,
    min_axial_mm: f64,
    max_axial_mm: f64,
}

#[derive(Debug, Serialize)]
struct StockOrientedFrameJson {
    origin_wcs_mm: [f64; 3],
    x_axis: [f64; 3],
    y_axis: [f64; 3],
    z_axis: [f64; 3],
    local_size_mm: [f64; 3],
    is_axis_aligned: bool,
}

#[derive(Debug, Serialize)]
struct StockTransformJson {
    rotate_deg: [f64; 3],
    translate_mm: [f64; 3],
    is_identity: bool,
    has_xy_tilt: bool,
}

impl From<StockTransform> for StockTransformJson {
    fn from(t: StockTransform) -> Self {
        Self {
            rotate_deg: t.rotate_deg,
            translate_mm: t.translate_mm,
            is_identity: t.is_identity(),
            has_xy_tilt: t.has_xy_tilt(),
        }
    }
}

#[derive(Debug, Serialize)]
struct SetupPlateSummaryJson {
    fixture_id: String,
    fixture_name: String,
    enabled: bool,
    #[serde(flatten)]
    details: FixturePlateDetailsJson,
}

#[derive(Debug, Serialize)]
struct SetupModelTransformJson {
    rotate_deg: [f64; 3],
    translate_mm: [f64; 3],
}

impl From<SetupModelTransform> for SetupModelTransformJson {
    fn from(t: SetupModelTransform) -> Self {
        Self {
            rotate_deg: t.rotate_deg,
            translate_mm: t.translate_mm,
        }
    }
}

#[derive(Debug, Serialize)]
struct SetupInspectJson {
    index: usize,
    id: String,
    name: String,
    wcs_slot: String,
    post_profile: String,
    target_bodies: Vec<u32>,
    model_transform: SetupModelTransformJson,
    wcs_description: String,
    wcs_frame: FrameJson,
    stock_kind: String,
    stock_transform: StockTransformJson,
    stock_aabb_wcs: AabbJson,
    #[serde(skip_serializing_if = "Option::is_none")]
    stock_frame_wcs: Option<StockOrientedFrameJson>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stock_cylinder: Option<StockCylinderJson>,
    model_aabb_wcs: AabbJson,
    clearance_z_wcs: f64,
    retract_z_wcs: f64,
    fixture_count: usize,
    operation_count: usize,
    emit_probe_datum_macro: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    carryover_from_setup_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rotary_envelope: Option<RotaryEnvelopeJson>,
    #[serde(skip_serializing_if = "Option::is_none")]
    probed_pin_datum: Option<ProbedPinDatumSummary>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    fixture_plates: Vec<SetupPlateSummaryJson>,
}

fn build_setup_inspect_json(
    proj: &ProjectDocument,
    idx: usize,
    resolved: &ResolvedSetup,
) -> SetupInspectJson {
    let s = &proj.setups[idx];
    let f = resolved.frame;
    let eval_ctx = resolved.eval_context(proj.display_units);
    let fixture_plates: Vec<SetupPlateSummaryJson> = s
        .fixtures
        .iter()
        .filter_map(|fix| {
            let details = build_fixture_plate_details_json(fix, &eval_ctx)?;
            Some(SetupPlateSummaryJson {
                fixture_id: fix.id.clone(),
                fixture_name: fix.name.clone(),
                enabled: fix.enabled,
                details,
            })
        })
        .collect();
    let stock_frame_wcs = match resolved.stock {
        ResolvedStockGeometry::Box {
            local_half_extents_mm,
            frame_wcs,
            ..
        } => Some(StockOrientedFrameJson {
            origin_wcs_mm: [
                frame_wcs.origin_mm.x,
                frame_wcs.origin_mm.y,
                frame_wcs.origin_mm.z,
            ],
            x_axis: [frame_wcs.x_axis.x, frame_wcs.x_axis.y, frame_wcs.x_axis.z],
            y_axis: [frame_wcs.y_axis.x, frame_wcs.y_axis.y, frame_wcs.y_axis.z],
            z_axis: [frame_wcs.z_axis.x, frame_wcs.z_axis.y, frame_wcs.z_axis.z],
            local_size_mm: [
                2.0 * local_half_extents_mm.x,
                2.0 * local_half_extents_mm.y,
                2.0 * local_half_extents_mm.z,
            ],
            is_axis_aligned: resolved.stock.is_axis_aligned(),
        }),
        ResolvedStockGeometry::Cylinder { .. } => None,
    };
    let stock_cylinder = match resolved.stock {
        ResolvedStockGeometry::Cylinder {
            axis,
            center_wcs,
            axis_dir_wcs,
            radius_mm,
            min_axial_mm,
            max_axial_mm,
            ..
        } => Some(StockCylinderJson {
            axis,
            center_wcs: [center_wcs.x, center_wcs.y, center_wcs.z],
            axis_dir_wcs: [axis_dir_wcs.x, axis_dir_wcs.y, axis_dir_wcs.z],
            radius_mm,
            min_axial_mm,
            max_axial_mm,
        }),
        ResolvedStockGeometry::Box { .. } => None,
    };
    SetupInspectJson {
        index: idx,
        id: s.id.clone(),
        name: s.name.clone(),
        wcs_slot: s.wcs_slot.short_code().to_string(),
        post_profile: s.post_profile.clone(),
        target_bodies: s.target_bodies.iter().map(|b| b.0).collect(),
        model_transform: s.model_transform.into(),
        wcs_description: s.wcs.describe_origin_with_fixtures(&s.fixtures),
        wcs_frame: FrameJson {
            origin_world_mm: [f.origin_mm.x, f.origin_mm.y, f.origin_mm.z],
            x_axis: [f.x_axis.x, f.x_axis.y, f.x_axis.z],
            y_axis: [f.y_axis.x, f.y_axis.y, f.y_axis.z],
            z_axis: [f.z_axis.x, f.z_axis.y, f.z_axis.z],
        },
        stock_kind: s.stock.kind_label().to_string(),
        stock_transform: s.stock_transform.into(),
        stock_aabb_wcs: resolved.stock.aabb_wcs().into(),
        stock_frame_wcs,
        stock_cylinder,
        model_aabb_wcs: resolved.model_aabb_wcs.into(),
        clearance_z_wcs: resolved.clearance_z_wcs,
        retract_z_wcs: resolved.retract_z_wcs,
        fixture_count: s.fixtures.len(),
        operation_count: s.operations.len(),
        emit_probe_datum_macro: s.emit_probe_datum_macro,
        carryover_from_setup_id: s.carryover_from_setup_id.clone(),
        rotary_envelope: resolved.rotary.map(Into::into),
        probed_pin_datum: resolved.probed_pin_datum.clone(),
        fixture_plates,
    }
}

fn mark_setup_and_carryover_dirty(proj: &mut ProjectDocument, setup_idx: usize) {
    let changed_id = proj.setups[setup_idx].id.clone();
    for op in &mut proj.setups[setup_idx].operations {
        op.mark_dirty();
    }
    for s in &mut proj.setups {
        if s.carryover_from_setup_id.as_deref() == Some(changed_id.as_str()) {
            for op in &mut s.operations {
                op.mark_dirty();
            }
        }
    }
}

#[inline(never)]
pub fn dispatch_setup(cmd: SetupCommands) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    match cmd {
        SetupCommands::List(args) => run_setup_list(*args),
        SetupCommands::Inspect(args) => run_setup_inspect(*args),
        SetupCommands::Add(args) => run_setup_add(*args),
        SetupCommands::Duplicate(args) => run_setup_duplicate(*args),
        SetupCommands::Remove(args) => run_setup_remove(*args),
        SetupCommands::Reorder(args) => run_setup_reorder(*args),
        SetupCommands::SetStock(args) => run_setup_set_stock(*args),
        SetupCommands::SetWcs(args) => run_setup_set_wcs(*args),
        SetupCommands::SetModelPose(args) => run_setup_set_model_pose(*args),
        SetupCommands::SetRotary(args) => run_setup_set_rotary(*args),
        SetupCommands::SetPost(args) => run_setup_set_post(*args),
        SetupCommands::SetTargetBodies(args) => run_setup_set_target_bodies(*args),
    }
}

#[inline(never)]
pub fn run_setup_list(args: SetupListArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&args.project)?;
    let proj = &loaded.proj;

    #[derive(Serialize)]
    struct Row {
        index: usize,
        id: String,
        name: String,
        wcs_slot: String,
        post_profile: String,
        stock_kind: String,
        rotary_mode: RotaryDriveMode,
        operation_count: usize,
        fixture_count: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        carryover_from_setup_id: Option<String>,
    }

    let rows: Vec<Row> = proj
        .setups
        .iter()
        .enumerate()
        .map(|(idx, s)| Row {
            index: idx,
            id: s.id.clone(),
            name: s.name.clone(),
            wcs_slot: s.wcs_slot.short_code().to_string(),
            post_profile: s.post_profile.clone(),
            stock_kind: s.stock.kind_label().to_string(),
            rotary_mode: s.rotary.mode,
            operation_count: s.operations.len(),
            fixture_count: s.fixtures.len(),
            carryover_from_setup_id: s.carryover_from_setup_id.clone(),
        })
        .collect();

    if args.json {
        print_json(&rows)?;
    } else {
        crate::cli_println!("=== Setups in '{}' ({}) ===", proj.project_name, rows.len());
        for r in &rows {
            crate::cli_println!(
                "  #{}: [{}] {} | {} | post={} | {} | {} op(s), {} fixture(s)",
                r.index,
                r.id,
                r.name,
                r.wcs_slot,
                r.post_profile,
                r.stock_kind,
                r.operation_count,
                r.fixture_count
            );
        }
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_setup_inspect(
    args: SetupInspectArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&args.project)?;
    let proj = &loaded.proj;
    let idx = find_setup_index(proj, args.setup.as_deref())?;
    let cad_doc = load_primary_cad_for_project(proj, loaded.dir.as_deref())?;
    let resolved =
        proj.setups[idx].resolve_with_sketches(&cad_doc, &proj.sketches, proj.display_units)?;
    let info = build_setup_inspect_json(proj, idx, &resolved);

    if args.json {
        print_json(&info)?;
    } else {
        crate::cli_println!(
            "=== Setup #{}: {} [{}] ({}) ===",
            info.index,
            info.name,
            info.id,
            info.wcs_slot
        );
        crate::cli_println!("Post:         {}", info.post_profile);
        if !proj.setups[idx].model_transform.is_identity() {
            crate::cli_println!(
                "Model Pose:   rot=({:.2}°, {:.2}°, {:.2}°)  move=({:.3}, {:.3}, {:.3}) mm",
                info.model_transform.rotate_deg[0],
                info.model_transform.rotate_deg[1],
                info.model_transform.rotate_deg[2],
                info.model_transform.translate_mm[0],
                info.model_transform.translate_mm[1],
                info.model_transform.translate_mm[2],
            );
        }
        crate::cli_println!("WCS Zero:     {}", info.wcs_description);
        crate::cli_println!(
            "WCS Origin:   ({:.3}, {:.3}, {:.3}) mm",
            info.wcs_frame.origin_world_mm[0],
            info.wcs_frame.origin_world_mm[1],
            info.wcs_frame.origin_world_mm[2]
        );
        crate::cli_println!(
            "Stock ({}): X:[{:.2}..{:.2}] Y:[{:.2}..{:.2}] Z:[{:.2}..{:.2}] mm ({:.2}x{:.2}x{:.2})",
            info.stock_kind,
            info.stock_aabb_wcs.min[0],
            info.stock_aabb_wcs.max[0],
            info.stock_aabb_wcs.min[1],
            info.stock_aabb_wcs.max[1],
            info.stock_aabb_wcs.min[2],
            info.stock_aabb_wcs.max[2],
            info.stock_aabb_wcs.size[0],
            info.stock_aabb_wcs.size[1],
            info.stock_aabb_wcs.size[2],
        );
        if !proj.setups[idx].stock_transform.is_identity() {
            crate::cli_println!(
                "Stock Xform:  rot=({:.2}°, {:.2}°, {:.2}°)  move=({:.3}, {:.3}, {:.3}) mm{}",
                info.stock_transform.rotate_deg[0],
                info.stock_transform.rotate_deg[1],
                info.stock_transform.rotate_deg[2],
                info.stock_transform.translate_mm[0],
                info.stock_transform.translate_mm[1],
                info.stock_transform.translate_mm[2],
                if info.stock_transform.has_xy_tilt {
                    " [XY-tilted -> Tri-Dexel]"
                } else {
                    ""
                },
            );
        }
        crate::cli_println!(
            "Part AABB:    X:[{:.2}..{:.2}] Y:[{:.2}..{:.2}] Z:[{:.2}..{:.2}] mm",
            info.model_aabb_wcs.min[0],
            info.model_aabb_wcs.max[0],
            info.model_aabb_wcs.min[1],
            info.model_aabb_wcs.max[1],
            info.model_aabb_wcs.min[2],
            info.model_aabb_wcs.max[2],
        );
        crate::cli_println!(
            "Z Planes:     Clearance={:.2} mm | Retract={:.2} mm | Fixtures={} | Ops={}",
            info.clearance_z_wcs,
            info.retract_z_wcs,
            info.fixture_count,
            info.operation_count
        );
        if let Some(rot) = &info.rotary_envelope {
            crate::cli_println!(
                "Rotary:       {:?} ({}-axis) | R_stock={:.2} mm | R_clear={:.2} mm | U:[{:.2}..{:.2}] mm | Chuck U:[{:.2}..{:.2}] mm",
                rot.mode,
                rot.axis_letter,
                rot.stock_outer_radius_mm,
                rot.clearance_radius_mm,
                rot.stock_u_min_mm,
                rot.stock_u_max_mm,
                rot.chuck_u_min_mm,
                rot.chuck_u_max_mm
            );
        }
        if let Some(pin) = &info.probed_pin_datum {
            crate::cli_println!(
                "Datum Pin:    '{}' ({}) @ grid ({}, {}) Ø{:.2} mm | Z={} | WCS anchored={} | Probe macro={}",
                pin.pin_name,
                pin.fixture_name,
                pin.grid_coord.col,
                pin.grid_coord.row,
                pin.pin_diameter_mm,
                pin.z_datum.label(),
                pin.wcs_anchored_to_pin,
                info.emit_probe_datum_macro
            );
            crate::cli_println!(
                "  Offsets:    WCS from Pin=({:+.3}, {:+.3}) mm | Part Ctr from Pin=({:+.3}, {:+.3}) mm",
                pin.wcs_origin_from_pin_xy_mm[0],
                pin.wcs_origin_from_pin_xy_mm[1],
                pin.part_center_from_pin_xy_mm[0],
                pin.part_center_from_pin_xy_mm[1]
            );
        }
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_setup_add(args: SetupAddArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let (new_idx, _) = add_setup_in_project(&mut proj);
    if let Some(id) = args.id {
        if id.trim().is_empty() {
            return Err("--id must not be empty".into());
        }
        if proj
            .setups
            .iter()
            .enumerate()
            .any(|(i, s)| i != new_idx && s.id == id)
        {
            return Err(format!("setup ID '{id}' already exists").into());
        }
        proj.setups[new_idx].id = id;
    }
    if let Some(name) = args.name {
        proj.setups[new_idx].name = name;
    }
    if let Some(slot) = args.wcs_slot {
        proj.setups[new_idx].wcs_slot = parse_wcs_slot(&slot)?;
    }
    if let Some(post) = args.post {
        proj.setups[new_idx].post_profile = post;
    }
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let s = &proj.setups[new_idx];

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            index: usize,
            id: String,
            name: String,
            wcs_slot: String,
            post_profile: String,
            output_path: String,
        }
        print_json(&Resp {
            index: new_idx,
            id: s.id.clone(),
            name: s.name.clone(),
            wcs_slot: s.wcs_slot.short_code().to_string(),
            post_profile: s.post_profile.clone(),
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Added setup #{new_idx} '{}' ({}, {}) -> {}",
            s.id,
            s.name,
            s.wcs_slot.short_code(),
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_setup_duplicate(
    args: SetupDuplicateArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let src_idx = find_setup_index(&proj, args.setup.as_deref())?;
    let new_idx =
        duplicate_setup_in_project(&mut proj, src_idx).ok_or("failed to duplicate setup")?;
    if let Some(name) = args.name {
        proj.setups[new_idx].name = name;
    }
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let s = &proj.setups[new_idx];

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            source_index: usize,
            index: usize,
            id: String,
            name: String,
            output_path: String,
        }
        print_json(&Resp {
            source_index: src_idx,
            index: new_idx,
            id: s.id.clone(),
            name: s.name.clone(),
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Duplicated setup #{src_idx} -> #{new_idx} '{}' ({}) in {}",
            s.id,
            s.name,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_setup_remove(args: SetupRemoveArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    if proj.setups.len() <= 1 {
        return Err("cannot remove the last remaining setup in a project".into());
    }
    let idx = find_setup_index(&proj, Some(&args.setup))?;
    let removed = proj.setups.remove(idx);
    // Clear any downstream carryover references to the removed setup
    for s in &mut proj.setups {
        if s.carryover_from_setup_id.as_deref() == Some(removed.id.as_str()) {
            s.carryover_from_setup_id = None;
            for op in &mut s.operations {
                op.mark_dirty();
            }
        }
    }
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            removed_id: String,
            removed_name: String,
            remaining_setups: usize,
            output_path: String,
        }
        print_json(&Resp {
            removed_id: removed.id,
            removed_name: removed.name,
            remaining_setups: proj.setups.len(),
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Removed setup '{}' ({}) from {}",
            removed.id,
            removed.name,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_setup_reorder(
    args: SetupReorderArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let from_idx = find_setup_index(&proj, Some(&args.setup))?;
    let slot = dest_index_to_slot(proj.setups.len(), from_idx, args.to)?;
    let new_idx = move_setup_to_slot_in_project(&mut proj, from_idx, slot).unwrap_or(from_idx);
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let order: Vec<String> = proj.setups.iter().map(|s| s.id.clone()).collect();

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_id: String,
            from_index: usize,
            to_index: usize,
            setup_order: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            setup_id: proj.setups[new_idx].id.clone(),
            from_index: from_idx,
            to_index: new_idx,
            setup_order: order,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Reordered setup '{}' from #{from_idx} to #{new_idx} -> {}",
            proj.setups[new_idx].id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

fn parse_stock_axis(raw: &str) -> Result<StockAxis, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "x" => Ok(StockAxis::X),
        "y" => Ok(StockAxis::Y),
        "z" => Ok(StockAxis::Z),
        other => Err(format!("invalid --axis '{other}'; expected x, y, or z")),
    }
}

#[inline(never)]
pub fn run_setup_set_stock(
    args: SetupSetStockArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_setup_index(&proj, args.setup.as_deref())?;
    let ctx = EvalContext::new(proj.display_units);

    if let Some(ref mode_raw) = args.mode {
        match mode_raw
            .trim()
            .to_ascii_lowercase()
            .replace('_', "-")
            .as_str()
        {
            "relative-box" => {
                if !matches!(proj.setups[idx].stock, StockConfig::RelativeBox { .. }) {
                    proj.setups[idx].stock = StockConfig::default();
                }
            }
            "fixed-box" => {
                if !matches!(proj.setups[idx].stock, StockConfig::FixedBox { .. }) {
                    proj.setups[idx].stock = StockConfig::FixedBox {
                        width_x: ParamLength::from_mm(100.0),
                        depth_y: ParamLength::from_mm(100.0),
                        height_z: ParamLength::from_mm(20.0),
                        xy_align: FixedBoxXyAlign::CenterXy,
                        z_align: FixedBoxZAlign::default(),
                    };
                }
            }
            "relative-cylinder" => {
                if !matches!(proj.setups[idx].stock, StockConfig::RelativeCylinder { .. }) {
                    proj.setups[idx].stock = StockConfig::RelativeCylinder {
                        axis: StockAxis::Z,
                        radial_offset: ParamLength::from_mm(2.0),
                        top_offset: ParamLength::from_mm(1.0),
                        bottom_offset: ParamLength::from_mm(0.0),
                    };
                }
            }
            "fixed-cylinder" => {
                if !matches!(proj.setups[idx].stock, StockConfig::FixedCylinder { .. }) {
                    proj.setups[idx].stock = StockConfig::FixedCylinder {
                        axis: StockAxis::Z,
                        diameter: ParamLength::from_mm(50.0),
                        length: ParamLength::from_mm(100.0),
                        axial_top_offset: ParamLength::from_mm(1.0),
                    };
                }
            }
            other => {
                return Err(format!(
                    "invalid --mode '{other}'; expected relative-box, fixed-box, relative-cylinder, or fixed-cylinder"
                )
                .into());
            }
        }
    }

    match &mut proj.setups[idx].stock {
        StockConfig::RelativeBox {
            side_pos_x,
            side_neg_x,
            side_pos_y,
            side_neg_y,
            symmetric_xy,
            top_offset_z,
            bottom_offset_z,
            sheet_thickness_z,
            round_increment_mm,
        } => {
            if let Some(ref sx) = args.side_x {
                let v = parse_param_length_deferred(sx, &ctx)?;
                *side_pos_x = v.clone();
                if args.side_neg_x.is_none() && *symmetric_xy {
                    *side_neg_x = v;
                }
            }
            if let Some(ref snx) = args.side_neg_x {
                *side_neg_x = parse_param_length_deferred(snx, &ctx)?;
                *symmetric_xy = false;
            }
            if let Some(ref sy) = args.side_y {
                let v = parse_param_length_deferred(sy, &ctx)?;
                *side_pos_y = v.clone();
                if args.side_neg_y.is_none() && *symmetric_xy {
                    *side_neg_y = v;
                }
            }
            if let Some(ref sny) = args.side_neg_y {
                *side_neg_y = parse_param_length_deferred(sny, &ctx)?;
                *symmetric_xy = false;
            }
            if let Some(ref top) = args.top_offset {
                *top_offset_z = parse_param_length_deferred(top, &ctx)?;
            }
            if let Some(ref bot) = args.bottom_offset {
                *bottom_offset_z = parse_param_length_deferred(bot, &ctx)?;
            }
            if let Some(ref st) = args.sheet_thickness {
                *sheet_thickness_z = parse_param_length_deferred(st, &ctx)?;
            }
            if let Some(inc) = args.round_increment {
                if !inc.is_finite() || inc < 0.0 {
                    return Err("invalid --round-increment: must be finite and >= 0".into());
                }
                *round_increment_mm = if inc > 1e-6 { Some(inc) } else { None };
            }
        }
        StockConfig::FixedBox {
            width_x,
            depth_y,
            height_z,
            xy_align,
            z_align,
        } => {
            if let Some(ref v) = args.x {
                *width_x = parse_param_length_deferred(v, &ctx)?;
            }
            if let Some(ref v) = args.y {
                *depth_y = parse_param_length_deferred(v, &ctx)?;
            }
            if let Some(ref v) = args.z {
                *height_z = parse_param_length_deferred(v, &ctx)?;
            }
            if let Some(ref align) = args.xy_align {
                match align.trim().to_ascii_lowercase().replace('_', "-").as_str() {
                    "center" | "center-xy" => *xy_align = FixedBoxXyAlign::CenterXy,
                    "front-left" | "offset-from-front-left" => {
                        let dx = match &args.xy_dx {
                            Some(s) => parse_param_length_deferred(s, &ctx)?,
                            None => ParamLength::from_mm(0.0),
                        };
                        let dy = match &args.xy_dy {
                            Some(s) => parse_param_length_deferred(s, &ctx)?,
                            None => ParamLength::from_mm(0.0),
                        };
                        *xy_align = FixedBoxXyAlign::OffsetFromFrontLeft { dx, dy };
                    }
                    other => {
                        return Err(format!(
                            "invalid --xy-align '{other}'; expected center or front-left"
                        )
                        .into());
                    }
                }
            } else if args.xy_dx.is_some() || args.xy_dy.is_some() {
                let (cur_dx, cur_dy) = match xy_align {
                    FixedBoxXyAlign::OffsetFromFrontLeft { dx, dy } => (dx.clone(), dy.clone()),
                    FixedBoxXyAlign::CenterXy => {
                        (ParamLength::from_mm(0.0), ParamLength::from_mm(0.0))
                    }
                    FixedBoxXyAlign::PerAxis { x, y } => {
                        let dx = match x {
                            chip_cam::FixedBoxAxisAlign::OffsetFromMin { offset } => offset.clone(),
                            _ => ParamLength::from_mm(0.0),
                        };
                        let dy = match y {
                            chip_cam::FixedBoxAxisAlign::OffsetFromMin { offset } => offset.clone(),
                            _ => ParamLength::from_mm(0.0),
                        };
                        (dx, dy)
                    }
                };
                *xy_align = FixedBoxXyAlign::OffsetFromFrontLeft {
                    dx: match &args.xy_dx {
                        Some(s) => parse_param_length_deferred(s, &ctx)?,
                        None => cur_dx,
                    },
                    dy: match &args.xy_dy {
                        Some(s) => parse_param_length_deferred(s, &ctx)?,
                        None => cur_dy,
                    },
                };
            }
            if let Some(ref za) = args.z_align {
                let allow = match &args.z_allowance {
                    Some(s) => parse_param_length_deferred(s, &ctx)?,
                    None => ParamLength::from_mm(1.0),
                };
                match za.trim().to_ascii_lowercase().replace('_', "-").as_str() {
                    "top" | "offset-from-top" => {
                        *z_align = FixedBoxZAlign::OffsetFromTop {
                            top_allowance: allow,
                        };
                    }
                    "bottom" | "offset-from-bottom" => {
                        *z_align = FixedBoxZAlign::OffsetFromBottom {
                            bottom_allowance: allow,
                        };
                    }
                    "center" | "center-z" => *z_align = FixedBoxZAlign::CenterZ,
                    other => {
                        return Err(format!(
                            "invalid --z-align '{other}'; expected top, bottom, or center"
                        )
                        .into());
                    }
                }
            } else if let Some(ref allow_s) = args.z_allowance {
                let allow = parse_param_length_deferred(allow_s, &ctx)?;
                match z_align {
                    FixedBoxZAlign::OffsetFromTop { top_allowance } => *top_allowance = allow,
                    FixedBoxZAlign::OffsetFromBottom { bottom_allowance } => {
                        *bottom_allowance = allow
                    }
                    FixedBoxZAlign::CenterZ => {
                        *z_align = FixedBoxZAlign::OffsetFromTop {
                            top_allowance: allow,
                        };
                    }
                }
            }
        }
        StockConfig::RelativeCylinder {
            axis,
            radial_offset,
            top_offset,
            bottom_offset,
        } => {
            if let Some(ref a) = args.axis {
                *axis = parse_stock_axis(a)?;
            }
            if let Some(ref r) = args.radial_offset {
                *radial_offset = parse_param_length_deferred(r, &ctx)?;
            }
            if let Some(ref t) = args.top_offset {
                *top_offset = parse_param_length_deferred(t, &ctx)?;
            }
            if let Some(ref b) = args.bottom_offset {
                *bottom_offset = parse_param_length_deferred(b, &ctx)?;
            }
        }
        StockConfig::FixedCylinder {
            axis,
            diameter,
            length,
            axial_top_offset,
        } => {
            if let Some(ref a) = args.axis {
                *axis = parse_stock_axis(a)?;
            }
            if let Some(ref d) = args.diameter {
                *diameter = parse_param_length_deferred(d, &ctx)?;
            }
            if let Some(ref l) = args.length {
                *length = parse_param_length_deferred(l, &ctx)?;
            }
            if let Some(ref ato) = args.axial_top_offset {
                *axial_top_offset = parse_param_length_deferred(ato, &ctx)?;
            }
        }
    }

    if let Some(ref carry) = args.carryover_from {
        let trimmed = carry.trim();
        if trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case("none")
            || trimmed.eq_ignore_ascii_case("clear")
        {
            proj.setups[idx].carryover_from_setup_id = None;
        } else {
            let src_idx = find_setup_index(&proj, Some(trimmed))?;
            if src_idx == idx {
                return Err("a setup cannot carry over stock from itself".into());
            }
            let src_id = proj.setups[src_idx].id.clone();
            proj.setups[idx].carryover_from_setup_id = Some(src_id);
        }
    }

    if args.rot_axis.is_some() != args.rot_angle.is_some() {
        return Err("--rot-axis and --rot-angle must be specified together".into());
    }

    let mut stock_xf = if args.reset_transform {
        StockTransform::IDENTITY
    } else {
        proj.setups[idx].stock_transform
    };
    if let (Some(axis_raw), Some(angle_deg)) = (&args.rot_axis, args.rot_angle) {
        let axis = parse_vec3_csv(axis_raw, "--rot-axis")?;
        stock_xf = stock_xf.rotated_axis_angle_deg(axis, angle_deg)?;
    }
    if let Some(rx) = args.rot_x {
        stock_xf.rotate_deg[0] = rx;
    }
    if let Some(ry) = args.rot_y {
        stock_xf.rotate_deg[1] = ry;
    }
    if let Some(rz) = args.rot_z {
        stock_xf.rotate_deg[2] = rz;
    }
    if let Some(tx) = args.move_x {
        stock_xf.translate_mm[0] = tx;
    }
    if let Some(ty) = args.move_y {
        stock_xf.translate_mm[1] = ty;
    }
    if let Some(tz) = args.move_z {
        stock_xf.translate_mm[2] = tz;
    }
    stock_xf.validate()?;
    proj.setups[idx].stock_transform = stock_xf;

    mark_setup_and_carryover_dirty(&mut proj, idx);
    let cad_doc = load_primary_cad_for_project(&proj, args.project.parent())?;
    let resolved =
        proj.setups[idx].resolve_with_sketches(&cad_doc, &proj.sketches, proj.display_units)?;
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let info = build_setup_inspect_json(&proj, idx, &resolved);

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            output_path: String,
            setup: SetupInspectJson,
        }
        print_json(&Resp {
            output_path: dest.display().to_string(),
            setup: info,
        })?;
    } else {
        crate::cli_println!(
            "Updated stock for setup '{}' ({}: {:.2}x{:.2}x{:.2} mm) -> {}",
            info.id,
            info.stock_kind,
            info.stock_aabb_wcs.size[0],
            info.stock_aabb_wcs.size[1],
            info.stock_aabb_wcs.size[2],
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

fn resolve_plate_pin_id(fixture: &chip_cam::FixtureBody, filter: &str) -> Result<String, String> {
    let raw = filter.trim();
    if raw.is_empty() {
        return Err("--pin must not be empty".to_string());
    }
    let FixtureKind::FixturePlate { pins, .. } = &fixture.kind else {
        return Err(format!("fixture '{}' is not a FixturePlate", fixture.id));
    };
    if let Some(pin) = pins
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(raw) || p.name.eq_ignore_ascii_case(raw))
    {
        return Ok(pin.id.clone());
    }
    if let Ok(idx) = raw.parse::<usize>()
        && let Some(pin) = pins.get(idx)
    {
        return Ok(pin.id.clone());
    }
    Err(format!(
        "dowel pin '{raw}' not found on fixture plate '{}'",
        fixture.id
    ))
}

fn parse_feature_point_ref(
    raw: &str,
    cad_doc: &chip_cad::CadDocument,
) -> Result<WcsFeaturePointRef, String> {
    let (kind, id_str) = raw.split_once(':').ok_or_else(|| {
        format!("invalid --feature '{raw}'; expected '<kind>:<id>' (e.g. edge-start:0, edge-mid:1, circle-center:2, hole-top:4)")
    })?;
    let idx: u32 = id_str
        .trim()
        .parse()
        .map_err(|_| format!("invalid entity ID '{id_str}' in --feature"))?;
    match kind.trim().to_ascii_lowercase().replace('_', "-").as_str() {
        "edge-start" => Ok(WcsFeaturePointRef::EdgeStart(
            cad_doc
                .bind_edge(EdgeId(idx))
                .ok_or_else(|| format!("edge #{idx} not found in CAD model"))?,
        )),
        "edge-mid" | "edge-midpoint" => Ok(WcsFeaturePointRef::EdgeMidpoint(
            cad_doc
                .bind_edge(EdgeId(idx))
                .ok_or_else(|| format!("edge #{idx} not found in CAD model"))?,
        )),
        "edge-end" => Ok(WcsFeaturePointRef::EdgeEnd(
            cad_doc
                .bind_edge(EdgeId(idx))
                .ok_or_else(|| format!("edge #{idx} not found in CAD model"))?,
        )),
        "circle-center" => Ok(WcsFeaturePointRef::CircleCenter(
            cad_doc
                .bind_edge(EdgeId(idx))
                .ok_or_else(|| format!("edge #{idx} not found in CAD model"))?,
        )),
        "hole-top" => Ok(WcsFeaturePointRef::HoleAxisCenter {
            hole_face: cad_doc
                .bind_face(FaceId(idx))
                .ok_or_else(|| format!("face #{idx} not found in CAD model"))?,
            top_rim: true,
        }),
        "hole-bottom" => Ok(WcsFeaturePointRef::HoleAxisCenter {
            hole_face: cad_doc
                .bind_face(FaceId(idx))
                .ok_or_else(|| format!("face #{idx} not found in CAD model"))?,
            top_rim: false,
        }),
        other => Err(format!(
            "invalid --feature kind '{other}'; expected edge-start, edge-mid, edge-end, circle-center, hole-top, or hole-bottom"
        )),
    }
}

#[inline(never)]
pub fn run_setup_set_wcs(args: SetupSetWcsArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_setup_index(&proj, args.setup.as_deref())?;
    let cad_doc = load_primary_cad_for_project(&proj, args.project.parent())?;
    let ctx = EvalContext::new(proj.display_units);

    if let Some(ref slot) = args.slot {
        proj.setups[idx].wcs_slot = parse_wcs_slot(slot)?;
    }

    // 1. Origin mode
    if let Some(ref origin_raw) = args.origin {
        let anchor = match &args.anchor {
            Some(a) => parse_box_anchor(a)?,
            None => match proj.setups[idx].wcs.origin {
                WcsOriginMode::StockBoxPoint { anchor }
                | WcsOriginMode::ModelBoxPoint { anchor } => anchor,
                WcsOriginMode::SelectedCadFeature { .. }
                | WcsOriginMode::FixtureDatumPin { .. } => BoxAnchor27::TOP_FRONT_LEFT,
            },
        };
        match origin_raw
            .trim()
            .to_ascii_lowercase()
            .replace('_', "-")
            .as_str()
        {
            "stock-box-point" | "stock" => {
                proj.setups[idx].wcs.origin = WcsOriginMode::StockBoxPoint { anchor };
            }
            "model-box-point" | "model" => {
                proj.setups[idx].wcs.origin = WcsOriginMode::ModelBoxPoint { anchor };
            }
            "selected-feature" | "selected-cad-feature" | "feature" => {
                let feat_raw = args
                    .feature
                    .as_deref()
                    .ok_or("--origin selected-feature requires --feature <kind:id>")?;
                let feature = parse_feature_point_ref(feat_raw, &cad_doc)?;
                proj.setups[idx].wcs.origin = WcsOriginMode::SelectedCadFeature { feature };
            }
            "fixture-pin" | "fixture-datum-pin" | "pin" => {
                let fix_raw = args
                    .fixture
                    .as_deref()
                    .ok_or("--origin fixture-pin requires --fixture <id>")?;
                let pin_raw = args
                    .pin
                    .as_deref()
                    .ok_or("--origin fixture-pin requires --pin <id>")?;
                let f_idx = find_fixture_plate_index(&proj.setups[idx], fix_raw)?;
                let fixture_id = proj.setups[idx].fixtures[f_idx].id.clone();
                let pin_id = resolve_plate_pin_id(&proj.setups[idx].fixtures[f_idx], pin_raw)?;
                let z_datum = match &args.z_datum {
                    Some(raw) => parse_pin_z_datum(raw)?,
                    None => PinWcsZDatum::StockTop,
                };
                proj.setups[idx].wcs.origin = WcsOriginMode::FixtureDatumPin {
                    fixture_id,
                    pin_id,
                    z_datum,
                };
            }
            other => {
                return Err(format!(
                    "invalid --origin '{other}'; expected stock-box-point, model-box-point, selected-feature, or fixture-pin"
                )
                .into());
            }
        }
    } else if let Some(ref anchor_raw) = args.anchor {
        let anchor = parse_box_anchor(anchor_raw)?;
        match &mut proj.setups[idx].wcs.origin {
            WcsOriginMode::StockBoxPoint { anchor: a }
            | WcsOriginMode::ModelBoxPoint { anchor: a } => *a = anchor,
            WcsOriginMode::SelectedCadFeature { .. } | WcsOriginMode::FixtureDatumPin { .. } => {
                proj.setups[idx].wcs.origin = WcsOriginMode::StockBoxPoint { anchor };
            }
        }
    } else if let Some(ref feat_raw) = args.feature {
        let feature = parse_feature_point_ref(feat_raw, &cad_doc)?;
        proj.setups[idx].wcs.origin = WcsOriginMode::SelectedCadFeature { feature };
    } else if args.fixture.is_some() || args.pin.is_some() || args.z_datum.is_some() {
        if let Some(ref zd_raw) = args.z_datum
            && args.fixture.is_none()
            && args.pin.is_none()
            && let WcsOriginMode::FixtureDatumPin { z_datum, .. } = &mut proj.setups[idx].wcs.origin
        {
            *z_datum = parse_pin_z_datum(zd_raw)?;
        } else {
            let fix_raw = args
                .fixture
                .as_deref()
                .ok_or("specifying --pin or --z-datum without an existing fixture-pin origin requires --fixture <id>")?;
            let pin_raw = args
                .pin
                .as_deref()
                .ok_or("specifying --fixture requires --pin <id>")?;
            let f_idx = find_fixture_plate_index(&proj.setups[idx], fix_raw)?;
            let fixture_id = proj.setups[idx].fixtures[f_idx].id.clone();
            let pin_id = resolve_plate_pin_id(&proj.setups[idx].fixtures[f_idx], pin_raw)?;
            let z_datum = match &args.z_datum {
                Some(raw) => parse_pin_z_datum(raw)?,
                None => PinWcsZDatum::StockTop,
            };
            proj.setups[idx].wcs.origin = WcsOriginMode::FixtureDatumPin {
                fixture_id,
                pin_id,
                z_datum,
            };
        }
    }

    if let Some(emit_macro) = args.emit_probe_macro {
        proj.setups[idx].emit_probe_datum_macro = emit_macro;
    }

    // 2. Orientation mode
    if let Some(ref align_raw) = args.align {
        match align_raw
            .trim()
            .to_ascii_lowercase()
            .replace('_', "-")
            .as_str()
        {
            "model" | "model-orientation" => {
                proj.setups[idx].wcs.orientation = WcsOrientationMode::ModelOrientation {
                    flip_z: args.flip_z.unwrap_or(false),
                    flip_x: args.flip_x.unwrap_or(false),
                    clock_90: args.clock_90.unwrap_or(0) % 4,
                    extra_z_rot_deg: args.clock_deg.unwrap_or(0.0),
                };
            }
            "selected-face-edge" | "select-xy-plane" => {
                let fid = args
                    .z_face
                    .ok_or("--align selected-face-edge requires --z-face <face_id>")?;
                let face_ref = cad_doc
                    .bind_face(FaceId(fid))
                    .ok_or_else(|| format!("face #{fid} not found in CAD model"))?;
                let x_edge_ref = match args.x_edge {
                    Some(eid) => Some(
                        cad_doc
                            .bind_edge(EdgeId(eid))
                            .ok_or_else(|| format!("edge #{eid} not found in CAD model"))?,
                    ),
                    None => None,
                };
                proj.setups[idx].wcs.orientation = WcsOrientationMode::SelectXYPlane {
                    face_ref,
                    flip_z: args.flip_z.unwrap_or(false),
                    x_edge_ref,
                    clock_90: args.clock_90.unwrap_or(0) % 4,
                    extra_z_rot_deg: args.clock_deg.unwrap_or(0.0),
                };
            }
            "select-z-x" => {
                let z_ref = if let Some(fid) = args.z_face {
                    WcsAxisRef::FaceAxis(
                        cad_doc
                            .bind_face(FaceId(fid))
                            .ok_or_else(|| format!("face #{fid} not found in CAD model"))?,
                    )
                } else if let Some(eid) = args.z_edge {
                    WcsAxisRef::EdgeDirection(
                        cad_doc
                            .bind_edge(EdgeId(eid))
                            .ok_or_else(|| format!("edge #{eid} not found in CAD model"))?,
                    )
                } else {
                    return Err("--align select-z-x requires --z-face or --z-edge".into());
                };
                let x_ref = if let Some(fid) = args.x_face {
                    Some(WcsAxisRef::FaceAxis(
                        cad_doc
                            .bind_face(FaceId(fid))
                            .ok_or_else(|| format!("face #{fid} not found in CAD model"))?,
                    ))
                } else if let Some(eid) = args.x_edge {
                    Some(WcsAxisRef::EdgeDirection(
                        cad_doc
                            .bind_edge(EdgeId(eid))
                            .ok_or_else(|| format!("edge #{eid} not found in CAD model"))?,
                    ))
                } else {
                    None
                };
                proj.setups[idx].wcs.orientation = WcsOrientationMode::SelectZAndX {
                    z_ref,
                    flip_z: args.flip_z.unwrap_or(false),
                    x_ref,
                    flip_x: args.flip_x.unwrap_or(false),
                    clock_90: args.clock_90.unwrap_or(0) % 4,
                    extra_z_rot_deg: args.clock_deg.unwrap_or(0.0),
                };
            }
            other => {
                return Err(format!(
                    "invalid --align '{other}'; expected model, selected-face-edge, select-z-x, or select-xy-plane"
                )
                .into());
            }
        }
    } else {
        // Apply incremental orientation tweaks on existing mode
        match &mut proj.setups[idx].wcs.orientation {
            WcsOrientationMode::ModelOrientation {
                flip_z,
                flip_x,
                clock_90,
                extra_z_rot_deg,
            } => {
                if let Some(v) = args.flip_z {
                    *flip_z = v;
                }
                if let Some(v) = args.flip_x {
                    *flip_x = v;
                }
                if let Some(v) = args.clock_90 {
                    *clock_90 = v % 4;
                }
                if let Some(v) = args.clock_deg {
                    *extra_z_rot_deg = v;
                }
            }
            WcsOrientationMode::SelectZAndX {
                flip_z,
                flip_x,
                clock_90,
                extra_z_rot_deg,
                ..
            } => {
                if let Some(v) = args.flip_z {
                    *flip_z = v;
                }
                if let Some(v) = args.flip_x {
                    *flip_x = v;
                }
                if let Some(v) = args.clock_90 {
                    *clock_90 = v % 4;
                }
                if let Some(v) = args.clock_deg {
                    *extra_z_rot_deg = v;
                }
            }
            WcsOrientationMode::SelectXYPlane {
                flip_z,
                clock_90,
                extra_z_rot_deg,
                ..
            } => {
                if let Some(v) = args.flip_z {
                    *flip_z = v;
                }
                if let Some(v) = args.clock_90 {
                    *clock_90 = v % 4;
                }
                if let Some(v) = args.clock_deg {
                    *extra_z_rot_deg = v;
                }
            }
        }
    }

    if let Some(ref off_raw) = args.offset {
        proj.setups[idx].wcs.additional_offset_wcs = parse_param_vec3(off_raw, &ctx)?;
    }

    mark_setup_and_carryover_dirty(&mut proj, idx);
    let resolved =
        proj.setups[idx].resolve_with_sketches(&cad_doc, &proj.sketches, proj.display_units)?;
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let info = build_setup_inspect_json(&proj, idx, &resolved);

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            output_path: String,
            setup: SetupInspectJson,
        }
        print_json(&Resp {
            output_path: dest.display().to_string(),
            setup: info,
        })?;
    } else {
        crate::cli_println!(
            "Updated WCS for setup '{}' ({}, {}) -> {}",
            info.id,
            info.wcs_slot,
            info.wcs_description,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_setup_set_rotary(
    args: SetupSetRotaryArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_setup_index(&proj, args.setup.as_deref())?;
    let ctx = EvalContext::new(proj.display_units);
    let rot = &mut proj.setups[idx].rotary;

    if let Some(ref m) = args.mode {
        rot.mode = match m.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "disabled" | "3-axis" | "off" | "none" => RotaryDriveMode::Disabled3Axis,
            "2-linear" | "two-linear" | "2linear" => RotaryDriveMode::TwoLinearPlusRotary,
            "indexed" | "3+1" | "indexed-3plus1" => RotaryDriveMode::Indexed3Plus1,
            "simultaneous" | "sim" | "4-axis" | "simultaneous-4axis" => {
                RotaryDriveMode::Simultaneous4Axis
            }
            other => {
                return Err(format!(
                    "invalid --mode '{other}'; expected disabled, 2-linear, indexed, or simultaneous"
                )
                .into());
            }
        };
    }

    if let Some(ref a) = args.axis {
        rot.axis = match a.trim().to_ascii_lowercase().as_str() {
            "a" | "x" | "x-axis" | "x_axis" => RotaryAxisKind::XAxis,
            "b" | "y" | "y-axis" | "y_axis" => RotaryAxisKind::YAxis,
            "c" | "z" | "z-axis" | "z_axis" => RotaryAxisKind::ZAxis,
            other => {
                return Err(format!("invalid --axis '{other}'; expected a/x, b/y, or c/z").into());
            }
        };
    }

    if let Some(ref d) = args.direction {
        rot.direction = match d.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "ccw" | "right-hand" | "right-hand-ccw" => RotaryDirection::RightHandCcw,
            "cw" | "left-hand" | "left-hand-cw" | "inverted" => RotaryDirection::LeftHandCw,
            other => {
                return Err(format!("invalid --direction '{other}'; expected ccw or cw").into());
            }
        };
    }

    if let Some(ref letter) = args.axis_letter {
        let trimmed = letter.trim();
        if trimmed.eq_ignore_ascii_case("auto") || trimmed.is_empty() {
            rot.axis_letter_override = None;
        } else if trimmed.len() == 1 {
            let ch = trimmed.chars().next().map(|c| c.to_ascii_uppercase());
            match ch {
                Some('A' | 'B' | 'C') => rot.axis_letter_override = ch,
                _ => {
                    return Err(format!(
                        "invalid --axis-letter '{trimmed}'; expected A, B, C, or auto"
                    )
                    .into());
                }
            }
        } else {
            return Err(
                format!("invalid --axis-letter '{trimmed}'; expected A, B, C, or auto").into(),
            );
        }
    }

    if let Some(ref co) = args.center_offset {
        rot.center_offset_wcs = parse_param_vec2(co, &ctx)?;
    }
    if let Some(ref cd) = args.chuck_diameter {
        rot.chuck_diameter = parse_param_length_deferred(cd, &ctx)?;
    }
    if let Some(ref cl) = args.chuck_length {
        rot.chuck_length = parse_param_length_deferred(cl, &ctx)?;
    }
    if let Some(ref side) = args.chuck_side {
        rot.chuck_end_positive = match side.trim().to_ascii_lowercase().as_str() {
            "positive" | "pos" | "+" | "+u" => true,
            "negative" | "neg" | "-" | "-u" => false,
            other => {
                return Err(format!(
                    "invalid --chuck-side '{other}'; expected negative or positive"
                )
                .into());
            }
        };
    }
    if let Some(ref clr) = args.clearance_radius {
        rot.clearance_radial_offset = parse_param_length_deferred(clr, &ctx)?;
    }
    if let Some(ref uw) = args.unwind {
        rot.unwind_mode = match uw.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "continuous" | "continuous-multi-turn" => RotaryUnwindMode::ContinuousMultiTurn,
            "shortest" | "shortest-path" => RotaryUnwindMode::WrapShortestPath,
            "positive" | "modulo-360" => RotaryUnwindMode::Modulo0To360,
            other => {
                return Err(format!(
                    "invalid --unwind '{other}'; expected continuous, shortest, or positive"
                )
                .into());
            }
        };
    }

    mark_setup_and_carryover_dirty(&mut proj, idx);
    let cad_doc = load_primary_cad_for_project(&proj, args.project.parent())?;
    let resolved =
        proj.setups[idx].resolve_with_sketches(&cad_doc, &proj.sketches, proj.display_units)?;
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let info = build_setup_inspect_json(&proj, idx, &resolved);

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            output_path: String,
            setup: SetupInspectJson,
        }
        print_json(&Resp {
            output_path: dest.display().to_string(),
            setup: info,
        })?;
    } else {
        crate::cli_println!(
            "Updated rotary kinematics for setup '{}' (mode={:?}, axis={}) -> {}",
            info.id,
            proj.setups[idx].rotary.mode,
            proj.setups[idx].rotary.effective_axis_letter(),
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_setup_set_post(
    args: SetupSetPostArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_setup_index(&proj, args.setup.as_deref())?;
    if args.post.trim().is_empty() {
        return Err("--post must not be empty".into());
    }
    proj.setups[idx].post_profile = args.post.trim().to_string();
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_id: String,
            post_profile: String,
            output_path: String,
        }
        print_json(&Resp {
            setup_id: proj.setups[idx].id.clone(),
            post_profile: proj.setups[idx].post_profile.clone(),
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Set post profile for setup '{}' to '{}' -> {}",
            proj.setups[idx].id,
            proj.setups[idx].post_profile,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

fn parse_vec3_csv(raw: &str, flag_name: &str) -> Result<DVec3, Box<dyn std::error::Error>> {
    let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
    if parts.len() != 3 {
        return Err(format!("invalid {flag_name} '{raw}'; expected 'x,y,z'").into());
    }
    let x: f64 = parts[0]
        .parse()
        .map_err(|_| format!("invalid X component '{}' in {flag_name}", parts[0]))?;
    let y: f64 = parts[1]
        .parse()
        .map_err(|_| format!("invalid Y component '{}' in {flag_name}", parts[1]))?;
    let z: f64 = parts[2]
        .parse()
        .map_err(|_| format!("invalid Z component '{}' in {flag_name}", parts[2]))?;
    let v = DVec3::new(x, y, z);
    if !v.is_finite() {
        return Err(format!("{flag_name} components must be finite").into());
    }
    Ok(v)
}

#[inline(never)]
pub fn run_setup_set_model_pose(
    args: SetupSetModelPoseArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_setup_index(&proj, args.setup.as_deref())?;
    let cad_doc = load_primary_cad_for_project(&proj, args.project.parent())?;

    if args.rot_axis.is_some() != args.rot_angle.is_some() {
        return Err("--rot-axis and --rot-angle must be specified together".into());
    }

    let target_bodies = proj.setups[idx].target_bodies.clone();
    let mut pose = if args.reset {
        SetupModelTransform::IDENTITY
    } else {
        proj.setups[idx].model_transform
    };

    if args.y_up_to_z_up {
        let cur_aabb = pose.posed_aabb_for_doc(&cad_doc, &target_bodies);
        let pivot = if cur_aabb.is_valid() {
            cur_aabb.center()
        } else {
            DVec3::ZERO
        };
        pose = pose.rotated_axis_angle_deg(DVec3::X, 90.0, pivot)?;
    }

    if let (Some(axis_raw), Some(angle_deg)) = (&args.rot_axis, args.rot_angle) {
        let axis = parse_vec3_csv(axis_raw, "--rot-axis")?;
        let cur_aabb = pose.posed_aabb_for_doc(&cad_doc, &target_bodies);
        let pivot = if cur_aabb.is_valid() {
            cur_aabb.center()
        } else {
            DVec3::ZERO
        };
        pose = pose.rotated_axis_angle_deg(axis, angle_deg, pivot)?;
    }

    if let Some(rx) = args.rot_x {
        pose.rotate_deg[0] = rx;
    }
    if let Some(ry) = args.rot_y {
        pose.rotate_deg[1] = ry;
    }
    if let Some(rz) = args.rot_z {
        pose.rotate_deg[2] = rz;
    }
    if let Some(tx) = args.move_x {
        pose.translate_mm[0] = tx;
    }
    if let Some(ty) = args.move_y {
        pose.translate_mm[1] = ty;
    }
    if let Some(tz) = args.move_z {
        pose.translate_mm[2] = tz;
    }
    pose.validate()?;

    if args.center_xy {
        let aabb = pose.posed_aabb_for_doc(&cad_doc, &target_bodies);
        pose = pose.centered_xy_for_aabb(aabb);
    }
    if args.drop_z0 {
        let aabb = pose.posed_aabb_for_doc(&cad_doc, &target_bodies);
        pose = pose.dropped_bottom_to_z0_for_aabb(aabb);
    } else if args.align_top_z0 {
        let aabb = pose.posed_aabb_for_doc(&cad_doc, &target_bodies);
        pose = pose.aligned_top_to_z0_for_aabb(aabb);
    }
    pose.validate()?;

    proj.apply_setup_model_transform(idx, pose);
    let resolved =
        proj.setups[idx].resolve_with_sketches(&cad_doc, &proj.sketches, proj.display_units)?;
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let info = build_setup_inspect_json(&proj, idx, &resolved);

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            output_path: String,
            setup: SetupInspectJson,
        }
        print_json(&Resp {
            output_path: dest.display().to_string(),
            setup: info,
        })?;
    } else {
        crate::cli_println!(
            "Updated model pose for setup '{}' -> {}",
            info.id,
            dest.display()
        );
        crate::cli_println!(
            "  Pose: rot=({:.2}°, {:.2}°, {:.2}°)  move=({:.3}, {:.3}, {:.3}) mm",
            pose.rotate_deg[0],
            pose.rotate_deg[1],
            pose.rotate_deg[2],
            pose.translate_mm[0],
            pose.translate_mm[1],
            pose.translate_mm[2],
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_setup_set_target_bodies(
    args: SetupSetTargetBodiesArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_setup_index(&proj, args.setup.as_deref())?;
    let trimmed = args.bodies.trim();
    if trimmed.eq_ignore_ascii_case("all")
        || trimmed.eq_ignore_ascii_case("clear")
        || trimmed.is_empty()
    {
        proj.setups[idx].target_bodies.clear();
    } else {
        let ids = parse_u32_csv(trimmed, "body")?;
        proj.setups[idx].target_bodies = ids.into_iter().map(BodyId).collect();
    }
    mark_setup_and_carryover_dirty(&mut proj, idx);
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_id: String,
            target_bodies: Vec<u32>,
            output_path: String,
        }
        print_json(&Resp {
            setup_id: proj.setups[idx].id.clone(),
            target_bodies: proj.setups[idx].target_bodies.iter().map(|b| b.0).collect(),
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Updated target bodies for setup '{}' ({:?}) -> {}",
            proj.setups[idx].id,
            proj.setups[idx]
                .target_bodies
                .iter()
                .map(|b| b.0)
                .collect::<Vec<_>>(),
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_cam::{Setup, WorkOffsetSlot};
    use chip_fixtures::sample_multi_feature_bracket_step;
    use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};

    use super::*;
    use crate::commands::transform_model::{TransformModelArgs, run_transform_model};

    fn make_two_setup_temp_project(tag: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "chipcutter_m129_cli_{}_{}",
            tag,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let step_text = sample_multi_feature_bracket_step(false).unwrap();
        let step_path = dir.join("bracket.step");
        std::fs::write(&step_path, step_text.as_bytes()).unwrap();

        let mut proj = ProjectDocument::new("M129 CLI Pose Test");
        proj.models.push(ModelEntry {
            id: "part_1".to_string(),
            path: "bracket.step".to_string(),
            sha256: compute_sha256_hex(step_text.as_bytes()),
            role: chip_project::ModelRole::Part,
            unit_override: None,
            transform: chip_cad::ModelTransform::IDENTITY,
        });
        proj.setups = vec![
            Setup::new("setup_1", "Op 1", WorkOffsetSlot::G54),
            Setup::new("setup_2", "Op 2", WorkOffsetSlot::G55),
        ];
        let proj_path = dir.join("job.chip.toml");
        proj.save_to_path(&proj_path).unwrap();
        (dir, proj_path)
    }

    #[test]
    fn cli_setup_set_model_pose_and_transform_model_with_setup_work_independently() {
        let (dir, proj_path) = make_two_setup_temp_project("set_pose");

        // 1. Set arbitrary axis-angle + drop-z0 + center-xy on Setup 2 ONLY
        let code = run_setup_set_model_pose(SetupSetModelPoseArgs {
            project: proj_path.clone(),
            setup: Some("setup_2".to_string()),
            rot_x: None,
            rot_y: None,
            rot_z: None,
            rot_axis: Some("1,0,0".to_string()),
            rot_angle: Some(180.0),
            move_x: None,
            move_y: None,
            move_z: None,
            y_up_to_z_up: false,
            center_xy: true,
            drop_z0: true,
            align_top_z0: false,
            reset: false,
            output: None,
            json: false,
        })
        .unwrap();
        assert_eq!(code, CliExitCode::SUCCESS);

        let loaded = ProjectDocument::load_from_path(&proj_path).unwrap();
        assert!(loaded.setups[0].model_transform.is_identity());
        assert!(!loaded.setups[1].model_transform.is_identity());
        assert!(loaded.models[0].transform.is_identity());

        // Inspect JSON emits `model_transform`
        let cad_doc = load_primary_cad_for_project(&loaded, Some(&dir)).unwrap();
        let rs2 = loaded.setups[1]
            .resolve_with_sketches(&cad_doc, &loaded.sketches, loaded.display_units)
            .unwrap();
        let inspect_json =
            serde_json::to_value(build_setup_inspect_json(&loaded, 1, &rs2)).unwrap();
        assert!(inspect_json.get("model_transform").is_some());
        let posed_aabb = loaded.setups[1]
            .model_transform
            .posed_aabb_for_doc(&cad_doc, &[]);
        assert!(posed_aabb.min.z.abs() < 1e-5);
        assert!(posed_aabb.center().x.abs() < 1e-5);
        assert!(posed_aabb.center().y.abs() < 1e-5);

        // 2. `transform-model --setup setup_1` updates Setup 1 without mutating ModelEntry.transform
        let code2 = run_transform_model(TransformModelArgs {
            project: proj_path.clone(),
            setup: Some("setup_1".to_string()),
            output: None,
            rot_x: Some(0.0),
            rot_y: Some(0.0),
            rot_z: Some(90.0),
            scale: None,
            scale_x: None,
            scale_y: None,
            scale_z: None,
            fit_size_x: None,
            fit_size_y: None,
            fit_size_z: None,
            move_x: Some(12.5),
            move_y: Some(-4.0),
            move_z: Some(0.0),
            y_up_to_z_up: false,
            center_xy: false,
            drop_z0: false,
            align_top_z0: false,
            reset: false,
        })
        .unwrap();
        assert_eq!(code2, CliExitCode::SUCCESS);
        let loaded2 = ProjectDocument::load_from_path(&proj_path).unwrap();
        assert!((loaded2.setups[0].model_transform.rotate_deg[2] - 90.0).abs() < 1e-9);
        assert!((loaded2.setups[0].model_transform.translate_mm[0] - 12.5).abs() < 1e-9);
        assert!(loaded2.models[0].transform.is_identity());

        // 3. Combining non-rigid `--scale` with `--setup` returns a clear validation error
        let err = run_transform_model(TransformModelArgs {
            project: proj_path.clone(),
            setup: Some("setup_1".to_string()),
            output: None,
            rot_x: None,
            rot_y: None,
            rot_z: None,
            scale: Some(2.0),
            scale_x: None,
            scale_y: None,
            scale_z: None,
            fit_size_x: None,
            fit_size_y: None,
            fit_size_z: None,
            move_x: None,
            move_y: None,
            move_z: None,
            y_up_to_z_up: false,
            center_xy: false,
            drop_z0: false,
            align_top_z0: false,
            reset: false,
        })
        .unwrap_err();
        assert!(err.to_string().contains("non-rigid"));

        // 4. `--reset` restores identity
        let code3 = run_setup_set_model_pose(SetupSetModelPoseArgs {
            project: proj_path.clone(),
            setup: Some("setup_2".to_string()),
            rot_x: None,
            rot_y: None,
            rot_z: None,
            rot_axis: None,
            rot_angle: None,
            move_x: None,
            move_y: None,
            move_z: None,
            y_up_to_z_up: false,
            center_xy: false,
            drop_z0: false,
            align_top_z0: false,
            reset: true,
            output: None,
            json: false,
        })
        .unwrap();
        assert_eq!(code3, CliExitCode::SUCCESS);
        let loaded3 = ProjectDocument::load_from_path(&proj_path).unwrap();
        assert!(loaded3.setups[1].model_transform.is_identity());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn m130_setup_set_stock_orientation_placement_axis_angle_and_reset_roundtrip() {
        use std::sync::atomic::{AtomicU64, Ordering};

        static SEQ: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "chipcutter_m130_cli_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let proj_path = dir.join("job.chip.toml");

        let mut proj = ProjectDocument::new("M130 CLI Stock Transform Test");
        proj.setups[0].stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(80.0),
            depth_y: ParamLength::from_mm(40.0),
            height_z: ParamLength::from_mm(20.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
        proj.save_to_path(&proj_path).unwrap();

        let make_args = |proj_path: PathBuf| SetupSetStockArgs {
            project: proj_path,
            setup: None,
            mode: None,
            side_x: None,
            side_neg_x: None,
            side_y: None,
            side_neg_y: None,
            top_offset: None,
            bottom_offset: None,
            sheet_thickness: None,
            round_increment: None,
            x: None,
            y: None,
            z: None,
            xy_align: None,
            xy_dx: None,
            xy_dy: None,
            z_align: None,
            z_allowance: None,
            axis: None,
            radial_offset: None,
            diameter: None,
            length: None,
            axial_top_offset: None,
            carryover_from: None,
            rot_x: None,
            rot_y: None,
            rot_z: None,
            rot_axis: None,
            rot_angle: None,
            move_x: None,
            move_y: None,
            move_z: None,
            reset_transform: false,
            output: None,
            json: false,
        };

        // 1. Direct Euler Z rotation + XY placement via CLI `setup set-stock`
        let mut args1 = make_args(proj_path.clone());
        args1.rot_z = Some(30.0);
        args1.move_x = Some(5.0);
        args1.move_y = Some(-3.0);
        assert_eq!(run_setup_set_stock(args1).unwrap(), CliExitCode::SUCCESS);

        let loaded1 = ProjectDocument::load_from_path(&proj_path).unwrap();
        assert!((loaded1.setups[0].stock_transform.rotate_deg[2] - 30.0).abs() < 1e-9);
        assert!((loaded1.setups[0].stock_transform.translate_mm[0] - 5.0).abs() < 1e-9);
        assert!((loaded1.setups[0].stock_transform.translate_mm[1] - (-3.0)).abs() < 1e-9);
        assert!(!loaded1.setups[0].stock_transform.has_xy_tilt());

        // Inspect JSON reports stock_transform and non-axis-aligned stock_frame_wcs
        let cad_doc = chip_cad::CadDocument::empty();
        let resolved1 = loaded1.setups[0]
            .resolve_with_sketches(&cad_doc, &loaded1.sketches, loaded1.display_units)
            .unwrap();
        let inspect1 = build_setup_inspect_json(&loaded1, 0, &resolved1);
        assert!(!inspect1.stock_transform.is_identity);
        assert!(!inspect1.stock_transform.has_xy_tilt);
        assert!(
            inspect1
                .stock_frame_wcs
                .as_ref()
                .is_some_and(|f| !f.is_axis_aligned)
        );

        // 2. Arbitrary 3D axis-angle rotation `--reset-transform --rot-axis 1,1,0 --rot-angle 15`
        let mut args2 = make_args(proj_path.clone());
        args2.reset_transform = true;
        args2.rot_axis = Some("1,1,0".to_string());
        args2.rot_angle = Some(15.0);
        assert_eq!(run_setup_set_stock(args2).unwrap(), CliExitCode::SUCCESS);

        let loaded2 = ProjectDocument::load_from_path(&proj_path).unwrap();
        assert!(loaded2.setups[0].stock_transform.has_xy_tilt());
        assert_eq!(loaded2.setups[0].stock_transform.translate_mm, [0.0; 3]);

        // 3. Unpaired `--rot-axis` without `--rot-angle` returns a clear validation error
        let mut args_bad = make_args(proj_path.clone());
        args_bad.rot_axis = Some("0,0,1".to_string());
        let err = run_setup_set_stock(args_bad).unwrap_err();
        assert!(err.to_string().contains("--rot-axis and --rot-angle"));

        // 4. `--reset-transform` restores identity and omits `stock_transform` from `.chip.toml`
        let mut args3 = make_args(proj_path.clone());
        args3.reset_transform = true;
        assert_eq!(run_setup_set_stock(args3).unwrap(), CliExitCode::SUCCESS);
        let raw_toml = std::fs::read_to_string(&proj_path).unwrap();
        assert!(!raw_toml.contains("stock_transform"));
        let loaded3 = ProjectDocument::load_from_path(&proj_path).unwrap();
        assert!(loaded3.setups[0].stock_transform.is_identity());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
