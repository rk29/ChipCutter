# Milestone p39-m2 Implementation Plan — Multi-Agent Status Bar Scenarios & Zero-Edit Closed-Set Step Template Consolidation

## Goal

Exercise the new parameterized step template engine in real production BDD scenarios without touching a single pre-existing `.feature` file:
1. Implement multi-session MCP connection step bindings in `crates/chip-bdd/src/steps/gui/mcp_agent_status.rs` using `Then the bottom status bar displays {count:usize} active connection(s)` and companion parameterized connection steps, verifying and untagging all **3 incoming `@ignore` scenarios** in `behavior/gui/mcp_multi_agent_connections.feature` across `InProcess` and `GUI` (`Not Applicable` on `CLI`).
2. Consolidate **23 audited existing zero-edit closed-set enum step families** across `crates/chip-bdd/src/steps/**` onto typed `StepParam` templates—deleting redundant duplicate handlers and adding Rule 4 negative assertion unit tests for every consolidated `Then` template with **zero edits to any pre-existing `.feature` file**.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-39-m2` / `../ChipCutter-wt-p39-m2` *(may run in parallel with `p39-m3` once `p39-m1` lands on the phase branch; disjoint file ownership from `scripts/update_progression.py`)*
- **Crates & Files:**
  - `behavior/gui/mcp_multi_agent_connections.feature` — untag all 3 `@ignore` scenarios once implemented and verified across `InProcess` and `GUI` (`Not Applicable` on `CLI`)
  - `crates/chip-bdd/src/steps/params.rs` *(NEW)* — cohesive closed-set `StepParam` domain enums shared across step modules (registered once in `steps::build_default_registry`)
  - `crates/chip-bdd/src/steps/gui/mcp_agent_status.rs` — extend `McpAgentStatusCapture` to track multiple concurrent active MCP client sessions (`Vec<ActiveAgentSession>`), wire parameterized connection setup/action/assertion templates (`{count:usize}` + `(s)` pluralization), verify singular (`MCP: <Agent> ({port})`) vs. plural (`MCP: 2 Agents ({port})`) status bar pills, sanitized multi-agent hover tooltip details, clean decrement (`2 → 1 → 0`), and `<= 1.0 px` layout stability
  - `crates/chip-bdd/src/steps/**` — consolidate the 23 zero-edit closed-set enum families listed below onto `StepParam` templates (including `setups/expanded_workholding.rs`, `sketches.rs`, `post/posting.rs`, `post/dialects_and_split.rs`, `gui/browser_and_undo.rs`, and `cam_boundaries/bounds_3d_silhouette.rs` alongside the simulation, validation, fixture, browser, and automation modules) and delete superseded duplicate step handlers
  - `crates/chip-bdd/src/tests.rs` — add Rule 4 negative assertion unit tests for every consolidated `Then` template (including `Then the bottom status bar displays {count:usize} active connection(s)` failing when observed count != expected count, and negative tests for consolidated diagnostic/validation/posting/pick/undo/suppression/through-hole-fill `Then` templates)
- **New Dependencies:** None.
- **Invariants Preserved:**
  - **Zero Edits to Pre-Existing `.feature` Files:** Only `behavior/gui/mcp_multi_agent_connections.feature` is modified (solely to remove `@ignore` tags). All `73` pre-existing `.feature` files remain byte-for-byte unchanged in `p39-m2`.
  - **Zero Bearer-Token Leakage & Sanitized Multi-Agent Details:** Hover tooltips and status bar labels for multiple concurrent agents sanitize every client name/version to printable ASCII and never leak tokens.
  - **Static Soundness:** `validate_templates()`, `unused_bindings()`, and `unused_enum_variants()` all report `0` errors.
  - **100% Three-Driver Parity:** `201` Active scenarios (`201/201` `InProcess`, `173/173` `CLI`, `200/200` `GUI`, `0` `@ignore`, `0` `Not Yet Supported`).

---

## Proposed Changes

### 1. Multi-Agent Status Bar Parameterized Step Bindings (`mcp_agent_status.rs`)
Extend `McpAgentStatusCapture` from a single `Option<String>` session ID to `active_sessions: Vec<TrackedAgentSession>` (storing session ID, sanitized client label, and version for each concurrent HTTP client) and register:
- `Given the local automation server has {count:usize} active connection(s)` — initializes `count` distinct concurrent MCP client sessions via real loopback HTTP `initialize` calls (`Mcp-Session-Id`) with distinct generated client names and pumps status bar frames until `connected_agent_count == count`.
- `When I connect {count:usize} external automation agent(s) to the running automation server` — connects `count` additional distinct external MCP client sessions (including control-character / ANSI-escape sanitization test payloads) and pumps frames.
- `When I disconnect {count:usize} connected automation agent(s)` — sends real `DELETE /mcp` teardown requests for `count` active tracked sessions and pumps frames.
- `Then the bottom status bar displays {count:usize} active connection(s)` — asserts `snapshot.connected_agent_count == count`, verifies `StatusBarMcpPillState::is_listening()` when `count == 0` vs. `StatusBarMcpPillState::ConnectedAgents { active_agent_count == count, .. }` when `count >= 1`, and confirms rendered status bar text matches the expected state (listening label for `0`, single sanitized agent label for `1`, plural `MCP: {count} Agents ({port})` for `>= 2`).
- `Then the bottom status bar displays a plural multi-agent indicator with sanitized details for all connected agents and stable layout` — asserts rendered pill displays `MCP: 2 Agents ({port})`, hover tooltip lists every connected agent's sanitized ASCII label without control sequences, and status bar height stays within `<= 1.0 px` of `STATUS_BAR_HEIGHT` across all recorded frames.

### 2. Zero-Edit Closed-Set `StepParam` Template Consolidation (`23` Audited Families)
Consolidate the following `23` verified zero-edit families across `crates/chip-bdd/src/steps/**` (every variant already exists verbatim across `behavior/**/*.feature`, requiring **zero** `.feature` edits):

| # | Canonical Parameterized Template | Closed-Set `StepParam` Enum & Verified Variants | Exact Entries Collapsed |
|---|---|---|---|
| 1 | `Then stock simulation reports a critical {diag:CriticalSimDiagnostic} diagnostic` | `CriticalSimDiagnostic`: `fixture collision` (3×), `rapid crash` (1×), `target-part gouge` (1×), `tool holder collision` (1×) | `4 → 1` (−3) |
| 2 | `Then project validation reports a validation {severity:ValidationSeverity}` | `ValidationSeverity`: `error` (15×), `warning` (3×) | `2 → 1` (−1) |
| 3 | `When I run {mode:SimMode} stock simulation for the setup` | `SimMode`: `volumetric 3D` (14×), `4th-axis rotary` (13×) | `2 → 1` (−1) |
| 4 | `When I {toggle:EnableDisable} automatic rapid fixture avoidance for the setup` | `EnableDisable`: `disable` (1×), `enable` (1×) | `2 → 1` (−1) |
| 5 | `When I pick a planar face and a cylindrical bore in the 3D viewport for {role:ViewportPickRole} targets` | `ViewportPickRole`: `cutting` (1×), `keep-out` (1×) | `2 → 1` (−1) |
| 6 | `Then the {role:ViewportPickRole} target viewport picks bind the exact targeted planar face and cylindrical bore` | `ViewportPickRole`: `cutting` (1×), `keep-out` (1×) | `2 → 1` (−1) |
| 7 | `Given a built-in read-only {profile:ProfileKind} profile` | `ProfileKind`: `machine` (1×), `post-processor` (1×) | `2 → 1` (−1) |
| 8 | `Given {shape:HoldingTabShape} holding tabs shorter than the part height` | `HoldingTabShape`: `rectangular` (1×), `triangular` (2×) | `2 → 1` (−1) |
| 9 | `When I anchor the setup work coordinate system to the reference dowel pin with a {datum:DowelPinZDatum} top Z datum` | `DowelPinZDatum`: `plate` (1×), `stock` (1×) | `2 → 1` (−1) |
| 10 | `When I duplicate the {target:BrowserDupTarget} from its Project Browser context menu` | `BrowserDupTarget`: `fixture` (1×), `setup` (1×) | `2 → 1` (−1) |
| 11 | `When I import the {asset:InchImportAsset} with an inch unit override` | `InchImportAsset`: `DXF drawing` (1×), `triangle mesh` (1×) | `2 → 1` (−1) |
| 12 | `When I select the {tier:MachinePowerTier} profile for the setup` | `MachinePowerTier`: `higher-power mill` (1×), `lower-power machine` (1×) | `2 → 1` (−1) |
| 13 | `When I configure stock carryover to reference {rel:InvalidCarryoverRef} setup` | `InvalidCarryoverRef`: `a later` (1×), `the same` (1×) | `2 → 1` (−1) |
| 14 | `Then the suppressed operation is excluded from the {artifact:SuppressionOutput}` | `SuppressionOutput`: `generated toolpaths` (1×), `posted G-code` (1×) | `2 → 1` (−1) |
| 15 | `Then G-code posting rejects the {reason:PostRejectReason} with a clear error` | `PostRejectReason`: `empty setup` (1×), `unsafe injected control characters` (1×) | `2 → 1` (−1) |
| 16 | `Given the local automation server is configured for {mode:AutomationServerMode} mode` | `AutomationServerMode`: `local` (3×), `authenticated network` (1×) | `2 → 1` (−1) |
| 17 | `Given an open project containing a {state:BrowserOpKind} operation in the Project Browser` | `BrowserOpKind`: `hidden` (1×), `named` (1×) | `2 → 1` (−1) |
| 18 | `Then Undo restores the prior {scope:UndoRestoreScope}` | `UndoRestoreScope`: `cutting preset` (2×), `project state` (5×) | `2 → 1` (−1) |
| 19 | `Given a setup with {stock_case:WorkholdingStockCase}` | `WorkholdingStockCase` (`setups/expanded_workholding.rs`, `expanded_workholding_fixtures.feature`): `cylindrical raw stock and a machining operation across the stock` (1×), `raw stock within the low-profile vise jaw capacity and a machining operation` (1×), `raw stock wider than the low-profile vise maximum jaw opening` (1×), `raw stock and a central through-cut machining operation` (1×), `raw stock and a machining operation across the stock` (1×) | `5 → 1` (−4) |
| 20 | `Given a project with an imported STEP model and a 2D sketch anchored to {face:SketchAnchorFace}` | `SketchAnchorFace` (`sketches.rs`, `face_anchored_3d_sketch.feature`): `its top planar face` (1×), `a side planar face perpendicular to the setup spindle axis` (1×) | `2 → 1` (−1) |
| 21 | `Given a project targeting {target:ToolChangePostTarget} profile` | `ToolChangePostTarget` (`post/posting.rs` & `post/dialects_and_split.rs`, `atc_multi_tool_posting.feature` & `split_by_tool_and_dialects.feature`): `an ATC-capable machine` (1×), `a split-by-tool post-processor` (1×) | `2 → 1` (−1) |
| 22 | `When I enter {kind:FormulaInputKind} into the input` | `FormulaInputKind` (`gui/browser_and_undo.rs`, `expression_input_and_units.feature`): `valid mixed-unit and variable formula expressions` (1×), `an invalid formula expression` (1×) | `2 → 1` (−1) |
| 23 | `Then {behavior:ThroughHoleFillBehavior} the central through-hole void` | `ThroughHoleFillBehavior` (`cam_boundaries/bounds_3d_silhouette.rs`, `machining_boundaries_25d_and_3d.feature`): `filling through-holes machines inside` (1×), `keeping through-holes unfilled skips` (1×) | `2 → 1` (−1) |

- **Immediate Zero-Edit Impact:** Collapses `51` exact entries down to `23` typed parameterized templates (`-28` unique templates with zero edits to any pre-existing `.feature` file), plus `4` new multi-agent parameterized templates covering `0`, `1`, and `2` connections cleanly (`27` active parameterized templates total). Across all `74` `.feature` files (`201` Active scenarios, `1,028` invocations), post-`p39-m2` reaches **`623` unique canonical templates**, **`98` reused (`15.73%`)**, and **`1.65×` reuse ratio** (`−23` unique vs. Phase 38's `646` baseline).

### 3. Rule 4 Negative Assertion Unit Tests (`crates/chip-bdd/src/tests.rs`)
- Add unit tests proving every consolidated `Then` template genuinely fails when fed defective state:
  - `Then the bottom status bar displays {count:usize} active connection(s)` rejects mismatched counts (`0` vs `1`, `1` vs `2`, `2` vs `0`).
  - `Then stock simulation reports a critical {diag:CriticalSimDiagnostic} diagnostic` rejects clean simulation results or wrong diagnostic kind.
  - `Then project validation reports a validation {severity:ValidationSeverity}` rejects clean validation or mismatched severity (`warning` when `error` expected and vice versa).
  - `Then the {role:ViewportPickRole} target viewport picks bind ...`, `Then the suppressed operation is excluded from the {artifact:SuppressionOutput}`, `Then G-code posting rejects the {reason:PostRejectReason} with a clear error`, `Then Undo restores the prior {scope:UndoRestoreScope}`, and `Then {behavior:ThroughHoleFillBehavior} the central through-hole void` (rejecting inverted fill-vs-skip central through-hole toolpath state) each fail on defective world state.

---

## BDD Scenarios Planned

- **Untags all 3 `@ignore` scenarios in `behavior/gui/mcp_multi_agent_connections.feature`** (`InProcess` & `GUI`; `Not Applicable` on `CLI`):
  1. `Starting the local automation server reports zero active connections in the bottom status bar`
  2. `Connecting multiple concurrent automation agents updates the bottom status bar from singular to plural active connections`
  3. `Disconnecting connected automation agents decrements the active connection count back to listening`
- **Zero edits to any pre-existing `.feature` file.**

---

## Verification Plan

1. **Meta-Audits & Negative Assertion Unit Tests:**
   - `cargo test --locked -p chip-bdd --lib`
   - `cargo test --locked -p chip-bdd --test behavior_scenarios`
2. **Step Reuse Stats Inspection:**
   - `cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats` (verify `0` template validation errors, `0` unused bindings, `0` unused enum variants, `>= 27` parameterized templates active, and template-aware unique steps reduced cleanly to `623` / `15.73%` reuse / `1.65×` ratio)
3. **3-Driver Parity & Zero-`@ignore` Gate:**
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd mcp_multi_agent_connections`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd mcp_multi_agent_connections`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd mcp_multi_agent_connections`
   - `WGPU_BACKEND=vulkan cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored`
4. **Lint & Format Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
