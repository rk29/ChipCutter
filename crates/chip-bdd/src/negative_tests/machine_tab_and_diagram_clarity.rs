//! Deterministic negative-assertion unit tests for all `Then` verifiers in
//! `crates/chip-bdd/src/steps/gui/machine_tab_and_diagram_clarity.rs` (`p64-m6`).

use std::path::PathBuf;

use chip_gui::app::TabKind;

use crate::steps::{
    gui::{
        machine_post_editor_tabs::MachinePostTabsCapture,
        machine_tab_and_diagram_clarity::{
            MachineTabAndDiagramClarityCapture, verify_active_tab_matches_menu_target,
            verify_active_tab_matches_setup_machine, verify_affected_setups_machine_assignment,
            verify_apply_modal_lists_setups_within_drift, verify_chamfer_bevel_angle,
            verify_cut_engagement_diagram_stability, verify_diagram_zero_missing_glyphs,
            verify_finish_pass_band_rendered, verify_finish_stepdown_readout,
            verify_header_displays_saved_path, verify_no_unsaved_indicator_after_save,
            verify_omits_ap_ae_shorthand, verify_plain_english_stepdown_stepover_labels,
            verify_profile_tab_marked_dirty, verify_profile_tab_omits_sidebar,
            verify_profile_tab_stability, verify_save_as_defaulted_to_project_dir,
            verify_saved_profile_exists_on_disk, verify_setup_has_edit_button,
            verify_setup_has_link_machine_button, verify_setup_omits_manage_machines_button,
            verify_tapered_cutter_flank_flush, verify_unsaved_path_indicator_shown,
        },
    },
    params::{ForkedMachineApplyChoiceParam, ProfileDocTabKind, ProfileMenuTargetParam},
};

fn baseline_capture() -> MachineTabAndDiagramClarityCapture {
    MachineTabAndDiagramClarityCapture {
        frame_time: 2.0,
        diagram_texts: vec![
            "Cut Engagement & Stepdown".to_string(),
            "Stepdown 2.0 mm | Finish 0.25 mm".to_string(),
            "Stepover 40% | Wall 0.2 mm".to_string(),
        ],
        diagram_height_px: 104.0,
        diagram_height_drift_px: 0.0,
        diagram_frames_measured: 10,
        diagram_missing_glyph_count: 0,
        measured_bevel_angle_deg: Some(45.0),
        measured_cutter_flank_angle_deg: Some(45.0),
        cutter_flank_flush_err_px: 0.05,
        finish_band_rendered: true,
        finish_band_below_roughing: true,
        custom_machine_disk_path: Some(PathBuf::from("/tmp/shop_submenu.machine.toml")),
        custom_post_disk_path: Some(PathBuf::from("/tmp/shop_submenu.post.toml")),
        active_kind: Some(TabKind::MachineDefinition),
        active_profile_id: "desktop_3018_pro".to_string(),
        active_file_path: Some(PathBuf::from("/tmp/shop_submenu.machine.toml")),
        expected_setup_machine_id: "desktop_3018_pro".to_string(),
        sidebar_absent: true,
        tab_stability_drift_px: 0.1,
        tab_stability_frames: 10,
        setup_has_edit_btn: true,
        setup_has_link_machine_btn: true,
        setup_has_manage_machines_btn: false,
        active_project_dir: Some(PathBuf::from("/tmp/proj")),
        save_as_opened: true,
        save_as_default_dir: Some(PathBuf::from("/tmp/proj")),
        saved_file_path: Some(PathBuf::from("/tmp/proj/first_save_custom.machine.toml")),
        saved_file_exists_on_disk: true,
        header_displays_saved_path: true,
        tab_has_unsaved_indicator: false,
        tab_is_dirty: false,
        forked_original_builtin_id: "desktop_3018_pro".to_string(),
        forked_saved_machine_id: "desktop_3018_pro_custom".to_string(),
        affected_setup_names: vec!["Setup 1 - Top".to_string(), "Setup 2 - Flip".to_string()],
        apply_modal_opened: true,
        apply_modal_listed_setups: vec!["Setup 1 - Top".to_string(), "Setup 2 - Flip".to_string()],
        apply_modal_drift_px: 0.2,
        apply_modal_frames: 10,
        apply_modal_closed_after: true,
        project_machine_id_after: "desktop_3018_pro".to_string(),
        project_machine_file_after: Some("forked_3018_custom.machine.toml".to_string()),
    }
}

#[test]
fn cut_engagement_diagram_clarity_verifiers_reject_mutations() {
    let base = baseline_capture();

    assert_rejects_mutations!(
        base,
        |c| verify_chamfer_bevel_angle(c, 45.0),
        [
            |c| c.measured_bevel_angle_deg = None,
            |c| c.measured_bevel_angle_deg = Some(46.0),
        ]
    );
    assert_rejects_mutations!(fields: base, verify_tapered_cutter_flank_flush, [
        measured_cutter_flank_angle_deg = None,
        measured_cutter_flank_angle_deg = Some(40.0),
        cutter_flank_flush_err_px = 1.2,
    ]);
    assert_rejects_mutations!(fields: base, verify_cut_engagement_diagram_stability, [
        diagram_frames_measured = 3,
        diagram_height_px = 10.0,
        diagram_height_drift_px = 2.0,
    ]);
    assert_rejects_mutations!(
        base,
        verify_plain_english_stepdown_stepover_labels,
        [
            |c| c.diagram_texts = vec!["Stepover 40%".to_string()],
            |c| c.diagram_texts = vec!["Stepdown 2.0 mm".to_string()],
        ]
    );
    assert_rejects_mutations!(
        base,
        verify_omits_ap_ae_shorthand,
        [
            |c| c.diagram_texts.clear(),
            |c| c.diagram_texts.push("ap 2.0 mm".to_string()),
            |c| c.diagram_texts.push("ae/D 40%".to_string()),
        ]
    );
    assert_rejects_mutations!(fields: base, verify_diagram_zero_missing_glyphs, [
        diagram_frames_measured = 0,
        diagram_missing_glyph_count = 1,
    ]);
    assert_rejects_mutations!(fields: base, verify_finish_pass_band_rendered, [
        finish_band_rendered = false,
        finish_band_below_roughing = false,
    ]);
    assert_rejects_mutations!(
        base,
        |c| verify_finish_stepdown_readout(c, 0.25),
        [|c| c.diagram_texts = vec!["Stepdown 2.0 mm".to_string()]]
    );
}

#[test]
fn submenu_and_setup_inspector_verifiers_reject_mutations() {
    let base = baseline_capture();

    assert_rejects_mutations!(
        base,
        |c| verify_active_tab_matches_menu_target(c, ProfileMenuTargetParam::CurrentMachine),
        [
            |c| c.active_kind = Some(TabKind::PostProfile),
            |c| c.active_profile_id.clear(),
        ]
    );
    let mut carvera = base.clone();
    carvera.active_profile_id = "carvera_air".to_string();
    assert_rejects_mutations!(
        carvera,
        |c| verify_active_tab_matches_menu_target(c, ProfileMenuTargetParam::BuiltinMachine),
        [|c| c.active_profile_id = "generic".to_string()]
    );
    let mut load_m = base.clone();
    load_m.active_profile_id = "shop_submenu_mill".to_string();
    assert_rejects_mutations!(
        load_m,
        |c| verify_active_tab_matches_menu_target(c, ProfileMenuTargetParam::LoadMachineFile),
        [
            |c| c.active_file_path = None,
            |c| c.active_profile_id = "generic".to_string(),
        ]
    );
    let mut post_cur = base.clone();
    post_cur.active_kind = Some(TabKind::PostProfile);
    post_cur.active_profile_id = "linuxcnc".to_string();
    assert_rejects_mutations!(
        post_cur,
        |c| verify_active_tab_matches_menu_target(c, ProfileMenuTargetParam::BuiltinPost),
        [
            |c| c.active_kind = Some(TabKind::MachineDefinition),
            |c| c.active_profile_id = "grbl".to_string(),
        ]
    );
    let mut load_p = post_cur.clone();
    load_p.active_profile_id = "shop_submenu_post".to_string();
    assert_rejects_mutations!(
        load_p,
        |c| verify_active_tab_matches_menu_target(c, ProfileMenuTargetParam::LoadPostFile),
        [
            |c| c.active_file_path = None,
            |c| c.active_profile_id = "grbl".to_string(),
        ]
    );

    assert_rejects_mutations!(fields: base, verify_profile_tab_omits_sidebar, [
        sidebar_absent = false,
    ]);
    assert_rejects_mutations!(fields: base, verify_profile_tab_stability, [
        tab_stability_frames = 2,
        tab_stability_drift_px = 2.5,
    ]);
    assert_rejects_mutations!(fields: base, verify_setup_has_edit_button, [
        setup_has_edit_btn = false,
    ]);
    assert_rejects_mutations!(fields: base, verify_setup_has_link_machine_button, [
        setup_has_link_machine_btn = false,
    ]);
    assert_rejects_mutations!(fields: base, verify_setup_omits_manage_machines_button, [
        setup_has_manage_machines_btn = true,
    ]);
    assert_rejects_mutations!(fields: base, verify_active_tab_matches_setup_machine, [
        active_kind = Some(TabKind::PostProfile),
        active_profile_id = "other_mill".to_string(),
    ]);
}

#[test]
fn first_time_save_as_and_apply_to_setups_verifiers_reject_mutations() {
    let base = baseline_capture();
    let mp_cap = MachinePostTabsCapture {
        active_kind: Some(TabKind::MachineDefinition),
        unsaved_path_indicator_visible: true,
        tab_is_dirty: true,
        ..Default::default()
    };

    assert_rejects_mutations!(
        mp_cap,
        |c| verify_unsaved_path_indicator_shown(c, ProfileDocTabKind::MachineDefinition),
        [
            |c| c.unsaved_path_indicator_visible = false,
            |c| c.active_kind = Some(TabKind::PostProfile),
        ]
    );
    assert_rejects_mutations!(
        mp_cap,
        |c| verify_profile_tab_marked_dirty(c, ProfileDocTabKind::MachineDefinition),
        [
            |c| c.tab_is_dirty = false,
            |c| c.active_kind = Some(TabKind::PostProfile),
        ]
    );

    assert_rejects_mutations!(fields: base, verify_save_as_defaulted_to_project_dir, [
        save_as_opened = false,
        save_as_default_dir = Some(PathBuf::from("/tmp/wrong")),
    ]);
    assert_rejects_mutations!(
        base,
        |c| verify_saved_profile_exists_on_disk(c, ProfileDocTabKind::MachineDefinition),
        [
            |c| c.saved_file_exists_on_disk = false,
            |c| c.saved_file_path = None,
            |c| c.saved_file_path = Some(PathBuf::from("/tmp/proj/wrong.post.toml")),
        ]
    );
    assert_rejects_mutations!(
        base,
        |c| verify_header_displays_saved_path(c, ProfileDocTabKind::MachineDefinition),
        [
            |c| c.header_displays_saved_path = false,
            |c| c.active_kind = Some(TabKind::PostProfile),
        ]
    );
    assert_rejects_mutations!(
        base,
        |c| verify_no_unsaved_indicator_after_save(c, ProfileDocTabKind::MachineDefinition),
        [
            |c| c.tab_has_unsaved_indicator = true,
            |c| c.tab_is_dirty = true,
        ]
    );

    assert_rejects_mutations!(
        base,
        verify_apply_modal_lists_setups_within_drift,
        [
            |c| c.apply_modal_opened = false,
            |c| c.apply_modal_closed_after = false,
            |c| c.apply_modal_drift_px = 1.8,
            |c| c.apply_modal_listed_setups = vec!["Setup 1 - Top".to_string()],
        ]
    );
    assert_rejects_mutations!(
        base,
        |c| verify_affected_setups_machine_assignment(
            c,
            ForkedMachineApplyChoiceParam::ApplyToListedSetups
        ),
        [|c| {
            c.project_machine_file_after = None;
            c.project_machine_id_after = "desktop_3018_pro".to_string();
        }]
    );
    let mut keep_base = base.clone();
    keep_base.project_machine_file_after = None;
    keep_base.project_machine_id_after = "desktop_3018_pro".to_string();
    assert_rejects_mutations!(
        keep_base,
        |c| verify_affected_setups_machine_assignment(
            c,
            ForkedMachineApplyChoiceParam::KeepCurrentMachine
        ),
        [
            |c| c.project_machine_file_after = Some("forked_3018_custom.machine.toml".to_string()),
            |c| c.project_machine_id_after = "desktop_3018_pro_custom".to_string(),
        ]
    );
}
