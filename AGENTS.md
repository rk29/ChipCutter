# AGENTS.md — ChipCutter Agent Guidelines

**ChipCutter** is an offline desktop CAM application (`eframe` + `egui` + `wgpu`) and headless CLI (`chipcutter`) written in Rust that converts 3D **STEP** B-Rep models, **2D DXF/SVG vector drawings**, and built-in **2D Sketch/Text layouts** into verified 2.5D CNC milling, adaptive roughing, routing, and V-carving G-code.

---

## 1. Spec-First Workflow
- **Authoritative Source of Truth:** All product, algorithmic, and architectural decisions live in `specs/`. Before proposing changes or writing code for any subsystem, read its corresponding spec document below.
- **Build & Environment Setup:** Contributor toolchain, native dependencies, and headless test setup live in `DEVELOPMENT.md`.
- **Tutorial & Sample Authoring:** When writing, refreshing, or capturing screenshots for tutorials or sample projects, follow [`TUTORIAL_AUTHORING.md`](TUTORIAL_AUTHORING.md) and the companion contributor skill [`skills/chipcutter-tutorial-author/SKILL.md`](skills/chipcutter-tutorial-author/SKILL.md).
- **Codebase Audit & Refactoring Playbook:** When performing pre-phase or post-milestone architectural/refactoring audits (naming hygiene, BDD `BddDriver`/builder composition, cross-surface parity, modularity ceilings, and static guards), follow [`CODEBASE_AUDIT_INSTRUCTIONS.md`](CODEBASE_AUDIT_INSTRUCTIONS.md).
- **Implementation Plans, Backlog, Incoming BDD Scenarios, & Roadmap Sync:** Follow [`PLANNING.md`](PLANNING.md) for roadmap, backlog, and plan organization. Keep [`specs/10-roadmap.md`](specs/10-roadmap.md) as a concise phase index, store unscheduled future ideas in [`BACKLOG.md`](BACKLOG.md), and organize per-phase overviews and milestone plans in `plans/pXXX-<short-name>/` (`000-overview.md` and `NNN-<short-name>.md`; for Phase 38+, milestone numbering restarts at `001` per phase and is referenced in text as `p<N>-m<M>`). Whenever asked to **plan** a phase or milestone, move any scheduled items out of `BACKLOG.md` directly into `plans/pXXX-<short-name>/000-overview.md` (renumbering remaining backlog entries without referencing backlog item numbers), create the milestone plan files (`plans/pXXX-<short-name>/NNN-<short-name>.md`), author the phase's incoming `.feature` scenarios under `behavior/` tagged `@ignore` (following the behavior testing rules in `behavior/RULES.md`), **and** add the concise phase summary entry to `specs/10-roadmap.md` (plus any affected subsystem `specs/*.md`, including `specs/12-behavior-testing.md`) **together in the same commit** so `BACKLOG.md`, `plans/`, `behavior/`, and `specs/10-roadmap.md` never drift out of sync.
- **Documentation & Code Referencing Hygiene:** Never cite hardcoded behavior-testing rule numbers in code comments, docstrings, specs, or plans — refer to *"the behavior testing rules (`behavior/RULES.md`)"* or use a descriptive phrase naming the principle. Likewise, use self-explanatory descriptive names rather than opaque `"Phase X style ..."` shorthand (mentioning *"introduced in Phase X"* only when historical context genuinely helps the reader).
- **Phase Git & Delivery Workflow (Normal Mode of Operation):**
  - **Rebase-First Linear History:** Always prefer `git rebase` over `git merge` to keep a linear commit history without merge commits (`--no-ff` or worktree/branch merges) unless explicitly requested. When updating any branch with new upstream commits, run `git fetch origin` + `git rebase`. If the main working tree has unrelated local user edits, perform rebases in an isolated temporary `git worktree` and always stage explicit paths instead of `git add -A`.
  - **Commit Attribution (`Co-Authored-By:`):** Every agent-authored or agent-assisted commit must end with a blank line followed by a standard Git `Co-Authored-By:` trailer naming the agentic tool with its vendor `noreply` email address (e.g., `Co-Authored-By: Antigravity <noreply@google.com>`, `Co-Authored-By: Claude <noreply@anthropic.com>`, `Co-Authored-By: Codex <noreply@openai.com>`, or `Co-Authored-By: GitHub Copilot <noreply@github.com>`).
  - **Commit vs. Push vs. Release:** "Commit" means local commit only—never `git push` unless explicitly asked to push (or release), and never cut a release (version bump + tag) unless explicitly asked to release (`push` implies `commit`; `release` implies `push`).
  1. Commit the roadmap index (`specs/10-roadmap.md`), backlog updates (`BACKLOG.md` with scheduled entries moved atomically into `plans/pXXX-<short-name>/000-overview.md`), phase/milestone plans (`plans/pXXX-<short-name>/`), and the phase's incoming `.feature` scenarios tagged `@ignore` (`behavior/`) together on `main` first (push only when asked).
  2. Create a local phase branch from `main` (e.g., `phase-<N>-<slug>`) for implementation—do not push the temporary phase branch.
  3. **Subagent & Isolated Git Worktree Execution:** Delegate milestone implementation to subagents running inside isolated `git worktree` checkouts branched off the local phase branch (e.g., a sibling `../ChipCutter-wt-p<N>-m<M>` directory on branch `phase-<N>-m<M>`, sharing a common `CARGO_TARGET_DIR` for fast incremental builds). When a milestone or adjacent tasks partition cleanly across disjoint files or crates, spawn parallel subagents in separate worktrees with explicit crate/file ownership. Review, verify, land **each milestone linearly via rebase/cherry-pick (never merge commits)** on the local phase branch, and remove each temporary worktree and branch as soon as its work lands.
  4. When ready to publish (after user confirmation), `git fetch origin`, rebase the phase branch cleanly onto `origin/main`, fast-forward `main` (`git merge --ff-only`, never `--no-ff`), delete the local phase branch, and push `main`.
- **Phase-Matched Versioning & Release Progression Update:** Workspace minor versions track the completed phase number (`0.<phase>.0`, tag `v0.<phase>.0`). When cutting a release, synchronize `Cargo.toml`, `crates/chip-bdd/Cargo.toml`, `Cargo.lock`, `docs/index.html`, `docs/cli-reference.{md,html}`, golden G-code header comments (`crates/chip-cli/tests/golden/`), and `packaging/flatpak/io.github.rk29.ChipCutter.metainfo.xml` in the release commit, create annotated tag `v0.<phase>.0`, and **during the release verification sequence (before pushing `main` and the tag)** run the single-pass `python3 scripts/bdd_coverage.py --update-ledger` (requires `rustup component add llvm-tools`; simultaneously verifies seed-0 4-driver correctness with `--fail-on-unsupported --fail-on-ignored --report-json` and refreshes `docs/bdd-coverage.json`), verify `python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json`, run `python3 scripts/check_release_diff.py --base <verified-phase-commit>` to verify whether the release commit is a pure non-code version bump (skipping duplicate uninstrumented multi-seed sweeps when exit `0`, or running `--seed-offset 1 --seeds 2` when exit `1`), run `python3 scripts/update_progression.py --update-html` (which refreshes `docs/progression.html` — including its data-driven Highlights, Engineering Health Scorecard, and Next-Phase Recommendations panel computed live from git telemetry, `docs/bdd-coverage.json`, and `BACKLOG.md` — regenerates `docs/bdd-step-graph.html` from `bdd-report --catalog-json`, and monotonically refreshes the privacy-safe aggregate numeric token ledger `docs/token-usage.json` from local transcripts when present, falling back cleanly to the committed ledger when absent), verify `python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger` (enforcing step-stats parity, coverage-ledger invariants, and embedded recommendations freshness against `BACKLOG.md` and `docs/bdd-coverage.json`) and `python3 scripts/generate_bdd_step_graph.py --check`, update `docs/progression-analysis.md`, verify `docs/progression.html`, `docs/bdd-step-graph.html`, and the Python unit suite, and commit the refreshed progression/coverage/step-graph files before pushing `main` and `v0.<phase>.0` (always staging explicit paths so unrelated local working-tree files are never included).
- **No Unsolicited Code Generation:** While iterating on specifications or plans, do **not** scaffold `Cargo.toml` or `.rs` files until the user explicitly asks to begin implementation.
- **Keep Specs Synchronized:** Whenever an architectural decision, file schema, or scope boundary changes during implementation, update the relevant `specs/*.md` file in the same task.
- **Behavior-Driven Testing (BDD) Authoring, Lifecycle, & Change Review (`behavior/` & `chip-bdd`):**
  - Every new user-facing feature or newly covered error path must include Gherkin scenario(s) under `behavior/<domain>/*.feature` following the behavior testing rules in `behavior/RULES.md` and `specs/12-behavior-testing.md`, with step bindings wired across all applicable `BddDriver`s (`InProcess`, `CLI`, `GUI`, `MCP`), and every milestone plan must list which `@ignore` BDD scenarios it untags (or prepares).
  - **Planning (`@ignore`) → Implementation → Phase-Completion Lifecycle:**
    1. **Phase Planning:** Author incoming `.feature` scenarios under `behavior/` tagged `@ignore` alongside `plans/pXXX-<short-name>/`, `specs/10-roadmap.md`, and `BACKLOG.md` (following [`PLANNING.md`](PLANNING.md)). Unbound steps on `@ignore` scenarios are permitted by `StepRegistry::audit_scenarios` and recorded under `Ignored` (never failing `cargo test` or `--fail-on-unsupported`) until implemented.
    2. **Milestone Implementation:** As each behavior is implemented across all applicable drivers (`InProcess`, `CLI`, `GUI`, `MCP`), wire its step bindings in `crates/chip-bdd` and remove its `@ignore` tag so it promotes to Active enforcement.
    3. **Phase-Completion & Release Gate:** **Zero `@ignore` scenarios** may remain before completing or releasing a phase (`bdd-report --driver all --fail-on-unsupported --fail-on-ignored`). Any remaining `@ignore` scenario must either be verified and untagged, or explicitly moved back to [`BACKLOG.md`](BACKLOG.md) in the same commit that removes/defers it from `plans/pXXX-<short-name>/000-overview.md` and `behavior/`.
  - **Additions vs. Changes:** Adding **new** `.feature` scenarios for new behaviors (initially `@ignore` during planning) is encouraged and may proceed directly; **modifying or removing existing `.feature` scenarios** (changing established behavior, beyond removing `@ignore` as a planned scenario is implemented) **requires explicit user review and approval before editing** (per the contract-stability rule in `behavior/RULES.md`).

### Specification Map
| File | Subsystem |
|---|---|
| `specs/00-overview.md` | Vision, Phase 1–4 scope boundaries, and future-phase non-goals |
| `specs/01-architecture.md` | Cargo workspace layout, data pipeline, units/expressions, DAG `rayon` threading, licensing |
| `specs/02-cad-selection.md` | `CadKernel` trait, `monstertruck` STEP pipeline, unified 3D B-Rep & 2D Sketch picking, reload re-matching |
| `specs/03-setups-wcs.md` | Multi-setup & pure-2D job model, box/cylinder stock, WCS orientation & origin, Z clearance hierarchy |
| `specs/04-tool-library.md` | Cutter types, material presets, coupled SFM/chipload & chip-thinning math, Fusion 360 `.json` import |
| `specs/05-operations.md` | `Dirty`/`Clean` lifecycle, Adaptive roughing, 2.5D Rest Machining, V-Carving, and core 2.5D strategies |
| `specs/06-simulation.md` | Playback timeline, cycle time estimation, 2.5D Z-heightmap stock removal & crash/gouge checks |
| `specs/07-post-processor.md` | Typed `ClEvent` IR, `.post.toml` profiles, ATC vs split-by-tool, GRBL & LinuxCNC dialects |
| `specs/08-ui-viewport.md` | `eframe` + `wgpu` + `egui_tiles` shell, Dark/Light design system, Viewport HUDs, Command Palette, Undo/Redo |
| `specs/09-persistence-cli.md` | `.chip.toml` (`schema_version = 1 / 2`) & `.chipz` formats, headless CLI subcommands, testing |
| `specs/10-roadmap.md` | Concise index of completed & planned phases linking to per-phase overviews in `plans/pXXX-<short-name>/000-overview.md` and standalone `BACKLOG.md` (governed by `PLANNING.md`) |
| `specs/11-sketches-vectors.md` | `chip-sketch` 2D Sketch Layers, parametric shapes, DXF/SVG importers, TrueType & Hershey text |
| `specs/12-behavior-testing.md` | 4-driver Gherkin BDD harness (`chip-bdd`: `InProcess`, `CLI`, `GUI`, `MCP`), scenario authoring, `schema_version = 2` N-backend coverage, and behavioral test governance |
| `specs/13-mcp-automation.md` | Website CLI reference parity, `chipcutter-cli` Agent Skill, `chip-mcp` standalone & embedded GUI MCP servers *(Phase 36)* |
| `specs/14-bdd-step-graph.md` | Interactive self-contained BDD step-graph explorer (`docs/bdd-step-graph.html`), `bdd-report --catalog-json` export, and direct scenario deep-linking |

---

## 2. Non-Negotiable Architectural Invariants

1. **UI-Agnostic Core Crates:**
   `chip-math`, `chip-mesh-io`, `chip-bvh`, `chip-geom2d`, `chip-tools`, `chip-machines`, `chip-cl`, `chip-fixtures`, `chip-cad`, `chip-sketch`, `chip-stock`, `chip-cam`, `chip-sim`, `chip-post`, `chip-project`, `chip-demos`, and `chip-mcp` must **never** depend on `egui`, `eframe`, `egui_tiles`, or `wgpu` (except optional headless GPU compute behind `chip-stock`'s `gpu-compute` feature flag). Every core capability must work identically from `chip-cli` and `chip-gui`.
2. **Canonical `f64` Millimeter Kernel:**
   Store and compute all internal coordinates, radii, tolerances, and linear feedrates (`mm/min`) in `f64` millimeters. Convert units (`in`, `ipm`, `sfm`, SVG `DPI`) **only** at UI display/expression boundaries, DXF/SVG import boundaries, and inside `chip-post` when emitting `G20` vs `G21`.
3. **Exact Geometry for Toolpaths (Never Viewport Meshes):**
   `f32` triangle tessellations are strictly for `wgpu` rendering and raycast hover/click picking. Toolpaths, Z-heights, and hole centers must always derive from exact `f64` B-Rep curves/surfaces or exact `f64` `chip-sketch` `ArcPolyline2D` entities.
4. **CAD-Agnostic 2.5D Strategy Boundary & True Arc Preservation:**
   `chip-cam` strategies operate on `ExtractedFeature25D` (never directly on `CadDocument`) and preserve analytic lines and circular arcs (`ArcPolyline2D` / `cavalier_contours` bulge polylines / `kurbo` biarcs) into `ClEvent::ArcMove` so CNC controllers receive smooth `G2`/`G3` moves.
5. **CAD Kernel Encapsulation (`CadKernel` Trait):**
   Isolate `monstertruck` (`monstertruck-io`, `monstertruck-modeling`, `monstertruck-meshing`) strictly inside `chip-cad`.
6. **Explicit Regeneration (`Ctrl+G`), Zero Idle Clones, & Non-Blocking UI:**
   Editing parameters, sketches, tools, or setups mutates lightweight document state immediately (for `< 1 ms` Undo/Redo with zero idle per-frame document clones) and marks affected + downstream Rest Machining operations `Dirty`. Never run STEP/DXF/SVG loading, tessellation, polygon offsetting, Voronoi construction, or simulation synchronously on the `egui` thread; dispatch background `rayon` jobs with cancellation tokens.
7. **Typed CL-Data Post Boundary (`chip-cl`):**
   Toolpath generators in `chip-cam` emit typed `chip_cl::ClEvent` streams—never G-code strings. `chip-post` depends only on `chip-cl`, `chip-tools`, and `chip-math` (never on `chip-cam` or CAD/geometry crates), owning dialect formatting, modal tracking, rotary G93/G94/unwind math, canned-cycle expansion, and ATC (`M6`) vs. split-file-per-tool partitioning.
8. **Read-Only Built-In Presets & Upgrade-Safe User Config Space:**
   Compiled-in built-in presets (machine definitions in `chip-machines`, post-processor profiles in `chip-post`) are strictly **read-only** and must never be shadowed or overwritten by project, `.chipz`, or user files so application upgrades update them cleanly. User clones, edits, and imported `.machine.toml` / `.post.toml` files live in OS user configuration space (`dirs::config_dir()/chipcutter/`) via the shared `PresetStore` (`chip-tools/user-config`).

---

## 3. Scope & Future-Phase Guardrails

- **Permissive Licenses Only:** Third-party crates must use permissive or weak-copyleft licenses (`MIT`, `Apache-2.0`, `BSD-2-Clause`, `BSD-3-Clause`, `MPL-2.0`, `BSL-1.0`, `ISC`, `Zlib`, `Unicode-3.0`). Do **not** add `GPL`, `LGPL`, or `AGPL` dependencies (enforced via `deny.toml`).
- **Backward Compatibility:** Preserve lossless loading of `schema_version = 1` and `schema_version = 2` `.chip.toml`/`.chipz` projects and byte-for-byte parity on existing Phase 1 and Phase 2 golden G-code tests unless an intentional bugfix is approved.
- **Unplanned Scope Guardrails:** Do **not** introduce deferred future-phase features without an approved milestone plan:
  - No nonlinear 2D CAD geometric constraint solver (keep 2D sketches direct, parametric, and expression-driven).
  - No USB/serial/network machine streaming or jogging (pure offline CAM).
  - No standalone HTML/PDF setup sheets (emit operator setup/tool summaries as structured G-code header comments).
  - No in-machine `G38.2` probing cycles (ChipCutter is pure offline CAM and does not directly interface with a live machine; probing belongs in dedicated controller/sender macros).

---

## 4. CNC Safety, Rust Style, & Verification Standards

- **Physical Machine Safety First:** Bad CAM output breaks endmills, ruins workpieces, and damages spindles.
  - Never silently fallback to a plunge rapid or clamp invalid heights (`Clearance >= Retract >= Feed >= Top >= Bottom` must be validated explicitly).
  - Guard all geometric kernels against `NaN`, `Inf`, zero-length segments, degenerate zero-radius arcs, and collinear normals; return structured `Result<T, CamError>` diagnostics rather than panicking (`unwrap()`/`expect()` are forbidden in library crates outside tests).
  - Never compare floating-point geometry with bare `==`; use named epsilon constants from `chip-math`.
- **Deterministic Persistence:** Ensure `.chip.toml` and `.post.toml` serialization uses deterministic ordering (`BTreeMap` / sorted slices) so `git diff` stays clean.
- **Verification Checklist (Streamlined Single-Pass Gate):**
  - `cargo fmt --all -- --check`
  - `cargo clippy --locked --workspace --all-targets -- -D warnings`
  - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
  - Deduplicated workspace & `chip-bdd` unit/meta/honesty-guard tests (avoids redundant unoptimized debug `in-process` BDD runs while preserving 100% test coverage):
    - `WGPU_BACKEND=vulkan cargo test --locked --workspace --exclude chip-bdd -- --test-threads=4`
    - `cargo test --locked -p chip-bdd --lib --test honesty_guards -- --test-threads=4`
    - `cargo test --locked -p chip-bdd --test behavior_scenarios -- all_discovered_feature_steps_are_bound all_feature_personas_are_defined no_runner_mechanic_tags_in_feature_files no_ambiguous_adjacent_contextual_ops`
  - Single-pass Seed-0 4-driver correctness + live LLVM coverage + telemetry (replaces separate debug 4-driver runs and duplicate seed-0 `bdd-report` runs; each LLVM-instrumented child process runs with `--jobs 1` + `RAYON_NUM_THREADS=1` across 4 concurrent isolated OS processes while enforcing `--fail-on-unsupported --fail-on-ignored --report-json`):
    - `python3 scripts/bdd_coverage.py --update-ledger` *(or omit `--update-ledger` for dry-run sweeps; requires `rustup component add llvm-tools`)*
    - `python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json`
  - Zero-duplicate-seed-0 multi-seed fuzzing (for phase-convergence or whenever code/behavior changed — runs ONLY seeds `1` and `2` at `bdd-report`'s default `4t / prefix-partitioned`, or pass `--total-seeds 3` directly to `scripts/bdd_coverage.py`):
    - `WGPU_BACKEND=vulkan cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --seed-offset 1 --seeds 2 --fail-on-unsupported --fail-on-ignored`
    - *(For quick interactive single-driver BDD checks during milestone development, run `WGPU_BACKEND=vulkan cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver <in-process|cli|gui|mcp|all> --fail-on-unsupported --fail-on-ignored`.)*
  - **Non-Code Version-Bump Release Gate (`scripts/check_release_diff.py`):** When cutting a pure version-bump release commit (`v0.<phase>.0`) immediately after a verified phase-convergence commit, run `python3 scripts/check_release_diff.py --base <verified-phase-commit>`:
    - If exit `0` (`NON_CODE_RELEASE_BUMP` — strictly workspace version lines in `Cargo.toml`/`crates/chip-bdd/Cargo.toml`/`Cargo.lock`, golden header comment version lines, Flatpak metainfo, and docs/specs/plans): run `cargo fmt`, both `cargo clippy` targets, `--exclude chip-bdd` workspace tests (incl. `cli_docs_parity` + `21/21` goldens), `chip-bdd` unit/meta/`honesty_guards`, both `cargo deny` targets, and single-pass `python3 scripts/bdd_coverage.py --update-ledger` (re-verifying seed `0` across all 4 drivers + refreshing `docs/bdd-coverage.json` at `v0.<phase>.0`), skipping the duplicate uninstrumented multi-seed sweep.
    - If exit `1` (`CODE_OR_BEHAVIOR_CHANGED`): run the full 3-seed sweep (`bdd_coverage.py --update-ledger` for seed `0` + `bdd-report --driver all --seed-offset 1 --seeds 2 --fail-on-unsupported --fail-on-ignored`).
  - Release progression telemetry, interactive BDD step graph, & Python test suite: run `python3 scripts/update_progression.py --update-html` (automatically refreshing `docs/progression.html` — including its live-computed Highlights, Engineering Health Scorecard, and Next-Phase Recommendations from git telemetry, `docs/bdd-coverage.json`, and `BACKLOG.md` — plus `docs/bdd-step-graph.html`), verify `python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger` (verifying step-stats parity, coverage invariants, and recommendations freshness), `python3 scripts/generate_bdd_step_graph.py --check`, `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`, and update `docs/progression-analysis.md`
  - `cargo deny check` and `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
  - Every new or modified toolpath strategy must include integration tests verified against `chip-sim`'s heightmap oracle asserting **zero `G0` rapid-into-stock collisions** and **zero target B-Rep gouges** beyond tolerance.
  - When capturing headless GUI screenshots via `xvfb-run` on Linux, always pass `WAYLAND_DISPLAY= WINIT_UNIX_BACKEND=x11 WGPU_BACKEND=vulkan timeout --foreground -k 5 <sec>s xvfb-run -a ... </dev/null` so `winit` renders strictly inside Xvfb without host Wayland windows or `SIGTTOU` hangs.
- **`chip-gui` (`egui`) UI Guardrails:**
  - **No Exotic Unicode Glyphs:** Bundled `egui` fonts lack symbols like `☑`, `☐`, `▾`, `▸`, `↳`, and `✓` (they render as tofu boxes). Always use procedural vector icons (`widgets::paint_icon` / `IconKind`) or plain ASCII (`[x]`, `[ ]`, `+`, `-`).
  - **Zero Frame-to-Frame Resize Creep & Dialog Opening Stability:**
    - Never pair `ui.horizontal_top` + `ui.add_space(gap)` against `available_width()` inside modals or panels (extra `item_spacing.x` causes runaway per-frame growth); set `ui.spacing_mut().item_spacing.x = gap` and bound inner column widths strictly below total width.
    - When creating or modifying **any dialog or modal** (`ModalShell` / `egui::Window`), explicitly bound its initial/maximum size (avoiding `available_width()` feedback loops with `ScrollArea`, `Grid`, `ComboBox`, or `TextEdit` inside auto-sized windows) and **add or run a multi-frame headless `egui` stability test** (e.g., 8–10 consecutive frames from open) asserting the dialog's outer rect width and height do not creep or expand as it opens (`<= 1.0 px` drift after layout settles).
