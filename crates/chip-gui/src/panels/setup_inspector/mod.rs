pub mod clearances_card;
#[cfg(test)]
mod clearances_tests;
mod fixture_plate_editor;
mod fixtures_catalog_editors;
mod fixtures_tab;
mod heights_tab;
pub mod nesting_patterns_card;
#[cfg(test)]
mod nesting_patterns_tests;
pub(crate) mod part_placements_card;
pub mod resolved_summary_card;
mod rotary_tab;
mod stock_tab;
mod wcs_tab;

pub use nesting_patterns_card::{
    GuiGrainMode, GuiMirrorAxis, GuiPatternMode, NestingCardSection, SetupNestingFormState,
    SetupNestingUiState, format_nest_report_summary,
};

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::hash::Hash;
use std::path::Path;
use std::sync::Arc;

use chip_cad::{
    BodyId, CadDocument, ModelTransform, PartKey, euler_xyz_deg_to_rotation_matrix,
    rotation_matrix_to_xyz_euler_deg,
};
use chip_cam::{
    AxisAnchor, BoxAnchor27, FixtureBody, MirrorPlane, PartPatternSpec, ResolvedFixtureSolid,
    ResolvedSetup, RotaryConfig, Setup, SetupHeights, SetupModelTransform, SetupPartPlacement,
    SheetNestSpec, StockConfig, StockTransform, WcsConfig, WorkOffsetSlot,
};
use chip_machines::MachineDefinition;
use chip_math::{DVec3, EvalContext};
use chip_post::{PostProfileSource, load_available_post_profiles};
use chip_project::{CommandOutcome, ModelEntry, ProjectCommand, ProjectSession, QueryContext};

use crate::{
    panels::{SetupTab, ViewportPickMode},
    widgets::{
        BannerKind, COMBO_COL_WIDTH, INPUT_COL_WIDTH, active_pick_banner, empty_inspector_notice,
        grid_row, inline_banner, inspector_grid, inspector_scroll_area, inspector_tab_bar,
        section_card, static_card,
    },
};

use self::{
    fixtures_tab::{FixturesTabCtx, show_fixtures_tab},
    heights_tab::{HeightsTabCtx, show_heights_tab},
    rotary_tab::show_rotary_tab,
    stock_tab::{StockTabView, show_stock_tab},
    wcs_tab::{LegacyPoseAction, WcsTabCtx, show_wcs_tab},
};

/// Actions emitted by [`show_setup_inspector`] for the parent `ChipCutterApp`.
#[derive(Debug, Default, Clone, Copy)]
pub struct SetupInspectorResult {
    pub align_camera_requested: bool,
    pub model_transform_changed: bool,
    pub part_placements_changed: bool,
    pub fit_camera_requested: bool,
}

/// Optional multi-part / multi-body state passed to [`show_setup_inspector`] for per-part
/// inclusion, independent placement, Quick Arrange, patterned instancing, 2D sheet nesting,
/// and 3D transform gizmo controls.
pub struct SetupMultiPartCtx<'a> {
    pub part_cads: &'a BTreeMap<String, Arc<CadDocument>>,
    pub selected_setup_part: &'a mut Option<PartKey>,
    pub part_gizmo: &'a mut crate::viewport::gizmos::PartTransformGizmoState,
    pub nesting_ui: Option<&'a mut SetupNestingUiState>,
}

/// Live rapid-avoidance and collision summary shown inside the `[Fixtures]` Setup tab (`M61`).
#[derive(Debug, Clone, Copy, Default)]
pub struct FixtureSafetySummary {
    pub rapid_lifts_inserted: usize,
    pub max_lifted_z_wcs: f64,
    pub colliding_fixture_count: usize,
}

/// Context passed to [`show_setup_inspector`].
pub struct SetupInspectorCtx<'a> {
    pub doc_session: &'a mut ProjectSession,
    pub setup_idx: usize,
    pub project_dir: Option<&'a Path>,
    pub cad_doc: Option<&'a CadDocument>,
    pub resolved: Option<Result<&'a ResolvedSetup, &'a str>>,
    pub resolved_fixtures: &'a [ResolvedFixtureSolid],
    pub fixture_safety: FixtureSafetySummary,
    pub tab: &'a mut SetupTab,
    pub pick_mode: &'a mut ViewportPickMode,
    pub selected_fixture_idx: &'a mut Option<usize>,
    pub show_fixtures: &'a mut bool,
    pub show_27pt_dots: &'a mut bool,
    pub show_z_planes: &'a mut bool,
    pub machines: &'a [MachineDefinition],
    pub open_machine_manager: &'a mut bool,
    pub open_post_inspector: &'a mut Option<String>,
    pub machine_changed: &'a mut bool,
    pub switch_machine_id: &'a mut Option<String>,
    pub import_fixture_requested: &'a mut bool,
    pub open_flip_jig_wizard: &'a mut bool,
    pub open_fixture_plate_wizard: &'a mut bool,
    pub open_soft_jaw_wizard: &'a mut bool,
    pub multi_part: Option<SetupMultiPartCtx<'a>>,
}

/// Lightweight pre-edit snapshot of only the Setup's header & WCS/Stock/Fixtures/Post/Heights
/// fields (never cloning `project.tools` or `setup.operations` on idle 60 FPS frames!).
struct SetupParamsSnapshot {
    name: String,
    target_bodies: Vec<BodyId>,
    model_transform: SetupModelTransform,
    part_placements: Vec<SetupPartPlacement>,
    part_patterns: Vec<PartPatternSpec>,
    sheet_nest: Option<SheetNestSpec>,
    wcs_slot: WorkOffsetSlot,
    post_profile: String,
    wcs: WcsConfig,
    stock: StockConfig,
    stock_transform: StockTransform,
    carryover_from_setup_id: Option<String>,
    rotary: RotaryConfig,
    heights: SetupHeights,
    fixtures: Vec<FixtureBody>,
    auto_avoid_fixtures_on_rapids: bool,
    emit_probe_datum_macro: bool,
}

impl SetupParamsSnapshot {
    fn capture(setup: &Setup) -> Self {
        Self {
            name: setup.name.clone(),
            target_bodies: setup.target_bodies.clone(),
            model_transform: setup.model_transform,
            part_placements: setup.part_placements.clone(),
            part_patterns: setup.part_patterns.clone(),
            sheet_nest: setup.sheet_nest.clone(),
            wcs_slot: setup.wcs_slot,
            post_profile: setup.post_profile.clone(),
            wcs: setup.wcs.clone(),
            stock: setup.stock.clone(),
            stock_transform: setup.stock_transform,
            carryover_from_setup_id: setup.carryover_from_setup_id.clone(),
            rotary: setup.rotary.clone(),
            heights: setup.heights.clone(),
            fixtures: setup.fixtures.clone(),
            auto_avoid_fixtures_on_rapids: setup.auto_avoid_fixtures_on_rapids,
            emit_probe_datum_macro: setup.emit_probe_datum_macro,
        }
    }

    fn restore_into(self, setup: &mut Setup) {
        setup.name = self.name;
        setup.target_bodies = self.target_bodies;
        setup.model_transform = self.model_transform;
        setup.part_placements = self.part_placements;
        setup.part_patterns = self.part_patterns;
        setup.sheet_nest = self.sheet_nest;
        setup.wcs_slot = self.wcs_slot;
        setup.post_profile = self.post_profile;
        setup.wcs = self.wcs;
        setup.stock = self.stock;
        setup.stock_transform = self.stock_transform;
        setup.carryover_from_setup_id = self.carryover_from_setup_id;
        setup.rotary = self.rotary;
        setup.heights = self.heights;
        setup.fixtures = self.fixtures;
        setup.auto_avoid_fixtures_on_rapids = self.auto_avoid_fixtures_on_rapids;
        setup.emit_probe_datum_macro = self.emit_probe_datum_macro;
    }
}

/// Renders the tabbed **Setup Inspector** (`[WCS & Post]`, `[Stock]`, `[Fixtures]`, `[4th Axis]`, `[Heights]`).
pub fn show_setup_inspector(ui: &mut egui::Ui, ctx: SetupInspectorCtx<'_>) -> SetupInspectorResult {
    let SetupInspectorCtx {
        doc_session,
        setup_idx,
        project_dir,
        cad_doc,
        resolved,
        resolved_fixtures,
        fixture_safety,
        tab,
        pick_mode,
        selected_fixture_idx,
        show_fixtures,
        show_27pt_dots,
        show_z_planes,
        machines,
        open_machine_manager,
        open_post_inspector,
        machine_changed,
        switch_machine_id,
        import_fixture_requested,
        open_flip_jig_wizard,
        open_fixture_plate_wizard,
        open_soft_jaw_wizard,
        mut multi_part,
    } = ctx;

    let mut result = SetupInspectorResult::default();
    if setup_idx >= doc_session.doc().setups.len() {
        empty_inspector_notice(ui, "No Setup selected.");
        return result;
    }

    let setup_id = doc_session.doc().setups[setup_idx].id.clone();
    let current_name = doc_session.doc().setups[setup_idx].name.clone();
    let edit_id = ui.make_persistent_id(("setup_name_edit", setup_idx, &setup_id));
    let draft_id = ui.make_persistent_id(("setup_name_draft", setup_idx, &setup_id));
    let err_id = ui.make_persistent_id(("setup_name_err", setup_idx, &setup_id));
    let d1_err_id = ui.make_persistent_id(("setup_d1_err", setup_idx, &setup_id));
    let had_focus = ui.ctx().memory(|m| m.has_focus(edit_id));
    let mut name_draft = if had_focus {
        ui.ctx()
            .data_mut(|d| d.get_temp::<String>(draft_id))
            .unwrap_or_else(|| current_name.clone())
    } else {
        current_name.clone()
    };
    let mut name_err = ui.ctx().data_mut(|d| d.get_temp::<String>(err_id));
    let mut d1_err = ui.ctx().data_mut(|d| d.get_temp::<String>(d1_err_id));
    let mut pending_rename: Option<String> = None;
    let mut pending_d1_cmds: Vec<ProjectCommand> = Vec::new();

    // Query Part A3 Resolved Setup Summary & Tool B3 Setup Layout Clearances through
    // `ProjectSession::query` before taking transitional mutable borrow, memoized per setup
    // signature so idle 60 FPS frames perform zero `CadDocument` clones or recomputation.
    type CachedSetupQueries = (
        u64,
        Result<chip_project::SetupInspectionReport, String>,
        Result<chip_project::SetupClearanceReport, String>,
    );
    let (resolved_summary_report, clearances_report) = {
        use std::hash::Hasher as _;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        setup_idx.hash(&mut h);
        chip_project::hash_serde(&doc_session.doc().setups[setup_idx], &mut h);
        chip_project::hash_serde(&doc_session.doc().display_units, &mut h);
        cad_doc.map(std::ptr::from_ref).hash(&mut h);
        if let Some(mp) = multi_part.as_ref() {
            mp.part_cads.len().hash(&mut h);
            for (k, v) in mp.part_cads {
                k.hash(&mut h);
                Arc::as_ptr(v).hash(&mut h);
            }
        }
        project_dir.hash(&mut h);
        let cache_sig = h.finish();
        let cache_id = ui.make_persistent_id(("setup_p54_query_cache", setup_idx));
        let cached: Option<CachedSetupQueries> = ui.ctx().data_mut(|d| d.get_temp(cache_id));

        if let Some((sig, summary, clearances)) = cached
            && sig == cache_sig
        {
            (summary, clearances)
        } else {
            let part_cads_owned: Option<BTreeMap<String, CadDocument>> = multi_part
                .as_ref()
                .filter(|mp| !mp.part_cads.is_empty())
                .map(|mp| {
                    mp.part_cads
                        .iter()
                        .map(|(k, v)| (k.clone(), (**v).clone()))
                        .collect()
                });
            let mut qctx = QueryContext::empty();
            if let Some(doc) = cad_doc {
                qctx = qctx.with_primary_cad(doc);
            }
            if let Some(docs) = part_cads_owned.as_ref() {
                qctx = qctx.with_cad_docs(docs);
            }
            if let Some(dir) = project_dir {
                qctx = qctx.with_project_dir(dir);
            }
            let summary =
                resolved_summary_card::query_setup_inspection(doc_session, setup_idx, &qctx);
            let clearances = clearances_card::query_setup_clearances(doc_session, setup_idx, &qctx);
            ui.ctx().data_mut(|d| {
                d.insert_temp(cache_id, (cache_sig, summary.clone(), clearances.clone()));
            });
            (summary, clearances)
        }
    };

    {
        let (project, history) = doc_session.legacy_doc_and_history_mut();
        let display_unit = project.display_units;
        let pre_setup = SetupParamsSnapshot::capture(&project.setups[setup_idx]);
        let mut mutated_label: Option<&'static str> = None;
        let legacy_pose_model: Option<(usize, ModelTransform)> =
            project.primary_part_model_index().and_then(|m_idx| {
                let xf = project.models.get(m_idx)?.transform;
                let has_legacy_rigid_pose = xf.rotate_deg.iter().any(|v| v.abs() > 1e-9)
                    || xf.translate_mm.iter().any(|v| v.abs() > 1e-9);
                has_legacy_rigid_pose.then_some((m_idx, xf))
            });
        let mut legacy_pose_action: Option<LegacyPoseAction> = None;
        let mut batch_action: Option<part_placements_card::PartPlacementBatchAction> = None;

        static_card(ui, None, |ui| {
            let setup = &mut project.setups[setup_idx];
            inspector_grid(ui, ("setup_hdr_grid", setup_idx), |ui| {
                grid_row(
                    ui,
                    "Setup Name",
                    Some("Clamping setup title emitted in G-code headers"),
                    |ui| {
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut name_draft)
                                .id(edit_id)
                                .desired_width(INPUT_COL_WIDTH),
                        );
                        if resp.changed() {
                            name_err = None;
                        }
                        let esc_pressed = ui.input(|i| i.key_pressed(egui::Key::Escape));
                        let enter_pressed = ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if resp.lost_focus() && esc_pressed {
                            name_draft = current_name.clone();
                            name_err = None;
                        } else if resp.lost_focus() || (resp.has_focus() && enter_pressed) {
                            pending_rename = Some(name_draft.clone());
                        }
                        let tip = "Align viewport camera to this Setup's +Z axis";
                        if ui.small_button("Align Top").on_hover_text(tip).clicked() {
                            result.align_camera_requested = true;
                        }
                    },
                );
                render_work_offset_row(
                    ui,
                    ("wcs_slot_hdr_cb", setup_idx),
                    &mut setup.wcs_slot,
                    &mut mutated_label,
                );
            });
            if let Some(err_msg) = &name_err {
                ui.add_space(4.0);
                inline_banner(ui, BannerKind::Error, err_msg);
            }
            if let Some(err_msg) = &d1_err {
                ui.add_space(4.0);
                inline_banner(ui, BannerKind::Error, err_msg);
            }

            ui.add_space(4.0);
            ui.separator();
            ui.add_space(2.0);
            let fix_count = setup.fixtures.len();
            let fix_lbl = if fix_count > 0 {
                format!("Fixtures ({fix_count})")
            } else {
                "Fixtures".to_string()
            };
            inspector_tab_bar(
                ui,
                tab,
                &[
                    (SetupTab::Wcs, "WCS & Post"),
                    (SetupTab::Stock, "Stock"),
                    (SetupTab::Fixtures, fix_lbl.as_str()),
                    (SetupTab::Rotary, "4th Axis"),
                    (SetupTab::Heights, "Heights"),
                ],
            );
        });

        let eval_ctx = match resolved {
            Some(Ok(rs)) => rs.eval_context(display_unit),
            _ => EvalContext::new(display_unit),
        };

        inspector_scroll_area(
            ui,
            ("setup_inspector_scroll", setup_idx, *tab as u8),
            |ui| {
                if let Some(Err(err_msg)) = &resolved {
                    inline_banner(ui, BannerKind::Error, *err_msg);
                    ui.add_space(5.0);
                }
                active_pick_banner(ui, pick_mode, |m| is_setup_wcs_pick_mode(*m, setup_idx));

                if *tab == SetupTab::Wcs && !machines.is_empty() {
                    let current_mid = project.effective_machine_id().to_string();
                    let current_machine = machines
                        .iter()
                        .find(|m| m.id.eq_ignore_ascii_case(&current_mid))
                        .or_else(|| machines.first());
                    let mut picked_machine: Option<String> = None;
                    let mut apply_defaults_clicked = false;
                    section_card(
                        ui,
                        ("setup_machine_card", setup_idx),
                        "Target CNC Machine",
                        true,
                        |ui| {
                            inspector_grid(ui, ("setup_machine_grid", setup_idx), |ui| {
                                grid_row(
                                    ui,
                                    "Machine",
                                    Some(
                                        "Target CNC machine envelope, spindle limits, kinematics, & tool set",
                                    ),
                                    |ui| {
                                        let label = current_machine
                                            .map_or(current_mid.as_str(), |m| m.name.as_str());
                                        egui::ComboBox::from_id_salt(("setup_machine_cb", setup_idx))
                                    .width(COMBO_COL_WIDTH)
                                    .truncate()
                                    .selected_text(label)
                                    .show_ui(ui, |ui| {
                                        for m in machines {
                                            let tag = if m.is_builtin {
                                                "[Built-In]"
                                            } else {
                                                "[Custom]"
                                            };
                                            if ui
                                                .selectable_label(
                                                    m.id.eq_ignore_ascii_case(&current_mid),
                                                    format!("{} {}", m.name, tag),
                                                )
                                                .clicked()
                                            {
                                                picked_machine = Some(m.id.clone());
                                            }
                                        }
                                    })
                                    .response
                                    .on_hover_text(
                                        "Select target CNC machine profile (travel limits, RPM range, kinematics, and machine tool set)",
                                    );
                                    },
                                );
                            });
                            if let Some(m) = current_machine {
                                ui.small(format!(
                                "Travel {:.0}×{:.0}×{:.0} mm | {:.0}–{:.0} RPM | {} tools | Post: {}",
                                m.travel_mm.x_mm,
                                m.travel_mm.y_mm,
                                m.travel_mm.z_mm,
                                m.spindle.min_rpm,
                                m.spindle.max_rpm,
                                m.tools.len(),
                                m.default_post_profile
                            ));
                            }
                            ui.add_space(2.0);
                            ui.horizontal_wrapped(|ui| {
                            if ui
                                .small_button("Apply Defaults")
                                .on_hover_text(
                                    "Apply this machine's default post-processor and 4th-axis chuck dimensions to setups",
                                )
                                .clicked()
                            {
                                apply_defaults_clicked = true;
                            }
                            if ui
                                .small_button("Manage Machines…")
                                .on_hover_text(
                                    "Open Machine Manager to inspect, clone, export, or import .machine.toml profiles",
                                )
                                .clicked()
                            {
                                *open_machine_manager = true;
                            }
                        });
                        },
                    );

                    if let Some(new_mid) = picked_machine {
                        if !new_mid.eq_ignore_ascii_case(&current_mid) {
                            *switch_machine_id = Some(new_mid);
                        }
                    } else if apply_defaults_clicked && let Some(m) = current_machine {
                        history.record_before_edit("Apply Machine Defaults", None, project);
                        project.apply_machine_defaults(m, true);
                        *machine_changed = true;
                    }
                }

                let part_models: Vec<ModelEntry> = if *tab == SetupTab::Wcs {
                    project
                        .models
                        .iter()
                        .filter(|m| m.role == chip_project::ModelRole::Part)
                        .cloned()
                        .collect()
                } else {
                    Vec::new()
                };
                let fixture_models: Vec<ModelEntry> = if *tab == SetupTab::Fixtures {
                    project.fixture_models().cloned().collect()
                } else {
                    Vec::new()
                };
                let preceding_setups: Vec<(String, String, bool)> = if *tab == SetupTab::Stock
                    && setup_idx > 0
                {
                    project.setups[..setup_idx]
                        .iter()
                        .map(|s| {
                            let all_clean = s.operations.iter().all(|o| {
                                o.suppressed || o.runtime_status == chip_cam::OperationStatus::Clean
                            });
                            (s.id.clone(), s.name.clone(), all_clean)
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                let active_machine_id = project.effective_machine_id().to_string();
                let setup = &mut project.setups[setup_idx];
                match *tab {
                    SetupTab::Wcs => show_wcs_tab(
                        ui,
                        WcsTabCtx {
                            setup,
                            setup_idx,
                            project_dir,
                            cad_doc,
                            part_models: &part_models,
                            multi_part: multi_part.as_mut(),
                            eval_ctx: &eval_ctx,
                            display_unit,
                            resolved,
                            pick_mode,
                            show_27pt_dots,
                            open_post_inspector,
                            legacy_pose: legacy_pose_model.map(|(_, xf)| xf),
                            legacy_pose_action: &mut legacy_pose_action,
                            mutated_label: &mut mutated_label,
                            batch_action: &mut batch_action,
                        },
                    ),
                    SetupTab::Stock => show_stock_tab(
                        ui,
                        setup,
                        StockTabView {
                            setup_idx,
                            is_pure_2d: cad_doc.is_none(),
                            eval_ctx: &eval_ctx,
                            display_unit,
                            resolved,
                            preceding_setups: &preceding_setups,
                        },
                        pick_mode,
                        &mut mutated_label,
                    ),
                    SetupTab::Fixtures => show_fixtures_tab(
                        ui,
                        FixturesTabCtx {
                            setup,
                            setup_idx,
                            fixture_models: &fixture_models,
                            eval_ctx: &eval_ctx,
                            display_unit,
                            resolved,
                            resolved_fixtures,
                            fixture_safety,
                            selected_fixture_idx,
                            show_fixtures,
                            pick_mode,
                            import_fixture_requested,
                            open_flip_jig_wizard,
                            open_fixture_plate_wizard,
                            open_soft_jaw_wizard,
                            mutated_label: &mut mutated_label,
                        },
                    ),
                    SetupTab::Rotary => show_rotary_tab(
                        ui,
                        setup,
                        setup_idx,
                        &active_machine_id,
                        &eval_ctx,
                        display_unit,
                        resolved,
                        selected_fixture_idx,
                        show_fixtures,
                        &mut mutated_label,
                    ),
                    SetupTab::Heights => show_heights_tab(
                        ui,
                        HeightsTabCtx {
                            setup,
                            setup_idx,
                            eval_ctx: &eval_ctx,
                            display_unit,
                            resolved,
                            show_z_planes,
                            mutated_label: &mut mutated_label,
                        },
                    ),
                }

                // Part A3: Unified Resolved Setup Summary Card (`ProjectQuery::InspectSetup`)
                resolved_summary_card::show_resolved_summary_card(
                    ui,
                    setup_idx,
                    &resolved_summary_report,
                    display_unit,
                    *tab == SetupTab::Wcs,
                );

                // Tool B3: Setup Layout & Workholding Clearances Card (`ProjectQuery::MeasureSetupClearances`)
                clearances_card::show_setup_clearances_card(
                    ui,
                    setup_idx,
                    &clearances_report,
                    display_unit,
                    matches!(*tab, SetupTab::Wcs | SetupTab::Fixtures),
                );
            },
        );

        if let Some(action) = batch_action
            && let Some(mp) = multi_part.as_mut()
        {
            let part_cads_owned: std::collections::BTreeMap<String, CadDocument> = mp
                .part_cads
                .iter()
                .map(|(k, v)| (k.clone(), (**v).clone()))
                .collect();
            let setup_id_str = project.setups[setup_idx].id.clone();
            let mut pre_doc = project.clone();
            pre_setup.restore_into(&mut pre_doc.setups[setup_idx]);
            match action {
                part_placements_card::PartPlacementBatchAction::Arrange {
                    options,
                    undo_label,
                } => {
                    if chip_project::arrange_setup_parts(
                        project,
                        setup_idx,
                        &part_cads_owned,
                        &options,
                    )
                    .is_ok()
                    {
                        history.record_before_edit(undo_label, None, &pre_doc);
                        result.part_placements_changed = true;
                    }
                }
                part_placements_card::PartPlacementBatchAction::Align {
                    mode,
                    part_selectors,
                    reference_part,
                    undo_label,
                } => {
                    if chip_project::align_setup_parts(
                        project,
                        setup_idx,
                        &part_cads_owned,
                        mode,
                        &part_selectors,
                        reference_part.as_deref(),
                    )
                    .is_ok()
                    {
                        history.record_before_edit(undo_label, None, &pre_doc);
                        result.part_placements_changed = true;
                    }
                }
                part_placements_card::PartPlacementBatchAction::ApplyPattern {
                    request,
                    undo_label,
                } => {
                    let apply_res = match request {
                        nesting_patterns_card::GuiPatternApplyRequest::Single(spec) => {
                            chip_project::apply_part_pattern(
                                project,
                                setup_idx,
                                &part_cads_owned,
                                spec,
                            )
                            .map(|_| ())
                            .map_err(|e| e.to_string())
                        }
                        nesting_patterns_card::GuiPatternApplyRequest::MirrorXY {
                            source,
                            offset_mm,
                            keep_original,
                        } => {
                            let pid_x = chip_project::next_pattern_id(
                                &project.setups[setup_idx],
                                "mirror_x",
                            );
                            let spec_x = PartPatternSpec::Mirror {
                                pattern_id: pid_x.clone(),
                                source: source.clone(),
                                plane: MirrorPlane::Yz,
                                offset_mm,
                                keep_original,
                            };
                            let step1 = chip_project::apply_part_pattern(
                                project,
                                setup_idx,
                                &part_cads_owned,
                                spec_x,
                            );
                            match step1 {
                                Err(e) => Err(e.to_string()),
                                Ok(_) => {
                                    let pid_y = chip_project::next_pattern_id(
                                        &project.setups[setup_idx],
                                        "mirror_y",
                                    );
                                    let spec_y = PartPatternSpec::Mirror {
                                        pattern_id: pid_y,
                                        source: source.clone(),
                                        plane: MirrorPlane::Xz,
                                        offset_mm,
                                        keep_original,
                                    };
                                    match chip_project::apply_part_pattern(
                                        project,
                                        setup_idx,
                                        &part_cads_owned,
                                        spec_y,
                                    ) {
                                        Err(e) => {
                                            *project = pre_doc.clone();
                                            Err(e.to_string())
                                        }
                                        Ok(_) => {
                                            let pid_xy = chip_project::next_pattern_id(
                                                &project.setups[setup_idx],
                                                "mirror_xy",
                                            );
                                            let mirrored_x_src =
                                                source.with_instance(format!("{pid_x}_mirror_x"));
                                            let spec_xy = PartPatternSpec::Mirror {
                                                pattern_id: pid_xy,
                                                source: mirrored_x_src,
                                                plane: MirrorPlane::Xz,
                                                offset_mm,
                                                keep_original: true,
                                            };
                                            match chip_project::apply_part_pattern(
                                                project,
                                                setup_idx,
                                                &part_cads_owned,
                                                spec_xy,
                                            ) {
                                                Ok(_) => Ok(()),
                                                Err(e) => {
                                                    *project = pre_doc.clone();
                                                    Err(e.to_string())
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    };
                    match apply_res {
                        Ok(()) => {
                            history.record_before_edit(undo_label, None, &pre_doc);
                            result.part_placements_changed = true;
                            if let Some(nui) = mp.nesting_ui.as_deref_mut() {
                                nui.for_setup_mut(&setup_id_str).last_pattern_error = None;
                            }
                        }
                        Err(err_msg) => {
                            if let Some(nui) = mp.nesting_ui.as_deref_mut() {
                                nui.for_setup_mut(&setup_id_str).last_pattern_error = Some(err_msg);
                            }
                        }
                    }
                }
                part_placements_card::PartPlacementBatchAction::ClearPatterns { undo_label } => {
                    match chip_project::remove_part_pattern(project, setup_idx, None) {
                        Ok(_) => {
                            project.setups[setup_idx].sheet_nest = None;
                            history.record_before_edit(undo_label, None, &pre_doc);
                            result.part_placements_changed = true;
                            if let Some(nui) = mp.nesting_ui.as_deref_mut() {
                                let form = nui.for_setup_mut(&setup_id_str);
                                form.last_pattern_error = None;
                                form.last_nest_report = None;
                                form.last_nest_error = None;
                            }
                        }
                        Err(e) => {
                            if let Some(nui) = mp.nesting_ui.as_deref_mut() {
                                nui.for_setup_mut(&setup_id_str).last_pattern_error =
                                    Some(e.to_string());
                            }
                        }
                    }
                }
                part_placements_card::PartPlacementBatchAction::NestSheet { spec, undo_label } => {
                    match chip_project::nest_setup_sheet(
                        project,
                        setup_idx,
                        &part_cads_owned,
                        &spec,
                    ) {
                        Ok(report) => {
                            history.record_before_edit(undo_label, None, &pre_doc);
                            result.part_placements_changed = true;
                            if let Some(nui) = mp.nesting_ui.as_deref_mut() {
                                let form = nui.for_setup_mut(&setup_id_str);
                                form.last_nest_report = Some(report);
                                form.last_nest_error = None;
                            }
                        }
                        Err(e) => {
                            if let Some(nui) = mp.nesting_ui.as_deref_mut() {
                                nui.for_setup_mut(&setup_id_str).last_nest_error =
                                    Some(e.to_string());
                            }
                        }
                    }
                }
                part_placements_card::PartPlacementBatchAction::ClearNest { undo_label } => {
                    let _ = chip_project::remove_part_pattern(
                        project,
                        setup_idx,
                        Some(chip_project::SHEET_NEST_PATTERN_ID),
                    );
                    project.setups[setup_idx].sheet_nest = None;
                    project.mark_setup_and_carryover_dependents_dirty(setup_idx);
                    history.record_before_edit(undo_label, None, &pre_doc);
                    result.part_placements_changed = true;
                    if let Some(nui) = mp.nesting_ui.as_deref_mut() {
                        let form = nui.for_setup_mut(&setup_id_str);
                        form.last_nest_report = None;
                        form.last_nest_error = None;
                    }
                }
            }
        } else if let Some(action) = legacy_pose_action
            && let Some((model_idx, pre_transform)) = legacy_pose_model
        {
            match action {
                LegacyPoseAction::MigrateToSetup => {
                    let pre_setup_pose = pre_setup.model_transform;
                    let legacy_r = euler_xyz_deg_to_rotation_matrix(pre_transform.rotate_deg);
                    let legacy_t = DVec3::from_array(pre_transform.translate_mm);
                    let cur_r = pre_setup_pose.rotation_matrix();
                    let cur_t = DVec3::from_array(pre_setup_pose.translate_mm);
                    let composed_r = cur_r * legacy_r;
                    let composed_t = cur_r * legacy_t + cur_t;
                    let migrated_pose = SetupModelTransform::with_euler_deg(
                        rotation_matrix_to_xyz_euler_deg(composed_r),
                        [composed_t.x, composed_t.y, composed_t.z],
                    );
                    if migrated_pose.validate().is_ok() {
                        let mut pre_doc = project.clone();
                        pre_setup.restore_into(&mut pre_doc.setups[setup_idx]);
                        history.record_before_edit(
                            "Migrate Legacy Model Pose to Active Setup",
                            None,
                            &pre_doc,
                        );
                        project.models[model_idx].transform.rotate_deg = [0.0; 3];
                        project.models[model_idx].transform.translate_mm = [0.0; 3];
                        project.apply_setup_model_transform(setup_idx, migrated_pose);
                        for setup in &mut project.setups {
                            for op in &mut setup.operations {
                                op.mark_dirty();
                            }
                        }
                        result.model_transform_changed = true;
                        result.fit_camera_requested = true;
                    }
                }
                LegacyPoseAction::ClearLegacy => {
                    let mut pre_doc = project.clone();
                    pre_setup.restore_into(&mut pre_doc.setups[setup_idx]);
                    history.record_before_edit("Clear Legacy Model Pose", None, &pre_doc);
                    project.models[model_idx].transform.rotate_deg = [0.0; 3];
                    project.models[model_idx].transform.translate_mm = [0.0; 3];
                    for setup in &mut project.setups {
                        for op in &mut setup.operations {
                            op.mark_dirty();
                        }
                    }
                    result.model_transform_changed = true;
                    result.fit_camera_requested = true;
                }
            }
        } else if let Some(action) = mutated_label {
            let cur = &project.setups[setup_idx];
            let stock_changed = cur.stock != pre_setup.stock;
            let stock_transform_changed = cur.stock_transform != pre_setup.stock_transform;
            let wcs_slot_changed = cur.wcs_slot != pre_setup.wcs_slot;
            let wcs_changed = cur.wcs != pre_setup.wcs;
            let heights_changed = cur.heights != pre_setup.heights;
            let emit_probe_changed = cur.emit_probe_datum_macro != pre_setup.emit_probe_datum_macro;
            let rotary_changed = cur.rotary != pre_setup.rotary;
            let post_changed = cur.post_profile != pre_setup.post_profile;
            let target_bodies_changed = cur.target_bodies != pre_setup.target_bodies;
            let carryover_changed =
                cur.carryover_from_setup_id != pre_setup.carryover_from_setup_id;

            let fixtures_non_rotary_sync = if cur.fixtures == pre_setup.fixtures {
                false
            } else if rotary_changed {
                let mut expected = cur.clone();
                expected.fixtures = pre_setup.fixtures.clone();
                expected.sync_rotary_fixtures_from_rotary();
                cur.fixtures != expected.fixtures
            } else {
                true
            };
            let model_pose_changed = cur.model_transform != pre_setup.model_transform;
            let placements_changed = cur.part_placements != pre_setup.part_placements;
            let d4_d5_changed = model_pose_changed
                || placements_changed
                || cur.part_patterns != pre_setup.part_patterns
                || cur.sheet_nest != pre_setup.sheet_nest
                || cur.auto_avoid_fixtures_on_rapids != pre_setup.auto_avoid_fixtures_on_rapids
                || fixtures_non_rotary_sync;

            let any_d1_changed = stock_changed
                || stock_transform_changed
                || wcs_slot_changed
                || wcs_changed
                || heights_changed
                || emit_probe_changed
                || rotary_changed
                || post_changed
                || target_bodies_changed
                || carryover_changed;

            if !d4_d5_changed && any_d1_changed {
                if stock_changed || stock_transform_changed {
                    pending_d1_cmds.push(ProjectCommand::ConfigureSetupStock {
                        setup_idx,
                        stock: stock_changed.then(|| cur.stock.clone()),
                        stock_transform: stock_transform_changed.then_some(cur.stock_transform),
                    });
                }
                if wcs_slot_changed || wcs_changed || heights_changed || emit_probe_changed {
                    pending_d1_cmds.push(ProjectCommand::ConfigureSetupWcs {
                        setup_idx,
                        wcs_slot: wcs_slot_changed.then_some(cur.wcs_slot),
                        wcs: wcs_changed.then(|| Box::new(cur.wcs.clone())),
                        heights: heights_changed.then(|| cur.heights.clone()),
                        emit_probe_datum_macro: emit_probe_changed
                            .then_some(cur.emit_probe_datum_macro),
                    });
                }
                if rotary_changed {
                    pending_d1_cmds.push(ProjectCommand::ConfigureSetupRotary {
                        setup_idx,
                        rotary: cur.rotary.clone(),
                    });
                }
                if post_changed {
                    pending_d1_cmds.push(ProjectCommand::SetSetupPostProfile {
                        setup_idx,
                        post_profile: cur.post_profile.clone(),
                    });
                }
                if target_bodies_changed {
                    pending_d1_cmds.push(ProjectCommand::SetSetupTargetBodies {
                        setup_idx,
                        target_bodies: cur.target_bodies.clone(),
                    });
                }
                if carryover_changed {
                    pending_d1_cmds.push(ProjectCommand::SetSetupCarryover {
                        setup_idx,
                        carryover_from_setup_id: cur.carryover_from_setup_id.clone(),
                    });
                }
                pre_setup.restore_into(&mut project.setups[setup_idx]);
            } else {
                let post_only = action == "Change Post Profile";
                if placements_changed {
                    result.part_placements_changed = true;
                }
                let mut pre_doc = project.clone();
                pre_setup.restore_into(&mut pre_doc.setups[setup_idx]);
                history.record_before_edit(action, None, &pre_doc);
                if !post_only {
                    project.mark_setup_and_carryover_dependents_dirty(setup_idx);
                    if model_pose_changed {
                        let mt = project.setups[setup_idx].model_transform;
                        project.apply_setup_model_transform(setup_idx, mt);
                    }
                }
            }
        }
    }

    for cmd in pending_d1_cmds {
        match doc_session.execute(cmd) {
            Ok(_) => {
                d1_err = None;
            }
            Err(err) => {
                d1_err = Some(err.to_string());
                ui.ctx().request_repaint();
                break;
            }
        }
    }

    if let Some(submitted) = pending_rename {
        match doc_session.execute(ProjectCommand::RenameSetup {
            setup_idx,
            name: submitted,
        }) {
            Ok(CommandOutcome::SetupRenamed { new_name, .. }) => {
                name_draft = new_name;
                name_err = None;
            }
            Ok(_) => {
                name_err = None;
            }
            Err(_) => {
                name_draft = doc_session
                    .doc()
                    .setups
                    .get(setup_idx)
                    .map_or_else(String::new, |s| s.name.clone());
                name_err = Some("Setup name must not be empty.".to_string());
                ui.ctx().request_repaint();
            }
        }
    }
    ui.ctx().data_mut(|d| {
        d.insert_temp(draft_id, name_draft);
        if let Some(err) = name_err {
            d.insert_temp(err_id, err);
        } else {
            d.remove::<String>(err_id);
        }
        if let Some(err) = d1_err {
            d.insert_temp(d1_err_id, err);
        } else {
            d.remove::<String>(d1_err_id);
        }
    });

    result
}

pub(super) fn render_work_offset_row(
    ui: &mut egui::Ui,
    id_salt: impl Hash + Debug,
    wcs_slot: &mut WorkOffsetSlot,
    mutated_label: &mut Option<&'static str>,
) {
    grid_row(
        ui,
        "Work Offset",
        Some("Controller work coordinate slot (G54..G59.3)"),
        |ui| {
            egui::ComboBox::from_id_salt(id_salt)
                .width(COMBO_COL_WIDTH)
                .truncate()
                .selected_text(wcs_slot.label())
                .show_ui(ui, |ui| {
                    for slot in WorkOffsetSlot::ALL {
                        if ui
                            .selectable_value(wcs_slot, slot, slot.label())
                            .on_hover_text(format!("Use CNC work offset {}", slot.label()))
                            .changed()
                        {
                            *mutated_label = Some("Change Work Offset Slot");
                        }
                    }
                })
                .response
                .on_hover_text("Select CNC controller work coordinate offset (G54..G59.3)");
        },
    );
}

pub(super) fn is_setup_wcs_pick_mode(mode: ViewportPickMode, setup_idx: usize) -> bool {
    matches!(
        mode,
        ViewportPickMode::SetupWcsZ { setup_idx: s }
            | ViewportPickMode::SetupWcsX { setup_idx: s }
            | ViewportPickMode::SetupWcsXyPlane { setup_idx: s }
            | ViewportPickMode::SetupWcsXyPlaneXEdge { setup_idx: s }
            | ViewportPickMode::SetupWcsOriginFeature { setup_idx: s }
            | ViewportPickMode::PickSetupLayFlatFace { setup_idx: s }
            | ViewportPickMode::PickSetupAlignEdge { setup_idx: s, .. }
            | ViewportPickMode::PickStockAlignFace { setup_idx: s }
            | ViewportPickMode::PickStockAlignEdge { setup_idx: s, .. }
            if s == setup_idx
    )
}

pub(super) fn render_post_body(
    ui: &mut egui::Ui,
    setup: &mut Setup,
    setup_idx: usize,
    project_dir: Option<&Path>,
    open_post_inspector: &mut Option<String>,
    mutated_label: &mut Option<&'static str>,
) {
    let available_posts = load_available_post_profiles(project_dir);
    let active_prof = available_posts
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(&setup.post_profile));
    let selected_lbl = match active_prof {
        Some(p) if p.is_builtin => p.name.clone(),
        Some(p) => format!("{} [Custom]", p.name),
        None => post_profile_short_label(&setup.post_profile).to_string(),
    };

    inspector_grid(ui, ("setup_post_grid", setup_idx), |ui| {
        grid_row(
            ui,
            "Post Profile",
            Some("Target CNC controller dialect (.post.toml)"),
            |ui| {
                egui::ComboBox::from_id_salt(("setup_post_cb", setup_idx))
                    .width(COMBO_COL_WIDTH)
                    .truncate()
                    .selected_text(selected_lbl)
                    .show_ui(ui, |ui| {
                        for prof in &available_posts {
                            let lbl = if prof.is_builtin {
                                format!("{} ({})", prof.name, prof.id)
                            } else {
                                format!("{} ({}) [Custom]", prof.name, prof.id)
                            };
                            let tip = match prof.source {
                                PostProfileSource::BuiltIn => {
                                    "Select this built-in CNC controller post-processor dialect"
                                }
                                PostProfileSource::UserConfig => {
                                    "Select this custom post-processor profile from user configuration"
                                }
                                PostProfileSource::ProjectOrBundle => {
                                    "Select this custom post-processor profile bundled with the project"
                                }
                                PostProfileSource::ExplicitFile => {
                                    "Select this custom post-processor profile loaded from disk"
                                }
                            };
                            if ui
                                .selectable_value(&mut setup.post_profile, prof.id.clone(), lbl)
                                .on_hover_text(tip)
                                .changed()
                            {
                                *mutated_label = Some("Change Post Profile");
                            }
                        }
                    })
                    .response
                    .on_hover_text(
                        "Choose the CNC controller G-code post-processor profile for this Setup (built-in or custom .post.toml)",
                    );
            },
        );
    });

    ui.add_space(3.0);
    if ui
        .small_button("Inspect / Customize Post...")
        .on_hover_text(
            "Open the Post Profile Inspector / Customizer to view built-in dialect settings or clone to a custom .post.toml",
        )
        .clicked()
    {
        *open_post_inspector = Some(setup.post_profile.clone());
    }

    ui.add_space(4.0);
    let active_prof = available_posts
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(&setup.post_profile));
    let extended_slot = matches!(
        setup.wcs_slot,
        WorkOffsetSlot::G59_1 | WorkOffsetSlot::G59_2 | WorkOffsetSlot::G59_3
    );
    let blocks_extended_wcs =
        active_prof.map_or(setup.post_profile == "grbl", |p| !p.allow_extended_wcs);
    if extended_slot && blocks_extended_wcs {
        inline_banner(
            ui,
            BannerKind::Warn,
            "Standard GRBL 1.1 only supports G54-G59; switch to grblHAL or LinuxCNC for G59.1-G59.3.",
        );
    } else if let Some(prof) = active_prof
        && prof.source == PostProfileSource::ProjectOrBundle
    {
        inline_banner(
            ui,
            BannerKind::Warn,
            format!(
                "[Custom] Project post profile '{}' loaded from project directory - review G-code before machining.",
                prof.id
            ),
        );
    } else if let Some(prof) = active_prof
        && !prof.is_builtin
        && !prof.description.trim().is_empty()
    {
        inline_banner(
            ui,
            BannerKind::Info,
            format!("[Custom] {}", prof.description.trim()),
        );
    } else {
        inline_banner(
            ui,
            BannerKind::Info,
            post_profile_summary(&setup.post_profile),
        );
    }
}

fn post_profile_short_label(profile_id: &str) -> &str {
    match profile_id {
        "grbl" => "GRBL 1.1 / FluidNC",
        "grblhal_atc" => "grblHAL / FluidNC ATC",
        "carvera" => "Makera Carvera (3-Axis / M6)",
        "carvera_4axis" => "Makera Carvera 4-Axis (XYZA / G93)",
        "linuxcnc" => "LinuxCNC (RS274NGC)",
        "linuxcnc_4axis" => "LinuxCNC 4-Axis (XYZA / G93)",
        "grblhal_4axis" => "grblHAL / FluidNC 4-Axis (XYZA / G93)",
        "grbl_rotary_wrap" => "GRBL 3-Axis Rotary Wrap (Y-Swapped)",
        other => other,
    }
}

fn post_profile_summary(profile_id: &str) -> &'static str {
    match profile_id {
        "grbl" => {
            "Splits multi-tool jobs into separate .nc files; <=80 chars/line, expanded peck cycles."
        }
        "grblhal_atc" => {
            "Single .nc program with M6 tool-setter macro changes and expanded drill cycles."
        }
        "carvera" => {
            "Single .nc program for Makera Carvera / Air / Z1 with M6 tool changes, G28/M2 postamble, and no G53 Z0 retract."
        }
        "carvera_4axis" => {
            "4-axis Makera Carvera / Air / Z1 (.nc) with A/B/C rotary output, G93 inverse-time feed, M6 changes, G28/M2 postamble, and no G53 Z0 retract."
        }
        "linuxcnc" => {
            "RS274NGC (.ngc) with T# M6, G43 H# length offsets, G64 blending, and canned cycles."
        }
        "linuxcnc_4axis" => {
            "4-axis LinuxCNC RS274NGC (.ngc) with A/B/C rotary output, G93 inverse-time feed, M6 + G43 H#, and G64 blending."
        }
        "grblhal_4axis" => {
            "4-axis grblHAL / FluidNC (.nc) with A/B/C rotary output, G93 inverse-time feed, M6 macro, and <=80 chars/line."
        }
        "grbl_rotary_wrap" => {
            "3-axis GRBL (.nc) wrapping rotary angles onto the Y axis with split files per tool and <=80 chars/line."
        }
        _ => "Custom TOML post-processor profile configured for this Setup.",
    }
}

pub(super) fn show_27pt_xy_matrix(ui: &mut egui::Ui, anchor: &mut BoxAnchor27) -> bool {
    let mut changed = false;
    let tok = crate::theme::ThemeTokens::from_ui(ui);
    egui::Grid::new(ui.scope_id().with("box_anchor_3x3_xy"))
        .spacing([4.0, 3.0])
        .min_col_width(24.0)
        .show(ui, |ui| {
            for (row_lbl, y_name, y_code, y_a) in [
                ("Back +Y", "Back (+Y)", "B", AxisAnchor::Max),
                ("Mid Y", "Center Y", "M", AxisAnchor::Center),
                ("Front -Y", "Front (-Y)", "F", AxisAnchor::Min),
            ] {
                ui.colored_label(tok.text_muted, row_lbl);
                for (x_name, x_code, x_a) in [
                    ("Left (-X)", "L", AxisAnchor::Min),
                    ("Center X", "C", AxisAnchor::Center),
                    ("Right (+X)", "R", AxisAnchor::Max),
                ] {
                    let is_sel = anchor.x == x_a && anchor.y == y_a;
                    let cell_lbl = format!("{y_code}{x_code}");
                    let preview_anchor = BoxAnchor27 {
                        x: x_a,
                        y: y_a,
                        z: anchor.z,
                    };
                    if ui
                        .selectable_label(is_sel, cell_lbl)
                        .on_hover_text(format!(
                            "Set XY origin to {y_name}, {x_name} ({})",
                            preview_anchor.label()
                        ))
                        .clicked()
                        && !is_sel
                    {
                        anchor.x = x_a;
                        anchor.y = y_a;
                        changed = true;
                    }
                }
                ui.end_row();
            }
        });
    changed
}

#[cfg(test)]
mod setup_config_command_tests;
#[cfg(test)]
mod tests;
