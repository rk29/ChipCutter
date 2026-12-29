use std::path::{Path, PathBuf};

use crate::io::CliExitCode;

use chip_cad::load_model_bytes_cad_doc;
use chip_cam::{
    FixtureBody, FixtureKind, FixtureZRef, RotaryAxisKind, RotaryChuckKind, RotaryFixturePreset,
    RotaryJawOrientation, Setup, ViseClampAxis, ViseFixedSide, WorkOffsetSlot,
    resolve_fixture_body_for_stock, resolve_setup_fixtures,
};
use chip_math::{DVec2, EvalContext, ParamLength};
use chip_project::{
    CommandOutcome, FlipAxis, FlipJigConfig, FlipJigPinCount, ModelEntry, ProjectCommand,
    ProjectDocument, ProjectSession, QueryContext, SoftJawBoltPattern, SoftJawConfig,
    SoftJawOutputMode, compute_sha256_hex, portable_model_path,
};
use clap::Args;
use serde::Serialize;

use super::{
    author_util::{
        find_setup_index, parse_f64_vec3, parse_param_vec3, print_json, save_project_to_dest,
    },
    compose_setup_cad_document,
    import_mesh::parse_mesh_unit_override,
    load_project_or_chipz, load_project_part_cads, load_setup_cad_doc,
    workholding_fixtures::{parse_inception_jaw_mode, parse_vise_preset},
    workholding_plate::{FixturePlateDetailsJson, build_fixture_plate_details_json},
};

fn default_vise_parallel_thickness_mm() -> f64 {
    match FixtureBody::default_vise("", "").kind {
        FixtureKind::ViseJaws {
            parallel_thickness, ..
        } => parallel_thickness.value_mm,
        _ => 3.175,
    }
}

fn default_vise_clearance_mm() -> f64 {
    FixtureBody::default_vise("", "").clearance_margin.value_mm
}

fn default_clamp_dims() -> (f64, f64, f64, f64, f64, f64, f64) {
    let body = FixtureBody::default_clamp("", "", DVec2::ZERO, 0.0);
    match body.kind {
        FixtureKind::ToeClamp {
            strap_length,
            strap_width,
            strap_height,
            nose_overhang,
            stud_diameter,
            stud_height_above_strap,
            ..
        } => (
            strap_length.value_mm,
            strap_width.value_mm,
            strap_height.value_mm,
            nose_overhang.value_mm,
            stud_diameter.value_mm,
            stud_height_above_strap.value_mm,
            body.clearance_margin.value_mm,
        ),
        _ => (45.0, 16.0, 10.0, 6.0, 8.0, 12.0, 1.0),
    }
}

fn default_spoilboard_dims() -> (f64, f64, f64, f64) {
    let body = FixtureBody::default_spoilboard("", "");
    match body.kind {
        FixtureKind::Spoilboard {
            thickness,
            margin_xy,
            ..
        } => (
            thickness.value_mm,
            margin_xy.value_mm,
            body.allowed_overcut.value_mm,
            body.clearance_margin.value_mm,
        ),
        _ => (18.0, 25.0, 0.5, 0.5),
    }
}

fn default_imported_model_clearance_mm() -> f64 {
    FixtureBody::default_imported_model("", "", "")
        .clearance_margin
        .value_mm
}

fn default_rotary_clearance_mm() -> f64 {
    FixtureBody::default_rotary_chuck("", "", RotaryFixturePreset::CarveraAir4thAxis)
        .clearance_margin
        .value_mm
}

#[derive(Debug, Args)]
pub struct AddViseArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional display name for the vise fixture.
    #[arg(long)]
    pub name: Option<String>,
    /// Built-in machinist vise catalog preset (`generic`, `inception-low-profile`).
    #[arg(long, default_value = "generic")]
    pub preset: String,
    /// Reversible jaw face mode for presets such as `inception-low-profile` (`serrated`, `step-smooth-3mm`).
    #[arg(long, default_value = "serrated")]
    pub jaw_mode: String,
    /// Include watertight vise base body beneath the jaws (`true`/`false`; defaults `true` for `inception-low-profile`, `false` for `generic`).
    #[arg(long, num_args = 0..=1, default_missing_value = "true", conflicts_with = "no_body")]
    pub include_body: Option<bool>,
    /// Explicitly omit the vise base body beneath the jaws.
    #[arg(long, conflicts_with = "include_body")]
    pub no_body: bool,
    /// Clamp axis (`y` = front/rear jaws default, `x` = left/right jaws).
    #[arg(long, default_value = "y")]
    pub axis: String,
    /// Jaw width along the non-clamping axis (`mm`; defaults to preset: `100` generic, `75` inception-low-profile).
    #[arg(long)]
    pub jaw_width: Option<f64>,
    /// Thickness of each jaw plate (`mm`; defaults to preset: `18` generic, `14` inception-low-profile).
    #[arg(long)]
    pub jaw_thickness: Option<f64>,
    /// Total jaw height (`mm`; defaults to preset: `38` generic, `20` inception-low-profile).
    #[arg(long)]
    pub jaw_height: Option<f64>,
    /// Height of stock bottom gripped upward inside jaws (`mm`; defaults to preset & jaw mode).
    #[arg(long)]
    pub grip_depth: Option<f64>,
    /// Optional inward step-shelf depth under stock bottom (`mm`; defaults to `3.0` for `step-smooth-3mm`, else `0.0`).
    #[arg(long)]
    pub step_depth: Option<f64>,
    /// Optional step-shelf vertical thickness below stock bottom (`mm`; defaults to `3.0` for `step-smooth-3mm`, else `0.0`).
    #[arg(long)]
    pub step_height: Option<f64>,
    /// Include a pair of machinist parallels beneath the workpiece.
    #[arg(long)]
    pub parallels: bool,
    /// Thickness of each parallel bar (`mm`).
    #[arg(long, default_value_t = default_vise_parallel_thickness_mm())]
    pub parallel_thickness: f64,
    /// Stationary fixed jaw side (`positive` = rear/+Y default, `negative` = front/-Y).
    #[arg(long, default_value = "positive")]
    pub fixed_side: String,
    /// Safety clearance margin halo (`mm`).
    #[arg(long, default_value_t = default_vise_clearance_mm())]
    pub clearance: f64,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct AddClampArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional display name for the clamp fixture.
    #[arg(long)]
    pub name: Option<String>,
    /// Clamp nose contact X coordinate in Setup WCS (`mm`).
    #[arg(long, allow_hyphen_values = true)]
    pub x: f64,
    /// Clamp nose contact Y coordinate in Setup WCS (`mm`).
    #[arg(long, allow_hyphen_values = true)]
    pub y: f64,
    /// Outward approach yaw angle (`deg` in Setup XY; `0` = extends toward `+X`).
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub yaw: f64,
    /// Vertical Z datum reference (`stock_top`, `stock_bottom`, `wcs_origin`).
    #[arg(long, default_value = "stock_top")]
    pub z_ref: String,
    /// Signed Z offset from `z_ref` (`mm`).
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub z_offset: f64,
    /// Strap length (`mm`).
    #[arg(long, default_value_t = default_clamp_dims().0)]
    pub strap_length: f64,
    /// Strap width (`mm`).
    #[arg(long, default_value_t = default_clamp_dims().1)]
    pub strap_width: f64,
    /// Strap thickness/height (`mm`).
    #[arg(long, default_value_t = default_clamp_dims().2)]
    pub strap_height: f64,
    /// Nose overlap onto stock edge (`mm`).
    #[arg(long, default_value_t = default_clamp_dims().3)]
    pub nose_overhang: f64,
    /// T-slot stud/bolt diameter (`mm`).
    #[arg(long, default_value_t = default_clamp_dims().4)]
    pub stud_diameter: f64,
    /// Stud/nut height protruding above top of strap (`mm`).
    #[arg(long, default_value_t = default_clamp_dims().5)]
    pub stud_height: f64,
    /// Safety clearance margin halo (`mm`).
    #[arg(long, default_value_t = default_clamp_dims().6)]
    pub clearance: f64,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct AddSpoilboardArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional display name for the spoilboard.
    #[arg(long)]
    pub name: Option<String>,
    /// Top surface Z datum reference (`stock_bottom` default, `stock_top`, `wcs_origin`).
    #[arg(long, default_value = "stock_bottom")]
    pub z_ref: String,
    /// Signed Z offset from `z_ref` (`mm`).
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub z_offset: f64,
    /// Spoilboard thickness (`mm`).
    #[arg(long, default_value_t = default_spoilboard_dims().0)]
    pub thickness: f64,
    /// XY overhang beyond stock footprint (`mm`).
    #[arg(long, default_value_t = default_spoilboard_dims().1)]
    pub margin_xy: f64,
    /// Permitted sacrificial through-cut depth into spoilboard (`mm`).
    #[arg(long, default_value_t = default_spoilboard_dims().2)]
    pub allowed_overcut: f64,
    /// Safety clearance margin halo (`mm`).
    #[arg(long, default_value_t = default_spoilboard_dims().3)]
    pub clearance: f64,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct AddFixtureModelArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Path to fixture 3D CAD (`.step`/`.stp`) or mesh (`.stl`/`.obj`/`.3mf`) model file.
    pub model: PathBuf,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional display name for the fixture body.
    #[arg(long)]
    pub name: Option<String>,
    /// Optional explicit `ModelEntry` ID for the imported fixture CAD model.
    #[arg(long)]
    pub model_id: Option<String>,
    /// Mesh unit override (`auto`, `mm`, `in`, `cm`, `m`, `ft`, `um`).
    #[arg(long, default_value = "auto")]
    pub mesh_units: String,
    /// Setup WCS translation offset `x,y,z` (`mm` or expressions).
    #[arg(long, allow_hyphen_values = true)]
    pub offset: Option<String>,
    /// Euler XYZ rotation `rx,ry,rz` (`deg`).
    #[arg(long, allow_hyphen_values = true)]
    pub rotate: Option<String>,
    /// Safety clearance margin halo (`mm`).
    #[arg(long, default_value_t = default_imported_model_clearance_mm())]
    pub clearance: f64,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct AddRotaryArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional display name for the 4th-axis rotary module fixture.
    #[arg(long)]
    pub name: Option<String>,
    /// Built-in rotary module preset (`carvera-air`, `makera-z1`, `custom`).
    #[arg(long, default_value = "carvera-air")]
    pub preset: String,
    /// Chuck type (`3-jaw` or `4-jaw`; defaults to the preset's chuck kind).
    #[arg(long)]
    pub chuck: Option<String>,
    /// Stepped jaw orientation (`forward` or `reverse`; defaults to the preset's orientation).
    #[arg(long)]
    pub jaws: Option<String>,
    /// Rotary centerline axis (`x`, `y`, `z`; defaults to Setup rotary axis if enabled, else `x`).
    #[arg(long)]
    pub axis: Option<String>,
    /// Chuck side along rotary axis (`negative` or `positive`; defaults to Setup rotary side).
    #[arg(long)]
    pub chuck_end: Option<String>,
    /// Include opposite-end live-center tailstock (overrides preset default).
    #[arg(long, conflicts_with = "no_tailstock")]
    pub tailstock: bool,
    /// Omit opposite-end live-center tailstock (overrides preset default).
    #[arg(long, conflicts_with = "tailstock")]
    pub no_tailstock: bool,
    /// Include mounting base plate underneath headstock/tailstock (overrides preset default).
    #[arg(long, conflicts_with = "no_base_plate")]
    pub base_plate: bool,
    /// Omit mounting base plate (overrides preset default).
    #[arg(long, conflicts_with = "base_plate")]
    pub no_base_plate: bool,
    /// Safety clearance margin halo (`mm`).
    #[arg(long, default_value_t = default_rotary_clearance_mm())]
    pub clearance: f64,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct RemoveFixtureArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Fixture ID, name, or 0-based index to remove (or parent `FixturePlate` when `--hardware-id` is set).
    #[arg(long, alias = "fixture")]
    pub id: String,
    /// Optional dowel pin or plate clamp ID to remove from a `FixturePlate` instead of removing the whole fixture.
    #[arg(long = "hardware-id", alias = "pin-id", alias = "clamp-id")]
    pub hardware_id: Option<String>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

pub(crate) fn next_fixture_id(setup: &Setup, prefix: &str) -> String {
    let mut n = setup.fixtures.len() + 1;
    loop {
        let cand = format!("{prefix}_{n}");
        if !setup.fixtures.iter().any(|f| f.id == cand) {
            return cand;
        }
        n += 1;
    }
}

pub(crate) fn parse_vise_axis(raw: &str) -> Result<ViseClampAxis, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "y" | "y-axis" => Ok(ViseClampAxis::Y),
        "x" | "x-axis" => Ok(ViseClampAxis::X),
        other => Err(format!("invalid --axis '{other}'; expected 'y' or 'x'")),
    }
}

fn parse_fixed_side(raw: &str) -> Result<ViseFixedSide, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "positive" | "pos" | "+" | "rear" | "right" => Ok(ViseFixedSide::Positive),
        "negative" | "neg" | "-" | "front" | "left" => Ok(ViseFixedSide::Negative),
        other => Err(format!(
            "invalid --fixed-side '{other}'; expected 'positive' or 'negative'"
        )),
    }
}

pub(crate) fn parse_z_ref(raw: &str) -> Result<FixtureZRef, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "stock_top" | "stock-top" | "top" => Ok(FixtureZRef::StockTop),
        "stock_bottom" | "stock-bottom" | "bottom" => Ok(FixtureZRef::StockBottom),
        "wcs_origin" | "wcs-origin" | "wcs" | "origin" => Ok(FixtureZRef::WcsOrigin),
        other => Err(format!(
            "invalid --z-ref '{other}'; expected 'stock_top', 'stock_bottom', or 'wcs_origin'"
        )),
    }
}

fn parse_rotary_preset(raw: &str) -> Result<RotaryFixturePreset, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "carvera-air" | "carvera_air" | "carvera-air-4th-axis" | "carvera" => {
            Ok(RotaryFixturePreset::CarveraAir4thAxis)
        }
        "makera-z1" | "makera_z1" | "carvera-z1" | "carvera_z1" | "makera-z1-4th-axis" | "z1" => {
            Ok(RotaryFixturePreset::MakeraZ14thAxis)
        }
        "custom" => Ok(RotaryFixturePreset::Custom),
        other => Err(format!(
            "invalid --preset '{other}'; expected 'carvera-air', 'makera-z1', or 'custom'"
        )),
    }
}

fn parse_rotary_chuck_kind(raw: &str) -> Result<RotaryChuckKind, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "3-jaw" | "3_jaw" | "three_jaw" | "three-jaw" | "3" => Ok(RotaryChuckKind::ThreeJaw),
        "4-jaw" | "4_jaw" | "four_jaw" | "four-jaw" | "4" => Ok(RotaryChuckKind::FourJaw),
        other => Err(format!(
            "invalid --chuck '{other}'; expected '3-jaw' or '4-jaw'"
        )),
    }
}

fn parse_rotary_jaw_orientation(raw: &str) -> Result<RotaryJawOrientation, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "forward" | "fwd" | "standard" => Ok(RotaryJawOrientation::Forward),
        "reverse" | "rev" | "reversed" => Ok(RotaryJawOrientation::Reverse),
        other => Err(format!(
            "invalid --jaws '{other}'; expected 'forward' or 'reverse'"
        )),
    }
}

fn parse_rotary_axis(raw: &str) -> Result<RotaryAxisKind, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "x" | "x-axis" | "a" | "a-axis" => Ok(RotaryAxisKind::XAxis),
        "y" | "y-axis" | "b" | "b-axis" => Ok(RotaryAxisKind::YAxis),
        "z" | "z-axis" | "c" | "c-axis" => Ok(RotaryAxisKind::ZAxis),
        other => Err(format!(
            "invalid --axis '{other}'; expected 'x', 'y', or 'z'"
        )),
    }
}

fn parse_rotary_chuck_end(raw: &str) -> Result<bool, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "negative" | "neg" | "-" | "-u" => Ok(false),
        "positive" | "pos" | "+" | "+u" => Ok(true),
        other => Err(format!(
            "invalid --chuck-end '{other}'; expected 'negative' or 'positive'"
        )),
    }
}

#[derive(Debug, Serialize)]
struct FixtureResolvedSummaryJson {
    id: String,
    name: String,
    kind: String,
    enabled: bool,
    clearance_margin_mm: f64,
    allowed_overcut_mm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    triangle_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    aabb_min_wcs: Option<[f64; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    aabb_max_wcs: Option<[f64; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    plate: Option<FixturePlateDetailsJson>,
    #[serde(skip_serializing_if = "Option::is_none")]
    vise_preset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    jaw_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_jaw_opening_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    vblock_v_vertex_z_wcs_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    vblock_contacts_v_walls: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parallels_elevation_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parallels_clear_channel_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    block_123_height_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[allow(clippy::type_complexity)]
fn extract_catalog_fixture_telemetry(
    fix: &FixtureBody,
    stock: &chip_cam::ResolvedStockGeometry,
) -> (
    Option<String>,
    Option<String>,
    Option<f64>,
    Option<f64>,
    Option<bool>,
    Option<f64>,
    Option<f64>,
    Option<f64>,
) {
    match &fix.kind {
        FixtureKind::ViseJaws {
            preset,
            jaw_mode,
            max_jaw_opening,
            ..
        } => {
            let preset_str = match preset {
                chip_cam::VisePreset::Generic => "generic",
                chip_cam::VisePreset::InceptionLowProfile => "inception_low_profile",
            }
            .to_string();
            let mode_str = match jaw_mode {
                chip_cam::InceptionJawMode::Serrated => "serrated",
                chip_cam::InceptionJawMode::StepSmooth3mm => "step_smooth_3mm",
            }
            .to_string();
            let cap = (max_jaw_opening.value_mm > 1e-4).then_some(max_jaw_opening.value_mm);
            (
                Some(preset_str),
                Some(mode_str),
                cap,
                None,
                None,
                None,
                None,
                None,
            )
        }
        FixtureKind::VBlock(spec) => {
            let seating = spec.resolve_seating(stock);
            (
                None,
                None,
                None,
                Some(seating.v_vertex_z_wcs_mm),
                Some(seating.contacts_v_walls),
                None,
                None,
                None,
            )
        }
        FixtureKind::ParallelsPair(spec) => {
            let elev = spec.resolved_elevation_summary(stock);
            (
                None,
                None,
                None,
                None,
                None,
                Some(elev.through_cut_clearance_mm),
                Some(elev.clear_channel_width_mm),
                None,
            )
        }
        FixtureKind::SetupBlock123(spec) => (
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Some(spec.height_mm()),
        ),
        _ => (None, None, None, None, None, None, None, None),
    }
}

#[inline(never)]
pub fn run_workholding_list(
    project: PathBuf,
    setup_filter: Option<String>,
    json: bool,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&project)?;
    let proj = &loaded.proj;
    let part_cads = load_project_part_cads(proj, loaded.dir.as_deref())?;
    let fixture_docs = proj.load_fixture_cad_documents(loaded.dir.as_deref());

    #[derive(Serialize)]
    struct SetupFixturesJson {
        setup_index: usize,
        setup_id: String,
        setup_name: String,
        wcs_slot: String,
        auto_avoid_fixtures_on_rapids: bool,
        fixtures: Vec<FixtureResolvedSummaryJson>,
    }

    let mut setups_json = Vec::new();
    let mut matched_any = false;

    if !json {
        crate::cli_println!("=== ChipCutter Workholding: {} ===", proj.project_name);
    }

    for (s_idx, setup) in proj.setups.iter().enumerate() {
        if let Some(ref f) = setup_filter {
            let matches_idx = f.parse::<usize>().ok() == Some(s_idx);
            let matches_name =
                setup.id.eq_ignore_ascii_case(f) || setup.name.eq_ignore_ascii_case(f);
            if !matches_idx && !matches_name {
                continue;
            }
        }
        matched_any = true;

        let cad_doc = compose_setup_cad_document(proj, s_idx, &part_cads)?.doc;
        let resolved = setup.resolve_with_sketches(&cad_doc, &proj.sketches, proj.display_units)?;
        let eval_ctx = resolved.eval_context(proj.display_units);

        if !json {
            crate::cli_println!(
                "\nSetup #{s_idx}: {} [{}] (auto_avoid_rapids = {}, {} fixture(s))",
                setup.name,
                setup.wcs_slot.short_code(),
                setup.auto_avoid_fixtures_on_rapids,
                setup.fixtures.len()
            );
            if setup.fixtures.is_empty() {
                crate::cli_println!("  (no workholding fixtures configured)");
            }
        }

        let mut fix_rows = Vec::with_capacity(setup.fixtures.len());
        for fix in &setup.fixtures {
            let status = if fix.enabled { "ENABLED " } else { "DISABLED" };
            let plate_details = build_fixture_plate_details_json(fix, &eval_ctx);
            match resolve_fixture_body_for_stock(
                fix,
                &resolved.stock,
                &eval_ctx,
                resolved.fixture_plate_wcs_shift_xy_mm,
                &mut |id| fixture_docs.get(id),
            ) {
                Ok(sol) => {
                    let b = sol.aabb_wcs;
                    if !json {
                        crate::cli_println!(
                            "  [{status}] {} ({}) — {} | margin={:.2} mm, overcut={:.2} mm | {} tris | WCS AABB X:[{:.2}..{:.2}] Y:[{:.2}..{:.2}] Z:[{:.2}..{:.2}] mm",
                            fix.id,
                            fix.kind.short_badge(),
                            fix.name,
                            sol.clearance_margin_mm,
                            sol.allowed_overcut_mm,
                            sol.mesh_wcs.len(),
                            b.min.x,
                            b.max.x,
                            b.min.y,
                            b.max.y,
                            b.min.z,
                            b.max.z,
                        );
                        if let Some(ref pd) = plate_details {
                            crate::cli_println!(
                                "      Plate: {} | pitch={:.2} mm | {} pin(s), {} clamp(s) | {} slot issue(s)",
                                pd.preset.short_name(),
                                pd.grid_pitch_mm,
                                pd.pins.len(),
                                pd.clamps.len(),
                                pd.slot_issues.len()
                            );
                        }
                    }
                    let (
                        vise_preset,
                        jaw_mode,
                        max_jaw_opening_mm,
                        vblock_v_vertex_z_wcs_mm,
                        vblock_contacts_v_walls,
                        parallels_elevation_mm,
                        parallels_clear_channel_mm,
                        block_123_height_mm,
                    ) = extract_catalog_fixture_telemetry(fix, &resolved.stock);
                    fix_rows.push(FixtureResolvedSummaryJson {
                        id: fix.id.clone(),
                        name: fix.name.clone(),
                        kind: fix.kind.short_badge().to_string(),
                        enabled: fix.enabled,
                        clearance_margin_mm: sol.clearance_margin_mm,
                        allowed_overcut_mm: sol.allowed_overcut_mm,
                        triangle_count: Some(sol.mesh_wcs.len()),
                        aabb_min_wcs: Some([b.min.x, b.min.y, b.min.z]),
                        aabb_max_wcs: Some([b.max.x, b.max.y, b.max.z]),
                        plate: plate_details,
                        vise_preset,
                        jaw_mode,
                        max_jaw_opening_mm,
                        vblock_v_vertex_z_wcs_mm,
                        vblock_contacts_v_walls,
                        parallels_elevation_mm,
                        parallels_clear_channel_mm,
                        block_123_height_mm,
                        error: None,
                    });
                }
                Err(err) => {
                    if !json {
                        crate::cli_println!(
                            "  [{status}] {} ({}) — {} | ERROR: {err}",
                            fix.id,
                            fix.kind.short_badge(),
                            fix.name
                        );
                    }
                    fix_rows.push(FixtureResolvedSummaryJson {
                        id: fix.id.clone(),
                        name: fix.name.clone(),
                        kind: fix.kind.short_badge().to_string(),
                        enabled: fix.enabled,
                        clearance_margin_mm: fix.clearance_margin.value_mm,
                        allowed_overcut_mm: fix.allowed_overcut.value_mm,
                        triangle_count: None,
                        aabb_min_wcs: None,
                        aabb_max_wcs: None,
                        plate: plate_details,
                        vise_preset: None,
                        jaw_mode: None,
                        max_jaw_opening_mm: None,
                        vblock_v_vertex_z_wcs_mm: None,
                        vblock_contacts_v_walls: None,
                        parallels_elevation_mm: None,
                        parallels_clear_channel_mm: None,
                        block_123_height_mm: None,
                        error: Some(err.to_string()),
                    });
                }
            }
        }
        setups_json.push(SetupFixturesJson {
            setup_index: s_idx,
            setup_id: setup.id.clone(),
            setup_name: setup.name.clone(),
            wcs_slot: setup.wcs_slot.short_code().to_string(),
            auto_avoid_fixtures_on_rapids: setup.auto_avoid_fixtures_on_rapids,
            fixtures: fix_rows,
        });
    }

    if !matched_any {
        return Err(format!(
            "no setup matched filter '{}'",
            setup_filter.unwrap_or_default()
        )
        .into());
    }
    if json {
        #[derive(Serialize)]
        struct ListResp {
            project_name: String,
            setups: Vec<SetupFixturesJson>,
        }
        print_json(&ListResp {
            project_name: proj.project_name.clone(),
            setups: setups_json,
        })?;
    }
    Ok(CliExitCode::SUCCESS)
}

#[derive(Debug, Serialize)]
pub(crate) struct AddedFixtureJson {
    setup_index: usize,
    setup_id: String,
    pub(crate) fixture_id: String,
    pub(crate) fixture_name: String,
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    model_id: Option<String>,
    triangle_count: usize,
    aabb_min_wcs: [f64; 3],
    aabb_max_wcs: [f64; 3],
    invalidated_setup_ids: Vec<String>,
    invalidated_op_ids: Vec<String>,
    output_path: String,
}

#[inline(never)]
pub fn run_workholding_add_vise(
    args: AddViseArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let s_idx = find_setup_index(&proj, args.setup.as_deref())?;
    let preset = parse_vise_preset(&args.preset)?;
    let jaw_mode = parse_inception_jaw_mode(&args.jaw_mode)?;
    let clamp_axis = parse_vise_axis(&args.axis)?;
    let fixed_jaw_side = parse_fixed_side(&args.fixed_side)?;

    let existing_vises = proj.setups[s_idx]
        .fixtures
        .iter()
        .filter(|f| matches!(f.kind, FixtureKind::ViseJaws { .. }))
        .count();
    let default_name = if existing_vises == 0 {
        preset.short_name().to_string()
    } else {
        format!("{} {}", preset.short_name(), existing_vises + 1)
    };
    let name = args.name.unwrap_or(default_name);
    let mut fixture = FixtureBody::default_vise_preset(String::new(), name, preset, jaw_mode);
    fixture.clearance_margin = ParamLength::from_mm(args.clearance);

    if let FixtureKind::ViseJaws {
        clamp_axis: ca,
        jaw_width,
        jaw_thickness,
        jaw_height,
        grip_depth,
        step_shelf_depth,
        step_shelf_height,
        include_parallels,
        parallel_thickness,
        fixed_jaw_side: fjs,
        include_vise_body,
        ..
    } = &mut fixture.kind
    {
        *ca = clamp_axis;
        *fjs = fixed_jaw_side;
        if let Some(w) = args.jaw_width {
            *jaw_width = ParamLength::from_mm(w);
        }
        if let Some(t) = args.jaw_thickness {
            *jaw_thickness = ParamLength::from_mm(t);
        }
        if let Some(h) = args.jaw_height {
            *jaw_height = ParamLength::from_mm(h);
        }
        if let Some(g) = args.grip_depth {
            *grip_depth = ParamLength::from_mm(g);
        }
        if let Some(sd) = args.step_depth {
            *step_shelf_depth = ParamLength::from_mm(sd);
        }
        if let Some(sh) = args.step_height {
            *step_shelf_height = ParamLength::from_mm(sh);
        }
        *include_parallels = args.parallels;
        *parallel_thickness = ParamLength::from_mm(args.parallel_thickness);
        if args.no_body {
            *include_vise_body = false;
        } else if let Some(inc) = args.include_body {
            *include_vise_body = inc;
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
            "Added ViseJaws fixture '{}' ({}) to setup #{s_idx}.",
            added.fixture_id,
            added.fixture_name
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_workholding_add_clamp(
    args: AddClampArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let s_idx = find_setup_index(&proj, args.setup.as_deref())?;
    let z_reference = parse_z_ref(&args.z_ref)?;

    let name = args.name.unwrap_or_else(|| {
        format!(
            "Toe Clamp {}",
            proj.setups[s_idx]
                .fixtures
                .iter()
                .filter(|f| matches!(f.kind, FixtureKind::ToeClamp { .. }))
                .count()
                + 1
        )
    });
    let mut fixture =
        FixtureBody::default_clamp(String::new(), name, DVec2::new(args.x, args.y), args.yaw);
    fixture.clearance_margin = ParamLength::from_mm(args.clearance);
    if let FixtureKind::ToeClamp {
        z_reference: zr,
        z_offset,
        strap_length,
        strap_width,
        strap_height,
        nose_overhang,
        stud_diameter,
        stud_height_above_strap,
        ..
    } = &mut fixture.kind
    {
        *zr = z_reference;
        *z_offset = ParamLength::from_mm(args.z_offset);
        *strap_length = ParamLength::from_mm(args.strap_length);
        *strap_width = ParamLength::from_mm(args.strap_width);
        *strap_height = ParamLength::from_mm(args.strap_height);
        *nose_overhang = ParamLength::from_mm(args.nose_overhang);
        *stud_diameter = ParamLength::from_mm(args.stud_diameter);
        *stud_height_above_strap = ParamLength::from_mm(args.stud_height);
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
            "Added ToeClamp fixture '{}' ({}) to setup #{s_idx}.",
            added.fixture_id,
            added.fixture_name
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_workholding_add_spoilboard(
    args: AddSpoilboardArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let s_idx = find_setup_index(&proj, args.setup.as_deref())?;
    let z_top_ref = parse_z_ref(&args.z_ref)?;

    let name = args.name.unwrap_or_else(|| "MDF Spoilboard".to_string());
    let mut fixture = FixtureBody::default_spoilboard(String::new(), name);
    fixture.clearance_margin = ParamLength::from_mm(args.clearance);
    fixture.allowed_overcut = ParamLength::from_mm(args.allowed_overcut);
    if let FixtureKind::Spoilboard {
        z_top_ref: zr,
        z_offset,
        thickness,
        margin_xy,
    } = &mut fixture.kind
    {
        *zr = z_top_ref;
        *z_offset = ParamLength::from_mm(args.z_offset);
        *thickness = ParamLength::from_mm(args.thickness);
        *margin_xy = ParamLength::from_mm(args.margin_xy);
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
            "Added Spoilboard fixture '{}' ({}) to setup #{s_idx}.",
            added.fixture_id,
            added.fixture_name
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_workholding_add_model(
    args: AddFixtureModelArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let s_idx = find_setup_index(&proj, args.setup.as_deref())?;
    let unit_override = parse_mesh_unit_override(&args.mesh_units)?;
    let ctx = EvalContext::new(proj.display_units);

    let bytes = std::fs::read(&args.model)?;
    let file_name = args
        .model
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("fixture.stl");
    let _loaded_doc = load_model_bytes_cad_doc(file_name, &bytes, unit_override)?;

    let model_id = if let Some(explicit) = args.model_id {
        if explicit.trim().is_empty() {
            return Err("--model-id must not be empty".into());
        }
        if proj.model_by_id(&explicit).is_some() {
            return Err(format!("model ID '{explicit}' already exists in project").into());
        }
        explicit
    } else {
        let mut n = proj.models.len() + 1;
        loop {
            let cand = format!("fixture_model_{n}");
            if proj.model_by_id(&cand).is_none() {
                break cand;
            }
            n += 1;
        }
    };

    let dest_preview = args.output.as_deref().unwrap_or(args.project.as_path());
    let rel_path = portable_model_path(Some(dest_preview), &args.model);
    let mut entry = ModelEntry::new_fixture(model_id.clone(), rel_path, compute_sha256_hex(&bytes));
    entry.unit_override = unit_override;

    let offset_wcs = match &args.offset {
        Some(raw) => parse_param_vec3(raw, &ctx)?,
        None => [
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(0.0),
        ],
    };
    let rotate_deg = match &args.rotate {
        Some(raw) => parse_f64_vec3(raw)?,
        None => [0.0, 0.0, 0.0],
    };

    let id = next_fixture_id(&proj.setups[s_idx], "model_fixture");
    let name = args.name.unwrap_or_else(|| {
        args.model
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Fixture Model")
            .to_string()
    });
    let mut fixture = FixtureBody::default_imported_model(id, name, model_id);
    fixture.clearance_margin = ParamLength::from_mm(args.clearance);
    if let FixtureKind::ImportedModel {
        offset_wcs: off,
        rotate_deg: rot,
        ..
    } = &mut fixture.kind
    {
        *off = offset_wcs;
        *rot = rotate_deg;
    }

    let added = execute_add_fixture_and_save(
        proj,
        &args.project,
        args.output,
        s_idx,
        fixture,
        Some(entry),
        args.json,
    )?;
    if args.json {
        print_json(&added)?;
    } else {
        crate::cli_println!(
            "Added ImportedModel fixture '{}' ({}) to setup #{s_idx}.",
            added.fixture_id,
            added.fixture_name
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_workholding_add_rotary(
    args: AddRotaryArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let s_idx = find_setup_index(&proj, args.setup.as_deref())?;
    let preset = parse_rotary_preset(&args.preset)?;
    let chuck_override = args
        .chuck
        .as_deref()
        .map(parse_rotary_chuck_kind)
        .transpose()?;
    let jaws_override = args
        .jaws
        .as_deref()
        .map(parse_rotary_jaw_orientation)
        .transpose()?;
    let axis_override = args.axis.as_deref().map(parse_rotary_axis).transpose()?;
    let chuck_end_override = args
        .chuck_end
        .as_deref()
        .map(parse_rotary_chuck_end)
        .transpose()?;

    let count = proj.setups[s_idx]
        .fixtures
        .iter()
        .filter(|f| matches!(f.kind, FixtureKind::RotaryModule(_)))
        .count()
        + 1;
    let name = args.name.unwrap_or_else(|| {
        if count == 1 {
            preset.short_name().to_string()
        } else {
            format!("{} {count}", preset.short_name())
        }
    });

    let mut fixture = FixtureBody::default_rotary_chuck(String::new(), name, preset);
    fixture.clearance_margin = ParamLength::from_mm(args.clearance);

    let setup_rot = &proj.setups[s_idx].rotary;
    if let FixtureKind::RotaryModule(rot) = &mut fixture.kind {
        if setup_rot.is_enabled() {
            rot.axis = setup_rot.axis;
            rot.chuck_end_positive = setup_rot.chuck_end_positive;
            rot.center_offset_wcs = setup_rot.center_offset_wcs.clone();
        }
        if let Some(ax) = axis_override {
            rot.axis = ax;
        }
        if let Some(pos) = chuck_end_override {
            rot.chuck_end_positive = pos;
        }
        if let Some(ck) = chuck_override {
            rot.chuck_kind = ck;
        }
        if let Some(jo) = jaws_override {
            rot.jaw_orientation = jo;
        }
        if args.tailstock {
            rot.include_tailstock = true;
        } else if args.no_tailstock {
            rot.include_tailstock = false;
        }
        if args.base_plate {
            rot.include_base_plate = true;
        } else if args.no_base_plate {
            rot.include_base_plate = false;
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
            "Added RotaryModule fixture '{}' ({}) to setup #{s_idx}.",
            added.fixture_id,
            added.fixture_name
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_workholding_remove(
    args: RemoveFixtureArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let s_idx = find_setup_index(&proj, args.setup.as_deref())?;
    let raw = args.id.trim();
    let f_idx = proj.setups[s_idx]
        .fixtures
        .iter()
        .position(|f| f.id.eq_ignore_ascii_case(raw) || f.name.eq_ignore_ascii_case(raw))
        .or_else(|| {
            raw.parse::<usize>()
                .ok()
                .filter(|&i| i < proj.setups[s_idx].fixtures.len())
        })
        .ok_or_else(|| format!("fixture '{raw}' not found in setup #{s_idx}"))?;

    let mut session = ProjectSession::new(proj);
    if let Some(hw_id) = args.hardware_id {
        let CommandOutcome::PlateHardwareRemoved {
            setup_id,
            fixture_id,
            hardware_id,
            cleared_wcs_pin_datum,
            invalidated_setup_ids,
            invalidated_op_ids,
            ..
        } = session.execute(ProjectCommand::RemovePlateHardware {
            setup_idx: s_idx,
            fixture_idx: f_idx,
            hardware_id: hw_id,
        })?
        else {
            return Err("unexpected command outcome for RemovePlateHardware".into());
        };
        let proj = session.into_document();
        let dest = save_project_to_dest(&proj, &args.project, args.output)?;
        if args.json {
            #[derive(Serialize)]
            struct Resp {
                setup_id: String,
                fixture_id: String,
                removed_hardware_id: String,
                cleared_wcs_pin_datum: bool,
                invalidated_setup_ids: Vec<String>,
                invalidated_op_ids: Vec<String>,
                output_path: String,
            }
            print_json(&Resp {
                setup_id,
                fixture_id,
                removed_hardware_id: hardware_id,
                cleared_wcs_pin_datum,
                invalidated_setup_ids,
                invalidated_op_ids,
                output_path: dest.display().to_string(),
            })?;
        } else {
            crate::cli_println!(
                "Removed plate hardware '{}' from fixture '{}' in setup '{}' -> {}",
                hardware_id,
                fixture_id,
                setup_id,
                dest.display()
            );
        }
        return Ok(CliExitCode::SUCCESS);
    }

    let CommandOutcome::FixtureRemoved {
        setup_id,
        removed_fixture_id,
        removed_name,
        remaining_fixtures,
        cleared_wcs_pin_datum,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = session.execute(ProjectCommand::RemoveFixture {
        setup_idx: s_idx,
        fixture_idx: f_idx,
    })?
    else {
        return Err("unexpected command outcome for RemoveFixture".into());
    };
    let proj = session.into_document();
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_id: String,
            removed_id: String,
            removed_name: String,
            remaining_fixtures: usize,
            cleared_wcs_pin_datum: bool,
            invalidated_setup_ids: Vec<String>,
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            setup_id,
            removed_id: removed_fixture_id,
            removed_name,
            remaining_fixtures,
            cleared_wcs_pin_datum,
            invalidated_setup_ids,
            invalidated_op_ids,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Removed fixture '{}' ({}) from setup '{}' -> {}",
            removed_fixture_id,
            removed_name,
            setup_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

pub(crate) fn execute_add_fixture_and_save(
    proj: ProjectDocument,
    source_path: &Path,
    output_path: Option<PathBuf>,
    setup_idx: usize,
    fixture: FixtureBody,
    register_fixture_model: Option<ModelEntry>,
    quiet: bool,
) -> Result<AddedFixtureJson, Box<dyn std::error::Error>> {
    let model_id = register_fixture_model.as_ref().map(|m| m.id.clone());
    let mut session = ProjectSession::new(proj);
    let CommandOutcome::FixtureAdded {
        setup_id,
        fixture_idx,
        fixture_id: fix_id,
        name: fix_name,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = session.execute(ProjectCommand::AddFixture {
        setup_idx,
        fixture: Box::new(fixture),
        register_fixture_model,
        undo_label: Some("CLI Add Workholding Fixture".to_string()),
    })?
    else {
        return Err("unexpected command outcome for AddFixture".into());
    };
    let proj = session.into_document();
    let fix_kind = proj.setups[setup_idx].fixtures[fixture_idx]
        .kind
        .short_badge()
        .to_string();

    let dest = output_path.unwrap_or_else(|| source_path.to_path_buf());
    let resolve_dir = dest.parent().or_else(|| source_path.parent());

    // Verify the added fixture resolves cleanly against the project's CAD/stock geometry
    let cad_doc = load_setup_cad_doc(&proj, setup_idx, source_path.parent())?;
    let fixture_docs = proj.load_fixture_cad_documents(resolve_dir);
    let resolved = proj.setups[setup_idx].resolve_with_sketches(
        &cad_doc,
        &proj.sketches,
        proj.display_units,
    )?;
    let solids = resolve_setup_fixtures(
        &proj.setups[setup_idx],
        &resolved,
        proj.display_units,
        |id| fixture_docs.get(id),
    )?;
    let (triangle_count, aabb_min_wcs, aabb_max_wcs) = if let Some(last) = solids
        .iter()
        .find(|s| s.fixture_id == fix_id)
        .or_else(|| solids.last())
    {
        let b = last.aabb_wcs;
        if !quiet {
            crate::cli_println!(
                "  Resolved {} tris | WCS AABB X:[{:.2}..{:.2}] Y:[{:.2}..{:.2}] Z:[{:.2}..{:.2}] mm",
                last.mesh_wcs.len(),
                b.min.x,
                b.max.x,
                b.min.y,
                b.max.y,
                b.min.z,
                b.max.z
            );
        }
        (
            last.mesh_wcs.len(),
            [b.min.x, b.min.y, b.min.z],
            [b.max.x, b.max.y, b.max.z],
        )
    } else {
        (0, [0.0; 3], [0.0; 3])
    };

    proj.save_to_path(&dest)?;
    if !quiet {
        crate::cli_println!("Saved updated project to {}", dest.display());
    }
    Ok(AddedFixtureJson {
        setup_index: setup_idx,
        setup_id,
        fixture_id: fix_id,
        fixture_name: fix_name,
        kind: fix_kind,
        model_id,
        triangle_count,
        aabb_min_wcs,
        aabb_max_wcs,
        invalidated_setup_ids,
        invalidated_op_ids,
        output_path: dest.display().to_string(),
    })
}

#[derive(Debug, Args)]
pub struct FlipJigArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Target Setup 1 (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Flip axis (`x` = front-to-back around Y center, `y` = left-to-right around X center).
    #[arg(long, default_value = "x")]
    pub axis: String,
    /// Nominal dowel pin diameter (`mm`).
    #[arg(long, default_value_t = 6.0)]
    pub pin_dia: f64,
    /// Pin fit clearance added to hole diameter (`mm`).
    #[arg(long, default_value_t = 0.02)]
    pub pin_clearance: f64,
    /// Number of symmetric registration pins (`2` on flip centerline or `4` mirrored pairs).
    #[arg(long, default_value_t = 2)]
    pub count: usize,
    /// Optional asymmetric poka-yoke shift along the flip axis (`mm`).
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub poka_yoke: f64,
    /// Minimum clearance outside the target part silhouette (`mm`).
    #[arg(long, default_value_t = 6.0)]
    pub edge_margin: f64,
    /// Stock pin hole depth (`0` = through-stock, `> 0` = blind depth in `mm`).
    #[arg(long, default_value_t = 0.0)]
    pub stock_depth: f64,
    /// Mating spoilboard dowel hole depth (`mm`).
    #[arg(long, default_value_t = 10.0)]
    pub spoilboard_depth: f64,
    /// Dowel pin Z protrusion above spoilboard for Op-2 fixture collision guard (`mm`).
    #[arg(long, default_value_t = 6.0)]
    pub pin_protrusion: f64,
    /// Omit the companion Spoilboard Dowel Holes setup.
    #[arg(long)]
    pub no_spoilboard: bool,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SoftJawsArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Optional output `.chip.toml` path when `--add-setup` is set (overwrites `project` if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Source Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Vise clamping axis (`y` = front/rear jaws default, `x` = left/right jaws).
    #[arg(long, default_value = "y")]
    pub axis: String,
    /// Soft jaw width (`mm`).
    #[arg(long, default_value_t = 100.0)]
    pub jaw_width: f64,
    /// Soft jaw plate depth/thickness (`mm`).
    #[arg(long, default_value_t = 25.0)]
    pub jaw_depth: f64,
    /// Total vertical soft jaw blank height (`mm`).
    #[arg(long, default_value_t = 38.0)]
    pub jaw_height: f64,
    /// Closed spacer gap between fixed & movable jaws (`mm`).
    #[arg(long, default_value_t = 6.0)]
    pub jaw_gap: f64,
    /// Vertical pocket grip depth cut into top of soft jaws (`mm`).
    #[arg(long, default_value_t = 4.0)]
    pub grip_depth: f64,
    /// Radial slip-fit clearance around target part silhouette (`mm`).
    #[arg(long, default_value_t = 0.05)]
    pub clearance: f64,
    /// Internal sharp-corner dogbone relief radius (`mm`, `0` disables).
    #[arg(long, default_value_t = 1.5)]
    pub corner_relief: f64,
    /// Mounting bolt counterbore pattern (`none`, `kurt6`, `milo4`, `carvera`, `inception-low-profile`).
    #[arg(long, default_value = "milo4")]
    pub bolt_pattern: String,
    /// Vertical Z-band bottom offset from model bottom when extracting part silhouette (`mm`).
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub z_band_bottom: f64,
    /// Append a ready-to-generate CNC soft-jaw machining Setup + Sketch to the project.
    #[arg(long)]
    pub add_setup: bool,
    /// Export watertight 3D-printable `fixed_jaw.stl` and `movable_jaw.stl` to this directory.
    #[arg(long)]
    pub export_stl_dir: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

fn parse_flip_axis(raw: &str) -> Result<FlipAxis, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "x" | "x-axis" | "x_axis" => Ok(FlipAxis::XAxis),
        "y" | "y-axis" | "y_axis" => Ok(FlipAxis::YAxis),
        other => Err(format!("invalid --axis '{other}'; expected 'x' or 'y'")),
    }
}

fn parse_pin_count(count: usize) -> Result<FlipJigPinCount, String> {
    match count {
        2 => Ok(FlipJigPinCount::TwoOnAxis),
        4 => Ok(FlipJigPinCount::FourSymmetric),
        other => Err(format!("invalid --count '{other}'; expected '2' or '4'")),
    }
}

fn parse_bolt_pattern(raw: &str) -> Result<SoftJawBoltPattern, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "none" | "blank" => Ok(SoftJawBoltPattern::None),
        "kurt6" | "kurt-6" | "kurt" | "6in" => Ok(SoftJawBoltPattern::Kurt6Inch),
        "milo4" | "milo-4" | "milo" | "4in" => Ok(SoftJawBoltPattern::Milo4Inch),
        "carvera" | "carvera-mod" => Ok(SoftJawBoltPattern::CarveraModVise),
        "inception" | "inception-low-profile" | "inception_low_profile" => {
            Ok(SoftJawBoltPattern::InceptionLowProfile)
        }
        other => Err(format!(
            "invalid --bolt-pattern '{other}'; expected 'none', 'kurt6', 'milo4', 'carvera', or 'inception-low-profile'"
        )),
    }
}

#[inline(never)]
pub fn run_workholding_flip_jig(
    args: FlipJigArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let s_idx = find_setup_index(&proj, args.setup.as_deref())?;
    let flip_axis = parse_flip_axis(&args.axis)?;
    let pin_count = parse_pin_count(args.count)?;

    let cad_doc = load_setup_cad_doc(&proj, s_idx, args.project.parent())?;
    let cfg = FlipJigConfig {
        flip_axis,
        pin_diameter_mm: args.pin_dia,
        pin_fit_clearance_mm: args.pin_clearance,
        pin_count,
        poka_yoke_offset_mm: args.poka_yoke,
        stock_pin_depth_mm: args.stock_depth,
        spoilboard_pin_depth_mm: args.spoilboard_depth,
        edge_margin_mm: args.edge_margin,
        expand_stock_if_needed: true,
        include_spoilboard_setup: !args.no_spoilboard,
        pin_protrusion_z_mm: args.pin_protrusion,
        pin_tool_id: None,
        pin_tool_diameter_mm: None,
        setup2_id: None,
        setup2_wcs_slot: WorkOffsetSlot::G55,
        spoilboard_setup_id: None,
        spoilboard_wcs_slot: WorkOffsetSlot::G54,
    };

    let qctx = QueryContext::empty().with_primary_cad(&cad_doc);
    let mut session = ProjectSession::new(proj);
    let CommandOutcome::FlipJigWizardApplied {
        flip_setup_id: s2_id,
        flip_setup_name: s2_name,
        spoilboard_setup_id,
        flip_axis: applied_axis,
        hole_diameter_mm: hole_dia_out,
        pin_centers_setup1_wcs,
        max_symmetry_error_mm: max_sym_err,
        min_part_clearance_mm: min_clear,
        invalidated_setup_ids,
        ..
    } = session.execute_with_context(
        ProjectCommand::ApplyFlipJigWizard {
            setup_idx: s_idx,
            config: Box::new(cfg),
        },
        &qctx,
    )?
    else {
        return Err("unexpected command outcome for ApplyFlipJigWizard".into());
    };
    let proj = session.into_document();

    let summary_axis = applied_axis.label().to_string();
    let dest = args.output.unwrap_or_else(|| args.project.clone());
    proj.save_to_path(&dest)?;

    if args.json {
        #[derive(Serialize)]
        struct FlipJigJson {
            flip_axis: String,
            pin_count: usize,
            hole_diameter_mm: f64,
            pin_protrusion_mm: f64,
            max_symmetry_error_mm: f64,
            min_part_clearance_mm: f64,
            pin_centers_setup1_wcs: Vec<[f64; 2]>,
            setup2_id: String,
            setup2_name: String,
            #[serde(skip_serializing_if = "Option::is_none")]
            spoilboard_setup_id: Option<String>,
            invalidated_setup_ids: Vec<String>,
            output_path: String,
        }
        print_json(&FlipJigJson {
            flip_axis: summary_axis,
            pin_count: pin_centers_setup1_wcs.len(),
            hole_diameter_mm: hole_dia_out,
            pin_protrusion_mm: args.pin_protrusion,
            max_symmetry_error_mm: max_sym_err,
            min_part_clearance_mm: min_clear,
            pin_centers_setup1_wcs,
            setup2_id: s2_id,
            setup2_name: s2_name,
            spoilboard_setup_id,
            invalidated_setup_ids,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "=== Flip-Jig Wizard Applied ({} · {} pins · Ø{:.2} mm holes) ===",
            summary_axis,
            pin_centers_setup1_wcs.len(),
            hole_dia_out
        );
        crate::cli_println!(
            "  Symmetry error: {max_sym_err:.2e} mm | Min part clearance: {min_clear:.2} mm"
        );
        for (i, pt) in pin_centers_setup1_wcs.iter().enumerate() {
            crate::cli_println!(
                "  Pin #{}: X={:.3} mm, Y={:.3} mm (Setup 1 WCS)",
                i + 1,
                pt[0],
                pt[1]
            );
        }
        crate::cli_println!("  Created paired flip setup: '{s2_name}'");
        crate::cli_println!("Saved updated project to {}", dest.display());
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_workholding_soft_jaws(
    args: SoftJawsArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let s_idx = find_setup_index(&proj, args.setup.as_deref())?;
    let clamp_axis = parse_vise_axis(&args.axis)?;
    let mounting_bolt_pattern = parse_bolt_pattern(&args.bolt_pattern)?;

    if !args.add_setup && args.export_stl_dir.is_none() {
        return Err(
            "specify --add-setup (to add a CNC machining setup) and/or --export-stl-dir <dir> (to export 3D-printable STLs)"
                .into(),
        );
    }

    let output_mode = match (args.add_setup, args.export_stl_dir.is_some()) {
        (true, true) => SoftJawOutputMode::Both,
        (true, false) => SoftJawOutputMode::MachiningSetup,
        (false, true) => SoftJawOutputMode::PrintableStl,
        (false, false) => SoftJawOutputMode::Both,
    };

    let cad_doc = load_setup_cad_doc(&proj, s_idx, args.project.parent())?;
    let cfg = SoftJawConfig {
        clamp_axis,
        jaw_width_mm: args.jaw_width,
        jaw_depth_mm: args.jaw_depth,
        jaw_height_mm: args.jaw_height,
        jaw_gap_mm: args.jaw_gap,
        grip_depth_mm: args.grip_depth,
        part_clearance_mm: args.clearance,
        corner_relief_radius_mm: args.corner_relief,
        mounting_bolt_pattern,
        output_mode,
        z_band_bottom_offset_mm: args.z_band_bottom,
        roughing_tool_id: None,
        finishing_tool_id: None,
        setup_id: None,
        wcs_slot: WorkOffsetSlot::G55,
    };

    let qctx = QueryContext::empty().with_primary_cad(&cad_doc);
    let mut session = ProjectSession::new(proj);
    let CommandOutcome::SoftJawWizardApplied {
        jaw_setup_id: added_setup_id,
        jaw_setup_name: added_setup_name,
        jaw_width_mm,
        jaw_depth_mm,
        jaw_height_mm,
        grip_depth_mm,
        part_clearance_mm,
        corner_relief_count,
        fixed_jaw_triangle_count: fixed_tri,
        movable_jaw_triangle_count: movable_tri,
        fixed_jaw_stl,
        movable_jaw_stl,
        invalidated_setup_ids,
        ..
    } = session.execute_with_context(
        ProjectCommand::ApplySoftJawWizard {
            setup_idx: s_idx,
            config: Box::new(cfg),
        },
        &qctx,
    )?
    else {
        return Err("unexpected command outcome for ApplySoftJawWizard".into());
    };
    let proj = session.into_document();

    if !args.json {
        crate::cli_println!(
            "=== Auto Soft-Jaw Wizard ({jaw_width_mm:.1}×{jaw_depth_mm:.1}×{jaw_height_mm:.1} mm · grip={grip_depth_mm:.2} mm · clearance={part_clearance_mm:.2} mm · {corner_relief_count} corner relief(s)) ==="
        );
    }

    let mut fixed_stl_path: Option<String> = None;
    let mut movable_stl_path: Option<String> = None;
    if let Some(dir) = &args.export_stl_dir {
        std::fs::create_dir_all(dir)?;
        if let Some(fixed_bytes) = &fixed_jaw_stl {
            let p = dir.join("fixed_jaw.stl");
            std::fs::write(&p, fixed_bytes)?;
            fixed_stl_path = Some(p.display().to_string());
            if !args.json {
                crate::cli_println!(
                    "  Exported {} ({fixed_tri} triangles, {} bytes)",
                    p.display(),
                    fixed_bytes.len()
                );
            }
        }
        if let Some(movable_bytes) = &movable_jaw_stl {
            let p = dir.join("movable_jaw.stl");
            std::fs::write(&p, movable_bytes)?;
            movable_stl_path = Some(p.display().to_string());
            if !args.json {
                crate::cli_println!(
                    "  Exported {} ({movable_tri} triangles, {} bytes)",
                    p.display(),
                    movable_bytes.len()
                );
            }
        }
    }

    let mut output_path: Option<String> = None;
    if args.add_setup {
        if let Some(ref setup_name) = added_setup_name
            && !args.json
        {
            crate::cli_println!("  Added CNC machining setup: '{setup_name}'");
        }
        let dest = args.output.unwrap_or_else(|| args.project.clone());
        proj.save_to_path(&dest)?;
        output_path = Some(dest.display().to_string());
        if !args.json {
            crate::cli_println!("Saved updated project to {}", dest.display());
        }
    }

    if args.json {
        #[derive(Serialize)]
        struct SoftJawsJson {
            jaw_width_mm: f64,
            jaw_depth_mm: f64,
            jaw_height_mm: f64,
            grip_depth_mm: f64,
            part_clearance_mm: f64,
            corner_relief_count: usize,
            z_band_bottom_mm: f64,
            fixed_jaw_triangles: usize,
            movable_jaw_triangles: usize,
            #[serde(skip_serializing_if = "Option::is_none")]
            fixed_jaw_stl: Option<String>,
            #[serde(skip_serializing_if = "Option::is_none")]
            movable_jaw_stl: Option<String>,
            #[serde(skip_serializing_if = "Option::is_none")]
            added_setup_id: Option<String>,
            #[serde(skip_serializing_if = "Option::is_none")]
            added_setup_name: Option<String>,
            invalidated_setup_ids: Vec<String>,
            #[serde(skip_serializing_if = "Option::is_none")]
            output_path: Option<String>,
        }
        print_json(&SoftJawsJson {
            jaw_width_mm,
            jaw_depth_mm,
            jaw_height_mm,
            grip_depth_mm,
            part_clearance_mm,
            corner_relief_count,
            z_band_bottom_mm: args.z_band_bottom,
            fixed_jaw_triangles: fixed_tri,
            movable_jaw_triangles: movable_tri,
            fixed_jaw_stl: fixed_stl_path,
            movable_jaw_stl: movable_stl_path,
            added_setup_id,
            added_setup_name,
            invalidated_setup_ids,
            output_path,
        })?;
    }

    Ok(CliExitCode::SUCCESS)
}
