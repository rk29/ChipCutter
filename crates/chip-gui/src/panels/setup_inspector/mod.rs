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

use chip_cad::{CadDocument, ModelTransform, PartKey};
use chip_cam::{
    AxisAnchor, BoxAnchor27, MirrorPlane, PartPatternSpec, ResolvedFixtureSolid, ResolvedSetup,
    Setup, WorkOffsetSlot,
};
use chip_machines::MachineDefinition;
use chip_math::EvalContext;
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
    pub apply_machine_defaults_requested: bool,
    pub link_machine_file_requested: bool,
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

/// Live rapid-avoidance and collision summary shown inside the `[Fixtures]` Setup tab.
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

/// Clones only the Setup's lightweight header/config/fixture/placement fields without cloning
/// `setup.operations` or `project.tools` on idle 60 FPS frames.
/// Shared helper for queuing a granular [`ProjectCommand::AddFixture`] inside Setup Inspector tabs.
pub(super) fn push_add_fixture(
    pending_cmds: &mut Vec<ProjectCommand>,
    setup_idx: usize,
    fixture: chip_cam::FixtureBody,
    undo_label: impl Into<String>,
) {
    pending_cmds.push(ProjectCommand::AddFixture {
        setup_idx,
        fixture: Box::new(fixture),
        register_fixture_model: None,
        undo_label: Some(undo_label.into()),
    });
}

fn clone_setup_draft_without_ops(setup: &Setup) -> Setup {
    Setup {
        id: setup.id.clone(),
        name: setup.name.clone(),
        target_bodies: setup.target_bodies.clone(),
        model_transform: setup.model_transform,
        part_placements: setup.part_placements.clone(),
        part_patterns: setup.part_patterns.clone(),
        sheet_nest: setup.sheet_nest.clone(),
        wcs_slot: setup.wcs_slot,
        post_profile: setup.post_profile.clone(),
        post_profile_file: setup.post_profile_file.clone(),
        wcs: setup.wcs.clone(),
        stock: setup.stock.clone(),
        stock_transform: setup.stock_transform,
        carryover_from_setup_id: setup.carryover_from_setup_id.clone(),
        rotary: setup.rotary.clone(),
        heights: setup.heights.clone(),
        fixtures: setup.fixtures.clone(),
        auto_avoid_fixtures_on_rapids: setup.auto_avoid_fixtures_on_rapids,
        emit_probe_datum_macro: setup.emit_probe_datum_macro,
        operations: Vec::new(),
    }
}

/// Allocates a collision-free pattern ID for multi-spec GUI batches (such as 4-quadrant `MirrorXY`)
/// without calling `chip-project`'s internal pattern-ID generator.
fn next_local_pattern_id(setup: &Setup, prefix: &str, reserved: &[String]) -> String {
    let mut n = 1usize;
    loop {
        let cand = format!("{prefix}_{n}");
        let taken = reserved.iter().any(|r| r == &cand)
            || setup.part_patterns.iter().any(|p| p.pattern_id() == cand)
            || setup
                .part_placements
                .iter()
                .any(|p| p.pattern_id.as_deref() == Some(cand.as_str()));
        if !taken {
            return cand;
        }
        n += 1;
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
    let mut pending_cmds: Vec<ProjectCommand> = Vec::new();

    // Query Part A3 Resolved Setup Summary & Tool B3 Setup Layout Clearances through
    // `ProjectSession::query`, memoized per setup signature so idle 60 FPS frames perform zero
    // `CadDocument` clones or recomputation.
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

    let mut legacy_pose_action: Option<LegacyPoseAction> = None;
    let mut batch_action: Option<part_placements_card::PartPlacementBatchAction> = None;
    let mut mutated_label: Option<&'static str> = None;
    let draft_setup = {
        let project = doc_session.doc();
        let display_unit = project.display_units;
        let mut draft_setup = clone_setup_draft_without_ops(&project.setups[setup_idx]);
        let legacy_pose_model: Option<(usize, ModelTransform)> =
            project.primary_part_model_index().and_then(|m_idx| {
                let xf = project.models.get(m_idx)?.transform;
                let has_legacy_rigid_pose = xf.rotate_deg.iter().any(|v| v.abs() > 1e-9)
                    || xf.translate_mm.iter().any(|v| v.abs() > 1e-9);
                has_legacy_rigid_pose.then_some((m_idx, xf))
            });

        static_card(ui, None, |ui| {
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
                    &mut draft_setup.wcs_slot,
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
            let fix_count = draft_setup.fixtures.len();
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
                                let source_badge = if let Some(ref mf) = project.machine_file {
                                    format!("[External File: {mf}]")
                                } else if m.is_builtin {
                                    "[Built-in Preset]".to_string()
                                } else {
                                    "[Library Preset]".to_string()
                                };
                                ui.small(format!(
                            "{source_badge} | Travel {:.0}x{:.0}x{:.0} mm | {:.0}-{:.0} RPM | {} tools | Post: {}",
                            m.travel_mm.x_mm,
                            m.travel_mm.y_mm,
                            m.travel_mm.z_mm,
                            m.spindle.min_rpm,
                            m.spindle.max_rpm,
                            m.tools.len(),
                            m.default_post_profile_file
                                .as_deref()
                                .unwrap_or(m.default_post_profile.as_str())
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
                                .small_button("Edit")
                                .on_hover_text(
                                    "Open the Machine Definition editor tab for the selected CNC machine",
                                )
                                .clicked()
                            {
                                *open_machine_manager = true;
                            }
                            if ui
                                .small_button("Link .machine.toml File...")
                                .on_hover_text(
                                    "Link an external portable .machine.toml file relative to this project",
                                )
                                .clicked()
                            {
                                result.link_machine_file_requested = true;
                            }
                        });
                        },
                    );

                    if let Some(new_mid) = picked_machine {
                        if !new_mid.eq_ignore_ascii_case(&current_mid) {
                            *switch_machine_id = Some(new_mid);
                        }
                    } else if apply_defaults_clicked && current_machine.is_some() {
                        result.apply_machine_defaults_requested = true;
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
                match *tab {
                    SetupTab::Wcs => show_wcs_tab(
                        ui,
                        WcsTabCtx {
                            setup: &mut draft_setup,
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
                        &mut draft_setup,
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
                            setup: &mut draft_setup,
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
                            pending_cmds: &mut pending_cmds,
                        },
                    ),
                    SetupTab::Rotary => show_rotary_tab(
                        ui,
                        &mut draft_setup,
                        setup_idx,
                        &active_machine_id,
                        &eval_ctx,
                        display_unit,
                        resolved,
                        &mut mutated_label,
                        &mut pending_cmds,
                    ),
                    SetupTab::Heights => show_heights_tab(
                        ui,
                        HeightsTabCtx {
                            setup: &mut draft_setup,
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
        draft_setup
    };

    // Dispatch D5 part-placement / pattern / sheet-nest batch actions through `ProjectSession`
    if let Some(action) = batch_action {
        let part_cads_owned: BTreeMap<String, CadDocument> = multi_part
            .as_ref()
            .map(|mp| {
                mp.part_cads
                    .iter()
                    .map(|(k, v)| (k.clone(), (**v).clone()))
                    .collect()
            })
            .unwrap_or_default();
        let mut qctx = QueryContext::empty();
        if let Some(doc) = cad_doc {
            qctx = qctx.with_primary_cad(doc);
        }
        if !part_cads_owned.is_empty() {
            qctx = qctx.with_cad_docs(&part_cads_owned);
        }
        let setup_id_str = doc_session.doc().setups[setup_idx].id.clone();

        match action {
            part_placements_card::PartPlacementBatchAction::SetPartPlacement {
                key,
                transform,
                mirror_x,
                mirror_y,
                included,
                undo_label,
            } => match doc_session.execute_with_context(
                ProjectCommand::SetSetupPartPlacement {
                    setup_idx,
                    model_id: key.model_id,
                    body_index: key.body_index,
                    instance_id: key.instance_id,
                    transform,
                    patch: None,
                    mirror_x,
                    mirror_y,
                    included,
                    z_ground: None,
                    undo_label: Some(undo_label.to_string()),
                },
                &qctx,
            ) {
                Ok(_) => {
                    result.part_placements_changed = true;
                    d1_err = None;
                }
                Err(err) => {
                    d1_err = Some(err.to_string());
                    ui.ctx().request_repaint();
                }
            },
            part_placements_card::PartPlacementBatchAction::Arrange { options } => {
                match doc_session.execute_with_context(
                    ProjectCommand::ArrangeSetupParts { setup_idx, options },
                    &qctx,
                ) {
                    Ok(_) => {
                        result.part_placements_changed = true;
                        d1_err = None;
                    }
                    Err(err) => {
                        d1_err = Some(err.to_string());
                        ui.ctx().request_repaint();
                    }
                }
            }
            part_placements_card::PartPlacementBatchAction::Align {
                mode,
                part_selectors,
                reference_part,
            } => match doc_session.execute_with_context(
                ProjectCommand::AlignSetupParts {
                    setup_idx,
                    mode,
                    part_keys: part_selectors,
                    reference_part,
                },
                &qctx,
            ) {
                Ok(_) => {
                    result.part_placements_changed = true;
                    d1_err = None;
                }
                Err(err) => {
                    d1_err = Some(err.to_string());
                    ui.ctx().request_repaint();
                }
            },
            part_placements_card::PartPlacementBatchAction::ApplyPattern {
                request,
                undo_label,
            } => {
                let specs = match request {
                    nesting_patterns_card::GuiPatternApplyRequest::Single(spec) => vec![spec],
                    nesting_patterns_card::GuiPatternApplyRequest::MirrorXY {
                        source,
                        offset_mm,
                        keep_original,
                    } => {
                        let setup_ref = &doc_session.doc().setups[setup_idx];
                        let mut reserved = Vec::new();
                        let pid_x = next_local_pattern_id(setup_ref, "mirror_x", &reserved);
                        reserved.push(pid_x.clone());
                        let pid_y = next_local_pattern_id(setup_ref, "mirror_y", &reserved);
                        reserved.push(pid_y.clone());
                        let pid_xy = next_local_pattern_id(setup_ref, "mirror_xy", &reserved);
                        let spec_x = PartPatternSpec::Mirror {
                            pattern_id: pid_x.clone(),
                            source: source.clone(),
                            plane: MirrorPlane::Yz,
                            offset_mm,
                            keep_original,
                        };
                        let spec_y = PartPatternSpec::Mirror {
                            pattern_id: pid_y,
                            source: source.clone(),
                            plane: MirrorPlane::Xz,
                            offset_mm,
                            keep_original,
                        };
                        let spec_xy = PartPatternSpec::Mirror {
                            pattern_id: pid_xy,
                            source: source.with_instance(format!("{pid_x}_mirror_x")),
                            plane: MirrorPlane::Xz,
                            offset_mm,
                            keep_original: true,
                        };
                        vec![spec_x, spec_y, spec_xy]
                    }
                };
                match doc_session.execute_with_context(
                    ProjectCommand::ApplyPartPattern {
                        setup_idx,
                        specs,
                        undo_label: Some(undo_label.to_string()),
                    },
                    &qctx,
                ) {
                    Ok(_) => {
                        result.part_placements_changed = true;
                        d1_err = None;
                        if let Some(mp) = multi_part.as_mut()
                            && let Some(nui) = mp.nesting_ui.as_deref_mut()
                        {
                            nui.for_setup_mut(&setup_id_str).last_pattern_error = None;
                        }
                    }
                    Err(err) => {
                        if let Some(mp) = multi_part.as_mut()
                            && let Some(nui) = mp.nesting_ui.as_deref_mut()
                        {
                            nui.for_setup_mut(&setup_id_str).last_pattern_error =
                                Some(err.to_string());
                        }
                    }
                }
            }
            part_placements_card::PartPlacementBatchAction::ClearPatterns => {
                match doc_session.execute(ProjectCommand::RemovePartPattern {
                    setup_idx,
                    pattern_id: None,
                    clear_sheet_nest: true,
                }) {
                    Ok(_) => {
                        result.part_placements_changed = true;
                        d1_err = None;
                        if let Some(mp) = multi_part.as_mut()
                            && let Some(nui) = mp.nesting_ui.as_deref_mut()
                        {
                            let form = nui.for_setup_mut(&setup_id_str);
                            form.last_pattern_error = None;
                            form.last_nest_report = None;
                            form.last_nest_error = None;
                        }
                    }
                    Err(err) => {
                        if let Some(mp) = multi_part.as_mut()
                            && let Some(nui) = mp.nesting_ui.as_deref_mut()
                        {
                            nui.for_setup_mut(&setup_id_str).last_pattern_error =
                                Some(err.to_string());
                        }
                    }
                }
            }
            part_placements_card::PartPlacementBatchAction::NestSheet { spec } => match doc_session
                .execute_with_context(
                    ProjectCommand::NestSetupSheet {
                        setup_idx,
                        spec: Box::new(spec),
                    },
                    &qctx,
                ) {
                Ok(CommandOutcome::SetupSheetNested { report, .. }) => {
                    result.part_placements_changed = true;
                    d1_err = None;
                    if let Some(mp) = multi_part.as_mut()
                        && let Some(nui) = mp.nesting_ui.as_deref_mut()
                    {
                        let form = nui.for_setup_mut(&setup_id_str);
                        form.last_nest_report = Some(report);
                        form.last_nest_error = None;
                    }
                }
                Ok(_) => {}
                Err(err) => {
                    if let Some(mp) = multi_part.as_mut()
                        && let Some(nui) = mp.nesting_ui.as_deref_mut()
                    {
                        nui.for_setup_mut(&setup_id_str).last_nest_error = Some(err.to_string());
                    }
                }
            },
            part_placements_card::PartPlacementBatchAction::ClearNest => {
                match doc_session.execute(ProjectCommand::RemovePartPattern {
                    setup_idx,
                    pattern_id: Some(chip_project::SHEET_NEST_PATTERN_ID.to_string()),
                    clear_sheet_nest: true,
                }) {
                    Ok(_) => {
                        result.part_placements_changed = true;
                        d1_err = None;
                        if let Some(mp) = multi_part.as_mut()
                            && let Some(nui) = mp.nesting_ui.as_deref_mut()
                        {
                            let form = nui.for_setup_mut(&setup_id_str);
                            form.last_nest_report = None;
                            form.last_nest_error = None;
                        }
                    }
                    Err(err) => {
                        if let Some(mp) = multi_part.as_mut()
                            && let Some(nui) = mp.nesting_ui.as_deref_mut()
                        {
                            nui.for_setup_mut(&setup_id_str).last_nest_error =
                                Some(err.to_string());
                        }
                    }
                }
            }
        }
    } else if let Some(action) = legacy_pose_action {
        let clear_only = matches!(action, LegacyPoseAction::ClearLegacy);
        match doc_session.execute(ProjectCommand::MigrateLegacyModelPose {
            setup_idx,
            clear_only,
        }) {
            Ok(CommandOutcome::LegacyModelPoseMigrated { migrated: true, .. }) => {
                result.model_transform_changed = true;
                result.fit_camera_requested = true;
                d1_err = None;
            }
            Ok(_) => {
                d1_err = None;
            }
            Err(err) => {
                d1_err = Some(err.to_string());
                ui.ctx().request_repaint();
            }
        }
    } else if pending_cmds.is_empty()
        && let Some(action) = mutated_label
    {
        let orig = &doc_session.doc().setups[setup_idx];
        let stock_changed = draft_setup.stock != orig.stock;
        let stock_transform_changed = draft_setup.stock_transform != orig.stock_transform;
        let wcs_slot_changed = draft_setup.wcs_slot != orig.wcs_slot;
        let wcs_changed = draft_setup.wcs != orig.wcs;
        let heights_changed = draft_setup.heights != orig.heights;
        let emit_probe_changed = draft_setup.emit_probe_datum_macro != orig.emit_probe_datum_macro;
        let rotary_changed = draft_setup.rotary != orig.rotary;
        let post_changed = draft_setup.post_profile != orig.post_profile
            || draft_setup.post_profile_file != orig.post_profile_file;
        let target_bodies_changed = draft_setup.target_bodies != orig.target_bodies;
        let carryover_changed = draft_setup.carryover_from_setup_id != orig.carryover_from_setup_id;
        let auto_avoid_changed =
            draft_setup.auto_avoid_fixtures_on_rapids != orig.auto_avoid_fixtures_on_rapids;
        let model_pose_changed = draft_setup.model_transform != orig.model_transform;

        let fixtures_non_rotary_sync = if draft_setup.fixtures == orig.fixtures {
            false
        } else if rotary_changed {
            let mut expected = clone_setup_draft_without_ops(&draft_setup);
            expected.fixtures = orig.fixtures.clone();
            expected.sync_rotary_fixtures_from_rotary();
            draft_setup.fixtures != expected.fixtures
        } else {
            true
        };

        if stock_changed || stock_transform_changed {
            pending_cmds.push(ProjectCommand::ConfigureSetupStock {
                setup_idx,
                stock: stock_changed.then(|| draft_setup.stock.clone()),
                stock_transform: stock_transform_changed.then_some(draft_setup.stock_transform),
            });
        }
        if wcs_slot_changed || wcs_changed || heights_changed || emit_probe_changed {
            pending_cmds.push(ProjectCommand::ConfigureSetupWcs {
                setup_idx,
                wcs_slot: wcs_slot_changed.then_some(draft_setup.wcs_slot),
                wcs: wcs_changed.then(|| Box::new(draft_setup.wcs.clone())),
                heights: heights_changed.then(|| draft_setup.heights.clone()),
                emit_probe_datum_macro: emit_probe_changed
                    .then_some(draft_setup.emit_probe_datum_macro),
            });
        }
        if post_changed {
            pending_cmds.push(ProjectCommand::SetSetupPostProfile {
                setup_idx,
                post_profile: draft_setup.post_profile.clone(),
                post_profile_file: draft_setup.post_profile_file.clone(),
            });
        }
        if target_bodies_changed {
            pending_cmds.push(ProjectCommand::SetSetupTargetBodies {
                setup_idx,
                target_bodies: draft_setup.target_bodies.clone(),
            });
        }
        if carryover_changed {
            pending_cmds.push(ProjectCommand::SetSetupCarryover {
                setup_idx,
                carryover_from_setup_id: draft_setup.carryover_from_setup_id.clone(),
            });
        }
        if auto_avoid_changed {
            pending_cmds.push(ProjectCommand::SetSetupAutoAvoidFixtures {
                setup_idx,
                enabled: draft_setup.auto_avoid_fixtures_on_rapids,
            });
        }
        if fixtures_non_rotary_sync && draft_setup.fixtures.len() == orig.fixtures.len() {
            let changed_indices: Vec<usize> = draft_setup
                .fixtures
                .iter()
                .zip(&orig.fixtures)
                .enumerate()
                .filter_map(|(i, (a, b))| (a != b).then_some(i))
                .collect();
            for i in changed_indices {
                pending_cmds.push(ProjectCommand::UpdateFixture {
                    setup_idx,
                    fixture_idx: i,
                    fixture: Box::new(draft_setup.fixtures[i].clone()),
                    undo_label: Some(action.to_string()),
                });
            }
        }
        if rotary_changed {
            pending_cmds.push(ProjectCommand::ConfigureSetupRotary {
                setup_idx,
                rotary: draft_setup.rotary.clone(),
            });
        }
        if model_pose_changed {
            pending_cmds.push(ProjectCommand::SetSetupModelPose {
                setup_idx,
                transform: Some(draft_setup.model_transform),
                patch: None,
                undo_label: Some(action.to_string()),
            });
        }
    }

    for cmd in pending_cmds {
        let removed_idx = match &cmd {
            ProjectCommand::RemoveFixture { fixture_idx, .. } => Some(*fixture_idx),
            _ => None,
        };
        match doc_session.execute(cmd) {
            Ok(outcome) => {
                d1_err = None;
                match outcome {
                    CommandOutcome::FixtureAdded { fixture_idx, .. } => {
                        *selected_fixture_idx = Some(fixture_idx);
                        *show_fixtures = true;
                    }
                    CommandOutcome::FixtureDuplicated { new_idx, .. } => {
                        *selected_fixture_idx = Some(new_idx);
                    }
                    CommandOutcome::FixtureRemoved {
                        remaining_fixtures, ..
                    } => {
                        let idx = removed_idx.unwrap_or(0);
                        *selected_fixture_idx = if remaining_fixtures == 0 {
                            None
                        } else {
                            Some(idx.min(remaining_fixtures - 1))
                        };
                    }
                    _ => {}
                }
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
    let selected_lbl = if let Some(ref rel) = setup.post_profile_file {
        format!("[External File: {rel}]")
    } else {
        match active_prof {
            Some(p) if p.is_builtin => p.name.clone(),
            Some(p) => format!("{} [Custom]", p.name),
            None => post_profile_short_label(&setup.post_profile).to_string(),
        }
    };
    let source_badge = if let Some(ref rel) = setup.post_profile_file {
        (
            format!("[External File: {rel}]"),
            crate::widgets::BadgeTone::Info,
        )
    } else if active_prof.is_none_or(|p| p.is_builtin) {
        (
            "[Built-in Preset]".to_string(),
            crate::widgets::BadgeTone::Neutral,
        )
    } else {
        (
            "[Library Preset]".to_string(),
            crate::widgets::BadgeTone::Accent,
        )
    };

    ui.horizontal_wrapped(|ui| {
        crate::widgets::badge_pill(ui, &source_badge.0, source_badge.1);
    });
    ui.add_space(2.0);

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
                            let is_sel = setup.post_profile_file.is_none()
                                && setup.post_profile.eq_ignore_ascii_case(&prof.id);
                            if ui
                                .selectable_label(is_sel, lbl)
                                .on_hover_text(tip)
                                .clicked()
                                && !is_sel
                            {
                                setup.post_profile = prof.id.clone();
                                setup.post_profile_file = None;
                                *mutated_label = Some("Change Post Profile");
                            }
                        }
                    })
                    .response
                    .on_hover_text(
                        "Choose the CNC controller G-code post-processor profile for this Setup (clears any external .post.toml link)",
                    );
            },
        );
    });

    ui.add_space(3.0);
    ui.horizontal_wrapped(|ui| {
        if ui
            .small_button("Link .post.toml File...")
            .on_hover_text(
                "Link an explicit relative .post.toml file for this Setup (clears preset ID)",
            )
            .clicked()
            && let Some(picked) = rfd::FileDialog::new()
                .add_filter("ChipCutter Post Profile", &["toml"])
                .pick_file()
        {
            let rel = project_dir
                .and_then(|dir| picked.strip_prefix(dir).ok())
                .map(|r| r.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|| {
                    picked
                        .file_name()
                        .map(|n| format!("posts/{}", n.to_string_lossy()))
                        .unwrap_or_else(|| picked.to_string_lossy().replace('\\', "/"))
                });
            setup.post_profile.clear();
            setup.post_profile_file = Some(rel);
            *mutated_label = Some("Link External Post File");
        }
        if ui
            .small_button("Inspect / Customize Post...")
            .on_hover_text(
                "Open a Post-Processor document tab to view built-in dialect settings or edit & save a custom .post.toml",
            )
            .clicked()
        {
            *open_post_inspector = Some(setup.post_profile.clone());
        }
    });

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
mod fixture_placement_ui_tests;
#[cfg(test)]
mod placement_command_tests;
#[cfg(test)]
mod setup_config_command_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod workholding_command_tests;
