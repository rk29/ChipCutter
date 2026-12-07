# Milestone 136 Implementation Plan — Website CLI Reference Documentation & Auto-Generated `clap` Parity

## Goal

Deliver Backlog item **9.1**: publish complete, searchable, always-accurate CLI reference documentation on the ChipCutter website (`docs/cli-reference.html` + `docs/cli-reference.md`) generated directly from `chip-cli`'s live `clap::Command` graph (`Cli::command()`), linked prominently across the website and docs, and locked in by an automated parity test so CLI flags, subcommands, value enums, and defaults can never silently drift.

---

## Scope & Ownership

- **Crates & Files:**
  - `chip-cli`:
    - `crates/chip-cli/src/docgen/mod.rs` — recursive `clap::Command` introspector (`extract_cli_schema() -> CliSchemaDoc`) plus curated metadata registry (categories, exit codes, environment variables, JSON schema summaries, and end-to-end workflow examples)
    - `crates/chip-cli/src/docgen/render_html.rs` — deterministic Jekyll-compatible HTML renderer emitting `docs/cli-reference.html` (matching `docs/index.html` / `docs/assets/site.css` header, footer, and studio tokens, with client-side live search, category filter pills, and `#cmd-<slug>` anchors)
    - `crates/chip-cli/src/docgen/render_md.rs` — deterministic GitHub-Flavored Markdown renderer emitting `docs/cli-reference.md`
    - `crates/chip-cli/src/lib.rs` — expose `pub mod docgen;`
    - `crates/chip-cli/examples/generate_cli_docs.rs` — pure-Rust CLI doc regenerator (`cargo run --locked -p chip-cli --example generate_cli_docs`) writing `docs/cli-reference.html` and `docs/cli-reference.md` deterministically (without adding extra installed binaries to Flatpak/MSI/DMG release bundles)
    - `crates/chip-cli/tests/cli_docs_parity.rs` — automated parity test verifying 100% coverage of all `Cli::command()` subcommands, flags, defaults, and value enums AND byte-exact sync with `docs/cli-reference.html` and `docs/cli-reference.md`
  - `docs` & root:
    - `docs/cli-reference.html` (generated)
    - `docs/cli-reference.md` (generated)
    - `docs/index.html` & `docs/_layouts/default.html` — add `"CLI Reference"` link to primary site navigation and footer
    - `README.md` & `docs/tutorials/33-scriptable-cli-project-authoring.md` — add prominent links to the searchable CLI Reference
  - `chip-gui`:
    - `crates/chip-gui/tests/docs_samples_parity.rs` — verify `docs/cli-reference.html` and `docs/cli-reference.md` exist, `docs/index.html` links to `cli-reference.html`, and all Markdown links in `docs/cli-reference.md` resolve cleanly
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library crates.
  - Zero modifications to existing `.feature` files (Rule 5).
  - Windows `768 KiB` CLI parser stack guard (`size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`) unchanged because doc generation uses `Cli::command()` introspection via a library module + Cargo example rather than inflating `Commands`.
  - Pure Rust generation ensures identical deterministic output on Linux, Windows, and macOS CI without external Python or Node build requirements.

---

## Proposed Changes

### 1. Deterministic `clap::Command` Introspector (`crates/chip-cli/src/docgen/mod.rs`)
- Implement `extract_cli_schema() -> CliSchemaDoc` traversing `Cli::command()` across all 24 existing top-level commands and every nested subcommand tree (`project` [7], `setup` [12], `sketch` [15], `op` [10], `keepout` [7], `advisor` [2], `bundle` [2], `tools` [14 + `preset <add|delete>`], `machines` [7], `posts` [7], `workholding` [13], plus top-level leaf commands `inspect`, `measure`, `reach`, `import-mesh`, `transform-model`, `import-2d`, `generate-sample-step`, `generate`, `validate`, `simulate`, `build`, `reload-step`, `list-posts` — and automatically picking up `mcp` in M138!).
- Extract for every command node:
  - Full invocation path (e.g., `chipcutter workholding add-rotary`), stable HTML anchor slug (`cmd-workholding-add-rotary`), `about` / `long_about`, aliases, and category bucket (`Authoring`, `Analysis & Import`, `Pipeline`, `Libraries & Profiles`, `Automation`).
  - Every positional argument and option flag: `long`, `short`, `value_names`, `required`, `default_values`, `possible_values` (from `clap::builder::PossibleValue`), `help`, `num_args`, and flag/boolean vs. value-taking indicator.
- Attach curated top-level reference sections to `CliSchemaDoc`:
  - **Exit Codes:** `0` (success), `1` (runtime, validation, strict-physics, or simulation crash/gouge failure), `2` (CLI argument parsing / usage error).
  - **Environment Variables:** `CHIPCUTTER_CONFIG_DIR` (isolated user machines/posts/tools root), `WGPU_BACKEND` (`vulkan`/`dx12`/`metal`/`gl` for headless GPU simulation), `RUST_LOG` (tracing diagnostics filter).
  - **JSON Output Contract:** Concise schema summaries for `--json` responses across authoring (`project`, `setup`, `sketch`, `op`, `keepout`, `workholding`), analysis (`inspect`, `measure`, `reach`, `advisor`), pipeline (`generate`, `validate`, `simulate`, `build_summary.json`, `reload-step`), and libraries (`tools`, `machines`, `posts`).
  - **End-to-End Composable Recipes:** Copy-pasteable shell recipes for (a) isolated config + pure-2D project authoring to G-code, (b) 3D STEP inspection + reach/advisor physics gating + Tri-Dexel verification, (c) 4th-axis rotary fixture & `B`-axis workflow, and (d) associative STEP reload + `.chipz` bundle export.

### 2. Searchable Website HTML & Markdown Companion Renderers (`render_html.rs`, `render_md.rs`)
- **`docs/cli-reference.html`:**
  - Begins with Jekyll front matter (`---\nlayout: null\n---`) matching `docs/index.html` and `docs/progression.html` so GitHub Pages resolves `{{ '/assets/site.css' | relative_url }}` cleanly while keeping layout full-width and responsive.
  - Embeds a compact, zero-external-CDN vanilla JS search & filter bar:
    - Live substring/fuzzy filter across command paths, descriptions, flag names (`--strict-physics`, `--rot-axis`, `--emit-cl`), and value enums.
    - Category filter pills (`All`, `Authoring`, `Analysis & Import`, `Pipeline`, `Libraries & Profiles`, `Automation`) + match counter + `"Clear"` button.
    - Quick-jump sidebar / TOC grouped by category with clickable `#cmd-<slug>` anchors and one-click `"Copy"` buttons on workflow recipes.
  - Strictly HTML-escapes all `clap` help strings, `<placeholder>` tokens, and JSON examples.
- **`docs/cli-reference.md`:**
  - Clean Markdown tables for every command's positionals, options, defaults, and possible values, plus exit codes, environment variables, JSON contract, and recipes—readable directly on GitHub and in local editors.

### 3. Website Navigation & Documentation Cross-Links
- Update `docs/index.html` and `docs/_layouts/default.html` header/footer nav bars to add **`CLI Reference`** (`{{ '/cli-reference.html' | relative_url }}`) alongside `Sample Gallery`, `Tutorials`, and `Progression`.
- Link `docs/cli-reference.md` (and hosted HTML page) prominently from `README.md` and `docs/tutorials/33-scriptable-cli-project-authoring.md`.

### 4. Automated Drift-Prevention Parity Tests (`cli_docs_parity.rs`, `docs_samples_parity.rs`)
- `crates/chip-cli/tests/cli_docs_parity.rs`:
  1. `cli_reference_covers_every_clap_subcommand_flag_and_value_enum`: walks `Cli::command()` recursively and asserts every non-hidden subcommand path, every `--long` option, and every enum possible value is present in both `docs/cli-reference.html` and `docs/cli-reference.md`.
  2. `cli_reference_files_match_generator_output_exactly`: renders HTML and Markdown via `chip_cli::docgen` in memory and asserts exact equality with the checked-in files (printing the one-line regeneration command `cargo run --locked -p chip-cli --example generate_cli_docs` on mismatch).
  3. `cli_reference_html_has_balanced_anchors_and_no_unescaped_placeholders`: validates every `#cmd-<slug>` anchor is unique and linked from the TOC.
- Extend `crates/chip-gui/tests/docs_samples_parity.rs` to assert `docs/cli-reference.html` and `docs/cli-reference.md` exist and `docs/index.html` links to `cli-reference.html`.

---

## BDD Scenarios Planned

- No `.feature` changes in M136 (pure CLI documentation generation, HTML/Markdown output, and compile-time `clap` parity tests; Phase 36 BDD scenarios land in M140).

---

## Verification Plan

1. **Generate & Verify CLI Reference:**
   - `cargo run --locked -p chip-cli --example generate_cli_docs`
   - `cargo test --locked -p chip-cli --test cli_docs_parity`
   - `cargo test --locked -p chip-cli --bin chipcutter cli_parser_fits_inside_small_windows_stack`
   - `cargo test --locked -p chip-gui --test docs_samples_parity`
2. **Lint & Format Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
3. **Browser / Static Check:**
   - Verify `docs/cli-reference.html` renders cleanly with working search filtering, category pills, and anchor navigation (valid HTML structure, zero broken relative links).
