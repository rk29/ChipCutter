//! Mechanical BDD Honesty & Clarity Static Guardrails (`16` automated checks).
//!
//! Enforces `behavior/RULES.md` across `behavior/**/*.feature`, `crates/chip-bdd/src/`,
//! `crates/chip-bdd/tests/`, `StepRegistry`, `AGENTS.md`, and `specs/12-behavior-testing.md` on
//! every `cargo test --locked -p chip-bdd` run so Wave 2 milestones (`p48-m2`–`p48-m5`) can only
//! burn down per-domain allowlists to `0` and can NEVER introduce regressions.

mod driver_fanout;
mod gherkin_clarity;

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use chip_bdd::catalog::ALL_SCENARIOS;

pub(crate) fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

pub(crate) fn steps_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/steps")
}

pub(crate) fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) => panic!("failed to read dir '{}': {e}", dir.display()),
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

pub(crate) fn rel_path_from(root: &Path, file: &Path) -> String {
    file.strip_prefix(root)
        .unwrap_or(file)
        .to_string_lossy()
        .replace('\\', "/")
}

pub(crate) fn read_source(file: &Path) -> String {
    match fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) => panic!("failed to read source file '{}': {e}", file.display()),
    }
}

/// Strips a trailing `#[cfg(test)]\nmod tests { ... }` unit-test section if present so static
/// step-body audits focus strictly on production BDD code.
pub(crate) fn production_source(src: &str) -> &str {
    if let Some(pos) = src.find("\n#[cfg(test)]\nmod tests") {
        &src[..pos]
    } else {
        src
    }
}

fn check_per_file_allowlist(
    audit_name: &str,
    counts: &BTreeMap<String, usize>,
    allowlist: &[(&str, usize, &str)],
) {
    let allowed: BTreeMap<&str, (usize, &str)> = allowlist
        .iter()
        .map(|&(file, max_n, owner)| (file, (max_n, owner)))
        .collect();
    let mut violations = Vec::new();
    for (file, &count) in counts {
        if count == 0 {
            continue;
        }
        match allowed.get(file.as_str()) {
            None => violations.push(format!(
                "{file}: {count} occurrence(s) (NEW violation; not on legacy allowlist)"
            )),
            Some(&(max_n, owner)) if count > max_n => violations.push(format!(
                "{file}: {count} occurrence(s) exceeds legacy ceiling {max_n} (scheduled cleanup: {owner})"
            )),
            Some(_) => {}
        }
    }
    if !violations.is_empty() {
        panic!(
            "CI honesty guard `{audit_name}` failed:\n  - {}",
            violations.join("\n  - ")
        );
    }
}

#[test]
fn frozen_macro_enum_variant_ceilings() {
    // Hard non-growth ceilings on legacy macro-enums. Wave 2 milestones ratchet these down as
    // bundled macros are retired; extending any of them fails CI immediately.
    // Phase 48 ratchet target: `OpPassModifier`: 112 -> <= 95 by `p48-m6` (retiring legacy
    // multi-project post/reach/rotary macros in `p48-m2` and `p48-m3`).
    let registry = chip_bdd::build_default_registry();
    let param_types = registry.param_types();
    let checks: &[(&str, usize, &str)] = &[
        (
            "OpPassModifier",
            112, // Ratchet target: 112 -> <= 95 by p48-m6 (never extend)
            "frozen macro-enum ceiling; ratchet down in p48-m2/p48-m3",
        ),
        ("CliWorkflowKind", 0, "retired workflow-macro enum"),
        ("McpToolGroup", 0, "retired workflow-macro enum"),
        ("InspectorTabKind", 0, "retired workflow-macro enum"),
        ("WorkspaceShortcutKind", 0, "retired workflow-macro enum"),
        ("GuiModalKind", 0, "retired workflow-macro enum"),
        ("SampleCategoryKind", 5, "shrunk ceiling; never extend"),
        ("InvalidAssetFixture", 10, "shrunk ceiling; never extend"),
    ];

    let mut violations = Vec::new();
    for &(name, ceiling, note) in checks {
        let actual = param_types.get(name).map_or(0, |spec| spec.variants.len());
        if actual > ceiling {
            violations.push(format!(
                "`{name}` has {actual} variants, exceeding honesty ceiling {ceiling} ({note})"
            ));
        }
    }
    assert!(
        violations.is_empty(),
        "Frozen macro-enum ceiling(s) breached:\n  - {}",
        violations.join("\n  - ")
    );
}

#[test]
fn no_single_variant_step_param_enums_and_enum_hygiene() {
    // Enum cohesion & reuse hygiene (per `behavior/RULES.md`):
    // - Zero single-variant StepParam enums allowed globally.
    // - Legacy >8-variant enums with >50% single-use variants are explicitly allowlisted below
    //   so no new catch-all enum can be introduced.
    const LEGACY_SINGLE_USE_HEAVY_ENUMS: &[&str] = &[
        "BoundaryModifier",    // frozen legacy ceiling; never extend
        "ImportAssetKind",     // legacy single-use-heavy enum
        "InvalidAssetFault",   // legacy single-use-heavy enum
        "InvalidAssetFixture", // legacy single-use-heavy enum
        "OpPassModifier",      // frozen macro-enum ceiling (ratchet target <= 95 by p48-m6)
        "SimDiagnosticKind",   // domain sim diagnostics
    ];

    let registry = chip_bdd::build_default_registry();
    if let Err(violations) =
        registry.audit_enum_hygiene(ALL_SCENARIOS, LEGACY_SINGLE_USE_HEAVY_ENUMS)
    {
        panic!(
            "StepParam enum hygiene audit failed ({}):\n  - {}",
            violations.len(),
            violations.join("\n  - ")
        );
    }
}

#[test]
fn no_direct_generate_project_blocking_in_steps() {
    // Zero direct `generate_project_blocking(` calls may exist in `steps/` (route via BddDriver).
    let root = steps_root();
    let mut files = Vec::new();
    collect_rs_files(&root, &mut files);

    let mut hits = Vec::new();
    for file in files {
        let src = read_source(&file);
        let code = production_source(&src);
        if code.contains("generate_project_blocking(") {
            hits.push(rel_path_from(&root, &file));
        }
    }
    assert!(
        hits.is_empty(),
        "Driver-routing violation: direct `generate_project_blocking(` found in steps/ (route via BddDriver): {:?}",
        hits
    );
}

#[test]
fn no_hand_rolled_driver_kind_match_in_steps() {
    // Zero hand-rolled `match world.driver_kind` blocks permitted anywhere in `steps/`.
    const LEGACY_DRIVER_KIND_MATCH_ALLOWLIST: &[(&str, usize, &str)] = &[];

    let root = steps_root();
    let mut files = Vec::new();
    collect_rs_files(&root, &mut files);

    let mut counts = BTreeMap::new();
    for file in files {
        let src = read_source(&file);
        let code = production_source(&src);
        let n = code.matches("match world.driver_kind").count();
        if n > 0 {
            counts.insert(rel_path_from(&root, &file), n);
        }
    }
    check_per_file_allowlist(
        "no_hand_rolled_driver_kind_match_in_steps",
        &counts,
        LEGACY_DRIVER_KIND_MATCH_ALLOWLIST,
    );
}

#[test]
fn no_driver_bypass_server_or_docgen_in_steps() {
    // Zero direct `McpServer::new` and `chip_cli::docgen` calls permitted in `steps/`.
    const LEGACY_MCP_SERVER_NEW_ALLOWLIST: &[(&str, usize, &str)] = &[];
    const LEGACY_DOCGEN_ALLOWLIST: &[(&str, usize, &str)] = &[];

    let root = steps_root();
    let mut files = Vec::new();
    collect_rs_files(&root, &mut files);

    let mut mcp_counts = BTreeMap::new();
    let mut docgen_counts = BTreeMap::new();
    for file in files {
        let src = read_source(&file);
        let code = production_source(&src);
        let rel = rel_path_from(&root, &file);
        let mcp_n = code.matches("McpServer::new").count();
        if mcp_n > 0 {
            mcp_counts.insert(rel.clone(), mcp_n);
        }
        let docgen_n = code.matches("chip_cli::docgen").count();
        if docgen_n > 0 {
            docgen_counts.insert(rel, docgen_n);
        }
    }

    check_per_file_allowlist(
        "no_direct_mcp_server_new_in_steps",
        &mcp_counts,
        LEGACY_MCP_SERVER_NEW_ALLOWLIST,
    );
    check_per_file_allowlist(
        "no_direct_chip_cli_docgen_in_steps",
        &docgen_counts,
        LEGACY_DOCGEN_ALLOWLIST,
    );
}

#[test]
fn no_direct_gui_internal_mutations_or_secondary_apps_in_steps() {
    // Zero `.project_mut()`, `.global_tools_mut()`, `.prefs_mut()`, and secondary
    // `new_headless_app()` / `::new_headless(` construction permitted anywhere in `steps/`.
    const LEGACY_GUI_MUT_ALLOWLIST: &[(&str, usize, &str)] = &[];
    const LEGACY_NEW_HEADLESS_ALLOWLIST: &[(&str, usize, &str)] = &[];

    let root = steps_root();
    let mut files = Vec::new();
    collect_rs_files(&root, &mut files);

    let mut mut_counts = BTreeMap::new();
    let mut headless_counts = BTreeMap::new();
    for file in files {
        let src = read_source(&file);
        let code = production_source(&src);
        let rel = rel_path_from(&root, &file);
        let mut_n = code.matches(".project_mut(").count()
            + code.matches(".global_tools_mut(").count()
            + code.matches(".prefs_mut(").count();
        if mut_n > 0 {
            mut_counts.insert(rel.clone(), mut_n);
        }
        let headless_n =
            code.matches("new_headless_app(").count() + code.matches("::new_headless(").count();
        if headless_n > 0 {
            headless_counts.insert(rel, headless_n);
        }
    }

    check_per_file_allowlist(
        "no_direct_gui_internal_mutations_in_steps",
        &mut_counts,
        LEGACY_GUI_MUT_ALLOWLIST,
    );
    check_per_file_allowlist(
        "no_secondary_new_headless_app_in_steps",
        &headless_counts,
        LEGACY_NEW_HEADLESS_ALLOWLIST,
    );
}

#[test]
fn try_interceptor_count_never_regresses() {
    // No hidden `try_*` side-channel interceptors (per `behavior/RULES.md`):
    // Track every `fn try_` function in `steps/` on a strictly shrinking allowlist.
    // Phase 48 ratchet target: `MAX_TOTAL_TRY_FNS`: 49 -> <= 35 by `p48-m6` as legacy
    // dual-project and pass-hook interceptors are retired across `p48-m2`–`p48-m5`.
    const MAX_TOTAL_TRY_FNS: usize = 49;
    const LEGACY_TRY_FN_ALLOWLIST: &[(&str, usize, &str)] = &[
        ("cad/mesh_formats_p44.rs", 2, "p48-m2"),
        ("cam_2d/mod.rs", 1, "legacy hook (never extend)"),
        (
            "cam_2d/tools_and_fusion.rs",
            1,
            "legacy hook (never extend)",
        ),
        (
            "cam_3d/extended_strategies_suite.rs",
            2,
            "legacy hook (never extend)",
        ),
        ("cam_boundaries/mod.rs", 4, "legacy hook (never extend)"),
        (
            "cam_boundaries/undercut_thread_sim.rs",
            1,
            "legacy hook (never extend)",
        ),
        ("cam_rotary/mod.rs", 9, "legacy hook (never extend)"),
        (
            "contextual/passes_setups_post.rs",
            2,
            "contextual enum sub-dispatch",
        ),
        ("fixture_plate.rs", 2, "legacy hook (never extend)"),
        ("keepout_reach/mod.rs", 3, "p48-m3"),
        ("keepout_reach/reach_advisor.rs", 4, "p48-m3"),
        (
            "orientation_workholding.rs",
            4,
            "legacy hook (never extend)",
        ),
        ("post/dialects_and_split.rs", 1, "p48-m2"),
        ("post/mod.rs", 1, "p48-m2"),
        ("post/profile_guards.rs", 1, "p48-m2"),
        ("post/thread_mill.rs", 1, "p48-m2"),
        ("project.rs", 1, "p48-m2"),
        ("project_p44.rs", 1, "p48-m2"),
        (
            "setups/expanded_workholding.rs",
            1,
            "legacy hook (never extend)",
        ),
        ("setups/mod.rs", 1, "legacy hook (never extend)"),
        ("simulation/mod.rs", 1, "p48-m2"),
        ("simulation/volumetric_and_collision.rs", 3, "p48-m2"),
        ("sketches.rs", 1, "p48-m3"),
        ("sketches_p44.rs", 1, "p48-m3"),
    ];

    let root = steps_root();
    let mut files = Vec::new();
    collect_rs_files(&root, &mut files);

    let mut counts = BTreeMap::new();
    let mut total = 0usize;
    for file in files {
        let src = read_source(&file);
        let code = production_source(&src);
        let n = code.matches("fn try_").count();
        if n > 0 {
            total += n;
            counts.insert(rel_path_from(&root, &file), n);
        }
    }
    assert!(
        total <= MAX_TOTAL_TRY_FNS,
        "Hidden `fn try_` interceptor ceiling breached: {total} exceeds ceiling {MAX_TOTAL_TRY_FNS} (Phase 48 target: <= 35 by p48-m6)"
    );
    check_per_file_allowlist(
        "try_interceptor_count_never_regresses",
        &counts,
        LEGACY_TRY_FN_ALLOWLIST,
    );
}

#[test]
fn no_unasserted_envelope_or_fallible_sweeps_in_steps() {
    // Truthful specs & zero unasserted sweeps (per `behavior/RULES.md`):
    // 1. Zero `AnalyticCutterEnvelope` or `let _ = env.` sweeps anywhere in `steps/`.
    // 2. Zero unasserted `let _ =` discards over fallible server/driver/CLI/geometry sweeps.
    const LEGACY_UNASSERTED_DISCARD_ALLOWLIST: &[(&str, usize, &str)] = &[];

    let root = steps_root();
    let mut files = Vec::new();
    collect_rs_files(&root, &mut files);

    let mut env_hits = Vec::new();
    let mut discard_counts = BTreeMap::new();
    for file in files {
        let src = read_source(&file);
        let code = production_source(&src);
        let rel = rel_path_from(&root, &file);

        if code.contains("AnalyticCutterEnvelope") || code.contains("let _ = env.") {
            env_hits.push(rel.clone());
        }

        let mut idx = 0usize;
        let mut unasserted = 0usize;
        while let Some(pos) = code[idx..].find("let _ =") {
            let start = idx + pos;
            let Some(semi_rel) = code[start..].find(';') else {
                break;
            };
            let stmt = &code[start..=(start + semi_rel)];
            idx = start + semi_rel + 1;

            let is_checked_with_q = stmt.trim_end().ends_with("?;");
            let flat: String = stmt.split_whitespace().collect::<Vec<_>>().join(" ");

            let is_double_result_import =
                flat.contains(".import_mesh(") || flat.contains(".open_project(");
            let is_unasserted_server_or_sweep = !is_checked_with_q
                && (flat.contains(".handle_request(")
                    || flat.contains(".handle_raw_message(")
                    || flat.contains(".handle_tool_call(")
                    || flat.contains("run_cli_ok(")
                    || flat.contains("run_cli_json(")
                    || flat.contains("dispatch_rpc(")
                    || flat.contains(".converted_to_mode(")
                    || flat.contains(".ray_intersect_wcs("));

            if is_double_result_import || is_unasserted_server_or_sweep {
                unasserted += 1;
            }
        }
        if unasserted > 0 {
            discard_counts.insert(rel, unasserted);
        }
    }

    assert!(
        env_hits.is_empty(),
        "Coverage-padding violation: `AnalyticCutterEnvelope` / `let _ = env.` sweep found in steps/: {:?}",
        env_hits
    );
    check_per_file_allowlist(
        "no_unasserted_fallible_discards_in_steps",
        &discard_counts,
        LEGACY_UNASSERTED_DISCARD_ALLOWLIST,
    );
}

#[test]
fn no_brittle_rule_number_citations() {
    // Referencing hygiene (per `PLANNING.md` & `behavior/RULES.md`):
    // Zero hardcoded numeric behavior-testing rule citations across `crates/chip-bdd/`,
    // `AGENTS.md`, and `specs/12-behavior-testing.md` (`0` allowlist entries from Day 1).
    let root = repo_root();
    let mut files = Vec::new();
    collect_rs_files(&root.join("crates/chip-bdd/src"), &mut files);
    collect_rs_files(&root.join("crates/chip-bdd/tests"), &mut files);
    files.push(root.join("crates/chip-bdd/build.rs"));
    files.push(root.join("AGENTS.md"));
    files.push(root.join("specs/12-behavior-testing.md"));

    let mut violations = Vec::new();
    for file in files {
        let content = read_source(&file);
        let rel = rel_path_from(&root, &file);
        for (line_idx, line) in content.lines().enumerate() {
            if contains_brittle_rule_number_citation(line) {
                violations.push(format!("{rel}:{}: {}", line_idx + 1, line.trim()));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "Brittle numeric behavior-testing rule citation(s) detected ({}); refer to `behavior/RULES.md` or a descriptive phrase instead:\n  - {}",
        violations.len(),
        violations.join("\n  - ")
    );
}

fn contains_brittle_rule_number_citation(line: &str) -> bool {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i + 5 < bytes.len() {
        let word_start = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
        if word_start && &bytes[i..i + 4] == b"Rule" {
            let mut j = i + 4;
            if j < bytes.len() && bytes[j] == b's' {
                j += 1;
            }
            if j + 1 < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'-') {
                let mut k = j;
                while k < bytes.len() && (bytes[k] == b' ' || bytes[k] == b'-') {
                    k += 1;
                }
                if k < bytes.len() && bytes[k].is_ascii_digit() {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}
