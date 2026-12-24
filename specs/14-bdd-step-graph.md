# 14 — Interactive Behavior Test Step Graph (`docs/bdd-step-graph.html`)

## Overview
ChipCutter publishes an interactive, self-contained HTML **Behavior Test Step Graph** at `docs/bdd-step-graph.html` as part of its release documentation, linked bidirectionally from the project progression dashboard (`docs/progression.html`).

The page models the repository's Gherkin behavior catalog (`behavior/**/*.feature`, specified in [12-behavior-testing.md](12-behavior-testing.md)) as a navigable left-to-right **prefix graph** so developers, reviewers, and test authors can:
- Inspect every starting step across the behavior suite and see immediately how many scenarios begin with it.
- Click through scenarios step by step, watching branches fan out with exact scenario counts along every path.
- Distinguish `Given`, `When`, and `Then` phases visually at a glance.
- Spot step reuse across the suite — both along the current prefix branch and in **other scenarios** outside the current branch — to inform step consolidation, scenario authoring, and prefix-caching analysis.

The key words **MUST**, **MUST NOT**, **REQUIRED**, **SHALL**, **SHOULD**, **SHOULD NOT**, and **MAY** in this specification are to be interpreted as described in BCP 14 (RFC 2119 / RFC 8174).

---

## Architecture & Single Source of Truth

### Canonical Catalog Export (`bdd-report --catalog-json`)
To avoid duplicating Gherkin parsing, `Scenario Outline:` expansion, or step-template matching across languages, the Rust BDD crate (`crates/chip-bdd`) is the **single source of truth** for scenario data:

```text
behavior/**/*.feature                               crates/chip-bdd/src/{steps/**,vars.rs}
        │                                                       │
        ▼ (compile-time: crates/chip-bdd/build.rs + outline.rs) ▼ (#[track_caller] Location::caller())
   chip_bdd::ALL_SCENARIOS (scenario_line)     +     StepRegistry (templates + source_file / source_line)
        │                                                       │
        └──────────────────────────┬────────────────────────────┘
                                   ▼ (runtime export: bdd-report --catalog-json, schema_version = 2)
                         Deterministic Catalog JSON
                                   │
                                   ▼ (assembly & invariant checks: scripts/generate_bdd_step_graph.py)
            docs/bdd-step-graph.html  (self-contained HTML + embedded compact data + GitHub source links)
```

1. **Zero Duplicate Gherkin Parsing:** The step-graph generator **MUST** consume the canonical JSON catalog (`schema_version = 2`) emitted by `bdd-report --catalog-json` (or an explicit `--catalog-file <path>` snapshot for deterministic unit tests and offline verification) rather than maintaining a separate Python Gherkin parser.
2. **Required Catalog Fields (`schema_version = 2`):** Each exported scenario record **MUST** include:
   - `id`: stable deterministic scenario identifier
   - `file_path`: repository-relative `.feature` path (and derived domain directory, e.g., `cam`, `gui`, `simulation`)
   - `scenario_line`: 1-based line number in `file_path` pointing to the `Scenario:` keyword line for standard scenarios or the exact `Examples:` data-row line for expanded `Scenario Outline:` rows
   - `feature_name`: `Feature:` title
   - `scenario_name`: expanded scenario title (including outline row disambiguation when expanded from `Scenario Outline:` / `Examples:`)
   - `outline_name` & `example_row`: optional outline provenance metadata
   - `tags`: deduplicated effective `@tags` (inherited from `Feature:`, `Rule:`, `Scenario:` / `Scenario Outline:`, and `Examples:`)
   - `execution_mode`: `active` | `ignored` | `disabled`
   - `steps`: ordered sequence of expanded steps (including any prepended `Background:` steps), where each step carries:
     - `kind`: effective Gherkin phase (`given` | `when` | `then`, with `And`/`But`/`*` resolved to their inherited phase)
     - `text`: exact rendered step text
     - `template`: canonical matched Rust step template from `StepRegistry` (e.g., `a variable {name} with an arbitrary value between {min:i64} and {max:i64}`), falling back cleanly to `text` for unbound `@ignore` / `@disabled` steps
     - `source_file`: normalized repository-relative POSIX Rust source file path (e.g., `crates/chip-bdd/src/steps/...`) captured at registration time via `#[track_caller]`, or `null` for unbound `@ignore` / `@disabled` steps
     - `source_line`: 1-based Rust registration call-site line number in `source_file`, or `null` if and only if `source_file` is `null`
3. **Compact Embedded Representation:** The generated HTML **SHOULD** deduplicate repeated domains, feature paths, tags, exact step texts, canonical templates, and Rust step `sourceFiles` into indexed string tables alongside `repoBlobBase` so the single-file artifact loads rapidly and stays compact as the catalog grows.
4. **Byte-for-Byte Determinism:** Given identical catalog input and repository link parameters, `scripts/generate_bdd_step_graph.py` **MUST** produce byte-for-byte identical HTML output, verifiable via `python3 scripts/generate_bdd_step_graph.py --check`.

---

## Graph Model & Mathematical Invariants

Let $S$ be the currently active filtered set of scenarios (after applying the active domain, tag, search, and `@ignore` filters) and let the active step-keying mode be either:
- **Exact mode (default):** step key is `(kind, exact_text)`, or
- **Grouped mode (`Group similar values` / canonical template mode):** step key is `(kind, canonical_template)` from `chip-bdd`'s `StepRegistry`.

### Prefix Trie Structure
- **Column 0 (Root Children):** Contains one node for every distinct starting step (step index `0`) present in $S$.
- **Child Branches:** For any node $u$ at step depth $d$ representing prefix $p = [k_0, k_1, \dots, k_d]$, its children are the distinct next steps $k_{d+1}$ taken by scenarios in $S$ whose prefix matches $p$.
- **Ordering:** Sibling nodes (both starting steps and expanded children) **MUST** be sorted deterministically by scenario count descending, with lexicographic tie-breaking by step label and phase.

### Required Conservation & Reuse Invariants
Every rendered view **MUST** satisfy these invariants live across all filter and grouping combinations:

1. **Root Conservation:**
   $$\sum_{r \in \text{Root.children}} r.\text{count} = |S|$$
2. **Branch Flow Conservation:** For every node $u$, where $u.\text{terminal}$ is the set of scenarios in $S$ whose final step is $u$:
   $$u.\text{count} = |u.\text{terminal}| + \sum_{c \in u.\text{children}} c.\text{count}$$
3. **Distinct-Scenario Global Usage (`globalCount`):** For a node $u$ with step key $k = (u.\text{kind}, u.\text{label})$, let $G(k) \subseteq S$ be the set of **distinct** scenarios in $S$ that contain step key $k$ at *any* position in their step sequence. A scenario that uses the same step key multiple times **MUST** be counted once in $|G(k)|$.
4. **Other-Scenario Usage (`otherCount`):** For every node $u$ with step key $k$:
   $$u.\text{otherCount} = \max\bigl(0,\; |G(k)| - u.\text{count}\bigr)$$
   Because every scenario traversing $u$ necessarily contains $k$, $u.\text{otherCount}$ is the exact count of distinct scenarios in $S$ outside branch $u$ that also use step $k$.

---

## Required Interactive Capabilities

Future refactors or visual redesigns **MUST** preserve every capability below unless explicitly revised in this specification.

### 1. Step-by-Step Graph Canvas
- **Starting View:** On initial load, Column 0 **MUST** display all starting steps of the active scenario set (defaulting to active non-`@ignore` scenarios), each displaying its phase color, step text, and scenario count.
- **Click-to-Expand & Collapse:**
  - Clicking an unexpanded step node with outgoing branches **MUST** expand its immediate next steps into the next column to the right, connected by smooth curved edges whose visual weight and edge badge communicate how many scenarios follow each branch.
  - Clicking an already-expanded node **MUST** collapse its outgoing subtree.
  - Multiple branches **MAY** remain expanded simultaneously for side-by-side comparison.
  - Expanding or collapsing a node **SHOULD** anchor that node's viewport position so the canvas does not jump disorientingly.
- **Terminal Scenario Indicators:** Nodes where one or more scenarios terminate **MUST** visually distinguish scenarios ending at that node from scenarios continuing to subsequent steps (e.g., an `End (k)` badge or terminal marker).
- **Pan & Zoom:** The canvas **MUST** support smooth panning (drag) and zooming (toolbar `-` / `100%` / `+`, `Fit view`, and toggleable mouse-wheel zoom vs. scroll).

### 2. Phase Color Coding & Legend
- Every step node, edge accent, and breadcrumb item **MUST** use distinct, high-contrast, colorblind-conscious colors for each Gherkin phase, accompanied by an always-visible legend:
  - **Given** — Blue
  - **When** — Amber / Orange
  - **Then** — Emerald / Green
  - **Scenario End** — Violet / distinct terminal accent
- Phase color **MUST** be paired with explicit text labels (`GIVEN`, `WHEN`, `THEN`) so meaning never relies on color alone.

### 3. Branch Count & "+N Other Scenarios" Indicator
- Every step node **MUST** prominently display:
  1. **Branch scenario count** (`node.count`) — how many scenarios reach this step along the current prefix.
  2. **Other-scenario reuse indicator** (whenever `otherCount > 0`) — a visually distinct secondary badge (e.g., dashed `+N other` pill, documented in the legend) indicating how many **other** scenarios outside the current branch also use this step.
- Node cards **MUST** prevent badge collisions or text overlap between the phase pill, branch count pill, `+N other` badge, terminal end badge, and expand chevron.
- Hovering a node **SHOULD** surface a tooltip with the full unwrapped step text and the exact reuse summary (`branchCount`, `+otherCount other`, and `globalCount total`).

### 4. Filtering, Grouping, & Quick Actions Toolbar
The toolbar **MUST** provide:
- **Search:** Live search across step text, scenario titles, and feature paths (with keyboard shortcut `/` and an `Expand matches` action to open paths to matching nodes).
- **Domain Filter:** Filter by `behavior/<domain>/` subdirectory (`All` + each discovered domain).
- **Tag Filter:** Filter by Gherkin `@tag` (dropdown and/or quick tag chips).
- **Lifecycle Toggle:** `Include @ignore` toggle (default **off**, matching active suite semantics).
- **Step Grouping Toggle:** Toggle between **Exact step text** (default) and **Grouped by canonical template** (combining scenarios that share the same Rust `StepRegistry` template with different parameter values).
- **Minimum Starting Scenarios Filter:** Optional threshold to focus on high-fan-in starting steps while defaulting to showing all starting steps (`>= 1`).
- **Graph Controls:** `Expand top path`, `Collapse all`, `Fit view`, Zoom controls, Wheel mode toggle (`Zoom` / `Scroll`), and a **Light / Dark theme** toggle.

### 5. Detail Inspector & Scenario Tracing
Selecting any node **MUST** populate a collapsible Detail Inspector displaying:
- **Breadcrumb Trail:** Full color-coded step sequence from Column 0 to the selected node.
- **Metrics Summary:** `On this branch` (`node.count`), `Elsewhere` (`+otherCount` / `globalCount` total), `Continuing` (`node.count - terminalCount`), and `Ending directly here` (`terminalCount`).
- **Outgoing Next Steps:** Sorted list of next branches with branch count and `+N other` reuse indicator, clickable to expand/focus.
- **Tabbed Scenario List:** Three tabs — **Ending**, **On branch**, and **Other** (when `otherCount > 0`) — listing each scenario's title, feature file path, and `@tags`.
- **Click-to-Trace:** Clicking any scenario in any tab (including **Other**) **MUST** expand and highlight that scenario's full path from Column 0 through its terminal step on the graph canvas (automatically relaxing minimum-start-count filtering if needed so the traced scenario is visible).

### 6. Direct Scenario Deep-Linking
The page **MUST** support linking directly to a specific scenario so it opens pre-expanded on load:
- **URL Addressing:** The page **MUST** recognize a `scenario` parameter in either the URL hash (`#scenario=<id>`) or query string (`?scenario=<id>`), using the stable `ScenarioSpec::id` from `bdd-report --catalog-json` as the canonical identifier (with URL decoding; hash takes precedence if both are present so static/offline `file://` links work cleanly). It **MAY** also resolve a `file_path::scenario_name` form when an exact `id` match is not found.
- **Automatic Expansion on Load:** When loaded with a matching scenario link, the page **MUST** automatically:
  1. Ensure the scenario is reachable (enabling `Include @ignore` automatically if the target scenario is `@ignore`, and relaxing any default filter/minimum-start threshold that would otherwise hide it).
  2. Expand every step node along the scenario's full sequence from Column 0 through its terminal step.
  3. Highlight the scenario's complete path (nodes and edges), focus/fit the viewport on the expanded path, and open the Detail Inspector focused on the scenario's terminal node.
- **Link Generation from the UI:** Each scenario item in the Detail Inspector **SHOULD** provide a one-click **"Copy link"** action (and tracing a scenario **SHOULD** update the URL hash via `history.replaceState` without creating spurious back-button noise) so users and release notes can share direct links to any scenario.
- **Missing Scenario Resilience:** If a URL references an unknown or removed scenario ID, the page **MUST** load normally in its default view without throwing an unhandled script error and **SHOULD** display a brief, dismissible notice that the requested scenario was not found.

### 7. GitHub Source Code & `.feature` Navigation
The step graph **MUST** enable one-click source navigation to both Gherkin `.feature` definitions and Rust step implementations on GitHub:
- **Deterministic Blob URL Construction:** Outbound source URLs **MUST** follow `<github_repo>/blob/<git_ref>/<posix_path>#L<line>` (or `<github_repo>/blob/<git_ref>/<posix_path>` for file-level feature links):
  - `--github-repo` **MUST** default deterministically from workspace `Cargo.toml` `[workspace.package].repository` (canonical `https://github.com/rk29/ChipCutter`, stripping any trailing `/` or `.git`, with fallback to `https://github.com/rk29/ChipCutter`) and **MUST NOT** depend on local `git remote` mirror URLs.
  - `--git-ref` **MUST** default to `main` so `python3 scripts/generate_bdd_step_graph.py --check` remains 100% byte-for-byte deterministic across working trees, local branches, mirrors, and CI, while allowing explicit overrides (e.g., `--git-ref v0.<minor>.0`) when desired.
  - The generator **MUST** validate `--github-repo` (requiring `https://` or `http://` scheme and rejecting whitespace, quotes, angle brackets, or `javascript:` URLs) and `--git-ref`, and **MUST** URL-encode path segments while preserving `/` separators.
- **`.feature` Scenario & File Links:**
  - Every scenario card in the Detail Inspector (**Ending**, **On branch**, and **Other** tabs) **MUST** render a `View .feature` GitHub link to `<repoBlobBase>/<file_path>#L<scenario_line>` alongside `Copy link`.
  - The traced-scenario banner **MUST** include a `View .feature` link pointing directly to the traced scenario's `#L<scenario_line>` anchor.
  - Feature file paths surfaced in the Suite Overview Inspector **SHOULD** include clickable GitHub file links.
- **Rust Step Implementation Links:**
  - The Detail Inspector selected step header **MUST** surface a prominent `View Rust step` link to `<repoBlobBase>/<source_file>#L<source_line>` (displaying the concise crate-relative path and line) whenever the step has bound provenance.
  - Breadcrumb trail items and outgoing next-step rows **SHOULD** provide a compact source-link badge (`rs`) opening `<repoBlobBase>/<source_file>#L<source_line>`.
  - Step node hover tooltips **MUST** show `Impl: <source_file>:<source_line>` for bound steps and clearly indicate unbound steps (`Unbound (@ignore)`) when provenance is `null`.
  - In **Grouped by canonical template** mode, steps sharing the same registered Rust template **MUST** resolve to their shared `(source_file, source_line)` location; unbound steps or conflicting locations **MUST** omit broken links gracefully.
- **Safe Anchor & Interaction Semantics:**
  - Every outbound GitHub anchor **MUST** set `target="_blank" rel="noopener noreferrer"`.
  - Clicking an outbound anchor inside an interactive scenario card, breadcrumb row, or branch row **MUST** stop event propagation so opening GitHub never mutates graph selection, expansion, or trace state.
  - Outbound `<a href="...">` links are strictly user-initiated browser navigation; the page **MUST NOT** perform any runtime network fetches, GitHub API calls, or external asset loads.

---

## Packaging, Offline Safety, & Navigation

1. **100% Self-Contained Artifact:** `docs/bdd-step-graph.html` **MUST** contain all required HTML, CSS, JavaScript, and embedded catalog data inline, with **zero** external CDN scripts (`<script src=...>`), external stylesheets (`<link rel="stylesheet" href=...>`, `@import url(...)`), web fonts, or runtime network fetches (`fetch(...)`, `XMLHttpRequest`), so it works identically over `file://`, local HTTP preview servers, and static hosting (GitHub Pages). Outbound GitHub `<a href="https://github.com/..." target="_blank" rel="noopener noreferrer">` source links are strictly static user-initiated navigation anchors.
2. **Inline JSON Escaping:** Embedded JSON **MUST** escape `</`, `<!--`, `<script`, `\u2028`, and `\u2029` so arbitrary step strings cannot break `<script>` parsing or introduce XSS vectors.
3. **Bidirectional Progression Navigation:**
   - `docs/progression.html` **MUST** link prominently to `bdd-step-graph.html` (in its top navigation/header and in its Behavior Testing section).
   - `docs/bdd-step-graph.html` **MUST** include a return link to `progression.html`.

---

## Release Documentation Pipeline & Verification

1. **Automatic Release Generation:** Running `python3 scripts/update_progression.py --update-html` during phase convergence and release cuts **MUST** refresh `docs/bdd-step-graph.html` alongside `docs/progression.html` using `bdd-report --catalog-json` + `scripts/generate_bdd_step_graph.py` (supporting optional `--step-graph-github-repo` and `--step-graph-git-ref` pass-through flags while defaulting deterministically to workspace `Cargo.toml` + `main`).
2. **Automated Verification Gates:** Every release verification sequence (documented in `AGENTS.md`) **MUST** pass:
   - `python3 scripts/generate_bdd_step_graph.py --check` (deterministic up-to-date HTML parity against the current catalog)
   - `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v` (covering `schema_version = 2` catalog loading, provenance validation, GitHub URL formatting and escaping, flow conservation invariants, distinct-scenario `otherCount` deduplication, safe inline JSON escaping, DOM/ID integrity, zero external runtime fetches, and end-to-end HTML generation)
   - `bdd-report --catalog-json` schema and live provenance tests in `crates/chip-bdd`.

---

## Planned Evolution & Future Refinement Areas

The following enhancements are explicitly envisioned as compatible future additions to this specification (and **MAY** be prioritized into future phases without breaking the baseline contract above):
- **Driver Coverage Overlays:** Annotate nodes/scenarios with per-driver execution status (`in-process`, `cli`, `gui`, `mcp`) so users can filter the graph to a specific driver or highlight driver-specific (`@gui`, `@cli`, `@mcp`) branches.
- **Timing & Prefix-Cache Heatmaps:** Optional overlay from `bdd-report` runtime stats highlighting slowest `When` steps and highest-value `PrefixSnapshot` `Given` cache hit nodes.
- **Cross-Branch Occurrence Highlighting:** Clicking the `+N other` badge directly on a node to highlight or jump between all other locations in the graph where that step appears.
- **Full View-State URL Sharing:** Extend URL hash state beyond single-scenario deep-links to encode active filters, grouping mode, and arbitrary multi-branch expanded sets.
- **Step Parameter Distribution View:** When in Grouped (canonical template) mode, show the distinct concrete parameter values and randomized variable ranges observed across scenarios using that template.
