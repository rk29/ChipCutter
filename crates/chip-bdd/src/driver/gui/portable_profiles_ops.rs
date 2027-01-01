//! Headless `ChipCutterApp` GUI driver handlers for machine preamble/postamble overrides,
//! divergence policies, unambiguous portable profile references, precedence, and transitive
//! `.chipz` pack/unpack.

use std::path::Path;

use chip_cad::CadDocument;
use chip_machines::MachineLibraryError;
use chip_project::{BundleError, PostProfileRef, ProjectDocument, ToolpathCache};

use crate::{
    driver::{
        DriverKind,
        gui::{GuiDriver, GuiWorkerPermit, HEADLESS_GUI_TIMEOUT},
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
        AmbiguousProfileRefSurface, MissingExternalProfileKind, PreambleDivergencePolicy,
        ProfileRefBoundaryFault,
    },
};

impl GuiDriver {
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
                self.gui_inspect_machine(&config_root, project_dir.as_deref(), &machine_id)?,
            )),
            PortableProfilesRequest::SetMachinePreamble {
                config_root,
                machine_id,
                header,
                footer,
            } => Ok(PortableProfilesOutcome::MachineMutation(
                self.gui_set_machine_preamble(&config_root, &machine_id, header, footer)?,
            )),
            PortableProfilesRequest::SwitchMachineDefaultPost {
                config_root,
                machine_id,
                target_post_id,
                policy,
            } => Ok(PortableProfilesOutcome::MachinePostSwitch(
                self.gui_switch_machine_post(&config_root, &machine_id, &target_post_id, policy)?,
            )),
            PortableProfilesRequest::PostCustomMachineSetup {
                config_root,
                project,
                setup_idx,
                explicit_override_post_id,
            } => Ok(PortableProfilesOutcome::PortablePost(
                self.gui_post_custom_setup(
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
                self.gui_load_and_post_portable(&project_path, setup_idx)?,
            )),
            PortableProfilesRequest::ProbeAmbiguousSurface {
                surface,
                payload_path,
                ..
            } => self.gui_probe_ambiguous(surface, payload_path.as_deref()),
            PortableProfilesRequest::ProbeBoundaryFault {
                fault,
                payload_path,
            } => Ok(PortableProfilesOutcome::RefReject(
                self.gui_probe_boundary_fault(fault, &payload_path),
            )),
            PortableProfilesRequest::ProbeMissingExternalProfile { kind, project_path } => Ok(
                PortableProfilesOutcome::RefReject(self.gui_probe_missing(kind, &project_path)),
            ),
            PortableProfilesRequest::CheckProfilePrecedence {
                config_root,
                project_dir,
                custom_post_id,
            } => Ok(PortableProfilesOutcome::Precedence(
                self.gui_check_precedence(&config_root, &project_dir, &custom_post_id)?,
            )),
            PortableProfilesRequest::PackPortableChipz {
                project_path,
                archive_path,
            } => Ok(PortableProfilesOutcome::ChipzPack(
                self.gui_pack_portable(&project_path, &archive_path)?,
            )),
            PortableProfilesRequest::UnpackChipzAndPost {
                archive_path,
                extract_dir,
                setup_idx,
            } => Ok(PortableProfilesOutcome::ChipzUnpackPost(
                self.gui_unpack_and_post(&archive_path, &extract_dir, setup_idx)?,
            )),
            PortableProfilesRequest::AttemptUnpackTamperedChipz {
                archive_path,
                extract_dir,
            } => Ok(PortableProfilesOutcome::ChipzUnsafeUnpack(
                self.gui_attempt_unpack_tampered(&archive_path, &extract_dir),
            )),
            PortableProfilesRequest::LoadPortableToolsProject { project_path } => {
                Ok(PortableProfilesOutcome::PortableToolsLoaded(
                    self.gui_load_portable_tools(&project_path)?,
                ))
            }
            PortableProfilesRequest::ValidatePortableToolsRef { project_path } => Ok(
                PortableProfilesOutcome::RefReject(self.gui_validate_portable_tools(&project_path)),
            ),
            PortableProfilesRequest::UnpackChipzAndInspectTools {
                archive_path,
                extract_dir,
            } => Ok(PortableProfilesOutcome::PortableToolsLoaded(
                self.gui_unpack_and_inspect_tools(&archive_path, &extract_dir)?,
            )),
        }
    }

    fn gui_inspect_machine(
        &self,
        config_root: &Path,
        project_dir: Option<&Path>,
        machine_id: &str,
    ) -> Result<MachinePreambleInspectObs, StepError> {
        let mdir = config_root.join("machines");
        let pdir = config_root.join("posts");
        let eff = self
            .app
            .inspect_machine_effective_gcode_headless(
                machine_id,
                Some(&mdir),
                Some(&pdir),
                project_dir,
            )
            .map_err(StepError::Execution)?;
        let machines = self.app.load_available_machines_headless(&mdir);
        let default_post = machines
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(machine_id))
            .map(|m| m.default_post_profile.clone())
            .unwrap_or_default();
        Ok(MachinePreambleInspectObs {
            machine_id: machine_id.to_string(),
            default_post_profile: default_post,
            program_header: eff.program_header,
            program_footer: eff.program_footer,
            preamble_source: Some(eff.source),
        })
    }

    fn gui_set_machine_preamble(
        &mut self,
        config_root: &Path,
        machine_id: &str,
        header: Option<Vec<String>>,
        footer: Option<Vec<String>>,
    ) -> Result<MachinePreambleMutationObs, StepError> {
        let mdir = config_root.join("machines");
        match self
            .app
            .update_machine_program_gcode_headless(machine_id, header, footer, &mdir)
        {
            Ok(_) => {
                let inspect = self.gui_inspect_machine(config_root, None, machine_id)?;
                Ok(MachinePreambleMutationObs {
                    rejected_builtin_read_only: false,
                    error_message: String::new(),
                    inspect_after: Some(inspect),
                })
            }
            Err(err) => Ok(MachinePreambleMutationObs {
                rejected_builtin_read_only: matches!(
                    err,
                    MachineLibraryError::BuiltInReadOnly { .. }
                ),
                error_message: err.to_string(),
                inspect_after: None,
            }),
        }
    }

    fn gui_switch_machine_post(
        &mut self,
        config_root: &Path,
        machine_id: &str,
        target_post_id: &str,
        policy: Option<PreambleDivergencePolicy>,
    ) -> Result<MachinePostSwitchObs, StepError> {
        let mdir = config_root.join("machines");
        let pdir = config_root.join("posts");
        let target_ref = PostProfileRef::preset_id(target_post_id)
            .map_err(|e| StepError::Execution(format!("target post ref: {e}")))?;
        let res = self.app.switch_machine_default_post_headless(
            machine_id,
            target_ref,
            policy.map(to_domain_policy),
            &mdir,
            Some(&pdir),
        );
        let (confirmation_required, error_message) = match res {
            Ok(_) => (false, String::new()),
            Err(err @ MachineLibraryError::PostSwitchGCodeDivergence(_)) => (true, err.to_string()),
            Err(other) => (false, other.to_string()),
        };
        let after = self.gui_inspect_machine(config_root, None, machine_id)?;
        Ok(MachinePostSwitchObs {
            confirmation_required,
            error_message,
            resulting_default_post: after.default_post_profile,
            effective_header: after.program_header,
            effective_footer: after.program_footer,
            preamble_source: after.preamble_source,
        })
    }

    fn gui_post_custom_setup(
        &mut self,
        config_root: &Path,
        project: &ProjectDocument,
        setup_idx: usize,
        explicit_override_post_id: Option<&str>,
    ) -> Result<PortablePostObs, StepError> {
        let mdir = config_root.join("machines");
        let pdir = config_root.join("posts");
        let cad = CadDocument::empty();
        self.install_scene_for_driver(project, &cad, 1, &ToolpathCache::new(64), setup_idx);
        {
            let _permit = GuiWorkerPermit::acquire();
            let _ = self
                .app
                .generate_filtered_and_wait_headless(&self.ctx, None, None, HEADLESS_GUI_TIMEOUT)
                .map_err(|e| StepError::Execution(format!("GUI generate custom setup: {e}")))?;
        }
        let override_ref = explicit_override_post_id
            .map(PostProfileRef::preset_id)
            .transpose()
            .map_err(|e| StepError::Execution(format!("override post ref: {e}")))?;
        let posted_files = self
            .app
            .post_setup_with_profile_dirs_headless(
                setup_idx,
                override_ref.as_ref(),
                Some(&mdir),
                Some(&pdir),
                "gui_custom_job",
            )
            .map_err(StepError::Execution)?;
        Ok(PortablePostObs {
            resolved_machine_id: project.effective_machine_id().to_string(),
            resolved_machine_name: project.effective_machine_id().to_string(),
            posted_files,
        })
    }

    fn gui_load_and_post_portable(
        &mut self,
        project_path: &Path,
        setup_idx: usize,
    ) -> Result<PortablePostObs, StepError> {
        let opened = self
            .app
            .open_project_headless(project_path)
            .map_err(|e| StepError::Execution(format!("GUI open portable project: {e}")))?;
        let resolved_machine =
            chip_project::resolve_project_machine_in(&opened, project_path.parent(), None)
                .map_err(|e| StepError::Execution(format!("resolve opened machine: {e}")))?;
        {
            let _permit = GuiWorkerPermit::acquire();
            let _ = self
                .app
                .generate_filtered_and_wait_headless(&self.ctx, None, None, HEADLESS_GUI_TIMEOUT)
                .map_err(|e| StepError::Execution(format!("GUI generate portable: {e}")))?;
        }
        let posted_files = self
            .app
            .post_setup_with_profile_dirs_headless(setup_idx, None, None, None, "gui_portable_job")
            .map_err(StepError::Execution)?;
        Ok(PortablePostObs {
            resolved_machine_id: resolved_machine.machine.id,
            resolved_machine_name: resolved_machine.machine.name,
            posted_files,
        })
    }

    fn gui_probe_ambiguous(
        &mut self,
        surface: AmbiguousProfileRefSurface,
        payload_path: Option<&Path>,
    ) -> Result<PortableProfilesOutcome, StepError> {
        match surface {
            AmbiguousProfileRefSurface::CliMutuallyExclusive => Err(not_applicable(
                DriverKind::Gui,
                "CLI-only mutually exclusive flag validation",
            )),
            AmbiguousProfileRefSurface::McpMutuallyExclusive => Err(not_applicable(
                DriverKind::Gui,
                "MCP-only mutually exclusive argument validation",
            )),
            AmbiguousProfileRefSurface::ProjectMachineToml
            | AmbiguousProfileRefSurface::SetupPostToml => {
                let path = payload_path
                    .ok_or_else(|| StepError::Execution("missing TOML path".to_string()))?;
                let obs = match self.app.open_project_headless(path) {
                    Ok(_) => ProfileRefRejectObs::default(),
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
                    .ok_or_else(|| StepError::Execution("missing machine path".to_string()))?;
                let tmp_cfg = self.workspaces.alloc_dir("bdd_gui_ambig_mach")?;
                let obs = match self.app.import_machine_headless(path, &tmp_cfg) {
                    Ok(_) => ProfileRefRejectObs::default(),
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

    fn gui_probe_boundary_fault(
        &mut self,
        _fault: ProfileRefBoundaryFault,
        payload_path: &Path,
    ) -> ProfileRefRejectObs {
        match self.app.open_project_headless(payload_path) {
            Ok(_) => ProfileRefRejectObs::default(),
            Err(e) => {
                let msg = e.to_string();
                ProfileRefRejectObs {
                    rejected: true,
                    error_code: classify_profile_ref_error(&msg),
                    error_message: msg,
                }
            }
        }
    }

    fn gui_probe_missing(
        &mut self,
        _kind: MissingExternalProfileKind,
        project_path: &Path,
    ) -> ProfileRefRejectObs {
        if let Err(e) = self.app.open_project_headless(project_path) {
            let msg = e.to_string();
            return ProfileRefRejectObs {
                rejected: true,
                error_code: classify_profile_ref_error(&msg),
                error_message: msg,
            };
        }
        match self
            .app
            .post_setup_with_profile_dirs_headless(0, None, None, None, "missing_probe")
        {
            Ok(_) => ProfileRefRejectObs::default(),
            Err(msg) => ProfileRefRejectObs {
                rejected: true,
                error_code: classify_profile_ref_error(&msg),
                error_message: msg,
            },
        }
    }

    fn gui_check_precedence(
        &mut self,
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
        let _ = self
            .app
            .open_project_headless(&sentinel)
            .map_err(|e| StepError::Execution(format!("GUI open sentinel: {e}")))?;
        let posts_dir = config_root.join("posts");
        let machs_dir = config_root.join("machines");
        let posts = self.app.load_available_post_profiles_headless(&posts_dir);
        let custom = posts
            .iter()
            .find(|p| p.id.eq_ignore_ascii_case(custom_post_id))
            .ok_or_else(|| {
                StepError::Execution(format!("custom post '{custom_post_id}' missing in GUI"))
            })?;
        let grbl = posts
            .iter()
            .find(|p| p.id.eq_ignore_ascii_case("grbl"))
            .ok_or_else(|| StepError::Execution("built-in grbl missing in GUI".to_string()))?;
        let machines = self.app.load_available_machines_headless(&machs_dir);
        let generic = machines
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case("generic"))
            .ok_or_else(|| StepError::Execution("built-in generic missing in GUI".to_string()))?;
        Ok(ProfilePrecedenceObs {
            resolved_custom_coord_decimals: custom.coord_decimals,
            resolved_custom_name: custom.name.clone(),
            builtin_grbl_is_builtin: grbl.is_builtin,
            builtin_grbl_coord_decimals: grbl.coord_decimals,
            builtin_machine_is_builtin: generic.is_builtin,
            builtin_machine_x_travel_mm: generic.travel_mm.x_mm,
        })
    }

    fn gui_pack_portable(
        &mut self,
        project_path: &Path,
        archive_path: &Path,
    ) -> Result<ChipzPackObs, StepError> {
        let _ = self
            .app
            .open_project_headless(project_path)
            .map_err(|e| StepError::Execution(format!("GUI open for pack: {e}")))?;
        let summary = self
            .app
            .export_chipz_summary_headless(archive_path, false)
            .map_err(|e| StepError::Execution(format!("GUI export_chipz_summary: {e}")))?;
        let entries = list_zip_entries(archive_path).map_err(StepError::Execution)?;
        Ok(ChipzPackObs {
            archive_entries: entries,
            custom_machine_files: summary.custom_machine_files,
            custom_post_files: summary.custom_post_files,
            custom_tool_files: summary.custom_tool_files,
        })
    }

    fn gui_unpack_and_post(
        &mut self,
        archive_path: &Path,
        extract_dir: &Path,
        setup_idx: usize,
    ) -> Result<ChipzUnpackPostObs, StepError> {
        let unpacked = self
            .app
            .open_chipz_headless(archive_path, extract_dir)
            .map_err(|e| StepError::Execution(format!("GUI open_chipz_headless: {e}")))?;
        let resolved_machine =
            chip_project::resolve_project_machine_in(&unpacked, Some(extract_dir), None)
                .map_err(|e| StepError::Execution(format!("resolve unpacked machine: {e}")))?;
        let resolved_post = chip_project::resolve_setup_post_profile_in(
            &unpacked,
            setup_idx,
            Some(extract_dir),
            None,
            None,
            None,
        )
        .map_err(|e| StepError::Execution(format!("resolve unpacked post: {e}")))?;
        {
            let _permit = GuiWorkerPermit::acquire();
            let _ = self
                .app
                .generate_filtered_and_wait_headless(&self.ctx, None, None, HEADLESS_GUI_TIMEOUT)
                .map_err(|e| StepError::Execution(format!("GUI generate unpacked: {e}")))?;
        }
        let posted_files = self
            .app
            .post_setup_with_profile_dirs_headless(setup_idx, None, None, None, "gui_unpacked_job")
            .map_err(StepError::Execution)?;
        Ok(ChipzUnpackPostObs {
            unpacked_machine_file: unpacked.machine_file.clone(),
            unpacked_post_file: resolved_machine.machine.default_post_profile_file.clone(),
            resolved_machine_id: resolved_machine.machine.id,
            resolved_post_id: resolved_post.profile.id,
            posted_files,
        })
    }

    fn gui_attempt_unpack_tampered(
        &mut self,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> ChipzUnsafeUnpackObs {
        match self.app.open_chipz_headless(archive_path, extract_dir) {
            Ok(_) => ChipzUnsafeUnpackObs::default(),
            Err(err) => ChipzUnsafeUnpackObs {
                rejected_unsafe_path: matches!(err, BundleError::UnsafeEntryPath { .. }),
                error_message: err.to_string(),
            },
        }
    }

    fn gui_load_portable_tools(
        &mut self,
        project_path: &Path,
    ) -> Result<PortableToolsLoadObs, StepError> {
        let proj = self
            .app
            .open_project_headless(project_path)
            .map_err(|e| StepError::Execution(format!("GUI open portable tools project: {e}")))?;
        let _ = self.app.open_project_tools_tab();
        let resolved_tool_ids = self
            .app
            .active_tool_library_tab()
            .map(|tl| tl.library.tools.iter().map(|t| t.id.0.clone()).collect())
            .unwrap_or_default();
        Ok(PortableToolsLoadObs {
            tools_file: proj.tools_file.clone(),
            resolved_tool_ids,
            embedded_tool_ids: proj.tools.iter().map(|t| t.id.0.clone()).collect(),
        })
    }

    fn gui_validate_portable_tools(&mut self, project_path: &Path) -> ProfileRefRejectObs {
        match self.app.open_project_headless(project_path) {
            Ok(_) => ProfileRefRejectObs::default(),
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

    fn gui_unpack_and_inspect_tools(
        &mut self,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> Result<PortableToolsLoadObs, StepError> {
        let unpacked = self
            .app
            .open_chipz_headless(archive_path, extract_dir)
            .map_err(|e| StepError::Execution(format!("GUI open_chipz_headless: {e}")))?;
        let _ = self.app.open_project_tools_tab();
        let resolved_tool_ids = self
            .app
            .active_tool_library_tab()
            .map(|tl| tl.library.tools.iter().map(|t| t.id.0.clone()).collect())
            .unwrap_or_default();
        Ok(PortableToolsLoadObs {
            tools_file: unpacked.tools_file.clone(),
            resolved_tool_ids,
            embedded_tool_ids: unpacked.tools.iter().map(|t| t.id.0.clone()).collect(),
        })
    }
}
