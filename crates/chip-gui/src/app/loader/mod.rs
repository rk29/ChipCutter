mod cad_apply;
mod sample_loaders;

use std::{
    path::{Path, PathBuf},
    time::Instant,
};

use chip_cad::{CadDocument, CadPicker, MeshUnitKind, TopologyGraph, load_model_bytes_cad_doc};
use chip_demos::SampleId;
use chip_project::{
    ProjectDocument, ProjectSession, builtin_sample_asset_filename, compute_sha256_hex,
    create_private_temp_extract_dir, export_chipz_bundle, external_or_suspicious_assets_referenced,
    is_builtin_asset_uri, is_flatpak_document_portal_path, resolve_builtin_sample_asset_bytes,
    resolve_model_path, unpack_chipz_bundle,
};

use crate::{
    app::{
        ChipCutterApp,
        tabs::{TabId, TabManager},
    },
    panels::{InspectorFocus, OperationTab, SetupTab, ViewportPickMode},
};

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum LoadPurpose {
    FreshImport {
        update_model_entry: bool,
    },
    AddPartModel {
        explicit_id: Option<String>,
    },
    SeedBlankSample(SampleId),
    SeedSample(SampleId),
    ReloadRebind {
        update_path: bool,
        model_id: Option<String>,
    },
    ReloadMeshUnits,
}

pub(crate) struct LoadedPayload {
    pub doc: CadDocument,
    pub picker: CadPicker,
    pub topo: TopologyGraph,
    pub raw_step_bytes: Vec<u8>,
    pub source_path: Option<PathBuf>,
    pub unit_override: Option<MeshUnitKind>,
    pub initial_transform: Option<chip_cad::ModelTransform>,
    pub sha256_hex: String,
    pub purpose: LoadPurpose,
    pub pre_seeded_project: Option<ProjectDocument>,
}

pub(crate) enum LoadJobResult {
    Loaded {
        generation: u64,
        payload: Box<LoadedPayload>,
        elapsed_ms: u128,
    },
    Failed {
        generation: u64,
        error: String,
    },
}

impl ChipCutterApp {
    pub(crate) fn cancel_in_flight_model_loads(&mut self) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.cancel_in_flight_model_loads();
        }
    }

    /// Cancels all background work and resets every piece of project-scoped runtime state on a
    /// specific tab before installing a replacement `ProjectDocument`.
    pub(crate) fn prepare_tab_for_project_replacement(
        &mut self,
        tab_id: TabId,
        project_dir: Option<&Path>,
        new_bundle_extract_dir: Option<PathBuf>,
    ) {
        if let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) {
            tab.cancel_in_flight_model_loads();
            tab.workers.dispatcher.reset();
            tab.toolpath_cache.clear();
            tab.sim_panel.reset_for_new_project();
            tab.gcode_panel.reset_for_project(project_dir);
            tab.overlay_prefs.auto_sim_after_gen = false;
            tab.clear_bundle_extract_dir();
            tab.session.bundle_extract_dir = new_bundle_extract_dir;
            tab.doc_session.clear_history();
            tab.session.clean_undo_len = Some(0);
            tab.session.external_step_modified = false;
            tab.session.last_reload_banner = None;
            tab.session.last_reload_report = None;
            tab.workers.last_load_error = None;
            tab.assets.clear_parts();
            tab.assets.fixture_models.clear();
            tab.assets.fixture_models_revision = tab.assets.alloc_revision();
            tab.selection.selected_fixture_idx = None;
            tab.selection.selected_setup_part = None;
            tab.selection.part_gizmo.active_drag = None;
            tab.workers.cached_frame_geo = None;
            tab.workers.boundary_preview_cache.clear();
            tab.selection.active_setup_idx = 0;
            tab.overlay_prefs.hidden_operation_ids.clear();
            tab.selection.inspector_focus = InspectorFocus::Setup { setup_idx: 0 };
            tab.selection.setup_tab = SetupTab::Wcs;
            tab.selection.op_tab = OperationTab::Passes;
            tab.selection.pick_mode = ViewportPickMode::InspectEntity;
            tab.selection.selected_sketch_entity_idx = None;
            tab.selection.sketch_author_start_xy = None;
            tab.selection.measure_state.reset_all();
            tab.workers.reach_cache_key = None;
            tab.workers.reach_in_flight_key = None;
            tab.workers.reach_result = None;
            tab.highlight.clear_project_scene_state();
        }
        if self.tab_manager.active_tab_id() == Some(tab_id) {
            self.modals.mesh_import.open = false;
            self.modals.vector_import.open = false;
            self.invalidate_viewport_for_tab_change();
        }
        if let Some(udir) = self
            .machine_library_session
            .user_dir()
            .map(Path::to_path_buf)
        {
            self.machine_library_session =
                chip_machines::MachineLibrarySession::load(Some(udir), project_dir);
            self.machines = self.machine_library_session.machines().to_vec();
        } else if self.self_test.is_none() && !cfg!(test) {
            self.machines = chip_machines::load_available_machines(project_dir);
        }
    }

    pub(crate) fn check_and_queue_machine_library_drift(&mut self, tab_id: TabId) {
        let active_machine = self
            .tab_manager
            .tab_by_id(tab_id)
            .and_then(|t| {
                let mid = t.project().effective_machine_id();
                self.machines
                    .iter()
                    .find(|m| m.id.eq_ignore_ascii_case(mid))
            })
            .cloned();
        let report = self.tab_manager.tab_by_id(tab_id).map(|t| {
            chip_project::detect_machine_library_drift(
                t.project(),
                &self.global_tools,
                active_machine.as_ref(),
            )
        });
        if let Some(report) = report
            && !report.is_empty()
        {
            self.modals.machine_library_drift_prompt =
                Some(crate::app::modals::MachineLibraryDriftPrompt { tab_id, report });
        }
    }

    pub(crate) fn prepare_for_project_replacement(
        &mut self,
        project_dir: Option<&Path>,
        new_bundle_extract_dir: Option<PathBuf>,
    ) {
        let tab_id = self.ensure_active_tab();
        self.prepare_tab_for_project_replacement(tab_id, project_dir, new_bundle_extract_dir);
    }

    pub(crate) fn open_step_dialog(&mut self, ctx: &egui::Context) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("STEP 3D Models", &["step", "stp", "STEP", "STP"])
            .pick_file()
        {
            self.ensure_active_tab();
            self.spawn_step_file_load(path, ctx.clone());
        }
    }

    pub(crate) fn open_add_model_dialog(&mut self, ctx: &egui::Context) {
        if self.tab_manager.is_welcome_view() {
            return;
        }
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(
                "3D Part Models (.step, .stp, .stl, .obj, .3mf)",
                &[
                    "step", "stp", "STEP", "STP", "stl", "STL", "obj", "OBJ", "3mf", "3MF",
                ],
            )
            .pick_file()
        {
            self.spawn_model_file_load_with_options(
                path,
                None,
                LoadPurpose::AddPartModel { explicit_id: None },
                ctx.clone(),
            );
        }
    }

    pub(crate) fn reload_part_model_by_id_dialog(
        &mut self,
        model_id: String,
        replace_file: bool,
        ctx: &egui::Context,
    ) {
        if replace_file {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("STEP 3D Models", &["step", "stp", "STEP", "STP"])
                .pick_file()
            {
                self.spawn_model_file_load_with_options(
                    path,
                    None,
                    LoadPurpose::ReloadRebind {
                        update_path: true,
                        model_id: Some(model_id),
                    },
                    ctx.clone(),
                );
            }
            return;
        }
        let (entry_path, unit_override, proj_dir) = {
            let Some(tab) = self.tab_manager.active_tab() else {
                return;
            };
            let Some(entry) = tab.project().model_by_id(&model_id) else {
                return;
            };
            (
                entry.path.clone(),
                entry.unit_override,
                tab.active_project_dir().map(Path::to_path_buf),
            )
        };
        if is_builtin_asset_uri(&entry_path) {
            self.spawn_builtin_model_load(
                entry_path,
                unit_override,
                LoadPurpose::ReloadRebind {
                    update_path: false,
                    model_id: Some(model_id),
                },
                ctx.clone(),
            );
        } else {
            let resolved = resolve_model_path(proj_dir.as_deref(), &entry_path);
            self.spawn_model_file_load_with_options(
                resolved,
                unit_override,
                LoadPurpose::ReloadRebind {
                    update_path: false,
                    model_id: Some(model_id),
                },
                ctx.clone(),
            );
        }
    }

    pub(crate) fn open_project_dialog(&mut self, ctx: &egui::Context) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(
                "ChipCutter Workspace (.chip.toml, .chipz, .machine.toml, .post.toml, .tools.toml, G-Code)",
                &[
                    "toml", "TOML", "chipz", "CHIPZ", "nc", "NC", "ngc", "NGC", "tap", "TAP",
                    "gcode", "GCODE", "cnc", "CNC",
                ],
            )
            .add_filter(
                "CNC G-Code",
                crate::app::backplot::GCODE_BACKPLOT_EXTENSIONS,
            )
            .pick_file()
        {
            self.open_any_path(&path, ctx.clone());
        }
    }

    pub(crate) fn save_project_dialog(&mut self) -> bool {
        let Some(existing) = self
            .tab_manager
            .active_tab()
            .map(|t| t.session.project_file_path.clone())
        else {
            return false;
        };
        if let Some(existing_path) = existing {
            self.save_project_to_disk(&existing_path);
        } else if let Some(path) = rfd::FileDialog::new()
            .set_file_name("job.chip.toml")
            .save_file()
        {
            self.save_project_to_disk(&path);
        }
        !self.is_project_dirty()
    }

    /// Loads a `.chip.toml` project file into a new workspace tab, or focuses its existing tab
    /// if a tab with the same canonical file path is already open.
    pub(crate) fn load_project_from_disk(&mut self, path: &Path, egui_ctx: egui::Context) {
        if let Some(existing_id) = self.tab_manager.find_by_canonical_path(path) {
            let _ = self.switch_to_tab(existing_id);
            self.push_log(format!(
                "Focused already-open tab for '{}'.",
                path.display()
            ));
            return;
        }
        match ProjectSession::open_from_path(path) {
            Ok(opened) => {
                let doc = opened.into_document();
                let canonical = TabManager::canonicalize_path(path);
                let title = doc.project_name.clone();
                let tab_id = self.open_new_blank_tab(&title);
                self.prepare_tab_for_project_replacement(tab_id, path.parent(), None);
                let primary_model_info = doc
                    .primary_part_model()
                    .map(|m| (m.path.clone(), m.unit_override));
                if let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) {
                    tab.doc_session.replace_document(doc);
                    tab.session.project_file_path = Some(path.to_path_buf());
                    tab.session.canonical_source_path = Some(canonical);
                    tab.session.clean_undo_len = Some(0);
                    tab.logs
                        .push(format!("Opened project '{}'.", path.display()));
                }
                self.record_recent_file(path);
                self.sync_active_machine_tools();
                self.check_and_queue_machine_library_drift(tab_id);
                self.refresh_dependent_expressions();
                self.reload_fixture_models_from_disk();
                if let Some((stored_path, unit_override)) = primary_model_info {
                    if is_builtin_asset_uri(&stored_path) {
                        self.spawn_builtin_model_load(
                            stored_path,
                            unit_override,
                            LoadPurpose::FreshImport {
                                update_model_entry: false,
                            },
                            egui_ctx,
                        );
                    } else {
                        let step_path = resolve_model_path(path.parent(), &stored_path);
                        self.spawn_model_file_load_with_options(
                            step_path,
                            unit_override,
                            LoadPurpose::FreshImport {
                                update_model_entry: false,
                            },
                            egui_ctx,
                        );
                    }
                } else {
                    self.reset_and_fit_isometric_workspace_camera();
                }
            }
            Err(err) => {
                self.push_log(format!("ERROR opening project '{}': {err}", path.display()));
            }
        }
    }

    /// Unpacks a `.chipz` portable bundle into a new workspace tab, or focuses its existing tab
    /// if the same canonical archive path is already open.
    pub(crate) fn load_chipz_from_disk(&mut self, archive_path: &Path, egui_ctx: egui::Context) {
        if let Some(existing_id) = self.tab_manager.find_by_canonical_path(archive_path) {
            let _ = self.switch_to_tab(existing_id);
            self.push_log(format!(
                "Focused already-open bundle tab for '{}'.",
                archive_path.display()
            ));
            return;
        }
        let extract_dir = match create_private_temp_extract_dir("chipcutter_gui_chipz") {
            Ok(dir) => dir,
            Err(err) => {
                self.push_log(format!(
                    "ERROR creating private temp directory for '{}': {err}",
                    archive_path.display()
                ));
                return;
            }
        };
        match unpack_chipz_bundle(archive_path, &extract_dir) {
            Ok(unpacked) => {
                let canonical = TabManager::canonicalize_path(archive_path);
                let title = unpacked.project.project_name.clone();
                let file_count = unpacked.extracted_files.len();
                let primary_model_info = unpacked
                    .project
                    .primary_part_model()
                    .map(|m| (m.path.clone(), m.unit_override));
                let tab_id = self.open_new_blank_tab(&title);
                self.prepare_tab_for_project_replacement(
                    tab_id,
                    Some(&extract_dir),
                    Some(extract_dir.clone()),
                );
                if let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) {
                    tab.doc_session.replace_document(unpacked.project);
                    tab.session.project_file_path = None;
                    tab.session.canonical_source_path = Some(canonical);
                    tab.session.clean_undo_len = Some(0);
                    tab.logs.push(format!(
                        "Unpacked portable bundle '{}' ({file_count} file(s)).",
                        archive_path.display(),
                    ));
                }
                self.record_recent_file(archive_path);
                self.sync_active_machine_tools();
                self.check_and_queue_machine_library_drift(tab_id);
                self.refresh_dependent_expressions();
                self.reload_fixture_models_from_disk();
                if let Some((stored_path, unit_override)) = primary_model_info {
                    if is_builtin_asset_uri(&stored_path) {
                        self.spawn_builtin_model_load(
                            stored_path,
                            unit_override,
                            LoadPurpose::FreshImport {
                                update_model_entry: false,
                            },
                            egui_ctx,
                        );
                    } else {
                        let step_path = resolve_model_path(Some(&extract_dir), &stored_path);
                        self.spawn_model_file_load_with_options(
                            step_path,
                            unit_override,
                            LoadPurpose::FreshImport {
                                update_model_entry: false,
                            },
                            egui_ctx,
                        );
                    }
                } else {
                    self.reset_and_fit_isometric_workspace_camera();
                }
            }
            Err(err) => {
                let _ = std::fs::remove_dir_all(&extract_dir);
                self.push_log(format!(
                    "ERROR unpacking portable bundle '{}': {err}",
                    archive_path.display()
                ));
            }
        }
    }

    pub(crate) fn save_project_to_disk(&mut self, path: &Path) {
        let save_res = match self.tab_manager.active_tab_mut() {
            Some(tab) => {
                let old_dir = tab.active_project_dir().map(Path::to_path_buf);
                tab.doc_session.save_to_path(path, old_dir.as_deref())
            }
            None => return,
        };
        match save_res {
            Ok(()) => {
                let canonical = TabManager::canonicalize_path(path);
                if let Some(tab) = self.tab_manager.active_tab_mut() {
                    tab.session.project_file_path = Some(path.to_path_buf());
                    tab.session.canonical_source_path = Some(canonical);
                    tab.session.clean_undo_len = Some(tab.undo_len());
                    tab.logs
                        .push(format!("Saved project to '{}'.", path.display()));
                }
                self.record_recent_file(path);
            }
            Err(err) => {
                self.push_log(format!("ERROR saving project '{}': {err}", path.display()));
            }
        }
    }

    pub(crate) fn export_chipz_dialog(&mut self) {
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        let default_stem = tab
            .session
            .project_file_path
            .as_deref()
            .and_then(Path::file_stem)
            .and_then(|s| s.to_str())
            .map(|s| s.trim_end_matches(".chip"))
            .unwrap_or("job");
        let Some(dest_path) = rfd::FileDialog::new()
            .add_filter("ChipCutter Portable Bundle (.chipz)", &["chipz"])
            .set_file_name(format!("{default_stem}.chipz"))
            .save_file()
        else {
            return;
        };

        let mut fallback: Vec<(&str, &[u8])> = Vec::new();
        for m_entry in tab
            .doc_session
            .doc()
            .models
            .iter()
            .filter(|m| m.role.is_part())
        {
            if let Some(loaded) = tab.assets.part_cads.get(&m_entry.id)
                && !loaded.raw_step_bytes.is_empty()
            {
                fallback.push((m_entry.id.as_str(), loaded.raw_step_bytes.as_slice()));
                fallback.push((m_entry.path.as_str(), loaded.raw_step_bytes.as_slice()));
            }
        }
        if fallback.is_empty()
            && let (Some(m), Some(first)) = (
                &tab.assets.model,
                tab.doc_session.doc().primary_part_model(),
            )
            && !m.raw_step_bytes.is_empty()
        {
            fallback.push((first.id.as_str(), m.raw_step_bytes.as_slice()));
            fallback.push((first.path.as_str(), m.raw_step_bytes.as_slice()));
        }
        let proj_dir = tab
            .session
            .project_file_path
            .as_deref()
            .and_then(Path::parent)
            .or(tab.session.bundle_extract_dir.as_deref());
        let external_assets =
            external_or_suspicious_assets_referenced(tab.doc_session.doc(), proj_dir);
        if !external_assets.is_empty() {
            let names: Vec<String> = external_assets
                .iter()
                .map(|p| p.display().to_string())
                .collect();
            tab.logs.push(format!(
                "WARN exporting .chipz: project references external/non-standard local file(s): {}",
                names.join(", ")
            ));
        }
        match export_chipz_bundle(
            tab.doc_session.doc(),
            proj_dir,
            &fallback,
            tab.gcode_panel.custom_profiles(),
            &dest_path,
        ) {
            Ok(sum) => {
                tab.logs.push(format!(
                    "Exported portable bundle '{}' ({} bytes, {} model(s), {} vector(s), {} custom post(s), {} custom machine(s)).",
                    dest_path.display(),
                    sum.archive_size_bytes,
                    sum.model_files.len(),
                    sum.vector_files.len(),
                    sum.custom_post_files.len(),
                    sum.custom_machine_files.len()
                ));
            }
            Err(err) => {
                tab.logs.push(format!(
                    "ERROR exporting portable bundle '{}': {err}",
                    dest_path.display()
                ));
            }
        }
    }

    pub(crate) fn reload_active_step_model(&mut self, egui_ctx: &egui::Context) {
        let disk_path = self.tab_manager.active_tab().and_then(|tab| {
            tab.assets
                .model
                .as_ref()
                .and_then(|m| m.source_path.clone())
                .or_else(|| {
                    let first = tab.project().primary_part_model()?;
                    let resolved = resolve_model_path(tab.active_project_dir(), &first.path);
                    resolved.is_file().then_some(resolved)
                })
        });

        if let Some(step_path) = disk_path {
            self.spawn_step_file_load_with_purpose(
                step_path,
                LoadPurpose::ReloadRebind {
                    update_path: false,
                    model_id: None,
                },
                egui_ctx.clone(),
            );
        } else {
            self.push_log(
                "Current STEP model is an in-memory sample; choose a STEP file on disk to associatively re-bind (or try '-> Rev v2').",
            );
            self.replace_step_dialog(egui_ctx);
        }
    }

    pub(crate) fn replace_step_dialog(&mut self, ctx: &egui::Context) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("STEP 3D Models", &["step", "stp", "STEP", "STP"])
            .pick_file()
        {
            self.spawn_step_file_load_with_purpose(
                path,
                LoadPurpose::ReloadRebind {
                    update_path: true,
                    model_id: None,
                },
                ctx.clone(),
            );
        }
    }

    pub(crate) fn spawn_step_file_load(&mut self, path: PathBuf, egui_ctx: egui::Context) {
        self.record_recent_file(&path);
        self.spawn_step_file_load_with_purpose(
            path,
            LoadPurpose::FreshImport {
                update_model_entry: true,
            },
            egui_ctx,
        );
    }

    pub(crate) fn spawn_step_file_load_with_purpose(
        &mut self,
        path: PathBuf,
        purpose: LoadPurpose,
        egui_ctx: egui::Context,
    ) {
        self.spawn_model_file_load_with_options(path, None, purpose, egui_ctx);
    }

    pub(crate) fn spawn_builtin_model_load(
        &mut self,
        builtin_uri: String,
        unit_override: Option<MeshUnitKind>,
        purpose: LoadPurpose,
        egui_ctx: egui::Context,
    ) {
        let tab = self.ensure_active_tab_mut();
        let generation = tab.begin_model_load_generation();
        tab.logs.push(format!(
            "Loading built-in 3D model '{builtin_uri}' on background worker..."
        ));
        let tx = tab.workers.job_tx.clone();
        rayon::spawn(move || {
            let t0 = Instant::now();
            let res = match resolve_builtin_sample_asset_bytes(&builtin_uri) {
                Ok(Some(bytes)) => {
                    let name = builtin_sample_asset_filename(&builtin_uri)
                        .unwrap_or("part.step")
                        .to_string();
                    parse_model_bytes_job(generation, name, bytes, None, unit_override, purpose, t0)
                }
                Ok(None) => LoadJobResult::Failed {
                    generation,
                    error: format!("unregistered built-in model URI '{builtin_uri}'"),
                },
                Err(e) => LoadJobResult::Failed {
                    generation,
                    error: e.to_string(),
                },
            };
            let _ = tx.send(res);
            egui_ctx.request_repaint();
        });
    }

    pub(crate) fn spawn_model_file_load_with_options(
        &mut self,
        path: PathBuf,
        unit_override: Option<MeshUnitKind>,
        purpose: LoadPurpose,
        egui_ctx: egui::Context,
    ) {
        let tab = self.ensure_active_tab_mut();
        let generation = tab.begin_model_load_generation();
        tab.logs.push(format!(
            "Loading 3D model '{}' on background worker...",
            path.display()
        ));
        let tx = tab.workers.job_tx.clone();
        rayon::spawn(move || {
            let t0 = Instant::now();
            let res = match std::fs::read(&path) {
                Ok(bytes) => {
                    let name = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("part.step")
                        .to_string();
                    parse_model_bytes_job(
                        generation,
                        name,
                        bytes,
                        Some(path),
                        unit_override,
                        purpose,
                        t0,
                    )
                }
                Err(e) => LoadJobResult::Failed {
                    generation,
                    error: format_model_read_error(&path, &e, is_running_in_flatpak_sandbox()),
                },
            };
            let _ = tx.send(res);
            egui_ctx.request_repaint();
        });
    }

    pub(crate) fn spawn_mesh_bytes_load(
        &mut self,
        source_name: String,
        raw_bytes: Vec<u8>,
        source_path: Option<PathBuf>,
        unit_override: Option<MeshUnitKind>,
        initial_transform: chip_cad::ModelTransform,
        egui_ctx: egui::Context,
    ) {
        if let Some(p) = &source_path {
            self.record_recent_file(p);
        }
        let tab = self.ensure_active_tab_mut();
        let generation = tab.begin_model_load_generation();
        tab.logs.push(format!(
            "Importing 3D mesh '{source_name}' on background worker..."
        ));
        let tx = tab.workers.job_tx.clone();
        rayon::spawn(move || {
            let t0 = Instant::now();
            let mut res = parse_model_bytes_job(
                generation,
                source_name,
                raw_bytes,
                source_path,
                unit_override,
                LoadPurpose::FreshImport {
                    update_model_entry: true,
                },
                t0,
            );
            if let LoadJobResult::Loaded { payload, .. } = &mut res {
                payload.initial_transform = Some(initial_transform);
            }
            let _ = tx.send(res);
            egui_ctx.request_repaint();
        });
    }

    pub(crate) fn spawn_mesh_unit_reload_from_bytes(
        &mut self,
        source_name: String,
        raw_bytes: Vec<u8>,
        source_path: Option<PathBuf>,
        unit_override: Option<MeshUnitKind>,
        egui_ctx: egui::Context,
    ) {
        let tab = self.ensure_active_tab_mut();
        let generation = tab.begin_model_load_generation();
        let unit_lbl = unit_override.map_or("Auto-Detect", |u| u.label());
        tab.logs.push(format!(
            "Reloading 3D mesh '{source_name}' with import units '{unit_lbl}' on background worker..."
        ));
        let tx = tab.workers.job_tx.clone();
        rayon::spawn(move || {
            let t0 = Instant::now();
            let res = parse_model_bytes_job(
                generation,
                source_name,
                raw_bytes,
                source_path,
                unit_override,
                LoadPurpose::ReloadMeshUnits,
                t0,
            );
            let _ = tx.send(res);
            egui_ctx.request_repaint();
        });
    }

    /// Polls background workers across **all** open project tabs (active and inactive alike) so
    /// switching tabs mid-load, mid-generation, or mid-simulation never drops results or steals
    /// active focus.
    pub(crate) fn poll_background_jobs(&mut self, egui_ctx: &egui::Context) {
        self.poll_backplot_worker(egui_ctx);
        let tab_ids: Vec<TabId> = self.tab_manager.iter_project_tabs().map(|t| t.id).collect();
        let mut any_progress = false;

        for tab_id in tab_ids {
            // 1. Drain completed model-load messages for this tab
            let mut loaded_payloads: Vec<(LoadedPayload, u128)> = Vec::new();
            if let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) {
                while let Ok(msg) = tab.workers.job_rx.try_recv() {
                    let msg_gen = match &msg {
                        LoadJobResult::Loaded { generation, .. }
                        | LoadJobResult::Failed { generation, .. } => *generation,
                    };
                    if !tab.workers.loading_in_flight || msg_gen != tab.workers.load_generation {
                        continue;
                    }
                    tab.workers.loading_in_flight = false;
                    any_progress = true;
                    match msg {
                        LoadJobResult::Loaded {
                            payload,
                            elapsed_ms,
                            ..
                        } => {
                            tab.workers.last_load_error = None;
                            loaded_payloads.push((*payload, elapsed_ms));
                        }
                        LoadJobResult::Failed { error, .. } => {
                            tab.workers.last_load_error = Some(error.clone());
                            tab.logs.push(format!("ERROR loading 3D model: {error}"));
                        }
                    }
                }
            }
            for (payload, elapsed_ms) in loaded_payloads {
                self.apply_loaded_cad_payload_to_tab(tab_id, payload, elapsed_ms);
            }

            // 2. Throttled (every 2s) external STEP modification check on disk
            let mut trigger_auto_sim = false;
            if let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) {
                if !tab.workers.loading_in_flight
                    && tab.session.last_disk_check.elapsed().as_secs_f32() >= 2.0
                {
                    tab.session.last_disk_check = Instant::now();
                    if let (Some(m), Some(first)) =
                        (&tab.assets.model, tab.project().primary_part_model())
                        && let Some(disk_path) = &m.source_path
                        && let Ok(meta) = std::fs::metadata(disk_path)
                        && meta.is_file()
                        && meta.len() <= 64 * 1024 * 1024
                        && let Ok(bytes) = std::fs::read(disk_path)
                    {
                        let disk_sha = compute_sha256_hex(&bytes);
                        tab.session.external_step_modified = disk_sha != first.sha256;
                    }
                }

                // 3. Poll background toolpath generation worker events (`JobDispatcher`)
                if let Some((_, cad_rev)) = tab.effective_cad_arc() {
                    tab.workers
                        .dispatcher
                        .cancel_stale_jobs(tab.doc_session.doc(), cad_rev);
                    let gen_logs = tab.doc_session.poll_dispatcher_events(
                        &mut tab.workers.dispatcher,
                        &mut tab.toolpath_cache,
                        cad_rev,
                    );
                    let had_gen_completion = !gen_logs.is_empty();
                    if had_gen_completion {
                        any_progress = true;
                    }
                    tab.logs.extend(gen_logs);

                    if tab.overlay_prefs.auto_sim_after_gen
                        && had_gen_completion
                        && !tab.workers.dispatcher.is_busy()
                    {
                        tab.overlay_prefs.auto_sim_after_gen = false;
                        trigger_auto_sim = true;
                    }
                }

                // 4. Poll simulation worker & reach-heatmap worker for this tab
                if tab.sim_panel.poll_worker(&mut tab.logs) {
                    any_progress = true;
                }

                while let Ok((key, res)) = tab.workers.reach_job_rx.try_recv() {
                    if tab.workers.reach_in_flight_key == Some(key) {
                        tab.workers.reach_in_flight_key = None;
                    }
                    tab.workers.reach_cache_key = Some(key);
                    tab.workers.reach_result = Some(res);
                    any_progress = true;
                }
            }

            if trigger_auto_sim {
                self.trigger_simulation_for_tab_id(tab_id, egui_ctx);
            }
        }

        if any_progress {
            egui_ctx.request_repaint();
        }
    }
}

fn is_running_in_flatpak_sandbox() -> bool {
    std::env::var_os("FLATPAK_ID").is_some() || Path::new("/.flatpak-info").exists()
}

fn format_model_read_error(path: &Path, err: &std::io::Error, in_flatpak_sandbox: bool) -> String {
    let base = format!("failed to read {}: {err}", path.display());
    if is_flatpak_document_portal_path(path)
        || (in_flatpak_sandbox
            && matches!(
                err.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
            ))
    {
        format!(
            "{base} (Hint: Flatpak single-file portal mounts cannot access sibling STEP/model files referenced by a .chip.toml project outside Documents. Keep multi-file projects under your Documents folder (`xdg-documents`), grant folder access with `flatpak override --user --filesystem=<dir> io.github.rk29.ChipCutter`, open a self-contained `.chipz` bundle, or use File -> Replace STEP Model to locate the model.)"
        )
    } else {
        base
    }
}

pub(super) fn parse_step_bytes_job(
    generation: u64,
    name: String,
    raw_step_bytes: Vec<u8>,
    source_path: Option<PathBuf>,
    purpose: LoadPurpose,
    t0: Instant,
) -> LoadJobResult {
    parse_model_bytes_job(
        generation,
        name,
        raw_step_bytes,
        source_path,
        None,
        purpose,
        t0,
    )
}

pub(super) fn parse_model_bytes_job(
    generation: u64,
    name: String,
    raw_step_bytes: Vec<u8>,
    source_path: Option<PathBuf>,
    unit_override: Option<MeshUnitKind>,
    purpose: LoadPurpose,
    t0: Instant,
) -> LoadJobResult {
    let load_t0 = Instant::now();
    let (sha256_hex, doc_res) = rayon::join(
        || compute_sha256_hex(&raw_step_bytes),
        || load_model_bytes_cad_doc(&name, &raw_step_bytes, unit_override),
    );
    let load_ms = load_t0.elapsed().as_millis();
    match doc_res {
        Ok(doc) => {
            let index_t0 = Instant::now();
            let (picker, topo) =
                rayon::join(|| CadPicker::build(&doc), || TopologyGraph::build(&doc));
            let index_ms = index_t0.elapsed().as_millis();
            let total_ms = t0.elapsed().as_millis();
            tracing::debug!(
                source_name = %name,
                load_ms,
                index_ms,
                total_ms,
                "background model load and post-load indexing complete"
            );
            LoadJobResult::Loaded {
                generation,
                payload: Box::new(LoadedPayload {
                    doc,
                    picker,
                    topo,
                    raw_step_bytes,
                    source_path,
                    unit_override,
                    initial_transform: None,
                    sha256_hex,
                    purpose,
                    pre_seeded_project: None,
                }),
                elapsed_ms: total_ms,
            }
        }
        Err(e) => LoadJobResult::Failed {
            generation,
            error: e.to_string(),
        },
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };

    use chip_cad::{FaceId, PickTarget};
    use chip_cam::{MotionRole, ToolpathBuilder};
    use chip_demos::{build_pure2d_router_panel_demo_project, build_relief_wave_mesh_project};
    use chip_fixtures::{sample_relief_wave_obj_text, sample_sculpted_dome_stl_bytes};
    use chip_math::DVec3;
    use chip_post::PostOutputFile;
    use chip_project::{
        ModelEntry, ProjectDocument, compute_sha256_hex, create_private_temp_extract_dir,
        export_chipz_bundle,
    };
    use chip_sim::{
        MachineKinematicsConfig, SetupSimulationInput, SimOperationInput, SimResolution,
        SimVerificationConfig, run_setup_simulation,
    };

    use super::*;

    fn wait_for_model_load(app: &mut ChipCutterApp, ctx: &egui::Context) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while app
            .active_tab()
            .is_some_and(|t| t.workers.loading_in_flight)
            && Instant::now() < deadline
        {
            app.poll_background_jobs(ctx);
            std::thread::sleep(Duration::from_millis(5));
        }
        app.poll_background_jobs(ctx);
        assert!(
            !app.active_tab()
                .is_some_and(|t| t.workers.loading_in_flight),
            "background model load did not finish before timeout"
        );
    }

    fn seed_active_stl_project_with_sim(app: &mut ChipCutterApp, ctx: &egui::Context) {
        let stl_bytes = sample_sculpted_dome_stl_bytes();
        app.spawn_mesh_bytes_load(
            "previous_part.stl".to_string(),
            stl_bytes,
            None,
            None,
            chip_cad::ModelTransform::IDENTITY,
            ctx.clone(),
        );
        wait_for_model_load(app, ctx);
        assert_eq!(
            app.active_tab()
                .unwrap()
                .assets
                .model
                .as_ref()
                .expect("STL should load")
                .doc
                .source_name,
            "previous_part.stl"
        );

        let tool = app.global_tools.tools[0].clone();
        let tab = app.active_tab_mut().unwrap();
        let _ = tab.execute_command(chip_project::ProjectCommand::SyncProjectTools {
            tools: vec![tool.clone()],
            overwrite_existing: false,
            prune_unused: false,
            undo_label: Some("STL Edit".to_string()),
        });
        tab.highlight.selected = Some(PickTarget::Face(FaceId(0)));
        tab.highlight.hovered = Some(PickTarget::Face(FaceId(0)));
        tab.gcode_panel.cached_files.push(PostOutputFile {
            filename: "previous_part.nc".to_string(),
            content: "G0 Z10\nM30\n".to_string(),
            line_count: 2,
            max_line_chars: 6,
            tool_numbers: vec![1],
            operation_names: vec!["STL Cut".to_string()],
            est_time_sec: 12.0,
            warnings: Vec::new(),
        });
        tab.overlay_prefs.auto_sim_after_gen = true;

        let doc = Arc::clone(&tab.assets.model.as_ref().unwrap().doc);
        let units = tab.project().display_units;
        let mut setup0 = tab.project().setups[0].clone();
        let resolved = setup0.resolve(&doc, units).unwrap();
        let mut b = ToolpathBuilder::new("stl_op");
        b.rapid_to(DVec3::new(0.0, 0.0, 45.0));
        b.linear_to(DVec3::new(0.0, 0.0, 30.0), 400.0, MotionRole::Plunge);
        b.linear_to(DVec3::new(10.0, 0.0, 30.0), 800.0, MotionRole::Cut);
        let tp = b.finish();
        let sim = run_setup_simulation(&SetupSimulationInput {
            doc: &doc,
            setup: &resolved,
            target_bodies: &[],
            fixtures: &[],
            operations: &[SimOperationInput {
                op_id: "stl_op",
                op_name: "STL Cut",
                tool: &tool,
                fallback_spindle_rpm: 12_000.0,
                intentional_edge_break_mm: 0.0,
                toolpath: &tp,
                source_provenance: None,
            }],
            resolution: SimResolution::Standard,
            kinematics: MachineKinematicsConfig::default(),
            verify_config: SimVerificationConfig::default(),
            initial_stock: None,
            initial_raw_volume_mm3: None,
            carried_over_from_setup: None,
            cancel: None,
            ..SetupSimulationInput::new(&doc, &resolved, &[])
        })
        .unwrap();
        tab.sim_panel.active_result = Some(Arc::new(sim));
        app.sync_viewport_scene_state();
        app.active_tab_mut().unwrap().sim_panel.flush_remesh_sync();
        app.sync_viewport_scene_state();
        assert!(app.highlight().sim_stock_source.is_some());
    }

    #[test]
    fn loading_pure2d_chip_toml_clears_previous_stl_model_sim_gcode_and_stale_loads() {
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless_for_test(&ctx);
        seed_active_stl_project_with_sim(&mut app, &ctx);

        // Queue a stale in-flight STL result from the previous generation to ensure it cannot resurrect.
        let stale_gen = app.active_tab().unwrap().workers.load_generation;
        let stale_stl = sample_sculpted_dome_stl_bytes();
        let stale_msg = parse_model_bytes_job(
            stale_gen,
            "stale_previous.stl".to_string(),
            stale_stl,
            None,
            None,
            LoadPurpose::FreshImport {
                update_model_entry: true,
            },
            Instant::now(),
        );

        let tmp = create_private_temp_extract_dir("chipcutter_test_toml_pure2d").unwrap();
        let toml_path = tmp.join("pure2d_panel.chip.toml");
        let pure2d = build_pure2d_router_panel_demo_project(None, &app.global_tools.tools);
        pure2d.save_to_path(&toml_path).unwrap();

        app.load_project_from_disk(&toml_path, ctx.clone());
        let _ = app.active_tab().unwrap().workers.job_tx.send(stale_msg);
        app.poll_background_jobs(&ctx);
        app.sync_viewport_scene_state();

        let tab = app.active_tab().unwrap();
        assert!(
            tab.assets.model.is_none(),
            "previous STL model must be cleared when loading a Pure-2D .chip.toml"
        );
        assert_eq!(tab.project().project_name, pure2d.project_name);
        assert!(tab.project().models.is_empty());
        assert!(tab.sim_panel.active_result.is_none());
        assert!(tab.highlight.sim_stock_source.is_none());
        assert!(tab.highlight.sim_tool_mesh.is_none());
        assert!(tab.highlight.selected.is_none());
        assert!(tab.highlight.hovered.is_none());
        assert!(tab.gcode_panel.cached_files.is_empty());
        assert!(!tab.doc_session.can_undo());
        assert!(!tab.overlay_prefs.auto_sim_after_gen);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn loading_chip_toml_with_missing_model_does_not_leave_previous_stl_active() {
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless_for_test(&ctx);
        seed_active_stl_project_with_sim(&mut app, &ctx);

        let tmp = create_private_temp_extract_dir("chipcutter_test_toml_missing_model").unwrap();
        let toml_path = tmp.join("missing_model.chip.toml");
        let mut proj = ProjectDocument::new("Project With Missing Model");
        proj.models.push(ModelEntry {
            id: "model_1".to_string(),
            path: "does_not_exist.step".to_string(),
            sha256: "0".repeat(64),
            role: Default::default(),
            unit_override: None,
            transform: chip_cad::ModelTransform::IDENTITY,
        });
        proj.save_to_path(&toml_path).unwrap();

        app.load_project_from_disk(&toml_path, ctx.clone());
        assert!(
            app.active_tab().unwrap().assets.model.is_none(),
            "previous STL model must be cleared immediately before spawning the new project's model load"
        );
        assert!(app.active_tab().unwrap().sim_panel.active_result.is_none());

        wait_for_model_load(&mut app, &ctx);
        app.sync_viewport_scene_state();

        let tab = app.active_tab().unwrap();
        assert!(
            tab.assets.model.is_none(),
            "previous STL must stay cleared even when the new project's referenced model fails to load"
        );
        assert!(tab.highlight.sim_stock_source.is_none());
        assert!(
            tab.logs
                .iter()
                .any(|l| l.contains("ERROR loading 3D model")),
            "expected model load error in logs, got: {:?}",
            tab.logs
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn loading_chipz_bundles_replaces_previous_stl_and_clears_sim_state() {
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless_for_test(&ctx);
        seed_active_stl_project_with_sim(&mut app, &ctx);

        let tmp = create_private_temp_extract_dir("chipcutter_test_chipz_switch").unwrap();

        // 1. Export a 3D .chipz containing an OBJ model (distinct from previous_part.stl)
        let obj_bytes = sample_relief_wave_obj_text().into_bytes();
        let obj_sha = compute_sha256_hex(&obj_bytes);
        let obj_proj = build_relief_wave_mesh_project(
            "relief_wave.obj".to_string(),
            &obj_sha,
            &app.global_tools.tools,
        );
        let obj_chipz = tmp.join("relief_wave.chipz");
        export_chipz_bundle(
            &obj_proj,
            None,
            &[("model_1", obj_bytes.as_slice())],
            &[],
            &obj_chipz,
        )
        .unwrap();

        app.load_chipz_from_disk(&obj_chipz, ctx.clone());
        assert!(
            app.active_tab().unwrap().assets.model.is_none(),
            "previous STL must be cleared immediately when opening a .chipz bundle"
        );
        assert!(app.active_tab().unwrap().sim_panel.active_result.is_none());
        assert!(
            app.active_tab()
                .unwrap()
                .gcode_panel
                .cached_files
                .is_empty()
        );

        wait_for_model_load(&mut app, &ctx);
        app.sync_viewport_scene_state();

        {
            let tab = app.active_tab().unwrap();
            assert_eq!(
                tab.assets
                    .model
                    .as_ref()
                    .expect("bundled OBJ should load")
                    .doc
                    .source_name,
                "relief_wave.obj"
            );
            assert!(
                tab.sim_panel.active_result.is_none(),
                "previous STL simulation must not remain active after loading a .chipz bundle"
            );
            assert!(tab.highlight.sim_stock_source.is_none());
            assert!(tab.highlight.sim_tool_mesh.is_none());
        }

        // 2. Now load a Pure-2D .chipz bundle and confirm the 3D model is completely cleared
        let pure2d = build_pure2d_router_panel_demo_project(None, &app.global_tools.tools);
        let pure2d_chipz = tmp.join("pure2d.chipz");
        export_chipz_bundle(&pure2d, None, &[], &[], &pure2d_chipz).unwrap();

        app.load_chipz_from_disk(&pure2d_chipz, ctx.clone());
        app.poll_background_jobs(&ctx);
        app.sync_viewport_scene_state();

        let tab = app.active_tab().unwrap();
        assert!(tab.assets.model.is_none());
        assert!(tab.project().models.is_empty());
        assert!(tab.sim_panel.active_result.is_none());
        assert!(tab.highlight.sim_stock_source.is_none());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn loading_blank_sample_replaces_previous_stl_project_cleanly() {
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless_for_test(&ctx);
        seed_active_stl_project_with_sim(&mut app, &ctx);

        app.spawn_sample_plate_load(ctx.clone());
        wait_for_model_load(&mut app, &ctx);
        app.sync_viewport_scene_state();

        let tab = app.active_tab().unwrap();
        assert_eq!(
            tab.assets
                .model
                .as_ref()
                .expect("sample plate should load")
                .doc
                .source_name,
            "sample_machined_plate.step"
        );
        assert_eq!(tab.project().models.len(), 1);
        assert_eq!(
            tab.project().models[0].path,
            "builtin://sample/machined-plate/sample_machined_plate.step"
        );
        assert!(tab.sim_panel.active_result.is_none());
        assert!(tab.highlight.sim_stock_source.is_none());
        assert!(tab.gcode_panel.cached_files.is_empty());
    }

    fn flatpak_manifest_finish_args(manifest: &str) -> Vec<&str> {
        let mut in_finish_args = false;
        let mut args = Vec::new();
        for line in manifest.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if !line.starts_with([' ', '\t']) {
                in_finish_args = trimmed == "finish-args:";
                continue;
            }
            if in_finish_args && let Some(item) = trimmed.strip_prefix("- ") {
                args.push(item.trim().trim_matches(['\'', '"']));
            }
        }
        args
    }

    #[test]
    fn flatpak_manifest_grants_xdg_documents_filesystem_for_project_step_models() {
        let manifest_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../packaging/flatpak/io.github.rk29.ChipCutter.yml");
        let manifest = std::fs::read_to_string(&manifest_path)
            .expect("Flatpak manifest must exist in packaging/flatpak/");
        let finish_args = flatpak_manifest_finish_args(&manifest);
        assert!(
            finish_args.contains(&"--filesystem=xdg-documents"),
            "Flatpak manifest must grant `--filesystem=xdg-documents` in `finish-args` so `.chip.toml` projects under Documents can open sibling/referenced STEP models"
        );
        assert!(
            !finish_args.contains(&"--filesystem=host"),
            "Flatpak manifest must not grant blanket `--filesystem=host` in `finish-args`"
        );
    }

    #[test]
    fn flatpak_manifest_grants_network_access_for_local_mcp_servers() {
        let manifest_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../packaging/flatpak/io.github.rk29.ChipCutter.yml");
        let manifest = std::fs::read_to_string(&manifest_path)
            .expect("Flatpak manifest must exist in packaging/flatpak/");
        let finish_args = flatpak_manifest_finish_args(&manifest);
        assert!(
            finish_args.contains(&"--share=network"),
            "Flatpak manifest must grant `--share=network` in `finish-args` so local/LAN MCP HTTP servers work inside the Flatpak sandbox"
        );

        let build_args_only = "\
finish-args:
  - --share=ipc
modules:
  - name: chipcutter
    build-options:
      build-args:
        - --share=network
";
        assert!(
            !flatpak_manifest_finish_args(build_args_only).contains(&"--share=network"),
            "finish-args parser must not match `--share=network` from module `build-args`"
        );
    }

    #[test]
    fn model_read_error_includes_flatpak_hint_only_for_portal_or_sandbox_failures() {
        let enoent = std::io::Error::new(std::io::ErrorKind::NotFound, "No such file or directory");

        let portal_msg = format_model_read_error(
            Path::new("/run/user/1000/doc/abc12345/part.step"),
            &enoent,
            false,
        );
        assert!(portal_msg.contains("Flatpak single-file portal mounts"));
        assert!(portal_msg.contains("Replace STEP Model"));

        let sandbox_msg =
            format_model_read_error(Path::new("/home/user/projects/part.step"), &enoent, true);
        assert!(sandbox_msg.contains("Flatpak single-file portal mounts"));

        let regular_msg =
            format_model_read_error(Path::new("/home/user/projects/part.step"), &enoent, false);
        assert!(!regular_msg.contains("Flatpak"));
        assert!(regular_msg.contains("failed to read /home/user/projects/part.step"));
    }
}
