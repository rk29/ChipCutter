# Rules for Defining Testable Behaviors

The key words "MUST", "MUST NOT", "REQUIRED", "SHALL", "SHALL NOT", "SHOULD", "SHOULD NOT", "RECOMMENDED", "NOT RECOMMENDED", "MAY", and "OPTIONAL" in this document are to be interpreted as described in BCP 14 [RFC 2119](https://www.rfc-editor.org/rfc/rfc2119) [RFC 8174](https://www.rfc-editor.org/rfc/rfc8174) when, and only when, they appear in all capitals, as shown here.

These rules govern how BDD scenarios in `behavior/` are written so that every scenario stays focused on real system behavior, remains resilient to incidental changes, and translates cleanly into a maintainable automated test suite.

## Rule 1: Setup Values MUST Be Behaviorally Significant

Any specific value mentioned in the setup (`Given` / `When`) of a scenario **MUST** be significant to the behavior of the code — meaning changing that value would exercise a different branch, mode, boundary condition, or behavioral outcome.

- Scenarios **SHOULD** specify values that define a behavioral contract or regime (for example: a `180°` flip for two-sided machining, `zero` stock-to-leave for a finishing pass, a `ball-nose` or `V-bit` cutter type, an `ATC`-capable machine profile, or a `hidden` operation row).
- Scenarios **MUST NOT** hardcode arbitrary dimensions, counts, IDs, or names (for example: `5.0 mm` thickness, `102 × 102 × 6.0 mm` stock, `3.175 mm` tool diameter, `4` tabs, `2.0 mm` shift, `"G55"`, or `"Makera Carvera Air"`) when any valid value in the same equivalence class would behave the same way.
- Arbitrary values needed to execute a scenario **MUST** be generated at test time within valid domain constraints (e.g., stock thicker than the part, cutter smaller than the pocket, shift within rebinding range), and `Then` assertions **MUST** verify outcomes against those generated values.
- When a behavior depends on a small, behaviorally significant count (for example, `0`, `1`, or `2` active automation connections distinguishing listening, singular, and plural states) or a finite closed-set domain mode/outcome, scenarios **MAY** exercise typed parameterized step templates (`{name:usize}`/`u32`/`i32` or closed-set `StepParam` domain enums, with optional inline plural `(s)` suffixes such as `connection(s)`). Every closed-set `StepParam` enum token **MUST** be a uniform lowercase ASCII `kebab-case` identifier (`^[a-z0-9]+(-[a-z0-9]+)*$`, for example `circular-dome`, `3d-adaptive`, `tool-inside`, `filled-through-holes`, or `atc-capable`) — visually separating domain parameters from surrounding prose and mechanically enforced globally by `chip-bdd`. Every contextual enum **MUST** represent a behavioral equivalence class rather than arbitrary literal dimensions or brand names. Unconstrained string (`str`/`string`/`text`) and floating-point (`f32`/`f64`/`float`) wildcards **MUST NOT** be used in step templates (and are mechanically rejected by `chip-bdd`); `Scenario Outline:` tables **SHOULD NOT** be used where equivalence classes plus test-time `GenCtx` generation suffice.

## Rule 2: Unrelated Behaviors MUST Be Tested Independently

Each scenario **MUST** verify one cohesive behavior, and every setup or action step **MUST** be a required precondition for exercising that behavior.

- Scenarios **MUST NOT** bundle unrelated assertions into a single scenario (for example: combining STEP import geometry integrity with viewport picking, combining 3D gouge metrology with CPU/GPU backend parity, combining sketch hover safety with operation hover safety, or combining ATC tool-change posting with travel-limit validation and determinism).
- If a step, feature, operation, fixture, or state transition is not required as a precondition to test the target behavior, it **MUST NOT** be included in the scenario and **SHOULD** instead be covered in its own independent scenario.
- **Implicit project initialization:** Root contextual steps (for example, `Given a {model:ModelArchetype} 3D model` or `Given a {kind:SetupKind} setup with {stock:StockPreset} stock`) implicitly initialize a fresh project and reset `WorldCursor`. `Given a new empty project` **SHOULD** be reserved strictly for empty-project or from-scratch lifecycle scenarios rather than repeated as boilerplate.
- **Setup granularity ceiling (`3–8` lines):** Scenarios **SHOULD** stay within a soft ceiling of `3–8` `Given`/`And` setup lines by preferring machinist-level domain modifiers over low-level setter scripts. When composing a scenario exceeds that ceiling because it exercises multiple independent behaviors or comparisons, split it into focused independent scenarios under Rule 2.

## Rule 3: Complete Coverage of User-Observable Behaviors, Error Results, and Input Combinations

*(Applied when building the full scenario suite to define completeness — OPTIONAL for the initial 10-scenario sample.)*

Every user-observable behavior **MUST** be covered by at least one scenario, including both successful outcomes and negative/error outcomes:

- If a user can perform a task in ChipCutter, that task **MUST** be covered in at least one scenario.
- When a user attempts an action or provides input that is not allowed, the application **SHOULD** present an error; presenting that error is itself a user-observable behavior and **MUST** be covered by a scenario.
- If the outcome of a task depends on input from the user, every input class or combination of inputs that changes the behavior of the code (branches, modes, boundary conditions, validation or error states) **MUST** be covered.
- Together, Rule 1 (equivalence classes instead of arbitrary literals), Rule 2 (independent single-behavior scenarios), and Rule 3 (complete coverage of every behavior-changing combination and error behavior) define the scope of a complete scenario suite without redundant permutations.

## Rule 4: Steps SHOULD Be Reusable via a Shared Step Library

Steps in a scenario **SHOULD** be written to be reusable across scenarios wherever possible rather than bespoke to a single scenario.

- Scenarios **SHOULD** prefer a consistent, canonical phrasing for recurring setup, action, and verification steps (for example, `When I generate toolpaths for the setup`, `When I run {mode:StockSimMode} stock simulation`, `Then project validation reports {outcome:ValidationOutcome}`, `Then the bottom status bar displays {count:usize} active connection(s)`) and **SHOULD NOT** fuse distinct reusable actions into one-off compound steps.
- Where a recurring step varies strictly across a behaviorally significant integer count (`usize`/`u32`/`i32`) or a cohesive closed-set domain enum (`StepParam`), step authors **SHOULD** register a typed parameterized template (using optional inline `(s)` suffixes for singular/plural agreement when appropriate) rather than duplicating near-identical literal step bindings.
- Every closed-set `StepParam` enum **MUST** represent one cohesive domain concept (never a catch-all mega-enum), **MUST** use uniform lowercase ASCII `kebab-case` tokens (`^[a-z0-9]+(-[a-z0-9]+)*$`), **MUST NOT** introduce unconstrained `str`/`f64` wildcards, and **MUST** keep zero unused step bindings and zero unused enum variants (all enforced mechanically by `chip-bdd`).
- **Atomic `StepParam` semantics (no workflow-macro enums):** Every `StepParam` enum variant **MUST** represent a single atomic domain value (such as a strategy mode, cutter class, single-field pass option, or single fault kind). Enum variants **MUST NOT** encode multi-step workflow bundles (for example, `cli-workflow-kind`, `mcp-tool-group`, or `inspector-tab-kind`), multi-fault test matrices, or scenario-specific macros that silently swap the 3D model, append unrelated setups/operations, or trigger toolpath generation.
- **Enum cohesion & reuse hygiene:** A `StepParam` enum **MUST** have at least two distinct behavioral variants (single-variant enums **MUST NOT** be registered) and **MUST NOT** degrade into a catch-all dumping ground of single-use variants. Once an enum exceeds `8` variants, no more than `50%` of its variants **MAY** be single-use (enforced mechanically by `chip-bdd`, with any legacy exceptions tracked explicitly on a shrinking allowlist until retired).
- **No hidden `try_*` side-channel interceptors:** Generic action steps (such as `When I generate toolpaths for the setup`, `When I post G-code`, or `When I invoke undo`) **MUST** operate strictly on explicit declarative `WorldCursor` and `BddDriver` state rather than dispatching on hidden scenario-specific `try_*` flags.
- **Explicit contrasting modifiers:** Adjacent identical contextual operation-adding steps **MUST NOT** rely on an omitted default to distinguish their behavior. Scenarios **MUST** attach explicit contrasting modifiers to each contrasted operation (for example, `And a full-part boundary` versus `And a selected-region boundary with half-part-region`), enforced mechanically by `no_ambiguous_adjacent_contextual_ops` in `chip-bdd`.
- **Format-neutral model phrasing:** Scenarios **SHOULD** refer to `3D model` or `part model` rather than `STEP model` or `STL model` unless the underlying CAD file format (`STEP` or `STL`) is itself behaviorally significant.
- Test implementations **SHOULD** be built from a shared library of composable step definitions so that:
  - the step library itself can be independently unit-tested (including negative assertion unit tests proving consolidated `Then` templates fail on defective state), and
  - adding new scenarios does not generate large amounts of duplicated test code.
- Scenario-specific steps **MAY** be introduced only when a behavior genuinely has no matching canonical step in the shared library.

## Rule 5: Scenario Files MUST Only Change When Behavior Changes

Scenario files represent the behavioral contract of the system and **MUST** remain stable across internal refactoring, test-harness updates, and infrastructure changes.

- Existing scenario files **MUST NOT** be modified unless the intended user-observable behavior itself changes.
- As the project reaches stability, changes to existing behaviors **SHOULD** occur infrequently.
- Adding new scenarios (or new scenario files) for new behaviors is **RECOMMENDED** and **MAY** occur at any time.
- Removing scenarios whose behaviors are no longer required **MUST** be done in a controlled fashion on planned version boundaries (rather than silently dropped during routine fixes or refactors).
- Scenario files **MUST NOT** embed ad-hoc test-runner mechanics, CI environment flags, or implementation-specific names that would force edits when test infrastructure or internal code changes. The only permitted lifecycle status tags are `@ignore` (planned incoming phase scenarios awaiting implementation or known failures against current code — still runs without failing the build until implemented/fixed; all planned `@ignore` scenarios **MUST** be verified and untagged, or explicitly moved back to the Backlog, before phase completion or release) and `@disabled` (temporarily skipped without running), as specified in `specs/12-behavior-testing.md`.

## Rule 6: Scenarios MUST Use Defined User Persona Vocabulary

Scenarios **MUST** be written in terms that are directly understandable by the user performing the task, grounded in explicitly defined user personas.

- Every persona a user **MAY** assume **MUST** be defined in its own file under `behavior/personas/` describing that persona's background, goals, domain vocabulary, and technical implementation terms outside their vocabulary. A project **MAY** define as few as one persona.
- Every `Feature:` header **MUST** reference a defined persona (e.g., `As a CNC Machinist` or `As a Signmaker`).
- Scenario steps (`Given` / `When` / `Then`) **MUST** use terms meaningful to that persona and **MUST NOT** leak internal software implementation jargon (for example: data structure names, shader or graphics-API names, cache/dirty flags, or internal crate names) unless that term is explicitly part of the persona's defined vocabulary.

## Rule 7: Steps SHOULD Use Mechanisms Available to the User

Most steps in a scenario **SHOULD** set up state, perform actions, and verify outcomes through mechanisms that are genuinely available to a user of the application rather than bypassing user workflows to inject artificial internal states.

- Setup (`Given`) and action (`When`) steps **SHOULD** mirror actions a user can actually perform (such as importing a model, adding a sketch, configuring a setup or operation, generating toolpaths, running simulation, or interacting with UI controls).
- **Mandatory `BddDriver` routing:** Every step **MUST** execute through `world.driver` (`BddDriver` trait methods) rather than bypassing the active driver to call core crates directly (for example, `generate_project_blocking(...)`, `McpServer::new(...)`, `chip_cli::docgen::*`, or internal geometry/picking helpers), spawning secondary application instances (`new_headless_app()`), or duplicating ad-hoc multi-driver `match world.driver_kind` blocks inside step files.
- **Honest surface applicability (no fake parity):** When a scenario tests a surface-specific capability (such as CLI human-readable terminal output, MCP HTTP transport/session lifecycle, or desktop GUI viewport/widget interactions), non-applicable drivers **MUST** return `NotApplicableToDriver`. Step implementations **MUST NOT** fake cross-driver parity by instantiating another backend behind the active driver's back or mutating document state with zero rendered UI frames.
- **Zero direct GUI state mutation:** Under the GUI driver, `When` and `Then` steps **MUST** drive and observe behavior exclusively through rendered UI widgets, keyboard/mouse input events, or live GUI commands/bridge requests. Steps **MUST NOT** mutate `app.project_mut()`, `app.global_tools_mut()`, or `app.prefs_mut()` directly to simulate user interactions.
- **Controlled fixture exceptions only:** Direct filesystem setup **MAY** be used only in `Given` steps when a precondition cannot be created within ChipCutter itself — for example, writing a damaged, truncated, or malformed external CAD/mesh/G-code/archive file on disk so a scenario can verify ChipCutter's error handling when the user attempts to load it.

## Rule 8: Step Implementations MUST Match Their Literal Wording (No Hidden Work or Coverage Padding)

Every `Given`, `When`, and `Then` step implementation **MUST** do strictly what its Gherkin text states — nothing more and nothing less.

- **No unmentioned side work:** A step **MUST NOT** import unmentioned extra files, synthesize unrelated scratch projects, run unmentioned CLI/MCP commands, or silently test secondary modes not stated in the scenario. If a behavior deserves testing, it **MUST** appear explicitly in its own scenario (Rule 2).
- **Truthful action verbs:** Read-only phrasing (`open`, `inspect`, `view`, `select`) **MUST NOT** secretly perform CRUD mutations, write files, or close dialogs. Action wording (`pack` vs. `unpack`, `scrub to midpoint`) **MUST** execute the exact named action — steps **MUST NOT** act as silent no-ops that defer work to a later step.
- **Truthful quantifiers & assertions:** Every `Then` step **MUST** be strictly read-only (never mutating project or application state) and **MUST** assert the exact claim stated in its prose. A step claiming `"every ..."` **MUST NOT** silently filter or skip items behind the scenes.
- **No unasserted coverage-padding sweeps:** Step implementations **MUST NOT** execute `let _ = ...` sweeps, unasserted fuzz/matrix loops, or throwaway multi-frame render cycles to inflate code coverage. Internal API edge cases, pure math helpers, schema/docgen renderers, and raw protocol error matrices that do not correspond to a distinct user workflow **MUST** be tested in crate-level `#[cfg(test)]` unit or integration tests rather than inside `chip-bdd`.

## Rule 9: Honesty & Scope Rules MUST Be Mechanically Audited in CI

To prevent gradual drift during coverage-focused phases, `chip-bdd` **MUST** enforce the following automated static checks on every test run and release gate:

1. **Zero unasserted result discards in steps:** Static source audit forbidding `let _ =` over fallible calls (`Result` / server / driver / import / generation / render helpers) inside `crates/chip-bdd/src/steps/`.
2. **Zero direct GUI internal mutations in steps:** Static source audit forbidding `.project_mut()`, `.global_tools_mut()`, `.prefs_mut()`, and secondary `new_headless_app()` construction inside `crates/chip-bdd/src/steps/`.
3. **Zero driver-bypass calls in steps:** Static source audit forbidding direct `McpServer::new`, `generate_project_blocking`, `chip_cli::docgen`, and ad-hoc `match world.driver_kind` driver re-dispatch inside `crates/chip-bdd/src/steps/`.
4. **Macro-enum & single-variant hygiene:** `StepRegistry` audit rejecting single-variant `StepParam` enums and flagging any `StepParam` enum with `> 8` variants where `> 50%` of variants are single-use (failing CI on any new violation beyond an explicitly tracked, shrinking cleanup allowlist).
5. **Coverage-phase honesty check:** Every new or modified `Then` helper **MUST** have a deterministic Rule 4 negative unit test in `chip-bdd` proving it fails on missing, inverted, or defective state.
