//! Headless Fusion tool import, machine/post profile management, and coupled feeds & speeds
//! evaluation hooks on [`ChipCutterApp`].

use std::path::{Path, PathBuf};

use chip_machines::{
    MachineDefinition, MachineStorageError, clone_machine_definition, delete_user_machine_in,
    export_machine_to_path, import_machine_from_path_in, load_available_machines_in,
    resolve_machine_definition_in, save_user_machine_in,
};
use chip_post::{
    PostError, PostProfile, clone_post_profile, delete_user_post_profile_in,
    export_post_profile_to_path, import_post_profile_from_path_in, load_available_post_profiles_in,
    save_user_post_profile_in,
};
use chip_project::mark_ops_dirty_with_rest;
use chip_tools::{
    AUTO_MATERIAL_PRESET_ID, ChipThinningHint, CuttingPreset, FusionImportError,
    FusionImportReport, PresetMatchQuality, ProjectMaterialSelection, SurfaceSpeedPresetSpec, Tool,
    ToolId, compute_adaptive_thinning_feed, compute_radial_chip_thinning,
    match_best_preset_for_material, match_best_preset_with_quality, resolve_workpiece_material,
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

impl ChipCutterApp {
    fn upsert_custom_machine(&mut self, machine: &MachineDefinition, select_if_inserted: bool) {
        if let Some(existing) = self
            .machines
            .iter_mut()
            .find(|m| !m.is_builtin && m.id.eq_ignore_ascii_case(&machine.id))
        {
            *existing = machine.clone();
        } else {
            self.machines.push(machine.clone());
            if select_if_inserted {
                self.modals.machine_manager.selected_idx = self.machines.len().saturating_sub(1);
            }
        }
    }

    fn upsert_custom_post_profile(
        &mut self,
        profile: &PostProfile,
        fallback_discovered: Option<Vec<PostProfile>>,
        select_if_inserted: bool,
    ) {
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        let profiles = tab.gcode_panel.available_profiles_mut();
        if profiles.is_empty()
            && let Some(discovered) = fallback_discovered
        {
            *profiles = discovered;
        }
        if let Some(existing) = profiles
            .iter_mut()
            .find(|p| !p.is_builtin && p.id.eq_ignore_ascii_case(&profile.id))
        {
            *existing = profile.clone();
        } else {
            profiles.push(profile.clone());
            if select_if_inserted {
                self.modals.post_profile_inspector.selected_idx = profiles.len().saturating_sub(1);
            }
        }
        tab.gcode_panel.invalidate_preview();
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
        for t in &rep.library.tools {
            if self.global_tool_catalog.is_builtin(&t.id) {
                continue;
            }
            if let Some(existing) = self.user_global_tools.tool_mut(&t.id) {
                *existing = t.clone();
            } else {
                self.user_global_tools.tools.push(t.clone());
            }
        }
        self.user_global_tools.sort_deterministically();
        self.sync_active_machine_tools();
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
        let source = self
            .machines
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(source_id))
            .cloned()
            .or_else(|| {
                resolve_machine_definition_in(
                    source_id,
                    Some(config_dir),
                    self.active_project_dir(),
                )
                .ok()
            })
            .ok_or_else(|| MachineStorageError::UnknownMachine {
                id_or_path: source_id.to_string(),
            })?;

        let cloned = clone_machine_definition(&source, new_id, new_name)?;
        let _ = save_user_machine_in(&cloned, config_dir)?;
        self.upsert_custom_machine(&cloned, true);

        let msg = format!(
            "Created editable custom machine '{}' ({}) with {} tools.",
            cloned.name,
            cloned.id,
            cloned.tools.len()
        );
        self.push_log(format!("[MACHINES] {msg}"));
        self.modals.machine_manager.status_banner = Some((false, msg));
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
        let path = save_user_machine_in(machine, config_dir)?;
        self.upsert_custom_machine(machine, false);
        Ok(path)
    }

    /// Deletes custom machine `id` strictly inside caller-supplied `config_dir`.
    /// Built-in IDs are rejected with [`MachineStorageError::BuiltInReadOnly`].
    pub fn delete_machine_headless(
        &mut self,
        id: &str,
        config_dir: &Path,
    ) -> Result<(), MachineStorageError> {
        delete_user_machine_in(id, config_dir)?;
        self.machines
            .retain(|m| m.is_builtin || !m.id.eq_ignore_ascii_case(id));
        if self.modals.machine_manager.selected_idx >= self.machines.len() {
            self.modals.machine_manager.selected_idx = self.machines.len().saturating_sub(1);
        }
        self.push_log(format!("[MACHINES] Deleted custom machine '{id}'."));
        Ok(())
    }

    /// Lists all available machines (built-ins + custom profiles strictly in `config_dir`).
    pub fn load_available_machines_headless(&self, config_dir: &Path) -> Vec<MachineDefinition> {
        load_available_machines_in(Some(config_dir), self.active_project_dir())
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
        let existing: Vec<String> = self
            .load_available_machines_headless(config_dir)
            .into_iter()
            .map(|m| m.id)
            .collect();
        let imported = import_machine_from_path_in(src, config_dir, &existing, None)?;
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
        let discovered =
            load_available_post_profiles_in(Some(config_dir), self.active_project_dir());
        let source = self
            .tab_manager
            .active_tab()
            .and_then(|t| {
                t.gcode_panel
                    .available_profiles()
                    .iter()
                    .find(|p| p.id.eq_ignore_ascii_case(source_id))
            })
            .or_else(|| {
                discovered
                    .iter()
                    .find(|p| p.id.eq_ignore_ascii_case(source_id))
            })
            .cloned()
            .ok_or_else(|| PostError::UnknownProfile {
                id_or_path: source_id.to_string(),
            })?;

        let cloned = clone_post_profile(&source, new_id, new_name)?;
        let dest = save_user_post_profile_in(&cloned, config_dir)?;
        self.upsert_custom_post_profile(&cloned, Some(discovered), true);

        let msg = format!(
            "Cloned '{}' -> '{}' ({}) at '{}'.",
            source.name,
            cloned.name,
            cloned.id,
            dest.display()
        );
        self.push_log(format!("[POST] {msg}"));
        self.modals.post_profile_inspector.status_banner = Some((false, msg));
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
        let path = save_user_post_profile_in(profile, config_dir)?;
        self.upsert_custom_post_profile(profile, None, false);
        Ok(path)
    }

    /// Deletes custom post profile `id` strictly inside caller-supplied `config_dir`.
    /// Built-in IDs are rejected with [`PostError::BuiltInReadOnly`].
    pub fn delete_post_profile_headless(
        &mut self,
        id: &str,
        config_dir: &Path,
    ) -> Result<(), PostError> {
        delete_user_post_profile_in(id, config_dir)?;
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            let profiles = tab.gcode_panel.available_profiles_mut();
            profiles.retain(|p| p.is_builtin || !p.id.eq_ignore_ascii_case(id));
            if self.modals.post_profile_inspector.selected_idx >= profiles.len() {
                self.modals.post_profile_inspector.selected_idx = profiles.len().saturating_sub(1);
            }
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
        let existing: Vec<String> = self
            .load_available_post_profiles_headless(config_dir)
            .into_iter()
            .map(|p| p.id)
            .collect();
        let imported = import_post_profile_from_path_in(src, config_dir, &existing)?;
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

    /// Inserts or updates a user tool in the headless app's in-memory global tool library and
    /// rebuilds `self.global_tool_catalog` / `self.global_tools` without writing to `$HOME`.
    pub fn add_user_global_tool_headless(&mut self, tool: Tool) -> Result<(), String> {
        if self.global_tool_catalog.is_builtin(&tool.id) {
            return Err(format!(
                "cannot shadow built-in global tool '{}'",
                tool.id.0
            ));
        }
        if let Some(existing) = self.user_global_tools.tool_mut(&tool.id) {
            *existing = tool;
        } else {
            self.user_global_tools.tools.push(tool);
        }
        self.user_global_tools.sort_deterministically();
        self.sync_active_machine_tools();
        Ok(())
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

        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        if tab
            .project()
            .setups
            .get(setup_idx)
            .and_then(|s| s.operations.get(op_idx))
            .is_none()
        {
            return Err(format!("operation ({setup_idx}, {op_idx}) out of bounds"));
        }

        let (project, history) = tab.legacy_doc_and_history_mut();
        history.record_before_edit("Assign Operation Tool", None, project);
        project.ensure_tool_embedded(&tool);
        let proj_mat = project.effective_workpiece_material();
        let next_preset_id = match match_best_preset_with_quality(&tool, &proj_mat) {
            Some(m) if m.quality != PresetMatchQuality::Mismatch => m.preset.id.clone(),
            _ => AUTO_MATERIAL_PRESET_ID.to_string(),
        };
        if let Some(op) = project
            .setups
            .get_mut(setup_idx)
            .and_then(|s| s.operations.get_mut(op_idx))
        {
            op.tool_id = Some(tool.id.clone());
            op.preset_id = Some(next_preset_id);
        }
        if let Some(setup) = project.setups.get_mut(setup_idx) {
            mark_ops_dirty_with_rest(setup, &[op_idx]);
        }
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
        tab.project()
            .setups
            .get(setup_idx)
            .and_then(|s| s.operations.get(op_idx))?;

        let (project, history) = tab.legacy_doc_and_history_mut();
        history.record_before_edit("Save Derived Material Preset", None, project);
        let maybe_embed = project.setups[setup_idx].operations[op_idx]
            .tool_id
            .as_ref()
            .filter(|tid| project.tool(tid).is_none())
            .and_then(|tid| self.global_tools.tool(tid))
            .cloned();
        if let Some(gt) = maybe_embed {
            project.ensure_tool_embedded(&gt);
        }
        let new_id = project.materialize_derived_preset_for_op(setup_idx, op_idx, max_rpm)?;
        project.setups[setup_idx].operations[op_idx]
            .feed_overrides
            .clear_all();
        mark_ops_dirty_with_rest(&mut project.setups[setup_idx], &[op_idx]);
        Some(new_id)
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
        {
            let (project, history) = tab.legacy_doc_and_history_mut();
            history.record_before_edit("Switch Machine (Keep Tools)", None, project);
            let _ = project.apply_machine_tool_swap(
                &commit.target_machine,
                commit.sync_setups,
                &commit.choices,
                commit.prune_replaced_unused,
            );
        }
        tab.workers.cached_frame_geo = None;
        self.sync_active_machine_tools();
        true
    }
}
