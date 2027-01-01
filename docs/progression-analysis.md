# ChipCutter Project Progression Analysis (`6441f7e` → `v0.64.0` / `4eb4282`)

> **Companion interactive dashboards:** [progression.html](./progression.html) · [bdd-step-graph.html](./bdd-step-graph.html)  
> **Scope analyzed:** First-parent commits from `6441f7e` through tagged `v0.64.0` (`4eb4282`, **Phase 64 `p64-m1`–`p64-m8`**: unified ChipCutter's desktop shell onto a **5-kind `WorkspaceTab` document architecture** [`CamProject` `[3D]`, `GCodeBackplot` `[NC]`, `MachineDefinition` `[M]`, `PostProfile` `[P]`, `ToolLibrary` `[T]`] with zero-ambiguity typed `MachineRef`/`PostProfileRef` [`PresetId` vs. mutually exclusive external `.machine.toml`/`.post.toml` `File`], optional portable `ProjectDocument::tools_file` & `ToolLibraryCommand::{SaveToolLibraryToFile, LoadToolLibraryFromFile}`, transitive `.chipz` archiving [`machines/`, `posts/`, `tools/`], `Explicit File > ProjectOrBundle > UserConfig > BuiltIn` precedence, copy-on-write built-in auto-forking, custom machine preamble/postamble overrides with post-switch divergence prompts, single-document `[M]`/`[P]`/`[T]` tabs backed by scrollable menu submenus, Setup Inspector `Edit` + `Link .machine.toml File...`, first-time `Save -> Save As`, and forked built-in Apply-to-Setups confirmation dialogs; elevated external G-code backplotting into dedicated `[NC]` workspace tabs with zero CAM chrome leaks; upgraded the Operation Inspector with a persistent Summary & Health Strip, `4` fixed-height `ThemeTokens`-only procedural `egui::Painter` diagrams with angle-accurate chamfer bevels/V-cutters, plain-English ASCII labels [`Stepdown`, `Finish`, `Floor`, `Stepover`, `Wall`, `Cusp`], and Facing/2.5D finish-pass bands, strategy-first `[Passes]` ordering, and progressive disclosure; promoted **`+135`** Active BDD scenarios [`+94` expanded `Scenario Outline:` rows] across **`6`** new domain `.feature` files [`200` files, **`2,411` Active scenarios**, strictly user-approved modal-to-tab / sidebar updates, `0` removals, **`6,460/6,460` per seed = `19,380/19,380` across 3 seeds**, `0` `@ignore`, `0` NYS]; maintained **`20 / 20` workspace library crates `>= 80.0%` live deduplicated 4-backend LLVM line coverage** [**`Core 18: 83.29%` L (`193,150/231,898`) / `63.93%` B (`31,288/48,942`)**, **`All 20: 83.83%` L (`204,052/243,421`) / `63.88%` B (`32,085/50,230`)**, `chip-gui` `+0.19 pp` to `81.53%` L / `59.93%` B, lowest crate `chip-cad` `80.62%` L, `4/20 >= 80.0%` B, `5/5` exact proofs]; lifted template-aware step reuse to **`38.67%` / `3.73×`** across **`1,115` templates** and `11,800` invocations [`0` unused bindings/variants]; held **`0 / 0 / 0 / 0` direct sites (`1,377` cmd/query = `100.0%` 4-surface routing)**, **`19/19` `honesty_guards`** at `0` allowlists, **`7/7` `command_encapsulation_guard`**, **`5/5` `ui_hygiene_guards`**, **`0` `.rs` files `> 2,500` LOC** [max `.rs` `2,438`, max prod `2,389`], **`0` new external Rust crates**, and lowered average function cyclomatic complexity to a new all-time low of **`3.95`**)  
> **Delivery milestones:** **295 / 295** milestones (`M1`–`M145` + `p38-m1`–`p38-m5` + `p39-m1`–`p39-m5` + `p40-m1`–`p40-m5` + `p41-m1`–`p41-m5` + `p42-m1`–`p42-m6` + `p43-m1`–`p43-m4` + `p44-m1`–`p44-m7` + `p45-m1`–`p45-m8` + `p46-m1`–`p46-m5` + `p47-m1`–`p47-m6` + `p48-m1`–`p48-m6` + `p49-m1`–`p49-m6` + `p50-m1`–`p50-m6` + `p51-m1`–`p51-m4` + `p52-m1`–`p52-m5` + `p53-m1`–`p53-m5` + `p54-m1`–`p54-m10` + `p55-m1`–`p55-m5` + `p56-m1`–`p56-m5` + `p57-m1`–`p57-m5` + `p58-m1`–`p58-m5` + `p59-m1`–`p59-m5` + `p60-m1`–`p60-m5` + `p61-m1`–`p61-m4` + `p62-m1`–`p62-m5` + `p63-m1`–`p63-m5` + `p64-m1`–`p64-m8`), **76** tagged releases (`v0.7.0`–`v0.64.0`: `58` minor, `18` patch), **39** gallery cards / **40** documented gallery pages (**57** `SAMPLE_CATALOG` entries), **39** illustrated tutorials (`00`–`38`), **65** MCP tools (`56` core headless + `9` live GUI)

---

## 0. Latest Tagged Release Summary — `v0.64.0` (`4eb4282` · Phase 64 `p64-m1`–`p64-m8` · Friendly Operation Inspector, Dedicated Backplot Tabs, & Portable Tabbed Machine/Post/Tool Definitions)

| Metric | `4eb4282` (`v0.64.0`) | `Δ` vs `v0.63.0` (`4251577`) | Notes |
|---|---:|---:|---|
| **Total Rust SLOC** | **`732,820`** | `+24,863` (`+3.51%`) | `808,970` physical `.rs` lines (`+27,280`): `324,177` shipped prod SLOC (`+11,046`) + `139,067` unit/int tests (`+878`) + `269,576` `chip-bdd` (`+12,939`); `1,256` source files (`+27`: `1,249` `.rs` + `7` `.wgsl`); WGSL `7,495` SLOC (`±0`) |
| **Gherkin `.feature` Specs** | **`200` files · `2,411` Active scenarios** | **`+6` files · `+135` scenarios** | `1,331` expanded `Scenario Outline:` rows (`+94`), **`0` `@ignore`**, **`0` `@disabled`**, strictly user-approved modal-to-tab / sidebar updates (`0` removals; `12,036` Gherkin SLOC, `7.44` active scen/kLOC) |
| **4-Driver BDD Parity (3 Seeds)** | **`6,460 / 6,460` per seed** (`19,380 / 19,380`) | **`+324` runs/seed** (`0` failed) | Live verified on AMD Radeon 780M RADV GPU (`rustc 1.101.0`): `1,841` IP · `1,454` CLI · `1,809` GUI · `1,356` MCP (`0` NYS, `0` `@ignore`, `0` `@disabled`); memory-safe 2-wave single-pass seed-0 4-driver LLVM coverage verified at tagged `v0.64.0` (`NON_CODE_RELEASE_BUMP` vs `d2139ce3`, `30` files, `42.9%` cache hit / `41.5%` `Given` reuse) + 3-seed convergence gate at `5f8999ae` |
| **Command Architecture Burndown** | **`0` direct · `1,377` cmd/query (`100.0%`)** | **`0` direct (`100.0%` held)** | GUI **`0 / 300` (`100.0%`)**, CLI **`0 / 104` (`100.0%`)**, MCP **`0 / 107` (`100.0%`)**, BDD Steps **`0 / 866` (`100.0%`)** |
| **Ratchet & Honesty Guards** | **`7 / 7` encap · `19 / 19` honesty (`0` allowlists) · `5 / 5` UI hygiene** | **All ceilings held at `0` allowlists** | `zero_gui_driver_when_project_command_shortcuts` & `driver_call_fanout_ceiling <= 5` held; `0` `.rs` files `> 2,500` LOC workspace-wide; `0` new external Rust crates |
| **Automated Tests** | **`1,826` `#[test]` + `2,411` BDD + `107` Py** | **`+35`** / **`+135`** / `±0` | **`4,237`** distinct Rust/BDD tests (non-BDD workspace tests incl. `cli_docs_parity` `3/3`, `cli_skill_parity` `4/4`, `cli_end_to_end` `10/10` / `21/21` `v0.64.0` goldens, `ui_hygiene_guards` `5/5`, `docs_samples_parity` `8/8`, `sample_zero_warnings` `1/1`, `7/7` `command_encapsulation_guard`, `17/17` `chip-stock` `gpu_parity`, `38/38` `chip-sim` `sim_suite`; **`486/486`** `chip-bdd --lib` [`+22`]; **`19/19` `honesty_guards`** at `0` allowlists; `4/4` catalog meta-audits) + **`107/107`** Python script tests |
| **BDD Step Reuse & Step Graph** | **`1,223 / 3,163` (`38.67%`)** · `11,800` steps · **`3.73×`** | **`+73` templates (`1,115`) · `+1.00 pp`** | `1,115` parameterized templates matching `6,940 / 11,800` invocations (`58.81%`), `0` unused bindings/variants; exact Rust↔Python parity (`--check-step-stats-parity`) + verified [`bdd-step-graph.html`](./bdd-step-graph.html) (`--check` verified) |
| **Live 4-Backend BDD Coverage (`Core 18` · LLVM `23.1.8`)** | **`83.29%` L · `63.93%` B** | **`+6,922` cov L · `+1,054` cov B** | **`193,150 / 231,898` lines** & **`31,288 / 48,942` branches** (`All 20`: **`83.83%` L** [`204,052/243,421`, `+6,922` cov] / **`63.88%` B** [`32,085/50,230`, `+1,054` cov]); **`20 / 20` crates `>= 80.0%` L** (`chip-gui 81.53%` L / `59.93%` B [`+0.19 pp` L], `chip-cli 80.71%`, `chip-mcp 81.56%`, `chip-project 83.10%`, `chip-post 83.53%`, `chip-tools 85.03%`, `chip-machines 95.96%`, lowest `chip-cad 80.62%`), **`4 / 20` crates `>= 80.0%` B** (`chip-mesh-io 84.52%`, `chip-gcode 81.22%`, `chip-sim 81.02%`, `chip-fixtures 80.83%`, plus `chip-stock 77.55%` B), `5/5` exact proofs (`0` double-counting), `42` monotonic history entries |
| **Cyclomatic Complexity & Modularity** | **`3.95`** avg/fn · **`0` files `> 2,500` LOC** | **`-0.03` Cx (all-time low)** · **max `.rs` `2,438` (`±0`)** | Max non-test prod `.rs` `2,389` LOC (`tools_profiles.rs`), max `chip-bdd` `2,109` (`tests.rs`), max workspace `.rs` `2,438` (`pipeline_tests.rs`), `p95 1,763` (`+8`), `0` new external Rust crates |
| **LLM Token Usage** | **`10.64B`** @HEAD · **`96.0%`** hit | `+255.7M` (`+1.40M` out) | `46,055` calls (`67.33M` out, **`91.9` out tok/SLOC**) across `42` active UTC days |

---

## 0a. Prior Tagged Release Summary — `v0.63.0` (`4251577` · Phase 63 `p63-m1`–`p63-m5` · 20/20 Crate Line Coverage, Reachable Branch Coverage, & High-ROI Behavioral Completeness)

| Metric | `4251577` (`v0.63.0`) | `Δ` vs `v0.62.0` (`d6bfd0f`) | Notes |
|---|---:|---:|---|
| **Total Rust SLOC** | **`707,957`** | `+26,429` (`+3.88%`) | `781,690` physical `.rs` lines (`+28,530`): `313,131` shipped prod SLOC (`+1`) + `138,189` unit/int tests (`+24`) + `256,637` `chip-bdd` (`+26,404`); `1,229` source files (`+47`: `1,222` `.rs` + `7` `.wgsl`); WGSL `7,495` SLOC (`±0`) |
| **Gherkin `.feature` Specs** | **`194` files · `2,276` Active scenarios** | **`+28` files · `+625` scenarios** | `1,237` expanded `Scenario Outline:` rows (`+546`), **`0` `@ignore`**, **`0` `@disabled`**, **`0` edits** to all `166` pre-existing `.feature` files (`11,448` Gherkin SLOC, `7.27` active scen/kLOC) |
| **4-Driver BDD Parity (3 Seeds)** | **`6,136 / 6,136` per seed** (`18,408 / 18,408`) | **`+1,364` runs/seed** (`0` failed) | Live verified on AMD Radeon 780M RADV GPU (`rustc 1.101.0`): `1,708` IP · `1,425` CLI · `1,676` GUI · `1,327` MCP (`0` NYS, `0` `@ignore`, `0` `@disabled`); single-pass seed-0 4-driver LLVM coverage verified at tagged `v0.63.0` (`NON_CODE_RELEASE_BUMP` vs `3a155d0f`, `45.5%` cache hit / `43.2%` `Given` reuse) + 3-seed convergence gate at `08f0f3fe` |
| **Command Architecture Burndown** | **`0` direct · `1,372` cmd/query (`100.0%`)** | **`0` direct (`100.0%` held)** | GUI **`0 / 295` (`100.0%`)**, CLI **`0 / 104` (`100.0%`)**, MCP **`0 / 107` (`100.0%`)**, BDD Steps **`0 / 866` (`100.0%`)** |
| **Ratchet & Honesty Guards** | **`7 / 7` encap · `19 / 19` honesty (`0` allowlists)** | **All ceilings held at `0` allowlists** | `zero_gui_driver_when_project_command_shortcuts` & `driver_call_fanout_ceiling <= 5` held; `0` `.rs` files `> 2,500` LOC workspace-wide; `0` `pNN` filenames introduced in `crates/` or `behavior/` |
| **Automated Tests** | **`1,791` `#[test]` + `2,276` BDD + `107` Py** | **`+30`** / **`+625`** / `±0` | **`4,067`** distinct Rust/BDD tests (`1,303` passed + `1` `#[ignore]` 4-angle torture benchmark = `1,304` non-BDD workspace tests incl. `cli_docs_parity` `3/3`, `cli_skill_parity` `4/4`, `cli_end_to_end` `10/10` / `21/21` `v0.63.0` goldens, `ui_hygiene_guards` `5/5`, `docs_samples_parity` `8/8`, `sample_zero_warnings` `1/1`, `7/7` `command_encapsulation_guard`; **`464/464`** `chip-bdd --lib` [`+29` negative verifier unit tests]; **`19/19` `honesty_guards`** at `0` allowlists; `4/4` catalog meta-audits) + **`107/107`** Python script tests |
| **BDD Step Reuse & Step Graph** | **`1,101 / 2,923` (`37.67%`)** · `11,182` steps · **`3.83×`** | **`+254` templates (`1,042`) · `+4.72 pp` · `+0.30×`** | `1,042` parameterized templates matching `6,704 / 11,182` invocations (`59.95%`), `0` unused bindings/variants; exact Rust↔Python parity (`--check-step-stats-parity`) + verified [`bdd-step-graph.html`](./bdd-step-graph.html) (`1,651,141` bytes, `165` Rust step files, `--check` verified) |
| **Live 4-Backend BDD Coverage (`Core 18` · LLVM `23.1.8`)** | **`83.48%` L · `64.01%` B** | **`+3.10 pp` L (`+5,369` cov) · `+3.36 pp` B (`+1,338` cov)** | **`186,228 / 223,080` lines** & **`30,234 / 47,230` branches** (`All 20`: **`84.03%` L** [`197,130/234,603`, `+3.60 pp`, `+6,878` cov] / **`63.96%` B** [`31,031/48,518`, `+3.44 pp`, `+1,418` cov]); **`20 / 20` crates `>= 80.0%` L** (`+4`: `chip-fixtures 95.94%`, `chip-post 84.04%`, `chip-mcp 82.29%`, `chip-cli 81.52%`; lowest `chip-cad 80.62%`), **`4 / 20` crates `>= 80.0%` B** (`chip-mesh-io 84.52%`, `chip-sim 81.02%`, `chip-gcode 80.98%`, `chip-fixtures 80.83%`, plus `chip-stock 77.55%` B; strict `behavior/RULES.md` cohesion prioritized over artificial branch padding), `7` excluded non-runtime files transparently reported, `5/5` exact proofs (`0` double-counting), `39` monotonic history entries |
| **Cyclomatic Complexity & Modularity** | **`3.98`** avg/fn · **`0` files `> 2,500` LOC** | **`-0.08` Cx (first time `< 4.00`)** · **max `.rs` `2,438` (`±0`)** | Max non-test prod `.rs` `2,201` LOC (`app/mod.rs`, `±0`), max `chip-bdd` `2,109` (`±0`), max workspace `.rs` `2,438` (`pipeline_tests.rs`), `p95 1,755` (`±0`), `0` new external Rust crates |
| **LLM Token Usage** | **`10.38B`** @HEAD · **`96.7%`** hit | `+318.8M` (`+1.84M` out) | `45,126` calls @HEAD (`65.93M` out, **`93.1` out tok/SLOC**, `96.1%` cumulative hit) across `41` active UTC days |

---

## 0a. Prior Tagged Release Summary — `v0.62.0` (`382f4cf` · Phase 62 `p62-m1`–`p62-m5` · SLOC Reduction, BDD Harness Consolidation, & Integration Test Streamlining)

| Metric | `382f4cf` (`v0.62.0`) | `Δ` vs `v0.61.0` (`f315d92`) | Notes |
|---|---:|---:|---|
| **Total Rust SLOC** | **`681,528`** | **`-43,241` (`-5.97%`)** | `753,160` physical `.rs` lines (`-47,822`): `313,130` shipped prod SLOC (`-667`) + `138,165` unit/int tests (`-3,867`) + `230,233` `chip-bdd` (**`-38,707` net shrink**); `1,182` source files (`+19`); WGSL `7,495` SLOC (`±0`) |
| **Gherkin `.feature` Specs** | **`166` files · `1,651` Active scenarios** | `±0` files · `±0` scenarios | `691` expanded `Scenario Outline:` rows (`±0`), **`0` `@ignore`**, **`0` `@disabled`**; zero `.feature` edits across `p62-m1`–`p62-m4`, isolated single-use template consolidation in `013e05fb` across `21` `.feature` files (`5.27` active scen/kLOC) |
| **4-Driver BDD Parity (3 Seeds)** | **`4,772 / 4,772` per seed** (`14,316 / 14,316`) | `±0` runs/seed (`0` failed) | Live verified on AMD Radeon 780M RADV GPU (`rustc 1.101.0`): `1,314` IP · `1,096` CLI · `1,353` GUI · `1,009` MCP (`0` NYS, `0` `@ignore`); single-pass seed-0 LLVM coverage verified at tagged `v0.62.0` (`NON_CODE_RELEASE_BUMP` vs `80a9b8f4`, `49.7%` cache hit / `42.7%` `Given` reuse) + 3-seed convergence gate at `013e05fb` |
| **Command Architecture Burndown** | **`0` direct · `1,353` cmd/query (`100.0%`)** | **`0` direct (`100.0%` held)** | GUI **`0 / 295` (`100.0%`)**, CLI **`0 / 104` (`100.0%`)**, MCP **`0 / 107` (`100.0%`)**, BDD Steps **`0 / 847` (`100.0%`)** |
| **Ratchet & Honesty Guards** | **`7 / 7` encap · `19 / 19` honesty (`0` allowlists)** | **All ceilings held at `0` allowlists** | `zero_gui_driver_when_project_command_shortcuts` & `driver_call_fanout_ceiling <= 5` held; `27` consolidated integration binaries (down from `86`, `-68.6%`); `0` `.rs` files `> 2,500` LOC workspace-wide |
| **Automated Tests** | **`1,761` `#[test]` + `1,651` BDD + `107` Py** | **`±0`** / **`±0`** / **`+1`** | **`3,412`** distinct Rust/BDD tests (**`0` tests removed**: `1,302` passed + `1` `#[ignore]` 4-angle torture benchmark = `1,303` non-BDD workspace tests across `67` targets incl. `cli_docs_parity` `3/3`, `cli_skill_parity` `4/4`, `cli_end_to_end` `10/10` / `21/21` goldens, `ui_hygiene_guards` `5/5`, `docs_samples_parity` `8/8`, `7/7` `command_encapsulation_guard`; `435/435` `chip-bdd` lib; **`19/19` `honesty_guards`** at `0` allowlists; `4/4` catalog meta-audits) + **`107/107`** Python script tests |
| **BDD Step Reuse & Step Graph** | **`826 / 2,507` (`32.95%`)** · `8,845` steps · **`3.53×`** | **`+79` templates (`788`) · `+6.31 pp` · `+0.47×`** | `788` parameterized templates matching `4,974 / 8,845` invocations (`56.2%`), `0` unused bindings/variants; exact Rust↔Python parity (`--check-step-stats-parity`) + verified [`bdd-step-graph.html`](./bdd-step-graph.html) (`1,252,969` bytes, `--check` verified) |
| **Live 4-Backend BDD Coverage (`Core 18` · LLVM `23.1.8`)** | **`80.38%` L · `60.65%` B** | **`+0.14 pp` L · `+0.03 pp` B** | **`180,859 / 225,018` lines** & **`28,896 / 47,640` branches** (`All 20`: **`80.43%` L** [`190,252/236,541`, `+0.13 pp`] / **`60.52%` B** [`29,613/48,928`, `+0.03 pp`]); **`16/20` crates `>= 80.0%`** (incl. **`chip-gui: 80.44%` [`+0.43 pp`, `57,199/71,105`]** and `chip-sketch: 80.07%`), `5/5` exact proofs (`0` double-counting), `37` monotonic history entries |
| **Cyclomatic Complexity & Modularity** | **`4.06`** avg/fn · **`0` files `> 2,500` LOC** | **`-0.05` Cx (all-time low)** · **max `.rs` `2,438` (`-17`)** | Max non-test prod `.rs` `2,201` LOC (`app/mod.rs`, `±0`), max `chip-bdd` `2,109` (`±0`), max workspace `.rs` `2,438` (`pipeline_tests.rs`), `p95 1,755` (`±0`), `0` new external Rust crates |
| **LLM Token Usage** | **`10.00B`** @HEAD · **`96.5%`** hit | `+174.9M` (`+1.66M` out) | `43,579` calls @HEAD (`63.71M` out, **`93.5` out tok/SLOC**, `96.0%` cumulative hit) across `40` active UTC days |

---

## 0a. Prior Tagged Release Summary — `v0.61.0` (`f315d92` · Phase 61 `p61-m1`–`p61-m4` · BDD Architecture Modernization, MCP Simplification, & Contract Cleanup)

| Metric | `f315d92` (`v0.61.0`) | `Δ` vs `v0.60.0` (`77c82ee`) | Notes |
|---|---:|---:|---|
| **Total Rust SLOC** | **`724,769`** | `+66` (`+0.01%`) | `313,797` shipped prod SLOC + `142,032` unit/int tests + `268,940` `chip-bdd` (`-996` net shrink); `1,163` source files (`+37`); WGSL `7,495` SLOC (`±0`) |
| **Gherkin `.feature` Specs** | **`166` files · `1,651` Active scenarios** | `±0` files · `-2` scenarios | `691` expanded `Scenario Outline:` rows (`+2`), **`0` `@ignore`**, **`0` `@disabled`**; MCP read-only removal updated strictly `4` `.feature` files (`p61-m3`) + isolated contract cleanup in `9537da63` (`43 -> 0` multi-invariant `Then`, `24 -> 0` high-density compound `When`, `14 -> 0` non-tolerance physical-unit literals, `65 -> 0` arbitrary `snake_case` CLI IDs; `5.26` active scen/kLOC) |
| **4-Driver BDD Parity (3 Seeds)** | **`4,772 / 4,772` per seed** (`14,316 / 14,316`) | `-7` runs/seed (`0` failed) | Live verified on AMD Radeon 780M RADV GPU (`rustc 1.101.0`): `1,314` IP · `1,096` CLI · `1,353` GUI · `1,009` MCP (`0` NYS, `0` `@ignore`); single-seed 4-driver parity verified at tagged `v0.61.0` (`NON_CODE_RELEASE_BUMP` vs `acc45d6c`, `49.5%` cache hit / `42.6%` `Given` reuse, `393.35s`) + 3-seed convergence gate at `9537da63` |
| **Command Architecture Burndown** | **`0` direct · `1,400` cmd/query (`100.0%`)** | **`0` direct (`100.0%` held)** | GUI **`0 / 301` (`100.0%`)**, CLI **`0 / 104` (`100.0%`)**, MCP **`0 / 107` (`100.0%`)**, BDD Steps **`0 / 888` (`100.0%`)** |
| **Ratchet & Honesty Guards** | **`7 / 7` encap · `19 / 19` honesty (`0` allowlists)** | **`+1` honesty (`zero_gui_driver_when_project_command_shortcuts`) · `try_*` `6 → 2`** | All `79` `GuiDriver` `When` `ProjectCommand` shortcuts replaced with real `egui` widget driving (`25` `Given` seeders isolated); `20` Tier 4 routers (`512` variants) lifted to `workflows/`; `92`-variant `OpPassModifier` split into per-domain enums; `0` `.rs` files `> 2,500` LOC workspace-wide |
| **Automated Tests** | **`1,761` `#[test]` + `1,651` BDD + `106` Py** | **`+6`** / `-2` / `±0` | **`3,412`** distinct Rust/BDD tests (`cli_docs_parity` `3/3`, `cli_skill_parity` `4/4`, `cli_end_to_end` `10/10` / `21/21` goldens, `ui_hygiene_guards` `5/5`, `docs_samples_parity` `8/8`, `7/7` `command_encapsulation_guard`, `435/435` `chip-bdd` lib incl. `atomic_step_verifiers.rs`, **`19/19` `honesty_guards`** at `0` allowlists) + **`106/106`** Python script tests |
| **BDD Step Reuse & Step Graph** | **`772 / 2,898` (`26.64%`)** · `8,871` steps · **`3.06×`** | **`+25` templates (`709`) · `-0.27 pp`** | `709` parameterized templates matching `4,447 / 8,871` invocations (`50.1%`), `0` unused bindings/variants; exact Rust↔Python parity (`--check-step-stats-parity`) + refreshed [`bdd-step-graph.html`](./bdd-step-graph.html) (`--check` verified) |
| **Live 4-Backend BDD Coverage (`Core 18` · LLVM `23.1.8`)** | **`80.24%` L · `60.62%` B** | **`+0.23 pp` (`+1,240` cov L) · `+0.18 pp` (`+94` cov B)** | **`181,127 / 225,739` lines** & **`28,913 / 47,694` branches** (`All 20`: **`80.30%` L** [`190,520/237,262`, `+0.21 pp`, `+1,240` cov] / **`60.49%` B** [`29,630/48,982`, `+0.18 pp`, `+94` cov]); **`16/20` crates `>= 80.0%`** (incl. `chip-gui: 80.01%`, `chip-sketch: 80.07%`), `5/5` exact proofs (`0` double-counting), `35` monotonic history entries |
| **Cyclomatic Complexity & Modularity** | **`4.11`** avg/fn · **`0` files `> 2,500` LOC** | **`-0.02` Cx (all-time low)** · **max prod `2,201` (`-68`)** | Max non-test prod `.rs` `2,201` LOC (`app/mod.rs`), max `chip-bdd` `2,109` (`-340`), max workspace `.rs` `2,455` (`-494`), `p95 1,755` (`±0`), `0` new external Rust crates |
| **LLM Token Usage** | **`9.83B`** @HEAD · **`96.0%`** hit | `+130.0M` (`+832.3K` out) | `42,730` calls (`62.05M` out, **`85.6` out tok/SLOC**, `96.0%` hit) across `39` active UTC days |

---

## 0a. Prior Tagged Release Summary — `v0.60.0` (`77c82ee` · Phase 60 `p60-m1`–`p60-m5` · Post-Encapsulation Audit, Cross-Surface Parity, Command Completeness, & Machine/Library Commands)

| Metric | `77c82ee` (`v0.60.0`) | `Δ` vs `v0.59.0` (`210546e`) | Notes |
|---|---:|---:|---|
| **Total Rust SLOC** | **`724,703`** | `+14,982` (`+2.1%`) | `312,833` shipped prod SLOC (`1,126` `.rs` files, `+19`); WGSL `7,495` SLOC (`±0`) |
| **Gherkin `.feature` Specs** | **`166` files · `1,653` Active scenarios** | **`+4` files · `+53` scenarios** | `689` expanded `Scenario Outline:` rows (`+34`), **`0` `@ignore`**, **`0` `@disabled`**, **`0` edits** to all `162` pre-existing `.feature` files (`5.28` active scen/kLOC) |
| **4-Driver BDD Parity (3 Seeds)** | **`4,779 / 4,779` per seed** (`14,337 / 14,337`) | **`+109` runs/seed** (`0` failed) | Live verified on AMD Radeon 780M RADV GPU (`rustc 1.101.0`): `1,317` IP · `1,094` CLI · `1,356` GUI · `1,012` MCP (`0` NYS, `0` `@ignore`); single-seed 4-driver parity verified at tagged `v0.60.0` (`NON_CODE_RELEASE_BUMP` vs `ea4e52ec`, `49.7%` cache hit / `42.8%` `Given` reuse, `402.11s`) + 3-seed convergence gate at `ea4e52ec` |
| **Command Architecture Burndown** | **`0` direct · `1,441` cmd/query (`100.0%`)** | **`0` direct (`100.0%` held)** | GUI **`0 / 255` (`100.0%`)**, CLI **`0 / 104` (`100.0%`)**, MCP **`0 / 107` (`100.0%`)**, BDD Steps **`0 / 975` (`100.0%`)**; plus typed command sessions for Global Tool, Machine, and Post Profile libraries |
| **Ratchet & Honesty Guards** | **`7 / 7` encap · `18 / 18` honesty (`0` allowlists)** | **`+1` encap (`frontends_have_zero_raw_library_disk_writers_or_global_tools_mut`)** | `ui_hygiene_guards` (`geometry_editor` `11 -> 8`), `23` zero-caller helpers locked in `DELETED_IDENTIFIERS`, `chip-post` free of `chip-machines`, `chip-bdd` free of `monstertruck-*`, `0` release-history phase/remediation filenames across shipped crates & `chip-bdd/src/` |
| **Automated Tests** | **`1,755` `#[test]` + `1,653` BDD + `106` Py** | **`+39`** / **`+53`** / **`+2`** | **`3,408`** distinct Rust/BDD tests (`cli_docs_parity` `3/3`, `cli_skill_parity`, `cli_end_to_end` `10/10` / `21/21` goldens, `ui_hygiene_guards`, `docs_samples_parity`, `7/7` `command_encapsulation_guard`, **`18/18` `honesty_guards`** at `0` allowlists, `36` negative-test modules under `src/negative_tests/`) + **`106/106`** Python script tests |
| **BDD Step Reuse & Step Graph** | **`758 / 2,817` (`26.91%`)** · `8,811` steps · **`3.13×`** | **`+31` templates (`684`) · `+0.30 pp`** | `684` parameterized templates matching `4,436 / 8,811` invocations (`50.3%`), `0` unused bindings/variants; exact Rust↔Python parity (`--check-step-stats-parity`) + refreshed [`bdd-step-graph.html`](./bdd-step-graph.html) (`--check` verified) |
| **Live 4-Backend BDD Coverage (`Core 18` · LLVM `23.1.8`)** | **`80.01%` L · `60.44%` B** | **`+2,428` cov L · `+376` cov B** | **`179,887 / 224,822` lines** & **`28,819 / 47,682` branches** (`All 20`: **`80.09%` L** [`189,280/236,345`, `+2,663` cov] / **`60.31%` B** [`29,536/48,970`, `+380` cov]); `14/20` crates `>= 80.0%`, `5/5` exact proofs (`0` double-counting), `33` monotonic history entries |
| **Cyclomatic Complexity & Modularity** | **`4.13`** avg/fn · **`0` files `> 2,500` LOC** | **`-0.03` Cx (all-time low)** · `p95 1,755` (`+24`) | Max non-test prod `.rs` `2,269` LOC (`tridexel.rs`, `±0`), `0` new external Rust crates |
| **LLM Token Usage** | **`9.68B`** @HEAD · **`96.0%`** hit | `+184M` (`+1.36M` out) | `42,144` calls (`61.18M` out, **`84.4` out tok/SLOC**, `96.0%` hit) across `39` active UTC days |

---

## 0a. Prior Tagged Release Summary — `v0.59.0` (`210546e` · Phase 59 `p59-m1`–`p59-m5` · BDD 100% Query Completion & Simulation/Precondition Honesty)

| Metric | `210546e` (`v0.59.0`) | `Δ` vs `v0.58.0` (`7c08586`) | Notes |
|---|---:|---:|---|
| **Total Rust SLOC** | **`709,721`** | `+113` (`+0.02%`) | `784,196` physical `.rs` lines (`445,799` shipped 20 crates [`307,233` prod + `138,566` unit/int tests] + `263,922` `chip-bdd` [`-668` net shrink]); WGSL `7,495` SLOC (`±0`) |
| **Gherkin `.feature` Specs** | **`162` files · `1,600` Active scenarios** | **`+1` file · `+10` scenarios** | `655` expanded `Scenario Outline:` rows (`+2`), **`0` `@ignore`**, **`0` `@disabled`**, `36` user-approved simulation-routing migrations in `p59-m4` + `0` edits to other `.feature` files in `p59-m5` (`9,377` Gherkin SLOC, `5.21` active scen/kLOC) |
| **4-Driver BDD Parity (3 Seeds)** | **`4,670 / 4,670` per seed** (`14,010 / 14,010`) | **`+40` runs/seed** (`0` failed) | Live verified on AMD Radeon 780M RADV GPU (`rustc 1.101.0`): `1,298` IP · `1,053` CLI · `1,331` GUI · `988` MCP (`0` NYS, `0` `@ignore`); single-pass seed-0 LLVM coverage at tagged `v0.59.0` (`NON_CODE_RELEASE_BUMP` vs `38ddb6a2`, `49.2%` cache hit / `42.2%` `Given` reuse) + parallel `4t / prefix-partitioned` `--seed-offset 1 --seeds 2` at `38ddb6a2` (`801.27s` exec) |
| **Command Architecture Burndown** | **`0` direct · `1,448` cmd/query (`100.0%`)** | **`-54` direct · `+67` cmd/query (`+3.8 pp`)** | `v0.52.0` (`791` / `0.0%`) → `v0.58.0` (`54` / `96.2%`) → `v0.59.0` (**`0 / 1,448 = 100.0%`** across all 4 surfaces): GUI **`0 / 280` (`100.0%`)**, CLI **`0 / 86` (`100.0%`)**, MCP **`0 / 106` (`100.0%`)**, BDD Steps **`0 / 976` (`100.0%`, `0` `world_project_mut`, `0` `internal_peeks`)** |
| **Ratchet & Honesty Guards** | **`6 / 6` encap · `18 / 18` honesty (`0` allowlists)** | **`+1` encap · `try_*` `14 → 6`** | `command_encapsulation_guard.rs`: permanent 4th-surface test `bdd_surface_has_zero_direct_peeks_or_project_mut` (`0 / 0 / 0`) + workspace-wide deletion of `simulate_setup_with_options_headless`; `harness_bypass_ratchet.rs`: all production `crates/chip-bdd/src/{steps,driver}/` locked at ceiling `0` + permanent bans on `StockSimMode`, `simulate_setup_with_options_headless`, `world.project.as_mut()`, `world.project = Some(`; `MAX_TOTAL_TRY_FNS == 6`; `7/7` `p59_negative_tests` |
| **Automated Tests** | **`1,716` `#[test]` + `1,600` BDD + `104` Py** | **`+15`** / **`+10`** / `±0` | **`3,316`** distinct Rust/BDD tests (`1,267` shipped workspace pass `--exclude chip-bdd --test-threads=4` across `124` targets incl. `6/6` `command_encapsulation_guard`, `21/21` goldens, `cli_docs_parity`, `cli_skill_parity`, `8/8` `docs_samples_parity`; `426/426` `chip-bdd` lib incl. `7/7` `p59_negative_tests`; **`18/18` `honesty_guards`** at `0` allowlists; `4/4` catalog meta-audits) + **`104/104`** Python script tests |
| **BDD Step Reuse & Step Graph** | **`731 / 2,747` (`26.61%`)** · `8,553` steps · **`3.11×`** | **`+7` templates (`653`) · `+0.22 pp`** | `653` parameterized templates matching `4,239 / 8,553` invocations (`49.6%`), `0` unused bindings/variants; exact Rust↔Python parity (`--check-step-stats-parity`) + refreshed [`bdd-step-graph.html`](./bdd-step-graph.html) (`1,236,710` bytes, `141` Rust step files, `--check` verified) |
| **Live 4-Backend BDD Coverage (`Core 18` · LLVM `23.1.8`)** | **`80.09%` L · `60.54%` B** | **`+0.02 pp` (`+258` cov L) · `+0.06 pp` (`+51` cov B)** | **`177,459 / 221,566` lines** & **`28,443 / 46,984` branches** (`All 20`: **`80.15%` L** [`186,617/232,844`, `+0.03 pp`] / **`60.40%` B** [`29,156/48,268`, `+0.05 pp`]); `14/20` crates `>= 80.0%`, `5/5` exact proofs (`0` double-counting), `31` history entries |
| **Cyclomatic Complexity & Modularity** | **`4.16`** avg/fn · **`0` files `> 2,500` LOC** | **`-0.02` Cx (all-time low)** · `p95 1,731` (`±0`) | `BddWorld::project` privatized behind `session: Option<ProjectSession>` (`UndoHistory` preserved in `PrefixCache`); max non-test prod `.rs` `2,269` LOC (`tridexel.rs`, `±0`), max `chip-bdd` `2,449` (`-36`); `0` new external Rust crates |
| **LLM Token Usage** | **`9.50B`** @HEAD · **`97.0%`** hit | `+129.5M` (`+685.6K` out) | `41,237` calls @HEAD (`59.81M` out); full ledger `9.50B` (`41,245` calls, `59.82M` out, **`84.3` out tok/SLOC**, `96.0%` hit) across `38` active UTC days |

---

## 0a. Prior Tagged Release Summary — `v0.58.0` (`7c08586` · Phase 58 `p58-m1`–`p58-m5` · Front-End Command Encapsulation Lockout: D8 Models/Reload/Persistence & D9 Runtime Pipeline)

| Metric | `7c08586` (`v0.58.0`) | `Δ` vs `v0.57.0` (`47ce768`) | Notes |
|---|---:|---:|---|
| **Total Rust SLOC** | **`709,608`** | `+10,297` (`+1.5%`) | `783,805` physical `.rs` lines (`445,018` shipped 20 crates [`306,929` prod + `138,089` unit/int tests] + `264,590` `chip-bdd`); WGSL `7,495` SLOC (`±0`) |
| **Gherkin `.feature` Specs** | **`161` files · `1,590` Active scenarios** | **`+2` files · `+21` scenarios** | `653` expanded `Scenario Outline:` rows (`+8`), **`0` `@ignore`**, **`0` `@disabled`**, **`0` edits** to all `159` pre-existing `.feature` files (`9,228` Gherkin SLOC, `5.18` active scen/kLOC) |
| **4-Driver BDD Parity (3 Seeds)** | **`4,630 / 4,630` per seed** (`13,890 / 13,890`) | **`+77` runs/seed** (`0` failed) | Live verified on AMD Radeon 780M RADV GPU (`rustc 1.101.0`): `1,288` IP · `1,043` CLI · `1,321` GUI · `978` MCP (`0` NYS, `0` `@ignore`); single-pass seed-0 LLVM coverage at tagged `v0.58.0` (`NON_CODE_RELEASE_BUMP` vs `b464a63c`, `49.1%` cache hit / `43.1%` `Given` reuse) + parallel `4t / prefix-partitioned` `--seed-offset 1 --seeds 2` at `b464a63c` |
| **Command Architecture Burndown** | **`54` direct · `1,381` cmd/query (`96.2%`)** | **`-115` direct · `+81` cmd/query (`+7.7 pp`)** | `v0.52.0` (`791` / `0.0%`) → `v0.53.0` (`678` / `8.3%`) → `v0.54.0` (`478` / `58.3%`) → `v0.55.0` (`365` / `70.4%`) → `v0.56.0` (`266` / `80.3%`) → `v0.57.0` (`169` / `88.5%`) → `v0.58.0` (`54` / `1,381` = **`96.2%`**): GUI **`0 / 280` (`100.0%`)**, CLI **`0 / 86` (`100.0%`)**, MCP **`0 / 106` (`100.0%`)**, BDD Steps `54 / 909` (`94.4%`, `0` `world_project_mut` + `54` read-only `internal_peeks`) |
| **Ratchet & Honesty Guards** | **`5 / 5` encap · `18 / 18` honesty (`0` allowlists)** | **`+9` locked helpers (`79`)** | `command_encapsulation_guard.rs`: `79` locked `pub(crate)` helpers (`77` in guard at `0` external refs + compile-time `pub(crate)`-only `ProjectDocument::{tool_mut, sort_tools_deterministically}` & `JobDispatcher::dispatch_operations`), **`0 / 0 / 0 / 0`** ceilings across GUI/CLI/MCP, **`NON_LIFECYCLE_ALLOWLIST = &[]`**, production `.models.{push,remove,insert,retain}(` & workspace-wide `legacy_*_mut`/`project_mut` bans; `2/2` `p58_negative_tests` |
| **Automated Tests** | **`1,701` `#[test]` + `1,590` BDD + `104` Py** | **`+30`** / **`+21`** / `±0` | **`3,291`** distinct Rust/BDD tests (`1,262` shipped workspace pass `--exclude chip-bdd --test-threads=4` across `124` targets incl. `5/5` `command_encapsulation_guard`, `21/21` goldens, `3/3` `cli_docs_parity`, `4/4` `cli_skill_parity`, `8/8` `docs_samples_parity`; `416/416` `chip-bdd` lib incl. `2/2` `p58_negative_tests`; **`18/18` `honesty_guards`** at `0` allowlists; `4/4` catalog meta-audits) + **`104/104`** Python script tests |
| **BDD Step Reuse & Step Graph** | **`720 / 2,728` (`26.39%`)** · `8,377` steps · **`3.07×`** | `+10` templates (`646`) · `-0.22 pp` | `646` parameterized templates matching `4,310 / 8,377` invocations (`51.4%`), `0` unused bindings/variants; exact Rust↔Python parity (`--check-step-stats-parity`) + refreshed [`bdd-step-graph.html`](./bdd-step-graph.html) (`1,229,138` bytes, `140` Rust step files, `--check` verified) |
| **Live 4-Backend BDD Coverage (`Core 18` · LLVM `23.1.8`)** | **`80.07%` L · `60.48%` B** | **`+0.07 pp` (`+1,225` cov L) · `+0.09 pp` (`+157` cov B)** | **`177,201 / 221,312` lines** & **`28,392 / 46,942` branches** (`All 20`: **`80.12%` L** [`186,359/232,590`, `+0.06 pp`] / **`60.35%` B** [`29,105/48,226`, `+0.09 pp`]); `14/20` crates `>= 80.0%`, `5/5` exact proofs (`0` double-counting), `29` history entries |
| **Cyclomatic Complexity & Modularity** | **`4.18`** avg/fn · **`0` files `> 2,500` LOC** | **`-0.02` Cx (all-time low)** · `p95 1,731` (`±0`) | `model_inspector.rs` & `gcode_preview.rs` converted to read-only `&'a ProjectDocument` panels; `mcp_bridge/dispatch.rs` rollback & fallback deleted; max non-test prod `.rs` `2,269` LOC (`tridexel.rs`, `±0`); `0` new external Rust crates |
| **LLM Token Usage** | **`9.37B`** @HEAD · **`96.4%`** hit | `+106.9M` (`+693.0K` out) | `40,713` calls @HEAD (`59.13M` out); full ledger `9.38B` (`40,723` calls, `59.13M` out, **`83.3` out tok/SLOC**, `96.0%` hit) across `38` active UTC days |

---

## 0a. Prior Tagged Release Summary — `v0.57.0` (`47ce768` · Phase 57 `p57-m1`–`p57-m5` · Project Properties, Tool Library, Material Presets, Machine Swap, & 2D Sketch Commands + `pub(crate)` Encapsulation Lock)

| Metric | `47ce768` (`v0.57.0`) | `Δ` vs `v0.56.0` (`43d165a`) | Notes |
|---|---:|---:|---|
| **Total Rust SLOC** | **`699,311`** | `+18,117` (`+2.7%`) | `772,533` physical `.rs` lines (`439,708` shipped 20 crates [`305,082` prod + `134,626` unit/int tests] + `259,603` `chip-bdd`); WGSL `7,495` SLOC (`±0`) |
| **Gherkin `.feature` Specs** | **`159` files · `1,569` Active scenarios** | **`+3` files · `+37` scenarios** | `645` expanded `Scenario Outline:` rows (`+15`), **`0` `@ignore`**, **`0` `@disabled`**, **`0` edits** to all `156` pre-existing `.feature` files (`9,076` Gherkin SLOC, `5.14` active scen/kLOC) |
| **4-Driver BDD Parity (3 Seeds)** | **`4,553 / 4,553` per seed** (`13,659 / 13,659`) | **`+139` runs/seed** (`0` failed) | Live verified on AMD Radeon 780M RADV GPU (`rustc 1.101.0`): `1,267` IP · `1,027` CLI · `1,300` GUI · `959` MCP (`0` NYS, `0` `@ignore`); single-pass seed-0 LLVM coverage at tagged `v0.57.0` (`NON_CODE_RELEASE_BUMP` vs `dde2de5b`, `48.7%` cache hit / `42.7%` `Given` reuse) + parallel `4t / prefix-partitioned` `--seed-offset 1 --seeds 2` at `7eef1ba2` |
| **Command Architecture Burndown** | **`169` direct · `1,300` cmd/query (`88.5%`)** | **`-97` direct · `+219` cmd/query (`+8.2 pp`)** | `v0.52.0` (`791` / `0.0%`) → `v0.53.0` (`678` / `8.3%`) → `v0.54.0` (`478` / `58.3%`) → `v0.55.0` (`365` / `70.4%`) → `v0.56.0` (`266` / `80.3%`) → `v0.57.0` (`169` / `1,300` = **`88.5%`**): GUI `35 / 261` (`88.2%`), CLI `12 / 82` (`87.2%`, **`legacy_doc_mut == 0`**, **`&mut ProjectDocument == 0`**), MCP `13 / 99` (`88.4%`, **`legacy_doc_mut == 1`**), BDD Steps `109 / 858` (`88.7%`) |
| **Ratchet & Honesty Guards** | **`4 / 4` encap · `18 / 18` honesty (`0` allowlists)** | **`+13` locked helpers (`70`)** | `command_encapsulation_guard.rs`: `70` locked `pub(crate)` helpers (`69` in guard at `0` external refs + compile-time `ProjectDocument::tool_mut`, **100% of `mutations.rs` mutators locked**), direct `.sketches.{push,remove,insert}(`, `.entities.{push,remove,insert,retain}(`, & project `.tools.{push,remove,retain}(` forbidden, `NON_LIFECYCLE_ALLOWLIST` strictly `1` entry (`cli/generate.rs`), zero-slack GUI `21/10/3/1` (`35`), CLI `0/0/0/12` (`12`), MCP `1/0/11/1` (`13`) ceilings; `3/3` `p57_negative_tests` |
| **Automated Tests** | **`1,671` `#[test]` + `1,569` BDD + `104` Py** | **`+37`** / **`+37`** / `±0` | **`3,240`** distinct Rust/BDD tests (`1,234` shipped workspace pass `--exclude chip-bdd --test-threads=4` across `123` targets incl. `4/4` `command_encapsulation_guard`, `21/21` goldens, `3/3` `cli_docs_parity`, `4/4` `cli_skill_parity`, `8/8` `docs_samples_parity`; `414/414` `chip-bdd` lib incl. `3/3` `p57_negative_tests`; **`18/18` `honesty_guards`** at `0` allowlists; `4/4` catalog meta-audits) + **`104/104`** Python script tests |
| **BDD Step Reuse & Step Graph** | **`711 / 2,672` (`26.61%`)** · `8,234` steps · **`3.08×`** | `+23` templates (`636`) · `-0.15 pp` | `636` parameterized templates matching `4,241 / 8,234` invocations (`51.5%`), `0` unused bindings/variants; exact Rust↔Python parity (`--check-step-stats-parity`) + refreshed [`bdd-step-graph.html`](./bdd-step-graph.html) (`1,209,475` bytes, `138` Rust step files, `--check` verified) |
| **Live 4-Backend BDD Coverage (`Core 18` · LLVM `23.1.8`)** | **`80.00%` L · `60.39%` B** | **`+2,784` cov L · `+388` cov B** | **`175,976 / 219,959` lines** & **`28,235 / 46,752` branches** (`All 20`: **`80.06%` L** [`185,127/231,230`] / **`60.26%` B** [`28,948/48,036`]); `13/20` crates `>= 80.0%`, `5/5` exact proofs (`0` double-counting), `27` history entries |
| **Cyclomatic Complexity & Modularity** | **`4.20`** avg/fn · **`0` files `> 2,500` LOC** | **`-0.01` Cx (all-time low)** · `p95 1,731` (`+12`) | `executor/project_cad.rs` split proactively into `project_cad.rs` + `sketches.rs`; `app/mod.rs` net `<= 0` LOC; max non-test prod `.rs` `2,269` LOC (`tridexel.rs`, `±0`); upgraded `rfd 0.18.0` & `serde 1.0.230` (resolved `RUSTSEC-2026-0724`, net `-46` transitive crates) |
| **LLM Token Usage** | **`9.27B`** @HEAD · **`96.0%`** hit | `+118.9M` (`+895.4K` out) | `40,231` calls @HEAD (`58.43M` out); full ledger `9.27B` (`40,240` calls, `58.43M` out, **`83.6` out tok/SLOC**) across `37` active UTC days |

---

## 0a. Prior Tagged Release Summary — `v0.56.0` (`43d165a` · Phase 56 `p56-m1`–`p56-m5` · Workholding, Wizards, Part Placements, Patterns, & Sheet Nesting Commands + `pub(crate)` Encapsulation Lock)

| Metric | `43d165a` (`v0.56.0`) | `Δ` vs `v0.55.0` (`58e31bb`) | Notes |
|---|---:|---:|---|
| **Total Rust SLOC** | **`681,194`** | `+16,084` (`+2.4%`) | `752,958` physical `.rs` lines (`428,977` shipped 20 crates [`299,697` prod + `129,280` unit/int tests] + `252,217` `chip-bdd`); WGSL `7,495` SLOC (`±0`) |
| **Gherkin `.feature` Specs** | **`156` files · `1,532` Active scenarios** | **`+3` files · `+35` scenarios** | `630` expanded `Scenario Outline:` rows (`+15`), **`0` `@ignore`**, **`0` `@disabled`**, **`0` edits** to all `153` pre-existing `.feature` files (`8,794` Gherkin SLOC, `5.11` active scen/kLOC) |
| **4-Driver BDD Parity (3 Seeds)** | **`4,414 / 4,414` per seed** (`13,242 / 13,242`) | **`+124` runs/seed** (`0` failed) | Live verified on AMD Radeon 780M RADV GPU (`rustc 1.101.0`): `1,230` IP · `996` CLI · `1,263` GUI · `925` MCP (`0` NYS, `0` `@ignore`); single-pass seed-0 LLVM coverage at tagged `v0.56.0` (`NON_CODE_RELEASE_BUMP` vs `77dfbb37`, `48.3%` cache hit / `42.7%–42.8%` `Given` reuse) + parallel `4t / prefix-partitioned` `--seed-offset 1 --seeds 2` at `77dfbb37` (`1,386.07s` exec) |
| **Command Architecture Burndown** | **`266` direct · `1,081` cmd/query (`80.3%`)** | **`-99` direct · `+212` cmd/query (`+9.9 pp`)** | `v0.52.0` (`791` / `0.0%`) → `v0.53.0` (`678` / `8.3%`) → `v0.54.0` (`478` / `58.3%`) → `v0.55.0` (`365` / `70.4%`) → `v0.56.0` (`266` / `1,081` = **`80.3%`**): GUI `88 / 189` (`68.2%`), CLI `18 / 58` (`76.3%`, **`legacy_doc_mut == 0`**), MCP `19 / 68` (`78.2%`, **`legacy_doc_mut == 1`**), BDD Steps `141 / 766` (`84.5%`) |
| **Ratchet & Honesty Guards** | **`4 / 4` encap · `18 / 18` honesty (`0` allowlists)** | **`+35` locked helpers (`57`)** | `command_encapsulation_guard.rs`: `57` locked `pub(crate)` helpers (`0` external refs, incl. `mark_setup_and_carryover_dependents_dirty`), direct `.fixtures.{push,remove,insert}(`, `.part_placements.{push,remove}(`, & `.part_patterns.{push,remove}(` forbidden, `NON_LIFECYCLE_ALLOWLIST` strictly `1` entry (`cli/generate.rs`), zero-slack GUI `28/46/11/3` (`88`), CLI `0/0/1/17` (`18`), MCP `1/0/17/1` (`19`) ceilings; `3/3` `p56_negative_tests` |
| **Automated Tests** | **`1,634` `#[test]` + `1,532` BDD + `104` Py** | **`+36`** / **`+35`** / `±0` | **`3,166`** distinct Rust/BDD tests (`1,200` shipped workspace pass `--exclude chip-bdd --test-threads=4` across `122` targets incl. `4/4` `command_encapsulation_guard`, `21/21` goldens, `3/3` `cli_docs_parity`, `4/4` `cli_skill_parity`, `8/8` `docs_samples_parity`; `411/411` `chip-bdd` lib incl. `3/3` `p56_negative_tests`; **`18/18` `honesty_guards`** at `0` allowlists; `4/4` catalog meta-audits) + **`104/104`** Python script tests |
| **BDD Step Reuse & Step Graph** | **`691 / 2,582` (`26.76%`)** · `7,949` steps · **`3.08×`** | `+32` templates (`613`) · **`+0.04 pp`** | `613` parameterized templates matching `4,106 / 7,949` invocations (`51.7%`), `0` unused bindings/variants; exact Rust↔Python parity (`--check-step-stats-parity`) + refreshed [`bdd-step-graph.html`](./bdd-step-graph.html) (`1,176,000` bytes, `135` Rust step files, `--check` verified) |
| **Live 4-Backend BDD Coverage (`Core 18` · LLVM `23.1.8`)** | **`80.14%` L · `60.47%` B** | **`+2,441` cov L · `+236` cov B** | **`173,192 / 216,111` lines** & **`27,847 / 46,048` branches** (`All 20`: **`80.19%` L** [`182,343/227,382`] / **`60.34%` B** [`28,560/47,332`]); `14/20` crates `>= 80.0%`, `5/5` exact proofs (`0` double-counting), `25` history entries |
| **Cyclomatic Complexity & Modularity** | **`4.21`** avg/fn · **`0` files `> 2,500` LOC** | **`-0.02` Cx (all-time low)** · `p95 1,719` (`±0`) | `setup_inspector/tests.rs` split proactively (`2,498 → < 1,400` LOC); `mutations.rs` shrunk; max non-test prod `.rs` `2,269` LOC (`tridexel.rs`, `±0`); `0` new external Rust crates |
| **LLM Token Usage** | **`9.15B`** @HEAD · **`96.0%`** hit | `+115.1M` (`+908.4K` out) | `39,684` calls @HEAD (`57.53M` out); full ledger `9.15B` (`39,701` calls, `57.55M` out, **`84.5` out tok/SLOC**) across `37` active UTC days |

---

## 0a. Prior Tagged Release Summary — `v0.55.0` (`58e31bb` · Phase 55 `p55-m1`–`p55-m5` · Core CAM Editing Commands, `pub(crate)` Encapsulation Lock, & 4-Driver Parity)

| Metric | `58e31bb` (`v0.55.0`) | `Δ` vs `v0.54.0` (`be3a600`) | Notes |
|---|---:|---:|---|
| **Total Rust SLOC** | **`665,110`** | `+15,829` (`+2.4%`) | `735,714` physical `.rs` lines (`419,826` shipped 20 crates [`294,728` prod + `125,098` unit/int tests] + `245,284` `chip-bdd`); WGSL `7,495` SLOC (`±0`) |
| **Gherkin `.feature` Specs** | **`153` files · `1,497` Active scenarios** | **`+3` files · `+38` scenarios** | `615` expanded `Scenario Outline:` rows (`+21`), **`0` `@ignore`**, **`0` `@disabled`**, **`0` edits** to all `150` pre-existing `.feature` files (`8,537` Gherkin SLOC, `5.08` active scen/kLOC) |
| **4-Driver BDD Parity (3 Seeds)** | **`4,290 / 4,290` per seed** (`12,870 / 12,870`) | **`+144` runs/seed** (`0` failed) | Live verified on AMD Radeon 780M RADV GPU (`rustc 1.101.0`): `1,195` IP · `974` CLI · `1,228` GUI · `893` MCP (`0` NYS, `0` `@ignore`); single-pass seed-0 LLVM coverage at tagged `v0.55.0` (`NON_CODE_RELEASE_BUMP` vs `76216003`, `47.6%` cache hit / `42.6%–42.7%` `Given` reuse) + parallel `4t / prefix-partitioned` `--seed-offset 1 --seeds 2` at `76216003` (`1,332.31s` exec) |
| **Command Architecture Burndown** | **`365` direct · `869` cmd/query (`70.4%`)** | **`-113` direct · `+201` cmd/query (`+12.1 pp`)** | `v0.52.0` (`791` direct / `0.0%`) → `v0.53.0` (`678` / `8.3%`) → `v0.54.0` (`478` / `58.3%`) → `v0.55.0` (`365` / `869` = **`70.4%`**): GUI `126 / 121` (`49.0%`), CLI `42 / 41` (`49.4%`, **`legacy_doc_mut == 0`**), MCP `28 / 48` (`63.2%`, **`legacy_doc_mut == 1`**), BDD Steps `169 / 659` (`79.6%`) |
| **Ratchet & Honesty Guards** | **`4 / 4` encap · `18 / 18` honesty (`0` allowlists)** | **`+14` locked helpers (`22`)** | `command_encapsulation_guard.rs`: `22` locked `pub(crate)` helpers (`0` external refs), both keep-out `.suppressed =` allowlist entries deleted (only `cli/generate.rs` remains), direct `.avoid_regions.{push,remove,insert}(` forbidden, zero-slack GUI `28/76/19/3`, CLI `0/0/3/39`, MCP `1/0/26/1` ceilings; `4/4` `p55_negative_tests` |
| **Automated Tests** | **`1,598` `#[test]` + `1,497` BDD + `104` Py** | **`+28`** / **`+38`** / `±0` | **`3,095`** distinct Rust/BDD tests (`1,167` shipped workspace pass `--exclude chip-bdd --test-threads=4` across `122` targets incl. `4/4` `command_encapsulation_guard`, `21/21` goldens, `cli_docs_parity`, `cli_skill_parity`, `39/39` `docs_samples_parity`; `408/408` `chip-bdd` lib incl. `4/4` `p55_negative_tests`; **`18/18` `honesty_guards`** at `0` allowlists; `4/4` catalog meta-audits) + **`104/104`** Python script tests |
| **BDD Step Reuse & Step Graph** | **`669 / 2,504` (`26.72%`)** · `7,693` steps · **`3.07×`** | `+31` templates (`581`) · **`+0.02 pp`** | `581` parameterized templates matching `3,958 / 7,693` invocations (`51.4%`), `0` unused bindings/variants; exact Rust↔Python parity (`--check-step-stats-parity`) + refreshed [`bdd-step-graph.html`](./bdd-step-graph.html) (`1,146,405` bytes, `132` Rust step files, `--check` verified) |
| **Live 4-Backend BDD Coverage (`Core 18` · LLVM `23.1.8`)** | **`80.25%` L · `60.58%` B** | **`+2,218` cov L · `+0.09 pp` B** | **`170,751 / 212,770` lines** & **`27,611 / 45,580` branches** (`All 20`: **`80.31%` L** [`179,902/223,999`] / **`60.44%` B** [`28,325/46,866`, `+0.09 pp`]); `14/20` crates `>= 80.0%`, `5/5` exact proofs (`0` double-counting), `23` history entries |
| **Cyclomatic Complexity & Modularity** | **`4.23`** avg/fn · **`0` files `> 2,500` LOC** | **`-0.03` Cx (all-time low)** · **`p95 1,755 → 1,719` (`-36`)** | `chip-project/src/commands/` modularized (`session.rs` & `mutations.rs` shrunk); `keepout_setup_config.rs` & `op_config_advisor.rs` extracted in `chip-mcp` (max non-test prod `.rs` `2,269` LOC `tridexel.rs`, `±0`); `0` new external Rust crates |
| **LLM Token Usage** | **`9.03B`** @HEAD · **`96.0%`** hit | `+111.5M` (`+929.3K` out) | `39,171` calls @HEAD (`56.62M` out); full ledger `9.04B` (`39,196` calls, `56.65M` out, **`85.2` out tok/SLOC**) across `37` active UTC days |

---

## 0a. Prior Tagged Release Summary — `v0.54.0` (`be3a600` · Phase 54 `p54-m1`–`p54-m10` · Command-Driven Measurement Tools, 6 Inspection Workflows, & Zero-Bypass BDD Harness)

| Metric | `be3a600` (`v0.54.0`) | `Δ` vs `v0.53.0` (`5692ad1`) | Notes |
|---|---:|---:|---|
| **Total Rust SLOC** | **`649,281`** | `+30,567` (`+4.9%`) | `718,748` physical `.rs` lines (`411,734` shipped 20 crates [`290,553` prod + `121,181` unit/int tests] + `237,547` `chip-bdd`); WGSL `7,495` SLOC (`±0`) |
| **Gherkin `.feature` Specs** | **`150` files · `1,459` Active scenarios** | **`+7` files · `+54` scenarios** | `594` expanded `Scenario Outline:` rows (`+28`), **`0` `@ignore`**, **`0` `@disabled`**, **`0` edits** to all `143` pre-existing `.feature` files (`8,277` Gherkin SLOC, `5.02` active scen/kLOC) |
| **4-Driver BDD Parity (3 Seeds)** | **`4,146 / 4,146` per seed** (`12,438 / 12,438`) | **`+214` runs/seed** (`0` failed) | Live verified on AMD Radeon 780M RADV GPU (`rustc 1.101.0`): `1,157` IP · `941` CLI · `1,190` GUI · `858` MCP (`0` NYS, `0` `@ignore`); single-pass seed-0 LLVM coverage at tagged `v0.54.0` (`NON_CODE_RELEASE_BUMP` vs `9d16ccc0`, `46.8%` cache hit / `41.4%` `Given` reuse) + parallel `4t / prefix-partitioned` `--seed-offset 1 --seeds 2` at `9d16ccc0` (`1,513.67s` exec) |
| **Command Architecture Burndown** | **`478` direct · `668` cmd/query (`58.3%`)** | **`-200` direct · `+607` cmd/query (`+50.0 pp`)** | `v0.52.0` (`791` direct / `0` cmd = `0.0%`) → `v0.53.0` (`678` / `61` = `8.3%`) → `v0.54.0` (`478` / `668` = **`58.3%`**): GUI `160 / 56` (`25.9%`), CLI `57 / 25` (`30.5%`), MCP `38 / 28` (`42.4%`), BDD Steps `223 / 559` (`71.5%`) |
| **Ratchet & Honesty Guards** | **`4 / 4` encap · `18 / 18` honesty (`0` allowlists)** | **`+1` encap · `+1` honesty** | `command_encapsulation_guard.rs`: `0` duplicated stock probers, `chip-gui` `legacy_doc_and_history_mut` `106 → 105`, `chip-cli` `let mut proj` `66 → 51`; `harness_bypass_ratchet.rs`: `0` retired `sim_plan` / `in_process_*` bypasses & `0` internal geometric/simulation peeks in `Then` verifiers; `8/8` `p54_negative_tests` |
| **Automated Tests** | **`1,570` `#[test]` + `1,459` BDD + `104` Py** | **`+61`** / **`+54`** / **`+8`** | **`3,029`** distinct Rust/BDD tests (`1,143` shipped workspace pass `--exclude chip-bdd --test-threads=4` across `122` targets incl. `4/4` `command_encapsulation_guard`, `21/21` goldens, `cli_docs_parity`, `cli_skill_parity`, `39/39` `docs_samples_parity`; `404/404` `chip-bdd` lib incl. `8/8` `p54_negative_tests`; **`18/18` `honesty_guards`** at `0` allowlists; `4/4` catalog meta-audits) + **`104/104`** Python script tests |
| **BDD Step Reuse & Step Graph** | **`647 / 2,423` (`26.70%`)** · `7,375` steps · **`3.04×`** | `+103` templates (`550`) | `550` parameterized templates matching `3,763 / 7,375` invocations (`51.0%`), `0` unused bindings/variants; exact Rust↔Python parity (`--check-step-stats-parity`) + refreshed [`bdd-step-graph.html`](./bdd-step-graph.html) (`1,114,064` bytes, `129` Rust step files, `--check` verified) |
| **Live 4-Backend BDD Coverage (`Core 18` · LLVM `23.1.8`)** | **`80.29%` L · `60.49%` B** | **`+5,669` cov L · `+0.19 pp` B** | **`168,533 / 209,896` lines** & **`27,255 / 45,058` branches** (`All 20`: **`80.35%` L** [`177,684/221,125`] / **`60.35%` B** [`27,969/46,344`, `+0.18 pp`]); `14/20` crates `>= 80.0%` (`chip-cad` & `chip-gcode` both `>= 80.0%`), `5/5` exact proofs (`0` double-counting), `21` history entries |
| **Cyclomatic Complexity, Modularity, & Surface** | **`4.26`** avg/fn · **`0` files `> 2,500` LOC** · **`39` tutorials** · **`65` MCP** | `+0.01` Cx · **`max 2,385 → 2,269` (`-116`)** · **`p95 1,820 → 1,755` (`-65`)** | `sketch.rs` (`2,385` LOC) modularized; `inspect_measure.rs` & `entity_inspector.rs` extracted (max non-test prod `.rs` `2,269` LOC `tridexel.rs`, max overall `2,498` LOC `setup_inspector/tests.rs`); `39/39` `docs_samples_parity`, `56` core / `65` GUI MCP tools, `0` new external Rust crates |
| **LLM Token Usage** | **`8.92B`** @HEAD · **`96.6%`** hit | `+347.9M` (`+2.09M` out) | `38,671` calls @HEAD (`55.69M` out, **`85.8` out tok/SLOC**) across `36` active UTC days |

---

## 0a. Prior Tagged Release Summary — `v0.53.0` (`5692ad1` · Phase 53 `p53-m1`–`p53-m5` · Command-Based Core Architecture Foundation & `pub(crate)` Encapsulation Lock)

| Metric | `5692ad1` (`v0.53.0`) | `Δ` vs `v0.52.0` (`34a2d7b`) | Notes |
|---|---:|---:|---|
| **Total Rust SLOC** | **`618,714`** | `+5,550` (`+0.9%`) | `685,858` physical `.rs` lines (`397,184` shipped 20 crates [`+3,134`: `+1,199` prod + `+1,935` unit/int tests] + `221,530` `chip-bdd` [`+2,416`]); WGSL `7,495` SLOC (`±0`) |
| **Gherkin `.feature` Specs** | **`143` files · `1,405` Active scenarios** | **`+1` file · `+13` scenarios** | `behavior/project/setup_and_operation_lifecycle_parity.feature` untagged (`8` blocks / `13` expanded scenarios); **`0` `@ignore`**, **`0` `@disabled`**, **`0` edits** to all `142` pre-existing `.feature` files (`7,887` Gherkin SLOC, `5.03` active scen/kLOC) |
| **4-Driver BDD Parity (3 Seeds)** | **`3,932 / 3,932` per seed** (`11,796 / 11,796`) | **`+48` runs/seed** (`0` failed) | Live verified on tagged `v0.53.0` under `rustc 1.101.0`: `1,103` IP · `888` CLI · `1,136` GUI · `805` MCP (`0` NYS, `0` `@ignore`); single-pass seed-0 LLVM coverage (`46.7%` cache hit / `41.6%` `Given` reuse) + parallel `4t / prefix-partitioned` `--seed-offset 1 --seeds 2` (`1,374.08s` exec) |
| **Command-Core Encapsulation Guard** | **`3 / 3` passing** *(zero-slack)* | New (`command_encapsulation_guard.rs`) | All `8` migrated `mutations.rs` helpers locked `pub(crate)` (`0` external refs); `0` unallowlisted direct lifecycle mutations in `chip-{gui,cli,mcp}`; exact zero-slack escape-hatch ceilings (`chip-gui`: `32/106/20/3`, `chip-cli`: `2/0/4/66`, `chip-mcp`: `3/0/34/1`) |
| **Automated Tests** | **`1,509` `#[test]` + `1,405` BDD + `96` Py** | **`+29`** / **`+13`** / **`+6`** | **`2,914`** distinct Rust/BDD tests (`1,107` shipped workspace pass `--exclude chip-bdd --test-threads=4` across `120` targets incl. `command_encapsulation_guard`, `21/21` goldens, `cli_docs_parity`, `cli_skill_parity`; `380/380` `chip-bdd` lib incl. `8/8` `p53_negative_tests`; **`17/17` `honesty_guards`** at `0` allowlists; `4/4` catalog meta-audits) + **`96/96`** Python script tests |
| **BDD Step Reuse & Step Graph** | **`614 / 2,269` (`27.06%`)** · `7,040` steps · **`3.10×`** | **`+0.08 pp`** · `+6` templates (`447`) | `447` parameterized templates matching `3,554 / 7,040` invocations (`50.5%`); exact Rust↔Python parity (`--check-step-stats-parity`) + refreshed [`bdd-step-graph.html`](./bdd-step-graph.html) (`1,063,452` bytes, `122` Rust step files, `--check` verified) |
| **Live 4-Backend BDD Coverage (`Core 18` · LLVM `23.1.8`)** | **`80.61%` L · `60.30%` B** | **`+0.05 pp` L · `+0.06 pp` B** | **`162,864 / 202,030` lines** & **`26,333 / 43,668` branches** (`All 20`: **`80.66%` L** [`172,015/213,259`, `+0.05 pp`] / **`60.17%` B** [`27,047/44,954`, `+0.06 pp`]); `14/20` crates `>= 80.0%`, `5/5` exact proofs (`0` double-counting), `19` history entries |
| **Cyclomatic Complexity & Modularity** | **`4.25`** avg/fn · **`0` files `> 2,500` LOC** | **`-0.02` Cx** · **`p95 1,836 → 1,820` (`-16`)** | Max production `.rs` file `crates/chip-cli/src/commands/sketch.rs` (`2,385` LOC, `±0`), max `chip-bdd` `2,449`; **`0` new deps** (`cargo clippy --all-targets` & `cargo deny check` clean across default & `flatpak-portal` under `rustc 1.101.0`) |
| **LLM Token Usage** | **`8.57B`** @HEAD · **`8.57B`** ledger · **`96.0%`** hit | `+118.5M` (`+913.3K` out) | `37,317` calls @HEAD (`53.61M` out); full ledger `8,574,156,579` total / `53.61M` out (`37,327` calls, **`86.7` out tok/SLOC**) across `35` active UTC days |

---

## 0a. Prior Tagged Release Summary — `v0.52.0` (`34a2d7b` · Phase 52 `p52-m1`–`p52-m5` + Samples & Tutorials 34–35 · V-Carve Arc Guards, Vertical-Face Open Pockets, & STL Mesh 2.5D Feature Extraction)

| Metric | `34a2d7b` (`v0.52.0`) | `Δ` vs `v0.51.0` (`d077924`) | Notes |
|---|---:|---:|---|
| **Total Rust SLOC** | **`613,164`** | `+18,037` (`+3.0%`) | `679,749` physical `.rs` lines (`394,050` shipped 20 crates [`+13,570`: `+6,383` prod + `+7,187` unit/int tests] + `219,114` `chip-bdd` [`+4,467`]); WGSL `7,495` SLOC (`±0`) |
| **Gherkin `.feature` Specs** | **`142` files · `1,392` Active scenarios** | **`+3` files · `+24` scenarios** | **`566`** expanded `Scenario Outline:` rows (`+16`), **`0` `@ignore`**, **`0` `@disabled`**, **`0` edits** to all `139` pre-existing `.feature` files (`7,804` Gherkin SLOC, `5.00` active scen/kLOC) |
| **4-Driver BDD Parity (3 Seeds)** | **`3,884 / 3,884` per seed** (`11,652 / 11,652`) | **`+96` runs/seed** (`0` failed) | Live verified on tagged `v0.52.0`: `1,090` IP · `877` CLI · `1,123` GUI · `794` MCP (`0` NYS, `0` `@ignore`); single-pass seed-0 LLVM coverage (`2,187s` incl. `90s` build; `46.2%` cache hit / `40.7%` `Given` reuse) + parallel `4t / prefix-partitioned` `--seed-offset 1 --seeds 2` (`1,335.89s` exec / `1,531s` incl. release build) |
| **Automated Tests** | **`1,480` `#[test]` + `1,392` BDD + `90` Py** | **`+52`** / **`+24`** / **`+1`** | **`2,872`** distinct Rust/BDD tests (`1,086` shipped workspace pass `--exclude chip-bdd --test-threads=4` across `99` targets + `20` doc-test targets incl. `57/57` `sample_zero_warnings`, `8/8` `docs_samples_parity`, `phase52_samples_sim`, `21/21` goldens; `372/372` `chip-bdd` lib incl. `14` `p52_negative_tests` verifiers; **`17/17` `honesty_guards`** at `0` allowlists; `4/4` catalog meta-audits) + **`90/90`** Python tests |
| **BDD Step Reuse & Step Graph** | **`606 / 2,246` (`26.98%`)** · `6,942` steps · **`3.09×`** | **`+0.40 pp`** · `+17` templates (`441`) | `441` parameterized templates matching `3,486 / 6,942` invocations (`50.2%`); exact Rust↔Python parity (`--check-step-stats-parity`) + refreshed [`bdd-step-graph.html`](./bdd-step-graph.html) (`1,054,675` bytes, `121` Rust step files, `--check` verified) |
| **Live 4-Backend BDD Coverage (`Core 18` · LLVM `23.1.5`)** | **`80.56%` L · `60.24%` B** | `-0.12 pp` L · **`+0.08 pp` B** | **`162,160 / 201,299` lines** (`+3,292` covered) & **`26,263 / 43,594` branches** (`All 20`: **`80.61%` L** [`171,311/212,528`] / **`60.11%` B** [`26,977/44,880`, `±0.00 pp`]); `chip-cad` lifted **`+2.55 pp`** (`77.25% → 79.80%`), `chip-gcode` lifted **`+2.05 pp`** (`78.62% → 80.67%`); `14/20` crates `>= 80.0%`, `5/5` exact proofs (`0` double-counting), `17` history entries |
| **Cyclomatic Complexity & Modularity** | **`4.27`** avg/fn · **`0` files `> 2,500` LOC** | `+0.03` Cx · **`max 2,420 → 2,385` (`-35`)** | `pocket2d.rs` (`2,406` LOC) decomposed into `pocket2d/{mod,strategies,leads,vertical_wall,tests}.rs` (`< 1,200` LOC each) & `catalog.rs` (`2,420` LOC) modularized into `catalog/{mod,specs,tests}.rs` (max prod `2,385` `sketch.rs`, max `chip-bdd` `2,449`, `p95` `1,846 → 1,836`); **`0` new deps** (`cargo deny check` clean across default & `flatpak-portal`; `check_release_diff.py --base bb7783e4` → `NON_CODE_RELEASE_BUMP`) |
| **LLM Token Usage** | **`8.45B`** @HEAD · **`8.46B`** ledger · **`96.0%`** hit | `+164.8M` (`+1.04M` out) | `36,770` calls @HEAD (`52.69M` out); full ledger `8,457,428,985` total / `52.70M` out (`36,791` calls, **`86.0` out tok/SLOC**) across `35` active UTC days |

---

## 0a. Prior Tagged Release Summary — `v0.51.0` (`d077924` · Phase 51 `p51-m1`–`p51-m4` · BDD Step-Graph Source Links, Parallel Runner Benchmark, & Single-Pass Release Pipeline)

| Metric | `d077924` (`v0.51.0`) | `Δ` vs `v0.50.0` (`1d92eb2`) | Notes |
|---|---:|---:|---|
| **Total Rust SLOC** | **`595,127`** | `+2,744` (`+0.5%`) | `659,571` physical `.rs` lines (`380,480` shipped 20 crates [`±0` prod / `±0` unit-int tests] + `214,647` `chip-bdd` [`+2,744`]); WGSL `7,495` SLOC (`±0`); **`0` product-crate edits** & **`0` `.feature` edits** (all `139` features / `1,368` Active scenarios untouched) |
| **Catalog Source Provenance & Step Graph** | **`schema_version = 2` · `118` Rust step files** | New (`p51-m1`–`p51-m2`) | 100% of `1,368` scenarios export exact 1-based `scenario_line` (`Scenario:` or `Examples:` row); 100% of Active steps export normalized `source_file` + `source_line` via `#[track_caller]`; clickable offline-safe GitHub links in [`bdd-step-graph.html`](./bdd-step-graph.html) (`1,034,579` bytes, `--check` verified) |
| **Parallel `bdd-report` Default (`p51-m3`)** | **`4t / prefix-partitioned` (`2.07×–2.18×`)** | `1,195.86s → 547.31s–588.13s` | `46.0%` scenario hit / `40.7%` `Given` reuse (**`99.7%`** of `1t` reuse retained), `3,380.9–3,569.5 MB` Peak RSS (`< 4 GB` ceiling), `3/3` consecutive `3,788/3,788` PASS + `770/770` identical `--trace-json` parity vs `1t` |
| **Single-Pass Release Pipeline (`p51-m4`)** | **`NON_CODE_RELEASE_BUMP` · `16` runs** | **`-53%` to `-58%` driver runs** *(vs. `34–38`)* | Dogfooded live on `v0.51.0`: `scripts/check_release_diff.py --base 173cf75d` exited `0` (`30` allowlisted files), skipping duplicate uninstrumented multi-seed runs; single-pass `bdd_coverage.py --update-ledger` verified `3,788/3,788` PASS + LLVM coverage in `2,028s` (`33m 48s`, incl. `86s` build) |
| **Automated Tests** | **`1,428` `#[test]` + `1,368` BDD + `89` Py** | **`+14`** / `±0` / **`+20`** | **`2,796`** distinct Rust/BDD tests (`1,043` shipped workspace pass `--exclude chip-bdd --test-threads=4`, `363/363` `chip-bdd` lib, **`17/17` `honesty_guards`** at `0` allowlists, `4/4` catalog meta-audits, `21/21` golden G-code snapshots) + **`89/89`** Python tests |
| **4-Driver BDD Parity** | **`3,788 / 3,788`** (`0` NYS · `0` `@ignore`) | `±0` (`0` failed) | Live verified at `v0.51.0` inside single-pass LLVM coverage (`1,066` IP, `853` CLI, `1,099` GUI, `770` MCP; `46.2%` cache hit / `40.8%–40.9%` `Given` reuse; seeds `1` & `2` verified on `173cf75d` = `11,364/11,364` over 3 seeds) |
| **Live 4-Backend BDD Coverage (`Core 18` · LLVM)** | **`80.68%` L · `60.16%` B** | **`±0.00 pp`** *(exact parity)* | **`158,868 / 196,920`** lines & **`25,407 / 42,232`** branches (`All 20`: **`81.04%` L** [`168,019/207,321`] / **`60.11%` B** [`26,121/43,452`]); **`16 / 20` crates `>= 80.0%`**, `5/5` exact proofs (`0` double-counting), `15` history entries |
| **Cyclomatic Complexity & Modularity** | **`4.24`** avg/fn · **`0` files `> 2,500` LOC** | `±0.00` Cx · max `2,420` / `2,449` | All touched/new `chip-bdd` files strictly `<= 1,638` LOC (`parallel_runner.rs` `995`, `parallel_runner_tests.rs` `949`, `lib.rs` `1,638`, `bdd_report.rs` `535`); **`0` new deps** (`cargo deny check` clean across default & `flatpak-portal`) |
| **LLM Token Usage** | **`8.29B`** @HEAD · **`8.29B`** ledger · **`96.0%`** hit | `+40.9M` (`+381.3K` out) | `36,087` calls @HEAD (`51.65M` out); full ledger `8,291,198,986` total / `51.66M` out (`36,098` calls, **`86.8` out tok/SLOC**) across `34` active UTC days |

---

## 0a. Prior Tagged Release Summary — `v0.50.0` (`1d92eb2` · Phase 50 `p50-m1`–`p50-m6` · Single-Source-of-Truth Consolidation & Regression Guards)

| Metric | `1d92eb2` (`v0.50.0`) | `Δ` vs `v0.49.0` (`04181f3`) | Notes |
|---|---:|---:|---|
| **Total Rust SLOC** | **`592,383`** | `+10,951` (`+1.9%`) | `656,520` physical `.rs` lines (`380,480` shipped 20 crates [`+5,380`: `+1,922` prod + `+3,458` unit/int tests] + `211,903` `chip-bdd` [`+5,571`]); WGSL `7,495` SLOC (`+437` for `80`-byte `GpuToolProfile` & `holder_radius_at_dz`) |
| **Gherkin `.feature` Specs** | **`139` files · `1,368` Active scenarios** | **`+5` files · `+36` scenarios** | **`550`** expanded `Scenario Outline:` rows (`+24`), **`0` `@ignore`**, **`0` `@disabled`**, **`0` edits** to all `134` pre-existing `.feature` files (`7,666` Gherkin SLOC, `5.03` active scen/kLOC) |
| **Automated Tests** | **`1,414` `#[test]` + `1,368` BDD + `69` Py** | **`+43`** / **`+36`** / `±0` | **`2,782`** distinct Rust/BDD tests (`1,044` shipped + `370` `chip-bdd` meta/honesty/negative tests + `1,368` Active BDD; `2,781` workspace pass under `--test-threads=4`, `0` failed) + **`69/69`** Python telemetry/coverage/step-graph tests |
| **4-Driver BDD Parity** | **`3,788 / 3,788`** (`0` NYS · `0` `@ignore`) | **`+129` runs/seed** | `1,066/1,066` in-process · `853/853` CLI · `1,099/1,099` GUI · `770/770` MCP (`11,364/11,364` over `CHIP_BDD_SEEDS=3`) |
| **Static Honesty Guards (`honesty_guards/`)** | **`17 / 17` passing** | `±0` (`0` allowlists) | Zero allowlist entries, `0` brittle rule-number citations, `0` unused bindings/variants, `6/6` `p50_negative_tests` passing |
| **BDD Step Reuse & Step Graph** | **`585 / 2,201` (`26.58%`)** · `6,757` steps · **`3.07×`** | **`+0.14 pp`** · `+23` templates (`424`) | `424` parameterized templates matching `3,416 / 6,757` invocations (`50.6%`); exact Rust↔Python parity (`--check-step-stats-parity`) + refreshed [`bdd-step-graph.html`](./bdd-step-graph.html) (`generate_bdd_step_graph.py --check`) |
| **Live 4-Backend BDD Coverage (`Core 18` · LLVM)** | **`80.68%` L · `60.16%` B** | **`+0.37 pp` L · `+0.32 pp` B** | **`158,868 / 196,920` lines** (`+1,517` covered / `+997` new) & **`25,406 / 42,232` branches** (`All 20`: **`81.04%` L** [`168,019/207,321`, `+0.33 pp`] / **`60.11%` B** [`26,120/43,452`, `+0.30 pp`]); **`16 / 20` crates `>= 80.0%`** (`chip-cli 67.52%`, `chip-cad 77.25%`, `chip-gcode 78.62%`, `chip-mcp 78.83%`), `5/5` exact proofs (`0` double-counting), `13` history entries |
| **Cyclomatic Complexity & Modularity** | **`4.24`** avg/fn · **`0` files `> 2,500` LOC** | **`-0.01` Cx** · `max 2,451 → 2,420` | All-time low `4.24` avg/fn; `setups_workholding.rs` (`2,451 → 2,035`), `validation.rs`, `part_placements_card.rs`, `welcome_gallery.rs`, and `geometry_editor.rs` all shrunk via SSOT consolidation (max prod `2,420` `catalog.rs`, max `chip-bdd` `2,449`, `p95` `1,846`); **`0` new deps** (`cargo deny check` clean across default & `flatpak-portal`) |
| **LLM Token Usage** | **`8.25B`** @HEAD · **`8.25B`** ledger · **`96.0%`** hit | `+139.3M` (`+886.6K` out) | `35,882` calls @HEAD (`51.27M` out); full ledger `8,251,784,829` total / `51.29M` out (`35,898` calls, **`86.6` out tok/SLOC**) across `33` active UTC days |

---

## 0a. Prior Tagged Release Summary — `v0.49.0` (`04181f3` · Phase 49 `p49-m1`–`p49-m6` · Unified Tapered Cutting Tool Geometry & Interactive BDD Step Graph)

| Metric | `04181f3` (`v0.49.0`) | `Δ` vs `v0.48.0` (`9b88053`) | Notes |
|---|---:|---:|---|
| **Total Rust SLOC** | **`581,432`** | `+11,531` (`+2.0%`) | `644,319` physical `.rs` lines (`375,100` shipped 20 crates [`+7,288`: `+2,989` prod + `+4,299` unit/int tests] + `206,332` `chip-bdd` [`+4,243`]); WGSL `7,058` SLOC (`+53` for `SHAPE_TAPERED_BALL = 9`) |
| **Gherkin `.feature` Specs** | **`134` files · `1,332` Active scenarios** | **`+3` files · `+17` scenarios** | **`526`** expanded `Scenario Outline:` rows (`+9`), **`0` `@ignore`**, **`0` `@disabled`**, **`0` edits** to all `131` pre-existing `.feature` files (`7,489` Gherkin SLOC, `4.93` active scen/kLOC) |
| **Automated Tests** | **`1,371` `#[test]` + `1,332` BDD + `69` Py** | **`+41`** / **`+17`** / **`+6`** | **`2,703`** distinct Rust/BDD tests (`1,007` shipped + `364` `chip-bdd` meta/honesty/negative tests + `1,332` Active BDD; `2,702` workspace pass, `0` failed) + **`69/69`** Python telemetry/coverage/step-graph tests |
| **4-Driver BDD Parity** | **`3,659 / 3,659`** (`0` NYS · `0` `@ignore`) | **`+59` runs/seed** | `1,033/1,033` in-process · `821/821` CLI · `1,067/1,067` GUI · `738/738` MCP (`10,977/10,977` over `CHIP_BDD_SEEDS=3`) |
| **Static Honesty Guards (`honesty_guards/`)** | **`17 / 17` passing** | `±0` (`0` allowlists) | Zero allowlist entries, `0` brittle rule-number citations, `0` unused bindings/variants, `9/9` `p49_negative_tests` passing |
| **BDD Step Reuse & Step Graph** | **`566 / 2,141` (`26.44%`)** · `6,557` steps · **`3.06×`** | `+0.01 pp` · `+22` templates (`401`) | `401` parameterized templates matching `3,322 / 6,557` invocations (`50.7%`); exact Rust↔Python parity (`--check-step-stats-parity`) + new Rust-backed interactive [`bdd-step-graph.html`](./bdd-step-graph.html) (`generate_bdd_step_graph.py --check`) |
| **Live 4-Backend BDD Coverage (`Core 18` · LLVM)** | **`80.31%` L · `59.84%` B** | `-0.19 pp` L · `-0.37 pp` B | **`157,351 / 195,923` lines** (`+1,309` covered / `+2,089` new) & **`24,974 / 41,732` branches** (`All 20`: **`80.71%` L** [`166,474/206,272`] / **`59.81%` B** [`25,687/42,948`]); **`16 / 20` crates `>= 80.0%`**, `5/5` exact proofs (`0` double-counting), `11` history entries |
| **Cyclomatic Complexity & Modularity** | **`4.25`** avg/fn · **`0` files `> 2,500` LOC** | `+0.01` Cx · `p95` `1,795 → 1,780` | `envelope.rs` & `carvera.rs` split cleanly below `2,000` LOC (max prod `2,451`, max `chip-bdd` `2,449`); **`0` new deps** (`cargo deny check` clean across default & `flatpak-portal`) |
| **LLM Token Usage** | **`8.11B`** @HEAD · **`8.11B`** ledger · **`96.0%`** hit | `+154.0M` (`+1.03M` out) | `35,277` calls @HEAD (`50.39M` out); full ledger `8,109,859,011` total / `50.39M` out (`35,279` calls, **`86.7` out tok/SLOC**) across `33` active UTC days |

---

## 0a. Prior Tagged Release Summary — `v0.48.0` (`9b88053` · Phase 48 `p48-m1`–`p48-m6` · BDD Behavioral Clarity, Outlines, Variables, Caching, & Honest Coverage Baseline)

| Metric | `9b88053` (`v0.48.0`) | `Δ` vs `v0.47.0` (`e9e2036`) | Notes |
|---|---:|---:|---|
| **Product-Crate Diff (`crates/chip-*` excl. `chip-bdd`)** | **`0` Phase 48 edits** | `+33` SLOC (`288eca9` perf test) | Phase 48 itself is strictly test-layer-only (`0` deferred product-code findings across all Wave 2 tracks) |
| **Gherkin `.feature` Specs** | **`131` files · `1,315` Active scenarios** | **`+810` scenarios** (`+160.4%`) | **`517`** expanded `Scenario Outline:` rows, **`68`** randomized `$<name>` variable declarations (including distinct `that is not equal to $<other>` axis pairs), **`0` `@ignore`**, **`0` `@disabled`**, **`0` flagged** (`10.04` scen/feature, `4.91` steps/scen) |
| **4-Driver BDD Parity** | **`3,600 / 3,600`** (`0` NYS · `0` `@ignore`) | **`+1,990` runs/seed** | `1,019/1,019` in-process · `807/807` CLI · `1,050/1,050` GUI · `724/724` MCP (`10,800/10,800` over `CHIP_BDD_SEEDS=3`) |
| **Static Honesty Guards (`honesty_guards/`)** | **`17 / 17` passing** | **`+9` new checks** | **`0` allowlist entries** on all 9 Phase 48 clarity checks (including `no_lifecycle_roundtrip_or_historical_then`); `OpPassModifier <= 92` (from `112`), `fn try_* <= 14` (from `49`), `0` brittle rule-number citations, `0` unused bindings/variants |
| **BDD Step Reuse (Template-Aware)** | **`555 / 2,100` (`26.43%`)** · `6,452` steps · **`3.07×`** | **`+8.26 pp`** · **`+0.35×`** | **`379`** parameterized templates matching `3,266 / 6,452` invocations (`50.6%`); exact Rust↔Python parity (`--check-step-stats-parity`) |
| **Per-Backend `PrefixSnapshot` Caching** | **`38.4%–55.8%` hit · `33.4%–47.8%` `Given` reused** | New (`prefix_cache.rs`) | **`2.18×–2.35×`** faster `Given` on CLI/MCP (`1.28×` combined); **`100%`** ON vs OFF parity |
| **Honest BDD Code Coverage (`Core 18` · LLVM)** | **`80.50%` L · `60.21%` B** | `-1.66 pp` L · `-1.94 pp` B | **`156,042 / 193,834` lines** & **`24,717 / 41,050` branches** (`All 20`: **`80.89%` L** [`165,165/204,183`, `-1.57 pp`] / **`60.17%` B** [`25,430/42,266`]); **`16 / 20` crates `>= 80.0%`**, `5/5` exact proofs (`0` double-counting), `9` history entries, zero coverage padding |
| **Modularity & Dependencies** | **`0` prod files `> 2,500` LOC · `0` new deps** | `avg_fn_cx 4.59 → 4.24` (`-0.35`) | All-time low complexity `4.24`; `cargo deny check` clean (default & `flatpak-portal`); `63/63` Python tests + `331` `chip-bdd` unit/negative tests passing |

### Post-Phase-48 Honest Coverage Gap Table (`v0.48.0` · Crates `< 80.0%` Combined Lines)

Removing smuggled coverage (`nine_square_holes.step` hidden inside scaling, 25-command `CliR2Action` option-stuffing sweeps, 154-call MCP RPC sweeps) without artificial test padding leaves **`16 / 20`** crates at or above `80.0%` (`chip-gui 80.27%`, `chip-sketch 80.43%`, `chip-post 81.41%`, `chip-project 81.79%`, `chip-cam 81.88%`, `chip-stock 83.42%`, `chip-bvh 83.54%`, `chip-mesh-io 84.64%`, `chip-tools 84.71%`, `chip-geom2d 85.49%`, `chip-cl 85.91%`, `chip-sim 86.32%`, `chip-demos 87.74%`, `chip-math 88.75%`, `chip-fixtures 89.45%`, `chip-machines 97.27%`) and transparently exposes the exact `4` crates below `80.0%` for clean follow-up:

| Crate | Honest Combined Lines (`Δ` vs `v0.47.0`) | Branches | Primary Uncovered Modules (`missed lines`) | Follow-Up Recommendation |
| :--- | ---: | ---: | :--- | :--- |
| `chip-cli` | **`66.50%`** (`9,592/14,424`, `-14.67 pp`) | `51.91%` | `docgen/{render_html,mod,render_md}.rs` (`-1,452`, `0%`), `commands/{sketch,validate_sim_build,op,setup/stock_wcs,author_util}.rs` (`-1,394`) | `docgen/*` & arg-parse errors → `chip-cli` `#[cfg(test)]` unit tests; distinct missing CLI subcommands → single-target BDD scenarios |
| `chip-cad` | **`77.25%`** (`7,028/9,098`, `-2.86 pp`) | `53.82%` | `step_periodic/{planar,unwrap_chart,bounded_surface,periodic_surface,edge_trim}.rs` (`-974`), `compose.rs` (`-342`), `transform.rs` (`-163`) | Low-level periodic UV/trimming & composition edge branches → `chip-cad` unit tests; perforated planar B-Rep import → dedicated honest BDD scenario |
| `chip-gcode` | **`79.43%`** (`1,834/2,309`, `-1.12 pp`) | `63.85%` | `parser.rs` (`-264`), `lexer.rs` (`-133`), `comments.rs` (`-34`) | Lexer/parser token corners → `chip-gcode` unit tests; controller dialect variants → `Scenario Outline` rows |
| `chip-mcp` | **`79.82%`** (`8,639/10,823`, `-1.10 pp`) | `57.87%` | `executor/{setups_workholding,project_cad,ops_pipeline,sim_parity,mod,backplot,tools_profiles}.rs` (`-1,899`), `transport/http.rs` (`-187`) | JSON-RPC schema/HTTP transport edge errors → `chip-mcp` unit tests; missing user tool workflows → single-target BDD scenarios |

---

## 0a. Prior Tagged Release Summary — `v0.47.0` (`e9e2036` · Phase 47 `p47-m1`–`p47-m6` + 4 Showcase Samples & Perf)

| Metric | `e9e2036` (`v0.47.0`) | `Δ` vs `v0.46.0` (`6efcd71`) | Notes |
|---|---:|---:|---|
| **Total Rust SLOC** | **`540,645`** | `+21,287` (`+4.1%`) | `600,397` physical `.rs` lines (`367,779` shipped 20 crates [`+15,349`: `+10,802` prod + `+4,547` unit/int tests] + `172,866` `chip-bdd` [`+5,938`]) |
| **Gherkin `.feature` Specs** | **`4,306` SLOC** | `+161` (`+3.9%`) | **`131`** `.feature` files (`+5` new, `1` user-approved Welcome View update, `125` untouched) · **`505`** Active scenarios (`+19`), **`0` `@ignore`**, `0` `@disabled` (`6.17` avg steps/scen, `1.89` active scen/kLOC) |
| **Automated Tests** | **`1,279` `#[test]` + `505` BDD + `60` Py** | **`+54`** / **`+19`** / `±0` | **`1,784`** distinct Rust/BDD tests (`978` shipped + `301` `chip-bdd` meta/honesty/negative tests + `505` Active BDD) + **`60/60`** Python telemetry/coverage tests |
| **4-Driver BDD Parity** | **`1,610 / 1,610`** (`0` NYS · `0` `@ignore`) | **`+51` runs** | `449/449` in-process · `352/352` CLI · `464/464` GUI · `345/345` MCP (`4,830` executions across `CHIP_BDD_SEEDS=3`) |
| **BDD Code Coverage (`Core 18` · LLVM)** | **`82.16%` L · `62.15%` B** | `-0.25 pp` L · `-0.35 pp` B | **`159,256 / 193,834` lines** (`+5,898` covered / `+7,733` new) & **`25,512 / 41,050` branches** (`All 20`: **`82.46%` L** [`168,379/204,183`] / **`62.05%` B** [`26,225/42,266`]); **ALL `20 / 20` crates `>= 80.0%` lines** (`80.11%`–`97.59%`), `5/5` exact proofs (`0` double-counting), `7` history entries |
| **Cyclomatic Complexity** | `55,583` total · **`4.59`** avg/fn | `+2,370` · **`-0.01`** | Improved further (`4.60 → 4.59` avg/fn, well below `4.75` watch ceiling) |
| **Modularity (`2,500` LOC Ceiling)** | **`0` shipped / `0` `chip-bdd` `> 2.5k`** | `max bdd` `2,498 → 2,301` (`-197`) | Max shipped `setups_workholding.rs` (`2,451` LOC untouched); `driver/mod.rs` split `2,498 → 1,719` LOC (`-779`), `p95` `1,763 → 1,795` |
| **BDD Step Reuse (Template-Aware)** | **`208 / 1,145` (`18.17%`)** · `3,116` steps · **`2.72×`** | `+5` reused · `+3` templates (`127`) | Exact Rust↔Python parity verified (`--check-step-stats-parity`); `8/8` `honesty_guards.rs` passing (zero allowlist additions) |
| **LLM Token Usage** | **`7.44B`** @HEAD · **`7.44B`** ledger · **`96.0%`** hit | `+287.7M` (`+1.50M` out) | `32,808` calls @HEAD (`45.77M` out); full ledger `7,443,531,096` total / `45.78M` out (`32,818` calls, **`84.7` out tok/SLOC** vs `85.3` at `v0.46.0`) across `30` active UTC days |

---

## 0a. Prior Tagged Release Summary — `v0.46.0` (`6efcd71` · Phase 46 `p46-m1`–`p46-m5`)

| Metric | `6efcd71` (`v0.46.0`) | `Δ` vs `v0.45.0` (`8c8ce79`) | Notes |
|---|---:|---:|---|
| **Total Rust SLOC** | **`519,358`** | `+11,730` (`+2.3%`) | `576,846` physical `.rs` lines (`352,430` shipped 20 crates [`+6,497`: `3,584` prod + `2,913` unit/int tests] + `166,928` `chip-bdd` [`+5,233`]) |
| **Gherkin `.feature` Specs** | **`4,145` SLOC** | `+101` (`+2.5%`) | **`126`** `.feature` files (`+4` new, `0` edits to `122` pre-existing) · **`486`** Active scenarios (`+17`), **`0` `@ignore`**, `0` `@disabled` (`6.17` avg steps/scen, `1.90` active scen/kLOC) |
| **Automated Tests** | **`1,225` `#[test]` + `486` BDD + `60` Py** | **`+46`** / **`+17`** / `±0` | **`1,711`** distinct Rust/BDD tests (`929` shipped + `296` `chip-bdd` meta/honesty/negative tests + `486` Active BDD) + **`60/60`** Python telemetry/coverage tests |
| **4-Driver BDD Parity** | **`1,559 / 1,559`** (`0` NYS · `0` `@ignore`) | **`+47` runs** | `439/439` in-process · `341/341` CLI · `445/445` GUI · `334/334` MCP across `CHIP_BDD_SEEDS=3` |
| **BDD Code Coverage (`Core 18` · LLVM)** | **`82.41%` L · `62.50%` B** | `-0.10 pp` L · `-0.07 pp` B | **`153,358 / 186,101` lines** (`+1,996` covered / `+2,653` new) & **`24,406 / 39,048` branches** (`All 20`: **`82.99%` L** [`162,370/195,649`] / **`62.51%` B** [`25,131/40,206`]); **ALL `20 / 20` crates `>= 80.0%` lines** (`80.27%`–`97.59%`), `5/5` exact proofs (`0` double-counting), `5` history entries |
| **Cyclomatic Complexity** | `53,213` total · **`4.60`** avg/fn | `+990` · **`-0.02`** | Continued workspace complexity reduction (`4.62 → 4.60`, well below `4.75` watch ceiling) |
| **Modularity (`2,500` LOC Ceiling)** | **`0` shipped / `0` `chip-bdd` `> 2.5k`** | `p95` `1,758 → 1,763` (`+5`) | Max shipped `setups_workholding.rs` (`2,451` LOC, `app/mod.rs` untouched at `2,424`), max `chip-bdd` `driver/mod.rs` (`2,498` LOC) |
| **BDD Step Reuse (Template-Aware)** | **`203 / 1,072` (`18.94%`)** · `2,999` steps · **`2.80×`** | `+5` reused · `124` templates | Exact Rust↔Python parity verified (`--check-step-stats-parity`); `8/8` `honesty_guards.rs` passing |
| **LLM Token Usage** | **`7.15B`** @HEAD · **`7.16B`** ledger · **`96.0%`** hit | `+153.2M` (`+798K` out) | `31,625` calls @HEAD (`44.27M` out); full ledger `7,156,794,742` total / `44.28M` out (`31,642` calls, **`85.3` out tok/SLOC** vs `85.7` at `v0.45.0`) across `29` active UTC days |

---

## 0b. Prior Tagged Release Summary — `v0.45.0` (`8c8ce79` · Phase 45 `p45-m1`–`p45-m8`)

| Metric | `8c8ce79` (`v0.45.0`) | `Δ` vs `v0.44.0` (`2fec6f3`) | Notes |
|---|---:|---:|---|
| **Total Rust SLOC** | **`507,628`** | `+50,946` (`+11.2%`) | `564,006` physical `.rs` lines (`345,933` shipped 20 crates [`+1,840`] + `161,695` `chip-bdd` [`+49,106`]); `96.4%` of Phase 45 growth is honest `chip-bdd` drivers/steps/Rule 4 negative tests |
| **Gherkin `.feature` Specs** | **`4,044` SLOC** | `+1,247` (`+44.6%`) | **`122`** `.feature` files (`+26` new) · **`469`** Active scenarios (`+177`), **`0` `@ignore`**, `0` `@disabled` (`6.26` avg steps/scen, `1.86` active scen/kLOC) |
| **Automated Tests** | **`1,179` `#[test]` + `469` BDD + `60` Py** | **`+111`** / **`+177`** / `±0` | **`1,648`** distinct Rust/BDD tests (`888` shipped + `291` `chip-bdd` meta/honesty tests + `469` Active BDD) + **`60/60`** Python telemetry/coverage tests |
| **4-Driver BDD Parity** | **`1,512 / 1,512`** (`0` NYS · `0` `@ignore`) | **`+449` runs** | `429/429` in-process · `331/331` CLI · `428/428` GUI · `324/324` MCP across `CHIP_BDD_SEEDS=3` |
| **BDD Code Coverage (`Core 18` · LLVM)** | **`82.51%` L · `62.57%` B** | **`+9.42 pp` L · `+9.22 pp` B** | **`151,362 / 183,448` lines** & **`24,155 / 38,602` branches** (`All 20`: **`83.10%` L** [`+8.95 pp`, `160,374/192,996`] / **`62.58%` B** [`+8.96 pp`, `24,880/39,760`]); **ALL `20 / 20` crates `>= 80.0%` lines** (`80.27%`–`97.59%`), `5/5` exact proofs (`0` double-counting), `4` history entries |
| **Cyclomatic Complexity** | `52,223` total · **`4.62`** avg/fn | `+4,791` · **`-0.08`** | Further reduced workspace average complexity (`4.70 → 4.62`, well below `4.75` watch ceiling) |
| **Modularity (`2,500` LOC Ceiling)** | **`0` shipped / `0` `chip-bdd` `> 2.5k`** | `p95` `1,771 → 1,758` (`-13`) | Max shipped `app/mod.rs` (`2,424` LOC, untouched), max `chip-bdd` `driver/mod.rs` (`2,481` LOC) |
| **BDD Step Reuse (Template-Aware)** | **`198 / 1,025` (`19.32%`)** · `2,935` steps · **`2.86×`** | `+57` reused · `+40` templates (`124`) | Honest Rules 8–9 split replaced coarse Phase 44 macros with literal atomic single-behavior scenarios (exact Rust↔Python parity verified) |
| **LLM Token Usage** | **`7.00B`** @HEAD · **`7.00B`** ledger · **`96.0%`** hit | `+702.3M` (`+2.92M` out) | `30,611` calls @HEAD (`43.47M` out); full ledger `7,003,466,005` total / `43.48M` out (`30,635` calls, **`85.7` out tok/SLOC** vs `88.8` at `v0.44.0`) across `27` active UTC days |

---

## 1. Prior Baseline Reference — Snapshot Summary at `v0.44.0` (`2fec6f3`)

| Metric | `2fec6f3` (`v0.44.0`) | `Δ` vs `v0.43.0` (`026c0a7`) | `Δ` vs `v0.42.0` (`6d84e03`) | Notes |
|---|---:|---:|---:|---|
| **Total Rust SLOC** | **`456,682`** | `+31,199` (`+7.3%`) | `+31,199` (`+7.3%`) | `507,408` physical `.rs` lines (`344,093` shipped 20 crates + `112,589` `chip-bdd`); `89.9%` of Phase 44 Rust growth (`+28,059` SLOC) is `chip-bdd` 4th-driver + behavioral expansion, with only `+3,140` SLOC across shipped crates (`chip-mcp` `+2,443`, `chip-gui` `+559`) |
| **Shipped-Crate Rust SLOC** | `344,093` | `+3,140` (`+0.9%`) | `+3,140` (`+0.9%`) | `20` shipped crates (`0` new Rust dependencies; `0` `cargo deny` errors across default + `flatpak-portal`) |
| **BDD Harness (`chip-bdd`) SLOC** | `112,589` | **`+28,059`** (`+33.2%`) | `+28,059` (`+33.2%`) | Single-binary `bdd-report` (`cfg(test) = false`) links all `20` workspace libraries directly across **4 drivers** (`in-process`, `cli`, `gui`, `mcp`) with zero child subprocess spawns |
| **WGSL Shader SLOC** | `7,005` | `±0` (`0.0%`) | `±0` (`0.0%`) | Across `7` `.wgsl` compute & render shaders (WebGPU `8/8` storage-buffer ceiling & Windows DX12/FXC hardening intact) |
| **Gherkin `.feature` Specs** | `2,797` SLOC | **`+485`** (`+21.0%`) | `+485` (`+21.0%`) | **`96`** `.feature` files (`+13` new) · **`292`** active scenarios (`+52`), **`0` `@ignore`**, `0` `@disabled` (`6.87` avg steps/scenario; **`0` of `83` pre-existing `.feature` files modified** under `behavior/RULES.md` Rule 5) |
| **Docs & Specs Lines** | `29,823` | **`+897`** (`+3.1%`) | `+1,445` (`+5.1%`) | Non-empty Markdown lines across `docs/`, `skills/`, `specs/`, `plans/`, `behavior/`, `BACKLOG.md`, `PLANNING.md`, & root docs (Phase 44 plans, `specs/10-roadmap.md`, `specs/12-behavior-testing.md`, `specs/13-mcp-automation.md`, `AGENTS.md`, `DEVELOPMENT.md`) |
| **Source Files** | `743` | **`+39`** (`+5.5%`) | `+39` (`+5.5%`) | `736` `.rs` + `7` `.wgsl` (plus `96` `.feature` = `839` Rust/WGSL/Gherkin files, plus generalized `scripts/bdd_coverage.py`, `scripts/tests/`, & `schema_version = 2` `docs/bdd-coverage.json`) |
| **Workspace Crates** | `21` | `±0` | `±0` | `20` non-BDD library crates (`18` core production + `2` built-in samples/fixtures) + `chip-bdd`; **`0` new dependencies**; **`0` `cargo deny` errors** (default + `flatpak-portal`) |
| **Design Surface** | `10` traits · `1,837` types · `10,100` fns | `±0` · `+103` · `+800` | `±0` · `+103` · `+800` | Average function length **`45.2` SLOC/fn** (`-0.6` SLOC/fn) |
| **Automated Tests** | `1,068` `#[test]` + `292` BDD + `60` Py | **`+42`** / **`+52`** / **`+9`** | `+42` / `+52` / `+48` | **`1,360`** distinct Rust/BDD tests (`881` shipped `#[test]` + `187` `chip-bdd` meta-tests + `292` BDD scenarios) + **`60`** deterministic Python telemetry & N-backend coverage tests (`60/60` passing) |
| **4-Driver BDD Parity** | **`1,063 / 1,063`** (`0` NYS · `0` `@ignore`) | **`+376` runs** (`+1` driver!) | `+376` runs | `292/292` in-process · `244/244` CLI · `288/288` GUI · **`239/239` MCP**; enforced in `--release` CI/release gate (`bdd-report --driver all --fail-on-unsupported --fail-on-ignored`) |
| **BDD Code Coverage (`Core 18` · LLVM)** | **`73.09%` L · `53.35%` B** | **`+21.45 pp` L · `+13.30 pp` B** | **4-Backend Lift!** | **`133,432 / 182,552` lines** & **`20,541 / 38,504` branches** (`All 20`: **`74.15%` L** [`+24.27 pp`] / **`53.62%` B** [`+14.48 pp`]; `chip-mcp`: **`75.27%` L** [`+49.35 pp`]); `schema_version = 2` weighted inclusion-exclusion verified (**`0` double-counting**) in [`docs/bdd-coverage.json`](./bdd-coverage.json) |
| **BDD Step Reuse (Template-Aware)** | **`141 / 613` (`23.00%`)** · `2,007` steps · **`3.27×`** | `+21` reused (`-0.08 pp` · **`+0.09×`**) | `+21` reused (`-0.08 pp` · `+0.09×`) | **`84`** parameterized templates (`+15`) match **`1,154`** invocations (`57.5%`); **`1,535 / 2,007` (`76.5%`)** of all invocations reuse canonical steps (`+0.7 pp` share despite `+52` scenarios; Rust↔Python parity verified) |
| **BDD Behavioral Coverage** | **`96` features · `292` scen · `1.16`/kLOC** | **`+13`** · **`+52`** · **`+0.20`/kLOC** | `+13` · `+52` · `+0.20`/kLOC | `3.04` scen/feature · `6.87` steps/scen across `9` functional areas (`cam` `38.4%`, `gui` `15.1%`, `setups` `13.7%`, `simulation` `8.2%`, `cad` `7.5%`, `automation` `4.5%`, `post` `4.5%`, `project` `4.1%`, `sketches` `4.1%`) |
| **Verification SLOC** | `207,855` (`45.2%` of Rust+Gherkin) | **`+28,916`** (`+3.7 pp`) | `+28,916` (`+3.7 pp`) | `92,469` unit/integration test SLOC (`20.2%`) + `112,589` `chip-bdd` + `2,797` `.feature` — **`0.83:1`** verification-to-production ratio (`251,624` prod SLOC) |
| **Cyclomatic Complexity** | `47,432` total · **`4.70`** avg/fn | `+3,077` · **`-0.07`** | `+3,077` · **`-0.07`** | **Pulled back below the `4.75` watch ceiling (`4.77 → 4.70`, `-0.07`)!** Modular `chip-bdd` domain builders and clean `chip-mcp` handlers improved workspace-wide average complexity |
| **Max Prod File LOC (shipped)** | **`2,424`** (`app/mod.rs`) | `±0` | `±0` | **`-44.9%` below historical peak (`4,399`)**; **`0` shipped files exceed `2,500` LOC** (`app/mod.rs` `2,424` LOC / `-76` margin, `pocket2d.rs` `2,405` LOC / `-95` margin, `envelope.rs` `2,370` LOC / `-130` margin) |
| **P95 / Avg Prod File LOC** | **`1,771`** / **`686.3`** | `+17` / `+3.4` | `+17` / `+3.4` | Zero files `> 2,500` LOC; `chip-mcp/src/executor/setups_workholding.rs` (`2,201` LOC) entered top 6 with `p44-m1` parity updates |
| **Max `chip-bdd` File LOC** | **`2,079`** (`builders/model_archetypes.rs`) | `+30` | `+30` | **`0` `chip-bdd` files exceed `2,500` LOC** across `200` harness `.rs` files (`421` LOC headroom) |
| **Largest File Overall** | **`2,936`** (`project_integration.rs`) | **`±0`** | **`±0`** | Traditional integration test file (`crates/chip-project/tests/project_integration.rs`, `25` tests) |
| **LLM Token Usage** | **`6.30B`** @HEAD · **`6.30B`** ledger · **`96.1%`** hit | `+334.6M` (`+1.71M` out) | `+362.1M` (`+2.03M` out) | `27,856` calls through `2fec6f3` (`40.53M` out, `6.01B` cache read, `244.1M` in); full aggregate ledger ([`token-usage.json`](./token-usage.json)) reaches **`6.30B`** total / **`40.54M`** out (`27,869` calls, **`88.8` out tok/SLOC**) across `25` active UTC days |

> **Methodology note:** Extracted deterministically across all `540` first-parent commits (`6441f7e → 2fec6f3`) via [`scripts/update_progression.py`](../scripts/update_progression.py) using the same stateful Rust/WGSL comment+string lexer, brace-matched inline `#[cfg(test)] mod` scanner, template-aware BDD step canonicalization matching `chip-bdd`'s `StepRegistry` (`--check-step-stats-parity` passes 100% against `bdd-report --step-stats --json`), offline N-backend BDD coverage ledger verification (`--check-coverage-ledger` passes 100% against `schema_version = 2` `docs/bdd-coverage.json`), and per-area BDD behavioral coverage extraction (`behavior/<area>/*.feature`). `Δ vs v0.43.0` (`026c0a7`) isolates the `10` commits of **Phase 44 (`v0.44.0`)** (`4da8d5f..2fec6f3`: `v0.43.0` progression sync `4da8d5f`, Phase 44 plans + `52` incoming `@ignore` scenarios across `13` new `.feature` files `83255d1`, N-backend `schema_version = 2` coverage engine & dashboard `p44-m2` `d676fc2`, `chip-mcp` 28 parity fixes & `DriverKind::Mcp` 4th BDD backend `p44-m1` `e6271e6`, desktop GUI inspectors/modals/shortcuts/gizmos BDD `p44-m6` `60c5b32`, CAM/advisor/post/backplot BDD `p44-m3` `68f9d6a`, complete CLI subcommand parity BDD `p44-m5` `24f133f`, mesh/sketches/persistence/periodic-CAD/GPU-sim/samples BDD `p44-m4` `72ed07a`, live 4-backend LLVM `23.1.5` capture + spec/docs sync `p44-m7` `5c64287`, and version bump `2fec6f3`). Combined Rust verification SLOC reaches **`205,058`** (`44.9%` of all Rust SLOC) — or **`207,855` SLOC** (`45.2%`) including Gherkin `.feature` files — guarding `251,624` SLOC of shipped non-test Rust code (**`0.83:1`** ratio).

---

## 2. Progression Over Time

### Daily Velocity & Quality Trajectory (Nov 17 – Dec 14, 2026)

| Date (UTC) | Commits | Δ Rust SLOC | Total SLOC | Δ Milestones | `#[test]` Fns | BDD Scenarios | Unit Test % | Total Verif % | Avg Cx/Fn | Max Prod File | P95 Prod File |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 2026-11-17 | 10 | +24,759 | 24,759 | +3 (`3`) | 27 | 0 | 7.4% | 7.4% | 5.44 | 2,461 | 1,077 |
| 2026-11-18 | 20 | +28,335 | 53,094 | +6 (`9`) | 57 | 0 | 9.6% | 9.6% | 5.82 | 1,458 | 1,160 |
| 2026-11-19 | 15 | +7,742 | 60,836 | +6 (`15`) | 75 | 0 | 9.7% | 9.7% | 5.43 | 2,217 | 1,207 |
| 2026-11-20 | 53 | +28,947 | 89,783 | +22 (`37`) | 144 | 0 | 13.4% | 13.4% | 5.53 | 3,952 | 1,383 |
| 2026-11-21 | 33 | +17,604 | 107,387 | +12 (`49`) | 205 | 0 | 16.3% | 16.3% | 5.44 | 4,305 | 1,591 |
| 2026-11-22 | 38 | +51,051 | 158,438 | +18 (`67`) | 313 | 0 | 20.7% | 20.7% | 5.29 | 3,552 | 1,504 |
| 2026-11-23 | 47 | +26,028 | 184,466 | +15 (`82`) | 416 | 0 | 24.3% | 24.3% | 5.50 | 4,339 | 1,792 |
| 2026-11-24 | 27 | +21,472 | 205,938 | +7 (`89`) | 465 | 0 | 26.4% | 26.4% | 5.57 | 4,345 | 1,848 |
| 2026-11-25 | 23 | +17,381 | 223,319 | +7 (`96`) | 503 | 0 | 26.4% | 26.4% | 5.69 | 4,345 | 2,072 |
| 2026-11-26 | 2 | -625 | 222,694 | +0 (`96`) | 503 | 0 | 26.5% | 26.5% | 5.73 | 4,335 | 2,072 |
| 2026-11-27 | 3 | -196 | 222,498 | +2 (`98`) | 513 | 0 | 26.7% | 26.7% | 5.66 | 4,398 | 1,906 |
| 2026-11-28 | 9 | +1,429 | 223,927 | +2 (`100`) | 521 | 0 | 26.9% | 26.9% | 5.56 | 2,157 | 1,464 |
| 2026-11-29 | 16 | +3,879 | 227,806 | +0 (`100`) | 545 | 0 | 27.4% | 27.4% | 5.50 | 2,157 | 1,518 |
| 2026-11-30 | 29 | +54,032 | 281,838 | +5 (`105`) | 602 | 161 | 19.2% | 35.9% | 5.15 | 2,535 | 1,569 |
| 2026-12-01 | 17 | +15,658 | 297,496 | +5 (`110`) | 634 | 165 | 19.6% | 36.1% | 5.15 | 3,008 | 1,655 |
| 2026-12-02 | 26 | +6,235 | 303,731 | +9 (`119`) | 682 | 165 | 20.4% | 36.7% | 5.00 | 2,305 | 1,650 |
| 2026-12-03 | 5 | +900 | 304,631 | +0 (`119`) | 685 | 165 | 20.5% | 36.6% | 5.00 | 2,305 | 1,647 |
| 2026-12-04 | 8 | +7,129 | 311,760 | +4 (`123`) | 708 | 169 | 20.9% | 37.2% | 5.03 | 2,511 | 1,720 |
| 2026-12-05 | 27 | +25,591 | 337,351 | +12 (`135`) | 787 | 176 | 21.9% | 38.1% | 5.03 | 3,039 | 1,825 |
| 2026-12-06 | 56 | +34,719 | 372,070 | +10 (`145`) | 866 | 190 | 22.1% | 38.5% | 4.83 | 2,219 | 1,673 |
| 2026-12-07 | 17 | +10,057 | 382,127 | +5 (`150`) | 899 | 198 | 22.3% | 39.1% | 4.74 | 2,370 | 1,676 |
| 2026-12-08 | 17 | +8,958 | 391,085 | +10 (`160`) | 939 | 202 | 21.9% | 40.5% | 4.71 | 2,370 | 1,676 |
| 2026-12-09 | 16 | +9,468 | 400,553 | +5 (`165`) | 974 | 222 | 21.9% | 41.6% | 4.73 | 2,405 | 1,682 |
| 2026-12-13 | 24 | +54,385 | 454,938 | +16 (`181`) | 1,068 | 292 | 20.3% | 45.0% | 4.69 | 2,424 | 1,771 |
| **2026-12-14** | **2** | **+1,744** | **456,682** | **+1 (`182`)** | **1,068** | **292** | **20.2%** | **45.2%** | **4.70** | **2,424** | **1,771** |

### 21-Crate Architecture Breakdown at `v0.44.0` (`2fec6f3`)

| Crate | `2fec6f3` SLOC | Share | `Δ` vs `026c0a7` (`v0.43.0`) | Combined BDD Cov (`L` / `B`) | Primary Change in `v0.44.0` (`4da8d5f → 2fec6f3`) |
|---|---:|---:|---:|---:|---|
| **`chip-bdd`** | **112,589** | **24.7%** | **`+28,059`** | *(harness)* | Added `DriverKind::Mcp` (`driver/mcp/`), `52` Active scenarios across `13` new `.feature` files (`1,063/1,063` 4-driver parity, `0` NYS, `0` `@ignore`), `15` new templates, `+38` meta-tests (`149 → 187`), & deep behavioral handlers (`p44-m1`, `p44-m3–m7`) |
| **`chip-gui`** | **105,310** | **23.1%** | **`+559`** | `63.53%` / `39.99%` | Headless GUI inspection/testing hooks (`app/mod.rs` untouched at `2,424` LOC!) supporting `15` new GUI inspector/modal/shortcut/gizmo scenarios (`p44-m6`, **`+32.37 pp` L**) |
| `chip-cam` | 64,138 | 14.0% | `±0` | `79.53%` / `60.67%` | Unchanged production code; lifted `+8.57 pp` L / `+7.56 pp` B via `p44-m3` 3D Pencil, Rotary Wrap, Face Mill / Spot Drill / Bull-Nose, pass/linking modifiers, & Advisor BDD |
| `chip-cli` | 30,112 | 6.6% | `+7` | `71.98%` / `53.24%` | Minimal diagnostic parity fix; lifted `+30.62 pp` L via `p44-m5` complete CLI subcommand parity BDD suite |
| `chip-project` | 27,991 | 6.1% | `+15` | `74.86%` / `55.66%` | Minor persistence/migration check polish; lifted `+4.62 pp` L via `p44-m4` schema migration & `.chipz` security BDD |
| `chip-stock` | 23,673 | 5.2% | `±0` | `79.24%` / `70.12%` | Unchanged production code; lifted `+14.37 pp` L / `+6.93 pp` B via `p44-m4` CPU-vs-GPU Vulkan parity & scrub BDD |
| **`chip-mcp`** | **15,802** | **3.5%** | **`+2,443`** | **`75.27%` / `53.76%`** | Closed `28` targeted schema and structured-JSON response parity gaps across existing `49` core MCP tools (`0` new tools added; `58` total), plus `+4` unit tests (`p44-m1`; **`+49.35 pp` L**!) |
| `chip-cad` | 15,598 | 3.4% | `+1` | `70.97%` / `48.54%` | Lifted `+31.41 pp` L / `+25.47 pp` B via `p44-m4` periodic B-Rep, exact-`f64` measurements, & mesh import BDD |
| `chip-sim` | 11,793 | 2.6% | `+60` | `84.70%` / `72.10%` | Minor backplot/timeline telemetry fix; lifted `+5.21 pp` L / `+4.51 pp` B via `p44-m3` & `p44-m4` |
| `chip-demos` | 8,884 | 1.9% | `±0` | `94.20%` / `61.27%` | Unchanged; lifted **`+84.54 pp` L / `+55.68 pp` B** via `p44-m4` built-in sample catalog BDD |
| `chip-tools` | 8,777 | 1.9% | `-1` | `80.43%` / `55.44%` | Lifted `+5.93 pp` L via `p44-m3` & `p44-m5` |
| `chip-machines` | 5,060 | 1.1% | `±0` | `97.05%` / `58.33%` | Highest combined line coverage across workspace (`97.05%` L) |
| `chip-sketch` | 4,791 | 1.0% | `+19` | `76.38%` / `61.18%` | Lifted `+30.97 pp` L via `p44-m4` sketch primitives, expressions, typography, & DXF/SVG vector BDD |
| `chip-post` | 3,937 | 0.9% | `+37` | `80.93%` / `65.97%` | Extended WCS validation / Carvera 4-axis parity polish; lifted `+5.06 pp` L via `p44-m3` |
| `chip-gcode` | 3,739 | 0.8% | `±0` | `74.66%` / `61.78%` | Unchanged; lifted `+14.89 pp` L / `+12.61 pp` B via `p44-m3` backplot dialects & fault injection BDD |
| `chip-geom2d` | 3,347 | 0.7% | `±0` | `85.45%` / `63.64%` | Stable (`+0.92 pp` L) |
| `chip-fixtures` | 3,155 | 0.7% | `±0` | `94.91%` / `65.69%` | Unchanged; lifted **`+56.81 pp` L** via workholding & sample catalog BDD |
| `chip-bvh` | 2,790 | 0.6% | `±0` | `83.29%` / `65.14%` | Stable (`+2.39 pp` L) |
| `chip-math` | 2,506 | 0.5% | `±0` | `73.76%` / `61.74%` | Stable (`+2.46 pp` L) |
| `chip-cl` | 1,476 | 0.3% | `±0` | `82.55%` / `54.88%` | Unchanged; lifted `+10.71 pp` L |
| `chip-mesh-io` | 1,214 | 0.3% | `±0` | `63.83%` / `59.92%` | Unchanged; lifted **`+45.31 pp` L / `+46.43 pp` B** via `p44-m4` STL/OBJ/3MF mesh format & error BDD |

### `v0.43.0` → `v0.44.0` Commit-by-Commit Audit (`4da8d5f..2fec6f3`, 10 Commits)

| Commit | Track / MS | Δ Rust SLOC (Phys) | Δ `.rs` Files | Δ `#[test]` (Test SLOC) | Δ BDD (`@ignore`) | BDD Reuse (`Unique` · `Ratio`) | Avg Cx/Fn | Max Prod / Max BDD | Key Engineering Changes |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| `4da8d5f` | Prog Docs | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `23.1%` (`520` · `3.18×`) | `4.77` | `2,424` / `2,049` | Updated progression dashboard, aggregate token ledger, & analysis for `v0.43.0` (`026c0a7`) |
| `83255d1` | Ph 44 Plan | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`52`) | `18.4%` (`705` · `2.85×`) | `4.77` | `2,424` / `2,049` | Scheduled Phase 44 (`plans/p044-mcp-bdd-driver-and-coverage/`, `specs/10-roadmap.md`, `BACKLOG.md`) & authored `52` incoming `@ignore` scenarios across `13` new `.feature` files (`0` edits to `83` existing) |
| `d676fc2` | **`p44-m2`** | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`52`) | `18.4%` (`705` · `2.85×`) | `4.77` | `2,424` / `2,049` | Generalized `scripts/bdd_coverage.py`, `docs/bdd-coverage.json` (`schema_version = 2`), `update_progression.py`, `progression.html`, & CI to N-backend coverage with weighted inclusion-exclusion proofs (`60/60` Python tests) |
| `e6271e6` | **`p44-m1`** | `+9,212` (`+9,966`) | `+13` | `+9` (`+336`) | **`+4`** (`48`) | `18.8%` (`701` · `2.86×`) | `4.75` | `2,424` / `2,075` | Closed `28` `chip-mcp` schema/JSON parity gaps, added `DriverKind::Mcp` 4th BDD backend over `McpServer::handle_request`, expanded CI `bdd-suite` to 4 drivers, & untagged `4` MCP full-surface scenarios |
| `60c5b32` | **`p44-m6`** | `+5,087` (`+5,709`) | `+5` | `+5` (`+0`) | **`+15`** (`33`) | `19.9%` (`677` · `2.96×`) | `4.72` | `2,424` / `2,075` | Wired headless `egui`/`wgpu` desktop inspectors, managers, modals, shortcuts, command palette, & viewport gizmos across `chip-bdd` & untagged `15` GUI scenarios |
| `68f9d6a` | **`p44-m3`** | `+4,893` (`+5,416`) | `+5` | `+15` (`+36`) | **`+13`** (`20`) | `20.8%` (`653` · `3.07×`) | `4.72` | `2,424` / `2,075` | Expanded `StepParam` templates for 3D Pencil, Rotary Wrap, Face Mill / Spot Drill / Bull-Nose, pass modifiers, Advisor hazards/fixes, Carvera post dialects, & backplot faults (`+13` scenarios) |
| `24f133f` | **`p44-m5`** | `+3,318` (`+3,705`) | `+6` | `+8` (`+0`) | **`+6`** (`14`) | `21.1%` (`648` · `3.10×`) | `4.71` | `2,424` / `2,075` | Implemented complete headless `chipcutter` CLI subcommand, flag, JSON-contract, & exit-code parity BDD suite (`+6` scenarios) while preserving the `768 KiB` Windows CLI stack guard |
| `72ed07a` | **`p44-m4`** | `+6,945` (`+7,641`) | `+9` | `+5` (`+0`) | **`+14`** (`0`) | **`23.0%` (`613` · `3.27×`)** | `4.69` | `2,424` / `2,079` | Wired STL/OBJ/3MF mesh formats & errors, 2D sketches/DXF/SVG vectors, legacy schema migration & `.chipz` security, CPU-vs-GPU Vulkan stock sim parity, periodic B-Rep/measurements, & built-in sample catalog (`+14` scenarios → `0` `@ignore`) |
| `5c64287` | **`p44-m7`** | `+1,744` (`+1,888`) | `+1` | `±0` (`+0`) | `±0` (`0`) | `23.0%` (`613` · `3.27×`) | `4.70` | `2,424` / `2,079` | Parallelized isolated coverage drivers (`RAYON_NUM_THREADS=1`), deepened BDD handlers, captured live 4-backend LLVM `23.1.5` `schema_version = 2` ledger (`Core 18: 73.09%` L / `All 20: 74.15%` L / `chip-mcp: 75.27%` L), synced specs/docs, & passed release gate |
| `2fec6f3` | **`v0.44.0`** | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | **`23.0%` (`613` · `3.27×`)** | **`4.70`** | **`2,424`** / **`2,079`** | Bumped all `21` workspace crates, `Cargo.lock`, CLI docs, `21` golden G-code headers, `docs/index.html`, & Flatpak metainfo to `0.44.0` and tagged **`v0.44.0`** (`56`th release; full `fmt`, dual `clippy`, dual `deny`, & `chip-cli` golden/parity/verify-gcode suites green) |

### Prior Phase Reference: `v0.42.0` → `v0.43.0` (`d6a4214..026c0a7`, 8 Commits)

| Commit | Track / MS | Δ Rust SLOC | Δ Docs Lines | Δ Python / Ledger / CI | BDD Parity (`@ignore`) | Avg Cx/Fn | Max Prod / Max BDD | Key Engineering Changes |
|---|---|---:|---:|---|---|---:|---:|---|
| `d6a4214` | Prog Docs | `±0` | `+3` | `update_progression.py` (`+25`), `token-usage.json`, `progression.html`, `progression-analysis.md` | `687/687` (`0`) | `4.77` | `2,424` / `2,049` | Updated progression dashboard, aggregate token ledger, & analysis for `v0.42.0` (`6d84e03`) |
| `8724d32` | Ph 43 Plan | `±0` | `+477` | `plans/p043-bdd-line-branch-coverage/` (`5` files), `specs/10-roadmap.md`, `BACKLOG.md` | `687/687` (`0`) | `4.77` | `2,424` / `2,049` | Scheduled Phase 43 (`p43-m1–p43-m4`) behavior-test-only LLVM line & branch coverage reporting & progression integration (`0` `.feature` changes under Rule 5) |
| `3ae6a18` | **`p43-m2`** | `±0` | `±0` | `update_progression.py` (`+563`), `progression.html` (`+1,105`), `test_progression_coverage.py` (`+657`) | `687/687` (`0`) | `4.77` | `2,424` / `2,049` | Added `--coverage-ledger` & offline `--check-coverage-ledger` gate in `update_progression.py`, embedded `DATA.bdd_code_coverage`, built zero-dep Canvas 2D coverage dashboard in `progression.html`, & added `17` Python coverage/dashboard tests |
| `9eaebc3` | **`p43-m1`** | `±0` | `±0` | `Cargo.toml` (`+9` `[profile.bdd-coverage]`), `scripts/bdd_coverage.py` (`+2,337`), `test_bdd_coverage.py` (`+876`) | `687/687` (`0`) | `4.77` | `2,424` / `2,049` | Added `[profile.bdd-coverage]` & deterministic LLVM source-based coverage runner (`in-process`, `cli`, `gui`, deduplicated `combined` via `llvm-profdata merge -sparse`) with exact set-union & overlap partition proofs + `22` unit/negative tests |
| `7bf5235` | Backlog | `±0` | `+3` | `BACKLOG.md` (`+3`) | `687/687` (`0`) | `4.77` | `2,424` / `2,049` | Recorded new future backlog items |
| `99b7dfb` | **`p43-m3`** | `±0` | `±0` | `docs/bdd-coverage.json` (`+1,543`), `.github/workflows/ci.yml` (`+51`), `progression.html` | `687/687` (`0`) | `4.77` | `2,424` / `2,049` | Executed live 3-backend LLVM `23.1.5` coverage capture (`Core 18`: `51.64%` L / `40.05%` B; `All 20`: `49.88%` L / `39.14%` B; `0` double-counting), committed verified ledger, & wired reproducible `bdd-coverage` CI job |
| `9df75bb` | **`p43-m4`** | `±0` | `+65` | `AGENTS.md`, `DEVELOPMENT.md`, `specs/10-roadmap.md`, `specs/12-behavior-testing.md`, `progression-analysis.md` | `687/687` (`0`) | `4.77` | `2,424` / `2,049` | Synced Phase 43 specs, contributor docs, `llvm-tools` setup, & verified full `AGENTS.md` §4 release gate (`51/51` Python tests, `687/687` BDD, dual `clippy`/`deny`) |
| `026c0a7` | **`v0.43.0`** | `±0` | `±0` | `28` release files (`Cargo.toml`, `Cargo.lock`, `chip-bdd/Cargo.toml`, CLI docs, `21` golden headers, `docs/index.html`, Flatpak metainfo) | **`687/687`** (`0`) | **`4.77`** | **`2,424`** / **`2,049`** | Bumped all `21` workspace crates, CLI reference docs, `21` golden G-code headers, `docs/index.html`, & Flatpak metainfo to `0.43.0` and tagged **`v0.43.0`** (`55`th release) |

#### Top 10 Shipped Production `.rs` Files at `v0.44.0` (`0` Above `2,500` Ceiling!)

| Rank | File | Physical LOC | SLOC | Fns | Inline Test SLOC | Status vs `2,500` Ceiling |
|---:|---|---:|---:|---:|---:|---|
| 1 | `crates/chip-gui/src/app/mod.rs` | **2,424** | 2,183 | 96 | `155` | **Below ceiling (`-76` margin)** — unchanged in Phase 44; **#1 pre-touch modularization target** |
| 2 | `crates/chip-cam/src/strategies/pocket2d.rs` | **2,405** | 2,218 | 28 | `258` | **Below ceiling (`-95` margin)** — unchanged across `v0.42.0–v0.44.0`; top CAM split candidate |
| 3 | `crates/chip-tools/src/envelope.rs` | **2,370** | 2,162 | 50 | `651` | **Below ceiling (`-130` margin)** — unchanged across `v0.39.0–v0.44.0` (`30.1%` inline `mod tests`) |
| 4 | `crates/chip-stock/src/gpu/tridexel.rs` | **2,260** | 2,077 | 37 | `102` | Below ceiling (`-240` margin) — unchanged across `v0.39.0–v0.44.0` |
| 5 | `crates/chip-machines/src/builtin_machines/carvera.rs` | **2,219** | 2,143 | 11 | `0` | Below ceiling (`-281` margin) — machine catalog & harmonized tools |
| 6 | `crates/chip-mcp/src/executor/setups_workholding.rs` | **2,201** | 2,140 | 25 | `0` | Below ceiling (`-299` margin) — entered top 10 with `p44-m1` MCP setup/workholding schema & JSON parity fixes |
| 7 | `crates/chip-project/src/validation.rs` | **2,199** | 2,034 | 24 | `566` | Below ceiling (`-301` margin; `27.8%` inline `mod tests`) |
| 8 | `crates/chip-gui/src/panels/machine_manager.rs` | **2,197** | 2,065 | 21 | `590` | Below ceiling (`-303` margin; `+4` LOC in `p44-m6`) |
| 9 | `crates/chip-gui/src/viewport/sim_gpu_render/render_handle.rs` | **2,136** | 1,917 | 38 | `1,216` | Below ceiling (`-364` margin; `63.4%` inline `mod tests`) |
| 10 | `crates/chip-gui/src/panels/setup_inspector/stock_tab.rs` | **2,133** | 2,051 | 19 | `1,005` | Below ceiling (`-367` margin; `49.0%` inline `mod tests`) |

#### Top 6 Traditional Integration / Unit Test Files & Top 6 `chip-bdd` Harness Files (`0` `chip-bdd` Above `2,500`!)

| Category | Rank | File | Physical LOC | SLOC | Notes |
|---|---:|---|---:|---:|---|
| **Rust Tests** | 1 | `crates/chip-project/tests/project_integration.rs` | **2,936** | 2,663 | `25` tests — largest file overall (unchanged across `v0.42.0–v0.44.0`) |
| **Rust Tests** | 2 | `crates/chip-stock/tests/gpu_parity.rs` | **2,881** | 2,610 | `17` tests — CPU/GPU heightmap & Tri-Dexel parity |
| **Rust Tests** | 3 | `crates/chip-cam/tests/strategies_invariants.rs` | **2,660** | 2,468 | `18` tests — 2.5D/3-axis/4th-axis & open-pocket invariants |
| **Rust Tests** | 4 | `crates/chip-sim/tests/sim_integration.rs` | **2,455** | 2,210 | `18` tests — end-to-end simulation integration & rotary metrology |
| **Rust Tests** | 5 | `crates/chip-gui/src/viewport/pipeline_tests.rs` | **2,386** | 2,156 | `18` tests — viewport rendering & gizmo pipeline tests |
| **Rust Tests** | 6 | `crates/chip-gui/src/panels/setup_inspector/tests.rs` | **2,366** | 2,224 | `12` tests — Setup Inspector WCS/stock/part-placements UI & legacy pose tests |
| **`chip-bdd`** | 1 | `crates/chip-bdd/src/builders/model_archetypes.rs` | **2,079** | 1,914 | **Largest `chip-bdd` file (`-421` below `2,500` ceiling!)** — procedural B-Rep, periodic, & 3D mold/dome archetypes |
| **`chip-bdd`** | 2 | `crates/chip-bdd/src/tests.rs` | **2,077** | 1,862 | Harness registry, enum, & parity meta-tests (`-423` below ceiling) |
| **`chip-bdd`** | 3 | `crates/chip-bdd/src/steps/gui/browser_and_undo.rs` | **1,943** | 1,725 | GUI workspace, undo/redo, & multi-agent status bar steps |
| **`chip-bdd`** | 4 | `crates/chip-bdd/src/steps/sketches.rs` | **1,867** | 1,690 | Sketch, vector import, & text step bindings |
| **`chip-bdd`** | 5 | `crates/chip-bdd/src/steps/mcp_full_surface.rs` | **1,780** | 1,586 | Phase 44 (`p44-m1`) MCP tools, resources, prompts, security, & live GUI steps |
| **`chip-bdd`** | 6 | `crates/chip-bdd/src/steps/simulation/standalone_backplot.rs` | **1,771** | 1,614 | Standalone G-code backplot & fault-injection steps |

---

### BDD Behavioral Coverage & Functional-Area Breakdown (`v0.44.0` `2fec6f3`)

Tracked deterministically in [`scripts/update_progression.py`](../scripts/update_progression.py) and [`docs/progression.html`](./progression.html): `96` `.feature` files (`+13`), `292` active scenarios (`+52`, `0` `@ignore`, `0` `@disabled`), `3.04` scenarios/feature, `6.87` steps/scenario, and **`1.16` active scenarios / kLOC** (`+0.20`/kLOC vs `v0.43.0`!) across `251,624` shipped production SLOC:

| Functional Area | `.feature` Files | Active Scenarios | Share | Step Invocations | Avg Steps / Scenario |
|---|---:|---:|---:|---:|---:|
| **`cam`** | `29` (`+1`) | **`112`** (`+8`) | **`38.4%`** | `923` | `8.24` |
| **`gui`** | `16` (`+2`) | **`44`** (`+15`) | **`15.1%`** | `257` | `5.84` |
| **`setups`** | `14` | **`40`** | **`13.7%`** | `287` | `7.17` |
| **`simulation`** | `7` (`+2`) | **`24`** (`+5`) | **`8.2%`** | `160` | `6.67` |
| **`cad`** | `11` (`+2`) | **`22`** (`+4`) | **`7.5%`** | `93` | `4.23` |
| **`automation`** | `3` (`+2`) | **`13`** (`+10`) | **`4.5%`** | `80` | `6.15` |
| **`post`** | `6` (`+1`) | **`13`** (`+3`) | **`4.5%`** | `86` | `6.62` |
| **`project`** | `5` (`+2`) | **`12`** (`+4`) | **`4.1%`** | `64` | `5.33` |
| **`sketches`** | `5` (`+1`) | **`12`** (`+3`) | **`4.1%`** | `57` | `4.75` |
| **Total** | **`96`** (`+13`) | **`292`** (`+52` · `0` `@ignore` · `0` `@disabled`) | **`100.0%`** | **`2,007`** | **`6.87`** |

---

### BDD Code Coverage (Line & Branch — `v0.44.0` 4-Backend Lift vs. `v0.43.0` Baseline)

Measured deterministically via [`scripts/bdd_coverage.py`](../scripts/bdd_coverage.py) (`[profile.bdd-coverage]`, `rustc 1.100.1` / `LLVM 23.1.5`, single-binary `bdd-report` with `cfg(test) = false`, zero unit/integration tests executed), upgraded to **`schema_version = 2`** in [`docs/bdd-coverage.json`](./bdd-coverage.json) (monotonically preserving the `v0.43.0` 3-backend baseline in `history[0]`), and rendered interactively inside [`docs/progression.html`](./progression.html). Sparse profile merging (`llvm-profdata merge -sparse`) and automated per-file/aggregate mathematical proofs confirm **zero double-counting** (`set_union_exact_lines = true`, `set_union_exact_branches = true`, `bounds_verified = true`, `overlap_partition_verified = true`, `weighted_inclusion_exclusion_verified = true`) across all **`292` Active scenarios** (**`1,063/1,063`** 4-driver executions: `292` `in-process`, `244` `cli`, `288` `gui`, `239` `mcp`; `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`):

#### Aggregate Per-Backend & Deduplicated Combined Lift (`v0.43.0` → `v0.44.0`)

| Scope | Metric | `v0.43.0` Combined | `v0.44.0` Combined | Lift (`Δ`) | `in-process` | `cli` | `gui` | `mcp` | Unique (`IP`/`CLI`/`GUI`/`MCP`) | Shared (`2`/`3`/`All 4`) |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| **Core (`18`)** | **Lines** (`182,552`) | `51.64%` (`93,053`) | **`73.09%` (`133,432`)** | **`+21.45 pp`** (`+40,379`) | `68.08%` | `48.15%` | `65.53%` | `43.85%` | `26` / `3,768` / `2,370` / `2,727` | `47,169` / `867` / `76,505` |
| **Core (`18`)** | **Branches** (`38,504`) | `40.05%` (`15,210`) | **`53.35%` (`20,541`)** | **`+13.30 pp`** (`+5,331`) | `49.52%` | `38.90%` | `48.17%` | `36.21%` | `4` / `681` / `303` / `449` | `5,601` / `116` / `13,387` |
| **All (`20`)** | **Lines** (`192,100`) | `49.88%` (`94,646`) | **`74.15%` (`142,443`)** | **`+24.27 pp`** (`+47,797`) | `69.37%` | `50.42%` | `66.95%` | `46.34%` | `26` / `3,768` / `2,370` / `2,727` | `47,227` / `898` / `85,427` |
| **All (`20`)** | **Branches** (`39,662`) | `39.14%` (`15,319`) | **`53.62%` (`21,265`)** | **`+14.48 pp`** (`+5,946`) | `49.81%` | `39.51%` | `48.50%` | `36.97%` | `4` / `681` / `303` / `483` | `5,604` / `119` / `14,071` |

#### `v0.44.0` 4-Backend Overlap & Crate-by-Crate Gains (`v0.43.0` → `v0.44.0`)
- **Both `+20 pp` Line Floors Exceeded & Honest Branch Telemetry:** `Core (18)` lines jumped **`+21.45 pp`** (`51.64% → 73.09%`, exceeding `71.64%` by `+1.45 pp`) and `All (20)` lines jumped **`+24.27 pp`** (`49.88% → 74.15%`, exceeding `69.88%` by `+4.27 pp`). `Core (18)` branches jumped **`+13.30 pp`** (`40.05% → 53.35%`, `+33.2%` relative; `All 20`: `+14.48 pp`, `39.14% → 53.62%`), with remaining uncovered branch arms concentrated in one-sided defensive `NaN`/degenerate/IO-error guards and unclicked interactive `egui` widget callbacks / OS file dialogs in `chip-gui`.
- **Genuine 4th-Backend (`McpDriver`) Unique Contribution:** `mcp` contributes **`2,727` unique Core-18 lines** and **`449` unique Core-18 branches** (and `483` All-20 branches) never executed by `in-process`, `cli`, or `gui` alone, lifting `chip-mcp` from `25.92%` → **`75.27%`** lines (**`+49.35 pp`**) and `27.12%` → **`53.76%`** branches (**`+26.64 pp`**), while **`76,505` Core-18 lines (`57.3%` of covered)** and **`13,387` Core-18 branches (`65.2%` of covered)** converge across all four drivers simultaneously (`in-process` unique shrank from `60 → 26` lines and `6 → 4` branches).
- **Zero Crate Regressions Across All 20 Libraries:** Every single workspace crate gained coverage from `v0.43.0` to `v0.44.0`:
  - **Headline Jumps:** `chip-demos` (`9.66% → 94.20%` L, `+84.54 pp` / `+55.68 pp` B), `chip-fixtures` (`38.10% → 94.91%` L, `+56.81 pp`), `chip-mcp` (`25.92% → 75.27%` L, `+49.35 pp`), `chip-mesh-io` (`18.52% → 63.83%` L, `+45.31 pp` / `+46.43 pp` B), `chip-gui` (`31.16% → 63.53%` L across `60,209` lines, `+32.37 pp` / `+19.55 pp` B), `chip-cad` (`39.56% → 70.97%` L, `+31.41 pp` / `+25.47 pp` B), `chip-sketch` (`45.41% → 76.38%` L, `+30.97 pp`), and `chip-cli` (`41.36% → 71.98%` L, `+30.62 pp`).
  - **Strong Kernel Gains:** `chip-gcode` (`59.77% → 74.66%` L), `chip-stock` (`64.87% → 79.24%` L / `70.12%` B), `chip-cl` (`71.84% → 82.55%` L), `chip-cam` (`70.96% → 79.53%` L / `60.67%` B across `36,848` lines), `chip-tools` (`74.50% → 80.43%` L), `chip-sim` (`79.49% → 84.70%` L / `72.10%` B), `chip-post` (`75.87% → 80.93%` L / `65.97%` B), `chip-project` (`70.24% → 74.86%` L), `chip-math` (`73.76%` L), `chip-bvh` (`83.29%` L), `chip-geom2d` (`85.45%` L), and `chip-machines` (`97.05%` L).

#### Prior Baseline Reference: `v0.43.0` 3-Backend Coverage (`docs/bdd-coverage.json` `history[0]`)

| Scope | Metric | Total | `in-process` | `cli` | `gui` | Deduplicated `combined` | Unique (`in-proc` / `cli` / `gui`) | Shared (`2` / `All 3`) |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| **Core Production (`18` crates)** | **Lines** | `180,181` | `83,551` (`46.37%`) | `71,630` (`39.75%`) | `86,366` (`47.93%`) | **`93,053` (`51.64%`)** | `60` / `6,203` / `3,167` | `18,752` / `64,871` |
| **Core Production (`18` crates)** | **Branches** | `37,982` | `13,873` (`36.53%`) | `12,542` (`33.02%`) | `14,211` (`37.42%`) | **`15,210` (`40.05%`)** | `6` / `948` / `368` | `2,360` / `11,528` |
| **All Libraries (`20` crates)** | **Lines** | `189,729` | `85,141` (`44.88%`) | `72,651` (`38.29%`) | `87,959` (`46.36%`) | **`94,646` (`49.88%`)** | `60` / `6,203` / `3,167` | `19,327` / `65,889` |
| **All Libraries (`20` crates)** | **Branches** | `39,140` | `13,982` (`35.72%`) | `12,621` (`32.25%`) | `14,320` (`36.59%`) | **`15,319` (`39.14%`)** | `6` / `948` / `368` | `2,390` / `11,607` |

---

### BDD Step Reuse Breakdown (Phase 28 Launch → `v0.44.0` `2fec6f3`)

Tracked deterministically across every commit in [`scripts/update_progression.py`](../scripts/update_progression.py) and [`docs/progression.html`](./progression.html) by resolving `And`/`But` keywords, prepending `Feature`/`Rule` `Background:` blocks, and canonicalizing invocations against the `StepParam` typed template definitions in `crates/chip-bdd` (verified byte-for-byte against `bdd-report --step-stats --json` via `--check-step-stats-parity`):

#### Historical Step Reuse Trajectory

| Milestone / Commit | Invocations | Canonical Unique Steps | Reused (`> 1×`) | Reuse % | Reuse Ratio | Engineering Context |
|---|---:|---:|---:|---:|---:|---|
| `4f0ef1a` (`#297`, BDD Launch) | `46` | `42` | `2` | `4.8%` | `1.10×` | Initial Option C compile-time Gherkin BDD harness |
| `9cc1c88` (`v0.27.5`, `#310`) | `370` | `318` | `14` | `4.4%` | `1.16×` | Initial Rule 3 scenario sweep across core CAM/CAD/Sim domains |
| `e99a012` (`v0.28.0`, `#326`) | `570` | `474` | `17` | `3.6%` | `1.20×` | Phase 28 full 3-driver BDD migration (`161` scenarios) |
| `74a6340` (`v0.31.0+cln`, `#372`) | `586` | `489` | `18` | `3.7%` | `1.20×` | Fixture-plate 3-driver BDD expansion (`+1` reused step) |
| `2c98f4f` / `efd8e81` (`v0.36.0` / `v0.36.0+cln`) | `631` | `534` | `18` | `3.4%` | `1.18×` | **Pre-Wave 1 trough:** `114` commits added `+45` single-use steps with `0` newly reused steps |
| `184bc73` (`#443`, Wave 1) | `682` | `572` | `21` | `3.7%` | `1.19×` | Planning-time `@ignore` Phase 37 scenarios (`+3` reused steps) |
| `7b6af2d` / `5c981d6` (`v0.37.0`) | `757` | `623` | `30` | `4.8%` | `1.22×` | Legacy BDD split Batch 1 (`15` mega-scenarios across `7` files; `+4` reused steps) |
| `5829476` / `efaf92a` (`v0.37.1`) | `956` | `756` | `35` | `4.6%` | `1.26×` | Full legacy BDD split (`32` remaining `.feature` files, `+199` atomic steps; `avg_fn_cx → 4.77`) |
| `35898d9`..`7b8816d` (`p38-m1–m3`) | `986` | `778` | `37` | `4.8%` | `1.27×` | Phase 38 pre-convergence peak (`+8` new scenarios, `+30` invocations) |
| `419c78d` / `7333b2c` (`v0.38.0`, Phase 38) | `1,008` | `646` | `81` | `12.54%` | `1.56×` | Exact-step convergence pass (`-132` unique steps, `443 / 1,008` = `43.9%` reused inv; `avg_fn_cx → 4.74`) |
| `1c63162` / `5d543de` (`v0.39.0`, Phase 39) | `1,031` | `531` | `110` | `20.72%` | `1.94×` | Parameterized BDD templates (`59` templates / `58` `StepParam` enums matching `334` inv; `610 / 1,031` = `59.2%` reused inv; `avg_fn_cx → 4.69`) |
| `302fb1c` / `8b392a6` (`v0.40.0`, Phase 40) | `1,381` | `425` | `116` | `27.29%` | `3.25×` | Composable contextual BDD leap: single-use `Given`s slashed `146 → 34`, `68` templates (`67` enums / `371` variants) match `805` inv (`58.3%`), `1,072 / 1,381` (`77.6%`) inv reused |
| `ecca1ea` / `5b2fb72` (`v0.41.0`, Phase 41) | `1,561` | `453` | `117` | `25.83%` | `3.45×` | Contextual BDD stress-test across `+20` Pocket2D / Adaptive3D / Waterline3D / Inspector scenarios (`+180` inv): `1,225 / 1,561` (`78.5%`) inv reused, `69` templates matching `934` inv (`59.8%`) |
| `bb27162a` / `6d84e03` (`v0.42.0`, Phase 42) | `1,655` | `520` | `120` | `23.08%` | `3.18×` | Four brand-new subsystems (`+18` scenarios, `+94` invocations): `120` reused steps cover `1,255 / 1,655` (`75.8%`) of invocations (`69` templates match `942` inv = `56.9%`) |
| `026c0a7` (`v0.43.0`, Phase 43) | `1,655` | `520` | `120` | `23.08%` | `3.18×` | Zero `.feature` edits (`240` Active BDD, `687/687` 3-driver parity), paired with verified LLVM `23.1.5` baseline (`Core 18`: `51.64%` L / `40.05%` B) |
| **`2fec6f3` (`v0.44.0`, Phase 44)** | **`2,007`** | **`613`** | **`141`** | **`23.00%`** | **`3.27×`** | **`+52` scenarios across `13` new `.feature` files (`+352` inv, `0` edits to `83` existing) held reuse flat (`23.08% → 23.00%`) while lifting reuse ratio (`3.18× → 3.27×`), template count (`69 → 84`, matching `1,154` inv = `57.5%`), and reused invocation share (`75.8% → 76.5%`, `1,535/2,007`) — plus `+21.45 pp` Core-18 / `+24.27 pp` All-20 line lift!** |

#### Top 10 Reused Canonical BDD Steps at `v0.44.0` (`2fec6f3` · `141` Reused Steps = `1,535 / 2,007` = `76.5%` of Invocations)

| Rank | Type | Kind | Canonical Step / Parameterized Template | Uses | Share |
|---:|:---:|---|---|---:|---:|
| 1 | **`[T]`** | `Given` | `a {op:CamOpKind} operation with a {cutter:CutterClass} cutter` | **174×** | `8.7%` |
| 2 | **`[T]`** | `Given` | `a {kind:SetupKind} setup with {stock:StockPreset} stock` | **163×** | `8.1%` |
| 3 | **`[T]`** | `Given` | `the operation uses {modifier:OpPassModifier}` | **135×** | `6.7%` |
| 4 | `[L]` | `When` | `I generate toolpaths for the setup` | **126×** | `6.3%` |
| 5 | **`[T]`** | `Given` | `a {model:ModelArchetype} 3D model` | **113×** | `5.6%` |
| 6 | **`[T]`** | `When` | `I run {mode:StockSimMode} stock simulation` | **92×** | `4.6%` |
| 7 | **`[T]`** | `Then` | `{engine:SimScope} stock simulation reports zero {outcome:SimCleanOutcome}` | **57×** | `2.8%` |
| 8 | `[L]` | `Given` | `an open desktop workspace` | **31×** | `1.5%` |
| 9 | **`[T]`** | `Then` | `project validation reports {outcome:ValidationOutcome}` | **31×** | `1.5%` |
| 10 | **`[T]`** | `Given` | `a {op:CamOpKind} operation` | **27×** | `1.3%` |

*(Legend: `[T]` = typed parameterized template; `[L]` = literal canonical step. Eight of the top 10 most-reused steps remain typed parameterized templates, and `an open desktop workspace` rose into #8 (`31×`) as `p44-m6` added `15` headless GUI inspector/modal/shortcut/gizmo scenarios.)*

---

### LLM Token Usage Breakdown (`2026-11-17` → `2026-12-14` · Aggregate Numeric Ledger)

Tracked deterministically in the privacy-safe aggregate ledger [`docs/token-usage.json`](./token-usage.json) (strictly numeric UTC-hourly and per-model counters; zero host paths, conversation IDs, titles, or prompts), protected by the 3-way workspace attribution guard, and aligned onto commits and tagged release windows via proportional intra-hour UTC interpolation in [`scripts/update_progression.py`](../scripts/update_progression.py):

- **Cumulative Totals (Full Ledger through `2026-12-14T05`, `25` active UTC days):** **`6.30B`** total tokens (`6,299,185,686`) across **`27,869`** model calls — split into **`6.01B`** prompt cache-read tokens (**`96.1%`** prompt cache hit ratio), **`244.2M`** uncached input tokens, and **`40.54M`** output tokens. (Commit-aligned cumulative at `v0.44.0` `2fec6f3` `05:31 UTC`: `6.30B` total / `40.53M` output / `27,856` calls.)
- **Code Generation Efficiency:** **`88.8` output tokens / Rust SLOC** (`~13.8K` total tokens / Rust SLOC; `~623` non-cached input + output tokens / Rust SLOC thanks to `96.1%` cache reuse), improving from `91.2` out tok/SLOC at `v0.43.0` as Phase 44 delivered `+31,199` Rust SLOC (`McpDriver`, `28` MCP parity fixes, `52` scenarios, `15` templates, `+38` meta-tests) plus `schema_version = 2` N-backend coverage tooling at `97.6%` cache hit.
- **Peak Daily & Recent Spend:** Peak day remains **`2026-12-06`** (`957.2M` total, `7.16M` output, `4,807` calls, `96.5%` cache hit). **`v0.44.0`**'s 10-commit Phase 44 window (`4da8d5f..2fec6f3`, delivering `DriverKind::Mcp` 4th BDD backend, `28` `chip-mcp` parity fixes, `schema_version = 2` N-backend coverage engine/dashboard, `+52` BDD scenarios across `13` new `.feature` files, live 4-backend LLVM `23.1.5` `+21.45 pp` / `+24.27 pp` line coverage capture, & full release verification) consumed **`334.6M`** total / **`1.71M`** output (`1,328` calls, **`97.6%`** cache hit — highest minor-phase cache-hit ratio to date!).

#### Cumulative Per-Model Breakdown

| Model | Calls | Uncached Input | Cache Read | Output | Total Tokens | Share |
|---|---:|---:|---:|---:|---:|---:|
| `gemini-4-neon-high` | `26,013` | `218.8M` | `5.59B` | `37.47M` | **`5.84B`** | **`92.77%`** |
| `gemini-4-carbon-medium` | `1,523` | `17.1M` | `362.8M` | `2.28M` | **`382.2M`** | `6.07%` |
| `unspecified` *(Day-1 legacy & compaction checkpoints)* | `303` | `8.20M` | `64.0M` | `766.8K` | **`73.0M`** | `1.16%` |
| `claude-sonnet-5-5-low` | `10` | `51.7K` | `163.6K` | `7.9K` | **`223.1K`** | `<0.01%` |
| `gemini-4-hydrogen-medium` | `11` | `47.4K` | `95.5K` | `2.6K` | **`145.5K`** | `<0.01%` |
| `gemini-4-hydrogen-tiered-high` | `9` | `26.7K` | `19.4K` | `7.7K` | **`53.7K`** | `<0.01%` |

#### Notable Release & Phase-Window Token Spend

| Window | Scope | Calls | Output Tokens | Total Tokens | Cache Hit % | Δ Rust SLOC |
|---|---|---:|---:|---:|---:|---:|
| **`v0.7.0`** | `M1–M28` initial core architecture (`81k` SLOC) | `3,147` | `4.13M` | **`706.6M`** | `94.3%` | `+81,107` |
| **`v0.33.0`–`v0.35.0`** | Global tools/presets, OBB pose/rotary chucks, 33 samples & 34 tutorials | `2,042` | `2.67M` | **`433.9M`** | `96.5%` | `+25,938` |
| **`v0.37.0`** | Sawtooth #4 + Waves 1–5 + `M141–M145` + BDD split Batch 1 (`28` commits) | `1,998` | `2.84M` | **`431.2M`** | `96.9%` | `+14,267` |
| **`v0.44.0`** | `p44-m1–p44-m7` 4th MCP BDD backend, `schema_version = 2` N-backend coverage, `+52` BDD scenarios, & `+21.45 pp` / `+24.27 pp` live LLVM line lift (`10` commits) | **`1,328`** | **`1.71M`** | **`334.6M`** | **`97.6%`** | **`+31,199`** |
| **`v0.36.0`** | `M136–M140` CLI Reference, Agent Skill, & `chip-mcp` (`53` tools) | `1,647` | `2.58M` | **`307.5M`** | `96.1%` | `+20,312` |
| **`v0.28.0`** | `M101–M105` full 3-driver BDD migration (`161` scenarios) | `1,214` | `1.96M` | **`282.7M`** | `96.5%` | `+27,192` |
| **`v0.42.0`** | `p42-m1–p42-m6` Multi-model/multi-body STEP, `chip-gcode` (`#21`), standalone 6-rule backplot (GUI/CLI/MCP), inspector cleanup, & `+18` BDD scenarios (`9` commits) | `984` | `1.22M` | **`219.2M`** | `97.1%` | `+24,930` |
| **`v0.37.1`** | Full legacy BDD split (32 files), workholding polish, token UI, Flatpak (`10` commits) | `978` | `1.37M` | **`197.7M`** | `96.8%` | `+1,749` |
| **`v0.38.0`** | Planning reorg + `p38-m1–p38-m5` finish heatmap, MCP sessions/revival, BDD convergence, DX12/FXC GPU fix (`11` commits) | `864` | `1.17M` | **`180.7M`** | `95.3%` | `+8,345` |
| **`v0.40.0`** | `p40-m1–p40-m5` composable contextual BDD builders, global `kebab-case` enums, & `chip-math` precision fix (`9` commits) | `556` | `927.7K` | **`142.0M`** | `96.3%` | `+2,984` |
| **`v0.39.0`** | Carvera built-in G28/M2 posts + `p39-m1–p39-m5` parameterized BDD templates & coverage telemetry (`10` commits) | `601` | `828.2K` | **`109.8M`** | `95.3%` | `+5,974` |
| **`v0.41.0`** | `p41-m1–p41-m5` Analytical `Adaptive3D` rest, `Waterline3D` `even_stepdowns`, `Pocket2D` finish-wall leads, `chip-geom2d` fix, & `+20` BDD scenarios (`9` commits) | `414` | `519.7K` | **`95.4M`** | `95.7%` | `+8,411` |
| **`v0.43.0`** | `p43-m1–p43-m4` Behavior-test-only LLVM line/branch coverage engine, `docs/bdd-coverage.json` ledger, Canvas 2D dashboard, & `bdd-coverage` CI job (`8` commits) | `238` | `318.6K` | **`27.5M`** | `92.2%` | `±0` *(+4.4k Py/CI)* |

---

## 3. Key Engineering Conclusions (`026c0a7` → `2fec6f3` · `v0.44.0` Phase 44)

### 1. First-Class 4th BDD Backend (`DriverKind::Mcp`, `p44-m1` `e6271e6`) & True 4-Surface Behavioral Parity
- Elevated `chip-mcp` from a lightly exercised automation wrapper (`25.92%` BDD line coverage in `v0.43.0`) to a first-class 4th `chip-bdd` driver (`DriverKind::Mcp`) executing in-process over real `McpServer::handle_request` (`HeadlessMcpBackend`) with isolated temp workspaces and config directories—closing `28` subtle schema and structured-JSON response parity gaps across existing core tools with zero new MCP tools or third-party dependencies.
- Expanded CI's `bdd-suite` matrix to `[in-process, cli, gui, mcp]` and reached **`1,063 / 1,063`** 4-driver parity (`292/292` in-process, `244/244` CLI, `288/288` GUI, `239/239` MCP; `0` NYS, `0` `@ignore`), lifting `chip-mcp` line coverage by **`+49.35 pp`** (`25.92% → 75.27%`) and contributing **`2,727` unique Core-18 lines** and **`449` unique Core-18 branches** exercised exclusively via MCP.

### 2. N-Backend Coverage Pipeline (`schema_version = 2`, `p44-m2` `d676fc2`) & Exact Weighted Inclusion-Exclusion
- Generalized [`scripts/bdd_coverage.py`](../scripts/bdd_coverage.py), [`docs/bdd-coverage.json`](./bdd-coverage.json), [`scripts/update_progression.py`](../scripts/update_progression.py), and [`docs/progression.html`](./progression.html) from hardcoded 3-backend tuples to an arbitrary N-backend `schema_version = 2` schema (`CANONICAL_DRIVERS = ("in-process", "cli", "gui", "mcp")`), preserving `v0.43.0`'s 3-backend baseline losslessly in `history[0]` while adding parallel isolated driver execution with `RAYON_NUM_THREADS=1` (`p44-m7`) to eliminate LLVM counter false sharing.
- Enforced five machine-checked mathematical proofs on every capture and offline ledger verification (`set_union_exact_lines`, `set_union_exact_branches`, `bounds_verified`, `overlap_partition_verified`, and `weighted_inclusion_exclusion_verified`: `sum(k * count_in_exactly_k_backends) == sum(backend_covered)`), backed by **`60/60`** passing Python unit and negative tests in `scripts/tests/`.

### 3. `+21.45 pp` Core-18 & `+24.27 pp` All-20 Live Line Coverage Lift (`p44-m3`–`p44-m7`) Without Modifying a Single Pre-Existing `.feature` File
- Promoted **`52` new contextual BDD scenarios across `13` new `.feature` files** (keeping all **`83` pre-existing `.feature` files bit-for-bit untouched** under `behavior/RULES.md` Rule 5) across CAM/Advisor/Post/Backplot (`p44-m3`), Mesh/Sketches/Persistence/Periodic-CAD/GPU-Sim/Samples (`p44-m4`), Complete CLI Parity (`p44-m5`), and Desktop GUI Inspectors/Modals/Shortcuts/Gizmos (`p44-m6`).
- Exceeded both `+20 pp` line coverage targets in the live 4-backend LLVM `23.1.5` capture (`Core 18: 51.64% → 73.09%`, **`+21.45 pp`**; `All 20: 49.88% → 74.15%`, **`+24.27 pp`**), lifted every single one of the `20` workspace libraries with zero regressions, held template-aware step reuse steady at `23.00%` (`141/613`, reuse ratio up `3.18× → 3.27×`, reused invocation share up `75.8% → 76.5%`), and pulled workspace-wide `avg_fn_cx` back below the `4.75` watch ceiling (`4.77 → 4.70`).

---

## 4. Engineering Health Scorecard (`v0.51.0` → `v0.52.0` · `d077924 → 34a2d7b`)

> **Live auto-sync:** The interactive companion panel in [`docs/progression.html`](./progression.html) (`#recommendations-panel`) is generated automatically on every release by [`scripts/update_progression.py`](../scripts/update_progression.py) from git telemetry, [`docs/bdd-coverage.json`](./bdd-coverage.json), and [`BACKLOG.md`](../BACKLOG.md), and freshness-verified by `--check-coverage-ledger`.

| # | Engineering Health Gate | Status | Live Evidence (`v0.51.0` `d077924` → `v0.52.0` `34a2d7b`) |
|---:|---|---|---|
| **1** | **Modularity Ceiling (`<= 2,500` LOC)** | **IMPROVED** | **`0`** shipped & **`0`** `chip-bdd` files `> 2,500` LOC; max shipped file dropped **`-35`** LOC (`2,420 → 2,385` in `crates/chip-cli/src/commands/sketch.rs`) after modularizing `pocket2d.rs` and `catalog.rs`; `2` production files currently sit `>= 2,250` LOC. |
| **2** | **Live 4-Backend LLVM Coverage (`>= 80.0%` Floor)** | **WATCH** | **`Core 18: 80.56%`** L (`-0.12 pp`, `162,160/201,299`) / **`60.24%`** B (`+0.08 pp`, `26,263/43,594`); **`All 20: 80.61%`** L / **`60.11%`** B; **`14 / 20`** crates `>= 80.0%` (`6` below floor: `chip-cli`, `chip-fixtures`, `chip-mcp`, `chip-post`, `chip-sketch`, `chip-cad`). |
| **3** | **BDD Behavioral Suite & Template Reuse** | **IMPROVED** | **`1,392`** Active scenarios (`+24`) across `142` features (`0` `@ignore`, `0` `@disabled`, `0` NYS), **`3,884 / 3,884`** 4-driver parity (`11,652/11,652` across 3 seeds); canonical reuse lifted **`+0.4 pp`** (`26.6% → 27.0%`, `606/2,246`, `3.09×`, `441` templates covering `50.2%` of invocations). |
| **4** | **Cyclomatic Complexity (`< 4.75` Ceiling)** | **HOLD** | Workspace `avg_fn_cx` holds at **`4.27`** (`+0.03` vs `4.24`, comfortably below `4.75`), backed by **`2,872`** distinct Rust/BDD tests (`1,480` `#[test]` + `1,392` BDD, `54.6%` verification SLOC). |
| **5** | **Release & Telemetry Hygiene Gates** | **PASS** | **`5 / 5`** LLVM set-union & weighted inclusion-exclusion proofs (`0` double-counting, `17` history entries), `0` new external Rust deps, `0` external CDN links, `17/17` static honesty guards (`0` allowlists), `--check-step-stats-parity`, `--check-coverage-ledger`, & `bdd-step-graph.html --check` passing. |

---

## 5. Next Recommendations & Watchlists Going Into Phase 53+ (`34a2d7b` · `v0.52.0` Released)

1. **Next Scheduled Backlog Priorities (from [`BACKLOG.md`](../BACKLOG.md)):**
   - Top priority unscheduled tracks ready for Phase 53+ planning on top of the `1,392`-scenario 4-driver safety net:
     - **Desktop UX Polish, Backplot Ergonomics, & Live CAD Prep:** *Friendly Operation Inspector Layout & Visual Hierarchy*, *Improve G-Code Import & Backplot UX*, *Live CAD Auto-Reload & Diff Preview*, and *User-Facing Geometric & Stock Measurement Tool*.
     - **4-Axis Simultaneous Milling Speed & Reachability:** *Consistent Speed Control for 4-Axis Simultaneous Milling* (`G93` / kinematics-aware feed modulation) and *4-Axis Milling Reachability Audit & Additional Rotary Strategies*.
     - **Next up:** *Guided Operation Setup, Reusable Recipes, & Illustrated Guides* alongside the **Test Improvements** queue.
2. **Crates Below `80.0%` Behavior-Test Line Coverage (Live from [`docs/bdd-coverage.json`](./bdd-coverage.json)):**
   - Sorted lowest-first (`14 / 20` crates `>= 80.0%`, `Core 18: 80.56%` L / `60.24%` B):
     - `chip-cli`: **`67.67%`** L (`-12.33 pp` to floor, `4,675` missed lines, `51.87%` B)
     - `chip-fixtures`: **`75.03%`** L (`-4.97 pp`, `745` missed lines, `67.24%` B)
     - `chip-mcp`: **`78.97%`** L (`-1.03 pp`, `2,364` missed lines, `55.41%` B)
     - `chip-post`: **`79.69%`** L (`-0.31 pp`, `474` missed lines, `62.78%` B)
     - `chip-sketch`: **`79.71%`** L (`-0.29 pp`, `751` missed lines, `53.79%` B)
     - `chip-cad`: **`79.80%`** L (`-0.20 pp`, `2,235` missed lines, `57.79%` B)
   - Pair upcoming Phase 53+ features with honest, single-target behavioral scenarios and unit tests for internal edge branches to bring `chip-cad`, `chip-sketch`, `chip-post`, and `chip-mcp` back over `80.0%` while lifting branch coverage toward `65%+`.
3. **Modularity Watchlist (Production Files `>= 2,250` LOC):**
   - Only **`2`** shipped production `.rs` files currently exceed `2,250` LOC (zero above `2,500` LOC):
     - `crates/chip-cli/src/commands/sketch.rs`: **`2,385`** LOC (`115` LOC headroom before `2,500`)
     - `crates/chip-stock/src/gpu/tridexel.rs`: **`2,269`** LOC (`231` LOC headroom before `2,500`)
   - Split these files into sibling submodules before adding new functionality to them; likewise keep an eye on ceiling-adjacent `chip-bdd` harness files (`modals.rs` `2,449` LOC, `p50_ssot_parity.rs` `2,420` LOC).
4. **BDD Quality, User-Accessibility, & Coverage Leverage:**
   - Build on `606 / 2,246` (`27.0%`, `3.09×`) canonical step reuse and `441` parameterized templates (`50.2%` of `6,942` invocations) under the behavior testing rules (`behavior/RULES.md`) while executing the **Test Improvements** queue in [`BACKLOG.md`](../BACKLOG.md):
     - Route BDD stock simulation through real user configuration instead of harness-injected engine/backend overrides,
     - Compose precondition steps over user-accessible mechanisms without embedded side-work or implicit assertions,
     - Codify user-visible simulation metrics assertions and migrate internal-state checks to the user-facing measurement tool,
     - Mechanically track and ratchet harness-bypass mechanisms over time, and make expected scenario values explicit instead of hidden builder computations.

---

## 6. Phase 45 (`p45-m1`–`p45-m8` · Tagged `v0.45.0` `8c8ce79`) Honest BDD Cleanup & `20/20 >= 80%` Live Convergence

Released as **`v0.45.0`** (`8c8ce79`, `2026-12-16T07:21:02Z`; `docs/bdd-coverage.json` refreshed live on the tagged release commit under `rustc 1.100.1` / `LLVM 23.1.5` with `RAYON_NUM_THREADS=1 WGPU_BACKEND=vulkan`, `schema_version = 2`, `5/5` deduplication proofs `true`, `4` history entries preserving `v0.43.0` and `v0.44.0` monotonically):

- **Honest BDD Cleanup (`27 / 27` Closed + Mechanical Guardrails):** Deleted `crates/chip-bdd/src/steps/gui/inspectors_modals/deep_coverage.rs` (`H1`), removed all unasserted `let _ =` sweeps, fake `0`-frame GUI parity, Rule 7 direct state mutations, `chip_cli::docgen` padding, and `world.driver` bypasses across `H1`–`H13`, `M1`–`M9`, and `L1`–`L5`, and locked all ceilings permanently inside `crates/chip-bdd/tests/honesty_guards.rs` (`8/8` passing).
- **Behavioral Catalog & 4-Driver Parity (`292` → `469` Active Scenarios across `122` `.feature` Files):** Promoted `26` new focused `.feature` files (plus User-Approved Rule 5 honest splits) with **`1,512 / 1,512`** 4-driver executions (`in-process 429/429`, `cli 331/331`, `gui 428/428`, `mcp 324/324`; **`0` failed**, **`0` `@ignore`**, **`0` `@disabled`**, **`0` `Not Yet Supported`** across `CHIP_BDD_SEEDS=3`), **`124`** parameterized templates (`198 / 1,025` = `19.32%`, `2.86×` across `2,935` invocations, `0` unused bindings/variants, exact Rust↔Python parity), and `60/60` Python unit tests green.
- **Live 4-Backend LLVM Coverage on Tagged `v0.45.0` (`8c8ce79`, `9/20` → `20/20` Workspace Crates `>= 80.0%` Combined Lines):**
  - **`Core (18)`:** **`82.51%` lines** (`151,362 / 183,448`, **`+9.42 pp`** vs `v0.44.0`) / **`62.57%` branches** (`24,155 / 38,602`, **`+9.22 pp`**).
  - **`All (20)`:** **`83.10%` lines** (`160,374 / 192,996`, **`+8.95 pp`** vs `v0.44.0`) / **`62.58%` branches** (`24,880 / 39,760`, **`+8.96 pp`**).
  - **All `20 / 20` Crates `>= 80.0%`:** `chip-cad` **`80.27%`** (`+9.30 pp`), `chip-gcode` **`80.55%`** (`+5.89 pp`), **`chip-gui` `80.59%`** (**`+17.06 pp`** even after deleting `deep_coverage.rs`!), `chip-mcp` **`81.47%`** (`+6.20 pp`), `chip-post` **`81.51%`** (`+0.58 pp`), `chip-cli` **`81.58%`** (`+9.60 pp`, `0%` `docgen`), `chip-cam` **`82.66%`** (`+3.13 pp`), `chip-bvh` **`83.61%`**, `chip-sketch` **`83.95%`** (`+7.57 pp`), `chip-stock` **`83.97%`** (`+4.73 pp`), `chip-project` **`84.57%`** (`+9.71 pp`), `chip-tools` **`84.83%`** (`+4.40 pp` post-`H7`), `chip-mesh-io` **`85.08%`** (`+21.25 pp`), `chip-geom2d` **`85.41%`**, `chip-cl` **`86.68%`**, `chip-sim` **`87.10%`**, `chip-math` **`88.75%`** (`+14.99 pp`), `chip-demos` **`94.20%`**, `chip-fixtures` **`94.95%`**, and `chip-machines` **`97.59%`**.
- **Modularity & Dependency Hygiene:** Zero new external Rust crate dependencies (`cargo deny check` green across default + `flatpak-portal`) and zero touched/new production `.rs` or `.py` files above `2,500` LOC (`crates/chip-gui/src/app/mod.rs` held at `2,424` LOC, `crates/chip-bdd/src/driver/mod.rs` held at `2,481` LOC, workspace `avg_fn_cx` dropped `4.70 → 4.62`).

---

## 7. Phase 46 (`p46-m1`–`p46-m5` · Tagged `v0.46.0` `6efcd71`) Viewport Transform Gizmo, Multi-Model Placement, & 2D Drawing Group Scaling

Released as **`v0.46.0`** (`6efcd71`, `2026-12-18T23:59:51Z`; `docs/bdd-coverage.json` refreshed live on the tagged release commit under `rustc 1.100.1` / `LLVM 23.1.5` with `RAYON_NUM_THREADS=1 WGPU_BACKEND=vulkan`, `schema_version = 2`, `5/5` deduplication proofs `true`, `5` history entries preserving `v0.43.0`, `v0.44.0`, and `v0.45.0` monotonically):

- **Multi-Model Placement & Always-On-Top 3D Transform Gizmo (`p46-m1`, `p46-m3`):** Added `SetupArrangeMode` (`LinearX`, `LinearY`, `GridXY` with `Auto` row-width wrapping), `PartAlignMode` (`Bottoms`, `Tops`, `CenterX`, `CenterY`), and idempotent WCS-Z `ZGroundMode` (`Zero`, `StockBottom`, `CustomZ`) in `chip-project` with full CLI (`setup arrange-parts`, `setup align-parts`) and MCP (`setup_arrange_parts`, `setup_align_parts`, `setup_set_model_pose`, `setup_set_part_pose` — expanding MCP to **`60` tools**: `51` core + `9` GUI) parity; upgraded `chip-gui`'s 3D viewport gizmo with always-on-top Pass 5B rendering, `TranslateXZ`/`TranslateYZ` planar handles (with grazing-angle safety clamp), `PartCenter`/`BottomCenter`/`WcsOrigin` pivots, live numeric drag delta HUD, single-model `G`/`R`/`Esc` discoverability, and a compact two-row Setup Inspector gizmo & placement toolbar.
- **Whole-Drawing 2D Group Scaling & Transforms (`p46-m2`, `p46-m4`):** Added `SketchLayer::bounding_box_2d` (with custom font threading) and `SketchLayer::transform_entities` in `chip-sketch` across all 7 `SketchEntity` variants (uniform scale, Fit W/H, translate, center-at-origin, rotate around group center/origin/custom anchor, stale expression baking, `PlanarVectorRegion` rebuild, and `mark_sketch_dependent_ops_dirty`), exposed via CLI (`sketch transform`, `sketch import-2d`), MCP (`cad_import_2d`, `sketch_manage`), live `VectorImportModal` `W × H` preview, and a collapsible `SketchInspector` **Layer / Group Transform** card with single atomic `UndoHistory` commit (`<= 1.0 px` 10-frame headless stability).
- **4-Driver Real-UI BDD Promotion & Post-Phase Audit (`p46-m5` + `dc974f8` / `bf4db8d`):** Promoted **`17`** new Phase 46 contextual BDD scenarios across **`4`** new `.feature` files (zero edits to all `122` pre-existing `.feature` files) to **`486` Active scenarios** across **`126` `.feature` files** (**`1,559 / 1,559`** 4-driver parity: `in-process 439/439`, `cli 341/341`, `gui 445/445`, `mcp 334/334`; `0` NYS, `0` `@ignore`, `8/8` `honesty_guards.rs` passing, `60/60` Python tests green), executing all cross-driver GUI scenarios through real headless `ChipCutterApp` + `egui` frames and viewport pointer drags.
- **Live 4-Backend LLVM Coverage on Tagged `v0.46.0` (`6efcd71`, `20/20` Workspace Crates Maintained `>= 80.0%` Combined Lines):**
  - **`Core (18)`:** **`82.41%` lines** (`153,358 / 186,101`, `+1,996` covered across `+2,653` new executable lines) / **`62.50%` branches** (`24,406 / 39,048`, `+251` covered).
  - **`All (20)`:** **`82.99%` lines** (`162,370 / 195,649`) / **`62.51%` branches** (`25,131 / 40,206`).
  - **All `20 / 20` Crates `>= 80.0%`:** `chip-cad` **`80.27%`**, `chip-sketch` **`80.54%`**, `chip-gcode` **`80.55%`**, **`chip-gui` `80.61%`** (`+0.02 pp`), `chip-cli` **`81.40%`**, **`chip-mcp` `81.51%`** (`+0.04 pp`), `chip-post` **`81.51%`**, `chip-cam` **`82.66%`**, `chip-bvh` **`83.61%`**, `chip-stock` **`83.97%`**, `chip-project` **`84.23%`**, `chip-tools` **`84.83%`**, `chip-mesh-io` **`85.08%`**, `chip-geom2d` **`85.41%`**, `chip-cl` **`86.68%`**, `chip-sim` **`87.10%`**, `chip-math` **`88.75%`**, `chip-demos` **`94.20%`**, `chip-fixtures` **`94.95%`**, and `chip-machines` **`97.59%`**.
- **Modularity & Dependency Hygiene:** Zero new external Rust crate dependencies (`cargo deny check` green across default + `flatpak-portal`), zero files `> 2,500` LOC (`setups_workholding.rs` `2,451`, `app/mod.rs` untouched at `2,424`, `driver/mod.rs` `2,498`), and workspace `avg_fn_cx` dropped further `4.62 → 4.60`.
