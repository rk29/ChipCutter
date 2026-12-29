[Phase 60 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p60-m2 — Canonical Report DTOs & Domain Helpers

**Wave:** 2 *(Sequential contract foundation — lands after `p60-m1` so `p60-m3` Tracks 3A, 3B, and 3C can execute in parallel with zero merge conflicts)*
**Branch / Worktree:** `phase-60-m2` / `../ChipCutter-wt-p60-m2`

---

## 1. Bottom Line & Goal

Establish one canonical, `Serialize + Deserialize` JSON reporting schema in `crates/chip-project/src/reports/` and add the missing domain tally/filter/builder helpers in `chip-project`, `chip-sim`, and `chip-cam`. All three front-end tracks in `p60-m3` (`chip-mcp`, `chip-cli`, `chip-gui`) will emit and consume these exact types rather than maintaining divergent per-surface JSON maps and manual summary loops.

---

## 2. Scope & File Ownership

### 2.1 Canonical Report DTO Module (`crates/chip-project/src/reports/`)
Create a focused, modular `crates/chip-project/src/reports/` directory (re-exported from `crates/chip-project/src/lib.rs`) with full `Serialize + Deserialize + Debug + Clone` derives and unit round-trip tests:

| Module | Canonical Types | Key Fields & Breaking-Unification Decisions |
| :--- | :--- | :--- |
| `reports/mod.rs` | Module re-exports + shared schema helpers | Re-exports all report DTOs cleanly for `chip-cli`, `chip-mcp`, `chip-gui`, and `chip-bdd`. |
| `reports/generate.rs` | `GenerateReportJson`, `GenerateOpSummaryJson`, `GenerateErrorJson` | Embeds `ToolpathSummaryReport` (standardizing on `*_move_count` and `total_est_time_sec` everywhere across CLI, Standalone MCP, and Embedded GUI MCP); replaces `Vec<(String, String)>` (MCP) and `Vec<String>` (GUI MCP) with structured `Vec<GenerateErrorJson>` (`setup_id`, `op_id`, `message`); includes `executed_op_ids`, `generated_count`, `cached_count`, `error_count`. |
| `reports/cl_export.rs` | `ClExportBundle`, `ClExportSetup`, `ClExportOperation` | Unifies CLI (`generate.rs:112-135`), Standalone MCP, and Embedded GUI MCP CL exports: includes `setups: Vec<ClExportSetup>`, `setup_name`, `op_name`, `op_kind`, and unambiguous canonical operation keys `"{setup_id}/{op_id}"` (documented on the struct and enforced by constructor helper `ClExportBundle::op_key(setup_id, op_id)`). |
| `reports/build.rs` | `BuildSummaryJson`, `BuildFileSummaryJson` | Unifies `build_summary.json` across CLI and MCP: includes `output_dir`, `file_count`, `files: Vec<BuildFileSummaryJson>`, `simulation: Option<ProjectSimReportJson>`, `warnings: Vec<String>`, per-file `setup_id`, `setup_name`, `post_profile_id`, `path`, single `byte_count` (removing duplicate `byte_len`), and canonical file-stem helper `build_gcode_file_stem(project_name, setup_id)` (`{proj}_{setup}`). |
| `reports/advisor.rs` | `AdvisorFixReportJson`, `AppliedFixRecordJson` | Unifies `advisor fix` JSON across CLI and MCP: uses canonical `finding_title`, `fix_label`, `finding_severity`, `setup_id`, `setup_name`, `op_id`, `op_name`, `applied_count`, `skipped_count`, `applied: Vec<AppliedFixRecordJson>`. |
| `reports/verify_gcode.rs` | `VerifyGcodeReportJson` + sub-structs (`VerifyGcodeBoundsJson`, `VerifyGcodeIssueJson`, `VerifyGcodeStockJson`) | Unifies `verify-gcode` (CLI) and `verify_gcode` (Standalone & Embedded GUI MCP) built directly from `BackplotReport` via `VerifyGcodeReportJson::from_backplot(&BackplotReport, ...)`, including canonical `warning_count`, `critical_error_count`, `fallback_warning_count`, `passed_strict`, `removed_volume_mm3`, and `ActiveSimBackendInfo` (`adapter_name`). |
| `reports/simulation.rs` | `ProjectSimReportJson`, `SetupSimReportJson` | Canonical single-setup and multi-setup simulation reports embedding `chip_sim::SimulationMetricsReport` and `ActiveSimBackendInfo` (`adapter_name`), eliminating the 18-field omission in Embedded GUI MCP `simulate(all_setups=false)` and duplicate ~110-line sim DTOs in `chip-bdd`. |

### 2.2 Canonical Domain Tally & Filter Helpers
- **`crates/chip-project/src/backplot.rs`** (`1,698` -> `~1,760` LOC):
  - Add canonical tally methods directly on `BackplotReport`:
    - `pub fn warning_count(&self) -> usize`
    - `pub fn critical_error_count(&self) -> usize` *(explicitly counting `sim_error` when present so GUI `app/backplot.rs:482-485` can never under-count critical errors by `1`)*
    - `pub fn fallback_warning_count(&self) -> usize`
    - `pub fn passed_strict(&self) -> bool`
    - `pub fn removed_volume_mm3(&self) -> Option<f64>`
  - Eliminates the 4-way formula duplication across `chip-cli/src/commands/verify_gcode.rs:593-639`, `chip-mcp/src/executor/backplot.rs:534-580`, `chip-gui/src/app/backplot.rs:228-255,482-485`, and `chip-bdd/src/driver/backplot_shared.rs:285-292`.
- **`crates/chip-sim/src/verifier.rs`**:
  - Add `SimDiagnosticCounts::colliding_fixture_ids(diagnostics: &[SimDiagnostic]) -> Vec<String>` (deduplicated, deterministic order) so `chip-bdd/src/driver/types.rs:196-202` and callers stop hand-filtering `FixtureCollision`.
- **`crates/chip-project/src/validation.rs`** (`1,866` -> `~1,910` LOC):
  - Add `ProjectMachinabilityReport::filter(&self, setup_filter: Option<&str>, op_filter: Option<&str>) -> ProjectMachinabilityReport` and `ProjectMachinabilityReport::recompute_counts(&mut self)` to eliminate manual filter/re-tally loops in CLI `advisor.rs:131-178`, MCP `advisor_check`, and BDD negative tests.
- **`crates/chip-cam/src/machinability_advisor.rs`**:
  - Add `OperationMachinabilityReport::warning_or_critical_count(&self) -> usize` to eliminate manual loops in `chip-gui/src/panels/operation_inspector/machinability_card.rs:46-48,396-405`.

### 2.3 Canonical Command Builders, Fixture Constructors, & Lifecycle Documentation
- **`crates/chip-project/src/commands/mod.rs`** (`1,013` -> `~1,060` LOC):
  - Add convenience builder `ProjectCommand::update_project_properties(...)` (or `UpdateProjectPropertiesBuilder` with `.with_*` setters defaulting unchanged fields to `None`) so `p60-m3` Track 3C can collapse the `12` GUI `UpdateProjectProperties` construction sites without field-list boilerplate.
  - Document desktop-lifecycle-only commands (`MigrateLegacyModelPose`, `ReplacePrimaryPartModel`) directly on their enum variants in `commands/mod.rs`, stating why they exist exclusively for GUI legacy-project migration and desktop model-replacement flows rather than CLI/MCP authoring parity.
- **`crates/chip-cam/src/workholding/model.rs`**:
  - Audit and ensure every fixture archetype (`Vise`, `ToeClamp`, `Spoilboard`, `ImportedModel`, `ModularPlate`, `VBlock`, `Parallels`, `SetupBlock`, `RotaryModule`) exposes a `pub fn default_*` constructor with canonical millimeter defaults (confirming `FixtureBody::default_imported_model` uses `1.0 mm` clearance) so CLI (`workholding.rs`, `workholding_fixtures.rs`) and MCP (`workholding_helpers.rs`) can derive defaults directly without raw numeric literals.

---

## 3. Invariants

- **Zero edits to `chip-cli`, `chip-mcp`, `chip-gui`, `chip-bdd`, or `behavior/`** in `p60-m2` (pure additive library APIs + unit tests in `chip-project`, `chip-sim`, `chip-cam` so all existing callers stay green until `p60-m3` switches them over).
- **Zero new external Rust crates**.
- **Unit test coverage:** Every DTO in `crates/chip-project/src/reports/` has `serde_json` round-trip tests and field-name assertions (verifying `*_move_count`, `adapter_name`, `byte_count` without `byte_len`, `finding_title`/`fix_label`/`finding_severity`, `ClExportBundle` `"{setup_id}/{op_id}"` keys); `BackplotReport::critical_error_count()` explicitly tests `sim_error.is_some()` contributing `+1`.
- Every modified `.rs` file remains `<= 2,500` LOC.

---

## 4. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project -p chip-sim -p chip-cam --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --test command_encapsulation_guard
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-project -p chip-sim -p chip-cam --all-targets -- -D warnings
wc -l crates/chip-project/src/{backplot.rs,validation.rs,commands/mod.rs} crates/chip-project/src/reports/*.rs
```
