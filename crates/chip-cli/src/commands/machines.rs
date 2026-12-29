//! `chipcutter machines` — Machine definition management (`list`, `inspect`, `clone`, `edit`,
//! `delete`, `export`, `import`).

use std::path::{Path, PathBuf};

use chip_machines::{
    MachineDefinition, MachineLibraryCommand, MachineLibraryOutcome, MachineLibrarySession,
    MachineStorageError, export_machine_to_path, is_builtin_machine_id, load_available_machines_in,
    resolve_machine_definition_cli_override_in, user_machines_dir,
};
use clap::{Args, Subcommand};
use serde::Serialize;

use crate::io::CliExitCode;

#[derive(Debug, Subcommand)]
pub enum MachineCommands {
    /// List all built-in (read-only) and custom user machine definitions.
    List(Box<MachinesListArgs>),
    /// Print full specifications and tool library for a machine ID or `.machine.toml` path.
    Inspect(Box<MachinesInspectArgs>),
    /// Clone any built-in or custom machine (plus its tool set) into user configuration space.
    Clone(Box<MachinesCloneArgs>),
    /// Edit a custom user machine definition (built-in machines are strictly read-only).
    Edit(Box<MachinesEditArgs>),
    /// Delete a custom user machine definition (built-in machines are strictly read-only).
    Delete(Box<MachinesDeleteArgs>),
    /// Export any machine definition and its full tool set as a shareable `.machine.toml`.
    Export(Box<MachinesExportArgs>),
    /// Validate and import a shared `.machine.toml` into user configuration space.
    Import(Box<MachinesImportArgs>),
}

#[derive(Debug, Args)]
pub struct MachinesListArgs {
    /// Override user configuration root directory (searches `<dir>/machines`).
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct MachinesInspectArgs {
    /// Machine ID (e.g. `generic`, `milo-1.5`, `milo-2.0`, `voron-cascade`, `carvera`, `carvera-air`, `carvera-z1`) or `.machine.toml` path.
    pub id: String,
    /// Override user configuration root directory (searches `<dir>/machines`).
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct MachinesCloneArgs {
    /// Source machine ID or `.machine.toml` path to clone.
    pub source: String,
    /// New custom machine slug ID (e.g. `my-milo`).
    pub new_id: String,
    /// Optional display name for the cloned machine.
    #[arg(long)]
    pub name: Option<String>,
    /// Override user configuration root directory (stores machines under `<dir>/machines`).
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct MachinesEditArgs {
    /// Custom machine ID to edit (built-in IDs are rejected with BuiltInReadOnly).
    pub id: String,
    /// Replace machine fields from an existing `.machine.toml` file before applying field overrides.
    #[arg(long)]
    pub from_file: Option<PathBuf>,
    /// Update display name.
    #[arg(long)]
    pub name: Option<String>,
    /// Update manufacturer label.
    #[arg(long)]
    pub manufacturer: Option<String>,
    /// Update description.
    #[arg(long)]
    pub description: Option<String>,
    /// Update X-axis travel (`mm`).
    #[arg(long)]
    pub travel_x: Option<f64>,
    /// Update Y-axis travel (`mm`).
    #[arg(long)]
    pub travel_y: Option<f64>,
    /// Update Z-axis travel (`mm`).
    #[arg(long)]
    pub travel_z: Option<f64>,
    /// Update minimum spindle speed (`RPM`).
    #[arg(long)]
    pub min_rpm: Option<f64>,
    /// Update maximum spindle speed (`RPM`).
    #[arg(long)]
    pub max_rpm: Option<f64>,
    /// Update spindle motor rated power (`W`).
    #[arg(long)]
    pub power_watts: Option<f64>,
    /// Update default post-processor profile ID.
    #[arg(long)]
    pub default_post: Option<String>,
    /// Update maximum XY rapid rate (`mm/min`).
    #[arg(long)]
    pub max_rapid_xy: Option<f64>,
    /// Update maximum Z rapid rate (`mm/min`).
    #[arg(long)]
    pub max_rapid_z: Option<f64>,
    /// Update maximum XY cutting feedrate (`mm/min`).
    #[arg(long)]
    pub max_cut_xy: Option<f64>,
    /// Update maximum Z cutting feedrate (`mm/min`).
    #[arg(long)]
    pub max_cut_z: Option<f64>,
    /// Update axis acceleration (`mm/s^2`).
    #[arg(long)]
    pub accel: Option<f64>,
    /// Override user configuration root directory (stores machines under `<dir>/machines`).
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct MachinesDeleteArgs {
    /// Custom machine ID to delete (built-in IDs are rejected with BuiltInReadOnly).
    pub id: String,
    /// Override user configuration root directory (deletes from `<dir>/machines`).
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct MachinesExportArgs {
    /// Machine ID or `.machine.toml` path to export.
    pub id: String,
    /// Output `.machine.toml` destination path.
    #[arg(short, long)]
    pub output: PathBuf,
    /// Override user configuration root directory (searches `<dir>/machines`).
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct MachinesImportArgs {
    /// Input `.machine.toml` file path.
    pub input: PathBuf,
    /// Optional explicit custom machine ID override (auto-disambiguated if omitted).
    #[arg(long)]
    pub id: Option<String>,
    /// Override user configuration root directory (imports into `<dir>/machines`).
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Serialize)]
struct MachineJson {
    is_builtin: bool,
    #[serde(flatten)]
    machine: MachineDefinition,
}

#[derive(Debug, Serialize)]
struct MachineMutationJson {
    action: &'static str,
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    machine: Option<MachineJson>,
}

fn wrap_machine(machine: MachineDefinition) -> MachineJson {
    let is_builtin = machine.is_builtin;
    MachineJson {
        is_builtin,
        machine,
    }
}

fn resolve_machines_user_dir(config_dir: Option<&Path>) -> Result<PathBuf, MachineStorageError> {
    if let Some(root) = config_dir {
        Ok(root.join("machines"))
    } else {
        user_machines_dir().ok_or(MachineStorageError::NoUserConfigDir)
    }
}

fn optional_machines_user_dir(config_dir: Option<&Path>) -> Option<PathBuf> {
    config_dir
        .map(|d| d.join("machines"))
        .or_else(user_machines_dir)
}

#[inline(never)]
pub fn run_machines_list(
    args: MachinesListArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let user_dir = optional_machines_user_dir(args.config_dir.as_deref());
    let machines = load_available_machines_in(user_dir.as_deref(), None);

    if args.json {
        let wrapped: Vec<MachineJson> = machines.into_iter().map(wrap_machine).collect();
        crate::cli_println!("{}", serde_json::to_string_pretty(&wrapped)?);
        return Ok(CliExitCode::SUCCESS);
    }

    crate::cli_println!(
        "{:<16} {:<10} {:<20} {:<15} {:<7} {:<14} {:<6} Name",
        "ID",
        "Source",
        "Travel (mm)",
        "Spindle (RPM)",
        "Tools",
        "Default Post",
        "4th"
    );
    for m in &machines {
        let src = if m.is_builtin { "built-in" } else { "custom" };
        let travel = format!(
            "{:.0}x{:.0}x{:.0}",
            m.travel_mm.x_mm, m.travel_mm.y_mm, m.travel_mm.z_mm
        );
        let rpm = format!("{:.0}-{:.0}", m.spindle.min_rpm, m.spindle.max_rpm);
        let rotary = m
            .rotary
            .as_ref()
            .map_or_else(|| "no".to_string(), |r| format!("{}-axis", r.axis));
        crate::cli_println!(
            "{:<16} {:<10} {:<20} {:<15} {:<7} {:<14} {:<6} {}",
            m.id,
            src,
            travel,
            rpm,
            m.tools.len(),
            m.default_post_profile,
            rotary,
            m.name
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_machines_inspect(
    args: MachinesInspectArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let user_dir = optional_machines_user_dir(args.config_dir.as_deref());
    let m = resolve_machine_definition_cli_override_in(&args.id, user_dir.as_deref(), None)?;

    if args.json {
        crate::cli_println!("{}", serde_json::to_string_pretty(&wrap_machine(m))?);
        return Ok(CliExitCode::SUCCESS);
    }

    crate::cli_println!("=== Machine Definition: '{}' ({}) ===", m.name, m.id);
    crate::cli_println!(
        "Source:       {}",
        if m.is_builtin {
            "built-in (read-only; clone to customize)"
        } else {
            "custom (user config)"
        }
    );
    if let Some(mfr) = &m.manufacturer {
        crate::cli_println!("Manufacturer: {mfr}");
    }
    if let Some(desc) = &m.description {
        crate::cli_println!("Description:  {desc}");
    }
    crate::cli_println!(
        "Travel XYZ:   {:.1} × {:.1} × {:.1} mm",
        m.travel_mm.x_mm,
        m.travel_mm.y_mm,
        m.travel_mm.z_mm
    );
    crate::cli_println!(
        "Spindle:      {:.0}–{:.0} RPM | Collet: {}{}",
        m.spindle.min_rpm,
        m.spindle.max_rpm,
        m.spindle.collet_type,
        m.spindle
            .power_watts
            .map_or(String::new(), |w| format!(" | {w:.0} W"))
    );
    crate::cli_println!(
        "Kinematics:   Rapid XY/Z={:.0}/{:.0} mm/min | Max Cut XY/Z={:.0}/{:.0} mm/min | Accel={:.0} mm/s²",
        m.kinematics.max_rapid_xy_mm_min,
        m.kinematics.max_rapid_z_mm_min,
        m.kinematics.max_cut_feed_xy_mm_min,
        m.kinematics.max_cut_feed_z_mm_min,
        m.kinematics.accel_mm_s2
    );
    crate::cli_println!(
        "Tool Change:  {} | Toolsetter: {} | Default Post: {}",
        m.tool_change.label(),
        if m.has_toolsetter { "yes" } else { "no" },
        m.default_post_profile
    );
    if let Some(rot) = &m.rotary {
        crate::cli_println!(
            "4th-Axis:     {}-Axis | Max Stock Ø{:.1} × {:.1} mm | Chuck Ø{:.1} × {:.1} mm | 4-Axis Post: {}",
            rot.axis,
            rot.max_stock_diameter_mm,
            rot.max_stock_length_mm,
            rot.chuck_diameter_mm,
            rot.chuck_length_mm,
            rot.default_post_profile_4axis
                .as_deref()
                .unwrap_or(&m.default_post_profile)
        );
    } else {
        crate::cli_println!("4th-Axis:     Disabled (3-axis machine)");
    }

    crate::cli_println!("Tools ({}):", m.tools.len());
    for t in &m.tools {
        crate::cli_println!(
            "  T{:<2} {:<44} {} | Ø{:.3} mm | LOC {:.1} mm | Shank Ø{:.3} mm | {} preset(s)",
            t.tool_number,
            t.name,
            t.geometry.kind_label(),
            t.geometry.cutting_diameter_mm(),
            t.geometry.flute_length_mm(),
            t.geometry.shank_diameter_mm(),
            t.presets.len()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_machines_clone(
    args: MachinesCloneArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let user_dir = resolve_machines_user_dir(args.config_dir.as_deref())?;
    let mut session = MachineLibrarySession::load(Some(user_dir.clone()), None);
    let source_path = Path::new(&args.source);
    let (source_id_label, cloned, saved) = if source_path.is_file() {
        let mut loaded = MachineDefinition::load_from_path(source_path)?;
        let src_id = loaded.id.clone();
        loaded.id = args.new_id;
        if let Some(name) = args.name {
            loaded.name = name;
        } else {
            loaded.name = format!("{} (Custom)", loaded.name);
        }
        loaded.is_builtin = false;
        let out = session.execute(MachineLibraryCommand::SaveUserMachine {
            machine: Box::new(loaded),
        })?;
        match out {
            MachineLibraryOutcome::MachineSaved {
                machine,
                persisted_path,
                ..
            } => (
                src_id,
                *machine,
                persisted_path.unwrap_or_else(|| user_dir.clone()),
            ),
            _ => return Err("unexpected outcome from SaveUserMachine".into()),
        }
    } else {
        let out = session.execute(MachineLibraryCommand::CloneMachine {
            source_id: args.source,
            new_id: Some(args.new_id),
            new_name: args.name,
        })?;
        match out {
            MachineLibraryOutcome::MachineCloned {
                source_id,
                machine,
                persisted_path,
            } => (
                source_id,
                *machine,
                persisted_path.unwrap_or_else(|| user_dir.clone()),
            ),
            _ => return Err("unexpected outcome from CloneMachine".into()),
        }
    };

    if args.json {
        let payload = MachineMutationJson {
            action: "clone",
            id: cloned.id.clone(),
            path: Some(saved.display().to_string()),
            machine: Some(wrap_machine(cloned)),
        };
        crate::cli_println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        crate::cli_println!(
            "Cloned machine '{}' -> '{}' ({} tools) to {}",
            source_id_label,
            cloned.id,
            cloned.tools.len(),
            saved.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_machines_edit(
    args: MachinesEditArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    if is_builtin_machine_id(&args.id) {
        return Err(Box::new(MachineStorageError::BuiltInReadOnly {
            id: args.id,
        }));
    }
    let user_dir = resolve_machines_user_dir(args.config_dir.as_deref())?;
    let mut session = MachineLibrarySession::load(Some(user_dir.clone()), None);
    let mut machine = resolve_machine_definition_cli_override_in(&args.id, Some(&user_dir), None)?;
    if machine.is_builtin {
        return Err(Box::new(MachineStorageError::BuiltInReadOnly {
            id: machine.id,
        }));
    }

    if let Some(from_file) = &args.from_file {
        let mut replacement = MachineDefinition::load_from_path(from_file)?;
        replacement.id = machine.id.clone();
        replacement.is_builtin = false;
        machine = replacement;
    }

    if let Some(name) = args.name {
        machine.name = name;
    }
    if let Some(mfr) = args.manufacturer {
        machine.manufacturer = Some(mfr);
    }
    if let Some(desc) = args.description {
        machine.description = Some(desc);
    }
    if let Some(tx) = args.travel_x {
        machine.travel_mm.x_mm = tx;
    }
    if let Some(ty) = args.travel_y {
        machine.travel_mm.y_mm = ty;
    }
    if let Some(tz) = args.travel_z {
        machine.travel_mm.z_mm = tz;
    }
    if let Some(min_rpm) = args.min_rpm {
        machine.spindle.min_rpm = min_rpm;
    }
    if let Some(max_rpm) = args.max_rpm {
        machine.spindle.max_rpm = max_rpm;
    }
    if let Some(pw) = args.power_watts {
        machine.spindle.power_watts = Some(pw);
    }
    if let Some(dp) = args.default_post {
        machine.default_post_profile = dp;
    }
    if let Some(v) = args.max_rapid_xy {
        machine.kinematics.max_rapid_xy_mm_min = v;
    }
    if let Some(v) = args.max_rapid_z {
        machine.kinematics.max_rapid_z_mm_min = v;
    }
    if let Some(v) = args.max_cut_xy {
        machine.kinematics.max_cut_feed_xy_mm_min = v;
    }
    if let Some(v) = args.max_cut_z {
        machine.kinematics.max_cut_feed_z_mm_min = v;
    }
    if let Some(v) = args.accel {
        machine.kinematics.accel_mm_s2 = v;
    }

    machine.is_builtin = false;
    let out = session.execute(MachineLibraryCommand::SaveUserMachine {
        machine: Box::new(machine),
    })?;
    let (machine, saved) = match out {
        MachineLibraryOutcome::MachineSaved {
            machine,
            persisted_path,
            ..
        } => (*machine, persisted_path.unwrap_or(user_dir)),
        _ => return Err("unexpected outcome from SaveUserMachine".into()),
    };

    if args.json {
        let payload = MachineMutationJson {
            action: "edit",
            id: machine.id.clone(),
            path: Some(saved.display().to_string()),
            machine: Some(wrap_machine(machine)),
        };
        crate::cli_println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        crate::cli_println!("Updated machine '{}' at {}", machine.id, saved.display());
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_machines_delete(
    args: MachinesDeleteArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let user_dir = resolve_machines_user_dir(args.config_dir.as_deref())?;
    let mut session = MachineLibrarySession::load(Some(user_dir), None);
    let _ = session.execute(MachineLibraryCommand::DeleteUserMachine {
        id: args.id.clone(),
    })?;

    if args.json {
        let payload = MachineMutationJson {
            action: "delete",
            id: args.id,
            path: None,
            machine: None,
        };
        crate::cli_println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        crate::cli_println!("Deleted custom machine '{}'.", args.id);
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_machines_export(
    args: MachinesExportArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let user_dir = optional_machines_user_dir(args.config_dir.as_deref());
    let machine = resolve_machine_definition_cli_override_in(&args.id, user_dir.as_deref(), None)?;
    export_machine_to_path(&machine, &args.output)?;

    if args.json {
        let payload = MachineMutationJson {
            action: "export",
            id: machine.id.clone(),
            path: Some(args.output.display().to_string()),
            machine: Some(wrap_machine(machine)),
        };
        crate::cli_println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        crate::cli_println!(
            "Exported machine '{}' ({} tools) to {}",
            machine.id,
            machine.tools.len(),
            args.output.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_machines_import(
    args: MachinesImportArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let user_dir = resolve_machines_user_dir(args.config_dir.as_deref())?;
    let mut session = MachineLibrarySession::load(Some(user_dir.clone()), None);
    let out = session.execute(MachineLibraryCommand::ImportMachine {
        source_path: args.input,
        id_override: args.id,
    })?;
    let (imported, persisted_path) = match out {
        MachineLibraryOutcome::MachineImported {
            machine,
            persisted_path,
        } => (*machine, persisted_path),
        _ => return Err("unexpected outcome from ImportMachine".into()),
    };

    if args.json {
        let payload = MachineMutationJson {
            action: "import",
            id: imported.id.clone(),
            path: Some(
                persisted_path
                    .unwrap_or_else(|| user_dir.join(format!("{}.machine.toml", imported.id)))
                    .display()
                    .to_string(),
            ),
            machine: Some(wrap_machine(imported)),
        };
        crate::cli_println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        crate::cli_println!(
            "Imported machine '{}' ('{}', {} tools) into user configuration.",
            imported.id,
            imported.name,
            imported.tools.len()
        );
    }
    Ok(CliExitCode::SUCCESS)
}
