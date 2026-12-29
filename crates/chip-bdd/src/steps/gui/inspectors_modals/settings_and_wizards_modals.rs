//! Application Settings, Project Properties, Workholding Wizards, and Mesh/Vector Import modal BDD steps.

use chip_fixtures::{sample_badge_logo_svg, sample_sculpted_dome_stl_bytes};
use chip_gui::{panels::settings::SettingsSection, theme::AppTheme};
use chip_math::DisplayUnit;
use chip_project::{
    FixturePlateWorkflowConfig, FlipJigConfig, SoftJawConfig, create_private_temp_extract_dir,
};
use chip_tools::ProjectMaterialSelection;

use super::{
    MODAL_STABILITY_FRAMES, SettingsAndPropsCapture, WIN_FIXTURE_PLATE_WIZARD, WIN_FLIP_JIG_WIZARD,
    WIN_MESH_IMPORT, WIN_PROJECT_PROPERTIES, WIN_SETTINGS, WIN_SOFT_JAW_WIZARD, WIN_VECTOR_IMPORT,
    WizardsAndImportsCapture, next_frame_time, require_app_and_ctx,
};
use crate::{
    builders::gui_harness::{
        assert_modal_stability_and_ascii_glyphs, click_primary, find_text_rect,
        find_text_rect_near_row, pump_panel_and_assert_ascii_glyphs, pump_ui_frame,
        verify_modal_stability_report,
    },
    registry::StepError,
    steps::params::{ImportDialogFormatParam, WorkholdingWizardKind},
    template::StepArgs,
    world::BddWorld,
};

// ── Settings & Project Properties Modals ─────────────────────────────────────────────

pub(super) fn when_configure_application_settings_dialog(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("when_configure_application_settings_dialog")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.close_all_modals();
    app.open_settings_modal(SettingsSection::General);

    let screen = egui::vec2(1280.0, 900.0);
    let stability = assert_modal_stability_and_ascii_glyphs(
        &ctx,
        "settings",
        WIN_SETTINGS,
        screen,
        &mut ft,
        MODAL_STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;

    let mut rendered_sections = Vec::new();
    let mut mcp_controls_rendered = false;
    for section in SettingsSection::ALL {
        app.set_settings_modal_section(section);
        let texts = pump_panel_and_assert_ascii_glyphs(
            &ctx,
            &format!("settings_section_{section:?}"),
            screen,
            &mut ft,
            2,
            |ui| app.render_headless_modals_frame(ui.ctx()),
        )?;
        if section == SettingsSection::McpServer {
            mcp_controls_rendered = texts.iter().any(|t| t.contains("MCP"));
        }
        rendered_sections.push(section);
    }

    // Switch back to General section and drive theme, display units, and startup checkbox via UI!
    app.set_settings_modal_section(SettingsSection::General);
    app.set_theme(&ctx, AppTheme::Light);
    let was_light = app.active_theme() == AppTheme::Light;
    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "settings_light_theme",
        screen,
        &mut ft,
        2,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    app.set_theme(&ctx, AppTheme::Dark);
    let theme_switched_both_ways = was_light && app.active_theme() == AppTheme::Dark;

    let orig_units = app.display_unit();
    let (next_units, unit_label) = match orig_units {
        DisplayUnit::Millimeter => (DisplayUnit::Inch, "Inches (in)"),
        DisplayUnit::Inch => (DisplayUnit::Millimeter, "Millimeters (mm)"),
    };
    ft += 0.05;
    let gen_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    let proj_units_lbl = find_text_rect(&gen_shapes, "Current Project Units").ok_or_else(|| {
        StepError::Assertion("Settings modal missing 'Current Project Units' row".to_string())
    })?;
    let unit_btn = find_text_rect_near_row(
        &gen_shapes,
        unit_label,
        proj_units_lbl.center().y,
        proj_units_lbl.right(),
        16.0,
    )
    .ok_or_else(|| {
        StepError::Assertion(format!(
            "Settings modal missing '{unit_label}' selector on 'Current Project Units' row"
        ))
    })?;
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, click_primary(unit_btn.center()), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    let display_units_switched = app.display_unit() == next_units;

    let before_default_units = app.prefs().default_units;
    let next_default_units = if before_default_units == DisplayUnit::Millimeter {
        DisplayUnit::Inch
    } else {
        DisplayUnit::Millimeter
    };
    let next_default_label = match next_default_units {
        DisplayUnit::Millimeter => "Millimeters (mm)",
        DisplayUnit::Inch => "Inches (in)",
    };
    ft += 0.05;
    let pref_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    let default_units_lbl =
        find_text_rect(&pref_shapes, "Default for New Projects").ok_or_else(|| {
            StepError::Assertion(
                "Settings modal missing 'Default for New Projects' row".to_string(),
            )
        })?;
    let default_unit_btn = find_text_rect_near_row(
        &pref_shapes,
        next_default_label,
        default_units_lbl.center().y,
        default_units_lbl.right(),
        16.0,
    )
    .ok_or_else(|| {
        StepError::Assertion(format!(
            "Settings modal missing '{next_default_label}' selector on 'Default for New Projects' row"
        ))
    })?;
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        screen,
        ft,
        click_primary(default_unit_btn.center()),
        |ui| {
            app.render_headless_modals_frame(ui.ctx());
        },
    );
    let prefs_toggled = app.prefs().default_units != before_default_units;
    app.close_all_modals();

    world.gui_state.inspectors_modals.frame_time = ft;
    let cap = world
        .gui_state
        .inspectors_modals
        .settings_project_props
        .get_or_insert(SettingsAndPropsCapture {
            settings_stability: None,
            project_props_stability: None,
            rendered_settings_sections: Vec::new(),
            theme_switched_both_ways: false,
            display_units_switched: false,
            prefs_toggled: false,
            mcp_controls_rendered: false,
            project_name_updated: false,
            project_material_updated: false,
        });
    cap.settings_stability = Some(stability);
    cap.rendered_settings_sections = rendered_sections;
    cap.theme_switched_both_ways = theme_switched_both_ways;
    cap.display_units_switched = display_units_switched;
    cap.prefs_toggled = prefs_toggled;
    cap.mcp_controls_rendered = mcp_controls_rendered;
    Ok(())
}

pub(super) fn when_update_project_properties_dialog(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_update_project_properties_dialog")?;
    let ctx = require_app_and_ctx(world)?;
    let suffix = world.rng.u32_range("p44m6_proj_prop_suffix", 100, 999);
    let mut ft = next_frame_time(world);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.close_all_modals();
    app.open_project_properties_modal();

    let stability = assert_modal_stability_and_ascii_glyphs(
        &ctx,
        "project-properties",
        WIN_PROJECT_PROPERTIES,
        egui::vec2(1280.0, 900.0),
        &mut ft,
        MODAL_STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;

    let desired_name = format!("Precision Housing {suffix}");
    let desired_mat_id = chip_tools::builtin_workpiece_materials()
        .into_iter()
        .find(|m| m.id.contains("304") || m.id.contains("6061"))
        .map(|m| m.id);
    let desired_mat_sel = desired_mat_id
        .clone()
        .map(|material_id| ProjectMaterialSelection {
            material_id,
            custom_name: None,
            custom_specific_cutting_energy: None,
            custom_specific_cutting_force: None,
            custom_min_chip_thickness_mm: None,
        });
    app.apply_project_properties(
        chip_gui::panels::project_properties::ProjectPropertiesActions {
            rename_project: Some(desired_name.clone()),
            workpiece_material_changed: desired_mat_sel,
            ..Default::default()
        },
    );
    let project_name_updated = app.project().project_name == desired_name;
    let project_material_updated = desired_mat_id.is_some_and(|id| {
        app.project()
            .workpiece_material
            .as_ref()
            .is_some_and(|m| m.material_id == id)
    });
    app.close_all_modals();

    world.gui_state.inspectors_modals.frame_time = ft;
    let cap = world
        .gui_state
        .inspectors_modals
        .settings_project_props
        .get_or_insert(SettingsAndPropsCapture {
            settings_stability: None,
            project_props_stability: None,
            rendered_settings_sections: Vec::new(),
            theme_switched_both_ways: false,
            display_units_switched: false,
            prefs_toggled: false,
            mcp_controls_rendered: false,
            project_name_updated: false,
            project_material_updated: false,
        });
    cap.project_props_stability = Some(stability);
    cap.project_name_updated = project_name_updated;
    cap.project_material_updated = project_material_updated;
    Ok(())
}

/// Pure read-only verifier for Application Settings 10-frame modal stability and all sections.
pub fn verify_settings_modal_stability(cap: &SettingsAndPropsCapture) -> Result<(), StepError> {
    let s_stab = cap
        .settings_stability
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing settings stability report".to_string()))?;
    verify_modal_stability_report("settings", s_stab)?;
    for sec in SettingsSection::ALL {
        if !cap.rendered_settings_sections.contains(&sec) {
            return Err(StepError::Assertion(format!(
                "Settings modal missed section {sec:?}"
            )));
        }
    }
    Ok(())
}

/// Pure read-only verifier for Application Settings theme, display units, and startup prefs.
pub fn verify_settings_theme_and_units(cap: &SettingsAndPropsCapture) -> Result<(), StepError> {
    if !cap.theme_switched_both_ways || !cap.display_units_switched || !cap.prefs_toggled {
        return Err(StepError::Assertion(format!(
            "Application Settings theme/units/prefs incomplete: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Application Settings MCP controls rendering.
pub fn verify_settings_mcp_controls(cap: &SettingsAndPropsCapture) -> Result<(), StepError> {
    if !cap.mcp_controls_rendered {
        return Err(StepError::Assertion(format!(
            "Application Settings MCP controls did not render: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Application Settings dialog.
#[cfg(test)]
pub fn verify_settings_modal_only(cap: &SettingsAndPropsCapture) -> Result<(), StepError> {
    verify_settings_modal_stability(cap)?;
    verify_settings_theme_and_units(cap)?;
    verify_settings_mcp_controls(cap)
}

/// Pure read-only verifier for Project Properties 10-frame modal stability.
pub fn verify_project_properties_stability(cap: &SettingsAndPropsCapture) -> Result<(), StepError> {
    let p_stab = cap.project_props_stability.as_ref().ok_or_else(|| {
        StepError::Assertion("missing project properties stability report".to_string())
    })?;
    verify_modal_stability_report("project-properties", p_stab)
}

/// Pure read-only verifier for Project Properties name and material persistence.
pub fn verify_project_properties_saved(cap: &SettingsAndPropsCapture) -> Result<(), StepError> {
    if !cap.project_name_updated || !cap.project_material_updated {
        return Err(StepError::Assertion(format!(
            "Project Properties workflow incomplete: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Project Properties dialog.
#[cfg(test)]
pub fn verify_project_properties_modal_only(
    cap: &SettingsAndPropsCapture,
) -> Result<(), StepError> {
    verify_project_properties_stability(cap)?;
    verify_project_properties_saved(cap)
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_settings_and_props_capture(cap: &SettingsAndPropsCapture) -> Result<(), StepError> {
    verify_settings_modal_only(cap)?;
    verify_project_properties_modal_only(cap)
}

fn require_settings_props_cap(world: &BddWorld) -> Result<&SettingsAndPropsCapture, StepError> {
    world
        .gui_state
        .inspectors_modals
        .settings_project_props
        .as_ref()
        .ok_or_else(|| StepError::MissingState("settings_project_props".to_string()))
}

pub(super) fn then_verify_settings_modal_stability(world: &mut BddWorld) -> Result<(), StepError> {
    verify_settings_modal_stability(require_settings_props_cap(world)?)
}

pub(super) fn then_verify_settings_theme_and_units(world: &mut BddWorld) -> Result<(), StepError> {
    verify_settings_theme_and_units(require_settings_props_cap(world)?)
}

pub(super) fn then_verify_settings_mcp_controls(world: &mut BddWorld) -> Result<(), StepError> {
    verify_settings_mcp_controls(require_settings_props_cap(world)?)
}

pub(super) fn then_verify_project_properties_stability(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    verify_project_properties_stability(require_settings_props_cap(world)?)
}

pub(super) fn then_verify_project_properties_saved(world: &mut BddWorld) -> Result<(), StepError> {
    verify_project_properties_saved(require_settings_props_cap(world)?)
}

// ── Workholding Wizards & Mesh/Vector Import Modals ──────────────────────────────────

fn ensure_wizards_capture(world: &mut BddWorld) -> &mut WizardsAndImportsCapture {
    world
        .gui_state
        .inspectors_modals
        .wizards_and_imports
        .get_or_insert(WizardsAndImportsCapture {
            flip_jig_stability: None,
            fixture_plate_stability: None,
            soft_jaw_stability: None,
            mesh_import_stability: None,
            vector_import_stability: None,
            flip_jig_applied: false,
            fixture_plate_applied: false,
            soft_jaw_applied: false,
            mesh_invalid_rejected: false,
            mesh_valid_imported: false,
            vector_invalid_rejected: false,
            vector_valid_imported: false,
        })
}

pub(super) fn when_run_single_workholding_wizard(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    world.require_gui("when_run_single_workholding_wizard")?;
    let wizard: WorkholdingWizardKind = args.param("wizard")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.close_all_modals();

    match wizard {
        WorkholdingWizardKind::FlipJig => {
            app.open_flip_jig_wizard_modal(0);
            let stability = assert_modal_stability_and_ascii_glyphs(
                &ctx,
                "flip-jig-wizard",
                WIN_FLIP_JIG_WIZARD,
                egui::vec2(1280.0, 900.0),
                &mut ft,
                MODAL_STABILITY_FRAMES,
                |ui| app.render_headless_modals_frame(ui.ctx()),
            )?;
            app.close_all_modals();
            let setups_before = app.project().setups.len();
            let plan = app
                .run_flip_jig_wizard_headless(FlipJigConfig::default())
                .map_err(StepError::Execution)?;
            let applied = app.project().setups.len() > setups_before
                && !plan.pin_centers_setup1_wcs.is_empty();
            world.gui_state.inspectors_modals.frame_time = ft;
            let cap = ensure_wizards_capture(world);
            cap.flip_jig_stability = Some(stability);
            cap.flip_jig_applied = applied;
        }
        WorkholdingWizardKind::FixturePlate => {
            app.open_fixture_plate_wizard_modal(0);
            let stability = assert_modal_stability_and_ascii_glyphs(
                &ctx,
                "fixture-plate-wizard",
                WIN_FIXTURE_PLATE_WIZARD,
                egui::vec2(1280.0, 900.0),
                &mut ft,
                MODAL_STABILITY_FRAMES,
                |ui| app.render_headless_modals_frame(ui.ctx()),
            )?;
            app.close_all_modals();
            let rep = app
                .run_fixture_plate_wizard_headless(FixturePlateWorkflowConfig::default())
                .map_err(StepError::Execution)?;
            let applied = !rep.pin_sketch_id.is_empty()
                && app.project().setups[rep.setup1_idx]
                    .fixtures
                    .iter()
                    .any(|f| matches!(f.kind, chip_cam::FixtureKind::FixturePlate { .. }));
            world.gui_state.inspectors_modals.frame_time = ft;
            let cap = ensure_wizards_capture(world);
            cap.fixture_plate_stability = Some(stability);
            cap.fixture_plate_applied = applied;
        }
        WorkholdingWizardKind::SoftJaw => {
            app.open_soft_jaw_wizard_modal(0);
            let stability = assert_modal_stability_and_ascii_glyphs(
                &ctx,
                "soft-jaw-wizard",
                WIN_SOFT_JAW_WIZARD,
                egui::vec2(1280.0, 900.0),
                &mut ft,
                MODAL_STABILITY_FRAMES,
                |ui| app.render_headless_modals_frame(ui.ctx()),
            )?;
            app.close_all_modals();
            let jaw_plan = app
                .run_soft_jaw_wizard_headless(SoftJawConfig::default())
                .map_err(StepError::Execution)?;
            let applied = jaw_plan.jaw_width_mm > 0.0 && jaw_plan.jaw_height_mm > 0.0;
            world.gui_state.inspectors_modals.frame_time = ft;
            let cap = ensure_wizards_capture(world);
            cap.soft_jaw_stability = Some(stability);
            cap.soft_jaw_applied = applied;
        }
    }
    Ok(())
}

pub(super) fn when_open_import_dialog_corrupt(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    world.require_gui("when_open_import_dialog_corrupt")?;
    let fmt: ImportDialogFormatParam = args.param("fmt")?;
    let fmt2: ImportDialogFormatParam = args.param("fmt2")?;
    if fmt != fmt2 {
        return Err(StepError::Assertion(format!(
            "mismatched import format params: {fmt:?} != {fmt2:?}"
        )));
    }
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let tmp_dir = create_private_temp_extract_dir("p48_m5_corrupt_import")
        .map_err(|e| StepError::Execution(format!("temp dir: {e}")))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.close_all_modals();

    match fmt {
        ImportDialogFormatParam::Mesh => {
            let bad_stl = tmp_dir.join("corrupt.stl");
            std::fs::write(&bad_stl, b"not_a_valid_stl_payload")
                .map_err(|e| StepError::Execution(format!("write bad stl: {e}")))?;
            app.open_mesh_import_modal(Some(bad_stl.clone()));
            let bad_texts = pump_panel_and_assert_ascii_glyphs(
                &ctx,
                "mesh_import_invalid",
                egui::vec2(1280.0, 900.0),
                &mut ft,
                2,
                |ui| app.render_headless_modals_frame(ui.ctx()),
            )?;
            let rejected = bad_texts.iter().any(|t| {
                let low = t.to_ascii_lowercase();
                low.contains("error")
                    || low.contains("failed")
                    || low.contains("invalid")
                    || low.contains("empty")
            }) || app.import_mesh_headless(&bad_stl, None).is_err();
            app.close_all_modals();
            let _ = std::fs::remove_dir_all(&tmp_dir);
            world.gui_state.inspectors_modals.frame_time = ft;
            ensure_wizards_capture(world).mesh_invalid_rejected = rejected;
        }
        ImportDialogFormatParam::Vector => {
            let bad_svg = tmp_dir.join("broken.svg");
            std::fs::write(&bad_svg, b"<svg><broken")
                .map_err(|e| StepError::Execution(format!("write bad svg: {e}")))?;
            app.open_vector_import_modal(Some(bad_svg.clone()));
            let bad_texts = pump_panel_and_assert_ascii_glyphs(
                &ctx,
                "vector_import_invalid",
                egui::vec2(1280.0, 900.0),
                &mut ft,
                2,
                |ui| app.render_headless_modals_frame(ui.ctx()),
            )?;
            let rejected = bad_texts.iter().any(|t| {
                let low = t.to_ascii_lowercase();
                low.contains("error")
                    || low.contains("failed")
                    || low.contains("parse")
                    || low.contains("xml")
            }) || app
                .import_svg_headless(b"<svg><broken", chip_sketch::SvgImportOptions::default())
                .is_err();
            app.close_all_modals();
            let _ = std::fs::remove_dir_all(&tmp_dir);
            world.gui_state.inspectors_modals.frame_time = ft;
            ensure_wizards_capture(world).vector_invalid_rejected = rejected;
        }
    }
    Ok(())
}

pub(super) fn when_open_import_dialog_valid(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    world.require_gui("when_open_import_dialog_valid")?;
    let fmt: ImportDialogFormatParam = args.param("fmt")?;
    let fmt2: ImportDialogFormatParam = args.param("fmt2")?;
    if fmt != fmt2 {
        return Err(StepError::Assertion(format!(
            "mismatched import format params: {fmt:?} != {fmt2:?}"
        )));
    }
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let tmp_dir = create_private_temp_extract_dir("p48_m5_valid_import")
        .map_err(|e| StepError::Execution(format!("temp dir: {e}")))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.close_all_modals();

    match fmt {
        ImportDialogFormatParam::Mesh => {
            let good_stl = tmp_dir.join("dome.stl");
            std::fs::write(&good_stl, sample_sculpted_dome_stl_bytes())
                .map_err(|e| StepError::Execution(format!("write good stl: {e}")))?;
            app.open_mesh_import_modal(Some(good_stl.clone()));
            let stability = assert_modal_stability_and_ascii_glyphs(
                &ctx,
                "mesh-import",
                WIN_MESH_IMPORT,
                egui::vec2(1280.0, 900.0),
                &mut ft,
                MODAL_STABILITY_FRAMES,
                |ui| app.render_headless_modals_frame(ui.ctx()),
            )?;
            app.close_all_modals();
            let imported = app.import_mesh_headless(&good_stl, None).is_ok();
            let _ = std::fs::remove_dir_all(&tmp_dir);
            world.gui_state.inspectors_modals.frame_time = ft;
            let cap = ensure_wizards_capture(world);
            cap.mesh_import_stability = Some(stability);
            cap.mesh_valid_imported = imported;
        }
        ImportDialogFormatParam::Vector => {
            let good_svg = tmp_dir.join("badge.svg");
            std::fs::write(&good_svg, sample_badge_logo_svg())
                .map_err(|e| StepError::Execution(format!("write good svg: {e}")))?;
            app.open_vector_import_modal(Some(good_svg.clone()));
            let stability = assert_modal_stability_and_ascii_glyphs(
                &ctx,
                "vector-import",
                WIN_VECTOR_IMPORT,
                egui::vec2(1280.0, 900.0),
                &mut ft,
                MODAL_STABILITY_FRAMES,
                |ui| app.render_headless_modals_frame(ui.ctx()),
            )?;
            app.close_all_modals();
            let sketches_before = app.project().sketches.len();
            let imported = app
                .import_svg_headless(
                    sample_badge_logo_svg().as_bytes(),
                    chip_sketch::SvgImportOptions::default(),
                )
                .is_ok()
                && app.project().sketches.len() > sketches_before;
            let _ = std::fs::remove_dir_all(&tmp_dir);
            world.gui_state.inspectors_modals.frame_time = ft;
            let cap = ensure_wizards_capture(world);
            cap.vector_import_stability = Some(stability);
            cap.vector_valid_imported = imported;
        }
    }
    Ok(())
}

/// Pure read-only verifier for a single workholding wizard modal.
pub fn verify_single_workholding_wizard(
    cap: &WizardsAndImportsCapture,
    wizard: WorkholdingWizardKind,
) -> Result<(), StepError> {
    let (name, stab, applied) = match wizard {
        WorkholdingWizardKind::FlipJig => (
            "flip-jig-wizard",
            &cap.flip_jig_stability,
            cap.flip_jig_applied,
        ),
        WorkholdingWizardKind::FixturePlate => (
            "fixture-plate-wizard",
            &cap.fixture_plate_stability,
            cap.fixture_plate_applied,
        ),
        WorkholdingWizardKind::SoftJaw => (
            "soft-jaw-wizard",
            &cap.soft_jaw_stability,
            cap.soft_jaw_applied,
        ),
    };
    let rep = stab
        .as_ref()
        .ok_or_else(|| StepError::Assertion(format!("missing stability report for '{name}'")))?;
    verify_modal_stability_report(name, rep)?;
    if !applied {
        return Err(StepError::Assertion(format!(
            "workholding wizard '{name}' failed to apply: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for corrupt import rejection.
pub fn verify_import_dialog_corrupt(
    cap: &WizardsAndImportsCapture,
    fmt: ImportDialogFormatParam,
) -> Result<(), StepError> {
    let rejected = match fmt {
        ImportDialogFormatParam::Mesh => cap.mesh_invalid_rejected,
        ImportDialogFormatParam::Vector => cap.vector_invalid_rejected,
    };
    if !rejected {
        return Err(StepError::Assertion(format!(
            "{fmt:?} import dialog did not reject corrupt payload: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for valid import stability & success.
pub fn verify_import_dialog_valid(
    cap: &WizardsAndImportsCapture,
    fmt: ImportDialogFormatParam,
) -> Result<(), StepError> {
    let (name, stab, imported) = match fmt {
        ImportDialogFormatParam::Mesh => (
            "mesh-import",
            &cap.mesh_import_stability,
            cap.mesh_valid_imported,
        ),
        ImportDialogFormatParam::Vector => (
            "vector-import",
            &cap.vector_import_stability,
            cap.vector_valid_imported,
        ),
    };
    let rep = stab
        .as_ref()
        .ok_or_else(|| StepError::Assertion(format!("missing stability report for '{name}'")))?;
    verify_modal_stability_report(name, rep)?;
    if !imported {
        return Err(StepError::Assertion(format!(
            "{fmt:?} import dialog did not import valid payload: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_wizards_and_imports_capture(cap: &WizardsAndImportsCapture) -> Result<(), StepError> {
    for wiz in [
        WorkholdingWizardKind::FlipJig,
        WorkholdingWizardKind::FixturePlate,
        WorkholdingWizardKind::SoftJaw,
    ] {
        verify_single_workholding_wizard(cap, wiz)?;
    }
    for fmt in [
        ImportDialogFormatParam::Mesh,
        ImportDialogFormatParam::Vector,
    ] {
        verify_import_dialog_corrupt(cap, fmt)?;
        verify_import_dialog_valid(cap, fmt)?;
    }
    Ok(())
}

pub(super) fn then_verify_single_workholding_wizard(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let wizard: WorkholdingWizardKind = args.param("wizard")?;
    let expected: WorkholdingWizardKind = args.param("expected")?;
    if wizard != expected {
        return Err(StepError::Assertion(format!(
            "mismatched WorkholdingWizardKind: {wizard:?} != {expected:?}"
        )));
    }
    let cap = world
        .gui_state
        .inspectors_modals
        .wizards_and_imports
        .as_ref()
        .ok_or_else(|| StepError::MissingState("wizards_and_imports".to_string()))?;
    verify_single_workholding_wizard(cap, wizard)
}

pub(super) fn then_verify_import_dialog_corrupt(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let fmt: ImportDialogFormatParam = args.param("fmt")?;
    let fmt2: ImportDialogFormatParam = args.param("fmt2")?;
    if fmt != fmt2 {
        return Err(StepError::Assertion(format!(
            "mismatched ImportDialogFormatParam: {fmt:?} != {fmt2:?}"
        )));
    }
    let cap = world
        .gui_state
        .inspectors_modals
        .wizards_and_imports
        .as_ref()
        .ok_or_else(|| StepError::MissingState("wizards_and_imports".to_string()))?;
    verify_import_dialog_corrupt(cap, fmt)
}

pub(super) fn then_verify_import_dialog_valid(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let fmt: ImportDialogFormatParam = args.param("fmt")?;
    let fmt2: ImportDialogFormatParam = args.param("fmt2")?;
    if fmt != fmt2 {
        return Err(StepError::Assertion(format!(
            "mismatched ImportDialogFormatParam: {fmt:?} != {fmt2:?}"
        )));
    }
    let cap = world
        .gui_state
        .inspectors_modals
        .wizards_and_imports
        .as_ref()
        .ok_or_else(|| StepError::MissingState("wizards_and_imports".to_string()))?;
    verify_import_dialog_valid(cap, fmt)
}
