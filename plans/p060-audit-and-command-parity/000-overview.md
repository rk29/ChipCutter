[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 60 — Post-Encapsulation Codebase Audit, Cross-Surface Parity, & Command Completeness (Shipped — v0.60.0, p60-m1–p60-m5)

**Bottom Line:** Phase 60 resolves all correctness, schema-drift, dependency-boundary, command-completeness, machine/library-command, and release-history naming findings from the post-`v0.59.0` codebase audit across five milestones (`p60-m1`–`p60-m5`) with **zero edits to pre-existing `.feature` files**. It unifies JSON reporting onto canonical DTOs in `crates/chip-project/src/reports/`, closes every audited cross-surface bug and default divergence (including the Desktop GUI `Export All Setups…` simulation safety gate), adds the `1` missing MCP fixture-update action and `18` missing CLI commands, elevates Machine Setup / Global Tool & Profile Libraries into first-class command-driven entities with load-time drift detection and explicit re-sync prompts, eliminates release-history naming across shipped crates and `chip-bdd`, and closes with full 4-driver 3-seed and LLVM coverage verification.

All work stays within the existing 21-crate workspace with **zero new external Rust crates** and **zero breaking `.chip.toml` project-file schema changes**. Follow-up `chip-bdd` architecture cleanup (file splits, builder consolidation, Tier 4 `BddDriver` decomposition, `GuiDriver` `When`-shortcut remediation, MCP read-only mode removal, and isolated `.feature` contract cleanup) is scheduled cleanly in [Phase 61](../p061-bdd-architecture-and-mcp-cleanup/000-overview.md).

---

## Key Outcomes & Approved Scope

1. **Guards, Dead Code, & Dependency Boundaries (`p60-m1`):**
   - Ratchet `ALLOWED_PANEL_RAW_COLOR_MODULES["panels/tool_library/geometry_editor"]` (`11 -> 8`), delete `23` zero-caller `#[allow(dead_code)]` `pub(crate)` helpers in `chip-project` (adding them to `DELETED_IDENTIFIERS`), delete `2` zero-caller `BddDriver` methods (`mutate_keepout_and_plate_hardware`, `mcp_http_expire_and_followup`), and fix `4` GUI MCP bridge housekeeping defects (`schema.rs` doc `7 -> 9`, dead `"cad_reload"`, missing `"machines_manage"`/`"posts_manage"` refresh, `"verify_gcode"` moved to `120 s` `HEAVY_UI_TIMEOUT`).
   - Enforce `AGENTS.md` §2 dependency boundaries: move `PostProfile::to_kinematics_spec` (`chip-post/src/profile.rs:442-456`) to `chip-project/src/pipeline.rs:85` (`kinematics_for_post_profile`) and remove `chip-machines` from `crates/chip-post/Cargo.toml:13`; extract the `7` pure parametric STEP builders from `chip-bdd` into `crates/chip-fixtures/src/step/parametric.rs` and remove `monstertruck-io`/`monstertruck-modeling` from `crates/chip-bdd/Cargo.toml:39-40`; update `AGENTS.md` §2 and `CODEBASE_AUDIT_INSTRUCTIONS.md` (`20 -> 21` crates with `chip-gcode` and `chip-fixtures` synthetic STEP fixture role).
2. **Canonical Report DTOs & Domain Helpers (`p60-m2` — Breaking Unification):**
   - Introduce canonical `Serialize + Deserialize` report DTOs under `crates/chip-project/src/reports/` (`GenerateReportJson` / `GenerateOpSummaryJson` / `GenerateErrorJson`, `ClExportBundle` / `ClExportSetup` / `ClExportOperation`, `BuildSummaryJson` / `BuildFileSummaryJson`, `AdvisorFixReportJson` / `AppliedFixRecordJson`, `VerifyGcodeReportJson`, `ProjectSimReportJson` / `SetupSimReportJson`) emitted identically across CLI, Standalone MCP, and Embedded GUI MCP.
   - Standardize on `ToolpathSummaryReport`'s `*_move_count` + `total_est_time_sec` convention, structured `GenerateErrorJson`, `ClExportBundle` metadata (`setups`, `setup_name`, `op_name`, `op_kind`, `"{setup_id}/{op_id}"` keys), `BuildSummaryJson` single `byte_count` (dropping duplicate `byte_len`) with `simulation`/`setup_name`/`post_profile_id`/`output_dir`/`file_count`, `AdvisorFixReportJson` (`finding_title`/`fix_label`/`finding_severity`/`setup_name`/`op_name`), and `ActiveSimBackendInfo.adapter_name`.
   - Add canonical `BackplotReport` tally helpers in `chip-project/src/backplot.rs`, `SimDiagnosticCounts::colliding_fixture_ids` in `chip-sim`, `ProjectMachinabilityReport::{filter, recompute_counts}` in `chip-project`, `OperationMachinabilityReport::warning_or_critical_count` in `chip-cam`, and `ProjectCommand::update_project_properties()` in `chip-project/src/commands/mod.rs`.
3. **Cross-Surface Parity, Canonical Defaults, Safety Gate, & Command Completeness (`p60-m3` — Parallel Tracks `3A || 3B || 3C`):**
   - **MCP (`3A`):** Run `simulate_all_setups_with_parts` `TriDexel` carryover chain in `build_gcode` when any setup has `carryover_from_setup_id`, default backend `Auto`, emit custom-post provenance warnings, fix `ImportedModel` default clearance `2.0 mm -> 1.0 mm` via `FixtureBody::default_imported_model`, add `action: "update"` (`ProjectCommand::UpdateFixture`) to existing `workholding_add` (preserving `56` core / `65` GUI tools), add `setup`/`op` filters to `advisor_check`, and emit canonical `reports::*` DTOs.
   - **CLI (`3B`):** Align `advisor fix --op` to MCP (`let apply_non_critical = args.all;`), derive fixture defaults from `FixtureBody::default_*`, standardize `Auto` simulation backend default across `simulate`/`build`/`verify-gcode`, emit canonical `reports::*` DTOs, add all `18` missing CLI commands (boxed `Args` + `#[inline(never)]` preserving `size_of::<Cli>() <= 64` and `size_of::<Commands>() <= 32`), and regenerate `docs/cli-reference.{md,html}` + `skills/chipcutter-cli/references/`.
   - **GUI (`3C`):** Align Embedded GUI MCP `simulate` (`all_setups=false`) onto `SimulationMetricsReport` + `ProjectSimReportJson` forwarding all verification flags and parsing via `from_str_loose`, fix GUI backplot `sim_error` under-count and `Validate Project Invariants` menu, route multi-setup rollups via `SimulationMetricsReport::build_multi_setup_summary` and `chip_stock::stock_kind_slug`, implement the approved pre-export simulation safety gate on Desktop GUI `Export All Setups…` (`gcode_preview.rs:515-532,777-835`) matching single-setup `Export G-Code…`, clean up GUI bulk-replace fallbacks (`ReplaceSetupPartPlacements` retired, `ReplaceSetupFixtures` draft-diff replaced with `UpdateFixture` loop, `SetOperationBottomHeightWcs` deduplicated, `browser/mod.rs:718` no-op removed), and consolidate GUI command-construction fan-out helpers.
4. **Machine Setup / Global Library Commands, Load-Time Drift Prompt, & Incoming Parity Scenarios (`p60-m4`):**
   - Elevate **machine setup** (user/global tool library in `chip-tools`, user machine profiles in `chip-machines`, and user post profiles in `chip-post`) into its own command-driven entity (`ToolLibraryCommand`/`ToolLibrarySession`, `MachineLibraryCommand`/`MachineLibrarySession`, `PostProfileCommand`/`PostProfileSession`), replacing direct mutations across GUI (`app.global_tools`, `user_global_tools`, `MachineManager`, `PostProfileInspector`), CLI (`ToolStore::Global`, `commands/{machines,posts}.rs`), and MCP (`executor/tools_profiles.rs`) with uniform built-in read-only enforcement, validation, and atomic persistence.
   - Preserve project-local copy semantics (`ProjectCommand::SyncProjectTools` retained strictly for explicit copy/re-sync) and add pure load-time drift detection `detect_machine_library_drift(project, global_tools, active_machine)` in `chip-project`:
     - **Desktop GUI (`app/loader/mod.rs`):** On project open when loaded project values differ from the current machine/global setup, present a `ModalShell` confirmation dialog listing changed tools and machine fields with explicit **`Re-Sync from Machine Setup`** (atomic Undo + dependency dirtying) vs. **`Keep Project Values`** actions.
     - **CLI & MCP:** Never silently overwrite loaded project values; surface drift explicitly on inspection/validation and keep re-sync opt-in.
   - Wire and untag new 4-driver BDD scenarios strictly in **new** `.feature` files (zero edits to pre-existing `.feature` files) covering all `18` new CLI commands, MCP `UpdateFixture`, MCP `build_gcode` carryover, CLI `advisor fix --op`, unified DTOs, Desktop GUI `Export All Setups…` safety gate, and Machine Library commands + load-time re-sync/retain prompt, backed by deterministic negative-assertion unit tests.
5. **Global Release-History Domain Renaming & Phase 60 Convergence Gate (`p60-m5`):**
   - Rename all shipped-crate and `chip-bdd` release-history filenames, symbols, param enums (`5x` wizard/fixture dedup), `35` root negative-test files (`src/negative_tests/`), `22` integration test files, and `245` stale `Scenario N` comments with zero edits to pre-existing `.feature` files.
   - Refresh progression, LLVM coverage, and step-graph dashboards and pass the full single-pass 4-driver 3-seed convergence gate.

---

## Verified Baseline (`4eee8e11` / `v0.59.0+2`) vs. Phase 60 Target

| Metric | Baseline (`4eee8e11`) | Phase 60 Target (`p60-m5`) |
| :--- | :--- | :--- |
| Cross-surface correctness & default bugs | `10` audited defects (carryover, GUI MCP `simulate`, `sim_error`, menu validate, `advisor fix`, `ImportedModel` `2.0 mm`, `cli/json_dto`, etc.) | **`0` audited defects** |
| Canonical report JSON DTOs (`chip-project/src/reports/`) | Ad-hoc per-surface structs (`generate`, CL bundle, `build_summary`, `advisor_fix`, `verify_gcode`, `simulate`) | **Single canonical `Serialize + Deserialize` DTO suite across CLI, MCP, GUI MCP, & BDD** |
| Command parity gaps (MCP / CLI) | `1` MCP (`UpdateFixture`) / `18` CLI commands | **`0` MCP (`56` core / `65` GUI locked) / `0` CLI (`+18` commands; `Cli <= 64 B`, `Commands <= 32 B`)** |
| Desktop GUI `Export All Setups…` safety gate | No pre-export simulation safety check | **Matches single-setup `Export G-Code…` (blocks critical errors / warns unverified with override modal)** |
| Machine / Global Library mutation architecture | Direct front-end mutations across GUI/CLI/MCP; silent drift on project load | **Typed library commands (`ToolLibraryCommand`, `MachineLibraryCommand`, `PostProfileCommand`) + load-time drift detection & GUI `Re-Sync` / `Keep` modal** |
| `AGENTS.md` §2 dependency-boundary drift | `chip-post -> chip-machines`; `chip-bdd -> monstertruck-*`; `20`-crate stale docs | **`0` boundary violations (`chip-post` clean; `chip-bdd` via `chip-fixtures`; `21`-crate docs)** |
| Dead `#[allow(dead_code)]` helpers (`chip-project` / `BddDriver`) | `23` zero-caller helpers / `2` dead `BddDriver` methods | **`0` zero-caller helpers (`DELETED_IDENTIFIERS` locked) / `0` dead `BddDriver` methods** |
| `ui_hygiene_guards` `geometry_editor` raw-color cap | `11` cap (`8` live, `3` slack) | **`8` cap (`0` slack)** |
| Release-history naming leakage (shipped / `chip-bdd`) | `1` file + `2` pub fns + `26` inline tests + `101` comments + `22` int tests / `229` files + `751` defs + `245` comments | **`0` shipped leakage; `0` phase/remediation filenames or `BddWorld.pNN` state in `chip-bdd`** |
| Pre-existing `.feature` file edits | `162` pre-existing `.feature` files | **`0` edits to pre-existing `.feature` files** (new scenarios strictly in new `.feature` files) |
| Command Architecture Burndown (4 surfaces) | `0 / 0 / 0 / 0` direct sites (`100.0%`) | **`0 / 0 / 0 / 0` direct sites (`100.0%`, `6/6` `command_encapsulation_guard` PASS)** |
| Live 4-Backend LLVM Coverage (`Core 18` / `All 20`) | `80.09%` L / `60.54%` B (`All 20`: `80.15%` L / `60.40%` B) | **`>= 80.0%` L / `>= 60.0%` B across `Core 18` & `All 20` (`5/5` exact proofs)** |
| Static Guards, `fmt`, dual `clippy`, dual `deny` | `49/49` guards passing; `0` warnings; `0` advisories | **`100%` passing; `0` warnings; `0` advisories; `0` new external crates** |

---

## Execution DAG & Disjoint Ownership Matrix

```text
main (4eee8e11 / Phase 60 planning baseline — plans/p060-audit-and-command-parity/ + plans/p061-bdd-architecture-and-mcp-cleanup/ + specs/10-roadmap.md)
 │
 ├── Wave 1 (Sequential — Guards, Dead Code, & Dependency Boundaries):
 │    └── p60-m1  crates/chip-gui/tests/ui_hygiene_guards.rs, crates/chip-gui/src/app/mcp_bridge/{schema,dispatch,server}.rs,
 │                crates/chip-project/{src/,tests/command_encapsulation_guard.rs}, crates/chip-post/,
 │                crates/chip-fixtures/src/step/, crates/chip-bdd/{Cargo.toml,src/driver/,src/builders/},
 │                AGENTS.md, CODEBASE_AUDIT_INSTRUCTIONS.md
 │
 ├── Wave 2 (Sequential — Canonical Report DTOs & Domain Helpers):
 │    └── p60-m2  crates/chip-project/src/{reports/,backplot.rs,validation.rs,commands/mod.rs},
 │                crates/chip-sim/src/verifier.rs, crates/chip-cam/src/{machinability_advisor.rs,workholding/model.rs}
 │
 ├── Wave 3 (3 Disjoint Parallel Tracks -> Post-Merge BDD DTO Sync):
 │    ├── Track 3A (MCP):  crates/chip-mcp/ ONLY
 │    ├── Track 3B (CLI):  crates/chip-cli/, docs/cli-reference.{md,html}, skills/chipcutter-cli/ ONLY
 │    ├── Track 3C (GUI):  crates/chip-gui/ ONLY
 │    └── Integration sync (on phase branch after 3A+3B+3C merge): crates/chip-bdd/src/driver/{cli,mcp}/json_dto.rs
 │        + 18 canonical-helper bypass sites across chip-bdd / chip-project tests / chip-cam tests
 │
 ├── Wave 4 (Sequential — Machine/Global Library Commands, Load-Time Drift Prompt, & New Parity Scenarios):
 │    └── p60-m4  crates/chip-tools/src/, crates/chip-machines/src/, crates/chip-post/src/,
 │                crates/chip-project/src/library_drift.rs, crates/chip-gui/src/{app/,panels/{tool_library,machine_manager}*},
 │                crates/chip-cli/src/commands/{tools/,machines.rs,posts.rs,inspect.rs,validate_sim_build.rs},
 │                crates/chip-mcp/src/executor/tools_profiles.rs,
 │                new behavior/**/*.feature files (0 edits to pre-existing .feature files) + chip-bdd bindings/negative tests
 │
 └── Wave 5 (Sequential — Global Domain Renaming & Phase 60 Convergence Gate):
      └── p60-m5  Shipped crates + 22 integration test files + crates/chip-bdd/src/ domain renames (0 .feature edits),
                  docs/{bdd-coverage.json,progression.html,progression-analysis.md,bdd-step-graph.html},
                  specs/{01,06,09,10,12,13}, full 4-driver 3-seed + LLVM coverage gate
```

| Milestone | Wave | Parallelism | Branch / Worktree | Primary Owned Scope | Pre-Existing `.feature` Edits |
| :--- | :---: | :--- | :--- | :--- | :---: |
| `p60-m1` | 1 | Sequential | `phase-60-m1` / `../ChipCutter-wt-p60-m1` | Guards, dead code, GUI MCP bridge hygiene, `chip-post`/`chip-bdd` dependency boundaries, `AGENTS.md` | `0` |
| `p60-m2` | 2 | Sequential | `phase-60-m2` / `../ChipCutter-wt-p60-m2` | `chip-project/src/reports/`, `backplot.rs`, `validation.rs`, `commands/mod.rs`, `chip-sim`, `chip-cam` helpers | `0` |
| `p60-m3` | 3 | `3A \|\| 3B \|\| 3C` then sync | `phase-60-m3-{a,b,c}` / `../ChipCutter-wt-p60-m3-{a,b,c}` | `3A`: `chip-mcp`; `3B`: `chip-cli` + docs/skills; `3C`: `chip-gui` (+ `Export All Setups…` gate); sync: `chip-bdd` DTOs + bypasses | `0` |
| `p60-m4` | 4 | Sequential | `phase-60-m4` / `../ChipCutter-wt-p60-m4` | Machine/Global Library commands (`chip-tools`, `chip-machines`, `chip-post`), drift detection + GUI `ModalShell` prompt, new Phase 60 parity `.feature` files | `0` *(new files only)* |
| `p60-m5` | 5 | Sequential | `phase-60-m5` / `../ChipCutter-wt-p60-m5` | Global release-history domain renaming across shipped crates, `22` int tests, and `chip-bdd/src/` + full Phase 60 convergence gate | `0` |

---

## Milestones

### Milestone p60-m1 — Static Guard Ratchets, Dead-Code Deletion, & Dependency Boundaries ([`001-guards-dead-code-deps.md`](001-guards-dead-code-deps.md))
- Ratchet `ui_hygiene_guards` (`geometry_editor` `11 -> 8`), delete `23` zero-caller `chip-project` legacy helpers (`DELETED_IDENTIFIERS`) and `2` dead `BddDriver` methods, fix `4` GUI MCP bridge hygiene defects, sever `chip-post -> chip-machines` and `chip-bdd -> monstertruck-*` (moving `7` STEP builders to `chip-fixtures/src/step/parametric.rs`), and update `AGENTS.md` §2 & `CODEBASE_AUDIT_INSTRUCTIONS.md` to `21` crates.

### Milestone p60-m2 — Canonical Report DTOs & Domain Helpers ([`002-canonical-dtos-and-helpers.md`](002-canonical-dtos-and-helpers.md))
- Create canonical `Serialize + Deserialize` DTOs in `crates/chip-project/src/reports/` (`GenerateReportJson`, `ClExportBundle`, `BuildSummaryJson`, `AdvisorFixReportJson`, `VerifyGcodeReportJson`, `ProjectSimReportJson`), add canonical `BackplotReport` tally helpers, `SimDiagnosticCounts::colliding_fixture_ids`, `ProjectMachinabilityReport::{filter, recompute_counts}`, `OperationMachinabilityReport::warning_or_critical_count`, `ProjectCommand::update_project_properties()`, and document desktop-lifecycle-only commands.

### Milestone p60-m3 — Cross-Surface Parity, Canonical Defaults, & Command Completeness ([`003-surface-parity-and-cli-commands.md`](003-surface-parity-and-cli-commands.md))
- Execute three disjoint parallel tracks (`3A` Standalone MCP, `3B` CLI + `18` missing commands + docs/skills, `3C` Desktop GUI + Embedded GUI MCP + approved `Export All Setups…` safety gate + bulk-replace/fan-out cleanup), followed by post-merge BDD DTO sync (`SimDiagnosticCounts` & `adapter_name` fix + `18` bypass sites).

### Milestone p60-m4 — Machine Setup Library Commands, Load-Time Drift Prompt, & Parity Scenarios ([`004-machine-library-commands-and-resync.md`](004-machine-library-commands-and-resync.md))
- Introduce typed commands and sessions for user/global Tool Library (`chip-tools`), Machine Definitions (`chip-machines`), and Post Profiles (`chip-post`) across GUI, CLI, and MCP, add pure load-time drift detection (`detect_machine_library_drift`) with Desktop GUI `ModalShell` `Re-Sync from Machine Setup` vs. `Keep Project Values` prompt and non-destructive CLI/MCP drift reporting, and promote all new Phase 60 parity BDD scenarios (strictly in new `.feature` files) with negative-assertion unit tests.

### Milestone p60-m5 — Shipped-Crate & `chip-bdd` Domain Renaming & Convergence Gate ([`005-domain-renaming-and-convergence.md`](005-domain-renaming-and-convergence.md))
- Eliminate release-history naming across shipped crates (`remediation_r4.rs`, `p46_*_headless`, `26` inline tests, `101` comments), `22` integration test files, and `crates/chip-bdd/src/` (`199` strict + `30` adjacent files, `751` symbols, `18` param files with `5x` wizard/fixture dedup, `35` root negative-test files -> `src/negative_tests/`, `245` stale `Scenario N` comments) with zero edits to pre-existing `.feature` files, refresh progression/coverage/step-graph dashboards, and pass the streamlined single-pass 4-driver 3-seed convergence gate.

---

## Phase Exit Criteria

- [x] All static guard ratchets (`geometry_editor` `11 -> 8`), dead-code deletions (`23` `chip-project` helpers in `DELETED_IDENTIFIERS`, `2` `BddDriver` methods), GUI MCP bridge hygiene fixes, and `AGENTS.md` §2 dependency-boundary cleanups (`chip-post` free of `chip-machines`; `chip-bdd` free of `monstertruck-*`; `21`-crate docs) pass cleanly (`p60-m1`).
- [x] Canonical `Serialize + Deserialize` DTOs in `crates/chip-project/src/reports/` and canonical tally/filter helpers in `chip-project`, `chip-sim`, and `chip-cam` are adopted uniformly across CLI, Standalone MCP, Embedded GUI MCP, Desktop GUI, and `chip-bdd` (`p60-m2`, `p60-m3`).
- [x] All `18` missing CLI commands (`Cli <= 64 B`, `Commands <= 32 B`, `cli_docs_parity` + `cli_skill_parity` green), MCP `workholding_add(action="update")` (`56` core / `65` GUI tools preserved), MCP `build_gcode` `TriDexel` carryover + custom-post warning, CLI `advisor fix --op` explicit `--all`, canonical `FixtureBody::default_*` defaults (`ImportedModel` `1.0 mm`), consistent `Auto` simulation backend default, GUI `Validate Project Invariants` + backplot `sim_error` fix + approved `Export All Setups…` safety gate, and GUI bulk-replace/fan-out cleanups ship cleanly (`p60-m3`).
- [x] Machine setup / global tool, machine, and post-profile libraries operate through typed command sessions across GUI, CLI, and MCP; `detect_machine_library_drift` detects project-vs-library divergence on load; Desktop GUI prompts explicitly (`Re-Sync from Machine Setup` vs. `Keep Project Values`) via `ModalShell`; CLI/MCP never silently overwrite loaded project values; and all new Phase 60 parity BDD scenarios pass across all 4 drivers with deterministic negative-assertion unit tests (`p60-m4`).
- [x] Release-history naming leakage is eliminated across shipped crates (`0` phase/remediation filenames or public APIs), `29` integration test files (`crates/*/tests/`), and `crates/chip-bdd/src/` (`0` phase/remediation filenames, `BddWorld.pNN` fields, or stale `Scenario N` comments) with `0` edits to pre-existing `.feature` files (`p60-m5`).
- [x] Single-pass Phase 60 convergence gate passes (`cargo fmt`, dual `cargo clippy`, dual `cargo deny`, `1,653` Active scenarios / `4,779/4,779` per seed = `14,337/14,337` over `CHIP_BDD_SEEDS=3` across all 4 drivers with `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`, `18/18` `honesty_guards` at `0` allowlists, `7/7` `command_encapsulation_guard` at `0 / 0 / 0 / 0`, live 4-backend LLVM coverage `Core 18: 80.01%` L / `60.44%` B and `All 20: 80.09%` L / `60.31%` B with `5/5` exact proofs, `106/106` Python tests, `0` new external crates, synchronized dashboards and specs) (`p60-m5`).
