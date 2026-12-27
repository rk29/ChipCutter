//! Headless setup, operation, undo, and 2D sketch hooks on [`ChipCutterApp`].

use chip_cam::{
    CamError, FixtureBody, GeometrySelectionItem, HeightReference, Operation, OperationStatus,
    ResolvedSetup, RotaryConfig, Setup, SetupPartPlacement, SharedAvoidRegion, StockConfig,
    StrategyParams, WcsConfig, extract_selection_features_with_sketches,
};
use chip_math::{ArcPolyline2D, ParamLength};
use chip_project::{CommandError, CommandOutcome, ProjectCommand, SketchEntityInsert};
use chip_sketch::{
    SketchEntity, SketchEntityEntry, SketchFontSource, SketchLayer, SketchTextSpec,
    validate_ttf_font_bytes,
};

use crate::{app::ChipCutterApp, panels::InspectorFocus};

impl ChipCutterApp {
    fn find_setup_op_idx(&self, setup_idx: usize, op_id: &str) -> Result<usize, String> {
        let setup = self.setup_checked(setup_idx)?;
        setup
            .operations
            .iter()
            .position(|o| o.id == op_id)
            .ok_or_else(|| format!("unknown operation '{op_id}' in setup {setup_idx}"))
    }

    /// Refreshes the GUI frame-geometry cache (`ensure_frame_geo_cached`) and resolves the active
    /// setup against the loaded CAD document and sketches, returning typed [`CamError`] on failure.
    pub fn resolve_active_setup_headless(&mut self) -> Result<ResolvedSetup, CamError> {
        let _ = self.ensure_frame_geo_cached();
        let (doc, _) = self.effective_cad_arc().ok_or(CamError::EmptyCadDocument)?;
        let tab = self
            .tab_manager
            .active_tab()
            .ok_or(CamError::EmptyCadDocument)?;
        let setup = tab
            .project()
            .setups
            .get(tab.selection.active_setup_idx)
            .ok_or(CamError::EmptyCadDocument)?;
        setup.resolve_with_sketches(&doc, &tab.project().sketches, tab.project().display_units)
    }

    /// Updates `stock` on `self.project.setups[setup_idx]` with atomic Undo and invalidates
    /// dependent operation/carryover/preview caches.
    pub fn set_setup_stock_headless(
        &mut self,
        setup_idx: usize,
        stock: StockConfig,
    ) -> Result<(), String> {
        self.validate_setup_idx(setup_idx)?;
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        tab.execute_command(ProjectCommand::ConfigureSetupStock {
            setup_idx,
            stock: Some(stock),
            stock_transform: None,
        })
        .map_err(|e| e.to_string())?;
        self.invalidate_headless_preview_caches();
        Ok(())
    }

    /// Updates `stock_transform` on `self.project.setups[setup_idx]` with atomic Undo, invalidates
    /// dependent operation/carryover/preview caches, and syncs viewport stock visuals.
    pub fn set_setup_stock_transform_headless(
        &mut self,
        setup_idx: usize,
        stock_transform: chip_cam::StockTransform,
    ) -> Result<(), String> {
        self.validate_setup_idx(setup_idx)?;
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        tab.execute_command(ProjectCommand::ConfigureSetupStock {
            setup_idx,
            stock: None,
            stock_transform: Some(stock_transform),
        })
        .map_err(|e| e.to_string())?;
        self.invalidate_headless_preview_caches();
        self.sync_viewport_scene_state();
        Ok(())
    }

    /// Updates `wcs` on `self.project.setups[setup_idx]` with atomic Undo and invalidates
    /// dependent operation/carryover/preview caches.
    pub fn set_setup_wcs_headless(
        &mut self,
        setup_idx: usize,
        wcs: WcsConfig,
    ) -> Result<(), String> {
        self.validate_setup_idx(setup_idx)?;
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        tab.execute_command(ProjectCommand::ConfigureSetupWcs {
            setup_idx,
            wcs_slot: None,
            wcs: Some(Box::new(wcs)),
            heights: None,
            emit_probe_datum_macro: None,
        })
        .map_err(|e| e.to_string())?;
        self.invalidate_headless_preview_caches();
        Ok(())
    }

    /// Updates `rotary` configuration on `self.project.setups[setup_idx]` with atomic Undo and
    /// invalidates dependent operation/carryover/preview caches.
    pub fn set_setup_rotary_headless(
        &mut self,
        setup_idx: usize,
        rotary: RotaryConfig,
    ) -> Result<(), String> {
        self.validate_setup_idx(setup_idx)?;
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        tab.execute_command(ProjectCommand::ConfigureSetupRotary { setup_idx, rotary })
            .map_err(|e| e.to_string())?;
        self.invalidate_headless_preview_caches();
        Ok(())
    }

    /// Appends a configured [`Setup`] to the project, returning its index.
    pub fn push_setup_headless(&mut self, setup: Setup) -> usize {
        let idx = {
            let tab = self.ensure_active_tab_mut();
            let name = (!setup.name.trim().is_empty()).then(|| setup.name.clone());
            let explicit_id = (!setup.id.trim().is_empty()
                && tab.project().setups.iter().all(|s| s.id != setup.id))
            .then(|| setup.id.clone());
            let post_profile =
                (!setup.post_profile.trim().is_empty()).then(|| setup.post_profile.clone());
            let idx = match tab.doc_session.execute(ProjectCommand::AddSetup {
                name,
                work_offset: Some(setup.wcs_slot),
                explicit_id,
                post_profile,
            }) {
                Ok(CommandOutcome::SetupAdded { setup_idx, .. }) => setup_idx,
                _ => return tab.project().setups.len().saturating_sub(1),
            };
            if !setup.fixtures.is_empty() {
                let _ = tab
                    .doc_session
                    .execute(ProjectCommand::ReplaceSetupFixtures {
                        setup_idx: idx,
                        fixtures: setup.fixtures,
                        undo_label: None,
                    });
            }
            let _ = tab
                .doc_session
                .execute(ProjectCommand::ConfigureSetupStock {
                    setup_idx: idx,
                    stock: Some(setup.stock),
                    stock_transform: Some(setup.stock_transform),
                });
            let _ = tab.doc_session.execute(ProjectCommand::ConfigureSetupWcs {
                setup_idx: idx,
                wcs_slot: Some(setup.wcs_slot),
                wcs: Some(Box::new(setup.wcs)),
                heights: Some(setup.heights),
                emit_probe_datum_macro: Some(setup.emit_probe_datum_macro),
            });
            let _ = tab
                .doc_session
                .execute(ProjectCommand::ConfigureSetupRotary {
                    setup_idx: idx,
                    rotary: setup.rotary,
                });
            if setup.model_transform != chip_cam::SetupModelTransform::IDENTITY {
                let _ = tab.doc_session.execute(ProjectCommand::SetSetupModelPose {
                    setup_idx: idx,
                    transform: Some(setup.model_transform),
                    patch: None,
                    undo_label: None,
                });
            }
            if !setup.target_bodies.is_empty() {
                let _ = tab
                    .doc_session
                    .execute(ProjectCommand::SetSetupTargetBodies {
                        setup_idx: idx,
                        target_bodies: setup.target_bodies,
                    });
            }
            if setup.carryover_from_setup_id.is_some() {
                let _ = tab.doc_session.execute(ProjectCommand::SetSetupCarryover {
                    setup_idx: idx,
                    carryover_from_setup_id: setup.carryover_from_setup_id,
                });
            }
            if !setup.part_placements.is_empty() {
                let _ = tab
                    .doc_session
                    .execute(ProjectCommand::ReplaceSetupPartPlacements {
                        setup_idx: idx,
                        placements: setup.part_placements,
                        undo_label: None,
                    });
            }
            if setup.auto_avoid_fixtures_on_rapids {
                let _ = tab
                    .doc_session
                    .execute(ProjectCommand::SetSetupAutoAvoidFixtures {
                        setup_idx: idx,
                        enabled: true,
                    });
            }
            idx
        };
        self.invalidate_headless_preview_caches();
        idx
    }

    /// Updates the clearance height plane on `self.project.setups[setup_idx]` with atomic Undo.
    pub fn set_setup_clearance_height_headless(
        &mut self,
        setup_idx: usize,
        reference: HeightReference,
        offset_mm: f64,
    ) -> Result<(), String> {
        let mut heights = self.setup_checked(setup_idx)?.heights.clone();
        heights.clearance.reference = reference;
        heights.clearance.offset = ParamLength::from_mm(offset_mm);
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        tab.execute_command(ProjectCommand::ConfigureSetupWcs {
            setup_idx,
            wcs_slot: None,
            wcs: None,
            heights: Some(heights),
            emit_probe_datum_macro: None,
        })
        .map_err(|e| e.to_string())?;
        self.invalidate_headless_preview_caches();
        Ok(())
    }

    /// Replaces `fixtures` on `self.project.setups[setup_idx]` with atomic Undo.
    pub fn set_setup_fixtures_headless(
        &mut self,
        setup_idx: usize,
        fixtures: Vec<FixtureBody>,
    ) -> Result<(), String> {
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        tab.execute_command(ProjectCommand::ReplaceSetupFixtures {
            setup_idx,
            fixtures,
            undo_label: Some("Set Setup Fixtures".to_string()),
        })
        .map_err(|e| e.to_string())?;
        self.invalidate_headless_preview_caches();
        Ok(())
    }

    /// Replaces `part_placements` on `self.project.setups[setup_idx]` with atomic Undo.
    pub fn set_setup_part_placements_headless(
        &mut self,
        setup_idx: usize,
        placements: Vec<SetupPartPlacement>,
    ) -> Result<(), String> {
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        tab.execute_command(ProjectCommand::ReplaceSetupPartPlacements {
            setup_idx,
            placements,
            undo_label: Some("Set Setup Part Placements".to_string()),
        })
        .map_err(|e| e.to_string())?;
        self.invalidate_headless_preview_caches();
        Ok(())
    }

    /// Appends a [`SharedAvoidRegion`] to the project with atomic Undo, returning its index.
    pub fn add_shared_avoid_region_headless(&mut self, region: SharedAvoidRegion) -> usize {
        let idx = {
            let tab = self.ensure_active_tab_mut();
            let id = (!region.id.trim().is_empty()).then_some(region.id);
            let name = (!region.name.trim().is_empty()).then_some(region.name);
            match tab.execute_command(ProjectCommand::AddSharedKeepOut {
                id,
                name,
                selections: region.selections,
                fixture_ids: region.fixture_ids,
                radial_clearance: region.radial_clearance,
                axial_clearance: region.axial_clearance,
                suppressed: region.suppressed,
                insert_at: None,
                link_to_op: None,
            }) {
                Ok(CommandOutcome::SharedKeepOutAdded { region_idx, .. }) => region_idx,
                _ => tab.project().avoid_regions.len().saturating_sub(1),
            }
        };
        self.invalidate_headless_scene_caches();
        idx
    }

    /// Updates radial and axial clearances on the active tab's `project.avoid_regions[region_idx]` with atomic
    /// Undo.
    pub fn set_shared_avoid_clearances_headless(
        &mut self,
        region_idx: usize,
        radial_mm: Option<f64>,
        axial_mm: Option<f64>,
    ) -> Result<(), String> {
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        let region_id = tab
            .project()
            .avoid_regions
            .get(region_idx)
            .map(|r| r.id.clone())
            .ok_or_else(|| format!("invalid shared keep-out region index {region_idx}"))?;
        tab.execute_command(ProjectCommand::UpdateSharedKeepOut {
            region_id,
            name: None,
            selections: None,
            fixture_ids: None,
            radial_clearance: Some(radial_mm.map(ParamLength::from_mm)),
            axial_clearance: Some(axial_mm.map(ParamLength::from_mm)),
            suppressed: None,
        })
        .map_err(|e| e.to_string())?;
        self.invalidate_headless_preview_caches();
        Ok(())
    }

    /// Appends a configured [`Operation`] to the active tab's `project.setups[setup_idx]` with atomic Undo,
    /// returning its index.
    pub fn add_operation_with_config_headless(
        &mut self,
        setup_idx: usize,
        mut op: Operation,
    ) -> Result<usize, String> {
        self.validate_setup_idx(setup_idx)?;
        let idx = {
            let tab = self
                .tab_manager
                .active_tab_mut()
                .ok_or_else(|| "no active project tab".to_string())?;
            let explicit_id = (!op.id.trim().is_empty()).then(|| op.id.clone());
            let name = (!op.name.trim().is_empty()).then(|| op.name.clone());
            let out = tab
                .doc_session
                .execute(ProjectCommand::AddOperation {
                    setup_idx,
                    kind: op.kind,
                    adaptive_2d: op.is_adaptive_2d(),
                    name,
                    tool_library: None,
                    explicit_id,
                    tool_id: None,
                })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::OperationAdded { op_idx, op_id, .. } = out else {
                return Err("unexpected AddOperation outcome".to_string());
            };
            if op.id.trim().is_empty() {
                op.id = op_id;
            }
            if op.name.trim().is_empty() {
                op.name = tab.project().setups[setup_idx].operations[op_idx]
                    .name
                    .clone();
            }
            let embed_tools: Vec<_> = [op.tool_id.as_ref(), op.clearing_tool_id()]
                .into_iter()
                .flatten()
                .filter(|tid| tab.project().tool(tid).is_none())
                .filter_map(|tid| self.global_tools.tool(tid).cloned())
                .collect();
            tab.doc_session
                .execute(ProjectCommand::UpdateOperationConfig {
                    setup_idx,
                    op_idx,
                    operation: Box::new(op),
                    undo_label: None,
                    embed_tools,
                })
                .map_err(|e| e.to_string())?;
            op_idx
        };
        self.invalidate_headless_preview_caches();
        Ok(idx)
    }

    /// Updates `Parallel3D` stepover on the active tab's `project.setups[setup_idx].operations[op_idx]` with
    /// atomic Undo and marks dependent operations dirty.
    pub fn edit_operation_parallel3d_stepover_headless(
        &mut self,
        setup_idx: usize,
        op_idx: usize,
        stepover_mm: f64,
    ) -> Result<(), String> {
        let (_, op) = self.setup_op_checked(setup_idx, op_idx)?;
        let mut draft = op.clone();
        match draft.strategy_mut() {
            StrategyParams::Parallel3D(p) => {
                p.use_cusp_height = false;
                p.stepover = ParamLength::from_mm(stepover_mm);
            }
            other => {
                return Err(format!(
                    "operation {op_idx} is not Parallel3D (got {other:?})"
                ));
            }
        }
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        tab.execute_command(ProjectCommand::UpdateOperationConfig {
            setup_idx,
            op_idx,
            operation: Box::new(draft),
            undo_label: Some("Edit 3D Stepover".to_string()),
            embed_tools: Vec::new(),
        })
        .map_err(|e| e.to_string())?;
        self.invalidate_headless_preview_caches();
        Ok(())
    }

    /// Renames the active tab's `project.sketches[sketch_idx].entities[entity_idx]` with atomic Undo.
    pub fn rename_sketch_entity_headless(
        &mut self,
        sketch_idx: usize,
        entity_idx: usize,
        new_name: String,
    ) -> Result<(), String> {
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        tab.execute_command_with_context(
            ProjectCommand::UpdateSketchEntity {
                sketch_idx,
                entity_idx,
                id: None,
                name: Some(new_name),
                sub_layer: None,
                is_construction: None,
                entity: None,
                undo_label: Some("Edit Sketch Entity Name".to_string()),
                undo_coalesce_key: None,
            },
            Some(&self.global_tools),
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Executes a typed [`ProjectCommand`] against the active tab's [`chip_project::ProjectSession`],
    /// invalidating dependent preview caches on success.
    pub fn execute_project_command_headless(
        &mut self,
        cmd: ProjectCommand,
    ) -> Result<CommandOutcome, CommandError> {
        let tab = self.ensure_active_tab_mut();
        let outcome = tab.execute_command(cmd)?;
        self.clamp_selection_bounds();
        self.invalidate_headless_preview_caches();
        Ok(outcome)
    }

    /// Executes a CAD-aware typed [`ProjectCommand`] against the active tab's
    /// [`chip_project::ProjectSession`] with loaded part CAD documents, primary CAD, tool library,
    /// custom fonts, and project directory context, invalidating composed setup & preview caches
    /// on success.
    pub fn execute_project_command_with_context_headless(
        &mut self,
        cmd: ProjectCommand,
    ) -> Result<CommandOutcome, CommandError> {
        let part_cads = self.part_cad_docs_headless();
        let global_tools = self.global_tools.clone();
        let outcome = {
            let tab = self.ensure_active_tab_mut();
            let primary_cad = tab.effective_cad_arc().map(|(c, _)| c);
            let proj_dir = tab.active_project_dir().map(std::path::Path::to_path_buf);
            let mut custom_fonts = tab.project().load_custom_fonts(proj_dir.as_deref());
            let incoming_font = match &cmd {
                ProjectCommand::AddSketchEntity {
                    entity: chip_project::SketchEntityInsert::Entry { entry },
                    ..
                } => match &entry.entity {
                    chip_sketch::SketchEntity::Text(txt) => Some(&txt.font),
                    _ => None,
                },
                ProjectCommand::UpdateSketchEntity {
                    entity: Some(ent), ..
                } => match ent.as_ref() {
                    chip_sketch::SketchEntity::Text(txt) => Some(&txt.font),
                    _ => None,
                },
                _ => None,
            };
            if let Some(chip_sketch::SketchFontSource::CustomFile { path, sha256, .. }) =
                incoming_font
                && !custom_fonts.contains_key(path)
            {
                let disk_path = chip_project::resolve_model_path(proj_dir.as_deref(), path);
                if let Ok(bytes) = std::fs::read(&disk_path) {
                    let arc_buf = std::sync::Arc::new(bytes);
                    custom_fonts.insert(path.clone(), std::sync::Arc::clone(&arc_buf));
                    if !sha256.is_empty() {
                        custom_fonts.insert(sha256.clone(), arc_buf);
                    }
                }
            }
            let mut qctx = chip_project::QueryContext::empty()
                .with_cad_docs(&part_cads)
                .with_tool_library(&global_tools);
            if let Some(ref primary) = primary_cad {
                qctx = qctx.with_primary_cad(primary.as_ref());
            }
            if !custom_fonts.is_empty() {
                qctx = qctx.with_custom_fonts(&custom_fonts);
            }
            if let Some(dir) = proj_dir.as_deref() {
                qctx = qctx.with_project_dir(dir);
            }
            let outcome = tab.doc_session.execute_with_context(cmd, &qctx)?;
            tab.assets.invalidate_composed_cache();
            tab.assets.sync_active_setup_composed_model(
                tab.doc_session.doc(),
                tab.selection.active_setup_idx,
            );
            outcome
        };
        self.clamp_selection_bounds();
        self.invalidate_headless_preview_caches();
        self.sync_viewport_scene_state();
        Ok(outcome)
    }

    /// Suppresses operation `op_id` in the active tab's `project.setups[setup_idx]` through
    /// [`ProjectCommand::SetOperationSuppressed`] (atomic Undo + Rest Machining invalidation) and
    /// invalidates dependent preview caches.
    pub fn suppress_operation_headless(
        &mut self,
        setup_idx: usize,
        op_id: &str,
    ) -> Result<(), String> {
        let op_idx = self.find_setup_op_idx(setup_idx, op_id)?;
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        tab.execute_command(ProjectCommand::SetOperationSuppressed {
            setup_idx,
            op_idx,
            suppressed: true,
        })
        .map_err(|e| e.to_string())?;
        self.invalidate_headless_preview_caches();
        Ok(())
    }

    /// Updates `passes.max_stepdown` on operation `op_id` in the active tab's `project.setups[setup_idx]`
    /// with atomic Undo, propagates dirty status to downstream Rest Machining dependents, and
    /// returns all dirty operation IDs in that setup.
    pub fn edit_operation_stepdown_headless(
        &mut self,
        setup_idx: usize,
        op_id: &str,
        stepdown_mm: f64,
    ) -> Result<Vec<String>, String> {
        let op_idx = self.find_setup_op_idx(setup_idx, op_id)?;
        let dirty_ids = {
            let tab = self
                .tab_manager
                .active_tab_mut()
                .ok_or_else(|| "no active project tab".to_string())?;
            let mut draft = tab.project().setups[setup_idx].operations[op_idx].clone();
            draft.passes.max_stepdown = ParamLength::from_mm(stepdown_mm);
            tab.execute_command(ProjectCommand::UpdateOperationConfig {
                setup_idx,
                op_idx,
                operation: Box::new(draft),
                undo_label: Some("Edit Operation Stepdown".to_string()),
                embed_tools: Vec::new(),
            })
            .map_err(|e| e.to_string())?;
            tab.project().setups[setup_idx]
                .operations
                .iter()
                .filter(|o| o.runtime_status == OperationStatus::Dirty)
                .map(|o| o.id.clone())
                .collect()
        };
        self.invalidate_headless_preview_caches();
        Ok(dirty_ids)
    }

    /// Reverts the most recent recorded Undo snapshot headlessly and invalidates viewport caches.
    pub fn undo_headless(&mut self) -> bool {
        let undone = self
            .tab_manager
            .active_tab_mut()
            .is_some_and(|tab| tab.doc_session.undo().is_some());
        if undone {
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                tab.assets.invalidate_composed_cache();
                tab.assets.sync_active_setup_composed_model(
                    tab.doc_session.doc(),
                    tab.selection.active_setup_idx,
                );
            }
            self.invalidate_headless_preview_caches();
            true
        } else {
            false
        }
    }

    /// Appends `sketch` to the active project with atomic Undo, focuses it in the inspector, and
    /// returns its index in the active tab's `project.sketches`.
    pub fn add_sketch_headless(&mut self, sketch: SketchLayer) -> usize {
        let global_tools = self.global_tools.clone();
        let tab = self.ensure_active_tab_mut();
        let idx = match tab.execute_command_with_context(
            ProjectCommand::AddSketch {
                sketch: Box::new(sketch),
                initial_transform: None,
                undo_label: Some("Add 2D Sketch".to_string()),
            },
            Some(&global_tools),
        ) {
            Ok(CommandOutcome::SketchAdded { sketch_idx, .. }) => sketch_idx,
            _ => tab.project().sketches.len().saturating_sub(1),
        };
        tab.selection.inspector_focus = InspectorFocus::Sketch { sketch_idx: idx };
        tab.selection.selected_sketch_entity_idx = None;
        tab.workers.cached_frame_geo = None;
        idx
    }

    /// Sets the `is_construction` flag on the active tab's `project.sketches[sketch_idx].entities[entity_idx]`,
    /// rebuilds closed planar regions, and marks sketch-dependent operations dirty.
    pub fn set_sketch_entity_construction_headless(
        &mut self,
        sketch_idx: usize,
        entity_idx: usize,
        is_construction: bool,
    ) -> Result<(), String> {
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        tab.execute_command_with_context(
            ProjectCommand::UpdateSketchEntity {
                sketch_idx,
                entity_idx,
                id: None,
                name: None,
                sub_layer: None,
                is_construction: Some(is_construction),
                entity: None,
                undo_label: Some("Set Sketch Entity Construction".to_string()),
                undo_coalesce_key: None,
            },
            Some(&self.global_tools),
        )
        .map_err(|e| e.to_string())?;
        tab.workers.cached_frame_geo = None;
        Ok(())
    }

    /// Appends a [`SketchEntityEntry`] to the active tab's `project.sketches[sketch_idx]` with atomic Undo,
    /// reevaluates parametric expressions against the owning setup, and rebuilds closed regions.
    pub fn add_sketch_entity_headless(
        &mut self,
        sketch_idx: usize,
        entry: SketchEntityEntry,
    ) -> Result<(), String> {
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        let owning_setup_idx = tab.project().sketches.get(sketch_idx).and_then(|sk| {
            let sid = sk.anchor.setup_id();
            tab.project().setups.iter().position(|s| s.id == sid)
        });
        tab.execute_command_with_context(
            ProjectCommand::AddSketchEntity {
                sketch_idx,
                entity: SketchEntityInsert::Entry {
                    entry: Box::new(entry),
                },
                undo_label: Some("Add Sketch Entity".to_string()),
            },
            Some(&self.global_tools),
        )
        .map_err(|e| e.to_string())?;
        if let Some(s_idx) = owning_setup_idx {
            tab.selection.active_setup_idx = s_idx;
        }
        tab.workers.cached_frame_geo = None;
        Ok(())
    }

    /// Extracts 2.5D CAM features for a sketch region against `setup_idx`, validating spindle-axis
    /// alignment through the active headless scene.
    pub fn extract_sketch_features_headless(
        &mut self,
        setup_idx: usize,
        sketch_id: &str,
        region_id: &str,
    ) -> Result<(), CamError> {
        {
            let tab = self
                .tab_manager
                .active_tab_mut()
                .ok_or(CamError::EmptyCadDocument)?;
            if setup_idx >= tab.project().setups.len() {
                return Err(CamError::EmptyCadDocument);
            }
            tab.selection.active_setup_idx = setup_idx;
        }
        let resolved = self.resolve_active_setup_headless()?;
        let (cad_doc, _) = self.effective_cad_arc().ok_or(CamError::EmptyCadDocument)?;
        let sel = GeometrySelectionItem::SketchRegion {
            sketch_id: sketch_id.to_string(),
            region_id: region_id.to_string(),
        };
        let tab = self
            .tab_manager
            .active_tab()
            .ok_or(CamError::EmptyCadDocument)?;
        extract_selection_features_with_sketches(
            cad_doc.as_ref(),
            &tab.project().sketches,
            &resolved,
            &[sel],
        )?;
        Ok(())
    }

    /// Translates an existing sketch entity by `(dx_mm, dy_mm)` with atomic Undo and rebuilds
    /// planar regions.
    pub fn move_sketch_entity_headless(
        &mut self,
        sketch_idx: usize,
        entity_id: &str,
        dx_mm: f64,
        dy_mm: f64,
    ) -> Result<(), String> {
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        let Some(sk) = tab.project().sketches.get(sketch_idx) else {
            return Err(format!("invalid sketch index {sketch_idx}"));
        };
        let Some(ent_idx) = sk.entities.iter().position(|e| e.id == entity_id) else {
            return Err(format!(
                "entity '{entity_id}' not found in sketch {sketch_idx}"
            ));
        };
        tab.execute_command_with_context(
            ProjectCommand::MoveSketchEntity {
                sketch_idx,
                entity_idx: ent_idx,
                dx: dx_mm,
                dy: dy_mm,
                undo_label: Some("Move Sketch Entity".to_string()),
                undo_coalesce_key: None,
            },
            Some(&self.global_tools),
        )
        .map_err(|e| e.to_string())?;
        tab.workers.cached_frame_geo = None;
        Ok(())
    }

    /// Removes `entity_id` from the active tab's `project.sketches[sketch_idx]` with atomic Undo and rebuilds
    /// planar regions.
    pub fn remove_sketch_entity_headless(
        &mut self,
        sketch_idx: usize,
        entity_id: &str,
    ) -> Result<(), String> {
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        let Some(sk) = tab.project().sketches.get(sketch_idx) else {
            return Err(format!("invalid sketch index {sketch_idx}"));
        };
        let Some(ent_idx) = sk.entities.iter().position(|e| e.id == entity_id) else {
            return Err(format!(
                "entity '{entity_id}' not found in sketch {sketch_idx}"
            ));
        };
        tab.execute_command_with_context(
            ProjectCommand::RemoveSketchEntity {
                sketch_idx,
                entity_idx: ent_idx,
            },
            Some(&self.global_tools),
        )
        .map_err(|e| e.to_string())?;
        tab.workers.cached_frame_geo = None;
        Ok(())
    }

    /// Adds a typography entity (`SketchEntity::Text`) to sketch `sketch_id` with atomic Undo,
    /// rebuilds closed planar regions, marks sketch-dependent operations dirty, and returns the
    /// evaluated stroke polylines.
    pub fn add_typography_to_sketch_headless(
        &mut self,
        sketch_id: &str,
        spec: SketchTextSpec,
    ) -> Result<Vec<ArcPolyline2D>, String> {
        let active_dir = self.active_project_dir().map(std::path::Path::to_path_buf);
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        let Some(sk_idx) = tab
            .project()
            .sketches
            .iter()
            .position(|s| s.id == sketch_id)
        else {
            return Err(format!("unknown sketch '{sketch_id}'"));
        };
        if let SketchFontSource::CustomFile {
            ref path,
            face_index,
            ..
        } = spec.font
        {
            let resolved = chip_project::resolve_model_path(active_dir.as_deref(), path);
            let bytes = std::fs::read(&resolved)
                .map_err(|e| format!("failed to read custom font '{}': {e}", resolved.display()))?;
            validate_ttf_font_bytes(&bytes, face_index).map_err(|e| {
                format!(
                    "corrupt or unsupported custom font '{}': {e}",
                    resolved.display()
                )
            })?;
        }
        let entry = SketchEntityEntry {
            id: String::new(),
            name: "Typography".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Text(spec.clone()),
        };
        tab.execute_command_with_context(
            ProjectCommand::AddSketchEntity {
                sketch_idx: sk_idx,
                entity: SketchEntityInsert::Entry {
                    entry: Box::new(entry),
                },
                undo_label: Some("Add Typography Sketch Entity".to_string()),
            },
            Some(&self.global_tools),
        )
        .map_err(|e| e.to_string())?;
        let custom_fonts = tab.project().load_custom_fonts(active_dir.as_deref());
        let font_ref = (!custom_fonts.is_empty()).then_some(&custom_fonts);
        let strokes = spec.evaluate_polylines(font_ref);
        tab.workers.cached_frame_geo = None;
        Ok(strokes)
    }
}
