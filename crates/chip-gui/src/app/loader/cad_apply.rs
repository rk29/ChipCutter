use std::{path::Path, sync::Arc};

use chip_cad::{CadDocument, CadPicker, TopologyGraph};
use chip_demos::{SampleBuildContext, SampleFocusHint};
use chip_project::{
    CommandOutcome, ModelEntry, OperationReloadOutcome, ProjectCommand, ProjectDocument,
    QueryContext, format_builtin_sample_uri, portable_model_path,
};

use crate::{
    app::{ChipCutterApp, LoadedModelState, tabs::TabId},
    panels::{InspectorFocus, OperationTab, SetupTab},
};

use super::{LoadPurpose, LoadedPayload};

impl ChipCutterApp {
    pub(crate) fn apply_loaded_cad_payload(&mut self, payload: LoadedPayload, elapsed_ms: u128) {
        let tab_id = self.ensure_active_tab();
        self.apply_loaded_cad_payload_to_tab(tab_id, payload, elapsed_ms);
    }

    pub(crate) fn apply_loaded_cad_payload_to_tab(
        &mut self,
        tab_id: TabId,
        payload: LoadedPayload,
        elapsed_ms: u128,
    ) {
        if self.tab_manager.tab_by_id(tab_id).is_none() {
            return;
        }
        let LoadedPayload {
            doc,
            picker,
            topo,
            raw_step_bytes,
            source_path,
            unit_override,
            initial_transform,
            sha256_hex,
            purpose,
            pre_seeded_project,
        } = payload;
        let size = doc.aabb_mm.size();
        if let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) {
            if let Some(mesh) = doc.meshes.first() {
                tab.logs.push(format!(
                    "Loaded {} '{}' [{}] in {} ms - {} triangles, {} vertices, {} (X={:.2} Y={:.2} Z={:.2} mm).",
                    mesh.format.label(),
                    doc.source_name,
                    mesh.applied_unit.label(),
                    elapsed_ms,
                    mesh.diagnostics.valid_triangle_count,
                    mesh.diagnostics.welded_vertex_count,
                    if mesh.diagnostics.is_watertight {
                        "Watertight"
                    } else {
                        "Open/Non-Manifold"
                    },
                    size.x,
                    size.y,
                    size.z,
                ));
            } else {
                tab.logs.push(format!(
                    "Loaded '{}' [{}] in {} ms - {} faces, {} loops, {} edges (X={:.2} Y={:.2} Z={:.2} mm).",
                    doc.source_name,
                    doc.detected_unit.label(),
                    elapsed_ms,
                    doc.faces.len(),
                    doc.loops.len(),
                    doc.edges.len(),
                    size.x,
                    size.y,
                    size.z,
                ));
            }

            if let Some(diag) = &doc.load_diagnostics {
                if diag.effective_chord_tol_mm > diag.requested_chord_tol_mm + 1e-6 {
                    tab.logs.push(format!(
                        "INFO: Large STEP assembly ({} faces) - scaled viewport tessellation chord tolerance from {:.3} mm to {:.3} mm for memory/speed balance (exact f64 B-Rep analytic geometry unaffected).",
                        diag.total_step_faces,
                        diag.requested_chord_tol_mm,
                        diag.effective_chord_tol_mm,
                    ));
                }
                if diag.refused_step_entities > 0
                    || diag.topology_loss_count > 0
                    || diag.dropped_tessellation_faces > 0
                {
                    let mut parts = Vec::new();
                    if diag.refused_step_entities > 0 {
                        parts.push(format!(
                            "{} refused STEP entities",
                            diag.refused_step_entities
                        ));
                    }
                    if diag.topology_loss_count > 0 {
                        parts.push(format!(
                            "{} unresolved/lost topology items",
                            diag.topology_loss_count
                        ));
                    }
                    if diag.dropped_tessellation_faces > 0 {
                        parts.push(format!(
                            "{} unmeshed faces",
                            diag.dropped_tessellation_faces
                        ));
                    }
                    tab.logs.push(format!(
                        "WARN: STEP load diagnostics for '{}': {} (run with RUST_LOG=monstertruck_meshing=warn for per-face diagnostics).",
                        doc.source_name,
                        parts.join(", "),
                    ));
                }
            }

            tab.workers.dispatcher.reset();
            tab.session.external_step_modified = false;
        }

        let was_model_empty = self
            .tab_manager
            .tab_by_id(tab_id)
            .is_some_and(|t| t.assets.model.is_none());
        let mut fit_camera = true;
        let mut reset_isometric_camera = true;
        let mut auto_generate_and_sim = false;
        let mut target_model_id: Option<String> = None;
        let mut clear_other_parts = false;

        match purpose {
            LoadPurpose::SeedBlankSample(sample_id) => {
                clear_other_parts = true;
                self.prepare_tab_for_project_replacement(tab_id, None, None);
                let mut boot_doc = ProjectDocument::new("Untitled Job");
                boot_doc.display_units = self.session.prefs.default_units;
                let spec = sample_id.spec();
                boot_doc.models = vec![ModelEntry {
                    id: "model_1".to_string(),
                    path: format_builtin_sample_uri(spec.canonical_slug, spec.default_filename),
                    sha256: sha256_hex.clone(),
                    role: Default::default(),
                    unit_override,
                    transform: chip_cad::ModelTransform::IDENTITY,
                }];
                let final_doc = if self.session.prefs.default_machine_id
                    != chip_machines::DEFAULT_MACHINE_ID
                    && let Some(m) = self
                        .machines
                        .iter()
                        .find(|m| {
                            m.id.eq_ignore_ascii_case(&self.session.prefs.default_machine_id)
                        })
                        .cloned()
                {
                    let mut boot_session = chip_project::ProjectSession::new(boot_doc);
                    let _ = boot_session.execute(
                        chip_project::ProjectCommand::UpdateProjectProperties {
                            name: None,
                            display_units: None,
                            workpiece_material: None,
                            machine_id: Some(m.id.clone()),
                            machine_definition: Some(Box::new(m)),
                            sync_setups: true,
                            apply_matching_presets: false,
                            undo_label: None,
                            undo_coalesce_key: None,
                        },
                    );
                    boot_session.doc().clone()
                } else {
                    boot_doc
                };
                if let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) {
                    tab.session.project_file_path = None;
                    tab.session.canonical_source_path = None;
                    tab.doc_session.replace_document(final_doc);
                }
                if self.tab_manager.active_tab_id() == Some(tab_id) {
                    self.sync_active_machine_tools();
                }
            }
            LoadPurpose::SeedSample(sample_id) => {
                clear_other_parts = true;
                let spec = sample_id.spec();
                self.prepare_tab_for_project_replacement(tab_id, None, None);
                if let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) {
                    tab.session.project_file_path = None;
                    tab.session.canonical_source_path = None;
                    tab.doc_session
                        .replace_document(ProjectDocument::new(spec.canonical_slug));
                }
                if self.tab_manager.active_tab_id() == Some(tab_id) {
                    self.sync_active_machine_tools();
                }
                let seed_tools = self.active_machine_preferred_tools();
                let built = sample_id.build_project(&SampleBuildContext {
                    doc: Some(&doc),
                    topo: Some(&topo),
                    asset_path: None,
                    sha256_hex: &sha256_hex,
                    available_tools: &seed_tools,
                    empty_project: false,
                });
                let fixture_assets = sample_id.generate_fixture_assets().ok();
                if let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) {
                    match built {
                        Ok(proj) => tab.doc_session.replace_document(proj),
                        Err(err) => {
                            tab.logs.push(format!(
                                "Failed to seed sample '{}': {err}",
                                spec.canonical_slug
                            ));
                        }
                    }
                    if let Some(fixtures) = fixture_assets
                        && !fixtures.is_empty()
                    {
                        for (model_id, filename, bytes) in fixtures {
                            match chip_cad::load_model_bytes_cad_doc(&filename, &bytes, None) {
                                Ok(fix_doc) => {
                                    tab.assets
                                        .fixture_models
                                        .insert(model_id, Arc::new(fix_doc));
                                }
                                Err(err) => {
                                    tab.logs.push(format!(
                                        "WARN: failed to preload bundled fixture '{filename}': {err}"
                                    ));
                                }
                            }
                        }
                        tab.assets.fixture_models_revision = tab.assets.alloc_revision();
                    }
                    if spec.prefer_tridexel_sim {
                        tab.sim_panel.engine = chip_sim::SimEngineKind::TriDexel;
                    }
                    if spec.show_fixtures {
                        tab.highlight.show_fixtures = true;
                    }
                    if spec.hide_27pt_dots {
                        tab.overlay_prefs.show_27pt_dots = false;
                    }
                    let op_count = tab
                        .project()
                        .setups
                        .first()
                        .map_or(0, |s| s.operations.len());
                    match spec.focus_hint {
                        SampleFocusHint::Operation {
                            op_idx,
                            geometry_tab,
                        } if op_idx < op_count => {
                            tab.selection.inspector_focus = InspectorFocus::Operation {
                                setup_idx: 0,
                                op_idx,
                            };
                            tab.selection.op_tab = if geometry_tab {
                                OperationTab::Geometry
                            } else {
                                OperationTab::Passes
                            };
                        }
                        SampleFocusHint::LastOperationPasses if op_count > 0 => {
                            tab.selection.inspector_focus = InspectorFocus::Operation {
                                setup_idx: 0,
                                op_idx: op_count.saturating_sub(1),
                            };
                            tab.selection.op_tab = OperationTab::Passes;
                        }
                        SampleFocusHint::SetupFixtures => {
                            tab.selection.inspector_focus = InspectorFocus::Setup { setup_idx: 0 };
                            tab.selection.setup_tab = SetupTab::Fixtures;
                        }
                        SampleFocusHint::SketchEntity {
                            sketch_idx,
                            entity_idx,
                        } => {
                            tab.selection.inspector_focus = InspectorFocus::Sketch { sketch_idx };
                            tab.selection.selected_sketch_entity_idx = Some(entity_idx);
                        }
                        _ => {
                            if op_count == 0
                                && matches!(
                                    spec.focus_hint,
                                    SampleFocusHint::LastOperationPasses
                                        | SampleFocusHint::Operation { .. }
                                )
                            {
                                tab.selection.inspector_focus =
                                    InspectorFocus::Setup { setup_idx: 0 };
                                tab.selection.setup_tab = SetupTab::Wcs;
                            }
                        }
                    }
                }
                if self.tab_manager.active_tab_id() == Some(tab_id) {
                    self.sync_active_machine_tools();
                }
                auto_generate_and_sim = spec.auto_generate_and_sim;
            }
            LoadPurpose::FreshImport { update_model_entry } => {
                clear_other_parts = update_model_entry;
                if let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) {
                    tab.sim_panel.reset_for_new_project();
                    tab.gcode_panel.invalidate_preview();
                    tab.overlay_prefs.auto_sim_after_gen = false;
                    tab.session.last_reload_banner = None;
                    tab.highlight.preview_tab_marker_wcs = None;
                    let init_xf = initial_transform.unwrap_or(chip_cad::ModelTransform::IDENTITY);
                    if update_model_entry {
                        let stored_path = if let Some(model_path) = &source_path {
                            portable_model_path(
                                tab.session.project_file_path.as_deref(),
                                model_path,
                            )
                        } else {
                            doc.source_name.clone()
                        };
                        let new_part = ModelEntry {
                            id: "model_1".to_string(),
                            path: stored_path,
                            sha256: sha256_hex.clone(),
                            role: chip_project::ModelRole::Part,
                            unit_override,
                            transform: init_xf,
                        };
                        let _ = tab.execute_command(ProjectCommand::ReplacePrimaryPartModel {
                            entry: new_part,
                            record_undo: false,
                            undo_label: None,
                        });
                    } else if tab.project().primary_part_model().is_none() {
                        let explicit_id = tab
                            .project()
                            .model_by_id("model_1")
                            .is_none()
                            .then(|| "model_1".to_string());
                        let _ = tab.execute_command(ProjectCommand::AddModel {
                            entry: ModelEntry {
                                id: "model_1".to_string(),
                                path: doc.source_name.clone(),
                                sha256: sha256_hex.clone(),
                                role: chip_project::ModelRole::Part,
                                unit_override,
                                transform: init_xf,
                            },
                            explicit_id,
                            insert_at: Some(0),
                            upsert: false,
                            record_undo: false,
                            undo_label: None,
                        });
                    }
                }
            }
            LoadPurpose::AddPartModel { explicit_id } => {
                if let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) {
                    let stored_path = if let Some(model_path) = &source_path {
                        portable_model_path(tab.session.project_file_path.as_deref(), model_path)
                    } else {
                        doc.source_name.clone()
                    };
                    let init_xf = initial_transform.unwrap_or(chip_cad::ModelTransform::IDENTITY);
                    if let Ok(CommandOutcome::ModelAdded { model_id, .. }) =
                        tab.execute_command(ProjectCommand::AddModel {
                            entry: ModelEntry {
                                id: String::new(),
                                path: stored_path,
                                sha256: sha256_hex.clone(),
                                role: chip_project::ModelRole::Part,
                                unit_override,
                                transform: init_xf,
                            },
                            explicit_id,
                            insert_at: None,
                            upsert: false,
                            record_undo: true,
                            undo_label: Some("Add Part Model to Project".to_string()),
                        })
                    {
                        target_model_id = Some(model_id);
                    }
                }
                fit_camera = true;
                reset_isometric_camera = was_model_empty;
            }
            LoadPurpose::ReloadMeshUnits => {
                if let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) {
                    tab.sim_panel.reset_for_new_project();
                    tab.gcode_panel.invalidate_preview();
                    tab.overlay_prefs.auto_sim_after_gen = false;
                    tab.highlight.preview_tab_marker_wcs = None;
                }
                fit_camera = true;
                reset_isometric_camera = false;
            }
            LoadPurpose::ReloadRebind {
                update_path,
                model_id,
            } => {
                if let Some(seeded) = pre_seeded_project {
                    self.prepare_tab_for_project_replacement(tab_id, None, None);
                    if let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) {
                        tab.session.project_file_path = None;
                        tab.session.canonical_source_path = None;
                        tab.doc_session.replace_document(seeded);
                    }
                    if self.tab_manager.active_tab_id() == Some(tab_id) {
                        self.sync_active_machine_tools();
                    }
                }
                fit_camera = was_model_empty;
                reset_isometric_camera = was_model_empty;
                if let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) {
                    let target_idx = model_id
                        .as_deref()
                        .and_then(|id| tab.project().models.iter().position(|m| m.id == id))
                        .or_else(|| tab.project().primary_part_model_index())
                        .unwrap_or(0);
                    target_model_id = model_id
                        .or_else(|| tab.project().models.get(target_idx).map(|m| m.id.clone()));
                    let preserved_xf = tab
                        .project()
                        .models
                        .get(target_idx)
                        .map_or(chip_cad::ModelTransform::IDENTITY, |m| m.transform);
                    if preserved_xf.is_identity() {
                        apply_associative_reload_rebind_on_tab(
                            tab,
                            target_idx,
                            &doc,
                            &topo,
                            &sha256_hex,
                            source_path.as_deref(),
                            update_path,
                        );
                    } else {
                        let transformed_for_rebind = doc.transformed(&preserved_xf);
                        let transformed_topo = TopologyGraph::build(&transformed_for_rebind);
                        apply_associative_reload_rebind_on_tab(
                            tab,
                            target_idx,
                            &transformed_for_rebind,
                            &transformed_topo,
                            &sha256_hex,
                            source_path.as_deref(),
                            update_path,
                        );
                    }
                }
            }
        }

        let is_active = self.tab_manager.active_tab_id() == Some(tab_id);
        let auto_rot = self.session.prefs.auto_rotate_indexed_op;
        if let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) {
            let resolved_model_id = target_model_id.unwrap_or_else(|| {
                tab.project()
                    .primary_part_model()
                    .map_or_else(|| "model_1".to_string(), |m| m.id.clone())
            });
            let raw_doc = Arc::new(doc);
            let applied_transform = tab
                .project()
                .model_by_id(&resolved_model_id)
                .map_or(chip_cad::ModelTransform::IDENTITY, |m| m.transform);
            let (final_doc, final_picker, final_topo) = if applied_transform.is_identity() {
                (Arc::clone(&raw_doc), Arc::new(picker), Arc::new(topo))
            } else {
                let td = Arc::new(raw_doc.transformed(&applied_transform));
                let tp = Arc::new(CadPicker::build(&td));
                let tt = Arc::new(TopologyGraph::build(&td));
                (td, tp, tt)
            };

            tab.highlight.hovered = None;
            tab.highlight.selected = None;

            if clear_other_parts {
                tab.assets.clear_parts();
            }
            let rev = tab.assets.alloc_revision();
            let loaded_state = LoadedModelState {
                raw_doc,
                applied_transform,
                applied_unit_override: unit_override,
                doc: final_doc,
                picker: final_picker,
                topo: final_topo,
                raw_step_bytes,
                source_path,
                revision: rev,
            };
            tab.assets
                .insert_part(resolved_model_id.clone(), loaded_state);

            // Load any sibling `ModelRole::Part` entries from disk/builtin URIs if opening a multi-model project.
            let proj_dir = tab.active_project_dir().map(Path::to_path_buf);
            let sibling_entries: Vec<ModelEntry> = tab
                .project()
                .models
                .iter()
                .filter(|m| m.role.is_part() && !tab.assets.part_cads.contains_key(&m.id))
                .cloned()
                .collect();
            for sib in sibling_entries {
                if let Ok(raw_sib_doc) = chip_project::load_raw_model_entry_cad_doc_from_project(
                    proj_dir.as_deref(),
                    &sib,
                ) {
                    let sib_raw_arc = Arc::new(raw_sib_doc);
                    let sib_doc = if sib.transform.is_identity() {
                        Arc::clone(&sib_raw_arc)
                    } else {
                        Arc::new(sib_raw_arc.transformed(&sib.transform))
                    };
                    let sib_picker = Arc::new(CadPicker::build(&sib_doc));
                    let sib_topo = Arc::new(TopologyGraph::build(&sib_doc));
                    let sib_rev = tab.assets.alloc_revision();
                    let sib_path = if chip_project::is_builtin_asset_uri(&sib.path) {
                        None
                    } else {
                        Some(chip_project::resolve_model_path(
                            proj_dir.as_deref(),
                            &sib.path,
                        ))
                    };
                    let sib_bytes = sib_path
                        .as_deref()
                        .and_then(|p| std::fs::read(p).ok())
                        .unwrap_or_default();
                    tab.assets.insert_part(
                        sib.id.clone(),
                        LoadedModelState {
                            raw_doc: sib_raw_arc,
                            applied_transform: sib.transform,
                            applied_unit_override: sib.unit_override,
                            doc: sib_doc,
                            picker: sib_picker,
                            topo: sib_topo,
                            raw_step_bytes: sib_bytes,
                            source_path: sib_path,
                            revision: sib_rev,
                        },
                    );
                }
            }

            tab.assets.sync_active_setup_composed_model(
                tab.doc_session.doc(),
                tab.selection.active_setup_idx,
            );
            tab.workers.cached_frame_geo = None;
            tab.refresh_dependent_expressions();

            // Fit this tab's own isolated camera cleanly even if the user switched tabs while loading.
            if reset_isometric_camera {
                crate::app::viewport_controller::reset_and_fit_tab_isometric_camera(tab, auto_rot);
            } else if fit_camera {
                crate::app::viewport_controller::fit_tab_camera(tab, auto_rot);
            }
        }

        if is_active {
            self.invalidate_viewport_for_tab_change();
        }

        if auto_generate_and_sim {
            let machine_z = self.active_machine().map(|m| m.travel_mm.z_mm);
            if let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) {
                tab.overlay_prefs.auto_sim_after_gen = true;
                tab.assets.sync_active_setup_composed_model(
                    tab.doc_session.doc(),
                    tab.selection.active_setup_idx,
                );
                if let Some((cad_doc, cad_rev)) = tab.effective_cad_arc() {
                    let fix_docs: std::collections::BTreeMap<String, Arc<CadDocument>> = tab
                        .assets
                        .fixture_models
                        .iter()
                        .map(|(k, v)| (k.clone(), Arc::clone(v)))
                        .collect();
                    tab.workers
                        .dispatcher
                        .set_workholding_context(fix_docs, machine_z);
                    let part_cads = tab.assets.part_cad_docs(tab.doc_session.doc());
                    tab.workers
                        .dispatcher
                        .set_part_cads((!part_cads.is_empty()).then_some(part_cads));
                    let _ = tab.doc_session.dispatch_operations(
                        &mut tab.workers.dispatcher,
                        cad_doc,
                        cad_rev,
                        &tab.toolpath_cache,
                        None,
                        None,
                    );
                }
            }
        }
    }
}

fn apply_associative_reload_rebind_on_tab(
    tab: &mut crate::app::tabs::ProjectTab,
    part_idx: usize,
    doc: &CadDocument,
    topo: &TopologyGraph,
    sha256_hex: &str,
    source_path: Option<&Path>,
    update_path: bool,
) {
    let new_rel = if update_path {
        source_path.map(|sp| portable_model_path(tab.session.project_file_path.as_deref(), sp))
    } else {
        None
    };
    let qctx = QueryContext::empty()
        .with_primary_cad(doc)
        .with_reload_topo(topo);
    let Ok(CommandOutcome::ModelCadReloaded { report, .. }) = tab.doc_session.execute_with_context(
        ProjectCommand::ReloadModelCad {
            model_idx: part_idx,
            new_sha256: sha256_hex.to_string(),
            new_stored_path: new_rel,
            allow_needs_repick: true,
            undo_label: Some("Reload STEP Model".to_string()),
        },
        &qctx,
    ) else {
        return;
    };
    let summary = report.summary_line();
    let has_warn = report.needs_repick_count > 0 || !report.setup_wcs_warnings.is_empty();
    tab.logs.push(summary.clone());
    for w in &report.setup_wcs_warnings {
        tab.logs.push(format!("  [WCS WARN] {w}"));
    }
    let mut first_repick: Option<(usize, usize)> = None;
    for out in &report.operation_outcomes {
        match out {
            OperationReloadOutcome::ReboundDirty {
                setup_name,
                op_name,
                updated_indices,
                ..
            } => {
                tab.logs.push(format!(
                    "  [REBOUND ] {setup_name} -> {op_name} ({updated_indices} topology update(s))"
                ));
            }
            OperationReloadOutcome::NeedsRepick {
                setup_name,
                op_id,
                op_name,
                reason,
            } => {
                tab.logs
                    .push(format!("  [REPICK! ] {setup_name} -> {op_name}: {reason}"));
                if first_repick.is_none() {
                    for (si, s) in tab.project().setups.iter().enumerate() {
                        if let Some(oi) = s.operations.iter().position(|op| &op.id == op_id) {
                            first_repick = Some((si, oi));
                            break;
                        }
                    }
                }
            }
            OperationReloadOutcome::SuppressedSkipped { .. } => {}
        }
    }
    if let Some((si, oi)) = first_repick {
        tab.selection.active_setup_idx = si;
        tab.selection.inspector_focus = InspectorFocus::Operation {
            setup_idx: si,
            op_idx: oi,
        };
        tab.selection.op_tab = OperationTab::Geometry;
    }
    tab.sim_panel.reset_for_new_project();
    tab.gcode_panel.invalidate_preview();
    tab.overlay_prefs.auto_sim_after_gen = false;
    tab.session.last_reload_banner = Some((summary, has_warn));
    tab.session.last_reload_report = Some(report);
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_cad::StepLoadDiagnostics;

    use super::*;

    fn make_payload(source_name: &str, diag: Option<StepLoadDiagnostics>) -> LoadedPayload {
        let mut doc = CadDocument::empty();
        doc.source_name = source_name.to_string();
        doc.load_diagnostics = diag;
        let picker = CadPicker::build(&doc);
        let topo = TopologyGraph::build(&doc);
        LoadedPayload {
            doc,
            picker,
            topo,
            raw_step_bytes: Vec::new(),
            source_path: None,
            unit_override: None,
            initial_transform: None,
            sha256_hex: "0".repeat(64),
            purpose: LoadPurpose::FreshImport {
                update_model_entry: true,
            },
            pre_seeded_project: None,
        }
    }

    #[test]
    fn apply_loaded_cad_payload_logs_concise_step_diagnostics_info_and_warn() {
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless_for_test(&ctx);

        // 1. Clean normal STEP part -> no INFO/WARN diagnostic entries
        app.active_tab_mut().unwrap().logs.clear();
        app.apply_loaded_cad_payload(
            make_payload(
                "clean_part.step",
                Some(StepLoadDiagnostics {
                    requested_chord_tol_mm: 0.02,
                    effective_chord_tol_mm: 0.02,
                    total_step_faces: 48,
                    refused_step_entities: 0,
                    topology_loss_count: 0,
                    dropped_tessellation_faces: 0,
                }),
            ),
            12,
        );
        let logs = &app.active_tab().unwrap().logs;
        assert!(
            !logs.iter().any(|l| l.starts_with("INFO:")),
            "clean small STEP part should not emit adaptive tolerance INFO: {logs:?}"
        );
        assert!(
            !logs.iter().any(|l| l.starts_with("WARN:")),
            "clean STEP part should not emit WARN diagnostics: {logs:?}"
        );

        // 2. Large STEP assembly with scaled tolerance + partial diagnostics -> concise INFO + WARN
        app.active_tab_mut().unwrap().logs.clear();
        app.apply_loaded_cad_payload(
            make_payload(
                "huge_assembly.step",
                Some(StepLoadDiagnostics {
                    requested_chord_tol_mm: 0.02,
                    effective_chord_tol_mm: 0.367,
                    total_step_faces: 135_000,
                    refused_step_entities: 4,
                    topology_loss_count: 2,
                    dropped_tessellation_faces: 7,
                }),
            ),
            4200,
        );
        let logs = &app.active_tab().unwrap().logs;
        let info_lines: Vec<&String> = logs.iter().filter(|l| l.starts_with("INFO:")).collect();
        assert_eq!(info_lines.len(), 1);
        assert!(info_lines[0].contains("135000 faces"));
        assert!(info_lines[0].contains("0.020 mm to 0.367 mm"));
        assert!(info_lines[0].contains("exact f64 B-Rep analytic geometry unaffected"));

        let warn_lines: Vec<&String> = logs.iter().filter(|l| l.starts_with("WARN:")).collect();
        assert_eq!(warn_lines.len(), 1);
        assert!(warn_lines[0].contains("4 refused STEP entities"));
        assert!(warn_lines[0].contains("2 unresolved/lost topology items"));
        assert!(warn_lines[0].contains("7 unmeshed faces"));
        assert!(warn_lines[0].contains("RUST_LOG=monstertruck_meshing=warn"));
    }
}
