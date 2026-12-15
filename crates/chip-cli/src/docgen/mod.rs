//! Deterministic `clap::Command` introspection and CLI reference documentation
//! generator for `chipcutter` (Milestone 136).
//!
//! Traverses `Cli::command()` directly so every top-level command, nested
//! noun/verb subcommand, positional argument, option flag, default value, and
//! value enum is extracted directly from the live parser with zero drift.

pub mod render_html;
pub mod render_md;

use std::path::{Path, PathBuf};

use clap::{Arg, ArgAction, Command, CommandFactory};
use serde::Serialize;

pub use render_html::render_cli_reference_html;
pub use render_md::render_cli_reference_markdown;

use crate::Cli;

/// Logical category grouping used in the searchable website CLI reference and
/// Markdown companion table of contents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CategoryId {
    Authoring,
    AnalysisImport,
    Pipeline,
    LibrariesProfiles,
    Automation,
}

impl CategoryId {
    /// Stable ordered list of all CLI reference categories.
    pub const ALL: [CategoryId; 5] = [
        CategoryId::Authoring,
        CategoryId::AnalysisImport,
        CategoryId::Pipeline,
        CategoryId::LibrariesProfiles,
        CategoryId::Automation,
    ];

    /// URL/DOM slug used by category filter pills and section anchors.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Authoring => "authoring",
            Self::AnalysisImport => "analysis-import",
            Self::Pipeline => "pipeline",
            Self::LibrariesProfiles => "libraries-profiles",
            Self::Automation => "automation",
        }
    }

    /// Human-readable category display title.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Authoring => "Authoring",
            Self::AnalysisImport => "Analysis & Import",
            Self::Pipeline => "Pipeline",
            Self::LibrariesProfiles => "Libraries & Profiles",
            Self::Automation => "Automation",
        }
    }

    /// Short description shown under each category heading.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::Authoring => {
                "Scriptable project, setup, WCS, oriented stock, parametric 2D sketch, CAM operation, keep-out, and 3D workholding authoring."
            }
            Self::AnalysisImport => {
                "CAD/mesh/vector inspection, exact f64 B-Rep metrology, cutter reach & min-radius analysis, cutting-physics advisor, and 3D/2D model import."
            }
            Self::Pipeline => {
                "Parallel DAG toolpath generation, CL-data export, project & strict-physics validation, Heightmap/Tri-Dexel/Cylindrical 6-rule simulation, and verified G-code posting."
            }
            Self::LibrariesProfiles => {
                "Unified global & project tool libraries, cutting-physics presets, Fusion 360 import, and read-only-protected machine & post-processor profiles."
            }
            Self::Automation => {
                "Associative STEP revision re-matching, portable .chipz archive packaging, deterministic test fixture generation, and headless MCP/CI automation."
            }
        }
    }
}

/// Summary metadata for a single category bucket.
#[derive(Debug, Clone, Serialize)]
pub struct CategoryMeta {
    pub id: CategoryId,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub top_level_count: usize,
    pub total_command_count: usize,
}

/// Documented `clap` enum/possible value entry.
#[derive(Debug, Clone, Serialize)]
pub struct PossibleValueDoc {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
}

/// Documented positional argument or option flag.
#[derive(Debug, Clone, Serialize)]
pub struct ArgDoc {
    pub id: String,
    pub positional: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short: Option<char>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub value_names: Vec<String>,
    pub required: bool,
    pub takes_value: bool,
    pub action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub num_args: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub default_values: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub possible_values: Vec<PossibleValueDoc>,
    pub help: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long_help: Option<String>,
}

/// Documented command or nested subcommand node.
#[derive(Debug, Clone, Serialize)]
pub struct CommandDoc {
    pub name: String,
    pub path: Vec<String>,
    pub invocation: String,
    pub slug: String,
    pub depth: usize,
    pub category: CategoryId,
    pub about: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long_about: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    pub usage: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub positionals: Vec<ArgDoc>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<ArgDoc>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub subcommands: Vec<CommandDoc>,
}

impl CommandDoc {
    /// Collects this node and all descendant subcommands in deterministic pre-order.
    pub fn collect_preorder<'a>(&'a self, out: &mut Vec<&'a CommandDoc>) {
        out.push(self);
        for sub in &self.subcommands {
            sub.collect_preorder(out);
        }
    }

    /// Returns `true` when this node is an executable leaf command (no nested subcommands).
    #[must_use]
    pub fn is_leaf(&self) -> bool {
        self.subcommands.is_empty()
    }
}

/// Documented CLI exit code row.
#[derive(Debug, Clone, Serialize)]
pub struct ExitCodeDoc {
    pub code: &'static str,
    pub meaning: &'static str,
    pub details: &'static str,
}

/// Documented CLI environment variable row.
#[derive(Debug, Clone, Serialize)]
pub struct EnvVarDoc {
    pub name: &'static str,
    pub default_behavior: &'static str,
    pub details: &'static str,
}

/// Curated JSON output contract summary block.
#[derive(Debug, Clone, Serialize)]
pub struct JsonSchemaDoc {
    pub id: &'static str,
    pub title: &'static str,
    pub commands: &'static str,
    pub summary: &'static str,
    pub example_json: &'static str,
}

/// Copy-pasteable end-to-end shell workflow recipe.
#[derive(Debug, Clone, Serialize)]
pub struct RecipeDoc {
    pub id: &'static str,
    pub title: &'static str,
    pub summary: &'static str,
    pub commands_used: &'static [&'static str],
    pub script: &'static str,
}

/// Complete introspected CLI schema and curated reference metadata.
#[derive(Debug, Clone, Serialize)]
pub struct CliSchemaDoc {
    pub binary_name: String,
    pub version: String,
    pub about: String,
    pub total_top_level_commands: usize,
    pub total_command_nodes: usize,
    pub total_leaf_commands: usize,
    pub total_options: usize,
    pub categories: Vec<CategoryMeta>,
    pub commands: Vec<CommandDoc>,
    pub exit_codes: Vec<ExitCodeDoc>,
    pub env_vars: Vec<EnvVarDoc>,
    pub json_schemas: Vec<JsonSchemaDoc>,
    pub recipes: Vec<RecipeDoc>,
}

impl CliSchemaDoc {
    /// Returns every command and nested subcommand in deterministic pre-order.
    #[must_use]
    pub fn all_commands_preorder(&self) -> Vec<&CommandDoc> {
        let mut out = Vec::with_capacity(self.total_command_nodes);
        for cmd in &self.commands {
            cmd.collect_preorder(&mut out);
        }
        out
    }

    /// Returns all top-level command trees belonging to `category`.
    #[must_use]
    pub fn commands_in_category(&self, category: CategoryId) -> Vec<&CommandDoc> {
        self.commands
            .iter()
            .filter(|cmd| cmd.category == category)
            .collect()
    }
}

/// Returns the canonical checked-in output paths `(docs/cli-reference.html, docs/cli-reference.md)`
/// relative to the repository root.
#[must_use]
pub fn cli_docs_paths(repo_root: &Path) -> (PathBuf, PathBuf) {
    (
        repo_root.join("docs").join("cli-reference.html"),
        repo_root.join("docs").join("cli-reference.md"),
    )
}

/// Converts a command path (e.g. `["workholding", "add-rotary"]`) into its stable
/// HTML/Markdown anchor slug (`"cmd-workholding-add-rotary"`).
#[must_use]
pub fn command_slug(path: &[String]) -> String {
    let mut slug = String::from("cmd");
    for segment in path {
        slug.push('-');
        for ch in segment.chars() {
            if ch.is_ascii_alphanumeric() {
                slug.push(ch.to_ascii_lowercase());
            } else {
                slug.push('-');
            }
        }
    }
    slug
}

/// Maps a top-level command name into its logical reference category.
#[must_use]
pub fn categorize_top_level_command(name: &str) -> CategoryId {
    match name {
        "project" | "setup" | "sketch" | "op" | "keepout" | "workholding" => CategoryId::Authoring,
        "inspect" | "measure" | "reach" | "advisor" | "import-mesh" | "transform-model"
        | "import-2d" => CategoryId::AnalysisImport,
        "generate" | "validate" | "simulate" | "verify-gcode" | "build" => CategoryId::Pipeline,
        "tools" | "machines" | "posts" | "list-posts" => CategoryId::LibrariesProfiles,
        "reload-step" | "bundle" | "generate-sample-step" | "mcp" => CategoryId::Automation,
        _ => CategoryId::Automation,
    }
}

/// Introspects `Cli::command()` recursively and constructs the complete,
/// deterministic [`CliSchemaDoc`].
#[must_use]
pub fn extract_cli_schema() -> CliSchemaDoc {
    let mut root = Cli::command();
    root.build();

    let binary_name = root.get_name().to_string();
    let version = root
        .get_version()
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
    let about = root
        .get_about()
        .map(ToString::to_string)
        .unwrap_or_default();

    let mut commands = Vec::new();
    for sub in root.get_subcommands() {
        if should_skip_subcommand(sub) {
            continue;
        }
        let category = categorize_top_level_command(sub.get_name());
        commands.push(extract_command_node(&binary_name, sub, &[], category));
    }

    let total_top_level_commands = commands.len();
    let mut all_nodes = Vec::new();
    for cmd in &commands {
        cmd.collect_preorder(&mut all_nodes);
    }
    let total_command_nodes = all_nodes.len();
    let total_leaf_commands = all_nodes.iter().filter(|c| c.is_leaf()).count();
    let total_options = all_nodes
        .iter()
        .map(|c| c.positionals.len() + c.options.len())
        .sum();

    let categories = CategoryId::ALL
        .iter()
        .copied()
        .map(|id| {
            let top_level_count = commands.iter().filter(|c| c.category == id).count();
            let total_command_count = all_nodes.iter().filter(|c| c.category == id).count();
            CategoryMeta {
                id,
                slug: id.slug().to_string(),
                title: id.title().to_string(),
                description: id.description().to_string(),
                top_level_count,
                total_command_count,
            }
        })
        .collect();

    CliSchemaDoc {
        binary_name,
        version,
        about,
        total_top_level_commands,
        total_command_nodes,
        total_leaf_commands,
        total_options,
        categories,
        commands,
        exit_codes: curated_exit_codes(),
        env_vars: curated_env_vars(),
        json_schemas: curated_json_schemas(),
        recipes: curated_recipes(),
    }
}

fn should_skip_subcommand(sub: &Command) -> bool {
    sub.is_hide_set() || sub.get_name() == "help"
}

fn should_skip_arg(arg: &Arg) -> bool {
    arg.is_hide_set()
        || matches!(
            arg.get_action(),
            ArgAction::Help | ArgAction::HelpShort | ArgAction::HelpLong | ArgAction::Version
        )
}

fn extract_command_node(
    binary_name: &str,
    cmd: &Command,
    parent_path: &[String],
    category: CategoryId,
) -> CommandDoc {
    let name = cmd.get_name().to_string();
    let mut path = parent_path.to_vec();
    path.push(name.clone());

    let invocation = format!("{binary_name} {}", path.join(" "));
    let slug = command_slug(&path);
    let depth = parent_path.len();

    let about = cmd.get_about().map(ToString::to_string).unwrap_or_default();
    let long_about = cmd
        .get_long_about()
        .map(ToString::to_string)
        .filter(|long| !long.is_empty() && long != &about);

    let aliases: Vec<String> = cmd.get_visible_aliases().map(ToOwned::to_owned).collect();

    let mut positionals = Vec::new();
    let mut options = Vec::new();
    for arg in cmd.get_arguments() {
        if should_skip_arg(arg) {
            continue;
        }
        let doc = extract_arg_doc(arg);
        if doc.positional {
            positionals.push(doc);
        } else {
            options.push(doc);
        }
    }

    let mut subcommands = Vec::new();
    for sub in cmd.get_subcommands() {
        if should_skip_subcommand(sub) {
            continue;
        }
        subcommands.push(extract_command_node(binary_name, sub, &path, category));
    }

    let usage = format_command_usage(&invocation, &positionals, &options, !subcommands.is_empty());

    CommandDoc {
        name,
        path,
        invocation,
        slug,
        depth,
        category,
        about,
        long_about,
        aliases,
        usage,
        positionals,
        options,
        subcommands,
    }
}

fn extract_arg_doc(arg: &Arg) -> ArgDoc {
    let id = arg.get_id().as_str().to_string();
    let positional = arg.is_positional();
    let short = arg.get_short();
    let long = arg.get_long().map(ToOwned::to_owned);
    let aliases: Vec<String> = arg
        .get_visible_aliases()
        .unwrap_or_default()
        .into_iter()
        .map(ToOwned::to_owned)
        .collect();

    let (takes_value, action_label) = match arg.get_action() {
        ArgAction::SetTrue | ArgAction::SetFalse => (false, "flag"),
        ArgAction::Count => (false, "count"),
        ArgAction::Append => (true, "append"),
        ArgAction::Set => (true, "set"),
        _ => (arg.get_action().takes_values(), "set"),
    };

    let value_names: Vec<String> = if takes_value {
        arg.get_value_names()
            .map(|names| names.iter().map(|n| n.as_str().to_string()).collect())
            .unwrap_or_else(|| vec![id.to_ascii_uppercase()])
    } else {
        Vec::new()
    };

    let num_args = arg.get_num_args().and_then(|range| {
        let min = range.min_values();
        let max = range.max_values();
        if !takes_value || (min == 1 && max == 1) {
            None
        } else if max == usize::MAX {
            Some(format!("{min}.."))
        } else if min == max {
            Some(format!("{min}"))
        } else {
            Some(format!("{min}..={max}"))
        }
    });

    let default_values: Vec<String> = arg
        .get_default_values()
        .iter()
        .map(|os| os.to_string_lossy().into_owned())
        .filter(|val| {
            // Clap attaches implicit "false" defaults to SetTrue flags; omit that noise.
            if matches!(arg.get_action(), ArgAction::SetTrue) && val == "false" {
                return false;
            }
            if matches!(arg.get_action(), ArgAction::SetFalse) && val == "true" {
                return false;
            }
            true
        })
        .collect();

    let possible_values: Vec<PossibleValueDoc> = if takes_value {
        arg.get_possible_values()
            .into_iter()
            .filter(|pv| !pv.is_hide_set())
            .map(|pv| PossibleValueDoc {
                name: pv.get_name().to_string(),
                help: pv.get_help().map(ToString::to_string),
            })
            .collect()
    } else {
        Vec::new()
    };

    let help = arg.get_help().map(ToString::to_string).unwrap_or_default();
    let long_help = arg
        .get_long_help()
        .map(ToString::to_string)
        .filter(|long_h| !long_h.is_empty() && long_h != &help);

    ArgDoc {
        id,
        positional,
        short,
        long,
        aliases,
        value_names,
        required: arg.is_required_set(),
        takes_value,
        action: action_label.to_string(),
        num_args,
        default_values,
        possible_values,
        help,
        long_help,
    }
}

fn format_command_usage(
    invocation: &str,
    positionals: &[ArgDoc],
    options: &[ArgDoc],
    has_subcommands: bool,
) -> String {
    let mut parts = vec![invocation.to_string()];

    if !options.is_empty() {
        parts.push("[OPTIONS]".to_string());
    }

    for pos in positionals {
        let placeholder = pos
            .value_names
            .first()
            .cloned()
            .unwrap_or_else(|| pos.id.to_ascii_uppercase());
        if pos.required {
            parts.push(format!("<{placeholder}>"));
        } else {
            parts.push(format!("[{placeholder}]"));
        }
    }

    if has_subcommands {
        parts.push("<COMMAND>".to_string());
    }

    parts.join(" ")
}

fn curated_exit_codes() -> Vec<ExitCodeDoc> {
    vec![
        ExitCodeDoc {
            code: "0",
            meaning: "Success",
            details: "Command succeeded, validation passed (including strict-physics checks when enabled), simulation reported 0 critical crashes/gouges/fixture collisions, and all requested artifacts were written.",
        },
        ExitCodeDoc {
            code: "1",
            meaning: "Runtime, Validation, Physics, or Simulation Failure",
            details: "Returned on I/O or CAD/mesh parse errors, invalid Z-height or WCS configuration, Critical machinability findings under `validate --strict-physics` or `advisor check --strict`, 6-rule simulation crashes/gouges/fixture collisions, or unresolved associative STEP selections unless `--allow-needs-repick` is passed.",
        },
        ExitCodeDoc {
            code: "2",
            meaning: "CLI Usage / Argument Parsing Error",
            details: "Emitted by `clap` when an unknown subcommand, unrecognized flag, missing required argument, or invalid enum value is supplied.",
        },
    ]
}

fn curated_env_vars() -> Vec<EnvVarDoc> {
    vec![
        EnvVarDoc {
            name: "CHIPCUTTER_CONFIG_DIR",
            default_behavior: "OS user config directory (e.g. ~/.config/chipcutter on Linux)",
            details: "Overrides the upgrade-safe user configuration root for custom `.machine.toml` profiles, `.post.toml` profiles, and `default.tools.toml` global custom tools. Export this in CI or batch scripts to isolate automation from personal shop libraries (explicit `--config-dir` flags take precedence where available).",
        },
        EnvVarDoc {
            name: "CHIPCUTTER_MCP_TOKEN",
            default_behavior: "Unset (optional on loopback; mandatory for non-loopback HTTP binds)",
            details: "Bearer authentication token for `chipcutter mcp --transport http` when `--token` is omitted. Required whenever `--host` binds a non-loopback address such as `0.0.0.0`.",
        },
        EnvVarDoc {
            name: "WGPU_BACKEND",
            default_behavior: "Auto-selected by wgpu (Vulkan / DX12 / Metal / GL)",
            details: "Selects the headless GPU compute backend when running `chipcutter simulate --backend gpu` or `--backend auto` (for example `WGPU_BACKEND=vulkan` with Mesa Lavapipe on headless Linux CI).",
        },
        EnvVarDoc {
            name: "RUST_LOG",
            default_behavior: "Minimal diagnostics on stderr",
            details: "Standard `tracing` filter directive (e.g. `RUST_LOG=chip_cam=debug,chip_sim=info`) routing structured diagnostic logs to stderr without polluting `--json` stdout payloads.",
        },
    ]
}

fn curated_json_schemas() -> Vec<JsonSchemaDoc> {
    vec![
        JsonSchemaDoc {
            id: "json-authoring",
            title: "Project, Setup, Sketch, Operation, Keep-Out, & Workholding (`--json`)",
            commands: "project info | setup inspect | sketch inspect | op inspect | workholding list",
            summary: "Authoring commands emit deterministic JSON objects describing mutated or inspected project state, resolved WCS/stock transforms, preset match quality, and fixture bounding boxes.",
            example_json: r#"{
  "schema_version": 3,
  "project_name": "CLI Batch Bracket",
  "display_units": "mm",
  "effective_machine_id": "voron-cascade",
  "workpiece_material_id": "aluminum-6061-t6",
  "workpiece_material_name": "Aluminum 6061-T6",
  "preset_match_summary": { "exact": 4, "family": 0, "mismatch": 0, "auto_derived": 4 },
  "pure_2d": true,
  "models": [],
  "sketches": [{ "id": "sk_main", "name": "Main Layout", "entity_count": 5 }],
  "avoid_regions": [{ "id": "ko_clamps", "name": "Outer Clamp Zones" }],
  "tools": [{ "id": "t_flat_3mm", "number": 10, "name": "3mm 3FL AlTiN Flat" }],
  "setups": [{ "id": "setup_1", "name": "Setup 1", "operation_count": 4, "fixture_count": 3 }]
}"#,
        },
        JsonSchemaDoc {
            id: "json-analysis",
            title: "CAD Inspection, Metrology, Reach, & Physics Advisor (`--json`)",
            commands: "inspect | measure | reach | advisor check | advisor fix",
            summary: "Geometry inspection and pre-flight physics commands output exact f64 bounds, cylindrical bore/face entities, concave minimum-radius reach issues, and spindle/deflection machinability findings.",
            example_json: r#"{
  "project_name": "CAM Torture Block",
  "machine_id": "milo-1.5",
  "passed": true,
  "error_count": 0,
  "warning_count": 1,
  "diagnostics": [],
  "physics": {
    "critical_count": 0,
    "warning_count": 1,
    "operations": [
      { "op_id": "op_1", "spindle_load_pct": 24.5, "tip_deflection_um": 3.8, "mrr_cm3_min": 4.2 }
    ]
  }
}"#,
        },
        JsonSchemaDoc {
            id: "json-pipeline",
            title: "Toolpath Generation, Simulation, `build_summary.json`, & Reload (`--json`)",
            commands: "generate | simulate --report | build (build_summary.json) | reload-step",
            summary: "Pipeline commands report per-operation move counts, cycle time estimates, 6-rule crash/gouge/fixture counts, Tri-Dexel/Heightmap stock error-volume & RMS metrology, and emitted G-code file manifests.",
            example_json: r#"{
  "project_name": "CAM Torture Block",
  "passed": true,
  "setups": [
    {
      "setup_id": "setup_1",
      "setup_name": "Setup 1",
      "engine": "tri_dexel",
      "resolution": "fine",
      "total_time_sec": 184.2,
      "total_time_hms": "00:03:04",
      "removed_volume_mm3": 14820.5,
      "critical_error_count": 0,
      "warning_count": 0,
      "diagnostics": []
    }
  ]
}"#,
        },
        JsonSchemaDoc {
            id: "json-libraries",
            title: "Tools, Materials, Machines, & Post-Processor Libraries (`--json`)",
            commands: "tools list | tools calc | tools match-preset | machines list | posts list",
            summary: "Library commands return normalized catalog entries (built-in read-only vs. user-owned), coupled SFM/chipload/chip-thinning calculations, and machine/post metadata.",
            example_json: r#"{
  "rpm": 10610,
  "surface_speed_m_min": 200.0,
  "chipload_mm_tooth": 0.04,
  "feedrate_mm_min": 1273.2,
  "radial_thinning": {
    "active": true,
    "adjusted_chipload_mm_tooth": 0.0667,
    "adjusted_feedrate_mm_min": 2122.0
  }
}"#,
        },
    ]
}

fn curated_recipes() -> Vec<RecipeDoc> {
    vec![
        RecipeDoc {
            id: "recipe-pure-2d",
            title: "1. Isolated Config & Pure-2D Project Authoring to Verified G-Code",
            summary: "Isolate custom posts/tools with CHIPCUTTER_CONFIG_DIR, bootstrap a Pure-2D Aluminum 6061-T6 plate, add parametric sketches & Auto-Derived tool presets, gate physics, simulate in Tri-Dexel, and build G-code.",
            commands_used: &[
                "posts clone",
                "project new",
                "tools add",
                "tools preset add",
                "setup set-wcs",
                "workholding add-spoilboard",
                "sketch create",
                "op add",
                "validate",
                "simulate",
                "build",
            ],
            script: r#"export WORK=/tmp/chipcutter_2d_recipe
rm -rf "$WORK" && mkdir -p "$WORK/config" "$WORK/job"
export CHIPCUTTER_CONFIG_DIR="$WORK/config"
PROJECT="$WORK/job/plate.chip.toml"

chipcutter posts clone grbl shop_grbl --name "Shop GRBL" --json > /dev/null
chipcutter project new "$PROJECT" --name "Sensor Plate" --pure-2d \
  --machine voron-cascade --material aluminum-6061-t6 \
  --stock-x 120 --stock-y 70 --stock-z 8 --json > /dev/null
chipcutter tools add --project "$PROJECT" --id t_3mm --number 10 \
  --name "3mm 3FL Flat" --type flat --diameter 3.0 --flutes 3 \
  --flute-length 12 --stickout 16 --json > /dev/null
chipcutter tools preset add --project "$PROJECT" --tool t_3mm \
  --material-id aluminum-6061-t6 --derive --machine voron-cascade --json > /dev/null

chipcutter setup set-wcs "$PROJECT" --setup 0 --origin stock-box-point --anchor top-center --slot g54 --json > /dev/null
chipcutter setup set-post "$PROJECT" --setup 0 --post shop_grbl --json > /dev/null
chipcutter workholding add-spoilboard "$PROJECT" --setup 0 --name "MDF Spoilboard" --json > /dev/null

chipcutter sketch create "$PROJECT" --setup 0 --id sk_plate --name "Plate Outline" --plane-ref stock-top --cut-depth 8.0 --json > /dev/null
chipcutter sketch add-rect "$PROJECT" --sketch sk_plate --id e_outer --sub-layer OUTER --width 90 --height 48 --corner-radius 5 --json > /dev/null

chipcutter op add "$PROJECT" --setup 0 --id op_profile --name "Outer Profile" \
  --strategy contour-2d --tool t_3mm --preset auto \
  --top stock_top --bottom stock_bottom --stepdown 2.0 --multiple-depths true \
  --tabs-count 4 --tabs-width 8.0 --tabs-height 2.5 --json > /dev/null
chipcutter op select "$PROJECT" --op op_profile --sketches "sk_plate:OUTER" --json > /dev/null

chipcutter validate "$PROJECT" --physics --strict-physics --json > /dev/null
chipcutter simulate "$PROJECT" --all-setups --engine tri-dexel --report "$WORK/job/sim.json" --json > /dev/null
chipcutter build "$PROJECT" -o "$WORK/job/gcode""#,
        },
        RecipeDoc {
            id: "recipe-step-physics-tridexel",
            title: "2. 3D STEP Inspection, Reach / Advisor Physics Gating, & Tri-Dexel Verification",
            summary: "Generate a benchmark STEP solid + project, inspect exact f64 B-Rep bores/faces, audit internal corner radii and physics load, apply automatic safe fixes, and run volumetric Tri-Dexel metrology.",
            commands_used: &[
                "generate-sample-step",
                "inspect",
                "measure",
                "reach",
                "advisor check",
                "advisor fix",
                "generate",
                "simulate",
                "build",
            ],
            script: r#"export WORK=/tmp/chipcutter_step_recipe
rm -rf "$WORK" && mkdir -p "$WORK"

chipcutter generate-sample-step "$WORK/part.step" --cam-torture --project-out "$WORK/part.chip.toml"
chipcutter inspect "$WORK/part.step" --json > "$WORK/inspect.json"
chipcutter measure "$WORK/part.chip.toml" --entities --json > "$WORK/entities.json"
chipcutter reach "$WORK/part.chip.toml" --tool T1 --json > "$WORK/reach.json"

chipcutter advisor check "$WORK/part.chip.toml" --json > "$WORK/advisor.json"
chipcutter advisor fix "$WORK/part.chip.toml" --all -o "$WORK/part_safe.chip.toml" --json > /dev/null
chipcutter validate "$WORK/part_safe.chip.toml" --generate --physics --strict-physics --json > /dev/null

chipcutter generate "$WORK/part_safe.chip.toml" --emit-cl "$WORK/cl_data.json" --json > /dev/null
chipcutter simulate "$WORK/part_safe.chip.toml" --engine tri-dexel --resolution fine \
  --tolerance 0.05 --report "$WORK/sim_report.json" --json > /dev/null
chipcutter build "$WORK/part_safe.chip.toml" -o "$WORK/gcode_linuxcnc" --post linuxcnc"#,
        },
        RecipeDoc {
            id: "recipe-rotary-4axis",
            title: "3. 4th-Axis Rotary Module Fixture & B-Axis Setup Workflow",
            summary: "Configure a cylindrical rotary stock setup along the Y/B axis, attach a built-in 4th-axis rotary chuck + tailstock collision fixture, inspect the resolved rotary envelope, and validate against a 4-axis post.",
            commands_used: &[
                "project new",
                "setup set-stock",
                "setup set-rotary",
                "workholding add-rotary",
                "setup set-post",
                "setup inspect",
                "validate",
            ],
            script: r#"export WORK=/tmp/chipcutter_rotary_recipe
rm -rf "$WORK" && mkdir -p "$WORK"
PROJECT="$WORK/rotary_shaft.chip.toml"

chipcutter project new "$PROJECT" --name "4th-Axis B-Axis Shaft" \
  --machine carvera-air --material aluminum-6061-t6 --json > /dev/null
chipcutter setup set-stock "$PROJECT" --setup 0 --mode fixed-cylinder \
  --diameter 25.0 --length 90.0 --axis y --json > /dev/null
chipcutter setup set-rotary "$PROJECT" --setup 0 --mode simultaneous \
  --axis b --axis-letter B --json > /dev/null
chipcutter workholding add-rotary "$PROJECT" --setup 0 \
  --preset carvera-air --chuck 4-jaw --tailstock --json > /dev/null
chipcutter setup set-post "$PROJECT" --setup 0 --post grblhal_4axis --json > /dev/null
chipcutter setup inspect "$PROJECT" --setup 0 --json > "$WORK/setup_inspect.json"
chipcutter validate "$PROJECT" --json"#,
        },
        RecipeDoc {
            id: "recipe-reload-bundle",
            title: "4. Associative STEP Revision Reload & Portable .chipz Bundle Export",
            summary: "Associatively re-bind CAD faces, edges, and Setup WCS references onto a revised STEP model via GeometricSignature, verify 0 repick failures, and pack a self-contained .chipz archive for shop-floor handoff.",
            commands_used: &["reload-step", "validate", "bundle pack", "bundle unpack"],
            script: r#"export WORK=/tmp/chipcutter_reload_recipe
rm -rf "$WORK" && mkdir -p "$WORK/unpacked"

chipcutter reload-step part_v1.chip.toml --step part_v2.step \
  -o "$WORK/part_v2.chip.toml" --json > "$WORK/reload_report.json"
chipcutter validate "$WORK/part_v2.chip.toml" --generate --physics --strict-physics --json > /dev/null
chipcutter bundle pack "$WORK/part_v2.chip.toml" -o "$WORK/part_v2.chipz"
chipcutter bundle unpack "$WORK/part_v2.chipz" -o "$WORK/unpacked""#,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_cli_schema_covers_all_categories_and_renders_markdown_and_html() {
        let schema = extract_cli_schema();
        assert_eq!(schema.binary_name, "chipcutter");
        assert!(schema.total_top_level_commands >= 20);
        assert!(schema.total_leaf_commands >= 50);
        assert!(schema.total_options > 0);
        assert_eq!(schema.categories.len(), CategoryId::ALL.len());
        for cat in &schema.categories {
            assert!(
                cat.top_level_count > 0 && cat.total_command_count >= cat.top_level_count,
                "category '{}' must contain at least one CLI command",
                cat.title
            );
        }

        let md = render_cli_reference_markdown(&schema);
        let html = render_cli_reference_html(&schema);
        assert!(!md.trim().is_empty(), "rendered Markdown must be non-empty");
        assert!(!html.trim().is_empty(), "rendered HTML must be non-empty");
        assert!(md.contains("chipcutter"));
        assert!(html.contains("chipcutter"));

        for cmd in schema.all_commands_preorder() {
            assert!(
                md.contains(&cmd.invocation),
                "Markdown reference missing invocation '{}'",
                cmd.invocation
            );
            assert!(
                html.contains(&cmd.slug),
                "HTML reference missing anchor slug '{}'",
                cmd.slug
            );
        }
    }
}
