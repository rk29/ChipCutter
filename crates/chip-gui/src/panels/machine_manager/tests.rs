#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_machines::{MachineDefinition, builtin_generic_machine, clone_machine_definition};

use super::{MachineManagerActions, MachineManagerModalState};

fn find_text_center(shape: &egui::Shape, needle: &str) -> Option<egui::Pos2> {
    match shape {
        egui::Shape::Text(t) if t.galley.text() == needle => Some(t.pos + t.galley.size() * 0.5),
        egui::Shape::Vec(v) => v.iter().find_map(|s| find_text_center(s, needle)),
        _ => None,
    }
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

fn type_replace_events(text: &str, commit_enter: bool) -> Vec<egui::Event> {
    let mut ev = vec![
        egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        },
        egui::Event::Text(text.to_string()),
    ];
    if commit_enter {
        ev.push(egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
    }
    ev
}

fn run_mm_frame(
    ctx: &egui::Context,
    state: &mut MachineManagerModalState,
    machines: &mut Vec<MachineDefinition>,
    logs: &mut Vec<String>,
    events: Vec<egui::Event>,
) -> (Vec<egui::epaint::ClippedShape>, MachineManagerActions) {
    let mut actions = MachineManagerActions::default();
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1100.0, 900.0),
            )),
            events,
            ..Default::default()
        },
        |ui| {
            actions = state.show(ui.ctx(), machines, "generic", "generic", logs);
        },
    );
    out.textures_delta.clear();
    (out.shapes, actions)
}

#[test]
fn m88_machine_manager_fields_readonly_builtin_and_custom_toml_roundtrip() {
    let tmp =
        std::env::temp_dir().join(format!("chipcutter_m88_machine_mgr_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    let builtin = builtin_generic_machine();
    let mut custom =
        clone_machine_definition(&builtin, "shop-bench-mill", "Shop Bench Mill").unwrap();
    custom.description = None;
    custom.spindle.power_watts = Some(1_500.0);
    custom.spindle.supported_shank_diameters_mm = vec![3.175, 6.0];
    custom.kinematics.junction_deviation_mm = 0.05;

    let mut machines = vec![builtin.clone(), custom];
    let mut logs = Vec::new();
    let ctx = egui::Context::default();
    let mut state = MachineManagerModalState::new();
    state.open = true;
    state.selected_idx = 0; // Built-in first
    state.custom_save_dir = Some(tmp.clone());

    let right_pane_pt = egui::pos2(720.0, 480.0);

    // 1. Built-in machine must remain strictly read-only when clicking "+ Add Shank" or presets
    let _ = run_mm_frame(&ctx, &mut state, &mut machines, &mut logs, Vec::new());
    let _ = run_mm_frame(
        &ctx,
        &mut state,
        &mut machines,
        &mut logs,
        scroll_at(right_pane_pt, -300.0),
    );
    let (s_bi, _) = run_mm_frame(&ctx, &mut state, &mut machines, &mut logs, Vec::new());
    let add_bi_pt = s_bi
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "+ Add Shank"))
        .expect("Built-in Specs tab must still render '+ Add Shank' (disabled)");
    state.new_shank_draft_mm = 9.5;
    let (_, bi_act) = run_mm_frame(
        &ctx,
        &mut state,
        &mut machines,
        &mut logs,
        click_at(add_bi_pt),
    );
    assert!(!bi_act.machines_modified);
    assert_eq!(machines[0], builtin);

    // 2. Switch to custom machine and edit Description, Spindle Power, Shanks, and Junction Deviation
    state.selected_idx = 1;
    state.new_shank_draft_mm = 5.0;
    let _ = run_mm_frame(
        &ctx,
        &mut state,
        &mut machines,
        &mut logs,
        scroll_at(right_pane_pt, 400.0),
    );
    let (s_c1, _) = run_mm_frame(&ctx, &mut state, &mut machines, &mut logs, Vec::new());

    // Edit Description
    let desc_pt = s_c1
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "Optional notes about this CNC machine"))
        .expect("Custom machine must show Description hint text");
    let _ = run_mm_frame(
        &ctx,
        &mut state,
        &mut machines,
        &mut logs,
        click_at(desc_pt),
    );
    let (_, act_desc) = run_mm_frame(
        &ctx,
        &mut state,
        &mut machines,
        &mut logs,
        type_replace_events("Rigid cast-iron benchtop mill", false),
    );
    assert!(act_desc.machines_modified);
    assert_eq!(
        machines[1].description.as_deref(),
        Some("Rigid cast-iron benchtop mill")
    );

    // Edit Spindle Power (W): 1500 W -> 2200 W
    let (s_c2, _) = run_mm_frame(&ctx, &mut state, &mut machines, &mut logs, Vec::new());
    let pwr_pt = s_c2
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "1500"))
        .expect("Spindle Power DragValue must show '1500'");
    let _ = run_mm_frame(&ctx, &mut state, &mut machines, &mut logs, click_at(pwr_pt));
    let _ = run_mm_frame(
        &ctx,
        &mut state,
        &mut machines,
        &mut logs,
        type_replace_events("2200", true),
    );
    let _ = run_mm_frame(&ctx, &mut state, &mut machines, &mut logs, Vec::new());
    assert_eq!(machines[1].spindle.power_watts, Some(2200.0));

    // Scroll down to Supported Shanks & Tool Change / Kinematics cards
    let _ = run_mm_frame(
        &ctx,
        &mut state,
        &mut machines,
        &mut logs,
        scroll_at(right_pane_pt, -320.0),
    );

    // Add custom shank 5.0 mm via "+ Add Shank"
    let (s_c3, _) = run_mm_frame(&ctx, &mut state, &mut machines, &mut logs, Vec::new());
    let add_pt = s_c3
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "+ Add Shank"))
        .expect("'+ Add Shank' button must be rendered");
    let _ = run_mm_frame(&ctx, &mut state, &mut machines, &mut logs, click_at(add_pt));
    assert_eq!(
        machines[1].spindle.supported_shank_diameters_mm,
        vec![3.175, 5.0, 6.0]
    );

    // Toggle quick preset "6.35 mm" ON
    let (s_c4, _) = run_mm_frame(&ctx, &mut state, &mut machines, &mut logs, Vec::new());
    let preset_pt = s_c4
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "6.35 mm"))
        .expect("Quick preset chip '6.35 mm' must be rendered");
    let _ = run_mm_frame(
        &ctx,
        &mut state,
        &mut machines,
        &mut logs,
        click_at(preset_pt),
    );
    assert_eq!(
        machines[1].spindle.supported_shank_diameters_mm,
        vec![3.175, 5.0, 6.0, 6.35]
    );

    // Remove chip "6 mm [x]"
    let (s_c5, _) = run_mm_frame(&ctx, &mut state, &mut machines, &mut logs, Vec::new());
    let rem_pt = s_c5
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "6 mm [x]"))
        .expect("Supported shank chip '6 mm [x]' must be rendered");
    let _ = run_mm_frame(&ctx, &mut state, &mut machines, &mut logs, click_at(rem_pt));
    assert_eq!(
        machines[1].spindle.supported_shank_diameters_mm,
        vec![3.175, 5.0, 6.35]
    );

    // Edit Junction Deviation: 0.050 mm -> 0.025 mm
    let (s_c6, _) = run_mm_frame(&ctx, &mut state, &mut machines, &mut logs, Vec::new());
    let jd_pt = s_c6
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "0.050"))
        .expect("Junction Deviation DragValue must display '0.050'");
    let _ = run_mm_frame(&ctx, &mut state, &mut machines, &mut logs, click_at(jd_pt));
    let _ = run_mm_frame(
        &ctx,
        &mut state,
        &mut machines,
        &mut logs,
        type_replace_events("0.025", true),
    );
    let _ = run_mm_frame(&ctx, &mut state, &mut machines, &mut logs, Vec::new());
    assert!(
        (machines[1].kinematics.junction_deviation_mm - 0.025).abs() < 1e-6,
        "junction_deviation_mm must update to 0.025; got {}",
        machines[1].kinematics.junction_deviation_mm
    );

    // 3. Verify .machine.toml disk roundtrip preserves every edited field!
    let saved_path = tmp.join("shop-bench-mill.machine.toml");
    assert!(
        saved_path.is_file(),
        "Custom machine TOML must be saved on edit"
    );
    let reloaded = MachineDefinition::load_from_path(&saved_path).unwrap();
    assert_eq!(
        reloaded.description.as_deref(),
        Some("Rigid cast-iron benchtop mill")
    );
    assert_eq!(reloaded.spindle.power_watts, Some(2200.0));
    assert_eq!(
        reloaded.spindle.supported_shank_diameters_mm,
        vec![3.175, 5.0, 6.35]
    );
    assert!((reloaded.kinematics.junction_deviation_mm - 0.025).abs() < 1e-9);

    let _ = std::fs::remove_dir_all(&tmp);
}

fn find_list_row_center(shape: &egui::Shape, machine_name: &str) -> Option<egui::Pos2> {
    let prefix = format!("{machine_name}\n");
    match shape {
        egui::Shape::Text(t) if t.galley.text().starts_with(&prefix) => {
            Some(t.pos + t.galley.size() * 0.5)
        }
        egui::Shape::Vec(v) => v.iter().find_map(|s| find_list_row_center(s, machine_name)),
        _ => None,
    }
}

#[test]
fn m115_machine_manager_search_filters_and_selects_original_index() {
    let builtin = builtin_generic_machine();
    let mut custom_a =
        clone_machine_definition(&builtin, "haas-mini-mill", "Alpha Mini Mill").unwrap();
    custom_a.manufacturer = Some("Haas Automation".to_string());
    custom_a.description = Some("Compact VMC for aluminum".to_string());

    let mut custom_b =
        clone_machine_definition(&builtin, "datron-neo-id", "Neo High-Speed Router").unwrap();
    custom_b.manufacturer = Some("Datron Dynamics".to_string());
    custom_b.description = Some("High RPM micro-machining gantry".to_string());

    let mut machines = vec![builtin, custom_a, custom_b];
    let mut logs = Vec::new();
    let ctx = egui::Context::default();
    let mut state = MachineManagerModalState::new();
    state.open = true;
    state.selected_idx = 0;

    // 1. Empty query shows all machines.
    let _ = run_mm_frame(&ctx, &mut state, &mut machines, &mut logs, Vec::new());
    let (shapes_all, _) = run_mm_frame(&ctx, &mut state, &mut machines, &mut logs, Vec::new());
    assert!(
        shapes_all
            .iter()
            .any(|cs| find_list_row_center(&cs.shape, "Alpha Mini Mill").is_some())
    );
    assert!(
        shapes_all
            .iter()
            .any(|cs| find_list_row_center(&cs.shape, "Neo High-Speed Router").is_some())
    );

    // 2. Filtering by manufacturer hides non-matching machines and clicking selects original idx 2.
    state.search_query = "DATRON".to_string();
    let (shapes_filtered, _) = run_mm_frame(&ctx, &mut state, &mut machines, &mut logs, Vec::new());
    assert!(
        !shapes_filtered
            .iter()
            .any(|cs| find_list_row_center(&cs.shape, "Alpha Mini Mill").is_some()),
        "non-matching machine must be hidden from master list"
    );
    let neo_pt = shapes_filtered
        .iter()
        .find_map(|cs| find_list_row_center(&cs.shape, "Neo High-Speed Router"))
        .expect("matching machine must be visible in master list");
    let _ = run_mm_frame(&ctx, &mut state, &mut machines, &mut logs, click_at(neo_pt));
    assert_eq!(state.selected_idx, 2);

    // Also verify filtering by description and id works without losing selection.
    state.search_query = "micro-machining".to_string();
    let (shapes_desc, _) = run_mm_frame(&ctx, &mut state, &mut machines, &mut logs, Vec::new());
    assert!(
        shapes_desc
            .iter()
            .any(|cs| find_list_row_center(&cs.shape, "Neo High-Speed Router").is_some())
    );
    assert!(
        !shapes_desc
            .iter()
            .any(|cs| find_list_row_center(&cs.shape, "Alpha Mini Mill").is_some())
    );

    state.search_query = "haas-mini-mill".to_string();
    let (shapes_id, _) = run_mm_frame(&ctx, &mut state, &mut machines, &mut logs, Vec::new());
    assert!(
        shapes_id
            .iter()
            .any(|cs| find_list_row_center(&cs.shape, "Alpha Mini Mill").is_some())
    );
    assert!(
        !shapes_id
            .iter()
            .any(|cs| find_list_row_center(&cs.shape, "Neo High-Speed Router").is_some())
    );

    // 3. Unmatched query renders empty-filter notice cleanly without panicking or losing selection.
    state.search_query = "nonexistent-machine-xyz".to_string();
    let (shapes_empty, _) = run_mm_frame(&ctx, &mut state, &mut machines, &mut logs, Vec::new());
    assert!(
        shapes_empty
            .iter()
            .any(|cs| find_text_center(&cs.shape, "No matching machines.").is_some()),
        "empty-filter notice must render for unmatched query"
    );
    assert!(
        !shapes_empty
            .iter()
            .any(|cs| find_list_row_center(&cs.shape, "Alpha Mini Mill").is_some())
    );
    assert_eq!(state.selected_idx, 2);

    // 4. Clearing the query restores all machines.
    state.search_query.clear();
    let (shapes_restored, _) = run_mm_frame(&ctx, &mut state, &mut machines, &mut logs, Vec::new());
    assert!(
        shapes_restored
            .iter()
            .any(|cs| find_list_row_center(&cs.shape, "Alpha Mini Mill").is_some())
    );
    assert!(
        shapes_restored
            .iter()
            .any(|cs| find_list_row_center(&cs.shape, "Neo High-Speed Router").is_some())
    );
    assert_eq!(state.selected_idx, 2);
}

fn collect_text_shapes(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, egui::Rect)> {
    fn walk(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(ts) => {
                out.push((ts.galley.text().to_string(), ts.visual_bounding_rect()));
            }
            egui::Shape::Vec(v) => {
                for s in v {
                    walk(s, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in shapes {
        walk(&cs.shape, &mut out);
    }
    out
}

#[test]
fn machine_manager_modal_opening_stability_12_frames_all_tabs_and_themes() {
    use super::{MACHINE_MANAGER_WINDOW_ID, MachineEditorTab};
    use crate::theme::{AppTheme, apply_theme};

    let win_id = egui::Id::unique(MACHINE_MANAGER_WINDOW_ID);
    let tabs = [
        MachineEditorTab::SpecsKinematics,
        MachineEditorTab::Rotary,
        MachineEditorTab::Tools,
    ];

    for theme in AppTheme::ALL {
        for tab in tabs {
            let ctx = egui::Context::default();
            apply_theme(&ctx, theme);
            let mut machines = chip_machines::builtin_machine_definitions();
            let mut logs = Vec::new();
            let mut state = MachineManagerModalState::new();
            state.open = true;
            state.tab = tab;

            let mut rects = Vec::new();
            for frame in 0..12 {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1400.0, 1000.0),
                        )),
                        time: Some(frame as f64 * 0.016),
                        ..Default::default()
                    },
                    |ui| {
                        let _ =
                            state.show(ui.ctx(), &mut machines, "generic", "generic", &mut logs);
                    },
                );
                out.textures_delta.clear();
                let rect = ctx
                    .memory(|m| m.area_rect(win_id))
                    .expect("Machine Manager window rect must exist on every frame");
                rects.push(rect);
            }

            let base = rects[1];
            assert!(
                base.width() >= 900.0,
                "theme={theme:?} tab={tab:?}: modal should open at full width, got {:.1}",
                base.width()
            );
            assert!(
                base.height() < 760.0,
                "theme={theme:?} tab={tab:?}: modal must stay near default height (~700 px) and not expand toward viewport height, got {:.1}",
                base.height()
            );
            for (idx, r) in rects.iter().enumerate().skip(2) {
                assert!(
                    (r.width() - base.width()).abs() <= 1.0
                        && (r.height() - base.height()).abs() <= 1.0,
                    "theme={theme:?} tab={tab:?}: Machine Manager modal crept on frame {}: ({:.2}, {:.2}) vs frame 2 ({:.2}, {:.2})",
                    idx + 1,
                    r.width(),
                    r.height(),
                    base.width(),
                    base.height()
                );
            }
        }
    }
}

#[test]
fn machine_manager_supported_shanks_never_overlap_tool_change_or_toolsetter() {
    use crate::theme::{AppTheme, apply_theme};

    let builtin = builtin_generic_machine();
    let mut custom =
        clone_machine_definition(&builtin, "wide-shank-mill", "Wide Shank Mill").unwrap();
    custom.spindle.supported_shank_diameters_mm =
        vec![1.5, 2.0, 3.0, 3.175, 4.0, 5.0, 6.0, 6.35, 8.0, 10.0, 12.0];

    for theme in AppTheme::ALL {
        for selected_idx in [0usize, 1usize] {
            let ctx = egui::Context::default();
            apply_theme(&ctx, theme);
            let mut machines = vec![builtin.clone(), custom.clone()];
            let mut logs = Vec::new();
            let mut state = MachineManagerModalState::new();
            state.open = true;
            state.selected_idx = selected_idx;

            // Render on a tall viewport and scroll the right detail pane so BOTH the
            // Supported Shanks card and the Tool Change, Kinematics & Post card are fully
            // visible inside the ScrollArea clip rect.
            let mut last_shapes = Vec::new();
            let mut win_rect = egui::Rect::NOTHING;
            for frame in 0..6 {
                let events = if frame == 2 || frame == 3 {
                    let right_pt = egui::pos2(
                        win_rect.left() + win_rect.width() * 0.65,
                        win_rect.center().y,
                    );
                    scroll_at(right_pt, -320.0)
                } else {
                    Vec::new()
                };
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1400.0, 1100.0),
                        )),
                        time: Some(frame as f64 * 0.016),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let _ =
                            state.show(ui.ctx(), &mut machines, "generic", "generic", &mut logs);
                    },
                );
                out.textures_delta.clear();
                win_rect = ctx
                    .memory(|m| m.area_rect(egui::Id::unique(super::MACHINE_MANAGER_WINDOW_ID)))
                    .expect("Machine Manager window rect must exist");
                last_shapes = out.shapes;
            }

            let texts = collect_text_shapes(&last_shapes);
            let find_rect = |needle: &str| -> egui::Rect {
                texts
                        .iter()
                        .find(|(t, _)| t == needle)
                        .unwrap_or_else(|| {
                            let sample: Vec<&str> = texts.iter().map(|(t, _)| t.as_str()).collect();
                            panic!(
                                "theme={theme:?} selected_idx={selected_idx} win_rect={win_rect:?}: missing text '{needle}'; rendered={sample:?}"
                            )
                        })
                        .1
            };

            let shanks_controls = [
                find_rect("Supported Shanks"),
                find_rect("3 mm [x]"),
                find_rect("12 mm [x]"),
                find_rect("+ Add Shank"),
                find_rect("Presets:"),
                find_rect("3.175 mm"),
                find_rect("12 mm"),
            ];
            let shanks_max_bottom = shanks_controls
                .iter()
                .map(|r| r.bottom())
                .fold(f32::NEG_INFINITY, f32::max);

            let following_controls = [
                find_rect("Tool Change, Kinematics & Post"),
                find_rect("Tool Change"),
                find_rect("Toolsetter / Probe"),
                find_rect("Machine has fixed toolsetter"),
            ];
            let following_min_top = following_controls
                .iter()
                .map(|r| r.top())
                .fold(f32::INFINITY, f32::min);

            assert!(
                shanks_max_bottom < following_min_top,
                "theme={theme:?} selected_idx={selected_idx}: Supported Shanks bottom ({shanks_max_bottom:.1}) must sit strictly above Tool Change / Toolsetter top ({following_min_top:.1})"
            );
        }
    }
}

#[test]
fn machine_manager_contains_no_banned_exotic_unicode_glyphs() {
    use super::MachineEditorTab;
    use crate::theme::{AppTheme, apply_theme};

    const BANNED: [char; 6] = ['✓', '☑', '☐', '▾', '▸', '↳'];
    let ctx = egui::Context::default();
    apply_theme(&ctx, AppTheme::Dark);
    let mut machines = chip_machines::builtin_machine_definitions();
    let mut logs = Vec::new();
    let mut state = MachineManagerModalState::new();
    state.open = true;

    for tab in [
        MachineEditorTab::SpecsKinematics,
        MachineEditorTab::Rotary,
        MachineEditorTab::Tools,
    ] {
        state.tab = tab;
        let (shapes, _) = run_mm_frame(&ctx, &mut state, &mut machines, &mut logs, Vec::new());
        for (text, _) in collect_text_shapes(&shapes) {
            for ch in BANNED {
                assert!(
                    !text.contains(ch),
                    "tab={tab:?}: rendered text {text:?} contains banned exotic glyph '{ch}'"
                );
            }
        }
    }
}
