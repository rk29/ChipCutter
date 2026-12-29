//! Modular fixture plate, grid-snapped dowel pin & bolt-down clamp, and Vise-to-Fixture-Plate
//! Dowel Flip Wizard CLI handlers (`chip-cli`, Milestone 109).
//!
//! All argument structs are boxed inside [`crate::cli::WorkholdingCommands`] and every command
//! entry point is marked `#[inline(never)]` to preserve the Windows `768 KiB` CLI parser stack
//! guard.

use std::path::PathBuf;

use chip_cam::{
    FixtureBody, FixtureGridPattern, FixtureKind, FixturePlateClamp, FixturePlatePin,
    FixturePlatePreset, FixturePlateSlotIssue, FixtureZRef, GridCoord, PinWcsZDatum, Setup,
    WorkOffsetSlot, hole_kind_at, validate_fixture_plate_slots,
};
use chip_math::{EvalContext, ParamLength};
use chip_project::{
    CommandOutcome, FixturePlateWorkflowConfig, FlipAxis, FlipJigPinCount, ProjectCommand,
    ProjectDocument, ProjectQuery, ProjectSession, QueryContext, QueryOutcome,
};
use clap::Args;
use serde::Serialize;

use crate::io::CliExitCode;

use super::{
    author_util::{find_setup_index, print_json, save_project_to_dest},
    load_setup_cad_doc,
    workholding::{execute_add_fixture_and_save, parse_z_ref},
};

fn default_plate_clearance_mm() -> f64 {
    FixtureBody::default_fixture_plate("", "", FixturePlatePreset::SmwMetric20mm)
        .clearance_margin
        .value_mm
}

#[derive(Debug, Args)]
pub struct AddPlateArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Catalog preset (`smw-20mm`, `smw-carvera-air-20mm`, `smw-half-inch`, `smw-1in`, `smw-10mm`, `custom`).
    #[arg(long, default_value = "smw-20mm")]
    pub preset: String,
    /// Optional grid pitch override (`mm`).
    #[arg(long)]
    pub pitch: Option<f64>,
    /// Optional slab XY dimensions `WxD` (or `W,D`) in `mm`.
    #[arg(long)]
    pub size: Option<String>,
    /// Optional slab thickness override (`mm`).
    #[arg(long)]
    pub thickness: Option<f64>,
    /// Optional grid hole pattern (`checkerboard`, `combined`, `rows`, `staggered-combined`, `staggered-rows`).
    #[arg(long)]
    pub pattern: Option<String>,
    /// Optional plate grid `(0, 0)` origin offset `X,Y` in Setup WCS (`mm`).
    #[arg(long, allow_hyphen_values = true)]
    pub origin_xy: Option<String>,
    /// Top surface Z datum reference (`stock-bottom`, `stock-top`, `wcs-origin`).
    #[arg(long, default_value = "stock-bottom")]
    pub z_ref: String,
    /// Signed Z offset from `z_ref` (`mm`).
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub z_offset: f64,
    /// Optional display name for the fixture plate.
    #[arg(long)]
    pub name: Option<String>,
    /// Safety clearance margin halo (`mm`).
    #[arg(long, default_value_t = default_plate_clearance_mm())]
    pub clearance: f64,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct AddPinArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target FixturePlate fixture ID, name, or 0-based index.
    #[arg(long)]
    pub fixture: String,
    /// Integer plate grid coordinate `col,row` (negative values supported, e.g. `-2,1`).
    #[arg(long, allow_hyphen_values = true)]
    pub grid: String,
    /// Optional nominal dowel pin diameter (`mm`; defaults to plate's dowel hole diameter).
    #[arg(long)]
    pub diameter: Option<f64>,
    /// Optional pin Z protrusion height above plate top (`mm`; defaults to `6.0` mm, or `4.0` mm for 10 mm micro plates).
    #[arg(long)]
    pub protrusion: Option<f64>,
    /// Optional display name for the dowel pin.
    #[arg(long)]
    pub name: Option<String>,
    /// Mark this pin as the fixture plate's primary reference datum pin.
    #[arg(long)]
    pub reference_datum: bool,
    /// Snap `col,row` to the nearest valid in-bounds reamed-dowel hole if needed.
    #[arg(long)]
    pub snap: bool,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct AddPlateClampArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target FixturePlate fixture ID, name, or 0-based index.
    #[arg(long)]
    pub fixture: String,
    /// Integer plate grid coordinate `col,row` for the clamp mounting bolt.
    #[arg(long, allow_hyphen_values = true)]
    pub grid: String,
    /// Orientation yaw angle (`deg` in Setup XY; `0` = nose extends toward `+X`).
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub yaw: f64,
    /// Vertical Z datum reference for the clamp strap underside (`stock-top`, `stock-bottom`, `wcs-origin`).
    #[arg(long, default_value = "stock-top")]
    pub z_ref: String,
    /// Signed Z offset from `z_ref` (`mm`).
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub z_offset: f64,
    /// Optional strap dimensions `LxWxH` (or `L,W,H`) in `mm`.
    #[arg(long)]
    pub strap: Option<String>,
    /// Optional nose overhang forward from bolt center (`mm`).
    #[arg(long)]
    pub nose: Option<f64>,
    /// Optional display name for the bolt-down clamp.
    #[arg(long)]
    pub name: Option<String>,
    /// Snap `col,row` to the nearest valid in-bounds threaded hole if needed.
    #[arg(long)]
    pub snap: bool,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct EditPinArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target FixturePlate fixture ID, name, or 0-based index.
    #[arg(long)]
    pub fixture: String,
    /// Target dowel pin ID, name, or 0-based index on the plate.
    #[arg(long, alias = "id")]
    pub pin: String,
    /// Updated integer plate grid coordinate `col,row` (negative values supported, e.g. `-2,1`).
    #[arg(long, allow_hyphen_values = true)]
    pub grid: Option<String>,
    /// Updated nominal dowel pin diameter (`mm`).
    #[arg(long)]
    pub diameter: Option<f64>,
    /// Updated pin Z protrusion height above plate top (`mm`).
    #[arg(long)]
    pub protrusion: Option<f64>,
    /// Updated display name for the dowel pin.
    #[arg(long)]
    pub name: Option<String>,
    /// Set or clear whether this pin is the fixture plate's primary reference datum (`true` or `false`).
    #[arg(long, action = clap::ArgAction::Set)]
    pub reference_datum: Option<bool>,
    /// Snap `col,row` to the nearest valid in-bounds reamed-dowel hole if needed.
    #[arg(long)]
    pub snap: bool,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct EditPlateClampArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target FixturePlate fixture ID, name, or 0-based index.
    #[arg(long)]
    pub fixture: String,
    /// Target bolt-down clamp ID, name, or 0-based index on the plate.
    #[arg(long, alias = "id")]
    pub clamp: String,
    /// Updated integer plate grid coordinate `col,row` for the clamp mounting bolt.
    #[arg(long, allow_hyphen_values = true)]
    pub grid: Option<String>,
    /// Updated orientation yaw angle (`deg` in Setup XY; `0` = nose extends toward `+X`).
    #[arg(long, allow_hyphen_values = true)]
    pub yaw: Option<f64>,
    /// Updated vertical Z datum reference for the clamp strap underside (`stock-top`, `stock-bottom`, `wcs-origin`).
    #[arg(long)]
    pub z_ref: Option<String>,
    /// Updated signed Z offset from `z_ref` (`mm`).
    #[arg(long, allow_hyphen_values = true)]
    pub z_offset: Option<f64>,
    /// Updated strap dimensions `LxWxH` (or `L,W,H`) in `mm`.
    #[arg(long)]
    pub strap: Option<String>,
    /// Updated nose overhang forward from bolt center (`mm`).
    #[arg(long)]
    pub nose: Option<f64>,
    /// Updated display name for the bolt-down clamp.
    #[arg(long)]
    pub name: Option<String>,
    /// Snap `col,row` to the nearest valid in-bounds threaded hole if needed.
    #[arg(long)]
    pub snap: bool,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct PlateFlipWizardArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Catalog preset (`smw-20mm`, `smw-carvera-air-20mm`, `smw-half-inch`, `smw-1in`, `smw-10mm`, `custom`).
    #[arg(long, default_value = "smw-20mm")]
    pub preset: String,
    /// Optional grid pitch override (`mm`).
    #[arg(long)]
    pub pitch: Option<f64>,
    /// Optional slab XY dimensions `WxD` (or `W,D`) in `mm`.
    #[arg(long)]
    pub size: Option<String>,
    /// Optional slab thickness override (`mm`).
    #[arg(long)]
    pub thickness: Option<f64>,
    /// Optional grid hole pattern (`checkerboard`, `combined`, `rows`, `staggered-combined`, `staggered-rows`).
    #[arg(long)]
    pub pattern: Option<String>,
    /// Flip axis (`x` = front-to-back, `y` = left-to-right).
    #[arg(long, default_value = "x")]
    pub flip_axis: String,
    /// Number of symmetric flip-invariant dowel pins (`2` or `4`).
    #[arg(long, default_value_t = 2)]
    pub pin_count: usize,
    /// Optional nominal dowel pin diameter (`mm`; defaults to plate's dowel diameter).
    #[arg(long)]
    pub pin_dia: Option<f64>,
    /// Optional pin Z protrusion above fixture plate (`mm`).
    #[arg(long)]
    pub pin_protrusion: Option<f64>,
    /// Optional dowel bore depth into stock (`mm`, must be >= pin_protrusion + 0.5).
    #[arg(long)]
    pub pin_depth: Option<f64>,
    /// Number of low-profile bolt-down clamps (`0`, `2`, or `4`).
    #[arg(long, default_value_t = 2)]
    pub clamp_count: u8,
    /// Include Setup 0 (Vise Dowel-Prep) for rough / bandsaw-cut stock (`true`/`false`).
    #[arg(long, num_args = 0..=1, default_missing_value = "true")]
    pub include_vise_prep: Option<bool>,
    /// Anchor Setup 1 & Setup 2 WCS directly to Pin 1 (`true`/`false`).
    #[arg(long, num_args = 0..=1, default_missing_value = "true")]
    pub probed_pin_wcs: Option<bool>,
    /// Z zero plane when `--probed-pin-wcs` is enabled (`stock-top`, `plate-top`, `pin-top`, `stock-bottom`).
    #[arg(long)]
    pub z_datum: Option<String>,
    /// Generate a Setup 1 localized facing window clear of pins & clamps (`true`/`false`).
    #[arg(long, num_args = 0..=1, default_missing_value = "true")]
    pub localized_facing: Option<bool>,
    /// Generate a Setup 1 tabbed perimeter contour (`true`/`false`).
    #[arg(long, num_args = 0..=1, default_missing_value = "true")]
    pub perimeter_tabs: Option<bool>,
    /// Emit opt-in G-code probing macro block for Pin 1 on Setup 1 & Setup 2.
    #[arg(long, num_args = 0..=1, default_missing_value = "true")]
    pub emit_probe_macro: Option<bool>,
    /// Target Setup 1 (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

pub(crate) fn parse_plate_preset(raw: &str) -> Result<FixturePlatePreset, String> {
    match raw.trim().to_ascii_lowercase().replace('_', "-").as_str() {
        "smw-20mm" | "smw-metric-20mm" | "20mm" | "metric-20mm" => {
            Ok(FixturePlatePreset::SmwMetric20mm)
        }
        "smw-carvera-air-20mm" | "smw-carvera-air" | "carvera-air" | "carvera-air-20mm" => {
            Ok(FixturePlatePreset::SmwCarveraAir20mm)
        }
        "smw-half-inch" | "smw-imperial-half-inch" | "half-inch" | "0.5in" | "smw-0.5in" => {
            Ok(FixturePlatePreset::SmwImperialHalfInch)
        }
        "smw-1in" | "smw-one-inch" | "smw-imperial-one-inch" | "1in" | "one-inch" => {
            Ok(FixturePlatePreset::SmwImperialOneInch)
        }
        "smw-10mm" | "smw-micro-10mm" | "10mm" | "micro-10mm" => {
            Ok(FixturePlatePreset::SmwMicro10mm)
        }
        "custom" => Ok(FixturePlatePreset::Custom),
        other => Err(format!(
            "invalid --preset '{other}'; expected 'smw-20mm', 'smw-carvera-air-20mm', 'smw-half-inch', 'smw-1in', 'smw-10mm', or 'custom'"
        )),
    }
}

pub(crate) fn parse_grid_pattern(raw: &str) -> Result<FixtureGridPattern, String> {
    match raw.trim().to_ascii_lowercase().replace('_', "-").as_str() {
        "checkerboard" | "alternating-checkerboard" | "alternating" => {
            Ok(FixtureGridPattern::AlternatingCheckerboard)
        }
        "combined" | "all-combined" | "all-combined-threaded-and-dowel" => {
            Ok(FixtureGridPattern::AllCombinedThreadedAndDowel)
        }
        "rows" | "rows-alternating" | "alternating-rows" => Ok(FixtureGridPattern::RowsAlternating),
        "staggered-combined" | "staggered" | "carvera-staggered" => {
            Ok(FixtureGridPattern::StaggeredCombined)
        }
        "staggered-rows" | "staggered-rows-alternating" | "staggered-alternating-rows" => {
            Ok(FixtureGridPattern::StaggeredRowsAlternating)
        }
        other => Err(format!(
            "invalid --pattern '{other}'; expected 'checkerboard', 'combined', 'rows', 'staggered-combined', or 'staggered-rows'"
        )),
    }
}

pub(crate) fn parse_pin_z_datum(raw: &str) -> Result<PinWcsZDatum, String> {
    match raw.trim().to_ascii_lowercase().replace('_', "-").as_str() {
        "stock-top" | "stocktop" => Ok(PinWcsZDatum::StockTop),
        "plate-top" | "platetop" => Ok(PinWcsZDatum::PlateTop),
        "pin-top" | "pintop" => Ok(PinWcsZDatum::PinTop),
        "stock-bottom" | "stockbottom" => Ok(PinWcsZDatum::StockBottom),
        other => Err(format!(
            "invalid --z-datum '{other}'; expected 'stock-top', 'plate-top', 'pin-top', or 'stock-bottom'"
        )),
    }
}

fn parse_grid_coord(raw: &str) -> Result<GridCoord, String> {
    let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
    if parts.len() != 2 {
        return Err(format!(
            "invalid --grid '{raw}'; expected integer 'col,row' (e.g. '-2,1')"
        ));
    }
    let col = parts[0]
        .parse::<i32>()
        .map_err(|_| format!("invalid grid column '{}' in --grid '{raw}'", parts[0]))?;
    let row = parts[1]
        .parse::<i32>()
        .map_err(|_| format!("invalid grid row '{}' in --grid '{raw}'", parts[1]))?;
    Ok(GridCoord::new(col, row))
}

fn parse_f64_pair(raw: &str, flag: &str) -> Result<(f64, f64), String> {
    let parts: Vec<&str> = raw
        .split(['x', 'X', ','])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() != 2 {
        return Err(format!(
            "invalid {flag} '{raw}'; expected two numbers separated by 'x' or ','"
        ));
    }
    let a = parts[0]
        .parse::<f64>()
        .map_err(|_| format!("invalid first number '{}' in {flag}", parts[0]))?;
    let b = parts[1]
        .parse::<f64>()
        .map_err(|_| format!("invalid second number '{}' in {flag}", parts[1]))?;
    if !a.is_finite() || !b.is_finite() {
        return Err(format!("{flag} values must be finite"));
    }
    Ok((a, b))
}

fn parse_f64_triple(raw: &str, flag: &str) -> Result<(f64, f64, f64), String> {
    let parts: Vec<&str> = raw
        .split(['x', 'X', ','])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() != 3 {
        return Err(format!(
            "invalid {flag} '{raw}'; expected three numbers 'LxWxH' or 'L,W,H'"
        ));
    }
    let a = parts[0]
        .parse::<f64>()
        .map_err(|_| format!("invalid first number '{}' in {flag}", parts[0]))?;
    let b = parts[1]
        .parse::<f64>()
        .map_err(|_| format!("invalid second number '{}' in {flag}", parts[1]))?;
    let c = parts[2]
        .parse::<f64>()
        .map_err(|_| format!("invalid third number '{}' in {flag}", parts[2]))?;
    if !a.is_finite() || !b.is_finite() || !c.is_finite() || a <= 0.0 || b <= 0.0 || c <= 0.0 {
        return Err(format!("{flag} dimensions must be finite and > 0"));
    }
    Ok((a, b, c))
}

pub(crate) fn find_fixture_plate_index(setup: &Setup, filter: &str) -> Result<usize, String> {
    let raw = filter.trim();
    if raw.is_empty() {
        return Err("--fixture must not be empty".to_string());
    }
    let idx = setup
        .fixtures
        .iter()
        .position(|f| f.id.eq_ignore_ascii_case(raw) || f.name.eq_ignore_ascii_case(raw))
        .or_else(|| {
            raw.parse::<usize>()
                .ok()
                .filter(|&i| i < setup.fixtures.len())
        })
        .ok_or_else(|| format!("fixture '{raw}' not found in setup '{}'", setup.id))?;
    if !matches!(setup.fixtures[idx].kind, FixtureKind::FixturePlate { .. }) {
        return Err(format!(
            "fixture '{}' ({}) is not a FixturePlate",
            setup.fixtures[idx].id,
            setup.fixtures[idx].kind.short_badge()
        ));
    }
    Ok(idx)
}

#[derive(Debug, Serialize)]
pub(crate) struct PlatePinSummaryJson {
    pub id: String,
    pub name: String,
    pub grid: [i32; 2],
    pub diameter_mm: f64,
    pub protrusion_mm: f64,
    pub is_reference_datum: bool,
    pub hole_kind: String,
}

#[derive(Debug, Serialize)]
pub(crate) struct PlateClampSummaryJson {
    pub id: String,
    pub name: String,
    pub bolt_grid: [i32; 2],
    pub yaw_deg: f64,
    pub z_reference: FixtureZRef,
    pub z_offset_mm: f64,
    pub strap_mm: [f64; 3],
    pub nose_overhang_mm: f64,
    pub hole_kind: String,
}

#[derive(Debug, Serialize)]
pub(crate) struct FixturePlateDetailsJson {
    pub preset: FixturePlatePreset,
    pub hole_pattern: FixtureGridPattern,
    pub grid_pitch_mm: f64,
    pub origin_xy_wcs_mm: [f64; 2],
    pub plate_size_mm: [f64; 3],
    pub threaded_hole_dia_mm: f64,
    pub dowel_hole_dia_mm: f64,
    pub pins: Vec<PlatePinSummaryJson>,
    pub clamps: Vec<PlateClampSummaryJson>,
    pub slot_issues: Vec<FixturePlateSlotIssue>,
}

pub(crate) fn build_fixture_plate_details_json(
    fixture: &FixtureBody,
    eval_ctx: &EvalContext,
) -> Option<FixturePlateDetailsJson> {
    let mut eval_fix = fixture.clone();
    eval_fix.reevaluate(eval_ctx);
    let FixtureKind::FixturePlate {
        preset,
        hole_pattern,
        grid_pitch,
        origin_xy_wcs,
        plate_width_x,
        plate_depth_y,
        plate_thickness,
        threaded_hole_dia,
        dowel_hole_dia,
        pins,
        clamps,
        ..
    } = &eval_fix.kind
    else {
        return None;
    };

    let slot_issues = validate_fixture_plate_slots(
        grid_pitch.value_mm,
        *hole_pattern,
        plate_width_x.value_mm,
        plate_depth_y.value_mm,
        threaded_hole_dia.value_mm,
        dowel_hole_dia.value_mm,
        pins,
        clamps,
    );

    Some(FixturePlateDetailsJson {
        preset: *preset,
        hole_pattern: *hole_pattern,
        grid_pitch_mm: grid_pitch.value_mm,
        origin_xy_wcs_mm: [origin_xy_wcs[0].value_mm, origin_xy_wcs[1].value_mm],
        plate_size_mm: [
            plate_width_x.value_mm,
            plate_depth_y.value_mm,
            plate_thickness.value_mm,
        ],
        threaded_hole_dia_mm: threaded_hole_dia.value_mm,
        dowel_hole_dia_mm: dowel_hole_dia.value_mm,
        pins: pins
            .iter()
            .map(|p| PlatePinSummaryJson {
                id: p.id.clone(),
                name: p.name.clone(),
                grid: [p.grid.col, p.grid.row],
                diameter_mm: p.diameter.value_mm,
                protrusion_mm: p.protrusion.value_mm,
                is_reference_datum: p.is_reference_datum,
                hole_kind: hole_kind_at(*hole_pattern, p.grid).label().to_string(),
            })
            .collect(),
        clamps: clamps
            .iter()
            .map(|c| PlateClampSummaryJson {
                id: c.id.clone(),
                name: c.name.clone(),
                bolt_grid: [c.bolt_grid.col, c.bolt_grid.row],
                yaw_deg: c.yaw_deg,
                z_reference: c.z_reference,
                z_offset_mm: c.z_offset.value_mm,
                strap_mm: [
                    c.strap_length.value_mm,
                    c.strap_width.value_mm,
                    c.strap_height.value_mm,
                ],
                nose_overhang_mm: c.nose_overhang.value_mm,
                hole_kind: hole_kind_at(*hole_pattern, c.bolt_grid).label().to_string(),
            })
            .collect(),
        slot_issues,
    })
}

fn validate_plate_slots_for_fixture(fixture: &FixtureBody) -> Vec<FixturePlateSlotIssue> {
    let FixtureKind::FixturePlate {
        hole_pattern,
        grid_pitch,
        plate_width_x,
        plate_depth_y,
        threaded_hole_dia,
        dowel_hole_dia,
        pins,
        clamps,
        ..
    } = &fixture.kind
    else {
        return Vec::new();
    };
    validate_fixture_plate_slots(
        grid_pitch.value_mm,
        *hole_pattern,
        plate_width_x.value_mm,
        plate_depth_y.value_mm,
        threaded_hole_dia.value_mm,
        dowel_hole_dia.value_mm,
        pins,
        clamps,
    )
}

#[inline(never)]
pub fn run_workholding_add_plate(
    args: AddPlateArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let s_idx = find_setup_index(&proj, args.setup.as_deref())?;
    let preset = parse_plate_preset(&args.preset)?;
    let z_ref = parse_z_ref(&args.z_ref)?;

    let name = args.name.unwrap_or_else(|| preset.short_name().to_string());
    let mut fixture = FixtureBody::default_fixture_plate(String::new(), name, preset);
    fixture.clearance_margin = ParamLength::from_mm(args.clearance);

    if let FixtureKind::FixturePlate {
        z_top_ref,
        hole_pattern,
        grid_pitch,
        origin_xy_wcs,
        z_offset,
        plate_width_x,
        plate_depth_y,
        plate_thickness,
        ..
    } = &mut fixture.kind
    {
        *z_top_ref = z_ref;
        *z_offset = ParamLength::from_mm(args.z_offset);
        if let Some(p) = args.pitch {
            if !p.is_finite() || p <= 0.0 {
                return Err("--pitch must be finite and > 0".into());
            }
            *grid_pitch = ParamLength::from_mm(p);
        }
        if let Some(ref sz) = args.size {
            let (w, d) = parse_f64_pair(sz, "--size")?;
            if w <= 0.0 || d <= 0.0 {
                return Err("--size width and depth must be > 0".into());
            }
            *plate_width_x = ParamLength::from_mm(w);
            *plate_depth_y = ParamLength::from_mm(d);
        }
        if let Some(thk) = args.thickness {
            if !thk.is_finite() || thk <= 0.0 {
                return Err("--thickness must be finite and > 0".into());
            }
            *plate_thickness = ParamLength::from_mm(thk);
        }
        if let Some(ref pat) = args.pattern {
            *hole_pattern = parse_grid_pattern(pat)?;
        }
        if let Some(ref orig) = args.origin_xy {
            let (ox, oy) = parse_f64_pair(orig, "--origin-xy")?;
            *origin_xy_wcs = [ParamLength::from_mm(ox), ParamLength::from_mm(oy)];
        }
    }

    let added = execute_add_fixture_and_save(
        proj,
        &args.project,
        args.output,
        s_idx,
        fixture,
        None,
        args.json,
    )?;

    if args.json {
        print_json(&added)?;
    } else {
        crate::cli_println!(
            "Added FixturePlate '{}' ({}) to setup #{s_idx}.",
            added.fixture_id,
            added.fixture_name
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_workholding_add_pin(
    args: AddPinArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let s_idx = find_setup_index(&proj, args.setup.as_deref())?;
    let f_idx = find_fixture_plate_index(&proj.setups[s_idx], &args.fixture)?;
    let grid = parse_grid_coord(&args.grid)?;

    let (default_dia, default_protrusion, existing_pin_count) =
        match &proj.setups[s_idx].fixtures[f_idx].kind {
            FixtureKind::FixturePlate {
                preset,
                dowel_hole_dia,
                pins,
                ..
            } => (
                dowel_hole_dia.value_mm,
                if matches!(preset, FixturePlatePreset::SmwMicro10mm) {
                    4.0
                } else {
                    6.0
                },
                pins.len(),
            ),
            _ => return Err("selected fixture is not a FixturePlate".into()),
        };

    let dia = args.diameter.unwrap_or(default_dia);
    let protrusion = args.protrusion.unwrap_or(default_protrusion);
    if !dia.is_finite() || dia <= 0.0 {
        return Err("--diameter must be finite and > 0".into());
    }
    if !protrusion.is_finite() || protrusion <= 0.0 {
        return Err("--protrusion must be finite and > 0".into());
    }
    let pin_name = args
        .name
        .unwrap_or_else(|| format!("Pin {}", existing_pin_count + 1));

    let pin = FixturePlatePin::new(
        String::new(),
        pin_name,
        grid,
        dia,
        protrusion,
        args.reference_datum,
    );
    let mut session = ProjectSession::new(proj);
    let CommandOutcome::PlateDowelPinAdded {
        setup_id,
        fixture_id,
        pin_idx,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = session.execute(ProjectCommand::AddPlateDowelPin {
        setup_idx: s_idx,
        fixture_idx: f_idx,
        pin,
        snap_to_nearest_valid: args.snap,
    })?
    else {
        return Err("unexpected command outcome for AddPlateDowelPin".into());
    };
    let proj = session.into_document();

    let slot_issues = validate_plate_slots_for_fixture(&proj.setups[s_idx].fixtures[f_idx]);
    let added_pin = match &proj.setups[s_idx].fixtures[f_idx].kind {
        FixtureKind::FixturePlate { pins, .. } => pins[pin_idx].clone(),
        _ => return Err("fixture plate disappeared unexpectedly".into()),
    };

    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct AddPinResp {
            setup_index: usize,
            setup_id: String,
            fixture_id: String,
            pin_id: String,
            pin_name: String,
            grid: [i32; 2],
            diameter_mm: f64,
            protrusion_mm: f64,
            is_reference_datum: bool,
            slot_issues: Vec<FixturePlateSlotIssue>,
            invalidated_setup_ids: Vec<String>,
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&AddPinResp {
            setup_index: s_idx,
            setup_id,
            fixture_id,
            pin_id: added_pin.id,
            pin_name: added_pin.name,
            grid: [added_pin.grid.col, added_pin.grid.row],
            diameter_mm: added_pin.diameter.value_mm,
            protrusion_mm: added_pin.protrusion.value_mm,
            is_reference_datum: added_pin.is_reference_datum,
            slot_issues,
            invalidated_setup_ids,
            invalidated_op_ids,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Added dowel pin '{}' ({}) at grid ({}, {}) Ø{:.2} mm × {:.2} mm to plate '{}' -> {}",
            added_pin.id,
            added_pin.name,
            added_pin.grid.col,
            added_pin.grid.row,
            added_pin.diameter.value_mm,
            added_pin.protrusion.value_mm,
            fixture_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_workholding_add_plate_clamp(
    args: AddPlateClampArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let s_idx = find_setup_index(&proj, args.setup.as_deref())?;
    let f_idx = find_fixture_plate_index(&proj.setups[s_idx], &args.fixture)?;
    let grid = parse_grid_coord(&args.grid)?;
    if !args.yaw.is_finite() {
        return Err("--yaw must be finite".into());
    }
    let z_ref = parse_z_ref(&args.z_ref)?;
    if !args.z_offset.is_finite() {
        return Err("--z-offset must be finite".into());
    }

    let (threaded_dia, existing_clamp_count) = match &proj.setups[s_idx].fixtures[f_idx].kind {
        FixtureKind::FixturePlate {
            threaded_hole_dia,
            clamps,
            ..
        } => (threaded_hole_dia.value_mm, clamps.len()),
        _ => return Err("selected fixture is not a FixturePlate".into()),
    };

    let clamp_name = args
        .name
        .unwrap_or_else(|| format!("Plate Clamp {}", existing_clamp_count + 1));
    let mut clamp =
        FixturePlateClamp::default_at(String::new(), clamp_name, grid, args.yaw, threaded_dia);
    clamp.z_reference = z_ref;
    clamp.z_offset = ParamLength::from_mm(args.z_offset);
    if let Some(ref strap_raw) = args.strap {
        let (l, w, h) = parse_f64_triple(strap_raw, "--strap")?;
        clamp.strap_length = ParamLength::from_mm(l);
        clamp.strap_width = ParamLength::from_mm(w);
        clamp.strap_height = ParamLength::from_mm(h);
    }
    if let Some(nose) = args.nose {
        if !nose.is_finite() || nose <= 0.0 {
            return Err("--nose must be finite and > 0".into());
        }
        clamp.nose_overhang = ParamLength::from_mm(nose);
    }

    let mut session = ProjectSession::new(proj);
    let CommandOutcome::PlateClampAdded {
        setup_id,
        fixture_id,
        clamp_idx,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = session.execute(ProjectCommand::AddPlateClamp {
        setup_idx: s_idx,
        fixture_idx: f_idx,
        clamp,
        snap_to_nearest_valid: args.snap,
    })?
    else {
        return Err("unexpected command outcome for AddPlateClamp".into());
    };
    let proj = session.into_document();

    let slot_issues = validate_plate_slots_for_fixture(&proj.setups[s_idx].fixtures[f_idx]);
    let added_clamp = match &proj.setups[s_idx].fixtures[f_idx].kind {
        FixtureKind::FixturePlate { clamps, .. } => clamps[clamp_idx].clone(),
        _ => return Err("fixture plate disappeared unexpectedly".into()),
    };

    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct AddPlateClampResp {
            setup_index: usize,
            setup_id: String,
            fixture_id: String,
            clamp_id: String,
            clamp_name: String,
            bolt_grid: [i32; 2],
            yaw_deg: f64,
            z_reference: FixtureZRef,
            z_offset_mm: f64,
            strap_mm: [f64; 3],
            nose_overhang_mm: f64,
            slot_issues: Vec<FixturePlateSlotIssue>,
            invalidated_setup_ids: Vec<String>,
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&AddPlateClampResp {
            setup_index: s_idx,
            setup_id,
            fixture_id,
            clamp_id: added_clamp.id,
            clamp_name: added_clamp.name,
            bolt_grid: [added_clamp.bolt_grid.col, added_clamp.bolt_grid.row],
            yaw_deg: added_clamp.yaw_deg,
            z_reference: added_clamp.z_reference,
            z_offset_mm: added_clamp.z_offset.value_mm,
            strap_mm: [
                added_clamp.strap_length.value_mm,
                added_clamp.strap_width.value_mm,
                added_clamp.strap_height.value_mm,
            ],
            nose_overhang_mm: added_clamp.nose_overhang.value_mm,
            slot_issues,
            invalidated_setup_ids,
            invalidated_op_ids,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Added bolt-down clamp '{}' ({}) at grid ({}, {}) yaw={:.1}° to plate '{}' -> {}",
            added_clamp.id,
            added_clamp.name,
            added_clamp.bolt_grid.col,
            added_clamp.bolt_grid.row,
            added_clamp.yaw_deg,
            fixture_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_workholding_edit_pin(
    args: EditPinArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let s_idx = find_setup_index(&proj, args.setup.as_deref())?;
    let f_idx = find_fixture_plate_index(&proj.setups[s_idx], &args.fixture)?;

    let (pin_idx, mut pin) = match &proj.setups[s_idx].fixtures[f_idx].kind {
        FixtureKind::FixturePlate { pins, .. } => {
            let raw = args.pin.trim();
            let idx = pins
                .iter()
                .position(|p| p.id.eq_ignore_ascii_case(raw) || p.name.eq_ignore_ascii_case(raw))
                .or_else(|| raw.parse::<usize>().ok().filter(|&i| i < pins.len()))
                .ok_or_else(|| {
                    format!(
                        "dowel pin '{raw}' not found on fixture plate '{}'",
                        proj.setups[s_idx].fixtures[f_idx].id
                    )
                })?;
            (idx, pins[idx].clone())
        }
        _ => return Err("selected fixture is not a FixturePlate".into()),
    };

    if let Some(ref grid_raw) = args.grid {
        pin.grid = parse_grid_coord(grid_raw)?;
    }
    if let Some(dia) = args.diameter {
        if !dia.is_finite() || dia <= 0.0 {
            return Err("--diameter must be finite and > 0".into());
        }
        pin.diameter = ParamLength::from_mm(dia);
    }
    if let Some(prot) = args.protrusion {
        if !prot.is_finite() || prot <= 0.0 {
            return Err("--protrusion must be finite and > 0".into());
        }
        pin.protrusion = ParamLength::from_mm(prot);
    }
    if let Some(ref name) = args.name {
        pin.name = name.clone();
    }
    if let Some(ref_datum) = args.reference_datum {
        pin.is_reference_datum = ref_datum;
    }

    let mut session = ProjectSession::new(proj);
    let CommandOutcome::PlateDowelPinUpdated {
        setup_id,
        fixture_id,
        changed,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = session.execute(ProjectCommand::UpdatePlateDowelPin {
        setup_idx: s_idx,
        fixture_idx: f_idx,
        pin_idx,
        pin,
        snap_to_nearest_valid: args.snap,
    })?
    else {
        return Err("unexpected command outcome for UpdatePlateDowelPin".into());
    };
    let proj = session.into_document();
    let slot_issues = validate_plate_slots_for_fixture(&proj.setups[s_idx].fixtures[f_idx]);
    let updated_pin = match &proj.setups[s_idx].fixtures[f_idx].kind {
        FixtureKind::FixturePlate { pins, .. } => pins[pin_idx].clone(),
        _ => return Err("fixture plate disappeared unexpectedly".into()),
    };
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct EditPinResp {
            setup_index: usize,
            setup_id: String,
            fixture_id: String,
            pin_id: String,
            pin_name: String,
            grid: [i32; 2],
            diameter_mm: f64,
            protrusion_mm: f64,
            is_reference_datum: bool,
            changed: bool,
            slot_issues: Vec<FixturePlateSlotIssue>,
            invalidated_setup_ids: Vec<String>,
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&EditPinResp {
            setup_index: s_idx,
            setup_id,
            fixture_id,
            pin_id: updated_pin.id,
            pin_name: updated_pin.name,
            grid: [updated_pin.grid.col, updated_pin.grid.row],
            diameter_mm: updated_pin.diameter.value_mm,
            protrusion_mm: updated_pin.protrusion.value_mm,
            is_reference_datum: updated_pin.is_reference_datum,
            changed,
            slot_issues,
            invalidated_setup_ids,
            invalidated_op_ids,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Updated dowel pin '{}' ({}) at grid ({}, {}) on plate '{}' (changed={changed}) -> {}",
            updated_pin.id,
            updated_pin.name,
            updated_pin.grid.col,
            updated_pin.grid.row,
            fixture_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_workholding_edit_plate_clamp(
    args: EditPlateClampArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let s_idx = find_setup_index(&proj, args.setup.as_deref())?;
    let f_idx = find_fixture_plate_index(&proj.setups[s_idx], &args.fixture)?;

    let (clamp_idx, mut clamp) = match &proj.setups[s_idx].fixtures[f_idx].kind {
        FixtureKind::FixturePlate { clamps, .. } => {
            let raw = args.clamp.trim();
            let idx = clamps
                .iter()
                .position(|c| c.id.eq_ignore_ascii_case(raw) || c.name.eq_ignore_ascii_case(raw))
                .or_else(|| raw.parse::<usize>().ok().filter(|&i| i < clamps.len()))
                .ok_or_else(|| {
                    format!(
                        "plate clamp '{raw}' not found on fixture plate '{}'",
                        proj.setups[s_idx].fixtures[f_idx].id
                    )
                })?;
            (idx, clamps[idx].clone())
        }
        _ => return Err("selected fixture is not a FixturePlate".into()),
    };

    if let Some(ref grid_raw) = args.grid {
        clamp.bolt_grid = parse_grid_coord(grid_raw)?;
    }
    if let Some(yaw) = args.yaw {
        if !yaw.is_finite() {
            return Err("--yaw must be finite".into());
        }
        clamp.yaw_deg = yaw;
    }
    if let Some(ref z_ref_raw) = args.z_ref {
        clamp.z_reference = parse_z_ref(z_ref_raw)?;
    }
    if let Some(z_off) = args.z_offset {
        if !z_off.is_finite() {
            return Err("--z-offset must be finite".into());
        }
        clamp.z_offset = ParamLength::from_mm(z_off);
    }
    if let Some(ref strap_raw) = args.strap {
        let (l, w, h) = parse_f64_triple(strap_raw, "--strap")?;
        clamp.strap_length = ParamLength::from_mm(l);
        clamp.strap_width = ParamLength::from_mm(w);
        clamp.strap_height = ParamLength::from_mm(h);
    }
    if let Some(nose) = args.nose {
        if !nose.is_finite() || nose <= 0.0 {
            return Err("--nose must be finite and > 0".into());
        }
        clamp.nose_overhang = ParamLength::from_mm(nose);
    }
    if let Some(ref name) = args.name {
        clamp.name = name.clone();
    }

    let mut session = ProjectSession::new(proj);
    let CommandOutcome::PlateClampUpdated {
        setup_id,
        fixture_id,
        changed,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = session.execute(ProjectCommand::UpdatePlateClamp {
        setup_idx: s_idx,
        fixture_idx: f_idx,
        clamp_idx,
        clamp,
        snap_to_nearest_valid: args.snap,
    })?
    else {
        return Err("unexpected command outcome for UpdatePlateClamp".into());
    };
    let proj = session.into_document();
    let slot_issues = validate_plate_slots_for_fixture(&proj.setups[s_idx].fixtures[f_idx]);
    let updated_clamp = match &proj.setups[s_idx].fixtures[f_idx].kind {
        FixtureKind::FixturePlate { clamps, .. } => clamps[clamp_idx].clone(),
        _ => return Err("fixture plate disappeared unexpectedly".into()),
    };
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct EditPlateClampResp {
            setup_index: usize,
            setup_id: String,
            fixture_id: String,
            clamp_id: String,
            clamp_name: String,
            bolt_grid: [i32; 2],
            yaw_deg: f64,
            z_reference: FixtureZRef,
            z_offset_mm: f64,
            strap_mm: [f64; 3],
            nose_overhang_mm: f64,
            changed: bool,
            slot_issues: Vec<FixturePlateSlotIssue>,
            invalidated_setup_ids: Vec<String>,
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&EditPlateClampResp {
            setup_index: s_idx,
            setup_id,
            fixture_id,
            clamp_id: updated_clamp.id,
            clamp_name: updated_clamp.name,
            bolt_grid: [updated_clamp.bolt_grid.col, updated_clamp.bolt_grid.row],
            yaw_deg: updated_clamp.yaw_deg,
            z_reference: updated_clamp.z_reference,
            z_offset_mm: updated_clamp.z_offset.value_mm,
            strap_mm: [
                updated_clamp.strap_length.value_mm,
                updated_clamp.strap_width.value_mm,
                updated_clamp.strap_height.value_mm,
            ],
            nose_overhang_mm: updated_clamp.nose_overhang.value_mm,
            changed,
            slot_issues,
            invalidated_setup_ids,
            invalidated_op_ids,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Updated bolt-down clamp '{}' ({}) at grid ({}, {}) yaw={:.1}° on plate '{}' (changed={changed}) -> {}",
            updated_clamp.id,
            updated_clamp.name,
            updated_clamp.bolt_grid.col,
            updated_clamp.bolt_grid.row,
            updated_clamp.yaw_deg,
            fixture_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

fn parse_flip_axis_arg(raw: &str) -> Result<FlipAxis, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "x" | "x-axis" | "x_axis" => Ok(FlipAxis::XAxis),
        "y" | "y-axis" | "y_axis" => Ok(FlipAxis::YAxis),
        other => Err(format!(
            "invalid --flip-axis '{other}'; expected 'x' or 'y'"
        )),
    }
}

fn parse_pin_count_arg(count: usize) -> Result<FlipJigPinCount, String> {
    match count {
        2 => Ok(FlipJigPinCount::TwoOnAxis),
        4 => Ok(FlipJigPinCount::FourSymmetric),
        other => Err(format!(
            "invalid --pin-count '{other}'; expected '2' or '4'"
        )),
    }
}

#[inline(never)]
pub fn run_workholding_plate_flip_wizard(
    args: PlateFlipWizardArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let s_idx = find_setup_index(&proj, args.setup.as_deref())?;
    let preset = parse_plate_preset(&args.preset)?;
    let flip_axis = parse_flip_axis_arg(&args.flip_axis)?;
    let pin_count = parse_pin_count_arg(args.pin_count)?;

    let mut cfg = FixturePlateWorkflowConfig::for_preset(preset);
    cfg.grid_pitch_mm = args.pitch;
    if let Some(ref sz) = args.size {
        let (w, d) = parse_f64_pair(sz, "--size")?;
        cfg.plate_width_x_mm = Some(w);
        cfg.plate_depth_y_mm = Some(d);
    }
    cfg.plate_thickness_mm = args.thickness;
    if let Some(ref pat) = args.pattern {
        cfg.hole_pattern = Some(parse_grid_pattern(pat)?);
    }
    cfg.flip_axis = flip_axis;
    cfg.pin_count = pin_count;
    if let Some(dia) = args.pin_dia {
        cfg.pin_diameter_mm = dia;
    }
    if let Some(prot) = args.pin_protrusion {
        cfg.pin_protrusion_mm = prot;
        if args.pin_depth.is_none() && cfg.pin_bore_depth_mm < prot + 1.0 {
            cfg.pin_bore_depth_mm = prot + 2.0;
        }
    }
    if let Some(depth) = args.pin_depth {
        cfg.pin_bore_depth_mm = depth;
    }
    cfg.clamp_count = args.clamp_count;
    if let Some(v) = args.include_vise_prep {
        cfg.include_vise_prep_setup = v;
    }
    if let Some(v) = args.probed_pin_wcs {
        cfg.anchor_wcs_to_reference_pin = v;
    }
    if let Some(ref zd) = args.z_datum {
        cfg.z_datum = parse_pin_z_datum(zd)?;
    }
    if let Some(v) = args.localized_facing {
        cfg.include_localized_facing = v;
    }
    if let Some(v) = args.perimeter_tabs {
        cfg.include_perimeter_tabs = v;
    }
    if let Some(v) = args.emit_probe_macro {
        cfg.emit_probe_datum_macro = v;
    }
    cfg.vise_prep_setup_id = None;
    cfg.vise_prep_wcs_slot = WorkOffsetSlot::G54;
    cfg.setup2_id = None;
    cfg.setup2_wcs_slot = WorkOffsetSlot::G55;

    let orig_stock = proj.setups[s_idx].stock.clone();
    let pin_hole_diameter_mm = cfg.pin_diameter_mm + cfg.pin_fit_clearance_mm;
    let probed_pin_wcs = cfg.anchor_wcs_to_reference_pin;
    let z_datum = cfg.z_datum;
    let emit_probe_macro = cfg.emit_probe_datum_macro;

    let cad_doc = load_setup_cad_doc(&proj, s_idx, args.project.parent())?;
    let qctx = QueryContext::empty().with_primary_cad(&cad_doc);
    let mut session = ProjectSession::new(proj);
    let CommandOutcome::FixturePlateWizardApplied {
        report,
        grid_pitch_mm,
        pin_spacing_mm,
        max_flip_alignment_error_mm,
        pin_grid_coords,
        setup2_pin_grid_coords,
        clamp_grid_coords,
        invalidated_setup_ids,
        ..
    } = session.execute_with_context(
        ProjectCommand::ApplyFixturePlateWizard {
            setup_idx: s_idx,
            config: Box::new(cfg),
        },
        &qctx,
    )?
    else {
        return Err("unexpected command outcome for ApplyFixturePlateWizard".into());
    };

    let min_pin_part_clearance_mm = session
        .query(
            ProjectQuery::MeasureSetupClearances {
                setup_idx: report.setup1_idx,
            },
            &qctx,
        )
        .ok()
        .and_then(|out| match out {
            QueryOutcome::SetupClearances(rep) => rep
                .flip_jig_dowel_readouts
                .iter()
                .find(|r| r.fixture_id == report.setup1_plate_fixture_id)
                .map(|r| r.min_dowel_to_part_clearance_mm),
            _ => None,
        })
        .unwrap_or(0.0);

    let proj = session.into_document();
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    let hole_pattern = proj.setups[report.setup1_idx]
        .fixtures
        .iter()
        .find(|f| f.id == report.setup1_plate_fixture_id)
        .and_then(|f| match &f.kind {
            FixtureKind::FixturePlate { hole_pattern, .. } => Some(*hole_pattern),
            _ => None,
        })
        .unwrap_or(preset.default_pattern());
    let setup2_clamp_grid_coords: Vec<[i32; 2]> = proj.setups[report.setup2_idx]
        .fixtures
        .iter()
        .find_map(|f| match &f.kind {
            FixtureKind::FixturePlate { clamps, .. } => Some(
                clamps
                    .iter()
                    .map(|c| [c.bolt_grid.col, c.bolt_grid.row])
                    .collect(),
            ),
            _ => None,
        })
        .unwrap_or_default();
    let expanded_stock = proj.setups[report.setup1_idx].stock != orig_stock;

    let vise_prep_setup_id = report
        .vise_prep_setup_idx
        .and_then(|i| proj.setups.get(i))
        .map(|s| s.id.clone());
    let setup1_id = proj.setups[report.setup1_idx].id.clone();
    let setup2_id = proj.setups[report.setup2_idx].id.clone();

    if args.json {
        #[derive(Serialize)]
        struct PlateFlipWizardResp {
            preset: FixturePlatePreset,
            flip_axis: String,
            grid_pitch_mm: f64,
            hole_pattern: FixtureGridPattern,
            pin_hole_diameter_mm: f64,
            pin_spacing_mm: f64,
            pin_grid_coords: Vec<[i32; 2]>,
            setup2_pin_grid_coords: Vec<[i32; 2]>,
            clamp_grid_coords: Vec<[i32; 2]>,
            setup2_clamp_grid_coords: Vec<[i32; 2]>,
            min_pin_part_clearance_mm: f64,
            #[serde(skip_serializing_if = "Option::is_none")]
            min_clamp_part_clearance_mm: Option<f64>,
            max_flip_alignment_error_mm: f64,
            expanded_stock: bool,
            probed_pin_wcs: bool,
            z_datum: PinWcsZDatum,
            emit_probe_macro: bool,
            #[serde(skip_serializing_if = "Option::is_none")]
            vise_prep_setup_idx: Option<usize>,
            #[serde(skip_serializing_if = "Option::is_none")]
            vise_prep_setup_id: Option<String>,
            setup1_idx: usize,
            setup1_id: String,
            setup2_idx: usize,
            setup2_id: String,
            setup1_plate_fixture_id: String,
            pin_sketch_id: String,
            #[serde(skip_serializing_if = "Option::is_none")]
            facing_window_sketch_id: Option<String>,
            #[serde(skip_serializing_if = "Option::is_none")]
            perimeter_sketch_id: Option<String>,
            shared_avoid_id: String,
            setup1_extra_op_ids: Vec<String>,
            warnings: Vec<String>,
            invalidated_setup_ids: Vec<String>,
            output_path: String,
        }
        print_json(&PlateFlipWizardResp {
            preset,
            flip_axis: flip_axis.label().to_string(),
            grid_pitch_mm,
            hole_pattern,
            pin_hole_diameter_mm,
            pin_spacing_mm,
            pin_grid_coords,
            setup2_pin_grid_coords,
            clamp_grid_coords,
            setup2_clamp_grid_coords,
            min_pin_part_clearance_mm,
            min_clamp_part_clearance_mm: None,
            max_flip_alignment_error_mm,
            expanded_stock,
            probed_pin_wcs,
            z_datum,
            emit_probe_macro,
            vise_prep_setup_idx: report.vise_prep_setup_idx,
            vise_prep_setup_id,
            setup1_idx: report.setup1_idx,
            setup1_id,
            setup2_idx: report.setup2_idx,
            setup2_id,
            setup1_plate_fixture_id: report.setup1_plate_fixture_id,
            pin_sketch_id: report.pin_sketch_id,
            facing_window_sketch_id: report.facing_window_sketch_id,
            perimeter_sketch_id: report.perimeter_sketch_id,
            shared_avoid_id: report.shared_avoid_id,
            setup1_extra_op_ids: report.setup1_extra_op_ids,
            warnings: report.warnings,
            invalidated_setup_ids,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "=== Fixture-Plate Dowel Flip Wizard Applied ({} · pitch={:.2} mm · {} pins @ {:.2} mm · {} clamps) ===",
            preset.short_name(),
            grid_pitch_mm,
            pin_grid_coords.len(),
            pin_spacing_mm,
            clamp_grid_coords.len()
        );
        crate::cli_println!(
            "  Flip alignment residual: {:.2e} mm | Min pin clearance: {:.2} mm | Pin hole Ø{:.2} mm",
            max_flip_alignment_error_mm,
            min_pin_part_clearance_mm,
            pin_hole_diameter_mm
        );
        if let Some(ref vid) = vise_prep_setup_id {
            crate::cli_println!("  Setup 0 (Vise Prep): {vid}");
        }
        crate::cli_println!("  Setup 1 (Plate Top): {setup1_id}");
        crate::cli_println!("  Setup 2 (Plate Flip): {setup2_id}");
        for w in &report.warnings {
            crate::cli_println!("  [WARN] {w}");
        }
        crate::cli_println!("Saved updated project to {}", dest.display());
    }
    Ok(CliExitCode::SUCCESS)
}
