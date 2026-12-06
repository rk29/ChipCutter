#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Automated drift-prevention parity tests for the auto-generated CLI Reference
//! (`docs/cli-reference.html` and `docs/cli-reference.md`, Milestone 136).

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use chip_cli::{
    Cli,
    docgen::{
        cli_docs_paths, extract_cli_schema, render_cli_reference_html,
        render_cli_reference_markdown,
    },
};
use clap::{ArgAction, Command, CommandFactory};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("failed to canonicalize repository root from CARGO_MANIFEST_DIR")
}

struct WalkedCommand {
    invocation: String,
    long_flags: Vec<String>,
    possible_values: Vec<String>,
    default_values: Vec<String>,
}

fn walk_clap_commands(
    binary: &str,
    cmd: &Command,
    prefix: &[String],
    out: &mut Vec<WalkedCommand>,
) {
    for sub in cmd.get_subcommands() {
        if sub.is_hide_set() || sub.get_name() == "help" {
            continue;
        }
        let mut path = prefix.to_vec();
        path.push(sub.get_name().to_string());
        let invocation = format!("{binary} {}", path.join(" "));

        let mut long_flags = Vec::new();
        let mut possible_values = Vec::new();
        let mut default_values = Vec::new();

        for arg in sub.get_arguments() {
            if arg.is_hide_set()
                || matches!(
                    arg.get_action(),
                    ArgAction::Help
                        | ArgAction::HelpShort
                        | ArgAction::HelpLong
                        | ArgAction::Version
                )
            {
                continue;
            }
            if let Some(long) = arg.get_long() {
                long_flags.push(format!("--{long}"));
            }
            let takes_value = matches!(arg.get_action(), ArgAction::Set | ArgAction::Append)
                || arg.get_action().takes_values();
            if takes_value {
                for pv in arg.get_possible_values() {
                    if !pv.is_hide_set() {
                        possible_values.push(pv.get_name().to_string());
                    }
                }
                for dv in arg.get_default_values() {
                    default_values.push(dv.to_string_lossy().into_owned());
                }
            }
        }

        out.push(WalkedCommand {
            invocation,
            long_flags,
            possible_values,
            default_values,
        });

        walk_clap_commands(binary, sub, &path, out);
    }
}

#[test]
fn cli_reference_covers_every_clap_subcommand_flag_and_value_enum() {
    let root = repo_root();
    let (html_path, md_path) = cli_docs_paths(&root);
    let html = fs::read_to_string(&html_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", html_path.display()));
    let md = fs::read_to_string(&md_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", md_path.display()));

    let mut clap_root = Cli::command();
    clap_root.build();
    let binary = clap_root.get_name().to_string();

    let mut walked = Vec::new();
    walk_clap_commands(&binary, &clap_root, &[], &mut walked);
    assert!(
        walked.len() >= 100,
        "expected >= 100 clap command/subcommand nodes, walked only {}",
        walked.len()
    );

    let mut missing = Vec::new();
    for entry in &walked {
        if !html.contains(&entry.invocation) {
            missing.push(format!("HTML missing command '{}'", entry.invocation));
        }
        if !md.contains(&entry.invocation) {
            missing.push(format!("Markdown missing command '{}'", entry.invocation));
        }
        for flag in &entry.long_flags {
            if !html.contains(flag) {
                missing.push(format!(
                    "HTML missing flag '{flag}' for '{}'",
                    entry.invocation
                ));
            }
            if !md.contains(flag) {
                missing.push(format!(
                    "Markdown missing flag '{flag}' for '{}'",
                    entry.invocation
                ));
            }
        }
        for pv in &entry.possible_values {
            if !html.contains(pv) {
                missing.push(format!(
                    "HTML missing possible value '{pv}' for '{}'",
                    entry.invocation
                ));
            }
            if !md.contains(pv) {
                missing.push(format!(
                    "Markdown missing possible value '{pv}' for '{}'",
                    entry.invocation
                ));
            }
        }
        for dv in &entry.default_values {
            if !html.contains(dv) {
                missing.push(format!(
                    "HTML missing default value '{dv}' for '{}'",
                    entry.invocation
                ));
            }
            if !md.contains(dv) {
                missing.push(format!(
                    "Markdown missing default value '{dv}' for '{}'",
                    entry.invocation
                ));
            }
        }
    }

    assert!(
        missing.is_empty(),
        "CLI reference parity failures ({}):\n  {}",
        missing.len(),
        missing.join("\n  ")
    );
}

#[test]
fn cli_reference_files_match_generator_output_exactly() {
    let root = repo_root();
    let (html_path, md_path) = cli_docs_paths(&root);

    let schema_a = extract_cli_schema();
    let html_a = render_cli_reference_html(&schema_a);
    let md_a = render_cli_reference_markdown(&schema_a);

    let schema_b = extract_cli_schema();
    let html_b = render_cli_reference_html(&schema_b);
    let md_b = render_cli_reference_markdown(&schema_b);

    assert_eq!(
        html_a, html_b,
        "HTML CLI reference rendering must be deterministic"
    );
    assert_eq!(
        md_a, md_b,
        "Markdown CLI reference rendering must be deterministic"
    );

    let checked_in_html = fs::read_to_string(&html_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", html_path.display()));
    assert_eq!(
        checked_in_html,
        html_a,
        "{} is out of sync with Cli::command(). Regenerate with:\n  cargo run --locked -p chip-cli --example generate_cli_docs",
        html_path.display()
    );

    let checked_in_md = fs::read_to_string(&md_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", md_path.display()));
    assert_eq!(
        checked_in_md,
        md_a,
        "{} is out of sync with Cli::command(). Regenerate with:\n  cargo run --locked -p chip-cli --example generate_cli_docs",
        md_path.display()
    );
}

#[test]
fn cli_reference_html_has_balanced_anchors_and_no_unescaped_placeholders() {
    let root = repo_root();
    let (html_path, _) = cli_docs_paths(&root);
    let html = fs::read_to_string(&html_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", html_path.display()));

    assert!(
        html.starts_with("---\nlayout: null\n---\n<!DOCTYPE html>\n"),
        "{} must begin with Jekyll layout: null front matter + DOCTYPE",
        html_path.display()
    );

    // Extract every `id="cmd-..."` attribute and verify uniqueness & 1-to-1 TOC links
    let mut found_anchors = BTreeSet::new();
    let mut cursor = html.as_str();
    while let Some(pos) = cursor.find("id=\"cmd-") {
        let rest = &cursor[pos + 4..];
        let end = rest
            .find('"')
            .expect("unclosed id attribute in docs/cli-reference.html");
        let slug = &rest[..end];
        assert!(
            found_anchors.insert(slug.to_string()),
            "duplicate command anchor id='{slug}' in {}",
            html_path.display()
        );
        cursor = &rest[end + 1..];
    }

    let schema = extract_cli_schema();
    let expected_anchors: BTreeSet<String> = schema
        .all_commands_preorder()
        .into_iter()
        .map(|cmd| cmd.slug.clone())
        .collect();
    assert_eq!(
        found_anchors, expected_anchors,
        "HTML #cmd-* anchors must match CliSchemaDoc command slugs 1-to-1"
    );

    for slug in &expected_anchors {
        let toc_href = format!("href=\"#{slug}\"");
        assert!(
            html.contains(&toc_href),
            "HTML sidebar TOC / permalink must link to #{slug}"
        );
    }

    // Verify no raw unescaped clap placeholder angle brackets leaked outside HTML tags
    for forbidden in [
        "<PROJECT>",
        "<OUTPUT>",
        "<PATH>",
        "<COMMAND>",
        "<OPTIONS>",
        "<ARCHIVE>",
    ] {
        assert!(
            !html.contains(forbidden),
            "found unescaped placeholder '{forbidden}' in {} (expected HTML-escaped entities)",
            html_path.display()
        );
    }

    // Verify balanced open/close counts for structural HTML tags outside <script> and <style>
    let stripped = strip_tag_block(&strip_tag_block(&html, "script"), "style");
    for tag in [
        "html", "head", "body", "header", "nav", "main", "aside", "section", "article", "details",
        "summary", "div", "table", "thead", "tbody", "tr", "pre", "code", "footer",
    ] {
        let open_count = count_opening_tags(&stripped, tag);
        let close_count = stripped.matches(&format!("</{tag}>")).count();
        assert_eq!(
            open_count,
            close_count,
            "unbalanced <{tag}> tags in {}: {open_count} open vs {close_count} close",
            html_path.display()
        );
    }
}

fn strip_tag_block(html: &str, tag: &str) -> String {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find(&open) {
        out.push_str(&rest[..start]);
        if let Some(end_rel) = rest[start..].find(&close) {
            rest = &rest[start + end_rel + close.len()..];
        } else {
            break;
        }
    }
    out.push_str(rest);
    out
}

fn count_opening_tags(html: &str, tag: &str) -> usize {
    let needle = format!("<{tag}");
    let bytes = html.as_bytes();
    let mut count = 0usize;
    let mut offset = 0usize;
    while let Some(pos) = html[offset..].find(&needle) {
        let after = offset + pos + needle.len();
        if after < bytes.len() {
            let next = bytes[after];
            if next == b'>' || next == b' ' || next == b'\n' || next == b'\t' {
                count += 1;
            }
        }
        offset = after;
    }
    count
}
