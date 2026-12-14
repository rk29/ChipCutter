# ChipCutter Development & Build Environment Guide

This document describes the workspace layout, toolchain, native libraries, and setup steps required to build, test, and run **ChipCutter** (`chip-gui` and `chip-cli`) from source across Linux, macOS, Windows, and headless CI containers.

---

## 1. Requirements Overview

### Rust Toolchain
- **Rust `1.85+` stable** (ChipCutter uses **Rust Edition 2024** and Cargo workspace resolver `"2"`).
- **`rustfmt`** & **`clippy`**: Enforced across all crates (`unsafe_code = "deny"`, `clippy::unwrap_used = "deny"`, and `clippy::expect_used = "deny"` across workspace crates, `-D warnings` in CI).
- **`cargo-deny`**: Enforces security advisory checks and ChipCutter's permissive/weak-copyleft dependency policy (`MIT`, `MIT-0`, `Apache-2.0`, `BSD-2-Clause`, `BSD-3-Clause`, `MPL-2.0`, `BSL-1.0`, `ISC`, `Zlib`, `CC0-1.0`, `0BSD`, `Unicode-3.0`, plus `OFL-1.1` / `Ubuntu-font-1.0` bundled font exceptions) defined in [`deny.toml`](deny.toml).

### Self-Contained CAD, Vector, Typography, & CAM Kernels
ChipCutter's geometry stack—STEP B-Rep kernel (`monstertruck-*`), arc-preserving 2D offsetter & booleans (`cavalier_contours`), segment Voronoi medial-axis builder (`boostvoronoi`), DXF/SVG vector importers & biarc fitter (`dxf`, `usvg`, `kurbo`), and TrueType/OpenType outline engine (`skrifa`)—builds directly via Cargo without external CMake, Ninja, OpenCASCADE, CGAL, or FreeType system installations.

### Native Graphics, Windowing, & System Dependencies
Only the `chip-gui` desktop shell (`eframe` / `winit` / `wgpu` / `rfd`) requires platform windowing and GPU libraries:

| Dependency Category | Purpose in ChipCutter | Linux | macOS | Windows |
|---|---|---|---|---|
| **C Linker, `pkg-config`, & Debugger** | Linking Rust binaries, querying native library flags, & debugging (`rust-gdb`) | `build-essential`, `pkg-config`, `gdb` | Xcode Command Line Tools (`lldb`) | MSVC Build Tools |
| **Windowing & Input** | Creating desktop windows, cursor icons, HiDPI, keyboard layouts (`eframe`/`winit`) | `libx11-dev`, `libxcb1-dev`, `libxcursor-dev`, `libxi-dev`, `libxrandr-dev`, `libxkbcommon-dev`, `libxkbcommon-x11-dev`, `libwayland-dev` | Built into Cocoa / AppKit | Built into Win32 |
| **GPU Rendering (`wgpu 30`)** | 4x MSAA 3D CAD B-Rep, 2D Sketch, & instanced toolpath viewport | `libvulkan-dev` + Vulkan ICD driver | Built into Metal | Built into DirectX 12 / Vulkan |
| **Native File Dialogs (`rfd`)** | Opening/saving `.chip.toml`, `.chipz`, `.step`, `.dxf`, `.svg`, `.ttf`/`.otf`, `.tools.toml`, & `.nc`/`.ngc` files | `libgtk-3-dev` (or XDG Desktop Portal) | Built into AppKit | Built into Common Item Dialog |
| **Headless GPU Testing *(Optional / CI)*** | Running offscreen `wgpu` tests & GUI screenshots without a physical GPU/monitor | `mesa-vulkan-drivers` (**Lavapipe** software Vulkan) + `xvfb` | Not needed on desktop | WARP DX12 software adapter |

---

## 2. Platform Setup Instructions

### Ubuntu (24.04 LTS / 26.04 LTS) & Debian (12+)
```bash
# 1. Install compiler toolchain, X11/Wayland/Vulkan headers, GTK3 file-dialog headers,
#    and Mesa Lavapipe + Xvfb for headless GPU testing
sudo apt-get update && sudo apt-get install -y --no-install-recommends \
  ca-certificates curl git build-essential gdb pkg-config libssl-dev \
  libx11-dev libxcb1-dev libxcursor-dev libxi-dev libxrandr-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libvulkan-dev libgtk-3-dev \
  mesa-vulkan-drivers xvfb

# 2. Install Rust stable toolchain via rustup with rustfmt and clippy
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | \
  sh -s -- -y --profile default --component rustfmt,clippy
. "$HOME/.cargo/env"

# 3. Install cargo-deny for license and advisory verification
cargo install --locked cargo-deny
```

### Fedora (40+) / RHEL-compatible
```bash
sudo dnf install -y \
  curl git gcc gcc-c++ make pkgconf-pkg-config openssl-devel \
  libX11-devel libxcb-devel libXcursor-devel libXi-devel libXrandr-devel \
  libxkbcommon-devel libxkbcommon-x11-devel wayland-devel \
  vulkan-loader-devel mesa-vulkan-drivers gtk3-devel xorg-x11-server-Xvfb

curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | \
  sh -s -- -y --profile default --component rustfmt,clippy
. "$HOME/.cargo/env"

cargo install --locked cargo-deny
```

### Arch Linux
```bash
sudo pacman -S --needed \
  base-devel git curl pkgconf openssl \
  libx11 libxcb libxcursor libxi libxrandr libxkbcommon wayland \
  vulkan-icd-loader vulkan-swrast gtk3 xorg-server-xvfb

curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | \
  sh -s -- -y --profile default --component rustfmt,clippy
. "$HOME/.cargo/env"

cargo install --locked cargo-deny
```

### macOS (Apple Silicon & Intel)
macOS includes AppKit and **Metal** out of the box—no X11, Wayland, or Vulkan packages are required:
```bash
# 1. Install Xcode Command Line Tools
xcode-select --install

# 2. Install Rust stable toolchain + components
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | \
  sh -s -- -y --profile default --component rustfmt,clippy
. "$HOME/.cargo/env"

# 3. Install cargo-deny
cargo install --locked cargo-deny
```

### Windows 10 / 11
1. Install **Visual Studio Build Tools 2022+** (select workload **Desktop development with C++**, which provides `link.exe` and the Windows 10/11 SDK for DirectX 12).
2. Download and run [`rustup-init.exe`](https://rustup.rs) using the default `x86_64-pc-windows-msvc` target, then ensure components and `cargo-deny` are installed in PowerShell:
   ```powershell
   rustup component add rustfmt clippy
   cargo install --locked cargo-deny
   ```

---

## 3. Verifying Your Environment & Common Workflows

From `/workspace/ChipCutter` (or your cloned `ChipCutter` repository root):

```bash
# Verify toolchain versions
rustc --version
cargo --version
cargo deny --version

# Check advisories, bans, sources, and permissive license compliance across the dependency graph
cargo deny check

# Check formatting and strict Clippy lints
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings

# Run all unit, STEP/DXF/SVG/typography, heightmap oracle, golden G-code, and offscreen GPU render tests
WGPU_BACKEND=vulkan cargo test --workspace

# Run the multi-driver BDD parity suite (enforcing 0 Not Yet Supported across in-process, cli, gui, and mcp)
WGPU_BACKEND=vulkan cargo run --release -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported

# Run a single BDD driver directly (in-process, cli, gui, or mcp):
CHIP_BDD_DRIVER=mcp WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd

# Run the headless CLI (no window server or GPU required):
#   STEP & 2D DXF/SVG inspection, validation, heightmap simulation, G-code build, & .chipz bundling
cargo run -p chip-cli -- generate-sample-step /tmp/torture.step --cam-torture --project-out /tmp/torture.chip.toml
cargo run -p chip-cli -- inspect /tmp/torture.step
cargo run -p chip-cli -- validate --generate /tmp/torture.chip.toml
cargo run -p chip-cli -- simulate /tmp/torture.chip.toml --resolution fine --report /tmp/sim_report.json
cargo run -p chip-cli -- build /tmp/torture.chip.toml -o /tmp/gcode_out --post linuxcnc
cargo run -p chip-cli -- bundle pack /tmp/torture.chip.toml -o /tmp/torture.chipz
cargo run -p chip-cli -- build /tmp/torture.chipz -o /tmp/from_bundle --post grbl

# Launch the interactive desktop CAM application (Welcome Overlay on bare launch, or built-in demos)
cargo run -p chip-gui
cargo run -p chip-gui -- --demo-torture
cargo run -p chip-gui -- --demo-pure-2d
cargo run -p chip-gui -- --demo-nameplate
cargo run -p chip-gui -- --demo-vcarve
cargo run -p chip-gui -- --theme light
```

### Running GUI / Viewport Checks in Headless Linux Environments (CI / Containers)
When no physical monitor or `DISPLAY` is attached on Linux, Mesa's `mesa-vulkan-drivers` package supplies **Lavapipe** (a CPU-based Vulkan 1.3 implementation) and `xvfb-run` supplies a virtual X11 display:

```bash
# Offscreen wgpu unit tests work directly without X11:
WGPU_BACKEND=vulkan cargo test -p chip-gui

# Full eframe window launch + automated screenshot self-test under Xvfb
# (`WAYLAND_DISPLAY= WINIT_UNIX_BACKEND=x11` ensures winit stays inside Xvfb even on a Wayland host):
WAYLAND_DISPLAY= WINIT_UNIX_BACKEND=x11 WGPU_BACKEND=vulkan xvfb-run -a cargo run -p chip-gui -- --self-test-screenshot /tmp/preview.png
WAYLAND_DISPLAY= WINIT_UNIX_BACKEND=x11 WGPU_BACKEND=vulkan xvfb-run -a cargo run -p chip-gui -- --welcome --self-test-screenshot /tmp/welcome_preview.png
WAYLAND_DISPLAY= WINIT_UNIX_BACKEND=x11 WGPU_BACKEND=vulkan xvfb-run -a cargo run -p chip-gui -- --demo-vcarve --theme light --self-test-screenshot /tmp/vcarve_light.png
```

### Behavior-Test-Only Line & Branch Coverage
ChipCutter measures line and branch code coverage **strictly from its Gherkin behavior test suite** (`chip-bdd` via `bdd-report` with `cfg(test) = false`) across all **4 backends** (`in-process`, `cli`, `gui`, and `mcp`, with `WGPU_BACKEND=vulkan`) using LLVM source-based instrumentation and `llvm-profdata merge -sparse` so combined coverage never double-counts code hit by multiple backends, persisted in `docs/bdd-coverage.json` (`schema_version = 2` N-backend format preserving `v0.43.0`'s 3-backend baseline monotonically in `history`).

- **Prerequisite:** Install the sysroot-matched `llvm-tools` component so `scripts/bdd_coverage.py` invokes the exact LLVM version bundled with `rustc` (never mix system `apt` LLVM binaries):
  ```bash
  rustup component add llvm-tools
  ```
- **Isolated Profile & Target Cache:** Builds use the dedicated `[profile.bdd-coverage]` profile in `Cargo.toml` (`opt-level = 1`, `lto = false`, `strip = "none"`, `debug = true`, `debug-assertions = false`) inside an isolated target directory (`target/bdd-coverage` by default, overridable via `--target-dir` or `$BDD_COVERAGE_TARGET_DIR`) so standard developer target caches remain untouched.

```bash
# Collect 4-backend line & branch coverage (in-process, cli, gui, mcp), mathematically verify
# zero double-counting & weighted inclusion-exclusion, print a summary, and update docs/bdd-coverage.json:
python3 scripts/bdd_coverage.py --update-ledger --print-summary

# Reuse a shared instrumented target cache across worktrees:
python3 scripts/bdd_coverage.py --target-dir /workspace/cargo-target-cache/bdd-coverage --update-ledger --print-summary

# Generate an optional HTML line/branch drill-down report for local inspection:
python3 scripts/bdd_coverage.py --html-dir /tmp/chipcutter-bdd-cov-html --print-summary

# Use nightly natively (without RUSTC_BOOTSTRAP=1) if desired:
python3 scripts/bdd_coverage.py --toolchain nightly --print-summary

# Verify committed schema_version = 2 ledger & non-double-counting invariants offline (no LLVM required):
python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json
python3 scripts/update_progression.py --check-coverage-ledger
```

---

## 4. Workspace Layout (21 Crates)

See [**`ARCHITECTURE.md`**](ARCHITECTURE.md) and [**`specs/01-architecture.md`**](specs/01-architecture.md) for the end-to-end CAM data pipeline, layered crate dependency DAG, concurrency model, and 3D `wgpu` viewport render passes.

All core geometry, CAM, simulation, post-processing, G-code parsing, project persistence, and MCP crates are strictly **UI-agnostic** (`#![deny(unsafe_code)]`, `clippy::unwrap_used = "deny"`, `clippy::expect_used = "deny"`):

| Path | Description |
|---|---|
| [`crates/chip-math`](crates/chip-math) | Canonical `f64` millimeter types, `RigidFrame3` WCS math, `ArcPolyline2D`, and machinist unit/expression evaluator |
| [`crates/chip-mesh-io`](crates/chip-mesh-io) | UI-agnostic binary/ASCII STL, Wavefront OBJ, and zip-slip-hardened 3MF triangle-mesh codecs |
| [`crates/chip-bvh`](crates/chip-bvh) | Pure flat-array binary SAH BVH (`FlatBvhNode`/`GpuTriangle`), `TriMesh3D`, and `SegmentBvh` spatial queries |
| [`crates/chip-geom2d`](crates/chip-geom2d) | Pure exact 2D arc-polyline offsetting, `RegionSet2D` booleans/sweeps, Voronoi medial axis, and triangulation |
| [`crates/chip-tools`](crates/chip-tools) | 10 cutter geometries, `AnalyticCutterEnvelope`, thread tables, 13 built-in materials, SFM/chipload math, `PresetStore`, and Fusion 360 importer |
| [`crates/chip-machines`](crates/chip-machines) | `MachineDefinition` specs, 7 read-only built-in CNC machines, and upgrade-safe user machine storage |
| [`crates/chip-cl`](crates/chip-cl) | Typed Cutter Location IR (`ClEvent`, `GeneratedToolpath`, `ToolpathBuilder`, `WorkOffsetSlot`, `RotaryUnwindMode`) |
| [`crates/chip-fixtures`](crates/chip-fixtures) | Synthetic STEP/STL/OBJ/3MF/DXF/SVG sample & test geometry generators and `builtin://sample/...` URI resolver |
| [`crates/chip-cad`](crates/chip-cad) | `CadKernel` trait, `monstertruck` multi-body STEP assembly (`NAUO`) & mesh loaders, `CadDocument::compose`, BVH picking, topology graph, and `GeometricSignature` reload |
| [`crates/chip-sketch`](crates/chip-sketch) | DXF & SVG importers, gap-healing planarizer, parametric 2D sketch primitives, and TrueType (`skrifa`) + Hershey CAM typography |
| [`crates/chip-stock`](crates/chip-stock) | Volumetric stock kernels (`HeightfieldStock`, signed-winding `TriDexelStock`, `CylindricalStock`), optional `wgpu` compute (`gpu-compute`), and metrology |
| [`crates/chip-cam`](crates/chip-cam) | Setups, `SetupPartPlacement`, WCS, 3D workholding fixtures, cutting physics & Machinability Advisor, reach analysis, and all 18 machining strategies |
| [`crates/chip-sim`](crates/chip-sim) | Simulation driver, trapezoidal motion timeline, surface-finish heatmap post-pass, and 6-rule crash/gouge/fixture verifier with part & G-code line provenance |
| [`crates/chip-post`](crates/chip-post) | Typed `ClEvent` consumer, modal state machine, rotary G93/G94/unwind math, and 8 built-in + custom `.post.toml` G-code emitters |
| [`crates/chip-gcode`](crates/chip-gcode) | Pure-Rust RS274NGC/GRBL/LinuxCNC/Fanuc/Haas standalone G-code backplot parser → canonical `chip-cl` segments with 1-based line provenance |
| [`crates/chip-project`](crates/chip-project) | Deterministic `.chip.toml` (`schema_version = 1 / 2 / 3`), `.chipz` portable bundles, multi-part Setup composition, standalone `backplot` orchestrator, wizards, DAG `JobDispatcher`, and Undo/Redo |
| [`crates/chip-demos`](crates/chip-demos) | `SampleCatalog` registry and all 34 built-in tutorial & sample project builders |
| [`crates/chip-mcp`](crates/chip-mcp) | UI-agnostic MCP `2025-03-26` JSON-RPC 2.0 core (`stdio` & hardened Streamable HTTP) and 49-tool CAM catalog |
| [`crates/chip-cli`](crates/chip-cli) | `chipcutter` headless CLI binary (26 subcommands incl. `verify-gcode` & `mcp`), `clap` docgen parity, and golden snapshot suite |
| [`crates/chip-gui`](crates/chip-gui) | `eframe` + `egui_tiles` + `wgpu` 4x MSAA 3D/2D desktop CAM & standalone G-code backplot application (+9 live GUI MCP tools) |
| [`crates/chip-bdd`](crates/chip-bdd) | Internal 4-driver Gherkin BDD harness (`InProcess`, `CLI`, `GUI`, `MCP`) and `bdd-report` parity & step-stats CLI (`publish = false`) |
| [`machines/`](machines) | 7 built-in TOML CNC machine definitions (`generic`, `milo-1.5`, `milo-2.0`, `voron-cascade`, `carvera`, `carvera-air`, `carvera-z1`) |
| [`posts/`](posts) | 8 built-in TOML post-processor profiles (`grbl`, `grblhal_atc`, `carvera`, `carvera_4axis`, `linuxcnc`, `linuxcnc_4axis`, `grblhal_4axis`, `grbl_rotary_wrap`) |
| [`skills/`](skills) | Full-parity `chipcutter-cli` Agent Skill and tutorial authoring contributor skill |
| [`behavior/`](behavior) | Gherkin `.feature` specifications, personas, and `RULES.md` (96 feature files, 292 Active scenarios) |
| [`specs/`](specs) | Authoritative subsystem architecture & algorithm specifications (`00-overview.md` – `13-mcp-automation.md`, incl. concise `10-roadmap.md` phase index) |
| [`plans/`](plans) | Per-phase directories (`pXXX-<short-name>/000-overview.md` and `NNN-<short-name>.md` milestone plans; see [`PLANNING.md`](PLANNING.md)) |
| [`BACKLOG.md`](BACKLOG.md) | Standalone unscheduled future-phase backlog |

---

## 5. Troubleshooting
- **`pkg-config` could not find `wayland-client` / `xkbcommon` / `gtk+-3.0`:** Double-check that the `-dev` (Debian/Ubuntu) or `-devel` (Fedora) packages from Section 2 are installed. Notice that building *only* the headless CLI (`cargo build -p chip-cli`) skips all GUI/windowing crates completely.
- **`wgpu` fails to find a suitable GPU adapter in a VM or container:** Install `mesa-vulkan-drivers` (Ubuntu/Debian) or `vulkan-swrast` (Arch) and export `WGPU_BACKEND=vulkan` so `wgpu` selects the Lavapipe software Vulkan adapter.
