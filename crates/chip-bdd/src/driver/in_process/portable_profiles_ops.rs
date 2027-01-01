//! Direct in-process driver handlers for machine preamble/postamble overrides, divergence
//! policies, unambiguous portable profile references, precedence, and transitive `.chipz`
//! pack/unpack.

use std::path::Path;

use chip_cad::CadDocument;
use chip_machines::{
    MachineDefinition, MachineLibraryCommand, MachineLibraryError, MachineLibrarySession,
    load_available_machines_in,
};
use chip_post::load_available_post_profiles_in;
use chip_project::{
    BundleError, MachineRef, PostProfileRef, ProjectDocument, ProjectSession, SetupPostRequest,
    ToolpathCache, export_chipz_bundle, post_process_project_setup,
    resolve_effective_machine_gcode_in, resolve_machine_default_post_profile_in,
    resolve_machine_ref_in, resolve_post_profile_ref_in, resolve_project_machine_in,
    resolve_setup_post_profile_in, unpack_chipz_bundle,
};

use crate::{
    driver::{
        DriverKind,
        in_process::InProcessDriver,
        not_applicable,
        portable_profiles_types::{
            ChipzPackObs, ChipzUnpackPostObs, ChipzUnsafeUnpackObs, MachinePostSwitchObs,
            MachinePreambleInspectObs, MachinePreambleMutationObs, PortablePostObs,
            PortableProfilesOutcome, PortableProfilesRequest, PortableToolsLoadObs,
            ProfilePrecedenceObs, ProfileRefRejectObs, classify_profile_ref_error,
            list_zip_entries, to_domain_policy,
        },
    },
    registry::StepError,
    steps::params::{
        AmbiguousProfileRefSurface, MissingExternalProfileKind, ProfileRefBoundaryFault,
    },
};

impl InProcessDriver {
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
                inspect_machine_in_process(&config_root, project_dir.as_deref(), &machine_id)?,
            )),
            PortableProfilesRequest::SetMachinePreamble {
                config_root,
                machine_id,
                header,
                footer,
            } => Ok(PortableProfilesOutcome::MachineMutation(
                set_machine_preamble_in_process(&config_root, &machine_id, header, footer)?,
            )),
            PortableProfilesRequest::SwitchMachineDefaultPost {
                config_root,
                machine_id,
                target_post_id,
                policy,
            } => Ok(PortableProfilesOutcome::MachinePostSwitch(
                switch_machine_post_in_process(&config_root, &machine_id, &target_post_id, policy)?,
            )),
            PortableProfilesRequest::PostCustomMachineSetup {
                config_root,
                project,
                setup_idx,
                explicit_override_post_id,
            } => Ok(PortableProfilesOutcome::PortablePost(
                post_custom_setup_in_process(
                    &config_root,
                    &project,
                    setup_idx,
                    explicit_override_post_id.as_deref(),
                )?,
            )),
            PortableProfilesRequest::LoadAndPostPortableDir {
                project_path,
                setup_idx,
            } => Ok(PortableProfilesOutcome::PortablePost(
                load_and_post_portable_dir_in_process(&project_path, setup_idx)?,
            )),
            PortableProfilesRequest::ProbeAmbiguousSurface {
                surface,
                payload_path,
                ..
            } => probe_ambiguous_in_process(surface, payload_path.as_deref()),
            PortableProfilesRequest::ProbeBoundaryFault {
                fault,
                payload_path,
            } => Ok(PortableProfilesOutcome::RefReject(
                probe_boundary_fault_in_process(fault, &payload_path)?,
            )),
            PortableProfilesRequest::ProbeMissingExternalProfile { kind, project_path } => Ok(
                PortableProfilesOutcome::RefReject(probe_missing_in_process(kind, &project_path)?),
            ),
            PortableProfilesRequest::CheckProfilePrecedence {
                config_root,
                project_dir,
                custom_post_id,
            } => Ok(PortableProfilesOutcome::Precedence(
                check_precedence_in_process(&config_root, &project_dir, &custom_post_id)?,
            )),
            PortableProfilesRequest::PackPortableChipz {
                project_path,
                archive_path,
            } => Ok(PortableProfilesOutcome::ChipzPack(
                pack_portable_in_process(&project_path, &archive_path)?,
            )),
            PortableProfilesRequest::UnpackChipzAndPost {
                archive_path,
                extract_dir,
                setup_idx,
            } => Ok(PortableProfilesOutcome::ChipzUnpackPost(
                unpack_and_post_in_process(&archive_path, &extract_dir, setup_idx)?,
            )),
            PortableProfilesRequest::AttemptUnpackTamperedChipz {
                archive_path,
                extract_dir,
            } => Ok(PortableProfilesOutcome::ChipzUnsafeUnpack(
                attempt_unpack_tampered_in_process(&archive_path, &extract_dir),
            )),
            PortableProfilesRequest::LoadPortableToolsProject { project_path } => {
                Ok(PortableProfilesOutcome::PortableToolsLoaded(
                    load_portable_tools_in_process(&project_path)?,
                ))
            }
            PortableProfilesRequest::ValidatePortableToolsRef { project_path } => {
                Ok(PortableProfilesOutcome::RefReject(
                    validate_portable_tools_ref_in_process(&project_path),
                ))
            }
            PortableProfilesRequest::UnpackChipzAndInspectTools {
                archive_path,
                extract_dir,
            } => Ok(PortableProfilesOutcome::PortableToolsLoaded(
                unpack_and_inspect_tools_in_process(&archive_path, &extract_dir)?,
            )),
        }
    }
}

fn inspect_machine_in_process(
    config_root: &Path,
    project_dir: Option<&Path>,
    machine_id: &str,
) -> Result<MachinePreambleInspectObs, StepError> {
    let mdir = config_root.join("machines");
    let pdir = config_root.join("posts");
    let mref = MachineRef::preset_id(machine_id)
        .map_err(|e| StepError::Execution(format!("machine preset id '{machine_id}': {e}")))?;
    let resolved = resolve_machine_ref_in(&mref, project_dir, Some(&mdir), false)
        .map_err(|e| StepError::Execution(format!("resolve machine '{machine_id}': {e}")))?;
    let eff = resolve_effective_machine_gcode_in(
        &resolved.machine,
        resolved.source_path.as_deref(),
        project_dir,
        Some(&pdir),
    )
    .map_err(|e| StepError::Execution(format!("resolve effective gcode: {e}")))?;
    Ok(MachinePreambleInspectObs {
        machine_id: resolved.machine.id,
        default_post_profile: resolved.machine.default_post_profile,
        program_header: eff.program_header,
        program_footer: eff.program_footer,
        preamble_source: Some(eff.source),
    })
}

fn set_machine_preamble_in_process(
    config_root: &Path,
    machine_id: &str,
    header: Option<Vec<String>>,
    footer: Option<Vec<String>>,
) -> Result<MachinePreambleMutationObs, StepError> {
    let mdir = config_root.join("machines");
    let mut session = MachineLibrarySession::load(Some(mdir), None);
    match session.execute(MachineLibraryCommand::UpdateProgramGCode {
        machine_id: machine_id.to_string(),
        program_header_override: header,
        program_footer_override: footer,
    }) {
        Ok(_) => {
            let inspect = inspect_machine_in_process(config_root, None, machine_id)?;
            Ok(MachinePreambleMutationObs {
                rejected_builtin_read_only: false,
                error_message: String::new(),
                inspect_after: Some(inspect),
            })
        }
        Err(err) => {
            let rejected_ro = matches!(err, MachineLibraryError::BuiltInReadOnly { .. });
            Ok(MachinePreambleMutationObs {
                rejected_builtin_read_only: rejected_ro,
                error_message: err.to_string(),
                inspect_after: None,
            })
        }
    }
}

fn switch_machine_post_in_process(
    config_root: &Path,
    machine_id: &str,
    target_post_id: &str,
    policy: Option<crate::steps::params::PreambleDivergencePolicy>,
) -> Result<MachinePostSwitchObs, StepError> {
    let mdir = config_root.join("machines");
    let pdir = config_root.join("posts");
    let mut session = MachineLibrarySession::load(Some(mdir), None);
    let current = session
        .find(machine_id)
        .cloned()
        .ok_or_else(|| StepError::Execution(format!("machine '{machine_id}' not found")))?;
    let (cur_post, _) =
        resolve_machine_default_post_profile_in(&current, None, None, Some(&pdir), false)
            .map_err(|e| StepError::Execution(format!("resolve current post: {e}")))?;
    let target_ref = PostProfileRef::preset_id(target_post_id)
        .map_err(|e| StepError::Execution(format!("target post ref: {e}")))?;
    let (new_post, _) =
        resolve_post_profile_ref_in(&target_ref, None, None, Some(&pdir), false, false)
            .map_err(|e| StepError::Execution(format!("resolve target post: {e}")))?;

    let cmd_res = session.execute(MachineLibraryCommand::SwitchDefaultPostProfile {
        machine_id: machine_id.to_string(),
        new_post: target_ref,
        current_post_header: cur_post.program_header,
        current_post_footer: cur_post.program_footer,
        new_post_header: new_post.program_header,
        new_post_footer: new_post.program_footer,
        policy: policy.map(to_domain_policy),
    });

    let (confirmation_required, error_message) = match cmd_res {
        Ok(_) => (false, String::new()),
        Err(err @ MachineLibraryError::PostSwitchGCodeDivergence(_)) => (true, err.to_string()),
        Err(other) => (false, other.to_string()),
    };
    let after = inspect_machine_in_process(config_root, None, machine_id)?;
    Ok(MachinePostSwitchObs {
        confirmation_required,
        error_message,
        resulting_default_post: after.default_post_profile,
        effective_header: after.program_header,
        effective_footer: after.program_footer,
        preamble_source: after.preamble_source,
    })
}

fn post_custom_setup_in_process(
    config_root: &Path,
    project: &ProjectDocument,
    setup_idx: usize,
    explicit_override_post_id: Option<&str>,
) -> Result<PortablePostObs, StepError> {
    let mdir = config_root.join("machines");
    let pdir = config_root.join("posts");
    let override_ref = explicit_override_post_id
        .map(PostProfileRef::preset_id)
        .transpose()
        .map_err(|e| StepError::Execution(format!("override post ref: {e}")))?;
    let resolved_machine = resolve_project_machine_in(project, None, Some(&mdir))
        .map_err(|e| StepError::Execution(format!("resolve project machine: {e}")))?;
    let resolved_post = resolve_setup_post_profile_in(
        project,
        setup_idx,
        None,
        Some(&mdir),
        Some(&pdir),
        override_ref.as_ref(),
    )
    .map_err(|e| StepError::Execution(format!("resolve setup post: {e}")))?;

    let mut session = ProjectSession::new(project.clone());
    let cad = CadDocument::empty();
    let mut cache = ToolpathCache::new(64);
    let batch = session.generate_blocking(&cad, None, &mut cache, 1);
    if !batch.errors.is_empty() {
        return Err(StepError::Execution(format!(
            "toolpath generation errors: {:?}",
            batch.errors
        )));
    }
    let proj_copy = session.doc();
    let files = post_process_project_setup(&SetupPostRequest {
        project: proj_copy,
        setup_idx,
        cad_doc: &cad,
        cad_revision: 1,
        cache: &cache,
        post_profile: &resolved_post.profile,
        project_label: &proj_copy.project_name,
        program_stem: "custom_machine_job",
    })
    .map_err(|e| StepError::Execution(format!("post setup: {e}")))?;

    Ok(PortablePostObs {
        resolved_machine_id: resolved_machine.machine.id,
        resolved_machine_name: resolved_machine.machine.name,
        posted_files: files,
    })
}

fn load_and_post_portable_dir_in_process(
    project_path: &Path,
    setup_idx: usize,
) -> Result<PortablePostObs, StepError> {
    let proj_dir = project_path.parent();
    let proj = ProjectDocument::load_from_path(project_path)
        .map_err(|e| StepError::Execution(format!("load portable project: {e}")))?;
    let resolved_machine = resolve_project_machine_in(&proj, proj_dir, None)
        .map_err(|e| StepError::Execution(format!("resolve portable machine: {e}")))?;
    let resolved_post = resolve_setup_post_profile_in(&proj, setup_idx, proj_dir, None, None, None)
        .map_err(|e| StepError::Execution(format!("resolve portable post: {e}")))?;
    let cad = CadDocument::empty();
    let mut cache = ToolpathCache::new(64);
    let mut session = ProjectSession::new(proj);
    let batch = session.generate_blocking(&cad, proj_dir, &mut cache, 1);
    if !batch.errors.is_empty() {
        return Err(StepError::Execution(format!(
            "portable generation errors: {:?}",
            batch.errors
        )));
    }
    let proj = session.doc();
    let files = post_process_project_setup(&SetupPostRequest {
        project: proj,
        setup_idx,
        cad_doc: &cad,
        cad_revision: 1,
        cache: &cache,
        post_profile: &resolved_post.profile,
        project_label: &proj.project_name,
        program_stem: "portable_job",
    })
    .map_err(|e| StepError::Execution(format!("post portable setup: {e}")))?;
    Ok(PortablePostObs {
        resolved_machine_id: resolved_machine.machine.id,
        resolved_machine_name: resolved_machine.machine.name,
        posted_files: files,
    })
}

fn probe_ambiguous_in_process(
    surface: AmbiguousProfileRefSurface,
    payload_path: Option<&Path>,
) -> Result<PortableProfilesOutcome, StepError> {
    match surface {
        AmbiguousProfileRefSurface::CliMutuallyExclusive => Err(not_applicable(
            DriverKind::InProcess,
            "CLI-only mutually exclusive flag validation",
        )),
        AmbiguousProfileRefSurface::McpMutuallyExclusive => Err(not_applicable(
            DriverKind::InProcess,
            "MCP-only mutually exclusive argument validation",
        )),
        AmbiguousProfileRefSurface::ProjectMachineToml
        | AmbiguousProfileRefSurface::SetupPostToml => {
            let path = payload_path
                .ok_or_else(|| StepError::Execution("missing TOML payload path".to_string()))?;
            let res = ProjectDocument::load_from_path(path);
            let obs = match res {
                Ok(_) => ProfileRefRejectObs {
                    rejected: false,
                    error_code: String::new(),
                    error_message: String::new(),
                },
                Err(e) => {
                    let msg = e.to_string();
                    ProfileRefRejectObs {
                        rejected: true,
                        error_code: classify_profile_ref_error(&msg),
                        error_message: msg,
                    }
                }
            };
            Ok(PortableProfilesOutcome::RefReject(obs))
        }
        AmbiguousProfileRefSurface::MachineDefaultPostToml
        | AmbiguousProfileRefSurface::MachineRotaryPostToml => {
            let path = payload_path
                .ok_or_else(|| StepError::Execution("missing machine TOML path".to_string()))?;
            let res = MachineDefinition::load_from_path(path);
            let obs = match res {
                Ok(_) => ProfileRefRejectObs {
                    rejected: false,
                    error_code: String::new(),
                    error_message: String::new(),
                },
                Err(e) => {
                    let msg = e.to_string();
                    ProfileRefRejectObs {
                        rejected: true,
                        error_code: classify_profile_ref_error(&msg),
                        error_message: msg,
                    }
                }
            };
            Ok(PortableProfilesOutcome::RefReject(obs))
        }
    }
}

fn probe_boundary_fault_in_process(
    _fault: ProfileRefBoundaryFault,
    payload_path: &Path,
) -> Result<ProfileRefRejectObs, StepError> {
    let res = ProjectDocument::load_from_path(payload_path);
    Ok(match res {
        Ok(_) => ProfileRefRejectObs {
            rejected: false,
            error_code: String::new(),
            error_message: String::new(),
        },
        Err(e) => {
            let msg = e.to_string();
            ProfileRefRejectObs {
                rejected: true,
                error_code: classify_profile_ref_error(&msg),
                error_message: msg,
            }
        }
    })
}

fn probe_missing_in_process(
    kind: MissingExternalProfileKind,
    project_path: &Path,
) -> Result<ProfileRefRejectObs, StepError> {
    let proj_dir = project_path.parent();
    let proj = ProjectDocument::load_from_path(project_path)
        .map_err(|e| StepError::Execution(format!("load project for missing probe: {e}")))?;
    let err_opt = match kind {
        MissingExternalProfileKind::MachineFile => {
            resolve_project_machine_in(&proj, proj_dir, None)
                .err()
                .map(|e| e.to_string())
        }
        MissingExternalProfileKind::PostFile => {
            resolve_setup_post_profile_in(&proj, 0, proj_dir, None, None, None)
                .err()
                .map(|e| e.to_string())
        }
    };
    Ok(match err_opt {
        None => ProfileRefRejectObs {
            rejected: false,
            error_code: String::new(),
            error_message: String::new(),
        },
        Some(msg) => ProfileRefRejectObs {
            rejected: true,
            error_code: classify_profile_ref_error(&msg),
            error_message: msg,
        },
    })
}

fn check_precedence_in_process(
    config_root: &Path,
    project_dir: &Path,
    custom_post_id: &str,
) -> Result<ProfilePrecedenceObs, StepError> {
    let posts_dir = config_root.join("posts");
    let machs_dir = config_root.join("machines");
    let posts = load_available_post_profiles_in(Some(&posts_dir), Some(project_dir));
    let custom = posts
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(custom_post_id))
        .ok_or_else(|| StepError::Execution(format!("custom post '{custom_post_id}' missing")))?;
    let grbl = posts
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case("grbl"))
        .ok_or_else(|| StepError::Execution("built-in grbl missing".to_string()))?;
    let machines = load_available_machines_in(Some(&machs_dir), Some(project_dir));
    let generic = machines
        .iter()
        .find(|m| m.id.eq_ignore_ascii_case("generic"))
        .ok_or_else(|| StepError::Execution("built-in generic machine missing".to_string()))?;
    Ok(ProfilePrecedenceObs {
        resolved_custom_coord_decimals: custom.coord_decimals,
        resolved_custom_name: custom.name.clone(),
        builtin_grbl_is_builtin: grbl.is_builtin,
        builtin_grbl_coord_decimals: grbl.coord_decimals,
        builtin_machine_is_builtin: generic.is_builtin,
        builtin_machine_x_travel_mm: generic.travel_mm.x_mm,
    })
}

fn pack_portable_in_process(
    project_path: &Path,
    archive_path: &Path,
) -> Result<ChipzPackObs, StepError> {
    let proj_dir = project_path.parent();
    let proj = ProjectDocument::load_from_path(project_path)
        .map_err(|e| StepError::Execution(format!("load portable project for pack: {e}")))?;
    let summary = export_chipz_bundle(&proj, proj_dir, &[], &[], archive_path)
        .map_err(|e| StepError::Execution(format!("export_chipz_bundle: {e}")))?;
    let entries = list_zip_entries(archive_path).map_err(StepError::Execution)?;
    Ok(ChipzPackObs {
        archive_entries: entries,
        custom_machine_files: summary.custom_machine_files,
        custom_post_files: summary.custom_post_files,
        custom_tool_files: summary.custom_tool_files,
    })
}

fn unpack_and_post_in_process(
    archive_path: &Path,
    extract_dir: &Path,
    setup_idx: usize,
) -> Result<ChipzUnpackPostObs, StepError> {
    let unpacked = unpack_chipz_bundle(archive_path, extract_dir)
        .map_err(|e| StepError::Execution(format!("unpack_chipz_bundle: {e}")))?;
    let proj = unpacked.project;
    let resolved_machine = resolve_project_machine_in(&proj, Some(extract_dir), None)
        .map_err(|e| StepError::Execution(format!("resolve unpacked machine: {e}")))?;
    let resolved_post =
        resolve_setup_post_profile_in(&proj, setup_idx, Some(extract_dir), None, None, None)
            .map_err(|e| StepError::Execution(format!("resolve unpacked post: {e}")))?;
    let cad = CadDocument::empty();
    let mut cache = ToolpathCache::new(64);
    let mut session = ProjectSession::new(proj);
    let batch = session.generate_blocking(&cad, Some(extract_dir), &mut cache, 1);
    if !batch.errors.is_empty() {
        return Err(StepError::Execution(format!(
            "unpacked generation errors: {:?}",
            batch.errors
        )));
    }
    let proj = session.doc();
    let files = post_process_project_setup(&SetupPostRequest {
        project: proj,
        setup_idx,
        cad_doc: &cad,
        cad_revision: 1,
        cache: &cache,
        post_profile: &resolved_post.profile,
        project_label: &proj.project_name,
        program_stem: "unpacked_job",
    })
    .map_err(|e| StepError::Execution(format!("post unpacked setup: {e}")))?;

    Ok(ChipzUnpackPostObs {
        unpacked_machine_file: proj.machine_file.clone(),
        unpacked_post_file: resolved_machine.machine.default_post_profile_file.clone(),
        resolved_machine_id: resolved_machine.machine.id,
        resolved_post_id: resolved_post.profile.id,
        posted_files: files,
    })
}

fn attempt_unpack_tampered_in_process(
    archive_path: &Path,
    extract_dir: &Path,
) -> ChipzUnsafeUnpackObs {
    match unpack_chipz_bundle(archive_path, extract_dir) {
        Ok(_) => ChipzUnsafeUnpackObs {
            rejected_unsafe_path: false,
            error_message: String::new(),
        },
        Err(err) => ChipzUnsafeUnpackObs {
            rejected_unsafe_path: matches!(err, BundleError::UnsafeEntryPath { .. }),
            error_message: err.to_string(),
        },
    }
}

fn load_portable_tools_in_process(project_path: &Path) -> Result<PortableToolsLoadObs, StepError> {
    let proj_dir = project_path.parent();
    let proj = ProjectDocument::load_from_path(project_path)
        .map_err(|e| StepError::Execution(format!("load portable tools project: {e}")))?;
    let resolved = chip_project::resolve_project_tools(&proj, proj_dir)
        .map_err(|e| StepError::Execution(format!("resolve_project_tools: {e}")))?;
    Ok(PortableToolsLoadObs {
        tools_file: proj.tools_file.clone(),
        resolved_tool_ids: resolved
            .effective_tools
            .iter()
            .map(|t| t.id.0.clone())
            .collect(),
        embedded_tool_ids: proj.tools.iter().map(|t| t.id.0.clone()).collect(),
    })
}

fn validate_portable_tools_ref_in_process(project_path: &Path) -> ProfileRefRejectObs {
    match ProjectDocument::load_from_path(project_path) {
        Ok(proj) => {
            let report = chip_project::validate_project(&proj, project_path.parent(), None);
            if report.is_valid() {
                ProfileRefRejectObs::default()
            } else {
                let msg = report
                    .diagnostics
                    .iter()
                    .map(|d| d.message.as_str())
                    .collect::<Vec<_>>()
                    .join("; ");
                ProfileRefRejectObs {
                    rejected: true,
                    error_code: classify_profile_ref_error(&msg),
                    error_message: msg,
                }
            }
        }
        Err(err) => {
            let msg = err.to_string();
            ProfileRefRejectObs {
                rejected: true,
                error_code: classify_profile_ref_error(&msg),
                error_message: msg,
            }
        }
    }
}

fn unpack_and_inspect_tools_in_process(
    archive_path: &Path,
    extract_dir: &Path,
) -> Result<PortableToolsLoadObs, StepError> {
    let unpacked = unpack_chipz_bundle(archive_path, extract_dir)
        .map_err(|e| StepError::Execution(format!("unpack_chipz_bundle: {e}")))?;
    let resolved = chip_project::resolve_project_tools(&unpacked.project, Some(extract_dir))
        .map_err(|e| StepError::Execution(format!("resolve unpacked tools: {e}")))?;
    Ok(PortableToolsLoadObs {
        tools_file: unpacked.project.tools_file.clone(),
        resolved_tool_ids: resolved
            .effective_tools
            .iter()
            .map(|t| t.id.0.clone())
            .collect(),
        embedded_tool_ids: unpacked
            .project
            .tools
            .iter()
            .map(|t| t.id.0.clone())
            .collect(),
    })
}
