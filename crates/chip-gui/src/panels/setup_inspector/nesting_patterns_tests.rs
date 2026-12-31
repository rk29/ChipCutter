#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use chip_cad::{
    BodyId, CadDocument, MeshDiagnostics, MeshFormat, MeshTriangle, MeshUnitKind, PartKey,
    TriangleMeshBody,
};
use chip_cam::{
    GeometrySelectionItem, HeightReference, HeightSpec, Operation, OperationKind,
    SetupPartPlacement, StrategyParams, TabMarker3D, generate_operation_toolpath,
};
use chip_math::{Aabb3, DVec2, DVec3, DisplayUnit, EvalContext};
use chip_project::{ModelEntry, ModelRole, ProjectDocument, UndoHistory};
use chip_tools::{ToolLibrary, default_starter_tool_library};

use crate::{
    app::ChipCutterApp,
    camera::CadCamera,
    panels::{
        GeometryPickTarget, OperationTab, SetupTab, ViewportPickMode,
        operation_inspector::{OperationInspectorCtx, show_operation_inspector},
        setup_inspector::{
            FixtureSafetySummary, GuiMirrorAxis, GuiPatternMode, NestingCardSection,
            SetupInspectorCtx, SetupInspectorResult, SetupMultiPartCtx, SetupNestingUiState,
            show_setup_inspector,
        },
    },
    theme::{AppTheme, apply_theme},
    viewport::{
        HighlightState,
        gizmos::{PartTransformGizmoState, build_edge_and_scene_instances},
        highlight::ToolpathRenderEntry,
    },
};

const BANNED_GLYPHS: &[char] = &['☑', '☐', '▾', '▸', '↳', '✓', '✕', '⚠', '●', '○', '◆'];

fn make_box_doc(name: &str, w: f64, d: f64, h: f64) -> CadDocument {
    let vertices_mm = vec![
        DVec3::new(0.0, 0.0, 0.0),
        DVec3::new(w, 0.0, 0.0),
        DVec3::new(w, d, 0.0),
        DVec3::new(0.0, d, 0.0),
        DVec3::new(0.0, 0.0, h),
        DVec3::new(w, 0.0, h),
        DVec3::new(w, d, h),
        DVec3::new(0.0, d, h),
    ];
    let tris = [
        [0, 2, 1],
        [0, 3, 2],
        [4, 5, 6],
        [4, 6, 7],
        [0, 1, 5],
        [0, 5, 4],
        [1, 2, 6],
        [1, 6, 5],
        [2, 3, 7],
        [2, 7, 6],
        [3, 0, 4],
        [3, 4, 7],
    ];
    let triangles = tris
        .into_iter()
        .map(|indices| {
            let a = vertices_mm[indices[0] as usize];
            let b = vertices_mm[indices[1] as usize];
            let c = vertices_mm[indices[2] as usize];
            MeshTriangle {
                indices,
                normal: (b - a).cross(c - a).normalize_or_zero(),
                aabb: Aabb3::from_points([a, b, c]),
            }
        })
        .collect();
    let mesh = TriangleMeshBody {
        id: BodyId(0),
        name: name.to_string(),
        format: MeshFormat::StlAscii,
        detected_unit: Some(MeshUnitKind::Millimeter),
        applied_unit: MeshUnitKind::Millimeter,
        vertices_mm,
        triangles,
        aabb_mm: Aabb3::new(DVec3::ZERO, DVec3::new(w, d, h)),
        diagnostics: MeshDiagnostics {
            raw_triangle_count: 12,
            valid_triangle_count: 12,
            degenerate_triangles_removed: 0,
            welded_vertex_count: 8,
            open_boundary_edges: 0,
            non_manifold_edges: 0,
            is_watertight: true,
            signed_volume_mm3: w * d * h,
        },
    };
    CadDocument::from_mesh(name.to_string(), mesh)
}

fn collect_text_entries(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, egui::Rect)> {
    let mut entries = Vec::new();
    for cs in shapes {
        if let egui::epaint::Shape::Text(ts) = &cs.shape {
            let s = ts.galley.job.text.clone();
            let r = egui::Rect::from_min_size(ts.pos, ts.galley.size());
            entries.push((s, r));
        }
    }
    entries
}

fn assert_no_banned_glyphs(entries: &[(String, egui::Rect)], context: &str) {
    for (text, _) in entries {
        for ch in BANNED_GLYPHS {
            assert!(
                !text.contains(*ch),
                "Banned Unicode glyph {ch:?} found in {context}: {text:?}"
            );
        }
    }
}

struct SetupHarness {
    doc_session: chip_project::ProjectSession,
    part_cads: BTreeMap<String, Arc<CadDocument>>,
    primary_doc: Arc<CadDocument>,
    tab: SetupTab,
    pick_mode: ViewportPickMode,
    selected_part: Option<PartKey>,
    gizmo: PartTransformGizmoState,
    nesting_ui: SetupNestingUiState,
    ctx: egui::Context,
    screen_size: egui::Vec2,
}

impl SetupHarness {
    fn new_two_part(theme: AppTheme, width: f32) -> Self {
        let mut project = ProjectDocument::new("NestingTestProj");
        project.models = vec![
            ModelEntry {
                id: "part_a".to_string(),
                path: "part_a.stl".to_string(),
                sha256: String::new(),
                role: ModelRole::Part,
                unit_override: None,
                transform: chip_cad::ModelTransform::default(),
            },
            ModelEntry {
                id: "part_b".to_string(),
                path: "part_b.stl".to_string(),
                sha256: String::new(),
                role: ModelRole::Part,
                unit_override: None,
                transform: chip_cad::ModelTransform::default(),
            },
        ];
        let doc_a = Arc::new(make_box_doc("PartA", 40.0, 30.0, 10.0));
        let doc_b = Arc::new(make_box_doc("PartB", 35.0, 25.0, 10.0));
        let mut part_cads = BTreeMap::new();
        part_cads.insert("part_a".to_string(), Arc::clone(&doc_a));
        part_cads.insert("part_b".to_string(), Arc::clone(&doc_b));

        let ctx = egui::Context::default();
        apply_theme(&ctx, theme);
        Self {
            doc_session: chip_project::ProjectSession::new(project),
            part_cads,
            primary_doc: doc_a,
            tab: SetupTab::Wcs,
            pick_mode: ViewportPickMode::InspectEntity,
            selected_part: Some(PartKey::whole_model("part_a")),
            gizmo: PartTransformGizmoState::default(),
            nesting_ui: SetupNestingUiState::default(),
            ctx,
            screen_size: egui::vec2(width, 2400.0),
        }
    }

    fn new_single_part(theme: AppTheme) -> Self {
        let mut project = ProjectDocument::new("SinglePartPattern");
        project.models = vec![ModelEntry {
            id: "bracket".to_string(),
            path: "bracket.stl".to_string(),
            sha256: String::new(),
            role: ModelRole::Part,
            unit_override: None,
            transform: chip_cad::ModelTransform::default(),
        }];
        let doc = Arc::new(make_box_doc("Bracket", 30.0, 20.0, 10.0));
        let mut part_cads = BTreeMap::new();
        part_cads.insert("bracket".to_string(), Arc::clone(&doc));

        let ctx = egui::Context::default();
        apply_theme(&ctx, theme);
        Self {
            doc_session: chip_project::ProjectSession::new(project),
            part_cads,
            primary_doc: doc,
            tab: SetupTab::Wcs,
            pick_mode: ViewportPickMode::InspectEntity,
            selected_part: None,
            gizmo: PartTransformGizmoState::default(),
            nesting_ui: SetupNestingUiState::default(),
            ctx,
            screen_size: egui::vec2(460.0, 2400.0),
        }
    }

    fn run_frame(
        &mut self,
        events: Vec<egui::Event>,
    ) -> (Vec<(String, egui::Rect)>, SetupInspectorResult) {
        let mut sel_fix = None;
        let mut show_fix = true;
        let mut show_27 = false;
        let mut show_z = false;
        let mut open_mm = false;
        let mut open_post = None;
        let mut m_changed = false;
        let mut sw_mid = None;
        let mut imp_fix = false;
        let mut open_fj = false;
        let mut open_fp = false;
        let mut open_sj = false;
        let mut res = SetupInspectorResult::default();

        let mut out = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    self.screen_size,
                )),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    res = show_setup_inspector(
                        ui,
                        SetupInspectorCtx {
                            doc_session: &mut self.doc_session,
                            setup_idx: 0,
                            project_dir: None,
                            cad_doc: Some(&self.primary_doc),
                            resolved: None,
                            resolved_fixtures: &[],
                            fixture_safety: FixtureSafetySummary::default(),
                            tab: &mut self.tab,
                            pick_mode: &mut self.pick_mode,
                            selected_fixture_idx: &mut sel_fix,
                            show_fixtures: &mut show_fix,
                            show_27pt_dots: &mut show_27,
                            show_z_planes: &mut show_z,
                            machines: &[],
                            open_machine_manager: &mut open_mm,
                            open_post_inspector: &mut open_post,
                            machine_changed: &mut m_changed,
                            switch_machine_id: &mut sw_mid,
                            import_fixture_requested: &mut imp_fix,
                            open_flip_jig_wizard: &mut open_fj,
                            open_fixture_plate_wizard: &mut open_fp,
                            open_soft_jaw_wizard: &mut open_sj,
                            multi_part: Some(SetupMultiPartCtx {
                                part_cads: &self.part_cads,
                                selected_setup_part: &mut self.selected_part,
                                part_gizmo: &mut self.gizmo,
                                nesting_ui: Some(&mut self.nesting_ui),
                            }),
                        },
                    );
                });
            },
        );
        out.textures_delta.clear();
        (collect_text_entries(&out.shapes), res)
    }

    fn click_label(&mut self, label: &str) -> SetupInspectorResult {
        let (entries, _) = self.run_frame(Vec::new());
        let pos = entries
            .iter()
            .find(|(s, _)| s == label)
            .map(|(_, r)| r.center())
            .unwrap_or_else(|| {
                let seen: Vec<&str> = entries.iter().map(|(s, _)| s.as_str()).collect();
                panic!("Missing widget label {label:?}; rendered labels: {seen:?}");
            });
        let mut last_res = SetupInspectorResult::default();
        for pressed in [true, false] {
            let (_, res) = self.run_frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
            if res.part_placements_changed {
                last_res.part_placements_changed = true;
            }
        }
        last_res
    }
}

#[test]
fn setup_nesting_and_patterns_10_frame_layout_stability_dark_and_light() {
    for theme in AppTheme::ALL {
        for width in [460.0_f32, 340.0_f32] {
            for section in [
                NestingCardSection::Patterns,
                NestingCardSection::SheetNesting,
            ] {
                let mut h = SetupHarness::new_two_part(theme, width);
                let setup_id = h.doc_session.doc().setups[0].id.clone();
                let form = h.nesting_ui.for_setup_mut(&setup_id);
                form.active_section = section;
                form.pattern_mode = GuiPatternMode::Rectangular2D;
                form.sheet_width_mm = 70.0;
                form.sheet_height_mm = 50.0;

                if section == NestingCardSection::SheetNesting {
                    let _ = h.click_label("Nest Sheet");
                }

                let mut baseline: Option<Vec<(String, egui::Rect)>> = None;
                for frame in 0..10 {
                    let (entries, _) = h.run_frame(Vec::new());
                    assert_no_banned_glyphs(
                        &entries,
                        &format!("SetupInspector ({theme:?}, w={width}, {section:?})"),
                    );
                    if frame == 2 {
                        baseline = Some(entries);
                    } else if frame > 2
                        && let Some(base) = &baseline
                    {
                        assert_eq!(
                            base.len(),
                            entries.len(),
                            "Frame {frame} widget count drifted ({theme:?}, w={width}, {section:?})"
                        );
                        for ((bt, br), (ct, cr)) in base.iter().zip(entries.iter()) {
                            assert_eq!(bt, ct);
                            let dx = (br.min.x - cr.min.x).abs();
                            let dy = (br.min.y - cr.min.y).abs();
                            let dw = (br.width() - cr.width()).abs();
                            let dh = (br.height() - cr.height()).abs();
                            assert!(
                                dx <= 1.0 && dy <= 1.0 && dw <= 1.0 && dh <= 1.0,
                                "Frame {frame} drifted > 1.0 px ({theme:?}, w={width}, {section:?}) on {bt:?}: dx={dx} dy={dy} dw={dw} dh={dh}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn rectangular_polar_mirror_patterns_and_atomic_undo_redo() {
    let mut h = SetupHarness::new_single_part(AppTheme::Dark);

    // 1. Apply Rectangular 2D (default 2x2 = 4 total instances)
    let res_rect = h.click_label("Apply Pattern");
    assert!(res_rect.part_placements_changed);
    assert_eq!(h.doc_session.doc().setups[0].part_placements.len(), 4);
    assert_eq!(h.doc_session.doc().setups[0].part_patterns.len(), 1);
    assert!(h.doc_session.can_undo());

    // Render one frame and confirm ASCII instance badge renders cleanly
    let (entries, _) = h.run_frame(Vec::new());
    assert!(
        entries.iter().any(|(s, _)| s.starts_with("#rect_1_r")),
        "expected rectangular instance badge pill in Part Placements card"
    );

    // Single-step Undo restores pre-pattern empty placements
    let undone = h.doc_session.undo();
    assert_eq!(undone.as_deref(), Some("Apply Part Pattern"));
    assert!(h.doc_session.doc().setups[0].part_placements.is_empty());
    assert!(h.doc_session.doc().setups[0].part_patterns.is_empty());

    // Redo reapplies all 4 instances
    let redone = h.doc_session.redo();
    assert_eq!(redone.as_deref(), Some("Apply Part Pattern"));
    assert_eq!(h.doc_session.doc().setups[0].part_placements.len(), 4);

    // Clear Pattern removes derived instances with atomic Undo
    let res_clear = h.click_label("Clear Pattern");
    assert!(res_clear.part_placements_changed);
    assert_eq!(h.doc_session.doc().setups[0].part_placements.len(), 1);
    assert!(h.doc_session.doc().setups[0].part_patterns.is_empty());

    // 2. Switch to Polar mode via real egui click and apply (default count = 4)
    let _ = h.click_label("Polar");
    let setup_id = h.doc_session.doc().setups[0].id.clone();
    assert_eq!(
        h.nesting_ui.for_setup(&setup_id).unwrap().pattern_mode,
        GuiPatternMode::Polar2D
    );
    let res_polar = h.click_label("Apply Pattern");
    assert!(res_polar.part_placements_changed);
    assert_eq!(h.doc_session.doc().setups[0].part_placements.len(), 4);
    assert_eq!(h.doc_session.undo().as_deref(), Some("Apply Part Pattern"));
    assert_eq!(h.doc_session.doc().setups[0].part_placements.len(), 1);

    // 3. Switch to Mirror mode -> Axis XY -> Apply Pattern (4 quadrant copies in 1 atomic undo)
    let _ = h.click_label("Mirror");
    let _ = h.click_label("XY");
    assert_eq!(
        h.nesting_ui.for_setup(&setup_id).unwrap().mirror_axis,
        GuiMirrorAxis::XY
    );
    let res_mirror = h.click_label("Apply Pattern");
    assert!(res_mirror.part_placements_changed);
    assert_eq!(h.doc_session.doc().setups[0].part_placements.len(), 4);
    assert!(
        h.doc_session.doc().setups[0]
            .part_placements
            .iter()
            .any(|p| p.mirror_x && !p.mirror_y)
    );
    assert!(
        h.doc_session.doc().setups[0]
            .part_placements
            .iter()
            .any(|p| !p.mirror_x && p.mirror_y)
    );
    assert!(
        h.doc_session.doc().setups[0]
            .part_placements
            .iter()
            .any(|p| p.mirror_x && p.mirror_y)
    );
    // Single-step undo reverts all 3 mirror specs atomically
    assert_eq!(h.doc_session.undo().as_deref(), Some("Apply Part Pattern"));
    assert_eq!(h.doc_session.doc().setups[0].part_placements.len(), 1);
    assert!(h.doc_session.doc().setups[0].part_patterns.is_empty());
}

#[test]
fn per_placement_mirror_x_and_mirror_y_toggles_with_atomic_undo() {
    let mut h = SetupHarness::new_two_part(AppTheme::Dark, 460.0);

    // Toggle Mirror X via explicit checkbox in selected part detail section
    let res_mx = h.click_label("Mirror X");
    assert!(res_mx.part_placements_changed);
    let pa = h.doc_session.doc().setups[0]
        .part_placements
        .iter()
        .find(|p| p.model_id == "part_a")
        .unwrap();
    assert!(pa.mirror_x);
    assert!(!pa.mirror_y);

    // Toggle Mirror Y via explicit checkbox
    let res_my = h.click_label("Mirror Y");
    assert!(res_my.part_placements_changed);
    let pa = h.doc_session.doc().setups[0]
        .part_placements
        .iter()
        .find(|p| p.model_id == "part_a")
        .unwrap();
    assert!(pa.mirror_x);
    assert!(pa.mirror_y);

    // Undo reverts Mirror Y, then Undo reverts Mirror X
    assert_eq!(
        h.doc_session.undo().as_deref(),
        Some("Toggle Part Mirror Y")
    );
    let pa = h.doc_session.doc().setups[0]
        .part_placements
        .iter()
        .find(|p| p.model_id == "part_a")
        .unwrap();
    assert!(pa.mirror_x);
    assert!(!pa.mirror_y);

    assert_eq!(
        h.doc_session.undo().as_deref(),
        Some("Toggle Part Mirror X")
    );
    assert!(h.doc_session.doc().setups[0].part_placements.is_empty());
}

#[test]
fn sheet_nesting_utilization_overflow_badge_stock_sync_and_undo() {
    let mut h = SetupHarness::new_two_part(AppTheme::Light, 460.0);
    let setup_id = h.doc_session.doc().setups[0].id.clone();

    // Switch to 2D Sheet Nesting sub-tab via real click
    let _ = h.click_label("2D Sheet Nesting");
    assert_eq!(
        h.nesting_ui.for_setup(&setup_id).unwrap().active_section,
        NestingCardSection::SheetNesting
    );

    // Configure tight sheet + multiple quantities to force an overflow while placing >= 1 part
    {
        let form = h.nesting_ui.for_setup_mut(&setup_id);
        form.sheet_width_mm = 100.0;
        form.sheet_height_mm = 70.0;
        form.border_margin_mm = 5.0;
        form.min_spacing_mm = 6.0;
        form.tool_diameter_mm = 6.0;
        form.sync_stock = true;
        form.quantities.insert("part_a".to_string(), 3);
        form.quantities.insert("part_b".to_string(), 3);
    }

    let stock_before = h.doc_session.doc().setups[0].stock.clone();
    let res = h.click_label("Nest Sheet");
    assert!(res.part_placements_changed);

    let report = h
        .nesting_ui
        .for_setup(&setup_id)
        .unwrap()
        .last_nest_report
        .clone()
        .expect("SheetNestReport must be stored after clicking Nest Sheet");
    assert!(report.placed_count >= 1);
    assert!(report.placed_count < report.requested_count);
    assert!(!report.unplaced_overflow.is_empty());
    assert!(report.utilization_pct > 0.0);
    assert!(report.stock_synced);
    assert_ne!(h.doc_session.doc().setups[0].stock, stock_before);

    // Render a frame and verify utilization % + overflow pill + overflow warning banner
    let (entries, _) = h.run_frame(Vec::new());
    assert_no_banned_glyphs(&entries, "SheetNestingReadout");
    assert!(
        entries
            .iter()
            .any(|(s, _)| s.contains("Sheet utilization:") && s.contains("overflow")),
        "expected utilization + overflow summary strip in rendered text"
    );
    assert!(
        entries.iter().any(|(s, _)| s.starts_with("Overflow:")),
        "expected Overflow badge pill in rendered text"
    );
    assert!(
        entries
            .iter()
            .any(|(s, _)| s.starts_with("Unplaced overflow:")),
        "expected Unplaced overflow warning banner in rendered text"
    );

    // Atomic single-step Undo restores both placements AND pre-sync stock
    assert_eq!(h.doc_session.undo().as_deref(), Some("Nest Parts on Sheet"));
    assert!(h.doc_session.doc().setups[0].part_placements.is_empty());
    assert!(h.doc_session.doc().setups[0].sheet_nest.is_none());
    assert_eq!(h.doc_session.doc().setups[0].stock, stock_before);
}

#[test]
fn contour2d_shared_tabs_and_outer_silhouettes_ui_compute_and_viewport_style() {
    // 1. Drive real egui widgets on Operation Inspector for Contour2D (Geometry + Passes tabs)
    let mut project = ProjectDocument::new("SharedTabsUi");
    project.models = vec![
        ModelEntry {
            id: "part_a".to_string(),
            path: "part_a.stl".to_string(),
            sha256: String::new(),
            role: ModelRole::Part,
            unit_override: None,
            transform: chip_cad::ModelTransform::default(),
        },
        ModelEntry {
            id: "part_b".to_string(),
            path: "part_b.stl".to_string(),
            sha256: String::new(),
            role: ModelRole::Part,
            unit_override: None,
            transform: chip_cad::ModelTransform::default(),
        },
    ];
    let doc_a = make_box_doc("PartA", 40.0, 30.0, 10.0);
    let doc_b = make_box_doc("PartB", 40.0, 30.0, 10.0);
    let mut part_cads = BTreeMap::new();
    part_cads.insert("part_a".to_string(), doc_a);
    part_cads.insert("part_b".to_string(), doc_b);

    // Place parts 8 mm apart along X (wall-to-wall gap = 8 mm, within shared tab bridge range for 6 mm tool)
    project.setups[0].part_placements = vec![
        SetupPartPlacement::new("part_a"),
        SetupPartPlacement {
            model_id: "part_b".to_string(),
            transform: chip_cam::SetupModelTransform::with_euler_deg([0.0; 3], [48.0, 0.0, 0.0]),
            ..SetupPartPlacement::default()
        },
    ];

    let starter = default_starter_tool_library();
    let flat_6mm = starter.tools[0].clone();
    project.tools = vec![flat_6mm.clone()];
    let mut op = Operation::new("op_cnt", "Nested Contour", OperationKind::Contour2D);
    op.tool_id = Some(flat_6mm.id.clone());
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    project.setups[0].operations.push(op);

    let composed_doc = chip_project::compose_setup_cad_document(&project, 0, &part_cads)
        .expect("compose two-part CAD doc")
        .doc;
    let resolved = project.setups[0]
        .resolve_immutable(&composed_doc, DisplayUnit::Millimeter)
        .expect("resolve setup");

    let mut history = UndoHistory::default();
    let global_tools = ToolLibrary::default();
    let mut op_tab = OperationTab::Geometry;
    let mut pick_mode = ViewportPickMode::InspectEntity;
    let mut pick_target = GeometryPickTarget::CuttingArea;
    let mut editing_avoid = None;
    let mut lock_chipload = true;
    let mut show_z_planes = false;
    let mut show_reach_heatmap = false;
    let mut auto_rot = false;
    let mut open_tl = false;
    let ctx = egui::Context::default();
    apply_theme(&ctx, AppTheme::Dark);

    let run_op_frame = |ctx: &egui::Context,
                        project: &mut ProjectDocument,
                        history: &mut UndoHistory,
                        op_tab: &mut OperationTab,
                        pick_mode: &mut ViewportPickMode,
                        pick_target: &mut GeometryPickTarget,
                        editing_avoid: &mut Option<String>,
                        lock_chipload: &mut bool,
                        show_z_planes: &mut bool,
                        show_reach_heatmap: &mut bool,
                        auto_rot: &mut bool,
                        open_tl: &mut bool,
                        events: Vec<egui::Event>| {
        let mut doc_session = chip_project::ProjectSession::from_parts(
            std::mem::replace(project, ProjectDocument::new("")),
            std::mem::take(history),
        );
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(460.0, 2200.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = show_operation_inspector(
                        ui,
                        OperationInspectorCtx {
                            doc_session: &mut doc_session,
                            setup_idx: 0,
                            op_idx: 0,
                            global_tools: &global_tools,
                            active_machine: None,
                            cad_doc: Some(&composed_doc),
                            resolved_setup: Some(&resolved),
                            surface_mesh: None,
                            boundary_preview: None,
                            selected_face_normal_wcs: None,
                            extracted: None,
                            tab: op_tab,
                            pick_mode,
                            pick_target,
                            editing_shared_avoid_id: editing_avoid,
                            lock_chipload,
                            show_z_planes,
                            show_reach_heatmap,
                            force_expand_machinability: false,
                            auto_rotate_indexed_op: auto_rot,
                            open_tool_manager: open_tl,
                            sim_engine: chip_sim::SimEngineKind::default(),
                        },
                    );
                });
            },
        );
        let (doc, hist) = doc_session.into_parts();
        *project = doc;
        *history = hist;
        out.textures_delta.clear();
        collect_text_entries(&out.shapes)
    };

    #[allow(clippy::too_many_arguments)]
    let click_op_label = |label: &str,
                          ctx: &egui::Context,
                          project: &mut ProjectDocument,
                          history: &mut UndoHistory,
                          op_tab: &mut OperationTab,
                          pick_mode: &mut ViewportPickMode,
                          pick_target: &mut GeometryPickTarget,
                          editing_avoid: &mut Option<String>,
                          lock_chipload: &mut bool,
                          show_z_planes: &mut bool,
                          show_reach_heatmap: &mut bool,
                          auto_rot: &mut bool,
                          open_tl: &mut bool| {
        let entries = run_op_frame(
            ctx,
            project,
            history,
            op_tab,
            pick_mode,
            pick_target,
            editing_avoid,
            lock_chipload,
            show_z_planes,
            show_reach_heatmap,
            auto_rot,
            open_tl,
            Vec::new(),
        );
        let pos = entries
            .iter()
            .find(|(s, _)| s == label)
            .map(|(_, r)| r.center())
            .unwrap_or_else(|| {
                let seen: Vec<&str> = entries.iter().map(|(s, _)| s.as_str()).collect();
                panic!("Missing op inspector label {label:?}; rendered: {seen:?}");
            });
        for pressed in [true, false] {
            let _ = run_op_frame(
                ctx,
                project,
                history,
                op_tab,
                pick_mode,
                pick_target,
                editing_avoid,
                lock_chipload,
                show_z_planes,
                show_reach_heatmap,
                auto_rot,
                open_tl,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
    };

    // Click "+ All Part Outer Silhouettes" on Geometry tab
    click_op_label(
        "+ All Part Outer Silhouettes",
        &ctx,
        &mut project,
        &mut history,
        &mut op_tab,
        &mut pick_mode,
        &mut pick_target,
        &mut editing_avoid,
        &mut lock_chipload,
        &mut show_z_planes,
        &mut show_reach_heatmap,
        &mut auto_rot,
        &mut open_tl,
    );
    assert!(
        project.setups[0].operations[0].selections.contains(
            &GeometrySelectionItem::PartOuterSilhouettes {
                part_keys: Vec::new()
            }
        ),
        "PartOuterSilhouettes must be added via Geometry tab UI"
    );

    // Switch to Passes tab, expand Holding Tabs disclosure card, and enable Holding Tabs + Shared Holding Tabs via real egui clicks
    op_tab = OperationTab::Passes;
    click_op_label(
        "Holding Tabs",
        &ctx,
        &mut project,
        &mut history,
        &mut op_tab,
        &mut pick_mode,
        &mut pick_target,
        &mut editing_avoid,
        &mut lock_chipload,
        &mut show_z_planes,
        &mut show_reach_heatmap,
        &mut auto_rot,
        &mut open_tl,
    );
    {
        let entries = run_op_frame(
            &ctx,
            &mut project,
            &mut history,
            &mut op_tab,
            &mut pick_mode,
            &mut pick_target,
            &mut editing_avoid,
            &mut lock_chipload,
            &mut show_z_planes,
            &mut show_reach_heatmap,
            &mut auto_rot,
            &mut open_tl,
            Vec::new(),
        );
        let pos = entries
            .iter()
            .rfind(|(s, _)| s == "Enabled")
            .map(|(_, r)| r.center())
            .expect("Holding Tabs Enabled checkbox must render");
        for pressed in [true, false] {
            let _ = run_op_frame(
                &ctx,
                &mut project,
                &mut history,
                &mut op_tab,
                &mut pick_mode,
                &mut pick_target,
                &mut editing_avoid,
                &mut lock_chipload,
                &mut show_z_planes,
                &mut show_reach_heatmap,
                &mut auto_rot,
                &mut open_tl,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
    }
    click_op_label(
        "Shared Holding Tabs",
        &ctx,
        &mut project,
        &mut history,
        &mut op_tab,
        &mut pick_mode,
        &mut pick_target,
        &mut editing_avoid,
        &mut lock_chipload,
        &mut show_z_planes,
        &mut show_reach_heatmap,
        &mut auto_rot,
        &mut open_tl,
    );

    if let Some(StrategyParams::Contour2D(c)) = project.setups[0].operations[0].strategy.as_ref() {
        assert!(c.tabs.enabled);
        assert!(c.tabs.shared_tabs);
    } else {
        panic!("expected Contour2D strategy");
    }

    // 10-frame layout stability check on Contour2D Passes tab with Shared Holding Tabs open (Dark & Light)
    for theme in AppTheme::ALL {
        apply_theme(&ctx, theme);
        let mut baseline: Option<Vec<(String, egui::Rect)>> = None;
        for frame in 0..10 {
            let entries = run_op_frame(
                &ctx,
                &mut project,
                &mut history,
                &mut op_tab,
                &mut pick_mode,
                &mut pick_target,
                &mut editing_avoid,
                &mut lock_chipload,
                &mut show_z_planes,
                &mut show_reach_heatmap,
                &mut auto_rot,
                &mut open_tl,
                Vec::new(),
            );
            assert_no_banned_glyphs(&entries, &format!("Contour2D SharedTabs ({theme:?})"));
            if frame == 2 {
                baseline = Some(entries);
            } else if frame > 2
                && let Some(base) = &baseline
            {
                assert_eq!(base.len(), entries.len());
                for ((bt, br), (ct, cr)) in base.iter().zip(entries.iter()) {
                    assert_eq!(bt, ct);
                    let dx = (br.min.x - cr.min.x).abs();
                    let dy = (br.min.y - cr.min.y).abs();
                    let dw = (br.width() - cr.width()).abs();
                    let dh = (br.height() - cr.height()).abs();
                    assert!(
                        dx <= 1.0 && dy <= 1.0 && dw <= 1.0 && dh <= 1.0,
                        "Contour2D SharedTabs frame {frame} drifted ({theme:?}) on {bt:?}: dx={dx} dy={dy} dw={dw} dh={dh}"
                    );
                }
            }
        }
    }

    // Compute Contour2D toolpath and verify TabMarker3D.is_shared_bridge == true is populated
    let eval_ctx = EvalContext::new(DisplayUnit::Millimeter);
    let mut op_eval = project.setups[0].operations[0].clone();
    op_eval.reevaluate_all(&eval_ctx);
    let tp = generate_operation_toolpath(
        &composed_doc,
        &resolved,
        &op_eval,
        &flat_6mm,
        DisplayUnit::Millimeter,
        true,
        &AtomicBool::new(false),
    )
    .expect("generate Contour2D toolpath with shared holding tabs");
    let shared_count = tp
        .tab_markers_wcs
        .iter()
        .filter(|m| m.is_shared_bridge)
        .count();
    assert!(
        shared_count >= 1,
        "expected >= 1 shared holding-tab bridge marker, got {:?}",
        tp.tab_markers_wcs
    );

    // Verify 3D viewport gizmo builder styles shared bridge distinctly from standard tab in Dark & Light
    let std_marker = TabMarker3D {
        center_wcs: DVec3::new(20.0, 0.0, 0.0),
        tangent_xy: DVec2::X,
        width_mm: 6.0,
        height_mm: 1.6,
        is_triangular: false,
        contour_index: 0,
        s_norm: 0.25,
        is_shared_bridge: false,
    };
    let shared_marker = TabMarker3D {
        is_shared_bridge: true,
        ..std_marker
    };

    let cam = CadCamera::default();
    for theme in AppTheme::ALL {
        let mut tp_std = tp.clone();
        tp_std.tab_markers_wcs = vec![std_marker];
        let h_std = HighlightState {
            theme,
            show_toolpaths: true,
            toolpaths: vec![ToolpathRenderEntry {
                op_id: "op_cnt".to_string(),
                toolpath: Arc::new(tp_std),
                cache_key: [1; 32],
                is_focused: true,
            }],
            ..Default::default()
        };
        let mut tris_std = Vec::new();
        let edges_std = build_edge_and_scene_instances(None, &h_std, &cam, &mut tris_std);

        let mut tp_shared = tp.clone();
        tp_shared.tab_markers_wcs = vec![shared_marker];
        let h_shared = HighlightState {
            theme,
            show_toolpaths: true,
            toolpaths: vec![ToolpathRenderEntry {
                op_id: "op_cnt".to_string(),
                toolpath: Arc::new(tp_shared),
                cache_key: [2; 32],
                is_focused: true,
            }],
            ..Default::default()
        };
        let mut tris_shared = Vec::new();
        let edges_shared = build_edge_and_scene_instances(None, &h_shared, &cam, &mut tris_shared);

        assert!(
            edges_shared.len() > edges_std.len(),
            "shared bridge must emit extra dual-end bracket edges in {theme:?}"
        );
        let (_, expected_shared_wire) = theme.tab_marker_colors(true, false);
        let (_, expected_std_wire) = theme.tab_marker_colors(false, false);
        assert_ne!(expected_shared_wire, expected_std_wire);
        assert!(
            edges_shared.iter().any(|e| e.color == expected_shared_wire),
            "shared bridge edges must use distinct shared-bridge color in {theme:?}"
        );
    }
}

#[test]
fn per_tab_isolation_of_nesting_ui_state_and_reports() {
    let egui_ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&egui_ctx);
    let tab1_id = app.open_new_blank_tab("Sheet Job A");
    let tab2_id = app.open_new_blank_tab("Sheet Job B");

    assert!(app.switch_to_tab(tab1_id));
    let s1_id = app.project().setups[0].id.clone();
    {
        let form = app
            .tab_manager
            .active_tab_mut()
            .unwrap()
            .selection
            .nesting_ui
            .for_setup_mut(&s1_id);
        form.sheet_width_mm = 420.0;
        form.last_nest_report = Some(chip_cam::SheetNestReport {
            setup_id: s1_id.clone(),
            sheet_width_mm: 420.0,
            sheet_height_mm: 250.0,
            border_margin_mm: 5.0,
            effective_spacing_mm: 8.0,
            requested_count: 4,
            placed_count: 4,
            placed_instances: Vec::new(),
            unplaced_overflow: Vec::new(),
            utilization_pct: 64.5,
            used_bounds_xy_mm: None,
            stock_synced: false,
            shared_tab_pairs: Vec::new(),
        });
    }
    assert!(app.last_sheet_nest_report(0).is_some());
    assert!(
        app.last_sheet_nest_status_text(0)
            .unwrap()
            .contains("64.5%")
    );

    // Switch to Tab 2: must NOT see Tab 1's sheet dimensions or SheetNestReport!
    assert!(app.switch_to_tab(tab2_id));
    assert!(
        app.last_sheet_nest_report(0).is_none(),
        "Tab 2 must not inherit Tab 1's sheet nest report"
    );
    assert!(
        app.setup_nesting_ui_state(0).is_none(),
        "Tab 2 must not inherit Tab 1's draft nesting form state"
    );

    // Switch back to Tab 1: Tab 1's report and draft width remain intact!
    assert!(app.switch_to_tab(tab1_id));
    assert_eq!(app.setup_nesting_ui_state(0).unwrap().sheet_width_mm, 420.0);
    assert!(app.last_sheet_nest_report(0).is_some());
}
