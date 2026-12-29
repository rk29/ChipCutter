//! CLI subcommands for parametric V-Blocks (`workholding add-vblock`), matched machinist
//! parallels (`workholding add-parallels`), and 1-2-3 setup blocks (`workholding add-block-123`).

use std::path::PathBuf;

use chip_cam::{
    Block123Layout, Block123Orientation, Block123Standard, FixtureBody, FixtureKind,
    InceptionJawMode, ParallelsPreset, ParallelsSpec, SetupBlock123Spec, VBlockAxis,
    VBlockSeatMode, VBlockSpec, VBlockStockProfile, VisePreset,
};
use chip_math::ParamLength;
use chip_project::ProjectDocument;
use clap::Args;

use crate::io::CliExitCode;

use super::{
    author_util::{find_setup_index, print_json},
    workholding::{execute_add_fixture_and_save, parse_vise_axis, parse_z_ref},
};

fn default_vblock_dims() -> (f64, f64, f64, f64, f64, u32, f64, f64) {
    let body = FixtureBody::default_vblock("", "");
    match body.kind {
        FixtureKind::VBlock(spec) => (
            spec.v_angle_deg,
            spec.block_width.value_mm,
            spec.block_length.value_mm,
            spec.block_height.value_mm,
            spec.groove_depth.value_mm,
            spec.pair_count,
            spec.pair_spacing.value_mm,
            body.clearance_margin.value_mm,
        ),
        _ => (90.0, 50.0, 60.0, 40.0, 18.0, 1, 0.0, 1.0),
    }
}

fn default_parallels_clearance_mm() -> f64 {
    FixtureBody::default_parallels("", "")
        .clearance_margin
        .value_mm
}

fn default_block_123_dims() -> (f64, f64) {
    let body = FixtureBody::default_block_123("", "");
    match body.kind {
        FixtureKind::SetupBlock123(spec) => {
            (spec.pair_spacing.value_mm, body.clearance_margin.value_mm)
        }
        _ => (80.0, 1.0),
    }
}

#[derive(Debug, Args)]
pub struct AddVblockArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional display name for the V-block fixture.
    #[arg(long)]
    pub name: Option<String>,
    /// V-groove axis (`x` = groove along WCS X default, `y` = groove along WCS Y).
    #[arg(long, default_value = "x")]
    pub axis: String,
    /// Included V-groove angle (`deg`, validated in `[30, 150]`).
    #[arg(long, default_value_t = default_vblock_dims().0)]
    pub v_angle: f64,
    /// Overall V-block width transverse to the groove (`mm`).
    #[arg(long, default_value_t = default_vblock_dims().1)]
    pub width: f64,
    /// Individual V-block length along the groove (`mm`).
    #[arg(long, default_value_t = default_vblock_dims().2)]
    pub length: f64,
    /// Overall V-block height from base to top flat shoulders (`mm`).
    #[arg(long, default_value_t = default_vblock_dims().3)]
    pub height: f64,
    /// Vertical V-groove depth downward from top shoulders (`mm`).
    #[arg(long, default_value_t = default_vblock_dims().4)]
    pub groove_depth: f64,
    /// Number of matched V-blocks along `--axis` (`1` single block or `2` matched pair).
    #[arg(long, default_value_t = default_vblock_dims().5)]
    pub pair_count: u32,
    /// Center-to-center spacing along `--axis` when `--pair-count 2` (`0` = auto-span stock ends).
    #[arg(long, default_value_t = default_vblock_dims().6)]
    pub pair_spacing: f64,
    /// Seated stock cross-section profile (`round`, `square-diamond`).
    #[arg(long, default_value = "round")]
    pub stock_profile: String,
    /// Vertical seating mode (`auto` = seat tangent in V-cradle, `explicit-z` = place shoulders at Z datum).
    #[arg(long, default_value = "auto")]
    pub seat_mode: String,
    /// Include an overhead yoke/bridge strap clamp with vertical clamping screw (`true`/`false`).
    #[arg(long, num_args = 0..=1, default_missing_value = "true", conflicts_with = "no_bridge_clamp")]
    pub bridge_clamp: Option<bool>,
    /// Explicitly omit the overhead bridge clamp.
    #[arg(long, conflicts_with = "bridge_clamp")]
    pub no_bridge_clamp: bool,
    /// Center X offset relative to stock center (`mm`).
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub offset_x: f64,
    /// Center Y offset relative to stock center (`mm`).
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub offset_y: f64,
    /// Z datum reference when `--seat-mode explicit-z` (`stock_bottom`, `stock_top`, `wcs_origin`).
    #[arg(long, default_value = "stock_bottom")]
    pub z_ref: String,
    /// Signed vertical Z offset (`mm`).
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub z_offset: f64,
    /// Safety clearance margin halo (`mm`).
    #[arg(long, default_value_t = default_vblock_dims().7)]
    pub clearance: f64,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct AddParallelsArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional display name for the parallels pair fixture.
    #[arg(long)]
    pub name: Option<String>,
    /// Machinist parallels preset (`thin-eighth`, `thin-3mm`, `heavy-quarter`, `heavy-6mm`, `custom`).
    #[arg(long, default_value = "thin-3mm")]
    pub preset: String,
    /// Clamping axis across which the twin bars are spaced (`y` = bars run along X default, `x` = bars run along Y).
    #[arg(long, default_value = "y")]
    pub axis: String,
    /// Optional parallel bar thickness override across `--axis` (`mm`; defaults to preset).
    #[arg(long)]
    pub width: Option<f64>,
    /// Optional parallel bar vertical elevation height override (`mm`; defaults to preset).
    #[arg(long)]
    pub height: Option<f64>,
    /// Optional parallel bar length override (`mm`; defaults to preset).
    #[arg(long)]
    pub length: Option<f64>,
    /// Auto-align outer bar faces flush with the stock clamping edges (`true`/`false`; defaults `true` unless `--spacing` is set).
    #[arg(long, num_args = 0..=1, default_missing_value = "true")]
    pub auto_space: Option<bool>,
    /// Explicit outer-to-outer span across `--axis` (`mm`; disables auto-spacing when set).
    #[arg(long)]
    pub spacing: Option<f64>,
    /// Top supporting face Z datum reference (`stock_bottom` default, `stock_top`, `wcs_origin`).
    #[arg(long, default_value = "stock_bottom")]
    pub z_ref: String,
    /// Signed vertical Z offset from `--z-ref` (`mm`).
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub z_offset: f64,
    /// Safety clearance margin halo (`mm`).
    #[arg(long, default_value_t = default_parallels_clearance_mm())]
    pub clearance: f64,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct AddBlock123Args {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional display name for the 1-2-3 setup block fixture.
    #[arg(long)]
    pub name: Option<String>,
    /// Dimensional standard (`imperial` = 25.4x50.8x76.2 mm, `metric` = 25x50x75 mm).
    #[arg(long, default_value = "imperial")]
    pub standard: String,
    /// Face-up orientation (`1-up` = 1"/25 mm tall, `2-up` = 2"/50 mm tall, `3-up` = 3"/75 mm tall).
    #[arg(long, default_value = "1-up")]
    pub orientation: String,
    /// Shop-floor arrangement (`single` default, `riser-pair`, `end-stop`).
    #[arg(long, default_value = "single")]
    pub layout: String,
    /// Anchor X coordinate or stock-relative X offset (`mm`).
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub x: f64,
    /// Anchor Y coordinate or stock-relative Y offset (`mm`).
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub y: f64,
    /// Center-to-center spacing between twin riser blocks when `--layout riser-pair` (`mm`).
    #[arg(long, default_value_t = default_block_123_dims().0)]
    pub pair_spacing: f64,
    /// Yaw rotation in Setup XY plane (`deg`).
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub yaw: f64,
    /// Z datum reference (`stock_bottom` default, `stock_top`, `wcs_origin`).
    #[arg(long, default_value = "stock_bottom")]
    pub z_ref: String,
    /// Signed vertical Z offset from `--z-ref` (`mm`).
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub z_offset: f64,
    /// Safety clearance margin halo (`mm`).
    #[arg(long, default_value_t = default_block_123_dims().1)]
    pub clearance: f64,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

pub(crate) fn parse_vise_preset(raw: &str) -> Result<VisePreset, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "generic" | "standard" | "custom" | "kurt" | "4in" => Ok(VisePreset::Generic),
        "inception_low_profile" | "inception" | "low_profile" => {
            Ok(VisePreset::InceptionLowProfile)
        }
        other => Err(format!(
            "invalid --preset '{other}'; expected 'generic' or 'inception-low-profile'"
        )),
    }
}

pub(crate) fn parse_inception_jaw_mode(raw: &str) -> Result<InceptionJawMode, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "serrated" | "flush" | "standard" => Ok(InceptionJawMode::Serrated),
        "step_smooth_3mm" | "step_3mm" | "reversible_step_3mm" | "step" => {
            Ok(InceptionJawMode::StepSmooth3mm)
        }
        other => Err(format!(
            "invalid --jaw-mode '{other}'; expected 'serrated' or 'step-smooth-3mm'"
        )),
    }
}

fn parse_vblock_axis(raw: &str) -> Result<VBlockAxis, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "x" | "x_axis" => Ok(VBlockAxis::X),
        "y" | "y_axis" => Ok(VBlockAxis::Y),
        other => Err(format!("invalid --axis '{other}'; expected 'x' or 'y'")),
    }
}

fn parse_vblock_stock_profile(raw: &str) -> Result<VBlockStockProfile, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "round" | "round_bar" | "cylinder" => Ok(VBlockStockProfile::RoundBar),
        "square_diamond" | "square_on_diamond" | "square" | "diamond" => {
            Ok(VBlockStockProfile::SquareOnDiamond)
        }
        other => Err(format!(
            "invalid --stock-profile '{other}'; expected 'round' or 'square-diamond'"
        )),
    }
}

fn parse_vblock_seat_mode(raw: &str) -> Result<VBlockSeatMode, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "auto" | "auto_seat" | "auto_seat_stock" => Ok(VBlockSeatMode::AutoSeatStock),
        "explicit_z" | "explicit" => Ok(VBlockSeatMode::ExplicitZ),
        other => Err(format!(
            "invalid --seat-mode '{other}'; expected 'auto' or 'explicit-z'"
        )),
    }
}

fn parse_parallels_preset(raw: &str) -> Result<ParallelsPreset, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "thin_eighth" | "thin_eighth_inch" | "eighth" | "1/8" => {
            Ok(ParallelsPreset::ThinEighthInch)
        }
        "thin_3mm" | "3mm" => Ok(ParallelsPreset::Thin3mm),
        "heavy_quarter" | "heavy_quarter_inch" | "quarter" | "1/4" => {
            Ok(ParallelsPreset::HeavyQuarterInch)
        }
        "heavy_6mm" | "metric_6mm" | "6mm" => Ok(ParallelsPreset::Heavy6mm),
        "custom" => Ok(ParallelsPreset::Custom),
        other => Err(format!(
            "invalid --preset '{other}'; expected 'thin-eighth', 'thin-3mm', 'heavy-quarter', 'heavy-6mm', or 'custom'"
        )),
    }
}

fn parse_block123_standard(raw: &str) -> Result<Block123Standard, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "imperial" | "imperial_123" | "1_2_3" | "123" | "inch" => Ok(Block123Standard::Imperial123),
        "metric" | "metric_255075" | "25_50_75" | "255075" | "mm" => {
            Ok(Block123Standard::Metric255075)
        }
        other => Err(format!(
            "invalid --standard '{other}'; expected 'imperial' or 'metric'"
        )),
    }
}

fn parse_block123_orientation(raw: &str) -> Result<Block123Orientation, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "1_up" | "flat" | "flat_1_up" | "1" => Ok(Block123Orientation::Flat1Up),
        "2_up" | "on_edge" | "on_edge_2_up" | "edge2_up" | "2" => {
            Ok(Block123Orientation::OnEdge2Up)
        }
        "3_up" | "standing" | "standing_3_up" | "upright3_up" | "3" => {
            Ok(Block123Orientation::Standing3Up)
        }
        other => Err(format!(
            "invalid --orientation '{other}'; expected '1-up', '2-up', or '3-up'"
        )),
    }
}

fn parse_block123_layout(raw: &str) -> Result<Block123Layout, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "riser_pair" | "pair" => Ok(Block123Layout::RiserPair),
        "single" | "riser" => Ok(Block123Layout::Single),
        "end_stop" | "stop" => Ok(Block123Layout::EndStop),
        other => Err(format!(
            "invalid --layout '{other}'; expected 'riser-pair', 'single', or 'end-stop'"
        )),
    }
}

#[inline(never)]
pub fn run_workholding_add_vblock(
    args: AddVblockArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let s_idx = find_setup_index(&proj, args.setup.as_deref())?;
    let axis = parse_vblock_axis(&args.axis)?;
    let stock_profile = parse_vblock_stock_profile(&args.stock_profile)?;
    let seat_mode = parse_vblock_seat_mode(&args.seat_mode)?;
    let z_ref = parse_z_ref(&args.z_ref)?;
    if args.pair_count == 0 || args.pair_count > 2 {
        return Err(format!(
            "invalid --pair-count '{}'; expected '1' or '2'",
            args.pair_count
        )
        .into());
    }

    let include_bridge_clamp = if args.no_bridge_clamp {
        false
    } else {
        args.bridge_clamp.unwrap_or(false)
    };

    let spec = VBlockSpec {
        axis,
        v_angle_deg: args.v_angle,
        block_width: ParamLength::from_mm(args.width),
        block_length: ParamLength::from_mm(args.length),
        block_height: ParamLength::from_mm(args.height),
        groove_depth: ParamLength::from_mm(args.groove_depth),
        pair_count: args.pair_count,
        pair_spacing: ParamLength::from_mm(args.pair_spacing),
        stock_profile,
        seat_mode,
        center_offset_xy: [
            ParamLength::from_mm(args.offset_x),
            ParamLength::from_mm(args.offset_y),
        ],
        z_ref,
        z_offset: ParamLength::from_mm(args.z_offset),
        include_bridge_clamp,
        ..VBlockSpec::default()
    };

    let existing_vblocks = proj.setups[s_idx]
        .fixtures
        .iter()
        .filter(|f| matches!(f.kind, FixtureKind::VBlock(_)))
        .count();
    let default_name = if existing_vblocks == 0 {
        "Precision V-Block".to_string()
    } else {
        format!("Precision V-Block {}", existing_vblocks + 1)
    };
    let mut fixture = FixtureBody::default_vblock(String::new(), args.name.unwrap_or(default_name));
    fixture.kind = FixtureKind::VBlock(Box::new(spec));
    fixture.clearance_margin = ParamLength::from_mm(args.clearance);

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
            "Added VBlock fixture '{}' ({}) to setup #{s_idx}.",
            added.fixture_id,
            added.fixture_name
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_workholding_add_parallels(
    args: AddParallelsArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let s_idx = find_setup_index(&proj, args.setup.as_deref())?;
    let preset = parse_parallels_preset(&args.preset)?;
    let clamp_axis = parse_vise_axis(&args.axis)?;
    let z_top_ref = parse_z_ref(&args.z_ref)?;

    let mut spec = ParallelsSpec::from_preset(preset);
    spec.clamp_axis = clamp_axis;
    if let Some(w) = args.width {
        spec.parallel_width = ParamLength::from_mm(w);
    }
    if let Some(h) = args.height {
        spec.parallel_height = ParamLength::from_mm(h);
    }
    if let Some(l) = args.length {
        spec.parallel_length = ParamLength::from_mm(l);
    }
    if let Some(spacing) = args.spacing {
        spec.auto_space_to_stock = args.auto_space.unwrap_or(false);
        spec.explicit_spacing = ParamLength::from_mm(spacing);
    } else if let Some(auto) = args.auto_space {
        spec.auto_space_to_stock = auto;
    }
    spec.z_top_ref = z_top_ref;
    spec.z_offset = ParamLength::from_mm(args.z_offset);

    let existing_parallels = proj.setups[s_idx]
        .fixtures
        .iter()
        .filter(|f| matches!(f.kind, FixtureKind::ParallelsPair(_)))
        .count();
    let default_name = if existing_parallels == 0 {
        spec.preset.short_name().to_string()
    } else {
        format!("{} {}", spec.preset.short_name(), existing_parallels + 1)
    };
    let mut fixture = FixtureBody::default_parallels_pair(
        String::new(),
        args.name.unwrap_or(default_name),
        spec.preset,
    );
    fixture.kind = FixtureKind::ParallelsPair(Box::new(spec));
    fixture.clearance_margin = ParamLength::from_mm(args.clearance);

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
            "Added ParallelsPair fixture '{}' ({}) to setup #{s_idx}.",
            added.fixture_id,
            added.fixture_name
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_workholding_add_block_123(
    args: AddBlock123Args,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let s_idx = find_setup_index(&proj, args.setup.as_deref())?;
    let standard = parse_block123_standard(&args.standard)?;
    let orientation = parse_block123_orientation(&args.orientation)?;
    let layout = parse_block123_layout(&args.layout)?;
    let z_ref = parse_z_ref(&args.z_ref)?;

    let spec = SetupBlock123Spec {
        standard,
        orientation,
        layout,
        anchor_xy: [ParamLength::from_mm(args.x), ParamLength::from_mm(args.y)],
        z_ref,
        z_offset: ParamLength::from_mm(args.z_offset),
        yaw_deg: args.yaw,
        pair_spacing: ParamLength::from_mm(args.pair_spacing),
    };

    let existing_blocks = proj.setups[s_idx]
        .fixtures
        .iter()
        .filter(|f| matches!(f.kind, FixtureKind::SetupBlock123(_)))
        .count();
    let base_name = if spec.layout == Block123Layout::RiserPair {
        "1-2-3 Setup Blocks"
    } else {
        "1-2-3 Setup Block"
    };
    let default_name = if existing_blocks == 0 {
        base_name.to_string()
    } else {
        format!("{base_name} {}", existing_blocks + 1)
    };
    let mut fixture =
        FixtureBody::default_block_123(String::new(), args.name.unwrap_or(default_name));
    fixture.kind = FixtureKind::SetupBlock123(Box::new(spec));
    fixture.clearance_margin = ParamLength::from_mm(args.clearance);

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
            "Added SetupBlock123 fixture '{}' ({}) to setup #{s_idx}.",
            added.fixture_id,
            added.fixture_name
        );
    }
    Ok(CliExitCode::SUCCESS)
}
