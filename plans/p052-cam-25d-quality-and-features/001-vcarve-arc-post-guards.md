[Phase 52 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p52-m1 — V-Carve Arc Integrity & 4-Layer Post Crop-Circle Guards

**Wave:** 1 *(Parallel Worktree — disjoint from `p52-m2` and `p52-m3`; lands first before `p52-m2` rebases over the single disjoint hunk in `avoid_regions.rs`)*
**Branch / Worktree:** `phase-52-m1` / `../ChipCutter-wt-p52-m1`

---

## 1. Goal

Eliminate physical-machine unexpected full-circle ("crop-circle") cuts and controller Error 33 arc rejections produced during flat-depth V-Carving and biarc-fitted vector/typography machining across **four defense-in-depth layers** (`chip-post`, `chip-cl`/`chip-math`/`vcarve`, `chip-geom2d`/`chip-sketch`/`avoid_regions`, and `chip-gcode`).

### Audited Root Causes on `v0.51.0`
Pure medial-axis V-Carve emits only `G0`/`G1`, **but default V-Carve (`VCarveParams::default()` sets `flat_depth: Some(2.0 mm)` in `crates/chip-cam/src/params/milling_2d.rs:800`)** executes `emit_flat_clamped_vcarve_region`, generating `ArcPolyline2D` loops via `cavalier_contours` offsets/booleans and Stage 1 `pocket2d` ramps over biarc-fitted TTF/SVG outlines. Five confirmed root causes interact on real CNC controllers:

1. **Quantization Endpoint Collapse (`crates/chip-post/src/cycles_arcs.rs:182-246`, `modal.rs:7-19,138-191`):** Non-360° micro-arcs (`<= 0.0004 mm` in `G21` 3-decimal mm, up to `0.0254 mm` in `G20` 3-decimal inch) quantize to `q_start == q_end` in XY, emitting `G3 X12.345 I-3.536 J3.536` (planar) or `G3 Z-0.452 I-3.536 J3.536` (helical ramp with modal-suppressed XY). GRBL, Carvera (Smoothieware), LinuxCNC, Mach3, Masso, and Fanuc interpret identical start/end XY with `I/J` as a **full `360°` circle**, while `chip-sim` (sweeping pre-post `f64` CL-data) misses it completely.
2. **`f32` Controller `5e-7f` Wraparound, Unquantized `IJK` Drift, & Unbounded Arc Radii (`cycles_arcs.rs:112,224,259`, `modal.rs`, `emitter.rs:317-364`, `profile.rs:344-352`, `chip-geom2d/src/offset.rs:100-121` [permits `R < 1e7 mm`], `chip-sketch/src/curve_fit.rs:184` [permits `R <= 50,000 mm`]):** Huge-radius short-chord arcs trigger GRBL/Smoothieware single-precision `f32` `atan2f` angular travel `<= 5e-7f` `+2π` wraparound (carving a multi-meter runaway circle); computing `I/J` from unquantized `sub_start` causes `|r_s - r_e|` Error 33 drift (`0.0021 mm` in mm, `0.054 mm` in inch); sub-LSB radii emit degenerate `I0 J0`.
3. **CL & Geometry Micro-Arc 360° Promotion (`chip-cl/src/toolpath.rs:629-655,758-788`, `cycles_arcs.rs:512-514`, `chip-math/src/geom2d.rs:144-171`, `chip-sketch/src/heal_chain.rs:401-421`, `chip-cam/src/avoid_regions.rs:857-872`, `chip-cam/src/strategies/vcarve.rs:881`):** A `1e-4 mm` pre-arc gap skip in `emit_polyline_2d_z_interp`, `snap_segment_end` mutating `Arc.end` without re-fitting its center, `vcarve.rs:881` `sample_at_fraction(0.0)` mismatch, and heuristic `base <= 1e-8 => TAU` sweep promotion can silently convert tiny open arcs into full `2π` circles.
4. **Missing Dialect-Aware `G91.1`/`G90.1` Arc-Center Mode Header (`posts/*.post.toml`, `emitter.rs:137-147`):** LinuxCNC and grblHAL machines left in `G90.1` (absolute arc centers) by a prior job interpret incremental `I/J` wildly unless the header explicitly emits `G91.1`, whereas vanilla GRBL 1.1 rejects `G91.1` with `error:20`.
5. **Secondary Post & Backplot Blind Spots (`cycles_arcs.rs:163-167,217-220`, `chip-gcode/src/arcs.rs:43-46,160-173,276-278`):** `G19` YZ plane fallback bug, missing `R`-mode near-`180°` / `q_r < 0.5 * chord_q` guard, and `chip-gcode`'s `RADIUS_WARN_TOL_MM = 0.05` (10× looser than GRBL's `0.005 mm` Error 33 threshold) with no `f32` `5e-7f` wraparound or implicit-full-circle warning.

---

## 2. Scope & Ownership

- **Crates & Files Owned:**
  - **Layer 1 — `chip-post` & `posts/`:**
    - `crates/chip-post/src/modal.rs` (`320` LOC): Track `last_emitted_pos_mm: [f64; 3]` storing the exact post-quantization machine position after every `G0`/`G1`/`G2`/`G3`/cycle block so subsequent `I/J/K` offsets and endpoint-collapse checks compare against the controller's true starting point.
    - `crates/chip-post/src/profile.rs` (`652` LOC): Add backward-compatible (`#[serde(default)]`) arc safety fields to `PostProfile` / `ArcConfig`:
      - `allow_arcs: bool` (default `true`)
      - `min_arc_chord_mm: f64` (default safe threshold above controller quantization LSB)
      - `min_arc_radius_mm: f64` (default e.g. `0.05 mm`)
      - `max_arc_radius_mm: f64` (default e.g. `2000.0 mm`)
      - `emit_arc_ijk_mode_code: bool` (default `false`)
    - `crates/chip-post/src/cycles_arcs.rs` (`517` LOC):
      - Compute `I/J/K` from quantized `last_emitted_pos_mm` and verify every emitted sub-arc after rounding in BOTH `f64` and simulated `f32` (GRBL 1.1 / Smoothieware `atan2f` angular travel `> 1e-4f` guard well above `5e-7f`, non-zero quantized chord for non-360° arcs, `|r_start - r_end| <= 0.002 mm` in `f64` and `<= 0.003 mm` in `f32`, `r_q >= min_arc_radius_mm`, `r_q <= max_arc_radius_mm`, non-zero `(I, J)`).
      - Whenever any check fails (or `!profile.allow_arcs`), automatically linearize the sub-arc into safe chord-bounded `G1` moves with exact quantized endpoints (never emitting an implicit 360° move for a non-360° arc, even when modal XY would be suppressed on a helical ramp!).
      - Cap `R`-mode arcs at `175°` (splitting larger sweeps) and guard `q_r < 0.5 * chord_q`.
      - Fix the `G19` YZ plane fallback bug (`cycles_arcs.rs:163-167`).
    - `crates/chip-post/src/emitter.rs` (`1,169` LOC): Emit `G91.1` (incremental IJK) / `G90.1` (absolute IJK) in the program header strictly when `profile.emit_arc_ijk_mode_code == true`.
    - `posts/*.post.toml`: Set `emit_arc_ijk_mode_code = true` on `linuxcnc.post.toml`, `linuxcnc_4axis.post.toml`, `grblhal_atc.post.toml`, and `grblhal_4axis.post.toml`; keep `false` on `grbl.post.toml`, `grbl_rotary_wrap.post.toml`, `carvera.post.toml`, and `carvera_4axis.post.toml`. Preserve byte-for-byte parity on existing golden G-code tests (or update only intentional `G91.1`/safety-fix goldens with documented rationale).
  - **Layer 2 — `chip-cl`, `chip-math`, & `vcarve.rs`:**
    - `crates/chip-cl/src/toolpath.rs` (`1,205` LOC): Tighten pre-arc gap tolerance in `emit_polyline_2d_z_interp` from `1e-4 mm` to `1e-7 mm`; linearize micro-chord, micro-sagitta, or huge-radius arcs to `LinearMove`; add an explicit full-circle flag/guard in `arc_xy_to` so non-360° arcs whose endpoints nearly coincide are NEVER promoted to `TAU`.
    - `crates/chip-math/src/geom2d.rs` (`1,020` LOC): Guard `signed_sweep_rad` so tiny open chords do not spuriously promote `base <= 1e-8 => TAU` unless explicitly flagged as a full circle.
    - `crates/chip-cam/src/strategies/vcarve.rs` (`1,395` LOC): Use the exact first-segment start point in `emit_flat_clamped_vcarve_region` (`vcarve.rs:881`) instead of `sample_at_fraction(0.0)` mismatch.
  - **Layer 3 — `chip-geom2d`, `chip-sketch`, & `avoid_regions.rs`:**
    - `crates/chip-geom2d/src/offset.rs` (`1,098` LOC): Degenerate micro-chord, micro-sagitta, and huge-radius (`R > 5000.0 mm`) offset arcs directly to `ArcSegment2D::Line`.
    - `crates/chip-sketch/src/curve_fit.rs` (`233` LOC): Lower maximum fitted biarc radius from `50,000 mm` to `2,000 mm` and degenerate flat/micro-chord segments to `Line`.
    - `crates/chip-sketch/src/heal_chain.rs` (`492` LOC): Re-fit the arc center (or linearize when chord is too small / radius diverges) inside `snap_segment_end` whenever `Arc.end` is mutated so `|start - center| == |end - center|` always holds.
    - `crates/chip-cam/src/avoid_regions.rs` (`997` LOC — **lines `857–872` only**): Degenerate clipped sub-arcs with micro-chord, micro-sagitta, or `R > 5000.0 mm` to `ArcSegment2D::Line`.
  - **Layer 4 — `chip-gcode` Backplot Diagnostics:**
    - `crates/chip-gcode/src/arcs.rs` (`314` LOC): Tighten `RADIUS_WARN_TOL_MM` from `0.05 mm` to `0.005 mm` (matching GRBL Error 33); add explicit structured warnings for `f32` angular-travel `<= 5e-7f` wraparound risk, excessive arc radius (`> 2000 mm`), and implicit full-circle arcs where `start_xy == end_xy` unexpectedly.
  - **Dedicated Oracle & Torture Tests:**
    - `crates/chip-post/tests/arc_firmware_oracle.rs` *(NEW)*: Faithful Rust port of GRBL 1.1 (`mc_arc` + Error 33 check) and Smoothieware (`f32` `atan2f` + `<= 5e-7f` `+2π` wraparound) verifying every posted G2/G3 block matches the intended CL trajectory within tight geometric tolerance with zero 360° blowups and zero Error 33 rejections.
    - `crates/chip-cam/tests/vcarve_arc_torture.rs` *(NEW)*: End-to-end flat-depth V-Carve over curved TTF glyphs and biarc SVG curves posted across `carvera`, `grbl`, `grblhal_atc`, and `linuxcnc` in both `G21` (mm) and `G20` (inch), asserting every posted program passes the `f32` firmware oracle, stays strictly inside artwork bounds + cutter radius, and passes `chip-sim` with zero rapid-into-stock crashes or target gouges.

- **Incoming `@ignore` Scenarios Covered (untagged in `p52-m5`):**
  - [`behavior/post/vcarve_arc_integrity.feature`](../../behavior/post/vcarve_arc_integrity.feature) (`11` expanded scenarios)
- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-math -p chip-geom2d -p chip-sketch -p chip-cl -p chip-post -p chip-gcode -p chip-cam --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-post --test arc_firmware_oracle
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cam --test vcarve_arc_torture
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --test golden_tests
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
```
