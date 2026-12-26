//! Permanent BDD Harness-Bypass Ratchet Guard (`p54-m10`).
//!
//! Mechanically enforces two zero-allowlist behavioral-honesty invariants across `chip-bdd`:
//! 1. **Zero retired simulation-plan & in-process prober bypasses** anywhere in production
//!    `crates/chip-bdd/src/` (`sim_plan.probe_rays`, `sim_plan.verify_tabs`,
//!    `sim_plan.rotary_u_zones`, `in_process_verify_tabs`, `in_process_probe_ray`).
//! 2. **Zero direct geometric/simulation internal peeks inside `Then` handlers** in production
//!    `crates/chip-bdd/src/steps/` (`world.sim_results`, `final_stock.sample_stock_z`,
//!    `final_stock.ray_intersect`, `world.toolpath_cache.get_for_operation`, `.segments_wcs`,
//!    `world.cad_doc.aabb_mm`, `setup.resolve_with_sketches`, `sketch.exact_aabb`,
//!    `CutterGeometry::radius_at_z`). Every geometric and simulation `Then` verifier must route
//!    exclusively through `BddDriver::query_*` / `ProjectSession::query`.

use std::path::{Path, PathBuf};

use crate::{collect_rs_files, read_source, rel_path_from, steps_root};

const RETIRED_SIM_PLAN_BYPASS_TOKENS: &[&str] = &[
    "sim_plan.probe_rays",
    "sim_plan.verify_tabs",
    "sim_plan.rotary_u_zones",
    "in_process_verify_tabs",
    "in_process_probe_ray",
];

const FORBIDDEN_THEN_PEEK_TOKENS: &[(&str, &str)] = &[
    ("world.sim_results", "world.sim_results"),
    ("final_stock.sample_stock_z", "sample_stock_z("),
    ("final_stock.ray_intersect", "ray_intersect("),
    (
        "world.toolpath_cache.get_for_operation",
        "toolpath_cache.get_for_operation",
    ),
    (".segments_wcs", ".segments_wcs"),
    ("world.cad_doc.aabb_mm", "cad_doc.aabb_mm"),
    ("setup.resolve_with_sketches", ".resolve_with_sketches("),
    ("sketch.exact_aabb", "sketch.exact_aabb("),
    ("CutterGeometry::radius_at_z", "radius_at_z("),
];

fn bdd_src_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn is_test_source_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    name == "tests.rs" || name.ends_with("_tests.rs")
}

/// Strips trailing `//` line comments while ignoring `//` inside simple double-quoted strings.
fn strip_line_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_str = false;
    let mut escaped = false;
    let mut i = 0usize;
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
/// `#[cfg(test)]` items and modules.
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

/// Extracts function name from a top-level `fn <name>` declaration line, if present.
fn parse_fn_decl_name(trimmed: &str) -> Option<&str> {
    let rest = trimmed
        .strip_prefix("pub(crate) fn ")
        .or_else(|| trimmed.strip_prefix("pub(super) fn "))
        .or_else(|| trimmed.strip_prefix("pub fn "))
        .or_else(|| trimmed.strip_prefix("fn "))?;
    let end = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    (end > 0).then_some(&rest[..end])
}

/// Returns `true` for functions that implement `Then` step handlers or `Then` verification helpers.
fn is_then_verifier_fn(name: &str) -> bool {
    name.starts_with("then_") || name.starts_with("verify_")
}

#[test]
fn zero_geometric_and_simulation_harness_bypasses() {
    let src_root = bdd_src_root();
    let mut all_src_files = Vec::new();
    collect_rs_files(&src_root, &mut all_src_files);

    let mut violations = Vec::new();

    // 1. Zero retired sim_plan / in_process prober bypass references anywhere in production src/.
    for file in &all_src_files {
        if is_test_source_file(file) {
            continue;
        }
        let src = read_source(file);
        let rel = rel_path_from(&src_root, file);
        for (line_no, code) in production_code_lines(&src) {
            for &token in RETIRED_SIM_PLAN_BYPASS_TOKENS {
                if code.contains(token) {
                    violations.push(format!(
                        "[retired-bypass] src/{rel}:{line_no}: forbidden `{token}` -> {}",
                        code.trim()
                    ));
                }
            }
        }
    }

    // 2. Zero direct geometric/simulation internal peeks inside `Then` handlers (`fn then_*` /
    //    `fn verify_*` or inline `reg.then*(` closures) across `crates/chip-bdd/src/steps/`.
    let steps_dir = steps_root();
    let mut step_files = Vec::new();
    collect_rs_files(&steps_dir, &mut step_files);

    for file in &step_files {
        if is_test_source_file(file) {
            continue;
        }
        let src = read_source(file);
        let rel = rel_path_from(&steps_dir, file);

        let mut in_then_fn: Option<String> = None;
        let mut fn_brace_depth: i32 = 0;
        let mut seen_fn_open_brace = false;

        let mut in_inline_then_reg = false;
        let mut reg_paren_depth: i32 = 0;

        for (line_no, code) in production_code_lines(&src) {
            let trimmed = code.trim();

            if in_then_fn.is_none()
                && let Some(fn_name) = parse_fn_decl_name(trimmed)
                && is_then_verifier_fn(fn_name)
            {
                in_then_fn = Some(fn_name.to_string());
                fn_brace_depth = 0;
                seen_fn_open_brace = false;
            }

            if !in_inline_then_reg
                && (trimmed.contains("reg.then(")
                    || trimmed.contains("reg.then_param(")
                    || trimmed.contains("reg.then_template("))
            {
                in_inline_then_reg = true;
                reg_paren_depth = 0;
            }

            let active_scope = in_then_fn
                .as_deref()
                .or(in_inline_then_reg.then_some("<inline reg.then>"));

            if let Some(scope) = active_scope {
                for &(label, needle) in FORBIDDEN_THEN_PEEK_TOKENS {
                    if code.contains(needle) {
                        violations.push(format!(
                            "[then-internal-peek] steps/{rel}:{line_no} ({scope}): forbidden `{label}` -> {}",
                            trimmed
                        ));
                    }
                }
            }

            if in_then_fn.is_some() {
                let opens = code.bytes().filter(|&b| b == b'{').count() as i32;
                let closes = code.bytes().filter(|&b| b == b'}').count() as i32;
                if opens > 0 {
                    seen_fn_open_brace = true;
                }
                fn_brace_depth += opens - closes;
                if seen_fn_open_brace && fn_brace_depth <= 0 {
                    in_then_fn = None;
                }
            }

            if in_inline_then_reg {
                let opens = code.bytes().filter(|&b| b == b'(').count() as i32;
                let closes = code.bytes().filter(|&b| b == b')').count() as i32;
                reg_paren_depth += opens - closes;
                if reg_paren_depth <= 0 {
                    in_inline_then_reg = false;
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "BDD harness-bypass ratchet failed ({} violation(s); ceiling = 0, allowlist = 0):\n  - {}",
        violations.len(),
        violations.join("\n  - ")
    );
}
