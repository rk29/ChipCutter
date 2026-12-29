[Phase 62 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p62-m2 — BDD Step Parameter, Assertion, & World-State Macros

**Wave:** 2 *(Sequential `chip-bdd` milestone — runs after `p62-m1` lands on `main`)*
**Branch / Worktree:** `phase-62-m2` / `../ChipCutter-wt-p62-m2`

---

## 1. Bottom Line & Goal

Remove **`-13,350` to `-20,100` net Rust LOC** inside `crates/chip-bdd/src/` with **zero `.feature` edits** and **zero runtime behavioral changes** by replacing `250` hand-written `impl StepParam` blocks with `define_step_param!`, rolling `ensure_step!`, `ensure_approx_eq!`, and `require_state!` across `4,360` assertions and `2,418` missing-state guards, and collapsing `35` mirrored pure-data state slots across `world.rs` and `prefix_cache.rs` into `PureDomainStates`.

---

## 2. Scope & File Ownership

**Owned Scope:** `crates/chip-bdd/src/steps/params/**`, `crates/chip-bdd/src/steps/common.rs`, `crates/chip-bdd/src/steps/**`, `crates/chip-bdd/src/world.rs`, `crates/chip-bdd/src/prefix_cache.rs`.

### 2.1 `define_step_param!` Declarative Macro (`steps/params/`, `-5,000` to `-5,600` LOC)
- **Baseline:** `crates/chip-bdd/src/steps/params/` spans `11` files (`8,352` LOC) containing `249` `pub enum`s (`990` variants) and `250` hand-written `impl StepParam` blocks (`~30` LOC per enum, `0` macros).
- **Design:**
  - Define `macro_rules! define_step_param` in `crates/chip-bdd/src/steps/params/mod.rs` (exported via `pub(crate) use` / `#[macro_export]` internal re-export) supporting:
    - Doc comments and `#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]` (plus optional extra derives where needed).
    - Exact `TYPE_NAME`, `VARIANTS: &'static [&'static str]`, `parse(&str) -> Result<Self, StepError>`, and `as_str(&self) -> &'static str` (where applicable) from a concise `Variant => "kebab-case-slug"` table (~`7` LOC per enum instead of ~`30`).
    - Optional alias arms only if an existing enum already requires them (preserving `100%` identical accepted slugs and error strings).
  - Migrate all `249` `StepParam` enums across `steps/params/` onto `define_step_param!`.
- **Guard Compatibility:** Confirm `honesty_guards` static source inspection (`no_non_kebab_case_step_params`, `max_enum_variants`, `unused_enum_variants`) still inspects every macro-generated `StepParam` accurately—either via runtime `StepRegistry` introspection or macro-aware parsing if any guard scans `steps/params/*.rs` text directly.

### 2.2 Assertion & Missing-State Macros in `steps/common.rs` (`steps/`, `-8,000` to `-14,000` LOC)
- **Baseline:** `crates/chip-bdd/src/steps/` (`161,317` LOC across `224` files) contains `4,360` `StepError::Assertion(` sites (`3,222` multi-line `if !cond { return Err(StepError::Assertion(format!(...))); }` blocks = `~19,746` LOC) and `2,418` `StepError::MissingState(` sites (`~6,500–8,000` LOC).
- **Macros to add in `crates/chip-bdd/src/steps/common.rs`:**
  1. `ensure_step!(cond, "fmt {}", args...)` — returns `Err(StepError::Assertion(format!(...)))` when `!cond`, preserving exact error variant and diagnostic format strings.
  2. `ensure_approx_eq!(actual, expected, tol, "label {}", args...)` — replaces multi-line `(a - b).abs() > tol` floating-point guards with uniform actual/expected/delta diagnostics.
  3. `require_state!(opt_expr, "missing state msg")` — unwraps `Option<T>` or returns `Err(StepError::MissingState(...))`, collapsing 5–7 line `let Some(x) = ... else { return Err(StepError::MissingState(...)); };` blocks to 1 line.
- **Rollout:** Convert repetitive multi-line assertion and missing-state blocks across `crates/chip-bdd/src/steps/**` while keeping every error message informative for failure triage and negative-assertion tests.

### 2.3 `PureDomainStates` Consolidation (`world.rs` + `prefix_cache.rs`, `-350` to `-500` LOC)
- **Baseline:** `crates/chip-bdd/src/world.rs` (`934` LOC) and `crates/chip-bdd/src/prefix_cache.rs` (`1,018` LOC) manually mirror `35` pure-data `*State` fields `4×` across `BddWorld`, `BddWorld::new_with_driver`, `PrefixSnapshot`, and `capture`/`restore`.
- **Design:**
  - Group the `35` pure-data `*State` fields into `#[derive(Default, Clone)] pub(crate) struct PureDomainStates` (or nested domain groups inside `PureDomainStates`).
  - Embed `pub(crate) domain: PureDomainStates` (or `Deref`/`DerefMut` if needed to minimize churn, or direct field access where clean) on `BddWorld` and clone it as a single field in `PrefixSnapshot::capture` / `PrefixSnapshot::restore`.
  - Keep non-trivial lifecycle fields (`session: Option<ProjectSession>`, `driver`, `temp_dir`, `vars`, `value_log`, `cursor`) explicit on `BddWorld` and `PrefixSnapshot` so the compile-time `Send + Sync` proof on `PrefixSnapshot` and Undo-history preservation remain unchanged.

---

## 3. Invariants

- **Zero tests, scenarios, or assertions removed:** All `435/435` `chip-bdd` unit & negative-assertion tests and all `1,651` Active BDD scenarios continue to execute and pass unchanged.
- **Zero `.feature` file edits** (`git diff behavior/` is empty).
- **Zero changes to step match semantics, accepted parameter slugs, or negative-test failure modes.**
- **`honesty_guards` (`19/19`) passes at `0` allowlists**, including all `StepParam` kebab-case, variant-ceiling, and unused-variant checks.
- **Exact step-stats parity:** `bdd-report --step-stats` (`0` unused bindings, `0` unused variants) matches `scripts/update_progression.py --check-step-stats-parity`.
- **Prefix-cache determinism:** `PrefixSnapshot` remains `Send + Sync`, and `4t / prefix-partitioned` 4-driver parity passes `4,772/4,772`.
- **Zero `.rs` files `> 2,500` LOC.**

---

## 4. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards --test behavior_scenarios -- \
  all_discovered_feature_steps_are_bound all_feature_personas_are_defined no_runner_mechanic_tags_in_feature_files no_ambiguous_adjacent_contextual_ops
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --step-stats
python3 scripts/update_progression.py --check-step-stats-parity
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-bdd --all-targets -- -D warnings
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored
git diff --stat behavior/
```
