//! BDD steps for `behavior/gui/workspace_polish_and_status_bar.feature` (`M144`, Backlog 7.1 & 7.4).

use chip_gui::{
    app::{
        ChipCutterApp,
        status_bar::{STATUS_BAR_HEIGHT, StatusBarMcpPillState},
    },
    panels::{
        sample_thumbs::{SAMPLE_THUMB_HEIGHT, SAMPLE_THUMB_WIDTH},
        settings::SettingsSection,
        welcome_gallery::{
            SAMPLE_CATALOG, SAMPLE_GALLERY_WINDOW_ID, SampleCategory, show_sample_gallery_modal,
        },
    },
    theme::{AppTheme, apply_theme},
};
use egui::{Pos2, Rect};

use crate::{
    builders::gui_harness::{click_primary, find_text_rect_containing},
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

/// Recorded outcome of a single click on the bottom status bar MCP automation pill.
#[derive(Debug, Clone)]
pub struct StatusBarClickRecord {
    pub running_after: bool,
    pub bound_port_after: Option<u16>,
    pub mcp_pill_label_after: String,
    pub mcp_state_after: StatusBarMcpPillState,
    pub rendered_mcp_text_after: bool,
    pub settings_mcp_open_after: bool,
}

/// Scenario state for `behavior/gui/workspace_polish_and_status_bar.feature`.
#[derive(Debug, Default)]
pub struct WorkspacePolishCapture {
    pub frame_time: f64,
    pub gallery_settled_rect: Option<Rect>,
    pub gallery_observed_rects: Vec<(String, Rect)>,
    pub status_bar_heights: Vec<f32>,
    pub status_bar_clicks: Vec<StatusBarClickRecord>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given("an open desktop workspace", given_open_desktop_workspace);
    reg.given(
        "the local automation server is configured for local mode",
        given_mcp_configured_for_local_mode,
    );
    reg.given(
        "the local automation server is configured for network mode without an access token",
        given_mcp_configured_for_network_without_token,
    );

    reg.when(
        "I open the Sample Projects Gallery dialog",
        when_open_sample_projects_gallery,
    );
    reg.when(
        "I switch Sample Projects Gallery category filters",
        when_switch_sample_gallery_categories,
    );
    reg.when(
        "I filter the Sample Projects Gallery with a search query",
        when_filter_sample_gallery_with_search_query,
    );
    reg.when(
        "I clear the Sample Projects Gallery filter",
        when_clear_sample_gallery_filter,
    );
    reg.when(
        "I click the bottom status bar automation control",
        when_click_bottom_status_bar_mcp_control,
    );

    reg.then(
        "every built-in sample card displays a non-empty preview thumbnail",
        then_every_sample_card_has_preview_thumbnail,
    );
    reg.then(
        "the Sample Projects Gallery dialog maintains stable outer dimensions without layout drift",
        then_sample_gallery_maintains_stable_dimensions,
    );
    reg.then(
        "the local automation server starts and stops cleanly with matching status bar indicators",
        then_local_automation_server_starts_and_stops_cleanly,
    );
    reg.then(
        "the bottom status bar maintains a stable height and layout across active and idle states",
        then_bottom_status_bar_maintains_stable_height,
    );
    reg.then(
        "the local automation server remains stopped instead of listening unauthenticated on the network",
        then_local_automation_server_remains_stopped,
    );
    reg.then(
        "the desktop workspace opens the automation server settings panel so an access token can be configured",
        then_workspace_opens_mcp_settings_panel,
    );
}

fn step_gallery_frame(
    ctx: &egui::Context,
    app: &mut ChipCutterApp,
    cap: &mut WorkspacePolishCapture,
    label: &str,
) -> Result<Rect, StepError> {
    cap.frame_time += 0.016;
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 900.0))),
            time: Some(cap.frame_time),
            ..Default::default()
        },
        |ui| {
            let _ = show_sample_gallery_modal(ui.ctx(), app.sample_gallery_modal_state_mut());
        },
    );
    out.textures_delta.clear();
    let win_id = egui::Id::unique(SAMPLE_GALLERY_WINDOW_ID);
    let rect = ctx.memory(|m| m.area_rect(win_id)).ok_or_else(|| {
        StepError::Assertion(format!(
            "Sample Projects Gallery modal rect missing during step '{label}'"
        ))
    })?;
    Ok(rect)
}

fn step_status_bar_frame(
    ctx: &egui::Context,
    app: &mut ChipCutterApp,
    cap: &mut WorkspacePolishCapture,
    events: Vec<egui::Event>,
) -> (Vec<egui::epaint::ClippedShape>, f32) {
    cap.frame_time += 0.05;
    let mut central_bottom = 0.0_f32;
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 800.0))),
            time: Some(cap.frame_time),
            events,
            ..Default::default()
        },
        |ui| {
            app.draw_bottom_status_bar(ui);
            let resp = egui::CentralPanel::default().show(ui, |_ui| {});
            central_bottom = resp.response.rect.bottom();
        },
    );
    out.textures_delta.clear();
    let status_h = 800.0 - central_bottom;
    cap.status_bar_heights.push(status_h);
    (out.shapes, status_h)
}

fn given_open_desktop_workspace(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_open_desktop_workspace")?;
    let ctx = egui::Context::default();
    let theme = if world.rng.usize_range("workspace_theme_light", 0, 1) == 1 {
        AppTheme::Light
    } else {
        AppTheme::Dark
    };
    apply_theme(&ctx, theme);
    let app = ChipCutterApp::new_headless(&ctx);
    world.gui_state.app_ctx = Some(ctx);
    world.gui_state.app = Some(app);
    world.gui_state.workspace_polish = WorkspacePolishCapture {
        frame_time: 1.0,
        ..Default::default()
    };
    Ok(())
}

fn given_mcp_configured_for_local_mode(world: &mut BddWorld) -> Result<(), StepError> {
    let app =
        world.gui_state.app.as_mut().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;
    app.configure_mcp_prefs_headless("127.0.0.1", 0, None);
    Ok(())
}

fn given_mcp_configured_for_network_without_token(world: &mut BddWorld) -> Result<(), StepError> {
    let app =
        world.gui_state.app.as_mut().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;
    app.configure_mcp_prefs_headless("0.0.0.0", 0, None);
    Ok(())
}

fn when_open_sample_projects_gallery(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app =
        world.gui_state.app.as_mut().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;
    app.open_sample_gallery_modal();

    let mut settled = Rect::NOTHING;
    for idx in 0..3 {
        settled = step_gallery_frame(
            &ctx,
            app,
            &mut world.gui_state.workspace_polish,
            &format!("open_settle_{idx}"),
        )?;
    }
    world.gui_state.workspace_polish.gallery_settled_rect = Some(settled);
    Ok(())
}

fn when_switch_sample_gallery_categories(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app =
        world.gui_state.app.as_mut().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;

    for cat in SampleCategory::ALL {
        app.sample_gallery_modal_state_mut().category = cat;
        let label = format!("category:{:?}", cat);
        let rect = step_gallery_frame(&ctx, app, &mut world.gui_state.workspace_polish, &label)?;
        world
            .gui_state
            .workspace_polish
            .gallery_observed_rects
            .push((label, rect));
    }
    Ok(())
}

fn when_filter_sample_gallery_with_search_query(world: &mut BddWorld) -> Result<(), StepError> {
    let queries = ["rotary", "bracket", "dovetail", "svg", "stl"];
    let picked_query = queries[world
        .rng
        .usize_range("gallery_search_idx", 0, queries.len() - 1)];

    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app =
        world.gui_state.app.as_mut().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;

    for query in [picked_query, "zzzz_no_matching_sample"] {
        app.sample_gallery_modal_state_mut().category = SampleCategory::All;
        app.sample_gallery_modal_state_mut().search_query = query.to_string();
        let label = format!("search:{query}");
        let rect = step_gallery_frame(&ctx, app, &mut world.gui_state.workspace_polish, &label)?;
        world
            .gui_state
            .workspace_polish
            .gallery_observed_rects
            .push((label, rect));
    }
    Ok(())
}

fn when_clear_sample_gallery_filter(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app =
        world.gui_state.app.as_mut().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;

    app.sample_gallery_modal_state_mut().category = SampleCategory::All;
    app.sample_gallery_modal_state_mut().search_query.clear();
    let rect = step_gallery_frame(
        &ctx,
        app,
        &mut world.gui_state.workspace_polish,
        "clear_filter",
    )?;
    world
        .gui_state
        .workspace_polish
        .gallery_observed_rects
        .push(("clear_filter".to_string(), rect));
    Ok(())
}

fn when_click_bottom_status_bar_mcp_control(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app =
        world.gui_state.app.as_mut().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;

    let (shapes_before, _) =
        step_status_bar_frame(&ctx, app, &mut world.gui_state.workspace_polish, Vec::new());
    let pill_rect = find_text_rect_containing(&shapes_before, "MCP:").ok_or_else(|| {
        StepError::Assertion(
            "expected bottom status bar to render a clickable 'MCP:' automation control"
                .to_string(),
        )
    })?;

    let _ = step_status_bar_frame(
        &ctx,
        app,
        &mut world.gui_state.workspace_polish,
        click_primary(pill_rect.center()),
    );
    let (shapes_after, _) =
        step_status_bar_frame(&ctx, app, &mut world.gui_state.workspace_polish, Vec::new());

    let snap = app.status_bar_snapshot();
    let rendered_mcp_text_after =
        find_text_rect_containing(&shapes_after, &snap.mcp_pill_label).is_some();

    world
        .gui_state
        .workspace_polish
        .status_bar_clicks
        .push(StatusBarClickRecord {
            running_after: app.is_mcp_server_running(),
            bound_port_after: app.mcp_bound_addr().map(|a| a.port()),
            mcp_pill_label_after: snap.mcp_pill_label,
            mcp_state_after: snap.mcp_state,
            rendered_mcp_text_after,
            settings_mcp_open_after: app.is_settings_modal_open_on(SettingsSection::McpServer),
        });
    Ok(())
}

fn then_every_sample_card_has_preview_thumbnail(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app =
        world.gui_state.app.as_mut().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;

    let state = app.sample_gallery_modal_state_mut();
    if state.thumbs.decoded_count() == 0 {
        return Err(StepError::Assertion(
            "expected visible Sample Projects Gallery cards to decode thumbnails lazily on render"
                .to_string(),
        ));
    }

    for spec in SAMPLE_CATALOG {
        let tex = state.thumbs.ensure_decoded(&ctx, spec.id).ok_or_else(|| {
            StepError::Assertion(format!(
                "built-in sample '{}' failed to decode a non-empty preview thumbnail",
                spec.id.cli_slug()
            ))
        })?;
        let [w, h] = tex.size();
        if w != SAMPLE_THUMB_WIDTH as usize || h != SAMPLE_THUMB_HEIGHT as usize {
            return Err(StepError::Assertion(format!(
                "sample '{}' thumbnail dimensions {w}x{h} != expected {}x{}",
                spec.id.cli_slug(),
                SAMPLE_THUMB_WIDTH,
                SAMPLE_THUMB_HEIGHT
            )));
        }
    }
    Ok(())
}

fn then_sample_gallery_maintains_stable_dimensions(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = &world.gui_state.workspace_polish;
    let base = cap.gallery_settled_rect.ok_or_else(|| {
        StepError::Assertion("missing settled Sample Projects Gallery rect".to_string())
    })?;
    if cap.gallery_observed_rects.is_empty() {
        return Err(StepError::Assertion(
            "no post-filter Sample Projects Gallery rects were recorded".to_string(),
        ));
    }
    for (label, rect) in &cap.gallery_observed_rects {
        let dw = (rect.width() - base.width()).abs();
        let dh = (rect.height() - base.height()).abs();
        if dw > 1.0 || dh > 1.0 {
            return Err(StepError::Assertion(format!(
                "Sample Projects Gallery drifted during '{label}': dw={dw:.2} px, dh={dh:.2} px ({:.1}x{:.1} vs settled {:.1}x{:.1})",
                rect.width(),
                rect.height(),
                base.width(),
                base.height()
            )));
        }
    }
    Ok(())
}

fn then_local_automation_server_starts_and_stops_cleanly(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let clicks = &world.gui_state.workspace_polish.status_bar_clicks;
    if clicks.len() < 2 {
        return Err(StepError::Assertion(format!(
            "expected at least 2 status bar MCP toggle clicks, recorded {}",
            clicks.len()
        )));
    }
    let first = &clicks[0];
    let second = &clicks[1];

    if !first.running_after {
        return Err(StepError::Assertion(format!(
            "first status bar click in local mode must start MCP server (got {first:?})"
        )));
    }
    let port = first.bound_port_after.ok_or_else(|| {
        StepError::Assertion("started MCP server must expose a bound local port".to_string())
    })?;
    let expected_on = format!("MCP: 127.0.0.1:{port}");
    if !matches!(
        first.mcp_state_after,
        StatusBarMcpPillState::RunningLoopback { port: p, .. } if p == port
    ) || first.mcp_pill_label_after != expected_on
        || !first.rendered_mcp_text_after
    {
        return Err(StepError::Assertion(format!(
            "started MCP server indicator mismatch (expected '{expected_on}'): {first:?}"
        )));
    }

    if second.running_after
        || second.mcp_state_after != StatusBarMcpPillState::Off
        || second.mcp_pill_label_after != "MCP: Off"
        || !second.rendered_mcp_text_after
    {
        return Err(StepError::Assertion(format!(
            "second status bar click must stop MCP server cleanly and show 'MCP: Off': {second:?}"
        )));
    }
    Ok(())
}

fn then_bottom_status_bar_maintains_stable_height(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app =
        world.gui_state.app.as_mut().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;

    // Also exercise dirty/unsaved project state on the status bar to confirm height stability.
    app.record_project_rename_edit("Rename Project", "Status Bar Stability Job".to_string());
    let _ = step_status_bar_frame(&ctx, app, &mut world.gui_state.workspace_polish, Vec::new());

    let heights = &world.gui_state.workspace_polish.status_bar_heights;
    if heights.len() < 3 {
        return Err(StepError::Assertion(format!(
            "expected >= 3 rendered status bar frames, got {}",
            heights.len()
        )));
    }
    let base = heights[1];
    if (base - STATUS_BAR_HEIGHT).abs() > 2.0 {
        return Err(StepError::Assertion(format!(
            "bottom status bar baseline height {base:.2} px diverged from expected {STATUS_BAR_HEIGHT:.2} px"
        )));
    }
    for (idx, &h) in heights.iter().enumerate().skip(1) {
        let dh = (h - base).abs();
        if dh > 1.0 {
            return Err(StepError::Assertion(format!(
                "bottom status bar height drifted on frame {idx}: dh={dh:.2} px ({h:.2} vs {base:.2})"
            )));
        }
    }
    Ok(())
}

fn then_local_automation_server_remains_stopped(world: &mut BddWorld) -> Result<(), StepError> {
    let app =
        world.gui_state.app.as_ref().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;
    let last = world
        .gui_state
        .workspace_polish
        .status_bar_clicks
        .last()
        .ok_or_else(|| StepError::Assertion("missing status bar click observation".to_string()))?;
    if app.is_mcp_server_running()
        || last.running_after
        || last.mcp_state_after != StatusBarMcpPillState::Off
    {
        return Err(StepError::Assertion(format!(
            "automation server must remain stopped when network mode lacks an access token: {last:?}"
        )));
    }
    Ok(())
}

fn then_workspace_opens_mcp_settings_panel(world: &mut BddWorld) -> Result<(), StepError> {
    let app =
        world.gui_state.app.as_ref().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;
    if !app.is_settings_modal_open_on(SettingsSection::McpServer) {
        return Err(StepError::Assertion(
            "expected desktop workspace to open Application Settings directly to MCP Server section"
                .to_string(),
        ));
    }
    Ok(())
}
