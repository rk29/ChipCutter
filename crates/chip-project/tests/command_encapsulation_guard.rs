//! Workspace-wide compile-time & static encapsulation ratchet guard (`p53-m5`, tightened `p55-m5`, `p56-m5`, `p57-m5`, `p58-m5`).
//!
//! Enforces permanent architectural invariants for ChipCutter's Command-Based Core
//! Architecture (`ProjectSession` / `ProjectCommand`):
//! 1. Zero references to the 51 remaining uniquely-named `pub(crate)`-locked Lifecycle, Core CAM,
//!    Workholding, Placement, Project/Tool, 2D Sketch, CAD Models/Reload, & Runtime Pipeline
//!    helpers outside `crates/chip-project/` (plus `ProjectDocument::tool_mut`,
//!    `ProjectDocument::sort_tools_deterministically`, and `JobDispatcher::dispatch_operations`
//!    enforced at compile time via `pub(crate)`).
//! 2. Zero direct `.setups.{push,remove}(`, `.operations.{push,remove}(`,
//!    `.avoid_regions.{push,remove,insert}(`, `.fixtures.{push,remove,insert}(`,
//!    `.part_placements.{push,remove}(`, `.part_patterns.{push,remove}(`,
//!    `.sketches.{push,remove,insert}(`, `.entities.{push,remove,insert,retain}(`,
//!    `.models.{push,remove,insert,retain}(`, project `.tools.{push,remove,retain}(`, or
//!    `.suppressed =` assignments in production front-end code (`chip-gui`, `chip-cli`, `chip-mcp`),
//!    with `NON_LIFECYCLE_ALLOWLIST = &[]`.
//! 3. Permanent `0 / 0 / 0 / 0` lockout on transitional escape hatches
//!    (`legacy_doc_mut`, `legacy_doc_and_history_mut`, `&mut ProjectDocument`, `let mut proj`)
//!    across `chip-gui`, `chip-cli`, and `chip-mcp`, plus a workspace-wide ban ensuring
//!    deleted escape hatches and zero-caller legacy helpers never reappear anywhere under `crates/`.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

const LOCKED_COMMAND_HELPERS: &[&str] = &[
    // Setup & Operation Lifecycle (8)
    "add_setup_in_project",
    "duplicate_setup_in_project",
    "move_setup_to_slot_in_project",
    "create_default_operation_in_setup",
    "create_adaptive_2d_operation_in_setup",
    "duplicate_operation_in_setup",
    "delete_operation_in_setup",
    "move_operation_to_slot",
    // D1 Setup Config (1)
    "apply_setup_stock_transform",
    // D3 Keep-Out Regions (2)
    "move_avoid_region_to_slot_in_project",
    "next_shared_avoid_id_and_name",
    // D2 Operation Config & Advisor (1)
    "materialize_derived_preset_for_op",
    // D4 Workholding Fixtures, Plate Hardware, & Wizards (15)
    "add_fixture_preset_in_setup",
    "add_rotary_module_fixture_in_setup",
    "insert_vise_preset_in_setup",
    "add_vise_preset_in_setup",
    "insert_vblock_fixture_in_setup",
    "insert_parallels_fixture_in_setup",
    "add_parallels_fixture_in_setup",
    "insert_block123_fixture_in_setup",
    "duplicate_fixture_in_setup",
    "move_fixture_to_slot_in_project",
    "apply_flip_jig_plan",
    "apply_soft_jaw_plan",
    "apply_fixture_plate_workflow_plan",
    "snapshot_rest_upstream_ids",
    "next_unique_setup_id",
    // D5 Part Placements, Model Pose, Arrange/Align, Patterns, & Sheet Nesting (10)
    "mark_setup_and_carryover_dependents_dirty",
    "apply_setup_model_transform",
    "seed_setup_part_placements_for_parts",
    "arrange_setup_parts",
    "align_setup_parts",
    "apply_part_pattern",
    "remove_part_pattern",
    "rebuild_pattern_placements",
    "nest_setup_sheet",
    "next_pattern_id",
    // D7 Project Properties, Tool Library, Material Presets, & Machine Swap (4; plus
    // `ProjectDocument::tool_mut` compile-time locked via `pub(crate)`)
    "apply_matching_presets_for_material",
    "remove_tool_if_unused",
    "prune_unused_tools",
    "apply_machine_tool_swap",
    // D6 2D Sketches, Typography, Vector Import, & Sketch Transforms (2)
    "move_sketch_to_slot_in_project",
    "reevaluate_sketches",
    // D8 CAD Models, Machine Defaults, & Associative Reload (3 uniquely-named +
    // `ProjectDocument::sort_tools_deterministically` compile-time locked via `pub(crate)`)
    "apply_model_transform",
    "apply_machine_defaults",
    "rebind_project_to_reloaded_cad",
    // D9 Runtime Pipeline Reconciliation & Blocking Generation (5 uniquely-named +
    // `JobDispatcher::dispatch_operations` compile-time locked via `pub(crate)`)
    "reconcile_project_statuses",
    "poll_events",
    "generate_project_blocking",
    "generate_project_blocking_in_dir",
    "generate_project_blocking_with_parts",
];

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

fn rel_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) => panic!("failed to read '{}': {e}", dir.display()),
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

fn is_test_source_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    name == "tests.rs" || name.ends_with("_tests.rs")
}

/// Strips trailing `//` comments (ignoring `//` inside simple string literals).
fn strip_line_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_str = false;
    let mut escaped = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_str = true;
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            return &line[..i];
        }
        i += 1;
    }
    line
}

/// Yields `(1_based_line_no, code_without_line_comments)` for all production lines outside
/// `#[cfg(test)]` items/modules.
fn production_code_lines(source: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut pending_cfg_test = false;
    let mut in_cfg_test = false;
    let mut brace_depth: i32 = 0;

    for (idx, raw_line) in source.lines().enumerate() {
        let code = strip_line_comment(raw_line);
        let trimmed = code.trim();

        if !in_cfg_test {
            if trimmed.starts_with("#[cfg(test)]") {
                pending_cfg_test = true;
                continue;
            }
            if pending_cfg_test {
                if trimmed.is_empty() || trimmed.starts_with("#[") {
                    continue;
                }
                if trimmed.starts_with("mod ") && trimmed.ends_with(';') {
                    pending_cfg_test = false;
                    continue;
                }
                in_cfg_test = true;
                brace_depth = 0;
            } else {
                out.push((idx + 1, code));
                continue;
            }
        }

        if in_cfg_test {
            let opens = code.bytes().filter(|&b| b == b'{').count() as i32;
            let closes = code.bytes().filter(|&b| b == b'}').count() as i32;
            brace_depth += opens - closes;
            if brace_depth <= 0 && (opens > 0 || closes > 0 || trimmed.ends_with(';')) {
                in_cfg_test = false;
                pending_cfg_test = false;
            }
        }
    }
    out
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn count_identifier_occurrences(haystack: &str, ident: &str) -> usize {
    let hb = haystack.as_bytes();
    let nb = ident.as_bytes();
    if nb.is_empty() || nb.len() > hb.len() {
        return 0;
    }
    let mut count = 0usize;
    let mut start = 0usize;
    while let Some(rel) = haystack[start..].find(ident) {
        let pos = start + rel;
        let before_ok = pos == 0 || !is_ident_byte(hb[pos - 1]);
        let after_idx = pos + nb.len();
        let after_ok = after_idx >= hb.len() || !is_ident_byte(hb[after_idx]);
        if before_ok && after_ok {
            count += 1;
        }
        start = pos + nb.len();
    }
    count
}

fn has_suppressed_assignment(code: &str) -> bool {
    let bytes = code.as_bytes();
    let needle = ".suppressed";
    let mut start = 0usize;
    while let Some(rel) = code[start..].find(needle) {
        let pos = start + rel + needle.len();
        let rest = &bytes[pos..];
        let mut j = 0usize;
        while j < rest.len() && rest[j].is_ascii_whitespace() {
            j += 1;
        }
        if j < rest.len() && rest[j] == b'=' {
            let next = rest.get(j + 1).copied();
            if next != Some(b'=') && next != Some(b'>') {
                return true;
            }
        }
        start = pos;
    }
    false
}

fn has_project_tools_collection_mutation(code: &str) -> Option<&'static str> {
    for pat in [".tools.push(", ".tools.remove(", ".tools.retain("] {
        let mut start = 0usize;
        while let Some(rel) = code[start..].find(pat) {
            let pos = start + rel;
            let prefix = code[..pos].trim_end();
            // Legitimate global `ToolLibrary` (`global_lib`, `global_tools`, `user_global_tools`)
            // and `MachineDefinition` (`dst` in `machine_manager.rs`) mutations are NOT embedded
            // `ProjectDocument.tools` writes.
            let is_non_project_library = prefix.ends_with("global_tools")
                || prefix.ends_with("global_lib")
                || prefix.ends_with("user_global_tools")
                || prefix.ends_with("dst");
            if !is_non_project_library {
                return Some(pat);
            }
            start = pos + pat.len();
        }
    }
    None
}

/// Strips trailing `//` comments and replaces string-literal contents with spaces so static
/// identifier guards never false-positive on diagnostic text or sibling guard string patterns.
fn strip_line_comment_and_strings(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut in_str = false;
    let mut escaped = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
                out.push('"');
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_str = true;
            out.push('"');
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            break;
        }
        let Some(ch) = line[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

#[test]
fn locked_lifecycle_helpers_never_escape_chip_project() {
    let root = workspace_root();
    let crates_dir = root.join("crates");
    let chip_project_dir = crates_dir.join("chip-project");

    let mut files = Vec::new();
    collect_rs_files(&crates_dir, &mut files);

    let mut violations = Vec::new();
    for file in files {
        if file.starts_with(&chip_project_dir) {
            continue;
        }
        let src = fs::read_to_string(&file)
            .unwrap_or_else(|e| panic!("failed to read '{}': {e}", file.display()));
        let rel = rel_path(&root, &file);
        for (line_no, raw_line) in src.lines().enumerate() {
            let code = strip_line_comment_and_strings(raw_line);
            for &helper in LOCKED_COMMAND_HELPERS {
                if count_identifier_occurrences(&code, helper) > 0 {
                    violations.push(format!(
                        "{rel}:{}: locked helper `{helper}` referenced outside `chip-project`",
                        line_no + 1
                    ));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "Encapsulation violation: locked Setup/Operation/Model/Pipeline helper(s) referenced outside `crates/chip-project/`:\n  - {}",
        violations.join("\n  - ")
    );
}

#[test]
fn frontends_have_zero_direct_lifecycle_mutations() {
    // Zero allowlisted direct collection or suppression mutations across all production front-ends.
    const NON_LIFECYCLE_ALLOWLIST: &[(&str, usize, &str)] = &[];

    let root = workspace_root();
    let mut hits_by_file: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for crate_name in ["chip-gui", "chip-cli", "chip-mcp"] {
        let src_dir = root.join("crates").join(crate_name).join("src");
        let mut files = Vec::new();
        collect_rs_files(&src_dir, &mut files);
        for file in files {
            if is_test_source_file(&file) {
                continue;
            }
            let src = fs::read_to_string(&file)
                .unwrap_or_else(|e| panic!("failed to read '{}': {e}", file.display()));
            let rel = rel_path(&root, &file);
            for (line_no, code) in production_code_lines(&src) {
                let mut matched = None;
                for pat in [
                    ".setups.push(",
                    ".setups.remove(",
                    ".operations.push(",
                    ".operations.remove(",
                    ".avoid_regions.push(",
                    ".avoid_regions.remove(",
                    ".avoid_regions.insert(",
                    ".fixtures.push(",
                    ".fixtures.remove(",
                    ".fixtures.insert(",
                    ".part_placements.push(",
                    ".part_placements.remove(",
                    ".part_patterns.push(",
                    ".part_patterns.remove(",
                    ".sketches.push(",
                    ".sketches.remove(",
                    ".sketches.insert(",
                    ".entities.push(",
                    ".entities.remove(",
                    ".entities.insert(",
                    ".entities.retain(",
                    ".models.push(",
                    ".models.remove(",
                    ".models.insert(",
                    ".models.retain(",
                ] {
                    if code.contains(pat) {
                        matched = Some(pat);
                        break;
                    }
                }
                if matched.is_none() {
                    matched = has_project_tools_collection_mutation(code);
                }
                if matched.is_none() && has_suppressed_assignment(code) {
                    matched = Some(".suppressed =");
                }
                if let Some(pat) = matched {
                    hits_by_file
                        .entry(rel.clone())
                        .or_default()
                        .push(format!("{rel}:{line_no}: `{pat}` -> {}", code.trim()));
                }
            }
        }
    }

    let allow_map: BTreeMap<&str, (usize, &str)> = NON_LIFECYCLE_ALLOWLIST
        .iter()
        .map(|&(file, expected, reason)| (file, (expected, reason)))
        .collect();

    let mut violations = Vec::new();
    for (file, hits) in &hits_by_file {
        match allow_map.get(file.as_str()) {
            None => {
                for h in hits {
                    violations.push(format!("NEW direct lifecycle mutation: {h}"));
                }
            }
            Some(&(expected, reason)) if hits.len() > expected => {
                violations.push(format!(
                    "{file}: {} direct mutation hit(s) exceed allowlisted {expected} ({reason}):\n    {}",
                    hits.len(),
                    hits.join("\n    ")
                ));
            }
            Some(_) => {}
        }
    }

    // Zero stale allowlist entries: every allowlist entry must match its exact expected count.
    for &(file, expected, reason) in NON_LIFECYCLE_ALLOWLIST {
        let actual = hits_by_file.get(file).map_or(0, Vec::len);
        if actual != expected {
            violations.push(format!(
                "STALE allowlist entry for {file}: expected {expected} hit(s) ({reason}), found {actual} — tighten or remove allowlist entry"
            ));
        }
    }

    assert!(
        violations.is_empty(),
        "Direct front-end lifecycle mutation audit failed:\n  - {}",
        violations.join("\n  - ")
    );
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct EscapeHatchCounts {
    legacy_doc_mut: usize,
    legacy_doc_and_history_mut: usize,
    mut_project_document: usize,
    let_mut_proj: usize,
}

fn measure_crate_escape_hatches(root: &Path, crate_name: &str) -> EscapeHatchCounts {
    let src_dir = root.join("crates").join(crate_name).join("src");
    let mut files = Vec::new();
    collect_rs_files(&src_dir, &mut files);

    let mut counts = EscapeHatchCounts {
        legacy_doc_mut: 0,
        legacy_doc_and_history_mut: 0,
        mut_project_document: 0,
        let_mut_proj: 0,
    };

    for file in files {
        if is_test_source_file(&file) {
            continue;
        }
        let src = fs::read_to_string(&file)
            .unwrap_or_else(|e| panic!("failed to read '{}': {e}", file.display()));
        for (_, code) in production_code_lines(&src) {
            counts.legacy_doc_mut += count_identifier_occurrences(code, "legacy_doc_mut");
            counts.legacy_doc_and_history_mut +=
                count_identifier_occurrences(code, "legacy_doc_and_history_mut");
            counts.mut_project_document += code.matches("&mut ProjectDocument").count();
            counts.let_mut_proj += code.matches("let mut proj").count();
        }
    }

    counts
}

#[test]
fn transitional_escape_hatch_ceilings_never_regress() {
    // Permanent post-Phase-58 `0 / 0 / 0 / 0` lockout across all three user-facing front-ends.
    let ceilings: &[(&str, EscapeHatchCounts)] = &[
        (
            "chip-gui",
            EscapeHatchCounts {
                legacy_doc_mut: 0,
                legacy_doc_and_history_mut: 0,
                mut_project_document: 0,
                let_mut_proj: 0,
            },
        ),
        (
            "chip-cli",
            EscapeHatchCounts {
                legacy_doc_mut: 0,
                legacy_doc_and_history_mut: 0,
                mut_project_document: 0,
                let_mut_proj: 0,
            },
        ),
        (
            "chip-mcp",
            EscapeHatchCounts {
                legacy_doc_mut: 0,
                legacy_doc_and_history_mut: 0,
                mut_project_document: 0,
                let_mut_proj: 0,
            },
        ),
    ];

    let root = workspace_root();
    let mut violations = Vec::new();

    for &(crate_name, max) in ceilings {
        let actual = measure_crate_escape_hatches(&root, crate_name);
        eprintln!(
            "[encapsulation-ratchet] {crate_name}: legacy_doc_mut={}/{} legacy_doc_and_history_mut={}/{} &mut_ProjectDocument={}/{} let_mut_proj={}/{}",
            actual.legacy_doc_mut,
            max.legacy_doc_mut,
            actual.legacy_doc_and_history_mut,
            max.legacy_doc_and_history_mut,
            actual.mut_project_document,
            max.mut_project_document,
            actual.let_mut_proj,
            max.let_mut_proj,
        );
        if actual.legacy_doc_mut > max.legacy_doc_mut {
            violations.push(format!(
                "{crate_name}: `legacy_doc_mut` regressed to {} (ceiling {})",
                actual.legacy_doc_mut, max.legacy_doc_mut
            ));
        }
        if actual.legacy_doc_and_history_mut > max.legacy_doc_and_history_mut {
            violations.push(format!(
                "{crate_name}: `legacy_doc_and_history_mut` regressed to {} (ceiling {})",
                actual.legacy_doc_and_history_mut, max.legacy_doc_and_history_mut
            ));
        }
        if actual.mut_project_document > max.mut_project_document {
            violations.push(format!(
                "{crate_name}: `&mut ProjectDocument` regressed to {} (ceiling {})",
                actual.mut_project_document, max.mut_project_document
            ));
        }
        if actual.let_mut_proj > max.let_mut_proj {
            violations.push(format!(
                "{crate_name}: `let mut proj` regressed to {} (ceiling {})",
                actual.let_mut_proj, max.let_mut_proj
            ));
        }
    }

    assert!(
        violations.is_empty(),
        "Transitional escape-hatch ratchet ceiling(s) breached:\n  - {}",
        violations.join("\n  - ")
    );
}

#[test]
fn zero_duplicated_simulated_stock_probers_outside_stock_and_sim() {
    // Permanent single-prober invariant (Phase 54): simulated-stock ray/tab/rotary-U-zone probers
    // live strictly inside `crates/chip-stock/` and `crates/chip-sim/` and are consumed through
    // `ProjectSession::query(ProjectQuery::ProbeSimulatedStock { .. })`. Zero duplicated prober
    // functions may exist in `chip-gui`, `chip-cli`, `chip-mcp`, `chip-bdd`, or any other crate.
    const FORBIDDEN_PROBER_FNS: &[&str] = &[
        "fn probe_tridexel_ray",
        "fn probe_heightfield_ray",
        "fn evaluate_rotary_u_zones",
        "fn verify_setup_tabs",
    ];

    let root = workspace_root();
    let crates_dir = root.join("crates");
    let chip_stock_dir = crates_dir.join("chip-stock");
    let chip_sim_dir = crates_dir.join("chip-sim");

    let mut files = Vec::new();
    let entries = fs::read_dir(&crates_dir)
        .unwrap_or_else(|e| panic!("failed to read '{}': {e}", crates_dir.display()));
    let mut crate_dirs: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    crate_dirs.sort();
    for cdir in crate_dirs {
        if cdir == chip_stock_dir || cdir == chip_sim_dir {
            continue;
        }
        let src_dir = cdir.join("src");
        if src_dir.is_dir() {
            collect_rs_files(&src_dir, &mut files);
        }
    }

    let mut violations = Vec::new();
    for file in files {
        if is_test_source_file(&file) {
            continue;
        }
        let src = fs::read_to_string(&file)
            .unwrap_or_else(|e| panic!("failed to read '{}': {e}", file.display()));
        let rel = rel_path(&root, &file);
        for (line_no, code) in production_code_lines(&src) {
            for &pat in FORBIDDEN_PROBER_FNS {
                if code.contains(pat) {
                    violations.push(format!(
                        "{rel}:{line_no}: duplicated simulated-stock prober `{pat}` outside `crates/chip-stock/` & `crates/chip-sim/`"
                    ));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "Duplicated simulated-stock prober(s) detected outside `chip-stock` / `chip-sim`:\n  - {}",
        violations.join("\n  - ")
    );
}

#[test]
fn legacy_escape_hatches_and_project_mut_deleted_workspace_wide() {
    // Permanent compile-time lockout invariant: `legacy_doc_mut`, `legacy_doc_and_history_mut`,
    // `legacy_history_mut`, `simulate_setup_with_options_headless`, and `.project_mut(` /
    // `fn project_mut` must never reappear anywhere under `crates/`.
    const DELETED_IDENTIFIERS: &[&str] = &[
        "legacy_doc_mut",
        "legacy_doc_and_history_mut",
        "legacy_history_mut",
        "simulate_setup_with_options_headless",
        // Zero-caller legacy `pub(crate)` helpers permanently deleted from `chip-project`:
        "mark_shared_avoid_dependents_dirty",
        "promote_local_avoid_to_shared",
        "create_and_link_shared_avoid",
        "detach_shared_avoid_to_local",
        "toggle_shared_avoid_link",
        "set_shared_avoid_for_all_setup_ops",
        "add_fixture_plate_in_setup",
        "add_vblock_fixture_in_setup",
        "add_block123_fixture_in_setup",
        "add_plate_dowel_pin",
        "update_plate_dowel_pin",
        "add_plate_clamp",
        "update_plate_clamp",
        "remove_plate_hardware",
        "apply_setup_part_placement",
        "seed_setup_part_placements",
        "avoid_region_mut",
        "remove_avoid_region",
        "sync_tool_from_global",
        "invalidate_changed_rest_dependents",
        "mark_ops_dirty_with_rest",
        "mark_sketch_dependent_ops_dirty",
        "move_sketch_entity_to_slot_in_project",
        "duplicate_sketch_in_project",
        "add_sketch_entity_preset_in_project",
        "duplicate_sketch_entity_in_sketch",
    ];

    let root = workspace_root();
    let crates_dir = root.join("crates");
    let self_file = root.join("crates/chip-project/tests/command_encapsulation_guard.rs");

    let mut files = Vec::new();
    collect_rs_files(&crates_dir, &mut files);

    let mut violations = Vec::new();
    for file in files {
        if file == self_file {
            continue;
        }
        let src = fs::read_to_string(&file)
            .unwrap_or_else(|e| panic!("failed to read '{}': {e}", file.display()));
        let rel = rel_path(&root, &file);
        for (line_no, raw_line) in src.lines().enumerate() {
            let code = strip_line_comment_and_strings(raw_line);
            for &ident in DELETED_IDENTIFIERS {
                if count_identifier_occurrences(&code, ident) > 0 {
                    violations.push(format!(
                        "{rel}:{}: deleted escape hatch `{ident}` reappeared",
                        line_no + 1
                    ));
                }
            }
            if code.contains(".project_mut(") || code.contains("fn project_mut(") {
                violations.push(format!(
                    "{rel}:{}: deleted escape hatch `project_mut` reappeared",
                    line_no + 1
                ));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "Deleted escape-hatch symbol(s) reappeared in workspace:\n  - {}",
        violations.join("\n  - ")
    );
}

fn contains_bdd_world_project_mut(code: &str) -> bool {
    let bytes = code.as_bytes();
    let amp_needle = "&mut world.project";
    let mut amp_start = 0usize;
    while let Some(rel) = code[amp_start..].find(amp_needle) {
        let after = amp_start + rel + amp_needle.len();
        if after >= bytes.len() || !is_ident_byte(bytes[after]) {
            return true;
        }
        amp_start = after;
    }
    let needle = "world.project";
    let mut start = 0usize;
    while let Some(rel) = code[start..].find(needle) {
        let pos = start + rel;
        let before_ok = pos == 0 || !is_ident_byte(bytes[pos - 1]);
        let after = pos + needle.len();
        let after_ok = after >= bytes.len() || !is_ident_byte(bytes[after]);
        if before_ok && after_ok {
            let tail = &code[after..];
            if tail.contains(".as_mut(")
                || tail.trim_start().starts_with('=') && !tail.trim_start().starts_with("==")
            {
                return true;
            }
            for mut_prefix in [
                ".push(",
                ".remove(",
                ".clear(",
                ".retain(",
                ".insert(",
                ".swap(",
                ".sort(",
                ".truncate(",
                ".ensure_",
                ".mark_",
                ".set_",
                ".apply_",
                ".update_",
                ".toggle_",
                ".add_",
                ".delete_",
                ".duplicate_",
                ".move_",
                ".rename_",
            ] {
                if tail.contains(mut_prefix) {
                    return true;
                }
            }
        }
        start = after;
    }
    false
}

fn contains_bdd_internal_peek(code: &str) -> Option<&'static str> {
    if count_identifier_occurrences(code, "world.sim_results") > 0 {
        return Some("world.sim_results");
    }
    [
        "final_stock.sample_stock_z",
        "sample_stock_z(",
        "final_stock.ray_intersect",
        "ray_intersect(",
        "world.toolpath_cache.get_for_operation",
        ".segments_wcs",
        "world.cad_doc.aabb_mm",
        ".resolve_with_sketches",
        ".exact_aabb(",
        "radius_at_z(",
        "sim_plan.probe_rays",
        "sim_plan.verify_tabs",
        "sim_plan.rotary_u_zones",
        "in_process_verify_tabs",
    ]
    .into_iter()
    .find(|pat| code.contains(pat))
}

#[test]
fn bdd_surface_has_zero_direct_peeks_or_project_mut() {
    // Permanent 4th-surface (`chip-bdd`) lockout matching `scripts/command_burndown.py`:
    // `world_project_mut == 0`, `internal_peeks == 0`, and `locked_lifecycle_helpers == 0`
    // across all production `crates/chip-bdd/src/{steps,driver}/`.
    const LIFECYCLE_HELPERS: &[&str] = &[
        "add_setup_in_project",
        "duplicate_setup_in_project",
        "move_setup_to_slot_in_project",
        "create_default_operation_in_setup",
        "create_adaptive_2d_operation_in_setup",
        "duplicate_operation_in_setup",
        "delete_operation_in_setup",
        "move_operation_to_slot",
    ];

    let root = workspace_root();
    let mut files = Vec::new();
    collect_rs_files(&root.join("crates/chip-bdd/src/steps"), &mut files);
    collect_rs_files(&root.join("crates/chip-bdd/src/driver"), &mut files);

    let mut world_project_mut = 0usize;
    let mut internal_peeks = 0usize;
    let mut locked_lifecycle_helpers = 0usize;
    let mut violations = Vec::new();

    for file in files {
        if is_test_source_file(&file) {
            continue;
        }
        let src = fs::read_to_string(&file)
            .unwrap_or_else(|e| panic!("failed to read '{}': {e}", file.display()));
        let rel = rel_path(&root, &file);
        for (line_no, code) in production_code_lines(&src) {
            if contains_bdd_world_project_mut(code) {
                world_project_mut += 1;
                violations.push(format!(
                    "[world_project_mut] {rel}:{line_no}: {}",
                    code.trim()
                ));
            }
            if let Some(pat) = contains_bdd_internal_peek(code) {
                internal_peeks += 1;
                violations.push(format!(
                    "[internal_peek `{pat}`] {rel}:{line_no}: {}",
                    code.trim()
                ));
            }
            for &helper in LIFECYCLE_HELPERS {
                let n = count_identifier_occurrences(code, helper);
                if n > 0 {
                    locked_lifecycle_helpers += n;
                    violations.push(format!(
                        "[locked_lifecycle_helper `{helper}`] {rel}:{line_no}: {}",
                        code.trim()
                    ));
                }
            }
        }
    }

    eprintln!(
        "[encapsulation-ratchet] chip-bdd: world_project_mut={world_project_mut}/0 internal_peeks={internal_peeks}/0 locked_lifecycle_helpers={locked_lifecycle_helpers}/0"
    );

    assert!(
        violations.is_empty(),
        "4th-surface (`chip-bdd`) 0-direct-site lockout breached ({} violation(s)):\n  - {}",
        violations.len(),
        violations.join("\n  - ")
    );
}

#[test]
fn frontends_have_zero_raw_library_disk_writers_or_global_tools_mut() {
    // Permanent lockout ensuring GUI, CLI, and MCP route all global tool library, user machine
    // profile, and user post-processor profile mutations exclusively through `ToolLibrarySession`,
    // `MachineLibrarySession`, and `PostProfileSession` — never calling raw disk writers or the
    // retired `global_tools_mut()` escape hatch directly.
    const FORBIDDEN_FRONTEND_CALLS: &[&str] = &[
        "save_user_global_tool_library",
        "save_user_global_tool_library_to",
        "save_user_machine",
        "save_user_machine_in",
        "delete_user_machine",
        "delete_user_machine_in",
        "save_user_post_profile",
        "save_user_post_profile_in",
        "delete_user_post_profile",
        "delete_user_post_profile_in",
        "global_tools_mut",
    ];

    let root = workspace_root();
    let mut violations = Vec::new();

    for crate_name in ["chip-gui", "chip-cli", "chip-mcp"] {
        let src_dir = root.join("crates").join(crate_name).join("src");
        let mut files = Vec::new();
        collect_rs_files(&src_dir, &mut files);
        for file in files {
            if is_test_source_file(&file) {
                continue;
            }
            let src = fs::read_to_string(&file)
                .unwrap_or_else(|e| panic!("failed to read '{}': {e}", file.display()));
            let rel = rel_path(&root, &file);
            for (line_no, code) in production_code_lines(&src) {
                let clean = strip_line_comment_and_strings(code);
                for &ident in FORBIDDEN_FRONTEND_CALLS {
                    if count_identifier_occurrences(&clean, ident) > 0 {
                        violations.push(format!(
                            "{rel}:{line_no}: forbidden raw library writer or retired accessor `{ident}` in production front-end"
                        ));
                    }
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "Front-end library command encapsulation guard failed ({} violation(s)):\n  - {}",
        violations.len(),
        violations.join("\n  - ")
    );
}
