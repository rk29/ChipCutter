//! Headless file, CAD, vector, `.chip.toml`, and `.chipz` I/O hooks on [`ChipCutterApp`].

use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use chip_cad::{
    CadDocument, CadError, CadKernel as _, CadPicker, MeshImportOptions, MeshUnitKind,
    ModelTransform, MonstertruckKernel, TopologyGraph, load_mesh_cad_document,
};
use chip_demos::{SampleAssetKind, SampleId};
use chip_math::DEFAULT_TESS_CHORD_TOL_MM;
use chip_project::{
    BundleError, CadReloadReport, ChipzExportSummary, ProjectDocument, ProjectIoError,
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
        if let Some(first_model) = self.project.primary_part_model() {
            let stored_path = first_model.path.clone();
            let unit_override = first_model.unit_override;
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
            if let Some(err) = self.workers.last_load_error.take() {
                return Err(err);
            }
        }
        self.workers.dispatcher.reset();
        self.overlay_prefs.auto_sim_after_gen = false;
        Ok(())
    }

    /// Returns the number of currently loaded 3D fixture models in memory.
    #[must_use]
    pub fn loaded_fixture_model_count(&self) -> usize {
        self.assets.fixture_models.len()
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
        self.session.last_reload_report = None;
        self.workers.last_load_error = None;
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
        if let Some(err) = self.workers.last_load_error.take() {
            return Err(err);
        }
        self.session.last_reload_report.clone().ok_or_else(|| {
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
        if model_idx >= self.project.models.len() {
            return Err(CadError::NoGeometry);
        }
        let is_primary = self.project.primary_part_model_index() == Some(model_idx);
        self.history
            .record_before_edit("Transform 3D Model", None, &self.project);
        self.project.models[model_idx].transform = xf;
        for setup in &mut self.project.setups {
            for op in &mut setup.operations {
                op.mark_dirty();
            }
        }

        if is_primary {
            let _ = self.sync_loaded_model_transform();
            if let Some(loaded) = &self.assets.model {
                return Ok(loaded.doc.as_ref().clone());
            }
            let entry = self.project.models[model_idx].clone();
            let proj_dir = self.active_project_dir().map(Path::to_path_buf);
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
            let rev = self.assets.next_revision;
            self.assets.next_revision += 1;
            self.assets.model = Some(crate::app::LoadedModelState {
                raw_doc,
                applied_transform: xf,
                applied_unit_override: entry.unit_override,
                doc: Arc::new(doc.clone()),
                picker,
                topo,
                raw_step_bytes,
                source_path,
                revision: rev,
            });
            self.workers.cached_frame_geo = None;
            self.refresh_dependent_expressions();
            return Ok(doc);
        }

        let entry = self.project.models[model_idx].clone();
        let proj_dir = self.active_project_dir().map(Path::to_path_buf);
        let doc = load_model_entry_cad_doc_from_project(proj_dir.as_deref(), &entry)
            .map_err(CadError::StepParse)?;
        self.assets
            .fixture_models
            .insert(entry.id, Arc::new(doc.clone()));
        self.assets.fixture_models_revision = self.assets.fixture_models_revision.wrapping_add(1);
        self.workers.cached_frame_geo = None;
        Ok(doc)
    }

    /// Imports DXF bytes through [`crate::panels::vector_import_modal::VectorImportModalState`],
    /// appending the imported [`chip_sketch::SketchLayer`] to the active project with atomic Undo.
    pub fn import_dxf_headless(
        &mut self,
        bytes: &[u8],
        opts: DxfImportOptions,
    ) -> Result<DxfImportReport, String> {
        let rep = self.modals.vector_import.import_dxf_headless(
            bytes,
            opts,
            &mut self.project,
            &mut self.history,
            &mut self.logs,
        )?;
        self.workers.cached_frame_geo = None;
        Ok(rep)
    }

    /// Imports SVG bytes through [`crate::panels::vector_import_modal::VectorImportModalState`],
    /// appending the imported [`chip_sketch::SketchLayer`] to the active project with atomic Undo.
    pub fn import_svg_headless(
        &mut self,
        bytes: &[u8],
        opts: SvgImportOptions,
    ) -> Result<SvgImportReport, String> {
        let rep = self.modals.vector_import.import_svg_headless(
            bytes,
            opts,
            &mut self.project,
            &mut self.history,
            &mut self.logs,
        )?;
        self.workers.cached_frame_geo = None;
        Ok(rep)
    }

    /// Opens a `.chip.toml` project file from `path`, preserving typed [`ProjectIoError`] failures,
    /// resetting runtime caches, and synchronously settling any referenced primary CAD model.
    pub fn open_project_headless(
        &mut self,
        path: &Path,
    ) -> Result<ProjectDocument, ProjectIoError> {
        let doc = ProjectDocument::load_from_path(path)?;
        self.prepare_for_project_replacement(path.parent(), None);
        self.project = doc;
        self.session.project_file_path = Some(path.to_path_buf());
        self.record_recent_file(path);
        self.sync_active_machine_tools();
        self.refresh_dependent_expressions();
        self.reload_fixture_models_from_disk();
        self.logs
            .push(format!("Opened project '{}'.", path.display()));
        self.settle_primary_model_after_open(path.parent());
        Ok(self.project.clone())
    }

    /// Saves the active project to `path` with portable relative asset paths (preserving
    /// `builtin://` URIs verbatim), updates the clean Undo watermark, and returns typed
    /// [`ProjectIoError`] on failure.
    pub fn save_project_headless(&mut self, path: &Path) -> Result<(), ProjectIoError> {
        self.normalize_project_paths_for_save(path);
        self.project.save_to_path(path)?;
        self.session.project_file_path = Some(path.to_path_buf());
        self.record_recent_file(path);
        self.session.clean_undo_len = Some(self.history.undo_len());
        self.logs
            .push(format!("Saved project to '{}'.", path.display()));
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
        let proj_dir = self.active_project_dir();
        let external_assets = external_or_suspicious_assets_referenced(&self.project, proj_dir);
        if !allow_external_assets && let Some(first_ext) = external_assets.first() {
            return Err(BundleError::ExternalAssetBlocked {
                path: first_ext.display().to_string(),
            });
        }

        let mut fallback: Vec<(&str, &[u8])> = Vec::new();
        if let (Some(m), Some(first)) = (&self.assets.model, self.project.primary_part_model())
            && !m.raw_step_bytes.is_empty()
        {
            fallback.push((first.id.as_str(), m.raw_step_bytes.as_slice()));
            fallback.push((first.path.as_str(), m.raw_step_bytes.as_slice()));
        }

        let sum = export_chipz_bundle(
            &self.project,
            proj_dir,
            &fallback,
            self.gcode_panel.custom_profiles(),
            out_path,
        )?;
        self.logs.push(format!(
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
        // Caller owns `extract_dir`'s lifecycle; point `project_file_path` at the extracted
        // `project.chip.toml` so `active_project_dir()` resolves to `extract_dir` without `Drop`
        // deleting the caller's directory.
        self.prepare_for_project_replacement(Some(extract_dir), None);
        self.project = unpacked.project;
        self.session.project_file_path = Some(unpacked.project_toml_path);
        self.record_recent_file(archive_path);
        self.sync_active_machine_tools();
        self.refresh_dependent_expressions();
        self.reload_fixture_models_from_disk();
        self.logs.push(format!(
            "Unpacked portable bundle '{}' ({} file(s)).",
            archive_path.display(),
            unpacked.extracted_files.len()
        ));
        self.settle_primary_model_after_open(Some(extract_dir));
        Ok(self.project.clone())
    }

    /// Installs a project without a loaded primary CAD model (e.g., pure-2D or validation-only
    /// scenarios), optionally binding `project_dir` as the active project directory.
    pub fn install_headless_project_only(
        &mut self,
        project: ProjectDocument,
        project_dir: Option<&Path>,
        active_setup_idx: usize,
    ) {
        self.workers.dispatcher.reset();
        self.sim_panel.cancel_in_flight();
        self.sim_panel.active_result = None;
        self.sim_panel.multi_setup_summary = None;
        self.assets.model = None;
        self.project = project;
        self.session.project_file_path = project_dir.map(|d| d.join("project.chip.toml"));
        self.selection.active_setup_idx =
            active_setup_idx.min(self.project.setups.len().saturating_sub(1));
        self.selection.inspector_focus = InspectorFocus::Setup {
            setup_idx: self.selection.active_setup_idx,
        };
        self.invalidate_headless_preview_caches();
        self.reload_fixture_models_from_disk();
        self.reset_and_fit_isometric_workspace_camera();
    }

    /// Binds a virtual project directory on the headless session so asset resolution and `.chipz`
    /// export resolve relative paths against `dir`.
    pub fn set_project_dir_headless(&mut self, dir: Option<&Path>) {
        self.session.project_file_path = dir.map(|d| d.join("project.chip.toml"));
        if dir.is_some() {
            self.reload_fixture_models_from_disk();
        }
    }

    /// Updates `model_transform` on `self.project.setups[setup_idx]` with atomic Undo, invalidates
    /// dependent operation/carryover/preview caches, and syncs viewport pose state.
    pub fn set_setup_model_transform_headless(
        &mut self,
        setup_idx: usize,
        transform: chip_cam::SetupModelTransform,
    ) -> Result<(), String> {
        transform.validate().map_err(|e| e.to_string())?;
        if setup_idx >= self.project.setups.len() {
            return Err(format!("invalid setup index {setup_idx}"));
        }
        self.history
            .record_before_edit("Set Setup Model Pose", None, &self.project);
        self.project
            .apply_setup_model_transform(setup_idx, transform);
        self.invalidate_headless_preview_caches();
        self.sync_viewport_scene_state();
        Ok(())
    }
}
