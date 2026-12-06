//! Deterministic GitHub-Flavored Markdown renderer emitting `docs/cli-reference.md`.

use std::fmt::Write;

use super::{ArgDoc, CategoryId, CliSchemaDoc, CommandDoc};

/// Renders the complete, deterministic Markdown CLI reference companion for `docs/cli-reference.md`.
#[must_use]
pub fn render_cli_reference_markdown(schema: &CliSchemaDoc) -> String {
    let mut out = String::with_capacity(96 * 1024);

    let _ = writeln!(out, "# ChipCutter CLI Reference (`{}`)", schema.binary_name);
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "> **Auto-Generated Reference (`v{}`)** — Introspected directly from `Cli::command()` via `cargo run --locked -p chip-cli --example generate_cli_docs`. Do not hand-edit this file; edit `clap` doc comments or `crates/chip-cli/src/docgen/` and regenerate.",
        schema.version
    );
    let _ = writeln!(
        out,
        "> **Interactive Searchable Version:** [https://rk29.github.io/ChipCutter/cli-reference.html](https://rk29.github.io/ChipCutter/cli-reference.html) · **Guided Walkthrough:** [Tutorial 33: Scriptable Headless CLI Project Authoring](tutorials/33-scriptable-cli-project-authoring.md)"
    );
    let _ = writeln!(out);
    if !schema.about.is_empty() {
        let _ = writeln!(out, "{}", schema.about);
        let _ = writeln!(out);
    }

    // Overview stats table
    let _ = writeln!(out, "| Metric | Count |");
    let _ = writeln!(out, "|---|---|");
    let _ = writeln!(
        out,
        "| Binary | `{}` (`v{}`) |",
        schema.binary_name, schema.version
    );
    let _ = writeln!(
        out,
        "| Top-Level Commands | {} |",
        schema.total_top_level_commands
    );
    let _ = writeln!(
        out,
        "| Total Commands & Subcommands | {} ({} executable leaves) |",
        schema.total_command_nodes, schema.total_leaf_commands
    );
    let _ = writeln!(
        out,
        "| Documented Arguments & Flags | {} |",
        schema.total_options
    );
    let _ = writeln!(out);

    // Quick Reference Sections
    let _ = writeln!(out, "## Quick Reference");
    let _ = writeln!(out);
    let _ = writeln!(out, "- [Global Usage & Options](#global-usage--options)");
    let _ = writeln!(out, "- [Command Directory](#command-directory)");
    let _ = writeln!(out, "- [Exit Codes](#exit-codes)");
    let _ = writeln!(out, "- [Environment Variables](#environment-variables)");
    let _ = writeln!(
        out,
        "- [JSON Output Contract (`--json`)](#json-output-contract---json)"
    );
    let _ = writeln!(
        out,
        "- [End-to-End Composable Workflow Recipes](#end-to-end-composable-workflow-recipes)"
    );
    let _ = writeln!(out);

    // Global Usage & Options
    let _ = writeln!(out, "## Global Usage & Options");
    let _ = writeln!(out);
    let _ = writeln!(out, "```bash");
    let _ = writeln!(out, "{} <COMMAND> [OPTIONS]", schema.binary_name);
    let _ = writeln!(out, "{} --help", schema.binary_name);
    let _ = writeln!(out, "{} --version", schema.binary_name);
    let _ = writeln!(out, "```");
    let _ = writeln!(out);
    let _ = writeln!(out, "| Flag | Description |");
    let _ = writeln!(out, "|---|---|");
    let _ = writeln!(
        out,
        "| `-h`, `--help` | Print command usage, flags, and subcommands (available on every command and subcommand). |"
    );
    let _ = writeln!(
        out,
        "| `-V`, `--version` | Print the `chipcutter` semantic version (`{}`). |",
        schema.version
    );
    let _ = writeln!(out);

    // Table of Contents / Command Directory
    let _ = writeln!(out, "## Command Directory");
    let _ = writeln!(out);
    for cat in &schema.categories {
        let cat_cmds = schema.commands_in_category(cat.id);
        if cat_cmds.is_empty() {
            continue;
        }
        let _ = writeln!(
            out,
            "### {} ({} top-level · {} total)",
            cat.title, cat.top_level_count, cat.total_command_count
        );
        let _ = writeln!(out);
        let _ = writeln!(out, "{}", cat.description);
        let _ = writeln!(out);
        for cmd in cat_cmds {
            render_toc_entry(&mut out, cmd, 0);
        }
        let _ = writeln!(out);
    }

    // Exit Codes
    let _ = writeln!(out, "## Exit Codes");
    let _ = writeln!(out);
    let _ = writeln!(out, "| Code | Meaning | Details |");
    let _ = writeln!(out, "|---|---|---|");
    for exit in &schema.exit_codes {
        let _ = writeln!(
            out,
            "| `{}` | **{}** | {} |",
            exit.code,
            escape_md_cell(exit.meaning),
            escape_md_cell(exit.details)
        );
    }
    let _ = writeln!(out);

    // Environment Variables
    let _ = writeln!(out, "## Environment Variables");
    let _ = writeln!(out);
    let _ = writeln!(out, "| Variable | Default Behavior | Details |");
    let _ = writeln!(out, "|---|---|---|");
    for env in &schema.env_vars {
        let _ = writeln!(
            out,
            "| `{}` | {} | {} |",
            env.name,
            escape_md_cell(env.default_behavior),
            escape_md_cell(env.details)
        );
    }
    let _ = writeln!(out);

    // Full Command Reference grouped by category
    let _ = writeln!(out, "## Command Reference");
    let _ = writeln!(out);
    for &cat_id in &CategoryId::ALL {
        let cat_cmds = schema.commands_in_category(cat_id);
        if cat_cmds.is_empty() {
            continue;
        }
        let _ = writeln!(out, "---");
        let _ = writeln!(out);
        let _ = writeln!(out, "### Category: {}", cat_id.title());
        let _ = writeln!(out);
        let _ = writeln!(out, "{}", cat_id.description());
        let _ = writeln!(out);

        for cmd in cat_cmds {
            render_command_section(&mut out, cmd);
        }
    }

    // JSON Output Contract
    let _ = writeln!(out, "---");
    let _ = writeln!(out);
    let _ = writeln!(out, "## JSON Output Contract (`--json`)");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "Commands accepting `--json` emit a single deterministic JSON document to `stdout` while routing human logs and `RUST_LOG` diagnostics strictly to `stderr`."
    );
    let _ = writeln!(out);
    for js in &schema.json_schemas {
        let _ = writeln!(out, "### {}", js.title);
        let _ = writeln!(out);
        let _ = writeln!(out, "- **Applies to:** `{}`", js.commands);
        let _ = writeln!(out, "- **Contract:** {}", js.summary);
        let _ = writeln!(out);
        let _ = writeln!(out, "```json");
        let _ = writeln!(out, "{}", js.example_json);
        let _ = writeln!(out, "```");
        let _ = writeln!(out);
    }

    // End-to-End Composable Recipes
    let _ = writeln!(out, "---");
    let _ = writeln!(out);
    let _ = writeln!(out, "## End-to-End Composable Workflow Recipes");
    let _ = writeln!(out);
    for recipe in &schema.recipes {
        let _ = writeln!(out, "### {}", recipe.title);
        let _ = writeln!(out);
        let _ = writeln!(out, "{}", recipe.summary);
        let _ = writeln!(out);
        let _ = writeln!(out, "```bash");
        let _ = writeln!(out, "{}", recipe.script);
        let _ = writeln!(out, "```");
        let _ = writeln!(out);
    }

    out
}

fn render_toc_entry(out: &mut String, cmd: &CommandDoc, indent: usize) {
    for _ in 0..indent {
        out.push_str("  ");
    }
    let summary = first_sentence_or_about(&cmd.about);
    if summary.is_empty() {
        let _ = writeln!(out, "- [`{}`](#{})", cmd.invocation, cmd.slug);
    } else {
        let _ = writeln!(out, "- [`{}`](#{}) — {}", cmd.invocation, cmd.slug, summary);
    }
    for sub in &cmd.subcommands {
        render_toc_entry(out, sub, indent + 1);
    }
}

fn render_command_section(out: &mut String, cmd: &CommandDoc) {
    let _ = writeln!(out, "<a id=\"{}\"></a>", cmd.slug);
    let heading_level = if cmd.depth == 0 { "####" } else { "#####" };
    let _ = writeln!(out, "{heading_level} `{}`", cmd.invocation);
    let _ = writeln!(out);

    if !cmd.about.is_empty() {
        let _ = writeln!(out, "{}", cmd.about);
        let _ = writeln!(out);
    }
    if let Some(long_about) = &cmd.long_about {
        let _ = writeln!(out, "{long_about}");
        let _ = writeln!(out);
    }
    if !cmd.aliases.is_empty() {
        let aliases = cmd
            .aliases
            .iter()
            .map(|a| format!("`{a}`"))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(out, "**Aliases:** {aliases}");
        let _ = writeln!(out);
    }

    let _ = writeln!(out, "```bash");
    let _ = writeln!(out, "{}", cmd.usage);
    let _ = writeln!(out, "```");
    let _ = writeln!(out);

    if !cmd.subcommands.is_empty() {
        let _ = writeln!(out, "| Subcommand | Summary |");
        let _ = writeln!(out, "|---|---|");
        for sub in &cmd.subcommands {
            let _ = writeln!(
                out,
                "| [`{}`](#{}) | {} |",
                sub.name,
                sub.slug,
                escape_md_cell(&sub.about)
            );
        }
        let _ = writeln!(out);
    }

    if !cmd.positionals.is_empty() {
        let _ = writeln!(out, "**Positional Arguments**");
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "| Argument | Required | Default / Values | Description |"
        );
        let _ = writeln!(out, "|---|---|---|---|");
        for pos in &cmd.positionals {
            render_arg_row(out, pos);
        }
        let _ = writeln!(out);
    }

    if !cmd.options.is_empty() {
        let _ = writeln!(out, "**Options & Flags**");
        let _ = writeln!(out);
        let _ = writeln!(out, "| Flag | Type | Default / Values | Description |");
        let _ = writeln!(out, "|---|---|---|---|");
        for opt in &cmd.options {
            render_arg_row(out, opt);
        }
        let _ = writeln!(out);
    }

    for sub in &cmd.subcommands {
        render_command_section(out, sub);
    }
}

fn render_arg_row(out: &mut String, arg: &ArgDoc) {
    let spec = format_arg_spec_md(arg);
    let kind = if arg.positional {
        if arg.required {
            "required".to_string()
        } else {
            "optional".to_string()
        }
    } else {
        let mut tags = Vec::new();
        if arg.required {
            tags.push("required");
        }
        match arg.action.as_str() {
            "flag" => tags.push("flag"),
            "count" => tags.push("count"),
            "append" => tags.push("repeatable"),
            _ => tags.push("value"),
        }
        tags.join(", ")
    };

    let mut meta_parts = Vec::new();
    if !arg.default_values.is_empty() {
        let defaults = arg
            .default_values
            .iter()
            .map(|d| inline_code_md(d))
            .collect::<Vec<_>>()
            .join(", ");
        meta_parts.push(format!("Default: {defaults}"));
    }
    if !arg.possible_values.is_empty() {
        let vals = arg
            .possible_values
            .iter()
            .map(|pv| inline_code_md(&pv.name))
            .collect::<Vec<_>>()
            .join(", ");
        meta_parts.push(format!("Values: {vals}"));
    }
    if let Some(num_args) = &arg.num_args {
        meta_parts.push(format!("Arity: `{num_args}`"));
    }
    if !arg.aliases.is_empty() {
        let aliases = arg
            .aliases
            .iter()
            .map(|a| format!("`--{a}`"))
            .collect::<Vec<_>>()
            .join(", ");
        meta_parts.push(format!("Alias: {aliases}"));
    }
    let meta = if meta_parts.is_empty() {
        "—".to_string()
    } else {
        meta_parts.join("<br>")
    };

    let desc_raw = arg.long_help.as_deref().unwrap_or(&arg.help);
    let desc = if desc_raw.is_empty() {
        "—".to_string()
    } else {
        escape_md_cell(desc_raw)
    };

    let _ = writeln!(out, "| {spec} | {kind} | {meta} | {desc} |");
}

fn format_arg_spec_md(arg: &ArgDoc) -> String {
    if arg.positional {
        let name = arg
            .value_names
            .first()
            .cloned()
            .unwrap_or_else(|| arg.id.to_ascii_uppercase());
        return format!("`<{name}>`");
    }

    let mut parts = Vec::new();
    if let Some(short) = arg.short {
        parts.push(format!("`-{short}`"));
    }
    if let Some(long) = &arg.long {
        if arg.takes_value {
            let val = arg
                .value_names
                .first()
                .cloned()
                .unwrap_or_else(|| arg.id.to_ascii_uppercase());
            parts.push(format!("`--{long} <{val}>`"));
        } else {
            parts.push(format!("`--{long}`"));
        }
    }
    if parts.is_empty() {
        format!("`{}`", arg.id)
    } else {
        parts.join(", ")
    }
}

fn inline_code_md(s: &str) -> String {
    let clean = escape_md_cell(s);
    if clean.contains('`') {
        format!("`` {clean} ``")
    } else {
        format!("`{clean}`")
    }
}

fn escape_md_cell(text: &str) -> String {
    text.replace('|', "\\|")
        .replace('\r', "")
        .replace('\n', "<br>")
}

fn first_sentence_or_about(about: &str) -> String {
    about.lines().next().unwrap_or_default().trim().to_string()
}
