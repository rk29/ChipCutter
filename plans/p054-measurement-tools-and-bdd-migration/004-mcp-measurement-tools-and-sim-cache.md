[Phase 54 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p54-m4 — MCP Measurement Tools, Per-Setup Simulation Cache, & `inspect_measure.rs` Extraction

**Wave:** 2 *(Parallel with `p54-m2` and `p54-m3` in a disjoint worktree owning `crates/chip-mcp/` ONLY)*
**Branch / Worktree:** `phase-54-m4` / `../ChipCutter-wt-p54-m4`

---

## 1. Goal

Upgrade `crates/chip-mcp/` with a per-setup simulation result cache on `McpSessionState` (enabling stateless post-simulation caliper and metrology queries after `simulate`), extract CAD inspection & measurement handlers out of `project_cad.rs` (`2,184` LOC) into `executor/inspect_measure.rs`, retire duplicated probers in `sim_parity.rs`, close all Part-A MCP readout parity gaps, and ship all **6 Part-B measurement tools** backed exclusively by `ProjectSession::query` (`+3` read-only core MCP tools: `toolpath_inspect`, `sketch_inspect`, `tools_inspect` — all safe under read-only default mode).

---

## 2. Scope & Ownership (`crates/chip-mcp/` ONLY)

- **Stateful Per-Setup Simulation & Toolpath Cache on `McpSessionState` (`crates/chip-mcp/src/executor/mod.rs`, `904` LOC):**
  - Add a per-setup `sim_results: BTreeMap<String, SetupSimulationResult>` cache (alongside existing toolpath cache / loaded CAD doc cache) on `McpSessionState` so:
    1. Running `simulate` populates `sim_results[setup.id]` (and multi-setup carryover populates each simulated setup entry).
    2. Any mutating tool (`setup_manage`, `op_add`, `op_manage`, stock/WCS/geometry edits) invalidates stale `sim_results` for affected setups so stale stock probes never masquerade as fresh results.
    3. Post-simulation `measure(source="simulated_stock", ...)` and `simulate(query_only=true)` / metrology inspection read directly from the cached `SetupSimulationResult` via `ProjectSession::query` without re-running simulation or injecting pre-sim flags.
    4. Expose clean cache injection hooks on `McpSessionExecutor` so `chip-gui`'s embedded MCP bridge (`p54-m2`) passes the live tab's `sim_results` seamlessly.

- **Mandatory Extraction (`crates/chip-mcp/src/executor/inspect_measure.rs`, *NEW*):**
  - Extract `cad_inspect`, `measure`, and the new read-only inspection handlers out of `crates/chip-mcp/src/executor/project_cad.rs` (`2,184` LOC) into `crates/chip-mcp/src/executor/inspect_measure.rs` so both files stay well below `1,800` LOC.

- **Part A Parity & Part B Tool Handlers (All Routed Through `ProjectSession::query`):**
  - **`cad_inspect` (`inspect_measure.rs`):** Route via `ProjectQuery::InspectCadModel`—closing parity gaps vs. CLI `inspect` (`detected_unit`, `cone_faces`/`freeform_faces`, `is_watertight`/`signed_volume_mm3`, DXF/SVG layers/circles/islands) and adding `include_topology: bool` + `expand_face` (Tool B6).
  - **`measure` (`inspect_measure.rs`):** Route via `ProjectQuery::MeasureCad`, `ProjectQuery::ProbeSimulatedStock`, and `ProjectQuery::MeasureSetupClearances`:
    - Existing CAD modes (`entities`, `bore`, `bores`, `faces`) plus new single/pair modes (`face`, `edge`, `edges`, `vertex`, `vertices`, `sketch_pair`, `mesh_point`) (Tool B6).
    - `mode="layout_clearances"` routed via `ProjectQuery::MeasureSetupClearances` (Tool B3).
    - `source="simulated_stock"` with `probe_kind="point" | "ray" | "verify_tabs" | "groove_section" | "rotary_u_zones"` routed via `ProjectQuery::ProbeSimulatedStock` (Tool B1).
  - **`setup_inspect` (`setups_workholding.rs`):** Route via `ProjectQuery::InspectSetup` (Part A3).
  - **`generate` (`ops_pipeline.rs`):** Include canonical `pass_count`, move-type counts, `min_feed_mm_min`, `max_feed_mm_min`, `tab_markers_wcs`, `rapid_lifts_inserted`, and XYZ bounds from `ProjectQuery::InspectToolpathSummary` (Part A4).
  - **`simulate` & `sim_parity.rs` (`ops_pipeline.rs`, `sim_parity.rs`):** Retire duplicated prober logic in `sim_parity.rs` (`885` LOC) by delegating legacy batch `probe_rays` / `verify_tabs` / `rotary_u_zones` arguments and metrology summaries directly to `ProjectQuery::ProbeSimulatedStock` and `ProjectQuery::QuerySimulationMetrics`.
  - **Three New Read-Only Core MCP Tools (registered in `crates/chip-mcp/src/catalog/` with complete JSON schemas and `read_only = true`):**
    1. `toolpath_inspect` -> `ProjectQuery::InspectToolpath` (Tool B2).
    2. `sketch_inspect` -> `ProjectQuery::InspectSketch` (Part A5 + Tool B4).
    3. `tools_inspect` -> `ProjectQuery::InspectToolProfile` (Tool B5).

- **MCP Unit & Schema Tests:**
  - Verify all new tools appear in `tools/list`, succeed under default read-only mode (`allow_write = false`), return exact structured JSON payloads matching `ProjectSession::query`, invalidate `sim_results` on setup/operation edits, and return crisp MCP JSON-RPC error payloads on every negative query fault.

- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-mcp -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-mcp --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --test command_encapsulation_guard
wc -l crates/chip-mcp/src/executor/project_cad.rs crates/chip-mcp/src/executor/inspect_measure.rs crates/chip-mcp/src/executor/sim_parity.rs crates/chip-mcp/src/executor/ops_pipeline.rs
```
