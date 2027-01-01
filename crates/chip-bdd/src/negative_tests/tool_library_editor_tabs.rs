//! Deterministic negative-assertion unit tests for all read-only verifiers in
//! `crates/chip-bdd/src/steps/gui/tool_library_editor_tabs.rs` (`p64-m7`).

use std::path::PathBuf;

use chip_gui::app::{TabKind, ToolLibrarySourceKind};
use chip_tools::SpindleDirection;

use crate::{
    driver::portable_profiles_types::{ChipzPackObs, PortableToolsLoadObs, ProfileRefRejectObs},
    steps::{
        gui::tool_library_editor_tabs::{
            ToolLibraryTabsSnap, verify_active_tab_has_tool_library_badge,
            verify_builtin_starter_forked_dirty, verify_builtin_starter_unmodified,
            verify_chipz_contains_tools_entry, verify_dirty_close_resolution,
            verify_fusion_cutters_listed, verify_header_displays_loaded_path,
            verify_header_displays_saved_path, verify_header_shows_unsaved_path,
            verify_loaded_portable_cutters_displayed, verify_no_unsaved_indicator,
            verify_portable_project_embedded_tools_intact,
            verify_portable_project_resolved_linked_cutters, verify_save_as_opened_in_project_dir,
            verify_saved_tools_file_exists, verify_tab_bar_t_badge_and_drift,
            verify_tool_library_displays_source, verify_tool_library_marked_dirty,
            verify_tool_library_tab_stability, verify_tool_library_undo_reverted,
            verify_tools_file_parent_traversal_rejected, verify_unpacked_chipz_resolved_tools,
        },
        params::{ToolLibraryCloseChoiceParam, ToolLibrarySourceParam},
    },
};

fn baseline_snap() -> ToolLibraryTabsSnap {
    let proj_dir = PathBuf::from("/tmp/shop_proj");
    let saved_path = proj_dir.join("forked_starter.tools.toml");
    ToolLibraryTabsSnap {
        active_kind: Some(TabKind::ToolLibrary),
        active_source: Some(ToolLibrarySourceKind::PortableFile),
        rendered_texts: vec![
            "[T]".to_string(),
            "Portable Tool Library".to_string(),
            "Portable Carbide 6mm Flat".to_string(),
            format!("[File: {}]", saved_path.display()),
        ],
        tab_stability_drift_px: 0.25,
        tab_stability_frames: 10,
        forked_from_builtin: true,
        tab_is_builtin_readonly: false,
        tab_is_dirty: true,
        tab_file_path: None,
        header_shows_unsaved_path: true,
        builtin_starter_unmodified: true,
        save_as_opened: true,
        save_as_default_dir: Some(proj_dir.clone()),
        active_project_dir: Some(proj_dir),
        save_as_suggested_name: Some("starter_custom.tools.toml".to_string()),
        saved_file_path: Some(saved_path.clone()),
        saved_file_exists_on_disk: true,
        saved_file_has_edited_cutter: true,
        header_shows_saved_path: true,
        tab_has_unsaved_indicator: false,
        portable_file_path: Some(saved_path),
        portable_cutter_name: "Portable Carbide 6mm Flat".to_string(),
        spindle_before_edit: Some(SpindleDirection::Cw),
        spindle_after_edit: Some(SpindleDirection::Ccw),
        spindle_after_undo: Some(SpindleDirection::Cw),
        close_prompt_opened: true,
        tab_still_open_after_close: true,
        tab_still_dirty_after_close: true,
        close_saved_file_exists: false,
        fusion_cutter_name: "Fusion Tab 8mm 3F Flat".to_string(),
        fusion_cutter_listed: true,
        tab_bar_has_t_badge: true,
        tab_bar_height_drift_px: 0.0,
        tab_bar_frames_measured: 10,
        tab_bar_missing_glyph_count: 0,
        expected_linked_tool_id: "linked_portable_8mm_flat".to_string(),
        expected_embedded_tool_id: "t1_6mm_flat".to_string(),
        portable_load_obs: Some(PortableToolsLoadObs {
            tools_file: Some("tools/shop_tools.tools.toml".to_string()),
            resolved_tool_ids: vec![
                "linked_portable_8mm_flat".to_string(),
                "t1_6mm_flat".to_string(),
            ],
            embedded_tool_ids: vec!["t1_6mm_flat".to_string()],
        }),
        portable_reject_obs: Some(ProfileRefRejectObs {
            rejected: true,
            error_code: "parent-traversal-in-file-ref".to_string(),
            error_message: "parent directory traversal ('..') is not permitted".to_string(),
        }),
        portable_pack_obs: Some(ChipzPackObs {
            archive_entries: vec![
                "project.chip.toml".to_string(),
                "tools/shop_tools.tools.toml".to_string(),
            ],
            custom_machine_files: Vec::new(),
            custom_post_files: Vec::new(),
            custom_tool_files: vec!["tools/shop_tools.tools.toml".to_string()],
        }),
    }
}

#[test]
fn tool_library_badge_source_and_stability_verifiers_reject_mutations() {
    let base = baseline_snap();
    assert_rejects_mutations!(
        base,
        verify_active_tab_has_tool_library_badge,
        [
            "wrong tab kind" => |s| s.active_kind = Some(TabKind::CamProject),
            "missing [T] badge" => |s| s.rendered_texts.retain(|t| t != "[T]"),
        ]
    );
    assert_rejects_mutations!(
        base,
        |s| verify_tool_library_displays_source(s, ToolLibrarySourceParam::PortableToolsFile),
        [
            "wrong source kind" => |s| s.active_source = Some(ToolLibrarySourceKind::BuiltInStarter),
            "missing source badge" => |s| s.rendered_texts.retain(|t| t != "Portable Tool Library"),
        ]
    );
    assert_rejects_mutations!(
        base,
        verify_tool_library_tab_stability,
        [
            "drift > 1.0 px" => |s| s.tab_stability_drift_px = 1.5,
            "too few frames" => |s| s.tab_stability_frames = 5,
        ]
    );
}

#[test]
fn tool_library_fork_save_as_and_loaded_file_verifiers_reject_mutations() {
    let base = baseline_snap();
    assert_rejects_mutations!(
        base,
        verify_builtin_starter_forked_dirty,
        [
            "not forked" => |s| s.forked_from_builtin = false,
            "still readonly" => |s| s.tab_is_builtin_readonly = true,
            "not dirty" => |s| s.tab_is_dirty = false,
            "unexpected file_path" => |s| s.tab_file_path = Some(PathBuf::from("/tmp/x.tools.toml")),
        ]
    );
    assert_rejects_mutations!(
        base,
        verify_header_shows_unsaved_path,
        [
            "missing unsaved path" => |s| s.header_shows_unsaved_path = false,
        ]
    );
    assert_rejects_mutations!(
        base,
        verify_builtin_starter_unmodified,
        [
            "builtin modified" => |s| s.builtin_starter_unmodified = false,
        ]
    );
    assert_rejects_mutations!(
        base,
        verify_save_as_opened_in_project_dir,
        [
            "save_as did not open" => |s| s.save_as_opened = false,
            "wrong suffix" => |s| s.save_as_suggested_name = Some("bad.toml".to_string()),
            "wrong default dir" => |s| s.save_as_default_dir = Some(PathBuf::from("/other")),
        ]
    );
    assert_rejects_mutations!(
        base,
        verify_saved_tools_file_exists,
        [
            "missing on disk" => |s| s.saved_file_exists_on_disk = false,
            "missing edited cutter" => |s| s.saved_file_has_edited_cutter = false,
        ]
    );
    assert_rejects_mutations!(
        base,
        verify_header_displays_saved_path,
        [
            "no saved_file_path" => |s| s.saved_file_path = None,
            "header missing path" => |s| s.header_shows_saved_path = false,
        ]
    );

    let mut clean_snap = baseline_snap();
    clean_snap.tab_is_dirty = false;
    clean_snap.tab_file_path = clean_snap.portable_file_path.clone();
    assert_rejects_mutations!(
        clean_snap,
        verify_no_unsaved_indicator,
        [
            "still dirty" => |s| s.tab_is_dirty = true,
            "unsaved badge visible" => |s| s.tab_has_unsaved_indicator = true,
        ]
    );
    assert_rejects_mutations!(
        clean_snap,
        verify_loaded_portable_cutters_displayed,
        [
            "wrong tab kind" => |s| s.active_kind = Some(TabKind::CamProject),
            "missing cutter text" => |s| s.rendered_texts.clear(),
        ]
    );
    assert_rejects_mutations!(
        clean_snap,
        verify_header_displays_loaded_path,
        [
            "mismatched file path" => |s| s.tab_file_path = Some(PathBuf::from("/other.tools.toml")),
            "header missing path" => |s| s.header_shows_saved_path = false,
        ]
    );
}

#[test]
fn tool_library_undo_close_fusion_and_tab_bar_verifiers_reject_mutations() {
    let base = baseline_snap();
    assert_rejects_mutations!(
        base,
        verify_tool_library_undo_reverted,
        [
            "undo did not revert" => |s| s.spindle_after_undo = Some(SpindleDirection::Ccw),
            "edit was no-op" => |s| s.spindle_after_edit = Some(SpindleDirection::Cw),
        ]
    );
    assert_rejects_mutations!(
        base,
        |s| verify_dirty_close_resolution(s, ToolLibraryCloseChoiceParam::Cancel),
        [
            "prompt did not open" => |s| s.close_prompt_opened = false,
            "tab closed on cancel" => |s| s.tab_still_open_after_close = false,
            "tab lost dirty flag" => |s| s.tab_still_dirty_after_close = false,
        ]
    );
    let mut discard_snap = baseline_snap();
    discard_snap.tab_still_open_after_close = false;
    discard_snap.close_saved_file_exists = false;
    assert_rejects_mutations!(
        discard_snap,
        |s| verify_dirty_close_resolution(s, ToolLibraryCloseChoiceParam::Discard),
        [
            "tab stayed open" => |s| s.tab_still_open_after_close = true,
            "unexpectedly wrote file" => |s| s.close_saved_file_exists = true,
        ]
    );
    let mut save_snap = baseline_snap();
    save_snap.tab_still_open_after_close = false;
    save_snap.close_saved_file_exists = true;
    assert_rejects_mutations!(
        save_snap,
        |s| verify_dirty_close_resolution(s, ToolLibraryCloseChoiceParam::Save),
        [
            "tab stayed open" => |s| s.tab_still_open_after_close = true,
            "file not written" => |s| s.close_saved_file_exists = false,
        ]
    );
    assert_rejects_mutations!(
        base,
        verify_fusion_cutters_listed,
        [
            "not listed" => |s| s.fusion_cutter_listed = false,
            "empty cutter name" => |s| s.fusion_cutter_name.clear(),
        ]
    );
    assert_rejects_mutations!(
        base,
        verify_tool_library_marked_dirty,
        [
            "not dirty" => |s| s.tab_is_dirty = false,
        ]
    );
    assert_rejects_mutations!(
        base,
        verify_tab_bar_t_badge_and_drift,
        [
            "missing [T] badge" => |s| s.tab_bar_has_t_badge = false,
            "height drift > 1 px" => |s| s.tab_bar_height_drift_px = 2.0,
            "too few frames" => |s| s.tab_bar_frames_measured = 4,
        ]
    );
}

#[test]
fn portable_tools_file_and_chipz_verifiers_reject_mutations() {
    let base = baseline_snap();
    assert_rejects_mutations!(
        base,
        verify_portable_project_resolved_linked_cutters,
        [
            "missing tools_file" => |s| {
                if let Some(obs) = s.portable_load_obs.as_mut() {
                    obs.tools_file = None;
                }
            },
            "missing linked cutter" => |s| {
                if let Some(obs) = s.portable_load_obs.as_mut() {
                    obs.resolved_tool_ids
                        .retain(|id| id != "linked_portable_8mm_flat");
                }
            },
        ]
    );
    assert_rejects_mutations!(
        base,
        verify_portable_project_embedded_tools_intact,
        [
            "embedded tool lost" => |s| {
                if let Some(obs) = s.portable_load_obs.as_mut() {
                    obs.embedded_tool_ids.clear();
                }
            },
        ]
    );
    assert_rejects_mutations!(
        base,
        verify_tools_file_parent_traversal_rejected,
        [
            "not rejected" => |s| {
                if let Some(obs) = s.portable_reject_obs.as_mut() {
                    obs.rejected = false;
                }
            },
            "wrong error code" => |s| {
                if let Some(obs) = s.portable_reject_obs.as_mut() {
                    obs.error_code = "other".to_string();
                }
            },
        ]
    );
    assert_rejects_mutations!(
        base,
        verify_chipz_contains_tools_entry,
        [
            "missing tools/*.tools.toml" => |s| {
                if let Some(obs) = s.portable_pack_obs.as_mut() {
                    obs.archive_entries = vec!["project.chip.toml".to_string()];
                }
            },
        ]
    );
    assert_rejects_mutations!(
        base,
        verify_unpacked_chipz_resolved_tools,
        [
            "wrong tools_file prefix" => |s| {
                if let Some(obs) = s.portable_load_obs.as_mut() {
                    obs.tools_file = Some("other/shop.tools.toml".to_string());
                }
            },
            "missing resolved cutter" => |s| {
                if let Some(obs) = s.portable_load_obs.as_mut() {
                    obs.resolved_tool_ids.clear();
                }
            },
        ]
    );
}
