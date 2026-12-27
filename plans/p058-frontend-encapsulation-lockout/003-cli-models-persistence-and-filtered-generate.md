[Phase 58 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p58-m3 — CLI Models, Persistence, & Read-Only Filtered Generation

**Wave:** 2 *(Parallel Worktree — runs concurrently with `p58-m2` and `p58-m4` after `p58-m1` lands; owns `crates/chip-cli/` and CLI docs/skill exclusively)*
**Branch / Worktree:** `phase-58-m3` / `../ChipCutter-wt-p58-m3`

---

## 1. Goal

Migrate all **`12` remaining CLI direct mutation sites** (`8` D8 + `4` D9) onto `ProjectSession`, reaching **`0` direct sites (`100.0%` CLI encapsulation)** and eliminating the temporary `op.suppressed = true/false` mutation in `crates/chip-cli/src/commands/generate.rs` (the final entry in `NON_LIFECYCLE_ALLOWLIST`). Preserve full CLI flag, exit code, JSON schema, `cli_docs_parity`, and `cli_skill_parity` compatibility.

---

## 2. Scope & Ownership

- **Crate & Files Owned (`crates/chip-cli/` + CLI Reference / Agent Skill ONLY):**
  - **Domain D8 — Models, Reload, & Project Persistence (`8` CLI sites):**
    - `crates/chip-cli/src/commands/project.rs` (`1,197` -> `~1,170` LOC, `L446, 867, 1134, 1170`):
      - Route `project new` through `ProjectSession::create_new(NewProjectSpec)` (preserving machine defaults, 4-axis rotary chuck/post sync, and stock Z-alignment).
      - Route `project add-model` through `ProjectCommand::AddModel` (collision-free IDs, part-model dirtying + carryover).
      - Route `project remove-model` through `ProjectCommand::RemoveModel` (fixing leaked `FixtureKind::ImportedModel` fixtures and `part_patterns`).
      - Route `project save --output` through `ProjectSession::save_to_path(&dest, old_dir)` (fixing missing cross-directory path normalization for models, sketch `source_asset`, and custom `.ttf` fonts, plus deterministic tool sorting).
    - `crates/chip-cli/src/commands/transform_model.rs` (`323` LOC, `L94`):
      - Route `transform-model` through `ProjectCommand::TransformModel` + `ProjectSession::save_to_path`, retiring direct `apply_model_transform` usage.
    - `crates/chip-cli/src/commands/bundle_reload_tools.rs` (`219` LOC, `L34`):
      - Route `reload-step` through `ProjectCommand::ReloadModelCad` with `QueryContext::with_reload_topo` + `ProjectSession::save_to_path`, retiring direct `rebind_project_to_reloaded_cad` usage.
    - `crates/chip-cli/src/commands/generate_sample.rs` (`194` LOC, `L99, 154`):
      - Route built-in sample generation through `ProjectSession::from_sample` + `ProjectSession::save_to_path`, retiring direct `apply_machine_defaults` and `let mut proj` writes.
  - **Domain D9 — Runtime Generation & Validation/Simulation/Build (`4` CLI sites):**
    - `crates/chip-cli/src/commands/generate.rs` (`666` LOC, `L358, 417, 429`):
      - Load via `ProjectSession::open_or_chipz` (or `open_from_path`).
      - Replace temporary `op.suppressed = true` / `op.suppressed = orig_suppressed[s][o]` toggles with `GenerationScope::targets(target_coords)` passed to `session.generate_blocking_with_parts_filtered(&part_cads, proj_dir, &mut cache, 1, &scope)` (zero `.suppressed =` assignments in `chip-cli`).
    - `crates/chip-cli/src/commands/validate_sim_build.rs` (`1,429` LOC, `L72, 522, 1171`):
      - Load via `ProjectSession::open_or_chipz` and execute blocking generation via `session.generate_blocking_with_parts(&part_cads, proj_dir, &mut cache, 1)`, removing direct `generate_project_blocking*` imports and `let mut proj` sites.
  - Remove all D8+D9 locked helper imports (`apply_model_transform`, `rebind_project_to_reloaded_cad`, `apply_machine_defaults`, `sort_tools_deterministically`, `generate_project_blocking*`) from `crates/chip-cli/`.
  - **Sibling Integration Test (`crates/chip-cli/tests/p58_models_persistence_cli.rs` *NEW*):**
    - `project new` for 4-axis rotary vs. 3-axis fixed-box machine defaults and stock Z-alignment; blank-name & unknown-machine rejection.
    - `project add-model` collision-free ID after deletion; `project remove-model` pruning `part_placements`, `FixtureKind::ImportedModel`, and `part_patterns`.
    - `project save --output <other_dir>` normalizing model paths, sketch `source_asset`, and `SketchFontSource::CustomFile` + deterministic sorted tools.
    - `transform-model` non-finite / zero-scale rejection leaving `.chip.toml` unchanged vs. valid transform dirtying ops.
    - `reload-step` compatible rebind dirtying ops vs. `needs_repick` rejection when strict.
    - `generate --op <rest_op>` generating target + upstream Rest dependency while leaving unrelated operations unsuppressed and ungenerated; unknown `--op` error.
  - Verify `cli_docs_parity` and `cli_skill_parity` (update `docs/cli-reference.*` or `skills/chipcutter-cli/` only if CLI help text changes).

- **Disjointness Guarantee:** Zero edits to `chip-project`, `chip-gui`, `chip-mcp`, or `chip-bdd`.
- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --test p58_models_persistence_cli --test m102_cli_authoring --test cli_docs_parity --test cli_skill_parity -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-cli --all-targets -- -D warnings
wc -l crates/chip-cli/src/commands/{project.rs,transform_model.rs,bundle_reload_tools.rs,generate_sample.rs,generate.rs,validate_sim_build.rs}
```
