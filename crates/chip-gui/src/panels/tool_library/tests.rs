use super::*;
use chip_project::{ProjectDocument, UndoHistory};
use chip_tools::default_starter_tool_library;

fn collect_text_shapes(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, egui::Rect)> {
    fn visit(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(text_shape) => {
                let rect = text_shape.visual_bounding_rect();
                out.push((text_shape.galley.text().to_owned(), rect));
            }
            egui::Shape::Vec(children) => {
                for child in children {
                    visit(child, out);
                }
            }
            _ => {}
        }
    }

    let mut out = Vec::new();
    for clipped in shapes {
        visit(&clipped.shape, &mut out);
    }
    out
}

fn run_modal_frame(
    ctx: &egui::Context,
    input: egui::RawInput,
    modal: &mut ToolLibraryEditorState,
    global_lib: &mut ToolLibrary,
    project: &mut ProjectDocument,
    _history: &mut UndoHistory,
    logs: &mut Vec<String>,
) -> egui::FullOutput {
    let mut session = ProjectSession::new(project.clone());
    let mut out = ctx.run_ui(input, |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            let _ = modal.show_tab_ui(
                ui,
                global_lib,
                &mut session,
                logs,
                None,
                ToolLibraryTabHeaderCtx::default(),
            );
        });
    });
    *project = session.doc().clone();
    out.textures_delta.clear();
    out
}

#[test]
fn offset_fields_show_descriptive_labels_and_hover_tooltips() {
    let ctx = egui::Context::default();
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        ctx.style_mut_of(theme, |s| s.interaction.tooltip_delay = 0.0);
    }

    let mut modal = ToolLibraryEditorState::new();
    let mut global_lib = default_starter_tool_library();
    if let Some(first_tool) = global_lib.tools.first_mut() {
        first_tool.tool_number = 11;
        first_tool.length_offset_number = 22;
        first_tool.diameter_offset_number = 33;
    }
    let mut project = ProjectDocument::new("test");
    let mut history = UndoHistory::new(8);
    let mut logs = Vec::new();

    let base_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 900.0),
        )),
        ..Default::default()
    };

    // Run two layout frames so window & grid geometry settles.
    let _ = run_modal_frame(
        &ctx,
        base_input.clone(),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    let settled = run_modal_frame(
        &ctx,
        base_input.clone(),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );

    let initial_texts = collect_text_shapes(&settled.shapes);
    assert!(
        initial_texts.iter().any(|(t, _)| t == TOOL_NUMBER_LABEL),
        "Tool Number (T) must be visible by default in Tool Identity card"
    );
    assert!(
        !initial_texts.iter().any(|(t, _)| t == LENGTH_OFFSET_LABEL),
        "Length Offset (H) must be hidden by default while Controller Offsets (H / D) card is collapsed"
    );
    assert!(
        !initial_texts
            .iter()
            .any(|(t, _)| t == DIAMETER_OFFSET_LABEL),
        "Diameter Offset (D) must be hidden by default while Controller Offsets (H / D) card is collapsed"
    );

    // Collapse Physical Geometry & Material Cutting Presets so Controller Offsets (H / D)
    // is visible without scrolling, then expand Controller Offsets (H / D).
    let mut t = 1.0;
    for header_title in [
        "Physical Geometry",
        "Material Cutting Presets",
        "Controller Offsets (H / D)",
    ] {
        let cur_out = run_modal_frame(
            &ctx,
            egui::RawInput {
                time: Some(t),
                ..base_input.clone()
            },
            &mut modal,
            &mut global_lib,
            &mut project,
            &mut history,
            &mut logs,
        );
        t += 0.5;
        let cur_texts = collect_text_shapes(&cur_out.shapes);
        let hdr_pos = cur_texts
            .iter()
            .find(|(txt, _)| txt == header_title)
            .unwrap_or_else(|| panic!("expected section card header '{header_title}' to render"))
            .1
            .center();
        let _ = run_modal_frame(
            &ctx,
            egui::RawInput {
                time: Some(t),
                events: click_at(hdr_pos),
                ..base_input.clone()
            },
            &mut modal,
            &mut global_lib,
            &mut project,
            &mut history,
            &mut logs,
        );
        t += 0.5;
    }

    let expanded = run_modal_frame(
        &ctx,
        egui::RawInput {
            time: Some(t),
            ..base_input.clone()
        },
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    t += 0.5;

    let texts = collect_text_shapes(&expanded.shapes);
    for &(expected_label, value_text, expected_tooltip) in &[
        (TOOL_NUMBER_LABEL, "11", TOOL_NUMBER_TOOLTIP),
        (LENGTH_OFFSET_LABEL, "22", LENGTH_OFFSET_TOOLTIP),
        (DIAMETER_OFFSET_LABEL, "33", DIAMETER_OFFSET_TOOLTIP),
    ] {
        let label_rect = texts
            .iter()
            .find(|(text, _)| text == expected_label)
            .map(|(_, rect)| *rect);
        assert!(
            label_rect.is_some(),
            "expected descriptive label '{expected_label}' to be rendered in Tool Library Manager"
        );
        let value_rect = texts
            .iter()
            .find(|(text, _)| text == value_text)
            .map(|(_, rect)| *rect);
        assert!(
            value_rect.is_some(),
            "expected DragValue '{value_text}' for '{expected_label}' to be rendered"
        );

        for (target_kind, rect_opt) in [("label", label_rect), ("input", value_rect)] {
            let Some(rect) = rect_opt else {
                return;
            };

            // Clear prior hover state by moving pointer off the window before hovering target.
            let mut clear_input = base_input.clone();
            clear_input.time = Some(t);
            clear_input
                .events
                .push(egui::Event::PointerMoved(egui::pos2(1270.0, 790.0)));
            t += 1.0;
            let _ = run_modal_frame(
                &ctx,
                clear_input,
                &mut modal,
                &mut global_lib,
                &mut project,
                &mut history,
                &mut logs,
            );

            let mut hover_input = base_input.clone();
            hover_input.time = Some(t);
            hover_input
                .events
                .push(egui::Event::PointerMoved(rect.center()));
            t += 1.0;

            let _ = run_modal_frame(
                &ctx,
                hover_input,
                &mut modal,
                &mut global_lib,
                &mut project,
                &mut history,
                &mut logs,
            );
            let mut still_input = base_input.clone();
            still_input.time = Some(t);
            t += 1.0;
            let hovered_out = run_modal_frame(
                &ctx,
                still_input,
                &mut modal,
                &mut global_lib,
                &mut project,
                &mut history,
                &mut logs,
            );
            let hovered_texts = collect_text_shapes(&hovered_out.shapes);
            assert!(
                hovered_texts
                    .iter()
                    .any(|(txt, _)| txt.contains(expected_tooltip)),
                "hovering {target_kind} at {:?} for '{expected_label}' should render tooltip containing '{expected_tooltip}'",
                rect.center(),
            );
        }
    }
}

#[test]
fn thread_mill_editor_and_schematic_render_single_point_and_multi_form() {
    let ctx = egui::Context::default();
    let mut global_lib = default_starter_tool_library();
    let single_idx = global_lib.tools.len();
    global_lib.tools.push(Tool {
        id: ToolId("test_tm_single".to_string()),
        tool_number: 20,
        length_offset_number: 20,
        diameter_offset_number: 20,
        name: "T20 4.75mm Single-Point Thread Mill".to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: 24.0,
        geometry: CutterGeometry::ThreadMill {
            diameter_mm: 4.75,
            neck_diameter_mm: 2.85,
            neck_length_mm: 16.0,
            pitch_mm: 1.0,
            teeth_count: 1,
            thread_angle_deg: 60.0,
            flute_length_mm: 1.2,
            overall_length_mm: 50.0,
            shank_diameter_mm: 6.0,
            flutes: 3,
        },
        presets: Vec::new(),
    });
    let multi_idx = global_lib.tools.len();
    global_lib.tools.push(Tool {
        id: ToolId("test_tm_multi".to_string()),
        tool_number: 21,
        length_offset_number: 21,
        diameter_offset_number: 21,
        name: "T21 M8x1.25 Multi-Form Thread Mill".to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm: 26.0,
        geometry: CutterGeometry::ThreadMill {
            diameter_mm: 5.8,
            neck_diameter_mm: 3.6,
            neck_length_mm: 20.0,
            pitch_mm: 1.25,
            teeth_count: 6,
            thread_angle_deg: 60.0,
            flute_length_mm: 7.5,
            overall_length_mm: 55.0,
            shank_diameter_mm: 6.0,
            flutes: 3,
        },
        presets: Vec::new(),
    });

    let mut modal = ToolLibraryEditorState::new();
    let mut project = ProjectDocument::new("test_tm");
    let mut history = UndoHistory::new(8);
    let mut logs = Vec::new();
    let base_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 900.0),
        )),
        ..Default::default()
    };

    for (idx, expected_mode) in [(single_idx, "(Single-Point)"), (multi_idx, "(Multi-Form)")] {
        modal.selected_tool_idx = idx;
        let _ = run_modal_frame(
            &ctx,
            base_input.clone(),
            &mut modal,
            &mut global_lib,
            &mut project,
            &mut history,
            &mut logs,
        );
        let out = run_modal_frame(
            &ctx,
            base_input.clone(),
            &mut modal,
            &mut global_lib,
            &mut project,
            &mut history,
            &mut logs,
        );
        let texts = collect_text_shapes(&out.shapes);
        assert!(
            texts.iter().any(|(t, _)| t == "Thread Mill"),
            "expected cutter type selector to display 'Thread Mill'"
        );
        assert!(
            texts.iter().any(|(t, _)| t == "Neck Length (Reach)"),
            "expected Thread Mill geometry fields to render"
        );
        assert!(
            texts.iter().any(|(t, _)| t == expected_mode),
            "expected mode tag '{expected_mode}' to render"
        );
        assert!(
            texts.iter().any(|(t, _)| t == "Geometry Valid"),
            "expected Thread Mill tool to validate cleanly"
        );
    }
}

#[test]
fn undercut_cutters_render_editor_fields_derived_top_dia_and_schematics() {
    let ctx = egui::Context::default();
    let mut global_lib = default_starter_tool_library();
    let lolli_idx = global_lib.tools.len();
    global_lib.tools.push(starter_lollipop_6mm());
    let slot_idx = global_lib.tools.len();
    global_lib.tools.push(starter_tslot_12mm());
    let dove_idx = global_lib.tools.len();
    global_lib.tools.push(starter_dovetail_60deg_12mm());

    let mut modal = ToolLibraryEditorState::new();
    let mut project = ProjectDocument::new("test_undercuts");
    let mut history = UndoHistory::new(8);
    let mut logs = Vec::new();
    let base_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 900.0),
        )),
        ..Default::default()
    };

    for (idx, expected_kind, expected_field) in [
        (lolli_idx, "Lollipop Endmill", "Sphere Join Height"),
        (slot_idx, "Slot / T-Slot Mill", "Cutting Thickness"),
        (dove_idx, "Dovetail Cutter", "Top Dia (Derived)"),
    ] {
        modal.selected_tool_idx = idx;
        let _ = run_modal_frame(
            &ctx,
            base_input.clone(),
            &mut modal,
            &mut global_lib,
            &mut project,
            &mut history,
            &mut logs,
        );
        let out = run_modal_frame(
            &ctx,
            base_input.clone(),
            &mut modal,
            &mut global_lib,
            &mut project,
            &mut history,
            &mut logs,
        );
        let texts = collect_text_shapes(&out.shapes);
        assert!(
            texts.iter().any(|(t, _)| t == expected_kind),
            "expected cutter selector to show '{expected_kind}'"
        );
        assert!(
            texts.iter().any(|(t, _)| t == expected_field),
            "expected parameter row '{expected_field}' for '{expected_kind}'"
        );
        assert!(
            texts.iter().any(|(t, _)| t == "Geometry Valid"),
            "expected '{expected_kind}' starter tool to validate cleanly"
        );
    }
}

fn click_at(pos: egui::Pos2) -> Vec<egui::Event> {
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

#[test]
#[allow(clippy::unwrap_used, clippy::expect_used)]
fn m87_tool_metadata_crud_and_presets_editor_regression() {
    use chip_cam::{Operation, OperationKind};
    use chip_machines::builtin_machine_definitions;

    let ctx = egui::Context::default();
    let mut global_lib = default_starter_tool_library();
    let initial_len = global_lib.tools.len();
    assert!(initial_len >= 2);
    // Ensure tool 0 starts with 1 preset and CW / non-Flood coolant for deterministic testing.
    global_lib.tools[0].spindle_direction = SpindleDirection::Cw;
    global_lib.tools[0].default_coolant = CoolantMode::AirBlast;
    global_lib.tools[0].vendor = None;
    global_lib.tools[0].product_id = None;
    global_lib.tools[0].native_unit = DisplayUnit::Millimeter;
    global_lib.tools[0].presets.truncate(1);
    global_lib.tools[0].presets[0].coolant_override = None;

    let mut modal = ToolLibraryEditorState::new();
    let mut project = ProjectDocument::new("m87_tl");
    let mut history = UndoHistory::new(8);
    let mut logs = Vec::new();
    let mut time = 1.0;

    let base_input = |events: Vec<egui::Event>, t: &mut f64| {
        *t += 0.25;
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 1400.0),
            )),
            time: Some(*t),
            events,
            ..Default::default()
        }
    };

    // 1. Settle layout and verify new metadata labels render.
    let _ = run_modal_frame(
        &ctx,
        base_input(Vec::new(), &mut time),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    let settled = run_modal_frame(
        &ctx,
        base_input(Vec::new(), &mut time),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    let texts = collect_text_shapes(&settled.shapes);
    for expected in [
        "Tool Identity",
        "Physical Geometry",
        "Spindle Direction",
        "CW (M3)",
        "CCW (M4)",
        "Default Coolant",
        "Duplicate Tool",
        "Delete Tool",
    ] {
        assert!(
            texts.iter().any(|(t, _)| t == expected),
            "expected Tool Library label/button '{expected}' to render"
        );
    }
    // Vendor & Product ID live inside the default-collapsed Vendor & Catalog Info card.
    assert!(
        !texts.iter().any(|(t, _)| t == "Vendor"),
        "Vendor field must be collapsed by default"
    );
    assert!(
        !texts.iter().any(|(t, _)| t == "Product ID"),
        "Product ID field must be collapsed by default"
    );

    // 2. Click CCW (M4) -> mutates spindle_direction.
    let ccw_pos = texts
        .iter()
        .find(|(t, _)| t == "CCW (M4)")
        .expect("CCW (M4) toggle must render")
        .1
        .center();
    let _ = run_modal_frame(
        &ctx,
        base_input(click_at(ccw_pos), &mut time),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    assert_eq!(global_lib.tools[0].spindle_direction, SpindleDirection::Ccw);

    // 3. Edit Default Coolant via ComboBox -> Flood (M8).
    let cool_rect = texts
        .iter()
        .find(|(t, _)| t == "Air Blast")
        .expect("Default Coolant combo must show Air Blast")
        .1;
    let _ = run_modal_frame(
        &ctx,
        base_input(click_at(cool_rect.center()), &mut time),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    let opened_cool = run_modal_frame(
        &ctx,
        base_input(Vec::new(), &mut time),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    let flood_pos = collect_text_shapes(&opened_cool.shapes)
        .into_iter()
        .find(|(t, _)| t == "Flood (M8)")
        .expect("Flood (M8) option must render in coolant popup")
        .1
        .center();
    let _ = run_modal_frame(
        &ctx,
        base_input(click_at(flood_pos), &mut time),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    assert_eq!(global_lib.tools[0].default_coolant, CoolantMode::Flood);

    // 4. Collapse Physical Geometry & Material Cutting Presets, then expand Vendor & Catalog Info
    //    and edit Vendor and Product ID text boxes.
    for header_title in [
        "Physical Geometry",
        "Material Cutting Presets",
        "Vendor & Catalog Info",
    ] {
        let cur_out = run_modal_frame(
            &ctx,
            base_input(Vec::new(), &mut time),
            &mut modal,
            &mut global_lib,
            &mut project,
            &mut history,
            &mut logs,
        );
        let hdr_pos = collect_text_shapes(&cur_out.shapes)
            .into_iter()
            .find(|(t, _)| t == header_title)
            .unwrap_or_else(|| panic!("expected section card header '{header_title}' to render"))
            .1
            .center();
        let _ = run_modal_frame(
            &ctx,
            base_input(click_at(hdr_pos), &mut time),
            &mut modal,
            &mut global_lib,
            &mut project,
            &mut history,
            &mut logs,
        );
    }

    let after_cool = run_modal_frame(
        &ctx,
        base_input(Vec::new(), &mut time),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    let texts_ac = collect_text_shapes(&after_cool.shapes);
    assert!(texts_ac.iter().any(|(t, _)| t == "Vendor"));
    assert!(texts_ac.iter().any(|(t, _)| t == "Product ID"));
    let vendor_hint = texts_ac
        .iter()
        .find(|(t, _)| t == "Manufacturer / supplier")
        .expect("Vendor hint must render")
        .1
        .center();
    let _ = run_modal_frame(
        &ctx,
        base_input(click_at(vendor_hint), &mut time),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    let _ = run_modal_frame(
        &ctx,
        base_input(
            vec![egui::Event::Text("Harvey Tool".to_string())],
            &mut time,
        ),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    assert_eq!(global_lib.tools[0].vendor.as_deref(), Some("Harvey Tool"));

    let sku_hint = texts_ac
        .iter()
        .find(|(t, _)| t == "Catalog SKU / part #")
        .expect("Product ID hint must render")
        .1
        .center();
    let _ = run_modal_frame(
        &ctx,
        base_input(click_at(sku_hint), &mut time),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    let _ = run_modal_frame(
        &ctx,
        base_input(vec![egui::Event::Text("HT-98765".to_string())], &mut time),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    assert_eq!(global_lib.tools[0].product_id.as_deref(), Some("HT-98765"));

    // 5. Duplicate Tool adds a cloned copy with unique ID and incremented tool number.
    let dup_pos = texts_ac
        .iter()
        .find(|(t, _)| t == "Duplicate Tool")
        .expect("Duplicate Tool button must render")
        .1
        .center();
    let _ = run_modal_frame(
        &ctx,
        base_input(click_at(dup_pos), &mut time),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    assert_eq!(global_lib.tools.len(), initial_len + 1);
    let dup_idx = global_lib.tools.len() - 1;
    assert_eq!(modal.selected_tool_idx, dup_idx);
    assert!(global_lib.tools[dup_idx].name.ends_with("(Copy)"));
    assert_ne!(global_lib.tools[dup_idx].id, global_lib.tools[0].id);

    // 6. Delete unused duplicated tool removes it immediately.
    let del_frame = run_modal_frame(
        &ctx,
        base_input(Vec::new(), &mut time),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    let del_pos = collect_text_shapes(&del_frame.shapes)
        .into_iter()
        .find(|(t, _)| t == "Delete Tool")
        .expect("Delete Tool button must render")
        .1
        .center();
    let _ = run_modal_frame(
        &ctx,
        base_input(click_at(del_pos), &mut time),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    assert_eq!(global_lib.tools.len(), initial_len);

    // 7. In-use tool shows usage warning and requires confirmation click.
    modal.selected_tool_idx = 0;
    let t0 = global_lib.tools[0].clone();
    project.ensure_tool_embedded(&t0);
    let mut op = Operation::new("op_in_use", "Rough Pocket", OperationKind::Pocket2D);
    op.tool_id = Some(t0.id.clone());
    project.setups[0].operations.push(op);

    let warn_frame = run_modal_frame(
        &ctx,
        base_input(Vec::new(), &mut time),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    let warn_texts = collect_text_shapes(&warn_frame.shapes);
    assert!(
        warn_texts
            .iter()
            .any(|(t, _)| t.contains("Referenced by 1 active operation(s)")),
        "expected in-use warning banner for tool referenced by operation"
    );
    let del_in_use_pos = warn_texts
        .iter()
        .find(|(t, _)| t == "Delete Tool")
        .expect("Delete Tool button must render")
        .1
        .center();
    let confirm_frame = run_modal_frame(
        &ctx,
        base_input(click_at(del_in_use_pos), &mut time),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    assert_eq!(
        global_lib.tools.len(),
        initial_len,
        "first click on Delete Tool for in-use cutter must guard deletion"
    );
    assert_eq!(modal.pending_delete_tool_id.as_ref(), Some(&t0.id));
    let confirm_pos = collect_text_shapes(&confirm_frame.shapes)
        .into_iter()
        .find(|(t, _)| t == "Confirm Delete Tool")
        .expect("Confirm Delete Tool button must render")
        .1
        .center();
    let _ = run_modal_frame(
        &ctx,
        base_input(click_at(confirm_pos), &mut time),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    assert_eq!(global_lib.tools.len(), initial_len - 1);
    assert!(
        project.tool(&t0.id).is_some(),
        "project-embedded copy must remain intact after removing from machine library"
    );

    // 8. Built-in catalog tools are read-only templates (Delete disabled), with one-click Clone to My Tools.
    let builtin_machines = builtin_machine_definitions();
    let builtin_id = builtin_machines[0].id.clone();
    let mut ro_catalog =
        chip_machines::build_global_tool_catalog(None, &builtin_machines, Some(&builtin_id));
    let mut ro_lib = ro_catalog.library.clone();
    modal.selected_tool_idx = 0;
    let count_before_ro = ro_lib.tools.len();
    let mut ro_session = ProjectSession::new(project.clone());
    let mut ro_out = ctx.run_ui(base_input(Vec::new(), &mut time), |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            let _ = modal.show_tab_ui(
                ui,
                &mut ro_lib,
                &mut ro_session,
                &mut logs,
                Some(ToolLibraryMachineContext {
                    machines: &builtin_machines,
                    active_machine_id: &builtin_id,
                    preferred_tool_ids: &ro_catalog.preferred_tool_ids,
                    user_tool_ids: &mut ro_catalog.user_tool_ids,
                    builtin_tool_ids: &ro_catalog.builtin_tool_ids,
                }),
                ToolLibraryTabHeaderCtx::default(),
            );
        });
    });
    ro_out.textures_delta.clear();
    let ro_del_pos = collect_text_shapes(&ro_out.shapes)
        .into_iter()
        .find(|(t, _)| t == "Delete Tool")
        .expect("Delete Tool button must render")
        .1
        .center();
    let mut ro_click = ctx.run_ui(base_input(click_at(ro_del_pos), &mut time), |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            let _ = modal.show_tab_ui(
                ui,
                &mut ro_lib,
                &mut ro_session,
                &mut logs,
                Some(ToolLibraryMachineContext {
                    machines: &builtin_machines,
                    active_machine_id: &builtin_id,
                    preferred_tool_ids: &ro_catalog.preferred_tool_ids,
                    user_tool_ids: &mut ro_catalog.user_tool_ids,
                    builtin_tool_ids: &ro_catalog.builtin_tool_ids,
                }),
                ToolLibraryTabHeaderCtx::default(),
            );
        });
    });
    ro_click.textures_delta.clear();
    assert_eq!(
        ro_lib.tools.len(),
        count_before_ro,
        "Delete Tool must be disabled on read-only built-in catalog tools"
    );

    // 9. Presets Editor: Canonical Material ComboBox, Coolant Override, Lead/Ramp/Plunge feeds (in Inch), + Preset & - Delete Preset.
    let preset_ctx = egui::Context::default();
    let mut preset_tool = t0;
    preset_tool.presets.truncate(1);
    preset_tool.presets[0].material_id = Some(ALUMINUM_6061_T6_ID.to_string());
    preset_tool.presets[0].material = "Aluminum 6061-T6".to_string();
    preset_tool.presets[0].coolant_override = None;
    preset_tool.presets[0].lead_feed_mm_min = 600.0;
    preset_tool.presets[0].ramp_feed_mm_min = 400.0;
    preset_tool.presets[0].plunge_feed_mm_min = 250.0;
    let mut sel_preset = 0usize;
    let mut lock_cl = true;

    let run_presets = |events: Vec<egui::Event>,
                       tool: &mut Tool,
                       sel: &mut usize,
                       lock: &mut bool,
                       t: &mut f64| {
        let mut out = preset_ctx.run_ui(base_input(events, t), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                show_presets_editor(ui, tool, DisplayUnit::Inch, sel, lock, Some(24_000.0));
            });
        });
        out.textures_delta.clear();
        collect_text_shapes(&out.shapes)
    };

    let p_texts = run_presets(
        Vec::new(),
        &mut preset_tool,
        &mut sel_preset,
        &mut lock_cl,
        &mut time,
    );
    for expected in [
        "Material",
        "Coolant Override",
        "Lead Feed",
        "Ramp Feed",
        "Plunge Feed",
        "- Delete Preset",
    ] {
        assert!(
            p_texts.iter().any(|(t, _)| t == expected),
            "expected preset editor control '{expected}' to render"
        );
    }
    // Delete Preset disabled when only 1 preset exists.
    let del_p_pos = p_texts
        .iter()
        .find(|(t, _)| t == "- Delete Preset")
        .expect("- Delete Preset button must render")
        .1
        .center();
    let _ = run_presets(
        click_at(del_p_pos),
        &mut preset_tool,
        &mut sel_preset,
        &mut lock_cl,
        &mut time,
    );
    assert_eq!(
        preset_tool.presets.len(),
        1,
        "Delete Preset must be guarded when only 1 preset exists"
    );

    let drag_preset_widget = |pos: egui::Pos2,
                              dx: f32,
                              tool: &mut Tool,
                              sel: &mut usize,
                              lock: &mut bool,
                              t: &mut f64| {
        let end = egui::pos2(pos.x + dx, pos.y);
        let _ = run_presets(
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            tool,
            sel,
            lock,
            t,
        );
        let _ = run_presets(vec![egui::Event::PointerMoved(end)], tool, sel, lock, t);
        let _ = run_presets(
            vec![egui::Event::PointerButton {
                pos: end,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            tool,
            sel,
            lock,
            t,
        );
    };

    // Edit Lead/Ramp/Plunge feed DragValues in Inch mode (ipm) -> verify canonical mm/min mutation.
    let lead_orig = preset_tool.presets[0].lead_feed_mm_min;
    let ramp_orig = preset_tool.presets[0].ramp_feed_mm_min;
    let plunge_orig = preset_tool.presets[0].plunge_feed_mm_min;
    for lbl in ["Lead Feed", "Ramp Feed", "Plunge Feed"] {
        let p_now = run_presets(
            Vec::new(),
            &mut preset_tool,
            &mut sel_preset,
            &mut lock_cl,
            &mut time,
        );
        let lbl_rect = p_now
            .iter()
            .find(|(t, _)| t == lbl)
            .expect("preset feed label must render")
            .1;
        let drag_rect = p_now
            .iter()
            .find(|(t, r)| {
                (t.ends_with(" in/min") || t.ends_with(" ipm"))
                    && (r.center().y - lbl_rect.center().y).abs() < 12.0
            })
            .expect("unit-aware in/min DragValue must render next to feed label")
            .1;
        drag_preset_widget(
            drag_rect.center(),
            40.0,
            &mut preset_tool,
            &mut sel_preset,
            &mut lock_cl,
            &mut time,
        );
    }
    assert_ne!(preset_tool.presets[0].lead_feed_mm_min, lead_orig);
    assert_ne!(preset_tool.presets[0].ramp_feed_mm_min, ramp_orig);
    assert_ne!(preset_tool.presets[0].plunge_feed_mm_min, plunge_orig);

    // Edit preset canonical Material ComboBox and Coolant Override ComboBox.
    let p_mat = run_presets(
        Vec::new(),
        &mut preset_tool,
        &mut sel_preset,
        &mut lock_cl,
        &mut time,
    );
    let mat_val_pos = p_mat
        .iter()
        .find(|(t, _)| t == "Aluminum 6061-T6")
        .expect("Canonical Material ComboBox must render")
        .1
        .center();
    let _ = run_presets(
        click_at(mat_val_pos),
        &mut preset_tool,
        &mut sel_preset,
        &mut lock_cl,
        &mut time,
    );
    let opened_mat = run_presets(
        Vec::new(),
        &mut preset_tool,
        &mut sel_preset,
        &mut lock_cl,
        &mut time,
    );
    let brass_pos = opened_mat
        .iter()
        .find(|(t, _)| t == "Brass C360 (Free-Machining)")
        .expect("Brass C360 option must render in canonical Material ComboBox")
        .1
        .center();
    let _ = run_presets(
        click_at(brass_pos),
        &mut preset_tool,
        &mut sel_preset,
        &mut lock_cl,
        &mut time,
    );
    assert_eq!(
        preset_tool.presets[0].material_id.as_deref(),
        Some(chip_tools::BRASS_C360_ID)
    );
    assert_eq!(
        preset_tool.presets[0].material,
        "Brass C360 (Free-Machining)"
    );

    let p_after_mat = run_presets(
        Vec::new(),
        &mut preset_tool,
        &mut sel_preset,
        &mut lock_cl,
        &mut time,
    );
    let cool_ovr_pos = p_after_mat
        .iter()
        .find(|(t, _)| t.starts_with("Tool Default"))
        .expect("Coolant Override combo must render")
        .1
        .center();
    let _ = run_presets(
        click_at(cool_ovr_pos),
        &mut preset_tool,
        &mut sel_preset,
        &mut lock_cl,
        &mut time,
    );
    let opened_ovr = run_presets(
        Vec::new(),
        &mut preset_tool,
        &mut sel_preset,
        &mut lock_cl,
        &mut time,
    );
    let mist_pos = opened_ovr
        .iter()
        .find(|(t, _)| t == "Mist (M7)")
        .expect("Mist (M7) option must render")
        .1
        .center();
    let _ = run_presets(
        click_at(mist_pos),
        &mut preset_tool,
        &mut sel_preset,
        &mut lock_cl,
        &mut time,
    );
    assert_eq!(
        preset_tool.presets[0].coolant_override,
        Some(CoolantMode::Mist)
    );

    // Add a second preset, then delete it cleanly.
    let add_p_pos = p_mat
        .iter()
        .find(|(t, _)| t == "+ Preset")
        .expect("+ Preset button must render")
        .1
        .center();
    let after_add = run_presets(
        click_at(add_p_pos),
        &mut preset_tool,
        &mut sel_preset,
        &mut lock_cl,
        &mut time,
    );
    assert_eq!(preset_tool.presets.len(), 2);
    assert_eq!(sel_preset, 1);

    let del_p2_pos = after_add
        .iter()
        .find(|(t, _)| t == "- Delete Preset")
        .expect("- Delete Preset button must render")
        .1
        .center();
    let _ = run_presets(
        click_at(del_p2_pos),
        &mut preset_tool,
        &mut sel_preset,
        &mut lock_cl,
        &mut time,
    );
    assert_eq!(preset_tool.presets.len(), 1);
    assert_eq!(sel_preset, 0);
}

#[test]
#[allow(clippy::unwrap_used, clippy::expect_used)]
fn tool_library_window_opens_full_width_and_stays_stable_for_30_frames() {
    let ctx = egui::Context::default();
    let mut modal = ToolLibraryEditorState::new();
    let mut global_lib = default_starter_tool_library();
    let project = ProjectDocument::new("tl_size_test");
    let mut history = UndoHistory::new(8);
    let mut logs = Vec::new();

    let mut rects = Vec::new();
    for frame in 0..30 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1400.0, 900.0),
            )),
            time: Some(frame as f64 * 0.016),
            ..Default::default()
        };
        let mut panel_rect = egui::Rect::NOTHING;
        let mut session = ProjectSession::new(project.clone());
        let mut out = ctx.run_ui(input, |ui| {
            panel_rect = egui::CentralPanel::default()
                .show(ui, |ui| {
                    let _ = modal.show_tab_ui(
                        ui,
                        &mut global_lib,
                        &mut session,
                        &mut logs,
                        None,
                        ToolLibraryTabHeaderCtx::default(),
                    );
                })
                .response
                .rect;
        });
        out.textures_delta.clear();
        let _ = &mut history;
        rects.push(panel_rect);
    }

    assert!(
        rects[0].width() >= 860.0,
        "Frame 1 Tool Library window should open at full width (>= 860 px), got {:.1} px",
        rects[0].width()
    );
    let base_w = rects[1].width();
    let base_h = rects[1].height();
    for (idx, r) in rects.iter().enumerate().skip(2) {
        assert!(
            (r.width() - base_w).abs() < 1.0 && (r.height() - base_h).abs() < 1.0,
            "Tool Library window crept on frame {}: ({:.2}, {:.2}) vs frame 2 ({:.2}, {:.2})",
            idx + 1,
            r.width(),
            r.height(),
            base_w,
            base_h
        );
    }
}

#[test]
#[allow(clippy::unwrap_used, clippy::expect_used)]
fn m115_tool_library_search_filters_and_preserves_original_selection() {
    let ctx = egui::Context::default();
    let mut global_lib = default_starter_tool_library();
    assert!(
        global_lib.tools.len() >= 3,
        "starter library must have at least 3 tools"
    );
    global_lib.tools[2].vendor = Some("Harvey Tool".to_string());
    global_lib.tools[2].product_id = Some("HT-7742".to_string());

    let t0_label = global_lib.tools[0].summary_label();
    let t2_label = global_lib.tools[2].summary_label();
    let t2_num = global_lib.tools[2].tool_number;

    let mut modal = ToolLibraryEditorState::new();
    modal.selected_tool_idx = 0;
    let mut project = ProjectDocument::new("m115_tl_search");
    let mut history = UndoHistory::new(8);
    let mut logs = Vec::new();

    let make_input = |events: Vec<egui::Event>| egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 900.0),
        )),
        events,
        ..Default::default()
    };

    // 1. Empty query shows all tools including T0 and T2.
    let _ = run_modal_frame(
        &ctx,
        make_input(Vec::new()),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    let out_all = run_modal_frame(
        &ctx,
        make_input(Vec::new()),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    let all_texts = collect_text_shapes(&out_all.shapes);
    assert!(all_texts.iter().any(|(t, _)| t == &t0_label));
    assert!(all_texts.iter().any(|(t, _)| t == &t2_label));

    // 2. Multi-token case-insensitive query across T#, vendor, and product_id hides T0 and shows T2.
    modal.search_query = format!("t{t2_num} harvey ht-7742");
    let out_filtered = run_modal_frame(
        &ctx,
        make_input(Vec::new()),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    let filtered_texts = collect_text_shapes(&out_filtered.shapes);
    assert!(
        !filtered_texts.iter().any(|(t, _)| t == &t0_label),
        "non-matching tool 0 must be hidden by search filter"
    );
    let t2_pos = filtered_texts
        .iter()
        .find(|(t, _)| t == &t2_label)
        .expect("matching tool 2 must remain visible")
        .1
        .center();

    // Clicking filtered item selects original index 2 (not 0).
    let _ = run_modal_frame(
        &ctx,
        make_input(click_at(t2_pos)),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    assert_eq!(modal.selected_tool_idx, 2);

    // 3. Unmatched query renders empty-filter notice cleanly without corrupting selection.
    modal.search_query = "zzz_no_such_cutter_999".to_string();
    let out_empty = run_modal_frame(
        &ctx,
        make_input(Vec::new()),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    let empty_texts = collect_text_shapes(&out_empty.shapes);
    assert!(
        empty_texts.iter().any(|(t, _)| t == "No matching tools."),
        "empty-filter notice must render for unmatched query"
    );
    assert!(!empty_texts.iter().any(|(t, _)| t == &t0_label));
    assert!(!empty_texts.iter().any(|(t, _)| t == &t2_label));
    assert_eq!(modal.selected_tool_idx, 2);

    // 4. Clearing the query restores all tools and keeps selection safe.
    modal.search_query.clear();
    let out_restored = run_modal_frame(
        &ctx,
        make_input(Vec::new()),
        &mut modal,
        &mut global_lib,
        &mut project,
        &mut history,
        &mut logs,
    );
    let restored_texts = collect_text_shapes(&out_restored.shapes);
    assert!(restored_texts.iter().any(|(t, _)| t == &t0_label));
    assert!(restored_texts.iter().any(|(t, _)| t == &t2_label));
    assert_eq!(modal.selected_tool_idx, 2);
}

#[test]
#[allow(clippy::unwrap_used, clippy::expect_used)]
fn m127_tool_library_modal_with_machine_opening_stability_10_frames() {
    let ctx = egui::Context::default();
    let machines = chip_machines::builtin_machine_definitions();
    let active_mid = chip_machines::CARVERA_MACHINE_ID.to_string();
    let mut catalog = chip_machines::build_global_tool_catalog(None, &machines, Some(&active_mid));
    let mut global_lib = catalog.library.clone();
    let mut modal = ToolLibraryEditorState::new();
    let mut session = ProjectSession::new(ProjectDocument::new("m127_stability"));
    let mut logs = Vec::new();

    let mut rects = Vec::new();
    for frame in 0..10 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1400.0, 900.0),
            )),
            time: Some(frame as f64 * 0.016),
            ..Default::default()
        };
        let mut panel_rect = egui::Rect::NOTHING;
        let mut out = ctx.run_ui(input, |ui| {
            panel_rect = egui::CentralPanel::default()
                .show(ui, |ui| {
                    let _ = modal.show_tab_ui(
                        ui,
                        &mut global_lib,
                        &mut session,
                        &mut logs,
                        Some(ToolLibraryMachineContext {
                            machines: &machines,
                            active_machine_id: &active_mid,
                            preferred_tool_ids: &catalog.preferred_tool_ids,
                            user_tool_ids: &mut catalog.user_tool_ids,
                            builtin_tool_ids: &catalog.builtin_tool_ids,
                        }),
                        ToolLibraryTabHeaderCtx::default(),
                    );
                })
                .response
                .rect;
        });
        out.textures_delta.clear();
        rects.push(panel_rect);
    }

    assert!(
        rects[0].width() >= 860.0,
        "Opening frame must render at full width (>= 860 px), got {:.1} px",
        rects[0].width()
    );
    let settled_w = rects[1].width();
    let settled_h = rects[1].height();
    assert!(
        (rects[0].width() - settled_w).abs() <= 1.0,
        "Tool Library width expanded on open: frame 1 {:.2} vs frame 2 {:.2}",
        rects[0].width(),
        settled_w
    );
    for (idx, r) in rects.iter().enumerate().skip(2) {
        assert!(
            (r.width() - settled_w).abs() <= 1.0 && (r.height() - settled_h).abs() <= 1.0,
            "Tool Library window drifted on frame {}: ({:.2}, {:.2}) vs settled ({:.2}, {:.2})",
            idx + 1,
            r.width(),
            r.height(),
            settled_w,
            settled_h
        );
    }
}

#[test]
#[allow(clippy::unwrap_used, clippy::expect_used)]
fn m127_global_tool_library_filters_clone_canonical_material_and_generate() {
    let ctx = egui::Context::default();
    let machines = chip_machines::builtin_machine_definitions();
    let carvera = chip_machines::builtin_carvera_machine();
    let active_mid = carvera.id.clone();
    let mut catalog = chip_machines::build_global_tool_catalog(None, &machines, Some(&active_mid));
    let mut global_lib = catalog.library.clone();
    let mut modal = ToolLibraryEditorState::new();
    modal.selected_tool_idx = 0;
    let mut project = ProjectDocument::new("m127_global_tl");
    let mut history = UndoHistory::new(8);
    let mut logs = Vec::new();
    let mut time = 1.0;

    let run_frame = |events: Vec<egui::Event>,
                     modal: &mut ToolLibraryEditorState,
                     global_lib: &mut ToolLibrary,
                     catalog: &mut chip_machines::GlobalToolCatalog,
                     project: &mut ProjectDocument,
                     _history: &mut UndoHistory,
                     logs: &mut Vec<String>,
                     t: &mut f64| {
        *t += 0.2;
        let mut acts = ToolLibraryEditorActions::default();
        let mut session = ProjectSession::new(project.clone());
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1400.0, 900.0),
                )),
                time: Some(*t),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    acts = modal.show_tab_ui(
                        ui,
                        global_lib,
                        &mut session,
                        logs,
                        Some(ToolLibraryMachineContext {
                            machines: &machines,
                            active_machine_id: &active_mid,
                            preferred_tool_ids: &catalog.preferred_tool_ids,
                            user_tool_ids: &mut catalog.user_tool_ids,
                            builtin_tool_ids: &catalog.builtin_tool_ids,
                        }),
                        ToolLibraryTabHeaderCtx::default(),
                    );
                });
            },
        );
        *project = session.doc().clone();
        out.textures_delta.clear();
        (collect_text_shapes(&out.shapes), acts)
    };

    // 1. Verify filter pills render cleanly: All Tools, Preferred (<Active Machine>), My Custom Tools
    let _ = run_frame(
        Vec::new(),
        &mut modal,
        &mut global_lib,
        &mut catalog,
        &mut project,
        &mut history,
        &mut logs,
        &mut time,
    );
    let (texts, _) = run_frame(
        Vec::new(),
        &mut modal,
        &mut global_lib,
        &mut catalog,
        &mut project,
        &mut history,
        &mut logs,
        &mut time,
    );
    let pref_pill = format!("Preferred ({})", carvera.name);
    for expected in [
        "All Tools",
        pref_pill.as_str(),
        "My Custom Tools",
        "Clone to My Tools",
    ] {
        assert!(
            texts.iter().any(|(t, _)| t == expected),
            "expected '{expected}' in Tool Library Manager"
        );
    }

    // 2. Click Preferred filter pill -> switches filter to Preferred
    let pref_pos = texts
        .iter()
        .find(|(t, _)| t == &pref_pill)
        .expect("Preferred pill must exist")
        .1
        .center();
    let _ = run_frame(
        click_at(pref_pos),
        &mut modal,
        &mut global_lib,
        &mut catalog,
        &mut project,
        &mut history,
        &mut logs,
        &mut time,
    );
    assert_eq!(modal.filter, ToolLibraryFilter::Preferred);

    // 3. Click Clone to My Tools on built-in tool while built-in machine is active -> creates editable user tool
    let count_before = global_lib.tools.len();
    let (pref_texts, _) = run_frame(
        Vec::new(),
        &mut modal,
        &mut global_lib,
        &mut catalog,
        &mut project,
        &mut history,
        &mut logs,
        &mut time,
    );
    let clone_pos = pref_texts
        .iter()
        .find(|(t, _)| t == "Clone to My Tools")
        .expect("Clone to My Tools button must render")
        .1
        .center();
    let (_, clone_acts) = run_frame(
        click_at(clone_pos),
        &mut modal,
        &mut global_lib,
        &mut catalog,
        &mut project,
        &mut history,
        &mut logs,
        &mut time,
    );
    assert!(clone_acts.save_user_global_tools);
    assert_eq!(global_lib.tools.len(), count_before + 1);
    let cloned_tool = &global_lib.tools[modal.selected_tool_idx];
    assert!(catalog.user_tool_ids.contains(&cloned_tool.id));
    assert!(!catalog.builtin_tool_ids.contains(&cloned_tool.id));

    // 4. Switch to My Custom Tools filter pill -> cloned tool is visible and editable
    let (after_clone_texts, _) = run_frame(
        Vec::new(),
        &mut modal,
        &mut global_lib,
        &mut catalog,
        &mut project,
        &mut history,
        &mut logs,
        &mut time,
    );
    let custom_pos = after_clone_texts
        .iter()
        .find(|(t, _)| t == "My Custom Tools")
        .expect("My Custom Tools pill must render")
        .1
        .center();
    let _ = run_frame(
        click_at(custom_pos),
        &mut modal,
        &mut global_lib,
        &mut catalog,
        &mut project,
        &mut history,
        &mut logs,
        &mut time,
    );
    assert_eq!(modal.filter, ToolLibraryFilter::Custom);
    let (custom_texts, _) = run_frame(
        Vec::new(),
        &mut modal,
        &mut global_lib,
        &mut catalog,
        &mut project,
        &mut history,
        &mut logs,
        &mut time,
    );
    assert!(
        custom_texts
            .iter()
            .any(|(t, _)| t == "My Custom Tool (Editable)"),
        "cloned tool must show editable badge"
    );

    // 5. Presets Editor: + Generate for Material... appends physics-derived Machinable Wax preset
    //    and switching Material ComboBox to Custom Material... reveals Custom Material TextEdit
    let p_ctx = egui::Context::default();
    let mut editable_tool = global_lib.tools[modal.selected_tool_idx].clone();
    editable_tool.presets.truncate(1);
    let mut sel_p = 0usize;
    let mut lock_cl = true;
    let run_p = |events: Vec<egui::Event>,
                 tool: &mut Tool,
                 sel: &mut usize,
                 lock: &mut bool,
                 t: &mut f64| {
        *t += 0.2;
        let mut changed = false;
        let mut out = p_ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(700.0, 900.0),
                )),
                time: Some(*t),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    changed |= show_presets_editor(
                        ui,
                        tool,
                        DisplayUnit::Millimeter,
                        sel,
                        lock,
                        Some(carvera.spindle.max_rpm),
                    );
                });
            },
        );
        out.textures_delta.clear();
        (collect_text_shapes(&out.shapes), changed)
    };

    let _ = run_p(
        Vec::new(),
        &mut editable_tool,
        &mut sel_p,
        &mut lock_cl,
        &mut time,
    );
    let (p_texts, _) = run_p(
        Vec::new(),
        &mut editable_tool,
        &mut sel_p,
        &mut lock_cl,
        &mut time,
    );
    let gen_pos = p_texts
        .iter()
        .find(|(t, _)| t == "+ Generate for Material...")
        .expect("+ Generate for Material... menu button must render")
        .1
        .center();
    let _ = run_p(
        click_at(gen_pos),
        &mut editable_tool,
        &mut sel_p,
        &mut lock_cl,
        &mut time,
    );
    let _ = run_p(
        Vec::new(),
        &mut editable_tool,
        &mut sel_p,
        &mut lock_cl,
        &mut time,
    );
    let (menu_texts, _) = run_p(
        Vec::new(),
        &mut editable_tool,
        &mut sel_p,
        &mut lock_cl,
        &mut time,
    );
    let wax_pos = menu_texts
        .iter()
        .find(|(t, _)| t == "Machinable Wax")
        .expect("Machinable Wax must appear in + Generate for Material... menu")
        .1
        .center();
    let (_, gen_changed) = run_p(
        click_at(wax_pos),
        &mut editable_tool,
        &mut sel_p,
        &mut lock_cl,
        &mut time,
    );
    assert!(gen_changed);
    assert_eq!(editable_tool.presets.len(), 2);
    assert_eq!(sel_p, 1);
    assert_eq!(
        editable_tool.presets[1].material_id.as_deref(),
        Some(chip_tools::MACHINABLE_WAX_ID)
    );
    assert!(editable_tool.presets[1].spindle_rpm <= carvera.spindle.max_rpm + 1.0);

    // Switch canonical Material ComboBox to Custom Material... -> reveals Custom Material TextEdit
    let (wax_texts, _) = run_p(
        Vec::new(),
        &mut editable_tool,
        &mut sel_p,
        &mut lock_cl,
        &mut time,
    );
    let mat_row_y = wax_texts
        .iter()
        .find(|(t, _)| t == "Material")
        .expect("Material row label must render")
        .1
        .center()
        .y;
    let mat_cb_pos = wax_texts
        .iter()
        .find(|(t, r)| t == "Machinable Wax" && (r.center().y - mat_row_y).abs() < 12.0)
        .expect("Machinable Wax selected in Material ComboBox")
        .1
        .center();
    let _ = run_p(
        click_at(mat_cb_pos),
        &mut editable_tool,
        &mut sel_p,
        &mut lock_cl,
        &mut time,
    );
    // Let the popup open for one frame, then hover & scroll down to Custom Material...
    let _ = run_p(
        Vec::new(),
        &mut editable_tool,
        &mut sel_p,
        &mut lock_cl,
        &mut time,
    );
    let popup_hover = egui::pos2(mat_cb_pos.x, mat_cb_pos.y + 80.0);
    let _ = run_p(
        vec![egui::Event::PointerMoved(popup_hover)],
        &mut editable_tool,
        &mut sel_p,
        &mut lock_cl,
        &mut time,
    );
    let _ = run_p(
        vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -400.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        }],
        &mut editable_tool,
        &mut sel_p,
        &mut lock_cl,
        &mut time,
    );
    let (mat_popup, _) = run_p(
        Vec::new(),
        &mut editable_tool,
        &mut sel_p,
        &mut lock_cl,
        &mut time,
    );
    let custom_opt_pos = mat_popup
        .iter()
        .find(|(t, _)| t == "Custom Material...")
        .expect("Custom Material... option must appear in Material ComboBox")
        .1
        .center();
    let _ = run_p(
        click_at(custom_opt_pos),
        &mut editable_tool,
        &mut sel_p,
        &mut lock_cl,
        &mut time,
    );
    assert_eq!(editable_tool.presets[1].material_id, None);
    let (custom_row_texts, _) = run_p(
        Vec::new(),
        &mut editable_tool,
        &mut sel_p,
        &mut lock_cl,
        &mut time,
    );
    assert!(
        custom_row_texts.iter().any(|(t, _)| t == "Custom Material"),
        "Custom Material TextEdit row must render when Custom Material... is selected"
    );
}
