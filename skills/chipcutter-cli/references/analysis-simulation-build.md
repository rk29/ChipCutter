# Metrology, Reach, Physics Advisor, Generation, Simulation, & G-Code Build

Covers: `measure`, `reach`, `advisor` (`check`, `fix`), `generate`, `validate`, `simulate`, `build`, and `mcp`.

---

## 1. Exact `f64` B-Rep/WCS Metrology, Setup Clearances, & Simulated Stock Caliper (`chipcutter measure`)

Measures exact B-Rep faces, edges, vertices, cylindrical bores, sketch pairs, mesh points, Setup layout/workholding clearances, and stateless post-simulation stock caliper probes on a raw CAD/mesh file or inside a project's Setup WCS.

```bash
# List all measurable B-Rep faces, edges, welded vertices, and grouped coaxial holes in WCS
chipcutter measure <model_or_project> --entities [--setup <sel>] [--units mm|in] [--json]

# Single-entity & pair CAD measurements (faces, bores, edges, vertices, sketch pairs, mesh points)
chipcutter measure <model_or_project> --bore <face_id> [--setup <sel>] [--units mm|in] [--json]
chipcutter measure <model_or_project> --bores <id_a,id_b> [--setup <sel>] [--units mm|in] [--json]
chipcutter measure <model_or_project> --face <face_id> [--setup <sel>] [--units mm|in] [--json]
chipcutter measure <model_or_project> --faces <id_a,id_b> [--setup <sel>] [--units mm|in] [--json]
chipcutter measure <model_or_project> --edge <edge_id> [--setup <sel>] [--units mm|in] [--json]
chipcutter measure <model_or_project> --edges <id_a,id_b> [--setup <sel>] [--units mm|in] [--json]
chipcutter measure <model_or_project> --vertex <vertex_idx> [--setup <sel>] [--units mm|in] [--json]
chipcutter measure <model_or_project> --vertices <idx_a,idx_b> [--setup <sel>] [--units mm|in] [--json]
chipcutter measure <project> --sketch-pair <sketch>:<a,b> [--setup <sel>] [--units mm|in] [--json]
chipcutter measure <model_or_project> --mesh-point <x,y,z> [--setup <sel>] [--units mm|in] [--json]

# Setup layout & workholding clearances (part/pattern/nesting gaps, stock borders, vise/parallels/V-block/dowel seating)
chipcutter measure <project> --setup-clearances [--setup <sel>] [--json]

# Post-simulation stock caliper probes (point, multi-span ray, tabs, groove cross-section, rotary U-zones)
chipcutter measure <project> --simulated-stock --stock-point <x,y,z> [--setup <sel>] [--engine heightmap|tri-dexel] [--resolution standard|fine|ultra] [--json]
chipcutter measure <project> --simulated-stock --stock-ray <ox,oy,oz,dx,dy,dz> [--setup <sel>] [--engine tri-dexel] [--json]
chipcutter measure <project> --simulated-stock --verify-tabs [--setup <sel>] [--json]
chipcutter measure <project> --simulated-stock --groove-section <x0,y0,x1,y1,z_ref> [--setup <sel>] [--json]
chipcutter measure <project> --simulated-stock --rotary-u-zone <u_min,u_max> [--tolerance 0.05] [--setup <sel>] [--json]
```

---

## 2. Cutter Reach & Minimum-Radius Analysis (`chipcutter reach`)

Checks a cutter against a Setup's target CAD/sketch geometry for tight internal corners (`R_part < R_tool`), blocked slots/holes, depth exceeding flute length (LOC), and depth exceeding stickout.

```bash
chipcutter reach <project_or_chipz> [--setup <sel>] [--tool <id|T#|name> | --op <id|name>] [--json]
```

Key JSON fields: `min_internal_radius_mm`, `has_sharp_internal_corners`, `max_feature_depth_mm`, `crimson_count` (critical), `amber_count` (warning), `tight_corner_count`, `narrow_slot_count`, `flute_exceeded_count`, `stickout_exceeded_count`, `has_critical_issues`, `face_issues`, `edge_issues`.

---

## 3. Cutting-Physics Machinability Advisor (`chipcutter advisor`)

Evaluates spindle power & load %, Material Removal Rate (MRR), cantilever tool deflection & bending safety factor, minimum chip thickness (rubbing), chip-weld risk, and helical plunge/ramp hazards against the project's workpiece material and active machine.

### `advisor check`
```bash
chipcutter advisor check <project_or_chipz> \
  [--machine <id|path>] [--setup <sel>] [--op <id|name>] [--strict] [--json]
```
- Pass `--strict` to exit `1` if any `Critical` finding is present.

### `advisor fix`
Applies recommended `MachinabilityFix` actions (converging across up to 4 fix-and-reanalyze passes) and writes the updated `.chip.toml`.

```bash
chipcutter advisor fix <project_or_chipz> \
  [--machine <id|path>] [--setup <sel>] [--op <id|name>] \
  [--all] [-o <output.chip.toml>] [--json]
```
- Without `--all`, applies fixes for `Critical` findings only (`--op` and `--setup` act strictly as scope filters). Pass `--all` to also apply `Warning`/`Info` fixes.
- When input is a `.chipz` archive, `-o <out.chip.toml>` is required.

---

## 4. Parallel DAG Toolpath Generation (`chipcutter generate`)

Generates all enabled operations in parallel (automatically resolving transitive carryover setups and upstream Rest Machining operations) and optionally exports a structured JSON CL-data bundle (`--emit-cl`).

```bash
chipcutter generate <project_or_chipz> \
  [--setup <sel>] [--op <id|name>] [--emit-cl <bundle.cl.json>] [--json]
```

- Pass the emitted `<bundle.cl.json>` to `chipcutter simulate --cl-bundle <bundle.cl.json>` to simulate pre-generated CL-data without regenerating.

---

## 5. Project & Physics Validation (`chipcutter validate`)

Validates STEP/mesh SHA-256 hashes, tools, Setups, WCS, selections, Z-height hierarchy (`Clearance >= Retract >= Feed >= Top >= Bottom`), machine travel/spindle/feed limits, and optional toolpath generation + physics checks.

```bash
chipcutter validate <project_or_chipz> \
  [--generate] [--machine <id|path>] [--physics] [--strict-physics] [--json]
```

- `--strict-physics` implies `--physics` and exits `1` on any `Critical` machinability finding.
- Always run `validate --generate --physics --strict-physics --json` before simulation and posting.

---

## 6. Headless Stock Simulation & Metrology (`chipcutter simulate`)

Runs physical stock-removal simulation and 6-rule safety verification (rapid-into-stock crash, non-cutting shank/holder crash, target part gouge, flute-length overload, rotary/chuck collision, and fixture collision) plus volumetric & surface-deviation error metrology.

```bash
chipcutter simulate <project_or_chipz> [OPTIONS]
```

| Flag | Default | Description |
|---|---|---|
| `--setup <sel>` | all matching | Filter to a single Setup (ID, name, or 0-based index). |
| `--engine <kind>` | `heightmap` | `heightmap` (fast 2.5D Z-dexel) or `tri-dexel` (true 3D volumetric). |
| `--backend <kind>` | `auto` | Compute backend: `auto` (GPU w/ CPU fallback), `gpu`, or `cpu`. |
| `--resolution <tier>` | `standard` | `standard`, `fine`, or `ultra`. |
| `--tolerance <mm>` | `0.05` | Surface deviation pass band (`±tolerance`) for `error_report`. |
| `--gouge-tol <mm>` | `0.05` | Target-part gouge verification tolerance. |
| `--all-setups` | `false` | Simulate all Setups sequentially with volumetric stock carryover & emit `cumulative_error_report`. |
| `--verify-tabs` | `false` | Verify uncut holding-tab bridge Z material remains at every tab marker (fails exit code if any tab is severed or 0 tabs exist). |
| `--probe-ray <ox,oy,oz,dx,dy,dz>` | — | Repeatable WCS ray probe reporting solid stock entry/exit spans. |
| `--initial-stock-from-part` | `false` | Initialize `TriDexel` stock from the target part solid (for pre-machined deburr/undercut verification). |
| `--cl-bundle <path>` | — | Simulate a pre-generated JSON CL-data bundle from `generate --emit-cl`. |
| `--rotary-u-zone <u_min,u_max>` | — | Repeatable cylindrical rotary U-interval for zone surface-quality metrology. |
| `--export-stock-stl <path.stl>` | — | Export the final simulated stock mesh as binary `.stl`. |
| `--smooth-preview` | `false` | Extract raw vs. smoothed display meshes and assert volume metrology invariance. |
| `--surface-finish` | `false` | Evaluate per-vertex effective cutting speed (`Vc_eff`), rubbing/dwell/spike percentages, and theoretical surface cusp/finish roughness (`surface_finish_report`). |
| `--benchmark` | `false` | Print per-stage timing & segment throughput breakdown. |
| `--json` | `false` | Emit structured `ProjectSimReportJson` to stdout. |
| `--report <path.json>` | — | Write structured `ProjectSimReportJson` to disk. |

### Engine Selection Decision Tree
- **Standard 2.5D / 3-axis top-down milling:** `--engine heightmap` (fastest).
- **Undercuts (`slot-undercut`, `dovetail`, `undercut-3d`, `deburr-3d`), tilted stock (`Setup.stock_transform`), off-axis 4th-axis, or multi-setup carryover (`--all-setups`):** `--engine tri-dexel`.
- **Cylindrical 4th-axis rotary jobs:** automatically uses cylindrical stock simulation unless `--engine tri-dexel` is requested.

---

## 6b. Standalone External G-Code Backplot & Verification (`chipcutter verify-gcode`)

Parses standalone external G-code (`.nc`, `.ngc`, `.tap`, `.gcode`, `.cnc`) without requiring a `.chip.toml` project and executes 6-rule volumetric stock verification (`tri-dexel` default) with exact 1-based G-code line provenance.

```bash
chipcutter verify-gcode <file> [OPTIONS]
```

| Flag | Default | Description |
|---|---|---|
| `--tool <T#=SPEC>` | — | Repeatable per-tool geometry override (e.g. `T1=flat:6:flute=18:stickout=28`, `T2=tapered-ball:1:taper=5:shank=3.175`, `T3=chamfer:3.175:angle=20:tip=0.1`). |
| `--tool-library <path>` | — | Optional `.tools.toml` or Fusion 360 `.json`/`.tools` library for `T#` resolution. |
| `--stock-box <X,Y,Z>` | — | Explicit XY-centered box stock in mm (mutually exclusive with other `--stock-*` flags). |
| `--stock-bounds <MINX,MINY,MINZ,MAXX,MAXY,MAXZ>` | — | Explicit WCS box bounds in mm. |
| `--stock-cyl <DIA,LEN>` | — | Explicit cylindrical bar stock `DIA,LEN[,AXIS]` in mm. |
| `--stock-auto` | `true` | Auto-fit stock from header comments or cutting-move bounds. |
| `--target <model>` | — | Optional reference 3D target CAD/mesh model (`.step`/`.stp`/`.stl`/`.obj`/`.3mf`) for Rule 2 target gouge checks. |
| `--machine <id\|path>` | — | Optional machine definition ID or `.machine.toml` path for envelope, spindle RPM, and feed checks. |
| `--engine <kind>` | `tri-dexel` | Volumetric simulation engine (`tri-dexel` or `heightmap`). |
| `--backend <kind>` | `auto` | Compute backend (`auto`, `gpu`, or `cpu`). |
| `--resolution <tier>` | `standard` | Simulation resolution (`standard`, `fine`, or `ultra`). |
| `--gouge-tol <mm>` | `0.05` | Target-part gouge tolerance in mm. |
| `--rapid-tol <mm>` | `0.05` | Rapid-into-stock crash tolerance in mm. |
| `--arc-ijk <mode>` | `incremental` | Default IJK arc center mode (`incremental` or `absolute`). |
| `--units-fallback <unit>` | `mm` | Fallback units when `G20`/`G21` is omitted (`mm` or `in`). |
| `--export-stock-stl <path.stl>` | — | Export final simulated stock mesh as binary `.stl`. |
| `--strict` | `false` | Exit non-zero on any parse, fallback-tool, machine, or simulation warning. |
| `--json` | `false` | Emit deterministic JSON backplot report to stdout. |
| `--report <path.json>` | — | Write deterministic JSON backplot report to disk. |

---

## 7. Verified G-Code Build (`chipcutter build`)

Validates the project, generates all toolpaths in parallel, runs mandatory pre-post physical simulation (automatically upgrading to `TriDexel` when carryover, undercuts, or relieved-neck cutters are present), and emits verified G-code files plus `<output_dir>/build_summary.json`.

```bash
chipcutter build <project_or_chipz> \
  [-o <output_dir>] [--setup <id|name>] [--post <profile_id|path.post.toml>] [--backend auto|gpu|cpu] [--allow-warnings]
```

- Default `-o, --output-dir` is `out`; default `--backend` is `auto` (GPU with deterministic CPU fallback, matching `simulate` and `verify-gcode`).
- Critical crashes, target gouges, or fixture collisions **always** block G-code posting (even with `--allow-warnings`).
- `--allow-warnings` permits non-critical simulation warnings (e.g. minor advisory warnings) while keeping critical safety gates enforced.

---

## 8. Standalone Headless MCP Server (`chipcutter mcp`)

Starts ChipCutter's pure-Rust Model Context Protocol (`2025-03-26` / `2024-11-05`) JSON-RPC 2.0 server over `stdio` or Streamable HTTP (`127.0.0.1:7842/mcp` by default), exposing 48 CAM tools, 7 static resources, 2 resource templates, and 4 guided machinist prompts.

```bash
# Default read-only stdio MCP server (all diagnostics stay on stderr)
chipcutter mcp [--project <job.chip.toml|.chipz>] [--config-dir <dir>]

# Opt-in read-write stdio MCP server
chipcutter mcp --allow-write --project <job.chip.toml>

# Localhost Streamable HTTP server (default 127.0.0.1:7842/mcp, read-only by default)
chipcutter mcp --transport http [--host 127.0.0.1] [--port 7842] [--token <secret>] [--allow-write]

# Network-bound Streamable HTTP server (non-loopback --host REQUIRES a non-empty --token or CHIPCUTTER_MCP_TOKEN)
chipcutter mcp --transport http --host 0.0.0.0 --port 7842 --token <secret> [--allow-write]
```

| Flag | Default | Description |
|---|---|---|
| `--transport <mode>` | `stdio` | `stdio` (newline-delimited JSON-RPC) or `http` (Streamable HTTP `POST /mcp`, `DELETE /mcp`, `GET /health`). |
| `--host <addr>` | `127.0.0.1` | Bind IP address for `--transport http`. Any non-loopback IP strictly requires `--token` (or `CHIPCUTTER_MCP_TOKEN`). |
| `--port <u16>` | `7842` | TCP port for `--transport http` (`0` selects an ephemeral OS-assigned port). |
| `--project <path>` | — | Optional `.chip.toml` or `.chipz` bundle preloaded into the session. |
| `--config-dir <dir>` | `CHIPCUTTER_CONFIG_DIR` | Isolated user configuration root for custom tools, machines, and posts. |
| `--token <string>` | `CHIPCUTTER_MCP_TOKEN` | Optional bearer token for loopback HTTP; mandatory for any non-loopback `--host`. |
| `--allow-write` | `false` | Opt-in flag enabling mutating and file-writing MCP tools (standalone `chipcutter mcp` defaults to read-only when omitted). |
