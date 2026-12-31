# Tools, Cutting Presets, Materials, Machines, & Post-Processors

Covers: `tools` (`list`, `inspect`, `add`, `edit`, `duplicate`, `remove`, `prune-unused`, `sync-from-machine`, `preset add|delete`, `add-preset`, `import-fusion`, `calc`, `match-preset`, `materials`), `machines` (`list`, `inspect`, `clone`, `edit`, `delete`, `export`, `import`), `posts` (`list`, `inspect`, `clone`, `edit`, `delete`, `export`, `import`), and `list-posts`.

> **Config Isolation Rule:** Pass `--config-dir <tmp>` or export `CHIPCUTTER_CONFIG_DIR=<tmp>` before modifying global tools, custom machines, or custom posts so `~/.config/chipcutter` is never modified unexpectedly.

---

## 1. Built-In Workpiece Material Catalog (`chipcutter tools materials`)

Run `chipcutter tools materials [--json]` to query physics constants (`u_s`, `K_c`, `h_min`, `Vc` range, preferred coolant, chip-weld risk). All 13 built-in material IDs:

| Category | Built-In Material IDs |
|---|---|
| **Aluminum** | `aluminum-6061-t6`, `aluminum-6063-t5`, `aluminum-7075-t6` |
| **Non-Ferrous Metal** | `brass-c360` |
| **Engineering Plastic** | `acetal-delrin`, `acrylic-pmma`, `hdpe-plastic`, `machinable-wax` |
| **Wood & Sheet Goods** | `hardwood-plywood`, `mdf` |
| **Composite / PCB** | `g10-carbon-fiber`, `epoxy-tooling-board` |
| **Steel** | `mild-steel-1018` |

> **`Auto (Derived)` (`__auto_material__`) Workflow:** When a tool has no authored preset for the project's material, passing `--preset auto` (or `__auto_material__`) on `op add` / `op edit` dynamically derives safe RPM, chipload, feed, `ap`, `ae`, and coolant from the project's material + active machine RPM ceiling. You can also persist derived presets onto a tool with `tools preset add --derive`.

---

## 2. Tool Library Management (`chipcutter tools`)

Omit `--project` to operate on the unified global tool library (`<config_dir>/default.tools.toml`); pass `--project <file.chip.toml>` to operate on embedded project tools. Tools can be referenced by ID, tool number (`1` or `T1`), or display name.

### Inspect & List
```bash
chipcutter tools list [--project <proj> | --machine <id|path>] [--preferred-only] [--config-dir <dir>] [--json]

# Inspect full cutter geometry, derived profile dimensions, holder steps, and axial R(dZ)/Dia(dZ) probes
chipcutter tools inspect <tool_id_or_project> [--tool <id|T#|name>] [--at-z <dz_mm>...] \
  [--project <proj> | --machine <id|path>] [--config-dir <dir>] [--json]
```
- Pass one or more `--at-z <dz_mm>` flags (`dZ >= 0` above cutter tip) to evaluate `R(dZ)`, `Dia(dZ)`, and axial `ProfileZone` (`tip`, `flute`, `taper`, `neck`, `shank`, `holder`) in `profile.probes`. Negative `dZ` values fail with `negative-axial-height`.

### Add, Edit, Duplicate, Remove, Prune, & Sync
```bash
chipcutter tools add [--project <proj>] [--config-dir <dir>] \
  --type <kind> --diameter <mm> --flutes <n> [OPTIONS] [-o <out>] [--json]

chipcutter tools edit <tool> [--project <proj>] [--config-dir <dir>] \
  [--name <str>] [--number <n>] [--vendor <str>] [--product-id <str>] \
  [--spindle cw|ccw] [--coolant disabled|flood|mist|air-blast] \
  [--diameter <mm>] [--flutes <n>] [--flute-length <mm>] [--overall-length <mm>] \
  [--shank-diameter <mm>] [--stickout <mm>] [--corner-radius <mm>] \
  [--tip-diameter <mm>] [--included-angle <deg>] [--taper-angle <deg>] \
  [--tool-json <json|@file>] [-o <out>] [--json]

chipcutter tools duplicate <tool> [--new-id <id>] [--name <str>] [--number <n>] \
  [--project <proj>] [--config-dir <dir>] [-o <out>] [--json]

chipcutter tools remove <tool> [--force] [--project <proj>] [--config-dir <dir>] [-o <out>] [--json]
chipcutter tools prune-unused --project <proj> [-o <out>] [--json]
chipcutter tools sync-from-machine --project <proj> [--machine <id|path>] [--config-dir <dir>] [--prune-unused] [-o <out>] [--json]
```

**All 11 Cutter Geometries (`--type`) & Specialized Flags:**

| `--type` | Specialized Geometry Flags |
|---|---|
| `flat` | `--diameter`, `--flutes`, `--flute-length`, `--overall-length`, `--shank-diameter`, `--stickout` |
| `bull-nose` | `+ --corner-radius` |
| `ball` | Standard endmill flags (`corner_radius = diameter / 2`) |
| `tapered-ball` | `+ --tip-diameter`, `--taper-angle` (per-side half-angle in `(0, 45)` deg), `--shank-diameter` |
| `chamfer` | `+ --tip-diameter`, `--included-angle` |
| `drill` | `+ --point-angle` |
| `face-mill` | `+ --outside-diameter`, `--corner-radius` |
| `thread-mill` | `+ --neck-diameter`, `--neck-length`, `--pitch`, `--teeth-count`, `--thread-angle` |
| `lollipop` | `+ --neck-diameter`, `--neck-length` |
| `slot-mill` | `+ --neck-diameter`, `--neck-length`, `--cutting-thickness`, `--corner-radius` |
| `dovetail` | `+ --neck-diameter`, `--neck-length`, `--side-angle`, `--cutting-height`, `--corner-radius` |

Also supports `--id`, `--number`, `--name`, `--vendor`, `--product-id`, `--units mm|in`, `--spindle cw|ccw`, `--coolant disabled|flood|mist|air-blast`, and `--tool-json <json|@file>`.

### Cutting Presets (`preset add`, `preset delete`, `add-preset`, `match-preset`)
`tools add-preset` is a shorthand alias for `tools preset add`.

```bash
chipcutter tools preset add [--project <proj>] [--config-dir <dir>] \
  --tool <tool_sel> [--id <preset_id>] [--name <str>] \
  [--material <label>] [--material-id <builtin_id>] [--derive] [--machine <id|path>] \
  [--sfm <m_min> | --rpm <rpm>] [--chipload <mm_tooth> | --feed <mm_min>] \
  [--stepdown <mm>] [--stepover <mm>] [--optimal-load <mm>] \
  [--coolant disabled|flood|mist|air-blast] [-o <out>] [--json]

chipcutter tools add-preset --project <proj> --tool T1 --material-id aluminum-6061-t6 --derive --json

chipcutter tools preset delete [--project <proj>] [--config-dir <dir>] \
  --tool <tool_sel> --preset <preset_id|name> [-o <out>] [--json]

chipcutter tools match-preset [--project <proj> | --machine <id|path>] [--config-dir <dir>] \
  --tool <tool_sel> --material <mat_id> [--derive-if-mismatch] [--json]
```

### Coupled Speeds/Feeds Calculator & Fusion 360 Import
```bash
# Coupled Vc/RPM/fz/Vf + optional radial chip-thinning compensation (`--ae`)
chipcutter tools calc --diameter <mm> --flutes <n> \
  [--sfm <m_min> | --rpm <rpm>] [--chipload <mm_tooth> | --feed <mm_min>] \
  [--ae <mm>] [--max-thinning-mult 2.5] [--json]

# Convert a Fusion 360 `.json` or `.tools` (ZIP) library to native `.tools.toml`
chipcutter tools import-fusion <input.json|tools> -o <output.tools.toml> [--name <str>]
```

---

## 3. Machine Definitions (`chipcutter machines`)

Built-in read-only machine IDs: `generic`, `milo-1.5`, `milo-2.0`, `voron-cascade`, `carvera`, `carvera-air`, `carvera-z1` (alias `makera-z1`). Attempting `edit` or `delete` on a built-in ID fails with `BuiltInReadOnly`; always `clone` first.

```bash
chipcutter machines list [--config-dir <dir>] [--json]
chipcutter machines inspect [<id> | --file <path.machine.toml>] [--config-dir <dir>] [--json]
chipcutter machines clone <source_id|path> <new_id> [--name <str>] [--config-dir <dir>] [--json]

chipcutter machines edit [<custom_id> | --file <path.machine.toml>] [--from-file <path.machine.toml>] \
  [--save-file <dest.machine.toml>] \
  [--name <str>] [--manufacturer <str>] [--description <str>] \
  [--travel-x <mm>] [--travel-y <mm>] [--travel-z <mm>] \
  [--min-rpm <rpm>] [--max-rpm <rpm>] [--power-watts <W>] \
  [--default-post <post_id> | --default-post-file <path.post.toml>] \
  [--default-post-4axis <post_id> | --default-post-4axis-file <path.post.toml>] \
  [--preamble <line>... | --clear-preamble] [--postamble <line>... | --clear-postamble] \
  [--on-preamble-divergence keep|overwrite|error] \
  [--max-rapid-xy <mm_min>] [--max-rapid-z <mm_min>] \
  [--max-cut-xy <mm_min>] [--max-cut-z <mm_min>] [--accel <mm_s2>] \
  [--config-dir <dir>] [--json]

chipcutter machines delete <custom_id> [--config-dir <dir>] [--json]
chipcutter machines export <id|path> -o <dest.machine.toml> [--config-dir <dir>] [--json]
chipcutter machines import <src.machine.toml> [--id <custom_id>] [--config-dir <dir>] [--json]
```

---

## 4. Post-Processor Profiles (`chipcutter posts` & `list-posts`)

Built-in read-only post profile IDs:
- **`grbl`** — GRBL 1.1 / FluidNC (`.nc`, split files by tool)
- **`grblhal_atc`** — grblHAL / FluidNC ATC (`.nc`, single file `T# M6`)
- **`carvera`** — Makera Carvera / Carvera Air / Z1 (`.nc`, single file `T# M6`, `G28`/`M2` postamble, no `G53 Z0` retract)
- **`carvera_4axis`** — Makera Carvera / Carvera Air / Z1 4-Axis XYZA / `G93` (`.nc`, `G28`/`M2` postamble, no `G53 Z0` retract)
- **`grblhal_4axis`** — grblHAL / FluidNC 4-Axis XYZA / `G93` (`.nc`)
- **`grbl_rotary_wrap`** — GRBL 3-Axis Rotary Wrap Y-Swapped (`.nc`)
- **`linuxcnc`** — LinuxCNC RS274NGC (`.ngc`, single file `T# M6` + `G43`)
- **`linuxcnc_4axis`** — LinuxCNC 4-Axis XYZA / `G93` (`.ngc`)

```bash
chipcutter list-posts                                   # Backward-compatible flat listing alias
chipcutter posts list [--config-dir <dir>] [--json]
chipcutter posts inspect [<id> | --file <path.post.toml>] [--config-dir <dir>] [--json]
chipcutter posts clone <source_id|path> <new_id> [--name <str>] [--config-dir <dir>] [--json]

chipcutter posts edit [<custom_id> | --file <path.post.toml>] [--from-file <path.post.toml>] \
  [--save-file <dest.post.toml>] \
  [--name <str>] [--description <str>] [--extension <nc|ngc|gcode>] [--units mm|in] \
  [--coord-decimals <n>] [--feed-decimals <n>] \
  [--comment-style parentheses|semicolon] \
  [--arc-mode incremental_ijk|absolute_ijk|radius] \
  [--tool-change-mode m6|split_files_by_tool|ignore_if_single_tool] \
  [--expand-drill-cycles true|false] \
  [--rapid-rate <mm_min>] [--accel <mm_s2>] [--tool-change-time <sec>] \
  [--max-line-length <n>] [--config-dir <dir>] [--json]

chipcutter posts delete <custom_id> [--config-dir <dir>] [--json]
chipcutter posts export <id|path> -o <dest.post.toml> [--config-dir <dir>] [--json]
chipcutter posts import <src.post.toml> [--config-dir <dir>] [--json]
```
