# ChipCutter Architecture

The living specification documents under [`specs/`](specs/) are the single source of truth for ChipCutter's architecture and subsystem design. To avoid duplication and documentation drift, architectural details are maintained directly in those specs:

- **System Architecture & Layered Crate Design:** [`specs/01-architecture.md`](specs/01-architecture.md) — architectural principles, Cargo workspace layout & feature flags, layered crate architecture & dependency rule, end-to-end data pipeline, units/precision/expression engine, DAG threading & caching, and licensing.
- **3D / 2D `wgpu` Viewport & UI Shell:** [`specs/08-ui-viewport.md`](specs/08-ui-viewport.md) — `eframe` + `egui_tiles` + `wgpu` rendering stages, HUDs, modals, Undo/Redo, and preferences.

## Specification Index

| Specification | Scope |
|---|---|
| [`specs/00-overview.md`](specs/00-overview.md) | Vision, product scope, and non-goals |
| [`specs/01-architecture.md`](specs/01-architecture.md) | 21-crate workspace layout (incl. `chip-gcode`), layered crate dependencies, data pipeline, units, threading, and licensing |
| [`specs/02-cad-selection.md`](specs/02-cad-selection.md) | `CadKernel` trait, multi-body STEP assemblies & `CadDocument::compose`, mesh loaders, unified 3D/2D selection, and scoped reload |
| [`specs/03-setups-wcs.md`](specs/03-setups-wcs.md) | Multi-setup & pure-2D jobs, `SetupPartPlacement` multi-part placement, WCS orientation/origin, stock, rotary axes, and workholding |
| [`specs/04-tool-library.md`](specs/04-tool-library.md) | Cutter geometries, analytic envelopes, cutting presets, machines, and Fusion 360 import |
| [`specs/05-operations.md`](specs/05-operations.md) | `Dirty`/`Clean` lifecycle, 2.5D/3D/undercut/deburr/rotary strategies, cutting boundaries, and keep-outs |
| [`specs/06-simulation.md`](specs/06-simulation.md) | Heightfield, Tri-Dexel (signed winding-number multi-body targets), and Cylindrical stock kernels (CPU/GPU), standalone G-code backplot, timeline, metrology, and 6-rule verifier |
| [`specs/07-post-processor.md`](specs/07-post-processor.md) | Typed `ClEvent` IR, `.post.toml` profiles, ATC vs. split-by-tool, controller dialects, and `chip-gcode` round-trip backplot parser boundary |
| [`specs/08-ui-viewport.md`](specs/08-ui-viewport.md) | Desktop UI shell, theme tokens, 3D/2D viewport render stages, 3D part transform gizmo, isolated G-code backplot mode, inspectors, and modals |
| [`specs/09-persistence-cli.md`](specs/09-persistence-cli.md) | `.chip.toml` & `.chipz` formats (incl. multi-model persistence), headless `chipcutter` CLI (`26` subcommands incl. `verify-gcode`), and test suites |
| [`specs/10-roadmap.md`](specs/10-roadmap.md) | Concise phase index linking to per-phase overviews/plans in [`plans/`](plans/) and unscheduled ideas in [`BACKLOG.md`](BACKLOG.md) |
| [`specs/11-sketches-vectors.md`](specs/11-sketches-vectors.md) | 2D Sketch Layers, parametric shapes, DXF/SVG import, and TrueType/Hershey typography |
| [`specs/12-behavior-testing.md`](specs/12-behavior-testing.md) | 3-driver Gherkin BDD harness (`chip-bdd`), scenario authoring, and behavioral test governance |
| [`specs/13-mcp-automation.md`](specs/13-mcp-automation.md) | Website CLI reference parity, `chipcutter-cli` Agent Skill, and standalone + embedded GUI MCP servers |

For contributor build setup, planning conventions, and architectural invariants, see [`DEVELOPMENT.md`](DEVELOPMENT.md), [`PLANNING.md`](PLANNING.md), [`BACKLOG.md`](BACKLOG.md), and [`AGENTS.md`](AGENTS.md).
