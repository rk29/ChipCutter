//! Headless file, CAD, vector, `.chip.toml`, and `.chipz` I/O hooks on [`ChipCutterApp`].

use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use chip_cad::{
    CadDocument, CadError, CadKernel as _, CadPicker, MeshImportOptions, MeshUnitKind,
    ModelTransform, MonstertruckKernel, TopologyGraph, load_mesh_cad_document,
    load_model_entry_cad_doc_transformed,
};
use chip_demos::{SampleAssetKind, SampleId};
use chip_math::DEFAULT_TESS_CHORD_TOL_MM;
use chip_project::{
    BundleError, CadReloadReport, ChipzExportSummary, CommandError, CommandOutcome, ModelEntry,
    ProjectCommand, ProjectDocument, ProjectIoError, ProjectSession, QueryContext,
    compute_sha256_hex, export_chipz_bundle, external_or_suspicious_assets_referenced,
    is_builtin_asset_uri, load_model_entry_cad_doc_from_project,
    load_raw_model_entry_cad_doc_from_project, read_project_asset_bytes, resolve_model_path,
    unpack_chipz_bundle,
};
use chip_sketch::{DxfImportOptions, DxfImportReport, SvgImportOptions, SvgImportReport};

use crate::{
    app::{
        ChipCutterApp,
        loader::{LoadPurpose, LoadedPayload},
        tabs::TabManager,
    },
    panels::InspectorFocus,
};

const HEADLESS_MODEL_LOAD_TIMEOUT: Duration = Duration::from_secs(60);

impl ChipCutterApp {
    fn commit_imported_cad_doc(
        &mut self,
        doc: CadDocument,
        raw_bytes: Vec<u8>,
        source_path: &Path,
        unit_override: Option<MeshUnitKind>,
        started_at: Instant,
    ) -> CadDocument {
        let sha256_hex = compute_sha256_hex(&raw_bytes);
        let picker = CadPicker::build(&doc);
        let topo = TopologyGraph::build(&doc);

        self.record_recent_file(source_path);
        self.apply_loaded_cad_payload(
            LoadedPayload {
                doc: doc.clone(),
                picker,
                topo,
                raw_step_bytes: raw_bytes,
                source_path: Some(source_path.to_path_buf()),
                unit_override,
                initial_transform: None,
                sha256_hex,
                purpose: LoadPurpose::FreshImport {
                    update_model_entry: true,
                },
                pre_seeded_project: None,
            },
            started_at.elapsed().as_millis(),
        );
        doc
    }

    fn settle_primary_model_after_open(&mut self, base_dir: Option<&Path>) {
        let first_model_info = self
            .tab_manager
            .active_tab()
            .and_then(|t| t.project().primary_part_model())
            .map(|m| (m.path.clone(), m.unit_override));
        if let Some((stored_path, unit_override)) = first_model_info {
            if is_builtin_asset_uri(&stored_path) {
                let ctx = egui::Context::default();
                self.spawn_builtin_model_load(
                    stored_path,
                    unit_override,
                    LoadPurpose::FreshImport {
                        update_model_entry: false,
                    },
                    ctx.clone(),
                );
                let _ = self.wait_for_model_load_settled(&ctx, HEADLESS_MODEL_LOAD_TIMEOUT);
            } else {
                let model_path = resolve_model_path(base_dir, &stored_path);
                if model_path.is_file() {
                    let ctx = egui::Context::default();
                    self.spawn_model_file_load_with_options(
                        model_path,
                        unit_override,
                        LoadPurpose::FreshImport {
                            update_model_entry: false,
                        },
                        ctx.clone(),
                    );
                    let _ = self.wait_for_model_load_settled(&ctx, HEADLESS_MODEL_LOAD_TIMEOUT);
                } else {
                    self.reset_and_fit_isometric_workspace_camera();
                }
            }
        } else {
            self.reset_and_fit_isometric_workspace_camera();
        }
    }

    /// Loads any built-in catalog sample (`SampleId`) synchronously without background toolpath
    /// auto-simulation races, restoring primary & companion fixture geometry and resetting the
    /// isometric workspace camera.
    pub fn load_catalog_sample_headless(
        &mut self,
        ctx: &egui::Context,
        sample_id: SampleId,
    ) -> Result<(), String> {
        let spec = sample_id.spec();
        if matches!(
            spec.asset_kind,
            SampleAssetKind::None | SampleAssetKind::Dxf | SampleAssetKind::Svg
        ) {
            self.load_catalog_pure2d_demo(sample_id, ctx);
        } else {
            self.spawn_catalog_sample_load(sample_id, true, ctx.clone());
            if !self.wait_for_model_load_settled(ctx, HEADLESS_MODEL_LOAD_TIMEOUT) {
                self.cancel_in_flight_model_loads();
                return Err(format!(
                    "built-in sample '{}' timed out while loading",
                    spec.canonical_slug
                ));
            }
            if let Some(err) = self
                .tab_manager
                .active_tab_mut()
                .and_then(|t| t.workers.last_load_error.take())
            {
                return Err(err);
            }
        }
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.workers.dispatcher.reset();
            tab.overlay_prefs.auto_sim_after_gen = false;
        }
        Ok(())
    }

    /// Returns the number of currently loaded 3D fixture models in memory.
    #[must_use]
    pub fn loaded_fixture_model_count(&self) -> usize {
        self.tab_manager
            .active_tab()
            .map_or(0, |t| t.assets.fixture_models.len())
    }

    /// Synchronously imports a STEP file from `path` into the active project without opening an
    /// OS file picker, updating the primary model entry, picker, topology graph, and viewport state.
    pub fn import_step_headless(&mut self, path: &Path) -> Result<CadDocument, CadError> {
        let t0 = Instant::now();
        let raw_bytes = std::fs::read(path)?;
        let source_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("part.step")
            .to_string();
        let doc = MonstertruckKernel.load_step_bytes(
            &source_name,
            &raw_bytes,
            DEFAULT_TESS_CHORD_TOL_MM,
        )?;
        Ok(self.commit_imported_cad_doc(doc, raw_bytes, path, None, t0))
    }

    /// Replaces the primary STEP model via [`Self::replace_step_model_with_rebind`], waits for
    /// background model loading and associative B-Rep rebinding to settle, and returns the
    /// resulting [`CadReloadReport`].
    pub fn replace_step_with_rebind_headless(
        &mut self,
        path: &Path,
    ) -> Result<CadReloadReport, String> {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.session.last_reload_report = None;
            tab.workers.last_load_error = None;
        }
        let ctx = egui::Context::default();
        self.replace_step_model_with_rebind(path.to_path_buf(), ctx.clone());
        if !self.wait_for_model_load_settled(&ctx, HEADLESS_MODEL_LOAD_TIMEOUT) {
            self.cancel_in_flight_model_loads();
            return Err(format!(
                "STEP reload '{}' timed out after {} ms",
                path.display(),
                HEADLESS_MODEL_LOAD_TIMEOUT.as_millis()
            ));
        }
        if let Some(err) = self
            .tab_manager
            .active_tab_mut()
            .and_then(|t| t.workers.last_load_error.take())
        {
            return Err(err);
        }
        self.tab_manager
            .active_tab()
            .and_then(|t| t.session.last_reload_report.clone())
            .ok_or_else(|| {
                format!(
                    "STEP reload '{}' completed without producing a CadReloadReport",
                    path.display()
                )
            })
    }

    /// Synchronously imports a 3D triangle mesh (`.stl`, `.obj`, `.3mf`) from `path` with an
    /// optional [`MeshUnitKind`] override, bypassing OS dialogs and installing it as the primary
    /// CAD document.
    pub fn import_mesh_headless(
        &mut self,
        path: &Path,
        unit_override: Option<MeshUnitKind>,
    ) -> Result<CadDocument, CadError> {
        let t0 = Instant::now();
        let raw_bytes = std::fs::read(path)?;
        let source_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("mesh.stl")
            .to_string();
        let doc = load_mesh_cad_document(
            &source_name,
            &raw_bytes,
            &MeshImportOptions {
                unit_override,
                ..MeshImportOptions::default()
            },
        )?;
        Ok(self.commit_imported_cad_doc(doc, raw_bytes, path, unit_override, t0))
    }

    /// Applies a non-destructive [`ModelTransform`] to `self.project.models[model_idx]`, records
    /// atomic Undo, synchronizes the loaded primary or fixture [`CadDocument`], marks affected
    /// operations dirty, and returns the transformed [`CadDocument`].
    pub fn apply_model_transform_headless(
        &mut self,
        model_idx: usize,
        xf: ModelTransform,
    ) -> Result<CadDocument, CadError> {
        xf.validate()?;
        let (is_primary, is_part, target_model_id) = {
            let tab = self
                .tab_manager
                .active_tab_mut()
                .ok_or(CadError::NoGeometry)?;
            if model_idx >= tab.project().models.len() {
                return Err(CadError::NoGeometry);
            }
            let is_primary = tab.project().primary_part_model_index() == Some(model_idx);
            let is_part = tab.project().models[model_idx].role.is_part();
            let target_model_id = tab.project().models[model_idx].id.clone();
            tab.execute_command(ProjectCommand::TransformModel {
                model_idx,
                transform: xf,
                undo_label: Some("Transform 3D Model".to_string()),
            })
            .map_err(|e| match e {
                CommandError::ModelOutOfRange { .. } => CadError::NoGeometry,
                other => CadError::StepParse(other.to_string()),
            })?;
            (is_primary, is_part, target_model_id)
        };

        if is_part {
            let _ = self.sync_loaded_model_transform();
            let proj_dir = self.active_project_dir().map(Path::to_path_buf);
            let tab = self
                .tab_manager
                .active_tab_mut()
                .ok_or(CadError::NoGeometry)?;
            if let Some(loaded) = tab.assets.part_cads.get(&target_model_id) {
                return Ok(loaded.doc.as_ref().clone());
            }
            if is_primary && let Some(loaded) = &tab.assets.model {
                return Ok(loaded.doc.as_ref().clone());
            }
            let entry = tab.project().models[model_idx].clone();
            let raw_doc = Arc::new(
                load_raw_model_entry_cad_doc_from_project(proj_dir.as_deref(), &entry)
                    .map_err(CadError::StepParse)?,
            );
            let doc = if xf.is_identity() {
                raw_doc.as_ref().clone()
            } else {
                raw_doc.transformed(&xf)
            };
            let (picker, topo) =
                rayon::join(|| CadPicker::build(&doc), || TopologyGraph::build(&doc));
            let raw_step_bytes =
                read_project_asset_bytes(proj_dir.as_deref(), &entry.path).unwrap_or_default();
            let source_path = (!is_builtin_asset_uri(&entry.path))
                .then(|| resolve_model_path(proj_dir.as_deref(), &entry.path));
            let rev = tab.assets.alloc_revision();
            tab.assets.insert_part(
                target_model_id,
                crate::app::LoadedModelState {
                    raw_doc,
                    applied_transform: xf,
                    applied_unit_override: entry.unit_override,
                    doc: Arc::new(doc.clone()),
                    picker: Arc::new(picker),
                    topo: Arc::new(topo),
                    raw_step_bytes,
                    source_path,
                    revision: rev,
                },
            );
            tab.assets.sync_active_setup_composed_model(
                tab.doc_session.doc(),
                tab.selection.active_setup_idx,
            );
            tab.workers.cached_frame_geo = None;
            tab.refresh_dependent_expressions();
            return Ok(doc);
        }

        let proj_dir = self.active_project_dir().map(Path::to_path_buf);
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or(CadError::NoGeometry)?;
        let entry = tab.project().models[model_idx].clone();
        let doc = load_model_entry_cad_doc_from_project(proj_dir.as_deref(), &entry)
            .map_err(CadError::StepParse)?;
        tab.assets
            .fixture_models
            .insert(entry.id, Arc::new(doc.clone()));
        tab.assets.bump_fixture_models_revision();
        tab.workers.cached_frame_geo = None;
        Ok(doc)
    }

    /// Registers a fixture-role [`ModelEntry`] on the active tab's `project.models` with atomic
    /// Undo and eagerly loads its transformed CAD mesh if resolvable on disk.
    pub fn add_fixture_model_headless(&mut self, model: ModelEntry) -> Result<(), String> {
        if model.id.trim().is_empty() {
            return Err("fixture model id cannot be empty".to_string());
        }
        let resolved_path = resolve_model_path(self.active_project_dir(), &model.path);
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        let model_id = model.id.clone();
        let unit_override = model.unit_override;
        let xf = model.transform;
        tab.execute_command(ProjectCommand::AddModel {
            entry: model,
            explicit_id: Some(model_id.clone()),
            insert_at: None,
            upsert: true,
            record_undo: true,
            undo_label: Some("Add Fixture Model Entry".to_string()),
        })
        .map_err(|e| e.to_string())?;

        if resolved_path.is_file()
            && let Ok(doc) =
                load_model_entry_cad_doc_transformed(&resolved_path, unit_override, &xf)
        {
            tab.assets.fixture_models.insert(model_id, Arc::new(doc));
            tab.assets.bump_fixture_models_revision();
        }
        tab.workers.cached_frame_geo = None;
        Ok(())
    }

    /// Preloads decoded `ModelRole::Fixture` CAD documents directly into the active headless tab's
    /// fixture asset cache (used when a headless scene carries in-memory custom fixture models).
    pub fn install_headless_fixture_models(
        &mut self,
        fixture_cads: std::collections::BTreeMap<String, CadDocument>,
    ) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            for (model_id, doc) in fixture_cads {
                tab.assets.fixture_models.insert(model_id, Arc::new(doc));
            }
            tab.assets.bump_fixture_models_revision();
            tab.workers.cached_frame_geo = None;
        }
    }

    /// Imports DXF bytes through [`crate::panels::vector_import_modal::VectorImportModalState`],
    /// appending the imported [`chip_sketch::SketchLayer`] to the active project with atomic Undo.
    pub fn import_dxf_headless(
        &mut self,
        bytes: &[u8],
        opts: DxfImportOptions,
    ) -> Result<DxfImportReport, String> {
        let _ = self.ensure_active_tab();
        let Some(tab_idx) = self.tab_manager.active_tab_idx else {
            return Err("no active project tab".to_string());
        };
        let tab = &mut self.tab_manager.tabs[tab_idx];
        let rep = self.modals.vector_import.import_dxf_headless(
            bytes,
            opts,
            &mut tab.doc_session,
            &mut tab.logs,
        )?;
        tab.workers.cached_frame_geo = None;
        Ok(rep)
    }

    /// Imports SVG bytes through [`crate::panels::vector_import_modal::VectorImportModalState`],
    /// appending the imported [`chip_sketch::SketchLayer`] to the active project with atomic Undo.
    pub fn import_svg_headless(
        &mut self,
        bytes: &[u8],
        opts: SvgImportOptions,
    ) -> Result<SvgImportReport, String> {
        let _ = self.ensure_active_tab();
        let Some(tab_idx) = self.tab_manager.active_tab_idx else {
            return Err("no active project tab".to_string());
        };
        let tab = &mut self.tab_manager.tabs[tab_idx];
        let rep = self.modals.vector_import.import_svg_headless(
            bytes,
            opts,
            &mut tab.doc_session,
            &mut tab.logs,
        )?;
        tab.workers.cached_frame_geo = None;
        Ok(rep)
    }

    /// Opens a `.chip.toml` project file from `path`, preserving typed [`ProjectIoError`] failures,
    /// resetting runtime caches, and synchronously settling any referenced primary CAD model.
    pub fn open_project_headless(
        &mut self,
        path: &Path,
    ) -> Result<ProjectDocument, ProjectIoError> {
        let doc = ProjectSession::open_from_path(path)?.into_document();
        let _ = self.ensure_active_tab();
        self.prepare_for_project_replacement(path.parent(), None);
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.doc_session.replace_document(doc);
            tab.session.project_file_path = Some(path.to_path_buf());
            tab.session.canonical_source_path = Some(TabManager::canonicalize_path(path));
        }
        self.record_recent_file(path);
        self.sync_active_machine_tools();
        self.refresh_dependent_expressions();
        self.reload_fixture_models_from_disk();
        self.push_log(format!("Opened project '{}'.", path.display()));
        self.settle_primary_model_after_open(path.parent());
        Ok(self
            .tab_manager
            .active_tab()
            .map_or_else(|| ProjectDocument::new("Untitled"), |t| t.project().clone()))
    }

    /// Saves the active project to `path` with portable relative asset paths (preserving
    /// `builtin://` URIs verbatim), updates the clean Undo watermark, and returns typed
    /// [`ProjectIoError`] on failure.
    pub fn save_project_headless(&mut self, path: &Path) -> Result<(), ProjectIoError> {
        let tab = self.ensure_active_tab_mut();
        let old_dir = tab.active_project_dir().map(Path::to_path_buf);
        tab.doc_session.save_to_path(path, old_dir.as_deref())?;
        tab.session.project_file_path = Some(path.to_path_buf());
        tab.session.canonical_source_path = Some(TabManager::canonicalize_path(path));
        tab.session.clean_undo_len = Some(tab.undo_len());
        tab.logs
            .push(format!("Saved project to '{}'.", path.display()));
        self.record_recent_file(path);
        Ok(())
    }

    /// Exports the active project as a portable `.chipz` bundle to `out_path` without OS dialogs.
    ///
    /// When `allow_external_assets` is `false`, any asset path outside the project directory is
    /// rejected with [`BundleError::ExternalAssetBlocked`].
    #[cfg(test)]
    pub fn export_chipz_headless(
        &mut self,
        out_path: &Path,
        allow_external_assets: bool,
    ) -> Result<(), BundleError> {
        self.export_chipz_summary_headless(out_path, allow_external_assets)
            .map(|_| ())
    }

    /// Exports the active project as a portable `.chipz` bundle to `out_path` without OS dialogs,
    /// returning the full [`ChipzExportSummary`] for programmatic inspection.
    pub fn export_chipz_summary_headless(
        &mut self,
        out_path: &Path,
        allow_external_assets: bool,
    ) -> Result<ChipzExportSummary, BundleError> {
        let proj_dir = self.active_project_dir().map(Path::to_path_buf);
        let tab = self.ensure_active_tab_mut();
        let external_assets =
            external_or_suspicious_assets_referenced(tab.project(), proj_dir.as_deref());
        if !allow_external_assets && let Some(first_ext) = external_assets.first() {
            return Err(BundleError::ExternalAssetBlocked {
                path: first_ext.display().to_string(),
            });
        }

        let mut fallback: Vec<(&str, &[u8])> = Vec::new();
        for m_entry in tab.project().models.iter().filter(|m| m.role.is_part()) {
            if let Some(loaded) = tab.assets.part_cads.get(&m_entry.id)
                && !loaded.raw_step_bytes.is_empty()
            {
                fallback.push((m_entry.id.as_str(), loaded.raw_step_bytes.as_slice()));
                fallback.push((m_entry.path.as_str(), loaded.raw_step_bytes.as_slice()));
            }
        }
        if fallback.is_empty()
            && let (Some(m), Some(first)) = (&tab.assets.model, tab.project().primary_part_model())
            && !m.raw_step_bytes.is_empty()
        {
            fallback.push((first.id.as_str(), m.raw_step_bytes.as_slice()));
            fallback.push((first.path.as_str(), m.raw_step_bytes.as_slice()));
        }

        let sum = export_chipz_bundle(
            tab.project(),
            proj_dir.as_deref(),
            &fallback,
            tab.gcode_panel.custom_profiles(),
            out_path,
        )?;
        tab.logs.push(format!(
            "Exported portable bundle '{}' ({} bytes, {} model(s), {} vector(s), {} custom post(s), {} custom machine(s)).",
            out_path.display(),
            sum.archive_size_bytes,
            sum.model_files.len(),
            sum.vector_files.len(),
            sum.custom_post_files.len(),
            sum.custom_machine_files.len(),
        ));
        Ok(sum)
    }

    /// Unpacks a `.chipz` bundle from `archive_path` into caller-owned `extract_dir` (validating
    /// safe entry paths and SHA-256 digests), installs the unpacked project into the headless app,
    /// and settles its primary CAD model if present.
    pub fn open_chipz_headless(
        &mut self,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> Result<ProjectDocument, BundleError> {
        let unpacked = unpack_chipz_bundle(archive_path, extract_dir)?;
        let _ = self.ensure_active_tab();
        // Caller owns `extract_dir`'s lifecycle; point `project_file_path` at the extracted
        // `project.chip.toml` so `active_project_dir()` resolves to `extract_dir` without `Drop`
        // deleting the caller's directory.
        self.prepare_for_project_replacement(Some(extract_dir), None);
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.doc_session.replace_document(unpacked.project);
            tab.session.project_file_path = Some(unpacked.project_toml_path);
            tab.session.canonical_source_path = Some(TabManager::canonicalize_path(archive_path));
        }
        self.record_recent_file(archive_path);
        self.sync_active_machine_tools();
        self.refresh_dependent_expressions();
        self.reload_fixture_models_from_disk();
        self.push_log(format!(
            "Unpacked portable bundle '{}' ({} file(s)).",
            archive_path.display(),
            unpacked.extracted_files.len()
        ));
        self.settle_primary_model_after_open(Some(extract_dir));
        Ok(self
            .tab_manager
            .active_tab()
            .map_or_else(|| ProjectDocument::new("Untitled"), |t| t.project().clone()))
    }

    /// Installs a project without a loaded primary CAD model (e.g., pure-2D or validation-only
    /// scenarios), optionally binding `project_dir` as the active project directory.
    pub fn install_headless_project_only(
        &mut self,
        project: ProjectDocument,
        project_dir: Option<&Path>,
        active_setup_idx: usize,
    ) {
        {
            let tab = self.ensure_active_tab_mut();
            tab.workers.dispatcher.reset();
            tab.sim_panel.cancel_in_flight();
            tab.sim_panel.active_result = None;
            tab.sim_panel.multi_setup_summary = None;
            tab.assets.clear_parts();
            tab.doc_session.replace_document(project);
            tab.session.project_file_path = project_dir.map(|d| d.join("project.chip.toml"));
            tab.selection.active_setup_idx =
                active_setup_idx.min(tab.project().setups.len().saturating_sub(1));
            tab.selection.inspector_focus = InspectorFocus::Setup {
                setup_idx: tab.selection.active_setup_idx,
            };
        }
        self.invalidate_headless_preview_caches();
        self.reload_fixture_models_from_disk();
        self.reset_and_fit_isometric_workspace_camera();
    }

    /// Binds a virtual project directory on the headless session so asset resolution and `.chipz`
    /// export resolve relative paths against `dir`.
    pub fn set_project_dir_headless(&mut self, dir: Option<&Path>) {
        let tab = self.ensure_active_tab_mut();
        tab.session.project_file_path = dir.map(|d| d.join("project.chip.toml"));
        if dir.is_some() {
            self.reload_fixture_models_from_disk();
        }
    }

    /// Synchronously appends an additional 3D STEP/mesh part model to the active project via the
    /// exact same desktop `"Add Model to Project..."` (`LoadPurpose::AddPartModel`) pipeline,
    /// returning `(assigned_model_id, loaded_cad_doc)`.
    pub fn add_part_model_headless(
        &mut self,
        path: &Path,
        explicit_id: Option<&str>,
    ) -> Result<(String, CadDocument), CadError> {
        let t0 = Instant::now();
        let raw_bytes = std::fs::read(path)?;
        let source_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("part.step")
            .to_string();
        let doc = chip_cad::load_model_bytes_cad_doc(&source_name, &raw_bytes, None)?;
        let sha256_hex = compute_sha256_hex(&raw_bytes);
        let picker = CadPicker::build(&doc);
        let topo = TopologyGraph::build(&doc);
        let sanitized_explicit_id = explicit_id.and_then(|wanted| {
            let trimmed = wanted.trim();
            if trimmed.is_empty()
                || self
                    .tab_manager
                    .active_tab()
                    .is_some_and(|t| t.project().model_by_id(trimmed).is_some())
            {
                None
            } else {
                Some(trimmed.to_string())
            }
        });
        self.apply_loaded_cad_payload(
            LoadedPayload {
                doc: doc.clone(),
                picker,
                topo,
                raw_step_bytes: raw_bytes,
                source_path: Some(path.to_path_buf()),
                unit_override: None,
                initial_transform: None,
                sha256_hex,
                purpose: LoadPurpose::AddPartModel {
                    explicit_id: sanitized_explicit_id,
                },
                pre_seeded_project: None,
            },
            t0.elapsed().as_millis(),
        );
        let tab = self.ensure_active_tab_mut();
        let assigned_id = tab
            .project()
            .models
            .last()
            .map_or_else(|| "model_1".to_string(), |m| m.id.clone());
        Ok((assigned_id, doc))
    }

    /// Synchronously reloads a specific part model (`model_id`) from `path` via the exact desktop
    /// associative reload pipeline (`LoadPurpose::ReloadRebind`), preserving untouched sibling models.
    pub fn reload_part_model_headless(
        &mut self,
        model_id: &str,
        path: &Path,
    ) -> Result<CadReloadReport, CadError> {
        let t0 = Instant::now();
        let raw_bytes = std::fs::read(path)?;
        let source_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("part.step")
            .to_string();
        let unit_override = self
            .tab_manager
            .active_tab()
            .and_then(|t| t.project().model_by_id(model_id))
            .and_then(|m| m.unit_override);
        let doc = chip_cad::load_model_bytes_cad_doc(&source_name, &raw_bytes, unit_override)?;
        let sha256_hex = compute_sha256_hex(&raw_bytes);
        let picker = CadPicker::build(&doc);
        let topo = TopologyGraph::build(&doc);
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.session.last_reload_report = None;
        }
        self.apply_loaded_cad_payload(
            LoadedPayload {
                doc,
                picker,
                topo,
                raw_step_bytes: raw_bytes,
                source_path: Some(path.to_path_buf()),
                unit_override,
                initial_transform: None,
                sha256_hex,
                purpose: LoadPurpose::ReloadRebind {
                    update_path: true,
                    model_id: Some(model_id.to_string()),
                },
                pre_seeded_project: None,
            },
            t0.elapsed().as_millis(),
        );
        self.tab_manager
            .active_tab()
            .and_then(|t| t.session.last_reload_report.clone())
            .ok_or_else(|| {
                CadError::StepParse(format!(
                    "STEP reload for '{}' ('{}') produced no CadReloadReport",
                    model_id,
                    path.display()
                ))
            })
    }

    /// Updates a single part model or STEP solid body's inclusion and/or rigid SE(3) placement on
    /// the active tab's `project.setups[setup_idx]` with atomic Undo, seeding sibling placements cleanly,
    /// invalidating composed Setup caches, and marking affected operations dirty.
    pub fn set_setup_part_pose_headless(
        &mut self,
        setup_idx: usize,
        model_id: &str,
        body_index: Option<u32>,
        included: Option<bool>,
        transform: Option<chip_cam::SetupModelTransform>,
    ) -> Result<chip_cam::SetupPartPlacement, String> {
        let part_cads = self.part_cad_docs_headless();
        let updated = {
            let tab = self
                .tab_manager
                .active_tab_mut()
                .ok_or_else(|| "no active project tab".to_string())?;
            let qctx = QueryContext::empty().with_cad_docs(&part_cads);
            let updated = match tab
                .doc_session
                .execute_with_context(
                    ProjectCommand::SetSetupPartPlacement {
                        setup_idx,
                        model_id: model_id.to_string(),
                        body_index,
                        instance_id: None,
                        transform,
                        patch: None,
                        mirror_x: None,
                        mirror_y: None,
                        included,
                        z_ground: None,
                        undo_label: Some("Update Setup Part Placement".to_string()),
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?
            {
                CommandOutcome::SetupPartPlacementUpdated { placement, .. } => placement,
                _ => {
                    return Err("unexpected CommandOutcome from SetSetupPartPlacement".to_string());
                }
            };
            tab.assets.invalidate_composed_cache();
            tab.assets.sync_active_setup_composed_model(
                tab.doc_session.doc(),
                tab.selection.active_setup_idx,
            );
            updated
        };
        self.invalidate_headless_preview_caches();
        Ok(updated)
    }

    /// Returns a loaded individual part model's [`CadDocument`] by `model_id`.
    #[must_use]
    pub fn part_model_doc_headless(&self, model_id: &str) -> Option<&CadDocument> {
        self.tab_manager
            .active_tab()?
            .assets
            .part_cads
            .get(model_id)
            .map(|m| m.doc.as_ref())
    }

    /// Returns a map of all loaded part [`CadDocument`]s keyed by `model_id`.
    #[must_use]
    pub fn part_cad_docs_headless(&self) -> std::collections::BTreeMap<String, CadDocument> {
        let Some(tab) = self.tab_manager.active_tab() else {
            return std::collections::BTreeMap::new();
        };
        tab.assets
            .part_cad_docs(tab.project())
            .into_iter()
            .map(|(k, v)| (k, v.clone()))
            .collect()
    }

    /// Arranges included parts in the active tab's `project.setups[setup_idx]` with atomic Undo,
    /// cache invalidation, and viewport sync (recording zero Undo on validation failure).
    pub fn arrange_setup_parts_headless(
        &mut self,
        setup_idx: usize,
        options: &chip_project::ArrangePartsOptions,
    ) -> Result<chip_project::ArrangePartsReport, String> {
        let part_cads = self.part_cad_docs_headless();
        let report = {
            let tab = self
                .tab_manager
                .active_tab_mut()
                .ok_or_else(|| "no active project tab".to_string())?;
            let qctx = QueryContext::empty().with_cad_docs(&part_cads);
            let report = match tab
                .doc_session
                .execute_with_context(
                    ProjectCommand::ArrangeSetupParts {
                        setup_idx,
                        options: options.clone(),
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?
            {
                CommandOutcome::SetupPartsArranged { report, .. } => report,
                _ => return Err("unexpected CommandOutcome from ArrangeSetupParts".to_string()),
            };
            tab.assets.invalidate_composed_cache();
            tab.assets.sync_active_setup_composed_model(
                tab.doc_session.doc(),
                tab.selection.active_setup_idx,
            );
            report
        };
        self.invalidate_headless_preview_caches();
        self.sync_viewport_scene_state();
        Ok(report)
    }

    /// Aligns included (or selected) parts in the active tab's `project.setups[setup_idx]` to a
    /// shared plane with atomic Undo, cache invalidation, and viewport sync (recording zero Undo
    /// on validation failure).
    pub fn align_setup_parts_headless(
        &mut self,
        setup_idx: usize,
        mode: chip_project::PartAlignMode,
        part_selectors: &[String],
        reference_part: Option<&str>,
    ) -> Result<chip_project::AlignPartsReport, String> {
        let part_cads = self.part_cad_docs_headless();
        let report = {
            let tab = self
                .tab_manager
                .active_tab_mut()
                .ok_or_else(|| "no active project tab".to_string())?;
            let qctx = QueryContext::empty().with_cad_docs(&part_cads);
            let report = match tab
                .doc_session
                .execute_with_context(
                    ProjectCommand::AlignSetupParts {
                        setup_idx,
                        mode,
                        part_keys: part_selectors.to_vec(),
                        reference_part: reference_part.map(str::to_string),
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?
            {
                CommandOutcome::SetupPartsAligned { report, .. } => report,
                _ => return Err("unexpected CommandOutcome from AlignSetupParts".to_string()),
            };
            tab.assets.invalidate_composed_cache();
            tab.assets.sync_active_setup_composed_model(
                tab.doc_session.doc(),
                tab.selection.active_setup_idx,
            );
            report
        };
        self.invalidate_headless_preview_caches();
        self.sync_viewport_scene_state();
        Ok(report)
    }

    /// Composes and returns the Setup-space [`CadDocument`] for `setup_idx` from loaded `part_cads`.
    pub fn composed_setup_cad_headless(&mut self, setup_idx: usize) -> Result<CadDocument, String> {
        let tab = self
            .tab_manager
            .active_tab()
            .ok_or_else(|| "no active project tab".to_string())?;
        let part_cads = tab.assets.part_cad_docs(tab.project());
        chip_project::compose_setup_cad_document(tab.project(), setup_idx, &part_cads)
            .map(|c| c.doc)
    }

    /// Updates `model_transform` on the active tab's `project.setups[setup_idx]` with atomic Undo,
    /// invalidates dependent operation/carryover/preview caches, and syncs viewport pose state.
    pub fn set_setup_model_transform_headless(
        &mut self,
        setup_idx: usize,
        transform: chip_cam::SetupModelTransform,
    ) -> Result<(), String> {
        {
            let tab = self
                .tab_manager
                .active_tab_mut()
                .ok_or_else(|| "no active project tab".to_string())?;
            tab.execute_command(ProjectCommand::SetSetupModelPose {
                setup_idx,
                transform: Some(transform),
                patch: None,
                undo_label: Some("Set Setup Model Pose".to_string()),
            })
            .map_err(|e| e.to_string())?;
        }
        self.invalidate_headless_preview_caches();
        self.sync_viewport_scene_state();
        Ok(())
    }

    /// Applies a parametric part pattern to the active tab's `project.setups[setup_idx]` with
    /// atomic Undo, composed CAD invalidation, and viewport sync (recording zero Undo on error).
    pub fn apply_part_pattern_headless(
        &mut self,
        setup_idx: usize,
        spec: chip_cam::PartPatternSpec,
    ) -> Result<chip_project::PartPatternReport, String> {
        let part_cads = self.part_cad_docs_headless();
        let report = {
            let tab = self
                .tab_manager
                .active_tab_mut()
                .ok_or_else(|| "no active project tab".to_string())?;
            let qctx = QueryContext::empty().with_cad_docs(&part_cads);
            let report = match tab
                .doc_session
                .execute_with_context(
                    ProjectCommand::ApplyPartPattern {
                        setup_idx,
                        specs: vec![spec],
                        undo_label: Some("Apply Part Pattern".to_string()),
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?
            {
                CommandOutcome::PartPatternApplied { mut reports, .. } if !reports.is_empty() => {
                    reports.remove(0)
                }
                _ => return Err("unexpected CommandOutcome from ApplyPartPattern".to_string()),
            };
            tab.assets.invalidate_composed_cache();
            tab.assets.sync_active_setup_composed_model(
                tab.doc_session.doc(),
                tab.selection.active_setup_idx,
            );
            report
        };
        self.invalidate_headless_preview_caches();
        self.sync_viewport_scene_state();
        Ok(report)
    }

    /// Clears derived part pattern instances on the active tab's `project.setups[setup_idx]` with
    /// atomic Undo, composed CAD invalidation, and viewport sync.
    pub fn remove_part_pattern_headless(
        &mut self,
        setup_idx: usize,
        pattern_id: Option<&str>,
    ) -> Result<chip_project::RemovePatternReport, String> {
        let report = {
            let tab = self
                .tab_manager
                .active_tab_mut()
                .ok_or_else(|| "no active project tab".to_string())?;
            let report = match tab
                .execute_command(ProjectCommand::RemovePartPattern {
                    setup_idx,
                    pattern_id: pattern_id.map(str::to_string),
                    clear_sheet_nest: pattern_id.is_none(),
                })
                .map_err(|e| e.to_string())?
            {
                CommandOutcome::PartPatternRemoved { report, .. } => report,
                _ => return Err("unexpected CommandOutcome from RemovePartPattern".to_string()),
            };
            tab.assets.invalidate_composed_cache();
            tab.assets.sync_active_setup_composed_model(
                tab.doc_session.doc(),
                tab.selection.active_setup_idx,
            );
            report
        };
        self.invalidate_headless_preview_caches();
        self.sync_viewport_scene_state();
        Ok(report)
    }

    /// Runs 2D true-shape sheet nesting on the active tab's `project.setups[setup_idx]` with
    /// atomic Undo, composed CAD invalidation, and viewport sync (recording zero Undo on error).
    pub fn nest_setup_sheet_headless(
        &mut self,
        setup_idx: usize,
        spec: &chip_cam::SheetNestSpec,
    ) -> Result<chip_cam::SheetNestReport, String> {
        let part_cads = self.part_cad_docs_headless();
        let report = {
            let tab = self
                .tab_manager
                .active_tab_mut()
                .ok_or_else(|| "no active project tab".to_string())?;
            let qctx = QueryContext::empty().with_cad_docs(&part_cads);
            let report = match tab
                .doc_session
                .execute_with_context(
                    ProjectCommand::NestSetupSheet {
                        setup_idx,
                        spec: Box::new(spec.clone()),
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?
            {
                CommandOutcome::SetupSheetNested { report, .. } => report,
                _ => return Err("unexpected CommandOutcome from NestSetupSheet".to_string()),
            };
            tab.assets.invalidate_composed_cache();
            tab.assets.sync_active_setup_composed_model(
                tab.doc_session.doc(),
                tab.selection.active_setup_idx,
            );
            report
        };
        self.invalidate_headless_preview_caches();
        self.sync_viewport_scene_state();
        Ok(report)
    }

    /// Creates a new project via [`chip_project::ProjectSession::create_new`] and installs it on
    /// the active tab without touching Undo history when creation succeeds.
    pub fn create_new_project_headless(
        &mut self,
        spec: chip_project::NewProjectSpec,
    ) -> Result<(), chip_project::CommandError> {
        let session = chip_project::ProjectSession::create_new(spec)?;
        self.install_headless_project_only(session.into_document(), None, 0);
        Ok(())
    }

    /// Associatively reloads `doc.models[model_idx]` against `new_doc` through
    /// [`ProjectCommand::ReloadModelCad`] with `QueryContext::reload_topo`, leaving the active
    /// project and loaded CAD assets untouched if rejected.
    pub fn reload_model_cad_headless(
        &mut self,
        model_idx: usize,
        new_doc: CadDocument,
        new_sha256: String,
        new_stored_path: Option<String>,
        allow_needs_repick: bool,
    ) -> Result<CadReloadReport, chip_project::CommandError> {
        let topo = TopologyGraph::build(&new_doc);
        let report = {
            let tab = self.ensure_active_tab_mut();
            let mut qctx = QueryContext::empty();
            qctx.primary_cad = Some(&new_doc);
            qctx.reload_topo = Some(&topo);
            let outcome = tab.doc_session.execute_with_context(
                ProjectCommand::ReloadModelCad {
                    model_idx,
                    new_sha256,
                    new_stored_path,
                    allow_needs_repick,
                    undo_label: Some("Reload Model CAD".to_string()),
                },
                &qctx,
            )?;
            let report = match outcome {
                CommandOutcome::ModelCadReloaded { report, .. } => report,
                _ => {
                    return Err(chip_project::CommandError::InvalidProperty {
                        field: "ReloadModelCad",
                        reason: "unexpected command outcome".to_string(),
                    });
                }
            };
            let model_id = tab
                .project()
                .models
                .get(model_idx)
                .map(|m| m.id.clone())
                .unwrap_or_else(|| "model_1".to_string());
            let doc_arc = Arc::new(new_doc);
            let picker = Arc::new(CadPicker::build(&doc_arc));
            let topo_arc = Arc::new(topo);
            let rev = tab.assets.alloc_revision();
            let applied_transform = tab
                .project()
                .models
                .get(model_idx)
                .map(|m| m.transform)
                .unwrap_or(ModelTransform::IDENTITY);
            let applied_unit_override = tab
                .project()
                .models
                .get(model_idx)
                .and_then(|m| m.unit_override);
            tab.assets.insert_part(
                model_id,
                crate::app::LoadedModelState {
                    raw_doc: Arc::clone(&doc_arc),
                    applied_transform,
                    applied_unit_override,
                    doc: doc_arc,
                    picker,
                    topo: topo_arc,
                    raw_step_bytes: Vec::new(),
                    source_path: None,
                    revision: rev,
                },
            );
            tab.assets.invalidate_composed_cache();
            tab.assets.sync_active_setup_composed_model(
                tab.doc_session.doc(),
                tab.selection.active_setup_idx,
            );
            report
        };
        self.invalidate_headless_preview_caches();
        self.sync_viewport_scene_state();
        Ok(report)
    }
}
