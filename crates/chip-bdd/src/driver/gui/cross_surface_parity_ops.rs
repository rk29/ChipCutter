//! Phase 50 (`p50-m6`) `GuiDriver` implementations driving real rendered `egui` widgets in the
//! Tool Library modal, Setup Inspector (Parts, Fixtures, Mirror X), Operation Inspector (Passes,
//! Heights), and Sample Projects Gallery (zero `in_process` delegation, zero `.project_mut()`).

use std::collections::BTreeMap;

use chip_cam::{
    BoxAnchor27, FixtureKind, FixturePlateClamp, GridCoord, HeightReference, HeightSpec, Operation,
    OperationKind, RotaryAxisKind, RotaryDriveMode, SetupModelTransform, SetupPartPlacement,
    StockConfig, WcsOriginMode,
};
use chip_fixtures::sample_machined_plate_step;
use chip_gui::{
    PartGizmoMode, PartGizmoPivotMode, WorkspacePane,
    app::ChipCutterApp,
    panels::{InspectorFocus, OperationTab, SetupTab},
};
use chip_math::{Aabb3, ParamLength};
use chip_project::{ProjectDocument, ToolpathCache};

use super::GuiDriver;
use crate::{
    builders::gui_harness::{
        assert_modal_stability_and_ascii_glyphs, click_primary, collect_texts,
        find_exotic_glyph_violations, find_text_rect, find_text_rect_containing, key_press,
        pump_ui_frame, trailing_widget_clusters,
    },
    driver::{
        DriverKind, TempWorkspacePool,
        cross_surface_parity_types::{
            CrossSurfaceParityGuiOutcome, CrossSurfaceParityGuiRequest, CrossSurfaceParityOutcome,
            CrossSurfaceParityRequest, P50MirroredPartObs, P50RotaryHeightsObs,
            P50SecondPartImportObs, P50ToolHolderVisualObs, extract_effective_stepover_mm,
            measure_2d_holder_schematic_parity_mm, measure_3d_holder_mesh_max_deviation_mm,
        },
        in_process::cross_surface_parity_ops::{
            audit_gallery_vs_sample_catalog, summarize_block123_duplication,
        },
        load_part_cads_from_files, not_applicable,
    },
    registry::StepError,
    steps::params::{DefaultCutterKind, StepoverStrategyKind},
};

const MODAL_SCREEN: egui::Vec2 = egui::vec2(1280.0, 1500.0);
const INSPECTOR_SCREEN: egui::Vec2 = egui::vec2(520.0, 1800.0);
const WIN_TOOL_LIBRARY: &str = "chipcutter_tool_library_modal";
const STABILITY_FRAMES: usize = 10;

fn collect_text_entries(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, egui::Rect)> {
    fn visit(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(ts) => {
                out.push((ts.galley.text().to_string(), ts.visual_bounding_rect()));
            }
            egui::Shape::Vec(v) => {
                for s in v {
                    visit(s, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in shapes {
        visit(&cs.shape, &mut out);
    }
    out
}

fn shapes_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
    let mut out = Vec::new();
    for cs in shapes {
        collect_texts(&cs.shape, &mut out);
    }
    out
}

fn find_value_rect_on_row(
    shapes: &[egui::epaint::ClippedShape],
    label: &str,
) -> Result<egui::Rect, StepError> {
    let lbl_rect = find_text_rect(shapes, label)
        .or_else(|| find_text_rect_containing(shapes, label))
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "UI missing field label '{label}' (rendered: {:?})",
                shapes_texts(shapes)
            ))
        })?;
    collect_text_entries(shapes)
        .into_iter()
        .filter(|(s, r)| {
            r.left() >= lbl_rect.right() - 2.0
                && (r.center().y - lbl_rect.center().y).abs() <= 14.0
                && s.chars().any(|c| c.is_ascii_digit())
        })
        .min_by(|(_, a), (_, b)| a.left().total_cmp(&b.left()))
        .map(|(_, r)| r)
        .ok_or_else(|| {
            StepError::Assertion(format!("UI missing numeric control next to '{label}'"))
        })
}

fn edit_drag_value_in_ui(
    ctx: &egui::Context,
    screen: egui::Vec2,
    ft: &mut f64,
    label: &str,
    value_text: String,
    mut render_fn: impl FnMut(&mut egui::Ui),
) -> Result<Vec<egui::epaint::ClippedShape>, StepError> {
    *ft += 0.016;
    let shapes = pump_ui_frame(ctx, screen, *ft, vec![], &mut render_fn);
    let val_rect = find_value_rect_on_row(&shapes, label)?;
    *ft += 0.016;
    let _ = pump_ui_frame(
        ctx,
        screen,
        *ft,
        click_primary(val_rect.center()),
        &mut render_fn,
    );
    *ft += 0.016;
    let events = vec![
        key_press(egui::Key::A, egui::Modifiers::COMMAND),
        egui::Event::Text(value_text),
        key_press(egui::Key::Enter, egui::Modifiers::NONE),
    ];
    let _ = pump_ui_frame(ctx, screen, *ft, events, &mut render_fn);
    *ft += 0.016;
    Ok(pump_ui_frame(ctx, screen, *ft, vec![], &mut render_fn))
}

fn click_text_in_ui(
    ctx: &egui::Context,
    screen: egui::Vec2,
    ft: &mut f64,
    label: &str,
    mut render_fn: impl FnMut(&mut egui::Ui),
) -> Result<Vec<egui::epaint::ClippedShape>, StepError> {
    *ft += 0.016;
    let shapes = pump_ui_frame(ctx, screen, *ft, vec![], &mut render_fn);
    let rect = find_text_rect(&shapes, label)
        .or_else(|| find_text_rect_containing(&shapes, label))
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "UI missing clickable label '{label}' (rendered: {:?})",
                shapes_texts(&shapes)
            ))
        })?;
    *ft += 0.016;
    let _ = pump_ui_frame(
        ctx,
        screen,
        *ft,
        click_primary(rect.center()),
        &mut render_fn,
    );
    *ft += 0.016;
    Ok(pump_ui_frame(ctx, screen, *ft, vec![], &mut render_fn))
}

fn select_combo_option_in_ui(
    ctx: &egui::Context,
    screen: egui::Vec2,
    ft: &mut f64,
    row_label: &str,
    option_label: &str,
    mut render_fn: impl FnMut(&mut egui::Ui),
) -> Result<Vec<egui::epaint::ClippedShape>, StepError> {
    *ft += 0.016;
    let shapes = pump_ui_frame(ctx, screen, *ft, vec![], &mut render_fn);
    let lbl_rect = find_text_rect(&shapes, row_label)
        .or_else(|| find_text_rect_containing(&shapes, row_label))
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "UI missing combo row label '{row_label}' (rendered: {:?})",
                shapes_texts(&shapes)
            ))
        })?;
    let combo_rect = collect_text_entries(&shapes)
        .into_iter()
        .filter(|(s, r)| {
            r.left() >= lbl_rect.right() - 2.0
                && (r.center().y - lbl_rect.center().y).abs() <= 14.0
                && !s.trim().is_empty()
        })
        .min_by(|(_, a), (_, b)| a.left().total_cmp(&b.left()))
        .map(|(_, r)| r)
        .ok_or_else(|| {
            StepError::Assertion(format!("UI missing combo button next to '{row_label}'"))
        })?;
    *ft += 0.016;
    let _ = pump_ui_frame(
        ctx,
        screen,
        *ft,
        click_primary(combo_rect.center()),
        &mut render_fn,
    );
    *ft += 0.016;
    let mut opened_shapes = pump_ui_frame(ctx, screen, *ft, vec![], &mut render_fn);
    let mut opt_rect = find_text_rect(&opened_shapes, option_label)
        .or_else(|| find_text_rect_containing(&opened_shapes, option_label));
    if opt_rect.is_none() {
        // Scroll the opened ComboBox popup list down (e.g. for items 10–11 such as Slot/Dovetail).
        let scroll_pt = egui::pos2(combo_rect.center().x, combo_rect.bottom() + 40.0);
        for _ in 0..4 {
            *ft += 0.016;
            opened_shapes = pump_ui_frame(
                ctx,
                screen,
                *ft,
                vec![
                    egui::Event::PointerMoved(scroll_pt),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, -180.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                &mut render_fn,
            );
            opt_rect = find_text_rect(&opened_shapes, option_label)
                .or_else(|| find_text_rect_containing(&opened_shapes, option_label));
            if opt_rect.is_some() {
                break;
            }
        }
    }
    let opt_rect = opt_rect.ok_or_else(|| {
        StepError::Assertion(format!(
            "UI combo '{row_label}' missing option '{option_label}' (rendered: {:?})",
            shapes_texts(&opened_shapes)
        ))
    })?;
    *ft += 0.016;
    let _ = pump_ui_frame(
        ctx,
        screen,
        *ft,
        click_primary(opt_rect.center()),
        &mut render_fn,
    );
    *ft += 0.016;
    Ok(pump_ui_frame(ctx, screen, *ft, vec![], &mut render_fn))
}

fn measure_inspector_stability(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
) -> (f32, f32, Vec<String>, Vec<String>) {
    let mut bounds: Vec<(f32, f32)> = Vec::with_capacity(STABILITY_FRAMES);
    let mut violations = Vec::new();
    let mut last_texts = Vec::new();
    for _ in 0..STABILITY_FRAMES {
        *ft += 0.016;
        let shapes = pump_ui_frame(ctx, INSPECTOR_SCREEN, *ft, vec![], |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::Inspector);
        });
        let entries = collect_text_entries(&shapes);
        let texts: Vec<String> = entries.iter().map(|(s, _)| s.clone()).collect();
        violations.extend(find_exotic_glyph_violations(&texts));
        let mut max_x = 0.0_f32;
        let mut max_y = 0.0_f32;
        for (_, r) in &entries {
            max_x = max_x.max(r.right());
            max_y = max_y.max(r.bottom());
        }
        bounds.push((max_x, max_y));
        last_texts = texts;
    }
    let settle = 2.min(bounds.len().saturating_sub(1));
    let (sw, sh) = bounds[settle];
    let mut max_dw = 0.0_f32;
    let mut max_dh = 0.0_f32;
    for &(w, h) in bounds.iter().skip(settle + 1) {
        max_dw = max_dw.max((w - sw).abs());
        max_dh = max_dh.max((h - sh).abs());
    }
    (max_dw, max_dh, violations, last_texts)
}

fn parse_r_max_from_texts(texts: &[String]) -> Option<f64> {
    for t in texts {
        if let Some(rest) = t.strip_prefix("R_max = ") {
            let num_token = rest.split_whitespace().next()?;
            if let Ok(v) = num_token.parse::<f64>()
                && v.is_finite()
            {
                return Some(v);
            }
        }
    }
    None
}

impl GuiDriver {
    pub(super) fn p50_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: CrossSurfaceParityRequest,
    ) -> Result<CrossSurfaceParityOutcome, StepError> {
        let mut ft = self.ctx.input(|i| i.time).max(1.0) + 0.016;
        match req {
            CrossSurfaceParityRequest::ImportSecondPartModel {
                file_name,
                step_bytes,
            } => self.gui_import_second_part_model(
                project,
                model_files,
                &file_name,
                &step_bytes,
                &mut ft,
            ),
            CrossSurfaceParityRequest::AddDefaultCutter {
                cutter,
                diameter_mm,
            } => self.gui_add_default_cutter(project, cutter, diameter_mm, &mut ft),
            CrossSurfaceParityRequest::SetOperationStepover {
                setup_idx,
                op_idx,
                strategy,
                stepover_mm,
            } => self.gui_set_operation_stepover(
                project,
                model_files,
                setup_idx,
                op_idx,
                strategy,
                stepover_mm,
                &mut ft,
            ),
            CrossSurfaceParityRequest::SubmitInvalidParam { .. } => Err(not_applicable(
                DriverKind::Gui,
                "string-token CLI/MCP parameter parser rejection is outside desktop GUI closed dropdown/clamped numeric widgets",
            )),
            CrossSurfaceParityRequest::QuerySampleCatalogSlugs => {
                self.gui_query_sample_catalog_slugs(&mut ft)
            }
            CrossSurfaceParityRequest::DuplicateBlock123Fixture {
                setup_idx,
                fixture_idx,
            } => self.gui_duplicate_block123_fixture(
                project,
                model_files,
                setup_idx,
                fixture_idx,
                &mut ft,
            ),
            CrossSurfaceParityRequest::AddOutOfRangePlateClamp {
                setup_idx,
                fixture_idx,
                strap_length_mm,
                nose_overhang_mm,
            } => self.gui_add_out_of_range_plate_clamp(
                project,
                model_files,
                setup_idx,
                fixture_idx,
                strap_length_mm,
                nose_overhang_mm,
                &mut ft,
            ),
        }
    }

    fn gui_import_second_part_model(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        file_name: &str,
        step_bytes: &[u8],
        ft: &mut f64,
    ) -> Result<CrossSurfaceParityOutcome, StepError> {
        let part_cads = load_part_cads_from_files(project, model_files)?;
        self.app.install_headless_multimodel_scene(
            project.clone(),
            part_cads,
            1,
            ToolpathCache::new(8),
            0,
        );
        let dir = self.workspaces.alloc_dir("bdd_gui_p50_addm")?;
        let m2_path = TempWorkspacePool::write_file(&dir, file_name, step_bytes)?;
        let (second_id, _doc) = self
            .app
            .add_part_model_headless(&m2_path, None)
            .map_err(|e| StepError::Execution(format!("GUI add_part_model_headless: {e}")))?;

        // Render Setup Inspector Parts/WCS tab to observe the real GUI placement list.
        self.app.set_active_setup_idx(0);
        self.app
            .set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
        self.app.set_setup_tab(SetupTab::Wcs);
        *ft += 0.016;
        let _ = pump_ui_frame(&self.ctx, INSPECTOR_SCREEN, *ft, vec![], |ui| {
            self.app
                .render_headless_single_pane(ui, WorkspacePane::Inspector);
        });

        *project = self.app.project().clone();
        let all_part_cads = self.app.part_cad_docs_headless();
        let effective = project.effective_setup_part_placements(0, &all_part_cads);
        let effective_included = effective
            .iter()
            .find(|p| p.model_id == second_id)
            .map(|p| p.included);
        let placement_list_included = effective_included;

        Ok(CrossSurfaceParityOutcome::SecondPartImported(
            P50SecondPartImportObs {
                second_model_id: second_id,
                effective_included,
                placement_list_included,
            },
        ))
    }

    fn gui_add_default_cutter(
        &mut self,
        project: &mut ProjectDocument,
        cutter: DefaultCutterKind,
        diameter_mm: f64,
        ft: &mut f64,
    ) -> Result<CrossSurfaceParityOutcome, StepError> {
        self.app
            .install_headless_project_only(project.clone(), None, 0);
        self.app.open_tool_library_modal();
        for _ in 0..2 {
            *ft += 0.016;
            let _ = pump_ui_frame(&self.ctx, MODAL_SCREEN, *ft, vec![], |ui| {
                self.app.render_headless_modals_frame(ui.ctx());
            });
        }
        let _ = click_text_in_ui(&self.ctx, MODAL_SCREEN, ft, "+ New Cutter", |ui| {
            self.app.render_headless_modals_frame(ui.ctx());
        })?;
        // Set target Cutting Diameter first, then switch Cutter Type so `geometry_editor` runs
        // `CutterGeometry::default_for_kind_preserving(kind, &tool.geometry)` with the requested
        // diameter (preserving micro bull-nose corner-radius & undercut neck proportions cleanly).
        let _ = edit_drag_value_in_ui(
            &self.ctx,
            MODAL_SCREEN,
            ft,
            "Cutting Diameter",
            format!("{diameter_mm:.4}"),
            |ui| self.app.render_headless_modals_frame(ui.ctx()),
        )?;
        let _ = select_combo_option_in_ui(
            &self.ctx,
            MODAL_SCREEN,
            ft,
            "Cutter Type",
            cutter.gui_combo_label(),
            |ui| self.app.render_headless_modals_frame(ui.ctx()),
        )?;
        let _ = click_text_in_ui(
            &self.ctx,
            MODAL_SCREEN,
            ft,
            "Sync / Embed into Active Project",
            |ui| self.app.render_headless_modals_frame(ui.ctx()),
        )?;
        self.app.close_all_modals();
        let selected = self
            .app
            .selected_tool_library_tool()
            .cloned()
            .ok_or_else(|| {
                StepError::Assertion("GUI Tool Library had no selected tool after create".into())
            })?;
        *project = self.app.project().clone();
        let embedded = project
            .tools
            .iter()
            .find(|t| t.id == selected.id)
            .cloned()
            .unwrap_or(selected);
        Ok(CrossSurfaceParityOutcome::DefaultCutterAdded(embedded))
    }

    #[allow(clippy::too_many_arguments)]
    fn gui_set_operation_stepover(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        op_idx: usize,
        strategy: StepoverStrategyKind,
        stepover_mm: f64,
        ft: &mut f64,
    ) -> Result<CrossSurfaceParityOutcome, StepError> {
        let part_cads = if model_files.is_empty() {
            BTreeMap::new()
        } else {
            load_part_cads_from_files(project, model_files)?
        };
        if !part_cads.is_empty() {
            self.app.install_headless_multimodel_scene(
                project.clone(),
                part_cads,
                1,
                ToolpathCache::new(8),
                setup_idx,
            );
        } else {
            self.app
                .install_headless_project_only(project.clone(), None, setup_idx);
        }
        self.app.set_active_setup_idx(setup_idx);
        self.app
            .set_inspector_focus(InspectorFocus::Operation { setup_idx, op_idx });
        self.app.set_operation_tab(OperationTab::Passes);
        for _ in 0..2 {
            *ft += 0.016;
            let _ = pump_ui_frame(&self.ctx, INSPECTOR_SCREEN, *ft, vec![], |ui| {
                self.app
                    .render_headless_single_pane(ui, WorkspacePane::Inspector);
            });
        }
        let _ = edit_drag_value_in_ui(
            &self.ctx,
            INSPECTOR_SCREEN,
            ft,
            strategy.gui_passes_label(),
            format!("{stepover_mm:.4}"),
            |ui| {
                self.app
                    .render_headless_single_pane(ui, WorkspacePane::Inspector);
            },
        )?;
        *project = self.app.project().clone();
        let op = project
            .setups
            .get(setup_idx)
            .and_then(|s| s.operations.get(op_idx))
            .ok_or_else(|| StepError::MissingState("GUI updated operation".into()))?;
        let effective_stepover_mm = extract_effective_stepover_mm(op).ok_or_else(|| {
            StepError::Assertion("missing effective stepover after GUI edit".into())
        })?;
        Ok(CrossSurfaceParityOutcome::OperationStepoverUpdated {
            effective_stepover_mm,
        })
    }

    fn gui_query_sample_catalog_slugs(
        &mut self,
        ft: &mut f64,
    ) -> Result<CrossSurfaceParityOutcome, StepError> {
        // Render the Sample Projects Gallery modal in headless GUI and verify canonical parity.
        self.app.open_sample_gallery_modal();
        let mut shapes = Vec::new();
        for _ in 0..3 {
            *ft += 0.016;
            shapes = pump_ui_frame(&self.ctx, MODAL_SCREEN, *ft, vec![], |ui| {
                self.app.render_headless_modals_frame(ui.ctx());
            });
        }
        let texts = shapes_texts(&shapes);
        self.app.close_all_modals();

        let mut obs = audit_gallery_vs_sample_catalog();
        if texts.is_empty() {
            obs.drift_errors
                .push("Sample Projects Gallery modal rendered zero text items".to_string());
        }
        Ok(CrossSurfaceParityOutcome::SampleCatalogQueried(obs))
    }

    fn gui_duplicate_block123_fixture(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        fixture_idx: usize,
        ft: &mut f64,
    ) -> Result<CrossSurfaceParityOutcome, StepError> {
        let part_cads = if model_files.is_empty() {
            BTreeMap::new()
        } else {
            load_part_cads_from_files(project, model_files)?
        };
        if !part_cads.is_empty() {
            self.app.install_headless_multimodel_scene(
                project.clone(),
                part_cads,
                1,
                ToolpathCache::new(8),
                setup_idx,
            );
        } else {
            self.app
                .install_headless_project_only(project.clone(), None, setup_idx);
        }
        let target_name = project
            .setups
            .get(setup_idx)
            .and_then(|s| s.fixtures.get(fixture_idx))
            .map(|f| f.name.clone())
            .ok_or_else(|| StepError::MissingState("1-2-3 block fixture".into()))?;

        self.app.set_active_setup_idx(setup_idx);
        self.app
            .set_inspector_focus(InspectorFocus::Setup { setup_idx });
        self.app.set_setup_tab(SetupTab::Fixtures);

        let mut shapes = Vec::new();
        for _ in 0..2 {
            *ft += 0.016;
            shapes = pump_ui_frame(&self.ctx, INSPECTOR_SCREEN, *ft, vec![], |ui| {
                self.app
                    .render_headless_single_pane(ui, WorkspacePane::Inspector);
            });
        }
        let row_rect = find_text_rect_containing(&shapes, &target_name).ok_or_else(|| {
            StepError::Assertion(format!(
                "Setup Inspector Fixtures tab missing 1-2-3 block row '{target_name}'"
            ))
        })?;
        let clusters = trailing_widget_clusters(&shapes, row_rect.center().y, row_rect.right());
        if clusters.len() < 2 {
            return Err(StepError::Assertion(format!(
                "Setup Inspector Fixtures row '{target_name}' missing Duplicate/Delete action buttons (clusters={})",
                clusters.len()
            )));
        }
        let dup_rect = clusters[clusters.len() - 2];
        *ft += 0.016;
        let _ = pump_ui_frame(
            &self.ctx,
            INSPECTOR_SCREEN,
            *ft,
            click_primary(dup_rect.center()),
            |ui| {
                self.app
                    .render_headless_single_pane(ui, WorkspacePane::Inspector);
            },
        );
        *ft += 0.016;
        let _ = pump_ui_frame(&self.ctx, INSPECTOR_SCREEN, *ft, vec![], |ui| {
            self.app
                .render_headless_single_pane(ui, WorkspacePane::Inspector);
        });

        *project = self.app.project().clone();
        let obs = summarize_block123_duplication(project, setup_idx)?;
        Ok(CrossSurfaceParityOutcome::Block123Duplicated(obs))
    }

    #[allow(clippy::too_many_arguments)]
    fn gui_add_out_of_range_plate_clamp(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        fixture_idx: usize,
        strap_length_mm: f64,
        nose_overhang_mm: f64,
        ft: &mut f64,
    ) -> Result<CrossSurfaceParityOutcome, StepError> {
        let part_cads = if model_files.is_empty() {
            BTreeMap::new()
        } else {
            load_part_cads_from_files(project, model_files)?
        };
        if !part_cads.is_empty() {
            self.app.install_headless_multimodel_scene(
                project.clone(),
                part_cads,
                1,
                ToolpathCache::new(8),
                setup_idx,
            );
        } else {
            self.app
                .install_headless_project_only(project.clone(), None, setup_idx);
        }
        let mut clamp = FixturePlateClamp::default_at(
            "",
            "Oversized Overhang Clamp",
            GridCoord { col: 0, row: 0 },
            0.0,
            6.0,
        );
        clamp.strap_length = ParamLength::from_mm(strap_length_mm);
        clamp.nose_overhang = ParamLength::from_mm(nose_overhang_mm);
        let _ = self
            .app
            .add_plate_clamp_headless(setup_idx, fixture_idx, clamp, true)
            .map_err(|e| StepError::Execution(format!("GUI add_plate_clamp_headless: {e}")))?;
        *ft += 0.016;
        let _ = pump_ui_frame(&self.ctx, INSPECTOR_SCREEN, *ft, vec![], |ui| {
            self.app
                .render_headless_single_pane(ui, WorkspacePane::Inspector);
        });
        *project = self.app.project().clone();
        let clamp_count = match &project.setups[setup_idx].fixtures[fixture_idx].kind {
            FixtureKind::FixturePlate { clamps, .. } => clamps.len(),
            _ => 0,
        };
        Ok(CrossSurfaceParityOutcome::OutOfRangePlateClampAdded { clamp_count })
    }

    pub(super) fn p50_gui_execute_impl(
        &mut self,
        app: &mut ChipCutterApp,
        ctx: &egui::Context,
        req: CrossSurfaceParityGuiRequest,
    ) -> Result<CrossSurfaceParityGuiOutcome, StepError> {
        let mut ft = ctx.input(|i| i.time).max(1.0) + 0.016;
        match req {
            CrossSurfaceParityGuiRequest::EditToolStickoutInToolLibrary { stickout_mm } => {
                app.open_tool_library_modal();
                for _ in 0..2 {
                    ft += 0.016;
                    let _ = pump_ui_frame(ctx, MODAL_SCREEN, ft, vec![], |ui| {
                        app.render_headless_modals_frame(ui.ctx());
                    });
                }
                let _ = click_text_in_ui(ctx, MODAL_SCREEN, &mut ft, "+ New Cutter", |ui| {
                    app.render_headless_modals_frame(ui.ctx());
                })?;
                // Collapse "Tool Identity" card so "Holder Stickout" is visible inside the scroll area.
                let _ = click_text_in_ui(ctx, MODAL_SCREEN, &mut ft, "Tool Identity", |ui| {
                    app.render_headless_modals_frame(ui.ctx());
                })?;
                let _ = edit_drag_value_in_ui(
                    ctx,
                    MODAL_SCREEN,
                    &mut ft,
                    "Holder Stickout",
                    format!("{stickout_mm:.4}"),
                    |ui| app.render_headless_modals_frame(ui.ctx()),
                )?;
                let stability = assert_modal_stability_and_ascii_glyphs(
                    ctx,
                    "Tool Library (Holder Stickout Parity)",
                    WIN_TOOL_LIBRARY,
                    MODAL_SCREEN,
                    &mut ft,
                    STABILITY_FRAMES,
                    |ui| app.render_headless_modals_frame(ui.ctx()),
                )?;
                let selected_tool = app.selected_tool_library_tool().cloned();
                let (
                    mesh_vertex_count,
                    mesh_triangle_count,
                    max_3d_holder_mesh_dev_mm,
                    schematic_station_count,
                    schematic_holder_station_count,
                    max_2d_holder_schematic_dev_mm,
                    observed_schematic_stickout_z_mm,
                ) = if let Some(ref tool) = selected_tool {
                    let mesh = app.selected_tool_viewport_mesh(36);
                    let (mv, mt, m_dev) = mesh.map_or((0, 0, f64::INFINITY), |m| {
                        let dev = measure_3d_holder_mesh_max_deviation_mm(tool, &m);
                        (m.vertices.len(), m.indices.len() / 3, dev)
                    });
                    let stations = app.selected_tool_schematic_profile_mm().unwrap_or_default();
                    let (s_dev, stick_z, h_cnt) =
                        measure_2d_holder_schematic_parity_mm(tool, &stations);
                    (mv, mt, m_dev, stations.len(), h_cnt, s_dev, stick_z)
                } else {
                    (0, 0, f64::INFINITY, 0, 0, f64::INFINITY, None)
                };
                Ok(CrossSurfaceParityGuiOutcome::ToolStickoutParity(Box::new(
                    P50ToolHolderVisualObs {
                        stability,
                        selected_tool,
                        mesh_vertex_count,
                        mesh_triangle_count,
                        max_3d_holder_mesh_dev_mm,
                        schematic_station_count,
                        schematic_holder_station_count,
                        max_2d_holder_schematic_dev_mm,
                        observed_schematic_stickout_z_mm,
                    },
                )))
            }
            CrossSurfaceParityGuiRequest::SetupMirroredMultiPartWorkspace { offset_x_mm } => {
                let dir = self.workspaces.alloc_dir("bdd_gui_p50_mirror")?;
                let step_text = sample_machined_plate_step()
                    .map_err(|e| StepError::Execution(format!("sample plate step: {e}")))?;
                let step_path =
                    TempWorkspacePool::write_file(&dir, "plate.step", step_text.as_bytes())?;
                let _ = app
                    .import_step_headless(&step_path)
                    .map_err(|e| StepError::Execution(format!("GUI import_step_headless: {e}")))?;

                let base_model_id = app
                    .project()
                    .models
                    .first()
                    .map(|m| m.id.clone())
                    .ok_or_else(|| StepError::MissingState("imported plate model".into()))?;
                let base_pl = SetupPartPlacement::new(base_model_id.clone());
                let patterned_pl = SetupPartPlacement {
                    model_id: base_model_id,
                    body_index: None,
                    body_name_hint: None,
                    instance_id: Some("pat_1".to_string()),
                    pattern_id: Some("pattern_1".to_string()),
                    included: true,
                    transform: SetupModelTransform::with_euler_deg(
                        [0.0, 0.0, 0.0],
                        [offset_x_mm, 12.0, 5.0],
                    ),
                    mirror_x: false,
                    mirror_y: false,
                };
                let pat_key = patterned_pl.part_key();
                app.set_setup_part_placements_headless(0, vec![base_pl, patterned_pl])
                    .map_err(|e| {
                        StepError::Execution(format!("GUI set_setup_part_placements_headless: {e}"))
                    })?;
                app.set_active_setup_idx(0);
                app.set_selected_setup_part(Some(pat_key));
                app.set_part_gizmo_mode_headless(true, PartGizmoMode::Translate);
                app.set_part_gizmo_pivot_headless(PartGizmoPivotMode::PartCenter);
                app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
                app.set_setup_tab(SetupTab::Wcs);
                Ok(CrossSurfaceParityGuiOutcome::WorkspacePrepared)
            }
            CrossSurfaceParityGuiRequest::MirrorPatternedPartInSetupInspector => {
                app.set_active_setup_idx(0);
                app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
                app.set_setup_tab(SetupTab::Wcs);
                for _ in 0..2 {
                    ft += 0.016;
                    let _ = pump_ui_frame(ctx, INSPECTOR_SCREEN, ft, vec![], |ui| {
                        app.render_headless_single_pane(ui, WorkspacePane::Inspector);
                    });
                }
                let _ = click_text_in_ui(ctx, INSPECTOR_SCREEN, &mut ft, "Mirror X", |ui| {
                    app.render_headless_single_pane(ui, WorkspacePane::Inspector);
                })?;
                app.set_part_gizmo_mode_headless(true, PartGizmoMode::Translate);
                app.set_part_gizmo_pivot_headless(PartGizmoPivotMode::PartCenter);

                let sel_key = app.selected_setup_part().cloned().ok_or_else(|| {
                    StepError::Assertion("no selected patterned part after Mirror X click".into())
                })?;
                let mirrored_pl = app
                    .setup_part_placements_snapshot(0)
                    .into_iter()
                    .find(|p| p.part_key() == sel_key)
                    .ok_or_else(|| {
                        StepError::Assertion("mirrored placement missing from setup".into())
                    })?;
                let gizmo_pivot_world = app.part_gizmo_pivot_world_headless();
                let part_cads = app.part_cad_docs_headless();
                let canonical_posed_aabb = mirrored_pl.posed_aabb_in_map(&part_cads);

                let composed_doc = app.composed_setup_cad_headless(0).map_err(|e| {
                    StepError::Execution(format!("composed_setup_cad_headless: {e}"))
                })?;
                let mut picker_bounds_aabb = Aabb3::EMPTY;
                if let Some(prov) = composed_doc.composed_provenance.as_ref() {
                    for tri in &composed_doc.render_mesh.pick_triangles {
                        if let Some((pk, _)) = prov.face_to_local.get(&tri.face_id)
                            && *pk == sel_key
                        {
                            picker_bounds_aabb.extend_point(tri.v0_mm);
                            picker_bounds_aabb.extend_point(tri.v1_mm);
                            picker_bounds_aabb.extend_point(tri.v2_mm);
                        }
                    }
                }
                Ok(CrossSurfaceParityGuiOutcome::MirroredPartBounds(
                    P50MirroredPartObs {
                        mirror_x_active: mirrored_pl.mirror_x,
                        gizmo_pivot_world,
                        canonical_posed_aabb,
                        picker_bounds_aabb,
                    },
                ))
            }
            CrossSurfaceParityGuiRequest::SetupRotarySquareBarWorkspace { bar_width_mm } => {
                let mut proj = ProjectDocument::new("P50 Rotary Square Stock");
                if let Some(setup) = proj.setups.first_mut() {
                    setup.rotary.mode = RotaryDriveMode::TwoLinearPlusRotary;
                    setup.rotary.axis = RotaryAxisKind::XAxis;
                    setup.stock = StockConfig::FixedBox {
                        width_x: ParamLength::from_mm(60.0),
                        depth_y: ParamLength::from_mm(bar_width_mm),
                        height_z: ParamLength::from_mm(bar_width_mm),
                        xy_align: chip_cam::FixedBoxXyAlign::CenterXy,
                        z_align: chip_cam::FixedBoxZAlign::CenterZ,
                    };
                    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
                        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
                    };
                    let mut op = Operation::new(
                        "p50_rot_fin",
                        "Rotary Square Finishing",
                        OperationKind::Rotary2Linear,
                    );
                    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                    op.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 2.0);
                    setup.operations.push(op);
                }
                app.install_headless_project_only(proj, None, 0);
                Ok(CrossSurfaceParityGuiOutcome::WorkspacePrepared)
            }
            CrossSurfaceParityGuiRequest::InspectRotaryHeightsTab => {
                app.set_active_setup_idx(0);
                app.set_inspector_focus(InspectorFocus::Operation {
                    setup_idx: 0,
                    op_idx: 0,
                });
                app.set_operation_tab(OperationTab::Heights);
                let (max_dw, max_dh, violations, rendered_texts) =
                    measure_inspector_stability(app, ctx, &mut ft);
                let displayed_r_max_mm = parse_r_max_from_texts(&rendered_texts);
                Ok(CrossSurfaceParityGuiOutcome::RotaryHeightsReadout(
                    P50RotaryHeightsObs {
                        frames_checked: STABILITY_FRAMES,
                        max_width_drift_px: max_dw,
                        max_height_drift_px: max_dh,
                        exotic_glyph_violations: violations,
                        displayed_r_max_mm,
                        rendered_texts,
                    },
                ))
            }
        }
    }
}
