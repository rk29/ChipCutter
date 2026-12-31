use std::{
    hash::{Hash as _, Hasher as _},
    path::Path,
    sync::Arc,
};

use chip_cad::CadDocument;
use chip_cam::{ResolvedStockGeometry, StockAxis, describe_wcs_origin_with_fixtures};
use chip_post::{
    OperationPostInput, PostError, PostOutputFile, PostProfile, PostProfileSource, PostRotarySetup,
    PostStockSummary, SetupPostInput, load_available_post_profiles, post_process_setup,
    validate_safe_output_filename,
};
pub use chip_project::{BatchExportSummary, BatchSetupExportItem, export_all_setups_to_dir};
use chip_project::{
    ProjectDocument, SetupPostRequest, ToolpathCache, build_post_fixture_datum,
    collect_ready_setup_operations, post_process_project_setup, resolve_project_machine,
    resolve_setup_post_profile,
};
use chip_sim::SimDiagnostic;

use crate::{
    panels::simulation::SimulationPanelState,
    theme::ThemeTokens,
    widgets::{
        BannerKind, ModalShell, StatusBadgeKind, callout_banner, code_frame,
        copy_with_feedback_button, danger_button, dismissible_banner, modal_footer, primary_button,
        sim_verification_badge, status_row,
    },
};

/// Actions emitted by `[G-Code Preview]` back to `ChipCutterApp`.
#[derive(Debug, Clone)]
pub enum GCodeUiAction {
    RunSimulationFirst,
    JumpToCrash(Box<SimDiagnostic>),
    OpenPostProfileInspector(String),
    SetSetupPostProfile {
        setup_idx: usize,
        profile_id: String,
    },
}

/// Context references passed to [`GCodePreviewPanelState::show_ui`] and `rebuild_preview_if_needed`.
pub struct GCodePanelCtx<'a> {
    pub project: &'a ProjectDocument,
    pub setup_idx: usize,
    pub cad_doc: Option<&'a Arc<CadDocument>>,
    pub cad_revision: u64,
    pub cache: &'a ToolpathCache,
    pub project_file_path: Option<&'a Path>,
    pub sim_state: &'a SimulationPanelState,
    pub logs: &'a mut Vec<String>,
}

/// Target export mode guarded by the pre-export simulation safety gate modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum SafetyGateExportTarget {
    #[default]
    ActiveSetup,
    AllSetups,
}

/// Deterministic verdict produced by the batch pre-export simulation safety gate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportSafetyGateVerdict {
    /// Every setup has up-to-date simulation verification with zero critical errors.
    ProceedImmediately,
    /// One or more setups contain critical crashes/gouges (`critical_error_count() > 0`).
    BlockCriticalErrors { affected_setups: Vec<String> },
    /// Zero setups have critical errors, but one or more lack up-to-date verification.
    WarnUnverified { unverified_setups: Vec<String> },
}

#[derive(Default)]
pub struct GCodePreviewPanelState {
    available_profiles: Vec<PostProfile>,
    custom_loaded_profiles: Vec<PostProfile>,
    cached_sig: Option<u64>,
    pub cached_files: Vec<PostOutputFile>,
    pub cached_lines_per_file: Vec<Vec<String>>,
    pub last_error: Option<String>,
    pub selected_file_tab: usize,
    show_safety_gate_modal: bool,
    pending_unverified_warning: bool,
    safety_gate_target: SafetyGateExportTarget,
    safety_gate_affected_setups: Vec<String>,
    pub last_batch_export_banner: Option<(bool, String)>,
}

impl GCodePreviewPanelState {
    pub fn ensure_profiles_loaded(&mut self, project_dir: Option<&Path>) {
        if self.available_profiles.is_empty() {
            self.refresh_profiles(project_dir);
        }
    }

    pub fn refresh_profiles(&mut self, project_dir: Option<&Path>) {
        let mut list = load_available_post_profiles(project_dir);
        for custom in &self.custom_loaded_profiles {
            if let Some(existing) = list.iter_mut().find(|p| !p.is_builtin && p.id == custom.id) {
                *existing = custom.clone();
            } else if !list.iter().any(|p| p.id.eq_ignore_ascii_case(&custom.id)) {
                list.push(custom.clone());
            }
        }
        self.available_profiles = list;
        self.cached_sig = None;
    }

    pub fn custom_profiles(&self) -> &[PostProfile] {
        &self.custom_loaded_profiles
    }

    pub fn available_profiles(&self) -> &[PostProfile] {
        &self.available_profiles
    }

    pub fn available_profiles_mut(&mut self) -> &mut Vec<PostProfile> {
        &mut self.available_profiles
    }

    pub fn invalidate_preview(&mut self) {
        self.cached_sig = None;
        self.cached_files.clear();
        self.cached_lines_per_file.clear();
        self.last_error = None;
        self.selected_file_tab = 0;
        self.show_safety_gate_modal = false;
        self.pending_unverified_warning = false;
        self.safety_gate_target = SafetyGateExportTarget::ActiveSetup;
        self.safety_gate_affected_setups.clear();
    }

    /// Clears cached G-code preview state, safety-gate modal flags, and project-loaded custom
    /// post profiles when switching projects, then refreshes available profiles for `project_dir`.
    pub fn reset_for_project(&mut self, project_dir: Option<&Path>) {
        self.custom_loaded_profiles.clear();
        self.last_batch_export_banner = None;
        self.invalidate_preview();
        self.refresh_profiles(project_dir);
    }

    fn compute_preview_signature(
        &self,
        project: &ProjectDocument,
        setup_idx: usize,
        cache: &ToolpathCache,
        cad_revision: u64,
    ) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        cad_revision.hash(&mut h);
        setup_idx.hash(&mut h);
        project.project_name.hash(&mut h);
        project.machine_id.hash(&mut h);
        project.machine_file.hash(&mut h);
        if let Some(setup) = project.setups.get(setup_idx) {
            let hash_snap = cache.snapshot_hashes(project, cad_revision);
            setup.name.hash(&mut h);
            setup.post_profile.hash(&mut h);
            setup.post_profile_file.hash(&mut h);
            format!("{:?}", setup.wcs_slot).hash(&mut h);
            for (o_idx, op) in setup.operations.iter().enumerate() {
                op.suppressed.hash(&mut h);
                op.name.hash(&mut h);
                if !op.suppressed
                    && let Some((hk, _)) =
                        cache.get_for_operation_with_snapshot(&hash_snap, project, setup_idx, o_idx)
                {
                    hk.0.hash(&mut h);
                }
            }
        }
        h.finish()
    }

    pub(crate) fn rebuild_preview_if_needed(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        cad_doc: Option<&Arc<CadDocument>>,
        cad_revision: u64,
        cache: &ToolpathCache,
        project_file_path: Option<&Path>,
    ) {
        let sig = self.compute_preview_signature(project, setup_idx, cache, cad_revision);
        if self.cached_sig == Some(sig) {
            return;
        }
        self.cached_sig = Some(sig);
        self.cached_files.clear();
        self.cached_lines_per_file.clear();
        self.last_error = None;

        let Some(doc) = cad_doc else {
            self.last_error = Some("Load a STEP model or 2D Sketch first.".to_string());
            return;
        };
        let Some(setup) = project.setups.get(setup_idx) else {
            self.last_error = Some("No active Setup.".to_string());
            return;
        };

        let proj_dir = project_file_path.and_then(Path::parent);
        let post_profile = match resolve_setup_post_profile(project, setup_idx, proj_dir, None) {
            Ok(resolved) => resolved.profile,
            Err(_) => {
                let mut fallback = self
                    .available_profiles
                    .iter()
                    .find(|p| p.id.eq_ignore_ascii_case(&setup.post_profile))
                    .or_else(|| self.available_profiles.first())
                    .cloned();
                if let Some(ref mut prof) = fallback
                    && let Ok(rm) = resolve_project_machine(project, proj_dir)
                {
                    if let Some(ref hdr) = rm.machine.program_header_override {
                        prof.program_header = hdr.clone();
                    }
                    if let Some(ref ftr) = rm.machine.program_footer_override {
                        prof.program_footer = ftr.clone();
                    }
                }
                let Some(prof) = fallback else {
                    self.last_error = Some("No post-processor profile available.".to_string());
                    return;
                };
                prof
            }
        };

        let proj_label = project_file_path
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .unwrap_or(&project.project_name);
        let stem = project_file_path
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            .map(|s| s.trim_end_matches(".chip"))
            .unwrap_or(&project.project_name);

        match post_process_project_setup(&SetupPostRequest {
            project,
            setup_idx,
            cad_doc: doc.as_ref(),
            cad_revision,
            cache,
            post_profile: &post_profile,
            project_label: proj_label,
            program_stem: stem,
        }) {
            Ok(files) => {
                self.cached_lines_per_file = files
                    .iter()
                    .map(|f| f.content.lines().map(ToOwned::to_owned).collect())
                    .collect();
                self.cached_files = files;
                if self.selected_file_tab >= self.cached_files.len() {
                    self.selected_file_tab = 0;
                }
            }
            Err(e) => {
                self.last_error = Some(e);
            }
        }
    }

    /// Dialog-free headless G-code post-processing for `setup_idx`, returning typed
    /// [`PostError`] diagnostics while synchronizing this panel's cached preview files.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn post_setup_headless(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        cad_revision: u64,
        cache: &ToolpathCache,
        project_file_path: Option<&Path>,
        profile_override: Option<&PostProfile>,
        file_stem: &str,
    ) -> Result<Vec<PostOutputFile>, PostError> {
        let setup = project
            .setups
            .get(setup_idx)
            .ok_or_else(|| PostError::NoOperations {
                setup_name: format!("setup #{setup_idx}"),
            })?;

        let owned_profile: PostProfile;
        let post_profile: &PostProfile = if let Some(prof) = profile_override {
            prof
        } else {
            let proj_dir = project_file_path.and_then(Path::parent);
            self.ensure_profiles_loaded(proj_dir);
            owned_profile = match resolve_setup_post_profile(project, setup_idx, proj_dir, None) {
                Ok(resolved) => resolved.profile,
                Err(err) => {
                    if setup.post_profile_file.is_some() || project.machine_file.is_some() {
                        return Err(PostError::Parse {
                            source_name: setup.name.clone(),
                            message: err.to_string(),
                        });
                    }
                    let mut fallback = self
                        .available_profiles
                        .iter()
                        .find(|p| p.id.eq_ignore_ascii_case(&setup.post_profile))
                        .cloned()
                        .ok_or_else(|| PostError::UnknownProfile {
                            id_or_path: setup.post_profile.clone(),
                        })?;
                    if let Ok(rm) = resolve_project_machine(project, proj_dir) {
                        if let Some(ref hdr) = rm.machine.program_header_override {
                            fallback.program_header = hdr.clone();
                        }
                        if let Some(ref ftr) = rm.machine.program_footer_override {
                            fallback.program_footer = ftr.clone();
                        }
                    }
                    fallback
                }
            };
            &owned_profile
        };

        let resolved = setup
            .resolve_with_sketches(cad_doc, &project.sketches, project.display_units)
            .map_err(|e| PostError::Parse {
                source_name: setup.name.clone(),
                message: format!("Setup WCS error: {e}"),
            })?;

        let ready = collect_ready_setup_operations(project, setup_idx, cache, cad_revision);
        if ready.is_empty() {
            let err = PostError::NoOperations {
                setup_name: setup.name.clone(),
            };
            self.last_error = Some(err.to_string());
            self.cached_files.clear();
            self.cached_lines_per_file.clear();
            return Err(err);
        }

        let post_ops: Vec<OperationPostInput<'_>> = ready
            .iter()
            .map(|item| OperationPostInput {
                op_name: &item.op.name,
                tool: item.tool,
                toolpath: item.toolpath.as_ref(),
            })
            .collect();

        let post_stock = match resolved.stock {
            ResolvedStockGeometry::Box { aabb_wcs, .. } => PostStockSummary::Box {
                size_mm: aabb_wcs.size(),
            },
            ResolvedStockGeometry::Cylinder {
                axis,
                radius_mm,
                min_axial_mm,
                max_axial_mm,
                ..
            } => PostStockSummary::Cylinder {
                axis_label: match axis {
                    StockAxis::X => 'X',
                    StockAxis::Y => 'Y',
                    StockAxis::Z => 'Z',
                },
                diameter_mm: 2.0 * radius_mm,
                length_mm: (max_axial_mm - min_axial_mm).abs(),
            },
        };
        let post_rotary = resolved.rotary.map(|rot| PostRotarySetup {
            axis_letter: rot.axis_letter,
            axis_label: rot.axis.label(),
            mode_label: rot.mode.label(),
            stock_outer_radius_mm: rot.stock_outer_radius_mm,
            clearance_radius_mm: rot.clearance_radius_mm,
            unwind_mode: rot.unwind_mode,
        });

        let proj_label = project_file_path
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .unwrap_or(&project.project_name);

        let post_fixture_datum = build_post_fixture_datum(setup, &resolved, project.display_units);

        let post_input = SetupPostInput {
            project_name: proj_label,
            setup_name: &setup.name,
            wcs_slot: setup.wcs_slot,
            wcs_origin_description: describe_wcs_origin_with_fixtures(&setup.wcs, &setup.fixtures),
            stock: post_stock,
            rotary: post_rotary,
            fixture_datum: post_fixture_datum,
            clearance_z_wcs: resolved.clearance_z_wcs,
            retract_z_wcs: resolved.retract_z_wcs,
            operations: post_ops,
        };

        let stem = if file_stem.trim().is_empty() {
            project_file_path
                .and_then(|p| p.file_stem())
                .and_then(|s| s.to_str())
                .map(|s| s.trim_end_matches(".chip"))
                .unwrap_or(&project.project_name)
        } else {
            file_stem
        };

        match post_process_setup(&post_input, post_profile, stem) {
            Ok(files) => {
                self.cached_sig = None;
                self.last_error = None;
                self.cached_lines_per_file = files
                    .iter()
                    .map(|f| f.content.lines().map(ToOwned::to_owned).collect())
                    .collect();
                self.cached_files = files.clone();
                if self.selected_file_tab >= self.cached_files.len() {
                    self.selected_file_tab = 0;
                }
                Ok(files)
            }
            Err(err) => {
                self.cached_sig = None;
                self.cached_files.clear();
                self.cached_lines_per_file.clear();
                self.last_error = Some(err.to_string());
                Err(err)
            }
        }
    }

    pub fn show_ui(&mut self, ui: &mut egui::Ui, ctx: GCodePanelCtx<'_>) -> Option<GCodeUiAction> {
        let GCodePanelCtx {
            project,
            setup_idx,
            cad_doc,
            cad_revision,
            cache,
            project_file_path,
            sim_state,
            logs,
        } = ctx;
        let mut action: Option<GCodeUiAction> = None;
        let proj_dir = project_file_path.and_then(|p| p.parent());
        self.ensure_profiles_loaded(proj_dir);
        let first_crit = sim_state
            .active_result
            .as_ref()
            .and_then(|r| r.critical_diagnostics().next().cloned());

        // Top Bar: Post-Processor Profile Selector, Load Custom .post.toml, Safety Status, & Export Button
        ui.horizontal_wrapped(|ui| {
            ui.label("Post Profile:");
            if setup_idx < project.setups.len() {
                let current_id = project.setups[setup_idx].post_profile.clone();
                let current_label = self
                    .available_profiles
                    .iter()
                    .find(|p| p.id.eq_ignore_ascii_case(&current_id))
                    .map(|p| p.name.as_str())
                    .unwrap_or(&current_id);

                let mut chosen_id = current_id.clone();
                egui::ComboBox::from_id_salt("gcode_post_profile_combo")
                    .selected_text(current_label)
                    .width(240.0)
                    .show_ui(ui, |ui| {
                        for prof in &self.available_profiles {
                            ui.selectable_value(&mut chosen_id, prof.id.clone(), &prof.name)
                                .on_hover_text(format!("Post-process active Setup with '{}'", prof.name));
                        }
                    })
                    .response
                    .on_hover_text("Select CNC controller post-processor profile for G-code preview and export");
                if chosen_id != current_id {
                    action = Some(GCodeUiAction::SetSetupPostProfile {
                        setup_idx,
                        profile_id: chosen_id,
                    });
                    self.cached_sig = None;
                }
            }

            if ui
                .small_button("Inspect / Customize Post…")
                .on_hover_text(
                    "Inspect built-in or custom .post.toml settings, or clone a read-only built-in profile into your user config folder",
                )
                .clicked()
            {
                let cur_id = project
                    .setups
                    .get(setup_idx)
                    .map_or_else(|| "grbl".to_string(), |s| s.post_profile.clone());
                action = Some(GCodeUiAction::OpenPostProfileInspector(cur_id));
            }

            if ui
                .small_button("Load .post.toml…")
                .on_hover_text("Load a custom TOML post-processor profile from disk")
                .clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("ChipCutter Post Profile", &["toml"])
                    .pick_file()
            {
                match PostProfile::load_from_path(&path) {
                    Ok(prof) => {
                        let pid = prof.id.clone();
                        let pname = prof.name.clone();
                        self.custom_loaded_profiles.push(prof);
                        self.refresh_profiles(proj_dir);
                        if setup_idx < project.setups.len() {
                            action = Some(GCodeUiAction::SetSetupPostProfile {
                                setup_idx,
                                profile_id: pid,
                            });
                            self.cached_sig = None;
                        }
                        logs.push(format!(
                            "Loaded custom post profile '{pname}' from '{}'.",
                            path.display()
                        ));
                    }
                    Err(e) => {
                        logs.push(format!(
                            "ERROR loading post profile '{}': {e}",
                            path.display()
                        ));
                    }
                }
            }

            ui.separator();

            let verified =
                sim_state.is_verified_up_to_date(project, setup_idx, cache, cad_revision);
            let crit_count = sim_state
                .active_result
                .as_ref()
                .map_or(0, |r| r.critical_error_count());

            let verify_tip = if crit_count > 0 {
                "Click to jump to the first critical crash or gouge in 3D"
            } else if !verified {
                "Simulation is out of date — click to run 3D verification before machining"
            } else {
                "Simulation matches current toolpaths with 0 crashes or gouges"
            };
            if sim_verification_badge(ui, verified, crit_count, Some(verify_tip)).clicked() {
                if let Some(diag) = first_crit.clone() {
                    action = Some(GCodeUiAction::JumpToCrash(Box::new(diag)));
                } else if !verified {
                    action = Some(GCodeUiAction::RunSimulationFirst);
                }
            }

            let can_export = !self.cached_files.is_empty();
            if ui
                .add_enabled(can_export, egui::Button::new("Export G-Code…"))
                .on_hover_text("Save posted CNC G-code program(s) to disk (opens safety gate if unverified or collisions exist)")
                .on_disabled_hover_text("Generate clean toolpaths in the active Setup first to preview and export G-code")
                .clicked()
            {
                if crit_count > 0 {
                    self.show_safety_gate_modal = true;
                    self.pending_unverified_warning = false;
                    self.safety_gate_target = SafetyGateExportTarget::ActiveSetup;
                    self.safety_gate_affected_setups.clear();
                } else if !verified {
                    self.show_safety_gate_modal = true;
                    self.pending_unverified_warning = true;
                    self.safety_gate_target = SafetyGateExportTarget::ActiveSetup;
                    self.safety_gate_affected_setups.clear();
                } else {
                    self.export_files_with_dialog(logs);
                }
            }

            if project.setups.len() > 1
                && ui
                    .add_enabled(cad_doc.is_some(), egui::Button::new("Export All Setups…"))
                    .on_hover_text(
                        "Verify simulation across all Setups, then choose an output folder to batch-export sanitized G-code files",
                    )
                    .clicked()
                && let Some(doc) = cad_doc
            {
                self.trigger_export_all_setups_action(
                    project,
                    doc.as_ref(),
                    cad_revision,
                    cache,
                    project_file_path,
                    sim_state,
                    logs,
                );
            }
        });

        self.rebuild_preview_if_needed(
            project,
            setup_idx,
            cad_doc,
            cad_revision,
            cache,
            project_file_path,
        );

        // Safety Gate Confirmation Modal (`06-simulation.md` §4)
        if self.show_safety_gate_modal {
            let pending_unverified = self.pending_unverified_warning;
            let export_target = self.safety_gate_target;
            let affected_setups = self.safety_gate_affected_setups.clone();
            let title = if pending_unverified {
                "Simulation Not Yet Verified"
            } else {
                "CRITICAL CRASH / GOUGE DETECTED — EXPORT BLOCKED"
            };
            let mut open = self.show_safety_gate_modal;
            let mut close_modal = false;
            let mut export_now = false;
            ModalShell::new("gcode_safety_gate_modal", title)
                .fixed_width(480.0)
                .resizable(false)
                .show(
                    ui.ctx(),
                    &mut open,
                    |ui| {
                        if pending_unverified {
                            if export_target == SafetyGateExportTarget::AllSetups {
                                callout_banner(ui, BannerKind::Warn, None, |ui| {
                                    ui.label(
                                        "Simulation verification is not up to date for one or more Setups in this project:",
                                    );
                                });
                                ui.add_space(4.0);
                                if !affected_setups.is_empty() {
                                    code_frame(ui, |ui| {
                                        for s in &affected_setups {
                                            ui.monospace(format!("• {s}"));
                                        }
                                    });
                                    ui.add_space(4.0);
                                }
                                ui.label(
                                    "Run Simulation across all Setups first to verify zero G0 rapid crashes, gouges, or holder collisions.",
                                );
                            } else {
                                callout_banner(ui, BannerKind::Warn, None, |ui| {
                                    ui.label(
                                        "Heightmap crash & gouge verification has not been run on the current toolpaths.",
                                    );
                                });
                                ui.add_space(4.0);
                                ui.label(
                                    "Run Simulation first to verify zero G0 rapid crashes, gouges, or holder collisions.",
                                );
                            }
                        } else if export_target == SafetyGateExportTarget::AllSetups {
                            callout_banner(ui, BannerKind::Error, None, |ui| {
                                ui.label(
                                    "ChipCutter detected critical physical collisions or part gouges in one or more Setups:",
                                );
                            });
                            ui.add_space(4.0);
                            if !affected_setups.is_empty() {
                                code_frame(ui, |ui| {
                                    for s in &affected_setups {
                                        ui.monospace(format!("• {s}"));
                                    }
                                });
                            }
                        } else {
                            callout_banner(ui, BannerKind::Error, None, |ui| {
                                ui.label(
                                    "ChipCutter detected critical physical collisions or part gouges in this Setup:",
                                );
                            });
                            ui.add_space(4.0);
                            if let Some(res) = &sim_state.active_result {
                                code_frame(ui, |ui| {
                                    for d in res.critical_diagnostics() {
                                        ui.monospace(format!(
                                            "• [{}] {}: {}",
                                            d.kind.label(),
                                            d.op_name,
                                            d.message
                                        ));
                                    }
                                });
                            }
                        }
                    },
                    |ui| {
                        if pending_unverified {
                            modal_footer(
                                ui,
                                |ui| {
                                    if danger_button(ui, "Export Unverified Anyway")
                                        .on_hover_text(
                                            "Bypass simulation verification and save the posted G-code directly to disk",
                                        )
                                        .clicked()
                                    {
                                        export_now = true;
                                    }
                                },
                                |ui| {
                                    if primary_button(ui, "Run Simulation Now")
                                        .on_hover_text(
                                            "Close this prompt and run material removal and crash verification first",
                                        )
                                        .clicked()
                                    {
                                        close_modal = true;
                                        action = Some(GCodeUiAction::RunSimulationFirst);
                                    }
                                    if ui.button("Cancel").clicked() {
                                        close_modal = true;
                                    }
                                },
                            );
                        } else {
                            modal_footer(
                                ui,
                                |ui| {
                                    if danger_button(ui, "Acknowledge Risk & Override Export")
                                        .on_hover_text(
                                            "Override the crash safety gate and export the G-code files anyway (use with caution)",
                                        )
                                        .clicked()
                                    {
                                        export_now = true;
                                    }
                                },
                                |ui| {
                                    if let Some(diag) = first_crit.clone()
                                        && primary_button(ui, "Jump to Crash in 3D")
                                            .on_hover_text(
                                                "Abort G-code export and focus the 3D viewport on the first detected collision",
                                            )
                                            .clicked()
                                    {
                                        close_modal = true;
                                        action = Some(GCodeUiAction::JumpToCrash(Box::new(diag)));
                                    }
                                    if ui.button("Cancel").clicked() {
                                        close_modal = true;
                                    }
                                },
                            );
                        }
                    },
                );
            if close_modal || export_now {
                open = false;
            }
            self.show_safety_gate_modal = open;
            if export_now {
                match export_target {
                    SafetyGateExportTarget::ActiveSetup => {
                        self.export_files_with_dialog(logs);
                    }
                    SafetyGateExportTarget::AllSetups => {
                        if let Some(doc) = cad_doc {
                            self.export_all_setups_with_dialog(
                                project,
                                doc.as_ref(),
                                cad_revision,
                                cache,
                                project_file_path,
                                logs,
                            );
                        }
                    }
                }
            }
        }

        ui.separator();

        if let Some((has_err, msg)) = self.last_batch_export_banner.clone() {
            let kind = if has_err {
                BannerKind::Warn
            } else {
                BannerKind::Clean
            };
            if dismissible_banner(ui, kind, &msg, |_| {}) {
                self.last_batch_export_banner = None;
            }
            ui.separator();
        }

        if let Some(setup) = project.setups.get(setup_idx)
            && let Some(active_prof) = self
                .available_profiles
                .iter()
                .find(|p| p.id.eq_ignore_ascii_case(&setup.post_profile))
            && active_prof.source == PostProfileSource::ProjectOrBundle
        {
            status_row(
                ui,
                StatusBadgeKind::NeedsRepick,
                &format!(
                    "Custom post profile '{}' was loaded from this project/bundle — review header, tool-change, and footer G-code before machining.",
                    active_prof.id
                ),
            );
            ui.separator();
        }

        if let Some(err) = &self.last_error {
            ui.weak(err);
            return action;
        }
        if self.cached_files.is_empty() {
            ui.weak("No G-code output generated.");
            return action;
        }

        // File Tabs (when `split_files_by_tool` emits multiple `.nc` files) + Line Stats
        ui.horizontal_wrapped(|ui| {
            for (idx, f) in self.cached_files.iter().enumerate() {
                let lbl = format!("{} ({}L)", f.filename, f.line_count);
                ui.selectable_value(&mut self.selected_file_tab, idx, lbl)
                    .on_hover_text(format!("Preview generated G-code file '{}'", f.filename));
            }
            if let Some(active) = self.cached_files.get(self.selected_file_tab) {
                ui.separator();
                ui.weak(format!(
                    "Max line: {} chars | Tools: {:?}",
                    active.max_line_chars, active.tool_numbers
                ));
                ui.separator();
                let _ = copy_with_feedback_button(
                    ui,
                    ("gcode_preview_copy", self.selected_file_tab),
                    "Copy G-Code",
                    "Copy active posted G-code file to clipboard",
                    || active.content.clone(),
                );
            }
        });

        // Virtualized 60-FPS Monospace G-Code Viewer (`show_rows`)
        if let Some(lines) = self.cached_lines_per_file.get(self.selected_file_tab) {
            let tok = ThemeTokens::from_ui(ui);
            code_frame(ui, |ui| {
                let row_h = ui.text_style_height(&egui::TextStyle::Monospace);
                egui::ScrollArea::vertical()
                    .id_salt(("gcode_preview_scroll", self.selected_file_tab))
                    .auto_shrink([false, false])
                    .show_rows(ui, row_h, lines.len(), |ui, row_range| {
                        for line_idx in row_range {
                            let line = &lines[line_idx];
                            let col = gcode_line_color(line, &tok);
                            ui.horizontal(|ui| {
                                ui.weak(format!("{:>5} ", line_idx + 1));
                                ui.colored_label(col, egui::RichText::new(line).monospace());
                            });
                        }
                    });
            });
        }

        action
    }

    pub fn trigger_export_action(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        cache: &ToolpathCache,
        cad_revision: u64,
        sim_state: &SimulationPanelState,
        logs: &mut Vec<String>,
    ) {
        let verified = sim_state.is_verified_up_to_date(project, setup_idx, cache, cad_revision);
        let crit_count = sim_state
            .active_result
            .as_ref()
            .map_or(0, |r| r.critical_error_count());
        if crit_count > 0 {
            self.show_safety_gate_modal = true;
            self.pending_unverified_warning = false;
            self.safety_gate_target = SafetyGateExportTarget::ActiveSetup;
            self.safety_gate_affected_setups.clear();
        } else if !verified {
            self.show_safety_gate_modal = true;
            self.pending_unverified_warning = true;
            self.safety_gate_target = SafetyGateExportTarget::ActiveSetup;
            self.safety_gate_affected_setups.clear();
        } else {
            self.export_files_with_dialog(logs);
        }
    }

    /// Evaluates simulation verification and critical error status across every Setup in `project`
    /// before batch G-code export (`Export All Setups…`).
    #[must_use]
    pub fn evaluate_batch_export_safety_gate(
        project: &ProjectDocument,
        cache: &ToolpathCache,
        cad_revision: u64,
        sim_state: &SimulationPanelState,
    ) -> ExportSafetyGateVerdict {
        let mut critical_setups = Vec::new();
        let mut unverified_setups = Vec::new();
        for (si, setup) in project.setups.iter().enumerate() {
            let (verified, crit_count, _) =
                sim_state.setup_verification_status(project, si, cache, cad_revision);
            if crit_count > 0 {
                critical_setups.push(format!("{} ({crit_count} critical error(s))", setup.name));
            } else if !verified {
                unverified_setups.push(setup.name.clone());
            }
        }
        if !critical_setups.is_empty() {
            ExportSafetyGateVerdict::BlockCriticalErrors {
                affected_setups: critical_setups,
            }
        } else if !unverified_setups.is_empty() {
            ExportSafetyGateVerdict::WarnUnverified { unverified_setups }
        } else {
            ExportSafetyGateVerdict::ProceedImmediately
        }
    }

    /// Runs the batch pre-export safety gate without opening an OS folder dialog.
    ///
    /// Returns `ExportSafetyGateVerdict::ProceedImmediately` when every Setup is verified with
    /// zero critical errors; otherwise configures and opens the safety gate `ModalShell`.
    pub fn gate_batch_export_request(
        &mut self,
        project: &ProjectDocument,
        cache: &ToolpathCache,
        cad_revision: u64,
        sim_state: &SimulationPanelState,
    ) -> ExportSafetyGateVerdict {
        let verdict =
            Self::evaluate_batch_export_safety_gate(project, cache, cad_revision, sim_state);
        match &verdict {
            ExportSafetyGateVerdict::BlockCriticalErrors { affected_setups } => {
                self.show_safety_gate_modal = true;
                self.pending_unverified_warning = false;
                self.safety_gate_target = SafetyGateExportTarget::AllSetups;
                self.safety_gate_affected_setups = affected_setups.clone();
            }
            ExportSafetyGateVerdict::WarnUnverified { unverified_setups } => {
                self.show_safety_gate_modal = true;
                self.pending_unverified_warning = true;
                self.safety_gate_target = SafetyGateExportTarget::AllSetups;
                self.safety_gate_affected_setups = unverified_setups.clone();
            }
            ExportSafetyGateVerdict::ProceedImmediately => {
                self.show_safety_gate_modal = false;
                self.pending_unverified_warning = false;
                self.safety_gate_target = SafetyGateExportTarget::AllSetups;
                self.safety_gate_affected_setups.clear();
            }
        }
        verdict
    }

    /// Runs the batch pre-export simulation safety gate and opens the folder picker immediately
    /// only when every Setup is verified with zero critical errors.
    #[allow(clippy::too_many_arguments)]
    pub fn trigger_export_all_setups_action(
        &mut self,
        project: &ProjectDocument,
        cad_doc: &CadDocument,
        cad_revision: u64,
        cache: &ToolpathCache,
        project_file_path: Option<&Path>,
        sim_state: &SimulationPanelState,
        logs: &mut Vec<String>,
    ) {
        if matches!(
            self.gate_batch_export_request(project, cache, cad_revision, sim_state),
            ExportSafetyGateVerdict::ProceedImmediately
        ) {
            self.export_all_setups_with_dialog(
                project,
                cad_doc,
                cad_revision,
                cache,
                project_file_path,
                logs,
            );
        }
    }

    /// Explicitly acknowledges the active batch safety gate and writes all Setups to `dir`
    /// (headless override path shared by tests and automation).
    #[allow(clippy::too_many_arguments)]
    pub fn override_export_all_setups_to_dir(
        &mut self,
        project: &ProjectDocument,
        cad_doc: &CadDocument,
        cad_revision: u64,
        cache: &ToolpathCache,
        project_file_path: Option<&Path>,
        dir: &Path,
        logs: &mut Vec<String>,
    ) -> Result<BatchExportSummary, String> {
        self.show_safety_gate_modal = false;
        self.pending_unverified_warning = false;
        self.safety_gate_affected_setups.clear();
        let res = export_all_setups_to_dir(
            project,
            cad_doc,
            cad_revision,
            cache,
            project_file_path,
            &self.custom_loaded_profiles,
            dir,
        );
        if let Ok(ref summary) = res {
            let banner = format!(
                "Batch Export (override) to '{}': {}/{} Setup(s) exported.",
                summary.output_dir.display(),
                summary.succeeded_setup_count(),
                summary.setups.len(),
            );
            logs.push(format!("[BATCH POST] {banner}"));
            self.last_batch_export_banner = Some((summary.failed_setup_count() > 0, banner));
        }
        res
    }

    pub fn export_all_setups_with_dialog(
        &mut self,
        project: &ProjectDocument,
        cad_doc: &CadDocument,
        cad_revision: u64,
        cache: &ToolpathCache,
        project_file_path: Option<&Path>,
        logs: &mut Vec<String>,
    ) {
        let Some(dir) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        match export_all_setups_to_dir(
            project,
            cad_doc,
            cad_revision,
            cache,
            project_file_path,
            &self.custom_loaded_profiles,
            &dir,
        ) {
            Ok(summary) => {
                for item in &summary.setups {
                    if let Some(err) = &item.error {
                        logs.push(format!(
                            "[BATCH POST] Setup '{}' [{}] FAILED: {err}",
                            item.setup_name, item.post_profile_id
                        ));
                    } else {
                        logs.push(format!(
                            "[BATCH POST] Setup '{}' [{}]: wrote {} file(s) ({} lines).",
                            item.setup_name,
                            item.post_profile_id,
                            item.files_written.len(),
                            item.lines_written
                        ));
                    }
                    for w in &item.warnings {
                        logs.push(format!(
                            "[BATCH POST WARN] Setup '{}': {w}",
                            item.setup_name
                        ));
                    }
                }
                let ok_n = summary.succeeded_setup_count();
                let fail_n = summary.failed_setup_count();
                let warn_n = summary.total_warning_count();
                let banner = format!(
                    "Batch Export to '{}': {}/{} Setup(s) exported ({} file(s), {} lines, {} warning(s), {} failed).",
                    summary.output_dir.display(),
                    ok_n,
                    summary.setups.len(),
                    summary.total_files_written,
                    summary.total_lines,
                    warn_n,
                    fail_n,
                );
                logs.push(format!("[BATCH POST] {banner}"));
                self.last_batch_export_banner = Some((fail_n > 0 || warn_n > 0, banner));
            }
            Err(err) => {
                let msg = format!("Batch Export failed: {err}");
                logs.push(format!("[BATCH POST ERROR] {msg}"));
                self.last_batch_export_banner = Some((true, msg));
            }
        }
    }

    fn export_files_with_dialog(&self, logs: &mut Vec<String>) {
        if self.cached_files.is_empty() {
            return;
        }
        if self.cached_files.len() == 1 {
            let f = &self.cached_files[0];
            if let Some(dest) = rfd::FileDialog::new()
                .set_file_name(&f.filename)
                .save_file()
            {
                match std::fs::write(&dest, &f.content) {
                    Ok(()) => logs.push(format!(
                        "Exported G-code ({} lines) to '{}'.",
                        f.line_count,
                        dest.display()
                    )),
                    Err(e) => logs.push(format!("ERROR writing '{}': {e}", dest.display())),
                }
            }
        } else if let Some(dir) = rfd::FileDialog::new().pick_folder() {
            for f in &self.cached_files {
                let safe_name = match validate_safe_output_filename(&f.filename) {
                    Ok(name) => name,
                    Err(e) => {
                        logs.push(format!("ERROR skipping unsafe filename: {e}"));
                        continue;
                    }
                };
                let dest = dir.join(safe_name);
                match std::fs::write(&dest, &f.content) {
                    Ok(()) => logs.push(format!(
                        "Exported '{}' ({} lines).",
                        dest.display(),
                        f.line_count
                    )),
                    Err(e) => logs.push(format!("ERROR writing '{}': {e}", dest.display())),
                }
            }
        }
    }
}

fn gcode_line_color(line: &str, tok: &crate::theme::ThemeTokens) -> egui::Color32 {
    let t = line.trim_start();
    if t.starts_with('(') || t.starts_with(';') || t == "%" {
        tok.gcode_comment
    } else if t.contains("G0 ") || t.ends_with("G0") {
        tok.gcode_rapid
    } else if t.contains("G1 ") || t.ends_with("G1") {
        tok.gcode_feed
    } else if t.contains("G2 ")
        || t.contains("G3 ")
        || t.contains("G81")
        || t.contains("G82")
        || t.contains("G83")
        || t.contains("G73")
    {
        tok.gcode_arc
    } else if t.contains("M6")
        || t.contains("M3")
        || t.contains("M5")
        || t.contains("M30")
        || t.contains("M2")
    {
        tok.gcode_spindle
    } else {
        tok.gcode_coord
    }
}

/// Actions emitted by standalone Backplot `[G-Code Preview]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackplotGCodeUiAction {
    /// User clicked a 1-based G-code line to scrub the 3D cutter & Tri-Dexel stock to that move.
    SelectLine(usize),
}

/// Renders `[G-Code Preview]` in isolated `WorkspaceMode::GCodeBackplot`:
/// - Virtualized scrolling (`ScrollArea::show_rows`) over external G-code lines
/// - Live active-line highlight synced to `ScrubSnapshot.source_line`
/// - Per-line ASCII gutter severity badges (`[!]`, `[WARN]`) for parse & simulation diagnostics
/// - Click-line-to-scrub jumping the 3D cutter & Tri-Dexel stock directly to that block
pub fn show_backplot_gcode_preview_ui(
    ui: &mut egui::Ui,
    backplot: &mut crate::app::backplot::BackplotSessionState,
) -> Option<BackplotGCodeUiAction> {
    let tok = ThemeTokens::from_ui(ui);
    let mut action: Option<BackplotGCodeUiAction> = None;

    ui.horizontal_wrapped(|ui| {
        ui.strong(format!("Backplot G-Code: {}", backplot.source_label));
        ui.weak(format!("({} lines)", backplot.raw_lines.len()));
        if let Some(ln) = backplot.active_line {
            ui.monospace(format!("Active: Line {ln}"));
        }
        ui.weak("Click any motion line to scrub 3D cutter & stock");
    });
    ui.separator();

    if backplot.raw_lines.is_empty() {
        ui.weak("No G-code lines loaded.");
        return None;
    }

    // Build per-line worst severity + hover message map from parse & simulation diagnostics
    let mut line_severity: std::collections::HashMap<usize, (bool, String)> =
        std::collections::HashMap::new();
    if let Some(rep) = &backplot.last_report {
        for d in &rep.parse_diagnostics {
            let is_err = matches!(d.severity, chip_gcode::ParseSeverity::Error);
            let entry = line_severity
                .entry(d.line)
                .or_insert_with(|| (is_err, String::new()));
            entry.0 |= is_err;
            if !entry.1.is_empty() {
                entry.1.push('\n');
            }
            entry.1.push_str(&format!(
                "[{}] {}",
                d.severity.label().to_ascii_uppercase(),
                d.message
            ));
        }
        if let Some(sim) = &rep.sim_result {
            for d in &sim.diagnostics {
                if let Some(ln) = d.source_line {
                    let is_err = matches!(d.severity, chip_sim::SimSeverity::CriticalError);
                    let entry = line_severity
                        .entry(ln)
                        .or_insert_with(|| (is_err, String::new()));
                    entry.0 |= is_err;
                    if !entry.1.is_empty() {
                        entry.1.push('\n');
                    }
                    entry.1.push_str(&format!(
                        "{} {}: {}",
                        d.severity.badge(),
                        d.kind.label(),
                        d.message
                    ));
                }
            }
        }
    }

    let row_h = ui.text_style_height(&egui::TextStyle::Monospace).max(16.0) + 2.0;
    let total_rows = backplot.raw_lines.len();
    let scroll_target = backplot.scroll_to_line_request.take();

    code_frame(ui, |ui| {
        let mut scroll = egui::ScrollArea::both()
            .id_salt("backplot_gcode_preview_scroll")
            .auto_shrink([false, false]);
        if let Some(target_line) = scroll_target {
            let row_idx = target_line
                .saturating_sub(1)
                .min(total_rows.saturating_sub(1));
            let offset_y = (row_idx.saturating_sub(3) as f32) * row_h;
            scroll = scroll.vertical_scroll_offset(offset_y);
        }

        scroll.show_rows(ui, row_h, total_rows, |ui, range| {
            for idx in range {
                let line_num = idx + 1;
                let line_text = &backplot.raw_lines[idx];
                let is_active = backplot.active_line == Some(line_num);
                let diag_info = line_severity.get(&line_num);

                let desired = egui::vec2(ui.available_width().max(240.0), row_h);
                let (row_rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
                if ui.is_rect_visible(row_rect) {
                    if is_active {
                        ui.painter().rect_filled(
                            row_rect,
                            egui::CornerRadius::same(2),
                            tok.accent_soft,
                        );
                    } else if let Some((is_err, _)) = diag_info {
                        let bg = if *is_err { tok.error_bg } else { tok.warn_bg };
                        ui.painter()
                            .rect_filled(row_rect, egui::CornerRadius::same(2), bg);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(
                            row_rect,
                            egui::CornerRadius::same(2),
                            tok.elevated_bg,
                        );
                    }

                    let font = egui::FontId::monospace(12.0);
                    let gutter_x = row_rect.left() + 4.0;
                    let text_y = row_rect.center().y;

                    // Gutter severity badge (strictly ASCII, zero exotic Unicode)
                    let (badge, badge_color) = match diag_info {
                        Some((true, _)) => ("[!]  ", tok.error_fg),
                        Some((false, _)) => ("[WRN]", tok.warn_fg),
                        None if is_active => ("-->  ", tok.accent),
                        None => ("     ", tok.text_muted),
                    };
                    ui.painter().text(
                        egui::pos2(gutter_x, text_y),
                        egui::Align2::LEFT_CENTER,
                        badge,
                        font.clone(),
                        badge_color,
                    );

                    // 1-based line number
                    let ln_label = format!("{line_num:>5} ");
                    ui.painter().text(
                        egui::pos2(gutter_x + 42.0, text_y),
                        egui::Align2::LEFT_CENTER,
                        ln_label,
                        font.clone(),
                        if is_active {
                            tok.text_primary
                        } else {
                            tok.text_muted
                        },
                    );

                    // G-code block text
                    let code_color = gcode_line_color(line_text, &tok);
                    ui.painter().text(
                        egui::pos2(gutter_x + 90.0, text_y),
                        egui::Align2::LEFT_CENTER,
                        line_text,
                        font,
                        code_color,
                    );
                }

                let resp = if let Some((_, hover)) = diag_info {
                    resp.on_hover_text(hover)
                } else {
                    resp.on_hover_text(format!("Click to scrub 3D cutter to Line {line_num}"))
                };

                if resp.clicked() {
                    action = Some(BackplotGCodeUiAction::SelectLine(line_num));
                }
            }
        });
    });

    action
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::sync::Arc;

    use chip_cad::CadDocument;
    use chip_cam::{
        BoxAnchor27, ClEvent, MotionRole, Operation, OperationKind, Setup, StockConfig,
        ToolpathBuilder, WcsOriginMode, WorkOffsetSlot,
    };
    use chip_math::{DVec3, ParamLength};
    use chip_project::{
        ProjectDocument, ToolpathCache, compute_operation_input_hash,
        create_private_temp_extract_dir,
    };
    use chip_tools::{SpindleDirection, default_starter_tool_library};

    use super::export_all_setups_to_dir;

    #[test]
    fn export_all_setups_writes_sanitized_non_empty_gcode_for_every_setup() {
        let lib = default_starter_tool_library();
        let tool = lib.tools[0].clone();

        let mut project = ProjectDocument::new("../My Unsafe / Project: Name?");
        project.tools = lib.tools.clone();

        let make_setup = |id: &str, name: &str, slot: WorkOffsetSlot, post: &str| -> Setup {
            let mut s = Setup::new(id, name, slot);
            s.post_profile = post.to_string();
            s.wcs.origin = WcsOriginMode::StockBoxPoint {
                anchor: BoxAnchor27::TOP_CENTER,
            };
            s.stock = StockConfig::FixedBox {
                width_x: ParamLength::from_mm(120.0),
                depth_y: ParamLength::from_mm(120.0),
                height_z: ParamLength::from_mm(30.0),
                xy_align: chip_cam::FixedBoxXyAlign::CenterXy,
                z_align: chip_cam::FixedBoxZAlign::CenterZ,
            };
            let mut op = Operation::new(format!("{id}_op1"), "Face Pass", OperationKind::Facing);
            op.tool_id = Some(tool.id.clone());
            s.operations.push(op);
            s
        };
        project.setups = vec![
            make_setup("setup/1", "Setup 1 — Op 1", WorkOffsetSlot::G54, "grbl"),
            make_setup(
                "setup..2",
                "Setup 2 — Op 2",
                WorkOffsetSlot::G55,
                "linuxcnc",
            ),
        ];

        let mut cache = ToolpathCache::new(16);
        for s_idx in 0..2 {
            let mut b = ToolpathBuilder::new(format!("op_{s_idx}"));
            b.push_event(ClEvent::OperationStart {
                op_id: format!("op_{s_idx}"),
                op_name: "Face Pass".to_string(),
                strategy_name: "Facing".to_string(),
                est_time_sec: 10.0,
            });
            b.push_event(ClEvent::ToolChange {
                tool_number: tool.tool_number,
                length_offset: tool.length_offset_number,
                diameter_offset: tool.diameter_offset_number,
                tool_desc: tool.name.clone(),
                is_first_tool: true,
            });
            b.push_event(ClEvent::SpindleStart {
                rpm: 12_000.0,
                direction: SpindleDirection::Cw,
            });
            b.rapid_to(DVec3::new(-20.0, 0.0, 10.0));
            b.linear_to(DVec3::new(-20.0, 0.0, -1.0), 300.0, MotionRole::Plunge);
            b.linear_to(DVec3::new(20.0, 0.0, -1.0), 800.0, MotionRole::Cut);
            b.rapid_to(DVec3::new(20.0, 0.0, 10.0));
            b.push_event(ClEvent::OperationEnd);
            let hk = compute_operation_input_hash(&project, s_idx, 0, 1).unwrap();
            let op_id = project.setups[s_idx].operations[0].id.clone();
            cache.insert(op_id, hk, Arc::new(b.finish()));
        }

        let tmp = create_private_temp_extract_dir("chipcutter_m89_batch_export").unwrap();
        let summary =
            export_all_setups_to_dir(&project, &CadDocument::empty(), 1, &cache, None, &[], &tmp)
                .unwrap();

        assert_eq!(summary.setups.len(), 2);
        assert_eq!(
            summary.succeeded_setup_count(),
            2,
            "unexpected setup export outcomes: {:?}",
            summary.setups
        );
        assert_eq!(summary.failed_setup_count(), 0);
        assert!(summary.total_files_written >= 2);
        assert!(summary.total_lines > 10);

        for item in &summary.setups {
            assert!(item.error.is_none(), "unexpected error: {:?}", item.error);
            assert!(!item.files_written.is_empty());
            for path in &item.files_written {
                assert_eq!(
                    path.parent(),
                    Some(tmp.as_path()),
                    "exported file must stay strictly inside output_dir: {}",
                    path.display()
                );
                let text = std::fs::read_to_string(path).unwrap();
                assert!(!text.trim().is_empty());
                assert!(text.contains("G1"));
            }
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn safety_gate_modal_opens_and_closes_on_escape() {
        use super::{GCodePanelCtx, GCodePreviewPanelState};
        use crate::panels::simulation::SimulationPanelState;

        let project = ProjectDocument::new("Safety Gate Test");
        let cache = ToolpathCache::new(4);
        let sim_state = SimulationPanelState::default();
        let mut panel = GCodePreviewPanelState {
            show_safety_gate_modal: true,
            pending_unverified_warning: true,
            last_batch_export_banner: Some((false, "Exported 1/1 setup.".to_string())),
            ..Default::default()
        };
        let mut logs = Vec::new();
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 500.0));

        // Frame 1: renders panel, dismissible batch banner, verification badge, and safety gate modal
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = panel.show_ui(
                        ui,
                        GCodePanelCtx {
                            project: &project,
                            setup_idx: 0,
                            cad_doc: None,
                            cad_revision: 0,
                            cache: &cache,
                            project_file_path: None,
                            sim_state: &sim_state,
                            logs: &mut logs,
                        },
                    );
                });
            },
        );
        out.textures_delta.clear();
        assert!(panel.show_safety_gate_modal);
        assert!(!out.shapes.is_empty());

        // Frame 2: pressing Escape closes the ModalShell safety gate
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = panel.show_ui(
                        ui,
                        GCodePanelCtx {
                            project: &project,
                            setup_idx: 0,
                            cad_doc: None,
                            cad_revision: 0,
                            cache: &cache,
                            project_file_path: None,
                            sim_state: &sim_state,
                            logs: &mut logs,
                        },
                    );
                });
            },
        );
        out.textures_delta.clear();
        assert!(
            !panel.show_safety_gate_modal,
            "expected Escape key to close the Safety Gate ModalShell"
        );
    }

    fn build_two_setup_gate_fixture() -> (ProjectDocument, ToolpathCache) {
        let lib = default_starter_tool_library();
        let tool = lib.tools[0].clone();

        let mut project = ProjectDocument::new("Batch Gate Test");
        project.tools = lib.tools.clone();

        let make_setup = |id: &str, name: &str, slot: WorkOffsetSlot| -> Setup {
            let mut s = Setup::new(id, name, slot);
            s.post_profile = "grbl".to_string();
            s.wcs.origin = WcsOriginMode::StockBoxPoint {
                anchor: BoxAnchor27::TOP_CENTER,
            };
            s.stock = StockConfig::FixedBox {
                width_x: ParamLength::from_mm(100.0),
                depth_y: ParamLength::from_mm(100.0),
                height_z: ParamLength::from_mm(20.0),
                xy_align: chip_cam::FixedBoxXyAlign::CenterXy,
                z_align: chip_cam::FixedBoxZAlign::CenterZ,
            };
            let mut op = Operation::new(format!("{id}_op1"), "Face Pass", OperationKind::Facing);
            op.tool_id = Some(tool.id.clone());
            s.operations.push(op);
            s
        };
        project.setups = vec![
            make_setup("setup_1", "Setup 1 - Top", WorkOffsetSlot::G54),
            make_setup("setup_2", "Setup 2 - Bottom", WorkOffsetSlot::G55),
        ];

        let mut cache = ToolpathCache::new(16);
        for s_idx in 0..2 {
            let mut b = ToolpathBuilder::new(format!("op_{s_idx}"));
            b.push_event(ClEvent::ToolChange {
                tool_number: tool.tool_number,
                length_offset: tool.length_offset_number,
                diameter_offset: tool.diameter_offset_number,
                tool_desc: tool.name.clone(),
                is_first_tool: true,
            });
            b.push_event(ClEvent::SpindleStart {
                rpm: 12_000.0,
                direction: SpindleDirection::Cw,
            });
            b.rapid_to(DVec3::new(-20.0, 0.0, 10.0));
            b.linear_to(DVec3::new(-20.0, 0.0, -1.0), 300.0, MotionRole::Plunge);
            b.linear_to(DVec3::new(20.0, 0.0, -1.0), 800.0, MotionRole::Cut);
            b.rapid_to(DVec3::new(20.0, 0.0, 10.0));
            let hk = compute_operation_input_hash(&project, s_idx, 0, 1).unwrap();
            let op_id = project.setups[s_idx].operations[0].id.clone();
            cache.insert(op_id, hk, Arc::new(b.finish()));
        }
        (project, cache)
    }

    fn simulate_setup_for_gate_test(
        project: &ProjectDocument,
        setup_idx: usize,
        cache: &ToolpathCache,
        inject_crash: bool,
    ) -> Arc<chip_sim::SetupSimulationResult> {
        let doc = CadDocument::empty();
        let mut setup = project.setups[setup_idx].clone();
        let resolved = setup
            .resolve(&doc, chip_math::DisplayUnit::Millimeter)
            .unwrap();
        let tool = &project.tools[0];
        let tp = if inject_crash {
            let mut b = ToolpathBuilder::new("crash_op");
            b.rapid_to(DVec3::new(-20.0, 0.0, 10.0));
            b.rapid_to(DVec3::new(20.0, 0.0, -5.0)); // G0 rapid crash into solid stock
            b.rapid_to(DVec3::new(20.0, 0.0, 10.0));
            Arc::new(b.finish())
        } else {
            cache.get_for_operation(project, setup_idx, 0, 1).unwrap().1
        };
        let sim = chip_sim::run_setup_simulation(&chip_sim::SetupSimulationInput::new(
            &doc,
            &resolved,
            &[chip_sim::SimOperationInput {
                op_id: &setup.operations[0].id,
                op_name: &setup.operations[0].name,
                tool,
                fallback_spindle_rpm: 12_000.0,
                intentional_edge_break_mm: 0.0,
                toolpath: tp.as_ref(),
                source_provenance: None,
            }],
        ))
        .unwrap();
        Arc::new(sim)
    }

    #[test]
    fn batch_export_safety_gate_warns_unverified_blocks_critical_allows_override_and_proceeds_when_verified()
     {
        use super::{
            ExportSafetyGateVerdict, GCodePanelCtx, GCodePreviewPanelState, SafetyGateExportTarget,
        };
        use crate::panels::simulation::SimulationPanelState;

        let (project, cache) = build_two_setup_gate_fixture();
        let mut sim_state = SimulationPanelState::default();
        let mut panel = GCodePreviewPanelState::default();

        // 1. Neither setup simulated -> WarnUnverified listing both setups
        let v1 = panel.gate_batch_export_request(&project, &cache, 1, &sim_state);
        assert_eq!(
            v1,
            ExportSafetyGateVerdict::WarnUnverified {
                unverified_setups: vec![
                    "Setup 1 - Top".to_string(),
                    "Setup 2 - Bottom".to_string(),
                ],
            }
        );
        assert!(panel.show_safety_gate_modal);
        assert!(panel.pending_unverified_warning);
        assert_eq!(panel.safety_gate_target, SafetyGateExportTarget::AllSetups);

        // Render modal to confirm warning modal text + "Export Unverified Anyway" button
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 500.0));
        let mut logs = Vec::new();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = panel.show_ui(
                        ui,
                        GCodePanelCtx {
                            project: &project,
                            setup_idx: 0,
                            cad_doc: None,
                            cad_revision: 1,
                            cache: &cache,
                            project_file_path: None,
                            sim_state: &sim_state,
                            logs: &mut logs,
                        },
                    );
                });
            },
        );
        out.textures_delta.clear();
        assert!(panel.show_safety_gate_modal);

        // 2. Setup 1 verified cleanly, Setup 2 unverified -> WarnUnverified listing only Setup 2
        let sim_ok_0 = simulate_setup_for_gate_test(&project, 0, &cache, false);
        assert_eq!(sim_ok_0.critical_error_count(), 0);
        sim_state.record_verified_setup_result(&project, 0, &cache, 1, sim_ok_0);
        let v2 = panel.gate_batch_export_request(&project, &cache, 1, &sim_state);
        assert_eq!(
            v2,
            ExportSafetyGateVerdict::WarnUnverified {
                unverified_setups: vec!["Setup 2 - Bottom".to_string()],
            }
        );
        assert!(panel.show_safety_gate_modal);
        assert!(panel.pending_unverified_warning);

        // 3. Setup 2 has a critical rapid crash -> BlockCriticalErrors listing Setup 2
        let sim_crash_1 = simulate_setup_for_gate_test(&project, 1, &cache, true);
        assert!(
            sim_crash_1.critical_error_count() > 0,
            "expected rapid crash diagnostic"
        );
        sim_state.record_verified_setup_result(&project, 1, &cache, 1, sim_crash_1);
        let v3 = panel.gate_batch_export_request(&project, &cache, 1, &sim_state);
        match v3 {
            ExportSafetyGateVerdict::BlockCriticalErrors { affected_setups } => {
                assert_eq!(affected_setups.len(), 1);
                assert!(affected_setups[0].contains("Setup 2 - Bottom"));
            }
            other => panic!("expected BlockCriticalErrors, got {other:?}"),
        }
        assert!(panel.show_safety_gate_modal);
        assert!(!panel.pending_unverified_warning);

        // Explicit override writes all setups to disk and closes the gate modal
        let tmp = create_private_temp_extract_dir("chipcutter_p60_batch_gate_override").unwrap();
        let summary = panel
            .override_export_all_setups_to_dir(
                &project,
                &CadDocument::empty(),
                1,
                &cache,
                None,
                &tmp,
                &mut logs,
            )
            .unwrap();
        assert!(!panel.show_safety_gate_modal);
        assert_eq!(summary.succeeded_setup_count(), 2);
        let _ = std::fs::remove_dir_all(&tmp);

        // 4. Both setups verified cleanly -> ProceedImmediately without opening modal
        let sim_ok_1 = simulate_setup_for_gate_test(&project, 1, &cache, false);
        assert_eq!(sim_ok_1.critical_error_count(), 0);
        sim_state.record_verified_setup_result(&project, 1, &cache, 1, sim_ok_1);
        let v4 = panel.gate_batch_export_request(&project, &cache, 1, &sim_state);
        assert_eq!(v4, ExportSafetyGateVerdict::ProceedImmediately);
        assert!(!panel.show_safety_gate_modal);
    }
}
