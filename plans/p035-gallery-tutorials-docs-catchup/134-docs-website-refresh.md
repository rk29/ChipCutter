# Milestone 134 Implementation Plan — Refresh Outdated Tutorials, Sample Docs, & Website Landing Page (Phases 30–34 Catch-Up)

## Goal

Eliminate every stale description, outdated count, and pre-Phase-30–34 UI/workflow instruction across existing tutorials, sample docs, the root `README.md`, and `docs/index.html`, and prepare repeatable progression-dashboard tooling for the post-Phase-35 update:
1. **Refresh Stale Tutorials & Sample Docs (Phases 30–34 Catch-Up):** Update all 11 affected existing tutorials plus `docs/samples/fixture-plate-dowel-flip.md` so every guide reflects the Phase 33 Global Tool Library (`13` materials, `Auto (Derived)`, `PresetMatchQuality`, `default.tools.toml`, live search), Phase 34 per-setup `Setup.model_transform` & `Setup.stock_transform`, Phase 32/34 rotary fixtures & off-axis rotary workflows, SMW `20 mm` `StaggeredCombined` default + opposite-end/opposite-side balanced 2-clamp placement, the `6-rule` verifier, and direct 1-click links to the new M132 samples and M133 tutorials.
2. **Synchronize Indexes, `README.md`, & `docs/index.html`:** Update `docs/tutorials/README.md`, `docs/samples/README.md`, `README.md`, and `docs/index.html` to exact counts (**`34` Sample Projects**, **`34` Illustrated Tutorials (`00`–`33`)**, **`13` built-in materials**, **`6-rule` crash/gouge/fixture verifier**, and Phase 32–35 capabilities).
3. **Repeatable Post-Release Progression Script Alignment (`scripts/update_progression.py`):** Building on the `v0.34.0` catch-up of `docs/progression.html` and `docs/progression-analysis.md`, ensure a repeatable, deterministic one-command script (`scripts/update_progression.py` — creating it if not already present or reusing/extending it) cleanly tracks the updated `34` samples / `34` tutorials counters and Phase 35 milestones so post-Phase-35 (`v0.35.0`) and every subsequent release follow `AGENTS.md` §1's **Post-Release Progression Update** rule in one command.

---

## Scope & Ownership

- **Existing Tutorials & Sample Docs Refreshed:**
  1. `docs/tutorials/00-getting-started.md` — Update Tool Library walkthrough to Phase 33 Global Tool Library (`All Tools` | `Preferred for <Machine>` | `My Custom Tools` in `default.tools.toml`), `13` built-in materials, `Auto (Derived)` virtual presets, live search, `6-rule` verifier (including Rule 6 `FixtureCollision`), and updated sample count (`34` samples).
  2. `docs/tutorials/15-machine-definitions-tool-sets.md` — Rewrite §1 & §3 for Phase 33 Global Tool Library semantics (machines designate *preferred starter tool sets* rather than isolating tools), canonical `material_id`, `Auto (Derived)` presets, live search, `"Makera Z1"` display name (`carvera-z1` / `makera-z1` alias), and non-generic machine sample pointers (`rotary-crankshaft-fixture`, `rotary-b-axis-fixture`, `aluminum-6063-deep-bore`, `multi-setup-oriented-stock`, `reach-measure-bosses`).
  3. `docs/tutorials/16-model-orientation-positioning.md` — Update for Phase 34 per-setup `Setup.model_transform` (Model Inspector project-level scale vs. Setup Inspector per-setup pose, 1-click **"Migrate Pose to Active Setup"** legacy helper), `Setup.stock_transform`, CLI `chipcutter setup set-model-pose` & `chipcutter setup set-stock --rot-*`, and add 1-click links to `--sample yup-stl-rescue` and [Tutorial 28](28-per-setup-orientation-oriented-stock.md).
  4. `docs/tutorials/23-physics-machinability-measurement.md` — Update from `11` → **`13` built-in materials** (adding `Epoxy / Tooling Board` and `Machinable Wax`), document `Auto (Derived)` presets, `PresetMatchQuality`, and the Phase 33 Machinability Advisor mismatch warning + 1-click fix, and link to `--sample aluminum-6063-deep-bore` & [Tutorial 30](30-global-tool-library-auto-presets.md).
  5. `docs/tutorials/25-in-viewport-measure-reach-heatmap.md` — Add prominent 1-click Quick Launch link to `--sample reach-measure-bosses` alongside the starter STEP assets.
  6. `docs/tutorials/26-aluminum-6063-helical-bore-safety.md` — Update material count (`13`), document `Auto (Derived)` presets & canonical `material_id` matching, and add prominent 1-click Quick Launch link to `--sample aluminum-6063-deep-bore` & cross-link to [Tutorial 30](30-global-tool-library-auto-presets.md).
  7. `docs/tutorials/27-modular-fixture-plates-dowel-flip.md` & `docs/samples/fixture-plate-dowel-flip.md` — Update `SMW Metric 20mm` default pattern from `Alternating Checkerboard` → **`Staggered Combined` (`+1/2` pitch X & Y where every slot accepts both M6 clamp bolts and Ø6 locating pin adapters)** (noting that `SMW Imperial 1/2"`, `SMW Imperial 1"`, and `SMW Micro 10mm` remain `Alternating Checkerboard`, and legacy `.chip.toml` files preserve explicit `hole_pattern` verbatim), and document Phase 34's **opposite-end / opposite-side balanced 2-clamp placement** (`u_a · u_b < -0.5`).
  8. `docs/tutorials/10-rotary-wrapping-surfacing.md`, `docs/tutorials/11-indexed-3plus1-milling.md`, `docs/tutorials/12-simultaneous-4axis-milling.md`, & `docs/tutorials/19-workholding-flip-jigs-soft-jaws.md` — Add concise callout boxes cross-referencing built-in `RotaryModule` (`CarveraAir4thAxis`, `MakeraZ14thAxis`, 3-jaw/4-jaw) and `FixturePlate` fixtures, Phase 32 box-stock & off-axis rotary hardening, `--sample rotary-crankshaft-fixture`, `--sample rotary-b-axis-fixture`, `--sample triple-helix-overhang`, and [Tutorial 29](29-off-axis-rotary-and-rotary-fixtures.md).
- **Indexes, Landing Page, & Root README Updated:**
  - `docs/tutorials/README.md` — Update intro sample count (`34`), `5-rule` → **`6-rule` crash/gouge/fixture gate**, curriculum range (`00`–`33`), Tutorial 15/16/23/25/26/27 summaries, and `--milestone` list in screenshot instructions.
  - `docs/samples/README.md` — Add all 7 new sample rows with thumbnails & launch flags (`34` documented samples total), refresh `fixture-plate-dowel-flip` summary (`Staggered Combined` + opposing clamps), and update footer tutorial link to `00`–`33`.
  - `README.md` — Synchronize top badge/links (`34 Samples`, `Tutorials (00–33)`), feature bullets (Phase 32–34 rotary safety/fixtures, Global Tool Library + 13 materials + `Auto (Derived)`, per-setup model & stock orientation/placement, SMW 20mm staggered grid), and documentation links.
  - `docs/index.html` — Update hero buttons & section copy (`Explore 34 Sample Projects`, `Read 34 Illustrated Tutorials`), add featured showcase cards for recent Phase 32–35 highlights (e.g., `rotary-crankshaft-fixture`, `rotary-b-axis-fixture`, `multi-setup-oriented-stock`, `fixture-plate-dowel-flip`), and verify Progression link.
- **Repeatable Progression Script (`scripts/`):**
  - `scripts/update_progression.py` (create if not already present from the `v0.34.0` catch-up, or reuse/extend so Phase 35's `34` samples, `34` tutorials, and `M132–M135` milestones regenerate cleanly in one command; final `docs/progression.html` & `docs/progression-analysis.md` refresh runs at the end of Phase 35 / post-`v0.35.0` release per `AGENTS.md` §1)
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Zero edits to `.rs`, `Cargo.toml`, or `.feature` files in this documentation milestone.
  - All local Markdown/HTML links resolve on disk; zero broken image references.

---

## Proposed Changes

### 1. Tutorial & Sample Doc Catch-Up Pass
- Systematically update each file listed in Scope above, auditing for stale terminology:
  - Replace `"5-rule"` → `"6-rule"` wherever referring to the post-workholding verifier (`Rule 6 FixtureCollision`).
  - Replace `"11 built-in"` / `"10 more"` workpiece materials → **`13` built-in** materials.
  - Replace `"per-machine tool library"` isolation phrasing in Tutorials `00` and `15` with the Phase 33 **Unified Global Tool Library + Machine Preferred Starter Sets** model.
  - Replace `"Makera Carvera Z1"` → `"Makera Z1"` (noting canonical ID `carvera-z1` and friendly alias `makera-z1`).
  - Update Tutorial `27` & `docs/samples/fixture-plate-dowel-flip.md` grid table and walkthrough for `SMW Metric 20mm` → **`Staggered Combined`** default and opposing 2-clamp placement.
  - Update Tutorial `16` to explain `Setup.model_transform` (per-setup rigid pose) vs. `ModelEntry.transform.scale` (project-level scale) and link to `--sample yup-stl-rescue` and Tutorial `28`.

### 2. Website Landing Page (`docs/index.html`) & Root `README.md`
- Fix the pre-existing `26` vs `27` drift in `docs/index.html` and bring every counter cleanly to **`34` Sample Projects** and **`34` Illustrated Tutorials (`00`–`33`)**.
- Ensure all Jekyll `{{ '...' | relative_url }}` paths and sample thumbnail references (`images/samples/<slug>/thumb.png`) match actual files on disk.

### 3. Repeatable Progression Update Tooling (`scripts/update_progression.py`)
- With `docs/progression.html` and `docs/progression-analysis.md` brought up to `v0.34.0` independently, verify (or add, if not yet checked in) a deterministic, repeatable `scripts/update_progression.py` tool that scans mainline Git history (`6441f7e..HEAD`) and regenerates `const DATA = {...};`, KPI counters (including dynamically derived sample/tutorial counts from `welcome_gallery.rs` / `docs/tutorials/`), crate breakdown, complexity/file-size tables, release log, and `docs/progression-analysis.md` cleanly in one command.
- Keep `docs/progression.html` and `docs/progression-analysis.md` ready for the final Phase 35 (`M135` / post-`v0.35.0` release) update per `AGENTS.md` §1 (**Post-Release Progression Update**).

---

## Verification Plan

1. **Stale-String Audit:**
   - Run targeted `grep` audits across `README.md`, `docs/index.html`, `docs/tutorials/*.md`, `docs/samples/*.md`, `docs/progression.html`, and `docs/progression-analysis.md` confirming:
     - Zero stale `"Makera Carvera Z1"` occurrences.
     - Zero stale `"26 Sample"`, `"27 Sample"`, `"27 Illustrated"`, or `"00–27"` index counters.
     - Zero stale `"5-rule"` verifier references in updated docs.
     - Zero stale `"Alternating Checkerboard"` claims for `SMW Metric 20mm`'s default pattern.
2. **Progression Script Dry-Run:**
   - Run `python3 scripts/update_progression.py --check` (or dry-run into a scratch path) confirming deterministic JSON extraction and schema validity for `docs/progression.html` & `docs/progression-analysis.md`.
3. **Link & Doc Parity Audit:**
   - Check all relative Markdown links across `README.md`, `docs/tutorials/`, and `docs/samples/` (verified fully by `docs_samples_parity` once M135 captures all new tutorial screenshots).
