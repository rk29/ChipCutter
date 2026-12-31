[Phase 64 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p64-m1 — Portable Profile References, `.chipz` Transitive Archiving, & Preamble/Postamble Core

**Wave:** 1 *(Sequential foundational milestone — runs directly off the Phase 64 planning baseline)*
**Branch / Worktree:** `phase-64-m1` / `../ChipCutter-wt-p64-m1`

---

## 1. Bottom Line & Goal

Build the UI-agnostic core, persistence, archiving, CLI, MCP, and BDD foundation for unambiguous external machine/post file references (`MachineRef`, `PostProfileRef`), custom machine preamble/postamble G-code overrides, post-switch divergence detection, transitive `.chipz` profile archiving, and corrected `ProjectOrBundle > UserConfig > BuiltIn` custom profile precedence — with **zero `chip-post <-> chip-machines` coupling**, **zero new external Rust crates**, **zero breaking `.chip.toml` schema-version changes**, and **100% byte-for-byte parity on all `21 / 21` golden G-code tests**.

---

## 2. Architecture & Design Invariants

### 2.1 Zero-Ambiguity Strongly Typed `MachineRef` & `PostProfileRef` (`crates/chip-tools/src/profile_ref.rs`)
Define canonical reference types in `chip-tools` (already depended on by `chip-machines`, `chip-post`, `chip-cam`, and `chip-project`, preserving strict decoupling between `chip-post` and `chip-machines`):

```rust
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum MachineRef {
    /// Internal built-in or OS user-library identifier (e.g. `"carvera"`).
    PresetId(String),
    /// Explicit `.machine.toml` path resolved relative to the owning `.chip.toml`.
    File(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PostProfileRef {
    /// Internal built-in or OS user-library identifier (e.g. `"grbl"`, `"carvera"`).
    PresetId(String),
    /// Explicit `.post.toml` path resolved relative to the owning `.machine.toml` or `.chip.toml`.
    File(String),
}
```

- **Strict Boundary Validators (`ProfileRefError`):**
  - `validate_preset_id_not_path(id)`: rejects empty values, `/`, `\`, `..`, `.post.toml`, and `.machine.toml` (`InvalidPresetId` / `PathInPresetId`).
  - `validate_relative_profile_file_path(path, required_suffix)`: requires ending with `.machine.toml` or `.post.toml`, rejects empty values, absolute paths, drive prefixes, NUL/control bytes, and unsafe parent traversal (`..`) escaping the allowed workspace/archive containment boundary (`InvalidProfileFileExtension` / `UnsafeProfilePath`).
  - `AmbiguousMachineReference` / `AmbiguousPostReference`: raised whenever both a preset-ID key and a `*_file` key are specified simultaneously for the same reference slot.
- **Re-exports:** Re-export `MachineRef` & `PostProfileRef` in `chip-project`, `MachineRef` & `PostProfileRef` in `chip-machines`, and `PostProfileRef` in `chip-post` and `chip-cam`.

### 2.2 Lossless Mutually Exclusive TOML Serialization (`schema_version = 1/2/3`)
Every existing `.chip.toml`, `.machine.toml`, and `.post.toml` file loads identically, and every `PresetId(...)` serializes identically to today (omitting all `*_file` keys so `21 / 21` golden tests stay byte-for-byte unchanged):

| File / Struct | Preset Identifier Key | External File Key | Relative Resolution Base |
| :--- | :--- | :--- | :--- |
| `.chip.toml` (`ProjectDocument`) | `machine_id: Option<String>` | `machine_file: Option<String>` | `.chip.toml` parent dir |
| `.chip.toml` (`Setup`) | `post_profile: String` | `post_profile_file: Option<String>` | `.chip.toml` parent dir |
| `.machine.toml` (`MachineDefinition`) | `default_post_profile: String` | `default_post_profile_file: Option<String>` | `.machine.toml` parent dir |
| `.machine.toml` (`MachineRotaryDefaults`) | `default_post_profile_4axis: Option<String>` | `default_post_profile_4axis_file: Option<String>` | `.machine.toml` parent dir |

- **Raw-Field Deserialization Guard (Preventing Default-Value False Collisions):**
  - On `Setup` and `MachineDefinition`, deserialize raw `Option<String>` presence for both the preset-ID key and `*_file` key before applying the legacy `"grbl"` fallback:
    1. Both explicitly present and non-empty -> return `AmbiguousPostReference` immediately at parse/validation time.
    2. Only `*_file` present -> represent `PostProfileRef::File(path)` (on serialize, omit the preset-ID key via `skip_serializing_if`, emit only `*_file`).
    3. Only preset-ID key present -> represent `PostProfileRef::PresetId(id)` (on serialize, omit `*_file`, emit only preset-ID key).
    4. Neither present -> default to `PostProfileRef::PresetId("grbl")` (preserving legacy project compatibility).
  - Apply the same mutual-exclusion rule to `ProjectDocument::{machine_id, machine_file}` and `MachineRotaryDefaults::{default_post_profile_4axis, default_post_profile_4axis_file}`.
- **Save-As Path Re-Relativization:** Extend `ProjectSession::save_to_path` (`crates/chip-project/src/session.rs`) alongside model/sketch/font path normalization to re-relativize `machine_file` and setup `post_profile_file` cleanly when saving a project into a different directory.

### 2.3 Precedence Fix in `crates/chip-tools/src/preset_store.rs`
- Fix `discover_presets_in` (`crates/chip-tools/src/preset_store.rs:208-235`) so search order loads `UserConfig` first and `ProjectOrBundle` second for custom IDs, giving the canonical precedence:
  1. Explicit relative file path (`MachineRef::File` / `PostProfileRef::File`) — missing or invalid explicit file returns a hard structured error (never silently falling back to `"generic"` or `"grbl"`).
  2. Unpacked `.chipz` or project-local `machines/` / `posts/` directory (`PresetOrigin::ProjectOrBundle`).
  3. OS user config directory (`PresetOrigin::UserConfig`).
  4. Compiled-in built-in presets (`BuiltIn` — strictly read-only and never shadowable by any layer).

### 2.4 Machine Preamble & Postamble G-Code Overrides (`chip-machines` & `chip-project`)
- Add additive serde-default fields to `MachineDefinition` (`crates/chip-machines/src/machine.rs`):
  - `#[serde(default, skip_serializing_if = "Option::is_none")] pub program_header_override: Option<Vec<String>>`
  - `#[serde(default, skip_serializing_if = "Option::is_none")] pub program_footer_override: Option<Vec<String>>`
- Validate every override line inside `MachineDefinition::validate()` against ASCII control characters (`\r`, `\n`, `\0`, C0 controls), matching `chip-post`'s G-code line safety rules.
- Keep `chip-machines` and `chip-post` 100% decoupled. Bridge them strictly inside `crates/chip-project/src/pipeline.rs` (or a new cohesive `crates/chip-project/src/profile_resolution.rs` module):
  - `resolve_project_machine(project, project_dir) -> Result<ResolvedMachine, ProfileResolutionError>`
  - `resolve_setup_post_profile(project, setup_idx, project_dir, explicit_post_override: Option<&PostProfileRef>) -> Result<ResolvedPostProfile, ProfileResolutionError>`:
    - Resolves the target post-processor (from `explicit_post_override` if provided, else setup `PostProfileRef`, else machine default 3-axis/4-axis `PostProfileRef` resolved relative to the machine file's parent directory).
    - Applies `machine.program_header_override` / `machine.program_footer_override` onto the resolved `PostProfile` across GUI preview, headless preview, CLI `build`, and MCP `build_gcode` for both 3-axis and 4-axis setups — **except** when an explicit `explicit_post_override` (`--post` / `--post-file`) targeting a different post-processor is supplied.
  - `detect_machine_post_preamble_divergence(machine, current_post, new_post) -> PreambleDivergenceReport`:
    - Compares effective current machine preamble/postamble against `current_post.{program_header, program_footer}`.
    - Returns `DivergenceStatus::Uncustomized` when matching (safe to adopt `new_post` defaults directly), or `DivergenceStatus::Divergent { current_header, current_footer, new_header, new_footer }` when customized.

### 2.5 Typed Commands & Transitive `.chipz` Archiving
- **Typed Library & Project Commands (`0 / 0 / 0 / 0` Encapsulation Preserved):**
  - `MachineLibraryCommand::SaveMachineToFile { machine: Box<MachineDefinition>, target_path: PathBuf }` (`crates/chip-machines/src/commands.rs`)
  - `PostProfileCommand::SavePostProfileToFile { profile: Box<PostProfile>, target_path: PathBuf }` (`crates/chip-post/src/commands.rs`)
  - Extend `ProjectCommand::{UpdateProjectProperties, SwapProjectMachine, SetSetupPostProfile, AddSetup}` with mutually exclusive `MachineRef` / `PostProfileRef` payloads (rejecting dual preset-ID + file inputs before mutation).
- **Transitive `.chipz` Packing & Zip-Slip-Safe Unpacking (`crates/chip-project/src/bundle.rs`):**
  - On pack: embed custom/file-referenced `.machine.toml` into `machines/<slug>.machine.toml`, transitively embed its referenced 3-axis and 4-axis `.post.toml` files plus any setup custom/file-referenced `.post.toml` into `posts/<slug>.post.toml`, and rewrite archive-internal links (`machine_file = "machines/<slug>.machine.toml"`, `default_post_profile_file = "../posts/<slug>.post.toml"`, `post_profile_file = "posts/<slug>.post.toml"`).
  - On unpack: enforce strict zip-slip / archive-root containment validation across `project.chip.toml -> machines/*.machine.toml -> ../posts/*.post.toml` (rejecting any entry or relative reference that escapes `extract_dir` with `BundleError::UnsafeEntryPath`).

### 2.6 CLI & MCP Surface Parity (Zero Heuristic Path-vs-ID Guessing)
- **CLI (`crates/chip-cli/`):**
  - Enforce mutually exclusive `clap` flags via `conflicts_with`: `--post <id>` vs. `--post-file <path>`, `--default-post <id>` vs. `--default-post-file <path>`, `--machine <id>` vs. `--machine-file <path>` across `build`, `project new/edit`, `setup add/edit/set-post`, `machines inspect/edit`, and `posts inspect`.
  - Extend `machines inspect` & `machines edit` with `--file <path>`, `--default-post-file <path>`, `--default-post-4axis-file <path>`, `--preamble <line>...` / `--clear-preamble`, `--postamble <line>...` / `--clear-postamble`, `--save-file <path>`, and `--on-preamble-divergence <keep|overwrite|error>` (default `error` printing the diff when omitted on conflict).
  - Extend `posts` subcommands with `--file <path>` / `--save-file <path>`.
  - Keep `size_of::<Cli>() <= 64` and `size_of::<Commands>() <= 32`; regenerate `docs/cli-reference.{md,html}` and `skills/chipcutter-cli/references/`.
- **MCP (`crates/chip-mcp/`):**
  - Add mutually exclusive schema fields (`post_profile` vs. `post_profile_file`, `default_post_profile` vs. `default_post_profile_file`, `machine_id` vs. `machine_file`) across `project_configure`, `setup_configure`, `build_gcode`, `machines_manage`, and `posts_manage`, returning a structured invalid-argument error whenever both fields appear in one request.
  - Expose effective preamble/postamble + source (`inherited_from_post` vs. `custom_override`), file load/save actions, and `gcode_conflict_policy: "keep" | "overwrite"` on `machines_manage` (returning non-mutating `{ "confirmation_required": true, "divergence": { ... } }` when omitted on conflict).

---

## 3. Crate & File Ownership

- `crates/chip-tools/src/{lib.rs, profile_ref.rs, preset_store.rs}`
- `crates/chip-machines/src/{lib.rs, machine.rs, commands.rs}`
- `crates/chip-post/src/{lib.rs, profile.rs, commands.rs}`
- `crates/chip-cam/src/setup.rs`
- `crates/chip-project/src/{lib.rs, document.rs, profile_resolution.rs, pipeline.rs, bundle.rs, session.rs, validation.rs, commands/}`
- `crates/chip-cli/src/commands/{machines.rs, posts.rs, project.rs, setup/, validate_sim_build.rs}`
- `docs/cli-reference.{md,html}`, `skills/chipcutter-cli/`
- `crates/chip-mcp/src/{schema/, executor/tools_profiles.rs, executor/setups_workholding.rs, executor/project_cad.rs}`
- `behavior/post/machine_preamble_and_portable_profile_refs.feature`
- `crates/chip-bdd/src/{driver/, steps/, negative_tests/}`

---

## 4. Incoming `@ignore` BDD Scenarios Untagged by `p64-m1`

All `16` scenarios (`26` expanded rows) in [`behavior/post/machine_preamble_and_portable_profile_refs.feature`](../../behavior/post/machine_preamble_and_portable_profile_refs.feature):

1. `Inspecting a built-in machine definition displays effective preamble and postamble inherited from its default post-processor`
2. `Updating preamble and postamble on a custom machine definition overrides emitted G-code headers and footers`
3. `Resetting custom preamble and postamble on a custom machine definition restores the post-processor defaults`
4. `Attempting to edit preamble or postamble directly on a built-in machine definition is rejected`
5. `Switching a custom machine with uncustomized preamble to a different post-processor adopts the new post-processor defaults`
6. `Switching a custom machine with customized preamble to a different post-processor without a divergence policy returns a divergence prompt`
7. `Switching a custom machine with customized preamble using <policy> policy resolves the preamble divergence` (`keep`, `overwrite`)
8. `Explicit post-processor override during G-code posting bypasses custom machine preamble and postamble overrides`
9. `Loading a portable shop directory resolves linked external machine and post-processor files`
10. `Rejecting ambiguous dual preset identifier and external file reference in <surface_case>` (`project-machine-toml`, `setup-post-toml`, `machine-default-post-toml`, `machine-rotary-post-toml`, `cli-mutually-exclusive`, `mcp-mutually-exclusive`)
11. `Rejecting invalid profile reference crossing the preset identifier and file path boundary for <fault_case>` (`path-in-preset-id`, `wrong-extension-in-post-file`, `wrong-extension-in-machine-file`, `parent-traversal-in-file-ref`)
12. `Loading a project with a missing external <target_kind> file reports a file-not-found error` (`machine-file`, `post-file`)
13. `Project-local custom profile overrides a same-named user-config profile without shadowing built-in presets`
14. `Packing a project with linked external machine and post-processor files embeds transitive profile files in a chipz archive`
15. `Unpacking a chipz archive with transitive machine and post-processor files posts matching G-code on an isolated workstation`
16. `Unpacking a chipz archive with zip-slip traversal in a machine or post-processor reference is rejected`

Back every new `Then` verifier with deterministic negative unit tests (`assert_rejects_mutations!`) in `crates/chip-bdd/src/negative_tests/portable_profile_refs.rs`.

---

## 5. Verification Commands

```bash
cargo fmt --all -- --check
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked --workspace --exclude chip-bdd -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards -- --test-threads=4
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --filter machine_preamble_and_portable_profile_refs --fail-on-unsupported
```
