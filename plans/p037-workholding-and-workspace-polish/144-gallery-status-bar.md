# Milestone 144 Implementation Plan — Sample Projects Gallery Visual Redesign & Persistent Bottom Status Bar with Clickable MCP Toggle

## Goal

Deliver Backlog items **7.1** (*Sample Projects Gallery Visual Redesign*) and **7.4** (*Persistent Bottom Status Bar with Clickable MCP Toggle*) in `chip-gui`—embedding compact, lazy-decoded `320×198` JPEG thumbnails inside a polished fixed-aspect Sample Projects Gallery card grid (`~350–500 KB` total binary footprint vs. `6.5 MB` raw PNGs) and docking a compact single-line status bar at the bottom of the desktop workspace exposing active job progress/cancel, project dirty/saved state, active setup/WCS/units/sim-backend summary, and a clickable **MCP Server** toggle pill that honors the mandatory non-loopback bearer-token security gate.

---

## Scope & Ownership

- **Crates & Files:**
  - Root workspace:
    - `Cargo.toml` — enable `"jpeg"` feature on existing workspace dependency `image = { version = "0.25", default-features = false, features = ["png", "jpeg"] }` (pulls pure-Rust `zune-jpeg`, licensed `MIT OR Apache-2.0 OR Zlib`, verified clean by `cargo deny check`)
  - `chip-gui`:
    - `crates/chip-gui/examples/generate_sample_thumbs.rs` *(NEW)* — pure-Rust deterministic thumbnail generator downscaling every `docs/images/samples/<slug>/thumb.png` into compact **`320×198` baseline JPEG** (`quality ~84`, `~10–15 KB` each) under `crates/chip-gui/assets/sample_thumbs/<slug>.jpg`
    - `crates/chip-gui/assets/sample_thumbs/<slug>.jpg` *(NEW — 33 compact JPEGs matching `SAMPLE_CATALOG`)*
    - `crates/chip-gui/src/panels/sample_thumbs.rs` *(NEW)* — static `include_bytes!` registry keyed by `SampleProjectId` + lazy per-card `egui::TextureHandle` cache (`SampleThumbCache`) decoding JPEG bytes via `image::load_from_memory_with_format(..., ImageFormat::Jpeg)` on first visible render with zero startup cost and zero per-frame re-allocation
    - `crates/chip-gui/src/panels/welcome_gallery.rs` — redesign `show_sample_gallery_modal` with a responsive fixed-aspect (`320:198`) visual card grid (embedded crisp preview thumbnail, subtle theme-aware card frame & hover accent, category badge, concise title + 2-line clipped summary, format/strategy tags, 1-click `"Load"` action), preserving `ModalShell` `resizable(true)`, `ScrollArea::vertical().auto_shrink([false, false])`, search bar, category filter pills, 0-match empty state (`"Clear Filter"`), and `<= 1.0 px` 30-frame stability in Studio Dark & Daylight Light
    - `crates/chip-gui/src/app/status_bar.rs` *(NEW)* — single-line docked `egui::Panel::bottom("chipcutter_status_bar")` drawn strictly **before** `egui::CentralPanel` in `eframe::App::ui` (`crates/chip-gui/src/app/mod.rs`):
      - Active background job progress bar + inline `Cancel` button (Generate / Simulate / Post / Load) or idle `"Ready"` readout
      - Project dirty / saved status pill (`Unsaved` vs `Saved`)
      - Active Setup + WCS slot (`G54`–`G59.3`), display units (`mm` / `in`), and simulation engine/backend (`Heightmap` / `Tri-Dexel` / `Cylindrical` + `GPU` / `CPU`) summary
      - Clickable **MCP Server** toggle pill (`MCP: Off` | `MCP: 127.0.0.1:7843` | `MCP: LAN :7843 [Auth]` | `MCP: Error`) that validates `HttpServerConfig` before starting and opens `SettingsSection::McpServer` if network mode lacks a bearer token
    - `crates/chip-gui/src/app/mod.rs` — wire `SampleThumbCache` into modal state and call `self.draw_bottom_status_bar(ui)` right before `egui::CentralPanel::default()` inside `eframe::App::ui`
    - `crates/chip-gui/tests/docs_samples_parity.rs` — add automated parity test verifying all `33` `SAMPLE_CATALOG` cards have valid `320×198` embedded JPEGs under `crates/chip-gui/assets/sample_thumbs/<slug>.jpg` matching `docs/images/samples/<slug>/thumb.png` and total embedded size stays compact (`<= 750 KB`)
  - `chip-bdd` & `behavior/`:
    - `crates/chip-bdd/src/driver/` & `crates/chip-bdd/src/steps/` — wire `InProcess` and `GUI` bindings (`Not Applicable` on `CLI`) for the Sample Projects Gallery and Bottom Status Bar automation toggle scenarios
    - `behavior/gui/workspace_polish_and_status_bar.feature` — remove `@ignore` from the remaining 3 scenarios once passing across `InProcess` and `GUI`
- **New Dependencies:** Existing workspace `image` crate gains `"jpeg"` feature (`zune-jpeg`, permissive `MIT OR Apache-2.0 OR Zlib`; verified via `cargo deny check` and `cargo deny --no-default-features --features chip-gui/flatpak-portal check`). Zero GPL/LGPL dependencies.
- **Invariants Preserved:**
  - `ui_hygiene_guards` strictly green (zero exotic Unicode glyphs `☑`/`☐`/`▾`/`▸`/`↳`/`✓`, zero unallowlisted raw `" mm"` suffixes, zero raw `egui::Window::new` outside `ModalShell`, `ThemeTokens` colors only).
  - Zero frame-to-frame resize creep: `<= 1.0 px` outer-rect stability across **30 consecutive headless frames** for both the redesigned Sample Projects Gallery modal and the Bottom Status Bar in Studio Dark and Daylight Light themes.
  - Hard MCP security invariant preserved: clicking the Bottom Status Bar MCP pill NEVER starts a non-loopback listener without a bearer token; instead it redirects straight to `Application Settings -> MCP Server`.
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library crates.
  - Zero edits to existing `.feature` files (Rule 5).

---

## Proposed Changes

### 1. Compact Embedded Sample Thumbnails & Visual Gallery Redesign (`sample_thumbs.rs`, `welcome_gallery.rs`)
- **Thumbnail Asset Pipeline (`generate_sample_thumbs.rs`):**
  - Reads every `docs/images/samples/<slug>/thumb.png` for all 33 `SAMPLE_CATALOG` entries, resizes cleanly via `FilterType::Lanczos3` to exact `320×198`, and encodes deterministic baseline JPEG bytes into `crates/chip-gui/assets/sample_thumbs/<slug>.jpg`.
  - Keeps total binary addition around `~350–500 KB` (more than `13×` smaller than embedding raw PNGs) and requires zero external Python/ImageMagick tooling.
- **Lazy Per-Card Texture Cache (`sample_thumbs.rs`):**
  - `SampleThumbCache::texture_for(&mut self, ctx: &egui::Context, id: SampleProjectId) -> Option<&egui::TextureHandle>` decodes the embedded JPEG once on first visibility, uploads an `egui::ColorImage` with `TextureOptions::LINEAR`, and reuses the `TextureHandle` on subsequent frames (zero per-frame decoding or allocation).
  - Gracefully renders a themed placeholder frame if decode ever fails (zero panics / `unwrap()`).
- **Visual Card Grid Layout (`welcome_gallery.rs`):**
  - Uses explicit column count calculation from `available_width()` (`2` columns on compact widths `< 860 px`, `3` columns on wider modals) with bounded per-card width strictly below `(avail_width - spacing * (cols - 1)) / cols` (avoiding `ui.horizontal_top` + `add_space` creep per `AGENTS.md` §4).
  - Each card (`egui::Frame` styled via `ThemeTokens::panel_bg`, `card_border`, hover accent stroke) stacks:
    1. Top fixed-aspect (`320:198`) thumbnail image filling the card width cleanly with rounded top corners and a subtle corner category pill (`3D`, `2.5D`, `4-Axis`, `Workholding`, `Pure-2D`).
    2. Single-line truncated strong title (`egui::TextWrapMode::Truncate`) + concise 2-line description (`max_height` bounded so all cards in a row stay uniform height).
    3. Bottom footer row with compact format badge (`STEP` / `STL` / `3MF` / `SVG` / `DXF` / `Pure-2D`) + right-aligned `"Open"` primary/secondary action button.
  - Retains top filter bar (`search_input` + category filter pills + count badge) and locked `ScrollArea::vertical().auto_shrink([false, false])` with 0-match empty state (`"Clear Filter"`).

### 2. Persistent Docked Bottom Status Bar with Clickable MCP Toggle (`app/status_bar.rs`)
- **Docking & Visual Density:**
  - Drawn via `egui::Panel::bottom("chipcutter_status_bar").exact_height(24.0)` (or bounded compact height `24–26 px` with `ThemeTokens::panel_bg` fill and top hairline `tok.border_subtle`) strictly **before** `egui::CentralPanel::default()` in `eframe::App::ui` so the `egui_tiles` workspace panes automatically dock cleanly above it without overlap.
  - Plain ASCII labels and `widgets::paint_icon` vector glyphs only (no exotic Unicode glyphs).
- **Four Logical Status Zones (Left → Right):**
  1. **Active Job Progress & Inline Cancel:**
     - Priority order when busy:
       - Toolpath Generation (`self.workers.dispatcher.is_busy()`): compact `ProgressBar` (`completed / total`) + `"Generating..."` + inline small `"Cancel"` button calling `self.cancel_generation_with_log()`.
       - Stock Simulation (`self.sim_panel.is_busy()`): compact `ProgressBar` / activity indicator + `"Simulating..."` + inline `"Cancel"` button calling `self.sim_panel.cancel_in_flight()`.
       - Model / Project Load (`self.workers.loading_in_flight`): compact indicator + `"Loading CAD..."` + inline `"Cancel"` button calling `self.cancel_in_flight_model_loads()`.
       - Post / Batch Export in flight (if active): concise `"Posting..."` indicator.
     - Idle state: subtle `"Ready"` status label.
  2. **Project Dirty / Saved Badge:**
     - Shows `"Unsaved"` (amber `BadgeTone::Warning`) when `self.is_project_dirty()` is `true`, or `"Saved"` (muted/neutral badge, plus project filename stem tooltip) when clean.
  3. **Active Workspace Telemetry Summary:**
     - Compact single-line readout: active Setup name + WCS slot (`G54`..`G59.3`), display units (`mm` or `in`), and simulation engine + compute backend (`Heightmap` / `Tri-Dexel` / `Cylindrical` + `GPU` / `CPU`).
  4. **Clickable `MCP Server` Toggle Pill (Right-Aligned):**
     - Driven directly by `self.mcp_telemetry_snapshot()` and `self.is_mcp_server_running()`:
       - Running loopback: emerald/success pill `"MCP: 127.0.0.1:<port>"` (tooltip: endpoint URL, total calls, click to stop).
       - Running network with auth: emerald/accent pill `"MCP: <host>:<port> [Auth]"` (tooltip: endpoint URL, bearer auth active, click to stop).
       - Error state: coral pill `"MCP: Error"` (tooltip: exact error message, click to open `Settings -> MCP Server`).
       - Stopped: neutral pill `"MCP: Off"` (tooltip: `"Click to start embedded MCP server on <host>:<port>"`).
     - **Click Handler (`ChipCutterApp::toggle_mcp_server_from_status_bar(&mut self, ctx: &egui::Context)`):**
       - If running → `self.stop_embedded_mcp_server(); self.session.prefs.mcp_enabled = false;`.
       - If stopped → constructs `HttpServerConfig` from `self.session.prefs` and calls `cfg.validate()`:
         - `Ok(_)` → sets `self.session.prefs.mcp_enabled = true` and calls `self.apply_mcp_settings_from_prefs(ctx)` (on bind error such as `AddrInUse`, keeps status visible and logs actionable message; clicking error opens `SettingsSection::McpServer`).
         - `Err(_)` (e.g., `mcp_bind_host` is `0.0.0.0` / non-loopback without a bearer token) → leaves server stopped, sets `self.modals.settings.open_section(SettingsSection::McpServer)`, and logs a clear prompt to configure a bearer token before starting network mode.

---

## BDD Scenarios Planned

- **Untags the remaining 3 `@ignore` scenarios in `behavior/gui/workspace_polish_and_status_bar.feature`** (`InProcess`, `GUI`; `Not Applicable` on `CLI`; `3` → `0` Phase 37 `@ignore` scenarios remaining):
  1. `Sample Projects Gallery displays preview thumbnails for every built-in sample while keeping dialog dimensions stable across filters` (`7.1`)
  2. `Clicking the bottom status bar automation control toggles the local automation server cleanly while keeping status bar layout stable` (`7.4`)
  3. `Clicking the bottom status bar automation control in network mode without an access token opens server settings instead of starting unauthenticated` (`7.4`)

---

## Verification Plan

1. **Generate Thumbnails & Verify Parity:**
   - `cargo run --locked -p chip-gui --example generate_sample_thumbs`
   - `cargo test --locked -p chip-gui --test docs_samples_parity`
2. **UI Hygiene & 30-Frame Dark/Light Stability Tests:**
   - `cargo test --locked -p chip-gui --test ui_hygiene_guards`
   - `cargo test --locked -p chip-gui welcome_gallery`
   - `cargo test --locked -p chip-gui status_bar`
3. **License, Lint, & Platform Feature Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
   - `cargo deny check`
   - `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
