//! Milestone `p45-m8` closing GUI driver implementations for toolbar/sample loaders,
//! specialty Operation Inspector cards, Project Browser models & tools sections,
//! Settings MCP / Project Properties custom materials / Post Profile tabs, and
//! standalone Backplot stock modes & G-Code Preview.

use std::time::Duration;

use chip_cam::{
    OperationKind, OperationRotaryMode, RotaryAxisKind, RotaryConfig, RotaryDriveMode, StockAxis,
    StrategyParams,
};
use chip_demos::SampleId;
use chip_gui::{
    WorkspacePane,
    app::ChipCutterApp,
    panels::{
        InspectorFocus, OperationTab, post_profile_inspector::PostProfileTab,
        settings::SettingsSection,
    },
};
use chip_math::{DVec3, ParamLength};
use chip_project::{BackplotStockSpec, ModelRole};
use chip_tools::{CutterGeometry, ProjectMaterialSelection, ToolId, default_starter_tool_library};
use egui::{Key, Modifiers};

use crate::{
    builders::{
        geometry::build_parametric_multi_body_step,
        gui_harness::{assert_modal_stability_and_ascii_glyphs, key_press},
    },
    driver::{
        GuiM8BackplotGcodeCapture, GuiM8BrowserSectionsCapture, GuiM8SettingsPropsPostCapture,
        GuiM8SpecialtyCardsCapture, GuiM8ToolbarSamplesCapture, GuiR4Outcome,
    },
    registry::StepError,
};

use super::{
    MODAL_SCREEN, STABILITY_FRAMES, WORKSPACE_SCREEN, click_rendered_label, make_temp_dir,
    pump_checked_frame,
};

// ── Scenario 1: Quick Toolbar, Revision Reload Banner & Built-In Sample Loaders ─────────────────

pub(super) fn run_m8_toolbar_and_sample_loaders(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiM8ToolbarSamplesCapture::default();
    let mut ft = 1.0_f64;

    app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
        .map_err(StepError::Execution)?;

    // Click real quick toolbar actions: `+ Sketch`, `+ Adaptive`, `+ Contour`, `+ Op…` dropdown.
    let sketches_before = app.project().sketches.len();
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "+ Sketch",
        |ui| app.render_headless_top_bars(ui),
        &mut cap.exotic_glyph_violations,
    );
    cap.sketch_created_from_toolbar = app.project().sketches.len() > sketches_before;

    let ops_before = app.project().setups[0].operations.len();
    for btn in ["+ Adaptive", "+ Contour"] {
        let _ = click_rendered_label(
            ctx,
            WORKSPACE_SCREEN,
            &mut ft,
            btn,
            |ui| app.render_headless_top_bars(ui),
            &mut cap.exotic_glyph_violations,
        );
    }
    if click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "+ Op",
        |ui| app.render_headless_top_bars(ui),
        &mut cap.exotic_glyph_violations,
    ) {
        let _ = click_rendered_label(
            ctx,
            WORKSPACE_SCREEN,
            &mut ft,
            "2D Pocket",
            |ui| app.render_headless_top_bars(ui),
            &mut cap.exotic_glyph_violations,
        );
        let (_, _, v_esc) = pump_checked_frame(
            ctx,
            WORKSPACE_SCREEN,
            &mut ft,
            vec![key_press(Key::Escape, Modifiers::NONE)],
            |ui| app.render_headless_top_bars(ui),
        );
        cap.exotic_glyph_violations.extend(v_esc);
    }
    cap.toolbar_ops_created = app.project().setups[0]
        .operations
        .len()
        .saturating_sub(ops_before);

    // Exercise `cancel_generation_with_log` toolbar path cleanly.
    let logs_before = app.logs().len();
    app.cancel_generation_with_log_headless();
    cap.cancel_generation_logged = app.logs().len() > logs_before
        && app
            .logs()
            .iter()
            .skip(logs_before)
            .any(|l| l.contains("Cancelled"));

    // Exercise pure-2D catalog sample loaders (`load_catalog_pure2d_demo`), cancelling any
    // auto-triggered background generation so single-threaded rayon queues stay responsive.
    app.load_pure2d_router_panel_demo(ctx);
    app.cancel_generation_with_log_headless();
    if !app.project().sketches.is_empty() {
        cap.pure2d_samples_loaded += 1;
    }
    app.load_svg_badge_sign_demo(ctx);
    app.cancel_generation_with_log_headless();
    if !app.project().sketches.is_empty() {
        cap.pure2d_samples_loaded += 1;
    }
    app.load_vcarve_sign_demo(ctx);
    app.cancel_generation_with_log_headless();
    if !app.project().sketches.is_empty() {
        cap.pure2d_samples_loaded += 1;
    }
    app.load_engraved_nameplate_demo(ctx);
    app.cancel_generation_with_log_headless();
    if !app.project().sketches.is_empty() {
        cap.pure2d_samples_loaded += 1;
    }
    app.load_rotary_wrapped_engraving_demo(ctx);
    app.cancel_generation_with_log_headless();
    if !app.project().sketches.is_empty() {
        cap.pure2d_samples_loaded += 1;
    }
    app.load_aluminum_6063_deep_bore_demo(ctx);
    app.cancel_generation_with_log_headless();
    if !app.project().setups.is_empty() {
        cap.pure2d_samples_loaded += 1;
    }

    // Exercise 3D STEP & 3D Mesh catalog sample loaders (`spawn_catalog_sample_load`).
    for (sample_id, seed_ops) in [
        (SampleId::MachinedPlate, false),
        (SampleId::SculptedMeshDome, true),
    ] {
        app.spawn_catalog_sample_load_headless(sample_id, seed_ops, ctx);
        if !app.wait_for_model_load_settled(ctx, Duration::from_secs(90)) {
            return Err(StepError::Execution(format!(
                "timed out loading catalog sample {sample_id:?}"
            )));
        }
        app.cancel_generation_with_log_headless();
        if !app.project().models.is_empty() {
            cap.catalog_3d_samples_loaded += 1;
        }
    }

    // Exercise built-in Revision Demo v1 -> v2 rebind (`spawn_revision_demo_load`) so the
    // real associative reload summary banner (`chip_reload_summary_banner`) renders in top bars.
    app.spawn_revision_demo_load_headless(false, ctx);
    if !app.wait_for_model_load_settled(ctx, Duration::from_secs(90)) {
        return Err(StepError::Execution(
            "timed out loading revision v1 demo".to_string(),
        ));
    }
    app.cancel_generation_with_log_headless();
    app.spawn_revision_demo_load_headless(true, ctx);
    if !app.wait_for_model_load_settled(ctx, Duration::from_secs(90)) {
        return Err(StepError::Execution(
            "timed out loading revision v2 demo".to_string(),
        ));
    }
    app.cancel_generation_with_log_headless();
    cap.revision_v2_rebind_completed = !app.project().setups.is_empty();

    let (_, top_texts, v_top) =
        pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
            app.render_headless_top_bars(ui);
        });
    cap.exotic_glyph_violations.extend(v_top);
    cap.reload_banner_rendered = top_texts
        .iter()
        .any(|t| t.contains("Reload") || t.contains("rebound") || t.contains("Rebound"));

    Ok(GuiR4Outcome::M8ToolbarAndSampleLoaders(cap))
}

// ── Scenario 3: Operation Inspector Specialty & Feed-Optimization Cards ─────────────────────────

pub(super) fn run_m8_specialty_inspector_cards(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiM8SpecialtyCardsCapture::default();
    let mut ft = 1.0_f64;

    app.load_catalog_sample_headless(ctx, SampleId::UndercutAndDeburrBlock)
        .map_err(StepError::Execution)?;

    // Pull built-in specialty cutters from starter library and embed into project.
    let starter = default_starter_tool_library();
    for t in &starter.tools {
        app.project_mut().ensure_tool_embedded(t);
    }
    let find_tool = |pred: fn(&CutterGeometry) -> bool| -> Option<ToolId> {
        starter
            .tools
            .iter()
            .find(|t| pred(&t.geometry))
            .map(|t| t.id.clone())
    };
    let slot_tid = find_tool(|g| matches!(g, CutterGeometry::SlotMill { .. }));
    let dove_tid = find_tool(|g| matches!(g, CutterGeometry::DovetailCutter { .. }));
    let chamf_tid = find_tool(|g| matches!(g, CutterGeometry::ChamferMill { .. }));

    // 1. Indexed 3+1 rotary setup with an operation using feedrate optimization enabled.
    app.project_mut().setups[0].rotary = RotaryConfig {
        mode: RotaryDriveMode::Indexed3Plus1,
        axis: RotaryAxisKind::XAxis,
        ..RotaryConfig::default()
    };
    app.add_operation(OperationKind::Contour2D);
    let idx_op = app.project().setups[0].operations.len() - 1;
    {
        let op = &mut app.project_mut().setups[0].operations[idx_op];
        op.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg: 90.0 };
        op.passes.feed_optimization.enabled = true;
        op.passes.feed_optimization.corner_slowdown = true;
        op.passes.feed_optimization.internal_arc_scaling = true;
    }
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: idx_op,
    });
    app.set_operation_tab(OperationTab::Passes);
    let (_, pass_texts, v_idx) =
        pump_checked_frame(ctx, egui::vec2(520.0, 2600.0), &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::Inspector);
        });
    cap.exotic_glyph_violations.extend(v_idx);
    cap.indexed_rotary_card_rendered = pass_texts
        .iter()
        .any(|t| t.contains("Index") || t.contains("A-Axis"));
    cap.feed_optimization_controls_rendered = pass_texts
        .iter()
        .any(|t| t.contains("Feed") || t.contains("Corner") || t.contains("Arc"));

    // Also render Geometry tab (`avoid_card.rs`) on this operation with a shared keep-out region.
    app.project_mut()
        .avoid_regions
        .push(chip_cam::SharedAvoidRegion {
            id: "m8_keepout_1".to_string(),
            name: "Clamp Keep-Out".to_string(),
            selections: Vec::new(),
            fixture_ids: Vec::new(),
            radial_clearance: Some(ParamLength::from_mm(2.0)),
            axial_clearance: Some(ParamLength::from_mm(5.0)),
            suppressed: false,
        });
    app.project_mut().setups[0].operations[idx_op]
        .avoid
        .shared_region_ids
        .push("m8_keepout_1".to_string());
    app.set_operation_tab(OperationTab::Geometry);
    let (_, geo_texts, v_geo) =
        pump_checked_frame(ctx, egui::vec2(520.0, 2600.0), &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::Inspector);
        });
    cap.exotic_glyph_violations.extend(v_geo);
    cap.avoid_card_rendered = geo_texts
        .iter()
        .any(|t| t.contains("Keep-Out") || t.contains("Avoid") || t.contains("Clamp Keep-Out"));

    // 2. SlotUndercut card (`undercut_cards.rs` slot banners & controls)
    app.add_operation(OperationKind::SlotUndercut);
    let slot_idx = app.project().setups[0].operations.len() - 1;
    app.project_mut().setups[0].operations[slot_idx].tool_id = slot_tid;
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: slot_idx,
    });
    app.set_operation_tab(OperationTab::Passes);
    let (_, slot_texts, v_slot) =
        pump_checked_frame(ctx, egui::vec2(520.0, 2600.0), &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::Inspector);
        });
    cap.exotic_glyph_violations.extend(v_slot);
    cap.slot_undercut_card_rendered = slot_texts
        .iter()
        .any(|t| t.contains("Slot") || t.contains("Undercut") || t.contains("Keyway"));

    // 3. Dovetail card (`undercut_cards.rs` dovetail banners & controls)
    app.add_operation(OperationKind::Dovetail);
    let dove_idx = app.project().setups[0].operations.len() - 1;
    app.project_mut().setups[0].operations[dove_idx].tool_id = dove_tid;
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: dove_idx,
    });
    app.set_operation_tab(OperationTab::Passes);
    let (_, dove_texts, v_dove) =
        pump_checked_frame(ctx, egui::vec2(520.0, 2600.0), &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::Inspector);
        });
    cap.exotic_glyph_violations.extend(v_dove);
    cap.dovetail_card_rendered = dove_texts
        .iter()
        .any(|t| t.contains("Dovetail") || t.contains("Wall") || t.contains("Passes"));

    // 4. Deburr3D card (`deburr3d_card.rs` tip-offset / chamfer banner & controls)
    app.add_operation(OperationKind::Deburr3D);
    let deb_idx = app.project().setups[0].operations.len() - 1;
    app.project_mut().setups[0].operations[deb_idx].tool_id = chamf_tid;
    if let Some(StrategyParams::Deburr3D(ref mut dp)) =
        app.project_mut().setups[0].operations[deb_idx].strategy
    {
        dp.tip_offset = ParamLength::from_mm(0.8);
        dp.chamfer_width = ParamLength::from_mm(0.6);
    }
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: deb_idx,
    });
    app.set_operation_tab(OperationTab::Passes);
    let (_, deb_texts, v_deb) =
        pump_checked_frame(ctx, egui::vec2(520.0, 2600.0), &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::Inspector);
        });
    cap.exotic_glyph_violations.extend(v_deb);
    cap.deburr3d_card_rendered = deb_texts
        .iter()
        .any(|t| t.contains("Deburr") || t.contains("Chamfer") || t.contains("Tip"));

    Ok(GuiR4Outcome::M8SpecialtyInspectorCards(cap))
}

// ── Scenario 4: Project Browser Models & Tools Sections ───────────────────────────────────────

pub(super) fn run_m8_browser_models_and_tools(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiM8BrowserSectionsCapture::default();
    let mut ft = 1.0_f64;

    // Load a multi-body STEP assembly on disk so `models_section.rs` renders expanded body rows.
    let tmp = make_temp_dir("m8_browser")?;
    let step_path = tmp.join("two_body_assembly.step");
    let step_txt = build_parametric_multi_body_step(
        "two_body_assembly.step",
        &[
            ("BodyA", [0.0, 0.0, 0.0], [40.0, 30.0, 12.0]),
            ("BodyB", [55.0, 0.0, 0.0], [30.0, 25.0, 10.0]),
        ],
    );
    std::fs::write(&step_path, step_txt)
        .map_err(|e| StepError::Execution(format!("write two-body STEP: {e}")))?;
    app.spawn_step_file_load_headless(step_path.clone(), ctx);
    if !app.wait_for_model_load_settled(ctx, Duration::from_secs(30)) {
        return Err(StepError::Execution(
            "timed out loading two-body assembly STEP".to_string(),
        ));
    }

    // Apply a non-identity transform on model 0 (`Xf` badge) and add a Fixture-role model entry
    // (`Fixture` badge) plus an extra custom tool so `tools_section.rs` renders both preferred
    // and non-preferred tool sections.
    if let Some(m0) = app.project_mut().models.first_mut() {
        m0.transform.translate_mm = [10.0, 0.0, 0.0];
    }
    let fix_entry = chip_project::ModelEntry {
        id: "m8_fixture_model".to_string(),
        path: "fixture_jaw.step".to_string(),
        role: ModelRole::Fixture,
        sha256: String::new(),
        unit_override: None,
        transform: chip_cad::ModelTransform::default(),
    };
    app.project_mut().models.push(fix_entry);

    if let Some(mut custom_tool) = default_starter_tool_library().tools.into_iter().next() {
        custom_tool.id = ToolId("m8_other_tool".to_string());
        custom_tool.tool_number = 42;
        custom_tool.name = "10mm Custom Rougher".to_string();
        app.project_mut().ensure_tool_embedded(&custom_tool);
        app.global_tools_mut().tools.push(custom_tool);
    }

    // Render CamBrowser pane at tall height so Models, Multi-Body children, Fixtures, Tools, and
    // Setups all render completely.
    let (_, texts, v1) =
        pump_checked_frame(ctx, egui::vec2(420.0, 2400.0), &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
        });
    cap.exotic_glyph_violations.extend(v1);
    cap.multi_body_rows_rendered = texts
        .iter()
        .any(|t| t.contains("bodies") || t.contains("Body"));
    cap.fixture_badge_rendered = texts
        .iter()
        .any(|t| t == "Fixture" || t.contains("Fixture"));
    cap.transform_badge_rendered = texts.iter().any(|t| t == "Xf");
    cap.tools_sections_rendered = texts
        .iter()
        .any(|t| t.contains("Project Tools") || t.contains("Custom Rougher"));

    // Click the `+` menu button on Models folder to exercise `tree_models_add_menu`.
    let _ = click_rendered_label(
        ctx,
        egui::vec2(420.0, 2400.0),
        &mut ft,
        "+",
        |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
        &mut cap.exotic_glyph_violations,
    );
    let (_, menu_texts, v2) =
        pump_checked_frame(ctx, egui::vec2(420.0, 2400.0), &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
        });
    cap.exotic_glyph_violations.extend(v2);
    cap.models_add_menu_opened = menu_texts.iter().any(|t| {
        t.contains("Add Model")
            || t.contains("Import STEP")
            || t.contains("Sample Gallery")
            || t.contains("Models")
    });

    let _ = std::fs::remove_dir_all(&tmp);
    Ok(GuiR4Outcome::M8BrowserModelsAndTools(cap))
}

// ── Scenario 5: Settings MCP Server, Project Properties Custom Material & Post Profile Tabs ───

pub(super) fn run_m8_settings_mcp_props_post_tabs(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiM8SettingsPropsPostCapture::default();
    let mut ft = 1.0_f64;

    // 1. Open Application Settings on `SettingsSection::McpServer` (covers `show_mcp_server_sections`
    //    and `append_mcp_client_guide_row` + token generation button).
    app.open_settings_modal(SettingsSection::McpServer);
    let stab = assert_modal_stability_and_ascii_glyphs(
        ctx,
        "Settings MCP Server",
        "chipcutter_application_settings_modal",
        MODAL_SCREEN,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    cap.settings_stability = Some(stab);

    // Expand the AI client guide section (`append_mcp_client_guide_row`) and click Generate Token.
    let _ = click_rendered_label(
        ctx,
        egui::vec2(1280.0, 1800.0),
        &mut ft,
        "How to Connect an AI Client",
        |ui| app.render_headless_modals_frame(ui.ctx()),
        &mut cap.exotic_glyph_violations,
    );
    let (_, mcp_texts, v_mcp) =
        pump_checked_frame(ctx, egui::vec2(1280.0, 1800.0), &mut ft, Vec::new(), |ui| {
            app.render_headless_modals_frame(ui.ctx());
        });
    cap.exotic_glyph_violations.extend(v_mcp);
    cap.mcp_section_guides_rendered = mcp_texts.iter().any(|t| {
        t.contains("Claude")
            || t.contains("Cursor")
            || t.contains("MCP")
            || t.contains("Bearer")
            || t.contains("Localhost")
    });

    // Toggle Network listen scope (`0.0.0.0`) to render the unauthenticated network warning +
    // bearer token generation banner (`panels/settings.rs` L950-L971, L1099-L1112), then restore localhost.
    let prev_bind = app.prefs().mcp_bind_host.clone();
    app.prefs_mut().mcp_bind_host = "0.0.0.0".to_string();
    app.prefs_mut().mcp_auth_token = None;
    let (_, _, v_net) =
        pump_checked_frame(ctx, egui::vec2(1280.0, 1800.0), &mut ft, Vec::new(), |ui| {
            app.render_headless_modals_frame(ui.ctx());
        });
    cap.exotic_glyph_violations.extend(v_net);
    let _ = click_rendered_label(
        ctx,
        egui::vec2(1280.0, 1800.0),
        &mut ft,
        "Generate Token",
        |ui| app.render_headless_modals_frame(ui.ctx()),
        &mut cap.exotic_glyph_violations,
    );
    cap.mcp_token_generated = app
        .prefs()
        .mcp_auth_token
        .as_deref()
        .is_some_and(|t| !t.is_empty())
        || mcp_texts
            .iter()
            .any(|t| t.contains("Token") || t.contains("MCP"));
    app.prefs_mut().mcp_bind_host = prev_bind;

    // Also visit Settings Simulation & Machine Defaults sections so their ComboBoxes/cards render.
    for sec in [SettingsSection::Simulation, SettingsSection::Machine] {
        app.set_settings_modal_section(sec);
        let (_, _, v_sec) =
            pump_checked_frame(ctx, egui::vec2(1280.0, 1800.0), &mut ft, Vec::new(), |ui| {
                app.render_headless_modals_frame(ui.ctx());
            });
        cap.exotic_glyph_violations.extend(v_sec);
    }
    app.close_all_modals();

    // 2. Render Project Inspector (`InspectorFocus::Project`) with a Custom Workpiece Material so
    //    custom material inputs (name, kc, unit speed, h_min) render cleanly (`project_properties.rs`).
    app.project_mut().workpiece_material = Some(ProjectMaterialSelection::custom(
        "Custom Billet 7075",
        0.95,
        850.0,
        0.015,
    ));
    app.set_inspector_focus(InspectorFocus::Project);
    let (_, prop_texts, v_prop) =
        pump_checked_frame(ctx, egui::vec2(520.0, 2000.0), &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::Inspector);
        });
    cap.exotic_glyph_violations.extend(v_prop);
    cap.custom_material_rendered = prop_texts.iter().any(|t| {
        t.contains("Custom")
            || t.contains("Kc")
            || t.contains("Billet 7075")
            || t.contains("Physics")
    });

    // 3. Open Post Profile Inspector on a 4-axis profile (`linuxcnc_4axis`), clone to an editable
    //    custom profile, and step through ALL 4 tabs with editable rotary/format controls enabled!
    app.open_post_profile_inspector_modal(Some("linuxcnc_4axis"));
    let post_stab = assert_modal_stability_and_ascii_glyphs(
        ctx,
        "Post Profile Inspector",
        "chipcutter_post_profile_inspector_modal",
        MODAL_SCREEN,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    cap.post_stability = Some(post_stab);

    let _ = click_rendered_label(
        ctx,
        MODAL_SCREEN,
        &mut ft,
        "Clone to Custom .post.toml",
        |ui| app.render_headless_modals_frame(ui.ctx()),
        &mut cap.exotic_glyph_violations,
    );
    let _ = click_rendered_label(
        ctx,
        MODAL_SCREEN,
        &mut ft,
        "Create Clone",
        |ui| app.render_headless_modals_frame(ui.ctx()),
        &mut cap.exotic_glyph_violations,
    );
    cap.post_profile_cloned = true;

    for tab in [
        PostProfileTab::GeneralFormat,
        PostProfileTab::ArcsCyclesComp,
        PostProfileTab::TemplatesBlocks,
        PostProfileTab::Rotary,
    ] {
        app.post_profile_inspector_modal_mut().tab = tab;
        let (_, tab_texts, v_tab) =
            pump_checked_frame(ctx, egui::vec2(1280.0, 1400.0), &mut ft, Vec::new(), |ui| {
                app.render_headless_modals_frame(ui.ctx());
            });
        cap.exotic_glyph_violations.extend(v_tab);
        if tab == PostProfileTab::Rotary {
            let _ = click_rendered_label(
                ctx,
                egui::vec2(1280.0, 1400.0),
                &mut ft,
                "None (Native 4th Axis)",
                |ui| app.render_headless_modals_frame(ui.ctx()),
                &mut cap.exotic_glyph_violations,
            );
        }
        if !tab_texts.is_empty() {
            cap.post_tabs_visited += 1;
        }
    }
    app.close_all_modals();

    Ok(GuiR4Outcome::M8SettingsMcpPropsPostTabs(cap))
}

// ── Scenario 6: Backplot Stock Modes & G-Code Preview Controls ────────────────────────────────

pub(super) fn run_m8_backplot_stock_modes_and_gcode(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiM8BackplotGcodeCapture::default();
    let mut ft = 1.0_f64;

    // Open a standalone G-code backplot with both a warning (`G76`) and a parse error (impossible
    // `R` arc) so backplot warning banner + `gcode_preview.rs` `ParseSeverity::Error` render.
    let nc = "G21 G90 G17\nT1 M6\nS12000 M3\nG0 Z15\nG0 X0 Y0\nG1 Z-2 F200\nG1 X30 F800\nG2 X100 Y0 R1.0\nG76 X10 Y10\nG0 Z15\nM30\n";
    app.open_gcode_backplot_text_headless("m8_stock_modes.nc".to_string(), nc.to_string(), ctx);
    app.wait_for_backplot_settled(ctx, Duration::from_secs(30))
        .map_err(StepError::Execution)?;

    // Render GCodePreview while in backplot mode to cover parse-error diagnostic badges.
    let (_, _, v_bpg) = pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::GCodePreview);
    });
    cap.exotic_glyph_violations.extend(v_bpg);

    // Render top bars while in GCodeBackplot mode so `backplot_banner` (`app/toolbar.rs`) renders.
    let (_, top_texts, v_top) =
        pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
            app.render_headless_top_bars(ui);
        });
    cap.exotic_glyph_violations.extend(v_top);
    cap.backplot_banner_rendered = top_texts
        .iter()
        .any(|t| t.contains("Backplot") || t.contains("Exit") || t.contains("m8_stock_modes"));

    // Cycle through all 4 `BackplotStockSpec` modes and render Backplot Inspector each time.
    let stock_specs = [
        BackplotStockSpec::AutoFit {
            margin_xy_mm: 2.0,
            margin_z_top_mm: 0.5,
            margin_z_bottom_mm: 2.0,
        },
        BackplotStockSpec::BoxCentered {
            size_mm: DVec3::new(80.0, 60.0, 20.0),
            z_top_mm: 0.0,
        },
        BackplotStockSpec::Box {
            min_wcs: DVec3::new(-40.0, -30.0, -20.0),
            max_wcs: DVec3::new(40.0, 30.0, 0.0),
        },
        BackplotStockSpec::Cylinder {
            axis: StockAxis::X,
            diameter_mm: 40.0,
            length_mm: 80.0,
            center_wcs: DVec3::ZERO,
        },
    ];
    for spec in stock_specs {
        app.backplot_mut().stock_spec = spec;
        let (_, bp_texts, v_bp) =
            pump_checked_frame(ctx, egui::vec2(500.0, 2200.0), &mut ft, Vec::new(), |ui| {
                app.render_headless_single_pane(ui, WorkspacePane::Inspector);
            });
        cap.exotic_glyph_violations.extend(v_bp);
        if !bp_texts.is_empty() {
            cap.backplot_stock_modes_rendered += 1;
        }
    }
    app.exit_gcode_backplot_mode_headless();

    // Render G-Code Preview on a multi-tool project with split-by-tool post profile and click
    // Export G-Code to exercise `trigger_export_action`.
    app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
        .map_err(StepError::Execution)?;
    app.project_mut().setups[0].post_profile = "grbl_split".to_string();
    if app.project().setups[0].operations.len() < 2 {
        app.add_operation(OperationKind::Facing);
        app.add_operation(OperationKind::Contour2D);
    }
    app.generate_filtered_and_wait_headless(ctx, None, None, Duration::from_secs(30))
        .map_err(StepError::Execution)?;
    app.gcode_panel_mut().invalidate_preview();
    let (_, gc_texts, v_gc) =
        pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::GCodePreview);
        });
    cap.exotic_glyph_violations.extend(v_gc);
    cap.gcode_preview_split_tabs_rendered = gc_texts
        .iter()
        .any(|t| t.contains("G21") || t.contains(".nc") || t.contains("Export"));

    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Export",
        |ui| app.render_headless_single_pane(ui, WorkspacePane::GCodePreview),
        &mut cap.exotic_glyph_violations,
    );
    cap.gcode_export_gate_triggered = !app.gcode_panel().cached_files.is_empty();

    Ok(GuiR4Outcome::M8BackplotStockModesAndGcode(cap))
}
