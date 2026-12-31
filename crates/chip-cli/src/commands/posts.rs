//! `chipcutter posts` — Post-processor profile management (`list`, `inspect`, `clone`, `edit`,
//! `delete`, `export`, `import`) plus backward-compatible `list-posts` alias.

use std::path::{Path, PathBuf};

use chip_post::{
    ArcCenterMode, CommentStyle, PostError, PostProfile, PostProfileCommand, PostProfileOutcome,
    PostProfileRef, PostProfileSession, PostProfileSource, PostUnits, ToolChangeMode,
    export_post_profile_to_path, is_builtin_post_id, load_available_post_profiles,
    load_available_post_profiles_in, user_post_profiles_dir,
};
use clap::{Args, Subcommand};
use serde::Serialize;

use crate::io::CliExitCode;

#[derive(Debug, Subcommand)]
pub enum PostCommands {
    /// List all built-in (read-only) and custom user post-processor profiles.
    List(Box<PostsListArgs>),
    /// Inspect full dialect settings for a post profile ID or `.post.toml` file path.
    Inspect(Box<PostsInspectArgs>),
    /// Clone any built-in or custom post profile into mutable user configuration space.
    Clone(Box<PostsCloneArgs>),
    /// Edit a custom user post-processor profile (built-in profiles are strictly read-only).
    Edit(Box<PostsEditArgs>),
    /// Delete a custom user post-processor profile (built-in profiles are strictly read-only).
    Delete(Box<PostsDeleteArgs>),
    /// Export any built-in or custom post profile to a shareable `.post.toml` file.
    Export(Box<PostsExportArgs>),
    /// Validate and import a `.post.toml` file into user configuration space.
    Import(Box<PostsImportArgs>),
}

#[derive(Debug, Args)]
pub struct PostsListArgs {
    /// Override user configuration root directory (stores posts under `<dir>/posts`).
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct PostsInspectArgs {
    /// Post-processor preset ID (e.g. `grbl`, `grblhal_atc`, `linuxcnc`; mutually exclusive with `--file`).
    #[arg(conflicts_with = "file")]
    pub id: Option<String>,
    /// Explicit external `.post.toml` file path to inspect (mutually exclusive with positional `<ID>`).
    #[arg(long, conflicts_with = "id")]
    pub file: Option<PathBuf>,
    /// Override user configuration root directory (searches `<dir>/posts`).
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Optional project directory for project-local custom post-processor precedence.
    #[arg(long)]
    pub project_dir: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct PostsCloneArgs {
    /// Source post profile ID or `.post.toml` path to clone.
    pub source: String,
    /// New custom post profile slug ID (e.g. `my_grbl`).
    pub new_id: String,
    /// Optional human-readable display name for the cloned profile.
    #[arg(long)]
    pub name: Option<String>,
    /// Override user configuration root directory (stores posts under `<dir>/posts`).
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct PostsEditArgs {
    /// Custom post-processor preset ID to edit (built-in IDs are rejected with BuiltInReadOnly; mutually exclusive with `--file`).
    #[arg(conflicts_with = "file")]
    pub id: Option<String>,
    /// Explicit external `.post.toml` file path to edit in place (mutually exclusive with positional `<ID>`).
    #[arg(long, conflicts_with = "id")]
    pub file: Option<PathBuf>,
    /// Replace profile fields from an existing `.post.toml` file before applying field overrides.
    #[arg(long)]
    pub from_file: Option<PathBuf>,
    /// Save the edited post-processor profile to an explicit `.post.toml` file path instead of user config space.
    #[arg(long = "save-file")]
    pub save_file: Option<PathBuf>,
    /// Update display name.
    #[arg(long)]
    pub name: Option<String>,
    /// Update description.
    #[arg(long)]
    pub description: Option<String>,
    /// Update output file extension (e.g. `nc`, `ngc`, `gcode`).
    #[arg(long)]
    pub extension: Option<String>,
    /// Update output units (`mm` or `in`).
    #[arg(long)]
    pub units: Option<String>,
    /// Update coordinate decimal places.
    #[arg(long)]
    pub coord_decimals: Option<usize>,
    /// Update feedrate decimal places.
    #[arg(long)]
    pub feed_decimals: Option<usize>,
    /// Update comment syntax (`parentheses` or `semicolon`).
    #[arg(long)]
    pub comment_style: Option<String>,
    /// Update arc center mode (`incremental_ijk`, `absolute_ijk`, or `radius`).
    #[arg(long)]
    pub arc_mode: Option<String>,
    /// Update tool change mode (`m6`, `split_files_by_tool`, or `ignore_if_single_tool`).
    #[arg(long)]
    pub tool_change_mode: Option<String>,
    /// Update whether canned drill cycles are expanded to G0/G1 moves (`true` or `false`).
    #[arg(long)]
    pub expand_drill_cycles: Option<bool>,
    /// Update assumed rapid traverse rate (`mm/min`).
    #[arg(long)]
    pub rapid_rate: Option<f64>,
    /// Update assumed axis acceleration (`mm/s^2`).
    #[arg(long)]
    pub accel: Option<f64>,
    /// Update assumed tool change duration (`sec`).
    #[arg(long)]
    pub tool_change_time: Option<f64>,
    /// Update maximum G-code line length (`0` clears limit).
    #[arg(long)]
    pub max_line_length: Option<usize>,
    /// Override user configuration root directory (stores posts under `<dir>/posts`).
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct PostsDeleteArgs {
    /// Custom post-processor profile ID to delete (built-in IDs are rejected with BuiltInReadOnly).
    pub id: String,
    /// Override user configuration root directory (deletes from `<dir>/posts`).
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct PostsExportArgs {
    /// Post-processor profile ID or `.post.toml` path to export.
    pub id: String,
    /// Destination `.post.toml` output path.
    #[arg(short, long)]
    pub output: PathBuf,
    /// Override user configuration root directory (searches `<dir>/posts`).
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct PostsImportArgs {
    /// Input `.post.toml` file path to validate and import.
    pub input: PathBuf,
    /// Override user configuration root directory (imports into `<dir>/posts`).
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Serialize)]
struct PostProfileJson {
    is_builtin: bool,
    source: &'static str,
    #[serde(flatten)]
    profile: PostProfile,
}

#[derive(Debug, Serialize)]
struct PostMutationJson {
    action: &'static str,
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    profile: Option<PostProfileJson>,
}

fn source_slug(src: PostProfileSource) -> &'static str {
    match src {
        PostProfileSource::BuiltIn => "built_in",
        PostProfileSource::UserConfig => "user_config",
        PostProfileSource::ProjectOrBundle => "project_or_bundle",
        PostProfileSource::ExplicitFile => "explicit_file",
    }
}

fn wrap_profile(profile: PostProfile) -> PostProfileJson {
    let is_builtin = profile.is_builtin;
    let source = source_slug(profile.source);
    PostProfileJson {
        is_builtin,
        source,
        profile,
    }
}

fn resolve_posts_user_dir(config_dir: Option<&Path>) -> Result<PathBuf, PostError> {
    if let Some(root) = config_dir {
        Ok(root.join("posts"))
    } else {
        user_post_profiles_dir().ok_or(PostError::NoUserConfigDir)
    }
}

fn resolve_post_in(id_or_path: &str, user_dir: Option<&Path>) -> Result<PostProfile, PostError> {
    let candidate = Path::new(id_or_path);
    if candidate.is_file() {
        let mut prof = PostProfile::load_from_path(candidate)?;
        prof.is_builtin = false;
        prof.source = PostProfileSource::ExplicitFile;
        return Ok(prof);
    }
    let available = load_available_post_profiles_in(user_dir, None);
    available
        .into_iter()
        .find(|p| p.id.eq_ignore_ascii_case(id_or_path))
        .ok_or_else(|| PostError::UnknownProfile {
            id_or_path: id_or_path.to_string(),
        })
}

fn parse_post_units(raw: &str) -> Result<PostUnits, Box<dyn std::error::Error>> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "mm" | "millimeter" | "millimeters" => Ok(PostUnits::Mm),
        "in" | "inch" | "inches" => Ok(PostUnits::Inch),
        other => Err(format!("invalid --units '{other}': expected 'mm' or 'in'").into()),
    }
}

fn parse_comment_style(raw: &str) -> Result<CommentStyle, Box<dyn std::error::Error>> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "parentheses" | "paren" | "()" => Ok(CommentStyle::Parentheses),
        "semicolon" | "semi" | ";" => Ok(CommentStyle::Semicolon),
        other => Err(format!(
            "invalid --comment-style '{other}': expected 'parentheses' or 'semicolon'"
        )
        .into()),
    }
}

fn parse_arc_mode(raw: &str) -> Result<ArcCenterMode, Box<dyn std::error::Error>> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "incremental_ijk" | "incremental" | "ijk" => Ok(ArcCenterMode::IncrementalIjk),
        "absolute_ijk" | "absolute" => Ok(ArcCenterMode::AbsoluteIjk),
        "radius" | "r" => Ok(ArcCenterMode::Radius),
        other => Err(format!(
            "invalid --arc-mode '{other}': expected 'incremental_ijk', 'absolute_ijk', or 'radius'"
        )
        .into()),
    }
}

fn parse_tool_change_mode(raw: &str) -> Result<ToolChangeMode, Box<dyn std::error::Error>> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "m6" => Ok(ToolChangeMode::M6),
        "split_files_by_tool" | "split" => Ok(ToolChangeMode::SplitFilesByTool),
        "ignore_if_single_tool" | "ignore_single" => Ok(ToolChangeMode::IgnoreIfSingleTool),
        other => Err(format!(
            "invalid --tool-change-mode '{other}': expected 'm6', 'split_files_by_tool', or 'ignore_if_single_tool'"
        )
        .into()),
    }
}

#[inline(never)]
pub fn run_list_posts_alias() -> Result<CliExitCode, Box<dyn std::error::Error>> {
    for profile in load_available_post_profiles(None) {
        crate::cli_println!("{}\t{} (.{})", profile.id, profile.name, profile.extension);
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_posts_list(args: PostsListArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let user_dir = args
        .config_dir
        .as_deref()
        .map(|d| d.join("posts"))
        .or_else(user_post_profiles_dir);
    let profiles = load_available_post_profiles_in(user_dir.as_deref(), None);

    if args.json {
        let wrapped: Vec<PostProfileJson> = profiles.into_iter().map(wrap_profile).collect();
        crate::cli_println!("{}", serde_json::to_string_pretty(&wrapped)?);
    } else {
        crate::cli_println!(
            "{:<20} {:<10} {:<6} {:<6} {:<20} Name",
            "ID",
            "Source",
            "Ext",
            "Units",
            "Tool Change"
        );
        for p in &profiles {
            let src = if p.is_builtin { "built-in" } else { "custom" };
            crate::cli_println!(
                "{:<20} {:<10} .{:<5} {:<6} {:<20} {}",
                p.id,
                src,
                p.extension,
                p.units.unit_suffix(),
                p.tool_change_mode.label(),
                p.name
            );
        }
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_posts_inspect(
    args: PostsInspectArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let user_dir = args
        .config_dir
        .as_deref()
        .map(|d| d.join("posts"))
        .or_else(user_post_profiles_dir);
    let p = match (args.id.as_deref(), args.file.as_deref()) {
        (Some(id), Some(file)) => {
            return Err(Box::new(
                chip_post::ProfileRefError::AmbiguousPostReference {
                    context: "posts inspect".to_string(),
                    preset_id: id.to_string(),
                    file_path: file.display().to_string(),
                },
            ));
        }
        (Some(id), None) => {
            let pref = PostProfileRef::preset_id(id)?;
            let available =
                load_available_post_profiles_in(user_dir.as_deref(), args.project_dir.as_deref());
            available
                .into_iter()
                .find(|p| p.id.eq_ignore_ascii_case(pref.as_str()))
                .ok_or_else(|| PostError::UnknownProfile {
                    id_or_path: pref.as_str().to_string(),
                })?
        }
        (None, Some(file)) => {
            let _ = PostProfileRef::explicit_file_arg(file.to_string_lossy())?;
            let mut prof = PostProfile::load_from_path(file)?;
            prof.is_builtin = false;
            prof.source = PostProfileSource::ExplicitFile;
            prof
        }
        (None, None) => {
            return Err("either a post preset <ID> or --file <PATH> is required".into());
        }
    };

    if args.json {
        crate::cli_println!("{}", serde_json::to_string_pretty(&wrap_profile(p))?);
    } else {
        crate::cli_println!("=== Post-Processor Profile: '{}' ({}) ===", p.name, p.id);
        crate::cli_println!(
            "Source:       {}",
            if p.is_builtin {
                "built-in (read-only; clone to customize)"
            } else {
                source_slug(p.source)
            }
        );
        if !p.description.is_empty() {
            crate::cli_println!("Description:  {}", p.description);
        }
        crate::cli_println!(
            "Format:       .{} | Units: {} ({}) | Decimals: coord={} feed={} spindle={}",
            p.extension,
            p.units.unit_suffix(),
            p.units.g_code(),
            p.coord_decimals,
            p.feed_decimals,
            p.spindle_decimals
        );
        crate::cli_println!(
            "Dialect:      Comments={} | Arcs={} (max {:.1} deg) | ToolChange={} | ExpandDrill={}",
            p.comment_style.label(),
            p.arc_center_mode.label(),
            p.max_arc_sweep_deg,
            p.tool_change_mode.label(),
            if p.expand_drill_cycles { "yes" } else { "no" }
        );
        crate::cli_println!(
            "Kinematics:   Rapid={:.0} mm/min | Accel={:.0} mm/s^2 | ToolChange={:.1}s",
            p.rapid_rate_mm_min,
            p.accel_mm_s2,
            p.tool_change_time_sec
        );
        if p.rotary.enabled {
            crate::cli_println!(
                "4th-Axis:     {}-Axis | G93={} | MaxRotaryFeed={:.0} deg/min",
                p.rotary.axis_letter,
                if p.rotary.supports_g93_inverse_time {
                    "yes"
                } else {
                    "no"
                },
                p.rotary.max_rotary_feed_deg_min
            );
        }
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_posts_clone(args: PostsCloneArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let user_dir = resolve_posts_user_dir(args.config_dir.as_deref())?;
    let mut session = PostProfileSession::load(Some(user_dir.clone()), None);
    let source_path = Path::new(&args.source);
    let (source_id_label, cloned, saved) = if source_path.is_file() {
        let mut loaded = PostProfile::load_from_path(source_path)?;
        let src_id = loaded.id.clone();
        loaded.id = args.new_id;
        if let Some(name) = args.name {
            loaded.name = name;
        } else {
            loaded.name = format!("{} (Custom)", loaded.name);
        }
        loaded.is_builtin = false;
        loaded.source = PostProfileSource::UserConfig;
        let out = session.execute(PostProfileCommand::SaveUserPostProfile {
            profile: Box::new(loaded),
        })?;
        match out {
            PostProfileOutcome::ProfileSaved {
                profile,
                persisted_path,
                ..
            } => (src_id, *profile, persisted_path.unwrap_or(user_dir)),
            _ => return Err("unexpected outcome from SaveUserPostProfile".into()),
        }
    } else {
        let out = session.execute(PostProfileCommand::ClonePostProfile {
            source_id: args.source,
            new_id: Some(args.new_id),
            new_name: args.name,
        })?;
        match out {
            PostProfileOutcome::ProfileCloned {
                source_id,
                profile,
                persisted_path,
            } => (source_id, *profile, persisted_path.unwrap_or(user_dir)),
            _ => return Err("unexpected outcome from ClonePostProfile".into()),
        }
    };

    if args.json {
        let payload = PostMutationJson {
            action: "clone",
            id: cloned.id.clone(),
            path: Some(saved.display().to_string()),
            profile: Some(wrap_profile(cloned)),
        };
        crate::cli_println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        crate::cli_println!(
            "Cloned post profile '{}' -> '{}' to {}",
            source_id_label,
            cloned.id,
            saved.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_posts_edit(args: PostsEditArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let user_dir = resolve_posts_user_dir(args.config_dir.as_deref())?;
    let mut session = PostProfileSession::load(Some(user_dir.clone()), None);
    let (mut profile, editing_file_path) = match (args.id.as_deref(), args.file.as_deref()) {
        (Some(id), Some(file)) => {
            return Err(Box::new(
                chip_post::ProfileRefError::AmbiguousPostReference {
                    context: "posts edit".to_string(),
                    preset_id: id.to_string(),
                    file_path: file.display().to_string(),
                },
            ));
        }
        (Some(id), None) => {
            let pref = PostProfileRef::preset_id(id)?;
            if is_builtin_post_id(pref.as_str()) {
                return Err(Box::new(PostError::BuiltInReadOnly {
                    id: pref.as_str().to_string(),
                }));
            }
            let available = load_available_post_profiles_in(Some(&user_dir), None);
            let loaded = available
                .into_iter()
                .find(|p| p.id.eq_ignore_ascii_case(pref.as_str()))
                .ok_or_else(|| PostError::UnknownProfile {
                    id_or_path: pref.as_str().to_string(),
                })?;
            if loaded.is_builtin {
                return Err(Box::new(PostError::BuiltInReadOnly { id: loaded.id }));
            }
            (loaded, None)
        }
        (None, Some(file)) => {
            let _ = PostProfileRef::explicit_file_arg(file.to_string_lossy())?;
            let mut loaded = PostProfile::load_from_path(file)?;
            loaded.is_builtin = false;
            loaded.source = PostProfileSource::ExplicitFile;
            (loaded, Some(file.to_path_buf()))
        }
        (None, None) => {
            return Err("either a custom post preset <ID> or --file <PATH> is required".into());
        }
    };

    if let Some(from_file) = &args.from_file {
        let mut replacement = PostProfile::load_from_path(from_file)?;
        replacement.id = profile.id.clone();
        replacement.is_builtin = false;
        replacement.source = PostProfileSource::UserConfig;
        profile = replacement;
    }

    if let Some(name) = args.name {
        profile.name = name;
    }
    if let Some(desc) = args.description {
        profile.description = desc;
    }
    if let Some(ext) = args.extension {
        profile.extension = ext.trim_start_matches('.').to_string();
    }
    if let Some(units_raw) = args.units {
        profile.units = parse_post_units(&units_raw)?;
    }
    if let Some(cd) = args.coord_decimals {
        profile.coord_decimals = cd;
    }
    if let Some(fd) = args.feed_decimals {
        profile.feed_decimals = fd;
    }
    if let Some(cs_raw) = args.comment_style {
        profile.comment_style = parse_comment_style(&cs_raw)?;
    }
    if let Some(am_raw) = args.arc_mode {
        profile.arc_center_mode = parse_arc_mode(&am_raw)?;
    }
    if let Some(tc_raw) = args.tool_change_mode {
        profile.tool_change_mode = parse_tool_change_mode(&tc_raw)?;
    }
    if let Some(expand) = args.expand_drill_cycles {
        profile.expand_drill_cycles = expand;
    }
    if let Some(rapid) = args.rapid_rate {
        if !rapid.is_finite() || rapid <= 0.0 {
            return Err("invalid --rapid-rate: must be finite and > 0".into());
        }
        profile.rapid_rate_mm_min = rapid;
    }
    if let Some(accel) = args.accel {
        if !accel.is_finite() || accel <= 0.0 {
            return Err("invalid --accel: must be finite and > 0".into());
        }
        profile.accel_mm_s2 = accel;
    }
    if let Some(tct) = args.tool_change_time {
        if !tct.is_finite() || tct < 0.0 {
            return Err("invalid --tool-change-time: must be finite and >= 0".into());
        }
        profile.tool_change_time_sec = tct;
    }
    if let Some(max_len) = args.max_line_length {
        profile.max_line_length = (max_len > 0).then_some(max_len);
    }

    profile.is_builtin = false;
    let target_file = args.save_file.or(editing_file_path);
    let (profile, saved) = if let Some(dest_file) = target_file {
        profile.source = PostProfileSource::ExplicitFile;
        let out = session.execute(PostProfileCommand::SavePostProfileToFile {
            profile: Box::new(profile),
            target_path: dest_file,
        })?;
        match out {
            PostProfileOutcome::ProfileSavedToFile {
                profile,
                target_path,
            } => (*profile, target_path),
            _ => return Err("unexpected outcome from SavePostProfileToFile".into()),
        }
    } else {
        profile.source = PostProfileSource::UserConfig;
        let out = session.execute(PostProfileCommand::SaveUserPostProfile {
            profile: Box::new(profile),
        })?;
        match out {
            PostProfileOutcome::ProfileSaved {
                profile,
                persisted_path,
                ..
            } => (*profile, persisted_path.unwrap_or(user_dir)),
            _ => return Err("unexpected outcome from SaveUserPostProfile".into()),
        }
    };

    if args.json {
        let payload = PostMutationJson {
            action: "edit",
            id: profile.id.clone(),
            path: Some(saved.display().to_string()),
            profile: Some(wrap_profile(profile)),
        };
        crate::cli_println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        crate::cli_println!(
            "Updated post profile '{}' at {}",
            profile.id,
            saved.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_posts_delete(args: PostsDeleteArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let user_dir = resolve_posts_user_dir(args.config_dir.as_deref())?;
    let mut session = PostProfileSession::load(Some(user_dir), None);
    let _ = session.execute(PostProfileCommand::DeleteUserPostProfile {
        id: args.id.clone(),
    })?;

    if args.json {
        let payload = PostMutationJson {
            action: "delete",
            id: args.id,
            path: None,
            profile: None,
        };
        crate::cli_println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        crate::cli_println!("Deleted custom post profile '{}'.", args.id);
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_posts_export(args: PostsExportArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let user_dir = args
        .config_dir
        .as_deref()
        .map(|d| d.join("posts"))
        .or_else(user_post_profiles_dir);
    let profile = resolve_post_in(&args.id, user_dir.as_deref())?;
    export_post_profile_to_path(&profile, &args.output)?;

    if args.json {
        let payload = PostMutationJson {
            action: "export",
            id: profile.id.clone(),
            path: Some(args.output.display().to_string()),
            profile: Some(wrap_profile(profile)),
        };
        crate::cli_println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        crate::cli_println!(
            "Exported post profile '{}' to {}",
            profile.id,
            args.output.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_posts_import(args: PostsImportArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let user_dir = resolve_posts_user_dir(args.config_dir.as_deref())?;
    let mut session = PostProfileSession::load(Some(user_dir.clone()), None);
    let out = session.execute(PostProfileCommand::ImportPostProfile {
        source_path: args.input,
    })?;
    let (imported, persisted_path) = match out {
        PostProfileOutcome::ProfileImported {
            profile,
            persisted_path,
        } => (*profile, persisted_path),
        _ => return Err("unexpected outcome from ImportPostProfile".into()),
    };

    if args.json {
        let payload = PostMutationJson {
            action: "import",
            id: imported.id.clone(),
            path: Some(
                persisted_path
                    .unwrap_or_else(|| user_dir.join(format!("{}.post.toml", imported.id)))
                    .display()
                    .to_string(),
            ),
            profile: Some(wrap_profile(imported)),
        };
        crate::cli_println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        crate::cli_println!(
            "Imported post profile '{}' ('{}') into user configuration.",
            imported.id,
            imported.name
        );
    }
    Ok(CliExitCode::SUCCESS)
}
