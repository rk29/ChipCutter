//! Domain 7 GUI BDD steps: Project Browser selection & inspector focus, drag-and-drop reordering
//! with strict cross-section rejection, Undo/Redo document history, parametric formula expression
//! input & unit conversion, interactive machine-switch tool swap, and 3D viewport picking for
//! cutting and keep-out targets.

use std::{collections::HashSet, sync::Arc};

use chip_cad::{CadKernel, FaceId, MonstertruckKernel, SurfaceKind};
use chip_cam::{
    FixtureBody, GeometrySelectionItem, Operation, OperationKind, OperationStatus,
    RestMachiningMode, Setup, SharedAvoidRegion, WorkOffsetSlot,
};
use chip_gui::{
    ExpressionInput,
    app::ChipCutterApp,
    panels::{
        GeometryPickTarget, InspectorFocus, OperationTab, SetupTab, ViewportPickMode,
        browser::{
            CamBrowserCtx, DragSection, DraggedTreeItem, move_avoid_region_to_slot,
            move_fixture_to_slot, move_operation_to_slot, move_setup_to_slot, move_sketch_to_slot,
            resolve_drop_slot_for_section, show_cam_browser,
        },
        keepout_inspector::{KeepOutInspectorCtx, show_keepout_inspector},
        machine_tool_swap::{MachineToolSwapCommit, MachineToolSwapModalState},
        model_inspector::{ModelInspectorCtx, show_model_inspector},
        operation_inspector::{OperationInspectorCtx, show_operation_inspector},
        project_properties::{ProjectPropertiesCtx, show_project_inspector},
        project_tool_inspector::{ProjectToolInspectorCtx, show_project_tool_inspector},
        setup_inspector::{FixtureSafetySummary, SetupInspectorCtx, show_setup_inspector},
        sketch_inspector::{SketchInspectorCtx, show_sketch_inspector},
    },
    theme::AppTheme,
};
use chip_machines::{MachineDefinition, builtin_machine_definitions};
use chip_math::{
    DEFAULT_TESS_CHORD_TOL_MM, DVec3, DisplayUnit, EvalContext, MM_PER_INCH, ParamLength, Ray3,
    evaluate_length_mm,
};
use chip_project::{
    MachineToolSwapPlan, MachineToolSwapSummary, ModelEntry, ProjectDocument, ToolSwapChoice,
    ToolpathCache, UndoHistory, compute_sha256_hex,
};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{CutterGeometry, ToolId, ToolLibrary, default_starter_tool_library};
use egui::{Pos2, Rect};

use crate::{
    registry::{StepError, StepRegistry},
    steps::cad::build_parametric_plate_step,
    world::BddWorld,
};

/// Recorded outcome of clicking a single Project Browser item row.
#[derive(Debug, Clone)]
pub struct BrowserSelectObservation {
    pub label: String,
    pub expected_focus: InspectorFocus,
    pub actual_focus: InspectorFocus,
    pub expected_inspector_text: String,
    pub inspector_texts: Vec<String>,
}

/// Recorded outcome of drag-and-drop reordering and cross-section drop checks.
#[derive(Debug, Default)]
pub struct DragReorderObservations {
    pub setup_order_after: Vec<String>,
    pub expected_setup_order: Vec<String>,
    pub setup_focus_after: Option<InspectorFocus>,
    pub expected_setup_focus: Option<InspectorFocus>,
    pub carryover_op_dirty: bool,
    pub op_order_after: Vec<String>,
    pub expected_op_order: Vec<String>,
    pub rest_op_dirty: bool,
    pub sketch_order_after: Vec<String>,
    pub expected_sketch_order: Vec<String>,
    pub sketch_focus_after: Option<InspectorFocus>,
    pub avoid_order_after: Vec<String>,
    pub expected_avoid_order: Vec<String>,
    pub avoid_focus_after: Option<InspectorFocus>,
    pub fixture_order_after: Vec<String>,
    pub expected_fixture_order: Vec<String>,
    pub fixture_sel_after: Option<usize>,
    pub cross_section_slots: Vec<(&'static str, Option<usize>)>,
}

/// Domain 7 extended state carried on [`BddWorld`].
#[derive(Default)]
pub struct GuiExtState {
    // Scenario 15: Project Browser selection -> inspector focus
    pub browser_names: BrowserGeneratedNames,
    pub browser_observations: Vec<BrowserSelectObservation>,

    // Scenario 16: drag-and-drop reordering & cross-section rejection
    pub drag_obs: DragReorderObservations,

    // Scenario 17: Undo/Redo document history
    pub history_checks: Vec<(String, bool)>,
    pub history_can_redo_after_branch: bool,
    pub history_redo_label_after_branch: Option<String>,
    pub history_undo_branch_restored: bool,

    // Scenario 18: formula expression input & units
    pub expr_eval_ctx: Option<EvalContext>,
    pub expr_mixed_formula: String,
    pub expr_mixed_expected_mm: f64,
    pub expr_mixed_actual_mm: f64,
    pub expr_var_formula: String,
    pub expr_var_expected_mm: f64,
    pub expr_var_actual_mm: f64,
    pub expr_invalid_formula: String,
    pub expr_invalid_eval_failed: bool,
    pub expr_value_after_invalid_mm: f64,
    pub expr_text_after_invalid: Option<String>,

    // Scenario 19: machine switch tool swap
    pub swap_source_machine: Option<MachineDefinition>,
    pub swap_target_machine: Option<MachineDefinition>,
    pub swap_original_tool_ids: Vec<ToolId>,
    pub swap_plan: Option<MachineToolSwapPlan>,
    pub swap_commit: Option<MachineToolSwapCommit>,
    pub swap_summary: Option<MachineToolSwapSummary>,
    pub swap_post_machine_id: Option<String>,
    pub swap_post_op_tool_ids: Vec<Option<ToolId>>,
    pub swap_post_ops_all_dirty: bool,
    pub swap_post_remaining_tool_ids: Vec<ToolId>,
    pub swap_after_undo_machine_id: Option<String>,
    pub swap_after_undo_op_tool_ids: Vec<Option<ToolId>>,

    // Scenario 20: 3D viewport picking for cutting targets & keep-out targets
    pub vp_app: Option<ChipCutterApp>,
    pub vp_plate_dims: [f64; 3],
    pub vp_target_hole_xyr: (f64, f64, f64),
    pub vp_clear_planar_xy: (f64, f64),
    pub vp_picked_cut_face: Option<FaceId>,
    pub vp_picked_cut_bore: Option<FaceId>,
    pub vp_picked_op_avoid_face: Option<FaceId>,
    pub vp_picked_shared_avoid_bore: Option<FaceId>,
}

#[derive(Default, Clone)]
pub struct BrowserGeneratedNames {
    pub project_name: String,
    pub model_filename: String,
    pub sketch_name: String,
    pub avoid_name: String,
    pub setup_name: String,
    pub fixture_name: String,
    pub op_name: String,
}

pub fn register(reg: &mut StepRegistry) {
    // File 6: browser_tree_and_reordering.feature
    reg.given(
        "an open project in the Project Browser containing a model, sketch, keep-out region, tool, setup, fixture, and operation",
        given_rich_project_in_browser,
    );
    reg.when(
        "I select each item row in the Project Browser",
        when_select_each_item_row_in_browser,
    );
    reg.then(
        "each browser selection focuses the corresponding inspector panel and displays its controls",
        then_verify_browser_selection_focuses_inspectors,
    );

    reg.given(
        "an open project with multiple setups, operations, sketches, keep-out regions, and fixtures in the Project Browser",
        given_project_with_multiple_reorderable_sections,
    );
    reg.when(
        "I reorder items within their own sections and attempt cross-section drops in the Project Browser",
        when_reorder_within_sections_and_try_cross_section_drops,
    );
    reg.then(
        "same-section drag-and-drop reordering updates order while preserving selection focus and every cross-section drop is rejected",
        then_verify_drag_reordering_and_cross_section_rejection,
    );

    // File 7: undo_redo_document_history.feature
    reg.given(
        "an open project with Undo/Redo document history",
        given_project_with_undo_history,
    );
    reg.when(
        "I perform sequential project edits, undo them, redo an edit, and then apply a new branching edit",
        when_perform_edits_undo_redo_and_branch,
    );
    reg.then(
        "Undo and Redo restore each exact prior project state and the new edit clears the remaining Redo history",
        then_verify_undo_redo_and_branch_clear,
    );

    // File 8: expression_input_and_units.feature
    reg.given(
        "a formula expression input configured with generated cutting tool and stock variables",
        given_expression_input_with_scoped_vars,
    );
    reg.when(
        "I enter valid mixed-unit and variable formula expressions and then enter an invalid formula expression",
        when_enter_valid_and_invalid_expressions,
    );
    reg.then(
        "the valid expressions evaluate to exact lengths while the invalid syntax reports an error without corrupting the stored value",
        then_verify_expression_eval_and_error_safety,
    );

    // File 9: machine_switch_tool_swap.feature
    reg.given(
        "a project with operations using cutting tools from a source machine profile and a different target machine profile",
        given_project_for_machine_switch_tool_swap,
    );
    reg.when(
        "I switch the target machine through the machine switch tool swap workflow and confirm the proposed replacements",
        when_switch_machine_and_confirm_tool_swap,
    );
    reg.then(
        "compatible replacements are proposed, affected operations switch to the target machine tools and need regeneration, unused replaced tools are pruned, and Undo restores the prior machine and tools",
        then_verify_machine_switch_tool_swap,
    );

    // File 10: viewport_picking_and_camera.feature
    reg.given(
        "an open CAD model with planar faces and cylindrical through-holes in the 3D viewport",
        given_open_cad_model_in_3d_viewport,
    );
    reg.when(
        "I pick a planar face and a cylindrical bore in the 3D viewport for cutting targets and for keep-out targets",
        when_pick_face_and_bore_for_cutting_and_keepout,
    );
    reg.then(
        "each viewport pick binds the exact targeted planar face or cylindrical bore into the matching cutting target or keep-out target",
        then_verify_viewport_picks_bound_accurately,
    );
}

// ── Shared headless egui helpers ────────────────────────────────────────────────────────────────

fn collect_texts(shape: &egui::Shape, out: &mut Vec<String>) {
    match shape {
        egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
        egui::Shape::Vec(v) => {
            for s in v {
                collect_texts(s, out);
            }
        }
        _ => {}
    }
}

fn find_text_rect(shapes: &[egui::epaint::ClippedShape], needle: &str) -> Option<Rect> {
    fn visit(shape: &egui::Shape, needle: &str) -> Option<Rect> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == needle => Some(t.visual_bounding_rect()),
            egui::Shape::Vec(v) => v.iter().find_map(|s| visit(s, needle)),
            _ => None,
        }
    }
    shapes.iter().find_map(|cs| visit(&cs.shape, needle))
}

fn find_text_rect_containing(shapes: &[egui::epaint::ClippedShape], needle: &str) -> Option<Rect> {
    fn visit(shape: &egui::Shape, needle: &str) -> Option<Rect> {
        match shape {
            egui::Shape::Text(t) if t.galley.text().contains(needle) => {
                Some(t.visual_bounding_rect())
            }
            egui::Shape::Vec(v) => v.iter().find_map(|s| visit(s, needle)),
            _ => None,
        }
    }
    shapes.iter().find_map(|cs| visit(&cs.shape, needle))
}

fn primary_click_events(pos: Pos2) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

// ── Scenario 15: Project Browser selection -> inspector focus ───────────────────────────────────

struct HeadlessBrowserHarness {
    ctx: egui::Context,
    inspector_ctx: egui::Context,
    global_tools: ToolLibrary,
    machines: Vec<MachineDefinition>,
    history: UndoHistory,
    cache: ToolpathCache,
    active_setup_idx: usize,
    focus: InspectorFocus,
    setup_tab: SetupTab,
    op_tab: OperationTab,
    pick_mode: ViewportPickMode,
    pick_target: GeometryPickTarget,
    hidden: HashSet<String>,
    editing_avoid: Option<String>,
    sel_ent: Option<usize>,
    sel_fix: Option<usize>,
    time: f64,
}

impl HeadlessBrowserHarness {
    fn new() -> Self {
        Self {
            ctx: egui::Context::default(),
            inspector_ctx: egui::Context::default(),
            global_tools: default_starter_tool_library(),
            machines: builtin_machine_definitions(),
            history: UndoHistory::default(),
            cache: ToolpathCache::new(8),
            active_setup_idx: 0,
            focus: InspectorFocus::Setup { setup_idx: 0 },
            setup_tab: SetupTab::Wcs,
            op_tab: OperationTab::Geometry,
            pick_mode: ViewportPickMode::InspectEntity,
            pick_target: GeometryPickTarget::CuttingArea,
            hidden: HashSet::new(),
            editing_avoid: None,
            sel_ent: None,
            sel_fix: None,
            time: 1.0,
        }
    }

    fn step_browser(
        &mut self,
        project: &mut ProjectDocument,
        events: Vec<egui::Event>,
    ) -> Vec<egui::epaint::ClippedShape> {
        self.time += 0.1;
        let mut out = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(380.0, 960.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = show_cam_browser(
                        ui,
                        CamBrowserCtx {
                            project,
                            global_tools: &self.global_tools,
                            active_machine: None,
                            resolved_active_setup: None,
                            history: &mut self.history,
                            toolpath_cache: &self.cache,
                            cad_doc: None,
                            cad_revision: 0,
                            active_setup_idx: &mut self.active_setup_idx,
                            focus: &mut self.focus,
                            setup_tab: &mut self.setup_tab,
                            op_tab: &mut self.op_tab,
                            pick_mode: &mut self.pick_mode,
                            hidden_operation_ids: &mut self.hidden,
                            editing_shared_avoid_id: &mut self.editing_avoid,
                            selected_sketch_entity_idx: &mut self.sel_ent,
                            selected_fixture_idx: &mut self.sel_fix,
                        },
                    );
                });
            },
        );
        out.textures_delta.clear();
        out.shapes
    }

    fn render_focused_inspector(&mut self, project: &mut ProjectDocument) -> Vec<String> {
        self.time += 0.1;
        let eval_ctx = EvalContext::new(project.display_units);
        let mut out = self.inspector_ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(440.0, 900.0))),
                time: Some(self.time),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| match self.focus {
                    InspectorFocus::Project => {
                        let _ = show_project_inspector(
                            ui,
                            ProjectPropertiesCtx {
                                project,
                                project_file_path: None,
                                machines: &self.machines,
                            },
                        );
                    }
                    InspectorFocus::Model { model_idx } => {
                        let mut lock = true;
                        let _ = show_model_inspector(
                            ui,
                            ModelInspectorCtx {
                                project,
                                model_idx,
                                active_setup_idx: self.active_setup_idx,
                                history: &mut self.history,
                                cad_doc: None,
                                lock_uniform_scale: &mut lock,
                                pick_mode: &mut self.pick_mode,
                                focus: &mut self.focus,
                            },
                        );
                    }
                    InspectorFocus::Sketch { sketch_idx } => {
                        let mut snap = None;
                        let mut start_xy = None;
                        let _ = show_sketch_inspector(
                            ui,
                            SketchInspectorCtx {
                                project,
                                sketch_idx,
                                active_setup_idx: self.active_setup_idx,
                                selected_entity_idx: &mut self.sel_ent,
                                snap_grid_mm: &mut snap,
                                author_start_xy: &mut start_xy,
                                history: &mut self.history,
                                pick_mode: &mut self.pick_mode,
                                eval_ctx: &eval_ctx,
                                has_cad_model: false,
                                project_file: None,
                            },
                        );
                    }
                    InspectorFocus::KeepOutRegion { region_idx } => {
                        let _ = show_keepout_inspector(
                            ui,
                            KeepOutInspectorCtx {
                                project,
                                region_idx,
                                active_setup_idx: self.active_setup_idx,
                                history: &mut self.history,
                                eval_ctx: &eval_ctx,
                                pick_mode: &mut self.pick_mode,
                                editing_shared_avoid_id: &mut self.editing_avoid,
                                focus: &mut self.focus,
                            },
                        );
                    }
                    InspectorFocus::ProjectTool { tool_idx } => {
                        let _ = show_project_tool_inspector(
                            ui,
                            ProjectToolInspectorCtx {
                                project,
                                global_tools: &self.global_tools,
                                tool_idx,
                            },
                        );
                    }
                    InspectorFocus::Setup { setup_idx } => {
                        let mut show_fix = true;
                        let mut show_dots = true;
                        let mut show_z = true;
                        let mut open_mm = false;
                        let mut open_post = None;
                        let mut m_ch = false;
                        let mut sw_m = None;
                        let mut imp_f = false;
                        let mut fj = false;
                        let mut sj = false;
                        let _ = show_setup_inspector(
                            ui,
                            SetupInspectorCtx {
                                project,
                                setup_idx,
                                history: &mut self.history,
                                project_dir: None,
                                cad_doc: None,
                                resolved: None,
                                resolved_fixtures: &[],
                                fixture_safety: FixtureSafetySummary::default(),
                                tab: &mut self.setup_tab,
                                pick_mode: &mut self.pick_mode,
                                selected_fixture_idx: &mut self.sel_fix,
                                show_fixtures: &mut show_fix,
                                show_27pt_dots: &mut show_dots,
                                show_z_planes: &mut show_z,
                                machines: &self.machines,
                                open_machine_manager: &mut open_mm,
                                open_post_inspector: &mut open_post,
                                machine_changed: &mut m_ch,
                                switch_machine_id: &mut sw_m,
                                import_fixture_requested: &mut imp_f,
                                open_flip_jig_wizard: &mut fj,
                                open_fixture_plate_wizard: &mut false,
                                open_soft_jaw_wizard: &mut sj,
                            },
                        );
                    }
                    InspectorFocus::Operation { setup_idx, op_idx } => {
                        let mut lock_cl = true;
                        let mut show_z = true;
                        let mut show_reach = false;
                        let mut auto_rot = true;
                        let mut open_tm = false;
                        let _ = show_operation_inspector(
                            ui,
                            OperationInspectorCtx {
                                project,
                                setup_idx,
                                op_idx,
                                global_tools: &self.global_tools,
                                active_machine: None,
                                history: &mut self.history,
                                cad_doc: None,
                                resolved_setup: None,
                                surface_mesh: None,
                                boundary_preview: None,
                                selected_face_normal_wcs: None,
                                extracted: None,
                                tab: &mut self.op_tab,
                                pick_mode: &mut self.pick_mode,
                                pick_target: &mut self.pick_target,
                                editing_shared_avoid_id: &mut self.editing_avoid,
                                lock_chipload: &mut lock_cl,
                                show_z_planes: &mut show_z,
                                show_reach_heatmap: &mut show_reach,
                                force_expand_machinability: false,
                                auto_rotate_indexed_op: &mut auto_rot,
                                open_tool_manager: &mut open_tm,
                                sim_engine: chip_sim::SimEngineKind::Heightmap,
                            },
                        );
                    }
                    InspectorFocus::CadEntity => {}
                });
            },
        );
        out.textures_delta.clear();
        let mut texts = Vec::new();
        for cs in &out.shapes {
            collect_texts(&cs.shape, &mut texts);
        }
        texts
    }
}

fn given_rich_project_in_browser(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_rich_project_in_browser")?;
    let suffix = world.rng.u32_range("browser_sel_suffix", 100, 999);
    let circle_dia = world.rng.f64_step("browser_sel_circle_mm", 12.0, 28.0, 4.0);

    let names = BrowserGeneratedNames {
        project_name: format!("Shop Manifold {suffix}"),
        model_filename: format!("part_{suffix}.step"),
        sketch_name: format!("Bolt Pattern {suffix}"),
        avoid_name: format!("Clamp Zone {suffix}"),
        setup_name: format!("Setup Top {suffix}"),
        fixture_name: format!("Vise Fixture {suffix}"),
        op_name: format!("Pocket Pass {suffix}"),
    };

    let mut project = ProjectDocument::new(&names.project_name);
    project.models.push(ModelEntry::new(
        "m_part",
        format!("parts/{}", names.model_filename),
        "sha_part",
    ));

    let mut sk = SketchLayer::new("sk_1", &names.sketch_name, "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_1".to_string(),
        name: "Bore Circle".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(circle_dia),
        ),
    });
    project.sketches.push(sk);

    project
        .avoid_regions
        .push(SharedAvoidRegion::new("avoid_1", &names.avoid_name));

    let starter = default_starter_tool_library();
    if let Some(t) = starter.tools.first() {
        project.ensure_tool_embedded(t);
    }

    project.setups[0].name = names.setup_name.clone();
    project.setups[0]
        .fixtures
        .push(FixtureBody::default_vise("fix_1", &names.fixture_name));
    let mut op = Operation::new("op_1", &names.op_name, OperationKind::Pocket2D);
    op.tool_id = project.tools.first().map(|t| t.id.clone());
    project.setups[0].operations.push(op);

    world.project = Some(project);
    world.gui_ext.browser_names = names;
    Ok(())
}

fn when_select_each_item_row_in_browser(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let names = world.gui_ext.browser_names.clone();
    let mut h = HeadlessBrowserHarness::new();

    let shapes = h.step_browser(project, Vec::new());
    // Expand Project Tools folder so tool row is visible
    let tools_hdr = find_text_rect_containing(&shapes, "Project Tools (").ok_or_else(|| {
        StepError::Execution("Project Tools folder not rendered in browser".to_string())
    })?;
    let _ = h.step_browser(
        project,
        primary_click_events(Pos2::new(tools_hdr.left() - 26.5, tools_hdr.center().y)),
    );
    let shapes = h.step_browser(project, Vec::new());

    let tool_prefix = project
        .tools
        .first()
        .map(|t| format!("T{} -", t.tool_number))
        .ok_or_else(|| StepError::MissingState("embedded project tool".to_string()))?;

    let targets: Vec<(String, bool, InspectorFocus, &str)> = vec![
        (
            names.project_name.clone(),
            false,
            InspectorFocus::Project,
            "Project Properties",
        ),
        (
            names.model_filename.clone(),
            false,
            InspectorFocus::Model { model_idx: 0 },
            "model",
        ),
        (
            names.sketch_name.clone(),
            false,
            InspectorFocus::Sketch { sketch_idx: 0 },
            "2D Sketch Layer",
        ),
        (
            names.avoid_name.clone(),
            false,
            InspectorFocus::KeepOutRegion { region_idx: 0 },
            "Keep-Out Region",
        ),
        (
            tool_prefix,
            true,
            InspectorFocus::ProjectTool { tool_idx: 0 },
            "Cutter Profile",
        ),
        (
            names.setup_name.clone(),
            false,
            InspectorFocus::Setup { setup_idx: 0 },
            "Setup Name",
        ),
        (
            names.fixture_name.clone(),
            false,
            InspectorFocus::Setup { setup_idx: 0 },
            "Selected Fixture Settings",
        ),
        (
            format!("1. {}", names.op_name),
            false,
            InspectorFocus::Operation {
                setup_idx: 0,
                op_idx: 0,
            },
            "Cutting Area / Machining Boundary",
        ),
    ];

    let mut observations = Vec::with_capacity(targets.len());
    for (needle, substring_match, expected_focus, expected_inspector_text) in targets {
        let rect = if substring_match {
            find_text_rect_containing(&shapes, &needle)
        } else {
            find_text_rect(&shapes, &needle)
        }
        .ok_or_else(|| {
            StepError::Execution(format!(
                "browser item row '{needle}' was not rendered in Project Browser"
            ))
        })?;
        let _ = h.step_browser(project, primary_click_events(rect.center()));
        let actual_focus = h.focus;
        let inspector_texts = h.render_focused_inspector(project);
        observations.push(BrowserSelectObservation {
            label: needle,
            expected_focus,
            actual_focus,
            expected_inspector_text: expected_inspector_text.to_string(),
            inspector_texts,
        });
    }

    world.gui_ext.browser_observations = observations;
    Ok(())
}

/// Verifies every clicked Project Browser item activated its expected [`InspectorFocus`] and
/// rendered expected inspector controls. Exposed publicly for negative unit testing.
pub fn verify_browser_selection_observations(
    observations: &[BrowserSelectObservation],
) -> Result<(), StepError> {
    if observations.is_empty() {
        return Err(StepError::Assertion(
            "no browser selection observations were recorded".to_string(),
        ));
    }
    for obs in observations {
        if obs.actual_focus != obs.expected_focus {
            return Err(StepError::Assertion(format!(
                "clicking browser row '{}' produced focus {:?}, expected {:?}",
                obs.label, obs.actual_focus, obs.expected_focus
            )));
        }
        let has_expected_ui = obs
            .inspector_texts
            .iter()
            .any(|t| t.contains(&obs.expected_inspector_text));
        if !has_expected_ui {
            return Err(StepError::Assertion(format!(
                "inspector panel for '{}' missing expected control text '{}' (rendered: {:?})",
                obs.label,
                obs.expected_inspector_text,
                obs.inspector_texts.iter().take(12).collect::<Vec<_>>()
            )));
        }
    }
    Ok(())
}

fn then_verify_browser_selection_focuses_inspectors(world: &mut BddWorld) -> Result<(), StepError> {
    verify_browser_selection_observations(&world.gui_ext.browser_observations)
}

// ── Scenario 16: Drag-and-drop reordering & cross-section rejection ─────────────────────────────

fn given_project_with_multiple_reorderable_sections(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_project_with_multiple_reorderable_sections")?;
    let suffix = world.rng.u32_range("drag_suffix", 100, 999);
    let mut project = ProjectDocument::new(format!("Drag Reorder Job {suffix}"));

    // 3 Setups (Setup 2 carries over from Setup 1)
    let mut s1 = Setup::new("setup_1", format!("Setup 1 {suffix}"), WorkOffsetSlot::G54);
    let mut op1 = Operation::new("op_1", "Rough 1", OperationKind::Pocket2D);
    op1.runtime_status = OperationStatus::Clean;
    let mut op2 = Operation::new("op_2", "Rough 2", OperationKind::Pocket2D);
    op2.runtime_status = OperationStatus::Clean;
    let mut op3 = Operation::new("op_3", "Rest Finish", OperationKind::Contour2D);
    op3.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: Vec::new(),
    };
    op3.runtime_status = OperationStatus::Clean;
    s1.operations = vec![op1, op2, op3];
    s1.fixtures = vec![
        FixtureBody::default_vise("fix_1", "Vise A"),
        FixtureBody::default_spoilboard("fix_2", "Spoilboard B"),
    ];

    let mut s2 = Setup::new("setup_2", format!("Setup 2 {suffix}"), WorkOffsetSlot::G55);
    s2.carryover_from_setup_id = Some("setup_1".to_string());
    let mut s2_op = Operation::new("s2_op1", "Flipped Finish", OperationKind::Contour2D);
    s2_op.runtime_status = OperationStatus::Clean;
    s2.operations.push(s2_op);

    let s3 = Setup::new("setup_3", format!("Setup 3 {suffix}"), WorkOffsetSlot::G56);
    project.setups = vec![s1, s2, s3];

    project.sketches = vec![
        SketchLayer::new("sk_1", "Sketch Alpha", "setup_1"),
        SketchLayer::new("sk_2", "Sketch Beta", "setup_1"),
    ];
    project.avoid_regions = vec![
        SharedAvoidRegion::new("avoid_1", "Clamp North"),
        SharedAvoidRegion::new("avoid_2", "Clamp South"),
    ];

    world.project = Some(project);
    Ok(())
}

fn when_reorder_within_sections_and_try_cross_section_drops(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let mut obs = DragReorderObservations::default();

    // 1. Reorder Setup: move setup_3 (idx 2) before setup_2 (slot 1) -> focus follows setup_2 to idx 2
    let mut active_setup = 1usize;
    let mut setup_focus = InspectorFocus::Setup { setup_idx: 1 };
    let _ = move_setup_to_slot(project, 2, 1, &mut active_setup, &mut setup_focus);
    obs.setup_order_after = project.setups.iter().map(|s| s.id.clone()).collect();
    obs.expected_setup_order = vec![
        "setup_1".to_string(),
        "setup_3".to_string(),
        "setup_2".to_string(),
    ];
    obs.setup_focus_after = Some(setup_focus);
    obs.expected_setup_focus = Some(InspectorFocus::Setup { setup_idx: 2 });
    obs.carryover_op_dirty =
        project.setups[2].operations[0].runtime_status == OperationStatus::Dirty;

    // 2. Reorder Operations in Setup 0: move op_2 (idx 1) after op_3 (slot 3) -> Rest op becomes Dirty
    let _ = move_operation_to_slot(&mut project.setups[0], 1, 3);
    obs.op_order_after = project.setups[0]
        .operations
        .iter()
        .map(|o| o.id.clone())
        .collect();
    obs.expected_op_order = vec!["op_1".to_string(), "op_3".to_string(), "op_2".to_string()];
    obs.rest_op_dirty = project.setups[0].operations[1].runtime_status == OperationStatus::Dirty;

    // 3. Reorder Sketches: move sk_1 (idx 0) to end (slot 2) -> focus tracks sk_1 to idx 1
    let mut sk_focus = InspectorFocus::Sketch { sketch_idx: 0 };
    let _ = move_sketch_to_slot(project, 0, 2, &mut sk_focus);
    obs.sketch_order_after = project.sketches.iter().map(|s| s.id.clone()).collect();
    obs.expected_sketch_order = vec!["sk_2".to_string(), "sk_1".to_string()];
    obs.sketch_focus_after = Some(sk_focus);

    // 4. Reorder Keep-Out Regions: move avoid_2 (idx 1) to front (slot 0) -> focus tracks avoid_2 to idx 0
    let mut av_focus = InspectorFocus::KeepOutRegion { region_idx: 1 };
    let _ = move_avoid_region_to_slot(project, 1, 0, &mut av_focus);
    obs.avoid_order_after = project.avoid_regions.iter().map(|a| a.id.clone()).collect();
    obs.expected_avoid_order = vec!["avoid_2".to_string(), "avoid_1".to_string()];
    obs.avoid_focus_after = Some(av_focus);

    // 5. Reorder Fixtures: move fix_1 (idx 0) to end (slot 2) -> selection tracks fix_1 to idx 1
    let mut sel_fix = Some(0usize);
    let _ = move_fixture_to_slot(project, 0, 0, 2, &mut sel_fix);
    obs.fixture_order_after = project.setups[0]
        .fixtures
        .iter()
        .map(|f| f.id.clone())
        .collect();
    obs.expected_fixture_order = vec!["fix_2".to_string(), "fix_1".to_string()];
    obs.fixture_sel_after = sel_fix;

    // 6. Attempt cross-section drops via resolve_drop_slot_for_section (MUST all return None!)
    let row_h = world.rng.f64_step("drag_row_height_px", 20.0, 28.0, 2.0) as f32;
    let rects = vec![
        Rect::from_min_size(Pos2::new(0.0, 0.0), egui::vec2(220.0, row_h)),
        Rect::from_min_size(Pos2::new(0.0, row_h + 1.0), egui::vec2(220.0, row_h)),
    ];
    let probe_pos = Pos2::new(60.0, row_h * 0.4);

    obs.cross_section_slots = vec![
        (
            "Operation(Setup 0) -> Operation(Setup 1)",
            resolve_drop_slot_for_section(
                DraggedTreeItem {
                    section: DragSection::Operations { setup_idx: 0 },
                    item_idx: 0,
                },
                DragSection::Operations { setup_idx: 1 },
                &rects,
                probe_pos,
            ),
        ),
        (
            "Operation -> Fixtures",
            resolve_drop_slot_for_section(
                DraggedTreeItem {
                    section: DragSection::Operations { setup_idx: 0 },
                    item_idx: 0,
                },
                DragSection::Fixtures { setup_idx: 0 },
                &rects,
                probe_pos,
            ),
        ),
        (
            "Sketch -> Keep-Out Regions",
            resolve_drop_slot_for_section(
                DraggedTreeItem {
                    section: DragSection::Sketches,
                    item_idx: 0,
                },
                DragSection::AvoidRegions,
                &rects,
                probe_pos,
            ),
        ),
        (
            "Setup -> Sketches",
            resolve_drop_slot_for_section(
                DraggedTreeItem {
                    section: DragSection::Setups,
                    item_idx: 0,
                },
                DragSection::Sketches,
                &rects,
                probe_pos,
            ),
        ),
    ];

    world.gui_ext.drag_obs = obs;
    Ok(())
}

/// Verifies same-section reordering results, focus preservation, and cross-section drop rejection.
/// Exposed publicly for negative unit testing.
pub fn verify_drag_reorder_observations(obs: &DragReorderObservations) -> Result<(), StepError> {
    if obs.setup_order_after != obs.expected_setup_order {
        return Err(StepError::Assertion(format!(
            "setup order {:?} != expected {:?}",
            obs.setup_order_after, obs.expected_setup_order
        )));
    }
    if obs.setup_focus_after != obs.expected_setup_focus {
        return Err(StepError::Assertion(format!(
            "setup focus {:?} != expected {:?}",
            obs.setup_focus_after, obs.expected_setup_focus
        )));
    }
    if !obs.carryover_op_dirty {
        return Err(StepError::Assertion(
            "carryover-dependent setup operation was not marked out-of-date after setup reorder"
                .to_string(),
        ));
    }
    if obs.op_order_after != obs.expected_op_order || !obs.rest_op_dirty {
        return Err(StepError::Assertion(format!(
            "operation reorder failed (order={:?}, rest_dirty={})",
            obs.op_order_after, obs.rest_op_dirty
        )));
    }
    if obs.sketch_order_after != obs.expected_sketch_order
        || obs.sketch_focus_after != Some(InspectorFocus::Sketch { sketch_idx: 1 })
    {
        return Err(StepError::Assertion(format!(
            "sketch reorder failed (order={:?}, focus={:?})",
            obs.sketch_order_after, obs.sketch_focus_after
        )));
    }
    if obs.avoid_order_after != obs.expected_avoid_order
        || obs.avoid_focus_after != Some(InspectorFocus::KeepOutRegion { region_idx: 0 })
    {
        return Err(StepError::Assertion(format!(
            "keep-out region reorder failed (order={:?}, focus={:?})",
            obs.avoid_order_after, obs.avoid_focus_after
        )));
    }
    if obs.fixture_order_after != obs.expected_fixture_order || obs.fixture_sel_after != Some(1) {
        return Err(StepError::Assertion(format!(
            "fixture reorder failed (order={:?}, sel={:?})",
            obs.fixture_order_after, obs.fixture_sel_after
        )));
    }
    if obs.cross_section_slots.is_empty() {
        return Err(StepError::Assertion(
            "no cross-section drop checks recorded".to_string(),
        ));
    }
    for (label, slot) in &obs.cross_section_slots {
        if slot.is_some() {
            return Err(StepError::Assertion(format!(
                "cross-section drop '{label}' must be rejected (None), got {slot:?}"
            )));
        }
    }
    Ok(())
}

fn then_verify_drag_reordering_and_cross_section_rejection(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    verify_drag_reorder_observations(&world.gui_ext.drag_obs)
}

// ── Scenario 17: Undo/Redo document history ─────────────────────────────────────────────────────

fn given_project_with_undo_history(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_project_with_undo_history")?;
    let suffix = world.rng.u32_range("undo_job_suffix", 100, 999);
    let project = ProjectDocument::new(format!("Undo History Job {suffix}"));
    world.project = Some(project);
    Ok(())
}

fn when_perform_edits_undo_redo_and_branch(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix_a = world.rng.u32_range("undo_edit_a", 10, 99);
    let suffix_b = world.rng.u32_range("undo_edit_b", 100, 199);
    let suffix_c = world.rng.u32_range("undo_edit_c", 200, 299);
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    let mut history = UndoHistory::new(32);
    let snap_0 = project.clone();

    // Edit 1: add a sketch
    history.record_before_edit("Add Sketch", None, project);
    project.sketches.push(SketchLayer::new(
        "sk_u1",
        format!("Sketch {suffix_a}"),
        "setup_1",
    ));
    let snap_1 = project.clone();

    // Edit 2: add an operation
    history.record_before_edit("Add Operation", None, project);
    project.setups[0].operations.push(Operation::new(
        "op_u2",
        format!("Facing {suffix_b}"),
        OperationKind::Facing,
    ));
    let snap_2 = project.clone();

    // Edit 3: add a second setup
    history.record_before_edit("Add Setup", None, project);
    project.setups.push(Setup::new(
        "setup_u3",
        format!("Setup 2 {suffix_c}"),
        WorkOffsetSlot::G55,
    ));
    let snap_3 = project.clone();

    let mut checks = Vec::new();

    // Undo Edit 3 -> must equal snap_2
    let u3 = history.undo(project);
    checks.push((
        "undo edit 3 label".to_string(),
        u3.as_deref() == Some("Add Setup"),
    ));
    checks.push(("undo edit 3 state".to_string(), *project == snap_2));

    // Undo Edit 2 -> must equal snap_1
    let u2 = history.undo(project);
    checks.push((
        "undo edit 2 label".to_string(),
        u2.as_deref() == Some("Add Operation"),
    ));
    checks.push(("undo edit 2 state".to_string(), *project == snap_1));

    // Redo Edit 2 -> must equal snap_2 (while Edit 3 remains on redo stack!)
    let r2 = history.redo(project);
    checks.push((
        "redo edit 2 label".to_string(),
        r2.as_deref() == Some("Add Operation"),
    ));
    checks.push(("redo edit 2 state".to_string(), *project == snap_2));
    checks.push((
        "redo edit 3 still pending before branch".to_string(),
        history.can_redo() && history.peek_redo_label() == Some("Add Setup"),
    ));

    // New branching edit from snap_2 -> MUST clear remaining redo stack!
    history.record_before_edit("Rename Project Branch", None, project);
    project.project_name = format!("Branched Job {suffix_c}");
    let can_redo_after = history.can_redo();
    let redo_lbl_after = history.peek_redo_label().map(str::to_string);

    // Undoing the branching edit restores snap_2; undoing twice more restores snap_0!
    let _ = history.undo(project);
    let restored_snap_2 = *project == snap_2;
    let _ = history.undo(project);
    let _ = history.undo(project);
    let restored_snap_0 = *project == snap_0 && !history.can_undo();
    let _ = snap_3; // snap_3 was discarded by the branching edit

    checks.push(("undo all to initial snapshot".to_string(), restored_snap_0));

    world.gui_ext.history_checks = checks;
    world.gui_ext.history_can_redo_after_branch = can_redo_after;
    world.gui_ext.history_redo_label_after_branch = redo_lbl_after;
    world.gui_ext.history_undo_branch_restored = restored_snap_2;
    Ok(())
}

/// Verifies Undo/Redo state restoration and Redo-stack clearing after a branching edit.
/// Exposed publicly for negative unit testing.
pub fn verify_undo_redo_history(
    checks: &[(String, bool)],
    can_redo_after_branch: bool,
    redo_label_after_branch: Option<&str>,
    undo_branch_restored: bool,
) -> Result<(), StepError> {
    if checks.is_empty() {
        return Err(StepError::Assertion(
            "no undo/redo checks recorded".to_string(),
        ));
    }
    for (label, ok) in checks {
        if !ok {
            return Err(StepError::Assertion(format!(
                "Undo/Redo check failed: {label}"
            )));
        }
    }
    if can_redo_after_branch || redo_label_after_branch.is_some() {
        return Err(StepError::Assertion(format!(
            "branching edit did not clear Redo stack (can_redo={can_redo_after_branch}, label={redo_label_after_branch:?})"
        )));
    }
    if !undo_branch_restored {
        return Err(StepError::Assertion(
            "undoing the branching edit did not restore the pre-branch project state".to_string(),
        ));
    }
    Ok(())
}

fn then_verify_undo_redo_and_branch_clear(world: &mut BddWorld) -> Result<(), StepError> {
    verify_undo_redo_history(
        &world.gui_ext.history_checks,
        world.gui_ext.history_can_redo_after_branch,
        world.gui_ext.history_redo_label_after_branch.as_deref(),
        world.gui_ext.history_undo_branch_restored,
    )
}

// ── Scenario 18: Formula expression input & unit conversion ─────────────────────────────────────

fn given_expression_input_with_scoped_vars(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_expression_input_with_scoped_vars")?;
    let tool_d_mm = world.rng.f64_step("expr_tool_d_mm", 3.0, 12.0, 1.0);
    let stock_z_mm = world.rng.f64_step("expr_stock_z_mm", 10.0, 30.0, 2.0);
    let inch_num = *world
        .rng
        .pick("expr_inch_numerator", &[1u32, 3u32, 5u32])
        .ok_or_else(|| StepError::Execution("pick inch fraction".to_string()))?;
    let thou_val = world.rng.u32_range("expr_thou_offset", 5, 25);
    let factor = world.rng.f64_step("expr_tool_factor", 0.25, 0.55, 0.05);
    let bad_expr = *world
        .rng
        .pick(
            "expr_invalid_syntax",
            &["tool_d * +", "unknown_shop_var + 2mm", "(1/4 in"],
        )
        .ok_or_else(|| StepError::Execution("pick invalid expression".to_string()))?;

    let ctx = EvalContext::new(DisplayUnit::Millimeter)
        .with_var("tool_d", tool_d_mm)
        .with_var("tool_r", tool_d_mm * 0.5)
        .with_var("stock_z", stock_z_mm);

    let mixed_formula = format!("{inch_num}/8 in + {thou_val} thou");
    let mixed_expected = (f64::from(inch_num) / 8.0) * MM_PER_INCH + f64::from(thou_val) * 0.0254;
    let var_formula = format!("tool_d * {factor:.2} + stock_z * 0.1");
    let var_expected = tool_d_mm * factor + stock_z_mm * 0.1;

    world.gui_ext.expr_eval_ctx = Some(ctx);
    world.gui_ext.expr_mixed_formula = mixed_formula;
    world.gui_ext.expr_mixed_expected_mm = mixed_expected;
    world.gui_ext.expr_var_formula = var_formula;
    world.gui_ext.expr_var_expected_mm = var_expected;
    world.gui_ext.expr_invalid_formula = bad_expr.to_string();
    Ok(())
}

fn drive_expr_input_submit(
    ctx: &egui::Context,
    input: &mut ExpressionInput,
    eval_ctx: &EvalContext,
    time: &mut f64,
    text_to_enter: &str,
) -> Result<(), StepError> {
    let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(420.0, 120.0));
    let mut field_center: Option<Pos2> = None;

    // Frame 1: render widget to find its text box center
    *time += 0.1;
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(*time),
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let start = ui.cursor().min;
                let _ = input.show(ui, "bdd_expr_field", eval_ctx);
                field_center = Some(Pos2::new(start.x + 40.0, start.y + 10.0));
            });
        },
    );
    out.textures_delta.clear();
    let click_pos = field_center.ok_or_else(|| {
        StepError::Execution("failed to locate expression input widget".to_string())
    })?;

    // Frame 2: click text box to focus
    *time += 0.1;
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(*time),
            events: primary_click_events(click_pos),
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = input.show(ui, "bdd_expr_field", eval_ctx);
            });
        },
    );
    out.textures_delta.clear();

    // Frame 3: select all, type formula, and press Enter to commit
    *time += 0.1;
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(*time),
            events: vec![
                egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                },
                egui::Event::Text(text_to_enter.to_string()),
                egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = input.show(ui, "bdd_expr_field", eval_ctx);
            });
        },
    );
    out.textures_delta.clear();

    // Frame 4: click outside to ensure focus is released cleanly
    *time += 0.1;
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(*time),
            events: primary_click_events(Pos2::new(390.0, 100.0)),
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = input.show(ui, "bdd_expr_field", eval_ctx);
            });
        },
    );
    out.textures_delta.clear();
    Ok(())
}

fn when_enter_valid_and_invalid_expressions(world: &mut BddWorld) -> Result<(), StepError> {
    let eval_ctx = world
        .gui_ext
        .expr_eval_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("expr_eval_ctx".to_string()))?;
    let mixed_formula = world.gui_ext.expr_mixed_formula.clone();
    let var_formula = world.gui_ext.expr_var_formula.clone();
    let invalid_formula = world.gui_ext.expr_invalid_formula.clone();

    let egui_ctx = egui::Context::default();
    let mut widget = ExpressionInput::new(5.0, None);
    let mut time = 1.0_f64;

    // 1. Mixed-unit formula
    drive_expr_input_submit(&egui_ctx, &mut widget, &eval_ctx, &mut time, &mixed_formula)?;
    world.gui_ext.expr_mixed_actual_mm = widget.value_mm();

    // 2. Variable formula
    drive_expr_input_submit(&egui_ctx, &mut widget, &eval_ctx, &mut time, &var_formula)?;
    world.gui_ext.expr_var_actual_mm = widget.value_mm();

    // 3. Invalid formula -> evaluate_length_mm returns Err AND widget keeps previous valid value
    world.gui_ext.expr_invalid_eval_failed = evaluate_length_mm(&invalid_formula, &eval_ctx)
        .is_err()
        && ParamLength::parse(&invalid_formula, &eval_ctx).is_err();
    drive_expr_input_submit(
        &egui_ctx,
        &mut widget,
        &eval_ctx,
        &mut time,
        &invalid_formula,
    )?;
    world.gui_ext.expr_value_after_invalid_mm = widget.value_mm();
    world.gui_ext.expr_text_after_invalid = widget.param.expr.clone();
    Ok(())
}

/// Input snapshot verified by [`verify_expression_eval_and_error_safety`].
pub struct ExpressionEvalCheck<'a> {
    pub mixed_actual_mm: f64,
    pub mixed_expected_mm: f64,
    pub var_actual_mm: f64,
    pub var_expected_mm: f64,
    pub invalid_eval_failed: bool,
    pub after_invalid_mm: f64,
    pub after_invalid_expr: Option<&'a str>,
    pub expected_preserved_expr: &'a str,
}

/// Verifies mixed-unit and variable formula evaluation accuracy plus error safety on invalid syntax.
/// Exposed publicly for negative unit testing.
pub fn verify_expression_eval_and_error_safety(
    check: &ExpressionEvalCheck<'_>,
) -> Result<(), StepError> {
    if (check.mixed_actual_mm - check.mixed_expected_mm).abs() > 1e-4 {
        return Err(StepError::Assertion(format!(
            "mixed-unit expression evaluated to {:.6} mm, expected {:.6} mm",
            check.mixed_actual_mm, check.mixed_expected_mm
        )));
    }
    if (check.var_actual_mm - check.var_expected_mm).abs() > 1e-4 {
        return Err(StepError::Assertion(format!(
            "variable expression evaluated to {:.6} mm, expected {:.6} mm",
            check.var_actual_mm, check.var_expected_mm
        )));
    }
    if !check.invalid_eval_failed {
        return Err(StepError::Assertion(
            "invalid formula expression did not produce an evaluation error".to_string(),
        ));
    }
    if (check.after_invalid_mm - check.var_expected_mm).abs() > 1e-4
        || check.after_invalid_expr != Some(check.expected_preserved_expr)
    {
        return Err(StepError::Assertion(format!(
            "invalid formula corrupted stored value/expr: got ({:.6} mm, {:?}), expected ({:.6} mm, Some({:?}))",
            check.after_invalid_mm,
            check.after_invalid_expr,
            check.var_expected_mm,
            check.expected_preserved_expr
        )));
    }
    Ok(())
}

fn then_verify_expression_eval_and_error_safety(world: &mut BddWorld) -> Result<(), StepError> {
    verify_expression_eval_and_error_safety(&ExpressionEvalCheck {
        mixed_actual_mm: world.gui_ext.expr_mixed_actual_mm,
        mixed_expected_mm: world.gui_ext.expr_mixed_expected_mm,
        var_actual_mm: world.gui_ext.expr_var_actual_mm,
        var_expected_mm: world.gui_ext.expr_var_expected_mm,
        invalid_eval_failed: world.gui_ext.expr_invalid_eval_failed,
        after_invalid_mm: world.gui_ext.expr_value_after_invalid_mm,
        after_invalid_expr: world.gui_ext.expr_text_after_invalid.as_deref(),
        expected_preserved_expr: &world.gui_ext.expr_var_formula,
    })
}

// ── Scenario 19: Machine switch tool swap ───────────────────────────────────────────────────────

fn given_project_for_machine_switch_tool_swap(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_project_for_machine_switch_tool_swap")?;
    let builtins = builtin_machine_definitions();
    let generic_like: Vec<_> = builtins
        .iter()
        .filter(|m| m.id == "generic" || m.id == "milo-1.5" || m.id == "milo-2.0")
        .cloned()
        .collect();
    let makera_like: Vec<_> = builtins
        .iter()
        .filter(|m| m.id.starts_with("carvera"))
        .cloned()
        .collect();

    let flip_dir = world.rng.bool_choice("swap_direction_makera_to_generic");
    let (src_pool, dst_pool) = if flip_dir {
        (&makera_like, &generic_like)
    } else {
        (&generic_like, &makera_like)
    };
    let src_idx = world
        .rng
        .usize_range("swap_source_machine_idx", 0, src_pool.len() - 1);
    let dst_idx = world
        .rng
        .usize_range("swap_target_machine_idx", 0, dst_pool.len() - 1);
    let source_machine = src_pool[src_idx].clone();
    let target_machine = dst_pool[dst_idx].clone();
    world
        .rng
        .record_param("swap_source_machine_id", &source_machine.id);
    world
        .rng
        .record_param("swap_target_machine_id", &target_machine.id);

    let mut project = ProjectDocument::new("Machine Switch Tool Swap Project");
    project.machine_id = Some(source_machine.id.clone());

    let flat = source_machine
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .cloned()
        .ok_or_else(|| StepError::Execution("source machine missing FlatEndmill".to_string()))?;
    let ball = source_machine
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::BallEndmill { .. }))
        .cloned()
        .ok_or_else(|| StepError::Execution("source machine missing BallEndmill".to_string()))?;
    project.ensure_tool_embedded(&flat);
    project.ensure_tool_embedded(&ball);

    let mut op1 = Operation::new("op_1_flat", "Pocket Rough", OperationKind::Pocket2D);
    op1.tool_id = Some(flat.id.clone());
    op1.runtime_status = OperationStatus::Clean;
    let mut op2 = Operation::new("op_2_ball", "3D Ball Finish", OperationKind::Parallel3D);
    op2.tool_id = Some(ball.id.clone());
    op2.runtime_status = OperationStatus::Clean;
    project.setups[0].operations = vec![op1, op2];

    world.gui_ext.swap_original_tool_ids = vec![flat.id, ball.id];
    world.gui_ext.swap_source_machine = Some(source_machine);
    world.gui_ext.swap_target_machine = Some(target_machine);
    world.project = Some(project);
    Ok(())
}

fn when_switch_machine_and_confirm_tool_swap(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let source_machine = world
        .gui_ext
        .swap_source_machine
        .clone()
        .ok_or_else(|| StepError::MissingState("swap_source_machine".to_string()))?;
    let target_machine = world
        .gui_ext
        .swap_target_machine
        .clone()
        .ok_or_else(|| StepError::MissingState("swap_target_machine".to_string()))?;

    let plan = project.plan_machine_tool_swap(&target_machine);
    let mut modal = MachineToolSwapModalState::default();
    modal.open_for_plan(
        source_machine.name.clone(),
        target_machine.clone(),
        plan.clone(),
        true,
    );

    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(1024.0, 768.0));
    let mut time = 1.0_f64;

    // Warmup frames so anchored egui::Window finishes computing centered layout
    let mut confirm_rect = None;
    for _ in 0..3 {
        time += 0.1;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(time),
                ..Default::default()
            },
            |ui| {
                let _ = modal.show(ui.ctx(), AppTheme::Dark);
            },
        );
        out.textures_delta.clear();
        confirm_rect = find_text_rect_containing(&out.shapes, "Switch Machine & Swap Tools");
        if confirm_rect.is_some() {
            break;
        }
    }
    let confirm_rect = confirm_rect.ok_or_else(|| {
        StepError::Execution(
            "Switch Machine & Swap Tools button not rendered in swap modal".to_string(),
        )
    })?;

    // Frame 2: click confirm button to obtain commit payload
    time += 0.1;
    let mut commit_opt = None;
    let mut out2 = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(time),
            events: primary_click_events(confirm_rect.center()),
            ..Default::default()
        },
        |ui| {
            commit_opt = modal.show(ui.ctx(), AppTheme::Dark);
        },
    );
    out2.textures_delta.clear();

    let commit = commit_opt.ok_or_else(|| {
        StepError::Execution("clicking confirm in MachineToolSwapModal did not commit".to_string())
    })?;

    let mut history = UndoHistory::default();
    history.record_before_edit("Switch Machine & Swap Tools", None, project);
    let summary = project.apply_machine_tool_swap(
        &commit.target_machine,
        commit.sync_setups,
        &commit.choices,
        commit.prune_replaced_unused,
    );

    world.gui_ext.swap_post_machine_id = project.machine_id.clone();
    world.gui_ext.swap_post_op_tool_ids = project.setups[0]
        .operations
        .iter()
        .map(|o| o.tool_id.clone())
        .collect();
    world.gui_ext.swap_post_ops_all_dirty = project.setups[0]
        .operations
        .iter()
        .all(|o| o.runtime_status == OperationStatus::Dirty);
    world.gui_ext.swap_post_remaining_tool_ids =
        project.tools.iter().map(|t| t.id.clone()).collect();

    // Single Undo MUST restore previous machine + original tools atomically
    let _ = history.undo(project);
    world.gui_ext.swap_after_undo_machine_id = project.machine_id.clone();
    world.gui_ext.swap_after_undo_op_tool_ids = project.setups[0]
        .operations
        .iter()
        .map(|o| o.tool_id.clone())
        .collect();

    world.gui_ext.swap_plan = Some(plan);
    world.gui_ext.swap_commit = Some(commit);
    world.gui_ext.swap_summary = Some(summary);
    Ok(())
}

/// Verifies compatible tool swap proposals, atomic machine/tool switch, dirty marking, unused
/// tool pruning, and single-Undo restoration. Exposed publicly for negative unit testing.
#[allow(clippy::too_many_arguments)]
pub fn verify_machine_switch_tool_swap(
    source_machine: &MachineDefinition,
    target_machine: &MachineDefinition,
    original_tool_ids: &[ToolId],
    plan: &MachineToolSwapPlan,
    summary: &MachineToolSwapSummary,
    post_machine_id: Option<&str>,
    post_op_tool_ids: &[Option<ToolId>],
    post_ops_all_dirty: bool,
    post_remaining_tools: &[ToolId],
    after_undo_machine_id: Option<&str>,
    after_undo_op_tool_ids: &[Option<ToolId>],
) -> Result<(), StepError> {
    if plan.entries.is_empty() {
        return Err(StepError::Assertion(
            "expected at least one non-matching tool swap proposal when switching between distinct machine libraries"
                .to_string(),
        ));
    }
    for entry in &plan.entries {
        match &entry.suggested {
            ToolSwapChoice::ReplaceWith(cand) => {
                if std::mem::discriminant(&cand.geometry)
                    != std::mem::discriminant(&entry.current_tool.geometry)
                {
                    return Err(StepError::Assertion(format!(
                        "proposed replacement '{}' has mismatched cutter kind for '{}'",
                        cand.name, entry.current_tool.name
                    )));
                }
            }
            ToolSwapChoice::KeepExisting => {
                return Err(StepError::Assertion(format!(
                    "expected a compatible replacement proposal for '{}' on '{}', got KeepExisting",
                    entry.current_tool.name, target_machine.name
                )));
            }
        }
    }
    if post_machine_id != Some(target_machine.id.as_str()) {
        return Err(StepError::Assertion(format!(
            "project machine_id {:?} != target '{}'",
            post_machine_id, target_machine.id
        )));
    }
    if summary.replaced_tool_count == 0 || summary.updated_operation_count == 0 {
        return Err(StepError::Assertion(format!(
            "expected tool swap to replace tools and update operations, got {summary:?}"
        )));
    }
    for tid_opt in post_op_tool_ids {
        let tid = tid_opt
            .as_ref()
            .ok_or_else(|| StepError::Assertion("operation lost tool_id after swap".to_string()))?;
        if target_machine.tool(tid).is_none() {
            return Err(StepError::Assertion(format!(
                "swapped operation tool '{tid}' does not belong to target machine '{}'",
                target_machine.id
            )));
        }
    }
    if !post_ops_all_dirty {
        return Err(StepError::Assertion(
            "swapped operations were not marked out-of-date (Dirty)".to_string(),
        ));
    }
    for old_id in original_tool_ids {
        if !post_op_tool_ids.iter().any(|t| t.as_ref() == Some(old_id))
            && post_remaining_tools.contains(old_id)
        {
            return Err(StepError::Assertion(format!(
                "replaced unused tool '{old_id}' was not pruned from project tools"
            )));
        }
    }
    if after_undo_machine_id != Some(source_machine.id.as_str()) {
        return Err(StepError::Assertion(format!(
            "Undo did not restore source machine '{}' (got {:?})",
            source_machine.id, after_undo_machine_id
        )));
    }
    let expected_orig_opts: Vec<Option<ToolId>> =
        original_tool_ids.iter().cloned().map(Some).collect();
    if after_undo_op_tool_ids != expected_orig_opts.as_slice() {
        return Err(StepError::Assertion(format!(
            "Undo did not restore original operation tools: got {after_undo_op_tool_ids:?}, expected {expected_orig_opts:?}"
        )));
    }
    Ok(())
}

fn then_verify_machine_switch_tool_swap(world: &mut BddWorld) -> Result<(), StepError> {
    let src = world
        .gui_ext
        .swap_source_machine
        .as_ref()
        .ok_or_else(|| StepError::MissingState("swap_source_machine".to_string()))?;
    let dst = world
        .gui_ext
        .swap_target_machine
        .as_ref()
        .ok_or_else(|| StepError::MissingState("swap_target_machine".to_string()))?;
    let plan = world
        .gui_ext
        .swap_plan
        .as_ref()
        .ok_or_else(|| StepError::MissingState("swap_plan".to_string()))?;
    let summary = world
        .gui_ext
        .swap_summary
        .as_ref()
        .ok_or_else(|| StepError::MissingState("swap_summary".to_string()))?;

    verify_machine_switch_tool_swap(
        src,
        dst,
        &world.gui_ext.swap_original_tool_ids,
        plan,
        summary,
        world.gui_ext.swap_post_machine_id.as_deref(),
        &world.gui_ext.swap_post_op_tool_ids,
        world.gui_ext.swap_post_ops_all_dirty,
        &world.gui_ext.swap_post_remaining_tool_ids,
        world.gui_ext.swap_after_undo_machine_id.as_deref(),
        &world.gui_ext.swap_after_undo_op_tool_ids,
    )
}

// ── Scenario 20: 3D Viewport picking for cutting & keep-out targets ─────────────────────────────

fn given_open_cad_model_in_3d_viewport(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_open_cad_model_in_3d_viewport")?;
    let lx = world.rng.f64_step("pick_plate_x_mm", 72.0, 96.0, 4.0);
    let ly = world.rng.f64_step("pick_plate_y_mm", 56.0, 76.0, 4.0);
    let lz = world.rng.f64_step("pick_plate_z_mm", 12.0, 18.0, 2.0);
    let hole_r = world.rng.f64_step("pick_hole_r_mm", 4.0, 6.0, 0.5);
    let target_hole_idx = world.rng.usize_range("pick_target_hole_idx", 0, 1);

    let holes = vec![(lx * 0.42, ly * 0.5, hole_r), (lx * 0.72, ly * 0.5, hole_r)];
    let clear_xy = (lx * 0.14, ly * 0.22);

    let step =
        build_parametric_plate_step("bdd_vp_pick.step", [lx, ly, lz], 0.0, &holes, &[], false)?;
    let doc = Arc::new(
        MonstertruckKernel
            .load_step_bytes(
                "bdd_vp_pick.step",
                step.as_bytes(),
                DEFAULT_TESS_CHORD_TOL_MM,
            )
            .map_err(|e| StepError::Execution(format!("load viewport pick STEP: {e}")))?,
    );
    let sha = compute_sha256_hex(step.as_bytes());

    let mut project = ProjectDocument::new("Viewport Picking Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_vp_pick.step", &sha));
    project
        .avoid_regions
        .push(SharedAvoidRegion::new("avoid_1", "Bore Keep-Out"));
    project.setups[0].operations = vec![
        Operation::new("op_pocket", "Pocket Target", OperationKind::Pocket2D),
        Operation::new("op_drill", "Drill Target", OperationKind::DrillBore),
    ];

    let egui_ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&egui_ctx);
    app.install_headless_scene(project, Arc::clone(&doc), 1, ToolpathCache::new(16), 0);
    app.sync_viewport_scene_state();

    world.cad_doc = Some((*doc).clone());
    world.gui_ext.vp_app = Some(app);
    world.gui_ext.vp_plate_dims = [lx, ly, lz];
    world.gui_ext.vp_target_hole_xyr = holes[target_hole_idx];
    world.gui_ext.vp_clear_planar_xy = clear_xy;
    Ok(())
}

fn when_pick_face_and_bore_for_cutting_and_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_ext
        .vp_app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("vp_app".to_string()))?;
    let [_, _, lz] = world.gui_ext.vp_plate_dims;
    let (px, py) = world.gui_ext.vp_clear_planar_xy;
    let (hx, hy, hr) = world.gui_ext.vp_target_hole_xyr;

    let planar_ray = Ray3::new(DVec3::new(px, py, lz + 40.0), DVec3::NEG_Z)
        .ok_or_else(|| StepError::Execution("invalid planar pick ray".to_string()))?;

    // Angled ray entering the open top of the through-hole and hitting the internal cylindrical wall
    // at 90° (+Y side, well clear of the 0°/180° vertical seam edges) at mid-depth.
    let bore_origin = DVec3::new(hx, hy, lz + lz * 0.5);
    let bore_wall_pt = DVec3::new(hx, hy + hr, lz * 0.5);
    let bore_ray = Ray3::new(bore_origin, (bore_wall_pt - bore_origin).normalize())
        .ok_or_else(|| StepError::Execution("invalid bore pick ray".to_string()))?;

    let mm_per_px = 0.08;

    // 1. Cutting target: planar face on op 0 (Pocket2D)
    app.set_headless_pick_state(
        ViewportPickMode::OpPlanarFaces {
            setup_idx: 0,
            op_idx: 0,
        },
        GeometryPickTarget::CuttingArea,
    );
    let _ = app.pick_viewport_ray_click(&planar_ray, mm_per_px);

    // 2. Cutting target: cylindrical bore on op 1 (DrillBore)
    app.set_headless_pick_state(
        ViewportPickMode::OpCylindricalHoles {
            setup_idx: 0,
            op_idx: 1,
        },
        GeometryPickTarget::CuttingArea,
    );
    let _ = app.pick_viewport_ray_click(&bore_ray, mm_per_px);

    // 3. Keep-out target (operation local avoid): planar face on op 0
    app.set_headless_pick_state(
        ViewportPickMode::OpPlanarFaces {
            setup_idx: 0,
            op_idx: 0,
        },
        GeometryPickTarget::AvoidKeepOut,
    );
    let _ = app.pick_viewport_ray_click(&planar_ray, mm_per_px);

    // 4. Keep-out target (shared keep-out region 0): cylindrical bore
    app.set_headless_pick_state(
        ViewportPickMode::PickKeepOutGeometry { region_idx: 0 },
        GeometryPickTarget::CuttingArea,
    );
    let _ = app.pick_viewport_ray_click(&bore_ray, mm_per_px);

    let proj = app.project();
    world.gui_ext.vp_picked_cut_face =
        proj.setups[0].operations[0]
            .selections
            .first()
            .and_then(|s| match s {
                GeometrySelectionItem::PlanarFace { binding } => Some(FaceId(binding.last_index)),
                _ => None,
            });
    world.gui_ext.vp_picked_cut_bore =
        proj.setups[0].operations[1]
            .selections
            .first()
            .and_then(|s| match s {
                GeometrySelectionItem::CylindricalHole { binding } => {
                    Some(FaceId(binding.last_index))
                }
                _ => None,
            });
    world.gui_ext.vp_picked_op_avoid_face = proj.setups[0].operations[0]
        .avoid
        .selections
        .first()
        .and_then(|s| match s {
            GeometrySelectionItem::PlanarFace { binding } => Some(FaceId(binding.last_index)),
            _ => None,
        });
    world.gui_ext.vp_picked_shared_avoid_bore =
        proj.avoid_regions[0]
            .selections
            .first()
            .and_then(|s| match s {
                GeometrySelectionItem::CylindricalHole { binding } => {
                    Some(FaceId(binding.last_index))
                }
                _ => None,
            });
    Ok(())
}

/// Verifies picked CAD faces and cylindrical bores match exact top plane Z and target bore center/radius.
/// Exposed publicly for negative unit testing.
pub fn verify_viewport_pick_bindings(
    doc: &chip_cad::CadDocument,
    expected_top_z: f64,
    expected_hole_xyr: (f64, f64, f64),
    cut_face: Option<FaceId>,
    cut_bore: Option<FaceId>,
    op_avoid_face: Option<FaceId>,
    shared_avoid_bore: Option<FaceId>,
) -> Result<(), StepError> {
    let check_top_plane = |label: &str, fid_opt: Option<FaceId>| -> Result<(), StepError> {
        let fid = fid_opt.ok_or_else(|| {
            StepError::Assertion(format!("{label}: no planar face binding recorded"))
        })?;
        let face = doc.face(fid).ok_or_else(|| {
            StepError::Assertion(format!("{label}: FaceId({}) not found in CAD doc", fid.0))
        })?;
        match face.surface {
            SurfaceKind::Plane { origin_mm, normal }
                if (origin_mm.z - expected_top_z).abs() < 0.05 && normal.z.abs() > 0.99 =>
            {
                Ok(())
            }
            other => Err(StepError::Assertion(format!(
                "{label}: picked Face #{} is {other:?}, expected horizontal top plane at Z={expected_top_z:.2}",
                fid.0
            ))),
        }
    };

    let (hx, hy, hr) = expected_hole_xyr;
    let check_bore = |label: &str, fid_opt: Option<FaceId>| -> Result<(), StepError> {
        let fid = fid_opt.ok_or_else(|| {
            StepError::Assertion(format!("{label}: no cylindrical bore binding recorded"))
        })?;
        let face = doc.face(fid).ok_or_else(|| {
            StepError::Assertion(format!("{label}: FaceId({}) not found in CAD doc", fid.0))
        })?;
        match face.surface {
            SurfaceKind::Cylinder {
                axis_origin_mm,
                radius_mm,
                is_internal: true,
                ..
            } if (axis_origin_mm.x - hx).abs() < 0.1
                && (axis_origin_mm.y - hy).abs() < 0.1
                && (radius_mm - hr).abs() < 0.05 =>
            {
                Ok(())
            }
            other => Err(StepError::Assertion(format!(
                "{label}: picked Face #{} is {other:?}, expected internal cylindrical bore at ({hx:.2}, {hy:.2}) R={hr:.2}",
                fid.0
            ))),
        }
    };

    check_top_plane("cutting planar face", cut_face)?;
    check_bore("cutting cylindrical bore", cut_bore)?;
    check_top_plane("operation keep-out planar face", op_avoid_face)?;
    check_bore("shared keep-out cylindrical bore", shared_avoid_bore)?;
    Ok(())
}

fn then_verify_viewport_picks_bound_accurately(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    verify_viewport_pick_bindings(
        doc,
        world.gui_ext.vp_plate_dims[2],
        world.gui_ext.vp_target_hole_xyr,
        world.gui_ext.vp_picked_cut_face,
        world.gui_ext.vp_picked_cut_bore,
        world.gui_ext.vp_picked_op_avoid_face,
        world.gui_ext.vp_picked_shared_avoid_bore,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negative_browser_selection_and_drag_reorder_assertions_reject_regressions() {
        let wrong_focus = vec![BrowserSelectObservation {
            label: "Sketch 1".to_string(),
            expected_focus: InspectorFocus::Sketch { sketch_idx: 0 },
            actual_focus: InspectorFocus::Project,
            expected_inspector_text: "2D Sketch Layer".to_string(),
            inspector_texts: vec!["2D Sketch Layer".to_string()],
        }];
        assert!(matches!(
            verify_browser_selection_observations(&wrong_focus),
            Err(StepError::Assertion(_))
        ));

        let bad_drag = DragReorderObservations {
            setup_order_after: vec!["setup_1".to_string()],
            expected_setup_order: vec!["setup_1".to_string()],
            setup_focus_after: Some(InspectorFocus::Setup { setup_idx: 0 }),
            expected_setup_focus: Some(InspectorFocus::Setup { setup_idx: 0 }),
            carryover_op_dirty: true,
            op_order_after: vec!["op_1".to_string()],
            expected_op_order: vec!["op_1".to_string()],
            rest_op_dirty: true,
            sketch_order_after: vec!["sk_2".to_string(), "sk_1".to_string()],
            expected_sketch_order: vec!["sk_2".to_string(), "sk_1".to_string()],
            sketch_focus_after: Some(InspectorFocus::Sketch { sketch_idx: 1 }),
            avoid_order_after: vec!["avoid_2".to_string(), "avoid_1".to_string()],
            expected_avoid_order: vec!["avoid_2".to_string(), "avoid_1".to_string()],
            avoid_focus_after: Some(InspectorFocus::KeepOutRegion { region_idx: 0 }),
            fixture_order_after: vec!["fix_2".to_string(), "fix_1".to_string()],
            expected_fixture_order: vec!["fix_2".to_string(), "fix_1".to_string()],
            fixture_sel_after: Some(1),
            cross_section_slots: vec![("Operation -> Fixtures", Some(0))],
        };
        assert!(matches!(
            verify_drag_reorder_observations(&bad_drag),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_history_expression_swap_and_picking_assertions_reject_defects() {
        assert!(matches!(
            verify_undo_redo_history(&[("ok".to_string(), true)], true, Some("Stale"), true),
            Err(StepError::Assertion(_))
        ));

        assert!(matches!(
            verify_expression_eval_and_error_safety(&ExpressionEvalCheck {
                mixed_actual_mm: 6.35,
                mixed_expected_mm: 6.35,
                var_actual_mm: 2.5,
                var_expected_mm: 2.5,
                invalid_eval_failed: true,
                after_invalid_mm: 0.0, // corrupted value after invalid syntax!
                after_invalid_expr: None,
                expected_preserved_expr: "tool_d * 0.4",
            }),
            Err(StepError::Assertion(_))
        ));

        let empty_doc = chip_cad::CadDocument::empty();
        assert!(matches!(
            verify_viewport_pick_bindings(
                &empty_doc,
                12.0,
                (30.0, 25.0, 4.0),
                None,
                None,
                None,
                None
            ),
            Err(StepError::Assertion(_))
        ));
    }
}
