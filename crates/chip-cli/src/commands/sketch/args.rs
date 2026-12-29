//! Clap CLI argument definitions for `chipcutter sketch` subcommands.

use std::path::PathBuf;

use clap::{Args, Subcommand};

#[derive(Debug, Subcommand)]
pub enum SketchCommands {
    /// List all 2D Sketch Layers in a project.
    List(Box<SketchListArgs>),
    /// Inspect evaluated regions, islands, open chains, entities, 3D plane, hole centers, and optional pair distances of a Sketch Layer.
    Inspect(Box<SketchInspectArgs>),
    /// Create a new 2D Sketch Layer anchored to Setup XY or a 3D planar B-Rep face.
    Create(Box<SketchCreateArgs>),
    /// Edit a Sketch Layer's display name, visibility, default cut depth, or plane/face anchor.
    Edit(Box<SketchEditArgs>),
    /// Duplicate a 2D Sketch Layer directly below the original with a unique ID.
    Duplicate(Box<SketchDuplicateArgs>),
    /// Remove a 2D Sketch Layer from the project.
    Remove(Box<SketchRemoveArgs>),
    /// Reorder a 2D Sketch Layer to a destination 0-based index in the project's sketch list.
    Reorder(Box<SketchReorderArgs>),
    /// Add a parametric Rectangle entity to a Sketch Layer.
    #[command(name = "add-rect")]
    AddRect(Box<SketchAddRectArgs>),
    /// Add a parametric Circle entity to a Sketch Layer.
    #[command(name = "add-circle")]
    AddCircle(Box<SketchAddCircleArgs>),
    /// Add a parametric Stadium Slot entity to a Sketch Layer.
    #[command(name = "add-slot")]
    AddSlot(Box<SketchAddSlotArgs>),
    /// Add a parametric Regular Polygon entity to a Sketch Layer.
    #[command(name = "add-polygon")]
    AddPolygon(Box<SketchAddPolygonArgs>),
    /// Add a 2D Polyline entity (from `--points` or `--polyline-json`) to a Sketch Layer.
    #[command(name = "add-polyline")]
    AddPolyline(Box<SketchAddPolylineArgs>),
    /// Add a parametric Bolt Circle hole pattern entity to a Sketch Layer.
    #[command(name = "add-bolt-circle")]
    AddBoltCircle(Box<SketchAddBoltCircleArgs>),
    /// Add a CAM Typography Text entity (TrueType outline or single-line Hershey engraving font).
    #[command(name = "add-text")]
    AddText(Box<SketchAddTextArgs>),
    /// Move a sketch entity in XY (`--dx`/`--dy` or `--to-x`/`--to-y`) and/or reorder its list slot (`--to-slot`).
    #[command(name = "move-entity")]
    MoveEntity(Box<SketchMoveEntityArgs>),
    /// Toggle whether a sketch entity is reference-only construction geometry.
    #[command(name = "set-construction")]
    SetConstruction(Box<SketchSetConstructionArgs>),
    /// Remove an entity from a Sketch Layer.
    #[command(name = "remove-entity")]
    RemoveEntity(Box<SketchRemoveEntityArgs>),
    /// Duplicate an entity directly beneath it inside a Sketch Layer.
    #[command(name = "duplicate-entity")]
    DuplicateEntity(Box<SketchDuplicateEntityArgs>),
    /// Re-evaluate parametric expressions and rebuild planar regions across one or all sketches.
    Rebuild(Box<SketchRebuildArgs>),
    /// Extract 2.5D CAM features from a sketch against a Setup (validating spindle-axis alignment).
    #[command(name = "extract-features")]
    ExtractFeatures(Box<SketchExtractFeaturesArgs>),
    /// Scale, fit, rotate, translate, or center an entire Sketch Layer as a 2D group.
    #[command(name = "transform")]
    Transform(Box<SketchTransformArgs>),
    /// Import a 2D DXF or SVG drawing into a Sketch Layer with optional group scale/fit/center/rotate.
    #[command(name = "import-2d")]
    Import2d(Box<SketchImport2dArgs>),
}

#[derive(Debug, Args)]
pub struct SketchListArgs {
    /// Path to `.chip.toml` project file or `.chipz` bundle.
    pub project: PathBuf,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SketchInspectArgs {
    /// Path to `.chip.toml` project file or `.chipz` bundle.
    pub project: PathBuf,
    /// Target Sketch (ID, name, or 0-based index).
    #[arg(long)]
    pub sketch: String,
    /// Optional Setup filter (ID, name, or 0-based index) for resolving the sketch's 3D WCS plane.
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional comma-separated entity pair `<a,b>` (entity index, ID, or name) for exact 2D center/edge distance measurement.
    #[arg(long = "measure-pair")]
    pub measure_pair: Option<String>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SketchCreateArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Display name for the new sketch layer.
    #[arg(long)]
    pub name: String,
    /// Optional explicit unique Sketch ID.
    #[arg(long)]
    pub id: Option<String>,
    /// Associated Setup (ID, name, or 0-based index).
    #[arg(long)]
    pub setup: String,
    /// Sketch coordinate frame anchor (`setup-xy` or `planar-face`).
    #[arg(long, default_value = "setup-xy")]
    pub anchor: String,
    /// Setup XY reference Z plane (`stock-top`, `model-top`, `stock-bottom`, `wcs-origin`).
    #[arg(long, default_value = "stock-top")]
    pub plane_ref: String,
    /// 3D planar face ID (required when `--anchor planar-face`).
    #[arg(long)]
    pub face: Option<u32>,
    /// Origin placement for planar-face sketches (`face-centroid` or `setup-wcs-projected`).
    #[arg(long, default_value = "face-centroid")]
    pub origin_mode: String,
    /// In-plane X-axis clocking angle in degrees (for `planar-face`).
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub clock_deg: f64,
    /// Signed Z offset from the anchor plane (`mm` or expression).
    #[arg(long, default_value = "0", allow_hyphen_values = true)]
    pub z_offset: String,
    /// Default cut depth associated with this sketch (`mm` or expression).
    #[arg(long, default_value = "6.0")]
    pub cut_depth: String,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SketchAddRectArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Sketch (ID, name, or 0-based index).
    #[arg(long)]
    pub sketch: String,
    /// Optional entity ID.
    #[arg(long)]
    pub id: Option<String>,
    /// Optional entity display name.
    #[arg(long)]
    pub name: Option<String>,
    /// Optional sub-layer name.
    #[arg(long)]
    pub sub_layer: Option<String>,
    /// Rectangle anchor (`center` or `front-left`).
    #[arg(long, default_value = "center")]
    pub anchor: String,
    /// Anchor X coordinate (`mm` or expression).
    #[arg(long, default_value = "0", allow_hyphen_values = true)]
    pub x: String,
    /// Anchor Y coordinate (`mm` or expression).
    #[arg(long, default_value = "0", allow_hyphen_values = true)]
    pub y: String,
    /// Width along X (`mm` or expression).
    #[arg(long)]
    pub width: String,
    /// Height along Y (`mm` or expression).
    #[arg(long)]
    pub height: String,
    /// Corner fillet radius (`mm` or expression).
    #[arg(long, default_value = "0")]
    pub corner_radius: String,
    /// Rotation angle in degrees.
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub rotation: f64,
    /// Mark entity as construction geometry (excluded from regions/toolpaths).
    #[arg(long)]
    pub construction: bool,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SketchAddCircleArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Sketch (ID, name, or 0-based index).
    #[arg(long)]
    pub sketch: String,
    /// Optional entity ID.
    #[arg(long)]
    pub id: Option<String>,
    /// Optional entity display name.
    #[arg(long)]
    pub name: Option<String>,
    /// Optional sub-layer name.
    #[arg(long)]
    pub sub_layer: Option<String>,
    /// Center X coordinate (`mm` or expression).
    #[arg(long, default_value = "0", allow_hyphen_values = true)]
    pub x: String,
    /// Center Y coordinate (`mm` or expression).
    #[arg(long, default_value = "0", allow_hyphen_values = true)]
    pub y: String,
    /// Circle diameter (`mm` or expression).
    #[arg(long)]
    pub diameter: String,
    /// Mark entity as construction geometry.
    #[arg(long)]
    pub construction: bool,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SketchAddSlotArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Sketch (ID, name, or 0-based index).
    #[arg(long)]
    pub sketch: String,
    /// Optional entity ID.
    #[arg(long)]
    pub id: Option<String>,
    /// Optional entity display name.
    #[arg(long)]
    pub name: Option<String>,
    /// Optional sub-layer name.
    #[arg(long)]
    pub sub_layer: Option<String>,
    /// Length convention (`center-to-center` or `overall-length`).
    #[arg(long, default_value = "center-to-center")]
    pub mode: String,
    /// Center X coordinate (`mm` or expression).
    #[arg(long, default_value = "0", allow_hyphen_values = true)]
    pub x: String,
    /// Center Y coordinate (`mm` or expression).
    #[arg(long, default_value = "0", allow_hyphen_values = true)]
    pub y: String,
    /// Slot length (`mm` or expression).
    #[arg(long)]
    pub length: String,
    /// Slot width (`mm` or expression).
    #[arg(long)]
    pub width: String,
    /// Slot orientation angle in degrees.
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub angle: f64,
    /// Mark entity as construction geometry.
    #[arg(long)]
    pub construction: bool,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SketchAddPolygonArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Sketch (ID, name, or 0-based index).
    #[arg(long)]
    pub sketch: String,
    /// Optional entity ID.
    #[arg(long)]
    pub id: Option<String>,
    /// Optional entity display name.
    #[arg(long)]
    pub name: Option<String>,
    /// Optional sub-layer name.
    #[arg(long)]
    pub sub_layer: Option<String>,
    /// Center X coordinate (`mm` or expression).
    #[arg(long, default_value = "0", allow_hyphen_values = true)]
    pub x: String,
    /// Center Y coordinate (`mm` or expression).
    #[arg(long, default_value = "0", allow_hyphen_values = true)]
    pub y: String,
    /// Number of polygon sides (`>= 3`).
    #[arg(long, default_value_t = 6)]
    pub sides: u32,
    /// Sizing convention (`across-flats`, `circumscribed`, `inscribed`).
    #[arg(long, default_value = "across-flats")]
    pub sizing: String,
    /// Polygon diameter / across-flats width (`mm` or expression).
    #[arg(long)]
    pub diameter: String,
    /// Optional corner fillet radius (`mm` or expression).
    #[arg(long, default_value = "0")]
    pub corner_radius: String,
    /// Rotation angle in degrees.
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub rotation: f64,
    /// Mark entity as construction geometry.
    #[arg(long)]
    pub construction: bool,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SketchAddPolylineArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Sketch (ID, name, or 0-based index).
    #[arg(long)]
    pub sketch: String,
    /// Optional entity ID.
    #[arg(long)]
    pub id: Option<String>,
    /// Optional entity display name.
    #[arg(long)]
    pub name: Option<String>,
    /// Optional sub-layer name.
    #[arg(long)]
    pub sub_layer: Option<String>,
    /// Semicolon-separated `x,y` vertex pairs (e.g. `0,0;50,0;50,30;0,30`).
    #[arg(long, allow_hyphen_values = true)]
    pub points: Option<String>,
    /// Optional full `ArcPolyline2D` JSON payload (inline or `@file.json`).
    #[arg(long)]
    pub polyline_json: Option<String>,
    /// Close the polyline back to its first vertex (used with `--points`).
    #[arg(long)]
    pub closed: bool,
    /// Additional X translation (`mm` or expression).
    #[arg(long, default_value = "0", allow_hyphen_values = true)]
    pub translate_x: String,
    /// Additional Y translation (`mm` or expression).
    #[arg(long, default_value = "0", allow_hyphen_values = true)]
    pub translate_y: String,
    /// Uniform scale factor.
    #[arg(long, default_value_t = 1.0)]
    pub scale: f64,
    /// Rotation angle in degrees.
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub rotation: f64,
    /// Mark entity as construction geometry.
    #[arg(long)]
    pub construction: bool,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SketchAddBoltCircleArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Sketch (ID, name, or 0-based index).
    #[arg(long)]
    pub sketch: String,
    /// Optional entity ID.
    #[arg(long)]
    pub id: Option<String>,
    /// Optional entity display name.
    #[arg(long)]
    pub name: Option<String>,
    /// Optional sub-layer name.
    #[arg(long)]
    pub sub_layer: Option<String>,
    /// Center X coordinate (`mm` or expression).
    #[arg(long, default_value = "0", allow_hyphen_values = true)]
    pub x: String,
    /// Center Y coordinate (`mm` or expression).
    #[arg(long, default_value = "0", allow_hyphen_values = true)]
    pub y: String,
    /// Bolt circle pitch diameter (`mm` or expression).
    #[arg(long, alias = "bolt-circle-diameter")]
    pub bcd: String,
    /// Individual hole diameter (`mm` or expression).
    #[arg(long, alias = "hole-dia")]
    pub hole_diameter: String,
    /// Number of evenly spaced holes (`1..=360`).
    #[arg(long, default_value_t = 6)]
    pub count: u32,
    /// Starting angle of the first hole in degrees.
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub start_angle: f64,
    /// Mark entity as construction geometry.
    #[arg(long)]
    pub construction: bool,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SketchAddTextArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Sketch (ID, name, or 0-based index).
    #[arg(long)]
    pub sketch: String,
    /// Optional entity ID.
    #[arg(long)]
    pub id: Option<String>,
    /// Optional entity display name.
    #[arg(long)]
    pub name: Option<String>,
    /// Optional sub-layer name.
    #[arg(long)]
    pub sub_layer: Option<String>,
    /// Text string to engrave / pocket / V-carve.
    #[arg(long)]
    pub text: String,
    /// Font source (`outline`, `hershey`, `hershey-simplex`, `hershey-duplex`, `hershey-mono`, `hershey-script`, or `@path/to/font.ttf`).
    #[arg(long, default_value = "outline")]
    pub font: String,
    /// Capital letter height (`mm` or expression).
    #[arg(long, default_value = "12.0")]
    pub height: String,
    /// Anchor X coordinate (`mm` or expression).
    #[arg(long, default_value = "0", allow_hyphen_values = true)]
    pub x: String,
    /// Anchor Y coordinate (`mm` or expression).
    #[arg(long, default_value = "0", allow_hyphen_values = true)]
    pub y: String,
    /// Horizontal alignment (`left`, `center`, `right`).
    #[arg(long, default_value = "center")]
    pub h_align: String,
    /// Vertical alignment (`baseline`, `middle`, `top`).
    #[arg(long, default_value = "middle")]
    pub v_align: String,
    /// Extra letter spacing (`mm` or expression; negative welds overlapping glyphs).
    #[arg(long, default_value = "0", allow_hyphen_values = true)]
    pub spacing: String,
    /// Line spacing multiplier for multi-line text.
    #[arg(long, default_value_t = 1.35)]
    pub line_spacing: f64,
    /// Text rotation angle in degrees.
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub rotation: f64,
    /// Mirror text horizontally across X (for stamps/molds/bottom inlays).
    #[arg(long)]
    pub mirror_x: bool,
    /// Mark entity as construction geometry.
    #[arg(long)]
    pub construction: bool,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SketchMoveEntityArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Sketch (ID, name, or 0-based index).
    #[arg(long)]
    pub sketch: String,
    /// Target entity (ID, name, or 0-based index).
    #[arg(long)]
    pub entity: String,
    /// Delta X translation (`mm`).
    #[arg(long, allow_hyphen_values = true)]
    pub dx: Option<f64>,
    /// Delta Y translation (`mm`).
    #[arg(long, allow_hyphen_values = true)]
    pub dy: Option<f64>,
    /// Absolute X coordinate (`mm` or expression).
    #[arg(long, allow_hyphen_values = true)]
    pub to_x: Option<String>,
    /// Absolute Y coordinate (`mm` or expression).
    #[arg(long, allow_hyphen_values = true)]
    pub to_y: Option<String>,
    /// Optional destination 0-based index to reorder the entity within the sketch.
    #[arg(long)]
    pub to_slot: Option<usize>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SketchSetConstructionArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Sketch (ID, name, or 0-based index).
    #[arg(long)]
    pub sketch: String,
    /// Target entity (ID, name, or 0-based index).
    #[arg(long)]
    pub entity: String,
    /// Construction flag value (`true` or `false`).
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    pub value: bool,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SketchRemoveEntityArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Sketch (ID, name, or 0-based index).
    #[arg(long)]
    pub sketch: String,
    /// Target entity (ID, name, or 0-based index).
    #[arg(long)]
    pub entity: String,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SketchRebuildArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Optional Sketch filter (rebuilds all sketches in the project if omitted).
    #[arg(long)]
    pub sketch: Option<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SketchExtractFeaturesArgs {
    /// Path to `.chip.toml` project file or `.chipz` bundle.
    pub project: PathBuf,
    /// Target Sketch (ID, name, or 0-based index).
    #[arg(long)]
    pub sketch: String,
    /// Target Setup (ID, name, or 0-based index; defaults to sketch's anchored Setup).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional sub-layer filter within the sketch.
    #[arg(long)]
    pub sub_layer: Option<String>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SketchTransformArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Sketch (ID, name, or 0-based index).
    #[arg(long)]
    pub sketch: String,
    /// Uniform scale factor (> 0.0).
    #[arg(long, allow_hyphen_values = true)]
    pub scale: Option<f64>,
    /// Fit group bounding box width to target millimeters (> 0.0).
    #[arg(long, allow_hyphen_values = true)]
    pub fit_width: Option<f64>,
    /// Fit group bounding box height to target millimeters (> 0.0).
    #[arg(long, allow_hyphen_values = true)]
    pub fit_height: Option<f64>,
    /// X translation delta in millimeters.
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub dx: f64,
    /// Y translation delta in millimeters.
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub dy: f64,
    /// Counter-clockwise group rotation in degrees.
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub rotate: f64,
    /// Scale/rotation pivot anchor (`group-center` or `origin`).
    #[arg(long, default_value = "group-center")]
    pub anchor: String,
    /// Center post-scale/rotate group bounding box at `(0, 0)` before applying `--dx`/`--dy`.
    #[arg(long)]
    pub center_origin: bool,
    /// Optional output `.chip.toml` path (defaults to overwriting `<project>`).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SketchImport2dArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Input `.dxf` or `.svg` 2D vector file.
    #[arg(long)]
    pub input: PathBuf,
    /// Associated Setup (ID, name, or 0-based index; defaults to first setup).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional display name for the imported Sketch Layer.
    #[arg(long)]
    pub name: Option<String>,
    /// Vector unit override (`auto`, `auto_in`, `mm`, `in`, `cm`).
    #[arg(long, default_value = "auto")]
    pub units: String,
    /// SVG unitless pixel DPI (`96` CSS/Inkscape, `72` Illustrator, `90` legacy Inkscape).
    #[arg(long, default_value_t = 96.0)]
    pub svg_dpi: f64,
    /// Endpoint gap-healing join tolerance in millimeters (`0.05` default).
    #[arg(long, default_value_t = 0.05)]
    pub join_tol: f64,
    /// Optional uniform scale factor (> 0.0) applied immediately after import.
    #[arg(long, allow_hyphen_values = true)]
    pub scale: Option<f64>,
    /// Optional target width in millimeters (> 0.0) applied immediately after import.
    #[arg(long, allow_hyphen_values = true)]
    pub fit_width: Option<f64>,
    /// Optional target height in millimeters (> 0.0) applied immediately after import.
    #[arg(long, allow_hyphen_values = true)]
    pub fit_height: Option<f64>,
    /// Center imported drawing bounding box at `(0, 0)` after scaling/rotation.
    #[arg(long)]
    pub center_origin: bool,
    /// Counter-clockwise rotation in degrees applied immediately after import.
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub rotate: f64,
    /// Optional output `.chip.toml` path (defaults to overwriting `<project>`).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SketchRemoveArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Sketch (ID, name, or 0-based index).
    #[arg(long)]
    pub sketch: String,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SketchDuplicateArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Source Sketch (ID, name, or 0-based index).
    #[arg(long)]
    pub sketch: String,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SketchReorderArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Sketch (ID, name, or 0-based index).
    #[arg(long)]
    pub sketch: String,
    /// Destination 0-based index within the project's sketch list.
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
pub struct SketchEditArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Sketch (ID, name, or 0-based index).
    #[arg(long)]
    pub sketch: String,
    /// Updated display name for the sketch layer.
    #[arg(long)]
    pub name: Option<String>,
    /// Show or hide the sketch layer (`true` or `false`).
    #[arg(long, action = clap::ArgAction::Set)]
    pub visible: Option<bool>,
    /// Updated default cut depth (`mm` or expression).
    #[arg(long)]
    pub cut_depth: Option<String>,
    /// Updated sketch anchor mode (`setup-xy` or `planar-face`).
    #[arg(long)]
    pub anchor: Option<String>,
    /// Updated associated Setup (ID, name, or 0-based index).
    #[arg(long)]
    pub setup: Option<String>,
    /// Updated Setup XY reference Z plane (`stock-top`, `model-top`, `stock-bottom`, `wcs-origin`).
    #[arg(long)]
    pub plane_ref: Option<String>,
    /// Updated 3D planar face ID (when rebinding to `planar-face`).
    #[arg(long)]
    pub face: Option<u32>,
    /// Updated origin placement for planar-face sketches (`face-centroid` or `setup-wcs-projected`).
    #[arg(long)]
    pub origin_mode: Option<String>,
    /// Updated in-plane X-axis clocking angle in degrees (for `planar-face`).
    #[arg(long, allow_hyphen_values = true)]
    pub clock_deg: Option<f64>,
    /// Updated signed Z offset from the anchor plane (`mm` or expression).
    #[arg(long, allow_hyphen_values = true)]
    pub z_offset: Option<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SketchDuplicateEntityArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Sketch (ID, name, or 0-based index).
    #[arg(long)]
    pub sketch: String,
    /// Source entity (ID, name, or 0-based index).
    #[arg(long)]
    pub entity: String,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}
