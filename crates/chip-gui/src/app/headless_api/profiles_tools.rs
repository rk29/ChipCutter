//! Headless Fusion tool import, machine/post profile management, and coupled feeds & speeds
//! evaluation hooks on [`ChipCutterApp`].

use std::path::{Path, PathBuf};

use chip_machines::{
    MachineDefinition, MachineLibraryCommand, MachineLibraryError, MachineLibraryOutcome,
    MachineLibrarySession, MachineStorageError, export_machine_to_path, load_available_machines_in,
};
use chip_post::{
    PostError, PostProfile, PostProfileCommand, PostProfileError, PostProfileOutcome,
    PostProfileSession, export_post_profile_to_path, load_available_post_profiles_in,
};
use chip_project::{CommandOutcome, MachineLibraryDriftReport, ProjectCommand};
use chip_tools::{
    ChipThinningHint, CuttingPreset, FusionImportError, FusionImportReport,
    ProjectMaterialSelection, SurfaceSpeedPresetSpec, Tool, ToolId, ToolLibraryCommand,
    compute_adaptive_thinning_feed, compute_radial_chip_thinning, match_best_preset_for_material,
    resolve_workpiece_material,
};

use crate::app::ChipCutterApp;

/// Coupled SFM/RPM/chipload/feed kinematics and radial chip-thinning evaluation from
/// [`ChipCutterApp::evaluate_coupled_preset_headless`].
#[derive(Debug, Clone)]
pub struct HeadlessFeedsEval {
    pub preset_after_vc_lock: CuttingPreset,
    pub preset_after_vc_unlock: CuttingPreset,
    pub preset_after_rpm: CuttingPreset,
    pub preset_after_fz: CuttingPreset,
    pub preset_after_vf: CuttingPreset,
    pub thinning_hint: Option<ChipThinningHint>,
    pub no_thinning_hint: Option<ChipThinningHint>,
    pub adaptive_feed: f64,
}

fn map_machine_lib_err(err: MachineLibraryError) -> MachineStorageError {
    match err {
        MachineLibraryError::BuiltInReadOnly { id } => MachineStorageError::BuiltInReadOnly { id },
        MachineLibraryError::InvalidMachineId { id } => {
            MachineStorageError::InvalidMachineId { id }
        }
        MachineLibraryError::MachineNotFound { id } => {
            MachineStorageError::UnknownMachine { id_or_path: id }
        }
        MachineLibraryError::MachineAlreadyExists { id } => {
            MachineStorageError::MachineAlreadyExists { id }
        }
        MachineLibraryError::PostSwitchGCodeDivergence(_) => MachineStorageError::Validation {
            id: String::new(),
            message: err.to_string(),
        },
        MachineLibraryError::Storage(e) => e,
    }
}

fn map_post_lib_err(err: PostProfileError) -> PostError {
    match err {
        PostProfileError::BuiltInReadOnly { id } => PostError::BuiltInReadOnly { id },
        PostProfileError::InvalidProfileId { id } => PostError::InvalidProfileId { id },
        PostProfileError::ProfileNotFound { id } => PostError::UnknownProfile { id_or_path: id },
        PostProfileError::ProfileAlreadyExists { id } => PostError::InvalidProfileId { id },
        PostProfileError::Validation { id, message } => PostError::Validation { id, message },
        PostProfileError::Post(e) => e,
    }
}

fn find_text_center_in_shapes(
    shapes: &[egui::epaint::ClippedShape],
    needle: &str,
) -> Option<egui::Pos2> {
    fn visit(shape: &egui::Shape, needle: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == needle => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            egui::Shape::Vec(v) => v.iter().find_map(|s| visit(s, needle)),
            _ => None,
        }
    }
    shapes.iter().find_map(|cs| visit(&cs.shape, needle))
}

impl ChipCutterApp {
    fn exec_machine_lib_cmd(
        &self,
        config_dir: &Path,
        cmd: MachineLibraryCommand,
    ) -> Result<MachineLibraryOutcome, MachineStorageError> {
        let mut session =
            MachineLibrarySession::load(Some(config_dir.to_path_buf()), self.active_project_dir());
        session.execute(cmd).map_err(map_machine_lib_err)
    }

    fn exec_post_lib_cmd(
        &self,
        config_dir: &Path,
        cmd: PostProfileCommand,
    ) -> Result<PostProfileOutcome, PostError> {
        let mut session =
            PostProfileSession::load(Some(config_dir.to_path_buf()), self.active_project_dir());
        session.execute(cmd).map_err(map_post_lib_err)
    }

    fn upsert_custom_machine(&mut self, machine: &MachineDefinition, _select_if_inserted: bool) {
        if let Some(existing) = self
            .machines
            .iter_mut()
            .find(|m| !m.is_builtin && m.id.eq_ignore_ascii_case(&machine.id))
        {
            *existing = machine.clone();
        } else {
            self.machines.push(machine.clone());
        }
    }

    fn upsert_custom_post_profile(
        &mut self,
        profile: &PostProfile,
        fallback_discovered: Option<Vec<PostProfile>>,
        _select_if_inserted: bool,
    ) {
        let mut profiles = self.post_profile_session.profiles().to_vec();
        if profiles.is_empty()
            && let Some(discovered) = fallback_discovered.clone()
        {
            profiles = discovered;
        }
        if let Some(existing) = profiles
            .iter_mut()
            .find(|p| !p.is_builtin && p.id.eq_ignore_ascii_case(&profile.id))
        {
            *existing = profile.clone();
        } else {
            profiles.push(profile.clone());
        }
        self.post_profile_session = PostProfileSession::in_memory(profiles);

        for tab in self.tab_manager.iter_project_tabs_mut() {
            let p_list = tab.gcode_panel.available_profiles_mut();
            if p_list.is_empty()
                && let Some(discovered) = fallback_discovered.clone()
            {
                *p_list = discovered;
            }
            if let Some(existing) = p_list
                .iter_mut()
                .find(|p| !p.is_builtin && p.id.eq_ignore_ascii_case(&profile.id))
            {
                *existing = profile.clone();
            } else {
                p_list.push(profile.clone());
            }
            tab.gcode_panel.invalidate_preview();
        }
    }

    /// Imports a Fusion 360 `.json` or `.tools` archive through
    /// [`crate::panels::tool_library::ToolLibraryModalState`] without OS dialogs or writing user
    /// config files, merging the imported tools into `self.global_tools`.
    pub fn import_fusion_tools_headless(
        &mut self,
        _file_ext: &str,
        bytes: &[u8],
        lib_name: &str,
    ) -> Result<FusionImportReport, FusionImportError> {
        let logs_target = match self.tab_manager.active_tab_mut() {
            Some(tab) => &mut tab.logs,
            None => &mut self.global_logs,
        };
        let rep = self.modals.tool_library.import_fusion_bytes_headless(
            bytes,
            lib_name,
            &mut self.global_tools,
            logs_target,
        )?;
        let _ = self.execute_tool_library_command(ToolLibraryCommand::ImportTools {
            tools: rep.library.tools.clone(),
            overwrite_existing: true,
        });
        Ok(rep)
    }

    /// Clones machine `source_id` into `new_id` / `new_name` and persists the custom `.machine.toml`
    /// exclusively inside caller-supplied `config_dir` (never touching `$HOME/.config/chipcutter`).
    /// Built-in target IDs are rejected with [`MachineStorageError::BuiltInReadOnly`].
    pub fn clone_machine_headless(
        &mut self,
        source_id: &str,
        new_id: &str,
        new_name: &str,
        config_dir: &Path,
    ) -> Result<MachineDefinition, MachineStorageError> {
        let out = self.exec_machine_lib_cmd(
            config_dir,
            MachineLibraryCommand::CloneMachine {
                source_id: source_id.to_string(),
                new_id: Some(new_id.to_string()),
                new_name: Some(new_name.to_string()),
            },
        )?;
        let MachineLibraryOutcome::MachineCloned { machine, .. } = out else {
            unreachable!("CloneMachine always yields MachineCloned");
        };
        let cloned = *machine;
        self.upsert_custom_machine(&cloned, true);

        let msg = format!(
            "Created editable custom machine '{}' ({}) with {} tools.",
            cloned.name,
            cloned.id,
            cloned.tools.len()
        );
        self.push_log(format!("[MACHINES] {msg}"));
        if let Some(mt) = self.tab_manager.active_machine_tab_mut() {
            mt.status_banner = Some((false, msg));
        }
        Ok(cloned)
    }

    /// Saves a machine definition strictly inside caller-supplied `config_dir` and updates the
    /// headless app's machine roster. Built-in profiles are rejected with
    /// [`MachineStorageError::BuiltInReadOnly`].
    pub fn save_machine_headless(
        &mut self,
        machine: &MachineDefinition,
        config_dir: &Path,
    ) -> Result<PathBuf, MachineStorageError> {
        let out = self.exec_machine_lib_cmd(
            config_dir,
            MachineLibraryCommand::SaveUserMachine {
                machine: Box::new(machine.clone()),
            },
        )?;
        let MachineLibraryOutcome::MachineSaved {
            machine: saved,
            persisted_path,
            ..
        } = out
        else {
            unreachable!("SaveUserMachine always yields MachineSaved");
        };
        self.upsert_custom_machine(&saved, false);
        Ok(persisted_path.unwrap_or_else(|| config_dir.join(format!("{}.machine.toml", saved.id))))
    }

    /// Deletes custom machine `id` strictly inside caller-supplied `config_dir`.
    /// Built-in IDs are rejected with [`MachineStorageError::BuiltInReadOnly`].
    pub fn delete_machine_headless(
        &mut self,
        id: &str,
        config_dir: &Path,
    ) -> Result<(), MachineStorageError> {
        let _ = self.exec_machine_lib_cmd(
            config_dir,
            MachineLibraryCommand::DeleteUserMachine { id: id.to_string() },
        )?;
        self.machines
            .retain(|m| m.is_builtin || !m.id.eq_ignore_ascii_case(id));
        self.push_log(format!("[MACHINES] Deleted custom machine '{id}'."));
        Ok(())
    }

    /// Lists all available machines (built-ins + custom profiles strictly in `config_dir`).
    pub fn load_available_machines_headless(&self, config_dir: &Path) -> Vec<MachineDefinition> {
        load_available_machines_in(Some(config_dir), self.active_project_dir())
    }

    /// Inspects the effective preamble/postamble G-code lines and provenance source of `machine_id`
    /// using isolated `user_machines_dir`, `user_posts_dir`, and optional `project_dir`.
    pub fn inspect_machine_effective_gcode_headless(
        &self,
        machine_id: &str,
        user_machines_dir: Option<&Path>,
        user_posts_dir: Option<&Path>,
        project_dir: Option<&Path>,
    ) -> Result<chip_project::EffectiveMachineGCode, String> {
        let proj_dir = project_dir.or_else(|| self.active_project_dir());
        let resolved = chip_project::resolve_machine_ref_in(
            &chip_project::MachineRef::preset_id(machine_id).map_err(|e| e.to_string())?,
            proj_dir,
            user_machines_dir,
            false,
        )
        .map_err(|e| e.to_string())?;
        chip_project::resolve_effective_machine_gcode_in(
            &resolved.machine,
            resolved.source_path.as_deref(),
            proj_dir,
            user_posts_dir,
        )
        .map_err(|e| e.to_string())
    }

    /// Updates or resets custom preamble/postamble override lines on `machine_id` strictly inside
    /// `user_machines_dir` through `MachineLibrarySession`.
    pub fn update_machine_program_gcode_headless(
        &mut self,
        machine_id: &str,
        program_header_override: Option<Vec<String>>,
        program_footer_override: Option<Vec<String>>,
        user_machines_dir: &Path,
    ) -> Result<MachineDefinition, MachineLibraryError> {
        let mut session = MachineLibrarySession::load(
            Some(user_machines_dir.to_path_buf()),
            self.active_project_dir(),
        );
        let out = session.execute(MachineLibraryCommand::UpdateProgramGCode {
            machine_id: machine_id.to_string(),
            program_header_override,
            program_footer_override,
        })?;
        let MachineLibraryOutcome::ProgramGCodeUpdated { machine, .. } = out else {
            unreachable!("UpdateProgramGCode always yields ProgramGCodeUpdated");
        };
        self.upsert_custom_machine(&machine, false);
        Ok(*machine)
    }

    /// Switches `machine_id`'s default post-processor reference with divergence checking strictly
    /// inside `user_machines_dir` / `user_posts_dir` through `MachineLibrarySession`.
    pub fn switch_machine_default_post_headless(
        &mut self,
        machine_id: &str,
        new_post: chip_project::PostProfileRef,
        policy: Option<chip_machines::PostSwitchGCodePolicy>,
        user_machines_dir: &Path,
        user_posts_dir: Option<&Path>,
    ) -> Result<MachineDefinition, MachineLibraryError> {
        let proj_dir = self.active_project_dir();
        let mut session =
            MachineLibrarySession::load(Some(user_machines_dir.to_path_buf()), proj_dir);
        let current = session.find(machine_id).cloned().ok_or_else(|| {
            MachineLibraryError::MachineNotFound {
                id: machine_id.to_string(),
            }
        })?;
        let (cur_post, _) = chip_project::resolve_machine_default_post_profile_in(
            &current,
            None,
            proj_dir,
            user_posts_dir,
            false,
        )
        .map_err(|e| {
            MachineLibraryError::Storage(MachineStorageError::Validation {
                id: machine_id.to_string(),
                message: e.to_string(),
            })
        })?;
        let (target_post, _) = chip_project::resolve_post_profile_ref_in(
            &new_post,
            proj_dir,
            proj_dir,
            user_posts_dir,
            false,
            false,
        )
        .map_err(|e| {
            MachineLibraryError::Storage(MachineStorageError::Validation {
                id: machine_id.to_string(),
                message: e.to_string(),
            })
        })?;
        let out = session.execute(MachineLibraryCommand::SwitchDefaultPostProfile {
            machine_id: machine_id.to_string(),
            new_post,
            current_post_header: cur_post.program_header,
            current_post_footer: cur_post.program_footer,
            new_post_header: target_post.program_header,
            new_post_footer: target_post.program_footer,
            policy,
        })?;
        let MachineLibraryOutcome::DefaultPostProfileSwitched { machine, .. } = out else {
            unreachable!("SwitchDefaultPostProfile always yields DefaultPostProfileSwitched");
        };
        self.upsert_custom_machine(&machine, false);
        Ok(*machine)
    }

    /// Post-processes `setup_idx` using canonical [`chip_project::resolve_setup_post_profile_in`]
    /// against explicit isolated `user_machines_dir` / `user_posts_dir` directories.
    pub fn post_setup_with_profile_dirs_headless(
        &mut self,
        setup_idx: usize,
        explicit_post_override: Option<&chip_project::PostProfileRef>,
        user_machines_dir: Option<&Path>,
        user_posts_dir: Option<&Path>,
        file_stem: &str,
    ) -> Result<Vec<chip_post::PostOutputFile>, String> {
        let proj_dir = self.active_project_dir().map(Path::to_path_buf);
        let project = self
            .tab_manager
            .active_tab()
            .ok_or_else(|| "no active project tab".to_string())?
            .project()
            .clone();
        let resolved = chip_project::resolve_setup_post_profile_in(
            &project,
            setup_idx,
            proj_dir.as_deref(),
            user_machines_dir,
            user_posts_dir,
            explicit_post_override,
        )
        .map_err(|e| e.to_string())?;
        self.post_setup_headless(setup_idx, Some(&resolved.profile), file_stem)
            .map_err(|e| e.to_string())
    }

    /// Exports machine profile `id` (resolved from `config_dir`) to `dest`.
    pub fn export_machine_headless(
        &self,
        id: &str,
        dest: &Path,
        config_dir: &Path,
    ) -> Result<(), MachineStorageError> {
        let machine = self
            .load_available_machines_headless(config_dir)
            .into_iter()
            .find(|m| m.id.eq_ignore_ascii_case(id))
            .ok_or_else(|| MachineStorageError::UnknownMachine {
                id_or_path: id.to_string(),
            })?;
        export_machine_to_path(&machine, dest)
    }

    /// Imports a `.machine.toml` profile from `src` strictly into `config_dir` and updates the
    /// headless app's machine roster.
    pub fn import_machine_headless(
        &mut self,
        src: &Path,
        config_dir: &Path,
    ) -> Result<MachineDefinition, MachineStorageError> {
        let out = self.exec_machine_lib_cmd(
            config_dir,
            MachineLibraryCommand::ImportMachine {
                source_path: src.to_path_buf(),
                id_override: None,
            },
        )?;
        let MachineLibraryOutcome::MachineImported { machine, .. } = out else {
            unreachable!("ImportMachine always yields MachineImported");
        };
        let imported = *machine;
        self.upsert_custom_machine(&imported, true);
        self.push_log(format!(
            "[MACHINES] Imported custom machine '{}' ({}).",
            imported.name, imported.id
        ));
        Ok(imported)
    }

    /// Clones post profile `source_id` into `new_id` / `new_name` and persists the custom
    /// `.post.toml` exclusively inside caller-supplied `config_dir` (never touching
    /// `$HOME/.config/chipcutter`). Built-in target IDs are rejected with
    /// [`PostError::BuiltInReadOnly`].
    pub fn clone_post_profile_headless(
        &mut self,
        source_id: &str,
        new_id: &str,
        new_name: &str,
        config_dir: &Path,
    ) -> Result<PostProfile, PostError> {
        let mut session =
            PostProfileSession::load(Some(config_dir.to_path_buf()), self.active_project_dir());
        let discovered = session.profiles().to_vec();
        let src_name = session
            .find(source_id)
            .map_or_else(|| source_id.to_string(), |p| p.name.clone());
        let out = session
            .execute(PostProfileCommand::ClonePostProfile {
                source_id: source_id.to_string(),
                new_id: Some(new_id.to_string()),
                new_name: Some(new_name.to_string()),
            })
            .map_err(map_post_lib_err)?;
        let PostProfileOutcome::ProfileCloned {
            profile,
            persisted_path,
            ..
        } = out
        else {
            unreachable!("ClonePostProfile always yields ProfileCloned");
        };
        let cloned = *profile;
        let dest_str = persisted_path.as_ref().map_or_else(
            || config_dir.display().to_string(),
            |p| p.display().to_string(),
        );
        self.upsert_custom_post_profile(&cloned, Some(discovered), true);

        let msg = format!(
            "Cloned '{}' -> '{}' ({}) at '{}'.",
            src_name, cloned.name, cloned.id, dest_str
        );
        self.push_log(format!("[POST] {msg}"));
        if let Some(pt) = self.tab_manager.active_post_tab_mut() {
            pt.status_banner = Some((false, msg));
        }
        Ok(cloned)
    }

    /// Saves a post profile strictly inside caller-supplied `config_dir` and updates the headless
    /// app's G-code preview panel profile list. Built-in profiles are rejected with
    /// [`PostError::BuiltInReadOnly`].
    pub fn save_post_profile_headless(
        &mut self,
        profile: &PostProfile,
        config_dir: &Path,
    ) -> Result<PathBuf, PostError> {
        let out = self.exec_post_lib_cmd(
            config_dir,
            PostProfileCommand::SaveUserPostProfile {
                profile: Box::new(profile.clone()),
            },
        )?;
        let PostProfileOutcome::ProfileSaved {
            profile: saved,
            persisted_path,
            ..
        } = out
        else {
            unreachable!("SaveUserPostProfile always yields ProfileSaved");
        };
        self.upsert_custom_post_profile(&saved, None, false);
        Ok(persisted_path.unwrap_or_else(|| config_dir.join(format!("{}.post.toml", saved.id))))
    }

    /// Deletes custom post profile `id` strictly inside caller-supplied `config_dir`.
    /// Built-in IDs are rejected with [`PostError::BuiltInReadOnly`].
    pub fn delete_post_profile_headless(
        &mut self,
        id: &str,
        config_dir: &Path,
    ) -> Result<(), PostError> {
        let _ = self.exec_post_lib_cmd(
            config_dir,
            PostProfileCommand::DeleteUserPostProfile { id: id.to_string() },
        )?;
        let mut kept = self.post_profile_session.profiles().to_vec();
        kept.retain(|p| p.is_builtin || !p.id.eq_ignore_ascii_case(id));
        self.post_profile_session = PostProfileSession::in_memory(kept);
        for tab in self.tab_manager.iter_project_tabs_mut() {
            let profiles = tab.gcode_panel.available_profiles_mut();
            profiles.retain(|p| p.is_builtin || !p.id.eq_ignore_ascii_case(id));
            tab.gcode_panel.invalidate_preview();
        }
        self.push_log(format!("[POST] Deleted custom post profile '{id}'."));
        Ok(())
    }

    /// Lists all available post profiles (built-ins + custom profiles strictly in `config_dir`).
    pub fn load_available_post_profiles_headless(&self, config_dir: &Path) -> Vec<PostProfile> {
        load_available_post_profiles_in(Some(config_dir), self.active_project_dir())
    }

    /// Exports post profile `id` (resolved from `config_dir`) to `dest`.
    pub fn export_post_profile_headless(
        &self,
        id: &str,
        dest: &Path,
        config_dir: &Path,
    ) -> Result<(), PostError> {
        let profile = self
            .load_available_post_profiles_headless(config_dir)
            .into_iter()
            .find(|p| p.id.eq_ignore_ascii_case(id))
            .ok_or_else(|| PostError::UnknownProfile {
                id_or_path: id.to_string(),
            })?;
        export_post_profile_to_path(&profile, dest)
    }

    /// Imports a `.post.toml` profile from `src` strictly into `config_dir` and updates the
    /// headless app's post-profile roster.
    pub fn import_post_profile_headless(
        &mut self,
        src: &Path,
        config_dir: &Path,
    ) -> Result<PostProfile, PostError> {
        let out = self.exec_post_lib_cmd(
            config_dir,
            PostProfileCommand::ImportPostProfile {
                source_path: src.to_path_buf(),
            },
        )?;
        let PostProfileOutcome::ProfileImported { profile, .. } = out else {
            unreachable!("ImportPostProfile always yields ProfileImported");
        };
        let imported = *profile;
        self.upsert_custom_post_profile(&imported, None, true);
        self.push_log(format!(
            "[POST] Imported custom post profile '{}' ({}).",
            imported.name, imported.id
        ));
        Ok(imported)
    }

    /// Evaluates coupled SFM/RPM/chipload/feed kinematics and radial chip thinning using the
    /// headless app's `lock_chipload` inspector preference.
    #[allow(clippy::too_many_arguments)]
    pub fn evaluate_coupled_preset_headless(
        &mut self,
        diameter_mm: f64,
        flutes: u32,
        vc_initial_m_min: f64,
        fz_initial_mm_tooth: f64,
        vc_updated_m_min: f64,
        rpm_updated: f64,
        fz_updated_mm_tooth: f64,
        vf_updated_mm_min: f64,
        stepover_mm: f64,
    ) -> HeadlessFeedsEval {
        let base = CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "headless_fs",
            name: "Headless Preset",
            material: "Aluminum 6061",
            diameter_mm,
            flutes,
            surface_speed_m_min: vc_initial_m_min,
            chipload_mm_tooth: fz_initial_mm_tooth,
            default_stepdown_mm: diameter_mm * 0.5,
            default_stepover_mm: stepover_mm,
            coolant_override: None,
        });

        let tab = self.ensure_active_tab_mut();
        tab.overlay_prefs.lock_chipload = true;
        let mut preset_after_vc_lock = base.clone();
        preset_after_vc_lock.set_surface_speed_m_min(
            vc_updated_m_min,
            diameter_mm,
            flutes,
            tab.overlay_prefs.lock_chipload,
        );

        tab.overlay_prefs.lock_chipload = false;
        let mut preset_after_vc_unlock = base.clone();
        preset_after_vc_unlock.set_surface_speed_m_min(
            vc_updated_m_min,
            diameter_mm,
            flutes,
            tab.overlay_prefs.lock_chipload,
        );

        tab.overlay_prefs.lock_chipload = true;
        let mut preset_after_rpm = base.clone();
        preset_after_rpm.set_spindle_rpm(
            rpm_updated,
            diameter_mm,
            flutes,
            tab.overlay_prefs.lock_chipload,
        );

        let mut preset_after_fz = base.clone();
        preset_after_fz.set_chipload_mm_tooth(fz_updated_mm_tooth, flutes);

        let mut preset_after_vf = base.clone();
        preset_after_vf.set_cutting_feed_mm_min(vf_updated_mm_min, flutes);

        let thinning_hint = compute_radial_chip_thinning(
            diameter_mm,
            stepover_mm,
            base.chipload_mm_tooth,
            base.cutting_feed_mm_min,
        );
        let no_thinning_hint = compute_radial_chip_thinning(
            diameter_mm,
            diameter_mm * 0.55,
            base.chipload_mm_tooth,
            base.cutting_feed_mm_min,
        );
        let adaptive_feed =
            compute_adaptive_thinning_feed(diameter_mm, stepover_mm, base.cutting_feed_mm_min, 2.5);

        HeadlessFeedsEval {
            preset_after_vc_lock,
            preset_after_vc_unlock,
            preset_after_rpm,
            preset_after_fz,
            preset_after_vf,
            thinning_hint,
            no_thinning_hint,
            adaptive_feed,
        }
    }

    /// Resolves `material_id` and selects the best matching cutting preset on `tool`.
    pub fn match_tool_preset_headless(&self, tool: &Tool, material_id: &str) -> Option<String> {
        let mat = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(material_id)));
        match_best_preset_for_material(tool, &mat).map(|p| p.id.clone())
    }

    /// Inserts or updates a user tool in the headless app's global tool library session and
    /// rebuilds `self.global_tool_catalog` / `self.global_tools` without writing to `$HOME`.
    pub fn add_user_global_tool_headless(&mut self, tool: Tool) -> Result<(), String> {
        self.execute_tool_library_command(ToolLibraryCommand::UpsertTool {
            tool: Box::new(tool),
        })
        .map(|_| ())
        .map_err(|e| e.to_string())
    }

    /// Returns the pending load-time machine setup drift report when the drift confirmation
    /// `ModalShell` dialog is open.
    pub fn pending_machine_drift_prompt(&self) -> Option<&MachineLibraryDriftReport> {
        self.modals
            .machine_library_drift_prompt
            .as_ref()
            .map(|p| &p.report)
    }

    fn click_machine_drift_modal_button(
        &mut self,
        ctx: &egui::Context,
        button_label: &str,
    ) -> bool {
        if self.modals.machine_library_drift_prompt.is_none() {
            return false;
        }
        let screen_rect =
            egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1280.0, 800.0));
        let mut button_pos = None;
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(screen_rect),
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| {
                self.show_machine_library_drift_modal(ui.ctx());
            });
            button_pos = find_text_center_in_shapes(&out.shapes, button_label);
            if button_pos.is_some() {
                break;
            }
        }
        let Some(pos) = button_pos else {
            return false;
        };
        for pressed in [true, false] {
            let input = egui::RawInput {
                screen_rect: Some(screen_rect),
                events: vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            };
            let _ = ctx.run_ui(input, |ui| {
                self.show_machine_library_drift_modal(ui.ctx());
            });
        }
        self.modals.machine_library_drift_prompt.is_none()
    }

    /// Drives the real `ModalShell` **`Re-Sync from Machine Setup`** button on the pending
    /// load-time drift prompt, returning `true` when the modal was open and confirmed.
    pub fn confirm_machine_drift_resync(&mut self, ctx: &egui::Context) -> bool {
        self.click_machine_drift_modal_button(ctx, "Re-Sync from Machine Setup")
    }

    /// Drives the real `ModalShell` **`Keep Project Values`** button on the pending load-time
    /// drift prompt, returning `true` when the modal was open and dismissed cleanly.
    pub fn keep_project_values_on_drift(&mut self, ctx: &egui::Context) -> bool {
        self.click_machine_drift_modal_button(ctx, "Keep Project Values")
    }

    /// Assigns `tool_id` from the unified global tool catalog (or embedded project tools) to
    /// `project.setups[setup_idx].operations[op_idx]` with atomic Undo, matching the Operation
    /// Inspector's `Active Cutter` picker behavior.
    pub fn assign_global_tool_to_op_headless(
        &mut self,
        setup_idx: usize,
        op_idx: usize,
        tool_id: &ToolId,
    ) -> Result<(), String> {
        let tool = self
            .tab_manager
            .active_tab()
            .and_then(|t| t.project().tool(tool_id))
            .or_else(|| self.global_tools.tool(tool_id))
            .cloned()
            .ok_or_else(|| {
                format!(
                    "tool '{}' not found in project or global catalog",
                    tool_id.0
                )
            })?;

        self.active_tab_mut_checked()?
            .execute_command(ProjectCommand::AssignOperationTool {
                setup_idx,
                op_idx,
                tool,
                preset_id: None,
                clear_feed_overrides: false,
            })
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Materializes the physics-derived cutting preset for
    /// `project.setups[setup_idx].operations[op_idx]` onto the embedded project tool with atomic
    /// Undo, mirroring the Operation Inspector `+ Save Preset` action.
    pub fn materialize_derived_preset_for_op_headless(
        &mut self,
        setup_idx: usize,
        op_idx: usize,
    ) -> Option<String> {
        let max_rpm = self.active_machine().map(|m| m.spindle.max_rpm);
        let tab = self.tab_manager.active_tab_mut()?;
        let tool_fallback = tab
            .project()
            .setups
            .get(setup_idx)
            .and_then(|s| s.operations.get(op_idx))?
            .tool_id
            .as_ref()
            .filter(|tid| tab.project().tool(tid).is_none())
            .and_then(|tid| self.global_tools.tool(tid))
            .cloned();

        match tab.execute_command(ProjectCommand::MaterializeOperationDerivedPreset {
            setup_idx,
            op_idx,
            tool_fallback,
            max_spindle_rpm: max_rpm,
        }) {
            Ok(CommandOutcome::OperationDerivedPresetMaterialized { preset_id, .. }) => {
                Some(preset_id)
            }
            _ => None,
        }
    }

    /// Confirms a pending `machine_tool_swap` modal switch while keeping existing global tools
    /// assigned to operations (equivalent to choosing "Keep Current Tool" for each row and
    /// confirming the machine switch).
    pub fn confirm_pending_machine_switch_keep_tools_headless(&mut self) -> bool {
        let Some(commit) = self.modals.machine_tool_swap.take_commit_keep_tools() else {
            return false;
        };
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return false;
        };
        let choices = commit
            .choices
            .into_iter()
            .map(|(k, v)| (k, chip_project::SwapToolChoice::from(v)))
            .collect();
        let ok = tab
            .execute_command_with_context(
                ProjectCommand::SwapProjectMachine {
                    target_machine_id: commit.target_machine.id.clone(),
                    target_machine_file: None,
                    target_machine_definition: Some(Box::new(commit.target_machine)),
                    sync_setups: commit.sync_setups,
                    choices,
                    prune_unused: commit.prune_replaced_unused,
                    undo_label: Some("Switch Machine (Keep Tools)".to_string()),
                },
                Some(&self.global_tools),
            )
            .is_ok();
        if !ok {
            return false;
        }
        tab.workers.cached_frame_geo = None;
        self.sync_active_machine_tools();
        true
    }
}
