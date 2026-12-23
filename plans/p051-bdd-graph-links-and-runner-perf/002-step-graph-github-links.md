[Phase 51 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p51-m2 — Interactive BDD Step Graph GitHub Source Links

**Wave:** 2 *(runs after `p51-m1` lands on the Phase 51 branch)*
**Branch / Worktree:** `phase-51-m2` / `../ChipCutter-wt-p51-m2`

---

## 1. Goal

Upgrade `docs/bdd-step-graph.html`, `scripts/generate_bdd_step_graph.py`, `scripts/update_progression.py`, and `specs/14-bdd-step-graph.md` to consume the `schema_version = 2` source provenance exported in `p51-m1`, adding deterministic, offline-safe, one-click GitHub source links to both:
1. **`.feature` specification files & exact scenario lines** (`<blob_base>/<file_path>#L<scenario_line>`), and
2. **Rust step implementation files & exact registration lines** (`<blob_base>/<source_file>#L<source_line>`).

---

## 2. Owned Files

- `specs/14-bdd-step-graph.md`
- `scripts/generate_bdd_step_graph.py`
- `scripts/update_progression.py` *(pass-through of `--git-ref` / `--github-repo` into `refresh_bdd_step_graph`)*
- `scripts/tests/test_generate_bdd_step_graph.py`
- `docs/bdd-step-graph.html` *(regenerated and verified via `--check`)*

---

## 3. Detailed Design & Invariants

### 3.1 Normative Spec Update (`specs/14-bdd-step-graph.md`)
- Document `schema_version = 2` catalog fields (`scenario_line` on every scenario; `source_file` and `source_line` on every step, nullable for unbound `@ignore`/`@disabled` steps).
- Add a normative **GitHub Source Code & `.feature` Navigation** requirement section specifying:
  - Deterministic blob URL construction (`<github_repo>/blob/<git_ref>/<posix_path>#L<line>`), defaulting to ChipCutter's canonical GitHub repository (`https://github.com/rk29/ChipCutter` from workspace `Cargo.toml`) and ref `main` (overridable via `--github-repo` and `--git-ref`, e.g., `v0.<phase>.0` on release cuts if desired, while remaining **100% deterministic** for `--check` without depending on local LAN `git remote` mirrors such as `ssh://git@galileo.local:...`).
  - All outbound GitHub anchors **MUST** use `target="_blank" rel="noopener noreferrer"`, properly URL-encode path segments while preserving `/` separators, and stop click propagation inside interactive cards/buttons so clicking a link opens GitHub without mutating graph selection or trace state.
  - Strictly preserve **zero runtime network fetches** and **100% offline `file://` safety** (links are static outbound `<a href="...">` anchors only; the page itself never fetches GitHub APIs or external assets).

### 3.2 Deterministic GitHub URL Resolution (`scripts/generate_bdd_step_graph.py`)
- Add CLI flags to `scripts/generate_bdd_step_graph.py`:
  - `--github-repo <url>` (default: canonical `https://github.com/rk29/ChipCutter`, parsed from workspace `Cargo.toml` `[workspace.package].repository` when present with fallback to `"https://github.com/rk29/ChipCutter"`, trailing `.git` / `/` stripped).
  - `--git-ref <ref>` (default: `"main"` — deterministic across uncommitted working trees, local branches, and CI so `python3 scripts/generate_bdd_step_graph.py --check` is always byte-for-byte reproducible without needing git tag state).
- Validate URL scheme (`https://` or `http://`) and reject whitespace or unsafe characters (`javascript:`, quotes, angle brackets) in `--github-repo` / `--git-ref` so untrusted flags can never inject HTML/JS.
- Compute `repoBlobBase = f"{repo_url}/blob/{quote(git_ref, safe='/@._+-')}"` and embed it cleanly in the graph payload (`payload["repoBlobBase"]`).

### 3.3 Compact Deduplicated Payload (`build_graph_payload`)
- Update `parse_catalog_data` in `scripts/generate_bdd_step_graph.py`:
  - Support `CATALOG_SCHEMA_VERSION = 2` (and validate `scenario_line`: positive integer `>= 1`; `source_file`: `None` or non-empty relative POSIX path without `..`; `source_line`: `None` iff `source_file is None`, else positive integer `>= 1`).
  - Preserve clean unit-test compatibility (or update synthetic fixtures in `test_generate_bdd_step_graph.py` to `schema_version = 2`).
- Keep the embedded JSON payload compact (avoiding bloating `docs/bdd-step-graph.html` beyond ~5–8%):
  - Add deduplicated `"sourceFiles": [...]` sorted list of unique Rust step source file paths.
  - Extend each entry in `"steps"` from `[kind_int, text, tpl_idx]` to `[kind_int, text, tpl_idx, src_file_idx, src_line]` (using `-1, 0` when unbound/null).
  - Extend each entry in `"scenarios"` from `[id, feat_idx, name, mode, tag_idxs, step_idxs, ...]` to include `scenario_line` deterministically (e.g., `[id, feat_idx, name, mode, tag_idxs, step_idxs, scenario_line, example_row_or_null]` or explicit trailing field documented in both Python and inline JS).
  - Bump payload `"version": 3` (embedded HTML graph payload schema).
  - Ensure **Grouped by canonical template** mode resolves step source provenance cleanly: when multiple concrete steps share the same canonical Rust template, they all share the exact same registered `(source_file, source_line)`! (If a grouped node ever aggregates multiple distinct source locations — e.g., an unbound fallback — surface the primary location or omit the broken link cleanly.)

### 3.4 Interactive UI & UX Polish (`docs/bdd-step-graph.html`)
Add crisp, accessible, high-contrast GitHub link controls (matching both Dark and Light themes) in every high-value navigation spot:
1. **Scenario Cards in Detail Inspector (`Ending`, `On branch`, `Other` tabs):**
   - Alongside the existing `Copy link` button, add a compact `View .feature` anchor (`<a class="ext-link-btn" href="..." target="_blank" rel="noopener noreferrer">`) jumping directly to `<repoBlobBase>/<file_path>#L<scenario_line>` with tooltip showing `<file_path>:<scenario_line>`.
   - Make the `.feature` path in `scenario-meta` clearly readable (and stop propagation on the anchor click so clicking `View .feature` does not re-trigger `traceScenario`).
2. **Traced Scenario Banner (HUD / top trace status bar):**
   - When tracing a scenario (including via `#scenario=<id>` deep-link), include a direct `View .feature` link to that scenario's exact line alongside `Copy link` / `Clear trace`.
3. **Detail Inspector Selected Step Header Card:**
   - When the selected step node has a bound Rust implementation (`sourceFile` + `sourceLine`), render a prominent `View Rust step` link (`<a href="<repoBlobBase>/<source_file>#L<source_line>" target="_blank" rel="noopener noreferrer">`) displaying the short path + line (`steps/cam_2d/facing_and_pocket.rs:42`).
4. **Detail Inspector Path Breadcrumb Trail & Outgoing Next Steps:**
   - Add a compact unobtrusive source-link icon/badge (`rs`) on each breadcrumb trail item and outgoing next-step row (stopping propagation so clicking the row still focuses/expands the node while clicking the icon opens the Rust implementation on GitHub).
5. **Step Node Hover Tooltip:**
   - Include the Rust source file and line (`Impl: crates/chip-bdd/src/...:<line>`) in the hover tooltip for bound step nodes (showing `Unbound (@ignore)` for unbound nodes).
6. **Suite Overview Inspector (when no node is selected):**
   - Add a clickable GitHub link next to feature paths if listed, and keep the top header navigation cleanly linked to `progression.html`.

### 3.5 Progression Pipeline Wiring (`scripts/update_progression.py`)
- Add optional `--step-graph-github-repo` and `--step-graph-git-ref` arguments to `scripts/update_progression.py` (forwarding through `refresh_bdd_step_graph` to `generate_step_graph`, preserving default `"https://github.com/rk29/ChipCutter"` and `"main"` so bare `python3 scripts/update_progression.py --update-html` and `python3 scripts/generate_bdd_step_graph.py --check` always agree byte-for-byte!).

---

## 4. Verification & Python Tests

Expand `scripts/tests/test_generate_bdd_step_graph.py`:
1. **Schema v2 Parsing & Validation Tests:** Verify valid `scenario_line`, `source_file`, `source_line`, and nullable unbound `@ignore` step provenance; verify rejection of `scenario_line <= 0`, `source_line` without `source_file`, path traversal (`..`), and invalid `--github-repo` URL schemes (`javascript:...`).
2. **Exact GitHub URL & Escaping Tests:** Verify generated payload contains deduplicated `sourceFiles`, exact `repoBlobBase`, properly encoded URLs, `target="_blank"` + `rel="noopener noreferrer"`, and XSS-safe inline JSON escaping (`</script>`, `<!--`, `\u2028`, `\u2029`).
3. **Custom `--github-repo` & `--git-ref` Tests:** Verify `--git-ref v0.51.0` and custom `--github-repo` update `repoBlobBase` deterministically while default invocations remain byte-for-byte identical.
4. **Live Catalog End-to-End Parity Test:** Update `test_live_catalog_generated_html_deep_links_and_bidirectional_nav` to verify:
   - Live `docs/bdd-step-graph.html` embeds `schema_version = 2` provenance for all `1,368` scenarios (`scenarioLine >= 1` for every scenario) and valid `sourceFiles` entries for all Active steps.
   - Zero external `<script src=...>`, `<link rel="stylesheet" href=...>`, or `fetch(` calls exist in `docs/bdd-step-graph.html`.
   - `python3 scripts/generate_bdd_step_graph.py --check` exits `0`.

### Commands to Run Before Landing `p51-m2`
```bash
python3 scripts/generate_bdd_step_graph.py
python3 scripts/generate_bdd_step_graph.py --check
python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v
```

---

## 5. Exit Criteria

- [ ] `specs/14-bdd-step-graph.md` specifies `schema_version = 2` provenance and GitHub outbound source link behavior normatively.
- [ ] `scripts/generate_bdd_step_graph.py` cleanly parses `schema_version = 2`, deduplicates `sourceFiles`, renders clickable `.feature#L<line>` and `.rs#L<line>` GitHub links across the Detail Inspector, trace banner, breadcrumbs, outgoing branches, and tooltips, and validates `--github-repo` / `--git-ref`.
- [ ] `docs/bdd-step-graph.html` is regenerated, remains 100% offline-safe (zero external runtime fetches), and passes `python3 scripts/generate_bdd_step_graph.py --check`.
- [ ] All Python unit tests in `scripts/tests/` pass with expanded coverage for URL formatting, escaping, validation, and live `--check` determinism.
