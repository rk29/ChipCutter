use chip_machines::{MachineLibraryCommand, MachineLibraryOutcome};
use chip_project::{
    CommandOutcome, MachineLibraryDriftReport, ProjectCommand, ProjectDocument, ProjectSession,
    SwapToolChoice,
};
use chip_tools::ToolLibraryCommand;

use crate::{
    app::{
        ChipCutterApp,
        tabs::{PendingCloseKind, TabId},
    },
    panels::{
        InspectorFocus,
        about::{AboutModalState, show_about_modal},
        command_palette::{
            CommandPaletteState, ShortcutCheatsheetState, show_command_palette,
            show_shortcut_cheatsheet_modal,
        },
        machine_manager::MachineManagerModalState,
        machine_tool_swap::MachineToolSwapModalState,
        mesh_import_modal::MeshImportModalState,
        post_profile_inspector::PostProfileInspectorModalState,
        project_properties::{
            ProjectPropertiesCtx, ProjectPropertiesModalState, show_project_properties_modal,
        },
        settings::{McpSettingsAction, SettingsModalCtx, SettingsModalState, show_settings_modal},
        tool_library::{ToolLibraryMachineContext, ToolLibraryModalState},
        vector_import_modal::{VectorImportModalState, VectorModalAction, VectorModalCtx},
        welcome_gallery::{
            SampleGalleryModalState, WelcomeGalleryAction, show_sample_gallery_modal,
        },
        workholding_wizards::{
            FixturePlateWizardModalState, FlipJigWizardModalState, SoftJawWizardModalState,
        },
    },
    prefs::save_prefs,
    theme::ThemeTokens,
    widgets::{ModalShell, danger_button, modal_footer, primary_button},
};

/// Pending load-time drift prompt shown when an opened project differs from the current
/// machine setup (global tool library or active machine profile).
#[derive(Debug, Clone)]
pub struct MachineLibraryDriftPrompt {
    pub tab_id: TabId,
    pub report: MachineLibraryDriftReport,
}

/// Grouped modal and overlay dialog states owned by [`ChipCutterApp`].
pub struct ModalStates {
    pub(crate) tool_library: ToolLibraryModalState,
    pub(crate) machine_manager: MachineManagerModalState,
    pub(crate) post_profile_inspector: PostProfileInspectorModalState,
    pub(crate) machine_tool_swap: MachineToolSwapModalState,
    pub(crate) machine_library_drift_prompt: Option<MachineLibraryDriftPrompt>,
    pub(crate) project_properties: ProjectPropertiesModalState,
    pub(crate) settings: SettingsModalState,
    pub(crate) mesh_import: MeshImportModalState,
    pub(crate) vector_import: VectorImportModalState,
    pub(crate) sample_gallery: SampleGalleryModalState,
    pub(crate) command_palette: CommandPaletteState,
    pub(crate) shortcut_cheatsheet: ShortcutCheatsheetState,
    pub(crate) about: AboutModalState,
    pub(crate) flip_jig_wizard: FlipJigWizardModalState,
    pub(crate) fixture_plate_wizard: FixturePlateWizardModalState,
    pub(crate) soft_jaw_wizard: SoftJawWizardModalState,
    pub(crate) show_unsaved_close: bool,
}

impl Default for ModalStates {
    fn default() -> Self {
        Self::new()
    }
}

impl ModalStates {
    pub fn new() -> Self {
        Self {
            tool_library: ToolLibraryModalState::new(),
            machine_manager: MachineManagerModalState::new(),
            post_profile_inspector: PostProfileInspectorModalState::new(),
            machine_tool_swap: MachineToolSwapModalState::default(),
            machine_library_drift_prompt: None,
            project_properties: ProjectPropertiesModalState::default(),
            settings: SettingsModalState::default(),
            mesh_import: MeshImportModalState::default(),
            vector_import: VectorImportModalState::default(),
            sample_gallery: SampleGalleryModalState::default(),
            command_palette: CommandPaletteState::default(),
            shortcut_cheatsheet: ShortcutCheatsheetState::default(),
            about: AboutModalState::default(),
            flip_jig_wizard: FlipJigWizardModalState::default(),
            fixture_plate_wizard: FixturePlateWizardModalState::default(),
            soft_jaw_wizard: SoftJawWizardModalState::default(),
            show_unsaved_close: false,
        }
    }
}

impl ChipCutterApp {
    /// Dispatches actions emitted by the embedded zero-tab Welcome View (`show_welcome_view`).
    pub(crate) fn handle_welcome_action(
        &mut self,
        action: WelcomeGalleryAction,
        ctx: &egui::Context,
    ) {
        match action {
            WelcomeGalleryAction::NewProject => {
                self.open_new_blank_tab("Untitled Job");
            }
            WelcomeGalleryAction::OpenProjectDialog => self.open_project_dialog(ctx),
            WelcomeGalleryAction::OpenGCodeBackplot => self.open_gcode_backplot_dialog(ctx),
            WelcomeGalleryAction::ImportStepDialog => self.open_step_dialog(ctx),
            WelcomeGalleryAction::ImportMeshDialog => {
                self.modals.mesh_import.open_with_file_picker();
            }
            WelcomeGalleryAction::ImportVectorDialog => {
                self.modals.vector_import.open_with_file_picker();
            }
            WelcomeGalleryAction::StartPure2dSketchJob => {
                self.open_new_blank_tab("Pure-2D Sketch Job");
                self.create_new_setup_xy_sketch();
                self.fit_scene_to_viewport();
            }
            WelcomeGalleryAction::OpenSampleGallery => {
                self.modals.sample_gallery.open = true;
            }
            WelcomeGalleryAction::LoadSample(id) => self.load_sample_project(id, ctx),
            WelcomeGalleryAction::OpenRecentPath(path) => {
                self.open_any_path(&path, ctx.clone());
            }
            WelcomeGalleryAction::ClearRecentFiles => {
                self.session.prefs.clear_recent_files();
                if self.self_test.is_none() && !self.session.suppress_prefs_save && !cfg!(test) {
                    let _ = save_prefs(&self.session.prefs);
                    self.session.last_saved_prefs = self.session.prefs.clone();
                }
            }
        }
    }

    /// Applies side-effect actions emitted by either the `Edit -> Project Properties...` modal
    /// or the right-hand **Project Inspector** pane (`InspectorFocus::Project`).
    pub(crate) fn apply_project_properties_actions(
        &mut self,
        pp_actions: crate::panels::project_properties::ProjectPropertiesActions,
    ) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            if let Some(new_name) = pp_actions.rename_project
                && let Ok(CommandOutcome::ProjectPropertiesUpdated { changed: true, .. }) = tab
                    .execute_command_with_context(
                        ProjectCommand::update_project_properties()
                            .with_name(new_name)
                            .with_undo_label("Rename Project")
                            .build(),
                        Some(&self.global_tools),
                    )
            {
                let updated_name = tab.project().project_name.clone();
                tab.logs
                    .push(format!("Renamed project to '{updated_name}'."));
            }
            if let Some(new_units) = pp_actions.display_units_changed
                && let Ok(CommandOutcome::ProjectPropertiesUpdated { changed: true, .. }) = tab
                    .execute_command_with_context(
                        ProjectCommand::update_project_properties()
                            .with_display_units(new_units)
                            .with_undo_label("Change Display Units")
                            .build(),
                        Some(&self.global_tools),
                    )
            {
                tab.refresh_dependent_expressions();
            }
            if let Some(new_mat) = pp_actions.workpiece_material_changed {
                let coalesce_key = pp_actions
                    .workpiece_material_coalesce
                    .then(|| "project_workpiece_material_custom".to_string());
                if let Ok(CommandOutcome::ProjectPropertiesUpdated { changed: true, .. }) = tab
                    .execute_command_with_context(
                        ProjectCommand::update_project_properties()
                            .with_workpiece_material(new_mat)
                            .with_undo_label("Change Workpiece Material")
                            .with_undo_coalesce_key(coalesce_key)
                            .build(),
                        Some(&self.global_tools),
                    )
                {
                    let mat_name = tab.project().effective_workpiece_material().name;
                    tab.logs
                        .push(format!("Set project workpiece material to '{mat_name}'."));
                }
            }
            if pp_actions.apply_matching_presets_to_ops
                && let Ok(CommandOutcome::MaterialPresetsApplied {
                    material_name,
                    updated_op_count,
                    changed: true,
                    ..
                }) = tab.execute_command_with_context(
                    ProjectCommand::ApplyMatchingMaterialPresets {
                        workpiece_material: None,
                        undo_label: Some("Apply Matching Material Presets".to_string()),
                    },
                    Some(&self.global_tools),
                )
            {
                tab.logs.push(format!(
                    "Applied matching '{material_name}' presets to {updated_op_count} operation(s) (user overrides preserved)."
                ));
            }
        }
        if let Some(new_mid) = pp_actions.switch_machine_id {
            self.request_machine_switch(new_mid, false);
        }
        if pp_actions.open_machine_manager {
            let cur_id = self.active_machine_id_string();
            self.modals
                .machine_manager
                .open_selecting(&self.machines, &cur_id);
        }
    }

    pub(crate) fn active_machine_id_string(&self) -> String {
        self.tab_manager.active_tab().map_or_else(
            || self.session.prefs.default_machine_id.clone(),
            |t| t.project().effective_machine_id().to_string(),
        )
    }

    /// Opens the Tool Library Manager, optionally focusing and scrolling to `select_tool_id`.
    pub(crate) fn open_tool_library_for_tool(
        &mut self,
        select_tool_id: Option<&chip_tools::ToolId>,
    ) {
        self.modals.tool_library.open = true;
        if let Some(tid) = select_tool_id {
            if !self.global_tools.tools.iter().any(|t| &t.id == tid)
                && let Some(pt) = self
                    .tab_manager
                    .active_tab()
                    .and_then(|t| t.project().tool(tid).cloned())
            {
                self.global_tools.tools.push(pt);
            }
            if let Some(idx) = self.global_tools.tools.iter().position(|t| &t.id == tid) {
                self.modals.tool_library.filter =
                    crate::panels::tool_library::ToolLibraryFilter::All;
                self.modals.tool_library.selected_tool_idx = idx;
                self.modals.tool_library.selected_preset_idx = 0;
                self.modals.tool_library.scroll_to_selected = true;
            }
        }
    }

    /// Unified machine-switching entry point called by Setup Inspector, Machine Manager, and
    /// Tool Library. If existing operations use tools absent from the target machine, opens the
    /// interactive **Swap Machine Tools** dialog; otherwise switches immediately.
    pub(crate) fn request_machine_switch(&mut self, target_machine_id: String, sync_setups: bool) {
        let Some(current_mid) = self
            .tab_manager
            .active_tab()
            .map(|t| t.project().effective_machine_id().to_string())
        else {
            self.session.prefs.default_machine_id = target_machine_id;
            self.sync_active_machine_tools();
            return;
        };
        if current_mid.eq_ignore_ascii_case(&target_machine_id) && !sync_setups {
            return;
        }
        let Some(target_machine) = self
            .machines
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(&target_machine_id))
            .cloned()
        else {
            if let Some(tab) = self.tab_manager.active_tab_mut()
                && let Err(err) = tab.execute_command_with_context(
                    ProjectCommand::update_project_properties()
                        .with_machine_id(target_machine_id)
                        .with_sync_setups(sync_setups)
                        .with_undo_label("Change Target Machine")
                        .build(),
                    Some(&self.global_tools),
                )
            {
                tab.logs.push(format!("[MACHINES] Switch rejected: {err}"));
            }
            self.sync_active_machine_tools();
            return;
        };

        let same_machine = current_mid.eq_ignore_ascii_case(&target_machine_id);
        let plan = match self.tab_manager.active_tab() {
            Some(tab) => tab.project().plan_machine_tool_swap(&target_machine),
            None => return,
        };
        if !same_machine && plan.needs_user_prompt() {
            let source_name = self
                .machines
                .iter()
                .find(|m| m.id.eq_ignore_ascii_case(&current_mid))
                .map_or_else(|| current_mid.clone(), |m| m.name.clone());
            self.modals.machine_tool_swap.open_for_plan(
                source_name,
                target_machine,
                plan,
                sync_setups,
            );
        } else {
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                let label = if same_machine {
                    "Apply Machine Defaults"
                } else {
                    "Change Target Machine"
                };
                if tab
                    .execute_command_with_context(
                        ProjectCommand::update_project_properties()
                            .with_machine_id(target_machine.id.clone())
                            .with_machine_definition(target_machine.clone())
                            .with_sync_setups(sync_setups)
                            .with_undo_label(label)
                            .build(),
                        Some(&self.global_tools),
                    )
                    .is_ok()
                {
                    tab.workers.cached_frame_geo = None;
                    let log_msg = if same_machine {
                        format!("[MACHINES] Applied defaults for '{}'.", target_machine.name)
                    } else {
                        format!(
                            "[MACHINES] Switched project machine to '{}'.",
                            target_machine.name
                        )
                    };
                    tab.logs.push(log_msg);
                }
            }
            self.sync_active_machine_tools();
        }
    }

    pub(crate) fn show_primary_modals(&mut self, ctx: &egui::Context) {
        let active_mid = self.active_machine_id_string();
        let tl_actions = if let Some(tab) = self.tab_manager.active_tab_mut() {
            self.modals.tool_library.show_with_machine(
                ctx,
                &mut self.global_tools,
                &mut tab.doc_session,
                &mut tab.logs,
                Some(ToolLibraryMachineContext {
                    machines: &self.machines,
                    active_machine_id: &active_mid,
                    preferred_tool_ids: &self.global_tool_catalog.preferred_tool_ids,
                    user_tool_ids: &mut self.global_tool_catalog.user_tool_ids,
                    builtin_tool_ids: &self.global_tool_catalog.builtin_tool_ids,
                }),
            )
        } else if self.modals.tool_library.open {
            let mut scratch_session = ProjectSession::new(ProjectDocument::new("Untitled Job"));
            self.modals.tool_library.show_with_machine(
                ctx,
                &mut self.global_tools,
                &mut scratch_session,
                &mut self.global_logs,
                Some(ToolLibraryMachineContext {
                    machines: &self.machines,
                    active_machine_id: &active_mid,
                    preferred_tool_ids: &self.global_tool_catalog.preferred_tool_ids,
                    user_tool_ids: &mut self.global_tool_catalog.user_tool_ids,
                    builtin_tool_ids: &self.global_tool_catalog.builtin_tool_ids,
                }),
            )
        } else {
            Default::default()
        };

        if tl_actions.save_user_global_tools {
            let selected_id = self
                .global_tools
                .tools
                .get(self.modals.tool_library.selected_tool_idx)
                .map(|t| t.id.clone());
            let desired_user_tools: Vec<chip_tools::Tool> = self
                .global_tools
                .tools
                .iter()
                .filter(|t| {
                    self.global_tool_catalog.is_user_tool(&t.id)
                        && !self.global_tool_catalog.is_builtin(&t.id)
                })
                .cloned()
                .collect();
            let desired_ids: std::collections::BTreeSet<chip_tools::ToolId> =
                desired_user_tools.iter().map(|t| t.id.clone()).collect();
            let removed_ids: Vec<chip_tools::ToolId> = self
                .tool_library_session
                .library()
                .tools
                .iter()
                .filter(|t| !desired_ids.contains(&t.id))
                .map(|t| t.id.clone())
                .collect();
            let mut last_err: Option<String> = None;
            for tool_id in removed_ids {
                if let Err(err) = self
                    .tool_library_session
                    .execute(ToolLibraryCommand::DeleteTool { tool_id })
                {
                    last_err = Some(err.to_string());
                }
            }
            for tool in desired_user_tools {
                let changed = self
                    .tool_library_session
                    .library()
                    .tool(&tool.id)
                    .is_none_or(|existing| existing != &tool);
                if changed
                    && let Err(err) =
                        self.tool_library_session
                            .execute(ToolLibraryCommand::UpsertTool {
                                tool: Box::new(tool),
                            })
                {
                    last_err = Some(err.to_string());
                }
            }
            if let Some(err) = last_err {
                self.modals.tool_library.status_banner =
                    Some(format!("Save global tool library failed: {err}"));
            }
            self.sync_active_machine_tools();
            if let Some(sel_id) = selected_id
                && let Some(new_idx) = self.global_tools.tools.iter().position(|t| t.id == sel_id)
            {
                self.modals.tool_library.selected_tool_idx = new_idx;
            }
        }
        if let Some(new_mid) = tl_actions.switch_machine_id {
            self.request_machine_switch(new_mid, false);
        }
        if tl_actions.clone_active_machine {
            let src_id = self.active_machine_id_string();
            let src_name = self
                .machines
                .iter()
                .find(|m| m.id.eq_ignore_ascii_case(&src_id))
                .map_or_else(|| src_id.clone(), |m| m.name.clone());
            match self.execute_machine_library_command(MachineLibraryCommand::CloneMachine {
                source_id: src_id,
                new_id: None,
                new_name: None,
            }) {
                Ok(MachineLibraryOutcome::MachineCloned { machine, .. }) => {
                    let cloned = *machine;
                    let msg = format!(
                        "Cloned '{}' -> editable custom machine '{}' ({}).",
                        src_name, cloned.name, cloned.id
                    );
                    self.push_log(format!("[MACHINES] {msg}"));
                    self.modals.tool_library.status_banner = Some(msg);
                    if let Some(tab) = self.tab_manager.active_tab_mut() {
                        let _ = tab.execute_command_with_context(
                            ProjectCommand::update_project_properties()
                                .with_machine_id(cloned.id.clone())
                                .with_machine_definition(cloned)
                                .with_undo_label("Change Target Machine")
                                .build(),
                            Some(&self.global_tools),
                        );
                    }
                    self.sync_active_machine_tools();
                }
                Ok(_) => {}
                Err(err) => {
                    self.modals.tool_library.status_banner = Some(format!("Clone error: {err}"));
                }
            }
        }
        if tl_actions.save_active_machine_tools {
            let cur_id = self.active_machine_id_string();
            let tools = self.global_tools.tools.clone();
            if let Err(err) =
                self.execute_machine_library_command(MachineLibraryCommand::UpdatePreferredTools {
                    machine_id: cur_id,
                    tools,
                })
            {
                self.modals.tool_library.status_banner =
                    Some(format!("Save machine tools failed: {err}"));
            }
        }
        if tl_actions.open_machine_manager {
            let cur_id = self.active_machine_id_string();
            self.modals
                .machine_manager
                .open_selecting(&self.machines, &cur_id);
        }

        let active_mid_now = self.active_machine_id_string();
        let default_pref_mid = self.session.prefs.default_machine_id.clone();
        let mm_actions = if let Some(tab) = self.tab_manager.active_tab_mut() {
            self.modals.machine_manager.show(
                ctx,
                &mut self.machines,
                &active_mid_now,
                &default_pref_mid,
                &mut tab.logs,
            )
        } else {
            self.modals.machine_manager.show(
                ctx,
                &mut self.machines,
                &active_mid_now,
                &default_pref_mid,
                &mut self.global_logs,
            )
        };
        if let Some((mid, sync_setups)) = mm_actions.select_project_machine {
            self.request_machine_switch(mid, sync_setups);
        }
        if let Some(def_mid) = mm_actions.set_default_machine_id {
            self.session.prefs.default_machine_id = def_mid;
        }
        if let Some(tl_mid) = mm_actions.open_tool_library_for_machine {
            let target_def = self
                .machines
                .iter()
                .find(|m| m.id.eq_ignore_ascii_case(&tl_mid))
                .cloned();
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                let mut builder = ProjectCommand::update_project_properties()
                    .with_machine_id(tl_mid)
                    .with_undo_label("Change Target Machine");
                if let Some(def) = target_def {
                    builder = builder.with_machine_definition(def);
                }
                let _ = tab.execute_command_with_context(builder.build(), Some(&self.global_tools));
            } else {
                self.session.prefs.default_machine_id = tl_mid;
            }
            self.sync_active_machine_tools();
            self.modals.tool_library.open = true;
        }
        if mm_actions.machines_modified {
            self.sync_active_machine_tools();
        }

        if self.modals.post_profile_inspector.open
            && let Some(tab) = self.tab_manager.active_tab_mut()
        {
            let proj_dir = tab.active_project_dir().map(std::path::Path::to_path_buf);
            tab.gcode_panel.ensure_profiles_loaded(proj_dir.as_deref());
            let active_post_id = tab
                .project()
                .setups
                .get(tab.selection.active_setup_idx)
                .map_or_else(|| "grbl".to_string(), |s| s.post_profile.clone());
            let post_actions = self.modals.post_profile_inspector.show(
                ctx,
                tab.gcode_panel.available_profiles_mut(),
                &active_post_id,
                &mut tab.logs,
            );
            if let Some(new_pid) = post_actions.select_setup_post_id
                && tab.selection.active_setup_idx < tab.project().setups.len()
            {
                let s_idx = tab.selection.active_setup_idx;
                if tab
                    .execute_command(ProjectCommand::SetSetupPostProfile {
                        setup_idx: s_idx,
                        post_profile: new_pid,
                        post_profile_file: None,
                    })
                    .is_ok()
                {
                    tab.gcode_panel.invalidate_preview();
                }
            }
            if post_actions.profiles_modified {
                tab.gcode_panel.refresh_profiles(proj_dir.as_deref());
                tab.gcode_panel.invalidate_preview();
            }
        }

        self.show_machine_library_drift_modal(ctx);

        if let Some(commit) = self.modals.machine_tool_swap.show(ctx, self.theme) {
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                let choices = commit
                    .choices
                    .into_iter()
                    .map(|(k, v)| (k, SwapToolChoice::from(v)))
                    .collect();
                if let Ok(CommandOutcome::ProjectMachineSwapped {
                    target_machine_name,
                    summary,
                    ..
                }) = tab.execute_command_with_context(
                    ProjectCommand::SwapProjectMachine {
                        target_machine_id: commit.target_machine.id.clone(),
                        target_machine_file: None,
                        target_machine_definition: Some(Box::new(commit.target_machine)),
                        sync_setups: commit.sync_setups,
                        choices,
                        prune_unused: commit.prune_replaced_unused,
                        undo_label: Some("Switch Machine & Swap Tools".to_string()),
                    },
                    Some(&self.global_tools),
                ) {
                    tab.workers.cached_frame_geo = None;
                    tab.logs.push(format!(
                        "[MACHINES] Switched to '{target_machine_name}': swapped {} tool(s), updated {} op(s), removed {} unused tool(s).",
                        summary.replaced_tool_count,
                        summary.updated_operation_count,
                        summary.pruned_unused_count
                    ));
                }
            }
            self.sync_active_machine_tools();
        }

        if let Some(tab) = self.tab_manager.active_tab() {
            let pp_actions = show_project_properties_modal(
                ctx,
                &mut self.modals.project_properties,
                ProjectPropertiesCtx {
                    project: tab.project(),
                    project_file_path: tab.session.project_file_path.as_deref(),
                    machines: &self.machines,
                },
            );
            self.apply_project_properties_actions(pp_actions);
        }

        let mcp_telemetry = self.mcp_telemetry_snapshot();
        let mcp_override_owned = self.mcp.launch_override.clone();
        let settings_actions = if let Some(tab) = self.tab_manager.active_tab_mut() {
            let gpu_info_owned = tab.sim_panel.gpu_adapter_info().cloned();
            show_settings_modal(
                ctx,
                &mut self.modals.settings,
                SettingsModalCtx {
                    theme: self.theme,
                    project_units: tab.project().display_units,
                    prefs: &mut self.session.prefs,
                    mouse_preset: &mut tab.camera.mouse_preset,
                    orbit_mode: &mut tab.camera.orbit_mode,
                    orthographic: tab.camera.projection.is_orthographic(),
                    show_z_planes: &mut tab.overlay_prefs.show_z_planes,
                    show_all_setup_toolpaths: &mut tab.overlay_prefs.show_all_setup_toolpaths,
                    show_grid: &mut tab.highlight.show_grid,
                    sim_engine: &mut tab.sim_panel.engine,
                    sim_resolution: &mut tab.sim_panel.resolution,
                    sim_backend: &mut tab.sim_panel.backend_choice,
                    sim_mesh_skinning: &mut tab.sim_panel.mesh_skinning,
                    gpu_adapter_info: gpu_info_owned.as_ref(),
                    machines: &self.machines,
                    mcp_telemetry: &mcp_telemetry,
                    mcp_launch_override: mcp_override_owned.as_ref(),
                },
            )
        } else if self.modals.settings.open {
            let mut mouse_preset = self.session.prefs.mouse_preset;
            let mut orbit_mode = self.session.prefs.orbit_mode;
            let orthographic = self.session.prefs.orthographic;
            let mut show_z_planes = true;
            let mut show_all_setup_toolpaths = true;
            let mut show_grid = true;
            let mut sim_engine = self.session.prefs.sim_engine;
            let mut sim_resolution = self.session.prefs.sim_resolution;
            let mut sim_backend = self.session.prefs.sim_backend;
            let mut sim_mesh_skinning = self.session.prefs.sim_mesh_skinning;
            #[cfg(feature = "gpu-compute")]
            let gpu_info_owned = self
                .shared_gpu_ctx
                .as_ref()
                .map(|g| g.adapter_info().clone());
            #[cfg(not(feature = "gpu-compute"))]
            let gpu_info_owned: Option<chip_sim::ActiveSimBackendInfo> = None;
            let act = show_settings_modal(
                ctx,
                &mut self.modals.settings,
                SettingsModalCtx {
                    theme: self.theme,
                    project_units: self.session.prefs.default_units,
                    prefs: &mut self.session.prefs,
                    mouse_preset: &mut mouse_preset,
                    orbit_mode: &mut orbit_mode,
                    orthographic,
                    show_z_planes: &mut show_z_planes,
                    show_all_setup_toolpaths: &mut show_all_setup_toolpaths,
                    show_grid: &mut show_grid,
                    sim_engine: &mut sim_engine,
                    sim_resolution: &mut sim_resolution,
                    sim_backend: &mut sim_backend,
                    sim_mesh_skinning: &mut sim_mesh_skinning,
                    gpu_adapter_info: gpu_info_owned.as_ref(),
                    machines: &self.machines,
                    mcp_telemetry: &mcp_telemetry,
                    mcp_launch_override: mcp_override_owned.as_ref(),
                },
            );
            self.session.prefs.mouse_preset = mouse_preset;
            self.session.prefs.orbit_mode = orbit_mode;
            self.session.prefs.sim_engine = sim_engine;
            self.session.prefs.sim_resolution = sim_resolution;
            self.session.prefs.sim_backend = sim_backend;
            self.session.prefs.sim_mesh_skinning = sim_mesh_skinning;
            act
        } else {
            Default::default()
        };

        if let Some(new_theme) = settings_actions.theme_changed {
            self.set_theme(ctx, new_theme);
        }
        if let Some(new_units) = settings_actions.project_units_changed {
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                if tab
                    .execute_command_with_context(
                        ProjectCommand::update_project_properties()
                            .with_display_units(new_units)
                            .with_undo_label("Change Display Units")
                            .build(),
                        Some(&self.global_tools),
                    )
                    .is_ok()
                {
                    tab.refresh_dependent_expressions();
                }
            } else {
                self.session.prefs.default_units = new_units;
            }
        }
        if let Some(new_orbit) = settings_actions.orbit_mode_changed {
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                tab.camera.set_orbit_mode(new_orbit);
            } else {
                self.session.prefs.orbit_mode = new_orbit;
            }
        }
        if let Some(want_ortho) = settings_actions.projection_changed {
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                if want_ortho != tab.camera.projection.is_orthographic() {
                    tab.camera.toggle_projection();
                }
            } else {
                self.session.prefs.orthographic = want_ortho;
            }
        }
        if settings_actions.reset_workspace_layout {
            self.tree = crate::layout::create_default_workspace_tree();
            self.session.prefs.layout_shares = Default::default();
        }
        if settings_actions.sim_rerun_requested
            && self
                .tab_manager
                .active_tab()
                .is_some_and(|t| !t.sim_panel.is_busy() && t.sim_panel.active_result.is_some())
        {
            self.trigger_active_setup_simulation(ctx);
        }
        if settings_actions.sim_skinning_changed {
            ctx.request_repaint();
        }
        if settings_actions.open_machine_manager {
            let cur_id = self.active_machine_id_string();
            self.modals
                .machine_manager
                .open_selecting(&self.machines, &cur_id);
        }
        if let Some(mcp_action) = settings_actions.mcp_action {
            match mcp_action {
                McpSettingsAction::StartOrRestart => {
                    self.mcp.launch_override = None;
                    let _ = self.start_mcp_server_from_prefs(ctx);
                    if !self.session.suppress_prefs_save && self.self_test.is_none() && !cfg!(test)
                    {
                        let _ = save_prefs(&self.session.prefs);
                        self.session.last_saved_prefs = self.session.prefs.clone();
                    }
                }
                McpSettingsAction::Stop => {
                    self.mcp.launch_override = None;
                    self.stop_embedded_mcp_server();
                }
                McpSettingsAction::SaveSettings => {
                    if !self.session.suppress_prefs_save && self.self_test.is_none() && !cfg!(test)
                    {
                        let _ = save_prefs(&self.session.prefs);
                        self.session.last_saved_prefs = self.session.prefs.clone();
                    }
                }
            }
            ctx.request_repaint();
        }

        let display_units = self.display_unit();
        if let Some(mesh_commit) = self.modals.mesh_import.show(ctx, display_units) {
            self.ensure_active_tab();
            self.spawn_mesh_bytes_load(
                mesh_commit.source_name,
                mesh_commit.raw_bytes,
                mesh_commit.source_path,
                mesh_commit.unit_override,
                mesh_commit.transform,
                ctx.clone(),
            );
        }

        if self.modals.vector_import.open {
            let was_welcome = self.tab_manager.is_welcome_view();
            if was_welcome {
                let mut scratch_proj = ProjectDocument::new("Pure-2D Job");
                scratch_proj.display_units = self.session.prefs.default_units;
                let mut scratch_session = ProjectSession::new(scratch_proj);
                let mut scratch_logs = Vec::new();
                if let Some(vec_act) = self.modals.vector_import.show(
                    ctx,
                    VectorModalCtx {
                        doc_session: &mut scratch_session,
                        project_file_path: None,
                        active_setup_idx: 0,
                        global_tools: &self.global_tools,
                        logs: &mut scratch_logs,
                    },
                ) {
                    let committed_doc = scratch_session.doc().clone();
                    let tab_name = committed_doc.project_name.clone();
                    self.open_new_blank_tab(&tab_name);
                    if let Some(tab) = self.tab_manager.active_tab_mut() {
                        tab.doc_session.replace_document(committed_doc);
                        tab.logs.extend(scratch_logs);
                        tab.workers.cached_frame_geo = None;
                        if matches!(vec_act, VectorModalAction::CreatedPure2dJob { .. }) {
                            tab.selection.inspector_focus =
                                InspectorFocus::Sketch { sketch_idx: 0 };
                        }
                    }
                    self.sync_active_machine_tools();
                    self.refresh_dependent_expressions();
                    self.fit_scene_to_viewport();
                }
            } else if let Some(tab) = self.tab_manager.active_tab_mut() {
                let proj_path_clone = tab.session.project_file_path.clone();
                let active_setup_idx = tab.selection.active_setup_idx;
                let vec_act = self.modals.vector_import.show(
                    ctx,
                    VectorModalCtx {
                        doc_session: &mut tab.doc_session,
                        project_file_path: proj_path_clone.as_deref(),
                        active_setup_idx,
                        global_tools: &self.global_tools,
                        logs: &mut tab.logs,
                    },
                );
                if let Some(vec_act) = vec_act {
                    match vec_act {
                        VectorModalAction::AppendedSketch { .. } => {
                            tab.workers.cached_frame_geo = None;
                            let no_model = tab.assets.model.is_none();
                            if no_model {
                                self.fit_scene_to_viewport();
                            }
                        }
                        VectorModalAction::CreatedPure2dJob { .. } => {
                            self.prepare_for_project_replacement(None, None);
                            if let Some(tab) = self.tab_manager.active_tab_mut() {
                                tab.session.project_file_path = None;
                                tab.session.canonical_source_path = None;
                                tab.selection.inspector_focus =
                                    InspectorFocus::Sketch { sketch_idx: 0 };
                            }
                            self.sync_active_machine_tools();
                            self.refresh_dependent_expressions();
                            self.fit_scene_to_viewport();
                        }
                    }
                }
            }
        }

        // Workholding Automation Wizards (Flip-Jig Dowel Pins & Auto Soft-Jaws)
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            let wizard_cad = tab
                .assets
                .model
                .as_ref()
                .map(|m| std::sync::Arc::clone(&m.doc))
                .unwrap_or_else(|| std::sync::Arc::clone(&tab.assets.empty_cad));
            let flip_res =
                self.modals
                    .flip_jig_wizard
                    .show(ctx, &mut tab.doc_session, wizard_cad.as_ref());
            if let Some(res) = flip_res {
                tab.selection.active_setup_idx = res.new_setup_idx;
                tab.selection.inspector_focus = InspectorFocus::Setup {
                    setup_idx: res.new_setup_idx,
                };
                tab.highlight.show_fixtures = true;
                tab.workers.cached_frame_geo = None;
                tab.logs.push(res.log_message);
            }
            let plate_res = self.modals.fixture_plate_wizard.show(
                ctx,
                &mut tab.doc_session,
                wizard_cad.as_ref(),
            );
            if let Some(res) = plate_res {
                tab.selection.active_setup_idx = res.focus_setup_idx;
                tab.selection.inspector_focus = InspectorFocus::Setup {
                    setup_idx: res.focus_setup_idx,
                };
                tab.highlight.show_fixtures = true;
                tab.workers.cached_frame_geo = None;
                tab.workers.boundary_preview_cache.clear();
                tab.gcode_panel.invalidate_preview();
                tab.logs.push(res.log_message);
            }
            let jaw_res =
                self.modals
                    .soft_jaw_wizard
                    .show(ctx, &mut tab.doc_session, wizard_cad.as_ref());
            if let Some(res) = jaw_res {
                if let Some(s_idx) = res.new_setup_idx {
                    tab.selection.active_setup_idx = s_idx;
                    tab.selection.inspector_focus = InspectorFocus::Setup { setup_idx: s_idx };
                    tab.workers.cached_frame_geo = None;
                }
                tab.logs.push(res.log_message);
            }
        }
    }

    pub(crate) fn show_overlay_modals(&mut self, ctx: &egui::Context) {
        if let Some(sample_id) = show_sample_gallery_modal(ctx, &mut self.modals.sample_gallery) {
            self.load_sample_project(sample_id, ctx);
        }

        if let Some(cmd) = show_command_palette(ctx, self.theme, &mut self.modals.command_palette) {
            self.execute_palette_command(cmd, ctx);
        }

        show_shortcut_cheatsheet_modal(ctx, &mut self.modals.shortcut_cheatsheet);

        let graphics_backend = self.wgpu_render_state.as_ref().map(|rs| {
            let info = rs.adapter.get_info();
            format!("{:?} ({})", info.backend, info.name)
        });
        show_about_modal(ctx, &mut self.modals.about, graphics_backend.as_deref());
    }

    pub(crate) fn show_unsaved_close_prompt(&mut self, ctx: &egui::Context) {
        if !self.modals.show_unsaved_close {
            return;
        }
        let Some(pending) = self.tab_manager.pending_close.clone() else {
            self.modals.show_unsaved_close = false;
            return;
        };
        let Some(target_tab) = self.tab_manager.tab_by_id(pending.current_tab_id) else {
            self.tab_manager.pending_close = None;
            self.modals.show_unsaved_close = false;
            return;
        };

        let tok = ThemeTokens::for_theme(self.theme);
        let mut keep_open = self.modals.show_unsaved_close;
        let mut save_and_close = false;
        let mut discard_and_close = false;
        let mut discard_all_and_close = false;
        let mut cancel_clicked = false;

        let project_name = target_tab.display_title();
        let target_path = target_tab.session.project_file_path.clone();
        let dirty_count = pending.dirty_count(&self.tab_manager);
        let is_quit = pending.kind == PendingCloseKind::QuitApp;

        let _ = ModalShell::new("chipcutter_unsaved_close_modal", "Unsaved Changes")
            .fixed_width(440.0)
            .resizable(false)
            .show(
                ctx,
                &mut keep_open,
                |ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "Save changes to '{project_name}' before closing?",
                        ))
                        .strong()
                        .size(14.0),
                    );
                    ui.add_space(4.0);
                    if dirty_count > 1 {
                        ui.label(
                            egui::RichText::new(format!(
                                "{dirty_count} open tabs have unsaved changes."
                            ))
                            .small()
                            .color(tok.warn_fg),
                        );
                        ui.add_space(2.0);
                    }
                    if let Some(path) = &target_path {
                        ui.label(
                            egui::RichText::new(format!("Target file: {}", path.display()))
                                .small()
                                .color(tok.text_muted),
                        );
                    } else {
                        ui.label(
                            egui::RichText::new(
                                "This project has not been saved to disk yet. Choosing Save & Close opens the Save Project dialog.",
                            )
                            .small()
                            .color(tok.text_muted),
                        );
                    }
                    ui.add_space(4.0);
                },
                |ui| {
                    modal_footer(
                        ui,
                        |ui| {
                            if danger_button(ui, "Discard")
                                .on_hover_text(if is_quit {
                                    "Close this tab without saving unsaved project edits."
                                } else {
                                    "Close this tab immediately without saving unsaved edits."
                                })
                                .clicked()
                            {
                                discard_and_close = true;
                            }
                            if dirty_count > 1
                                && danger_button(ui, "Discard All & Close")
                                    .on_hover_text(
                                        "Discard unsaved edits across all remaining tabs in this batch.",
                                    )
                                    .clicked()
                            {
                                discard_all_and_close = true;
                            }
                        },
                        |ui| {
                            if primary_button(ui, "Save & Close")
                                .on_hover_text("Save this project tab to disk and close it.")
                                .clicked()
                            {
                                save_and_close = true;
                            }
                            if ui
                                .button("Cancel")
                                .on_hover_text("Keep this project tab open and return to the workspace.")
                                .clicked()
                            {
                                cancel_clicked = true;
                            }
                        },
                    );
                },
            );

        if save_and_close {
            let _ = self.resolve_pending_close_save(ctx);
            return;
        }
        if discard_all_and_close {
            self.resolve_pending_close_discard_all(ctx);
            return;
        }
        if discard_and_close {
            self.resolve_pending_close_discard(ctx);
            return;
        }
        if cancel_clicked || !keep_open {
            self.resolve_pending_close_cancel();
        }
    }

    pub(crate) fn show_machine_library_drift_modal(&mut self, ctx: &egui::Context) {
        let Some(prompt_snapshot) = self.modals.machine_library_drift_prompt.clone() else {
            return;
        };
        let mut keep_open = true;
        let mut resync_clicked = false;
        let mut keep_project_clicked = false;

        let _ = ModalShell::new(
            "chipcutter_machine_library_drift_modal",
            "Machine Setup Drift Detected",
        )
        .default_size([560.0, 380.0])
        .min_size([440.0, 260.0])
        .resizable(true)
        .show(
            ctx,
            &mut keep_open,
            |ui| {
                ui.label(
                    "This project contains embedded tool or machine-derived settings that differ from your current Machine Setup. Choose whether to update the project or keep its saved values:",
                );
                ui.add_space(8.0);
                egui::ScrollArea::vertical()
                    .max_height(220.0)
                    .show(ui, |ui| {
                        if !prompt_snapshot.report.tool_drifts.is_empty() {
                            ui.strong(format!(
                                "Tools Differing from Global Tool Library ({}):",
                                prompt_snapshot.report.tool_drifts.len()
                            ));
                            for td in &prompt_snapshot.report.tool_drifts {
                                ui.label(format!(
                                    "• {} ({}): {}",
                                    td.tool_name,
                                    td.tool_id.0,
                                    td.details.join("; ")
                                ));
                            }
                            ui.add_space(6.0);
                        }
                        if !prompt_snapshot.report.machine_field_drifts.is_empty() {
                            ui.strong(format!(
                                "Machine-Derived Setup Settings ({}):",
                                prompt_snapshot.report.machine_field_drifts.len()
                            ));
                            for md in &prompt_snapshot.report.machine_field_drifts {
                                ui.label(format!(
                                    "• {}: {} -> {}",
                                    md.field, md.project_value, md.machine_value
                                ));
                            }
                        }
                    });
            },
            |ui| {
                modal_footer(
                    ui,
                    |ui| {
                        if ui
                            .button("Keep Project Values")
                            .on_hover_text(
                                "Leave the loaded project's embedded tools and setup parameters untouched.",
                            )
                            .clicked()
                        {
                            keep_project_clicked = true;
                        }
                    },
                    |ui| {
                        if primary_button(ui, "Re-Sync from Machine Setup")
                            .on_hover_text(
                                "Update differing project tools and machine-derived setup settings from Machine Setup (atomic Undo).",
                            )
                            .clicked()
                        {
                            resync_clicked = true;
                        }
                    },
                );
            },
        );

        if resync_clicked {
            self.modals.machine_library_drift_prompt = None;
            let tools_to_sync: Vec<chip_tools::Tool> = prompt_snapshot
                .report
                .drifting_tool_ids()
                .into_iter()
                .filter_map(|id| self.global_tools.tool(&id).cloned())
                .collect();
            let target_machine = self
                .machines
                .iter()
                .find(|m| {
                    m.id.eq_ignore_ascii_case(&prompt_snapshot.report.machine_id)
                })
                .cloned();
            let global_tools_snap = self.global_tools.clone();
            if let Some(tab) = self.tab_manager.tab_by_id_mut(prompt_snapshot.tab_id) {
                if !tools_to_sync.is_empty()
                    && let Err(err) = tab.execute_command_with_context(
                        ProjectCommand::SyncProjectTools {
                            tools: tools_to_sync,
                            overwrite_existing: true,
                            prune_unused: false,
                            undo_label: Some("Re-Sync from Machine Setup".to_string()),
                        },
                        Some(&global_tools_snap),
                    )
                {
                    tab.logs
                        .push(format!("[MACHINES] Tool drift re-sync failed: {err}"));
                }
                if !prompt_snapshot.report.machine_field_drifts.is_empty()
                    && let Some(machine) = target_machine
                    && let Err(err) = tab.execute_command_with_context(
                        ProjectCommand::update_project_properties()
                            .with_machine_id(machine.id.clone())
                            .with_machine_definition(machine)
                            .with_sync_setups(true)
                            .with_undo_label("Re-Sync Machine Setup")
                            .build(),
                        Some(&global_tools_snap),
                    )
                {
                    tab.logs.push(format!(
                        "[MACHINES] Machine field drift re-sync failed: {err}"
                    ));
                }
                tab.logs
                    .push("[MACHINES] Re-synced project values from Machine Setup.".to_string());
            }
            self.sync_active_machine_tools();
        } else if keep_project_clicked || !keep_open {
            self.modals.machine_library_drift_prompt = None;
        }
    }
}
