[Phase 45 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p45-m5 Implementation Plan — Honest CLI & MCP Surface Cleanup and 80%+ BDD Coverage

## Goals & Coverage Targets

Eliminate every automation-surface BDD anti-pattern (`H3`, `H4`, `H5`, `H6`, `L5`) — deleting hidden catalog/`docgen` sweeps, hidden 9-command sketch blocks, fake `new_headless_app()` GUI parity, driver-bypassing `McpServer` calls, and opaque `CliWorkflowKind`/`McpToolGroup` macros — while lifting both `chip-cli` and `chip-mcp` cleanly above **80%** combined BDD line coverage (`v0.44.0` baseline from `docs/bdd-coverage.json`, `schema_version = 2`).

Two high-yield, genuinely user-facing gaps drive the lift:
- **`chip-cli` (`+1,112` L needed):** **111 `if json { ... } else { ... }` human-readable terminal formatter branches** (`~1,500–2,000+` LOC) currently skipped because `CliDriver` always passes `--json`, plus CLI negative error exits and `workholding add-fixture-model` / `workholding remove`.
- **`chip-mcp` (`+472` L needed):** `crates/chip-mcp/src/transport/sessions.rs` (`476` LOC currently at **`0%`**), real loopback HTTP transport paths in `transport/http.rs` (`Transfer-Encoding: chunked`, CORS `Origin`, non-loopback `Host`, `DELETE` teardown, malformed JSON/headers), `security.rs` / `protocol.rs`, and structured negative executor/resource/prompt errors.

| Crate | `v0.44.0` Combined Line % | Covered / Total | Uncovered | Lines Needed for 80% | Est. Honest Lift | Expected Post-Milestone % |
|---|---:|---:|---:|---:|---:|---:|
| `chip-cli` | **71.98%** | `9,977 / 13,861` | `3,884` | **`+1,112`** | `~1,335 L` | **~82–86%** |
| `chip-mcp` | **75.27%** | `7,510 / 9,977` | `2,467` | **`+472`** | `~775 L` | **~84–88%** |
| **Milestone Total** | — | **`17,487 / 23,838`** | **`6,351`** | **`+1,584`** | **`~2,110 L`** | **Both crates `>= 82%`** |

Untags **`10` incoming `@ignore` scenarios** across **`2` `.feature` files**:
- `behavior/automation/cli_human_output_and_errors.feature` (`5` scenarios)
- `behavior/automation/mcp_http_sessions_and_errors.feature` (`5` scenarios)

---

## Stretched-Step Cleanup Plan

Phase 45 includes explicit user-approved refactors (per `behavior/RULES.md` Rule 5) to make `cli_full_subcommand_parity.feature` and `mcp_full_surface_and_resources.feature` 100% honest, properly scoped to their real drivers, and free of coverage padding:

| Cleanup ID | Step / Feature Location | Implementation Location | Defect Removed & Concrete Refactor |
|---|---|---|---|
| **H3** | Scenarios 1–4 in `behavior/automation/mcp_full_surface_and_resources.feature` | `crates/chip-bdd/src/steps/mcp_full_surface.rs:201–276`, `474–1078`, `1308–1501` (`1,780` LOC) | Remove the complete `world.driver` bypass (direct `McpServer::new(HeadlessMcpBackend)` instantiation even under `cli`/`gui` drivers), decompose the 3 opaque `McpToolGroup` macros bundling 34 MCP tools into focused domain scenarios, and delete the 5 unasserted `let _ = sess.server.handle_*` JSON-RPC error probes (L1337–1362). **Refactor:** Scope MCP-surface scenarios cleanly to `DriverKind::Mcp` (returning `StepError::NotApplicableToDriver` on non-MCP drivers, except Scenario 4's `@gui` live desktop bridge which runs on `DriverKind::Gui`) or route shared project/setup/op operations through `BddDriver`. Migrate low-level JSON-RPC framing probes into asserting unit tests in `crates/chip-mcp/src/server.rs` / `protocol.rs`. |
| **H4** | `workholding-and-samples` in `behavior/automation/cli_full_subcommand_parity.feature:31–35` | `crates/chip-bdd/src/steps/cli_full_parity/workholding_verify_sim.rs:124–243` (`120` LOC padding) | Delete L124–243 (`1b`), which secretly ran 15+ unrelated CLI commands on a scratch project copy (`add-vise`, `add-clamp`, `add-spoilboard`, `add-vblock`, `add-parallels`, `add-block123`, `add-plate`, `add-rotary`, `tools calc`, `machines list/inspect`, `posts list`, `transform-model --setup`, 11-cutter `tools import-fusion`) **and** called Rust internals `chip_cli::docgen::{extract_cli_schema, render_cli_reference_markdown, render_cli_reference_html}` directly. **Refactor:** Move `docgen` schema/Markdown/HTML assertions into dedicated unit tests under `crates/chip-cli/src/docgen/` (alongside `cli_docs_parity`), and cover human-readable catalog output and custom fixture model add/remove honestly in `behavior/automation/cli_human_output_and_errors.feature`. |
| **H5** | `validate-sim-measure-flags` in `behavior/automation/cli_full_subcommand_parity.feature:44–50` | `crates/chip-bdd/src/steps/cli_full_parity/workholding_verify_sim.rs:740`, `805–964` (`exercise_remaining_sketch_cli_subcommands`, `160` LOC) | Delete L740 and L805–964, which secretly ran 9 unrelated `sketch` CLI subcommands (`list`, `inspect`, `add-circle`, `add-slot`, `add-polygon`, `add-polyline`, `move-entity`, `remove-entity`, `rebuild`) inside the validate/sim/measure scenario. Ensure those sketch CLI subcommands are exercised honestly by `CliDriver` in the sketch `.feature` scenarios (`behavior/sketches/sketch_primitives_and_vectors.feature` and `hershey_fonts_snapping_and_picking.feature`). |
| **H6** | Scenarios 1–3 in `behavior/automation/cli_full_subcommand_parity.feature:7–29` | `crates/chip-bdd/src/steps/cli_full_parity/{mod.rs,project_setup_crud.rs,op_keepout_crud.rs,tools_crud.rs}` | Eliminate fake GUI parity (`let (_ctx, mut app) = new_headless_app()` with `0` rendered frames and direct `app.project_mut()` Rust mutations) and eliminate direct `InProcess`/`Mcp` bypasses. **Refactor:** Decompose the 6 opaque `CliWorkflowKind` bundles (`project-and-setup-crud`, `op-and-keepout-crud`, `tools-full-crud`, `workholding-and-samples`, `verify-gcode-flags`, `validate-sim-measure-flags`) into focused, honest CLI scenarios scoped to `DriverKind::Cli` (`StepError::NotApplicableToDriver` on `InProcess`/`GUI`/`MCP`, or route genuinely shared domain assertions honestly through `BddDriver`). |
| **L5** | `verify-gcode-flags` in `behavior/automation/cli_full_subcommand_parity.feature:37–42` | `crates/chip-bdd/src/steps/cli_full_parity/workholding_verify_sim.rs:300–605` (`run_verify_gcode_flags`) | Remove the 3 unmentioned extra G-code files synthesized silently inside `When`; declare every G-code input program explicitly in `Given` (valid multi-pass program, rapid-crash program, inch-fallback / absolute-IJK program) so `When` verifies only the declared inputs. |

---

## Honest Step Reuse & Narrow Atomic Step / Enum Design

> [!IMPORTANT]
> **Anti-Pattern Guardrail:** `p45-m5` **DECOMPOSES AND RETIRES** `CliWorkflowKind` and `McpToolGroup` rather than adding a single variant to them, and adds **ZERO** variants to `InspectorTabKind`, `WorkspaceShortcutKind`, `GuiModalKind`, or `OpPassModifier` macros. Every new `StepParam` token is a small, cohesive, lowercase ASCII `kebab-case` domain noun/verb (`behavior/RULES.md` Rules 1–7) with zero unconstrained `str`/`f64` wildcards.

### 1. `chip-cli` (`commands/{inspect,setup,op,measure,validate_sim_build,tools,machines,posts,generate,advisor,verify_gcode,workholding}.rs`)
- **Reused Atomic Steps:** Existing project, setup, operation, simulation, and workholding `Given` builders (`Given a {model:ModelArchetype} 3D model`, `Given a {kind:SetupKind} setup with {stock:StockPreset} stock`, `Given a {op:CamOpKind} operation with a {cutter:CutterClass} cutter`).
- **Narrow Atomic `@cli` Steps & Closed-Set Enums (`crates/chip-bdd/src/steps/params/gui_mcp.rs` or dedicated `cli_mcp_p45.rs`):**
  - `CliHumanCommandGroup`: cohesive literal human-output scopes (`project-and-geometry-inspection` covering `inspect`, `setup list/inspect`, `op list/inspect`, `measure`, `validate`; `catalog-listings` covering `tools`, `machines`, `posts`, `materials`, `samples`; `pipeline-and-verify-summaries` covering `generate`, `sim`, `advisor`, `verify-gcode`, `post`) bound to `When I run the CLI {scope:CliHumanCommandGroup} commands in human-readable format` and `Then the CLI terminal output displays structured {scope:CliHumanCommandGroup} summaries` (invoking `chip_cli::run_from_args` *without* `--json` and asserting readable non-JSON table/section output).
  - `CliErrorCase` (`missing-project-file`, `unknown-setup-id`, `unknown-op-id`, `unknown-tool-id`, `unknown-machine-id`, `unknown-post-id`) bound to `When I invoke the CLI with the {case:CliErrorCase} error condition` and `Then the CLI exits with a non-zero error explaining {case:CliErrorCase}`.
  - Atomic CLI fixture commands (`When I attach a custom fixture model via CLI` / `When I remove the custom fixture via CLI`) exercising `AddFixtureModelArgs` (`workholding add-fixture-model`) and `RemoveFixtureArgs` (`workholding remove`) in `crates/chip-cli/src/commands/workholding.rs` with persisted reload verification.

### 2. `chip-mcp` (`transport/sessions.rs`, `transport/http.rs`, `security.rs`, `protocol.rs`, `base64.rs`, `executor/*`, `catalog/{resources,prompts}.rs`)
- **Reused Atomic Steps:** Existing MCP server/project setup steps (`Given a {model:ModelArchetype} 3D model`, `Given the local automation server is running in {mode:AutomationServerMode} mode`).
- **Narrow Atomic `@mcp` Steps & Closed-Set Enums:**
  - Real loopback HTTP session lifecycle (`start_http_server_with_hooks` + `McpSessionRegistry` in `transport/sessions.rs`):
    - `When multiple MCP HTTP clients connect with distinct identities and one closes with HTTP DELETE` -> asserts `McpSessionsSnapshot` active count, sanitized `User-Agent` client metadata (`MAX_SANITIZED_CLIENT_LABEL_CHARS`), and clean session removal.
    - `When an idle MCP HTTP session exceeds its session timeout` -> asserts `McpSessionRegistry` TTL sweep removes the expired session and subsequent requests with that `Mcp-Session-Id` are rejected.
    - `When an MCP HTTP client sends chunked framing, ping, and initialized notification` -> exercises `Transfer-Encoding: chunked` decoding in `transport/http.rs` and `ping` / `notifications/initialized` handling in `protocol.rs`.
  - `McpHttpRejectCase` (`malformed-json`, `unknown-method`, `invalid-session-id`, `disallowed-origin-cors`, `non-loopback-host`) bound to `When an MCP HTTP client sends a {case:McpHttpRejectCase} request` and `Then the MCP HTTP transport rejects {case:McpHttpRejectCase} with the expected HTTP and JSON-RPC error` (covering `http.rs` + `validate_http_request_security` in `security.rs`).
  - `McpExecutorErrorCase` (`unopened-project`, `missing-setup-id`, `missing-op-id`, `missing-tool-id`, `unknown-resource-uri`, `unknown-prompt-name`, `read-only-write-refusal`) bound to `When an MCP client triggers the {case:McpExecutorErrorCase} failure` and `Then the MCP server returns a structured {case:McpExecutorErrorCase} error` (covering `executor/*`, `catalog/resources.rs`, `catalog/prompts.rs`, and `require_write_access`).

---

## Scope, Disjoint Ownership, & Driver Wiring

- **Branch / Worktree:** `phase-45-m5` / `../ChipCutter-wt-p45-m5` (disjoint from `p45-m2`, `p45-m3`, and `p45-m4`).
- **Owned Files:**
  - `crates/chip-bdd/src/steps/mcp_full_surface.rs` (H3 cleanup) & `crates/chip-bdd/src/steps/mcp_http_sessions_p45.rs` *(NEW)*
  - `crates/chip-bdd/src/steps/cli_full_parity/{mod,project_setup_crud,op_keepout_crud,tools_crud,workholding_verify_sim}.rs` (H4, H5, H6, L5 cleanups)
  - `crates/chip-bdd/src/steps/cli_human_errors_p45.rs` *(NEW)* — non-`--json` human-readable CLI output, negative CLI error exits, and `workholding add-fixture-model` / `remove`
  - `crates/chip-bdd/src/steps/params/gui_mcp.rs` (retire/slim `CliWorkflowKind` & `McpToolGroup`; add cohesive `CliHumanCommandGroup`, `CliErrorCase`, `McpHttpRejectCase`, `McpExecutorErrorCase`)
  - `crates/chip-bdd/src/driver/{mod,cli,mcp}/` — keep all CLI execution routed through `chip_cli::run_from_args` inside `CliDriver` (so LLVM source-based coverage captures `100%` of `chip-cli` lines in the `cli` profile) and all MCP HTTP/JSON-RPC execution routed through `McpDriver` (capturing `chip-mcp` in the `mcp` profile)
  - `crates/chip-bdd/src/p45_m5_negative_tests.rs` *(NEW)* — Rule 4 negative assertion tests
  - `crates/chip-cli/src/docgen/` *(NEW/extended unit tests migrated from H4)* and `crates/chip-cli/src/commands/` *(only if exercising non-`--json` printers or error exits reveals a real CLI bug; any flag/help change must regenerate `docs/cli-reference.{md,html}` and update `skills/chipcutter-cli/` in lockstep)*
  - `crates/chip-mcp/src/` *(migrated low-level JSON-RPC probes from H3 + only genuine bugs uncovered in `transport/http.rs`, `transport/sessions.rs`, or `executor/*`)*
  - `behavior/automation/mcp_full_surface_and_resources.feature`, `behavior/automation/cli_full_subcommand_parity.feature` (approved H3/H4/H5/H6/L5 cleanups)
  - `behavior/automation/cli_human_output_and_errors.feature`, `behavior/automation/mcp_http_sessions_and_errors.feature` (untag `@ignore`)
- **Driver Wiring Matrix (`0` `NotYetSupported`):**
  - **`@cli` scenarios (`behavior/automation/cli_human_output_and_errors.feature`, `5` scenarios + cleaned-up CLI-specific scenarios in `cli_full_subcommand_parity.feature`):** Execute natively on `DriverKind::Cli`; return `StepError::NotApplicableToDriver` cleanly on `InProcess`, `GUI`, and `MCP` (zero fake `new_headless_app()` calls).
  - **`@mcp` scenarios (`behavior/automation/mcp_http_sessions_and_errors.feature`, `5` scenarios + cleaned-up MCP-specific scenarios in `mcp_full_surface_and_resources.feature`):** Execute natively on `DriverKind::Mcp` over real loopback TCP HTTP + `McpServer`; return `StepError::NotApplicableToDriver` cleanly on `InProcess`, `CLI`, and `GUI` (Scenario 4's `@gui` live desktop bridge continues executing on `DriverKind::Gui`).
- **Invariants Preserved:**
  - **`size_of::<Cli>() <= 64` & `size_of::<Commands>() <= 32`** (`cli_parser_fits_inside_small_windows_stack` under `768 KiB` stack in `crates/chip-cli/src/main.rs`).
  - `cli_docs_parity` and `cli_skill_parity` remain `100%` green.
  - `chip-mcp` remains strictly UI-agnostic (zero `egui`/`eframe`/`wgpu` dependencies); loopback HTTP security defaults (`127.0.0.1`, `MAX_HEADER_BYTES`, `MAX_BODY_BYTES`, `constant_time_eq` bearer auth) remain strictly enforced.
  - Zero `unwrap()`/`expect()` in library crates; all modified `.rs` files stay strictly `<= 2,500` LOC.

---

## Rule 4 Negative Assertion Unit Tests (`#[cfg(test)]`)

Add deterministic negative tests in `crates/chip-bdd/src/p45_m5_negative_tests.rs` proving every new or refactored `Then` assertion fails on defective state:
1. **CLI Human-Readable Output & Errors:** Reject JSON blobs (`{...}`) when human-readable terminal summaries are asserted; reject empty stdout or missing domain columns/totals; reject exit code `0` or empty/generic stderr on `missing-project-file`, `unknown-setup-id`, `unknown-op-id`, `unknown-tool-id`, `unknown-machine-id`, and `unknown-post-id`; reject missing fixture persistence after `workholding add-fixture-model` or leftover fixture after `workholding remove`.
2. **MCP HTTP Sessions & Security:** Reject missing `User-Agent` client tracking or unremoved sessions after `DELETE`; reject active-session leakage after TTL expiry; reject corrupted decoded payloads from `Transfer-Encoding: chunked`; reject HTTP `200` on `malformed-json`, `unknown-method`, `invalid-session-id`, `disallowed-origin-cors`, or `non-loopback-host`.
3. **MCP Executor Negative Paths:** Reject non-error tool/resource/prompt results on `unopened-project`, `missing-setup-id`, `missing-op-id`, `missing-tool-id`, `unknown-resource-uri`, `unknown-prompt-name`, and `read-only-write-refusal`, and verify read-only refusal leaves project state byte-identical.

---

## Incoming `@ignore` Scenarios Untagged (`2` Files, `10` Scenarios)

| Feature File | Scenarios Untagged | Target Crate & Subsystems | Drivers |
|---|---:|---|---|
| `behavior/automation/cli_human_output_and_errors.feature` | `5` | `chip-cli`: human-readable inspection printers (`inspect`, `setup`, `op`, `measure`, `validate`), catalog printers (`tools`, `machines`, `posts`, `materials`, `samples`), pipeline/verify printers (`generate`, `sim`, `advisor`, `verify-gcode`, `post`), 6 negative error exit cases, `workholding add-fixture-model` + `remove` | CLI (`IP`/`GUI`/`MCP`: N/A) |
| `behavior/automation/mcp_http_sessions_and_errors.feature` | `5` | `chip-mcp`: multi-session registry + `User-Agent` + HTTP `DELETE` (`transport/sessions.rs`), idle TTL session expiry (`transport/sessions.rs`), `Transfer-Encoding: chunked` + `ping` + `notifications/initialized` (`transport/http.rs`, `protocol.rs`), 5 HTTP/CORS/Host/JSON security rejections (`transport/http.rs`, `security.rs`), 7 structured executor/resource/prompt negative errors (`executor/*`, `catalog/*`) | MCP (`IP`/`CLI`/`GUI`: N/A) |

---

## Verification Plan

1. **Formatting & Lints:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
2. **CLI Stack Guard (`size_of::<Cli>() <= 64`), Docgen Parity, & Crate Unit Tests:**
   - `cargo test --locked -p chip-cli` (explicitly verifying `cli_parser_fits_inside_small_windows_stack` — `size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`, `768 KiB` stack — plus migrated `docgen` unit tests)
   - `cargo test --locked -p chip-cli --test cli_docs_parity --test cli_skill_parity`
   - `cargo test --locked -p chip-mcp` (including migrated JSON-RPC framing tests and `transport/sessions.rs` / `http.rs` tests)
   - `cargo test --locked -p chip-bdd --lib`
   - `cargo test --locked -p chip-bdd --test behavior_scenarios`
3. **4-Driver BDD Execution (Single-Threaded Lavapipe Vulkan for GUI):**
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd -- --test-threads=1`
   - `CHIP_BDD_DRIVER=mcp cargo test --locked -p chip-bdd`
   - `WGPU_BACKEND=vulkan cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported`
4. **Coverage & Step-Stats Verification:**
   - `python3 scripts/update_progression.py --check-step-stats-parity`
   - Run targeted LLVM BDD coverage check confirming `chip-cli` and `chip-mcp` each exceed **80.0%** combined line coverage (and `crates/chip-mcp/src/transport/sessions.rs` lifts from `0%` to substantive coverage).
