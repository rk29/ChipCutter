[Phase 52 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p52-m4 — Mesh 2.5D GUI/CLI/MCP Surfaces & Vertical-Face STL Synergy

**Wave:** 2 *(Integration Worktree — runs after Wave 1 `p52-m1`, `p52-m2`, and `p52-m3` have all landed on the Phase 52 branch)*
**Branch / Worktree:** `phase-52-m4` / `../ChipCutter-wt-p52-m4`

---

## 1. Goal

Expose the extracted STL / triangle-mesh 2.5D features consistently across all three interactive and automation surfaces—desktop GUI Entity Inspector, CLI `inspect` text & JSON output, and MCP CAD summary responses—and verify full end-to-end 2.5D CAM execution plus cross-feature synergy (selecting the detected convex vertical cylindrical end face of an imported STL rounded bar for a zero-gouge `p52-m2` open 2D pocket).

---

## 2. Scope & Ownership

- **Crates & Files Owned:**
  - `crates/chip-gui/src/app/pane_behavior.rs` (`1,943` LOC — Entity Inspector lines `1442–1491`):
    - Ensure imported meshes with segmented 2.5D features display extracted planar face counts, internal cylindrical hole counts/diameters, external cylindrical boss counts/diameters, and selectable edge counts alongside mesh triangle/watertight statistics (using plain ASCII / procedural icons only, keeping layout stability `<= 1.0 px`).
  - `crates/chip-cli/src/commands/inspect.rs` (`515` LOC — lines `427–515`):
    - Surface extracted planar faces, internal cylindrical holes, external cylindrical bosses, and silhouette edge counts cleanly in both human-readable `chipcutter inspect` output and `--json` output for imported STL/OBJ/3MF models (preserving full backward compatibility for existing STEP and raw-mesh fields).
  - `crates/chip-mcp/src/executor/project_cad.rs` (`2,143` LOC — keep strictly `< 2,250` LOC):
    - Verify `summarize_cad_doc` / CAD inspection payloads include extracted planar/hole/boss/edge feature counts and selectable face IDs for segmented STL models cleanly in parity with `chip-cli inspect --json`.
  - `crates/chip-cam/tests/mesh_25d_cam_synergy.rs` *(NEW integration test suite verified against `chip-sim`)*:
    1. **End-to-End Prismatic STL 2.5D CAM Matrix:** Import a synthetic prismatic STL (top face, stepped pocket, internal holes, external boss, outer silhouette) and generate + simulate `Facing`, `Pocket2D`, `Contour2D`, and `DrillBore` operations directly against its auto-detected features—asserting non-empty cutting toolpaths, exact feature removal, zero rapid-into-stock crashes, and zero target gouges.
    2. **STL Rounded-Bar + Vertical-Face Open-Pocket Synergy (`p52-m2` × `p52-m3`):** Import a synthetic STL rounded-end bar, select its auto-detected convex vertical cylindrical end face (verifying tangent flat-wall exclusion left the two side walls planar), run `Pocket2D` (`ContourParallel`, `ZigZag`) and `Adaptive2D`, and assert free-air entry outside stock, zero residual corner cusps past arc tangency, and zero gouges in `chip-sim`.
    3. **Transformed & Patterned STL Feature Survival:** Apply a `90°` setup rotation and a 2-column rectangular pattern to an imported prismatic STL, run `DrillBore` on the detected holes, and assert both patterned instances drill at the exact rotated and pitched centers with zero crashes/gouges.
    4. **3-Axis Drop/Push-Cutter Non-Regression:** Run a 3-axis surface strategy on a segmented STL mesh confirming `build_wcs_tri_mesh` produces identical triangle counts and gouge-free surface passes with zero double-counting overhead.

- **Incoming `@ignore` Scenarios Ready for Wiring in `p52-m5`:**
  - [`behavior/cad/mesh_25d_feature_extraction.feature`](../../behavior/cad/mesh_25d_feature_extraction.feature) (`7` expanded scenarios)
- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cam --test mesh_25d_cam_synergy
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli -p chip-mcp -p chip-gui --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --test cli_docs_parity --test cli_skill_parity
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
wc -l crates/chip-gui/src/app/pane_behavior.rs crates/chip-cli/src/commands/inspect.rs crates/chip-mcp/src/executor/project_cad.rs
```
