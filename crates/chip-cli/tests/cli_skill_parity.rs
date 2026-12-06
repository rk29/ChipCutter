//! Automated parity & smoke verification for the `skills/chipcutter-cli/` Agent Skill (M137).
//!
//! Guarantees that:
//! 1. `skills/chipcutter-cli/SKILL.md` has valid YAML frontmatter (`name: chipcutter-cli`,
//!    non-empty `description`), stays concise (`<= 300` lines), and ships all 7 modular reference
//!    sheets under `skills/chipcutter-cli/references/`.
//! 2. 100% of non-hidden top-level and nested subcommand paths registered in `chip_cli::Cli`
//!    appear in the skill documentation so the skill can never drift behind the real CLI.
//! 3. Every relative Markdown link across `skills/chipcutter-cli/` resolves to an existing file.
//! 4. A representative end-to-end Pure-2D recipe from `references/json-schemas-and-recipes.md`
//!    executes cleanly with exit 0 and emits verified G-code + `build_summary.json`.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

use chip_cli::{Cli, run_from_args};
use clap::CommandFactory;

const EXPECTED_REFERENCE_SHEETS: &[&str] = &[
    "project-and-cad.md",
    "setups-wcs-stock.md",
    "workholding.md",
    "tools-materials-posts.md",
    "operations-and-strategies.md",
    "analysis-simulation-build.md",
    "json-schemas-and-recipes.md",
];

fn repo_root() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    match manifest_dir.parent().and_then(Path::parent) {
        Some(root) => root.to_path_buf(),
        None => panic!(
            "failed to resolve workspace root from CARGO_MANIFEST_DIR={}",
            manifest_dir.display()
        ),
    }
}

fn skill_dir() -> PathBuf {
    repo_root().join("skills").join("chipcutter-cli")
}

fn read_text(path: &Path) -> String {
    match fs::read_to_string(path) {
        Ok(s) => s,
        Err(err) => panic!("failed to read {}: {err}", path.display()),
    }
}

fn collect_skill_markdown_files() -> Vec<PathBuf> {
    let base = skill_dir();
    let mut files = vec![base.join("SKILL.md")];
    let refs_dir = base.join("references");
    let entries = match fs::read_dir(&refs_dir) {
        Ok(rd) => rd,
        Err(err) => panic!("failed to read {}: {err}", refs_dir.display()),
    };
    let mut ref_paths: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("md"))
        .collect();
    ref_paths.sort();
    files.extend(ref_paths);
    files
}

fn collect_non_hidden_subcommand_paths(
    cmd: &clap::Command,
    prefix: &[String],
    out: &mut Vec<String>,
) {
    for sub in cmd.get_subcommands() {
        let name = sub.get_name();
        if sub.is_hide_set() || name == "help" {
            continue;
        }
        let mut path = prefix.to_vec();
        path.push(name.to_string());
        out.push(path.join(" "));
        collect_non_hidden_subcommand_paths(sub, &path, out);
    }
}

fn is_token_boundary(ch: char) -> bool {
    !(ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

fn corpus_mentions_command_path(corpus: &str, cmd_path: &str) -> bool {
    let mut start = 0;
    while let Some(rel) = corpus[start..].find(cmd_path) {
        let idx = start + rel;
        let end = idx + cmd_path.len();
        let before_ok = corpus[..idx]
            .chars()
            .next_back()
            .is_none_or(is_token_boundary);
        let after_ok = corpus[end..].chars().next().is_none_or(is_token_boundary);
        if before_ok && after_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

fn extract_markdown_links(text: &str) -> Vec<String> {
    let mut links = Vec::new();
    let mut in_fenced_code = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_fenced_code = !in_fenced_code;
            continue;
        }
        if in_fenced_code {
            continue;
        }
        let bytes = line.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'[' {
                // Skip image syntax `![...]` only if needed? Images should resolve too!
                if let Some(close_bracket) = line[i + 1..].find(']') {
                    let after_bracket = i + 1 + close_bracket + 1;
                    if after_bracket < bytes.len()
                        && bytes[after_bracket] == b'('
                        && let Some(close_paren) = line[after_bracket + 1..].find(')')
                    {
                        let raw_target = line[after_bracket + 1..after_bracket + 1 + close_paren]
                            .trim()
                            .to_string();
                        if !raw_target.is_empty() {
                            links.push(raw_target);
                        }
                        i = after_bracket + 1 + close_paren + 1;
                        continue;
                    }
                }
            }
            i += 1;
        }
    }
    links
}

struct ScopedTempDir(PathBuf);

impl ScopedTempDir {
    fn new(tag: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "chipcutter_skill_parity_{tag}_{}_{}",
            std::process::id(),
            seq
        ));
        if let Err(err) = fs::create_dir_all(&dir) {
            panic!("failed to create temp dir {}: {err}", dir.display());
        }
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for ScopedTempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run_ok(args: &[&str]) -> String {
    let mut argv = Vec::with_capacity(args.len() + 1);
    argv.push("chipcutter");
    argv.extend_from_slice(args);
    let out = run_from_args(argv);
    assert_eq!(
        out.exit_code,
        0,
        "command `chipcutter {}` failed (exit {})\nstdout:\n{}\nstderr:\n{}",
        args.join(" "),
        out.exit_code,
        out.stdout,
        out.stderr
    );
    out.stdout
}

#[test]
fn skill_frontmatter_and_structure_are_valid() {
    let skill_md_path = skill_dir().join("SKILL.md");
    let content = read_text(&skill_md_path);

    let lines: Vec<&str> = content.lines().collect();
    assert!(
        lines.len() <= 300,
        "skills/chipcutter-cli/SKILL.md must stay <= 300 lines (got {} lines)",
        lines.len()
    );
    assert_eq!(
        lines.first().copied(),
        Some("---"),
        "SKILL.md must begin with YAML frontmatter delimiter `---`"
    );

    let closing_idx = match lines.iter().skip(1).position(|l| l.trim() == "---") {
        Some(rel) => rel + 1,
        None => panic!("SKILL.md is missing closing YAML frontmatter delimiter `---`"),
    };

    let mut found_name = None;
    let mut found_description = None;
    for line in &lines[1..closing_idx] {
        if let Some(rest) = line.strip_prefix("name:") {
            found_name = Some(rest.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("description:") {
            found_description = Some(rest.trim().to_string());
        }
    }

    assert_eq!(
        found_name.as_deref(),
        Some("chipcutter-cli"),
        "SKILL.md YAML frontmatter must declare `name: chipcutter-cli`"
    );
    assert!(
        found_description
            .as_deref()
            .is_some_and(|d| !d.is_empty() && d.len() >= 20),
        "SKILL.md YAML frontmatter must declare a non-empty descriptive `description:`"
    );

    let refs_dir = skill_dir().join("references");
    for sheet in EXPECTED_REFERENCE_SHEETS {
        let p = refs_dir.join(sheet);
        assert!(
            p.is_file(),
            "expected modular reference sheet missing: {}",
            p.display()
        );
        assert!(
            content.contains(&format!("references/{sheet}")),
            "SKILL.md routing table must reference `references/{sheet}`"
        );
    }
}

#[test]
fn skill_covers_every_user_facing_cli_subcommand() {
    let root_cmd = Cli::command();
    let mut all_paths = Vec::new();
    collect_non_hidden_subcommand_paths(&root_cmd, &[], &mut all_paths);
    assert!(
        !all_paths.is_empty(),
        "Cli::command() unexpectedly yielded zero subcommands"
    );

    let mut corpus = String::new();
    for file in collect_skill_markdown_files() {
        corpus.push_str(&read_text(&file));
        corpus.push('\n');
    }

    let mut missing = Vec::new();
    for path in &all_paths {
        if !corpus_mentions_command_path(&corpus, path) {
            missing.push(path.clone());
        }
    }

    assert!(
        missing.is_empty(),
        "skills/chipcutter-cli/ is missing {} CLI command/subcommand path(s) out of {} total:\n  - {}",
        missing.len(),
        all_paths.len(),
        missing.join("\n  - ")
    );
    println!(
        "Verified 100% coverage across {} non-hidden CLI command/subcommand paths.",
        all_paths.len()
    );
}

#[test]
fn skill_markdown_links_resolve_on_disk() {
    let files = collect_skill_markdown_files();
    assert!(
        files.len() > EXPECTED_REFERENCE_SHEETS.len(),
        "expected SKILL.md plus all {} reference sheets",
        EXPECTED_REFERENCE_SHEETS.len()
    );

    let mut broken = Vec::new();
    let mut checked = BTreeSet::new();

    for md_path in &files {
        let content = read_text(md_path);
        let parent = match md_path.parent() {
            Some(p) => p,
            None => continue,
        };
        for target in extract_markdown_links(&content) {
            if target.starts_with("http://")
                || target.starts_with("https://")
                || target.starts_with("mailto:")
                || target.starts_with('#')
            {
                continue;
            }
            let file_part = target.split('#').next().unwrap_or(&target).trim();
            if file_part.is_empty() {
                continue;
            }
            let resolved = parent.join(file_part);
            checked.insert(resolved.clone());
            if !resolved.exists() {
                broken.push(format!(
                    "{} -> `{target}` (resolved to {})",
                    md_path.display(),
                    resolved.display()
                ));
            }
        }
    }

    assert!(
        !checked.is_empty(),
        "expected at least one relative Markdown link across skills/chipcutter-cli/"
    );
    assert!(
        broken.is_empty(),
        "broken relative Markdown link(s) in skills/chipcutter-cli/:\n  - {}",
        broken.join("\n  - ")
    );
}

#[test]
fn skill_smoke_recipe_executes_cleanly() {
    let tmp = ScopedTempDir::new("pure2d_recipe");
    let cfg_dir = tmp.path().join("cfg");
    if let Err(err) = fs::create_dir_all(&cfg_dir) {
        panic!("failed to create cfg dir: {err}");
    }
    let proj_path = tmp.path().join("bracket.chip.toml");
    let out_dir = tmp.path().join("out_pure2d");
    let cfg_str = cfg_dir.to_string_lossy().into_owned();
    let proj_str = proj_path.to_string_lossy().into_owned();
    let out_str = out_dir.to_string_lossy().into_owned();

    // Verify CHIPCUTTER_CONFIG_DIR isolation in a real subprocess (`tools materials --json`).
    let bin = env!("CARGO_BIN_EXE_chipcutter");
    let mat_out = match Command::new(bin)
        .env("CHIPCUTTER_CONFIG_DIR", &cfg_dir)
        .args(["tools", "materials", "--json"])
        .output()
    {
        Ok(o) => o,
        Err(err) => panic!("failed to invoke chipcutter binary: {err}"),
    };
    assert!(
        mat_out.status.success(),
        "chipcutter tools materials --json failed: {}",
        String::from_utf8_lossy(&mat_out.stderr)
    );
    let mats: serde_json::Value = match serde_json::from_slice(&mat_out.stdout) {
        Ok(v) => v,
        Err(err) => panic!("invalid materials JSON: {err}"),
    };
    assert_eq!(
        mats.as_array().map(Vec::len),
        Some(13),
        "expected 13 built-in workpiece materials"
    );

    // Execute Recipe 1 (Pure-2D Parametric Bracket with Holding Tabs) in-process via run_from_args.
    run_ok(&[
        "project",
        "new",
        &proj_str,
        "--name",
        "Pure2D Bracket",
        "--machine",
        "generic",
        "--config-dir",
        &cfg_str,
        "--material",
        "aluminum-6061-t6",
        "--pure-2d",
        "--stock-x",
        "100",
        "--stock-y",
        "60",
        "--stock-z",
        "6",
        "--json",
    ]);
    run_ok(&[
        "workholding",
        "add-spoilboard",
        &proj_str,
        "--thickness",
        "18",
        "--allowed-overcut",
        "0.5",
        "--json",
    ]);
    run_ok(&[
        "sketch",
        "create",
        &proj_str,
        "--name",
        "Plate",
        "--setup",
        "setup_1",
        "--id",
        "sk_plate",
        "--anchor",
        "setup-xy",
        "--plane-ref",
        "stock-top",
        "--cut-depth",
        "6",
        "--json",
    ]);
    run_ok(&[
        "sketch",
        "add-rect",
        &proj_str,
        "--sketch",
        "sk_plate",
        "--id",
        "outer",
        "--anchor",
        "center",
        "--x",
        "50",
        "--y",
        "30",
        "--width",
        "80",
        "--height",
        "40",
        "--corner-radius",
        "4",
        "--json",
    ]);
    run_ok(&[
        "sketch",
        "add-rect",
        &proj_str,
        "--sketch",
        "sk_plate",
        "--id",
        "pocket",
        "--anchor",
        "center",
        "--x",
        "50",
        "--y",
        "30",
        "--width",
        "40",
        "--height",
        "20",
        "--corner-radius",
        "4",
        "--json",
    ]);
    run_ok(&[
        "sketch", "rebuild", &proj_str, "--sketch", "sk_plate", "--json",
    ]);

    run_ok(&[
        "op",
        "add",
        &proj_str,
        "--strategy",
        "pocket-2d",
        "--id",
        "op_pocket",
        "--name",
        "Center Pocket",
        "--tool",
        "T1",
        "--config-dir",
        &cfg_str,
        "--preset",
        "auto",
        "--top",
        "stock_top",
        "--bottom",
        "stock_top-3",
        "--stepdown",
        "1.5",
        "--multiple-depths",
        "true",
        "--json",
    ]);
    run_ok(&[
        "op",
        "select",
        &proj_str,
        "--op",
        "op_pocket",
        "--sketches",
        "sk_plate/entity/pocket",
        "--json",
    ]);

    run_ok(&[
        "op",
        "add",
        &proj_str,
        "--strategy",
        "contour-2d",
        "--id",
        "op_profile",
        "--name",
        "Outer Profile",
        "--tool",
        "T1",
        "--config-dir",
        &cfg_str,
        "--preset",
        "auto",
        "--top",
        "stock_top",
        "--bottom",
        "stock_bottom",
        "--stepdown",
        "2.0",
        "--multiple-depths",
        "true",
        "--tabs-count",
        "4",
        "--tabs-width",
        "5",
        "--tabs-height",
        "1.5",
        "--tabs-shape",
        "triangular",
        "--json",
    ]);
    run_ok(&[
        "op",
        "select",
        &proj_str,
        "--op",
        "op_profile",
        "--sketches",
        "sk_plate/entity/outer",
        "--json",
    ]);

    run_ok(&["advisor", "check", &proj_str, "--strict", "--json"]);
    let val_stdout = run_ok(&[
        "validate",
        &proj_str,
        "--generate",
        "--physics",
        "--strict-physics",
        "--json",
    ]);
    let val_json: serde_json::Value = match serde_json::from_str(&val_stdout) {
        Ok(v) => v,
        Err(err) => panic!("invalid validate JSON: {err}"),
    };
    assert_eq!(val_json["passed"], serde_json::Value::Bool(true));

    let sim_stdout = run_ok(&[
        "simulate",
        &proj_str,
        "--engine",
        "heightmap",
        "--verify-tabs",
        "--json",
    ]);
    let sim_json: serde_json::Value = match serde_json::from_str(&sim_stdout) {
        Ok(v) => v,
        Err(err) => panic!("invalid simulate JSON: {err}"),
    };
    assert_eq!(sim_json["passed"], serde_json::Value::Bool(true));
    assert_eq!(sim_json["setups"][0]["critical_error_count"], 0);
    assert_eq!(
        sim_json["setups"][0]["tab_verification"]["passed"],
        serde_json::Value::Bool(true)
    );

    run_ok(&["build", &proj_str, "-o", &out_str]);

    let summary_path = out_dir.join("build_summary.json");
    assert!(
        summary_path.is_file(),
        "expected build_summary.json at {}",
        summary_path.display()
    );
    let summary_json: serde_json::Value = match serde_json::from_str(&read_text(&summary_path)) {
        Ok(v) => v,
        Err(err) => panic!("invalid build_summary.json: {err}"),
    };
    let emitted_files = match summary_json["files"].as_array() {
        Some(arr) => arr,
        None => panic!("build_summary.json missing `files` array"),
    };
    assert!(
        !emitted_files.is_empty(),
        "build_summary.json reported zero emitted G-code files"
    );
    let first_nc = match emitted_files[0]["filename"].as_str() {
        Some(name) => out_dir.join(name),
        None => panic!("build_summary.json file entry missing `filename`"),
    };
    let gcode = read_text(&first_nc);
    assert!(
        gcode.contains("G90") && (gcode.contains("G1") || gcode.contains("G01")),
        "emitted G-code {} did not contain expected motion commands",
        first_nc.display()
    );
}
