//! `chipcutter sketch` — 2D Sketch Layer creation, primitive/text authoring, region rebuild,
//! and Setup-aligned feature extraction (`list`, `inspect`, `create`, `add-rect`, `add-circle`,
//! `add-slot`, `add-polygon`, `add-polyline`, `add-bolt-circle`, `add-text`, `move-entity`,
//! `set-construction`, `remove-entity`, `rebuild`, `extract-features`).

use std::path::PathBuf;

use chip_cad::{FaceId, SurfaceKind};
use chip_cam::{
    CamError, ExtractedFeature25D, GeometrySelectionItem, cad_binding_to_sketch_face,
    extract_selection_features_with_sketches,
};
use chip_math::{ArcPolyline2D, ArcSegment2D, DVec2, DisplayUnit, EvalContext, ParamLength};
use chip_project::{
    ProjectDocument, mark_sketch_dependent_ops_dirty, move_sketch_entity_to_slot_in_project,
    portable_model_path,
};
use chip_sketch::{
    DxfImportOptions, FaceSketchOriginMode, HersheyFontKind, PointPatternSpec, PolygonSizingMode,
    RectAnchorMode, SketchAnchor, SketchEntity, SketchEntityEntry, SketchFontSource, SketchLayer,
    SketchPlaneRef, SketchTextSpec, SketchTransform2D, SketchTransformAnchor, SlotLengthMode,
    SvgImportOptions, TextHAlign, TextVAlign, VectorImportUnits, import_dxf_path, import_svg_path,
};
use clap::{Args, Subcommand};
use serde::Serialize;

use crate::{
    commands::{
        author_util::{
            dest_index_to_slot, find_setup_index, find_sketch_index, load_json_arg,
            parse_param_length_deferred, print_json, save_project_to_dest,
        },
        load_project_or_chipz, load_setup_cad_doc,
    },
    io::CliExitCode,
};

#[derive(Debug, Subcommand)]
pub enum SketchCommands {
    /// List all 2D Sketch Layers in a project.
    List(Box<SketchListArgs>),
    /// Inspect evaluated regions, islands, open chains, entities, and hole centers of a Sketch Layer.
    Inspect(Box<SketchInspectArgs>),
    /// Create a new 2D Sketch Layer anchored to Setup XY or a 3D planar B-Rep face.
    Create(Box<SketchCreateArgs>),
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

#[derive(Debug, Serialize)]
struct HoleCenterJson {
    entity_id: String,
    center_xy: [f64; 2],
    diameter_mm: f64,
}

#[derive(Debug, Serialize)]
struct RegionInspectJson {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    sub_layer: Option<String>,
    outer_segment_count: usize,
    island_count: usize,
    area_mm2: f64,
    aabb_min: [f64; 2],
    aabb_max: [f64; 2],
}

#[derive(Debug, Serialize)]
struct EntityInspectJson {
    index: usize,
    id: String,
    name: String,
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    sub_layer: Option<String>,
    is_construction: bool,
    polyline_count: usize,
}

#[derive(Debug, Serialize)]
struct SketchInspectJson {
    id: String,
    name: String,
    setup_id: String,
    visible: bool,
    anchor_kind: String,
    entity_count: usize,
    region_count: usize,
    total_island_count: usize,
    open_chain_count: usize,
    hole_count: usize,
    sub_layers: Vec<String>,
    aabb_min: Option<[f64; 2]>,
    aabb_max: Option<[f64; 2]>,
    entities: Vec<EntityInspectJson>,
    regions: Vec<RegionInspectJson>,
    holes: Vec<HoleCenterJson>,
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

fn find_entity_index(sk: &SketchLayer, filter: &str) -> Result<usize, String> {
    let raw = filter.trim();
    if let Some(i) = sk
        .entities
        .iter()
        .position(|e| e.id.eq_ignore_ascii_case(raw))
    {
        return Ok(i);
    }
    if let Some(i) = sk
        .entities
        .iter()
        .position(|e| e.name.eq_ignore_ascii_case(raw))
    {
        return Ok(i);
    }
    if let Ok(i) = raw.parse::<usize>()
        && i < sk.entities.len()
    {
        return Ok(i);
    }
    Err(format!("entity '{raw}' not found in sketch '{}'", sk.id))
}

fn allocate_entity_id(
    sk: &SketchLayer,
    explicit: Option<String>,
    prefix: &str,
) -> Result<String, String> {
    if let Some(id) = explicit {
        if id.trim().is_empty() {
            return Err("--id must not be empty".to_string());
        }
        if sk.entities.iter().any(|e| e.id == id) {
            return Err(format!(
                "entity ID '{id}' already exists in sketch '{}'",
                sk.id
            ));
        }
        return Ok(id);
    }
    let mut n = sk.entities.len() + 1;
    loop {
        let cand = format!("{prefix}_{n}");
        if !sk.entities.iter().any(|e| e.id == cand) {
            return Ok(cand);
        }
        n += 1;
    }
}

fn sketch_eval_context(
    proj: &ProjectDocument,
    sketch_idx: usize,
    project_dir: Option<&std::path::Path>,
) -> EvalContext {
    let target_setup = proj.sketches[sketch_idx].anchor.setup_id();
    let setup_idx = proj
        .setups
        .iter()
        .position(|s| s.id == target_setup)
        .unwrap_or(0);
    if let Ok(cad_doc) = load_setup_cad_doc(proj, setup_idx, project_dir)
        && let Some(setup) = proj.setups.get(setup_idx)
        && let Ok(resolved) =
            setup.resolve_with_sketches(&cad_doc, &proj.sketches, proj.display_units)
    {
        return resolved.eval_context(proj.display_units);
    }
    EvalContext::new(proj.display_units)
}

fn finalize_sketch_mutation(
    proj: &mut ProjectDocument,
    sketch_idx: usize,
    source_path: &std::path::Path,
    output: Option<PathBuf>,
) -> Result<(PathBuf, usize, usize), Box<dyn std::error::Error>> {
    let ctx = sketch_eval_context(proj, sketch_idx, source_path.parent());
    let custom_fonts = proj.load_custom_fonts(source_path.parent());
    let sk_id = proj.sketches[sketch_idx].id.clone();
    proj.sketches[sketch_idx].reevaluate(&ctx);
    proj.sketches[sketch_idx].rebuild_regions(Some(&custom_fonts));
    let ent_count = proj.sketches[sketch_idx].entities.len();
    let reg_count = proj.sketches[sketch_idx].regions.len();
    mark_sketch_dependent_ops_dirty(proj, &sk_id);
    let dest = save_project_to_dest(proj, source_path, output)?;
    Ok((dest, ent_count, reg_count))
}

#[inline(never)]
pub fn dispatch_sketch(cmd: SketchCommands) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    match cmd {
        SketchCommands::List(args) => run_sketch_list(*args),
        SketchCommands::Inspect(args) => run_sketch_inspect(*args),
        SketchCommands::Create(args) => run_sketch_create(*args),
        SketchCommands::AddRect(args) => run_sketch_add_rect(*args),
        SketchCommands::AddCircle(args) => run_sketch_add_circle(*args),
        SketchCommands::AddSlot(args) => run_sketch_add_slot(*args),
        SketchCommands::AddPolygon(args) => run_sketch_add_polygon(*args),
        SketchCommands::AddPolyline(args) => run_sketch_add_polyline(*args),
        SketchCommands::AddBoltCircle(args) => run_sketch_add_bolt_circle(*args),
        SketchCommands::AddText(args) => run_sketch_add_text(*args),
        SketchCommands::MoveEntity(args) => run_sketch_move_entity(*args),
        SketchCommands::SetConstruction(args) => run_sketch_set_construction(*args),
        SketchCommands::RemoveEntity(args) => run_sketch_remove_entity(*args),
        SketchCommands::Rebuild(args) => run_sketch_rebuild(*args),
        SketchCommands::ExtractFeatures(args) => run_sketch_extract_features(*args),
        SketchCommands::Transform(args) => run_sketch_transform(*args),
        SketchCommands::Import2d(args) => run_sketch_import_2d(*args),
    }
}

#[inline(never)]
pub fn run_sketch_list(args: SketchListArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&args.project)?;
    let proj = &loaded.proj;

    #[derive(Serialize)]
    struct Row {
        index: usize,
        id: String,
        name: String,
        setup_id: String,
        anchor_kind: String,
        visible: bool,
        entity_count: usize,
        region_count: usize,
        open_chain_count: usize,
        circle_count: usize,
    }

    let rows: Vec<Row> = proj
        .sketches
        .iter()
        .enumerate()
        .map(|(i, s)| Row {
            index: i,
            id: s.id.clone(),
            name: s.name.clone(),
            setup_id: s.anchor.setup_id().to_string(),
            anchor_kind: match s.anchor {
                SketchAnchor::SetupXy { .. } => "setup_xy".to_string(),
                SketchAnchor::PlanarFace { .. } => "planar_face".to_string(),
            },
            visible: s.visible,
            entity_count: s.entities.len(),
            region_count: s.regions.len(),
            open_chain_count: s.open_chain_count(),
            circle_count: s.circle_count(),
        })
        .collect();

    if args.json {
        print_json(&rows)?;
    } else {
        crate::cli_println!(
            "=== Sketches in '{}' ({}) ===",
            proj.project_name,
            rows.len()
        );
        for r in &rows {
            crate::cli_println!(
                "  #{}: [{}] {} | setup={} ({}) | {} entity(ies), {} region(s), {} open chain(s), {} circle/hole(s)",
                r.index,
                r.id,
                r.name,
                r.setup_id,
                r.anchor_kind,
                r.entity_count,
                r.region_count,
                r.open_chain_count,
                r.circle_count
            );
        }
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_sketch_inspect(
    args: SketchInspectArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&args.project)?;
    let proj = &loaded.proj;
    let sk_idx = find_sketch_index(proj, &args.sketch)?;
    let ctx = sketch_eval_context(proj, sk_idx, loaded.dir.as_deref());
    let custom_fonts = proj.load_custom_fonts(loaded.dir.as_deref());

    let mut sk = proj.sketches[sk_idx].clone();
    sk.reevaluate(&ctx);
    sk.rebuild_regions(Some(&custom_fonts));

    let mut holes = Vec::new();
    let mut entities = Vec::with_capacity(sk.entities.len());
    for (idx, ent) in sk.entities.iter().enumerate() {
        let polys = ent.entity.to_arc_polylines(Some(&custom_fonts));
        entities.push(EntityInspectJson {
            index: idx,
            id: ent.id.clone(),
            name: ent.name.clone(),
            kind: ent.entity.kind_label().to_string(),
            sub_layer: ent.sub_layer.clone(),
            is_construction: ent.is_construction,
            polyline_count: polys.len(),
        });
        if !ent.is_construction {
            match &ent.entity {
                SketchEntity::Circle { diameter, .. } => {
                    if let Some(c) = ent.entity.circle_center_mm() {
                        holes.push(HoleCenterJson {
                            entity_id: ent.id.clone(),
                            center_xy: [c.x, c.y],
                            diameter_mm: diameter.value_mm,
                        });
                    }
                }
                SketchEntity::PointPattern(pat) => {
                    for h in pat.evaluate_holes() {
                        holes.push(HoleCenterJson {
                            entity_id: ent.id.clone(),
                            center_xy: [h.center_xy.x, h.center_xy.y],
                            diameter_mm: h.diameter_mm,
                        });
                    }
                }
                _ => {}
            }
        }
    }

    let regions: Vec<RegionInspectJson> = sk
        .regions
        .iter()
        .map(|r| {
            let b = r.outer_ccw.exact_aabb();
            RegionInspectJson {
                id: r.id.clone(),
                sub_layer: r.sub_layer.clone(),
                outer_segment_count: r.outer_ccw.segments.len(),
                island_count: r.islands_cw.len(),
                area_mm2: r.area_mm2,
                aabb_min: [b.min.x, b.min.y],
                aabb_max: [b.max.x, b.max.y],
            }
        })
        .collect();
    let total_island_count = regions.iter().map(|r| r.island_count).sum();
    let aabb = sk.exact_aabb();
    let (aabb_min, aabb_max) = if aabb.is_valid() {
        (
            Some([aabb.min.x, aabb.min.y]),
            Some([aabb.max.x, aabb.max.y]),
        )
    } else {
        (None, None)
    };

    let report = SketchInspectJson {
        id: sk.id.clone(),
        name: sk.name.clone(),
        setup_id: sk.anchor.setup_id().to_string(),
        visible: sk.visible,
        anchor_kind: match sk.anchor {
            SketchAnchor::SetupXy { .. } => "setup_xy".to_string(),
            SketchAnchor::PlanarFace { .. } => "planar_face".to_string(),
        },
        entity_count: entities.len(),
        region_count: regions.len(),
        total_island_count,
        open_chain_count: sk.open_chain_count(),
        hole_count: holes.len(),
        sub_layers: sk.sub_layer_names(),
        aabb_min,
        aabb_max,
        entities,
        regions,
        holes,
    };

    if args.json {
        print_json(&report)?;
    } else {
        crate::cli_println!(
            "=== Sketch '{}' ({}) | setup={} ({}) ===",
            report.id,
            report.name,
            report.setup_id,
            report.anchor_kind
        );
        crate::cli_println!(
            "Entities: {} | Regions: {} (islands: {}) | Open chains: {} | Holes: {}",
            report.entity_count,
            report.region_count,
            report.total_island_count,
            report.open_chain_count,
            report.hole_count
        );
        for r in &report.regions {
            crate::cli_println!(
                "  Region [{}]: area={:.2} mm^2, {} segs, {} island(s)",
                r.id,
                r.area_mm2,
                r.outer_segment_count,
                r.island_count
            );
        }
        for h in &report.holes {
            crate::cli_println!(
                "  Hole ({}): ({:.3}, {:.3}) Ø{:.3} mm",
                h.entity_id,
                h.center_xy[0],
                h.center_xy[1],
                h.diameter_mm
            );
        }
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_sketch_create(
    args: SketchCreateArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let setup_idx = find_setup_index(&proj, Some(&args.setup))?;
    let setup_id = proj.setups[setup_idx].id.clone();
    let ctx = EvalContext::new(proj.display_units);
    let z_offset = parse_param_length_deferred(&args.z_offset, &ctx)?;
    let cut_depth = parse_param_length_deferred(&args.cut_depth, &ctx)?;

    let sk_id = if let Some(explicit) = args.id {
        if explicit.trim().is_empty() {
            return Err("--id must not be empty".into());
        }
        if proj.sketch(&explicit).is_some() {
            return Err(format!("sketch ID '{explicit}' already exists").into());
        }
        explicit
    } else {
        let mut n = proj.sketches.len() + 1;
        loop {
            let cand = format!("sketch_{n}");
            if proj.sketch(&cand).is_none() {
                break cand;
            }
            n += 1;
        }
    };

    let anchor = match args
        .anchor
        .trim()
        .to_ascii_lowercase()
        .replace('_', "-")
        .as_str()
    {
        "setup-xy" | "xy" => {
            let plane_ref = match args
                .plane_ref
                .trim()
                .to_ascii_lowercase()
                .replace('_', "-")
                .as_str()
            {
                "stock-top" => SketchPlaneRef::StockTop,
                "model-top" => SketchPlaneRef::ModelTop,
                "stock-bottom" => SketchPlaneRef::StockBottom,
                "wcs-origin" | "wcs" | "z0" => SketchPlaneRef::WcsOrigin,
                other => {
                    return Err(format!(
                        "invalid --plane-ref '{other}'; expected stock-top, model-top, stock-bottom, or wcs-origin"
                    )
                    .into());
                }
            };
            SketchAnchor::SetupXy {
                setup_id: setup_id.clone(),
                plane_ref,
                z_offset,
            }
        }
        "planar-face" | "face" => {
            let fid = args
                .face
                .ok_or("--anchor planar-face requires --face <face_id>")?;
            let cad_doc = load_setup_cad_doc(&proj, 0, args.project.parent())?;
            let face = cad_doc
                .face(FaceId(fid))
                .ok_or_else(|| format!("face #{fid} not found in CAD model"))?;
            if !matches!(face.surface, SurfaceKind::Plane { .. }) {
                return Err(format!("face #{fid} is not a planar face").into());
            }
            let binding = cad_doc
                .bind_face(FaceId(fid))
                .ok_or_else(|| format!("failed to bind planar face #{fid}"))?;
            let origin_mode = match args
                .origin_mode
                .trim()
                .to_ascii_lowercase()
                .replace('_', "-")
                .as_str()
            {
                "face-centroid" | "centroid" => FaceSketchOriginMode::FaceCentroid,
                "setup-wcs-projected" | "wcs" => FaceSketchOriginMode::SetupWcsProjected,
                other => {
                    return Err(format!(
                        "invalid --origin-mode '{other}'; expected face-centroid or setup-wcs-projected"
                    )
                    .into());
                }
            };
            SketchAnchor::PlanarFace {
                setup_id: setup_id.clone(),
                face_binding: cad_binding_to_sketch_face(&binding),
                origin_mode,
                x_axis_clock_deg: args.clock_deg,
                z_offset,
            }
        }
        other => {
            return Err(
                format!("invalid --anchor '{other}'; expected setup-xy or planar-face").into(),
            );
        }
    };

    let mut sk = SketchLayer::new(sk_id.clone(), args.name.clone(), setup_id.clone());
    sk.anchor = anchor;
    sk.cut_depth_default = cut_depth;
    proj.sketches.push(sk);
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            id: String,
            name: String,
            setup_id: String,
            anchor: String,
            output_path: String,
        }
        print_json(&Resp {
            id: sk_id,
            name: args.name,
            setup_id,
            anchor: args.anchor,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Created sketch '{}' ({}) anchored to setup '{}' -> {}",
            sk_id,
            args.name,
            setup_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[derive(Serialize)]
struct EntityMutationJson {
    sketch_id: String,
    entity_id: String,
    entity_name: String,
    entity_count: usize,
    region_count: usize,
    output_path: String,
}

#[inline(never)]
pub fn run_sketch_add_rect(
    args: SketchAddRectArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let sk_idx = find_sketch_index(&proj, &args.sketch)?;
    let ctx = sketch_eval_context(&proj, sk_idx, args.project.parent());
    let anchor = match args
        .anchor
        .trim()
        .to_ascii_lowercase()
        .replace('_', "-")
        .as_str()
    {
        "center" => RectAnchorMode::Center,
        "front-left" | "corner" => RectAnchorMode::FrontLeft,
        other => {
            return Err(
                format!("invalid --anchor '{other}'; expected center or front-left").into(),
            );
        }
    };
    let entity_id = allocate_entity_id(&proj.sketches[sk_idx], args.id, "rect")?;
    let entity_name = args
        .name
        .unwrap_or_else(|| format!("Rectangle {}", entity_id));
    let entry = SketchEntityEntry {
        id: entity_id.clone(),
        name: entity_name.clone(),
        sub_layer: args.sub_layer,
        is_construction: args.construction,
        entity: SketchEntity::Rectangle {
            anchor,
            x: parse_param_length_deferred(&args.x, &ctx)?,
            y: parse_param_length_deferred(&args.y, &ctx)?,
            width: parse_param_length_deferred(&args.width, &ctx)?,
            height: parse_param_length_deferred(&args.height, &ctx)?,
            corner_radius: parse_param_length_deferred(&args.corner_radius, &ctx)?,
            rotation_deg: args.rotation,
        },
    };
    proj.sketches[sk_idx].entities.push(entry);
    let (dest, entity_count, region_count) =
        finalize_sketch_mutation(&mut proj, sk_idx, &args.project, args.output)?;
    let sketch_id = proj.sketches[sk_idx].id.clone();

    if args.json {
        print_json(&EntityMutationJson {
            sketch_id,
            entity_id,
            entity_name,
            entity_count,
            region_count,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Added rectangle '{}' to sketch '{}' ({region_count} region(s)) -> {}",
            entity_id,
            sketch_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_sketch_add_circle(
    args: SketchAddCircleArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let sk_idx = find_sketch_index(&proj, &args.sketch)?;
    let ctx = sketch_eval_context(&proj, sk_idx, args.project.parent());
    let entity_id = allocate_entity_id(&proj.sketches[sk_idx], args.id, "circle")?;
    let entity_name = args.name.unwrap_or_else(|| format!("Circle {}", entity_id));
    let entry = SketchEntityEntry {
        id: entity_id.clone(),
        name: entity_name.clone(),
        sub_layer: args.sub_layer,
        is_construction: args.construction,
        entity: SketchEntity::new_circle(
            parse_param_length_deferred(&args.x, &ctx)?,
            parse_param_length_deferred(&args.y, &ctx)?,
            parse_param_length_deferred(&args.diameter, &ctx)?,
        ),
    };
    proj.sketches[sk_idx].entities.push(entry);
    let (dest, entity_count, region_count) =
        finalize_sketch_mutation(&mut proj, sk_idx, &args.project, args.output)?;
    let sketch_id = proj.sketches[sk_idx].id.clone();

    if args.json {
        print_json(&EntityMutationJson {
            sketch_id,
            entity_id,
            entity_name,
            entity_count,
            region_count,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Added circle '{}' to sketch '{}' ({region_count} region(s)) -> {}",
            entity_id,
            sketch_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_sketch_add_slot(
    args: SketchAddSlotArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let sk_idx = find_sketch_index(&proj, &args.sketch)?;
    let ctx = sketch_eval_context(&proj, sk_idx, args.project.parent());
    let mode = match args
        .mode
        .trim()
        .to_ascii_lowercase()
        .replace('_', "-")
        .as_str()
    {
        "center-to-center" | "c2c" => SlotLengthMode::CenterToCenter,
        "overall-length" | "overall" => SlotLengthMode::OverallLength,
        other => {
            return Err(format!(
                "invalid --mode '{other}'; expected center-to-center or overall-length"
            )
            .into());
        }
    };
    let entity_id = allocate_entity_id(&proj.sketches[sk_idx], args.id, "slot")?;
    let entity_name = args.name.unwrap_or_else(|| format!("Slot {}", entity_id));
    let entry = SketchEntityEntry {
        id: entity_id.clone(),
        name: entity_name.clone(),
        sub_layer: args.sub_layer,
        is_construction: args.construction,
        entity: SketchEntity::Slot {
            mode,
            x: parse_param_length_deferred(&args.x, &ctx)?,
            y: parse_param_length_deferred(&args.y, &ctx)?,
            length: parse_param_length_deferred(&args.length, &ctx)?,
            width: parse_param_length_deferred(&args.width, &ctx)?,
            angle_deg: args.angle,
        },
    };
    proj.sketches[sk_idx].entities.push(entry);
    let (dest, entity_count, region_count) =
        finalize_sketch_mutation(&mut proj, sk_idx, &args.project, args.output)?;
    let sketch_id = proj.sketches[sk_idx].id.clone();

    if args.json {
        print_json(&EntityMutationJson {
            sketch_id,
            entity_id,
            entity_name,
            entity_count,
            region_count,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Added slot '{}' to sketch '{}' ({region_count} region(s)) -> {}",
            entity_id,
            sketch_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_sketch_add_polygon(
    args: SketchAddPolygonArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    if args.sides < 3 {
        return Err("invalid --sides: must be >= 3".into());
    }
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let sk_idx = find_sketch_index(&proj, &args.sketch)?;
    let ctx = sketch_eval_context(&proj, sk_idx, args.project.parent());
    let sizing = match args
        .sizing
        .trim()
        .to_ascii_lowercase()
        .replace('_', "-")
        .as_str()
    {
        "across-flats" | "flats" => PolygonSizingMode::AcrossFlats,
        "circumscribed" | "circumscribed-diameter" => PolygonSizingMode::CircumscribedDiameter,
        "inscribed" | "inscribed-diameter" => PolygonSizingMode::InscribedDiameter,
        other => {
            return Err(format!(
                "invalid --sizing '{other}'; expected across-flats, circumscribed, or inscribed"
            )
            .into());
        }
    };
    let entity_id = allocate_entity_id(&proj.sketches[sk_idx], args.id, "poly")?;
    let entity_name = args
        .name
        .unwrap_or_else(|| format!("Polygon {}", entity_id));
    let entry = SketchEntityEntry {
        id: entity_id.clone(),
        name: entity_name.clone(),
        sub_layer: args.sub_layer,
        is_construction: args.construction,
        entity: SketchEntity::RegularPolygon {
            center_x: parse_param_length_deferred(&args.x, &ctx)?,
            center_y: parse_param_length_deferred(&args.y, &ctx)?,
            sides: args.sides,
            sizing,
            diameter: parse_param_length_deferred(&args.diameter, &ctx)?,
            corner_radius: parse_param_length_deferred(&args.corner_radius, &ctx)?,
            rotation_deg: args.rotation,
        },
    };
    proj.sketches[sk_idx].entities.push(entry);
    let (dest, entity_count, region_count) =
        finalize_sketch_mutation(&mut proj, sk_idx, &args.project, args.output)?;
    let sketch_id = proj.sketches[sk_idx].id.clone();

    if args.json {
        print_json(&EntityMutationJson {
            sketch_id,
            entity_id,
            entity_name,
            entity_count,
            region_count,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Added {}-sided polygon '{}' to sketch '{}' ({region_count} region(s)) -> {}",
            args.sides,
            entity_id,
            sketch_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

fn parse_points_polyline(raw: &str, closed: bool) -> Result<ArcPolyline2D, String> {
    let mut pts: Vec<DVec2> = Vec::new();
    for pair in raw.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let (xs, ys) = pair
            .split_once(',')
            .ok_or_else(|| format!("invalid point '{pair}' (expected 'x,y')"))?;
        let x: f64 = xs
            .trim()
            .parse()
            .map_err(|_| format!("invalid X '{xs}' in '{pair}'"))?;
        let y: f64 = ys
            .trim()
            .parse()
            .map_err(|_| format!("invalid Y '{ys}' in '{pair}'"))?;
        if !x.is_finite() || !y.is_finite() {
            return Err(format!("non-finite coordinate in '{pair}'"));
        }
        pts.push(DVec2::new(x, y));
    }
    if pts.len() < 2 {
        return Err("polyline requires at least 2 points".to_string());
    }
    let mut segments = Vec::with_capacity(pts.len());
    for w in pts.windows(2) {
        if w[0].distance(w[1]) > 1e-9 {
            segments.push(ArcSegment2D::Line {
                start: w[0],
                end: w[1],
            });
        }
    }
    if closed {
        let first = pts[0];
        let last = pts[pts.len() - 1];
        if last.distance(first) > 1e-9 {
            segments.push(ArcSegment2D::Line {
                start: last,
                end: first,
            });
        }
    }
    if segments.is_empty() {
        return Err("polyline has zero non-degenerate segments".to_string());
    }
    Ok(ArcPolyline2D { segments, closed })
}

#[inline(never)]
pub fn run_sketch_add_polyline(
    args: SketchAddPolylineArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let sk_idx = find_sketch_index(&proj, &args.sketch)?;
    let ctx = sketch_eval_context(&proj, sk_idx, args.project.parent());
    let polyline = if let Some(ref pj) = args.polyline_json {
        let val = load_json_arg(pj)?;
        serde_json::from_value::<ArcPolyline2D>(val)?
    } else if let Some(ref pts) = args.points {
        parse_points_polyline(pts, args.closed)?
    } else {
        return Err(
            "provide either --points <x1,y1;x2,y2;...> or --polyline-json <json|@file>".into(),
        );
    };

    let entity_id = allocate_entity_id(&proj.sketches[sk_idx], args.id, "polyline")?;
    let entity_name = args
        .name
        .unwrap_or_else(|| format!("Polyline {}", entity_id));
    let entry = SketchEntityEntry {
        id: entity_id.clone(),
        name: entity_name.clone(),
        sub_layer: args.sub_layer,
        is_construction: args.construction,
        entity: SketchEntity::Polyline {
            polyline,
            translate_x: parse_param_length_deferred(&args.translate_x, &ctx)?,
            translate_y: parse_param_length_deferred(&args.translate_y, &ctx)?,
            scale: args.scale,
            rotation_deg: args.rotation,
        },
    };
    proj.sketches[sk_idx].entities.push(entry);
    let (dest, entity_count, region_count) =
        finalize_sketch_mutation(&mut proj, sk_idx, &args.project, args.output)?;
    let sketch_id = proj.sketches[sk_idx].id.clone();

    if args.json {
        print_json(&EntityMutationJson {
            sketch_id,
            entity_id,
            entity_name,
            entity_count,
            region_count,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Added polyline '{}' to sketch '{}' ({region_count} region(s)) -> {}",
            entity_id,
            sketch_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_sketch_add_bolt_circle(
    args: SketchAddBoltCircleArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    if args.count == 0 {
        return Err("invalid --count: must be >= 1".into());
    }
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let sk_idx = find_sketch_index(&proj, &args.sketch)?;
    let ctx = sketch_eval_context(&proj, sk_idx, args.project.parent());
    let entity_id = allocate_entity_id(&proj.sketches[sk_idx], args.id, "bolts")?;
    let entity_name = args
        .name
        .unwrap_or_else(|| format!("Bolt Circle {}", entity_id));
    let entry = SketchEntityEntry {
        id: entity_id.clone(),
        name: entity_name.clone(),
        sub_layer: args.sub_layer,
        is_construction: args.construction,
        entity: SketchEntity::PointPattern(PointPatternSpec::BoltCircle {
            center_x: parse_param_length_deferred(&args.x, &ctx)?,
            center_y: parse_param_length_deferred(&args.y, &ctx)?,
            bolt_circle_diameter: parse_param_length_deferred(&args.bcd, &ctx)?,
            hole_diameter: parse_param_length_deferred(&args.hole_diameter, &ctx)?,
            count: args.count,
            start_angle_deg: args.start_angle,
        }),
    };
    proj.sketches[sk_idx].entities.push(entry);
    let (dest, entity_count, region_count) =
        finalize_sketch_mutation(&mut proj, sk_idx, &args.project, args.output)?;
    let sketch_id = proj.sketches[sk_idx].id.clone();

    if args.json {
        print_json(&EntityMutationJson {
            sketch_id,
            entity_id,
            entity_name,
            entity_count,
            region_count,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Added {}-hole bolt circle '{}' to sketch '{}' -> {}",
            args.count,
            entity_id,
            sketch_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

fn parse_font_source(raw: &str) -> Result<SketchFontSource, String> {
    let trimmed = raw.trim();
    if let Some(path) = trimmed.strip_prefix('@') {
        let bytes =
            std::fs::read(path).map_err(|e| format!("failed to read custom font '{path}': {e}"))?;
        chip_sketch::validate_ttf_font_bytes(&bytes, 0)
            .map_err(|e| format!("corrupt or unsupported custom font '{path}': {e}"))?;
        let sha256 = chip_project::compute_sha256_hex(&bytes);
        return Ok(SketchFontSource::CustomFile {
            path: path.to_string(),
            sha256,
            face_index: 0,
        });
    }
    match trimmed.to_ascii_lowercase().replace('_', "-").as_str() {
        "outline" | "sans" | "builtin" | "ttf" | "dejavu" => Ok(SketchFontSource::BuiltinSansBold),
        "hershey" | "hershey-simplex" | "simplex" => Ok(SketchFontSource::Hershey {
            font: HersheyFontKind::SimplexSans,
        }),
        "hershey-duplex" | "duplex" => Ok(SketchFontSource::Hershey {
            font: HersheyFontKind::DuplexRoman,
        }),
        "hershey-mono" | "mono" => Ok(SketchFontSource::Hershey {
            font: HersheyFontKind::Mono,
        }),
        "hershey-script" | "script" => Ok(SketchFontSource::Hershey {
            font: HersheyFontKind::Script,
        }),
        other => Err(format!(
            "invalid --font '{other}'; expected outline, hershey, hershey-simplex, hershey-duplex, hershey-mono, hershey-script, or @<font.ttf>"
        )),
    }
}

#[inline(never)]
pub fn run_sketch_add_text(
    args: SketchAddTextArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let sk_idx = find_sketch_index(&proj, &args.sketch)?;
    let ctx = sketch_eval_context(&proj, sk_idx, args.project.parent());
    let font = parse_font_source(&args.font)?;
    let h_align = match args.h_align.trim().to_ascii_lowercase().as_str() {
        "left" => TextHAlign::Left,
        "center" | "centre" => TextHAlign::Center,
        "right" => TextHAlign::Right,
        other => {
            return Err(
                format!("invalid --h-align '{other}'; expected left, center, or right").into(),
            );
        }
    };
    let v_align = match args.v_align.trim().to_ascii_lowercase().as_str() {
        "baseline" | "bottom" => TextVAlign::Baseline,
        "middle" | "center" => TextVAlign::Middle,
        "top" => TextVAlign::Top,
        other => {
            return Err(
                format!("invalid --v-align '{other}'; expected baseline, middle, or top").into(),
            );
        }
    };

    let entity_id = allocate_entity_id(&proj.sketches[sk_idx], args.id, "text")?;
    let entity_name = args.name.unwrap_or_else(|| format!("Text {}", entity_id));
    let spec = SketchTextSpec {
        content: args.text,
        font,
        cap_height: parse_param_length_deferred(&args.height, &ctx)?,
        x: parse_param_length_deferred(&args.x, &ctx)?,
        y: parse_param_length_deferred(&args.y, &ctx)?,
        h_align,
        v_align,
        letter_spacing: parse_param_length_deferred(&args.spacing, &ctx)?,
        line_spacing_factor: args.line_spacing,
        rotation_deg: args.rotation,
        mirror_x: args.mirror_x,
        ..SketchTextSpec::default()
    };
    let entry = SketchEntityEntry {
        id: entity_id.clone(),
        name: entity_name.clone(),
        sub_layer: args.sub_layer,
        is_construction: args.construction,
        entity: SketchEntity::Text(spec),
    };
    proj.sketches[sk_idx].entities.push(entry);
    let (dest, entity_count, region_count) =
        finalize_sketch_mutation(&mut proj, sk_idx, &args.project, args.output)?;
    let sketch_id = proj.sketches[sk_idx].id.clone();

    if args.json {
        print_json(&EntityMutationJson {
            sketch_id,
            entity_id,
            entity_name,
            entity_count,
            region_count,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Added text '{}' to sketch '{}' ({region_count} region(s)) -> {}",
            entity_id,
            sketch_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

fn shift_param(p: &mut ParamLength, delta: f64) {
    *p = ParamLength::from_mm(p.value_mm + delta);
}

fn move_entity_xy(
    entity: &mut SketchEntity,
    dx: Option<f64>,
    dy: Option<f64>,
    to_x: Option<ParamLength>,
    to_y: Option<ParamLength>,
) {
    let apply = |px: &mut ParamLength, py: &mut ParamLength| {
        if let Some(nx) = to_x.clone() {
            *px = nx;
        } else if let Some(d) = dx {
            shift_param(px, d);
        }
        if let Some(ny) = to_y.clone() {
            *py = ny;
        } else if let Some(d) = dy {
            shift_param(py, d);
        }
    };

    match entity {
        SketchEntity::Rectangle { x, y, .. } | SketchEntity::Slot { x, y, .. } => apply(x, y),
        SketchEntity::Circle {
            center_x,
            center_y,
            center_xy,
            ..
        } => {
            if let Some(legacy) = center_xy.take() {
                *center_x = ParamLength::from_mm(legacy.x);
                *center_y = ParamLength::from_mm(legacy.y);
            }
            apply(center_x, center_y);
        }
        SketchEntity::RegularPolygon {
            center_x, center_y, ..
        } => apply(center_x, center_y),
        SketchEntity::Polyline {
            translate_x,
            translate_y,
            ..
        } => apply(translate_x, translate_y),
        SketchEntity::PointPattern(pat) => match pat {
            PointPatternSpec::Single { x, y, .. } => apply(x, y),
            PointPatternSpec::LinearGrid {
                origin_x, origin_y, ..
            } => apply(origin_x, origin_y),
            PointPatternSpec::BoltCircle {
                center_x, center_y, ..
            } => apply(center_x, center_y),
        },
        SketchEntity::Text(txt) => apply(&mut txt.x, &mut txt.y),
    }
}

#[inline(never)]
pub fn run_sketch_move_entity(
    args: SketchMoveEntityArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let sk_idx = find_sketch_index(&proj, &args.sketch)?;
    let ctx = sketch_eval_context(&proj, sk_idx, args.project.parent());
    let ent_idx = find_entity_index(&proj.sketches[sk_idx], &args.entity)?;

    let to_x = match &args.to_x {
        Some(s) => Some(parse_param_length_deferred(s, &ctx)?),
        None => None,
    };
    let to_y = match &args.to_y {
        Some(s) => Some(parse_param_length_deferred(s, &ctx)?),
        None => None,
    };
    if args.dx.is_some() || args.dy.is_some() || to_x.is_some() || to_y.is_some() {
        move_entity_xy(
            &mut proj.sketches[sk_idx].entities[ent_idx].entity,
            args.dx,
            args.dy,
            to_x,
            to_y,
        );
    }

    let mut final_idx = ent_idx;
    if let Some(dst) = args.to_slot {
        let len = proj.sketches[sk_idx].entities.len();
        let slot = dest_index_to_slot(len, ent_idx, dst)?;
        final_idx = move_sketch_entity_to_slot_in_project(&mut proj, sk_idx, ent_idx, slot)
            .unwrap_or(ent_idx);
    }

    let entity_id = proj.sketches[sk_idx].entities[final_idx].id.clone();
    let entity_name = proj.sketches[sk_idx].entities[final_idx].name.clone();
    let (dest, entity_count, region_count) =
        finalize_sketch_mutation(&mut proj, sk_idx, &args.project, args.output)?;
    let sketch_id = proj.sketches[sk_idx].id.clone();

    if args.json {
        print_json(&EntityMutationJson {
            sketch_id,
            entity_id,
            entity_name,
            entity_count,
            region_count,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Moved entity '{}' in sketch '{}' (index #{final_idx}) -> {}",
            entity_id,
            sketch_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_sketch_set_construction(
    args: SketchSetConstructionArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let sk_idx = find_sketch_index(&proj, &args.sketch)?;
    let ent_idx = find_entity_index(&proj.sketches[sk_idx], &args.entity)?;
    proj.sketches[sk_idx].entities[ent_idx].is_construction = args.value;
    let entity_id = proj.sketches[sk_idx].entities[ent_idx].id.clone();
    let (dest, entity_count, region_count) =
        finalize_sketch_mutation(&mut proj, sk_idx, &args.project, args.output)?;
    let sketch_id = proj.sketches[sk_idx].id.clone();

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            sketch_id: String,
            entity_id: String,
            is_construction: bool,
            entity_count: usize,
            region_count: usize,
            output_path: String,
        }
        print_json(&Resp {
            sketch_id,
            entity_id,
            is_construction: args.value,
            entity_count,
            region_count,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Set entity '{}' in sketch '{}' construction={} ({region_count} region(s)) -> {}",
            entity_id,
            sketch_id,
            args.value,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_sketch_remove_entity(
    args: SketchRemoveEntityArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let sk_idx = find_sketch_index(&proj, &args.sketch)?;
    let ent_idx = find_entity_index(&proj.sketches[sk_idx], &args.entity)?;
    let removed = proj.sketches[sk_idx].entities.remove(ent_idx);
    let (dest, entity_count, region_count) =
        finalize_sketch_mutation(&mut proj, sk_idx, &args.project, args.output)?;
    let sketch_id = proj.sketches[sk_idx].id.clone();

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            sketch_id: String,
            removed_entity_id: String,
            entity_count: usize,
            region_count: usize,
            output_path: String,
        }
        print_json(&Resp {
            sketch_id,
            removed_entity_id: removed.id,
            entity_count,
            region_count,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Removed entity '{}' from sketch '{}' ({entity_count} entity(ies), {region_count} region(s)) -> {}",
            removed.id,
            sketch_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_sketch_rebuild(
    args: SketchRebuildArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let cad_doc = load_setup_cad_doc(&proj, 0, args.project.parent())?;
    let custom_fonts = proj.load_custom_fonts(args.project.parent());

    let indices: Vec<usize> = if let Some(ref sf) = args.sketch {
        vec![find_sketch_index(&proj, sf)?]
    } else {
        (0..proj.sketches.len()).collect()
    };

    #[derive(Serialize)]
    struct RebuiltRow {
        sketch_id: String,
        entity_count: usize,
        region_count: usize,
        open_chain_count: usize,
    }
    let mut rows = Vec::with_capacity(indices.len());

    if args.sketch.is_none() {
        proj.reevaluate_sketches(&cad_doc, Some(&custom_fonts));
        for sk in &proj.sketches {
            rows.push(RebuiltRow {
                sketch_id: sk.id.clone(),
                entity_count: sk.entities.len(),
                region_count: sk.regions.len(),
                open_chain_count: sk.open_chain_count(),
            });
        }
    } else {
        for sk_idx in indices {
            let ctx = sketch_eval_context(&proj, sk_idx, args.project.parent());
            proj.sketches[sk_idx].reevaluate(&ctx);
            proj.sketches[sk_idx].rebuild_regions(Some(&custom_fonts));
            let sk_id = proj.sketches[sk_idx].id.clone();
            mark_sketch_dependent_ops_dirty(&mut proj, &sk_id);
            rows.push(RebuiltRow {
                sketch_id: sk_id,
                entity_count: proj.sketches[sk_idx].entities.len(),
                region_count: proj.sketches[sk_idx].regions.len(),
                open_chain_count: proj.sketches[sk_idx].open_chain_count(),
            });
        }
    }

    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    if args.json {
        #[derive(Serialize)]
        struct Resp {
            output_path: String,
            sketches: Vec<RebuiltRow>,
        }
        print_json(&Resp {
            output_path: dest.display().to_string(),
            sketches: rows,
        })?;
    } else {
        crate::cli_println!("Rebuilt {} sketch(es) -> {}", rows.len(), dest.display());
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_sketch_extract_features(
    args: SketchExtractFeaturesArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&args.project)?;
    let mut proj = loaded.proj;
    let sk_idx = find_sketch_index(&proj, &args.sketch)?;
    let setup_filter = args
        .setup
        .as_deref()
        .or_else(|| Some(proj.sketches[sk_idx].anchor.setup_id()));
    let setup_idx = find_setup_index(&proj, setup_filter)?;
    let cad_doc = load_setup_cad_doc(&proj, setup_idx, loaded.dir.as_deref())?;
    let custom_fonts = proj.load_custom_fonts(loaded.dir.as_deref());
    proj.reevaluate_sketches(&cad_doc, Some(&custom_fonts));

    let resolved = proj.setups[setup_idx].resolve_with_sketches(
        &cad_doc,
        &proj.sketches,
        proj.display_units,
    )?;
    let sk_id = proj.sketches[sk_idx].id.clone();
    let setup_id = proj.setups[setup_idx].id.clone();

    let sel = [GeometrySelectionItem::SketchLayerAll {
        sketch_id: sk_id.clone(),
        sub_layer: args.sub_layer.clone(),
        reverse: false,
        side_flip: false,
    }];

    match extract_selection_features_with_sketches(&cad_doc, &proj.sketches, &resolved, &sel) {
        Ok(summary) => {
            #[derive(Serialize)]
            struct ExtractedFeatureJson {
                kind: String,
                #[serde(skip_serializing_if = "Option::is_none")]
                area_mm2: Option<f64>,
                #[serde(skip_serializing_if = "Option::is_none")]
                island_count: Option<usize>,
                #[serde(skip_serializing_if = "Option::is_none")]
                segment_count: Option<usize>,
                #[serde(skip_serializing_if = "Option::is_none")]
                closed: Option<bool>,
                #[serde(skip_serializing_if = "Option::is_none")]
                center_wcs: Option<[f64; 2]>,
                #[serde(skip_serializing_if = "Option::is_none")]
                diameter_mm: Option<f64>,
            }
            #[derive(Serialize)]
            struct ExtractOkJson {
                aligned: bool,
                sketch_id: String,
                setup_id: String,
                inferred_top_z_wcs: f64,
                inferred_bottom_z_wcs: f64,
                feature_count: usize,
                features: Vec<ExtractedFeatureJson>,
            }

            let features: Vec<ExtractedFeatureJson> = summary
                .features
                .iter()
                .map(|f| match f {
                    ExtractedFeature25D::PlanarFace {
                        outer_boundary_wcs,
                        inner_islands_wcs,
                        area_mm2,
                        ..
                    } => ExtractedFeatureJson {
                        kind: "planar_region".to_string(),
                        area_mm2: Some(*area_mm2),
                        island_count: Some(inner_islands_wcs.len()),
                        segment_count: Some(outer_boundary_wcs.segments.len()),
                        closed: Some(outer_boundary_wcs.closed),
                        center_wcs: None,
                        diameter_mm: None,
                    },
                    ExtractedFeature25D::Contour { polyline_wcs, .. } => ExtractedFeatureJson {
                        kind: "contour".to_string(),
                        area_mm2: None,
                        island_count: None,
                        segment_count: Some(polyline_wcs.segments.len()),
                        closed: Some(polyline_wcs.closed),
                        center_wcs: None,
                        diameter_mm: None,
                    },
                    ExtractedFeature25D::CylindricalHole {
                        center_wcs,
                        diameter_mm,
                        ..
                    } => ExtractedFeatureJson {
                        kind: "hole".to_string(),
                        area_mm2: None,
                        island_count: None,
                        segment_count: None,
                        closed: None,
                        center_wcs: Some([center_wcs.x, center_wcs.y]),
                        diameter_mm: Some(*diameter_mm),
                    },
                    ExtractedFeature25D::ModeledChamfer { .. } => ExtractedFeatureJson {
                        kind: "modeled_chamfer".to_string(),
                        area_mm2: None,
                        island_count: None,
                        segment_count: None,
                        closed: None,
                        center_wcs: None,
                        diameter_mm: None,
                    },
                })
                .collect();

            let payload = ExtractOkJson {
                aligned: true,
                sketch_id: sk_id,
                setup_id,
                inferred_top_z_wcs: summary.inferred_top_z_wcs,
                inferred_bottom_z_wcs: summary.inferred_bottom_z_wcs,
                feature_count: features.len(),
                features,
            };

            if args.json {
                print_json(&payload)?;
            } else {
                crate::cli_println!(
                    "Extracted {} feature(s) from sketch '{}' in setup '{}' (Z=[{:.2}..{:.2}] mm).",
                    payload.feature_count,
                    payload.sketch_id,
                    payload.setup_id,
                    payload.inferred_bottom_z_wcs,
                    payload.inferred_top_z_wcs
                );
            }
            Ok(CliExitCode::SUCCESS)
        }
        Err(CamError::SketchNotAlignedWithSetupZ { sketch_name, cos_z }) => {
            let msg = CamError::SketchNotAlignedWithSetupZ {
                sketch_name: sketch_name.clone(),
                cos_z,
            }
            .to_string();
            if args.json {
                #[derive(Serialize)]
                struct MisalignedJson {
                    aligned: bool,
                    sketch_id: String,
                    setup_id: String,
                    cos_z: f64,
                    error_kind: String,
                    error: String,
                }
                print_json(&MisalignedJson {
                    aligned: false,
                    sketch_id: sk_id,
                    setup_id,
                    cos_z,
                    error_kind: "sketch_not_aligned_with_setup_z".to_string(),
                    error: msg,
                })?;
                Ok(CliExitCode::FAILURE)
            } else {
                Err(msg.into())
            }
        }
        Err(other) => Err(other.into()),
    }
}

fn parse_transform_anchor(raw: &str) -> Result<SketchTransformAnchor, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "group-center" | "group_center" | "center" => Ok(SketchTransformAnchor::GroupCenter),
        "origin" | "wcs-origin" | "wcs_origin" => Ok(SketchTransformAnchor::Origin),
        other => Err(format!(
            "unsupported --anchor '{other}' (expected group-center or origin)"
        )),
    }
}

fn parse_import_vector_units(raw: &str) -> VectorImportUnits {
    match raw.trim().to_ascii_lowercase().as_str() {
        "mm" | "millimeter" | "millimeters" => VectorImportUnits::Millimeters,
        "in" | "inch" | "inches" => VectorImportUnits::Inches,
        "cm" | "centimeter" | "centimeters" => VectorImportUnits::Centimeters,
        "auto_in" => VectorImportUnits::AutoDetect {
            fallback: DisplayUnit::Inch,
        },
        _ => VectorImportUnits::AutoDetect {
            fallback: DisplayUnit::Millimeter,
        },
    }
}

#[inline(never)]
pub fn run_sketch_transform(
    args: SketchTransformArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&args.project)?;
    let mut proj = loaded.proj;
    let sk_idx = find_sketch_index(&proj, &args.sketch)?;
    let anchor = parse_transform_anchor(&args.anchor)?;
    let scale = args.scale.unwrap_or(1.0);
    let xform = SketchTransform2D {
        scale_xy: (scale, scale),
        fit_width_mm: args.fit_width,
        fit_height_mm: args.fit_height,
        rotation_deg: args.rotate,
        translate_mm: (args.dx, args.dy),
        center_at_origin: args.center_origin,
        anchor,
    };

    let custom_fonts = proj.load_custom_fonts(args.project.parent());
    let sk_id = proj.sketches[sk_idx].id.clone();
    let bbox = proj.sketches[sk_idx].transform_entities(&xform, Some(&custom_fonts))?;
    let entity_count = proj.sketches[sk_idx].entities.len();
    let region_count = proj.sketches[sk_idx].regions.len();
    mark_sketch_dependent_ops_dirty(&mut proj, &sk_id);
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    #[derive(Serialize)]
    struct TransformOut {
        sketch_id: String,
        width_mm: f64,
        height_mm: f64,
        min_xy: [f64; 2],
        max_xy: [f64; 2],
        entity_count: usize,
        region_count: usize,
        output_path: String,
    }
    let out = TransformOut {
        sketch_id: sk_id,
        width_mm: bbox.size().x,
        height_mm: bbox.size().y,
        min_xy: [bbox.min.x, bbox.min.y],
        max_xy: [bbox.max.x, bbox.max.y],
        entity_count,
        region_count,
        output_path: dest.display().to_string(),
    };
    if args.json {
        print_json(&out)?;
    } else {
        crate::cli_println!(
            "Transformed sketch '{}' -> {:.3} x {:.3} mm ({} entities, {} regions); saved to {}",
            out.sketch_id,
            out.width_mm,
            out.height_mm,
            out.entity_count,
            out.region_count,
            out.output_path
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_sketch_import_2d(
    args: SketchImport2dArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&args.project)?;
    let mut proj = loaded.proj;
    let setup_id = match &args.setup {
        Some(sel) => {
            let idx = find_setup_index(&proj, Some(sel))?;
            proj.setups[idx].id.clone()
        }
        None => proj
            .setups
            .first()
            .map_or_else(|| "setup_1".to_string(), |s| s.id.clone()),
    };

    let next_idx = proj.sketches.len() + 1;
    let mut sk_id = format!("sketch_{next_idx}");
    let mut suffix = next_idx;
    while proj.sketches.iter().any(|s| s.id == sk_id) {
        suffix += 1;
        sk_id = format!("sketch_{suffix}");
    }

    let dest_ref = args.output.as_deref().unwrap_or(args.project.as_path());
    let rel_vec = portable_model_path(Some(dest_ref), &args.input);
    let v_units = parse_import_vector_units(&args.units);
    let ext = args
        .input
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    let mut sketch: SketchLayer = match ext.as_str() {
        "dxf" => {
            import_dxf_path(
                &args.input,
                DxfImportOptions {
                    sketch_id: sk_id.clone(),
                    setup_id,
                    source_path: Some(rel_vec),
                    units: v_units,
                    join_tolerance_mm: args.join_tol,
                    ..DxfImportOptions::default()
                },
            )?
            .sketch
        }
        "svg" => {
            let units_override = match args.units.trim().to_ascii_lowercase().as_str() {
                "mm" | "in" | "cm" => Some(v_units),
                _ => None,
            };
            import_svg_path(
                &args.input,
                SvgImportOptions {
                    sketch_id: sk_id.clone(),
                    setup_id,
                    source_path: Some(rel_vec),
                    svg_dpi: args.svg_dpi,
                    units_override,
                    join_tolerance_mm: args.join_tol,
                    ..SvgImportOptions::default()
                },
            )?
            .sketch
        }
        _ => {
            return Err(format!(
                "unsupported 2D vector file extension '{}' (expected .dxf or .svg)",
                args.input.display()
            )
            .into());
        }
    };

    if let Some(name) = args.name.filter(|s| !s.trim().is_empty()) {
        sketch.name = name;
    }

    let needs_transform = args.scale.is_some()
        || args.fit_width.is_some()
        || args.fit_height.is_some()
        || args.center_origin
        || args.rotate.abs() > 1e-9;
    let bbox = if needs_transform {
        let scale = args.scale.unwrap_or(1.0);
        let xform = SketchTransform2D {
            scale_xy: (scale, scale),
            fit_width_mm: args.fit_width,
            fit_height_mm: args.fit_height,
            rotation_deg: args.rotate,
            translate_mm: (0.0, 0.0),
            center_at_origin: args.center_origin,
            anchor: SketchTransformAnchor::GroupCenter,
        };
        let custom_fonts = proj.load_custom_fonts(args.project.parent());
        sketch.transform_entities(&xform, Some(&custom_fonts))?
    } else {
        sketch.bounding_box_2d().unwrap_or(chip_math::Aabb2::EMPTY)
    };

    let entity_count = sketch.entities.len();
    let region_count = sketch.regions.len();
    let circle_count = sketch.circle_count();
    let open_chain_count = sketch.open_chain_count();
    proj.sketches.push(sketch);
    mark_sketch_dependent_ops_dirty(&mut proj, &sk_id);
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    #[derive(Serialize)]
    struct Import2dOut {
        sketch_id: String,
        width_mm: f64,
        height_mm: f64,
        min_xy: Option<[f64; 2]>,
        max_xy: Option<[f64; 2]>,
        entity_count: usize,
        region_count: usize,
        circle_count: usize,
        open_chain_count: usize,
        output_path: String,
    }
    let valid = bbox.is_valid();
    let out = Import2dOut {
        sketch_id: sk_id,
        width_mm: if valid { bbox.size().x } else { 0.0 },
        height_mm: if valid { bbox.size().y } else { 0.0 },
        min_xy: valid.then_some([bbox.min.x, bbox.min.y]),
        max_xy: valid.then_some([bbox.max.x, bbox.max.y]),
        entity_count,
        region_count,
        circle_count,
        open_chain_count,
        output_path: dest.display().to_string(),
    };
    if args.json {
        print_json(&out)?;
    } else {
        crate::cli_println!(
            "Imported '{}' -> Sketch '{}' ({:.3} x {:.3} mm, {} entities, {} regions); saved to {}",
            args.input.display(),
            out.sketch_id,
            out.width_mm,
            out.height_mm,
            out.entity_count,
            out.region_count,
            out.output_path
        );
    }
    Ok(CliExitCode::SUCCESS)
}
