[Phase 60 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p60-m1 — Static Guard Ratchets, Dead-Code Deletion, & Dependency Boundaries

**Wave:** 1 *(Sequential foundation — lands first on the Phase 60 branch before DTO and multi-surface tracks begin)*
**Branch / Worktree:** `phase-60-m1` / `../ChipCutter-wt-p60-m1`

---

## 1. Bottom Line & Goal

Clear all low-risk static guard slack, zero-caller dead code, GUI MCP bridge housekeeping defects, and `AGENTS.md` §2 dependency-boundary drifts (`chip-post -> chip-machines` and `chip-bdd -> monstertruck-*`) in one zero-`.feature`-diff milestone so downstream milestones build on a clean dependency graph and tight guardrails.

---

## 2. Scope & File Ownership

### 2.1 Static Guard Ratchet (`crates/chip-gui/`)
- `crates/chip-gui/tests/ui_hygiene_guards.rs` (`L70-81`):
  - Ratchet `ALLOWED_PANEL_RAW_COLOR_MODULES["panels/tool_library/geometry_editor"]` from `11` down to `8` (`0` unused slack against live `geometry_editor.rs:925-932`).

### 2.2 Dead-Code Deletion (`crates/chip-project/` & `crates/chip-bdd/`)
- `crates/chip-project/src/{commands/workholding_helpers.rs, document.rs, commands/keepout.rs, mutations.rs, patterns.rs}` & `crates/chip-project/tests/command_encapsulation_guard.rs`:
  - Delete all **`23`** zero-caller `#[allow(dead_code)]` `pub(crate)`-locked legacy helpers (retaining the `16` helpers with live internal or test callers).
  - Move all `23` deleted helper names from `LOCKED_COMMAND_HELPERS` into `DELETED_IDENTIFIERS` in `command_encapsulation_guard.rs` so they can never be reintroduced.
- `crates/chip-bdd/src/{driver/, steps/, *negative_tests*.rs}`:
  - Delete dead `BddDriver::mutate_keepout_and_plate_hardware` (`driver/mod.rs:1145`, `0` step callers) and `BddDriver::mcp_http_expire_and_followup` (`driver/mod.rs:1443`, `0` step callers) together with their `InProcess`, `CLI`, `GUI`, and `MCP` trait implementations and unused request/response types.
  - Convert test-only `#[allow(dead_code)]` `verify_*` helpers across `crates/chip-bdd/src/` (`38` sites) to `#[cfg(test)]` (keeping only genuinely shared non-test helpers).

### 2.3 Embedded GUI MCP Bridge Housekeeping (`crates/chip-gui/src/app/mcp_bridge/`)
- `crates/chip-gui/src/app/mcp_bridge/schema.rs` (`L6`): fix stale module doc comment stating `7` GUI tools -> `9` GUI tools (`56` core + `9` GUI = `65` total).
- `crates/chip-gui/src/app/mcp_bridge/dispatch.rs` (`L193-224`):
  - Remove nonexistent `"cad_reload"` entry (`L202`).
  - Add `"machines_manage"` and `"posts_manage"` to post-mutation UI refresh so live Machine Manager / Post Profile lists refresh when edited via embedded MCP.
- `crates/chip-gui/src/app/mcp_bridge/server.rs` (`L116-129`):
  - Add `"verify_gcode"` to `HEAVY_UI_TIMEOUT` (`120 s`) so volumetric standalone G-code backplot no longer times out under the `15 s` `FAST_UI_TIMEOUT`.

### 2.4 Architectural Dependency Boundaries (`AGENTS.md` §2)
- **Sever `chip-post -> chip-machines` (`6a`):**
  - Move the 10-line `PostProfile::to_kinematics_spec` mapping (`crates/chip-post/src/profile.rs:442-456`) into `crates/chip-project/src/pipeline.rs` (around `L85`) as `pub fn kinematics_for_post_profile(profile: &PostProfile) -> KinematicsSpec` (or method/helper alongside post pipeline wiring).
  - Update all workspace callers of `PostProfile::to_kinematics_spec` to call `chip_project::pipeline::kinematics_for_post_profile`.
  - Delete `to_kinematics_spec` from `crates/chip-post/src/profile.rs` and remove `chip-machines` from `crates/chip-post/Cargo.toml` (`L13`).
  - Add a Cargo metadata or manifest assertion confirming `chip-post` depends only on `chip-cl`, `chip-tools`, and `chip-math` (plus std/serde/toml).
- **Sever `chip-bdd -> monstertruck-*` (`6b`):**
  - Create `crates/chip-fixtures/src/step/parametric.rs` (wired via `crates/chip-fixtures/src/step/mod.rs` and `crates/chip-fixtures/src/lib.rs`), reusing `crates/chip-fixtures/src/step/builder.rs`, and extract the `7` pure parametric STEP builders from `crates/chip-bdd/src/builders/{geometry.rs, model_archetypes.rs}`:
    1. `build_parametric_plate_step`
    2. `build_beveled_block_step`
    3. `build_pocketed_plate_step`
    4. `build_tilted_stepped_plate_step`
    5. `build_stepped_boss_step_named`
    6. `build_extruded_xz_profile_step` *(also eliminating the intra-`builders/` duplicate at `builders/p52_geometry.rs:162` vs. `builders/model_archetypes.rs:817`)*
    7. `build_filleted_l_plate_step_bytes`
  - Update `crates/chip-bdd/src/builders/{geometry.rs, model_archetypes.rs, p52_geometry.rs}` to re-export or call `chip_fixtures::step::parametric::*`.
  - Remove `monstertruck-io` and `monstertruck-modeling` from `crates/chip-bdd/Cargo.toml` (`L39-40`).
- **Workspace Inventory Documentation Sync:**
  - Update `AGENTS.md` §2 and `CODEBASE_AUDIT_INSTRUCTIONS.md`:
    - Update workspace crate count `20 -> 21` (documenting `chip-gcode` in the crate table).
    - Document `chip-fixtures` explicitly as the synthetic STEP fixture generator permitted to use `monstertruck-*` (keeping `chip-cad` as the sole production CAD kernel and keeping `chip-bdd` free of `monstertruck-*`).

---

## 3. Invariants

- **Zero `.feature` file edits** (`git diff behavior/` is empty).
- **Zero new external Rust crates** (`cargo deny check` clean on default and `flatpak-portal`).
- **Zero behavioral regressions** in `chip-post` kinematics resolution or `chip-bdd` parametric STEP generation (byte/topology-equivalent STEP outputs).
- Every modified `.rs` file remains `<= 2,500` LOC.

---

## 4. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-gui --test ui_hygiene_guards
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --test command_encapsulation_guard --lib
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-post -p chip-fixtures
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --test honesty_guards --lib
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo deny check
# Verify dependency boundaries directly:
cargo tree -p chip-post -e normal | (! grep -q "chip-machines")
cargo tree -p chip-bdd -e normal --depth 1 | (! grep -q "monstertruck-")
```
