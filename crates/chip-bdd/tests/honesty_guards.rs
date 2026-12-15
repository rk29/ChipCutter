//! Rule 9 Mechanical BDD Honesty & Anti-Pattern Static Guardrails (`p45-m1`).
//!
//! Enforces `behavior/RULES.md` Rules 4, 7, 8, and 9 across `crates/chip-bdd/src/steps/` and
//! `StepRegistry` on every `cargo test --locked -p chip-bdd` run so Wave 2 milestones
//! (`p45-m2`–`p45-m7`) can only burn down legacy allowlist entries and can NEVER introduce new
//! macro-enum bloat, single-variant enums, driver bypasses, unasserted sweeps, GUI state-mutation
//! shortcuts, or `fn try_*` side-channel interceptors.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use chip_bdd::catalog::ALL_SCENARIOS;

fn steps_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/steps")
}

fn collect_step_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) => panic!("failed to read steps dir '{}': {e}", dir.display()),
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_step_rs_files(&path, out);
        } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

fn rel_step_path(root: &Path, file: &Path) -> String {
    file.strip_prefix(root)
        .unwrap_or(file)
        .to_string_lossy()
        .replace('\\', "/")
}

fn read_step_source(file: &Path) -> String {
    match fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) => panic!("failed to read step file '{}': {e}", file.display()),
    }
}

/// Strips a trailing `#[cfg(test)]\nmod tests { ... }` unit-test section if present so static
/// step-body audits focus strictly on production BDD step implementations.
fn production_step_source(src: &str) -> &str {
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
            "Rule 9 honesty guard `{audit_name}` failed:\n  - {}",
            violations.join("\n  - ")
        );
    }
}

#[test]
fn frozen_macro_enum_variant_ceilings() {
    // M1 & M7: Hard non-growth ceilings on legacy macro-enums. Wave 2 milestones may shrink or
    // completely retire these enums (missing -> 0 <= ceiling); extending any of them fails CI.
    let registry = chip_bdd::build_default_registry();
    let param_types = registry.param_types();
    let checks: &[(&str, usize, &str)] = &[
        (
            "OpPassModifier",
            113, // Ratcheted down from 118 in p45-m1 (retired 5 compound post/CAM macros)
            "M1 (frozen in p45-m1; never extend)",
        ),
        ("CliWorkflowKind", 6, "M7 / H6 (decomposed in p45-m5)"),
        ("McpToolGroup", 4, "M7 / H3 (decomposed in p45-m5)"),
        ("InspectorTabKind", 10, "M7 / H2 (decomposed in p45-m7)"),
        ("WorkspaceShortcutKind", 3, "M7 / H2 (decomposed in p45-m7)"),
        ("GuiModalKind", 14, "M7 / H2 (decomposed in p45-m7)"),
        ("SampleCategoryKind", 6, "M7 / H11 (cleaned in p45-m3)"),
        (
            "InvalidAssetFixture",
            11,
            "M7 / M2 (decomposed in p45-m2/p45-m3)",
        ),
    ];

    let mut violations = Vec::new();
    for &(name, ceiling, note) in checks {
        let actual = param_types.get(name).map_or(0, |spec| spec.variants.len());
        if actual > ceiling {
            violations.push(format!(
                "`{name}` has {actual} variants, exceeding Phase 45 honesty ceiling {ceiling} ({note})"
            ));
        }
    }
    assert!(
        violations.is_empty(),
        "Phase 45 frozen macro-enum ceiling(s) breached:\n  - {}",
        violations.join("\n  - ")
    );
}

#[test]
fn no_single_variant_step_param_enums_and_enum_hygiene() {
    // Rule 4 & Rule 9 #4 (L1, M1, M7):
    // - Zero single-variant StepParam enums allowed globally.
    // - Legacy >8-variant enums with >50% single-use variants are explicitly allowlisted below
    //   so no new catch-all enum can be introduced in Wave 2.
    const LEGACY_SINGLE_USE_HEAVY_ENUMS: &[&str] = &[
        "BoundaryModifier",    // legacy 8/12 single-use (frozen; never extend)
        "GuiModalKind",        // p45-m7 (H2) — 14/14 single-use
        "ImportAssetKind",     // p45-m2/p45-m3 — 12/13 single-use
        "InspectorTabKind",    // p45-m7 (H2) — 10/10 single-use
        "InvalidAssetFault",   // p45-m2/p45-m3 — 14/15 single-use
        "InvalidAssetFixture", // p45-m2/p45-m3 (M2) — 11/11 single-use
        "OpPassModifier",      // p45-m1 (M1) — frozen at <=113 (102/113 single-use)
        "SimDiagnosticKind",   // legacy 6/9 single-use (domain sim diagnostics)
    ];

    let registry = chip_bdd::build_default_registry();
    if let Err(violations) =
        registry.audit_enum_hygiene(ALL_SCENARIOS, LEGACY_SINGLE_USE_HEAVY_ENUMS)
    {
        panic!(
            "Rule 9 StepParam enum hygiene audit failed ({}):\n  - {}",
            violations.len(),
            violations.join("\n  - ")
        );
    }
}

#[test]
fn no_direct_generate_project_blocking_in_steps() {
    // L4 / Rule 9 #3: Zero direct `generate_project_blocking(` calls may exist in `steps/`.
    let root = steps_root();
    let mut files = Vec::new();
    collect_step_rs_files(&root, &mut files);

    let mut hits = Vec::new();
    for file in files {
        let src = read_step_source(&file);
        let code = production_step_source(&src);
        if code.contains("generate_project_blocking(") {
            hits.push(rel_step_path(&root, &file));
        }
    }
    assert!(
        hits.is_empty(),
        "Rule 9 / L4 violation: direct `generate_project_blocking(` found in steps/ (route via BddDriver): {:?}",
        hits
    );
}

#[test]
fn no_hand_rolled_driver_kind_match_in_steps() {
    // M3 / Rule 9 #3: Zero hand-rolled `match world.driver_kind` blocks outside the legacy
    // `cli_full_parity/*` files scheduled for H6 removal in `p45-m5`.
    const LEGACY_DRIVER_KIND_MATCH_ALLOWLIST: &[(&str, usize, &str)] = &[
        ("cli_full_parity/op_keepout_crud.rs", 1, "p45-m5 (H6)"),
        ("cli_full_parity/project_setup_crud.rs", 1, "p45-m5 (H6)"),
        ("cli_full_parity/tools_crud.rs", 1, "p45-m5 (H6)"),
    ];

    let root = steps_root();
    let mut files = Vec::new();
    collect_step_rs_files(&root, &mut files);

    let mut counts = BTreeMap::new();
    for file in files {
        let src = read_step_source(&file);
        let code = production_step_source(&src);
        let n = code.matches("match world.driver_kind").count();
        if n > 0 {
            counts.insert(rel_step_path(&root, &file), n);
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
    // Rule 9 #3: Forbid direct `McpServer::new` and `chip_cli::docgen` calls in `steps/` outside
    // the strictly scoped legacy files scheduled for cleanup in `p45-m5` (H3, H4, H6).
    const LEGACY_MCP_SERVER_NEW_ALLOWLIST: &[(&str, usize, &str)] = &[
        ("cli_full_parity/mod.rs", 1, "p45-m5 (H6)"),
        ("mcp_full_surface.rs", 1, "p45-m5 (H3)"),
    ];
    const LEGACY_DOCGEN_ALLOWLIST: &[(&str, usize, &str)] = &[(
        "cli_full_parity/workholding_verify_sim.rs",
        4,
        "p45-m5 (H4)",
    )];

    let root = steps_root();
    let mut files = Vec::new();
    collect_step_rs_files(&root, &mut files);

    let mut mcp_counts = BTreeMap::new();
    let mut docgen_counts = BTreeMap::new();
    for file in files {
        let src = read_step_source(&file);
        let code = production_step_source(&src);
        let rel = rel_step_path(&root, &file);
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
    // Rule 9 #2: Forbid `.project_mut()`, `.global_tools_mut()`, `.prefs_mut()`, and secondary
    // `new_headless_app()` / `::new_headless(` construction in `steps/` outside the strictly
    // scoped legacy allowlist scheduled for `p45-m5` (H6) and `p45-m7` (H1, H2, M5).
    const LEGACY_GUI_MUT_ALLOWLIST: &[(&str, usize, &str)] = &[
        ("cli_full_parity/op_keepout_crud.rs", 14, "p45-m5 (H6)"),
        ("cli_full_parity/project_setup_crud.rs", 8, "p45-m5 (H6)"),
        ("cli_full_parity/tools_crud.rs", 9, "p45-m5 (H6)"),
        ("gui/inspectors_modals/deep_coverage.rs", 23, "p45-m7 (H1)"),
        ("gui/inspectors_modals/mod.rs", 9, "p45-m7 (H2)"),
        ("gui/inspectors_modals/modals.rs", 8, "p45-m7 (H2)"),
        ("gui/model_inspector_scope.rs", 6, "p45-m7 (H2)"),
        ("gui/pocket_inspector.rs", 3, "p45-m7 (M5)"),
        ("gui/workspace_gizmos.rs", 6, "p45-m7 (H2)"),
    ];

    const LEGACY_NEW_HEADLESS_ALLOWLIST: &[(&str, usize, &str)] = &[
        ("cli_full_parity/op_keepout_crud.rs", 1, "p45-m5 (H6)"),
        ("cli_full_parity/project_setup_crud.rs", 1, "p45-m5 (H6)"),
        ("cli_full_parity/tools_crud.rs", 1, "p45-m5 (H6)"),
        ("gui/inspectors_modals/deep_coverage.rs", 1, "p45-m7 (H1)"),
        // Pre-existing @gui primary desktop session fixtures:
        (
            "gui/browser_and_undo.rs",
            1,
            "pre-existing @gui session fixture",
        ),
        (
            "gui/session_and_viewport.rs",
            3,
            "pre-existing @gui session fixture",
        ),
        (
            "gui/viewport_and_hover.rs",
            1,
            "pre-existing @gui session fixture",
        ),
        (
            "gui/workspace_polish.rs",
            1,
            "pre-existing @gui session fixture",
        ),
    ];

    let root = steps_root();
    let mut files = Vec::new();
    collect_step_rs_files(&root, &mut files);

    let mut mut_counts = BTreeMap::new();
    let mut headless_counts = BTreeMap::new();
    for file in files {
        let src = read_step_source(&file);
        let code = production_step_source(&src);
        let rel = rel_step_path(&root, &file);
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
    // M8 / Rule 4: Track every `fn try_` function in `steps/` on a strictly shrinking allowlist
    // (total reduced below pre-Phase-45 baseline of 58 in p45-m1 after retiring
    // `post/extended_controls.rs::try_post_extended_controls`).
    const MAX_TOTAL_TRY_FNS: usize = 57;
    const LEGACY_TRY_FN_ALLOWLIST: &[(&str, usize, &str)] = &[
        ("cad/mesh_formats_p44.rs", 2, "p45-m2/p45-m3 (H8/H9)"),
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
        ("gui/inspectors_modals/mod.rs", 1, "p45-m7 (H2)"),
        ("keepout_reach/mod.rs", 7, "p45-m4 (H13)"),
        ("keepout_reach/reach_advisor.rs", 4, "p45-m4 (H13)"),
        (
            "orientation_workholding.rs",
            4,
            "legacy hook (never extend)",
        ),
        (
            "post/dialects_and_split.rs",
            1,
            "legacy hook (never extend)",
        ),
        ("post/mod.rs", 1, "legacy hook (never extend)"),
        ("post/profile_guards.rs", 1, "legacy hook (never extend)"),
        ("post/thread_mill.rs", 1, "legacy hook (never extend)"),
        ("project.rs", 1, "legacy hook (never extend)"),
        ("project_p44.rs", 4, "p45-m3 (H11/M2)"),
        (
            "setups/expanded_workholding.rs",
            1,
            "legacy hook (never extend)",
        ),
        ("setups/mod.rs", 1, "legacy hook (never extend)"),
        ("simulation/mod.rs", 1, "legacy hook (never extend)"),
        (
            "simulation/volumetric_and_collision.rs",
            3,
            "legacy hook (never extend)",
        ),
        ("sketches.rs", 1, "legacy hook (never extend)"),
        ("sketches_p44.rs", 1, "p45-m2 (H10)"),
    ];

    let root = steps_root();
    let mut files = Vec::new();
    collect_step_rs_files(&root, &mut files);

    let mut counts = BTreeMap::new();
    let mut total = 0usize;
    for file in files {
        let src = read_step_source(&file);
        let code = production_step_source(&src);
        let n = code.matches("fn try_").count();
        if n > 0 {
            total += n;
            counts.insert(rel_step_path(&root, &file), n);
        }
    }
    assert!(
        total <= MAX_TOTAL_TRY_FNS,
        "Rule 4 / M8 violation: total `fn try_` count {total} exceeds ceiling {MAX_TOTAL_TRY_FNS}"
    );
    check_per_file_allowlist(
        "try_interceptor_count_never_regresses",
        &counts,
        LEGACY_TRY_FN_ALLOWLIST,
    );
}

#[test]
fn no_unasserted_envelope_or_fallible_sweeps_in_steps() {
    // H7 & Rule 9 #1:
    // 1. Zero `AnalyticCutterEnvelope` or `let _ = env.` sweeps anywhere in `steps/`.
    // 2. Zero unasserted `let _ =` discards over fallible server/driver/CLI/geometry sweeps
    //    outside the strictly scoped legacy files scheduled for cleanup in `p45-m2`, `p45-m5`,
    //    and `p45-m7`.
    const LEGACY_UNASSERTED_DISCARD_ALLOWLIST: &[(&str, usize, &str)] = &[
        ("cad/mesh_formats_p44.rs", 3, "p45-m2 (H8)"),
        ("cli_full_parity/mod.rs", 1, "p45-m5 (H6)"),
        (
            "cli_full_parity/workholding_verify_sim.rs",
            19,
            "p45-m5 (H4/H5)",
        ),
        ("gui/inspectors_modals/deep_coverage.rs", 5, "p45-m7 (H1)"),
        ("mcp_full_surface.rs", 5, "p45-m5 (H3)"),
    ];

    let root = steps_root();
    let mut files = Vec::new();
    collect_step_rs_files(&root, &mut files);

    let mut env_hits = Vec::new();
    let mut discard_counts = BTreeMap::new();
    for file in files {
        let src = read_step_source(&file);
        let code = production_step_source(&src);
        let rel = rel_step_path(&root, &file);

        if code.contains("AnalyticCutterEnvelope") || code.contains("let _ = env.") {
            env_hits.push(rel.clone());
        }

        // Scan every `let _ = ...;` statement in production step code for unasserted fallible
        // server/driver/import/CLI/geometry discards.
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
        "Rule 8 / H7 violation: `AnalyticCutterEnvelope` / `let _ = env.` sweep found in steps/: {:?}",
        env_hits
    );
    check_per_file_allowlist(
        "no_unasserted_fallible_discards_in_steps",
        &discard_counts,
        LEGACY_UNASSERTED_DISCARD_ALLOWLIST,
    );
}
