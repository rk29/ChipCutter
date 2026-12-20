//! Driver & step call fan-out static ceiling guard (per `behavior/RULES.md`).
//!
//! Scans production functions across `crates/chip-bdd/src/driver/{cli,mcp,gui}/` and
//! `crates/chip-bdd/src/steps/`, counting CLI/MCP/RPC/UI-sweep invocations per `fn` body and
//! capping every new function at `<= 5` calls. Legacy multi-command sweep functions are tracked
//! on a strictly shrinking allowlist partitioned by Wave 2 owner (`p48-m3`/`p48-m4`/`p48-m5`).

use std::{collections::BTreeMap, path::Path};

use crate::{collect_rs_files, production_source, read_source, rel_path_from};

const MAX_CALLS_PER_FN: usize = 5;

const FANOUT_CALL_PATTERNS: &[&str] = &[
    "run_cli(",
    "run_cli_ok(",
    "run_cli_json(",
    "run_cli_err(",
    "run_cli_raw(",
    "call_tool(",
    "call_tool_ok(",
    "call_tool_err(",
    "call_tool_json(",
    "rpc_ok(",
    "rpc_err(",
    "rpc_call(",
    "dispatch_rpc(",
    "handle_request(",
    "handle_tool_call(",
    "select_combo_exact(",
    "select_combo_containing(",
    "select_row_combo_containing(",
    "click_exact(",
    "click_containing(",
    "click_rendered_label(",
    "context_menu_click(",
    "context_submenu_click(",
    "trigger_command(",
];

const DRIVER_FANOUT_ALLOWLIST: &[(&str, &str, usize, &str)] = &[
    // ── p48-m3 ──
    (
        "driver/cli/p44_m4_ops.rs",
        "author_sketch_entity_impl",
        8,
        "p48-m3",
    ),
    ("driver/cli/p47_ops.rs", "p47_execute_impl", 6, "p48-m3"),
    (
        "driver/cli/workholding.rs",
        "add_fixture_plate_with_hardware_impl",
        6,
        "p48-m3",
    ),
    (
        "driver/mcp/p44_m4_ops.rs",
        "author_sketch_entity_impl",
        7,
        "p48-m3",
    ),
    ("driver/mcp/p47_ops.rs", "p47_execute_impl", 10, "p48-m3"),
    (
        "driver/mcp/workholding.rs",
        "add_workholding_fixtures_impl",
        6,
        "p48-m3",
    ),
    // ── p48-m4 ──
    (
        "driver/cli/human_surface.rs",
        "cli_run_error_case_impl",
        6,
        "p48-m4",
    ),
    (
        "driver/cli/human_surface.rs",
        "cli_run_human_catalog_cmd_impl",
        9,
        "p48-m4",
    ),
    (
        "driver/cli/human_surface.rs",
        "cli_run_human_inspect_cmd_impl",
        8,
        "p48-m4",
    ),
    (
        "driver/cli/parity_surface.rs",
        "cli_run_op_and_keepout_crud_impl",
        21,
        "p48-m4",
    ),
    (
        "driver/cli/parity_surface.rs",
        "cli_run_project_and_setup_crud_impl",
        29,
        "p48-m4",
    ),
    (
        "driver/cli/parity_surface.rs",
        "cli_run_tools_full_crud_impl",
        16,
        "p48-m4",
    ),
    (
        "driver/cli/parity_surface.rs",
        "cli_run_validate_sim_measure_flags_impl",
        7,
        "p48-m4",
    ),
    (
        "driver/cli/parity_surface.rs",
        "cli_run_workholding_and_samples_impl",
        9,
        "p48-m4",
    ),
    (
        "driver/cli/remediation_r2/profiles_pipeline.rs",
        "r2_pipeline_advisor_reach_verify",
        16,
        "p48-m4",
    ),
    (
        "driver/cli/remediation_r2/profiles_pipeline.rs",
        "r2_pipeline_gen_inspect",
        12,
        "p48-m4",
    ),
    (
        "driver/cli/remediation_r2/profiles_pipeline.rs",
        "r2_profile_manage",
        30,
        "p48-m4",
    ),
    (
        "driver/cli/remediation_r2/setup_op.rs",
        "r2_op_add_edit_strategies",
        10,
        "p48-m4",
    ),
    (
        "driver/cli/remediation_r2/setup_op.rs",
        "r2_op_select_lifecycle",
        15,
        "p48-m4",
    ),
    (
        "driver/cli/remediation_r2/setup_op.rs",
        "r2_setup_configure_stock",
        13,
        "p48-m4",
    ),
    (
        "driver/cli/remediation_r2/setup_op.rs",
        "r2_setup_rotary_bodies",
        9,
        "p48-m4",
    ),
    (
        "driver/cli/remediation_r2/setup_op.rs",
        "r2_setup_wcs_carryover",
        26,
        "p48-m4",
    ),
    (
        "driver/cli/remediation_r2/setup_op.rs",
        "r2_transform_at_scope",
        13,
        "p48-m4",
    ),
    (
        "driver/cli/remediation_r2/sketch_tools.rs",
        "r2_sketch_add_entities",
        19,
        "p48-m4",
    ),
    (
        "driver/cli/remediation_r2/sketch_tools.rs",
        "r2_sketch_create_layers",
        6,
        "p48-m4",
    ),
    (
        "driver/cli/remediation_r2/sketch_tools.rs",
        "r2_sketch_edit_inspect_extract",
        19,
        "p48-m4",
    ),
    (
        "driver/cli/remediation_r2/sketch_tools.rs",
        "r2_tools_all_geometries",
        14,
        "p48-m4",
    ),
    (
        "driver/cli/remediation_r2/sketch_tools.rs",
        "r2_tools_calc_match_fusion",
        8,
        "p48-m4",
    ),
    (
        "driver/cli/remediation_r2/sketch_tools.rs",
        "r2_tools_presets",
        7,
        "p48-m4",
    ),
    (
        "driver/cli/remediation_r2/validate_sim_bundle.rs",
        "r2_pipeline_sim_build_reload_bundle",
        15,
        "p48-m4",
    ),
    (
        "driver/cli/remediation_r2/workholding_project.rs",
        "r2_keepout_manage",
        12,
        "p48-m4",
    ),
    (
        "driver/cli/remediation_r2/workholding_project.rs",
        "r2_project_manage",
        17,
        "p48-m4",
    ),
    (
        "driver/cli/remediation_r2/workholding_project.rs",
        "r2_workholding_parametric",
        19,
        "p48-m4",
    ),
    (
        "driver/cli/remediation_r2/workholding_project.rs",
        "r2_workholding_plate_wizards",
        13,
        "p48-m4",
    ),
    (
        "driver/mcp/full_surface.rs",
        "mcp_run_project_cad_reach_tools_impl",
        14,
        "p48-m4",
    ),
    (
        "driver/mcp/full_surface.rs",
        "mcp_run_setups_workholding_keepouts_tools_impl",
        15,
        "p48-m4",
    ),
    (
        "driver/mcp/full_surface.rs",
        "mcp_run_tools_ops_advisor_backplot_tools_impl",
        22,
        "p48-m4",
    ),
    (
        "driver/mcp/remediation_r1.rs",
        "r1_author_parametric_sketches",
        16,
        "p48-m4",
    ),
    (
        "driver/mcp/remediation_r1.rs",
        "r1_configure_rotary_stock_wcs_poses",
        9,
        "p48-m4",
    ),
    (
        "driver/mcp/remediation_r1.rs",
        "r1_manage_tools_machines_posts",
        29,
        "p48-m4",
    ),
    (
        "driver/mcp/remediation_r1.rs",
        "r1_place_fixture_catalog",
        17,
        "p48-m4",
    ),
    // ── p48-m5 ──
    (
        "driver/gui/remediation_r3/operation_inspector.rs",
        "drive_op_geometry_tab",
        20,
        "p48-m5",
    ),
    (
        "driver/gui/remediation_r3/operation_inspector.rs",
        "drive_op_passes_25d",
        40,
        "p48-m5",
    ),
    (
        "driver/gui/remediation_r3/operation_inspector.rs",
        "drive_op_passes_3d_heights_linking",
        12,
        "p48-m5",
    ),
    (
        "driver/gui/remediation_r3/operation_inspector.rs",
        "drive_op_tool_tab",
        9,
        "p48-m5",
    ),
    (
        "driver/gui/remediation_r3/setup_inspector.rs",
        "configure_fixture_plate_hardware",
        10,
        "p48-m5",
    ),
    (
        "driver/gui/remediation_r3/setup_inspector.rs",
        "configure_multipart_placements",
        9,
        "p48-m5",
    ),
    (
        "driver/gui/remediation_r3/setup_inspector.rs",
        "configure_relative_stock_and_carryover",
        9,
        "p48-m5",
    ),
    (
        "driver/gui/remediation_r3/setup_inspector.rs",
        "configure_standard_and_catalog_fixtures",
        36,
        "p48-m5",
    ),
    (
        "driver/gui/remediation_r3/setup_inspector.rs",
        "configure_wcs_bodies_pose_and_orientation",
        20,
        "p48-m5",
    ),
    (
        "driver/gui/remediation_r3/setup_inspector.rs",
        "configure_wcs_origin_source",
        15,
        "p48-m5",
    ),
    (
        "driver/gui/remediation_r3/tool_library_browser.rs",
        "drive_browser_non_setup_context_menus",
        26,
        "p48-m5",
    ),
    (
        "driver/gui/remediation_r3/tool_library_browser.rs",
        "drive_browser_setup_ops_fixture_menus",
        23,
        "p48-m5",
    ),
    (
        "driver/gui/remediation_r3/tool_library_browser.rs",
        "drive_tool_library_all_profiles",
        13,
        "p48-m5",
    ),
    (
        "driver/gui/remediation_r3/tool_library_browser.rs",
        "drive_tool_library_filters_and_guard",
        17,
        "p48-m5",
    ),
    (
        "driver/gui/remediation_r4/m8_extra_panels.rs",
        "run_m8_wizards_vector_options",
        6,
        "p48-m5",
    ),
    (
        "driver/gui/remediation_r4/settings_sim_vp.rs",
        "run_gcode_preview_and_safety_gates",
        7,
        "p48-m5",
    ),
    (
        "driver/gui/remediation_r4/settings_sim_vp.rs",
        "run_settings_all_sections",
        15,
        "p48-m5",
    ),
    (
        "driver/gui/remediation_r4/settings_sim_vp.rs",
        "run_simulation_ui_controls",
        9,
        "p48-m5",
    ),
    (
        "driver/gui/remediation_r4/shell_picking.rs",
        "run_menus_and_commands",
        10,
        "p48-m5",
    ),
    (
        "driver/gui/remediation_r4/wizards_sketch.rs",
        "run_import_modals_preview",
        6,
        "p48-m5",
    ),
    (
        "driver/gui/remediation_r4/wizards_sketch.rs",
        "run_sketch_editor_all_entities",
        6,
        "p48-m5",
    ),
];

#[test]
fn driver_call_fanout_ceiling() {
    let src_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let scan_dirs = [
        src_root.join("driver/cli"),
        src_root.join("driver/mcp"),
        src_root.join("driver/gui"),
        src_root.join("steps"),
    ];

    let mut files = Vec::new();
    for dir in &scan_dirs {
        if dir.is_dir() {
            collect_rs_files(dir, &mut files);
        }
    }

    let mut offending: BTreeMap<(String, String), usize> = BTreeMap::new();
    for file in files {
        let rel = rel_path_from(&src_root, &file);
        if rel.ends_with("tests.rs") || rel.ends_with("_tests.rs") {
            continue;
        }
        let raw = read_source(&file);
        let code = production_source(&raw);
        let clean = strip_rust_comments_and_strings(code);
        for (fn_name, body) in extract_fn_bodies(&clean) {
            let calls: usize = FANOUT_CALL_PATTERNS
                .iter()
                .map(|pat| body.matches(pat).count())
                .sum();
            if calls > MAX_CALLS_PER_FN {
                let entry = offending.entry((rel.clone(), fn_name)).or_insert(0);
                *entry = (*entry).max(calls);
            }
        }
    }

    let mut allowed: BTreeMap<(&str, &str), (usize, &str)> = BTreeMap::new();
    for &(file, fn_name, ceiling, owner) in DRIVER_FANOUT_ALLOWLIST {
        assert!(
            allowed.insert((file, fn_name), (ceiling, owner)).is_none(),
            "duplicate driver_call_fanout_ceiling allowlist entry: {file}::{fn_name}"
        );
    }

    let mut new_or_grown = Vec::new();
    for ((file, fn_name), &actual) in &offending {
        match allowed.get(&(file.as_str(), fn_name.as_str())) {
            None => new_or_grown.push(format!(
                "{file}::{fn_name} has {actual} calls (> {MAX_CALLS_PER_FN}, NEW violation)"
            )),
            Some(&(ceiling, owner)) if actual > ceiling => new_or_grown.push(format!(
                "{file}::{fn_name} has {actual} calls, exceeding allowlist ceiling {ceiling} (owner: {owner})"
            )),
            Some(_) => {}
        }
    }

    let mut stale = Vec::new();
    for &(file, fn_name, _ceiling, owner) in DRIVER_FANOUT_ALLOWLIST {
        if !offending.contains_key(&(file.to_string(), fn_name.to_string())) {
            stale.push(format!(
                "{file}::{fn_name} (owner: {owner}) is now <= {MAX_CALLS_PER_FN}; remove from allowlist"
            ));
        }
    }

    assert!(
        new_or_grown.is_empty() && stale.is_empty(),
        "Honesty guard `driver_call_fanout_ceiling` failed:\n  NEW/GROWN violations ({}):\n    - {}\n  STALE allowlist entries ({}):\n    - {}",
        new_or_grown.len(),
        if new_or_grown.is_empty() {
            "(none)".to_string()
        } else {
            new_or_grown.join("\n    - ")
        },
        stale.len(),
        if stale.is_empty() {
            "(none)".to_string()
        } else {
            stale.join("\n    - ")
        },
    );
}

/// Replaces Rust comments and string/char literals with ASCII spaces (preserving newlines) so
/// brace matching and call-pattern counts cannot be fooled by comments or literal text.
fn strip_rust_comments_and_strings(src: &str) -> String {
    let bytes = src.as_bytes();
    let n = bytes.len();
    let mut out = String::with_capacity(n);
    let mut i = 0usize;
    let mut block_depth = 0usize;

    while i < n {
        let b = bytes[i];
        let next = bytes.get(i + 1).copied().unwrap_or(0);
        if block_depth > 0 {
            if b == b'/' && next == b'*' {
                block_depth += 1;
                out.push_str("  ");
                i += 2;
            } else if b == b'*' && next == b'/' {
                block_depth -= 1;
                out.push_str("  ");
                i += 2;
            } else {
                out.push(if b == b'\n' { '\n' } else { ' ' });
                i += 1;
            }
            continue;
        }
        if b == b'/' && next == b'/' {
            while i < n && bytes[i] != b'\n' {
                out.push(' ');
                i += 1;
            }
            continue;
        }
        if b == b'/' && next == b'*' {
            block_depth = 1;
            out.push_str("  ");
            i += 2;
            continue;
        }
        // Raw string literal: r"..." or r#"..."#
        if b == b'r' && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'))
        {
            let mut j = i + 1;
            let mut hashes = 0usize;
            while j < n && bytes[j] == b'#' {
                hashes += 1;
                j += 1;
            }
            if j < n && bytes[j] == b'"' {
                let end_seq = format!("\"{}", "#".repeat(hashes));
                let stop = src[j + 1..]
                    .find(&end_seq)
                    .map_or(n, |rel| j + 1 + rel + end_seq.len());
                for ch in src[i..stop].chars() {
                    out.push(if ch == '\n' { '\n' } else { ' ' });
                }
                i = stop;
                continue;
            }
        }
        if b == b'"' {
            out.push(' ');
            i += 1;
            while i < n {
                let cur = bytes[i];
                if cur == b'\\' && i + 1 < n {
                    out.push_str("  ");
                    i += 2;
                    continue;
                }
                out.push(if cur == b'\n' { '\n' } else { ' ' });
                i += 1;
                if cur == b'"' {
                    break;
                }
            }
            continue;
        }
        if b == b'\'' {
            if i + 1 < n && bytes[i + 1] == b'\\' {
                if let Some(rel) = src[i + 2..].find('\'') {
                    let end_q = i + 2 + rel;
                    if end_q - i <= 12 && !src[i..end_q].contains('\n') {
                        for _ in i..=end_q {
                            out.push(' ');
                        }
                        i = end_q + 1;
                        continue;
                    }
                }
            } else if i + 2 < n && bytes[i + 2] == b'\'' && bytes[i + 1] != b'\n' {
                out.push_str("   ");
                i += 3;
                continue;
            }
        }
        let Some(ch) = src[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn extract_fn_bodies(clean: &str) -> Vec<(String, &str)> {
    let bytes = clean.as_bytes();
    let n = bytes.len();
    let mut out = Vec::new();
    let mut line_start = 0usize;

    while line_start < n {
        let line_end = clean[line_start..]
            .find('\n')
            .map_or(n, |rel| line_start + rel);
        let line = &clean[line_start..line_end];
        if let Some((fn_name, open_paren_rel)) = parse_fn_header_on_line(line) {
            let mut i = line_start + open_paren_rel + 1;
            let mut pdepth = 1usize;
            while i < n && pdepth > 0 {
                if bytes[i] == b'(' {
                    pdepth += 1;
                } else if bytes[i] == b')' {
                    pdepth -= 1;
                }
                i += 1;
            }
            let brace = clean[i..].find('{').map(|rel| i + rel);
            let semi = clean[i..].find(';').map(|rel| i + rel);
            if let Some(brace_pos) = brace
                && semi.is_none_or(|s| brace_pos < s)
            {
                let mut depth = 0usize;
                let mut j = brace_pos;
                while j < n {
                    if bytes[j] == b'{' {
                        depth += 1;
                    } else if bytes[j] == b'}' {
                        depth -= 1;
                        if depth == 0 {
                            out.push((fn_name, &clean[brace_pos..=j]));
                            break;
                        }
                    }
                    j += 1;
                }
            }
        }
        line_start = if line_end < n { line_end + 1 } else { n };
    }
    out
}

fn parse_fn_header_on_line(line: &str) -> Option<(String, usize)> {
    let bytes = line.as_bytes();
    let n = bytes.len();
    let mut i = 0usize;
    while i < n && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    if line[i..].starts_with("pub") {
        let after_pub = i + 3;
        if after_pub < n && bytes[after_pub] == b'(' {
            let close = line[after_pub..].find(')')? + after_pub;
            i = close + 1;
        } else if after_pub < n && bytes[after_pub].is_ascii_whitespace() {
            i = after_pub;
        }
        while i < n && (bytes[i] == b' ' || bytes[i] == b'\t') {
            i += 1;
        }
    }
    if line[i..].starts_with("async") && bytes.get(i + 5).is_some_and(u8::is_ascii_whitespace) {
        i += 5;
        while i < n && (bytes[i] == b' ' || bytes[i] == b'\t') {
            i += 1;
        }
    }
    if !line[i..].starts_with("fn") || !bytes.get(i + 2).is_some_and(u8::is_ascii_whitespace) {
        return None;
    }
    i += 2;
    while i < n && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    let name_start = i;
    while i < n && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
        i += 1;
    }
    if i == name_start {
        return None;
    }
    let fn_name = line[name_start..i].to_string();
    while i < n && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    if i < n && bytes[i] == b'<' {
        let mut gdepth = 0usize;
        while i < n {
            if bytes[i] == b'<' {
                gdepth += 1;
            } else if bytes[i] == b'>' {
                gdepth = gdepth.saturating_sub(1);
                if gdepth == 0 {
                    i += 1;
                    break;
                }
            }
            i += 1;
        }
        while i < n && (bytes[i] == b' ' || bytes[i] == b'\t') {
            i += 1;
        }
    }
    if i < n && bytes[i] == b'(' {
        Some((fn_name, i))
    } else {
        None
    }
}
