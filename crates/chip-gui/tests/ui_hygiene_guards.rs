#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Static source-level UI hygiene guards for `crates/chip-gui/src/`.
//!
//! Mirrors the deterministic static-check style of `assert_fxc_safe_wgsl` in `chip-stock` to
//! enforce `AGENTS.md` §4 and `specs/08-ui-viewport.md` invariants without requiring a GPU
//! context:
//! 1. No forbidden exotic Unicode glyphs (`☑`, `☐`, `▾`, `▸`, `↳`, `✓`) in production UI strings.
//! 2. No unallowlisted hardcoded raw `" mm"` / `" mm/min"` / `" mm/rev"` `DragValue::suffix(...)`
//!    calls (use `crate::widgets::numeric::{drag_length_mm, drag_feed_mm_min}` and `DisplayUnit`).
//! 3. No unguarded `egui::Window::new` modals bypassing `ModalShell` (`widgets/modal.rs`).
//! 4. Theme-aware `Color32::from_rgb` discipline in `panels/` (use `ThemeTokens` semantic tokens
//!    outside explicitly allowlisted scientific colorbars / schematic previews).

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

/// Forbidden exotic Unicode symbols from `AGENTS.md` §4 that render as tofu boxes in bundled
/// `egui` fonts. Use procedural vector icons (`widgets::paint_icon` / `IconKind`) or plain ASCII
/// (`[x]`, `[ ]`, `+`, `-`) instead.
const FORBIDDEN_UI_GLYPHS: &[(char, &str)] = &[
    ('☑', "U+2611 BALLOT BOX WITH CHECK"),
    ('☐', "U+2610 BALLOT BOX"),
    ('▾', "U+25BE BLACK DOWN-POINTING SMALL TRIANGLE"),
    ('▸', "U+25B8 BLACK RIGHT-POINTING SMALL TRIANGLE"),
    ('↳', "U+21B3 DOWNWARDS ARROW WITH TIP RIGHTWARDS"),
    ('✓', "U+2713 CHECK MARK"),
];

/// Hardcoded metric suffixes disallowed in `DragValue::suffix(...)` outside intentionally
/// canonical-metric preset editors.
const FORBIDDEN_RAW_MM_SUFFIXES: &[&str] = &[" mm", " mm/min", " mm/rev"];

/// Intentionally unit-locked canonical metric preset/material editors that currently use raw
/// `.suffix(" mm")` on millimeter schema fields, capped at their audited counts so regressions
/// elsewhere (or additional raw suffixes in these files) fail immediately.
const ALLOWED_RAW_MM_SUFFIX_MODULES: &[(&str, usize, &str)] = &[
    (
        "panels/machine_manager",
        6,
        "canonical metric `.machine.toml` preset editor fields (shank, junction deviation, rotary envelope)",
    ),
    (
        "panels/post_profile_inspector",
        2,
        "canonical metric `.post.toml` tolerance fields (path blend & helical linearization tolerance)",
    ),
    (
        "panels/project_properties",
        1,
        "canonical metric material `h_min` override alongside `J/mm3` and `N/mm2` physics fields",
    ),
];

/// Only `ModalShell` (`widgets/modal.rs`) may construct `egui::Window::new(...)` directly.
/// Viewport HUD overlays use `egui::Area`, and every dialog/modal must go through `ModalShell`
/// for consistent Escape handling, centering, and bounded sizing.
const ALLOWED_EGUI_WINDOW_MODULES: &[(&str, usize, &str)] = &[(
    "widgets/modal",
    1,
    "`ModalShell::show` wrapper enforcing Escape-to-close, centering, and size bounds",
)];

/// `panels/` modules explicitly permitted to construct raw RGB colors for non-theme-token
/// scientific color scales or physical material schematics.
const ALLOWED_PANEL_RAW_COLOR_MODULES: &[(&str, usize, &str)] = &[
    (
        "panels/simulation/metrology_ui",
        1,
        "scientific gouge/excess deviation heatmap colorbar legend (`deviation_to_heatmap_rgba`)",
    ),
    (
        "panels/tool_library/geometry_editor",
        11,
        "2D steel shank / gold carbide flute cutter schematic preview canvas",
    ),
];

fn gui_src_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn is_test_only_rs_path(path: &Path) -> bool {
    if path
        .components()
        .any(|c| c.as_os_str().to_str() == Some("tests"))
    {
        return true;
    }
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    name == "tests.rs" || name.ends_with("_tests.rs") || name.ends_with("_test.rs")
}

fn module_matches_prefix(rel_posix_path: &str, module_prefix: &str) -> bool {
    rel_posix_path
        .strip_suffix(".rs")
        .is_some_and(|stem| stem == module_prefix)
        || rel_posix_path.starts_with(&format!("{module_prefix}/"))
}

fn collect_rs_paths_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("failed to read directory {}: {e}", dir.display()))
        .map(|entry| {
            entry
                .unwrap_or_else(|e| panic!("failed to read dir entry in {}: {e}", dir.display()))
                .path()
        })
        .collect();
    entries.sort();

    for path in entries {
        if path.is_dir() {
            if path.file_name().and_then(|n| n.to_str()) == Some("tests") {
                continue;
            }
            collect_rs_paths_recursive(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs")
            && !is_test_only_rs_path(&path)
        {
            out.push(path);
        }
    }
}

/// Collects `(rel_posix_path, production_source)` for all non-test `.rs` files under `dir`,
/// with `rel_posix_path` relative to `crates/chip-gui/src/` and inline `#[cfg(test)] mod ... {`
/// tails stripped.
fn collect_production_sources(dir: &Path) -> Vec<(String, String)> {
    let src_root = gui_src_root();
    let mut paths = Vec::new();
    collect_rs_paths_recursive(dir, &mut paths);

    paths
        .into_iter()
        .map(|path| {
            let rel = path
                .strip_prefix(&src_root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let raw = fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
            let prod = strip_inline_cfg_test_module(&raw).to_owned();
            (rel, prod)
        })
        .collect()
}

fn is_inline_mod_decl_start(trimmed: &str) -> bool {
    let rest = if let Some(r) = trimmed.strip_prefix("pub") {
        let r = r.trim_start();
        if let Some(after_paren) = r.strip_prefix('(') {
            match after_paren.find(')') {
                Some(idx) => after_paren[idx + 1..].trim_start(),
                None => return false,
            }
        } else {
            r
        }
    } else {
        trimmed
    };
    let Some(after_mod) = rest.strip_prefix("mod ") else {
        return false;
    };
    let ident_ok = after_mod
        .trim_start()
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    ident_ok && !trimmed.ends_with(';')
}

/// Returns the prefix of `src` before any inline `#[cfg(test)] ... mod <name> {` module while
/// preserving earlier `#[cfg(test)]` helper methods, struct fields, and external `mod tests;`
/// declarations.
fn strip_inline_cfg_test_module(src: &str) -> &str {
    let mut line_starts: Vec<(usize, &str)> = Vec::new();
    let mut offset = 0usize;
    for chunk in src.split_inclusive('\n') {
        line_starts.push((offset, chunk));
        offset += chunk.len();
    }
    if offset < src.len() {
        line_starts.push((offset, &src[offset..]));
    }

    for (idx, &(byte_start, line)) in line_starts.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed != "#[cfg(test)]" {
            continue;
        }
        // Scan subsequent attributes/comments/blank lines to see whether this guards an inline
        // `mod <ident> {` block (rather than a `#[cfg(test)]` field, helper fn, or `mod tests;`).
        for &(_, next_line) in &line_starts[idx + 1..] {
            let t = next_line.trim();
            if t.is_empty() || t.starts_with("//") || t.starts_with("#[") {
                continue;
            }
            if is_inline_mod_decl_start(t) {
                return &src[..byte_start];
            }
            break;
        }
    }
    src
}

fn match_raw_string_start(bytes: &[u8], i: usize) -> Option<(usize, usize)> {
    // Handles `r"..."`, `r#"..."#`, `br"..."`, `br#"..."#`.
    let mut j = i;
    if bytes.get(j) == Some(&b'b') {
        j += 1;
    }
    if bytes.get(j) != Some(&b'r') {
        return None;
    }
    // Ensure `r` / `br` is not the tail of an identifier like `str"..."` or `bar"..."`.
    if i > 0 {
        let prev = bytes[i - 1];
        if prev.is_ascii_alphanumeric() || prev == b'_' {
            return None;
        }
    }
    j += 1;
    let mut hashes = 0usize;
    while bytes.get(j) == Some(&b'#') {
        hashes += 1;
        j += 1;
    }
    if bytes.get(j) == Some(&b'"') {
        Some((j + 1, hashes))
    } else {
        None
    }
}

fn match_char_literal_end(bytes: &[u8], quote_idx: usize) -> Option<usize> {
    // Distinguish char literals (`'a'`, `'\''`, `'\u{2713}'`) from lifetimes (`'a`, `'static`).
    let len = bytes.len();
    let i = quote_idx + 1;
    if i >= len {
        return None;
    }
    if bytes[i] == b'\\' {
        // Escaped char literal: find closing `'` on the same line.
        let mut j = i + 2;
        while j < len && bytes[j] != b'\n' {
            if bytes[j] == b'\'' {
                return Some(j + 1);
            }
            j += 1;
        }
        None
    } else {
        // Single UTF-8 scalar followed immediately by `'`.
        let tail = std::str::from_utf8(&bytes[i..]).ok()?;
        let ch = tail.chars().next()?;
        if ch == '\n' || ch == '\'' {
            return None;
        }
        let next_idx = i + ch.len_utf8();
        if bytes.get(next_idx) == Some(&b'\'') {
            Some(next_idx + 1)
        } else {
            None
        }
    }
}

/// Replaces Rust line (`//`) and nested block (`/* ... */`) comments with ASCII spaces while
/// preserving newlines and leaving string/char literals untouched.
fn strip_comments(src: &str) -> String {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut out = Vec::with_capacity(len);
    let mut i = 0usize;

    while i < len {
        // Line comment `// ...`
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < len && bytes[i] != b'\n' {
                out.push(b' ');
                i += 1;
            }
            continue;
        }
        // Nested block comment `/* ... */`
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let mut depth = 1usize;
            out.push(b' ');
            out.push(b' ');
            i += 2;
            while i < len && depth > 0 {
                if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                    depth += 1;
                    out.push(b' ');
                    out.push(b' ');
                    i += 2;
                } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    depth -= 1;
                    out.push(b' ');
                    out.push(b' ');
                    i += 2;
                } else if bytes[i] == b'\n' {
                    out.push(b'\n');
                    i += 1;
                } else {
                    out.push(b' ');
                    i += 1;
                }
            }
            continue;
        }
        // Raw string literal `r#"..."#` / `br#"..."#`
        if let Some((body_start, hashes)) = match_raw_string_start(bytes, i) {
            out.extend_from_slice(&bytes[i..body_start]);
            i = body_start;
            while i < len {
                out.push(bytes[i]);
                if bytes[i] == b'"' {
                    let mut matched = 0usize;
                    while matched < hashes && bytes.get(i + 1 + matched) == Some(&b'#') {
                        matched += 1;
                    }
                    if matched == hashes {
                        out.extend_from_slice(&bytes[i + 1..i + 1 + hashes]);
                        i += 1 + hashes;
                        break;
                    }
                }
                i += 1;
            }
            continue;
        }
        // Regular string literal `"..."` (including `b"..."`)
        if bytes[i] == b'"' {
            out.push(b'"');
            i += 1;
            while i < len {
                let b = bytes[i];
                out.push(b);
                i += 1;
                if b == b'\\' && i < len {
                    out.push(bytes[i]);
                    i += 1;
                } else if b == b'"' {
                    break;
                }
            }
            continue;
        }
        // Char literal `'c'` / `'\''`
        if bytes[i] == b'\''
            && let Some(end) = match_char_literal_end(bytes, i)
        {
            out.extend_from_slice(&bytes[i..end]);
            i = end;
            continue;
        }

        out.push(bytes[i]);
        i += 1;
    }

    String::from_utf8(out).expect("strip_comments preserved valid UTF-8 boundaries")
}

/// Extracts `(1_based_line, literal_contents)` for every Rust string and char literal in `src`,
/// ignoring comments.
fn extract_string_and_char_literals(src: &str) -> Vec<(usize, String)> {
    let clean = strip_comments(src);
    let bytes = clean.as_bytes();
    let len = bytes.len();
    let mut literals = Vec::new();
    let mut line = 1usize;
    let mut i = 0usize;

    while i < len {
        if bytes[i] == b'\n' {
            line += 1;
            i += 1;
            continue;
        }
        if let Some((body_start, hashes)) = match_raw_string_start(bytes, i) {
            let start_line = line;
            let mut j = body_start;
            while j < len {
                if bytes[j] == b'\n' {
                    line += 1;
                }
                if bytes[j] == b'"' {
                    let mut matched = 0usize;
                    while matched < hashes && bytes.get(j + 1 + matched) == Some(&b'#') {
                        matched += 1;
                    }
                    if matched == hashes {
                        let body = std::str::from_utf8(&bytes[body_start..j])
                            .expect("valid UTF-8 raw string literal");
                        literals.push((start_line, body.to_owned()));
                        j += 1 + hashes;
                        break;
                    }
                }
                j += 1;
            }
            i = j;
            continue;
        }
        if bytes[i] == b'"' {
            let start_line = line;
            let body_start = i + 1;
            i += 1;
            while i < len {
                if bytes[i] == b'\n' {
                    line += 1;
                }
                if bytes[i] == b'\\' && i + 1 < len {
                    if bytes[i + 1] == b'\n' {
                        line += 1;
                    }
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    let body = std::str::from_utf8(&bytes[body_start..i])
                        .expect("valid UTF-8 string literal");
                    literals.push((start_line, body.to_owned()));
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'\''
            && let Some(end) = match_char_literal_end(bytes, i)
        {
            let body =
                std::str::from_utf8(&bytes[i + 1..end - 1]).expect("valid UTF-8 char literal");
            literals.push((line, body.to_owned()));
            i = end;
            continue;
        }
        i += 1;
    }

    literals
}

fn line_number_at(src: &str, byte_offset: usize) -> usize {
    1 + src[..byte_offset].bytes().filter(|&b| b == b'\n').count()
}

/// Finds all `.suffix(" mm")` / `.suffix(" mm/min")` / `.suffix(" mm/rev")` calls (including
/// multi-line formatted calls) in comment-stripped source code.
fn find_hardcoded_mm_suffix_calls(clean_src: &str) -> Vec<(usize, &'static str)> {
    let mut hits = Vec::new();
    let mut search_from = 0usize;

    while let Some(rel_pos) = clean_src[search_from..].find(".suffix") {
        let pos = search_from + rel_pos;
        let after_ident = &clean_src[pos + ".suffix".len()..];
        let trimmed = after_ident.trim_start();
        if let Some(after_open) = trimmed.strip_prefix('(') {
            let arg_trimmed = after_open.trim_start();
            for &forbidden in FORBIDDEN_RAW_MM_SUFFIXES {
                let quoted = format!("\"{forbidden}\"");
                if let Some(after_lit) = arg_trimmed.strip_prefix(&quoted)
                    && after_lit.trim_start().starts_with(')')
                {
                    hits.push((line_number_at(clean_src, pos), forbidden));
                    break;
                }
            }
        }
        search_from = pos + ".suffix".len();
    }

    hits
}

/// Finds all `Window::new(` occurrences (both `egui::Window::new(` and imported `Window::new(`)
/// in comment-stripped source code.
fn find_egui_window_new_calls(clean_src: &str) -> Vec<usize> {
    let mut hits = Vec::new();
    let mut search_from = 0usize;

    while let Some(rel_pos) = clean_src[search_from..].find("Window::new") {
        let pos = search_from + rel_pos;
        let preceded_by_ident = pos > 0 && clean_src.as_bytes()[pos - 1].is_ascii_alphanumeric()
            || (pos > 0 && clean_src.as_bytes()[pos - 1] == b'_');
        let after = clean_src[pos + "Window::new".len()..].trim_start();
        if !preceded_by_ident && after.starts_with('(') {
            hits.push(line_number_at(clean_src, pos));
        }
        search_from = pos + "Window::new".len();
    }

    hits
}

/// Finds raw `Color32::from_rgb` / `Color32::from_rgba_*` / `Color32::from_gray` constructor calls
/// in comment-stripped source code.
fn find_raw_color32_calls(clean_src: &str) -> Vec<(usize, &'static str)> {
    const PATTERNS: &[&str] = &[
        "Color32::from_rgb(",
        "Color32::from_rgba_unmultiplied(",
        "Color32::from_rgba_premultiplied(",
        "Color32::from_gray(",
    ];
    let mut hits = Vec::new();
    for &pat in PATTERNS {
        let mut search_from = 0usize;
        while let Some(rel_pos) = clean_src[search_from..].find(pat) {
            let pos = search_from + rel_pos;
            hits.push((line_number_at(clean_src, pos), pat));
            search_from = pos + pat.len();
        }
    }
    hits.sort_by_key(|&(line, _)| line);
    hits
}

#[test]
fn no_forbidden_exotic_unicode_glyphs_in_production_ui_strings() {
    let files = collect_production_sources(&gui_src_root());
    assert!(
        !files.is_empty(),
        "expected production .rs files under crates/chip-gui/src"
    );

    let mut violations = Vec::new();
    for (rel, prod_src) in &files {
        for (line, lit) in extract_string_and_char_literals(prod_src) {
            for &(glyph, name) in FORBIDDEN_UI_GLYPHS {
                if lit.contains(glyph) {
                    violations.push(format!("  - {rel}:{line} contains `{glyph}` ({name})"));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "Found forbidden exotic Unicode glyph(s) in production `chip-gui` UI strings.\n\
         Bundled `egui` fonts lack these glyphs and render tofu boxes (AGENTS.md §4).\n\
         Use procedural vector icons (`widgets::paint_icon` / `IconKind`) or plain ASCII (`[x]`, `[ ]`, `+`, `-`).\n\
         Violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn no_unguarded_hardcoded_mm_dragvalue_suffixes() {
    let files = collect_production_sources(&gui_src_root());
    let mut allowlist_counts: BTreeMap<&str, usize> = ALLOWED_RAW_MM_SUFFIX_MODULES
        .iter()
        .map(|&(prefix, _, _)| (prefix, 0))
        .collect();
    let mut violations = Vec::new();

    for (rel, prod_src) in &files {
        let clean = strip_comments(prod_src);
        let hits = find_hardcoded_mm_suffix_calls(&clean);
        if hits.is_empty() {
            continue;
        }
        let allow_entry = ALLOWED_RAW_MM_SUFFIX_MODULES
            .iter()
            .find(|&&(prefix, _, _)| module_matches_prefix(rel, prefix));

        for (line, suffix) in hits {
            if suffix != " mm" {
                violations.push(format!(
                    "  - {rel}:{line}: hardcoded `.suffix(\"{suffix}\")` (never allowlisted)"
                ));
            } else if let Some(&(prefix, _, _)) = allow_entry {
                *allowlist_counts.entry(prefix).or_insert(0) += 1;
            } else {
                violations.push(format!(
                    "  - {rel}:{line}: hardcoded `.suffix(\"{suffix}\")` outside canonical-metric allowlist"
                ));
            }
        }
    }

    for &(prefix, max_allowed, reason) in ALLOWED_RAW_MM_SUFFIX_MODULES {
        let actual = allowlist_counts.get(prefix).copied().unwrap_or(0);
        if actual > max_allowed {
            violations.push(format!(
                "  - {prefix}: found {actual} raw `.suffix(\" mm\")` calls (allowlist cap is {max_allowed}; reason: {reason})"
            ));
        }
    }

    assert!(
        violations.is_empty(),
        "Found hardcoded raw metric `DragValue::suffix(...)` call(s) in `chip-gui`.\n\
         Use unit-aware helpers (`crate::widgets::numeric::drag_length_mm`, `drag_feed_mm_min`,\n\
         or `DisplayUnit` suffixes) so Inch/Millimeter display switching stays consistent.\n\
         Violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn no_unguarded_egui_window_new_bypassing_modal_shell() {
    let files = collect_production_sources(&gui_src_root());
    let mut allowlist_counts: BTreeMap<&str, usize> = ALLOWED_EGUI_WINDOW_MODULES
        .iter()
        .map(|&(prefix, _, _)| (prefix, 0))
        .collect();
    let mut violations = Vec::new();

    for (rel, prod_src) in &files {
        let clean = strip_comments(prod_src);
        let hits = find_egui_window_new_calls(&clean);
        if hits.is_empty() {
            continue;
        }
        let allow_entry = ALLOWED_EGUI_WINDOW_MODULES
            .iter()
            .find(|&&(prefix, _, _)| module_matches_prefix(rel, prefix));

        for line in hits {
            if let Some(&(prefix, _, _)) = allow_entry {
                *allowlist_counts.entry(prefix).or_insert(0) += 1;
            } else {
                violations.push(format!(
                    "  - {rel}:{line}: direct `Window::new(...)` bypassing `ModalShell`"
                ));
            }
        }
    }

    for &(prefix, expected_cap, reason) in ALLOWED_EGUI_WINDOW_MODULES {
        let actual = allowlist_counts.get(prefix).copied().unwrap_or(0);
        assert!(
            actual > 0,
            "allowlisted module `{prefix}` no longer contains `egui::Window::new` — \
             verify `ModalShell` scanner or update `ALLOWED_EGUI_WINDOW_MODULES`"
        );
        if actual > expected_cap {
            violations.push(format!(
                "  - {prefix}: found {actual} `Window::new(...)` calls (cap is {expected_cap}; reason: {reason})"
            ));
        }
    }

    assert!(
        violations.is_empty(),
        "Found unguarded `egui::Window::new(...)` call(s) in `chip-gui`.\n\
         Every dialog/modal must use `crate::widgets::modal::ModalShell` (and floating HUD overlays\n\
         should use `egui::Area`) to guarantee Escape-to-close, centering, and zero resize creep.\n\
         Violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn panels_use_theme_tokens_instead_of_raw_color32_rgb() {
    let panels_dir = gui_src_root().join("panels");
    let files = collect_production_sources(&panels_dir);
    assert!(
        !files.is_empty(),
        "expected production .rs files under crates/chip-gui/src/panels"
    );

    let mut allowlist_counts: BTreeMap<&str, usize> = ALLOWED_PANEL_RAW_COLOR_MODULES
        .iter()
        .map(|&(prefix, _, _)| (prefix, 0))
        .collect();
    let mut violations = Vec::new();

    for (rel, prod_src) in &files {
        let clean = strip_comments(prod_src);
        let hits = find_raw_color32_calls(&clean);
        if hits.is_empty() {
            continue;
        }
        let allow_entry = ALLOWED_PANEL_RAW_COLOR_MODULES
            .iter()
            .find(|&&(prefix, _, _)| module_matches_prefix(rel, prefix));

        for (line, pat) in hits {
            if let Some(&(prefix, _, _)) = allow_entry {
                *allowlist_counts.entry(prefix).or_insert(0) += 1;
            } else {
                violations.push(format!(
                    "  - {rel}:{line}: raw `{pat}...)` in panel UI (breaks Dark/Light theme parity)"
                ));
            }
        }
    }

    for &(prefix, max_allowed, reason) in ALLOWED_PANEL_RAW_COLOR_MODULES {
        let actual = allowlist_counts.get(prefix).copied().unwrap_or(0);
        if actual > max_allowed {
            violations.push(format!(
                "  - {prefix}: found {actual} raw `Color32::from_*` calls (cap is {max_allowed}; reason: {reason})"
            ));
        }
    }

    assert!(
        violations.is_empty(),
        "Found raw hardcoded `Color32::from_rgb*` / `Color32::from_gray` call(s) in `crates/chip-gui/src/panels/`.\n\
         Use semantic tokens from `crate::theme::ThemeTokens` so Dark and Light themes remain WCAG-compliant.\n\
         Violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn static_guard_scanner_catches_regressions_and_ignores_comments_and_tests() {
    // 1. Strip inline #[cfg(test)] mod tests { ... } without losing earlier #[cfg(test)] helpers.
    let sample = r#"
#[cfg(test)]
mod tests;

#[cfg(test)]
fn helper_in_prod_file() {}

pub fn render() {
    let _ok = "plain ASCII [x]";
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod phase99_ui_tests {
    fn test_only() {
        let _ignored = "✓";
    }
}
"#;
    let prod = strip_inline_cfg_test_module(sample);
    assert!(prod.contains("pub fn render()"));
    assert!(prod.contains("fn helper_in_prod_file()"));
    assert!(!prod.contains("✓"));

    // 2. Comments are ignored, while regular and raw string literals are inspected.
    let glyph_src = r####"
// Doc comment mentioning ✓ and ▸ should not trigger
/* Nested /* ☑ */ comment should not trigger */
let a = "clean // not a comment";
let b = r#"bad ↳ glyph"#;
let c = '▾';
let lifetime_only: &'static str = "ok";
"####;
    let lits = extract_string_and_char_literals(glyph_src);
    assert_eq!(lits.len(), 4);
    assert!(lits.iter().any(|(_, s)| s.contains('↳')));
    assert!(lits.iter().any(|(_, s)| s.contains('▾')));
    assert!(!lits.iter().any(|(_, s)| s.contains('✓')));
    assert!(!lits.iter().any(|(_, s)| s.contains('☑')));

    // 3. Multi-line `.suffix(" mm")` and `.suffix(" mm/min")` are detected; unit helper vars are not.
    let suffix_src = r#"
DragValue::new(&mut x)
    .suffix(
        " mm"
    );
DragValue::new(&mut f).suffix(" mm/min");
// .suffix(" mm") inside a comment is ignored
DragValue::new(&mut u).suffix(unit.suffix());
"#;
    let suffix_hits = find_hardcoded_mm_suffix_calls(&strip_comments(suffix_src));
    assert_eq!(suffix_hits.len(), 2);
    assert_eq!(suffix_hits[0].1, " mm");
    assert_eq!(suffix_hits[1].1, " mm/min");

    // 4. Direct `egui::Window::new` and imported `Window::new` are detected; `MyWindow::new` is not.
    let win_src = r#"
let _a = egui::Window::new("Modal");
let _b = Window::new("Imported");
let _c = MyWindow::new("CustomType");
// egui::Window::new("Commented")
"#;
    assert_eq!(
        find_egui_window_new_calls(&strip_comments(win_src)).len(),
        2
    );

    // 5. Raw Color32 constructors are caught while ColorImage::from_rgba_unmultiplied is ignored.
    let col_src = r#"
let _img = egui::ColorImage::from_rgba_unmultiplied([1, 1], &[0, 0, 0, 255]);
let _bad1 = egui::Color32::from_rgb(10, 20, 30);
let _bad2 = Color32::from_gray(42);
"#;
    assert_eq!(find_raw_color32_calls(&strip_comments(col_src)).len(), 2);
}
