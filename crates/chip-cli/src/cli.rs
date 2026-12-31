//! Clap CLI argument definitions and command dispatcher shared by the `chipcutter` binary
//! and in-process CLI drivers (`run_from_args`).

use std::{ffi::OsString, path::PathBuf, process::ExitCode};

use clap::{Args, Parser, Subcommand};

pub use crate::commands::{
    advisor::AdvisorCommands, generate::GenerateArgs, keepout::KeepoutCommands,
    machines::MachineCommands, measure::MeasureArgs, op::OpCommands, posts::PostCommands,
    project::ProjectCommands, reach::ReachArgs, setup::SetupCommands, sketch::SketchCommands,
    tools::ToolCommands,
};
use crate::{
    commands::{
        advisor::{run_advisor_check, run_advisor_fix},
        bundle_reload_tools::{run_bundle_pack, run_bundle_unpack, run_reload_step},
        generate::run_generate,
        generate_sample::{GenerateSampleArgs, run_generate_sample_step},
        import_2d::{Import2dArgs, run_import_2d},
        import_mesh::{ImportMeshArgs, run_import_mesh},
        inspect::{InspectArgs, run_inspect},
        keepout::dispatch_keepout,
        machines::{
            run_machines_clone, run_machines_delete, run_machines_edit, run_machines_export,
            run_machines_import, run_machines_inspect, run_machines_list,
        },
        mcp::{McpArgs, run_mcp},
        measure::run_measure,
        op::dispatch_op,
        posts::{
            run_list_posts_alias, run_posts_clone, run_posts_delete, run_posts_edit,
            run_posts_export, run_posts_import, run_posts_inspect, run_posts_list,
        },
        project::dispatch_project,
        reach::run_reach,
        setup::dispatch_setup,
        sketch::dispatch_sketch,
        tools::dispatch_tools,
        transform_model::{TransformModelArgs, run_transform_model},
        validate_sim_build::{
            BuildArgs, SimulateArgs, ValidateOptions, run_build, run_simulate, run_validate,
        },
        verify_gcode::{VerifyGcodeArgs, run_verify_gcode},
        workholding::{
            AddClampArgs, AddFixtureModelArgs, AddRotaryArgs, AddSpoilboardArgs, AddViseArgs,
            FlipJigArgs, RemoveFixtureArgs, SoftJawsArgs, run_workholding_add_clamp,
            run_workholding_add_model, run_workholding_add_rotary, run_workholding_add_spoilboard,
            run_workholding_add_vise, run_workholding_flip_jig, run_workholding_list,
            run_workholding_remove, run_workholding_soft_jaws,
        },
        workholding_fixtures::{
            AddBlock123Args, AddParallelsArgs, AddVblockArgs, run_workholding_add_block_123,
            run_workholding_add_parallels, run_workholding_add_vblock,
        },
        workholding_manage::{
            DuplicateFixtureArgs, EditFixtureArgs, ReorderFixtureArgs, SetAutoAvoidArgs,
            run_workholding_duplicate, run_workholding_edit, run_workholding_reorder,
            run_workholding_set_auto_avoid,
        },
        workholding_plate::{
            AddPinArgs, AddPlateArgs, AddPlateClampArgs, EditPinArgs, EditPlateClampArgs,
            PlateFlipWizardArgs, run_workholding_add_pin, run_workholding_add_plate,
            run_workholding_add_plate_clamp, run_workholding_edit_pin,
            run_workholding_edit_plate_clamp, run_workholding_plate_flip_wizard,
        },
    },
    io::{CaptureGuard, CliExitCode, CliRunOutput},
};

#[derive(Debug, Parser)]
#[command(
    name = "chipcutter",
    version,
    about = "ChipCutter headless CAM CLI (project/setup/sketch/op/keepout authoring, STEP inspection, measurement, reach, advisor, generation, validation, simulation, G-code build, & profile libraries)"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Args)]
pub struct ValidateArgs {
    /// Path to `.chip.toml` project file (or `.chipz` bundle).
    pub project: PathBuf,
    /// Also generate all enabled 2.5D toolpaths in parallel and verify non-empty CL-data output.
    #[arg(long)]
    pub generate: bool,
    /// Optional target machine definition preset ID override for validation (mutually exclusive with `--machine-file`).
    #[arg(long, conflicts_with = "machine_file")]
    pub machine: Option<String>,
    /// Optional explicit external `.machine.toml` file path override for validation (mutually exclusive with `--machine`).
    #[arg(long = "machine-file", conflicts_with = "machine")]
    pub machine_file: Option<PathBuf>,
    /// Run physics-backed spindle power, MRR, tool deflection, and machinability advisories.
    #[arg(long)]
    pub physics: bool,
    /// Exit non-zero if any Critical machinability finding is detected (implies `--physics`).
    #[arg(long)]
    pub strict_physics: bool,
    /// Emit structured JSON validation (and optional physics) report to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ReloadStepArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Optional target model ID to reload (defaults to the project's primary part model when omitted).
    #[arg(long)]
    pub model: Option<String>,
    /// Path to revised `.step` / `.stp` model (defaults to re-reading the target model's existing path if omitted).
    #[arg(long)]
    pub step: Option<PathBuf>,
    /// Optional output `.chip.toml` path (updates `project` in-place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Exit 0 even if one or more deleted/ambiguous features require manual re-pick.
    #[arg(long)]
    pub allow_needs_repick: bool,
    /// Emit structured JSON reload & re-binding report to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct WorkholdingListArgs {
    /// Path to `.chip.toml` project file or `.chipz` bundle.
    pub project: PathBuf,
    /// Optional Setup filter (0-based index, Setup ID, or Setup name).
    #[arg(long)]
    pub setup: Option<String>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct BundlePackArgs {
    /// Input `.chip.toml` project file.
    pub project: PathBuf,
    /// Destination `.chipz` bundle file.
    #[arg(short, long)]
    pub output: PathBuf,
    /// Explicitly allow packing asset files located outside the project directory or with non-standard extensions.
    #[arg(long)]
    pub allow_external_assets: bool,
}

#[derive(Debug, Args)]
pub struct BundleUnpackArgs {
    /// Input `.chipz` bundle file.
    pub archive: PathBuf,
    /// Destination directory to extract `project.chip.toml`, `models/`, and `posts/`.
    #[arg(short, long)]
    pub output_dir: PathBuf,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Project lifecycle, metadata, machine swap, and model authoring (`new`, `info`, `set-properties`, `swap-machine`, `add-model`, `list-models`, `edit-model`, `remove-model`, `save`).
    Project {
        #[command(subcommand)]
        action: Box<ProjectCommands>,
    },
    /// Clamping Setup authoring (`list`, `inspect`, `list-parts`, `add`, `duplicate`, `remove`, `reorder`, `set-stock`, `set-wcs`, `set-model-pose`, `set-part-pose`, `set-rotary`, `set-post`, `set-target-bodies`).
    Setup {
        #[command(subcommand)]
        action: Box<SetupCommands>,
    },
    /// 2D Sketch Layer authoring & feature extraction (`list`, `inspect`, `create`, `edit`, `duplicate`, `remove`, `reorder`, `add-rect`, `add-circle`, `add-slot`, `add-polygon`, `add-polyline`, `add-bolt-circle`, `add-text`, `move-entity`, `set-construction`, `remove-entity`, `duplicate-entity`, `rebuild`, `extract-features`, `transform`, `import-2d`).
    Sketch {
        #[command(subcommand)]
        action: Box<SketchCommands>,
    },
    /// CAM operation authoring & toolpath inspection (`list`, `inspect`, `inspect-toolpath`, `add`, `edit`, `select`, `set-tabs`, `materialize-preset`, `suppress`, `unsuppress`, `duplicate`, `remove`, `reorder`).
    Op {
        #[command(subcommand)]
        action: Box<OpCommands>,
    },
    /// Shared Avoid / Keep-Out region authoring (`list`, `add`, `edit`, `remove`, `link`, `unlink`, `apply-to-setup`, `promote`, `detach`, `reorder`).
    Keepout {
        #[command(subcommand)]
        action: Box<KeepoutCommands>,
    },
    /// Inspect a 3D STEP (`.step`/`.stp`), Triangle Mesh (`.stl`/`.obj`/`.3mf`), or 2D Vector (`.dxf`/`.svg`) file (`--topology`, `--expand`).
    Inspect(Box<InspectArgs>),
    /// Exact `f64` B-Rep/WCS measurement, Setup layout clearances (`--setup-clearances`), and simulated stock caliper (`--simulated-stock`).
    Measure(Box<MeasureArgs>),
    /// Analyze minimum internal corner radii, blocked slots/holes, and flute/stickout reach against a cutter.
    Reach(Box<ReachArgs>),
    /// Cutting-physics machinability advisor (`check`, `fix`).
    Advisor {
        #[command(subcommand)]
        action: Box<AdvisorCommands>,
    },
    /// Import a 3D triangle mesh (`.stl`, `.obj`, or `.3mf`) into a new `schema_version = 3` `.chip.toml` project.
    #[command(name = "import-mesh")]
    ImportMesh(Box<ImportMeshArgs>),
    /// Non-destructively rotate, scale, or translate the primary 3D model (STEP or STL/OBJ/3MF) in a `.chip.toml` project.
    #[command(name = "transform-model")]
    TransformModel(Box<TransformModelArgs>),
    /// Import a 2D `.dxf` or `.svg` vector file into a new Pure-2D `.chip.toml` job (or append to `--project`).
    #[command(name = "import-2d")]
    Import2d(Box<Import2dArgs>),
    /// Write ChipCutter's programmatic machined sample STEP file (and optional `.chip.toml` job) to disk.
    GenerateSampleStep(Box<GenerateSampleArgs>),
    /// Generate toolpaths in parallel and optionally emit structured CL-data JSON (`--emit-cl`).
    Generate(Box<GenerateArgs>),
    /// Validate a `.chip.toml` project's STEP hashes, tools, Setups, WCS, selections, Z heights, and machine limits.
    Validate(Box<ValidateArgs>),
    /// Run headless CAM stock removal (Heightmap or Tri-Dexel) & 5-rule crash/gouge + error-volume verification.
    Simulate(Box<SimulateArgs>),
    /// Parse and verify standalone external G-code (`.nc`/`.ngc`/`.tap`/`.gcode`/`.cnc`) via Tri-Dexel volumetric stock simulation and 6-rule crash/gouge detection.
    #[command(name = "verify-gcode")]
    VerifyGcode(Box<VerifyGcodeArgs>),
    /// Generate toolpaths in parallel, verify zero critical crashes/gouges, and post-process G-code (`07-post-processor.md`).
    Build(Box<BuildArgs>),
    /// Reload an updated STEP model into a `.chip.toml` project and re-bind selections via `GeometricSignature`.
    ReloadStep(Box<ReloadStepArgs>),
    /// Portable `.chipz` archive utilities (`pack` / `unpack`, `09-persistence-cli.md` §2).
    Bundle {
        #[command(subcommand)]
        action: Box<BundleCommands>,
    },
    /// Tool library CRUD, cutting presets, calculator & Fusion 360 import (`list`, `inspect`, `add`, `edit`, `duplicate`, `remove`, `prune-unused`, `sync-from-machine`, `preset`, `import-fusion`, `calc`, `match-preset`, `materials`).
    Tools {
        #[command(subcommand)]
        action: Box<ToolCommands>,
    },
    /// Machine definition utilities (`list`, `inspect`, `clone`, `edit`, `delete`, `export`, `import`).
    Machines {
        #[command(subcommand)]
        action: Box<MachineCommands>,
    },
    /// Post-processor profile utilities (`list`, `inspect`, `clone`, `edit`, `delete`, `export`, `import`).
    Posts {
        #[command(subcommand)]
        action: Box<PostCommands>,
    },
    /// 3D workholding fixture & wizard utilities (`list`, `add-vise`, `add-vblock`, `add-parallels`, `add-block-123`, `add-clamp`, `add-spoilboard`, `add-plate`, `add-pin`, `edit-pin`, `add-plate-clamp`, `edit-plate-clamp`, `add-rotary`, `add-model`, `edit`, `duplicate`, `reorder`, `set-auto-avoid`, `remove`, `flip-jig`, `plate-flip-wizard`, `soft-jaws`).
    Workholding {
        #[command(subcommand)]
        action: Box<WorkholdingCommands>,
    },
    /// List all built-in and discovered custom post-processor profiles (backward-compatible alias for `posts list`).
    ListPosts,
    /// Start ChipCutter's standalone headless Model Context Protocol (MCP) server over `stdio` or Streamable HTTP.
    Mcp(Box<McpArgs>),
}

#[derive(Debug, Subcommand)]
pub enum WorkholdingCommands {
    /// List all configured Setup fixtures, resolved WCS bounding boxes, margins, and triangle counts.
    List(Box<WorkholdingListArgs>),
    /// Add a parametric two-jaw machinist vise (generic or Inception Low Profile preset, with optional step shelves, body & parallels) to a Setup.
    #[command(name = "add-vise")]
    AddVise(Box<AddViseArgs>),
    /// Add a parametric precision V-block cradle (with analytic round/square-diamond seating & optional overhead bridge clamp) to a Setup.
    #[command(name = "add-vblock")]
    AddVblock(Box<AddVblockArgs>),
    /// Add a matched pair of machinist parallels elevating stock with an open central through-cut channel to a Setup.
    #[command(name = "add-parallels")]
    AddParallels(Box<AddParallelsArgs>),
    /// Add precision imperial (`1x2x3 in`) or metric (`25x50x75 mm`) 1-2-3 setup blocks in any face-up orientation to a Setup.
    #[command(name = "add-block-123")]
    AddBlock123(Box<AddBlock123Args>),
    /// Add a parametric toe / strap clamp (with heel riser and T-slot stud tower) to a Setup.
    #[command(name = "add-clamp")]
    AddClamp(Box<AddClampArgs>),
    /// Add a sacrificial MDF / tooling-plate spoilboard beneath a Setup's stock.
    #[command(name = "add-spoilboard")]
    AddSpoilboard(Box<AddSpoilboardArgs>),
    /// Add a parametric modular fixture plate (SMW metric/imperial/micro or custom grid) to a Setup.
    #[command(name = "add-plate")]
    AddPlate(Box<AddPlateArgs>),
    /// Add a grid-snapped locating dowel pin to an existing modular fixture plate.
    #[command(name = "add-pin")]
    AddPin(Box<AddPinArgs>),
    /// Edit an existing locating dowel pin on a modular fixture plate.
    #[command(name = "edit-pin")]
    EditPin(Box<EditPinArgs>),
    /// Add a grid-snapped low-profile bolt-down clamp to an existing modular fixture plate.
    #[command(name = "add-plate-clamp")]
    AddPlateClamp(Box<AddPlateClampArgs>),
    /// Edit an existing bolt-down clamp on a modular fixture plate.
    #[command(name = "edit-plate-clamp")]
    EditPlateClamp(Box<EditPlateClampArgs>),
    /// Add a built-in 4th-axis rotary module fixture (headstock, 3-jaw/4-jaw chuck, optional tailstock & base plate) to a Setup.
    #[command(name = "add-rotary")]
    AddRotary(Box<AddRotaryArgs>),
    /// Attach an imported 3D fixture model (STEP/STL/OBJ/3MF) to a Setup as an `ImportedModel` fixture.
    #[command(name = "add-model")]
    AddModel(Box<AddFixtureModelArgs>),
    /// Edit an existing Setup fixture's name, enabled state, clearance, pose, or archetype fields.
    Edit(Box<EditFixtureArgs>),
    /// Duplicate an existing Setup fixture immediately below it with a collision-free ID and spatial offset.
    Duplicate(Box<DuplicateFixtureArgs>),
    /// Reorder a Setup fixture to a destination 0-based index.
    Reorder(Box<ReorderFixtureArgs>),
    /// Enable or disable automatic rapid-lift fixture avoidance on a Setup.
    #[command(name = "set-auto-avoid")]
    SetAutoAvoid(Box<SetAutoAvoidArgs>),
    /// Remove a configured fixture (or a single pin/clamp via `--hardware-id`) from a Setup.
    Remove(Box<RemoveFixtureArgs>),
    /// Generate symmetric two-sided dowel-pin registration holes, Op-1 pin drilling, spoilboard setup, and paired 180° Op-2 flip setup.
    #[command(name = "flip-jig")]
    FlipJig(Box<FlipJigArgs>),
    /// Run the Vise-to-Fixture-Plate Dowel Flip Wizard (Setup 0 vise dowel prep, Setup 1 plate + pins/clamps/probed WCS, and 180°-flipped Setup 2).
    #[command(name = "plate-flip-wizard")]
    PlateFlipWizard(Box<PlateFlipWizardArgs>),
    /// Generate contoured CNC-machinable soft-jaw Setup and/or watertight 3D-printable `.stl` soft jaws.
    #[command(name = "soft-jaws")]
    SoftJaws(Box<SoftJawsArgs>),
}

#[derive(Debug, Subcommand)]
pub enum BundleCommands {
    /// Pack a `.chip.toml` project, its STEP models, and custom `.post.toml` files into a portable `.chipz` archive.
    Pack(Box<BundlePackArgs>),
    /// Unpack a `.chipz` bundle archive into a directory on disk.
    Unpack(Box<BundleUnpackArgs>),
}

#[inline(never)]
fn dispatch_workholding(
    cmd: WorkholdingCommands,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    match cmd {
        WorkholdingCommands::List(args) => {
            run_workholding_list(args.project, args.setup, args.json)
        }
        WorkholdingCommands::AddVise(args) => run_workholding_add_vise(*args),
        WorkholdingCommands::AddVblock(args) => run_workholding_add_vblock(*args),
        WorkholdingCommands::AddParallels(args) => run_workholding_add_parallels(*args),
        WorkholdingCommands::AddBlock123(args) => run_workholding_add_block_123(*args),
        WorkholdingCommands::AddClamp(args) => run_workholding_add_clamp(*args),
        WorkholdingCommands::AddSpoilboard(args) => run_workholding_add_spoilboard(*args),
        WorkholdingCommands::AddPlate(args) => run_workholding_add_plate(*args),
        WorkholdingCommands::AddPin(args) => run_workholding_add_pin(*args),
        WorkholdingCommands::EditPin(args) => run_workholding_edit_pin(*args),
        WorkholdingCommands::AddPlateClamp(args) => run_workholding_add_plate_clamp(*args),
        WorkholdingCommands::EditPlateClamp(args) => run_workholding_edit_plate_clamp(*args),
        WorkholdingCommands::AddRotary(args) => run_workholding_add_rotary(*args),
        WorkholdingCommands::AddModel(args) => run_workholding_add_model(*args),
        WorkholdingCommands::Edit(args) => run_workholding_edit(*args),
        WorkholdingCommands::Duplicate(args) => run_workholding_duplicate(*args),
        WorkholdingCommands::Reorder(args) => run_workholding_reorder(*args),
        WorkholdingCommands::SetAutoAvoid(args) => run_workholding_set_auto_avoid(*args),
        WorkholdingCommands::Remove(args) => run_workholding_remove(*args),
        WorkholdingCommands::FlipJig(args) => run_workholding_flip_jig(*args),
        WorkholdingCommands::PlateFlipWizard(args) => run_workholding_plate_flip_wizard(*args),
        WorkholdingCommands::SoftJaws(args) => run_workholding_soft_jaws(*args),
    }
}

#[inline(never)]
fn dispatch_machines(cmd: MachineCommands) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    match cmd {
        MachineCommands::List(args) => run_machines_list(*args),
        MachineCommands::Inspect(args) => run_machines_inspect(*args),
        MachineCommands::Clone(args) => run_machines_clone(*args),
        MachineCommands::Edit(args) => run_machines_edit(*args),
        MachineCommands::Delete(args) => run_machines_delete(*args),
        MachineCommands::Export(args) => run_machines_export(*args),
        MachineCommands::Import(args) => run_machines_import(*args),
    }
}

#[inline(never)]
fn dispatch_posts(cmd: PostCommands) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    match cmd {
        PostCommands::List(args) => run_posts_list(*args),
        PostCommands::Inspect(args) => run_posts_inspect(*args),
        PostCommands::Clone(args) => run_posts_clone(*args),
        PostCommands::Edit(args) => run_posts_edit(*args),
        PostCommands::Delete(args) => run_posts_delete(*args),
        PostCommands::Export(args) => run_posts_export(*args),
        PostCommands::Import(args) => run_posts_import(*args),
    }
}

/// Dispatches a parsed [`Cli`] command to its concrete handler.
#[inline(never)]
pub fn dispatch_cli(cli: Cli) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    match cli.command {
        Commands::Project { action } => dispatch_project(*action),
        Commands::Setup { action } => dispatch_setup(*action),
        Commands::Sketch { action } => dispatch_sketch(*action),
        Commands::Op { action } => dispatch_op(*action),
        Commands::Keepout { action } => dispatch_keepout(*action),
        Commands::Inspect(args) => run_inspect(*args),
        Commands::Measure(args) => run_measure(*args),
        Commands::Reach(args) => run_reach(*args),
        Commands::Advisor { action } => match *action {
            AdvisorCommands::Check(args) => run_advisor_check(*args),
            AdvisorCommands::Fix(args) => run_advisor_fix(*args),
        },
        Commands::ImportMesh(args) => run_import_mesh(*args),
        Commands::TransformModel(args) => run_transform_model(*args),
        Commands::Import2d(args) => run_import_2d(*args),
        Commands::GenerateSampleStep(args) => run_generate_sample_step(*args),
        Commands::Generate(args) => run_generate(*args),
        Commands::Validate(args) => run_validate(ValidateOptions {
            project: args.project,
            generate: args.generate,
            machine_override: args.machine,
            machine_file: args.machine_file,
            physics: args.physics || args.strict_physics,
            strict_physics: args.strict_physics,
            json: args.json,
        }),
        Commands::Simulate(args) => run_simulate(*args),
        Commands::VerifyGcode(args) => run_verify_gcode(*args),
        Commands::Build(args) => run_build(*args),
        Commands::ReloadStep(args) => run_reload_step(
            args.project,
            args.model,
            args.step,
            args.output,
            args.allow_needs_repick,
            args.json,
        ),
        Commands::Bundle { action } => match *action {
            BundleCommands::Pack(args) => {
                run_bundle_pack(args.project, args.output, args.allow_external_assets)
            }
            BundleCommands::Unpack(args) => run_bundle_unpack(args.archive, args.output_dir),
        },
        Commands::Tools { action } => dispatch_tools(*action),
        Commands::Machines { action } => dispatch_machines(*action),
        Commands::Posts { action } => dispatch_posts(*action),
        Commands::Workholding { action } => dispatch_workholding(*action),
        Commands::ListPosts => run_list_posts_alias(),
        Commands::Mcp(args) => run_mcp(*args),
    }
}

/// Parses `std::env::args_os()` and runs the CLI directly against real process stdout/stderr.
pub fn run_env() -> ExitCode {
    let cli = Cli::parse();
    match dispatch_cli(cli) {
        Ok(code) => code.into(),
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

/// Executes the real `chipcutter` clap parser & command dispatcher against `args` (argv[0] should
/// be `"chipcutter"`), capturing stdout, stderr, and numeric exit code thread-locally.
#[must_use]
pub fn run_from_args<I, T>(args: I) -> CliRunOutput
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let guard = CaptureGuard::install();
    let exit_code = match Cli::try_parse_from(args) {
        Ok(cli) => match dispatch_cli(cli) {
            Ok(code) => code.0,
            Err(err) => {
                crate::cli_eprintln!("error: {err}");
                CliExitCode::FAILURE.0
            }
        },
        Err(err) => {
            let code = err.exit_code().clamp(0, 255) as u8;
            if code == 0 {
                crate::cli_println!("{err}");
            } else {
                crate::cli_eprintln!("{err}");
            }
            code
        }
    };
    let (stdout, stderr) = guard.finish();
    CliRunOutput {
        exit_code,
        stdout,
        stderr,
    }
}
