//! MCP JSON-RPC driver handlers (`McpServer<HeadlessMcpBackend>`) for machine preamble/postamble
//! overrides, divergence policies, unambiguous portable profile references, precedence, and
//! transitive `.chipz` pack/unpack. Every helper stays strictly within the per-function driver
//! call fanout ceiling (`<= 5` `call_tool*` calls).

use std::path::Path;

use chip_project::ProjectDocument;
use serde_json::{Value, json};

use crate::{
    driver::{
        DriverKind,
        mcp::{McpDriver, McpSession, error_payload_text},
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

impl McpDriver {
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
                mcp_inspect_machine(&config_root, project_dir.as_deref(), &machine_id)?,
            )),
            PortableProfilesRequest::SetMachinePreamble {
                config_root,
                machine_id,
                header,
                footer,
            } => Ok(PortableProfilesOutcome::MachineMutation(
                mcp_set_machine_preamble(&config_root, &machine_id, header, footer)?,
            )),
            PortableProfilesRequest::SwitchMachineDefaultPost {
                config_root,
                machine_id,
                target_post_id,
                policy,
            } => Ok(PortableProfilesOutcome::MachinePostSwitch(
                mcp_switch_machine_post(&config_root, &machine_id, &target_post_id, policy)?,
            )),
            PortableProfilesRequest::PostCustomMachineSetup {
                config_root,
                project,
                explicit_override_post_id,
                ..
            } => {
                let dir = self.alloc_workspace("bdd_mcp_custom_mach_post")?;
                Ok(PortableProfilesOutcome::PortablePost(
                    mcp_post_custom_setup(
                        &dir,
                        &config_root,
                        &project,
                        explicit_override_post_id.as_deref(),
                    )?,
                ))
            }
            PortableProfilesRequest::LoadAndPostPortableDir { project_path, .. } => {
                let cfg_dir = self.alloc_config_dir("bdd_mcp_portable_cfg")?;
                Ok(PortableProfilesOutcome::PortablePost(
                    mcp_load_and_post_portable(&project_path, &cfg_dir)?,
                ))
            }
            PortableProfilesRequest::ProbeAmbiguousSurface {
                surface,
                work_dir,
                payload_path,
            } => mcp_probe_ambiguous(surface, &work_dir, payload_path.as_deref()),
            PortableProfilesRequest::ProbeBoundaryFault {
                fault,
                payload_path,
            } => Ok(PortableProfilesOutcome::RefReject(
                mcp_probe_boundary_fault(fault, &payload_path)?,
            )),
            PortableProfilesRequest::ProbeMissingExternalProfile { kind, project_path } => {
                let cfg_dir = self.alloc_config_dir("bdd_mcp_missing_cfg")?;
                Ok(PortableProfilesOutcome::RefReject(mcp_probe_missing(
                    kind,
                    &project_path,
                    &cfg_dir,
                )?))
            }
            PortableProfilesRequest::CheckProfilePrecedence {
                config_root,
                project_dir,
                custom_post_id,
            } => Ok(PortableProfilesOutcome::Precedence(mcp_check_precedence(
                &config_root,
                &project_dir,
                &custom_post_id,
            )?)),
            PortableProfilesRequest::PackPortableChipz {
                project_path,
                archive_path,
            } => Ok(PortableProfilesOutcome::ChipzPack(mcp_pack_portable(
                &project_path,
                &archive_path,
            )?)),
            PortableProfilesRequest::UnpackChipzAndPost {
                archive_path,
                extract_dir,
                ..
            } => {
                let cfg_dir = self.alloc_config_dir("bdd_mcp_unpacked_cfg")?;
                Ok(PortableProfilesOutcome::ChipzUnpackPost(
                    mcp_unpack_and_post(&archive_path, &extract_dir, &cfg_dir)?,
                ))
            }
            PortableProfilesRequest::AttemptUnpackTamperedChipz {
                archive_path,
                extract_dir,
            } => Ok(PortableProfilesOutcome::ChipzUnsafeUnpack(
                mcp_attempt_unpack_tampered(&archive_path, &extract_dir)?,
            )),
            PortableProfilesRequest::LoadPortableToolsProject { project_path } => {
                Ok(PortableProfilesOutcome::PortableToolsLoaded(
                    mcp_load_portable_tools(&project_path)?,
                ))
            }
            PortableProfilesRequest::ValidatePortableToolsRef { project_path } => Ok(
                PortableProfilesOutcome::RefReject(mcp_validate_portable_tools(&project_path)?),
            ),
            PortableProfilesRequest::UnpackChipzAndInspectTools {
                archive_path,
                extract_dir,
            } => Ok(PortableProfilesOutcome::PortableToolsLoaded(
                mcp_unpack_and_inspect_tools(&archive_path, &extract_dir)?,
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

fn mcp_inspect_machine(
    config_root: &Path,
    _project_dir: Option<&Path>,
    machine_id: &str,
) -> Result<MachinePreambleInspectObs, StepError> {
    let mut session = McpSession::start(None, Some(config_root.to_path_buf()))?;
    let val = session.call_tool_ok(
        "machines_manage",
        json!({ "action": "inspect", "id": machine_id }),
    )?;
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

fn mcp_set_machine_preamble(
    config_root: &Path,
    machine_id: &str,
    header: Option<Vec<String>>,
    footer: Option<Vec<String>>,
) -> Result<MachinePreambleMutationObs, StepError> {
    let mut session = McpSession::start(None, Some(config_root.to_path_buf()))?;
    let mut body = json!({ "action": "edit", "id": machine_id });
    if let Some(obj) = body.as_object_mut() {
        match header {
            Some(lines) => {
                obj.insert("program_header_override".to_string(), json!(lines));
            }
            None => {
                obj.insert("clear_preamble".to_string(), json!(true));
            }
        }
        match footer {
            Some(lines) => {
                obj.insert("program_footer_override".to_string(), json!(lines));
            }
            None => {
                obj.insert("clear_postamble".to_string(), json!(true));
            }
        }
    }
    let (is_err, payload) = session.call_tool("machines_manage", body)?;
    if !is_err {
        let inspect = mcp_inspect_machine(config_root, None, machine_id)?;
        Ok(MachinePreambleMutationObs {
            rejected_builtin_read_only: false,
            error_message: String::new(),
            inspect_after: Some(inspect),
        })
    } else {
        let msg = error_payload_text(&payload);
        let lower = msg.to_ascii_lowercase();
        Ok(MachinePreambleMutationObs {
            rejected_builtin_read_only: lower.contains("read-only") || lower.contains("built-in"),
            error_message: msg,
            inspect_after: None,
        })
    }
}

fn mcp_switch_machine_post(
    config_root: &Path,
    machine_id: &str,
    target_post_id: &str,
    policy: Option<PreambleDivergencePolicy>,
) -> Result<MachinePostSwitchObs, StepError> {
    let mut session = McpSession::start(None, Some(config_root.to_path_buf()))?;
    let mut body = json!({
        "action": "edit",
        "id": machine_id,
        "default_post_profile": target_post_id,
    });
    if let Some(pol) = policy
        && let Some(obj) = body.as_object_mut()
    {
        obj.insert("gcode_conflict_policy".to_string(), json!(pol.as_str()));
    }
    let (is_err, payload) = session.call_tool("machines_manage", body)?;
    let confirmation_required = payload
        .get("confirmation_required")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let error_message = if is_err {
        error_payload_text(&payload)
    } else if confirmation_required {
        payload.to_string()
    } else {
        String::new()
    };
    let after = mcp_inspect_machine(config_root, None, machine_id)?;
    Ok(MachinePostSwitchObs {
        confirmation_required,
        error_message,
        resulting_default_post: after.default_post_profile,
        effective_header: after.program_header,
        effective_footer: after.program_footer,
        preamble_source: after.preamble_source,
    })
}

fn mcp_post_custom_setup(
    work_dir: &Path,
    config_root: &Path,
    project: &ProjectDocument,
    explicit_override_post_id: Option<&str>,
) -> Result<PortablePostObs, StepError> {
    let proj_path = work_dir.join("custom_job.chip.toml");
    let out_dir = work_dir.join("gcode_out");
    project
        .save_to_path(&proj_path)
        .map_err(|e| StepError::Execution(format!("save project for MCP build: {e}")))?;
    let mut session = McpSession::start(None, Some(config_root.to_path_buf()))?;
    let _ = session.call_tool_ok(
        "project_open",
        json!({ "path": proj_path.display().to_string() }),
    )?;
    let mut build_args = json!({
        "output_dir": out_dir.display().to_string(),
        "backend": "cpu",
        "allow_warnings": true,
    });
    if let Some(pid) = explicit_override_post_id
        && let Some(obj) = build_args.as_object_mut()
    {
        obj.insert("post".to_string(), json!(pid));
    }
    let _ = session.call_tool_ok("build_gcode", build_args)?;
    let posted_files = read_posted_gcode_files_in_dir(&out_dir).map_err(StepError::Execution)?;
    Ok(PortablePostObs {
        resolved_machine_id: project.effective_machine_id().to_string(),
        resolved_machine_name: project.effective_machine_id().to_string(),
        posted_files,
    })
}

fn mcp_load_and_post_portable(
    project_path: &Path,
    cfg_dir: &Path,
) -> Result<PortablePostObs, StepError> {
    let workspace = project_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let out_dir = workspace.join("_mcp_portable_gcode_out");
    let mut session = McpSession::start(None, Some(cfg_dir.to_path_buf()))?;
    let _ = session.call_tool_ok(
        "project_open",
        json!({ "path": project_path.display().to_string() }),
    )?;
    let info = session.call_tool_ok("project_info", json!({}))?;
    let resolved_machine_id = info["effective_machine_id"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let _ = session.call_tool_ok(
        "build_gcode",
        json!({
            "output_dir": out_dir.display().to_string(),
            "backend": "cpu",
            "allow_warnings": true,
        }),
    )?;
    let posted_files = read_posted_gcode_files_in_dir(&out_dir).map_err(StepError::Execution)?;
    Ok(PortablePostObs {
        resolved_machine_name: resolved_machine_id.clone(),
        resolved_machine_id,
        posted_files,
    })
}

fn mcp_probe_ambiguous(
    surface: AmbiguousProfileRefSurface,
    work_dir: &Path,
    payload_path: Option<&Path>,
) -> Result<PortableProfilesOutcome, StepError> {
    match surface {
        AmbiguousProfileRefSurface::CliMutuallyExclusive => Err(not_applicable(
            DriverKind::Mcp,
            "CLI-only mutually exclusive flag validation",
        )),
        AmbiguousProfileRefSurface::McpMutuallyExclusive => {
            let mut session = McpSession::start(None, None)?;
            let (is_err, payload) = session.call_tool(
                "build_gcode",
                json!({
                    "output_dir": work_dir.join("out").display().to_string(),
                    "post": "grbl",
                    "post_profile_file": "posts/custom.post.toml",
                }),
            )?;
            let msg = error_payload_text(&payload);
            Ok(PortableProfilesOutcome::RefReject(ProfileRefRejectObs {
                rejected: is_err,
                error_code: classify_profile_ref_error(&msg),
                error_message: msg,
            }))
        }
        AmbiguousProfileRefSurface::ProjectMachineToml
        | AmbiguousProfileRefSurface::SetupPostToml => {
            let path = payload_path
                .ok_or_else(|| StepError::Execution("missing project TOML path".to_string()))?;
            let mut session = McpSession::start(None, None)?;
            let (is_err, payload) = session.call_tool(
                "project_open",
                json!({ "path": path.display().to_string() }),
            )?;
            let msg = error_payload_text(&payload);
            Ok(PortableProfilesOutcome::RefReject(ProfileRefRejectObs {
                rejected: is_err,
                error_code: classify_profile_ref_error(&msg),
                error_message: msg,
            }))
        }
        AmbiguousProfileRefSurface::MachineDefaultPostToml
        | AmbiguousProfileRefSurface::MachineRotaryPostToml => {
            let path = payload_path
                .ok_or_else(|| StepError::Execution("missing machine TOML path".to_string()))?;
            let mut session = McpSession::start(None, None)?;
            let (is_err, payload) = session.call_tool(
                "machines_manage",
                json!({ "action": "inspect", "file": path.display().to_string() }),
            )?;
            let msg = error_payload_text(&payload);
            Ok(PortableProfilesOutcome::RefReject(ProfileRefRejectObs {
                rejected: is_err,
                error_code: classify_profile_ref_error(&msg),
                error_message: msg,
            }))
        }
    }
}

fn mcp_probe_boundary_fault(
    _fault: ProfileRefBoundaryFault,
    payload_path: &Path,
) -> Result<ProfileRefRejectObs, StepError> {
    let mut session = McpSession::start(None, None)?;
    let (is_err, payload) = session.call_tool(
        "project_open",
        json!({ "path": payload_path.display().to_string() }),
    )?;
    let msg = error_payload_text(&payload);
    Ok(ProfileRefRejectObs {
        rejected: is_err,
        error_code: classify_profile_ref_error(&msg),
        error_message: msg,
    })
}

fn mcp_probe_missing(
    _kind: MissingExternalProfileKind,
    project_path: &Path,
    cfg_dir: &Path,
) -> Result<ProfileRefRejectObs, StepError> {
    let root = project_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let out_dir = root.join("_mcp_missing_out");
    let mut session = McpSession::start(None, Some(cfg_dir.to_path_buf()))?;
    let (open_err, open_payload) = session.call_tool(
        "project_open",
        json!({ "path": project_path.display().to_string() }),
    )?;
    if open_err {
        let msg = error_payload_text(&open_payload);
        return Ok(ProfileRefRejectObs {
            rejected: true,
            error_code: classify_profile_ref_error(&msg),
            error_message: msg,
        });
    }
    let (is_err, payload) = session.call_tool(
        "build_gcode",
        json!({
            "output_dir": out_dir.display().to_string(),
            "backend": "cpu",
            "allow_warnings": true,
        }),
    )?;
    let msg = error_payload_text(&payload);
    Ok(ProfileRefRejectObs {
        rejected: is_err,
        error_code: classify_profile_ref_error(&msg),
        error_message: msg,
    })
}

fn mcp_check_precedence(
    config_root: &Path,
    project_dir: &Path,
    custom_post_id: &str,
) -> Result<ProfilePrecedenceObs, StepError> {
    let sentinel = project_dir.join("precedence_probe.chip.toml");
    if !sentinel.exists() {
        let doc = ProjectDocument::new("Precedence Probe");
        doc.save_to_path(&sentinel)
            .map_err(|e| StepError::Execution(format!("save sentinel project: {e}")))?;
    }
    let mut session = McpSession::start(Some(sentinel), Some(config_root.to_path_buf()))?;
    let custom_val = session.call_tool_ok(
        "posts_manage",
        json!({ "action": "inspect", "id": custom_post_id }),
    )?;
    let grbl_val =
        session.call_tool_ok("posts_manage", json!({ "action": "inspect", "id": "grbl" }))?;
    let mach_val = session.call_tool_ok(
        "machines_manage",
        json!({ "action": "inspect", "id": "generic" }),
    )?;
    Ok(ProfilePrecedenceObs {
        resolved_custom_coord_decimals: custom_val["coord_decimals"].as_u64().unwrap_or(0) as usize,
        resolved_custom_name: custom_val["name"].as_str().unwrap_or_default().to_string(),
        builtin_grbl_is_builtin: grbl_val["is_builtin"].as_bool().unwrap_or(false),
        builtin_grbl_coord_decimals: grbl_val["coord_decimals"].as_u64().unwrap_or(0) as usize,
        builtin_machine_is_builtin: mach_val["is_builtin"].as_bool().unwrap_or(false),
        builtin_machine_x_travel_mm: mach_val["travel_mm"]["x_mm"].as_f64().unwrap_or(0.0),
    })
}

fn mcp_pack_portable(project_path: &Path, archive_path: &Path) -> Result<ChipzPackObs, StepError> {
    let mut session = McpSession::start(None, None)?;
    let _ = session.call_tool_ok(
        "project_open",
        json!({ "path": project_path.display().to_string() }),
    )?;
    let _ = session.call_tool_ok(
        "bundle_manage",
        json!({
            "action": "pack",
            "output_path": archive_path.display().to_string(),
        }),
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

fn mcp_unpack_and_post(
    archive_path: &Path,
    extract_dir: &Path,
    cfg_dir: &Path,
) -> Result<ChipzUnpackPostObs, StepError> {
    let out_dir = extract_dir.join("_mcp_unpacked_gcode_out");
    let mut session = McpSession::start(None, Some(cfg_dir.to_path_buf()))?;
    let _ = session.call_tool_ok(
        "bundle_manage",
        json!({
            "action": "unpack",
            "source_path": archive_path.display().to_string(),
            "output_path": extract_dir.display().to_string(),
        }),
    )?;
    let proj_path = extract_dir.join("project.chip.toml");
    let _ = session.call_tool_ok(
        "project_open",
        json!({ "path": proj_path.display().to_string() }),
    )?;
    let info = session.call_tool_ok("project_info", json!({}))?;
    let build = session.call_tool_ok(
        "build_gcode",
        json!({
            "output_dir": out_dir.display().to_string(),
            "backend": "cpu",
            "allow_warnings": true,
        }),
    )?;
    let posted_files = read_posted_gcode_files_in_dir(&out_dir).map_err(StepError::Execution)?;
    let unpacked_machine_file = info["machine_file"].as_str().map(ToOwned::to_owned);
    let resolved_machine_id = info["effective_machine_id"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let unpacked_post_file = unpacked_machine_file
        .as_deref()
        .and_then(|rel| {
            chip_machines::MachineDefinition::load_from_path(&extract_dir.join(rel)).ok()
        })
        .and_then(|m| m.default_post_profile_file);
    let resolved_post_id = build["files"][0]["post_profile_id"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    Ok(ChipzUnpackPostObs {
        unpacked_machine_file,
        unpacked_post_file,
        resolved_machine_id,
        resolved_post_id,
        posted_files,
    })
}

fn mcp_attempt_unpack_tampered(
    archive_path: &Path,
    extract_dir: &Path,
) -> Result<ChipzUnsafeUnpackObs, StepError> {
    let mut session = McpSession::start(None, None)?;
    let (is_err, payload) = session.call_tool(
        "bundle_manage",
        json!({
            "action": "unpack",
            "source_path": archive_path.display().to_string(),
            "output_path": extract_dir.display().to_string(),
        }),
    )?;
    let msg = error_payload_text(&payload);
    let lower = msg.to_ascii_lowercase();
    Ok(ChipzUnsafeUnpackObs {
        rejected_unsafe_path: is_err
            && (lower.contains("unsafe")
                || lower.contains("traversal")
                || lower.contains("escape")),
        error_message: msg,
    })
}

fn mcp_load_portable_tools(project_path: &Path) -> Result<PortableToolsLoadObs, StepError> {
    let mut session = McpSession::start(None, None)?;
    let _ = session.call_tool_ok(
        "project_open",
        json!({ "path": project_path.display().to_string() }),
    )?;
    let info = session.call_tool_ok("project_info", json!({}))?;
    let tools_file = info["tools_file"].as_str().map(ToOwned::to_owned);
    let embedded_tool_ids: Vec<String> = info["tools"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v["id"].as_str().map(ToOwned::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let mut resolved_tool_ids: Vec<String> = info["linked_tools"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v["id"].as_str().map(ToOwned::to_owned))
                .collect()
        })
        .unwrap_or_default();
    for eid in &embedded_tool_ids {
        if !resolved_tool_ids.iter().any(|r| r == eid) {
            resolved_tool_ids.push(eid.clone());
        }
    }
    Ok(PortableToolsLoadObs {
        tools_file,
        resolved_tool_ids,
        embedded_tool_ids,
    })
}

fn mcp_validate_portable_tools(project_path: &Path) -> Result<ProfileRefRejectObs, StepError> {
    let mut session = McpSession::start(None, None)?;
    let (is_err, payload) = session.call_tool(
        "project_open",
        json!({ "path": project_path.display().to_string() }),
    )?;
    let msg = error_payload_text(&payload);
    Ok(ProfileRefRejectObs {
        rejected: is_err,
        error_code: classify_profile_ref_error(&msg),
        error_message: msg,
    })
}

fn mcp_unpack_and_inspect_tools(
    archive_path: &Path,
    extract_dir: &Path,
) -> Result<PortableToolsLoadObs, StepError> {
    let mut session = McpSession::start(None, None)?;
    let _ = session.call_tool_ok(
        "bundle_manage",
        json!({
            "action": "unpack",
            "source_path": archive_path.display().to_string(),
            "output_path": extract_dir.display().to_string(),
        }),
    )?;
    mcp_load_portable_tools(&extract_dir.join("project.chip.toml"))
}
