//! CLI argument definitions for `chipcutter setup` subcommands.

use std::path::PathBuf;

use clap::{Args, Subcommand};

#[derive(Debug, Subcommand)]
pub enum SetupCommands {
    /// List all Setups configured in a project.
    List(Box<SetupListArgs>),
    /// Inspect resolved WCS origin/axes, raw stock AABB, target part AABB, fixtures, and rotary envelope.
    Inspect(Box<SetupInspectArgs>),
    /// List all part models / STEP solid bodies participating in a Setup with inclusion flags, transforms, and posed bounds.
    #[command(name = "list-parts")]
    ListParts(Box<SetupListPartsArgs>),
    /// Add a new clamping Setup to a project.
    Add(Box<SetupAddArgs>),
    /// Duplicate an existing Setup immediately after it with a unique ID and dirty cloned operations.
    Duplicate(Box<SetupDuplicateArgs>),
    /// Remove a Setup from a project (updating any carryover references).
    Remove(Box<SetupRemoveArgs>),
    /// Reorder a Setup to a target 0-based index (propagating carryover dirty invalidation).
    Reorder(Box<SetupReorderArgs>),
    /// Rename an existing Setup without dirtying clean operations.
    Rename(Box<SetupRenameArgs>),
    /// Configure stock geometry (`relative-box`, `fixed-box`, `relative-cylinder`, `fixed-cylinder`) and carryover.
    #[command(name = "set-stock")]
    SetStock(Box<SetupSetStockArgs>),
    /// Configure Setup WCS orientation, origin anchor, offsets, axis flips, and Z clocking.
    #[command(name = "set-wcs")]
    SetWcs(Box<SetupSetWcsArgs>),
    /// Orient and position the 3D CAD model independently for a single Setup (rigid SE(3) pose).
    #[command(name = "set-model-pose")]
    SetModelPose(Box<SetupSetModelPoseArgs>),
    /// Configure per-part or per-STEP-body inclusion and rigid SE(3) placement inside a Setup.
    #[command(name = "set-part-pose")]
    SetPartPose(Box<SetupSetPartPoseArgs>),
    /// Arrange included parts in a Setup along a linear +X row or a 2D XY grid with Z grounding.
    #[command(name = "arrange-parts")]
    ArrangeParts(Box<SetupArrangePartsArgs>),
    /// Align selected parts in a Setup to a shared bottom, top, or center reference plane.
    #[command(name = "align-parts")]
    AlignParts(Box<SetupAlignPartsArgs>),
    /// Create, update, or clear parametric rectangular, polar, or mirror part patterns in a Setup.
    #[command(name = "pattern-parts")]
    PatternParts(Box<SetupPatternPartsArgs>),
    /// Nest requested 3D part models and quantities onto a fixed 2D sheet with clearance, margin, and grain rules.
    #[command(name = "nest-sheet")]
    NestSheet(Box<SetupNestSheetArgs>),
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
pub struct SetupListPartsArgs {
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
    /// Optional post-processor preset ID override (mutually exclusive with `--post-file`).
    #[arg(long, conflicts_with = "post_file")]
    pub post: Option<String>,
    /// Optional explicit relative external `.post.toml` file path (mutually exclusive with `--post`).
    #[arg(long = "post-file", conflicts_with = "post")]
    pub post_file: Option<String>,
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
pub struct SetupRenameArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Setup to rename (0-based index, ID, or name).
    #[arg(long)]
    pub setup: String,
    /// New non-empty display name for the Setup.
    #[arg(long)]
    pub name: String,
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
pub struct SetupSetPartPoseArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target part selector `<model_id>[:<body_index>][#<instance_id>]` (e.g. `model_2`, `model_1:1`, or `model_1#rect_1_r0_c1`).
    #[arg(long)]
    pub part: String,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Include this part/body in the Setup's stock and machining.
    #[arg(long, conflicts_with = "exclude")]
    pub include: bool,
    /// Exclude this part/body from the Setup's stock and machining.
    #[arg(long, conflicts_with = "include")]
    pub exclude: bool,
    /// Set XYZ translation `X,Y,Z` (`mm`) in Setup space.
    #[arg(long, allow_hyphen_values = true)]
    pub translate: Option<String>,
    /// Set Euler XYZ rotation `RX,RY,RZ` (`deg`) in Setup space.
    #[arg(long, allow_hyphen_values = true)]
    pub rotate: Option<String>,
    /// Set X Euler rotation angle (`deg`).
    #[arg(long, allow_hyphen_values = true)]
    pub rot_x: Option<f64>,
    /// Set Y Euler rotation angle (`deg`).
    #[arg(long, allow_hyphen_values = true)]
    pub rot_y: Option<f64>,
    /// Set Z Euler rotation angle (`deg`).
    #[arg(long, allow_hyphen_values = true)]
    pub rot_z: Option<f64>,
    /// Arbitrary 3D rotation axis `x,y,z` in posed world space (used with `--rot-angle`).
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
    /// Apply `+90° X` (`Y-Up -> Z-Up`) world rotation around the part's posed center.
    #[arg(long)]
    pub y_up_to_z_up: bool,
    /// Rotate the part so the specified planar B-Rep face ID rests flat pointing toward `-Z`.
    #[arg(long)]
    pub lay_flat_face: Option<u32>,
    /// Center the part's posed XY bounds on `(0, 0)`.
    #[arg(long)]
    pub center_xy: bool,
    /// Drop the part's posed bottom (`min Z`) to `Z = 0`.
    #[arg(long, conflicts_with = "align_top_z0")]
    pub drop_z0: bool,
    /// Align the part's posed top (`max Z`) to `Z = 0`.
    #[arg(long, conflicts_with = "drop_z0")]
    pub align_top_z0: bool,
    /// Mirror this part across its local X axis (YZ plane; `--mirror-x` or `--mirror-x false`).
    #[arg(long, num_args = 0..=1, default_missing_value = "true")]
    pub mirror_x: Option<bool>,
    /// Mirror this part across its local Y axis (XZ plane; `--mirror-y` or `--mirror-y false`).
    #[arg(long, num_args = 0..=1, default_missing_value = "true")]
    pub mirror_y: Option<bool>,
    /// Reset this part's rigid pose (and mirror flags) to identity before applying other flags.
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
    /// Target post-processor preset ID (e.g. `grbl`, `linuxcnc`, `carvera`; mutually exclusive with `--post-file`).
    #[arg(long, conflicts_with = "post_file")]
    pub post: Option<String>,
    /// Target external relative `.post.toml` file path (mutually exclusive with `--post`).
    #[arg(long = "post-file", conflicts_with = "post")]
    pub post_file: Option<String>,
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

#[derive(Debug, Args)]
pub struct SetupArrangePartsArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Arrangement layout mode (`linear-x`, `linear-y`, or `grid-xy`).
    #[arg(long, default_value = "linear-x")]
    pub mode: String,
    /// Spacing gap between adjacent parts in millimeters (must be >= 0.0).
    #[arg(long, default_value_t = 5.0, allow_hyphen_values = true)]
    pub gap: f64,
    /// Maximum row width in millimeters before wrapping to the next +Y row (`grid-xy` mode).
    #[arg(long, allow_hyphen_values = true)]
    pub max_row_width: Option<f64>,
    /// Z-grounding target (`zero`, `stock-bottom`, or numeric Z height in mm).
    #[arg(long, default_value = "zero", allow_hyphen_values = true)]
    pub ground_z: String,
    /// Optional subset of part selectors (`<model_id>` or `<model_id>:<body_index>`).
    #[arg(long, value_delimiter = ',')]
    pub parts: Vec<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SetupAlignPartsArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Alignment mode (`bottoms`, `tops`, `center-x`, or `center-y`).
    #[arg(long)]
    pub align: String,
    /// Optional reference part selector (`<model_id>` or `<model_id>:<body_index>`; defaults to first target part).
    #[arg(long)]
    pub reference: Option<String>,
    /// Optional subset of part selectors (`<model_id>` or `<model_id>:<body_index>`); aligns all included parts when omitted.
    #[arg(long, value_delimiter = ',')]
    pub parts: Vec<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SetupPatternPartsArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Pattern mode (`rect`, `polar`, `mirror`, or `clear`).
    #[arg(long)]
    pub mode: Option<String>,
    /// Source part selector `<model_id>[:<body_index>][#<instance_id>]` (defaults to primary part).
    #[arg(long, alias = "part")]
    pub source_part: Option<String>,
    /// Stable pattern ID used to update or clear an existing pattern (auto-generated when omitted).
    #[arg(long)]
    pub pattern_id: Option<String>,
    /// Rectangular array column count along +X (`rect` mode).
    #[arg(long)]
    pub count_x: Option<u32>,
    /// Rectangular array row count along +Y (`rect` mode).
    #[arg(long)]
    pub count_y: Option<u32>,
    /// Rectangular array X center-to-center spacing in mm (`rect` mode).
    #[arg(long, allow_hyphen_values = true)]
    pub spacing_x: Option<f64>,
    /// Rectangular array Y center-to-center spacing in mm (`rect` mode).
    #[arg(long, allow_hyphen_values = true)]
    pub spacing_y: Option<f64>,
    /// Alternate mirror-X on odd columns (`rect` mode).
    #[arg(long)]
    pub alternating_mirror_x: bool,
    /// Polar array total instance count (`polar` mode).
    #[arg(long)]
    pub count: Option<u32>,
    /// Polar array center `x,y` in mm (`polar` mode; default `0,0`).
    #[arg(long, allow_hyphen_values = true)]
    pub center: Option<String>,
    /// Polar array orbit radius in mm (`polar` mode; `0` orbits at current radial offset).
    #[arg(long, allow_hyphen_values = true)]
    pub radius: Option<f64>,
    /// Polar array start angle in degrees (`polar` mode; default `0.0`).
    #[arg(long, allow_hyphen_values = true)]
    pub start_angle: Option<f64>,
    /// Polar array angular span in degrees (`polar` mode; default `360.0`).
    #[arg(long, allow_hyphen_values = true)]
    pub sweep_deg: Option<f64>,
    /// Polar array angular step per instance in degrees (alternative to `--sweep-deg`).
    #[arg(long, allow_hyphen_values = true)]
    pub step_angle: Option<f64>,
    /// Rotate each polar instance around +Z as it orbits (`polar` mode; default `true`).
    #[arg(long, num_args = 0..=1, default_missing_value = "true")]
    pub rotate_instances: Option<bool>,
    /// Mirror symmetry plane (`yz`/`x` reflects across x = offset; `xz`/`y` reflects across y = offset).
    #[arg(long)]
    pub mirror_plane: Option<String>,
    /// Mirror symmetry plane coordinate offset in mm (`mirror` mode; default `0.0`).
    #[arg(long, allow_hyphen_values = true)]
    pub offset: Option<f64>,
    /// Keep source part included alongside mirrored copy (`mirror` mode; default `true`).
    #[arg(long, num_args = 0..=1, default_missing_value = "true")]
    pub keep_original: Option<bool>,
    /// Remove derived instances for `--pattern-id` (or all patterns when `--pattern-id` is omitted).
    #[arg(long)]
    pub clear: bool,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SetupNestSheetArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Target sheet width along +X in millimeters (must be > 0).
    #[arg(long, allow_hyphen_values = true)]
    pub sheet_width: f64,
    /// Target sheet height along +Y in millimeters (must be > 0).
    #[arg(long, allow_hyphen_values = true)]
    pub sheet_height: f64,
    /// Perimeter sheet border margin in millimeters (must be >= 0; default `5.0`).
    #[arg(long, default_value_t = 5.0, allow_hyphen_values = true)]
    pub margin: f64,
    /// Explicit inter-part spacing in millimeters (defaults to `6.0` when `--tool-diameter` is omitted).
    #[arg(long, allow_hyphen_values = true)]
    pub part_spacing: Option<f64>,
    /// Optional cutting tool diameter in millimeters enforcing minimum inter-part clearance.
    #[arg(long, allow_hyphen_values = true)]
    pub tool_diameter: Option<f64>,
    /// Grain-direction Z-rotation policy (`locked`, `parallel`, `orthogonal`, or `free`).
    #[arg(long, default_value = "locked")]
    pub grain: String,
    /// Angular step increment in degrees when `--grain free` is active (`(0, 180]`, default `15.0`).
    #[arg(long, allow_hyphen_values = true)]
    pub angle_step: Option<f64>,
    /// Allow local X-mirroring of asymmetric parts during nesting.
    #[arg(long)]
    pub allow_mirror: bool,
    /// Per-part requested quantity `<PART_SELECTOR>=<N>` (repeatable; defaults to 1 per included part).
    #[arg(long = "qty")]
    pub qty: Vec<String>,
    /// Synchronize Setup stock to a `FixedBox` matching the configured nesting sheet dimensions.
    #[arg(long)]
    pub sync_stock: bool,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}
