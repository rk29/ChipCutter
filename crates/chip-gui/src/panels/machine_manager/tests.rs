#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_machines::{
    MachineDefinition, PostSwitchGCodeDivergence, builtin_generic_machine,
    builtin_machine_definitions, clone_machine_definition,
};
use chip_post::builtin_post_profiles;
use chip_tools::PostProfileRef;

use super::{
    BUILTIN_AUTO_FORK_BANNER, MachineEditorPanelActions, MachineEditorPanelCtx, MachineEditorTab,
    apply_to_setups_modal::{
        AffectedProjectSetups, FORKED_MACHINE_APPLY_WINDOW_ID, ForkedMachineApplyResolution,
        PendingForkedMachineApply, show_forked_machine_apply_modal_ui,
    },
    preamble_and_post::{
        POST_SWITCH_DIVERGENCE_WINDOW_ID, PostSwitchDivergenceResolution,
        show_post_switch_divergence_modal_ui,
    },
    show_machine_editor_tab_ui,
};
use crate::{
    app::{
        machine_post_tabs::{MachineEditorTab as MachineEditorDocTab, PendingPostSwitchDivergence},
        tabs::TabId,
    },
    theme::{AppTheme, apply_theme},
};

fn collect_text_shapes(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, egui::Rect)> {
    fn visit(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(t) => {
                out.push((t.galley.text().to_string(), t.visual_bounding_rect()))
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

fn find_text_center(shapes: &[egui::epaint::ClippedShape], needle: &str) -> Option<egui::Pos2> {
    collect_text_shapes(shapes)
        .into_iter()
        .find(|(t, _)| t == needle)
        .map(|(_, r)| r.center())
}

fn click_at(pt: egui::Pos2) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pt),
        egui::Event::PointerButton {
            pos: pt,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
        egui::Event::PointerButton {
            pos: pt,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

fn scroll_at(pt: egui::Pos2, delta_y: f32) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pt),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, delta_y),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

fn run_tab_frame(
    ctx: &egui::Context,
    tab: &mut MachineEditorDocTab,
    library: &[MachineDefinition],
    events: Vec<egui::Event>,
    screen: egui::Vec2,
) -> (Vec<egui::epaint::ClippedShape>, MachineEditorPanelActions) {
    let posts = builtin_post_profiles();
    let grbl = posts.iter().find(|p| p.id == "grbl").unwrap().clone();
    tab.sync_gcode_drafts_if_needed(&grbl.program_header, &grbl.program_footer);
    let mut actions = MachineEditorPanelActions::default();
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, screen)),
            events,
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                actions = show_machine_editor_tab_ui(
                    ui,
                    tab,
                    MachineEditorPanelCtx {
                        library_machines: library,
                        available_posts: &posts,
                        active_project_machine_id: "generic",
                        default_pref_machine_id: "generic",
                        base_post_id: "grbl",
                        base_post_header: &grbl.program_header,
                        base_post_footer: &grbl.program_footer,
                    },
                );
            });
        },
    );
    out.textures_delta.clear();
    (out.shapes, actions)
}

#[test]
fn machine_editor_tab_builtin_banner_cow_autofork_and_no_sidebar() {
    let library = builtin_machine_definitions();
    let builtin = builtin_generic_machine();
    let existing_ids: Vec<String> = library.iter().map(|m| m.id.clone()).collect();

    let ctx = egui::Context::default();
    let mut tab = MachineEditorDocTab::from_machine(builtin.clone(), None, None);
    assert!(tab.is_builtin_readonly_view);
    assert!(!tab.is_dirty());

    let screen = egui::vec2(1280.0, 960.0);
    let _ = run_tab_frame(&ctx, &mut tab, &library, Vec::new(), screen);
    let (shapes, _) = run_tab_frame(&ctx, &mut tab, &library, Vec::new(), screen);
    assert!(
        find_text_center(&shapes, BUILTIN_AUTO_FORK_BANNER).is_some(),
        "built-in tab must display the copy-on-write auto-fork banner"
    );
    assert!(
        find_text_center(&shapes, "Hide Library").is_none()
            && find_text_center(&shapes, "Show Library").is_none(),
        "single-document machine tab must omit the left preset library sidebar"
    );

    // First edit on built-in tab (clicking a shank preset) edits draft and commit_edit auto-forks
    let before = tab.machine.clone();
    let (shapes2, _) = run_tab_frame(&ctx, &mut tab, &library, Vec::new(), screen);
    let preset_pt = find_text_center(&shapes2, "12 mm").expect("12 mm shank preset must render");
    let (_, act) = run_tab_frame(&ctx, &mut tab, &library, click_at(preset_pt), screen);
    assert!(
        act.edited,
        "clicking shank preset on built-in tab must emit edited=true"
    );
    tab.commit_edit("Edit Shanks", before, &existing_ids);

    assert!(!tab.is_builtin_readonly_view);
    assert!(!tab.machine.is_builtin);
    assert_ne!(tab.machine.id, builtin.id);
    assert!(tab.is_dirty());
    assert!(builtin.is_builtin);
    let (shapes3, _) = run_tab_frame(&ctx, &mut tab, &library, Vec::new(), screen);
    assert!(
        find_text_center(&shapes3, "Path: Unsaved").is_some(),
        "unsaved forked machine tab must display Path: Unsaved indicator"
    );
}

#[test]
fn forked_machine_apply_modal_lists_setups_within_1px_drift_and_resolves() {
    let mut custom = builtin_generic_machine();
    custom.id = "generic_custom".to_string();
    custom.name = "Generic (Custom)".to_string();
    custom.is_builtin = false;
    let pending = PendingForkedMachineApply {
        original_builtin_id: "generic".to_string(),
        original_builtin_name: "Generic 3-Axis Mill".to_string(),
        saved_machine: custom,
        saved_path: std::path::PathBuf::from("/tmp/generic_custom.machine.toml"),
        affected_projects: vec![AffectedProjectSetups {
            tab_id: TabId(1),
            project_name: "Fixture Job".to_string(),
            setup_names: vec!["Setup 1 - Top".to_string(), "Setup 2 - Flip".to_string()],
        }],
    };

    let ctx = egui::Context::default();
    apply_theme(&ctx, AppTheme::Dark);
    let win_id = egui::Id::unique(FORKED_MACHINE_APPLY_WINDOW_ID);
    let mut rects = Vec::new();
    let mut last_shapes = Vec::new();
    for frame in 0..10 {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 900.0),
                )),
                time: Some(frame as f64 * 0.016),
                ..Default::default()
            },
            |ui| {
                let _ = show_forked_machine_apply_modal_ui(ui.ctx(), &pending);
            },
        );
        out.textures_delta.clear();
        rects.push(ctx.memory(|m| m.area_rect(win_id)).expect("modal rect"));
        last_shapes = out.shapes;
    }

    let base = rects[1];
    for r in rects.iter().skip(2) {
        assert!((r.width() - base.width()).abs() <= 1.0);
        assert!((r.height() - base.height()).abs() <= 1.0);
    }
    let texts = collect_text_shapes(&last_shapes);
    assert!(texts.iter().any(|(t, _)| t.contains("Setup 1 - Top")));
    assert!(texts.iter().any(|(t, _)| t.contains("Setup 2 - Flip")));

    let apply_pt = find_text_center(&last_shapes, "Apply to Listed Setups")
        .expect("Apply to Listed Setups button must render");
    let mut resolved = None;
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 900.0),
            )),
            time: Some(0.25),
            events: click_at(apply_pt),
            ..Default::default()
        },
        |ui| {
            resolved = show_forked_machine_apply_modal_ui(ui.ctx(), &pending);
        },
    );
    out.textures_delta.clear();
    assert_eq!(
        resolved,
        Some(ForkedMachineApplyResolution::ApplyToListedSetups)
    );
}

#[test]
fn machine_editor_tab_supported_shanks_never_overlap_tool_change_or_toolsetter() {
    let builtin = builtin_generic_machine();
    let mut custom =
        clone_machine_definition(&builtin, "wide-shank-mill", "Wide Shank Mill").unwrap();
    custom.spindle.supported_shank_diameters_mm =
        vec![1.5, 2.0, 3.0, 3.175, 4.0, 5.0, 6.0, 6.35, 8.0, 10.0, 12.0];
    let library = vec![builtin.clone(), custom.clone()];

    for theme in AppTheme::ALL {
        for machine in [&builtin, &custom] {
            let ctx = egui::Context::default();
            apply_theme(&ctx, theme);
            let mut tab = MachineEditorDocTab::from_machine(machine.clone(), None, None);

            let mut last_shapes = Vec::new();
            for frame in 0..6 {
                let events = if frame == 2 || frame == 3 {
                    scroll_at(egui::pos2(860.0, 540.0), -260.0)
                } else {
                    Vec::new()
                };
                let (shapes, _) =
                    run_tab_frame(&ctx, &mut tab, &library, events, egui::vec2(1400.0, 1100.0));
                last_shapes = shapes;
            }

            let texts = collect_text_shapes(&last_shapes);
            let find_rect = |needle: &str| -> egui::Rect {
                texts
                    .iter()
                    .find(|(t, _)| t == needle)
                    .unwrap_or_else(|| panic!("theme={theme:?}: missing '{needle}'"))
                    .1
            };

            let shanks_max_bottom = [
                find_rect("Supported Shanks"),
                find_rect("+ Add Shank"),
                find_rect("Presets:"),
            ]
            .iter()
            .map(|r| r.bottom())
            .fold(f32::NEG_INFINITY, f32::max);

            let following_min_top = [
                find_rect("Tool Change, Kinematics & Post"),
                find_rect("Tool Change"),
                find_rect("Toolsetter / Probe"),
            ]
            .iter()
            .map(|r| r.top())
            .fold(f32::INFINITY, f32::min);

            assert!(
                shanks_max_bottom < following_min_top,
                "theme={theme:?}: Supported Shanks bottom ({shanks_max_bottom:.1}) must sit strictly above Tool Change top ({following_min_top:.1})"
            );
        }
    }
}

#[test]
fn post_switch_divergence_modal_stays_within_1px_drift_and_dispatches_actions() {
    let pending = PendingPostSwitchDivergence {
        tab_id: TabId(1),
        is_4axis: false,
        new_post_ref: PostProfileRef::preset_id("linuxcnc").unwrap(),
        current_post_id: "grbl".to_string(),
        new_post_id: "linuxcnc".to_string(),
        divergence: PostSwitchGCodeDivergence {
            header_diverges: true,
            footer_diverges: true,
            current_header: vec!["G21".to_string(), "M7".to_string()],
            current_footer: vec!["M9".to_string(), "M30".to_string()],
            current_post_header: vec!["G21".to_string()],
            current_post_footer: vec!["M30".to_string()],
            new_post_header: vec!["G21 G17 G90".to_string()],
            new_post_footer: vec!["M2".to_string()],
        },
    };

    let ctx = egui::Context::default();
    apply_theme(&ctx, AppTheme::Dark);
    let win_id = egui::Id::unique(POST_SWITCH_DIVERGENCE_WINDOW_ID);
    let mut rects = Vec::new();
    let mut last_shapes = Vec::new();
    for frame in 0..10 {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 900.0),
                )),
                time: Some(frame as f64 * 0.016),
                ..Default::default()
            },
            |ui| {
                let _ = show_post_switch_divergence_modal_ui(ui.ctx(), &pending);
            },
        );
        out.textures_delta.clear();
        rects.push(ctx.memory(|m| m.area_rect(win_id)).expect("modal rect"));
        last_shapes = out.shapes;
    }

    let base = rects[1];
    for r in rects.iter().skip(2) {
        assert!((r.width() - base.width()).abs() <= 1.0);
        assert!((r.height() - base.height()).abs() <= 1.0);
    }

    let keep_pt = find_text_center(&last_shapes, "Keep Custom G-Code")
        .expect("Keep Custom G-Code button must render");
    let mut resolved = None;
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 900.0),
            )),
            time: Some(0.25),
            events: click_at(keep_pt),
            ..Default::default()
        },
        |ui| {
            resolved = show_post_switch_divergence_modal_ui(ui.ctx(), &pending);
        },
    );
    out.textures_delta.clear();
    assert_eq!(
        resolved,
        Some(PostSwitchDivergenceResolution::KeepCustomGCode)
    );
}

#[test]
fn machine_editor_tab_contains_no_banned_exotic_unicode_glyphs() {
    const BANNED: [char; 6] = ['✓', '☑', '☐', '▾', '▸', '↳'];
    let ctx = egui::Context::default();
    apply_theme(&ctx, AppTheme::Dark);
    let library = builtin_machine_definitions();
    let mut tab = MachineEditorDocTab::from_machine(builtin_generic_machine(), None, None);

    for sub_tab in [
        MachineEditorTab::SpecsKinematics,
        MachineEditorTab::Rotary,
        MachineEditorTab::Tools,
    ] {
        tab.active_sub_tab = sub_tab;
        let (shapes, _) = run_tab_frame(
            &ctx,
            &mut tab,
            &library,
            Vec::new(),
            egui::vec2(1280.0, 960.0),
        );
        for (text, _) in collect_text_shapes(&shapes) {
            for ch in BANNED {
                assert!(
                    !text.contains(ch),
                    "tab={sub_tab:?}: rendered text {text:?} contains banned exotic glyph '{ch}'"
                );
            }
        }
    }
}
