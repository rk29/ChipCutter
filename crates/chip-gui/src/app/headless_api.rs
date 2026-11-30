//! Dialog-free programmatic headless action hooks on [`ChipCutterApp`] (`M104a`).
//!
//! Every entry point in this module mirrors real interactive GUI state transitions and worker
//! pipelines while bypassing OS `rfd` dialogs and respecting `suppress_prefs_save == true` so
//! headless BDD / integration runs never mutate `$HOME/.config/chipcutter`.

use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use chip_cad::{
    CadDocument, CadError, CadKernel as _, CadPicker, MeasureSnapTarget, MeasurementResult,
    MeshImportOptions, MeshUnitKind, ModelTransform, MonstertruckKernel, TopologyGraph,
    load_mesh_cad_document, load_model_entry_cad_doc_transformed,
};
use chip_cam::{
    CamError, FixtureBody, MachinabilityFix, ReachAnalysisResult, ResolvedSetup, RotaryConfig,
    SharedAvoidRegion, StockConfig, WcsConfig, analyze_machinability_reach,
    apply_machinability_fix, compute_reach_cache_key,
};
use chip_machines::{
    MachineDefinition, MachineStorageError, builtin_generic_machine, clone_machine_definition,
    delete_user_machine_in, resolve_machine_definition_in, save_user_machine_in,
};
use chip_math::DEFAULT_TESS_CHORD_TOL_MM;
use chip_post::{
    PostError, PostOutputFile, PostProfile, clone_post_profile, delete_user_post_profile_in,
    load_available_post_profiles_in, save_user_post_profile_in,
};
use chip_project::{
    BundleError, CadReloadReport, FlipJigConfig, FlipJigPlan, ModelEntry, ProjectDocument,
    ProjectIoError, ProjectMachinabilityReport, ProjectValidationReport, SoftJawConfig,
    SoftJawPlan, ToolpathCache, analyze_project_machinability, compute_sha256_hex,
    export_chipz_bundle, external_or_suspicious_assets_referenced, mark_ops_dirty_with_rest,
    mark_sketch_dependent_ops_dirty, portable_model_path, resolve_model_path,
    setup_requires_volumetric_sim, unpack_chipz_bundle, validate_project_with_machine,
};
use chip_sim::{SetupSimulationResult, SimEngineKind, SimResolution, SimVerificationConfig};
use chip_sketch::{
    DxfImportOptions, DxfImportReport, SketchLayer, SvgImportOptions, SvgImportReport,
};
use chip_tools::{FusionImportError, FusionImportReport, Tool};

use crate::{
    app::{
        ChipCutterApp,
        loader::{LoadPurpose, LoadedPayload},
    },
    panels::{
        InspectorFocus,
        simulation::{SimTriggerArgs, SimulationPanelState},
    },
    viewport::MeasureToolState,
};

const HEADLESS_MODEL_LOAD_TIMEOUT: Duration = Duration::from_secs(60);

impl ChipCutterApp {
    // -------------------------------------------------------------------------
    // 1. File & CAD I/O Hooks
    // -------------------------------------------------------------------------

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
        let sha256_hex = compute_sha256_hex(&raw_bytes);
        let picker = CadPicker::build(&doc);
        let topo = TopologyGraph::build(&doc);

        self.record_recent_file(path);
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
                purpose: LoadPurpose::FreshImport {
                    update_model_entry: true,
                },
                pre_seeded_project: None,
            },
            t0.elapsed().as_millis(),
        );
        Ok(doc)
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
        let sha256_hex = compute_sha256_hex(&raw_bytes);
        let picker = CadPicker::build(&doc);
        let topo = TopologyGraph::build(&doc);

        self.record_recent_file(path);
        self.apply_loaded_cad_payload(
            LoadedPayload {
                doc: doc.clone(),
                picker,
                topo,
                raw_step_bytes: raw_bytes,
                source_path: Some(path.to_path_buf()),
                unit_override,
                initial_transform: None,
                sha256_hex,
                purpose: LoadPurpose::FreshImport {
                    update_model_entry: true,
                },
                pre_seeded_project: None,
            },
            t0.elapsed().as_millis(),
        );
        Ok(doc)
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
            let entry = &self.project.models[model_idx];
            let disk_path = resolve_model_path(self.active_project_dir(), &entry.path);
            let doc = load_model_entry_cad_doc_transformed(&disk_path, entry.unit_override, &xf)?;
            let picker = CadPicker::build(&doc);
            let topo = TopologyGraph::build(&doc);
            let raw_doc = Arc::new(chip_cad::load_model_entry_cad_doc(
                &disk_path,
                entry.unit_override,
            )?);
            let raw_step_bytes = std::fs::read(&disk_path).unwrap_or_default();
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
                source_path: Some(disk_path),
                revision: rev,
            });
            self.workers.cached_frame_geo = None;
            self.refresh_dependent_expressions();
            return Ok(doc);
        }

        let entry = self.project.models[model_idx].clone();
        let disk_path = resolve_model_path(self.active_project_dir(), &entry.path);
        let doc = load_model_entry_cad_doc_transformed(&disk_path, entry.unit_override, &xf)?;
        self.assets
            .fixture_models
            .insert(entry.id, Arc::new(doc.clone()));
        self.assets.fixture_models_revision = self.assets.fixture_models_revision.wrapping_add(1);
        self.workers.cached_frame_geo = None;
        Ok(doc)
    }

    /// Imports DXF bytes through [`crate::panels::vector_import_modal::VectorImportModalState`],
    /// appending the imported [`SketchLayer`] to the active project with atomic Undo.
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
    /// appending the imported [`SketchLayer`] to the active project with atomic Undo.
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

        if let Some(first_model) = self.project.primary_part_model() {
            let model_path = resolve_model_path(path.parent(), &first_model.path);
            let unit_override = first_model.unit_override;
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
            }
        } else {
            self.fit_scene_to_viewport();
        }
        Ok(self.project.clone())
    }

    /// Saves the active project to `path` with portable relative asset paths, updates the clean
    /// Undo watermark, and returns typed [`ProjectIoError`] on failure.
    pub fn save_project_headless(&mut self, path: &Path) -> Result<(), ProjectIoError> {
        for entry in &mut self.project.models {
            let cur = std::path::PathBuf::from(&entry.path);
            if cur.is_absolute() {
                entry.path = portable_model_path(Some(path), &cur);
            }
        }
        for sk in &mut self.project.sketches {
            if let Some(asset) = &mut sk.source_asset {
                let cur = std::path::PathBuf::from(&asset.path);
                if cur.is_absolute() {
                    asset.path = portable_model_path(Some(path), &cur);
                }
            }
        }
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
    pub fn export_chipz_headless(
        &mut self,
        out_path: &Path,
        allow_external_assets: bool,
    ) -> Result<(), BundleError> {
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
        Ok(())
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

        if let Some(first_model) = self.project.primary_part_model() {
            let model_path = resolve_model_path(Some(extract_dir), &first_model.path);
            let unit_override = first_model.unit_override;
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
            }
        } else {
            self.fit_scene_to_viewport();
        }
        Ok(self.project.clone())
    }

    // -------------------------------------------------------------------------
    // 2. Setup, Sketch, Keep-Out, & Workholding Hooks
    // -------------------------------------------------------------------------

    /// Refreshes the GUI frame-geometry cache (`ensure_frame_geo_cached`) and resolves the active
    /// setup against the loaded CAD document and sketches, returning typed [`CamError`] on failure.
    pub fn resolve_active_setup_headless(&mut self) -> Result<ResolvedSetup, CamError> {
        let _ = self.ensure_frame_geo_cached();
        let (doc, _) = self.effective_cad_arc().ok_or(CamError::EmptyCadDocument)?;
        let setup = self
            .project
            .setups
            .get(self.selection.active_setup_idx)
            .ok_or(CamError::EmptyCadDocument)?;
        setup.resolve_with_sketches(&doc, &self.project.sketches, self.project.display_units)
    }

    /// Updates `stock` on `self.project.setups[setup_idx]` with atomic Undo and invalidates
    /// dependent operation/preview caches.
    pub fn set_setup_stock_headless(
        &mut self,
        setup_idx: usize,
        stock: StockConfig,
    ) -> Result<(), String> {
        if setup_idx >= self.project.setups.len() {
            return Err(format!("invalid setup index {setup_idx}"));
        }
        self.history
            .record_before_edit("Set Setup Stock", None, &self.project);
        self.project.setups[setup_idx].stock = stock;
        for op in &mut self.project.setups[setup_idx].operations {
            op.mark_dirty();
        }
        self.workers.cached_frame_geo = None;
        self.workers.boundary_preview_cache.clear();
        self.gcode_panel.invalidate_preview();
        Ok(())
    }

    /// Updates `wcs` on `self.project.setups[setup_idx]` with atomic Undo and invalidates
    /// dependent operation/preview caches.
    pub fn set_setup_wcs_headless(
        &mut self,
        setup_idx: usize,
        wcs: WcsConfig,
    ) -> Result<(), String> {
        if setup_idx >= self.project.setups.len() {
            return Err(format!("invalid setup index {setup_idx}"));
        }
        self.history
            .record_before_edit("Set Setup WCS", None, &self.project);
        self.project.setups[setup_idx].wcs = wcs;
        for op in &mut self.project.setups[setup_idx].operations {
            op.mark_dirty();
        }
        self.workers.cached_frame_geo = None;
        self.workers.boundary_preview_cache.clear();
        self.gcode_panel.invalidate_preview();
        Ok(())
    }

    /// Updates `rotary` configuration on `self.project.setups[setup_idx]` with atomic Undo and
    /// invalidates dependent operation/preview caches.
    pub fn set_setup_rotary_headless(
        &mut self,
        setup_idx: usize,
        rotary: RotaryConfig,
    ) -> Result<(), String> {
        if setup_idx >= self.project.setups.len() {
            return Err(format!("invalid setup index {setup_idx}"));
        }
        self.history
            .record_before_edit("Set Setup Rotary Config", None, &self.project);
        self.project.setups[setup_idx].rotary = rotary;
        for op in &mut self.project.setups[setup_idx].operations {
            op.mark_dirty();
        }
        self.workers.cached_frame_geo = None;
        self.workers.boundary_preview_cache.clear();
        self.gcode_panel.invalidate_preview();
        Ok(())
    }

    /// Appends `sketch` to the active project with atomic Undo, focuses it in the inspector, and
    /// returns its index in `self.project.sketches`.
    pub fn add_sketch_headless(&mut self, sketch: SketchLayer) -> usize {
        self.history
            .record_before_edit("Add 2D Sketch", None, &self.project);
        self.project.sketches.push(sketch);
        let idx = self.project.sketches.len().saturating_sub(1);
        self.selection.inspector_focus = InspectorFocus::Sketch { sketch_idx: idx };
        self.selection.selected_sketch_entity_idx = None;
        self.workers.cached_frame_geo = None;
        idx
    }

    /// Sets the `is_construction` flag on `self.project.sketches[sketch_idx].entities[entity_idx]`,
    /// rebuilds closed planar regions, and marks sketch-dependent operations dirty.
    pub fn set_sketch_entity_construction_headless(
        &mut self,
        sketch_idx: usize,
        entity_idx: usize,
        is_construction: bool,
    ) -> Result<(), String> {
        let Some(sk) = self.project.sketches.get(sketch_idx) else {
            return Err(format!("invalid sketch index {sketch_idx}"));
        };
        if entity_idx >= sk.entities.len() {
            return Err(format!(
                "invalid sketch entity index {entity_idx} for sketch {sketch_idx}"
            ));
        }
        self.history
            .record_before_edit("Set Sketch Entity Construction", None, &self.project);
        self.project.sketches[sketch_idx].entities[entity_idx].is_construction = is_construction;
        self.project.sketches[sketch_idx].rebuild_regions(None);
        let sk_id = self.project.sketches[sketch_idx].id.clone();
        mark_sketch_dependent_ops_dirty(&mut self.project, &sk_id);
        self.workers.cached_frame_geo = None;
        Ok(())
    }

    /// Appends a [`FixtureBody`] to `self.project.setups[setup_idx]` with atomic Undo and marks
    /// that setup's operations dirty.
    pub fn add_fixture_headless(
        &mut self,
        setup_idx: usize,
        fixture: FixtureBody,
    ) -> Result<(), String> {
        if setup_idx >= self.project.setups.len() {
            return Err(format!("invalid setup index {setup_idx}"));
        }
        self.history
            .record_before_edit("Add Workholding Fixture", None, &self.project);
        self.project.setups[setup_idx].fixtures.push(fixture);
        for op in &mut self.project.setups[setup_idx].operations {
            op.mark_dirty();
        }
        self.selection.selected_fixture_idx =
            self.project.setups[setup_idx].fixtures.len().checked_sub(1);
        self.highlight.show_fixtures = true;
        self.workers.cached_frame_geo = None;
        Ok(())
    }

    /// Registers a fixture-role [`ModelEntry`] on `self.project.models` with atomic Undo and
    /// eagerly loads its transformed CAD mesh if resolvable on disk.
    pub fn add_fixture_model_headless(&mut self, model: ModelEntry) -> Result<(), String> {
        if model.id.trim().is_empty() {
            return Err("fixture model id cannot be empty".to_string());
        }
        self.history
            .record_before_edit("Add Fixture Model Entry", None, &self.project);
        let model_id = model.id.clone();
        let resolved_path = resolve_model_path(self.active_project_dir(), &model.path);
        let unit_override = model.unit_override;
        let xf = model.transform;

        if let Some(existing) = self.project.models.iter_mut().find(|m| m.id == model_id) {
            *existing = model;
        } else {
            self.project.models.push(model);
        }

        if resolved_path.is_file()
            && let Ok(doc) =
                load_model_entry_cad_doc_transformed(&resolved_path, unit_override, &xf)
        {
            self.assets.fixture_models.insert(model_id, Arc::new(doc));
            self.assets.fixture_models_revision =
                self.assets.fixture_models_revision.wrapping_add(1);
        }
        self.workers.cached_frame_geo = None;
        Ok(())
    }

    /// Adds a project-level [`SharedAvoidRegion`] with atomic Undo.
    pub fn add_shared_keepout_headless(&mut self, region: SharedAvoidRegion) {
        self.history
            .record_before_edit("Add Shared Keep-Out Region", None, &self.project);
        if let Some(existing) = self
            .project
            .avoid_regions
            .iter_mut()
            .find(|r| r.id == region.id)
        {
            *existing = region;
        } else {
            self.project.avoid_regions.push(region);
        }
        self.workers.cached_frame_geo = None;
        self.workers.boundary_preview_cache.clear();
    }

    /// Idempotently links project-level shared keep-out `region_id` to
    /// `self.project.setups[setup_idx].operations[op_idx]` with atomic Undo.
    pub fn link_shared_keepout_headless(
        &mut self,
        setup_idx: usize,
        op_idx: usize,
        region_id: &str,
    ) -> Result<(), String> {
        if !self.project.avoid_regions.iter().any(|r| r.id == region_id) {
            return Err(format!("unknown shared keep-out region '{region_id}'"));
        }
        let Some(setup) = self.project.setups.get(setup_idx) else {
            return Err(format!("invalid setup index {setup_idx}"));
        };
        let Some(op) = setup.operations.get(op_idx) else {
            return Err(format!(
                "invalid operation index {op_idx} for setup {setup_idx}"
            ));
        };
        if op.avoid.shared_region_ids.iter().any(|id| id == region_id) {
            return Ok(());
        }
        self.history
            .record_before_edit("Link Shared Keep-Out Region", None, &self.project);
        self.project.setups[setup_idx].operations[op_idx]
            .avoid
            .shared_region_ids
            .push(region_id.to_string());
        mark_ops_dirty_with_rest(&mut self.project.setups[setup_idx], &[op_idx]);
        self.workers.cached_frame_geo = None;
        self.workers.boundary_preview_cache.clear();
        Ok(())
    }

    /// Runs the Two-Sided Flip-Jig Wizard headlessly through
    /// [`crate::panels::workholding_wizards::FlipJigWizardModalState`], applying the plan to the
    /// active project and returning the computed [`FlipJigPlan`].
    pub fn run_flip_jig_wizard_headless(
        &mut self,
        cfg: FlipJigConfig,
    ) -> Result<FlipJigPlan, String> {
        let (cad_doc, _) = self
            .effective_cad_arc()
            .ok_or_else(|| "Load a STEP/mesh model or 2D Sketch first.".to_string())?;
        let setup_idx = self
            .selection
            .active_setup_idx
            .min(self.project.setups.len().saturating_sub(1));
        let plan = self.modals.flip_jig_wizard.run_headless(
            &mut self.project,
            cad_doc.as_ref(),
            setup_idx,
            cfg,
            &mut self.history,
        )?;
        self.workers.cached_frame_geo = None;
        self.workers.boundary_preview_cache.clear();
        Ok(plan)
    }

    /// Runs the Auto Soft-Jaw Generator Wizard headlessly through
    /// [`crate::panels::workholding_wizards::SoftJawWizardModalState`], applying any generated
    /// CNC setup to the active project and returning the computed [`SoftJawPlan`].
    pub fn run_soft_jaw_wizard_headless(
        &mut self,
        cfg: SoftJawConfig,
    ) -> Result<SoftJawPlan, String> {
        let (cad_doc, _) = self
            .effective_cad_arc()
            .ok_or_else(|| "Load a STEP/mesh model or 2D Sketch first.".to_string())?;
        let setup_idx = self
            .selection
            .active_setup_idx
            .min(self.project.setups.len().saturating_sub(1));
        let plan = self.modals.soft_jaw_wizard.run_headless(
            &mut self.project,
            cad_doc.as_ref(),
            setup_idx,
            cfg,
            &mut self.history,
        )?;
        self.workers.cached_frame_geo = None;
        self.workers.boundary_preview_cache.clear();
        Ok(plan)
    }

    // -------------------------------------------------------------------------
    // 3. Tools, Profiles, Measurement, Reach, & Advisor Hooks
    // -------------------------------------------------------------------------

    /// Imports a Fusion 360 `.json` or `.tools` archive through
    /// [`crate::panels::tool_library::ToolLibraryModalState`] without OS dialogs or writing user
    /// config files, merging the imported tools into `self.global_tools`.
    pub fn import_fusion_tools_headless(
        &mut self,
        _file_ext: &str,
        bytes: &[u8],
        lib_name: &str,
    ) -> Result<FusionImportReport, FusionImportError> {
        self.modals.tool_library.import_fusion_bytes_headless(
            bytes,
            lib_name,
            &mut self.global_tools,
            &mut self.logs,
        )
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

        if let Some(existing) = self
            .machines
            .iter_mut()
            .find(|m| !m.is_builtin && m.id.eq_ignore_ascii_case(&cloned.id))
        {
            *existing = cloned.clone();
        } else {
            self.machines.push(cloned.clone());
            self.modals.machine_manager.selected_idx = self.machines.len().saturating_sub(1);
        }
        let msg = format!(
            "Created editable custom machine '{}' ({}) with {} tools.",
            cloned.name,
            cloned.id,
            cloned.tools.len()
        );
        self.logs.push(format!("[MACHINES] {msg}"));
        self.modals.machine_manager.status_banner = Some((false, msg));
        Ok(cloned)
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
        self.logs
            .push(format!("[MACHINES] Deleted custom machine '{id}'."));
        Ok(())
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
            .gcode_panel
            .available_profiles()
            .iter()
            .find(|p| p.id.eq_ignore_ascii_case(source_id))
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

        let profiles = self.gcode_panel.available_profiles_mut();
        if profiles.is_empty() {
            *profiles = discovered;
        }
        if let Some(existing) = profiles
            .iter_mut()
            .find(|p| !p.is_builtin && p.id.eq_ignore_ascii_case(&cloned.id))
        {
            *existing = cloned.clone();
        } else {
            profiles.push(cloned.clone());
            self.modals.post_profile_inspector.selected_idx = profiles.len().saturating_sub(1);
        }
        self.gcode_panel.invalidate_preview();
        let msg = format!(
            "Cloned '{}' -> '{}' ({}) at '{}'.",
            source.name,
            cloned.name,
            cloned.id,
            dest.display()
        );
        self.logs.push(format!("[POST] {msg}"));
        self.modals.post_profile_inspector.status_banner = Some((false, msg));
        Ok(cloned)
    }

    /// Deletes custom post profile `id` strictly inside caller-supplied `config_dir`.
    /// Built-in IDs are rejected with [`PostError::BuiltInReadOnly`].
    pub fn delete_post_profile_headless(
        &mut self,
        id: &str,
        config_dir: &Path,
    ) -> Result<(), PostError> {
        delete_user_post_profile_in(id, config_dir)?;
        let profiles = self.gcode_panel.available_profiles_mut();
        profiles.retain(|p| p.is_builtin || !p.id.eq_ignore_ascii_case(id));
        if self.modals.post_profile_inspector.selected_idx >= profiles.len() {
            self.modals.post_profile_inspector.selected_idx = profiles.len().saturating_sub(1);
        }
        self.gcode_panel.invalidate_preview();
        self.logs
            .push(format!("[POST] Deleted custom post profile '{id}'."));
        Ok(())
    }

    /// Measures a single [`MeasureSnapTarget`] through [`MeasureToolState`].
    pub fn measure_single_headless(&self, target: MeasureSnapTarget) -> Option<MeasurementResult> {
        let mut state = MeasureToolState::default();
        state.on_click_target(target);
        state.result
    }

    /// Measures a pair of [`MeasureSnapTarget`]s through [`MeasureToolState`].
    pub fn measure_pair_headless(
        &self,
        a: MeasureSnapTarget,
        b: MeasureSnapTarget,
    ) -> Option<MeasurementResult> {
        let mut state = MeasureToolState::default();
        state.on_click_target(a);
        state.on_click_target(b);
        state.result
    }

    /// Runs Minimum-Radius & Reach analysis for `setup_idx` and `tool`, caching the result on the
    /// app's reach-analysis worker state.
    pub fn run_reach_analysis_headless(
        &mut self,
        setup_idx: usize,
        tool: &Tool,
    ) -> Result<ReachAnalysisResult, CamError> {
        let (cad_doc, cad_rev) = self.effective_cad_arc().ok_or(CamError::EmptyCadDocument)?;
        let setup = self
            .project
            .setups
            .get(setup_idx)
            .ok_or(CamError::EmptyCadDocument)?;
        let rs = setup.resolve_with_sketches(
            &cad_doc,
            &self.project.sketches,
            self.project.display_units,
        )?;
        let key = compute_reach_cache_key(cad_rev, setup, &rs, tool, &self.project.sketches);
        let res = analyze_machinability_reach(&cad_doc, &self.project.sketches, setup, &rs, tool);
        self.workers.reach_cache_key = Some(key);
        self.workers.reach_in_flight_key = None;
        self.workers.reach_result = Some(Arc::new(res.clone()));
        Ok(res)
    }

    /// Validates the active project against loaded CAD geometry, optional `project_dir`, and
    /// optional `machine_override`.
    pub fn validate_active_project_headless(
        &self,
        project_dir: Option<&Path>,
        machine_override: Option<&MachineDefinition>,
    ) -> ProjectValidationReport {
        let dir = project_dir.or_else(|| self.active_project_dir());
        let cad_doc = self.assets.model.as_ref().map(|m| m.doc.as_ref());
        validate_project_with_machine(&self.project, dir, cad_doc, machine_override)
    }

    /// Runs physics-backed Machinability Advisor analysis across the active project.
    pub fn analyze_machinability_headless(
        &self,
        machine: Option<&MachineDefinition>,
    ) -> ProjectMachinabilityReport {
        let fallback_machine;
        let resolved_machine = if let Some(m) = machine {
            m
        } else if let Some(active) = self.active_machine() {
            active
        } else {
            fallback_machine = builtin_generic_machine();
            &fallback_machine
        };
        let cad_doc = self.assets.model.as_ref().map(|m| m.doc.as_ref());
        analyze_project_machinability(&self.project, resolved_machine, cad_doc)
    }

    /// Applies a one-click safe [`MachinabilityFix`] to
    /// `self.project.setups[setup_idx].operations[op_idx]` with atomic Undo and marks affected
    /// operations (plus downstream Rest operations) dirty.
    pub fn apply_machinability_fix_headless(
        &mut self,
        setup_idx: usize,
        op_idx: usize,
        fix: &MachinabilityFix,
    ) -> Result<(), String> {
        let Some(setup) = self.project.setups.get(setup_idx) else {
            return Err(format!("invalid setup index {setup_idx}"));
        };
        let Some(op) = setup.operations.get(op_idx) else {
            return Err(format!(
                "invalid operation index {op_idx} for setup {setup_idx}"
            ));
        };
        let op_name = op.name.clone();
        let fix_desc = fix.label();
        let pre_doc = self.project.clone();
        if !apply_machinability_fix(&mut self.project.setups[setup_idx].operations[op_idx], fix) {
            return Err(format!(
                "machinability fix '{fix_desc}' was not applicable to operation '{op_name}'"
            ));
        }
        self.history
            .record_before_edit("Apply Safe Machinability Fix", None, &pre_doc);
        mark_ops_dirty_with_rest(&mut self.project.setups[setup_idx], &[op_idx]);
        self.logs
            .push(format!("Applied safe fix to '{op_name}': {fix_desc}."));
        self.workers.cached_frame_geo = None;
        Ok(())
    }

    // -------------------------------------------------------------------------
    // 4. Async Pipeline Settlement Pollers & Post Hook
    // -------------------------------------------------------------------------

    /// Read-only access to the app's content-addressed [`ToolpathCache`].
    pub fn toolpath_cache(&self) -> &ToolpathCache {
        &self.toolpath_cache
    }

    /// Mutable access to the app's content-addressed [`ToolpathCache`].
    pub fn toolpath_cache_mut(&mut self) -> &mut ToolpathCache {
        &mut self.toolpath_cache
    }

    /// Read-only access to the active [`SimulationPanelState`].
    pub fn sim_panel(&self) -> &SimulationPanelState {
        &self.sim_panel
    }

    /// Mutable access to the active [`SimulationPanelState`].
    pub fn sim_panel_mut(&mut self) -> &mut SimulationPanelState {
        &mut self.sim_panel
    }

    /// Triggers dirty toolpath generation through the real GUI [`chip_project::JobDispatcher`] and
    /// polls [`Self::poll_background_jobs`] until all worker tasks settle or `timeout` elapses.
    pub fn generate_and_wait_headless(
        &mut self,
        ctx: &egui::Context,
        timeout: Duration,
    ) -> Result<(), String> {
        if self.effective_cad_arc().is_none() {
            return Err(
                "Cannot generate toolpaths: load a STEP model or 2D Sketch first.".to_string(),
            );
        }
        self.overlay_prefs.auto_sim_after_gen = false;
        self.trigger_generate_dirty(None, None);
        let deadline = Instant::now() + timeout;
        while self.workers.dispatcher.is_busy() && Instant::now() < deadline {
            self.poll_background_jobs(ctx);
            std::thread::sleep(Duration::from_millis(2));
        }
        self.poll_background_jobs(ctx);
        if self.workers.dispatcher.is_busy() {
            self.workers.dispatcher.reset();
            return Err(format!(
                "toolpath generation timed out after {} ms",
                timeout.as_millis()
            ));
        }
        Ok(())
    }

    /// Runs single-setup simulation through [`SimulationPanelState::trigger_simulation`], polls
    /// background workers until settled, and returns the completed [`SetupSimulationResult`].
    pub fn simulate_setup_and_wait_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        engine: SimEngineKind,
        resolution: SimResolution,
        verify_config: SimVerificationConfig,
        timeout: Duration,
    ) -> Result<SetupSimulationResult, String> {
        if setup_idx >= self.project.setups.len() {
            return Err(format!("invalid setup index {setup_idx}"));
        }
        let (cad_doc, cad_rev) = self
            .effective_cad_arc()
            .ok_or_else(|| "Cannot simulate: load a STEP model or 2D Sketch first.".to_string())?;
        let proj_dir = self.active_project_dir().map(Path::to_path_buf);

        self.sim_panel.engine = engine;
        self.sim_panel.resolution = resolution;
        self.sim_panel.verify_config = verify_config;
        self.sim_panel.active_result = None;
        self.sim_panel.last_error = None;

        self.sim_panel.trigger_simulation(SimTriggerArgs {
            project: &self.project,
            setup_idx,
            cad_doc,
            cad_revision: cad_rev,
            cache: &self.toolpath_cache,
            project_dir: proj_dir.as_deref(),
            egui_ctx: ctx.clone(),
            logs: &mut self.logs,
        });

        let deadline = Instant::now() + timeout;
        while self.sim_panel.is_busy() && Instant::now() < deadline {
            self.poll_background_jobs(ctx);
            std::thread::sleep(Duration::from_millis(2));
        }
        self.poll_background_jobs(ctx);

        if self.sim_panel.is_busy() {
            let _ = self.sim_panel.cancel_in_flight();
            return Err(format!(
                "simulation for setup {setup_idx} timed out after {} ms",
                timeout.as_millis()
            ));
        }
        if let Some(err) = self.sim_panel.last_error.clone() {
            return Err(err);
        }
        self.sim_panel
            .active_result
            .as_deref()
            .cloned()
            .ok_or_else(|| format!("simulation for setup {setup_idx} produced no result"))
    }

    /// Runs sequential multi-setup simulation (preserving volumetric Tri-Dexel carryover chains)
    /// through [`SimulationPanelState::trigger_simulate_all_setups`] and waits until settled.
    pub fn simulate_all_setups_and_wait_headless(
        &mut self,
        ctx: &egui::Context,
        timeout: Duration,
    ) -> Result<Vec<SetupSimulationResult>, String> {
        let (cad_doc, cad_rev) = self
            .effective_cad_arc()
            .ok_or_else(|| "Cannot simulate: load a STEP model or 2D Sketch first.".to_string())?;
        let proj_dir = self.active_project_dir().map(Path::to_path_buf);

        if self.project.setups.iter().enumerate().any(|(idx, s)| {
            s.carryover_from_setup_id.is_some() || setup_requires_volumetric_sim(&self.project, idx)
        }) {
            self.sim_panel.engine = SimEngineKind::TriDexel;
        }
        self.sim_panel.multi_setup_summary = None;
        self.sim_panel.last_error = None;

        self.sim_panel.trigger_simulate_all_setups(SimTriggerArgs {
            project: &self.project,
            setup_idx: self.selection.active_setup_idx,
            cad_doc,
            cad_revision: cad_rev,
            cache: &self.toolpath_cache,
            project_dir: proj_dir.as_deref(),
            egui_ctx: ctx.clone(),
            logs: &mut self.logs,
        });

        let deadline = Instant::now() + timeout;
        while self.sim_panel.is_busy() && Instant::now() < deadline {
            self.poll_background_jobs(ctx);
            std::thread::sleep(Duration::from_millis(2));
        }
        self.poll_background_jobs(ctx);

        if self.sim_panel.is_busy() {
            let _ = self.sim_panel.cancel_in_flight();
            return Err(format!(
                "multi-setup simulation timed out after {} ms",
                timeout.as_millis()
            ));
        }
        if let Some(err) = self.sim_panel.last_error.clone() {
            return Err(err);
        }
        let summary = self
            .sim_panel
            .multi_setup_summary
            .as_ref()
            .ok_or_else(|| "multi-setup simulation produced no summary".to_string())?;
        Ok(summary
            .setups
            .iter()
            .map(|entry| entry.result.as_ref().clone())
            .collect())
    }

    /// Extracts `(vertex_count, triangle_count)` from the active [`SimulationPanelState`] preview
    /// stock mesh extractor with the requested `smooth_skinning` toggle.
    pub fn extract_preview_mesh_headless(
        &self,
        smooth_skinning: bool,
    ) -> Result<(usize, usize), String> {
        let mesh = self.sim_panel.extract_preview_mesh(smooth_skinning)?;
        Ok((mesh.vertices.len(), mesh.indices.len() / 3))
    }

    /// Post-processes `setup_idx` through [`crate::panels::gcode_preview::GCodePreviewPanelState`]
    /// using `profile_override` (or the setup's configured `post_profile`), returning typed
    /// [`PostError`] diagnostics while updating the panel's cached G-code preview.
    pub fn post_setup_headless(
        &mut self,
        setup_idx: usize,
        profile_override: Option<&PostProfile>,
        file_stem: &str,
    ) -> Result<Vec<PostOutputFile>, PostError> {
        let (cad_doc, cad_rev) =
            self.effective_cad_arc()
                .ok_or_else(|| PostError::NoOperations {
                    setup_name: self
                        .project
                        .setups
                        .get(setup_idx)
                        .map_or_else(|| format!("setup #{setup_idx}"), |s| s.name.clone()),
                })?;
        let proj_path = self.virtual_project_file_path();
        self.gcode_panel.post_setup_headless(
            &self.project,
            setup_idx,
            cad_doc.as_ref(),
            cad_rev,
            &self.toolpath_cache,
            proj_path.as_deref(),
            profile_override,
            file_stem,
        )
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::time::Duration;

    use chip_cad::{MeasureSnapTarget, MeshUnitKind, ModelTransform};
    use chip_cam::{
        BoxAnchor27, FixtureBody, MachinabilityFix, Operation, OperationKind, RotaryConfig,
        SharedAvoidRegion, StockConfig, WcsConfig, WcsOriginMode,
    };
    use chip_demos::build_pure2d_router_panel_demo_project;
    use chip_fixtures::{
        sample_badge_logo_svg, sample_machined_plate_step, sample_revised_part_pair_step,
        sample_router_panel_dxf, sample_sculpted_dome_stl_bytes,
    };
    use chip_machines::MachineStorageError;
    use chip_math::{DVec3, ParamLength};
    use chip_post::PostError;
    use chip_project::{
        BundleError, FlipJigConfig, ModelEntry, ProjectIoError, SoftJawConfig,
        create_private_temp_extract_dir,
    };
    use chip_sim::{SimEngineKind, SimResolution, SimVerificationConfig};
    use chip_sketch::{DxfImportOptions, SvgImportOptions};

    use crate::app::ChipCutterApp;

    struct CleanupDir(std::path::PathBuf);
    impl Drop for CleanupDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn headless_generate_simulate_preview_mesh_and_post_pipeline() {
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless(&ctx);
        let pure2d = build_pure2d_router_panel_demo_project(None, &app.global_tools.tools);
        app.project = pure2d;

        // Resolve active setup via frame cache
        let resolved = app
            .resolve_active_setup_headless()
            .expect("pure-2D setup should resolve");
        assert!(resolved.stock.aabb_wcs().is_valid());

        // Generate through JobDispatcher & settle
        app.generate_and_wait_headless(&ctx, Duration::from_secs(30))
            .expect("headless toolpath generation should settle");
        assert!(
            app.toolpath_cache()
                .get_for_operation(app.project(), 0, 0, 0)
                .is_some(),
            "toolpath cache should contain generated operations"
        );

        // Simulate through SimulationPanelState & settle
        let sim = app
            .simulate_setup_and_wait_headless(
                &ctx,
                0,
                SimEngineKind::Heightmap,
                SimResolution::Standard,
                SimVerificationConfig::default(),
                Duration::from_secs(30),
            )
            .expect("headless simulation should succeed");
        assert!(sim.removed_volume_mm3 > 0.0);

        // Preview mesh extraction (smooth and flat)
        let (v_smooth, t_smooth) = app
            .extract_preview_mesh_headless(true)
            .expect("smooth preview mesh should extract");
        let (v_flat, t_flat) = app
            .extract_preview_mesh_headless(false)
            .expect("flat preview mesh should extract");
        assert!(v_smooth > 0 && t_smooth > 0);
        assert!(v_flat > 0 && t_flat > 0);

        // Post-process active setup via GCodePreviewPanelState
        let files = app
            .post_setup_headless(0, None, "headless_panel")
            .expect("post_setup_headless should emit G-code");
        assert!(!files.is_empty());
        assert!(files.iter().all(|f| f.line_count > 5));

        // Multi-setup settlement poller returns one result per setup
        let all_sims = app
            .simulate_all_setups_and_wait_headless(&ctx, Duration::from_secs(30))
            .expect("simulate_all_setups_and_wait_headless should succeed");
        assert_eq!(all_sims.len(), app.project().setups.len());
    }

    #[test]
    fn headless_open_project_error_paths_save_and_chipz_roundtrip() {
        let tmp = CleanupDir(
            create_private_temp_extract_dir("chipcutter_m104a_proj_io")
                .expect("create private temp dir"),
        );
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless(&ctx);

        // Missing file -> ProjectIoError::Io
        let missing = tmp.0.join("does_not_exist.chip.toml");
        assert!(matches!(
            app.open_project_headless(&missing),
            Err(ProjectIoError::Io { .. })
        ));

        // Corrupt TOML -> ProjectIoError::TomlParse
        let corrupt = tmp.0.join("corrupt.chip.toml");
        std::fs::write(&corrupt, "schema_version = [not valid toml").unwrap();
        assert!(matches!(
            app.open_project_headless(&corrupt),
            Err(ProjectIoError::TomlParse(_))
        ));

        // Future schema version -> ProjectIoError::UnsupportedSchema
        let future = tmp.0.join("future.chip.toml");
        std::fs::write(&future, "schema_version = 999\nproject_name = \"Future\"\n").unwrap();
        assert!(matches!(
            app.open_project_headless(&future),
            Err(ProjectIoError::UnsupportedSchema { found: 999, .. })
        ));

        // Valid save + open + .chipz export & open roundtrip
        let step_path = tmp.0.join("plate.step");
        std::fs::write(&step_path, sample_machined_plate_step().unwrap()).unwrap();
        let doc = app
            .import_step_headless(&step_path)
            .expect("STEP import should succeed");
        assert!(!doc.faces.is_empty());

        let proj_path = tmp.0.join("job.chip.toml");
        app.save_project_headless(&proj_path)
            .expect("save_project_headless should succeed");
        assert!(!app.has_unsaved_changes());

        let reopened = app
            .open_project_headless(&proj_path)
            .expect("open_project_headless should succeed");
        assert_eq!(reopened.models.len(), 1);
        assert!(app.effective_cad_doc_and_rev().is_some());

        // Export & unpack .chipz bundle
        let bundle_path = tmp.0.join("job.chipz");
        app.export_chipz_headless(&bundle_path, false)
            .expect("export_chipz_headless should succeed");
        assert!(bundle_path.is_file());

        let extract_dir = tmp.0.join("unpacked");
        let unpacked = app
            .open_chipz_headless(&bundle_path, &extract_dir)
            .expect("open_chipz_headless should succeed");
        assert_eq!(unpacked.models.len(), 1);
        assert!(extract_dir.join("project.chip.toml").is_file());

        // External asset path blocked when allow_external_assets == false
        app.project_mut().models[0].path = "../outside_asset.step".to_string();
        let blocked_out = tmp.0.join("blocked.chipz");
        assert!(matches!(
            app.export_chipz_headless(&blocked_out, false),
            Err(BundleError::ExternalAssetBlocked { .. })
        ));
    }

    #[test]
    fn headless_dxf_svg_sketch_construction_keepouts_and_measure() {
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless(&ctx);

        // DXF import via VectorImportModalState
        let dxf_rep = app
            .import_dxf_headless(&sample_router_panel_dxf(), DxfImportOptions::default())
            .expect("DXF import should succeed");
        assert!(!dxf_rep.sketch.entities.is_empty());
        assert_eq!(app.project().sketches.len(), 1);

        // Toggle construction flag on first entity
        app.set_sketch_entity_construction_headless(0, 0, true)
            .expect("setting construction flag should succeed");
        assert!(app.project().sketches[0].entities[0].is_construction);

        // SVG import via VectorImportModalState
        let svg_rep = app
            .import_svg_headless(
                sample_badge_logo_svg().as_bytes(),
                SvgImportOptions::default(),
            )
            .expect("SVG import should succeed");
        assert!(!svg_rep.sketch.entities.is_empty());
        assert_eq!(app.project().sketches.len(), 2);
        assert_ne!(app.project().sketches[0].id, app.project().sketches[1].id);

        // Invalid SVG returns Err
        assert!(
            app.import_svg_headless(b"not svg at all", SvgImportOptions::default())
                .is_err()
        );

        // Shared keep-out & linking
        let keepout = SharedAvoidRegion::new("clamp_zone", "Front Clamp");
        app.add_shared_keepout_headless(keepout);
        app.add_operation(OperationKind::Contour2D);
        app.link_shared_keepout_headless(0, 0, "clamp_zone")
            .expect("linking shared keep-out should succeed");
        // Idempotent second link should not duplicate
        app.link_shared_keepout_headless(0, 0, "clamp_zone")
            .expect("idempotent link should succeed");
        assert_eq!(
            app.project().setups[0].operations[0]
                .avoid
                .shared_region_ids,
            vec!["clamp_zone".to_string()]
        );

        // Measurement single & pair
        let a = MeasureSnapTarget::BRepVertex {
            pos_wcs: DVec3::new(0.0, 0.0, 0.0),
        };
        let b = MeasureSnapTarget::BRepVertex {
            pos_wcs: DVec3::new(30.0, 40.0, 0.0),
        };
        assert!(app.measure_single_headless(a.clone()).is_some());
        let pair = app
            .measure_pair_headless(a, b)
            .expect("pair measurement should return result");
        match pair {
            chip_cad::MeasurementResult::PointToPoint { distance_3d_mm, .. } => {
                assert!((distance_3d_mm - 50.0).abs() < 1e-6);
            }
            other => panic!("expected PointToPoint measurement, got {other:?}"),
        }
    }

    #[test]
    fn headless_step_rebind_mesh_transform_wizards_and_reach() {
        let tmp = CleanupDir(
            create_private_temp_extract_dir("chipcutter_m104a_cad")
                .expect("create private temp dir"),
        );
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless(&ctx);
        for t in app.global_tools.tools.clone() {
            app.project.ensure_tool_embedded(&t);
        }

        // STEP v1 -> associative reload/rebind to v2
        let (v1_bytes, v2_bytes) = sample_revised_part_pair_step().unwrap();
        let v1_path = tmp.0.join("part_v1.step");
        let v2_path = tmp.0.join("part_v2.step");
        std::fs::write(&v1_path, &v1_bytes).unwrap();
        std::fs::write(&v2_path, &v2_bytes).unwrap();
        app.import_step_headless(&v1_path)
            .expect("import v1 STEP should succeed");
        let report = app
            .replace_step_with_rebind_headless(&v2_path)
            .expect("associative rebind to v2 should succeed");
        assert_eq!(report.needs_repick_count, 0);

        // Setup stock, WCS, rotary, fixture, and fixture model hooks
        app.set_setup_stock_headless(
            0,
            StockConfig::RelativeBox {
                side_pos_x: ParamLength::from_mm(5.0),
                side_neg_x: ParamLength::from_mm(5.0),
                side_pos_y: ParamLength::from_mm(5.0),
                side_neg_y: ParamLength::from_mm(5.0),
                symmetric_xy: true,
                top_offset_z: ParamLength::from_mm(1.0),
                bottom_offset_z: ParamLength::from_mm(2.0),
                sheet_thickness_z: ParamLength::from_mm(12.0),
                round_increment_mm: None,
            },
        )
        .expect("set stock");
        app.set_setup_wcs_headless(
            0,
            WcsConfig {
                origin: WcsOriginMode::StockBoxPoint {
                    anchor: BoxAnchor27::TOP_CENTER,
                },
                ..WcsConfig::default()
            },
        )
        .expect("set wcs");
        app.set_setup_rotary_headless(0, RotaryConfig::default())
            .expect("set rotary");
        app.add_fixture_headless(0, FixtureBody::default_vise("vise_1", "Test Vise"))
            .expect("add fixture");

        // Flip-jig & soft-jaw wizards
        let flip_plan = app
            .run_flip_jig_wizard_headless(FlipJigConfig::default())
            .expect("flip-jig wizard should succeed");
        assert_eq!(flip_plan.pin_centers_setup1_wcs.len(), 2);

        let soft_jaw_plan = app
            .run_soft_jaw_wizard_headless(SoftJawConfig::default())
            .expect("soft-jaw wizard should succeed");
        assert!(soft_jaw_plan.fixed_jaw_triangle_count > 0);
        assert!(soft_jaw_plan.movable_jaw_triangle_count > 0);

        // Reach analysis
        let tool = app.global_tools.tools[0].clone();
        let reach = app
            .run_reach_analysis_headless(0, &tool)
            .expect("reach analysis should succeed");
        assert!(reach.tool_diameter_mm > 0.0);

        // Mesh import + non-destructive transform
        let stl_path = tmp.0.join("dome.stl");
        std::fs::write(&stl_path, sample_sculpted_dome_stl_bytes()).unwrap();
        let raw_mesh = app
            .import_mesh_headless(&stl_path, Some(MeshUnitKind::Millimeter))
            .expect("STL mesh import should succeed");
        let raw_sz = raw_mesh.aabb_mm.size();
        let transformed = app
            .apply_model_transform_headless(
                0,
                ModelTransform {
                    translate_mm: [10.0, 0.0, 0.0],
                    rotate_deg: [0.0, 0.0, 0.0],
                    scale: [2.0, 2.0, 2.0],
                },
            )
            .expect("model transform should succeed");
        let xf_sz = transformed.aabb_mm.size();
        assert!((xf_sz.x - raw_sz.x * 2.0).abs() < 1e-3);

        // Register a fixture model entry
        let fix_entry = ModelEntry::new_fixture(
            "fixture_dome".to_string(),
            stl_path.display().to_string(),
            String::new(),
        );
        app.add_fixture_model_headless(fix_entry)
            .expect("add fixture model entry");
        assert!(app.assets.fixture_models.contains_key("fixture_dome"));
    }

    #[test]
    fn headless_machine_and_post_cloning_enforces_builtin_readonly_and_isolates_config_dir() {
        let tmp = CleanupDir(
            create_private_temp_extract_dir("chipcutter_m104a_profiles")
                .expect("create private temp dir"),
        );
        let machines_dir = tmp.0.join("machines");
        let posts_dir = tmp.0.join("posts");
        std::fs::create_dir_all(&machines_dir).unwrap();
        std::fs::create_dir_all(&posts_dir).unwrap();

        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless(&ctx);
        assert!(
            app.session.suppress_prefs_save,
            "new_headless must suppress writing prefs.toml to $HOME"
        );

        // Built-in machine protection: cannot clone onto reserved built-in ID or delete built-in
        assert!(matches!(
            app.clone_machine_headless("generic", "generic", "Overwrite", &machines_dir),
            Err(MachineStorageError::BuiltInReadOnly { .. })
        ));
        assert!(matches!(
            app.delete_machine_headless("generic", &machines_dir),
            Err(MachineStorageError::BuiltInReadOnly { .. })
        ));

        // Valid machine clone + delete strictly inside isolated `machines_dir`
        let cloned_m = app
            .clone_machine_headless("generic", "headless-mill", "Headless Mill", &machines_dir)
            .expect("clone_machine_headless should succeed");
        assert!(!cloned_m.is_builtin);
        assert!(machines_dir.join("headless-mill.machine.toml").is_file());
        app.delete_machine_headless("headless-mill", &machines_dir)
            .expect("delete_machine_headless should succeed");
        assert!(!machines_dir.join("headless-mill.machine.toml").exists());

        // Built-in post protection: cannot clone onto reserved built-in ID or delete built-in
        assert!(matches!(
            app.clone_post_profile_headless("grbl", "grbl", "Overwrite", &posts_dir),
            Err(PostError::BuiltInReadOnly { .. })
        ));
        assert!(matches!(
            app.delete_post_profile_headless("grbl", &posts_dir),
            Err(PostError::BuiltInReadOnly { .. })
        ));

        // Valid post clone + delete strictly inside isolated `posts_dir`
        let cloned_p = app
            .clone_post_profile_headless("grbl", "headless_grbl", "Headless GRBL", &posts_dir)
            .expect("clone_post_profile_headless should succeed");
        assert!(!cloned_p.is_builtin);
        assert!(posts_dir.join("headless_grbl.post.toml").is_file());
        app.delete_post_profile_headless("headless_grbl", &posts_dir)
            .expect("delete_post_profile_headless should succeed");
        assert!(!posts_dir.join("headless_grbl.post.toml").exists());
    }

    #[test]
    fn headless_fusion_import_validation_machinability_and_zero_home_mutation() {
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless(&ctx);
        assert!(app.session.suppress_prefs_save);

        // Snapshot prefs.toml mtime/existence if present in $HOME before running headless ops
        let prefs_path = crate::prefs::default_prefs_path();
        let prefs_before = prefs_path
            .as_deref()
            .and_then(|p| std::fs::metadata(p).ok())
            .and_then(|m| m.modified().ok());

        // Trigger preference sync & recent-file recording (must NOT mutate $HOME prefs.toml)
        app.theme = crate::theme::AppTheme::Light;
        app.record_recent_file(std::path::Path::new("/tmp/headless_probe.chip.toml"));
        app.sync_and_save_prefs_if_changed(false);

        // Import Fusion 360 JSON tool library headlessly
        let fusion_json = r#"{
            "data": [{
                "type": "flat end mill",
                "unit": "millimeters",
                "description": "6mm 3FL Alu",
                "geometry": { "DC": 6.0, "LCF": 18.0, "OAL": 50.0, "LB": 24.0, "NOF": 3 },
                "post-process": { "number": 11 },
                "start-values": {
                    "presets": [{
                        "name": "6061 Rough",
                        "n": 18000,
                        "v_f": 1800,
                        "stepdown": 3.0,
                        "stepover": 1.5
                    }]
                }
            }]
        }"#;
        let rep = app
            .import_fusion_tools_headless("json", fusion_json.as_bytes(), "Headless Fusion")
            .expect("Fusion tool import should succeed");
        assert_eq!(rep.imported_tool_count, 1);
        assert_eq!(rep.imported_preset_count, 1);

        // Validation & machinability advisor + one-click fix
        let tool = app.global_tools.tools[0].clone();
        app.project.ensure_tool_embedded(&tool);
        let mut op = Operation::new("op_adv", "Advisor Test Op", OperationKind::Facing);
        op.tool_id = Some(tool.id.clone());
        op.feed_overrides.spindle_rpm = Some(999_999.0);
        app.project.setups[0].operations.push(op);

        let val_report = app.validate_active_project_headless(None, None);
        assert!(val_report.error_count() + val_report.warning_count() > 0);

        let adv_report = app.analyze_machinability_headless(None);
        assert_eq!(adv_report.setups.len(), 1);

        app.apply_machinability_fix_headless(
            0,
            0,
            &MachinabilityFix::SetCuttingFeed { feed_mm_min: 600.0 },
        )
        .expect("applying safe machinability fix should succeed");
        assert_eq!(
            app.project().setups[0].operations[0]
                .feed_overrides
                .cutting_feed_mm_min,
            Some(600.0)
        );

        let prefs_after = prefs_path
            .as_deref()
            .and_then(|p| std::fs::metadata(p).ok())
            .and_then(|m| m.modified().ok());
        assert_eq!(
            prefs_before, prefs_after,
            "headless operations must never create or modify $HOME prefs.toml"
        );
    }
}
