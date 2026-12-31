//! Deterministic negative-assertion unit tests for all `Then` verifiers in
//! `crates/chip-bdd/src/steps/gui/machine_post_editor_tabs.rs` (`p64-m2`).

use std::path::PathBuf;

use chip_gui::app::TabKind;

use crate::steps::{
    gui::machine_post_editor_tabs::{
        MachinePostTabsCapture, verify_active_tab_kind_badge, verify_builtin_autofork_banner,
        verify_builtin_forked_dirty_copy, verify_collapsible_sidebar_available,
        verify_dirty_tab_close_resolution, verify_divergence_modal_resolution,
        verify_loaded_portable_document_tab, verify_machine_tab_marked_dirty,
        verify_machine_tab_undo_reverted, verify_multikind_tab_bar_badges_and_drift,
        verify_multikind_tab_bar_zero_missing_glyphs, verify_original_builtin_unmodified,
        verify_portable_file_saved_with_edit, verify_preamble_custom_badge,
        verify_preamble_editor_shows_post_defaults, verify_preamble_inherited_badge,
        verify_serialized_post_key_exclusive, verify_source_selector_badge,
        verify_tab_clean_no_dirty_indicator, verify_tab_dirty_cleared,
    },
    params::{
        DirtyTabCloseChoice, PostDivergenceModalAction, PostRefSourceModeParam, ProfileDocTabKind,
    },
};

fn baseline_machine_capture() -> MachinePostTabsCapture {
    MachinePostTabsCapture {
        frame_time: 2.0,
        active_kind: Some(TabKind::MachineDefinition),
        tab_bar_texts: vec!["[M]".to_string(), "[P]".to_string()],
        rendered_texts: vec![
            "Machine Library (5)".to_string(),
            "Post Library (9)".to_string(),
        ],
        banner_visible: true,
        sidebar_open_before_toggle: true,
        sidebar_collapsed_after_toggle: true,
        sidebar_expanded_after_toggle: true,
        original_builtin_id: "desktop_3018_pro".to_string(),
        original_builtin_still_readonly: true,
        original_builtin_unmodified: true,
        forked_id: "desktop_3018_pro_custom".to_string(),
        tab_is_builtin: false,
        tab_is_dirty: true,
        edited_param_changed: true,
        saved_portable_path: Some(PathBuf::from("/tmp/shop.machine.toml")),
        saved_file_exists_with_edit: true,
        loaded_portable_id: "portable_mill".to_string(),
        loaded_tab_matches_portable: true,
        dirty_indicator_visible: false,
        close_prompt_opened: true,
        tab_still_open_after_close: true,
        pending_close_cleared: true,
        undo_prior_toolsetter: false,
        undo_edited_toolsetter: true,
        undo_reverted_toolsetter: false,
        preamble_badge_custom: true,
        preamble_badge_inherited: true,
        preamble_matches_post_default: true,
        postamble_matches_post_default: true,
        divergence_modal_opened: true,
        divergence_modal_closed_after: true,
        post_id_after_switch: "linuxcnc".to_string(),
        has_custom_override_after_switch: false,
        source_badge_text: "[External File: ../posts/shop.post.toml]".to_string(),
        serialized_toml: "default_post_profile_file = \"../posts/shop.post.toml\"\n".to_string(),
        tab_bar_has_m_badge: true,
        tab_bar_has_p_badge: true,
        tab_bar_height_drift_px: 0.25,
        tab_bar_exotic_glyph_count: 0,
    }
}

#[test]
fn machine_post_tabs_open_banner_sidebar_and_autofork_verifiers_reject_mutations() {
    let base = baseline_machine_capture();

    assert_rejects_mutations!(
        base,
        |c| verify_active_tab_kind_badge(c, ProfileDocTabKind::MachineDefinition),
        [
            |c| c.active_kind = Some(TabKind::CamProject),
            |c| c.tab_bar_texts.clear(),
        ]
    );
    assert_rejects_mutations!(fields: base, verify_builtin_autofork_banner, [
        banner_visible = false,
    ]);
    assert_rejects_mutations!(
        base,
        |c| verify_collapsible_sidebar_available(c, ProfileDocTabKind::MachineDefinition),
        [
            |c| c.sidebar_open_before_toggle = false,
            |c| c.sidebar_collapsed_after_toggle = false,
            |c| c.sidebar_expanded_after_toggle = false,
            |c| c.rendered_texts.clear(),
        ]
    );
    assert_rejects_mutations!(
        base,
        |c| verify_builtin_forked_dirty_copy(c, ProfileDocTabKind::MachineDefinition),
        [
            |c| c.forked_id = c.original_builtin_id.clone(),
            |c| c.tab_is_builtin = true,
            |c| c.tab_is_dirty = false,
            |c| c.edited_param_changed = false,
        ]
    );
    assert_rejects_mutations!(
        base,
        |c| verify_original_builtin_unmodified(c, ProfileDocTabKind::MachineDefinition),
        [
            |c| c.original_builtin_still_readonly = false,
            |c| c.original_builtin_unmodified = false,
        ]
    );
}

#[test]
fn machine_post_tabs_portable_io_close_and_undo_verifiers_reject_mutations() {
    let mut base = baseline_machine_capture();
    base.tab_is_dirty = false;

    assert_rejects_mutations!(
        base,
        |c| verify_portable_file_saved_with_edit(c, ProfileDocTabKind::MachineDefinition),
        [
            |c| c.saved_portable_path = None,
            |c| c.saved_file_exists_with_edit = false,
        ]
    );
    assert_rejects_mutations!(
        base,
        |c| verify_tab_dirty_cleared(c, ProfileDocTabKind::MachineDefinition),
        [
            |c| c.tab_is_dirty = true,
            |c| c.dirty_indicator_visible = true,
        ]
    );
    assert_rejects_mutations!(
        base,
        |c| verify_loaded_portable_document_tab(c, ProfileDocTabKind::MachineDefinition),
        [
            |c| c.active_kind = Some(TabKind::PostProfile),
            |c| c.loaded_tab_matches_portable = false,
        ]
    );
    assert_rejects_mutations!(
        base,
        |c| verify_tab_clean_no_dirty_indicator(c, ProfileDocTabKind::PostProcessor),
        [
            |c| c.tab_is_dirty = true,
            |c| c.dirty_indicator_visible = true,
        ]
    );
    assert_rejects_mutations!(
        base,
        |c| verify_dirty_tab_close_resolution(
            c,
            ProfileDocTabKind::MachineDefinition,
            DirtyTabCloseChoice::Cancel
        ),
        [
            |c| c.close_prompt_opened = false,
            |c| c.tab_still_open_after_close = false,
            |c| c.pending_close_cleared = false,
        ]
    );
    let mut discard_base = base.clone();
    discard_base.tab_still_open_after_close = false;
    assert_rejects_mutations!(
        discard_base,
        |c| verify_dirty_tab_close_resolution(
            c,
            ProfileDocTabKind::PostProcessor,
            DirtyTabCloseChoice::Discard
        ),
        [|c| c.tab_still_open_after_close = true]
    );
    assert_rejects_mutations!(fields: base, verify_machine_tab_undo_reverted, [
        undo_edited_toolsetter = false,
        undo_reverted_toolsetter = true,
    ]);
}

#[test]
fn machine_post_tabs_preamble_divergence_source_and_tab_bar_verifiers_reject_mutations() {
    let base = baseline_machine_capture();

    assert_rejects_mutations!(fields: base, verify_preamble_custom_badge, [
        preamble_badge_custom = false,
    ]);
    assert_rejects_mutations!(fields: base, verify_machine_tab_marked_dirty, [
        tab_is_dirty = false,
    ]);
    assert_rejects_mutations!(fields: base, verify_preamble_inherited_badge, [
        preamble_badge_inherited = false,
    ]);
    assert_rejects_mutations!(fields: base, verify_preamble_editor_shows_post_defaults, [
        preamble_matches_post_default = false,
        postamble_matches_post_default = false,
    ]);

    assert_rejects_mutations!(
        base,
        |c| verify_divergence_modal_resolution(c, PostDivergenceModalAction::OverwriteWithNewPost),
        [
            |c| c.divergence_modal_opened = false,
            |c| c.divergence_modal_closed_after = false,
            |c| c.post_id_after_switch = "grbl".to_string(),
            |c| c.has_custom_override_after_switch = true,
        ]
    );
    let mut keep_base = base.clone();
    keep_base.has_custom_override_after_switch = true;
    assert_rejects_mutations!(
        keep_base,
        |c| verify_divergence_modal_resolution(c, PostDivergenceModalAction::KeepCustomGcode),
        [
            |c| c.has_custom_override_after_switch = false,
            |c| c.post_id_after_switch = "grbl".to_string(),
        ]
    );
    let mut cancel_base = base.clone();
    cancel_base.post_id_after_switch = "grbl".to_string();
    cancel_base.has_custom_override_after_switch = true;
    assert_rejects_mutations!(
        cancel_base,
        |c| verify_divergence_modal_resolution(c, PostDivergenceModalAction::Cancel),
        [
            |c| c.post_id_after_switch = "linuxcnc".to_string(),
            |c| c.has_custom_override_after_switch = false,
        ]
    );

    assert_rejects_mutations!(
        base,
        |c| verify_source_selector_badge(c, PostRefSourceModeParam::ExternalFile),
        [|c| c.source_badge_text = "[Built-in Preset]".to_string()]
    );
    assert_rejects_mutations!(
        base,
        |c| verify_serialized_post_key_exclusive(c, PostRefSourceModeParam::ExternalFile),
        [
            |c| c.serialized_toml = "default_post_profile = \"grbl\"\n".to_string(),
            |c| {
                c.serialized_toml =
                "default_post_profile = \"grbl\"\ndefault_post_profile_file = \"../posts/s.post.toml\"\n"
                    .to_string()
            },
        ]
    );

    let mut preset_base = base.clone();
    preset_base.source_badge_text = "[Built-in Preset]".to_string();
    preset_base.serialized_toml = "default_post_profile = \"grbl\"\n".to_string();
    assert_rejects_mutations!(
        preset_base,
        |c| verify_source_selector_badge(c, PostRefSourceModeParam::LibraryPreset),
        [|c| c.source_badge_text = "[External File: ../posts/a.post.toml]".to_string()]
    );
    assert_rejects_mutations!(
        preset_base,
        |c| verify_serialized_post_key_exclusive(c, PostRefSourceModeParam::LibraryPreset),
        [|c| {
            c.serialized_toml =
            "default_post_profile = \"grbl\"\ndefault_post_profile_file = \"../posts/s.post.toml\"\n"
                .to_string()
        }]
    );

    assert_rejects_mutations!(fields: base, verify_multikind_tab_bar_badges_and_drift, [
        tab_bar_has_m_badge = false,
        tab_bar_has_p_badge = false,
        tab_bar_height_drift_px = 1.5,
    ]);
    assert_rejects_mutations!(fields: base, verify_multikind_tab_bar_zero_missing_glyphs, [
        tab_bar_exotic_glyph_count = 1,
    ]);
}
