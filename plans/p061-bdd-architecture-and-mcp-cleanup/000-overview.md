[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 61 — BDD Architecture Modernization, MCP Read-Only Removal, & `.feature` Contract Cleanup (Shipped — v0.61.0, p61-m1–p61-m4)

**Bottom Line:** Phase 61 completes the structural BDD harness modernization, MCP read-only mode removal, and isolated `.feature` contract cleanup sequenced cleanly after [Phase 60](../p060-audit-and-command-parity/000-overview.md) across four milestones (`p61-m1`–`p61-m4`). It splits all remaining `> 2,500` LOC integration tests and near-ceiling `chip-bdd` files, consolidates `91` duplicated BDD builders, retires `4` non-contextual `fn try_*` interceptors (`MAX_TOTAL_TRY_FNS: 6 -> 2`), decomposes `20` Tier 4 multiplexed `BddDriver` routers (`512` variants) into `workflows/`, splits `OpPassModifier` (`92` variants), remediates all `79` `GuiDriver` `When`-action direct `ProjectCommand` shortcuts behind a static guard, removes MCP read-only mode across all crates/docs/skills/specs/`README.md` and `4` exact `.feature` files (preserving `tool_mutates_project`, `ToolAnnotations::read_only_hint`, and all transport/sandbox security guards), and lands the isolated `.feature` contract-cleanup pass plus full 4-driver 3-seed / LLVM coverage verification.

All work stays within the existing 21-crate workspace with **zero new external Rust crates** and **zero breaking `.chip.toml` project-file schema changes**.

---

## Key Outcomes & Approved Scope

1. **Oversized File Splits, BDD Builder Consolidation, & `try_*` Retirement (`p61-m1` — Parallel Tracks `1A || 1B`, Zero `.feature` Diff):**
   - **Track 1A (`crates/chip-{project,stock,cam}/tests/` + headroom check):** Split all `3` integration test files `> 2,500` LOC (`project_integration.rs` `2,949`, `gpu_parity.rs` `2,881`, `strategies_invariants.rs` `2,660`) into focused submodules `< 1,200` LOC each, and verify every shipped production file maintains `>= 300` LOC headroom below `2,500`.
   - **Track 1B (`crates/chip-bdd/`):** Consolidate `91` duplicated local BDD builders into `crates/chip-bdd/src/builders/`, extract remaining shared CLI/MCP response helpers into `driver/json_dto_shared.rs`, clean `setup_sim.rs` cross-module peeks, retire `4` non-contextual `fn try_*` interceptors (`MAX_TOTAL_TRY_FNS: 6 -> 2`), and split `steps/gui/inspectors_modals/modals.rs` (`2,449` LOC) and `steps/cross_surface_parity.rs` (`2,366` LOC) below `1,200` LOC per file.
2. **`BddDriver` Tier 4 Workflow Decomposition, `OpPassModifier` Split, & `GuiDriver` Widget Fidelity (`p61-m2` — Zero `.feature` Diff):**
   - Lift multi-step orchestration out of the `20` Tier 4 multiplexed `BddDriver` routers (`512` variants across `74,242` driver LOC vs. `1,067` `workflows/` LOC) and non-wizard Tier 3 composites into cohesive domain modules under `crates/chip-bdd/src/workflows/` built over Tier 2 atomic primitives.
   - Split the `92`-variant `OpPassModifier` catch-all enum into cohesive domain pass-modifier enums and ratchet `honesty_guards/main.rs` ceilings.
   - Remediate all `79` `GuiDriver` `When`-action direct `ProjectCommand` shortcuts to drive real `egui` widgets/headless UI interactions while keeping the `25` legitimate `Given` precondition seeders isolated in `driver/gui/precondition_seeders.rs` behind a permanent static guard.
3. **Complete MCP Read-Only Mode Removal (`p61-m3` — `4` Exact `.feature` Files):**
   - Remove `allow_write`, `mcp_read_only`, `require_write_access`, `--allow-write`, GUI Settings `"Read-Only Mode"` checkbox, `McpBridgeState::read_only`, `SERVER_INSTRUCTIONS_READ_ONLY`, `tool_requires_write`, and read-only guard tests/docs/skills/specs/`README.md` across `chip-mcp`, `chip-cli`, `chip-gui`, and `chip-bdd`.
   - Replace `mcp_bridge/dispatch.rs:193` `tool_requires_write` with pure `chip_mcp::tool_mutates_project(tool_name, args)` so read actions of mixed tools (`project_models(list)`, `project_swap_machine(dry_run=true)`) never trigger spurious dirty-propagation or viewport re-sync.
   - Preserve standard MCP protocol `ToolAnnotations::read_only_hint`, all unrelated read-only domain concepts (built-in machine/post/tool presets, read-only `ProjectQuery`, `wgpu` storage buffers), all transport/sandbox security guards (loopback default, mandatory non-loopback Bearer token, `Host`/`Origin` validation, DoS/session caps, workspace path-traversal/zip-slip guards, GUI server stopped-by-default), and update strictly `4` `.feature` files (preserving path-traversal escape & stdio inspection scenarios).
4. **Isolated `.feature` Contract Cleanup & Phase 61 Convergence Gate (`p61-m4`):**
   - Land the user-approved `.feature` contract-cleanup pass in an isolated review commit: split all `41` multi-invariant `Then` steps (`2+` `" and "` clauses) and highest-density compound `When` steps (`190` total), and migrate `14` hardcoded physical-unit literals and `72` hardcoded `snake_case` CLI IDs to explicit randomized `$var` declarations.
   - Refresh progression, LLVM coverage, and step-graph dashboards and pass the streamlined single-pass 4-driver 3-seed convergence gate.

---

## Baseline (Post-Phase 60) vs. Phase 61 Verified Result

| Metric | Post-Phase 60 Baseline | Phase 61 Verified Result (`p61-m4`) |
| :--- | :--- | :--- |
| Files `> 2,500` LOC across all `src/` and `tests/` | `3` integration test files (`2,949`, `2,881`, `2,660`); `modals.rs` `2,449` (`51` headroom) | **`0` `.rs` files `> 2,500` LOC workspace-wide (max `.rs`: `2,455` LOC; max prod `.rs`: `2,201` LOC)** |
| Duplicated local BDD builder helpers | `91` local helpers + `10` non-harness GUI app/context sites | **Consolidated into `crates/chip-bdd/src/builders/` (`p61-m1-b`)** |
| `fn try_*` side-channel interceptors (`MAX_TOTAL_TRY_FNS`) | `6` (`4` non-contextual + `2` contextual sub-dispatch) | **`2` (`MAX_TOTAL_TRY_FNS == 2`, `19/19` `honesty_guards` at `0` allowlists)** |
| `BddDriver` Tier 4 routers & `GuiDriver` `When` shortcuts | `20` Tier 4 routers (`512` variants) / `79` `When` `ProjectCommand` shortcuts | **Decomposed into `workflows/` over Tier 2 primitives / `0` `GuiDriver` `When` shortcuts (`zero_gui_driver_when_project_command_shortcuts` PASS)** |
| `OpPassModifier` catch-all enum variants | `92` variants (frozen legacy ceiling) | **Split into cohesive domain pass-modifier enums (`<= 25` variants each, ratcheted)** |
| MCP read-only mode (`allow_write` / `mcp_read_only`) | Active across `4` crates + `4` `.feature` files | **Removed completely (`tool_mutates_project`, `read_only_hint`, & all transport/sandbox security guards preserved)** |
| `.feature` multi-invariant `Then`, compound `When`, & hardcoded literals/IDs | `41` multi-invariant `Then` (`43` total `2+` `" and "`); `24` high-density `2+` `" and "` `When`; `14` literals + `65` arbitrary `snake_case` CLI IDs | **`0` multi-invariant `Then` (`43 -> 0`), `0` high-density `2+` `" and "` `When` (`24 -> 0`), `0` audited non-tolerance literals (`14 -> 0`), `0` arbitrary `snake_case` CLI IDs (`65 -> 0`) in isolated Commit `9537da63`** |
| Active BDD Catalog & 4-Driver × 3-Seed Parity | `1,653` scenarios / `4,779` per seed (`14,337` over 3 seeds) | **`1,651` Active scenarios (`691` outline rows, `166` `.feature` files) / `4,772/4,772` per seed (`14,316/14,316` over 3 seeds; `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`, `0` unused bindings/variants)** |
| Command Architecture Burndown (4 surfaces) | `0 / 0 / 0 / 0` direct sites (`100.0%`) | **`0 / 0 / 0 / 0` direct sites (`1,400` cmd-routed = `100.0%`, `command_encapsulation_guard` PASS)** |
| Live 4-Backend LLVM Coverage (`Core 18` / `All 20`) | `Core 18: 80.01%` L / `60.44%` B; `All 20: 80.09%` L / `60.31%` B (`14/20 >= 80%`) | **`Core 18: 80.24%` L (`+0.23 pp`) / `60.62%` B (`+0.18 pp`); `All 20: 80.30%` L (`+0.21 pp`) / `60.49%` B (`+0.18 pp`); `16/20 >= 80.0%` (`5/5` exact proofs)** |
| Static Guards, `fmt`, dual `clippy`, dual `deny` | `100%` passing; `0` warnings; `0` advisories | **`100%` passing; `0` warnings; `0` advisories; `0` new external crates** |

---

## Execution DAG & Disjoint Ownership Matrix

```text
main (Post-Phase 60 baseline — all domain renames from p60-m5 already landed)
 │
 ├── Wave 1 (2 Disjoint Parallel Tracks — File Splits & BDD Builder/try_* Hygiene, Zero .feature Diff):
 │    ├── Track 1A (Int/Shipped Splits): crates/chip-project/tests/project_integration*,
 │    │                                  crates/chip-stock/tests/gpu_parity*,
 │    │                                  crates/chip-cam/tests/strategies_invariants*,
 │    │                                  and any shipped file > 2,200 LOC
 │    └── Track 1B (BDD Hygiene):        crates/chip-bdd/src/{builders/,driver/json_dto_shared.rs,
 │                                       steps/simulation/setup_sim.rs,steps/gui/inspectors_modals/modals*,
 │                                       steps/cross_surface_parity*,steps/cam_boundaries/,steps/fixture_plate.rs,
 │                                       steps/setups/}, crates/chip-bdd/tests/honesty_guards/main.rs
 │
 ├── Wave 2 (Sequential — Tier 4 Driver Workflows, OpPassModifier Split, & GuiDriver Widget Fidelity, Zero .feature Diff):
 │    └── p61-m2  crates/chip-bdd/src/{workflows/,driver/,steps/params/,steps/},
 │                crates/chip-bdd/tests/honesty_guards/, crates/chip-gui/src/app/headless_api/ (widget hooks if needed)
 │
 ├── Wave 3 (Sequential — Complete MCP Read-Only Mode Removal, Strictly 4 .feature Files):
 │    └── p61-m3  crates/chip-mcp/, crates/chip-cli/src/commands/mcp.rs, crates/chip-cli/tests/mcp_cli_smoke.rs,
 │                crates/chip-gui/src/{prefs.rs,panels/settings.rs,app/modals.rs,app/mcp_bridge/},
 │                crates/chip-bdd/, docs/, skills/, specs/, README.md,
 │                and strictly 4 .feature files under behavior/{automation,gui}/
 │
 └── Wave 4 (Sequential — Isolated .feature Contract Cleanup & Phase 61 Convergence Gate):
      └── p61-m4  behavior/**/*.feature (isolated contract-cleanup commit), crates/chip-bdd/src/steps/,
                  docs/{bdd-coverage.json,progression.html,progression-analysis.md,bdd-step-graph.html},
                  specs/{10,12,13}
```

| Milestone | Wave | Parallelism | Branch / Worktree | Primary Owned Scope | `.feature` Edits |
| :--- | :---: | :--- | :--- | :--- | :---: |
| `p61-m1` | 1 | `1A \|\| 1B` | `phase-61-m1-{a,b}` / `../ChipCutter-wt-p61-m1-{a,b}` | `1A`: `3` integration test splits (`> 2,500` LOC); `1B`: `chip-bdd` builders, `setup_sim.rs`, `try_*` (`6 -> 2`), `modals.rs` & `cross_surface_parity.rs` splits | `0` |
| `p61-m2` | 2 | Sequential | `phase-61-m2` / `../ChipCutter-wt-p61-m2` | `BddDriver` Tier 4 -> `workflows/`, `OpPassModifier` split, `79` `GuiDriver` `When`-action widget remediation | `0` |
| `p61-m3` | 3 | Sequential | `phase-61-m3` / `../ChipCutter-wt-p61-m3` | Complete MCP read-only mode removal + `tool_mutates_project` + security-preservation verification | `4` exact files |
| `p61-m4` | 4 | Sequential | `phase-61-m4` / `../ChipCutter-wt-p61-m4` | Isolated `.feature` contract cleanup (`41` `Then`, compound `When`, `14` literals + `72` CLI IDs -> `$var`) + full Phase 61 convergence gate | Isolated cleanup |

---

## Milestones

### Milestone p61-m1 — Oversized File Splits, BDD Builder Consolidation, & `try_*` Retirement ([`001-builders-hygiene-and-splits.md`](001-builders-hygiene-and-splits.md))
- Execute two disjoint parallel tracks: `1A` splits the `3` integration test files `> 2,500` LOC (and any shipped file near headroom); `1B` consolidates `91` duplicated BDD builders into `builders/`, cleans `setup_sim.rs`, retires `4` non-contextual `fn try_*` interceptors (`MAX_TOTAL_TRY_FNS: 6 -> 2`), deduplicates remaining CLI/MCP `json_dto_shared.rs`, and splits `modals.rs` (`2,449` LOC) & `cross_surface_parity.rs` (`2,366` LOC).

### Milestone p61-m2 — `BddDriver` Tier 4 Workflow Decomposition, `OpPassModifier` Split, & `GuiDriver` Widget Fidelity ([`002-driver-workflows-and-gui-widgets.md`](002-driver-workflows-and-gui-widgets.md))
- Lift `20` Tier 4 multiplexed `BddDriver` routers (`512` variants) and non-wizard Tier 3 composites into `crates/chip-bdd/src/workflows/` over Tier 2 atomic primitives, split `OpPassModifier` (`92` variants) into cohesive per-domain pass-modifier enums, and remediate all `79` `GuiDriver` `When`-action direct `ProjectCommand` shortcuts while isolating the `25` legitimate `Given` precondition seeders behind a permanent static guard.

### Milestone p61-m3 — Complete MCP Read-Only Mode Removal ([`003-remove-mcp-readonly-mode.md`](003-remove-mcp-readonly-mode.md))
- Remove MCP read-only mode (`allow_write`, `mcp_read_only`, `require_write_access`, `--allow-write`, GUI Settings `"Read-Only Mode"`, `SERVER_INSTRUCTIONS_READ_ONLY`, `tool_requires_write`) across `chip-mcp`, `chip-cli`, `chip-gui`, `chip-bdd`, docs, skills, specs, `README.md`, and strictly `4` `.feature` files, introducing pure `tool_mutates_project(tool_name, args)` in `mcp_bridge/dispatch.rs` while preserving `ToolAnnotations::read_only_hint`, built-in read-only presets, `ProjectQuery`, and every transport/sandbox security guard.

### Milestone p61-m4 — Isolated `.feature` Contract Cleanup & Convergence Gate ([`004-feature-cleanup-and-convergence.md`](004-feature-cleanup-and-convergence.md))
- Land the isolated `.feature` contract-cleanup commit (`41` multi-invariant `Then`, highest-density compound `When` splits, `14` physical-unit literals + `72` `snake_case` CLI IDs -> `$var`), refresh progression/coverage/step-graph dashboards, and pass the streamlined single-pass 4-driver 3-seed convergence gate.

---

## Phase Exit Criteria

- [x] All `3` integration test files `> 2,500` LOC and `chip-bdd` files near headroom (`modals.rs`, `cross_surface_parity.rs`) are split below `2,000` LOC (`0` `.rs` files `> 2,500` LOC across all `src/` and `tests/`); `91` duplicated BDD builders are consolidated into `builders/`; `setup_sim.rs` peeks are removed; `MAX_TOTAL_TRY_FNS` ratchets `6 -> 2` (`p61-m1`).
- [x] `BddDriver` Tier 4 routers (`20` routers / `512` variants) and non-wizard Tier 3 composites are decomposed into `workflows/` over Tier 2 primitives, `OpPassModifier` (`92` variants) is split into cohesive per-domain enums, and all `79` `GuiDriver` `When`-action direct `ProjectCommand` shortcuts are replaced with real widget/UI driving (guard-locked, `25` `Given` seeders isolated) (`p61-m2`).
- [x] MCP read-only mode is completely removed across all crates, docs, skills, specs, `README.md`, and strictly `4` `.feature` files; `tool_mutates_project` preserves read-action dirty-skip fidelity; `ToolAnnotations::read_only_hint`, built-in read-only profiles, `ProjectQuery`, and all transport/sandbox security guards remain intact and tested (`p61-m3`).
- [x] Isolated `.feature` contract cleanup (`43 -> 0` multi-invariant `Then`, `24 -> 0` high-density compound `When`, `14 -> 0` non-tolerance physical-unit literals, `65 -> 0` arbitrary `snake_case` CLI IDs) passes across all 4 drivers (`CHIP_BDD_SEEDS=3`, `4,772/4,772` per seed = `14,316/14,316`, `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`, `19/19` `honesty_guards` at `0` allowlists, `command_encapsulation_guard` at `0 / 0 / 0 / 0`, `Core 18: 80.24%` L / `60.62%` B and `All 20: 80.30%` L / `60.49%` B LLVM coverage with `16/20 >= 80.0%` and `5/5` exact proofs, `0` files `> 2,500` LOC, `0` new external crates, synchronized dashboards and specs) (`p61-m4`).
