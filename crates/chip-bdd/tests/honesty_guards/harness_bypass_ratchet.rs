//! Permanent BDD Harness-Bypass Ratchet Guard (`p54-m10`, expanded workspace-wide in `p59-m5`).
//!
//! Mechanically enforces two zero-allowlist behavioral-honesty invariants across `chip-bdd`:
//! 1. **Zero retired simulation-plan, headless-bypass, or direct `world.project` mutation tokens**
//!    anywhere in production `crates/chip-bdd/src/` (`sim_plan.probe_rays`, `sim_plan.verify_tabs`,
//!    `sim_plan.rotary_u_zones`, `in_process_verify_tabs`, `in_process_probe_ray`, `StockSimMode`,
//!    `simulate_setup_with_options_headless`, `world.project.as_mut()`, `world.project = Some(`).
//! 2. **Zero direct geometric/simulation internal peeks anywhere in production**
//!    `crates/chip-bdd/src/steps/` and `crates/chip-bdd/src/driver/` (`world.sim_results`,
//!    `sample_stock_z(`, `ray_intersect(`, `toolpath_cache.get_for_operation`, `.segments_wcs`,
//!    `cad_doc.aabb_mm`, `.resolve_with_sketches(`, `.exact_aabb(`, `radius_at_z(`) at ceiling `0`.

use std::path::{Path, PathBuf};

use crate::{collect_rs_files, read_source, rel_path_from, steps_root};

const RETIRED_BYPASS_TOKENS: &[&str] = &[
    "sim_plan.probe_rays",
    "sim_plan.verify_tabs",
    "sim_plan.rotary_u_zones",
    "in_process_verify_tabs",
    "in_process_probe_ray",
    "StockSimMode",
    "simulate_setup_with_options_headless",
    "world.project.as_mut()",
    "world.project = Some(",
];

/// Forbidden direct internal peeks across ALL production code in `crates/chip-bdd/src/steps/` and
/// `crates/chip-bdd/src/driver/` (ceiling = 0, allowlist = 0).
const FORBIDDEN_INTERNAL_PEEK_TOKENS: &[(&str, &str, bool)] = &[
    ("world.sim_results", "world.sim_results", true),
    ("final_stock.sample_stock_z", "sample_stock_z(", false),
    ("final_stock.ray_intersect", "ray_intersect(", false),
    (
        "world.toolpath_cache.get_for_operation",
        "toolpath_cache.get_for_operation",
        false,
    ),
    (".segments_wcs", ".segments_wcs", false),
    ("cad_doc.aabb_mm", "cad_doc.aabb_mm", false),
    (
        "setup.resolve_with_sketches",
        ".resolve_with_sketches(",
        false,
    ),
    ("sketch.exact_aabb", ".exact_aabb(", false),
    ("CutterGeometry::radius_at_z", "radius_at_z(", false),
];

fn bdd_src_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn driver_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/driver")
}

fn is_test_source_file(path: &Path) -> bool {
    if path.components().any(|c| c.as_os_str() == "negative_tests") {
        return true;
    }
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    name == "tests.rs" || name.ends_with("_tests.rs")
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn contains_token(code: &str, needle: &str, require_ident_end: bool) -> bool {
    let bytes = code.as_bytes();
    let mut start = 0usize;
    while let Some(rel) = code[start..].find(needle) {
        let pos = start + rel;
        let end = pos + needle.len();
        if !require_ident_end || end >= bytes.len() || !is_ident_byte(bytes[end]) {
            return true;
        }
        start = end;
    }
    false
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

#[test]
fn zero_geometric_and_simulation_harness_bypasses() {
    let src_root = bdd_src_root();
    let mut all_src_files = Vec::new();
    collect_rs_files(&src_root, &mut all_src_files);

    let mut violations = Vec::new();

    // 1. Zero retired bypass, StockSimMode, headless Settings bypass, or direct world.project
    //    mutation references anywhere in production `crates/chip-bdd/src/`.
    for file in &all_src_files {
        if is_test_source_file(file) {
            continue;
        }
        let src = read_source(file);
        let rel = rel_path_from(&src_root, file);
        for (line_no, code) in production_code_lines(&src) {
            for &token in RETIRED_BYPASS_TOKENS {
                if code.contains(token) {
                    violations.push(format!(
                        "[retired-bypass] src/{rel}:{line_no}: forbidden `{token}` -> {}",
                        code.trim()
                    ));
                }
            }
        }
    }

    // 2. Zero direct geometric/simulation internal peeks anywhere in production
    //    `crates/chip-bdd/src/steps/` and `crates/chip-bdd/src/driver/`.
    let mut surface_files = Vec::new();
    collect_rs_files(&steps_root(), &mut surface_files);
    collect_rs_files(&driver_root(), &mut surface_files);

    for file in &surface_files {
        if is_test_source_file(file) {
            continue;
        }
        let src = read_source(file);
        let rel = rel_path_from(&src_root, file);
        for (line_no, code) in production_code_lines(&src) {
            for &(label, needle, require_ident_end) in FORBIDDEN_INTERNAL_PEEK_TOKENS {
                if contains_token(code, needle, require_ident_end) {
                    violations.push(format!(
                        "[bdd-internal-peek] src/{rel}:{line_no}: forbidden `{label}` -> {}",
                        code.trim()
                    ));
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
