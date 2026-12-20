# ChipCutter Roadmap, Backlog, & Plans Instructions

This document defines the canonical structure, naming conventions, authoring rules, and migration procedure for ChipCutter's roadmap (`specs/10-roadmap.md`), backlog (`BACKLOG.md`), and per-phase implementation plans (`plans/`).

It is written for both **human contributors** and **AI coding/planning agents** so the roadmap stays concise and scannable while phase overviews, milestone plans, and backlog items remain well-organized and easy to navigate.

> [!IMPORTANT]
> **Non-Negotiable Rule — Keep the Roadmap Concise & All Links Valid:**
> `specs/10-roadmap.md` is a **high-level index** of phases—never dump per-milestone bullet logs or backlog items back into it. Detailed phase breakdowns belong in `plans/pXXX-.../000-overview.md`, detailed milestone plans belong beside them in the same phase directory, and unscheduled future ideas belong in the standalone backlog file (`BACKLOG.md`). Every link between the roadmap, phase overviews, milestone plans, and backlog must resolve cleanly.

---

## 1. Directory & File Layout

```text
ChipCutter/
├── BACKLOG.md                                 # Standalone unscheduled backlog (numbered categories & items)
├── specs/
│   └── 10-roadmap.md                          # Concise index of all phases (link + 2–3 sentence summary each)
└── plans/
    ├── p001-core-25d-step-engine/
    │   ├── 000-overview.md                    # Detailed phase overview & milestone summaries (formerly in 10-roadmap.md)
    │   ├── 001-step-import-viewer.md          # Milestone 1 plan
    │   ├── 002-facing-pocket-toolpaths.md     # Milestone 2 plan
    │   └── ...
    ├── ...
    ├── p030-unified-gui-widgets/
    │   └── 000-overview.md                    # Historical phase with overview only (no standalone milestone plan files)
    ├── ...
    ├── p037-workholding-and-workspace-polish/
    │   ├── 000-overview.md                    # Phase 37 overview & M141–M145 summaries
    │   ├── 141-workholding-core-geometry.md   # Legacy milestone M141 plan
    │   ├── 142-workholding-gui-cli-mcp.md     # Legacy milestone M142 plan
    │   └── ...
    └── p050-example-future-phase/             # New phases (Phase 38+): milestones restart at 001
        ├── 000-overview.md                    # Phase 50 overview (references p50-m1, p50-m2, ...)
        ├── 001-first-milestone.md             # Milestone p50-m1
        └── 002-second-milestone.md            # Milestone p50-m2
```

---

## 2. Naming & Content Conventions

### 2.1 Standalone Backlog (`BACKLOG.md`)
- Lives in its own file at `BACKLOG.md` in the repository root (separated out of `specs/10-roadmap.md`).
- Uses numbered categories and sub-items for readability, and is **renumbered whenever entries are removed**—so **do not reference backlog item numbers** (e.g., `Backlog X.Y`) in phase overviews, milestone plans, specs, or code comments.
- When scheduling a backlog item into a new phase, **move its entry directly from `BACKLOG.md` into the new phase's `000-overview.md`** (and renumber any remaining entries in `BACKLOG.md`). **Both file changes (`BACKLOG.md` and `plans/pXXX-<short-name>/000-overview.md`) must be recorded in the same commit** so an item is never duplicated or temporarily lost across commits.
- When an `@ignore` BDD scenario or planned scope item is deferred at phase completion (per `AGENTS.md` §1 and `specs/12-behavior-testing.md`), move the deferred capability back to `BACKLOG.md` in the same commit that removes/defers it from the phase overview.

### 2.2 Phase Subdirectories (`plans/pXXX-<short-name>/`)
- Every phase has its own subdirectory directly under `plans/`:
  - **Pattern:** `pXXX-<short-name-of-phase>`
  - **`pXXX`:** Literal lowercase `p` followed by the **3-digit zero-padded phase number** (`p001`, `p002`, ..., `p037`, `p038`, ...).
  - **`<short-name-of-phase>`:** A concise **3–4 word** lowercase `kebab-case` slug describing the phase's focus (e.g., `p037-workholding-and-workspace-polish`).
  - Keep slugs strictly lowercase ASCII `kebab-case` (`[a-z0-9-]`), concise (3–4 words), and free of redundant words like `phase` or `plan`.

### 2.3 Phase Overview File (`plans/pXXX-<short-name>/000-overview.md`)
- Every phase subdirectory **must** contain `000-overview.md` (which always sorts first ahead of `001-`..`999-` in directory listings).
- **Content:** Holds the detailed phase content previously stored under `## Phase N — ...` in `specs/10-roadmap.md`:
  - Legacy phases (Phases 1–37): `# Phase <N> — <Full Phase Title> (<Status> — M<start>–M<end>)`
  - New phases (Phase 38+): `# Phase <N> — <Full Phase Title> (<Status> — p<N>-m1–p<N>-m<K>)`
  - Phase goals, architectural highlights, and verification/release summary bullets.
  - Per-milestone sections **must** link directly to their sibling milestone plan files using clickable relative Markdown links (not bare backticked paths):
    - Legacy phases (Phases 1–37): ``### Milestone 141 — Workholding Core Geometry ([`141-workholding-core-geometry.md`](141-workholding-core-geometry.md))``
    - New phases (Phase 38+): ``### Milestone p50-m2 — Something ([`002-something.md`](002-something.md))``
  - For historical phases that did not have individual milestone plan files (specifically Phase 30, `M111–M115`), `000-overview.md` is the sole file in the phase directory.
- **Navigation link:** Include a compact top-of-file back-link to `[Roadmap](../../specs/10-roadmap.md)` and `[Backlog](../../BACKLOG.md)`.

### 2.4 Roadmap Index (`specs/10-roadmap.md`)
- Title: `# 10 — Implementation Roadmap`
- Opening line links to the standalone backlog (`../BACKLOG.md`) and `../plans/` directory.
- Contains an ordered list/sections of all phases (`Phase 1` through the active/latest phase). Each phase entry contains **only**:
  1. Phase number, title, status (`Completed`, `In Progress`, or `Planned`), milestone range (`M<start>–M<end>` for legacy Phases 1–37; `p<N>-m1–p<N>-m<K>` for Phase 38+), and a **direct relative link** to `../plans/pXXX-<short-name>/000-overview.md`.
  2. A **2–3 sentence summary** capturing what the phase delivered (or plans to deliver) and its user/architectural impact.
- **Target format per phase entry:**
  ```markdown
  ## [Phase 37 — Expanded Workholding Fixtures, Built-In Sample Persistence, & Desktop Workspace Polish](../plans/p037-workholding-and-workspace-polish/000-overview.md) *(Completed — M141–M145)*

  Added parametric V-blocks, the Inception Machines Low Profile Vise, machinist parallels, and 1-2-3 setup blocks with full collision-solid verification across GUI, CLI, and MCP. Shipped portable `builtin://` sample model persistence, automatic isometric camera reset/fit on project load, embedded JPEG gallery thumbnails, and a persistent bottom status bar with Start/Stop MCP control. Closed the phase with 190 BDD features (549/549 passing, 0 `@ignore`) and refreshed `CODEBASE_AUDIT_INSTRUCTIONS.md`.
  ```
- Keep `specs/10-roadmap.md` free of per-milestone bullet lists, implementation file paths, and unscheduled backlog items.

### 2.5 Milestone Plan Files (`plans/pXXX-<short-name>/NNN-<short-name>.md`)
- Each milestone plan lives inside the phase subdirectory in which that milestone is implemented.
- **Filename pattern:** `NNN-<short-name>.md`
  - **`NNN`:** Always a **3-digit zero-padded** milestone number (`001`, `002`, ..., `097`, ..., `145`).
  - **`<short-name>`:** A brief **2–3 word** lowercase `kebab-case` slug describing the milestone (e.g., `141-workholding-core-geometry.md`, `002-something.md`), omitting redundant `milestone-NN-plan` boilerplate.
- **Milestone numbering & in-text identifiers:**
  - **Legacy phases (Phases 1–37):** Preserve existing sequential milestone numbers `M1`–`M145` in text and zero-pad their filenames to 3 digits (`001-<short-name>.md` through `145-<short-name>.md`), keeping Phase 27 (`097`–`100`) and all other directories cleanly sorted.
  - **New phases (Phase 38+):** Restart milestone numbering at `1` for each phase.
    - **In text** (headings, roadmap/overview prose, commit messages, branches, worktrees): prefix the milestone number with the phase number as **`p<N>-m<M>`** (unpadded numbers, e.g., milestone 2 of Phase 50 is **`p50-m2`**; worktree/branch example `phase-50-m2` / `../ChipCutter-wt-p50-m2`).
    - **In filenames:** use the 3-digit zero-padded per-phase milestone number inside the phase directory (e.g., `plans/p050-<short-name>/002-something.md`).
- Milestone plan contents remain unchanged in scope (goals, design/invariants, crate/file ownership, BDD `@ignore` scenarios to untag, and verification commands).

### 2.6 Documentation & Code Referencing Hygiene (Permanent Rule)
- **No brittle numeric rule citations:** Never cite hardcoded behavior-testing rule numbers (such as `"Rule 4"` or `"Rules 1–9"`) in code comments, docstrings, plans, or specifications — rules may be consolidated or reorganized over time. Refer instead to *"the behavior testing rules (`behavior/RULES.md`)"* or use a descriptive phrase guiding the reader to the relevant principle (for example, *"the contract-stability rule"*, *"the single-target scenario rule"*, or *"the negative-assertion unit test requirement"*).
- **Descriptive domain names over opaque phase shorthand:** Use meaningful, self-explanatory domain names and descriptions in docs, specs, plans, and code comments rather than opaque `"Phase X style ..."` shorthand (for example, write *"cursor-based contextual composition"* or *"randomized scenario variables"* rather than *"Phase 40 style steps"*). Mentioning *"introduced in Phase X"* is fine when historical context genuinely helps the reader understand provenance, but the concept itself must always be named descriptively.

---

## 3. Ongoing Workflow for New Phases & Milestones

When planning or completing a new phase (Phase 38+):

1. **Create the phase directory:** `plans/pXXX-<short-name>/`.
2. **Move scheduled backlog entries & author `plans/pXXX-<short-name>/000-overview.md`:** Move any backlog entries being scheduled into this phase out of `BACKLOG.md` directly into `000-overview.md` (renumbering remaining entries in `BACKLOG.md`, without referencing backlog item numbers). Define the phase scope, milestone breakdown (`### Milestone p<N>-m<M> — ...`), links to sibling milestone files (`001-...md`, `002-...md`, ...), and phase exit criteria.
3. **Author milestone plans:** Add `plans/pXXX-<short-name>/001-<short-name>.md`, `002-<short-name>.md`, ... (restarting at `001` for each phase, referenced in text as `p<N>-m1`, `p<N>-m2`, ...).
4. **Update `specs/10-roadmap.md`:** Append a single phase entry with a link to `../plans/pXXX-<short-name>/000-overview.md`, status (`Planned` / `In Progress`), milestone range (`p<N>-m1–p<N>-m<K>`), and a 2–3 sentence summary.
5. **Commit planning baseline on `main`:** Commit `specs/10-roadmap.md`, `BACKLOG.md` (with moved entries removed/renumbered), `plans/pXXX-<short-name>/` (including `000-overview.md` receiving the moved entries), and incoming `@ignore` `.feature` scenarios in `behavior/` **together in the same commit** before branching `phase-<N>-<slug>` (per `AGENTS.md` §1).
6. **On phase completion:** Update `plans/pXXX-<short-name>/000-overview.md` and the phase's 2–3 sentence summary in `specs/10-roadmap.md` to `Completed`; if any scope/scenarios are deferred, move them back to `BACKLOG.md` in the same commit.

---

## 4. Migration Plan for Existing Files (Execute After Review)

Once these instructions are approved, migrate the existing repository files in a single clean, reviewable pass:

1. **Split out the backlog:**
   - Create `BACKLOG.md` in the repository root containing the current `## Backlog` section (categories `1`–`8`) verbatim from `specs/10-roadmap.md` with a `# ChipCutter Backlog` header and link back to `specs/10-roadmap.md`.
2. **Create all 37 phase subdirectories (`p001-...` through `p037-...`):**
   - For each phase `1`–`37` currently in `specs/10-roadmap.md`:
     - Create `plans/pXXX-<short-name>/000-overview.md` containing that phase's full existing content from `specs/10-roadmap.md`, converting each bare backticked milestone path ``(`plans/<nn>-milestone-<nn>-plan.md`)`` into a clickable relative Markdown link ``([`<NNN>-<short-name>.md`](<NNN>-<short-name>.md))``.
     - Move (`git mv`) each milestone file belonging to that phase from `plans/<nn>-milestone-<nn>-plan.md` to `plans/pXXX-<short-name>/<NNN>-<short-name>.md` (all 140 existing files map 1-to-1 to Phases 1–29 and 31–37; Phase 30 has `000-overview.md` only).
3. **Rewrite `specs/10-roadmap.md` as the concise phase index:**
   - Replace the full phase bodies and backlog with the compact list of Phases 1–37, each linking to `../plans/pXXX-<short-name>/000-overview.md` with an accurate 2–3 sentence summary, plus a header link to `../BACKLOG.md`.
4. **Update cross-repository references:**
   - `AGENTS.md`: Link `PLANNING.md` and `BACKLOG.md` in §1, update plan path conventions and commit workflow bullets, and update the `specs/10-roadmap.md` row in the Specification Map.
   - `CODEBASE_AUDIT_INSTRUCTIONS.md`: Update the historical exemption from `plans/*.md` to `plans/**/*.md` and note `BACKLOG.md`.
   - `specs/00-overview.md`: Update the Specification Index table (`10-roadmap.md`, `12-behavior-testing.md`, `13-mcp-automation.md`) and mention `BACKLOG.md`.
   - `specs/01-architecture.md`: Update the `plans/` tree comment and add `BACKLOG.md` / `PLANNING.md` if listed.
   - `specs/12-behavior-testing.md`: Update Backlog/Roadmap/Plans path references if needed.
   - `README.md`, `ARCHITECTURE.md`, `DEVELOPMENT.md`: Update stale `plans/` and `specs/` descriptions/links (and link `BACKLOG.md` where relevant).
   - Leave completed historical milestone plan bodies untouched (except moving/renaming the files themselves) to avoid churn across 140 archival documents.
5. **Verify the migration:**
   - Confirm zero flat `*-milestone-*-plan.md` files remain in `plans/`.
   - Confirm all 37 phase directories (`p001`–`p037`) exist, each has `000-overview.md`, and all 140 milestone plans are preserved (`git status` shows pure renames with no lost files).
   - Run a link-integrity check confirming every relative Markdown link in `specs/10-roadmap.md`, `BACKLOG.md`, `plans/p*/000-overview.md`, `AGENTS.md`, and `specs/00-overview.md` resolves to an existing file.
   - Confirm `BACKLOG.md` preserves every item from `1.1` through `8.1` without loss.
   - Run `cargo test --locked --workspace` (or relevant doc/parity checks) to confirm zero regressions.
