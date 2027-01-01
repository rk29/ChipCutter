//! CLI driver handlers (`chipcutter`) for machine preamble/postamble overrides, divergence
//! policies, unambiguous portable profile references, precedence, and transitive `.chipz`
//! pack/unpack. Each helper stays strictly within the per-function driver call fanout ceiling.

use std::path::Path;

use chip_project::ProjectDocument;
use serde_json::Value;

use crate::{
    driver::{
        DriverKind,
        cli::{CliDriver, parse_cli_json, run_cli, run_cli_ok},
        not_applicable,
        portable_profiles_types::{
            ChipzPackObs, ChipzUnpackPostObs, ChipzUnsafeUnpackObs, MachinePostSwitchObs,
            MachinePreambleInspectObs, MachinePreambleMutationObs, PortablePostObs,
            PortableProfilesOutcome, PortableProfilesRequest, PortableToolsLoadObs,
            ProfilePrecedenceObs, ProfileRefRejectObs, classify_profile_ref_error,
            list_zip_entries, parse_preamble_source, read_posted_gcode_files_in_dir,
        },
    },
    registry::StepError,
    steps::params::{
        AmbiguousProfileRefSurface, MissingExternalProfileKind, PreambleDivergencePolicy,
        ProfileRefBoundaryFault,
    },
};

impl CliDriver {
    pub(super) fn portable_profiles_execute_impl(
        &mut self,
        req: PortableProfilesRequest,
    ) -> Result<PortableProfilesOutcome, StepError> {
        match req {
            PortableProfilesRequest::InspectMachinePreamble {
                config_root,
                project_dir,
                machine_id,
            } => Ok(PortableProfilesOutcome::MachineInspect(
                cli_inspect_machine(&config_root, project_dir.as_deref(), &machine_id)?,
            )),
            PortableProfilesRequest::SetMachinePreamble {
                config_root,
                machine_id,
                header,
                footer,
            } => Ok(PortableProfilesOutcome::MachineMutation(
                cli_set_machine_preamble(&config_root, &machine_id, header, footer)?,
            )),
            PortableProfilesRequest::SwitchMachineDefaultPost {
                config_root,
                machine_id,
                target_post_id,
                policy,
            } => Ok(PortableProfilesOutcome::MachinePostSwitch(
                cli_switch_machine_post(&config_root, &machine_id, &target_post_id, policy)?,
            )),
            PortableProfilesRequest::PostCustomMachineSetup {
                config_root,
                project,
                explicit_override_post_id,
                ..
            } => {
                let dir = self.alloc_workspace("bdd_cli_custom_mach_post")?;
                Ok(PortableProfilesOutcome::PortablePost(
                    cli_post_custom_setup(
                        &dir,
                        &config_root,
                        &project,
                        explicit_override_post_id.as_deref(),
                    )?,
                ))
            }
            PortableProfilesRequest::LoadAndPostPortableDir { project_path, .. } => {
                let out_dir = self.alloc_workspace("bdd_cli_portable_post")?;
                Ok(PortableProfilesOutcome::PortablePost(
                    cli_load_and_post_portable(&project_path, &out_dir)?,
                ))
            }
            PortableProfilesRequest::ProbeAmbiguousSurface {
                surface,
                work_dir,
                payload_path,
            } => cli_probe_ambiguous(surface, &work_dir, payload_path.as_deref()),
            PortableProfilesRequest::ProbeBoundaryFault {
                fault,
                payload_path,
            } => Ok(PortableProfilesOutcome::RefReject(
                cli_probe_boundary_fault(fault, &payload_path),
            )),
            PortableProfilesRequest::ProbeMissingExternalProfile { kind, project_path } => {
                let out_dir = self.alloc_workspace("bdd_cli_missing_prof")?;
                Ok(PortableProfilesOutcome::RefReject(cli_probe_missing(
                    kind,
                    &project_path,
                    &out_dir,
                )))
            }
            PortableProfilesRequest::CheckProfilePrecedence {
                config_root,
                project_dir,
                custom_post_id,
            } => Ok(PortableProfilesOutcome::Precedence(cli_check_precedence(
                &config_root,
                &project_dir,
                &custom_post_id,
            )?)),
            PortableProfilesRequest::PackPortableChipz {
                project_path,
                archive_path,
            } => Ok(PortableProfilesOutcome::ChipzPack(cli_pack_portable(
                &project_path,
                &archive_path,
            )?)),
            PortableProfilesRequest::UnpackChipzAndPost {
                archive_path,
                extract_dir,
                ..
            } => {
                let out_dir = self.alloc_workspace("bdd_cli_unpacked_post")?;
                Ok(PortableProfilesOutcome::ChipzUnpackPost(
                    cli_unpack_and_post(&archive_path, &extract_dir, &out_dir)?,
                ))
            }
            PortableProfilesRequest::AttemptUnpackTamperedChipz {
                archive_path,
                extract_dir,
            } => Ok(PortableProfilesOutcome::ChipzUnsafeUnpack(
                cli_attempt_unpack_tampered(&archive_path, &extract_dir),
            )),
            PortableProfilesRequest::LoadPortableToolsProject { project_path } => {
                Ok(PortableProfilesOutcome::PortableToolsLoaded(
                    cli_load_portable_tools(&project_path)?,
                ))
            }
            PortableProfilesRequest::ValidatePortableToolsRef { project_path } => Ok(
                PortableProfilesOutcome::RefReject(cli_validate_portable_tools(&project_path)),
            ),
            PortableProfilesRequest::UnpackChipzAndInspectTools {
                archive_path,
                extract_dir,
            } => Ok(PortableProfilesOutcome::PortableToolsLoaded(
                cli_unpack_and_inspect_tools(&archive_path, &extract_dir)?,
            )),
        }
    }
}

fn json_string_vec(val: &Value, key: &str) -> Vec<String> {
    val.get(key)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn cli_inspect_machine(
    config_root: &Path,
    project_dir: Option<&Path>,
    machine_id: &str,
) -> Result<MachinePreambleInspectObs, StepError> {
    let cfg = config_root.to_string_lossy();
    let mut args = cli_args!("machines" "inspect" machine_id "--config-dir" cfg "--json");
    if let Some(pdir) = project_dir {
        push_args!(args; "--project-dir" (pdir.to_string_lossy()));
    }
    let out = run_cli_ok(&args, "machines inspect --json")?;
    let val: Value = parse_cli_json(&out, "machines inspect --json")?;
    Ok(MachinePreambleInspectObs {
        machine_id: val["id"].as_str().unwrap_or(machine_id).to_string(),
        default_post_profile: val["default_post_profile"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        program_header: json_string_vec(&val, "effective_program_header"),
        program_footer: json_string_vec(&val, "effective_program_footer"),
        preamble_source: parse_preamble_source(val["preamble_source"].as_str()),
    })
}

fn cli_set_machine_preamble(
    config_root: &Path,
    machine_id: &str,
    header: Option<Vec<String>>,
    footer: Option<Vec<String>>,
) -> Result<MachinePreambleMutationObs, StepError> {
    let cfg = config_root.to_string_lossy();
    let mut args = cli_args!("machines" "edit" machine_id "--config-dir" cfg "--json");
    match header {
        Some(lines) => {
            for line in lines {
                push_args!(args; "--preamble" line);
            }
        }
        None => args.push("--clear-preamble".to_string()),
    }
    match footer {
        Some(lines) => {
            for line in lines {
                push_args!(args; "--postamble" line);
            }
        }
        None => args.push("--clear-postamble".to_string()),
    }
    let out = run_cli(&args);
    if out.success() {
        let inspect = cli_inspect_machine(config_root, None, machine_id)?;
        Ok(MachinePreambleMutationObs {
            rejected_builtin_read_only: false,
            error_message: String::new(),
            inspect_after: Some(inspect),
        })
    } else {
        let msg = format!("{}{}", out.stderr, out.stdout);
        let lower = msg.to_ascii_lowercase();
        Ok(MachinePreambleMutationObs {
            rejected_builtin_read_only: lower.contains("read-only") || lower.contains("built-in"),
            error_message: msg,
            inspect_after: None,
        })
    }
}

fn cli_switch_machine_post(
    config_root: &Path,
    machine_id: &str,
    target_post_id: &str,
    policy: Option<PreambleDivergencePolicy>,
) -> Result<MachinePostSwitchObs, StepError> {
    let cfg = config_root.to_string_lossy();
    let policy_str = match policy {
        None => "error",
        Some(PreambleDivergencePolicy::Keep) => "keep",
        Some(PreambleDivergencePolicy::Overwrite) => "overwrite",
    };
    let args = cli_args!(
        "machines" "edit" machine_id
        "--default-post" target_post_id
        "--on-preamble-divergence" policy_str
        "--config-dir" cfg
        "--json"
    );
    let out = run_cli(&args);
    let (confirmation_required, error_message) = if out.success() {
        (false, String::new())
    } else {
        let msg = format!("{}{}", out.stderr, out.stdout);
        let lower = msg.to_ascii_lowercase();
        (
            lower.contains("diverge")
                || lower.contains("preamble")
                || lower.contains("on-preamble-divergence"),
            msg,
        )
    };
    let after = cli_inspect_machine(config_root, None, machine_id)?;
    Ok(MachinePostSwitchObs {
        confirmation_required,
        error_message,
        resulting_default_post: after.default_post_profile,
        effective_header: after.program_header,
        effective_footer: after.program_footer,
        preamble_source: after.preamble_source,
    })
}

fn cli_post_custom_setup(
    work_dir: &Path,
    config_root: &Path,
    project: &ProjectDocument,
    explicit_override_post_id: Option<&str>,
) -> Result<PortablePostObs, StepError> {
    let proj_path = work_dir.join("custom_job.chip.toml");
    let out_dir = work_dir.join("gcode_out");
    project
        .save_to_path(&proj_path)
        .map_err(|e| StepError::Execution(format!("save project for CLI build: {e}")))?;
    let mut args = cli_args!(
        "build" (proj_path.to_string_lossy())
        "-o" (out_dir.to_string_lossy())
        "--config-dir" (config_root.to_string_lossy())
        "--backend" "cpu"
        "--allow-warnings"
    );
    if let Some(pid) = explicit_override_post_id {
        push_args!(args; "--post" pid);
    }
    let _ = run_cli_ok(&args, "build custom machine setup")?;
    let posted_files = read_posted_gcode_files_in_dir(&out_dir).map_err(StepError::Execution)?;
    Ok(PortablePostObs {
        resolved_machine_id: project.effective_machine_id().to_string(),
        resolved_machine_name: project.effective_machine_id().to_string(),
        posted_files,
    })
}

fn cli_load_and_post_portable(
    project_path: &Path,
    out_dir: &Path,
) -> Result<PortablePostObs, StepError> {
    let info_out = run_cli_ok(
        &cli_args!("project" "info" (project_path.to_string_lossy()) "--json"),
        "project info --json",
    )?;
    let info_val: Value = parse_cli_json(&info_out, "project info --json")?;
    let resolved_machine_id = info_val["effective_machine_id"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let _ = run_cli_ok(
        &cli_args!(
            "build" (project_path.to_string_lossy())
            "-o" (out_dir.to_string_lossy())
            "--backend" "cpu"
            "--allow-warnings"
        ),
        "build portable project",
    )?;
    let posted_files = read_posted_gcode_files_in_dir(out_dir).map_err(StepError::Execution)?;
    Ok(PortablePostObs {
        resolved_machine_name: resolved_machine_id.clone(),
        resolved_machine_id,
        posted_files,
    })
}

fn cli_probe_ambiguous(
    surface: AmbiguousProfileRefSurface,
    work_dir: &Path,
    payload_path: Option<&Path>,
) -> Result<PortableProfilesOutcome, StepError> {
    match surface {
        AmbiguousProfileRefSurface::McpMutuallyExclusive => Err(not_applicable(
            DriverKind::Cli,
            "MCP-only mutually exclusive argument validation",
        )),
        AmbiguousProfileRefSurface::CliMutuallyExclusive => {
            let proj_path = work_dir.join("dummy.chip.toml");
            let post_path = work_dir.join("dummy.post.toml");
            let out = run_cli(&cli_args!(
                "build" (proj_path.to_string_lossy())
                "--post" "grbl"
                "--post-file" (post_path.to_string_lossy())
            ));
            let msg = format!("{}{}", out.stderr, out.stdout);
            Ok(PortableProfilesOutcome::RefReject(ProfileRefRejectObs {
                rejected: !out.success(),
                error_code: classify_profile_ref_error(&msg),
                error_message: msg,
            }))
        }
        AmbiguousProfileRefSurface::ProjectMachineToml
        | AmbiguousProfileRefSurface::SetupPostToml => {
            let path = payload_path
                .ok_or_else(|| StepError::Execution("missing project TOML path".to_string()))?;
            let out = run_cli(&cli_args!("validate", path.to_string_lossy()));
            let msg = format!("{}{}", out.stderr, out.stdout);
            Ok(PortableProfilesOutcome::RefReject(ProfileRefRejectObs {
                rejected: !out.success(),
                error_code: classify_profile_ref_error(&msg),
                error_message: msg,
            }))
        }
        AmbiguousProfileRefSurface::MachineDefaultPostToml
        | AmbiguousProfileRefSurface::MachineRotaryPostToml => {
            let path = payload_path
                .ok_or_else(|| StepError::Execution("missing machine TOML path".to_string()))?;
            let out = run_cli(&cli_args!("machines" "inspect" "--file" (path.to_string_lossy())));
            let msg = format!("{}{}", out.stderr, out.stdout);
            Ok(PortableProfilesOutcome::RefReject(ProfileRefRejectObs {
                rejected: !out.success(),
                error_code: classify_profile_ref_error(&msg),
                error_message: msg,
            }))
        }
    }
}

fn cli_probe_boundary_fault(
    _fault: ProfileRefBoundaryFault,
    payload_path: &Path,
) -> ProfileRefRejectObs {
    let out = run_cli(&cli_args!("validate", payload_path.to_string_lossy()));
    let msg = format!("{}{}", out.stderr, out.stdout);
    ProfileRefRejectObs {
        rejected: !out.success(),
        error_code: classify_profile_ref_error(&msg),
        error_message: msg,
    }
}

fn cli_probe_missing(
    _kind: MissingExternalProfileKind,
    project_path: &Path,
    out_dir: &Path,
) -> ProfileRefRejectObs {
    let out = run_cli(&cli_args!(
        "build" (project_path.to_string_lossy())
        "-o" (out_dir.to_string_lossy())
        "--backend" "cpu"
        "--allow-warnings"
    ));
    let msg = format!("{}{}", out.stderr, out.stdout);
    ProfileRefRejectObs {
        rejected: !out.success(),
        error_code: classify_profile_ref_error(&msg),
        error_message: msg,
    }
}

fn cli_check_precedence(
    config_root: &Path,
    project_dir: &Path,
    custom_post_id: &str,
) -> Result<ProfilePrecedenceObs, StepError> {
    let cfg = config_root.to_string_lossy();
    let pdir = project_dir.to_string_lossy();
    let custom_out = run_cli_ok(
        &cli_args!("posts" "inspect" custom_post_id "--config-dir" cfg "--project-dir" pdir "--json"),
        "posts inspect custom --json",
    )?;
    let custom_val: Value = parse_cli_json(&custom_out, "posts inspect custom --json")?;
    let grbl_out = run_cli_ok(
        &cli_args!("posts" "inspect" "grbl" "--config-dir" cfg "--project-dir" pdir "--json"),
        "posts inspect grbl --json",
    )?;
    let grbl_val: Value = parse_cli_json(&grbl_out, "posts inspect grbl --json")?;
    let mach_out = run_cli_ok(
        &cli_args!("machines" "inspect" "generic" "--config-dir" cfg "--project-dir" pdir "--json"),
        "machines inspect generic --json",
    )?;
    let mach_val: Value = parse_cli_json(&mach_out, "machines inspect generic --json")?;

    Ok(ProfilePrecedenceObs {
        resolved_custom_coord_decimals: custom_val["coord_decimals"].as_u64().unwrap_or(0) as usize,
        resolved_custom_name: custom_val["name"].as_str().unwrap_or_default().to_string(),
        builtin_grbl_is_builtin: grbl_val["is_builtin"].as_bool().unwrap_or(false),
        builtin_grbl_coord_decimals: grbl_val["coord_decimals"].as_u64().unwrap_or(0) as usize,
        builtin_machine_is_builtin: mach_val["is_builtin"].as_bool().unwrap_or(false),
        builtin_machine_x_travel_mm: mach_val["travel_mm"]["x_mm"].as_f64().unwrap_or(0.0),
    })
}

fn cli_pack_portable(project_path: &Path, archive_path: &Path) -> Result<ChipzPackObs, StepError> {
    let _ = run_cli_ok(
        &cli_args!(
            "bundle" "pack" (project_path.to_string_lossy())
            "-o" (archive_path.to_string_lossy())
        ),
        "bundle pack portable",
    )?;
    let entries = list_zip_entries(archive_path).map_err(StepError::Execution)?;
    let custom_machine_files = entries
        .iter()
        .filter(|e| e.starts_with("machines/") && e.ends_with(".machine.toml"))
        .cloned()
        .collect();
    let custom_post_files = entries
        .iter()
        .filter(|e| e.starts_with("posts/") && e.ends_with(".post.toml"))
        .cloned()
        .collect();
    let custom_tool_files = entries
        .iter()
        .filter(|e| e.starts_with("tools/") && e.ends_with(".tools.toml"))
        .cloned()
        .collect();
    Ok(ChipzPackObs {
        archive_entries: entries,
        custom_machine_files,
        custom_post_files,
        custom_tool_files,
    })
}

fn cli_unpack_and_post(
    archive_path: &Path,
    extract_dir: &Path,
    out_dir: &Path,
) -> Result<ChipzUnpackPostObs, StepError> {
    let _ = run_cli_ok(
        &cli_args!(
            "bundle" "unpack" (archive_path.to_string_lossy())
            "-o" (extract_dir.to_string_lossy())
        ),
        "bundle unpack portable",
    )?;
    let proj_path = extract_dir.join("project.chip.toml");
    let info_out = run_cli_ok(
        &cli_args!("project" "info" (proj_path.to_string_lossy()) "--json"),
        "project info unpacked --json",
    )?;
    let info_val: Value = parse_cli_json(&info_out, "project info unpacked --json")?;
    let _ = run_cli_ok(
        &cli_args!(
            "build" (proj_path.to_string_lossy())
            "-o" (out_dir.to_string_lossy())
            "--backend" "cpu"
            "--allow-warnings"
        ),
        "build unpacked portable",
    )?;
    let posted_files = read_posted_gcode_files_in_dir(out_dir).map_err(StepError::Execution)?;
    let unpacked_machine_file = info_val["machine_file"].as_str().map(ToOwned::to_owned);
    let resolved_machine_id = info_val["effective_machine_id"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let mach_file_full = unpacked_machine_file
        .as_deref()
        .map(|rel| extract_dir.join(rel));
    let unpacked_post_file = mach_file_full
        .as_deref()
        .and_then(|p| chip_machines::MachineDefinition::load_from_path(p).ok())
        .and_then(|m| m.default_post_profile_file);
    let resolved_post_id = std::fs::read_to_string(out_dir.join("build_summary.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| {
            v["files"][0]["post_profile_id"]
                .as_str()
                .map(ToOwned::to_owned)
        })
        .unwrap_or_default();

    Ok(ChipzUnpackPostObs {
        unpacked_machine_file,
        unpacked_post_file,
        resolved_machine_id,
        resolved_post_id,
        posted_files,
    })
}

fn cli_attempt_unpack_tampered(archive_path: &Path, extract_dir: &Path) -> ChipzUnsafeUnpackObs {
    let out = run_cli(&cli_args!(
        "bundle" "unpack" (archive_path.to_string_lossy())
        "-o" (extract_dir.to_string_lossy())
    ));
    let msg = format!("{}{}", out.stderr, out.stdout);
    let lower = msg.to_ascii_lowercase();
    ChipzUnsafeUnpackObs {
        rejected_unsafe_path: !out.success()
            && (lower.contains("unsafe")
                || lower.contains("traversal")
                || lower.contains("escape")),
        error_message: msg,
    }
}

fn cli_load_portable_tools(project_path: &Path) -> Result<PortableToolsLoadObs, StepError> {
    let info_out = run_cli_ok(
        &cli_args!("project" "info" (project_path.to_string_lossy()) "--json"),
        "project info portable tools --json",
    )?;
    let info_val: Value = parse_cli_json(&info_out, "project info portable tools --json")?;
    let tools_out = run_cli_ok(
        &cli_args!("tools" "list" "--project" (project_path.to_string_lossy()) "--json"),
        "tools list --project --json",
    )?;
    let tools_val: Value = parse_cli_json(&tools_out, "tools list --project --json")?;
    let tools_file = info_val["tools_file"].as_str().map(ToOwned::to_owned);
    let embedded_tool_ids: Vec<String> = info_val["tools"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v["id"].as_str().map(ToOwned::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let resolved_tool_ids: Vec<String> = tools_val["tools"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v["id"].as_str().map(ToOwned::to_owned))
                .collect()
        })
        .unwrap_or_default();
    Ok(PortableToolsLoadObs {
        tools_file,
        resolved_tool_ids,
        embedded_tool_ids,
    })
}

fn cli_validate_portable_tools(project_path: &Path) -> ProfileRefRejectObs {
    let out = run_cli(&cli_args!("validate", project_path.to_string_lossy()));
    let msg = format!("{}{}", out.stderr, out.stdout);
    ProfileRefRejectObs {
        rejected: !out.success(),
        error_code: classify_profile_ref_error(&msg),
        error_message: msg,
    }
}

fn cli_unpack_and_inspect_tools(
    archive_path: &Path,
    extract_dir: &Path,
) -> Result<PortableToolsLoadObs, StepError> {
    let _ = run_cli_ok(
        &cli_args!(
            "bundle" "unpack" (archive_path.to_string_lossy())
            "-o" (extract_dir.to_string_lossy())
        ),
        "bundle unpack portable tools",
    )?;
    cli_load_portable_tools(&extract_dir.join("project.chip.toml"))
}
