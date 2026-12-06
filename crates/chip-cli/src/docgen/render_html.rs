//! Deterministic Jekyll-compatible HTML renderer emitting `docs/cli-reference.html`.
//!
//! Matches ChipCutter's website aesthetic (`docs/index.html` + `docs/assets/site.css`),
//! includes zero-CDN client-side search, category filter pills, sidebar TOC, copyable
//! command & workflow snippets, `#cmd-<slug>` anchors, and a Dark/Light theme toggle.

use std::fmt::Write;

use super::{ArgDoc, CliSchemaDoc, CommandDoc};

/// Renders the complete, deterministic searchable website page for `docs/cli-reference.html`.
#[must_use]
pub fn render_cli_reference_html(schema: &CliSchemaDoc) -> String {
    let mut out = String::with_capacity(220 * 1024);

    // Jekyll front matter (matches docs/index.html so relative_url resolves cleanly on GitHub Pages)
    out.push_str("---\nlayout: null\n---\n");
    out.push_str("<!DOCTYPE html>\n");
    out.push_str("<html lang=\"en\" data-theme=\"dark\">\n");
    out.push_str("<head>\n");
    out.push_str("  <meta charset=\"utf-8\">\n");
    out.push_str("  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    let _ = writeln!(
        out,
        "  <title>CLI Reference ({} v{}) — ChipCutter</title>",
        escape_html(&schema.binary_name),
        escape_html(&schema.version)
    );
    out.push_str("  <meta name=\"description\" content=\"Auto-generated searchable CLI reference for chipcutter: every command, subcommand, flag, default, value enum, exit code, JSON schema, and workflow recipe.\">\n");
    out.push_str(
        "  <link rel=\"icon\" type=\"image/png\" href=\"{{ '/images/chipcutter-icon.png' | relative_url }}\">\n",
    );
    out.push_str("  <link rel=\"stylesheet\" href=\"{{ '/assets/site.css' | relative_url }}\">\n");
    out.push_str("  <style>\n");
    out.push_str(CLI_REFERENCE_CSS);
    out.push_str("  </style>\n");
    out.push_str("</head>\n");
    out.push_str("<body>\n");

    // Site header (matches docs/index.html and docs/_layouts/default.html)
    out.push_str("  <header class=\"site-header\">\n");
    out.push_str("    <div class=\"nav-inner cli-nav-wide\">\n");
    out.push_str("      <a class=\"brand\" href=\"{{ '/' | relative_url }}\">\n");
    out.push_str("        <img src=\"{{ '/images/chipcutter-icon.png' | relative_url }}\" alt=\"ChipCutter logo\" width=\"28\" height=\"28\">\n");
    out.push_str("        <span>ChipCutter</span>\n");
    out.push_str("      </a>\n");
    out.push_str("      <nav class=\"site-nav\" aria-label=\"Primary\">\n");
    out.push_str("        <a href=\"{{ '/' | relative_url }}\">Home</a>\n");
    out.push_str("        <a href=\"{{ '/samples/' | relative_url }}\">Sample Gallery</a>\n");
    out.push_str("        <a href=\"{{ '/tutorials/' | relative_url }}\">Tutorials</a>\n");
    out.push_str("        <a class=\"active\" href=\"{{ '/cli-reference.html' | relative_url }}\">CLI Reference</a>\n");
    out.push_str("        <a href=\"https://github.com/rk29/ChipCutter/releases\" target=\"_blank\" rel=\"noopener\">Downloads</a>\n");
    out.push_str("        <a href=\"{{ '/progression.html' | relative_url }}\">Progression</a>\n");
    out.push_str("        <button type=\"button\" id=\"cli-theme-toggle\" class=\"cli-theme-btn\" aria-label=\"Toggle dark and light theme\">Light Theme</button>\n");
    out.push_str("        <a class=\"nav-gh\" href=\"https://github.com/rk29/ChipCutter\" target=\"_blank\" rel=\"noopener\">GitHub</a>\n");
    out.push_str("      </nav>\n");
    out.push_str("    </div>\n");
    out.push_str("  </header>\n\n");

    // Hero banner
    out.push_str("  <section class=\"cli-hero\">\n");
    out.push_str("    <div class=\"cli-shell\">\n");
    let _ = writeln!(
        out,
        "      <span class=\"hero-badge\">{} v{} · Auto-Generated from clap · {} Commands · {} Arguments &amp; Flags</span>",
        escape_html(&schema.binary_name),
        escape_html(&schema.version),
        schema.total_command_nodes,
        schema.total_options
    );
    out.push_str("      <h1>ChipCutter Headless CLI Reference</h1>\n");
    let _ = writeln!(
        out,
        "      <p class=\"cli-lead\">{}</p>",
        render_inline_markdown_html(&schema.about)
    );
    out.push_str("      <div class=\"cli-hero-links\">\n");
    out.push_str("        <a class=\"btn btn-primary\" href=\"#commands\">Browse Commands</a>\n");
    out.push_str("        <a class=\"btn\" href=\"#recipes\">Workflow Recipes</a>\n");
    out.push_str("        <a class=\"btn\" href=\"#json-schemas\">JSON Schemas</a>\n");
    out.push_str("        <a class=\"btn\" href=\"{{ '/tutorials/33-scriptable-cli-project-authoring.html' | relative_url }}\">Tutorial 33: Scriptable CLI</a>\n");
    out.push_str("        <a class=\"btn\" href=\"https://github.com/rk29/ChipCutter/blob/main/docs/cli-reference.md\" target=\"_blank\" rel=\"noopener\">Markdown Companion</a>\n");
    out.push_str("      </div>\n");

    // Search & Category filter bar
    out.push_str(
        "      <div class=\"cli-controls\" role=\"search\" aria-label=\"Filter CLI commands\">\n",
    );
    out.push_str("        <div class=\"cli-search-row\">\n");
    out.push_str("          <label class=\"sr-only\" for=\"cli-search\">Search CLI commands, flags, and enums</label>\n");
    out.push_str("          <input id=\"cli-search\" type=\"search\" autocomplete=\"off\" spellcheck=\"false\" placeholder=\"Search commands, flags (--strict-physics, --rot-axis, --emit-cl), value enums...\">\n");
    out.push_str("          <button type=\"button\" id=\"cli-search-clear\" class=\"cli-ctrl-btn\">Clear</button>\n");
    out.push_str("          <button type=\"button\" id=\"cli-expand-all\" class=\"cli-ctrl-btn\">Expand All</button>\n");
    out.push_str("          <button type=\"button\" id=\"cli-collapse-all\" class=\"cli-ctrl-btn\">Collapse All</button>\n");
    out.push_str("        </div>\n");
    out.push_str("        <div class=\"cli-filter-row\">\n");
    out.push_str(
        "          <div class=\"cli-pills\" role=\"group\" aria-label=\"Filter by category\">\n",
    );
    let _ = writeln!(
        out,
        "            <button type=\"button\" class=\"cli-pill active\" data-filter=\"all\" aria-pressed=\"true\">All <span class=\"pill-count\">{}</span></button>",
        schema.total_command_nodes
    );
    for cat in &schema.categories {
        let _ = writeln!(
            out,
            "            <button type=\"button\" class=\"cli-pill\" data-filter=\"{}\" aria-pressed=\"false\">{} <span class=\"pill-count\">{}</span></button>",
            escape_html(&cat.slug),
            escape_html(&cat.title),
            cat.total_command_count
        );
    }
    out.push_str("          </div>\n");
    let _ = writeln!(
        out,
        "          <div id=\"cli-match-count\" class=\"cli-match-count\" aria-live=\"polite\">Showing {} of {} commands</div>",
        schema.total_command_nodes, schema.total_command_nodes
    );
    out.push_str("        </div>\n");
    out.push_str("      </div>\n");
    out.push_str("    </div>\n");
    out.push_str("  </section>\n\n");

    // Two-column shell: Sidebar TOC + Main reference column
    out.push_str("  <div class=\"cli-shell cli-layout\">\n");

    // Sidebar TOC
    out.push_str("    <aside class=\"cli-sidebar\" aria-label=\"CLI command navigation\">\n");
    out.push_str("      <div class=\"cli-toc-group\">\n");
    out.push_str("        <div class=\"cli-toc-heading\">Reference Sections</div>\n");
    out.push_str("        <ul class=\"cli-toc-list\">\n");
    out.push_str("          <li><a href=\"#global-options\">Global Usage &amp; Options</a></li>\n");
    out.push_str("          <li><a href=\"#exit-codes\">Exit Codes</a></li>\n");
    out.push_str("          <li><a href=\"#env-vars\">Environment Variables</a></li>\n");
    out.push_str("          <li><a href=\"#json-schemas\">JSON Output Contract</a></li>\n");
    out.push_str("          <li><a href=\"#recipes\">Workflow Recipes</a></li>\n");
    out.push_str("        </ul>\n");
    out.push_str("      </div>\n");

    for cat in &schema.categories {
        let cat_cmds = schema.commands_in_category(cat.id);
        if cat_cmds.is_empty() {
            continue;
        }
        let _ = writeln!(
            out,
            "      <div class=\"cli-toc-group\" data-toc-category=\"{}\">",
            escape_html(&cat.slug)
        );
        let _ = writeln!(
            out,
            "        <div class=\"cli-toc-heading\"><a href=\"#cat-{}\">{}</a></div>",
            escape_html(&cat.slug),
            escape_html(&cat.title)
        );
        out.push_str("        <ul class=\"cli-toc-list\">\n");
        for cmd in cat_cmds {
            render_sidebar_toc_items(&mut out, cmd);
        }
        out.push_str("        </ul>\n");
        out.push_str("      </div>\n");
    }
    out.push_str("    </aside>\n\n");

    // Main content column
    out.push_str("    <main class=\"cli-main\" id=\"commands\">\n");

    // Global Options card
    out.push_str("      <section class=\"cli-ref-section\" id=\"global-options\">\n");
    out.push_str("        <div class=\"cli-section-head\">\n");
    out.push_str("          <h2>Global Usage &amp; Options</h2>\n");
    out.push_str("          <a class=\"cli-anchor\" href=\"#global-options\" aria-label=\"Link to Global Usage\">#</a>\n");
    out.push_str("        </div>\n");
    out.push_str("        <div class=\"cli-code-wrap\">\n");
    let _ = writeln!(
        out,
        "          <pre><code>{} &lt;COMMAND&gt; [OPTIONS]\n{} --help\n{} --version</code></pre>",
        escape_html(&schema.binary_name),
        escape_html(&schema.binary_name),
        escape_html(&schema.binary_name)
    );
    let _ = writeln!(
        out,
        "          <button type=\"button\" class=\"cli-copy-btn\" data-copy=\"{} --help\">Copy</button>",
        escape_html(&schema.binary_name)
    );
    out.push_str("        </div>\n");
    out.push_str("        <div class=\"cli-table-wrap\">\n");
    out.push_str("          <table class=\"cli-table\">\n");
    out.push_str(
        "            <thead><tr><th>Flag</th><th>Type</th><th>Description</th></tr></thead>\n",
    );
    out.push_str("            <tbody>\n");
    out.push_str("              <tr><td><code>-h</code>, <code>--help</code></td><td><span class=\"badge badge-flag\">flag</span></td><td>Print usage, arguments, flags, and nested subcommands (available at every command level).</td></tr>\n");
    let _ = writeln!(
        out,
        "              <tr><td><code>-V</code>, <code>--version</code></td><td><span class=\"badge badge-flag\">flag</span></td><td>Print the <code>{}</code> semantic version (<code>{}</code>).</td></tr>",
        escape_html(&schema.binary_name),
        escape_html(&schema.version)
    );
    out.push_str("            </tbody>\n");
    out.push_str("          </table>\n");
    out.push_str("        </div>\n");
    out.push_str("      </section>\n\n");

    // Empty search state banner (toggled by JS)
    out.push_str("      <div id=\"cli-empty-state\" class=\"cli-empty\" hidden>\n");
    out.push_str("        <strong>No commands matched your filter.</strong> Try searching for a command verb (<code>add-rotary</code>, <code>simulate</code>, <code>preset</code>), a flag (<code>--strict-physics</code>, <code>--json</code>), or click <em>Clear</em>.\n");
    out.push_str("      </div>\n\n");

    // Command cards grouped by category
    for cat in &schema.categories {
        let cat_cmds = schema.commands_in_category(cat.id);
        if cat_cmds.is_empty() {
            continue;
        }
        let _ = writeln!(
            out,
            "      <section class=\"cli-cat-section\" id=\"cat-{}\" data-category-section=\"{}\">",
            escape_html(&cat.slug),
            escape_html(&cat.slug)
        );
        out.push_str("        <div class=\"cli-cat-head\">\n");
        let _ = writeln!(
            out,
            "          <h2>{} <span class=\"cat-count\">{} commands</span></h2>",
            escape_html(&cat.title),
            cat.total_command_count
        );
        let _ = writeln!(out, "          <p>{}</p>", escape_html(&cat.description));
        out.push_str("        </div>\n");
        for cmd in cat_cmds {
            render_command_card(&mut out, cmd);
        }
        out.push_str("      </section>\n\n");
    }

    // Exit Codes section
    out.push_str("      <section class=\"cli-ref-section\" id=\"exit-codes\">\n");
    out.push_str("        <div class=\"cli-section-head\">\n");
    out.push_str("          <h2>Exit Codes</h2>\n");
    out.push_str("          <a class=\"cli-anchor\" href=\"#exit-codes\" aria-label=\"Link to Exit Codes\">#</a>\n");
    out.push_str("        </div>\n");
    out.push_str("        <div class=\"cli-table-wrap\">\n");
    out.push_str("          <table class=\"cli-table\">\n");
    out.push_str(
        "            <thead><tr><th>Code</th><th>Meaning</th><th>Details</th></tr></thead>\n",
    );
    out.push_str("            <tbody>\n");
    for exit in &schema.exit_codes {
        let _ = writeln!(
            out,
            "              <tr><td><code>{}</code></td><td><strong>{}</strong></td><td>{}</td></tr>",
            escape_html(exit.code),
            escape_html(exit.meaning),
            render_inline_markdown_html(exit.details)
        );
    }
    out.push_str("            </tbody>\n");
    out.push_str("          </table>\n");
    out.push_str("        </div>\n");
    out.push_str("      </section>\n\n");

    // Environment Variables section
    out.push_str("      <section class=\"cli-ref-section\" id=\"env-vars\">\n");
    out.push_str("        <div class=\"cli-section-head\">\n");
    out.push_str("          <h2>Environment Variables</h2>\n");
    out.push_str("          <a class=\"cli-anchor\" href=\"#env-vars\" aria-label=\"Link to Environment Variables\">#</a>\n");
    out.push_str("        </div>\n");
    out.push_str("        <div class=\"cli-table-wrap\">\n");
    out.push_str("          <table class=\"cli-table\">\n");
    out.push_str("            <thead><tr><th>Variable</th><th>Default Behavior</th><th>Details</th></tr></thead>\n");
    out.push_str("            <tbody>\n");
    for env in &schema.env_vars {
        let _ = writeln!(
            out,
            "              <tr><td><code>{}</code></td><td>{}</td><td>{}</td></tr>",
            escape_html(env.name),
            escape_html(env.default_behavior),
            render_inline_markdown_html(env.details)
        );
    }
    out.push_str("            </tbody>\n");
    out.push_str("          </table>\n");
    out.push_str("        </div>\n");
    out.push_str("      </section>\n\n");

    // JSON Output Contract section
    out.push_str("      <section class=\"cli-ref-section\" id=\"json-schemas\">\n");
    out.push_str("        <div class=\"cli-section-head\">\n");
    out.push_str("          <h2>JSON Output Contract (<code>--json</code>)</h2>\n");
    out.push_str("          <a class=\"cli-anchor\" href=\"#json-schemas\" aria-label=\"Link to JSON Output Contract\">#</a>\n");
    out.push_str("        </div>\n");
    out.push_str("        <p class=\"cli-section-desc\">Commands accepting <code>--json</code> write a single deterministic JSON payload to <code>stdout</code> while routing human diagnostics and <code>RUST_LOG</code> traces strictly to <code>stderr</code>.</p>\n");
    for js in &schema.json_schemas {
        let _ = writeln!(
            out,
            "        <article class=\"cli-subcard\" id=\"{}\">",
            escape_html(js.id)
        );
        let _ = writeln!(
            out,
            "          <h3>{}</h3>",
            render_inline_markdown_html(js.title)
        );
        let _ = writeln!(
            out,
            "          <p class=\"cli-subcard-meta\"><strong>Applies to:</strong> <code>{}</code></p>",
            escape_html(js.commands)
        );
        let _ = writeln!(
            out,
            "          <p>{}</p>",
            render_inline_markdown_html(js.summary)
        );
        out.push_str("          <div class=\"cli-code-wrap\">\n");
        let _ = writeln!(
            out,
            "            <pre><code>{}</code></pre>",
            escape_html(js.example_json)
        );
        let _ = writeln!(
            out,
            "            <button type=\"button\" class=\"cli-copy-btn\" data-copy=\"{}\">Copy</button>",
            escape_html(js.example_json)
        );
        out.push_str("          </div>\n");
        out.push_str("        </article>\n");
    }
    out.push_str("      </section>\n\n");

    // Composable Workflow Recipes section
    out.push_str("      <section class=\"cli-ref-section\" id=\"recipes\">\n");
    out.push_str("        <div class=\"cli-section-head\">\n");
    out.push_str("          <h2>End-to-End Composable Workflow Recipes</h2>\n");
    out.push_str("          <a class=\"cli-anchor\" href=\"#recipes\" aria-label=\"Link to Workflow Recipes\">#</a>\n");
    out.push_str("        </div>\n");
    out.push_str("        <p class=\"cli-section-desc\">Copy-pasteable headless workflows combining ChipCutter's authoring, metrology, physics-advisor, volumetric Tri-Dexel simulation, and G-code posting commands.</p>\n");
    for recipe in &schema.recipes {
        let _ = writeln!(
            out,
            "        <article class=\"cli-subcard\" id=\"{}\">",
            escape_html(recipe.id)
        );
        let _ = writeln!(out, "          <h3>{}</h3>", escape_html(recipe.title));
        let _ = writeln!(
            out,
            "          <p>{}</p>",
            render_inline_markdown_html(recipe.summary)
        );
        out.push_str("          <div class=\"cli-recipe-tags\">\n");
        for cmd_name in recipe.commands_used {
            let _ = writeln!(
                out,
                "            <span class=\"badge badge-sub\">{}</span>",
                escape_html(cmd_name)
            );
        }
        out.push_str("          </div>\n");
        out.push_str("          <div class=\"cli-code-wrap\">\n");
        let _ = writeln!(
            out,
            "            <pre><code>{}</code></pre>",
            escape_html(recipe.script)
        );
        let _ = writeln!(
            out,
            "            <button type=\"button\" class=\"cli-copy-btn\" data-copy=\"{}\">Copy</button>",
            escape_html(recipe.script)
        );
        out.push_str("          </div>\n");
        out.push_str("        </article>\n");
    }
    out.push_str("      </section>\n");

    out.push_str("    </main>\n");
    out.push_str("  </div>\n\n");

    // Site footer (matches docs/index.html and docs/_layouts/default.html)
    out.push_str("  <footer class=\"site-footer\">\n");
    out.push_str("    <div class=\"footer-inner cli-nav-wide\">\n");
    out.push_str("      <p>\n");
    out.push_str("        <strong>ChipCutter</strong> — Open-source offline desktop CAM &amp; G-code verification suite.\n");
    out.push_str("        Licensed under <a href=\"https://github.com/rk29/ChipCutter/blob/main/LICENSE-MIT\">MIT</a> or\n");
    out.push_str("        <a href=\"https://github.com/rk29/ChipCutter/blob/main/LICENSE-APACHE\">Apache-2.0</a>.\n");
    out.push_str("      </p>\n");
    out.push_str("      <p class=\"footer-links\">\n");
    out.push_str("        <a href=\"{{ '/samples/' | relative_url }}\">Sample Gallery</a>\n");
    out.push_str("        <span>·</span>\n");
    out.push_str("        <a href=\"{{ '/tutorials/' | relative_url }}\">Tutorials</a>\n");
    out.push_str("        <span>·</span>\n");
    out.push_str(
        "        <a href=\"{{ '/cli-reference.html' | relative_url }}\">CLI Reference</a>\n",
    );
    out.push_str("        <span>·</span>\n");
    out.push_str("        <a href=\"{{ '/progression.html' | relative_url }}\">Progression</a>\n");
    out.push_str("        <span>·</span>\n");
    out.push_str("        <a href=\"https://github.com/rk29/ChipCutter/releases\">Releases</a>\n");
    out.push_str("        <span>·</span>\n");
    out.push_str("        <a href=\"https://github.com/rk29/ChipCutter\">Source Code</a>\n");
    out.push_str("      </p>\n");
    out.push_str("    </div>\n");
    out.push_str("  </footer>\n\n");

    out.push_str("  <script>\n");
    out.push_str(CLI_REFERENCE_JS);
    out.push_str("  </script>\n");
    out.push_str("</body>\n");
    out.push_str("</html>\n");

    out
}

fn render_sidebar_toc_items(out: &mut String, cmd: &CommandDoc) {
    let depth_class = match cmd.depth {
        0 => "toc-d0",
        1 => "toc-d1",
        _ => "toc-d2",
    };
    let label = if cmd.depth == 0 {
        cmd.name.clone()
    } else {
        cmd.path[1..].join(" ")
    };
    let _ = writeln!(
        out,
        "          <li class=\"{depth_class}\" data-toc-cmd=\"{}\" data-toc-cat=\"{}\"><a href=\"#{}\"><code>{}</code></a></li>",
        escape_html(&cmd.slug),
        escape_html(cmd.category.slug()),
        escape_html(&cmd.slug),
        escape_html(&label)
    );
    for sub in &cmd.subcommands {
        render_sidebar_toc_items(out, sub);
    }
}

fn render_command_card(out: &mut String, cmd: &CommandDoc) {
    let search_blob = build_search_blob(cmd);
    let depth_class = match cmd.depth {
        0 => "cmd-depth-0",
        1 => "cmd-depth-1",
        _ => "cmd-depth-2",
    };

    let _ = writeln!(
        out,
        "        <article class=\"cmd-card {depth_class}\" id=\"{}\" data-cmd-slug=\"{}\" data-category=\"{}\" data-search=\"{}\">",
        escape_html(&cmd.slug),
        escape_html(&cmd.slug),
        escape_html(cmd.category.slug()),
        escape_html(&search_blob)
    );
    out.push_str("          <details class=\"cmd-details\" open>\n");
    out.push_str("            <summary class=\"cmd-summary\">\n");
    out.push_str("              <div class=\"cmd-title-row\">\n");
    let _ = writeln!(
        out,
        "                <code class=\"cmd-invocation\">{}</code>",
        escape_html(&cmd.invocation)
    );
    if !cmd.subcommands.is_empty() {
        let _ = writeln!(
            out,
            "                <span class=\"badge badge-group\">{} subcommands</span>",
            cmd.subcommands.len()
        );
    } else if !cmd.options.is_empty() || !cmd.positionals.is_empty() {
        let _ = writeln!(
            out,
            "                <span class=\"badge badge-muted\">{} args</span>",
            cmd.positionals.len() + cmd.options.len()
        );
    }
    let _ = writeln!(
        out,
        "                <span class=\"badge badge-cat\">{}</span>",
        escape_html(cmd.category.title())
    );
    out.push_str("              </div>\n");
    out.push_str("              <div class=\"cmd-summary-actions\">\n");
    let _ = writeln!(
        out,
        "                <a class=\"cli-anchor\" href=\"#{}\" aria-label=\"Permalink to {}\">#</a>",
        escape_html(&cmd.slug),
        escape_html(&cmd.invocation)
    );
    out.push_str("              </div>\n");
    out.push_str("            </summary>\n");

    out.push_str("            <div class=\"cmd-body\">\n");
    if !cmd.about.is_empty() {
        let _ = writeln!(
            out,
            "              <p class=\"cmd-about\">{}</p>",
            render_inline_markdown_html(&cmd.about)
        );
    }
    if let Some(long_about) = &cmd.long_about {
        let _ = writeln!(
            out,
            "              <p class=\"cmd-about\">{}</p>",
            render_inline_markdown_html(long_about)
        );
    }
    if !cmd.aliases.is_empty() {
        out.push_str("              <p class=\"cmd-aliases\"><strong>Aliases:</strong> ");
        for (idx, alias) in cmd.aliases.iter().enumerate() {
            if idx > 0 {
                out.push_str(", ");
            }
            let _ = write!(out, "<code>{}</code>", escape_html(alias));
        }
        out.push_str("</p>\n");
    }

    // Usage block with copy button
    out.push_str("              <div class=\"cli-code-wrap\">\n");
    let _ = writeln!(
        out,
        "                <pre><code>{}</code></pre>",
        escape_html(&cmd.usage)
    );
    let _ = writeln!(
        out,
        "                <button type=\"button\" class=\"cli-copy-btn\" data-copy=\"{}\">Copy</button>",
        escape_html(&cmd.invocation)
    );
    out.push_str("              </div>\n");

    // Subcommands quick-jump badges
    if !cmd.subcommands.is_empty() {
        out.push_str("              <div class=\"cmd-sublist\">\n");
        out.push_str("                <div class=\"cmd-subheading\">Subcommands</div>\n");
        out.push_str("                <div class=\"cmd-subchips\">\n");
        for sub in &cmd.subcommands {
            let _ = writeln!(
                out,
                "                  <a class=\"cmd-subchip\" href=\"#{}\"><code>{}</code></a>",
                escape_html(&sub.slug),
                escape_html(&sub.name)
            );
        }
        out.push_str("                </div>\n");
        out.push_str("              </div>\n");
    }

    // Positional Arguments table
    if !cmd.positionals.is_empty() {
        out.push_str("              <div class=\"cmd-subheading\">Positional Arguments</div>\n");
        out.push_str("              <div class=\"cli-table-wrap\">\n");
        out.push_str("                <table class=\"cli-table\">\n");
        out.push_str("                  <thead><tr><th>Argument</th><th>Status</th><th>Default / Values</th><th>Description</th></tr></thead>\n");
        out.push_str("                  <tbody>\n");
        for pos in &cmd.positionals {
            render_arg_row_html(out, pos);
        }
        out.push_str("                  </tbody>\n");
        out.push_str("                </table>\n");
        out.push_str("              </div>\n");
    }

    // Options & Flags table
    if !cmd.options.is_empty() {
        out.push_str("              <div class=\"cmd-subheading\">Options &amp; Flags</div>\n");
        out.push_str("              <div class=\"cli-table-wrap\">\n");
        out.push_str("                <table class=\"cli-table\">\n");
        out.push_str("                  <thead><tr><th>Flag</th><th>Type</th><th>Default / Values</th><th>Description</th></tr></thead>\n");
        out.push_str("                  <tbody>\n");
        for opt in &cmd.options {
            render_arg_row_html(out, opt);
        }
        out.push_str("                  </tbody>\n");
        out.push_str("                </table>\n");
        out.push_str("              </div>\n");
    }

    out.push_str("            </div>\n");
    out.push_str("          </details>\n");
    out.push_str("        </article>\n");

    for sub in &cmd.subcommands {
        render_command_card(out, sub);
    }
}

fn render_arg_row_html(out: &mut String, arg: &ArgDoc) {
    out.push_str("                    <tr>\n");
    // Column 1: Flag / Positional signature
    out.push_str("                      <td class=\"col-flag\">");
    if arg.positional {
        let name = arg
            .value_names
            .first()
            .cloned()
            .unwrap_or_else(|| arg.id.to_ascii_uppercase());
        let _ = write!(out, "<code>&lt;{}&gt;</code>", escape_html(&name));
    } else {
        let mut wrote = false;
        if let Some(short) = arg.short {
            let _ = write!(out, "<code>-{short}</code>");
            wrote = true;
        }
        if let Some(long) = &arg.long {
            if wrote {
                out.push_str(", ");
            }
            if arg.takes_value {
                let val = arg
                    .value_names
                    .first()
                    .cloned()
                    .unwrap_or_else(|| arg.id.to_ascii_uppercase());
                let _ = write!(
                    out,
                    "<code>--{} &lt;{}&gt;</code>",
                    escape_html(long),
                    escape_html(&val)
                );
            } else {
                let _ = write!(out, "<code>--{}</code>", escape_html(long));
            }
            wrote = true;
        }
        if !wrote {
            let _ = write!(out, "<code>{}</code>", escape_html(&arg.id));
        }
    }
    out.push_str("</td>\n");

    // Column 2: Status / Type badges
    out.push_str("                      <td class=\"col-type\">");
    if arg.required {
        out.push_str("<span class=\"badge badge-req\">required</span> ");
    }
    if arg.positional {
        if !arg.required {
            out.push_str("<span class=\"badge badge-muted\">optional</span>");
        }
    } else {
        match arg.action.as_str() {
            "flag" => out.push_str("<span class=\"badge badge-flag\">flag</span>"),
            "count" => out.push_str("<span class=\"badge badge-flag\">count</span>"),
            "append" => out.push_str("<span class=\"badge badge-sub\">repeatable</span>"),
            _ => out.push_str("<span class=\"badge badge-muted\">value</span>"),
        }
    }
    out.push_str("</td>\n");

    // Column 3: Defaults, possible values, arity, aliases
    out.push_str("                      <td class=\"col-meta\">");
    let mut has_meta = false;
    if !arg.default_values.is_empty() {
        out.push_str("<div class=\"meta-line\"><span class=\"meta-label\">Default:</span> ");
        for (idx, val) in arg.default_values.iter().enumerate() {
            if idx > 0 {
                out.push_str(", ");
            }
            let _ = write!(out, "<code>{}</code>", escape_html(val));
        }
        out.push_str("</div>");
        has_meta = true;
    }
    if !arg.possible_values.is_empty() {
        out.push_str("<div class=\"meta-line\"><span class=\"meta-label\">Values:</span> ");
        for (idx, pv) in arg.possible_values.iter().enumerate() {
            if idx > 0 {
                out.push(' ');
            }
            let _ = write!(
                out,
                "<code class=\"enum-pill\">{}</code>",
                escape_html(&pv.name)
            );
        }
        out.push_str("</div>");
        has_meta = true;
    }
    if let Some(num_args) = &arg.num_args {
        let _ = write!(
            out,
            "<div class=\"meta-line\"><span class=\"meta-label\">Arity:</span> <code>{}</code></div>",
            escape_html(num_args)
        );
        has_meta = true;
    }
    if !arg.aliases.is_empty() {
        out.push_str("<div class=\"meta-line\"><span class=\"meta-label\">Alias:</span> ");
        for (idx, alias) in arg.aliases.iter().enumerate() {
            if idx > 0 {
                out.push_str(", ");
            }
            let _ = write!(out, "<code>--{}</code>", escape_html(alias));
        }
        out.push_str("</div>");
        has_meta = true;
    }
    if !has_meta {
        out.push_str("<span class=\"meta-empty\">—</span>");
    }
    out.push_str("</td>\n");

    // Column 4: Help text
    out.push_str("                      <td class=\"col-desc\">");
    let desc = arg.long_help.as_deref().unwrap_or(&arg.help);
    if desc.is_empty() {
        out.push_str("<span class=\"meta-empty\">—</span>");
    } else {
        out.push_str(&render_inline_markdown_html(desc));
    }
    out.push_str("</td>\n");
    out.push_str("                    </tr>\n");
}

fn build_search_blob(cmd: &CommandDoc) -> String {
    let mut parts = vec![
        cmd.invocation.to_ascii_lowercase(),
        cmd.slug.to_ascii_lowercase(),
        cmd.category.title().to_ascii_lowercase(),
        cmd.about.to_ascii_lowercase(),
    ];
    for alias in &cmd.aliases {
        parts.push(alias.to_ascii_lowercase());
    }
    for sub in &cmd.subcommands {
        parts.push(sub.name.to_ascii_lowercase());
    }
    for arg in cmd.positionals.iter().chain(cmd.options.iter()) {
        if let Some(long) = &arg.long {
            parts.push(format!("--{}", long.to_ascii_lowercase()));
        }
        if let Some(short) = arg.short {
            parts.push(format!("-{short}"));
        }
        for alias in &arg.aliases {
            parts.push(format!("--{}", alias.to_ascii_lowercase()));
        }
        for pv in &arg.possible_values {
            parts.push(pv.name.to_ascii_lowercase());
        }
        for dv in &arg.default_values {
            parts.push(dv.to_ascii_lowercase());
        }
        parts.push(arg.help.to_ascii_lowercase());
    }
    parts
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Strictly escapes HTML special characters so untrusted/dynamic CLI strings and
/// `<placeholder>` tokens never produce raw HTML tags or broken entities.
#[must_use]
pub fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Converts inline backtick code spans (`` `foo` ``) into `<code>foo</code>` while
/// strictly HTML-escaping all text inside and outside backticks.
fn render_inline_markdown_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    let mut segments = input.split('`');
    let mut is_code = false;
    let mut buffered: Vec<(&str, bool)> = Vec::new();
    for seg in segments.by_ref() {
        buffered.push((seg, is_code));
        is_code = !is_code;
    }

    // If backtick count was odd, treat the trailing unclosed backtick literally.
    let odd_backticks = buffered.len().is_multiple_of(2);
    let last_idx = buffered.len().saturating_sub(1);

    for (idx, (seg, code)) in buffered.into_iter().enumerate() {
        if odd_backticks && idx == last_idx {
            out.push('`');
            out.push_str(&escape_html(seg));
        } else if code && !seg.is_empty() {
            out.push_str("<code>");
            out.push_str(&escape_html(seg));
            out.push_str("</code>");
        } else {
            out.push_str(&escape_html(seg));
        }
    }
    out
}

const CLI_REFERENCE_CSS: &str = r#"    :root {
      --cli-max-w: 1360px;
      --cli-sidebar-w: 270px;
      --cli-req-bg: rgba(248, 113, 113, 0.14);
      --cli-req-fg: #fca5a5;
      --cli-flag-bg: rgba(52, 211, 153, 0.14);
      --cli-flag-fg: #6ee7b7;
      --cli-group-bg: rgba(167, 139, 250, 0.16);
      --cli-group-fg: #c4b5fd;
    }

    html[data-theme="light"] {
      --bg: #f6f8fb;
      --bg-elevated: #ffffff;
      --bg-card: #ffffff;
      --bg-code: #f0f4f9;
      --border: #d5deea;
      --border-strong: #b6c4d6;
      --text: #111827;
      --text-muted: #4b5563;
      --accent: #0284c7;
      --accent-hover: #0369a1;
      --accent-bg: rgba(2, 132, 199, 0.10);
      --cli-req-bg: rgba(220, 38, 38, 0.10);
      --cli-req-fg: #b91c1c;
      --cli-flag-bg: rgba(5, 150, 105, 0.10);
      --cli-flag-fg: #047857;
      --cli-group-bg: rgba(109, 40, 217, 0.10);
      --cli-group-fg: #6d28d9;
    }

    html[data-theme="light"] .site-header {
      background: rgba(255, 255, 255, 0.92);
    }

    .sr-only {
      position: absolute;
      width: 1px;
      height: 1px;
      padding: 0;
      margin: -1px;
      overflow: hidden;
      clip: rect(0, 0, 0, 0);
      border: 0;
    }

    .cli-nav-wide {
      max-width: var(--cli-max-w);
    }

    .cli-shell {
      max-width: var(--cli-max-w);
      margin: 0 auto;
      padding: 0 1.25rem;
    }

    .cli-theme-btn {
      padding: 0.32rem 0.68rem;
      border-radius: 7px;
      border: 1px solid var(--border-strong);
      background: var(--bg-card);
      color: var(--text);
      font-family: var(--font-sans);
      font-size: 0.85rem;
      font-weight: 500;
      cursor: pointer;
    }

    .cli-theme-btn:hover {
      border-color: var(--accent);
      color: var(--accent);
    }

    .cli-hero {
      padding: 2.25rem 0 1.5rem;
      border-bottom: 1px solid var(--border);
      background: var(--bg-elevated);
    }

    .cli-hero h1 {
      margin: 0.35rem 0 0.65rem;
      font-size: clamp(1.85rem, 3.6vw, 2.6rem);
      line-height: 1.15;
      letter-spacing: -0.02em;
    }

    .cli-lead {
      margin: 0 0 1.2rem;
      max-width: 880px;
      color: var(--text-muted);
      font-size: 1.02rem;
    }

    .cli-hero-links {
      display: flex;
      flex-wrap: wrap;
      gap: 0.65rem;
      margin-bottom: 1.35rem;
    }

    .cli-controls {
      background: var(--bg-card);
      border: 1px solid var(--border);
      border-radius: var(--radius);
      padding: 0.9rem 1rem;
      display: flex;
      flex-direction: column;
      gap: 0.75rem;
    }

    .cli-search-row {
      display: flex;
      flex-wrap: wrap;
      gap: 0.55rem;
      align-items: center;
    }

    #cli-search {
      flex: 1 1 320px;
      min-width: 220px;
      padding: 0.6rem 0.85rem;
      border-radius: 8px;
      border: 1px solid var(--border-strong);
      background: var(--bg-code);
      color: var(--text);
      font-family: var(--font-mono);
      font-size: 0.92rem;
    }

    #cli-search:focus {
      outline: none;
      border-color: var(--accent);
      box-shadow: 0 0 0 2px var(--accent-bg);
    }

    .cli-ctrl-btn {
      padding: 0.55rem 0.85rem;
      border-radius: 8px;
      border: 1px solid var(--border-strong);
      background: var(--bg-elevated);
      color: var(--text);
      font-family: var(--font-sans);
      font-size: 0.86rem;
      font-weight: 600;
      cursor: pointer;
    }

    .cli-ctrl-btn:hover {
      border-color: var(--accent);
      color: var(--accent);
    }

    .cli-filter-row {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      justify-content: space-between;
      gap: 0.75rem;
    }

    .cli-pills {
      display: flex;
      flex-wrap: wrap;
      gap: 0.45rem;
    }

    .cli-pill {
      display: inline-flex;
      align-items: center;
      gap: 0.4rem;
      padding: 0.35rem 0.72rem;
      border-radius: 999px;
      border: 1px solid var(--border-strong);
      background: var(--bg-elevated);
      color: var(--text-muted);
      font-family: var(--font-sans);
      font-size: 0.84rem;
      font-weight: 600;
      cursor: pointer;
    }

    .cli-pill:hover {
      border-color: var(--accent);
      color: var(--text);
    }

    .cli-pill.active {
      background: var(--accent-bg);
      border-color: var(--accent);
      color: var(--accent-hover);
    }

    .pill-count {
      font-size: 0.76rem;
      opacity: 0.85;
    }

    .cli-match-count {
      font-size: 0.86rem;
      color: var(--text-muted);
      font-weight: 500;
    }

    .cli-layout {
      display: grid;
      grid-template-columns: var(--cli-sidebar-w) minmax(0, 1fr);
      gap: 1.75rem;
      padding-top: 1.75rem;
      padding-bottom: 3.5rem;
      align-items: start;
    }

    .cli-sidebar {
      position: sticky;
      top: 4.5rem;
      max-height: calc(100vh - 5.5rem);
      overflow-y: auto;
      padding-right: 0.5rem;
      border-right: 1px solid var(--border);
    }

    .cli-toc-group {
      margin-bottom: 1.25rem;
    }

    .cli-toc-heading {
      font-size: 0.78rem;
      font-weight: 700;
      text-transform: uppercase;
      letter-spacing: 0.05em;
      color: var(--text-muted);
      margin-bottom: 0.4rem;
    }

    .cli-toc-heading a {
      color: inherit;
    }

    .cli-toc-list {
      list-style: none;
      margin: 0;
      padding: 0;
      display: flex;
      flex-direction: column;
      gap: 0.18rem;
      font-size: 0.86rem;
    }

    .cli-toc-list a {
      display: block;
      padding: 0.18rem 0.45rem;
      border-radius: 5px;
      color: var(--text-muted);
    }

    .cli-toc-list a:hover {
      background: var(--accent-bg);
      color: var(--text);
      text-decoration: none;
    }

    .cli-toc-list code {
      font-family: var(--font-mono);
      font-size: 0.82rem;
    }

    .toc-d1 { padding-left: 0.85rem; }
    .toc-d2 { padding-left: 1.5rem; }

    .cli-main {
      min-width: 0;
      display: flex;
      flex-direction: column;
      gap: 1.75rem;
    }

    .cli-ref-section,
    .cli-cat-section {
      display: flex;
      flex-direction: column;
      gap: 0.9rem;
    }

    .cli-section-head {
      display: flex;
      align-items: baseline;
      justify-content: space-between;
      gap: 0.75rem;
      border-bottom: 1px solid var(--border);
      padding-bottom: 0.4rem;
    }

    .cli-section-head h2,
    .cli-cat-head h2 {
      margin: 0;
      font-size: 1.45rem;
      letter-spacing: -0.015em;
    }

    .cli-cat-head {
      border-bottom: 1px solid var(--border);
      padding-bottom: 0.55rem;
    }

    .cli-cat-head p,
    .cli-section-desc {
      margin: 0.3rem 0 0;
      color: var(--text-muted);
      font-size: 0.94rem;
    }

    .cat-count {
      font-size: 0.85rem;
      font-weight: 500;
      color: var(--text-muted);
      margin-left: 0.4rem;
    }

    .cli-anchor {
      color: var(--text-muted);
      font-weight: 700;
      font-size: 0.95rem;
      padding: 0.1rem 0.35rem;
      border-radius: 4px;
    }

    .cli-anchor:hover {
      color: var(--accent);
      background: var(--accent-bg);
      text-decoration: none;
    }

    .cmd-card {
      background: var(--bg-card);
      border: 1px solid var(--border);
      border-radius: var(--radius);
      scroll-margin-top: 5rem;
      overflow: hidden;
    }

    .cmd-card:target {
      border-color: var(--accent);
      box-shadow: 0 0 0 2px var(--accent-bg);
    }

    .cmd-depth-1 {
      margin-left: 1rem;
      border-left: 3px solid var(--border-strong);
    }

    .cmd-depth-2 {
      margin-left: 2rem;
      border-left: 3px solid var(--accent);
    }

    .cmd-summary {
      list-style: none;
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 0.75rem;
      padding: 0.8rem 1rem;
      cursor: pointer;
      background: var(--bg-elevated);
      border-bottom: 1px solid var(--border);
    }

    .cmd-summary::-webkit-details-marker {
      display: none;
    }

    .cmd-details:not([open]) .cmd-summary {
      border-bottom: 0;
    }

    .cmd-title-row {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 0.5rem;
    }

    .cmd-invocation {
      font-family: var(--font-mono);
      font-size: 0.98rem;
      font-weight: 700;
      color: var(--text);
    }

    .cmd-body {
      padding: 0.95rem 1rem 1.05rem;
      display: flex;
      flex-direction: column;
      gap: 0.8rem;
    }

    .cmd-about,
    .cmd-aliases {
      margin: 0;
      color: var(--text-muted);
      font-size: 0.93rem;
    }

    .cmd-about code,
    .cmd-aliases code,
    .cli-section-desc code,
    .cli-subcard p code,
    .cli-table code,
    .cli-lead code {
      font-family: var(--font-mono);
      font-size: 0.85em;
      background: var(--bg-code);
      border: 1px solid var(--border);
      padding: 0.08rem 0.32rem;
      border-radius: 4px;
      color: var(--text);
    }

    .cmd-subheading {
      font-size: 0.8rem;
      font-weight: 700;
      text-transform: uppercase;
      letter-spacing: 0.04em;
      color: var(--text-muted);
      margin-top: 0.2rem;
    }

    .cmd-subchips,
    .cli-recipe-tags {
      display: flex;
      flex-wrap: wrap;
      gap: 0.4rem;
      margin-top: 0.35rem;
    }

    .cmd-subchip {
      display: inline-flex;
      padding: 0.2rem 0.55rem;
      border-radius: 6px;
      border: 1px solid var(--border-strong);
      background: var(--bg-code);
      color: var(--accent-hover);
      font-size: 0.84rem;
    }

    .cmd-subchip:hover {
      border-color: var(--accent);
      text-decoration: none;
    }

    .cli-code-wrap {
      position: relative;
    }

    .cli-code-wrap pre {
      margin: 0;
      padding: 0.75rem 4.5rem 0.75rem 0.9rem;
      background: var(--bg-code);
      border: 1px solid var(--border);
      border-radius: 8px;
      overflow-x: auto;
      font-family: var(--font-mono);
      font-size: 0.84rem;
      line-height: 1.5;
      color: var(--text);
    }

    .cli-copy-btn {
      position: absolute;
      top: 0.45rem;
      right: 0.45rem;
      padding: 0.25rem 0.58rem;
      border-radius: 6px;
      border: 1px solid var(--border-strong);
      background: var(--bg-card);
      color: var(--text-muted);
      font-family: var(--font-sans);
      font-size: 0.76rem;
      font-weight: 600;
      cursor: pointer;
    }

    .cli-copy-btn:hover {
      border-color: var(--accent);
      color: var(--accent);
    }

    .cli-table-wrap {
      overflow-x: auto;
      border: 1px solid var(--border);
      border-radius: 8px;
    }

    .cli-table {
      width: 100%;
      border-collapse: collapse;
      font-size: 0.88rem;
    }

    .cli-table th,
    .cli-table td {
      padding: 0.55rem 0.7rem;
      border-bottom: 1px solid var(--border);
      text-align: left;
      vertical-align: top;
    }

    .cli-table tr:last-child td {
      border-bottom: 0;
    }

    .cli-table th {
      background: var(--bg-elevated);
      font-size: 0.79rem;
      text-transform: uppercase;
      letter-spacing: 0.03em;
      color: var(--text-muted);
    }

    .col-flag {
      white-space: nowrap;
      width: 24%;
    }

    .col-type {
      white-space: nowrap;
      width: 12%;
    }

    .col-meta {
      width: 24%;
    }

    .col-desc {
      color: var(--text-muted);
    }

    .meta-line + .meta-line {
      margin-top: 0.25rem;
    }

    .meta-label {
      font-size: 0.78rem;
      font-weight: 600;
      color: var(--text-muted);
    }

    .meta-empty {
      color: var(--text-muted);
      opacity: 0.65;
    }

    .enum-pill {
      display: inline-block;
      margin: 0.1rem 0.1rem 0.1rem 0;
    }

    .badge {
      display: inline-block;
      padding: 0.12rem 0.48rem;
      border-radius: 5px;
      font-size: 0.74rem;
      font-weight: 600;
      line-height: 1.4;
    }

    .badge-cat {
      background: var(--accent-bg);
      color: var(--accent-hover);
    }

    .badge-group {
      background: var(--cli-group-bg);
      color: var(--cli-group-fg);
    }

    .badge-req {
      background: var(--cli-req-bg);
      color: var(--cli-req-fg);
    }

    .badge-flag {
      background: var(--cli-flag-bg);
      color: var(--cli-flag-fg);
    }

    .badge-sub {
      background: var(--accent-bg);
      color: var(--accent-hover);
      font-family: var(--font-mono);
    }

    .badge-muted {
      background: var(--bg-code);
      border: 1px solid var(--border);
      color: var(--text-muted);
    }

    .cli-subcard {
      background: var(--bg-card);
      border: 1px solid var(--border);
      border-radius: var(--radius);
      padding: 1rem 1.1rem;
      display: flex;
      flex-direction: column;
      gap: 0.55rem;
    }

    .cli-subcard h3 {
      margin: 0;
      font-size: 1.06rem;
    }

    .cli-subcard p {
      margin: 0;
      color: var(--text-muted);
      font-size: 0.92rem;
    }

    .cli-subcard-meta {
      font-size: 0.86rem;
    }

    .cli-empty {
      padding: 1.25rem;
      border-radius: var(--radius);
      border: 1px dashed var(--border-strong);
      background: var(--bg-card);
      color: var(--text-muted);
      text-align: center;
    }

    @media (max-width: 960px) {
      .cli-layout {
        grid-template-columns: 1fr;
      }
      .cli-sidebar {
        position: static;
        max-height: none;
        border-right: 0;
        border-bottom: 1px solid var(--border);
        padding-right: 0;
        padding-bottom: 1rem;
      }
      .cmd-depth-1 { margin-left: 0.45rem; }
      .cmd-depth-2 { margin-left: 0.9rem; }
    }
"#;

const CLI_REFERENCE_JS: &str = r#"    (function () {
      const searchInput = document.getElementById('cli-search');
      const clearBtn = document.getElementById('cli-search-clear');
      const expandBtn = document.getElementById('cli-expand-all');
      const collapseBtn = document.getElementById('cli-collapse-all');
      const matchCountEl = document.getElementById('cli-match-count');
      const emptyStateEl = document.getElementById('cli-empty-state');
      const pills = Array.from(document.querySelectorAll('.cli-pill'));
      const cards = Array.from(document.querySelectorAll('.cmd-card'));
      const catSections = Array.from(document.querySelectorAll('[data-category-section]'));
      const tocItems = Array.from(document.querySelectorAll('[data-toc-cmd]'));
      const tocGroups = Array.from(document.querySelectorAll('[data-toc-category]'));
      const themeBtn = document.getElementById('cli-theme-toggle');

      let activeCategory = 'all';
      const totalCount = cards.length;

      function applyFilters() {
        const raw = (searchInput ? searchInput.value : '').trim().toLowerCase();
        const tokens = raw ? raw.split(/\s+/) : [];
        let visibleCount = 0;
        const visibleSlugs = new Set();

        for (const card of cards) {
          const cat = card.getAttribute('data-category') || '';
          const haystack = card.getAttribute('data-search') || '';
          const catMatch = activeCategory === 'all' || cat === activeCategory;
          let textMatch = true;
          for (const tok of tokens) {
            if (!haystack.includes(tok)) {
              textMatch = false;
              break;
            }
          }
          const show = catMatch && textMatch;
          card.hidden = !show;
          if (show) {
            visibleCount += 1;
            const slug = card.getAttribute('data-cmd-slug');
            if (slug) visibleSlugs.add(slug);
          }
        }

        for (const sec of catSections) {
          const anyVisible = sec.querySelector('.cmd-card:not([hidden])') !== null;
          sec.hidden = !anyVisible;
        }

        for (const item of tocItems) {
          const slug = item.getAttribute('data-toc-cmd');
          item.hidden = !visibleSlugs.has(slug);
        }

        for (const group of tocGroups) {
          const anyVisible = group.querySelector('[data-toc-cmd]:not([hidden])') !== null;
          group.hidden = !anyVisible;
        }

        if (matchCountEl) {
          matchCountEl.textContent = 'Showing ' + visibleCount + ' of ' + totalCount + ' commands';
        }
        if (emptyStateEl) {
          emptyStateEl.hidden = visibleCount > 0;
        }
      }

      if (searchInput) {
        searchInput.addEventListener('input', applyFilters);
      }
      if (clearBtn) {
        clearBtn.addEventListener('click', function () {
          if (searchInput) searchInput.value = '';
          activeCategory = 'all';
          for (const p of pills) {
            const isAll = p.getAttribute('data-filter') === 'all';
            p.classList.toggle('active', isAll);
            p.setAttribute('aria-pressed', isAll ? 'true' : 'false');
          }
          applyFilters();
          if (searchInput) searchInput.focus();
        });
      }
      for (const pill of pills) {
        pill.addEventListener('click', function () {
          activeCategory = pill.getAttribute('data-filter') || 'all';
          for (const p of pills) {
            const isSelf = p === pill;
            p.classList.toggle('active', isSelf);
            p.setAttribute('aria-pressed', isSelf ? 'true' : 'false');
          }
          applyFilters();
        });
      }
      if (expandBtn) {
        expandBtn.addEventListener('click', function () {
          for (const d of document.querySelectorAll('.cmd-details')) d.open = true;
        });
      }
      if (collapseBtn) {
        collapseBtn.addEventListener('click', function () {
          for (const d of document.querySelectorAll('.cmd-details')) d.open = false;
        });
      }

      // Copy buttons
      for (const btn of document.querySelectorAll('.cli-copy-btn')) {
        btn.addEventListener('click', function () {
          const text = btn.getAttribute('data-copy') || '';
          const prev = btn.textContent;
          if (navigator.clipboard && navigator.clipboard.writeText) {
            navigator.clipboard.writeText(text).then(function () {
              btn.textContent = 'Copied!';
              setTimeout(function () { btn.textContent = prev; }, 1400);
            }).catch(function () {});
          }
        });
      }

      // Dark / Light readability theme toggle
      function setTheme(theme) {
        document.documentElement.setAttribute('data-theme', theme);
        if (themeBtn) {
          themeBtn.textContent = theme === 'light' ? 'Dark Theme' : 'Light Theme';
        }
        try { localStorage.setItem('chipcutter-cli-theme', theme); } catch (_) {}
      }
      try {
        const saved = localStorage.getItem('chipcutter-cli-theme');
        if (saved === 'light' || saved === 'dark') setTheme(saved);
      } catch (_) {}
      if (themeBtn) {
        themeBtn.addEventListener('click', function () {
          const cur = document.documentElement.getAttribute('data-theme') || 'dark';
          setTheme(cur === 'dark' ? 'light' : 'dark');
        });
      }
    })();
"#;
