[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 32 — 4th-Axis Rotary Safety, Off-Axis Reach, Roughing Efficiency, & Metrology Hardening (Completed — M120–M123)

Hardens 4th-axis rotary machining (`Rotary2Linear`, `Rotary4AxisSim`), the Machinability Advisor, CL cycle-time estimation, and rotary simulation metrology for rectangular/box stock and eccentric / off-axis parts (such as multi-throw crankshafts and cams with chuck holding stubs) while preserving 100% parity on centered cylindrical-stock golden tests:

### Milestone 120 — Box-Stock Rotary Corner Safety & Stock-Aware Multi-Depth Roughing ([`120-box-stock-rotary.md`](120-box-stock-rotary.md))
- **Circumscribed `StockTop` Resolution (`chip-cam`):** Resolve default `HeightReference::StockTop` on rotary setups from `rot.stock_outer_radius_mm + offset` (rather than the flat box `aabb.max.z`), preventing pass 1 from skipping box corners and crashing full-depth into rectangular blanks.
- **Stock-Aware Multi-Depth Air-Cut & Already-Cleared Skipping (`chip-cam`):** Track exact per-`(u, θ)` box/cylinder stock radius (`eval_rotary_stock_radius_mm`) and previous roughing level clearance across `rotary2linear.rs` and `rotary4axis_sim.rs` with fast axial box-corner clearing above the target mesh, intra-revolution cleared-crest gap merging (`<= 270°` on full-turn continuous spirals to eliminate per-revolution lift/plunge thrashing while still lifting over multi-turn cleared axial bands), and safe coarse roughing decimation (`max(smooth_tol, 0.05 mm)`).

### Milestone 121 — Off-Axis / Eccentric 4-Axis Reach & Under-Axis Finishing ([`121-offaxis-rotary-reach.md`](121-offaxis-rotary-reach.md))
- **Off-Axis Centerline Void Lateral Probing (`chip-cam`):** Detect eccentric axial slices where `r_center == 0.0` while off-axis material exists nearby, relaxing the zero-clamp on `c_cross` inside `rotary4axis_sim.rs` so simultaneous `Y/X` lateral shifting can reach side walls and undersides of off-axis cylinders cleanly while keeping centered parts bit-identical.
- **Collision-Checked Negative-Z Ball-Nose Tip Clearance (`chip-cam`):** Allow bounded negative `z_rel` clearance (down to `-cutter.corner_radius_mm()`, gated by full-mesh `drop_cutter_rotary_at` and flute-length checks) in off-axis voids so ball/bull-nose equators finish tangent faces at `Z = 0` without leaving residual ridges.

### Milestone 122 — Rotary-Aware Machinability Advisor & Cycle-Time Parity ([`122-rotary-advisor-cycletime.md`](122-rotary-advisor-cycletime.md))
- **Radial Rotary Depth & Preceding-Op Awareness (`chip-cam`):** Compute rotary cut depth radially (`r_top - r_floor`) instead of full diameter (`top - bottom`), account for preceding rotary roughing ops' `stock_to_leave` when evaluating single-depth rotary finishing passes, and ensure `MachinabilityFix::SetMaxStepdown` enables `multiple_depths = true`.
- **Rotary Arc & Angular-Rate Cycle-Time Parity (`chip-cl`, `chip-project`):** Incorporate rotary surface arc travel and machine `max_rotary_rate_deg_min` in `ToolpathBuilder::finish()` and `GeneratedToolpath::recompute_stats()` so Operation Tree estimates match `chip-sim`'s Simulation Timeline.

### Milestone 123 — Off-Axis Rotary Simulation Diagnostics, Part-Window Metrology, & Phase 32 Verification ([`123-rotary-part-metrology.md`](123-rotary-part-metrology.md))
- **Off-Axis Polar Limitation Diagnostic (`chip-stock`, `chip-sim`):** Detect non-star-shaped / off-axis rotary target solids with centerline voids and emit an actionable warning recommending **Tri-Dexel (`3D Volumetric`)** simulation when polar `CylindricalStock` cannot capture under-axis gaps.
- **Part-Window vs. Holding-Stub Metrology & Release Gate (`chip-stock`, `chip-sim`, `chip-cli`, `chip-gui`, `chip-bdd`, `specs/`):** Scope rotary surface-deviation metrics (`RMS`, `MaxExcess`, `In-Tol %`) to the target part's axial bounds while reporting unmachined chuck holding-stub volume separately; add programmatic eccentric-crankshaft Tri-Dexel + 3-driver BDD tests and synchronize `specs/05-operations.md`, `specs/06-simulation.md`, and `specs/10-roadmap.md`.
