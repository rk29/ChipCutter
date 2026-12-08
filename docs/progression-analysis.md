# ChipCutter Project Progression Analysis (`6441f7e` → `5d543de` · `v0.39.0`)

> **Companion interactive dashboard:** [progression.html](./progression.html)  
> **Scope analyzed:** All **490** first-parent mainline commits (`6441f7e` → `5d543de`, covering **Carvera Built-In Posts** (`b9fe0c3`: `carvera.post.toml` & `carvera_4axis.post.toml` with `G28`/`M2` homing/program-end, avoiding `G53 Z0`, and inline G-code template documentation wired to Carvera / Carvera Air / Makera Z1) + **Phase 39 (`p39-m1–p39-m5`)** (Zero-Dependency Typed Parameterized BDD Step Template Engine, Multi-Agent MCP Status Bar Scenarios, Template-Aware Progression Parity & BDD Behavioral Coverage / Area Breakdown Dashboard Charts, 23 Zero-Edit + 25 Rule 5 Step-Family Convergence onto 59 Parameterized Templates, & Spec/Rules/Release-Gate Sync) + **Phase 40 Backlog Rules** (`5d562e2`) through tagged **`v0.39.0`** (`5d543de`) — 10 commits since `v0.38.0` `7333b2c`, 21 commits since `v0.37.1` `efaf92a`), **5,320** unique blobs (`4,121` `.rs`, `50` `.wgsl`, `231` `.feature`, `918` `.md`)  
> **Time span:** **Nov 17, 2026 01:02 UTC → Dec 08, 2026 15:37 UTC** (**21.6 days**)  
> **Delivery milestones:** **155 / 155** milestones (`M1`–`M145` + `p38-m1`–`p38-m5` + `p39-m1`–`p39-m5`), **50** tagged releases (`v0.7.0`–`v0.39.0`: `33` minor, `17` patch), **33** gallery cards (**33** embedded `320×198` JPEG thumbnails, `607.5 KB`; **34** documented / CLI `--sample` slugs), **34** illustrated tutorials (`00`–`33`), **53** MCP tools (`47` core headless + `6` live GUI)

---

## 1. Snapshot Summary at `v0.39.0` (`5d543de`)

| Metric | `5d543de` (`v0.39.0`) | `Δ` vs `v0.38.0` (`7333b2c`) | `Δ` vs `v0.37.1` (`efaf92a`) | Notes |
|---|---:|---:|---:|---|
| **Total Rust SLOC** | `388,101` | `+5,974` (`+1.6%`) | `+14,319` (`+3.8%`) | `432,090` physical `.rs` lines (`318,194` shipped 19 crates + `69,907` `chip-bdd`); Carvera posts added `+178`, and Phase 39 (`p39-m1–p39-m5`) invested `+5,796` in the parameterized template engine, `58` typed `StepParam` enums, & meta-tests |
| **Shipped-Crate Rust SLOC** | `318,194` | `+178` (`+0.1%`) | `+7,005` (`+2.3%`) | `19` shipped crates; `v0.39.0` kept shipped crates razor-stable (`+135` `chip-post`, `+30` `chip-gui`, `+10` `chip-cli`, `+3` `chip-project`, `±0` across the other `15` shipped crates) |
| **BDD Harness (`chip-bdd`) SLOC** | `69,907` | `+5,796` (`+9.0%`) | `+7,314` (`+11.7%`) | `p39-m1` (`+2,337`) built the pure-Rust template parser/matcher/auditor + `--step-stats`; `p39-m2` (`+1,758`) wired `3` multi-agent MCP scenarios + `23` zero-edit templates; `p39-m4` (`+1,701`) consolidated `25` Rule 5 families onto `59` templates (`58` `StepParam` enums) at **`574/574` (`0` NYS, `0` `@ignore`)** |
| **WGSL Shader SLOC** | `6,958` | `±0` (`0.0%`) | `+198` (`+2.9%`) | Across `7` `.wgsl` compute & render shaders — **WebGPU `8/8` storage-buffer ceiling & Windows DX12/FXC hardening preserved untouched** |
| **Gherkin `.feature` Specs** | `1,603` SLOC | **`+31`** (`+2.0%`) | **`+101`** (`+6.7%`) | **`74`** `.feature` files (`+1`: `behavior/gui/mcp_multi_agent_connections.feature`) · **`201`** active scenarios (`+3`), **`0` `@ignore`**, `0` `@disabled` |
| **Docs & Specs Lines** | `26,355` | `+491` (`+1.9%`) | `+1,205` (`+4.8%`) | Non-empty Markdown lines across `docs/`, `skills/`, `specs/`, `plans/`, `behavior/`, `BACKLOG.md`, `PLANNING.md`, & root docs (`9a7d4e8` Phase 39 plan `+430`, `885dc1f` spec/rules sync `+31`, `d519b8f` progression docs `+15`) |
| **Source Files** | `651` | **`+8`** (`+1.2%`) | **`+12`** (`+1.9%`) | `644` `.rs` (`+8` focused modules inside `chip-bdd`: template engine, `StepParam` registries, & step-stats modules) + `7` `.wgsl` (plus `74` `.feature` = `725` code/spec files) |
| **Workspace Crates** | `20` | `±0` | `±0` | `4` (M1) → `10` (M7) → `13` (M50) → `18` (`v0.27.x`) → `19` (`chip-bdd`) → **`20`** (`chip-mcp`); **`0` `cargo deny` warnings** (default + `flatpak-portal`) |
| **Design Surface** | `10` traits · `1,592` types · `8,538` fns | `+1` · `+83` · `+238` | `+1` · `+110` · `+517` | New `StepParam` trait (`+1` trait) + `58` cohesive closed-set `StepParam` enums & template AST/stats structs (`+83` types), shrinking average function length to **`45.5` SLOC/fn** |
| **Automated Tests** | `929` `#[test]` + `201` BDD scenarios | **`+30`** / **`+3`** | **`+62`** / **`+11`** | **`1,130`** distinct tests (`816` shipped `#[test]` + `113` `chip-bdd` meta-tests + `201` BDD scenarios; `+12` Python progression parity unit tests in `scripts/tests/`); `docs_samples_parity` **`8/8`** |
| **3-Driver BDD Parity** | **`574 / 574`** (`0` NYS · `0` `@ignore`) | **`+6`** runs | **`+25`** runs | `201/201` in-process · `173/173` CLI (`28` `@gui`/desktop N/A) · `200/200` GUI (`1` CLI-only N/A); enforced in `--release` CI/release gate with `--fail-on-unsupported --fail-on-ignored` |
| **BDD Step Reuse (Template-Aware)** | **`110 / 531` (`20.72%`)** · `1,031` steps · **`1.94×`** | **`+29`** reused (**`+8.2 pp`** · **`+0.38×`**) | **`+75`** reused (**`+16.1 pp`** · **`+0.68×`**) | **`59`** parameterized templates (`58` `StepParam` enums) match **`334`** invocations (`32.4%`), collapsing unique steps **`646 → 531`** (`-115`) — **`610 / 1,031` (`59.2%`)** of all invocations now reuse canonical steps (`0` unused bindings/variants; Rust↔Python parity verified)! |
| **BDD Behavioral Coverage** | **`74` features · `201` scen · `0.86`/kLOC** | `+1` · `+3` · `+0.01`/kLOC | `+3` · `+11` · `+0.02`/kLOC | `2.72` scen/feature · `5.13` steps/scen across `9` functional areas (`cam` `41.8%`, `setups` `17.4%`, `gui` `12.9%`, `cad` `7.0%`, `simulation` `6.0%`, `post` `5.0%`, `sketches` `4.5%`, `project` `4.0%`, `automation` `1.5%`) |
| **Verification SLOC** | `156,954` (`40.0%` of Rust) | **`+5,976`** (`+0.9 pp`) | **`+10,410`** (`+1.2 pp`) | `85,444` unit/integration test SLOC (`22.0%`, `+149`) + `69,907` `chip-bdd` (`+5,796`) + `1,603` `.feature` (`+31`) — **`0.67:1`** verification-to-production ratio (`232,750` prod SLOC) |
| **Cyclomatic Complexity** | `40,027` total · **`4.69`** avg/fn | `+694` · **`-0.05`** | `+1,770` · **`-0.08`** | **New all-time workspace low (`4.69` vs `4.74` `v0.38.0` / `4.77` `v0.37.1` / `4.84` `v0.37.0` / `5.00` `v0.36.0`)** — avg fn length shrank `46.0 → 45.5` SLOC |
| **Max Prod File LOC (shipped)** | **`2,370`** (`envelope.rs`) | **`±0`** | `+151` | **`-46.1%` below historical peak (`4,399`)**; **`0` shipped files exceed `2,500` LOC** across all `442` shipped prod files (`130` LOC headroom; held completely flat across `v0.39.0`) |
| **P95 / Avg Prod File LOC** | **`1,676`** / **`663.6`** | **`±0`** / **`±0.0`** | `+3` / `+11.9` | P95 and mean shipped production file size held completely flat across `v0.39.0` |
| **Max `chip-bdd` File LOC** | **`2,044`** (`chip-bdd/src/tests.rs`) | **`±0`** | `+128` | **`0` `chip-bdd` files exceed `2,500` LOC** across `140` harness files (`456` LOC headroom; all `+5,796` Phase 39 SLOC landed cleanly in modular files `< 2,000` LOC) |
| **Largest File Overall** | **`2,936`** (`project_integration.rs`) | `+3` | `+4` | Traditional integration test file (`crates/chip-project/tests/project_integration.rs`, `25` tests) |
| **LLM Token Usage** | **`5.42B`** @HEAD · **`5.42B`** ledger · **`96.0%`** hit | `+106.6M` (`+796K` out) | `+287.3M` (`+1.97M` out) | `23,958` calls through `5d543de` (`35.45M` out, `5.17B` cache read, `215.0M` in); full aggregate ledger ([`token-usage.json`](./token-usage.json)) reaches **`5.42B`** total / **`35.46M`** out (`23,971` calls, `91.4` out tok/SLOC) across `22` active UTC days |

> **Methodology note:** Extracted deterministically across all `490` first-parent commits (`6441f7e → 5d543de`) via [`scripts/update_progression.py`](../scripts/update_progression.py) using the same stateful Rust/WGSL comment+string lexer and brace-matched inline `#[cfg(test)] mod` scanner used in prior snapshots, upgraded in `p39-m3` (`d519b8f`) with template-aware BDD step canonicalization matching `chip-bdd`'s `StepRegistry` (`--check-step-stats-parity` passes 100% against `bdd-report --step-stats --json`) plus per-area BDD behavioral coverage extraction (`behavior/<area>/*.feature`). `Δ vs v0.38.0` (`7333b2c`) isolates the `10` commits through **`v0.39.0`** (`c70f39a..5d543de`: `v0.38.0` progression docs, Carvera built-in G28/M2 post profiles `b9fe0c3`, Phase 39 `p39-m1–p39-m5`, Phase 40 contextual BDD backlog rules `5d562e2`, and version bump `5d543de`). Combined Rust verification SLOC (`85,444` unit/integration + `69,907` `chip-bdd` = **`155,351`**, **`40.0%`** of all Rust SLOC) — or **`156,954` SLOC** including Gherkin `.feature` files — guards `232,750` SLOC of shipped non-test Rust code (a **`0.67:1`** verification-to-production ratio).

---

## 2. Progression Over Time

### Daily Velocity & Quality Trajectory (Nov 17 – Dec 8, 2026)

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
| **2026-12-08** | **9** | **+5,974** | **388,101** | **+5 (`155`)** | **929** | **201** | **22.0%** | **40.0%** | **4.69** | **2,370** | **1,676** |

### 20-Crate Architecture Breakdown at `v0.39.0` (`5d543de`)

| Crate | `5d543de` SLOC | Share | `Δ` vs `7333b2c` (`v0.39.0`) | Primary Change in `v0.39.0` (`c70f39a → 5d543de`) |
|---|---:|---:|---:|---|
| `chip-gui` | 98,754 | 25.4% | `+30` | `b9fe0c3` Carvera post-profile selector & capture alignment |
| **`chip-bdd`** | **69,907** | **18.0%** | **`+5,796`** | `p39-m1` (`8642451`, `+2,337`) pure-Rust typed parameterized step template engine (`{name:type}`, optional plural `(s)`, Rule 1 wildcard rejection, static ambiguity & `unused_enum_variants` audits, `bdd-report --step-stats [--json]`); `p39-m2` (`b264650`, `+1,758`) multi-agent MCP status bar scenarios (`+3` BDD) + `23` zero-edit templates; `p39-m4` (`1c63162`, `+1,701`) `25` Rule 5 step-family conversions onto **`59`** templates (`58` `StepParam` enums, `334` matched inv, **`20.72%`** / **`1.94×`**, **`574/574`** parity) |
| `chip-cam` | 60,867 | 15.7% | `±0` | Stable |
| `chip-cli` | 28,329 | 7.3% | `+10` | `b9fe0c3` Carvera built-in post-profile CLI parity tests |
| `chip-project` | 24,726 | 6.4% | `+3` | `b9fe0c3` Carvera post profile validation/integration test alignment |
| `chip-stock` | 23,396 | 6.0% | `±0` | Stable |
| `chip-cad` | 13,202 | 3.4% | `±0` | Stable |
| `chip-mcp` | 12,048 | 3.1% | `±0` | Stable |
| `chip-sim` | 11,122 | 2.9% | `±0` | Stable |
| `chip-demos` | 8,884 | 2.3% | `±0` | Stable (`b9fe0c3` showcase sample post-profile alignment) |
| `chip-tools` | 8,778 | 2.3% | `±0` | Stable |
| `chip-machines` | 5,060 | 1.3% | `±0` | `b9fe0c3` wired Carvera, Carvera Air, & Makera Z1 built-in machines to default `carvera` / `carvera_4axis` posts (`±0` net SLOC) |
| `chip-sketch` | 4,772 | 1.2% | `±0` | Stable |
| **`chip-post`** | **3,900** | **1.0%** | **`+135`** | `b9fe0c3` added built-in `carvera.post.toml` & `carvera_4axis.post.toml` (`G28`/`M2` homing/end, avoiding `G53 Z0`), inline G-code template comments across all built-in `.post.toml` profiles, & Carvera post integration tests |
| `chip-geom2d` | 3,303 | 0.9% | `±0` | Stable |
| `chip-fixtures` | 3,155 | 0.8% | `±0` | Stable |
| `chip-bvh` | 2,790 | 0.7% | `±0` | Stable |
| `chip-math` | 2,418 | 0.6% | `±0` | Stable |
| `chip-cl` | 1,476 | 0.4% | `±0` | Stable |
| `chip-mesh-io` | 1,214 | 0.3% | `±0` | Stable |

### `v0.39.0` Commit-by-Commit Audit (`c70f39a..5d543de`, 10 Commits)

| Commit | Track / MS | Δ Rust SLOC (Phys) | Δ `.rs` Files | Δ `#[test]` (Test SLOC) | Δ BDD (`@ignore`) | BDD Reuse (`Unique`) | Avg Cx/Fn | Max Prod / Max BDD | Key Engineering Changes |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| `c70f39a` | Prog Docs | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `12.5%` (`646`) | `4.74` | `2,370` / `2,044` | Updated progression dashboard, aggregate token ledger, & analysis through `v0.38.0` |
| `b9fe0c3` | **Carvera Posts** | `+178` (`+188`) | `±0` | `+1` (`+149`) | `±0` (`0`) | `12.5%` (`646`) | `4.74` | `2,370` / `2,044` | Added built-in `carvera.post.toml` & `carvera_4axis.post.toml` (`G28`/`M2`, no `G53 Z0`), documented G-code templates across built-in posts, & wired Carvera/Carvera Air/Makera Z1 defaults |
| `9a7d4e8` | Ph 39 Plan | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`3`) | `13.0%` (`653`) | `4.74` | `2,370` / `2,044` | Planned Phase 39 (`plans/p039-parameterized-bdd-templates/`, `+430` docs) & authored `3` `@ignore` multi-agent MCP status bar BDD scenarios |
| `8642451` | **`p39-m1`** | `+2,337` (`+2,700`) | `+2` | `+12` (`+0`) | `±0` (`3`) | `13.0%` (`653`) | `4.73` | `2,370` / `2,044` | Built zero-dep typed parameterized step template engine in `chip-bdd` (`StepParam`, `{name:type}`, optional plural `(s)`, Rule 1 wildcard rejection, ambiguity & `unused_enum_variants` audits, `bdd-report --step-stats [--json]`) |
| `b264650` | **`p39-m2`** | `+1,758` (`+2,054`) | `+2` | `+8` (`+0`) | **`+3`** (`0`) | **`15.7%` (`623`)** | `4.72` | `2,370` / `2,044` | Untagged all `3` multi-agent MCP status bar scenarios (`201` Active, `0` `@ignore`) & migrated `23` zero-edit step families onto parameterized templates (`98/623` reused) |
| `d519b8f` | **`p39-m3`** | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `15.7%` (`623`) | `4.72` | `2,370` / `2,044` | Upgraded `scripts/update_progression.py` & `docs/progression.html` with template-aware BDD reuse parity (`--check-step-stats-parity`), `12` unit tests, & BDD Behavioral Coverage / Area Breakdown dashboard panels |
| `1c63162` | **`p39-m4`** | `+1,701` (`+2,038`) | `+4` | `+9` (`+0`) | `±0` (`0`) | **`20.7%` (`531`)** | **`4.69`** | `2,370` / `2,044` | Converged `25` Rule 5 step families onto `59` parameterized templates (`58` `StepParam` enums, `334` matched inv) — **`110/531` (`20.72%`, `1.94×`)**, new all-time low **`4.69`** Cx! |
| `885dc1f` | **`p39-m5`** | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | **`20.7%` (`531`)** | **`4.69`** | `2,370` / `2,044` | Synced Phase 39 specs (`10`, `12`), `behavior/RULES.md`, & `CODEBASE_AUDIT_INSTRUCTIONS.md`; passed full 3-driver & parity release gate |
| `5d562e2` | Backlog | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | `20.7%` (`531`) | `4.69` | `2,370` / `2,044` | Recorded initial Phase 40 contextual BDD authoring rules (explicit contrasting modifiers & kebab-case enum tokens) in `BACKLOG.md` |
| `5d543de` | **`v0.39.0`** | `±0` (`±0`) | `±0` | `±0` (`+0`) | `±0` (`0`) | **`20.7%` (`531`)** | **`4.69`** | **`2,370`** / **`2,044`** | Bumped workspace/CLI docs/golden G-code/metainfo to `0.39.0` and tagged **`v0.39.0`** (`50`th release; full `fmt`, `clippy`, `deny`, `test`, & parity green) |

#### Top 10 Shipped Production `.rs` Files at `v0.39.0` (`0` Above `2,500` Ceiling!)

| Rank | File | Physical LOC | SLOC | Fns | Inline Test SLOC | Status vs `2,500` Ceiling |
|---:|---|---:|---:|---:|---:|---|
| 1 | `crates/chip-tools/src/envelope.rs` | **2,370** | 2,162 | 50 | `651` | **Below ceiling (`-130` margin)** — unchanged in `v0.39.0` (`30.1%` inline `mod tests` — top next extraction candidate) |
| 2 | `crates/chip-stock/src/gpu/tridexel.rs` | **2,260** | 2,077 | 37 | `102` | Below ceiling (`-240` margin) — unchanged in `v0.39.0` |
| 3 | `crates/chip-machines/src/builtin_machines/carvera.rs` | **2,219** | 2,143 | 11 | `0` | Below ceiling (`-281` margin) — machine catalog & harmonized tools (`Carvera` / `Carvera Air` / `Makera Z1` wired to Carvera posts) |
| 4 | `crates/chip-gui/src/panels/machine_manager.rs` | **2,193** | 2,062 | 20 | `590` | Below ceiling (`-307` margin; `28.6%` inline `mod tests`) |
| 5 | `crates/chip-gui/src/viewport/sim_gpu_render/render_handle.rs` | **2,136** | 1,917 | 38 | `1,216` | Below ceiling (`-364` margin; `63.4%` inline `mod tests`) |
| 6 | `crates/chip-gui/src/panels/setup_inspector/stock_tab.rs` | **2,130** | 2,048 | 19 | `1,002` | Below ceiling (`-370` margin; `48.9%` inline `mod tests`) |
| 7 | `crates/chip-gui/src/app/mod.rs` | **2,050** | 1,849 | 88 | `155` | Below ceiling (`-450` margin) |
| 8 | `crates/chip-cli/src/commands/sketch.rs` | **2,050** | 1,794 | 24 | `0` | Below ceiling (`-450` margin; pure-prod CLI sketch commands) |
| 9 | `crates/chip-gui/src/panels/settings.rs` | **2,049** | 1,942 | 17 | `656` | Below ceiling (`-451` margin; `33.8%` inline `mod tests`) |
| 10 | `crates/chip-cam/src/rotary/mod.rs` | **2,028** | 1,760 | 51 | `850` | Below ceiling (`-472` margin; `48.3%` inline `mod tests`) |

#### Top 6 Traditional Integration / Unit Test Files & Top 6 `chip-bdd` Harness Files (`0` `chip-bdd` Above `2,500`!)

| Category | Rank | File | Physical LOC | SLOC | Notes |
|---|---:|---|---:|---:|---|
| **Rust Tests** | 1 | `crates/chip-project/tests/project_integration.rs` | **2,936** | 2,663 | `25` tests — largest file overall (`+3` LOC in `b9fe0c3`) |
| **Rust Tests** | 2 | `crates/chip-stock/tests/gpu_parity.rs` | **2,881** | 2,610 | `17` tests — CPU/GPU heightmap & Tri-Dexel parity |
| **Rust Tests** | 3 | `crates/chip-sim/tests/driver_tests.rs` | **2,660** | 2,477 | `15` tests — simulation driver & metrology invariants |
| **Rust Tests** | 4 | `crates/chip-gui/src/panels/operation_inspector/tests.rs` | **2,648** | 2,461 | `10` tests — inspector UI state coverage |
| **Rust Tests** | 5 | `crates/chip-sim/tests/sim_integration.rs` | **2,436** | 2,191 | `18` tests — end-to-end simulation integration & Phase 32 rotary metrology |
| **Rust Tests** | 6 | `crates/chip-gui/src/viewport/pipeline_tests.rs` | **2,382** | 2,152 | `18` tests — viewport rendering, plate/datum & rotary gizmo tests |
| **`chip-bdd`** | 1 | `crates/chip-bdd/src/tests.rs` | **2,044** | 1,831 | `35` fns (`25` meta-tests) — **largest `chip-bdd` file (`-456` below `2,500` ceiling!)** |
| **`chip-bdd`** | 2 | `crates/chip-bdd/src/steps/gui/browser_and_undo.rs` | **1,940** | 1,722 | `59` fns — GUI workspace, undo/redo, & multi-agent status bar steps |
| **`chip-bdd`** | 3 | `crates/chip-bdd/src/steps/sketches.rs` | **1,866** | 1,689 | `53` fns — sketch, vector import, & text step bindings |
| **`chip-bdd`** | 4 | `crates/chip-bdd/src/steps/cam.rs` | **1,847** | 1,652 | `37` fns — CAM operation & strategy step bindings |
| **`chip-bdd`** | 5 | `crates/chip-bdd/src/steps/simulation/volumetric_and_collision.rs` | **1,645** | 1,455 | `46` fns — simulation, collision, & surface-finish step bindings |
| **`chip-bdd`** | 6 | `crates/chip-bdd/src/steps/project.rs` | **1,488** | 1,326 | `42` fns — slimmed `-24` LOC via parameterized validation & load-error templates |

---

### BDD Behavioral Coverage & Functional-Area Breakdown (`v0.39.0` `5d543de`)

New in Phase 39 (`p39-m3` `d519b8f`), [`scripts/update_progression.py`](../scripts/update_progression.py) and [`docs/progression.html`](./progression.html) track active/ignored/disabled scenario counts, behavioral density (`2.72` scenarios/feature, `5.13` steps/scenario, `0.86` active scenarios / kLOC across `232,750` shipped production SLOC), and per-area distribution across all `9` functional domains under `behavior/`:

| Functional Area | `.feature` Files | Active Scenarios | Share | Step Invocations | Avg Steps / Scenario |
|---|---:|---:|---:|---:|---:|
| **`cam`** | `24` | **`84`** | **`41.8%`** | `407` | `4.85` |
| **`setups`** | `13` | **`35`** | **`17.4%`** | `219` | `6.26` |
| **`gui`** | `12` | **`26`** | **`12.9%`** | `163` | `6.27` |
| **`cad`** | `8` | `14` | `7.0%` | `46` | `3.29` |
| **`simulation`** | `4` | `12` | `6.0%` | `60` | `5.00` |
| **`post`** | `5` | `10` | `5.0%` | `45` | `4.50` |
| **`sketches`** | `4` | `9` | `4.5%` | `36` | `4.00` |
| **`project`** | `3` | `8` | `4.0%` | `35` | `4.38` |
| **`automation`** | `1` | `3` | `1.5%` | `20` | `6.67` |
| **Total** | **`74`** | **`201`** (`0` `@ignore` · `0` `@disabled`) | **`100.0%`** | **`1,031`** | **`5.13`** |

---

### BDD Step Reuse Breakdown (Phase 28 Launch → `v0.39.0` `5d543de`)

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
| `b264650` (`p39-m2`, Phase 39) | `1,031` | `623` | `98` | `15.73%` | `1.65×` | Multi-agent MCP status bar scenarios (`+3` BDD) + `23` zero-edit parameterized templates (`-23` unique, `+17` reused) |
| **`1c63162` / `5d543de` (`v0.39.0`, Phase 39)** | **`1,031`** | **`531`** | **`110`** | **`20.72%`** | **`1.94×`** | **Parameterized BDD template breakthrough (`59` templates / `58` `StepParam` enums matching `334` inv; `-115` unique vs `v0.38.0`, `610 / 1,031` = `59.2%` of all invocations reuse canonical steps; exact baseline `82/649` = `12.63%`; `avg_fn_cx → 4.69`)** |

#### Top 10 Reused Canonical BDD Steps at `v0.39.0` (`5d543de` · `110` Reused Steps = `610 / 1,031` = `59.2%` of Invocations)

| Rank | Type | Kind | Canonical Step / Parameterized Template | Uses | Share |
|---:|:---:|---|---|---:|---:|
| 1 | `[L]` | `When` | `I generate toolpaths for the setup` | **90×** | `8.7%` |
| 2 | **`[T]`** | `When` | `I run {mode:StockSimMode} stock simulation` | **64×** | `6.2%` |
| 3 | **`[T]`** | `Then` | `{engine:SimScope} stock simulation reports zero {outcome:SimCleanOutcome}` | **35×** | `3.4%` |
| 4 | **`[T]`** | `Then` | `project validation reports {outcome:ValidationOutcome}` | **23×** | `2.2%` |
| 5 | `[L]` | `When` | `I validate the project` | **20×** | `1.9%` |
| 6 | `[L]` | `Given` | `an open desktop workspace` | **12×** | `1.2%` |
| 7 | **`[T]`** | `When` | `I invoke {action:HistoryAction}` | **12×** | `1.2%` |
| 8 | **`[T]`** | `Then` | `{engine:SimScope} stock simulation reports {severity:SimDiagSeverity} {diag:SimDiagnosticKind} diagnostic(s)` | **11×** | `1.1%` |
| 9 | **`[T]`** | `Then` | `attempting to {action:FileLoadAction} rejects the {fault:InvalidAssetFault} with a clear error` | **10×** | `1.0%` |
| 10 | **`[T]`** | `Then` | `the bottom status bar displays {count:usize} active connection(s)` | **9×** | `0.9%` |

*(Legend: `[T]` = typed parameterized template; `[L]` = literal canonical step. Seven of the top 10 most-reused steps are now typed parameterized templates!)*

---

### LLM Token Usage Breakdown (`2026-11-17` → `2026-12-08` · Aggregate Numeric Ledger)

Tracked deterministically in the privacy-safe aggregate ledger [`docs/token-usage.json`](./token-usage.json) (strictly numeric UTC-hourly and per-model counters; zero host paths, conversation IDs, titles, or prompts), protected by the 3-way workspace attribution guard, and aligned onto commits and tagged release windows via proportional intra-hour UTC interpolation in [`scripts/update_progression.py`](../scripts/update_progression.py):

- **Cumulative Totals (Full Ledger through `2026-12-08T15`, `22` active UTC days):** **`5.42B`** total tokens (`5,422,624,460`) across **`23,971`** model calls — split into **`5.17B`** prompt cache-read tokens (**`96.0%`** prompt cache hit ratio), **`215.1M`** uncached input tokens, and **`35.46M`** output tokens. (Commit-aligned cumulative at `v0.39.0` `5d543de` `15:37 UTC`: `5.42B` total / `35.45M` output / `23,958` calls.)
- **Code Generation Efficiency:** **`91.4` output tokens / Rust SLOC** (`~14.0K` total tokens / Rust SLOC; `~646` non-cached input + output tokens / Rust SLOC thanks to `96.0%` cache reuse), reflecting shipped production code (`318,194` SLOC), the `157.0k`-SLOC test/BDD verification suite, plus specs, plans, and tutorials.
- **Peak Daily & Recent Spend:** Peak day remains **`2026-12-06`** (`957.2M` total, `7.16M` output, `4,807` calls, `96.5%` cache hit). **`2026-12-07`** closed at `226.2M` total / `1.38M` output (`1,128` calls, `95.8%` cache hit) covering `v0.37.1` through `v0.38.0`, while **`2026-12-08`** (through `15:xx UTC`) spent **`104.4M`** total / **`760K`** output (`568` calls, `95.3%` cache hit) covering Carvera built-in posts, all five Phase 39 milestones (`p39-m1–p39-m5`), and the **`v0.39.0`** release.

#### Cumulative Per-Model Breakdown

| Model | Calls | Uncached Input | Cache Read | Output | Total Tokens | Share |
|---|---:|---:|---:|---:|---:|---:|
| `gemini-4-neon-high` | `22,144` | `189.9M` | `4.75B` | `32.46M` | **`4.97B`** | **`91.68%`** |
| `gemini-4-carbon-medium` | `1,523` | `17.1M` | `362.8M` | `2.28M` | **`382.2M`** | `7.05%` |
| `unspecified` *(Day-1 legacy & compaction checkpoints)* | `295` | `8.11M` | `59.9M` | `709.0K` | **`68.8M`** | `1.27%` |
| `gemini-4-hydrogen-tiered-high` | `9` | `26.7K` | `19.4K` | `7.7K` | **`53.7K`** | `<0.01%` |

#### Notable Release & Phase-Window Token Spend

| Window | Scope | Calls | Output Tokens | Total Tokens | Cache Hit % | Δ Rust SLOC |
|---|---|---:|---:|---:|---:|---:|
| **`v0.7.0`** | `M1–M28` initial core architecture (`81k` SLOC) | `3,147` | `4.13M` | **`706.6M`** | `94.3%` | `+81,107` |
| **`v0.33.0`–`v0.35.0`** | Global tools/presets, OBB pose/rotary chucks, 33 samples & 34 tutorials | `2,042` | `2.67M` | **`433.9M`** | `96.5%` | `+25,938` |
| **`v0.37.0`** | Sawtooth #4 + Waves 1–5 + `M141–M145` + BDD split Batch 1 (`28` commits) | `1,998` | `2.84M` | **`431.2M`** | `96.9%` | `+14,267` |
| **`v0.36.0`** | `M136–M140` CLI Reference, Agent Skill, & `chip-mcp` (`53` tools) | `1,647` | `2.58M` | **`307.5M`** | `96.1%` | `+20,312` |
| **`v0.28.0`** | `M101–M105` full 3-driver BDD migration (`161` scenarios) | `1,214` | `1.96M` | **`282.7M`** | `96.5%` | `+27,192` |
| **`v0.37.1`** | Full legacy BDD split (32 files), workholding polish, token UI, Flatpak (`10` commits) | `978` | `1.37M` | **`197.7M`** | `96.8%` | `+1,749` |
| **`v0.38.0`** | Planning reorg + `p38-m1–p38-m5` finish heatmap, MCP sessions/revival, BDD convergence, DX12/FXC GPU fix (`11` commits) | `864` | `1.17M` | **`180.7M`** | `95.3%` | `+8,345` |
| **`v0.39.0`** | Carvera built-in G28/M2 posts + `p39-m1–p39-m5` parameterized BDD templates & coverage telemetry (`10` commits) | `579` | `795.9K` | **`106.6M`** | `95.4%` | `+5,974` |

---

## 3. Key Engineering Conclusions (`7333b2c` → `5d543de` · `v0.39.0`)

### 1. Built-In Makera Carvera Post Profiles (`b9fe0c3`): Shop-Safe `G28`/`M2` G-Code Defaults
- Shipped dedicated read-only built-in **`carvera.post.toml`** and **`carvera_4axis.post.toml`** profiles using **`G28`** homing/retract and **`M2`** program-end sequences (avoiding `G53 Z0` moves that clash with Carvera firmware conventions), wired them as the canonical defaults for **Makera Carvera**, **Carvera Air**, and **Makera Z1** machines, added inline G-code template documentation across all built-in `.post.toml` files, and locked behavior with dedicated `chip-post` and `chip-cli` integration tests (`+178` shipped Rust SLOC, zero golden regressions).

### 2. Zero-Dependency Typed Parameterized BDD Step Templates (`p39-m1`, `p39-m2`, `p39-m4`): Step Reuse Jumps `12.54% → 20.72%` (`1.94×`)
- **`p39-m1` (`8642451`):** Built a zero-dependency pure-Rust typed parameterized step template engine inside `chip-bdd` supporting `{name:type}` placeholders for typed integer counts (`usize`, `u32`, `i32`) and closed-set `StepParam` domain enums plus optional plural `(s)` suffixes. Mechanically enforces `behavior/RULES.md` **Rule 1** by rejecting unconstrained `str`/`f64` wildcards at registration time, adds static ambiguity audits and `unused_enum_variants` dead-variant checks, and exposes `bdd-report --step-stats [--json]`.
- **`p39-m2` (`b264650`) & `p39-m4` (`1c63162`):** Implemented and untagged `3` multi-agent MCP status bar connection scenarios (`behavior/gui/mcp_multi_agent_connections.feature`, lifting the suite to **`201` Active scenarios across `74` features** / **`574/574` 3-driver parity**, `0` `@ignore`, `0` NYS), migrated `23` zero-edit step families (`p39-m2`), and consolidated `25` Rule 5 convergence families (`p39-m4`) onto **`59` parameterized templates** backed by **`58` cohesive `StepParam` enums** matching **`334` invocations**.
- Template-aware canonical step reuse leaped from **`81 / 646` (`12.54%`, `1.56×`)** at `v0.38.0` to **`110 / 531` (`20.72%`, `1.94×`)** at `v0.39.0` — shrinking unique canonical steps by **`-115`** (`-247` since the Phase 38 pre-convergence peak of `778`), bringing **`610 / 1,031` (`59.2%`)** of all Gherkin step invocations onto canonical reused steps (`0` unused bindings, `0` unused enum variants), and driving workspace **`avg_fn_cx`** down to a **new all-time low of `4.69`** (`45.5` avg SLOC/fn) with **`0` files exceeding `2,500` LOC**.

### 3. Template-Aware Progression Parity & Behavioral Coverage Telemetry (`p39-m3`, `p39-m5`)
- **`p39-m3` (`d519b8f`):** Upgraded [`scripts/update_progression.py`](../scripts/update_progression.py) and [`docs/progression.html`](./progression.html) to parse `StepParam` enums and template registrations deterministically across Git history, enforced exact Rust↔Python metric agreement via `--check-step-stats-parity` plus `12` unit tests in [`scripts/tests/test_progression_templates.py`](../scripts/tests/test_progression_templates.py), and added **BDD Behavioral Coverage** and **Functional Area Breakdown** dashboard panels.
- **`p39-m5` (`885dc1f`) & `v0.39.0` (`5d543de`):** Synchronized `specs/10-roadmap.md`, `specs/12-behavior-testing.md`, `behavior/RULES.md`, and `CODEBASE_AUDIT_INSTRUCTIONS.md`, recorded initial Phase 40 contextual BDD authoring rules (`5d562e2`), refreshed CLI reference docs, all `21` golden G-code headers, and Flatpak metainfo, and passed the full `AGENTS.md` §4 release gate (`fmt`, dual `clippy`, dual `cargo deny`, `WGPU_BACKEND=vulkan cargo test --locked --workspace`, Python unit tests, and `--check-step-stats-parity`) at just **`106.6M` total tokens** (`795.9K` output) for the entire release window.

---

## 4. Prior (`v0.38.0` / `7333b2c`) Recommendations — Status Scorecard

| # | `v0.38.0` Recommendation | Status | Exact Before → After Evidence (`7333b2c → 5d543de`) |
|---:|---|---|---|
| **1** | **Extract inline tests from `crates/chip-tools/src/envelope.rs` before next tool-geometry feature** | **Deferred cleanly (untouched)** | `envelope.rs` stayed flat at **`2,370` LOC** (`-130` margin, `651` inline test SLOC) and `tridexel.rs` stayed flat at **`2,260` LOC** because `v0.39.0` made zero tool/GPU-stock edits (`0` shipped files `> 2,500`). Remains queued ahead of the next tool-geometry touch. |
| **2** | **Schedule remaining 4-axis simultaneous speed control & reachability work from `BACKLOG.md`** | **Queued in `BACKLOG.md`** | Preserved cleanly in [`BACKLOG.md`](../BACKLOG.md) while Phase 39 completed the BDD template & telemetry infrastructure and `b9fe0c3` delivered built-in Carvera `3-axis`/`4-axis` post profiles. |
| **3** | **Add Parameterized BDD Step Templates from `BACKLOG.md`** | **Completed & Exceeded (`p39-m1–p39-m5`)** | Delivered the zero-dep pure-Rust typed template engine (`59` templates, `58` `StepParam` enums, `334` matched inv), Rust↔Python `--check-step-stats-parity`, & behavioral coverage charts — lifting reuse from **`12.54%` (`1.56×`) → `20.72%` (`1.94×`)** (`-115` unique steps, `59.2%` of all invocations reused, `0` unused variants/bindings)! |
| **4** | **Advance high-leverage ecosystem & CAD prep workflows from `BACKLOG.md`** | **Queued in `BACKLOG.md`** | Standalone G-code backplot, live CAD auto-reload, tool interop/setup sheets, & sim video export remain cleanly prioritized in [`BACKLOG.md`](../BACKLOG.md). |
| **5** | **Preserve `avg_fn_cx < 4.80`, `PLANNING.md` discipline, & `ui_hygiene_guards` burn-down** | **Exceeded (`9a7d4e8..5d543de`)** | Drove **`avg_fn_cx`** from `4.74 → 4.69` (**new all-time low**, `45.5` SLOC/fn), followed atomic `PLANNING.md` + planning-time `@ignore` (`3 → 0`) discipline, and passed all release parity/deny/BDD gates (`574/574` parity, `0` `@ignore`, `0` NYS). |

---

## 5. Next Recommendations & Watch-Items Going Into Phase 40 (`5d543de` · `v0.39.0` Released)

1. **Evaluate Composable Contextual BDD World & Step Builders (Candidate Phase 40 in [`BACKLOG.md`](../BACKLOG.md)):**
   - With `59` parameterized templates lifting canonical step reuse to **`20.72%` (`1.94×`)**, most of the remaining `421` single-use steps are monolithic `Given` project/model/setup/operation fixture permutations across `cam` (`84` scenarios), `setups` (`35`), `simulation` (`12`), and `post` (`10`). Cursor-based composable `BddWorld` builders and a shared `ModelFeatures` contract — governed by the explicit contrasting-modifier and kebab-case enum token rules recorded in [`BACKLOG.md`](../BACKLOG.md) (`5d562e2`) — can collapse those `Given` permutations cleanly while keeping `v0.39.0` as an isolated baseline.
2. **Extract Inline Tests From `crates/chip-tools/src/envelope.rs` Before Next Tool-Geometry Feature:**
   - `envelope.rs` sits at **`2,370` LOC** (`130` LOC below the `2,500` watch ceiling, with `651` SLOC in inline `mod tests`), and `crates/chip-stock/src/gpu/tridexel.rs` sits at `2,260` LOC. Extract inline tests into sibling test modules when next touched so shipped production files keep comfortable headroom under `2,500` LOC.
3. **Schedule 4-Axis Simultaneous Speed Control (`G93`) & Reachability Audit From [`BACKLOG.md`](../BACKLOG.md):**
   - Advance *Consistent Speed Control for 4-Axis Simultaneous Milling* and the *4-Axis Milling Reachability Audit & Additional Rotary Strategies* in modular `rotary4axis_sim/` submodules, using Phase 38's surface cutting-speed heatmap directly to verify angular velocity-spike elimination.
4. **Advance High-Leverage Ecosystem & CAD Prep Workflows From [`BACKLOG.md`](../BACKLOG.md):**
   - Prioritize *Standalone G-Code Backplot & Crash Verification Mode*, *Live CAD Auto-Reload & Diff Preview*, *Broader Tool Library Interop & Printable Setup Sheets*, and *Simulation Video Export* atop `SimDiagnosticCounts`, the pure-Rust surface-finish post-pass, and full CLI/MCP/BDD parity.
5. **Preserve `avg_fn_cx < 4.75`, Template Hygiene, & CI Parity Gates:**
   - Hold workspace `avg_fn_cx < 4.75` (currently **`4.69`**), keep `bdd-report --driver all --fail-on-unsupported --fail-on-ignored`, `python3 scripts/update_progression.py --check-step-stats-parity`, `0` unused step bindings/enum variants, and `0` `cargo deny` warnings green on every milestone, and continue trimming legacy allowlist entries in [`crates/chip-gui/tests/ui_hygiene_guards.rs`](../crates/chip-gui/tests/ui_hygiene_guards.rs) when touching older panels.
