# 07 — Post-Processing & G-Code Generation

## Architecture (`chip-post`)
Toolpath generators in `chip-cam` never emit G-code strings directly. Instead, each operation produces a `GeneratedToolpath` containing a strongly typed **Cutter Location (CL) Event Stream** (`Vec<ClEvent>`). `chip-post` consumes a `SetupPostInput` (Setup metadata, stock/rotary config, and ordered `OperationPostInput { op, tool, toolpath }` entries) along with a **TOML Post-Processor Profile** (`PostProfile`) to produce one or more dialect-specific `PostOutputFile` G-code outputs.

```mermaid
flowchart LR
    TP["Clean Operations (GeneratedToolpath)"] --> IN["SetupPostInput (f64 mm)"]
    IN --> SPLIT["ATC Combiner OR Split-by-Tool Partitioner"]
    TOML["PostProfile (.post.toml)"] --> FMT["Modal State Tracker + Template Formatter"]
    SPLIT --> FMT
    FMT --> NC[".nc / .ngc PostOutputFile(s)"]
```

---

## Typed Cutter Location (`ClEvent`) IR (`crates/chip-cam/src/cl_data.rs`)
```text
SetupPostInput
 ├── Setup metadata (project_name, setup_name, wcs_slot, wcs_origin_description, stock, rotary, clearance_z_wcs, retract_z_wcs)
 └── operations: Vec<OperationPostInput { op, tool, toolpath: GeneratedToolpath }>
      └── toolpath.events: Vec<ClEvent>:
           ├── SetupStart { setup_name, wcs_slot }
           ├── OperationStart { op_id, op_name, strategy_name, est_time_sec }
           ├── ToolChange { tool_number, length_offset, diameter_offset, tool_desc, is_first_tool }
           ├── SpindleStart { rpm, direction: SpindleDirection::{Cw, Ccw} }
           ├── SpindleStop
           ├── Coolant { mode: CoolantMode::{Disabled, Flood, Mist, AirBlast} }
           ├── CutterComp { mode: CutterCompMode::{Off, WearLeft, WearRight} }
           ├── RapidMove { end_wcs: DVec3 }
           ├── LinearMove { end_wcs: DVec3, feed_mm_min, role: MotionRole }
           │    (MotionRole: Plunge | Ramp | LeadIn | Cut | FinishCut | LeadOut | TabRamp | LinkTransition)
           ├── ArcMove { plane: ArcPlane::{XY, XZ, YZ}, dir: ArcDir::{CW, CCW}, end_wcs: DVec3,
           │             center_offset_ijk: DVec3, radius_mm, turns, feed_mm_min, role: MotionRole }
           ├── DrillCycle { kind: DrillCycleKind::{Spot, Simple, ChipBreak, DeepPeck},
           │                bottom_wcs: DVec3, r_plane_z_wcs, clear_z_wcs, peck_q_mm,
           │                decreasing_factor, min_peck_mm, chip_break_retract_mm, dwell_sec, feed_mm_min }
           ├── RotaryIndex { angle_deg, rapid, feed_deg_min }
           ├── RotaryRapidMove { end_wcs: DVec3, rotary_deg }
           ├── RotaryLinearMove { end_wcs: DVec3, rotary_deg, feed_mm_min, effective_radius_mm, role: MotionRole }
           ├── Dwell { seconds }
           ├── Comment(String)
           ├── OperationEnd
           └── ProgramEnd
```

---

## User-Editable TOML Post-Processor Profiles (`PostProfile`)
Eight built-in profiles are compiled directly into `chip-post` (`posts/*.post.toml`) and complemented by user custom profiles in `~/.config/chipcutter/posts/` (`dirs::config_dir()/chipcutter/posts`), so operators can clone, edit, import, and export custom `.post.toml` dialects without recompiling ChipCutter.

### Configurable Profile Capabilities
1. **Output Units & Formatting:**
   - `units`: `PostUnits::Mm` (`"mm"`, `G21`, default `3`–`4` decimals) or `PostUnits::Inch` (`"inch"`, `G20`), automatically scaling all coordinates, `IJK` offsets, `G64 P..` blend tolerance, and feedrates (`mm/min` -> `in/min`).
   - `suppress_trailing_zeros`, optional `line_numbers: Option<LineNumberConfig { start, increment }>` (`N10`, `N20`), optional `max_line_length`, and `comment_style` (`Parentheses` `( ... )` vs. `Semicolon` `; ...`, sanitizing nested parentheses and control characters automatically).
2. **Modal State Machine:**
   - Tracks active motion group (`G0`/`G1`/`G2`/`G3`), active plane (`G17`/`G18`/`G19`), feed mode (`G93`/`G94`), active canned cycle (`G80` auto-cancel), `X`/`Y`/`Z`/rotary coordinates, and `F` feedrate—emitting words only when changed (forcing full output after tool changes, operation headers, and canned-cycle exits).
3. **Arc Formatting & Helical Rules:**
   - `arc_center_mode`: `IncrementalIjk` (`"incremental_ijk"`, default, avoids R-word 180° ill-conditioning) | `AbsoluteIjk` (`"absolute_ijk"`) | `Radius` (`"radius"`).
   - `max_arc_sweep_deg`: e.g. `180.0` or `90.0` (automatically splits full `360°` circles/helices into quadrants or semicircles with 1-ULP boundary tolerance so controllers never misinterpret `start == end` full circles).
   - `allow_helical_arcs`: `true` *(default for GRBL 1.1+ and LinuxCNC)* | `false` (linearizes 3D helices within `helical_linearize_tol_mm` when disabled).
4. **Canned Cycles vs. Expanded Motion:**
   - `expand_drill_cycles`: `true` (expands `DrillCycle` events into explicit `G0`/`G1`/`G4` peck motions—required for vanilla GRBL) or `false` (emits native `G81`/`G82`/`G83`/`G73` with `G98`/`G99` retract mode + `G80` cancel for LinuxCNC).
   - **Decreasing-Peck Auto-Expansion:** Whenever a `ChipBreak` or `DeepPeck` drill cycle uses a decreasing peck schedule (`decreasing_factor < 0.999`), `chip-post` automatically expands it into explicit `G0`/`G1`/`G4` peck moves even when `expand_drill_cycles = false`.
5. **Tool Change Policy (`ToolChangeMode`):**
   - `"m6"` (`M6`) — Emits a single G-code file containing all operations in order, inserting `tool_change_block` (`M5`, `T{tool_number} M6`, optional `G43 H{length_offset}`) whenever `tool_number` changes.
   - `"split_files_by_tool"` (`SplitFilesByTool`) — Automatically partitions consecutive operations sharing the same tool into numbered output files (e.g., `bracket_01_T1_6mm_flat.nc`, `bracket_02_T4_90deg_chamfer.nc`) for routers/mills without an automatic tool changer or tool-setter macro.
   - `"ignore_if_single_tool"` (`IgnoreIfSingleTool`) — Suppresses `M6` when the entire job uses one tool.
6. **Customizable Template Blocks:**
   - `{variable}` placeholder templates for `program_header`, `operation_header`, `tool_change_block`, `spindle_start_block`, `operation_footer`, and `program_footer`.
7. **4th-Axis Rotary Post-Processing (`[rotary]` `RotaryPostConfig`):**
   - `enabled`: activates rotary formatting on a profile (`skip_serializing_if = "RotaryPostConfig::is_disabled"`).
   - `axis_letter`: default `'A'` (overridden by the Setup's resolved `A`/`B`/`C` rotary axis letter when present).
   - `angle_decimals`: angular coordinate precision (default `3`).
   - `supports_g93_inverse_time` & `use_g93_for_simultaneous`: when both are `true`, simultaneous `RotaryLinearMove` blocks with angular travel automatically switch into `G93` inverse-time feed mode (`compute_inverse_time_feed_g93`), emitting a mandatory explicit `F` word on every `G93` block per RS274NGC and automatically restoring `G94` (`units/min`) before any pure linear, `RotaryIndex`, canned drill, or footer block.
   - `max_rotary_feed_deg_min`: clamps angular slew/cutting feedrate (`deg/min`, default `3600.0`; `7200.0` on `linuxcnc_4axis`).
   - `unwind_mode: RotaryUnwindMode`: fallback rotary angle wrap/unwind policy (`ContinuousMultiTurn`, etc.) when not specified by the Setup.
   - `swap_linear_axis: Option<SwapAxisTarget::{ReplaceY, ReplaceX}>`: maps rotary angular travel onto a linear stepper channel (`mm = theta_rad * R_eff`) for 3-axis controllers driving a rotary chuck off the `Y` or `X` axis, emitting zero rotary-letter words.

---

## Profile Persistence, Read-Only Built-In Protection, & Security Guards

- **Source Precedence (`PostProfileSource`):** Every loaded `PostProfile` tracks its origin: `BuiltIn`, `UserConfig`, `ProjectOrBundle`, or `ExplicitFile`.
  - Built-in profiles (`is_builtin = true`) are **strictly read-only**: attempting to save, overwrite, clone onto, or delete a reserved built-in ID returns `PostError::BuiltInReadOnly`, and untrusted project/bundle `.post.toml` files can never shadow built-in IDs.
  - Custom profiles in the user config directory (`~/.config/chipcutter/posts/`, resolved via `user_post_profiles_dir`) take precedence over untrusted project/bundle custom posts.
  - `resolve_post_profile` resolves strictly by profile ID (refusing arbitrary filesystem paths from untrusted project data), whereas `resolve_post_profile_cli_override` explicitly allows operator-chosen `.post.toml` file paths (`PostProfileSource::ExplicitFile`).
- **User-Config Persistence APIs:** `clone_post_profile`, `save_user_post_profile`, and `delete_user_post_profile` (plus `export_post_profile_to_path` and `import_post_profile_from_path`) manage custom profiles in `~/.config/chipcutter/posts/<id>.post.toml` with validated slug IDs (`validate_post_id`).
- **Output & G-Code Safety Guards:**
  - `sanitize_file_extension` strips path traversal and non-alphanumeric characters from profile extensions (falling back to `"nc"`), and `validate_safe_output_filename` rejects path separators, `..`, or unsafe names (`PostError::UnsafeOutputFilename`).
  - `LineWriter` and comment/template sanitizers prevent G-code injection via newlines or closing parentheses in operation/tool/project names (`PostError::UnsafeGCodeLine`), fail closed on `NaN`/infinite coordinates or feeds (`PostError::NonFiniteValue`), and enforce `max_line_length` strictly on emitted code lines (`PostError::LineTooLong`, truncating comment lines cleanly to fit).

---

## Structured G-Code Header Summary
Every exported `.nc`/`.ngc` file begins with a machine-safe comment block generated by `emit_structured_header` (embedding `env!("CARGO_PKG_VERSION")`, `Stock:` dimensions, an optional `Rotary 4th:` line on rotary Setups, tool stickouts, and formatted cycle time):
```gcode
( ========================================================== )
( Generated by ChipCutter v0.23.0                            )
( Project:      motor_mount.chip.toml                        )
( Setup:        Setup 1 - Top Op [WCS: G54]                  )
( WCS Zero:     Stock Top, Front-Left Corner                 )
( Stock:        X=104.000  Y=84.000  Z=15.000 mm             )
( Rotary 4th:   A-Axis (X-Axis) | Simultaneous 4-Axis | Clearance R=32mm )
( Safe Z:       Clearance=25.000  Retract=20.000 mm          )
( Tools Used:                                                )
(   T1: 6mm 3FL Flat Endmill [Stickout: 18mm]                )
(   T2: 6mm 90deg Chamfer Mill [ANGLE=90 TIP=0.0mm Stickout: 10mm] )
(   T3: 1mm 5deg Tapered Ball [TIP=1.0mm TAPER=5.0deg Stickout: 25mm] )
( Est. Cycle:   00:14:32                                     )
( ========================================================== )
```
*(The `Rotary 4th:` line is emitted only when `setup_in.rotary` is `Some(...)`; `Stock:` prints `X=.. Y=.. Z=..` for box stock or `Cyl(Axis) D=.. L=..` for cylindrical stock.)*

### Probed Fixture-Pin Datum Callouts & Opt-In Probe Macro Headers *(Phase 29 — M107)*
When `setup_in.fixture_datum: Option<PostFixtureDatumSummary>` is populated (from `ResolvedSetup.probed_pin_datum`, omitted on all non-plate setups to preserve 100% byte-for-byte golden G-code parity):
- **Setup-Sheet Datum Callouts (Always Emitted When Present):** Appends controller-safe (`<= 80` char on GRBL) comment lines reporting the probed reference pin name, grid coordinates, diameter, WCS zero relationship (`WCS Zero: At Datum Pin | Z0: <datum>` when anchored to the pin, or `WCS from Pin: X<dx> Y<dy> | Z0: <datum>` when preserving Stock/Part Center WCS), and `Part Center from Pin: X<px> Y<py>`.
- **Opt-In Dialect-Aware Probe Macro Block (`Setup.emit_probe_datum_macro == true`, default `false`):** Emits a commented operator setup/probing sequence tailored to **GRBL / grblHAL** vs. **LinuxCNC (RS274NGC)** (`G38.2` / `G10 L20 P<slot>`) respecting profile coordinate decimals, output units, and `max_line_length` without altering active cutting motion unless explicitly enabled.

---

## Built-In Post-Processor Profiles (8 Compiled-In Profiles)

1. **`grbl` (`posts/grbl.post.toml`) — GRBL 1.1 / FluidNC (Split by Tool):**
   - Extension `.nc`, `units = "mm"`, `coord_decimals = 3`, `suppress_trailing_zeros = true`, `comment_style = "parentheses"`, `max_line_length = 80`.
   - Startup: `G90 G94 G17 G21` + `{wcs_code}` (standard `G54`–`G59`, no unsupported `G40`/`G43`/`G49`/`G80`).
   - Incremental `I J K`, `max_arc_sweep_deg = 90.0`, helical arcs enabled, `expand_drill_cycles = true`, `tool_change_mode = "split_files_by_tool"`.
   - Footer: `M5`, `M30`.

2. **`grblhal_atc` (`posts/grblhal_atc.post.toml`) — grblHAL / FluidNC (ATC / M6 Macro):**
   - Extension `.nc`, `comment_style = "parentheses"`, `max_line_length = 80`, `allow_extended_wcs = true`, `expand_drill_cycles = true`, `max_arc_sweep_deg = 90.0`.
   - Single combined file with `tool_change_mode = "m6"` (`M5`, `T{tool_number} M6`) and footer `M9`, `M5`, `G53 G0 Z0`, `M30`.

3. **`carvera` (`posts/carvera.post.toml`) — Makera Carvera (3-Axis / M6):**
   - Dedicated Makera Carvera / Carvera Air / Z1 single-file `.nc` profile (`<= 80` chars/line, `allow_extended_wcs = true`, `expand_drill_cycles = true`, `max_arc_sweep_deg = 90.0`, `tool_change_mode = "m6"`).
   - Sets `safe_home_z_on_end = false` (omits `G53 G0 Z0` machine-coordinate retract) and uses Makera Studio's `M9`, `M5`, `G28`, `M2` postamble (`rapid_rate_mm_min = 4000.0`, `accel_mm_s2 = 500.0`, `tool_change_time_sec = 12.0`).

4. **`carvera_4axis` (`posts/carvera_4axis.post.toml`) — Makera Carvera 4-Axis (XYZA / G93):**
   - Extends `carvera` (`<= 80` chars/line, `feed_decimals = 1`, `M6`, expanded drill cycles, `safe_home_z_on_end = false`, no `G53 G0 Z0`) with `[rotary]` enabled (`axis_letter = "A"`, `angle_decimals = 3`, `supports_g93_inverse_time = true`, `use_g93_for_simultaneous = true`, `max_rotary_feed_deg_min = 3600.0`, `unwind_mode = "continuous_multi_turn"`) and `G94`, `M9`, `M5`, `G28`, `M2` in `program_footer`.

5. **`linuxcnc` (`posts/linuxcnc.post.toml`) — LinuxCNC (RS274NGC):**
   - Extension `.ngc`, `coord_decimals = 4`, `feed_decimals = 1`, `suppress_trailing_zeros = false`, `comment_style = "parentheses"`, `path_blend_tol_mm = 0.025`.
   - Startup: `%` + `G17 G21 G40 G49 {wcs_code} G80 G90 G94 G64 P0.0250` (`G54`–`G59.3`).
   - Tool changes: `M9`, `M5`, `T{tool_number} M6`, `G43 H{length_offset}`; `use_cutter_comp_g41_g42 = true`; `max_arc_sweep_deg = 180.0`.
   - Native `G81`/`G82`/`G83`/`G73` canned cycles (`expand_drill_cycles = false`, auto-expanding decreasing-peck cycles), `operation_footer = ["G80"]`, program footer `M9`, `M5`, `G53 G0 Z0`, `M2`, `%`.

6. **`linuxcnc_4axis` (`posts/linuxcnc_4axis.post.toml`) — LinuxCNC 4-Axis (XYZA / G93):**
   - Extends the `linuxcnc` RS274NGC profile with `[rotary]` enabled (`axis_letter = "A"`, `angle_decimals = 3`, `supports_g93_inverse_time = true`, `use_g93_for_simultaneous = true`, `max_rotary_feed_deg_min = 7200.0`, `unwind_mode = "continuous_multi_turn"`) and `G94` restoration in `program_footer`.

7. **`grblhal_4axis` (`posts/grblhal_4axis.post.toml`) — grblHAL / FluidNC 4-Axis (XYZA / G93):**
   - Extends `grblhal_atc` (`<= 80` chars/line, `feed_decimals = 1`, `M6`, expanded drill cycles, `G53 G0 Z0`, `M30`) with `[rotary]` enabled (`axis_letter = "A"`, `angle_decimals = 3`, `supports_g93_inverse_time = true`, `use_g93_for_simultaneous = true`, `max_rotary_feed_deg_min = 3600.0`, `unwind_mode = "continuous_multi_turn"`) and `G94` in `program_footer`.

8. **`grbl_rotary_wrap` (`posts/grbl_rotary_wrap.post.toml`) — GRBL 3-Axis Rotary Wrap (Y-Swapped):**
   - Based on `grbl` (`<= 80` chars/line, `split_files_by_tool`, expanded drill cycles, `M5`, `M30`) with `[rotary]` enabled and `swap_linear_axis = "replace_y"`, mapping rotary angular commands (`theta_rad * R_eff`) onto linear `Y` travel for standard 3-axis GRBL controllers running a rotary chuck on the Y stepper driver.

---

## Phase 42 (Completed — p42-m4–p42-m5) — Standalone G-Code Backplot Parser Boundary (`chip-gcode`)

1. **Symmetric Layer 4 Peer Crate (`crates/chip-gcode`):**
   - Strictly UI-agnostic, zero-unsafe, zero-new-external-dependency pure-Rust crate sitting alongside `chip-post` in Layer 4, depending solely on `chip-cl`, `chip-math`, `chip-tools`, `serde`, and `thiserror` (`chip-post` is a `[dev-dependency]` only for round-trip verification tests).
   - Converts external `.nc`/`.ngc`/`.tap`/`.gcode`/`.cnc` files into canonical `f64` millimeter `ParsedGCodeProgram` / `ParsedToolSection` (`chip_cl::GeneratedToolpath` + 1-based `segment_source_lines` / `GCodeSourceSpan` provenance), closing a verified round-trip loop with all 8 built-in `chip-post` dialects (`grbl`, `grblhal_atc`, `carvera`, `carvera_4axis`, `linuxcnc`, `linuxcnc_4axis`, `grblhal_4axis`, `grbl_rotary_wrap`).
2. **Supported Dialect Contract (RS274NGC / GRBL / grblHAL / LinuxCNC / Fanuc / Haas):**
   - Case-insensitive, optional-whitespace lexing with leading-zero normalization (`G00` == `G0`, `M03` == `M3`), `%` program markers, `O`-numbers, `N`-block numbers, parentheses `(...)` and semicolon `;` comments, and optional `/` block-delete handling.
   - Modal state tracking across motion (`G0`/`G1`/`G2`/`G3`), planes (`G17`/`G18`/`G19`), units (`G20` inches converted strictly at boundary into `f64` mm / `G21` mm), distance (`G90`/`G91`), arc-center IJK (`G90.1`/`G91.1`), feed modes (`G93` inverse-time / `G94` units/min), work offsets (`G54`–`G59.3`), spindle (`M3`/`M4`/`M5` + `S`), coolant (`M7`/`M8`/`M9`), tool changes (`T#` + `M6` sectioning), safe retracts (`G53`/`G28`/`G30`), rotary axes (`A`/`B`/`C`), helical/planar `IJK` & `R`-word arcs, and canned drilling cycles (`G81`/`G82`/`G83`/`G73`, `G98`/`G99`, `G80` cancel).
   - **Structured Header Extraction (`ParsedHeaderMetadata`, extended Phase 49 — `p49-m4`):** Extracts `HeaderStockHint`, `HeaderToolHint` (`HeaderCutterKind` including `TaperedBallEndmill`, diameter, `tip_diameter_mm`, `taper_angle_deg`, `included_angle_deg`, flute count, stickout), and `HeaderRotaryHint` from ChipCutter-style (`TIP=`, `TAPER=`, `ANGLE=`) and Fusion 360 / common CAM header comments without affecting motion decoding. `chip-post/src/emitter.rs` emits these structured tapered/chamfer parameters in `Tools Used:` comments strictly within `max_line_length` (`<= 80` chars on GRBL) while leaving flat/bull/ball/drill header lines byte-identical for golden parity.
3. **Safety-First Unsupported-Code & DoS Policy (`diagnostics.rs`, `parser.rs`):**
   - Never silently drops geometry-altering or hazardous codes: unsupported codes that alter toolpath geometry or machine state (such as cutter compensation `G41`/`G42`, probing `G38.2`, subprogram calls `M98`/`O-call`, or macro expressions) emit explicit `ParseSeverity::Error` (`ParseDiagnosticKind::UnsupportedCode`) diagnostics naming the 1-based line, offending code, and raw block text; non-hazardous unknown codes emit explicit `Warning` diagnostics; safe simulation assumptions (`G53`/`G28`, `G43`) emit `Info` diagnostics.
   - Enforces hard DoS safety caps (`DEFAULT_MAX_INPUT_BYTES = 64 MiB`, `DEFAULT_MAX_LINES = 2_000_000`, `DEFAULT_MAX_SEGMENTS = 2_000_000`, `DEFAULT_MAX_PECKS_PER_HOLE = 2_000`), returning `GCodeError::LimitExceeded` rather than exhausting memory.

---

## Phase 50 (Completed — p50-m2) — Canonical Structured G-Code Header Schema (`chip-cl::header_schema`)

1. **Single Shared Header Schema Across `chip-post` & `chip-gcode` (`crates/chip-cl/src/header_schema.rs`):**
   - Centralizes structured G-code header field keys, the complete **11-variant `HeaderCutterKind`** enum (`FlatEndmill`, `BullNoseEndmill`, `BallEndmill`, `TaperedBallEndmill`, `ChamferMill`, `TwistDrill`, `FaceMill`, `ThreadMill`, `LollipopEndmill`, `SlotMill`, `DovetailCutter`), `HeaderToolSpec` formatter/parser helpers, and unit-safe dimension/safe-Z parsing inside `chip-cl` so `chip-post::emitter` and `chip-gcode::comments` never diverge.
2. **All-11 Cutter Round-Trip, Inch Unit Fidelity, & Deduplicated Datum-Pin Headers:**
   - `chip-post::emitter` emits canonical `T<n>` `Spec:` header lines for all specialty cutters (wrapping cleanly within `max_line_length`, e.g., `<= 80` chars on GRBL/Carvera) and deduplicates `"WCS Zero:"` to a single header line on datum-pin setups (`WcsOriginMode::FixtureDatumPin`).
   - `chip-gcode::comments` matches undercut/specialty cutter keywords (`lollipop`, `dovetail`, `slot`, `thread`) ahead of generic endmill fallbacks and preserves exact inch-profile stock/safe-Z header values in `f64` millimeters without `25.4×` double-scaling when `G20` is active.

---

## Phase 52 (Completed — p52-m1) — Quantization-Exact Arc Safety, Dialect-Aware `G91.1`, & Strict Backplot Arc Diagnostics

1. **Post-Quantization Tracking & Arc Safety Profile Bounds (`crates/chip-post/src/{modal.rs, profile.rs, cycles_arcs.rs, emitter.rs}`, `posts/*.post.toml`):**
   - `ModalState` tracks `last_emitted_pos_mm` / `last_emitted_pos_units` across every linear, arc, rotary, and canned-cycle block so I/J/K offsets and endpoint collapse checks always compute against the controller's exact post-quantization starting position.
   - Extends `PostProfile` with backward-compatible arc safety controls (`allow_arcs`, `min_arc_chord_mm`, `min_arc_radius_mm`, `max_arc_radius_mm`, and `emit_arc_ijk_mode_code`).
   - `cycles_arcs.rs` validates every quantized sub-arc in both `f64` and simulated single-precision `f32` (faithful GRBL 1.1 `mc_arc` / Error 33 radius delta and Smoothieware `atan2f` `5e-7f` wraparound checks), automatically linearizing any collapsed, excessive-radius, wraparound-prone, or helical modal-XY-suppressed sub-arc to safe `G1` chords, capping `R`-mode arcs at `175°` with `q_r >= 0.5 * chord_q`, and fixing `G19` YZ plane fallback.
   - `emitter.rs` emits dialect-aware `G91.1` / `G90.1` arc-center mode headers strictly on supporting controller dialects (`linuxcnc`, `linuxcnc_4axis`, `grblhal_atc`, `grblhal_4axis`) while omitting `G91.1` on vanilla `grbl` and `carvera` profiles.
2. **Upstream CL/Geometry Arc Hygiene (`chip-cl`, `chip-math`, `chip-geom2d`, `chip-sketch`):**
   - Tightens `emit_polyline_2d_z_interp` pre-arc gap to `1e-7 mm` with explicit full-circle promotion guards, guards `ArcSegment2D::signed_sweep_rad` against spurious `TAU` promotion, clamps huge-radius (`> 5,000 mm` offset / `> 2,000 mm` biarc) and micro-chord/micro-sagitta arcs to `Line`, and re-fits arc centers in `heal_chain::snap_segment_end`.
3. **Strict Standalone Backplot Arc Diagnostics (`crates/chip-gcode/src/arcs.rs`):**
   - Tightens `RADIUS_WARN_TOL_MM` from `0.05 mm` to `0.005 mm` and emits structured `ParseSeverity::Warning` (`ParseDiagnosticKind::MalformedArc`) diagnostics tagged `arc-radius-mismatch`, `arc-wraparound-risk`, and `implicit-full-circle-arc`, verified by a faithful GRBL 1.1 + Smoothieware `f32` firmware oracle (`crates/chip-post/tests/arc_firmware_oracle.rs`) and curved V-Carve torture matrix across `carvera`, `grbl`, `grblhal_atc`, and `linuxcnc` in both `G21` and `G20`.

---

## Phase 64 (Completed — p64-m1–p64-m8) — Zero-Ambiguity `PostProfileRef`, Machine Preamble/Postamble Overrides, Divergence Guard, & Single-Document `[P]` Tab UX

1. **Strongly Typed `PostProfileRef` & `ProjectOrBundle > UserConfig` Precedence (`chip-tools/src/profile_ref.rs`, `chip-tools/src/preset_store.rs`, `chip-post`):**
   - Separates internal preset identifiers (`PostProfileRef::PresetId(String)`) from explicit external `.post.toml` paths (`PostProfileRef::File(String)`) across Rust domain types, TOML serialization, CLI flags (`--post` vs. `--post-file`), MCP schemas (`post_profile` vs. `post_profile_file`), and GUI controls—with zero heuristic filesystem probing and strict `AmbiguousPostReference` rejection whenever both appear together.
   - Updates `PresetStore` source precedence to **`Explicit File > ProjectOrBundle > UserConfig > BuiltIn`** so portable `.chipz` or project-bundled custom profiles override same-named user-config profiles while compiled-in built-in IDs remain strictly unshadowable and read-only (`PostError::BuiltInReadOnly`).
   - Adds `PostProfileCommand::SavePostProfileToFile` for explicit standalone `.post.toml` saves alongside user-config persistence, keeping `chip-post` completely decoupled from `chip-machines`.
2. **Machine Preamble/Postamble G-Code Overrides & Post-Switch Divergence Policy (`chip-machines`, `chip-project`, `chip-cli`, `chip-mcp`, `chip-gui`):**
   - `MachineDefinition` carries optional `program_header_override: Option<Vec<String>>` and `program_footer_override: Option<Vec<String>>` (`None` inherits verbatim from the linked post-processor).
   - `chip-project::resolve_setup_post_profile` applies active machine preamble/postamble overrides cleanly across both 3-axis and 4-axis setups unless an explicit CLI `--post` / `--post-file` (or MCP `post` / `post_profile_file`) override bypasses the machine default.
   - Switching a machine's default post-processor while custom preamble/postamble overrides exist runs `detect_machine_post_preamble_divergence`: GUI surfaces a bounded confirmation modal (`Overwrite with New Post G-Code` / `Keep Custom G-Code` / `Cancel`), CLI requires explicit `--gcode-conflict-policy keep|overwrite`, and MCP returns a structured `confirmation_required` divergence payload unless `gcode_conflict_policy` (`"keep"` | `"overwrite"`) is supplied.
3. **Single-Document `[P]` Tab UX & First-Time `Save -> Save As` (`chip-gui`, `p64-m6`):**
   - Opens each post-processor profile as a clean single-document `[P]` tab (removing the redundant left preset sidebar), driven by the scrollable **`Post -> Post-Processor`** submenu (`Current`, built-in/custom presets, `Load .post.toml File...`).
   - Routes first-time `Save` (`Ctrl+S` or toolbar `Save`) on any unsaved or newly auto-forked `[P]` tab directly to `Save As` defaulting to the active project directory, displaying `"Built-in Preset"` / `"Unsaved"` until saved and the concrete `.post.toml` path afterward.
