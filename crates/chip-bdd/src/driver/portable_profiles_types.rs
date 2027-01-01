//! Driver-neutral request and observation DTOs for machine preamble/postamble overrides,
//! post-switch divergence handling, unambiguous portable profile references, precedence,
//! and transitive `.chipz` archive packing/unpacking.

use std::path::PathBuf;

use chip_post::PostOutputFile;
use chip_project::{PreambleSource, ProjectDocument};

use crate::steps::params::{
    AmbiguousProfileRefSurface, MissingExternalProfileKind, PreambleDivergencePolicy,
    ProfileRefBoundaryFault,
};

/// Observation from inspecting a machine definition's effective preamble and postamble.
#[derive(Debug, Clone, Default)]
pub struct MachinePreambleInspectObs {
    pub machine_id: String,
    pub default_post_profile: String,
    pub program_header: Vec<String>,
    pub program_footer: Vec<String>,
    pub preamble_source: Option<PreambleSource>,
}

/// Observation from updating, resetting, or attempting to mutate a machine's preamble/postamble.
#[derive(Debug, Clone, Default)]
pub struct MachinePreambleMutationObs {
    pub rejected_builtin_read_only: bool,
    pub error_message: String,
    pub inspect_after: Option<MachinePreambleInspectObs>,
}

/// Observation from switching a custom machine's default post-processor with or without policy.
#[derive(Debug, Clone, Default)]
pub struct MachinePostSwitchObs {
    pub confirmation_required: bool,
    pub error_message: String,
    pub resulting_default_post: String,
    pub effective_header: Vec<String>,
    pub effective_footer: Vec<String>,
    pub preamble_source: Option<PreambleSource>,
}

/// Observation from loading/posting a project linked to portable machine/post files.
#[derive(Debug, Clone, Default)]
pub struct PortablePostObs {
    pub resolved_machine_id: String,
    pub resolved_machine_name: String,
    pub posted_files: Vec<PostOutputFile>,
}

/// Observation from probing an invalid, ambiguous, or missing profile reference.
#[derive(Debug, Clone, Default)]
pub struct ProfileRefRejectObs {
    pub rejected: bool,
    pub error_code: String,
    pub error_message: String,
}

/// Observation from verifying `ProjectOrBundle > UserConfig > BuiltIn` profile precedence.
#[derive(Debug, Clone, Default)]
pub struct ProfilePrecedenceObs {
    pub resolved_custom_coord_decimals: usize,
    pub resolved_custom_name: String,
    pub builtin_grbl_is_builtin: bool,
    pub builtin_grbl_coord_decimals: usize,
    pub builtin_machine_is_builtin: bool,
    pub builtin_machine_x_travel_mm: f64,
}

/// Observation from packing a portable project into a `.chipz` archive.
#[derive(Debug, Clone, Default)]
pub struct ChipzPackObs {
    pub archive_entries: Vec<String>,
    pub custom_machine_files: Vec<String>,
    pub custom_post_files: Vec<String>,
    pub custom_tool_files: Vec<String>,
}

/// Observation from loading or unpacking a portable project linked to an external `.tools.toml`.
#[derive(Debug, Clone, Default)]
pub struct PortableToolsLoadObs {
    pub tools_file: Option<String>,
    pub resolved_tool_ids: Vec<String>,
    pub embedded_tool_ids: Vec<String>,
}

/// Observation from unpacking a `.chipz` archive into an isolated directory and posting G-code.
#[derive(Debug, Clone, Default)]
pub struct ChipzUnpackPostObs {
    pub unpacked_machine_file: Option<String>,
    pub unpacked_post_file: Option<String>,
    pub resolved_machine_id: String,
    pub resolved_post_id: String,
    pub posted_files: Vec<PostOutputFile>,
}

/// Observation from attempting to unpack a tampered `.chipz` archive with zip-slip traversal.
#[derive(Debug, Clone, Default)]
pub struct ChipzUnsafeUnpackObs {
    pub rejected_unsafe_path: bool,
    pub error_message: String,
}

/// Driver-neutral action request for `behavior/post/machine_preamble_and_portable_profile_refs.feature`.
#[derive(Debug, Clone)]
pub enum PortableProfilesRequest {
    InspectMachinePreamble {
        config_root: PathBuf,
        project_dir: Option<PathBuf>,
        machine_id: String,
    },
    SetMachinePreamble {
        config_root: PathBuf,
        machine_id: String,
        header: Option<Vec<String>>,
        footer: Option<Vec<String>>,
    },
    SwitchMachineDefaultPost {
        config_root: PathBuf,
        machine_id: String,
        target_post_id: String,
        policy: Option<PreambleDivergencePolicy>,
    },
    PostCustomMachineSetup {
        config_root: PathBuf,
        project: Box<ProjectDocument>,
        setup_idx: usize,
        explicit_override_post_id: Option<String>,
    },
    LoadAndPostPortableDir {
        project_path: PathBuf,
        setup_idx: usize,
    },
    ProbeAmbiguousSurface {
        surface: AmbiguousProfileRefSurface,
        work_dir: PathBuf,
        payload_path: Option<PathBuf>,
    },
    ProbeBoundaryFault {
        fault: ProfileRefBoundaryFault,
        payload_path: PathBuf,
    },
    ProbeMissingExternalProfile {
        kind: MissingExternalProfileKind,
        project_path: PathBuf,
    },
    CheckProfilePrecedence {
        config_root: PathBuf,
        project_dir: PathBuf,
        custom_post_id: String,
    },
    PackPortableChipz {
        project_path: PathBuf,
        archive_path: PathBuf,
    },
    UnpackChipzAndPost {
        archive_path: PathBuf,
        extract_dir: PathBuf,
        setup_idx: usize,
    },
    AttemptUnpackTamperedChipz {
        archive_path: PathBuf,
        extract_dir: PathBuf,
    },
    LoadPortableToolsProject {
        project_path: PathBuf,
    },
    ValidatePortableToolsRef {
        project_path: PathBuf,
    },
    UnpackChipzAndInspectTools {
        archive_path: PathBuf,
        extract_dir: PathBuf,
    },
}

/// Structured outcome returned by [`crate::driver::BddDriver::portable_profiles_execute`].
#[derive(Debug, Clone)]
pub enum PortableProfilesOutcome {
    MachineInspect(MachinePreambleInspectObs),
    MachineMutation(MachinePreambleMutationObs),
    MachinePostSwitch(MachinePostSwitchObs),
    PortablePost(PortablePostObs),
    RefReject(ProfileRefRejectObs),
    Precedence(ProfilePrecedenceObs),
    ChipzPack(ChipzPackObs),
    ChipzUnpackPost(ChipzUnpackPostObs),
    ChipzUnsafeUnpack(ChipzUnsafeUnpackObs),
    PortableToolsLoaded(PortableToolsLoadObs),
}

/// Maps BDD [`PreambleDivergencePolicy`] to domain [`chip_machines::PostSwitchGCodePolicy`].
#[must_use]
pub fn to_domain_policy(policy: PreambleDivergencePolicy) -> chip_machines::PostSwitchGCodePolicy {
    match policy {
        PreambleDivergencePolicy::Keep => chip_machines::PostSwitchGCodePolicy::Keep,
        PreambleDivergencePolicy::Overwrite => chip_machines::PostSwitchGCodePolicy::Overwrite,
    }
}

/// Parses a serialized `preamble_source` label (`"inherited_from_post"` / `"custom_override"`).
#[must_use]
pub fn parse_preamble_source(raw: Option<&str>) -> Option<PreambleSource> {
    match raw? {
        "inherited_from_post" | "inherited-from-post" => Some(PreambleSource::InheritedFromPost),
        "custom_override" | "custom-override" => Some(PreambleSource::CustomOverride),
        _ => None,
    }
}

/// Classifies an error string from any driver surface into a canonical profile-reference error code.
#[must_use]
pub fn classify_profile_ref_error(msg: &str) -> String {
    let lower = msg.to_ascii_lowercase();
    if lower.contains("ambiguous")
        || lower.contains("cannot be used with")
        || lower.contains("mutually exclusive")
        || lower.contains("not both")
    {
        return "ambiguous-profile-reference".to_string();
    }
    if lower.contains("preset id")
        && (lower.contains("path")
            || lower.contains("separator")
            || lower.contains("extension")
            || lower.contains("must be a preset"))
    {
        return "path-in-preset-id".to_string();
    }
    if lower.contains("parent directory traversal")
        || lower.contains("escapes")
        || lower.contains("unsafe archive")
        || lower.contains("unsafe entry")
        || lower.contains("zip-slip")
    {
        return "parent-traversal-in-file-ref".to_string();
    }
    if lower.contains(".post.toml")
        && (lower.contains("must end with")
            || lower.contains("invalid")
            || lower.contains("wrong")
            || lower.contains("extension"))
    {
        return "wrong-extension-in-post-file".to_string();
    }
    if lower.contains(".machine.toml")
        && (lower.contains("must end with")
            || lower.contains("invalid")
            || lower.contains("wrong")
            || lower.contains("extension"))
    {
        return "wrong-extension-in-machine-file".to_string();
    }
    if lower.contains("not found")
        || lower.contains("no such file")
        || lower.contains("does not exist")
        || lower.contains("missing")
        || lower.contains("failed to read")
    {
        return "missing-external-profile-file".to_string();
    }
    "other-error".to_string()
}

/// Lists all entry names inside a `.chipz` ZIP archive deterministically.
pub fn list_zip_entries(archive_path: &std::path::Path) -> Result<Vec<String>, String> {
    chip_project::list_chipz_entry_names(archive_path).map_err(|e| e.to_string())
}

/// Reads emitted `.nc`/`.ngc`/`.gcode`/`.tap`/`.cnc` G-code files written to `output_dir`.
pub fn read_posted_gcode_files_in_dir(
    output_dir: &std::path::Path,
) -> Result<Vec<PostOutputFile>, String> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(output_dir)
        .map_err(|e| format!("read output dir '{}': {e}", output_dir.display()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension().and_then(|e| e.to_str()).is_some_and(|ext| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "nc" | "ngc" | "tap" | "gcode" | "cnc"
                    )
                })
        })
        .collect();
    paths.sort();
    let mut files = Vec::with_capacity(paths.len());
    for path in paths {
        let content = std::fs::read_to_string(&path)
            .map_err(|e| format!("read '{}': {e}", path.display()))?;
        let filename = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("program.nc")
            .to_string();
        let line_count = content.lines().count();
        let max_line_chars = content.lines().map(str::len).max().unwrap_or(0);
        files.push(PostOutputFile {
            filename,
            content,
            tool_numbers: Vec::new(),
            operation_names: Vec::new(),
            est_time_sec: 0.0,
            line_count,
            max_line_chars,
            warnings: Vec::new(),
        });
    }
    Ok(files)
}
