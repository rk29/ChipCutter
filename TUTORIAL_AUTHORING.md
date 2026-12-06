# ChipCutter Agentic Tutorial Authoring Guidelines

This guide defines the content standards, CNC machinist pedagogy, agentic tool-use workflow, screenshot capture pipeline, visual self-review checklist, and automated verification gates for authoring or updating ChipCutter tutorials under [`docs/tutorials/`](docs/tutorials/README.md).

It is written for both **human contributors** and **AI coding/CAM agents** (paired with the thin companion skill [`skills/chipcutter-tutorial-author/SKILL.md`](skills/chipcutter-tutorial-author/SKILL.md) and the full-parity CAM skill [`skills/chipcutter-cli/SKILL.md`](skills/chipcutter-cli/SKILL.md)).

> [!IMPORTANT]
> **Non-Negotiable Rule — Verify Everything Against Live Code & Runs:** Never guess GUI menu labels, CLI flags, or simulation metrics from memory. Every UI label must be checked against `crates/chip-gui/src/`, every CLI snippet must execute to exit `0` inside an isolated `CHIPCUTTER_CONFIG_DIR`, every reported metrology figure must come from an actual `chipcutter simulate --report` run, and every captured screenshot PNG must be visually inspected before committing.

---

## Part 1 — Content Structure & CNC Machinist Pedagogy

### 1.1 Uniform 7-Part Tutorial Anatomy

All ChipCutter tutorials (`00`–`33` and future guides) follow a consistent **7-part structure** so machinists can scan any strategy or workflow predictably and reproduce it both interactively in `chip-gui` and headlessly via `chipcutter`:

1. **Back-Link, Title, Goal & Prerequisites (`## 1. Goal & What You'll Learn`)**
   - Begin line 1 with `[<- Back to Tutorials Index](README.md)`.
   - State the concrete real-world machining problem being solved (not just a feature checklist) and list 3–5 specific takeaways.
   - Include a hero screenshot immediately after the goal summary showing the finished simulated part, toolpath, or fixture setup.
   - State machine/material/tool prerequisites and link to any companion [Sample Projects Gallery](docs/samples/README.md) page.
2. **Quick Launch & Starter Assets (`## 2. Prerequisites & Starter Project`)**
   - Provide copy-pasteable launch commands for both the built-in showcase (`chip-gui --sample <slug>`) and/or the minimal starter asset (`chip-gui docs/tutorials/assets/<NN>-<slug>.<ext>` or `chipcutter generate-sample-step ... --empty-project`).
   - Keep starter assets minimal and uncluttered—containing only the geometric features required to practice the target strategy.
3. **Step-by-Step GUI Walkthrough (`## 3. Step-by-Step GUI Walkthrough`)**
   - Use numbered subsections (`### Step 1 — ...`, `### Step 2 — ...`) with exact, verified menu paths, inspector tabs, field labels, and keyboard shortcuts (`Ctrl+G`, `Ctrl+,`, `Ctrl+K`, `Ctrl+Z`, `M`).
   - Format navigation paths consistently: e.g. `Setup Inspector -> [WCS & Post]`, `Setup Inspector -> [Fixtures]`, `Operation Inspector -> [Geometry]`, `Edit -> Settings... (Ctrl+,)`.
   - Embed progressive screenshots directly beneath the steps they illustrate (starter setup -> geometry/parameters -> simulation/verification -> G-code preview).
4. **Key Parameters, Engineering & CNC Safety Takeaways (`## 4. Key Parameters & Engineering Takeaways`)**
   - Provide a scannable Markdown table mapping each key parameter/control to its location, recommended starting value, and **physical machining reason** (chip load, radial/axial engagement, tool stickout `L/D`, clearance hierarchy `Clearance >= Retract >= Feed >= Top >= Bottom`, fixture clearance, or kinematic limitation).
   - Call out real shop-floor hazards explicitly using GitHub alerts (`> [!WARNING]`, `> [!TIP]`) when relevant.
5. **Generate (`Ctrl+G`), 3D Simulation Verification, & Post-Processing (`## 5. Generate (Ctrl+G) & 3D Simulation Verification` / `## 6. Post-Processing`)**
   - Document which simulation engine applies (`Heightmap (Fast)` vs. `Tri-Dexel (Volumetric 3D)` vs. cylindrical rotary) and why.
   - Verify the 6-rule safety verifier (`0 Crashes`, `0 Gouges`, `0 Fixture Collisions`) and, where applicable, report real quantitative metrology (`In-Tol %`, `RMS`, `Part Err Vol`, `Max Gouge`, and part-window vs. holding-stub scoping).
   - Show concrete post-processing output checks across applicable dialects (`grbl` `<= 80`-char lines, `grblhal_atc`, `grblhal_4axis` `G93` + `A`/`B`/`C` words, `linuxcnc` / `linuxcnc_4axis`, `G54`/`G55` work offsets, or `.chipz` bundle export).
6. **Troubleshooting / Common Mistakes (`### Troubleshooting`)**
   - Include 3–5 crisp Q&A items covering real failure modes a machinist is likely to encounter (e.g., Rule 6 `FixtureCollision`, polar heightmap centerline-void warning on eccentric rotary parts, Tri-Dexel auto-promotion on tilted stock, editing project-level vs. per-setup transforms, `NeedsRepick` recovery, or `A` vs. `B` rotary word configuration).
7. **Headless CLI Equivalent & Next Steps (`## 7. Headless CLI Equivalent (chipcutter)` + `## Next Steps`)**
   - Provide a self-contained, runnable Bash workflow using `chipcutter` (with `CHIPCUTTER_CONFIG_DIR` isolation whenever custom tools, machines, or posts are mutated) that reproduces setup/authoring, `validate --physics --strict-physics`, `simulate`, and `build`.
   - End with `## Next Steps` cross-linking 2–3 closely related tutorials and Sample Gallery pages.

See [`27-modular-fixture-plates-dowel-flip.md`](docs/tutorials/27-modular-fixture-plates-dowel-flip.md), [`28-per-setup-orientation-oriented-stock.md`](docs/tutorials/28-per-setup-orientation-oriented-stock.md), [`29-off-axis-rotary-and-rotary-fixtures.md`](docs/tutorials/29-off-axis-rotary-and-rotary-fixtures.md), and [`33-scriptable-cli-project-authoring.md`](docs/tutorials/33-scriptable-cli-project-authoring.md) for current gold-standard examples.

---

### 1.2 Accuracy & Anti-Hallucination Rules

Every tutorial statement must be anchored to verifiable source truth:

| Surface | Authoritative Source to Check | Forbidden Failure Modes |
|---|---|---|
| **GUI menus, tabs, buttons, & field labels** | `crates/chip-gui/src/` (inspect actual strings in `panels/`, `app/`, `widgets/`) | Invented button names, paraphrased tab titles, claiming unimplemented features, or quoting exotic Unicode glyphs (ChipCutter UI uses plain ASCII + procedural icons per [`AGENTS.md`](AGENTS.md) §4). |
| **CLI subcommands, flags, enums, & JSON keys** | [`docs/cli-reference.md`](docs/cli-reference.md) and [`skills/chipcutter-cli/SKILL.md`](skills/chipcutter-cli/SKILL.md) (`references/*.md`) | Deprecated flags, unverified enum spellings, or commands that fail with exit code `2`. |
| **Metrology & simulation numbers** | Actual `chipcutter simulate --report <out.json> --json` and `chipcutter build` output on the exact documented project | Estimated or copy-pasted `In-Tol %`, `RMS`, `Part Err Vol`, `Max Gouge`, or cycle-time numbers. |
| **Architectural scope & specs** | `specs/*.md` and [`AGENTS.md`](AGENTS.md) §3 | Describing out-of-scope features (e.g., live machine USB streaming, in-machine `G38.2` probing execution, or standalone HTML/PDF setup sheets). |
| **Built-in presets & user config** | `chip-machines`, `chip-post`, `chip-tools` | Instructing users to edit read-only built-in machines/posts in place instead of cloning into user config space (`CHIPCUTTER_CONFIG_DIR` / `dirs::config_dir()/chipcutter/`). |

---

### 1.3 Real-World CNC Quality Standards for Tutorial Projects & Samples

Every sample project, starter workflow, or CLI-authored job featured in a tutorial must meet shop-floor machining standards—not merely "generates lines without panicking":

1. **Zero Safety Violations (Hard Gate):**
   - `0 Crashes` (no `G0` rapid-into-stock, no rapid/unramped center-cutting violations, no holder/shank collisions).
   - `0 Gouges` beyond target tolerance.
   - `0 Fixture Collisions` (Rule 6 verified against all enabled vises, parallels, toe clamps, spoilboards, SMW fixture plates/pins/clamps, rotary modules/jaws/tailstocks, and imported fixture models).
   - Zero critical cutting-physics findings under `chipcutter advisor check --strict --json` and `chipcutter validate --generate --physics --strict-physics --json`.
2. **Quantitative Surface & Volumetric Quality:**
   - Verify high `In-Tol %` and low excess material volume on target machined surfaces using `--engine tri-dexel --report`.
   - On rotary or tabbed parts with intentional holding stubs, confirm **part-window metrology** cleanly separates the finished part from the unmachined chuck/tailstock stub.
3. **Hard-Won Shop-Floor Checks (Verify Explicitly When Applicable):**
   - **Full-Circumference & Multi-Face Coverage:** On rotary and indexed `3+1` parts, confirm every intended face/sector is actually machined (e.g., all four cardinal flats `0°/90°/180°/270°`, and fine enough axial/circumferential pitch on `HelicalFlowline` / `Simultaneous 4-Axis` so steep `90°` crank-web cheeks or shoulders are not bridged).
   - **Rotary Inter-Op Unwinds & Jaw Clearances:** Inspect transitions between rotary operations (and between continuous spiral and indexed `3+1` passes) for safe clearance-radius retracts, clean rotary unwinds, and `>= 4 mm` axial tool/collet clearance beyond `Stock Grip Depth` from chuck jaws and tailstock live centers.
   - **Box-Stock Circumscribed Corners & Tilted Blanks:** On square/rectangular bar stock chucked in a 4-jaw rotary, verify multi-depth roughing begins at the circumscribed corner radius (`R = sqrt((W/2)^2 + (H/2)^2)`). On tilted raw stock (`Setup.stock_transform`) or flipped `G54 -> G55` carryover, always verify with volumetric **Tri-Dexel** (never 2.5D heightmap).
   - **Workholding Stability & Pin Clearance:** On fixture plates and flip jigs, verify opposing inward clamp vectors (`u_0 · u_1 < -0.5`), blind dowel bore depth > pin protrusion (`>= 2 mm` clearance), and localized facing windows clear of pins and clamps.
   - **Z-Height Hierarchy:** Confirm every operation explicitly preserves `Clearance >= Retract >= Feed >= Top >= Bottom`.

---

### 1.4 Naming, Numbering, Index Updates, & Markdown Link Discipline

Follow these repository conventions strictly so automated parity tests stay green:

- **Tutorial files:** `docs/tutorials/<NN>-<kebab-slug>.md`, zero-padded and contiguous (`00` through `33`, next is `34`).
- **Non-tutorial contributor docs:** Place repo-level contributor guides at the repository root (such as `TUTORIAL_AUTHORING.md`, `AGENTS.md`, and `DEVELOPMENT.md`) and reference guides directly under `docs/` (such as [`docs/cli-reference.md`](docs/cli-reference.md) and [`docs/mcp-and-agents.md`](docs/mcp-and-agents.md))—**not** directly inside `docs/tutorials/`. [`crates/chip-gui/tests/docs_samples_parity.rs`](crates/chip-gui/tests/docs_samples_parity.rs) scans every `*.md` file directly under `docs/tutorials/` (skipping only `README.md`) and asserts that every file is a contiguously numbered tutorial matching `EXPECTED_TUTORIAL_COUNT`.
- **Starter assets:** `docs/tutorials/assets/<NN>-<slug>.<step|stl|obj|3mf|dxf|svg>`. Every file checked into `docs/tutorials/assets/` **must** be documented in [`docs/tutorials/README.md`](docs/tutorials/README.md) (enforced by `all_tutorial_starter_assets_are_documented_in_tutorials_readme`).
- **Screenshots:** `docs/images/tutorials/<NN>-<slug>/<MM>-<step-name>.png`. Every referenced PNG must exist on disk and begin with a valid PNG signature (enforced by `all_markdown_links_and_images_resolve_on_disk`).
- **Synchronized Index Updates When Adding a New Numbered Tutorial (`NN`):**
  1. [`docs/tutorials/README.md`](docs/tutorials/README.md) — add the new row to the **Tutorial Curriculum** table, add any new starter asset to the **Minimal Tutorial Starter Assets** table, and update the count prose (`00`–`<NN>`).
  2. [`docs/samples/README.md`](docs/samples/README.md) — if adding a new built-in sample, add its thumbnail row, dedicated `docs/samples/<slug>.md` page, and `docs/images/samples/<slug>/{hero,thumb}.png` via [`scripts/capture_sample_gallery.sh`](scripts/capture_sample_gallery.sh).
  3. [`README.md`](README.md) — update tutorial/sample counts and feature links if affected.
  4. [`docs/index.html`](docs/index.html) — update `Read <N> Illustrated Tutorials` (and `Explore <M> Sample Projects` / `View All <M> Samples` if samples changed).
  5. [`crates/chip-gui/tests/docs_samples_parity.rs`](crates/chip-gui/tests/docs_samples_parity.rs) — update `EXPECTED_TUTORIAL_COUNT` and `expected_tutorials` to match the new tutorial count.
- **Markdown Link Discipline:**
  - Always use **relative repository links** (e.g., `../images/tutorials/<NN>-<slug>/01-step.png`, `../cli-reference.md`, `30-global-tool-library-auto-presets.md`).
  - Never use absolute filesystem paths (`/workspace/...`), `file://` URLs, or unverified anchors inside committed Markdown docs.

---

## Part 2 — Agentic Tool Use & Verification Workflow

Execute these five stages in order whenever authoring a new tutorial or overhauling an existing one.

### 2.1 Stage 1 — Author, Validate, & Smoke-Test via `skills/chipcutter-cli/` + `chipcutter`

Load [`skills/chipcutter-cli/SKILL.md`](skills/chipcutter-cli/SKILL.md) (and only the specific `references/*.md` sheets needed for your tutorial's domain) before writing CLI commands.

1. **Isolate Configuration Always:**
   ```bash
   export WORK="$(mktemp -d /tmp/chipcutter_tut_verify.XXXXXX)"
   export CHIPCUTTER_CONFIG_DIR="$WORK/config"
   mkdir -p "$CHIPCUTTER_CONFIG_DIR" "$WORK/job"
   ```
   Never mutate the contributor's or operator's personal `~/.config/chipcutter`.
2. **Inspect, Measure, & Check Reach First:**
   ```bash
   chipcutter inspect "$ASSET" --json
   chipcutter measure "$PROJ" --entities --json
   chipcutter reach "$PROJ" --tool T1 --json
   ```
3. **Run Physics, Validation, Volumetric Simulation, & Build Gates:**
   ```bash
   chipcutter advisor check "$PROJ" --strict --json
   chipcutter validate "$PROJ" --generate --physics --strict-physics --json
   chipcutter simulate "$PROJ" --all-setups --engine tri-dexel \
     --report "$WORK/sim_report.json" --json
   chipcutter build "$PROJ" -o "$WORK/gcode_out"
   ```
   - Confirm exit code `0`, `passed == true`, and `critical_error_count == 0` across every Setup.
   - Record **exact** numbers from `$WORK/sim_report.json` (e.g., `in_tol_pct`, `rms_mm`, `excess_volume_mm3`, `gouge_volume_mm3`, `max_gouge_mm`) before quoting any metrology in tutorial prose.
4. **Smoke-Test Every Documented CLI Block:**
   - Extract and run the tutorial's exact `## 7. Headless CLI Equivalent` Bash commands verbatim inside a clean `$WORK` + `CHIPCUTTER_CONFIG_DIR` sandbox and confirm every command exits `0`.

---

### 2.2 Stage 2 — Interactive Inspection & Camera Framing via MCP (`chip-mcp` & `chip-gui --mcp-port`)

ChipCutter ships two MCP servers sharing the exact same `McpBackend` core (see [`docs/mcp-and-agents.md`](docs/mcp-and-agents.md) for client setup & usage and [`specs/13-mcp-automation.md`](specs/13-mcp-automation.md) for the protocol specification):

| Mode | Launch Command | Security Default | Best Use During Tutorial Authoring |
|---|---|---|---|
| **Standalone Headless MCP** (`chipcutter mcp`) | `chipcutter mcp` (`stdio`) or `chipcutter mcp --transport http --port 7842` | **Read-only (`allow_write = false`)**; loopback `127.0.0.1` only (pass `--allow-write` to mutate; non-loopback `--host` strictly requires `--token` / `CHIPCUTTER_MCP_TOKEN`). | Fast programmatic project inspection (`project_info`, `setup_inspect`, `op_inspect`, `measure`, `reach_analyze`, `advisor_check`, `validate`, `simulate`) and verifying exact `--json` structures. |
| **Embedded Desktop GUI MCP** (`chip-gui --mcp-port`) | `chip-gui --sample <slug> --mcp-port 7843` *(or enable via `Application Settings -> MCP Server`)* | **Disabled by default**; loopback `127.0.0.1:7843/mcp` (any non-loopback `--mcp-host` strictly requires `--mcp-token` / `CHIPCUTTER_MCP_TOKEN`). All document mutations record atomic `Undo` snapshots. | Live interactive framing discovery, toggling visibility layers, focusing inspector tabs, and taking rapid viewport spot-checks before codifying deterministic capture scripts. |

#### Live Desktop GUI MCP Tools (`crates/chip-gui/src/app/mcp_bridge.rs`)

When connected to a running `chip-gui --mcp-port 7843` session, use these 6 GUI extension tools alongside the shared CAM tools:

- **`gui_get_session_state`** — Inspect active project path, dirty flag, active setup/operation/inspector focus, camera pose, visibility toggles, simulation cursor/status, and undo/redo depths.
- **`gui_focus_item`** — Focus a specific tree node & inspector sub-tab (`kind`: `project | setup | operation | op | sketch | model | fixture | keepout | tool`; optional `setup`, `id`, `index`, `tab` where Setup tabs are `wcs | stock | fixtures | rotary | heights` and Operation tabs are `tool | geometry | heights | passes | linking`).
- **`gui_set_camera`** — Switch presets (`view`: `iso | top | bottom | front | back | right | left | setup_top | sketch | fit`, `fit: true`) or test explicit coordinates (`eye_mm`, `target_mm`, `distance_mm`, `orthographic`).
- **`gui_set_visibility`** — Toggle individual 3D overlays (`toolpaths`, `rapids`, `stock`, `fixtures`, `ghost_part`, `sim_stock`, `sim_cutter`, `sim_heatmap`, `reach_heatmap`, `z_planes`, `grid`) without touching unspecified layers.
- **`gui_capture_viewport`** — Render the live 3D viewport offscreen via `wgpu` (`width` clamped `64..=1920`, default `800`; `height` clamped `64..=1080`, default `600`) and return an MCP `image/png` content block immediately for rapid visual inspection.
- **`gui_undo_redo`** — Call `{"action": "undo"}` or `{"action": "redo"}` to revert exploratory tweaks cleanly.

> [!TIP]
> **MCP `gui_capture_viewport` vs. `scripts/capture_tutorial_screenshots.sh`:**
> Use **`gui_capture_viewport`** for **fast iterative framing and geometry/fixture spot-checks** (3D viewport only). Always generate final committed tutorial PNGs via **`scripts/capture_tutorial_screenshots.sh`** (`chip-gui --self-test-screenshot`) so every image is a deterministic, repeatable `1440×900` full-workspace capture (CAM Browser + 3D Viewport + Inspector + Bottom Tabs) reproducible in CI.

---

### 2.3 Stage 3 — Deterministic Headless Screenshot Capture (`scripts/capture_tutorial_screenshots.sh`)

All checked-in tutorial screenshots under `docs/images/tutorials/<NN>-<slug>/` must be reproducible via [`scripts/capture_tutorial_screenshots.sh`](scripts/capture_tutorial_screenshots.sh) (`chip-gui --self-test-screenshot`).

#### Mandatory Linux Headless Xvfb + Vulkan Invocation

Per [`AGENTS.md`](AGENTS.md) §4, whenever running `chip-gui` headlessly under Xvfb on Linux (whether directly or via script), always isolate it from host Wayland and stdin so `winit` renders strictly inside Xvfb with Vulkan Lavapipe and never hangs on `SIGTTOU`:

```bash
WAYLAND_DISPLAY= WINIT_UNIX_BACKEND=x11 WGPU_BACKEND=vulkan \
  timeout --foreground -k 5 180s \
  xvfb-run -a -s "-screen 0 1440x900x24" \
  chip-gui --theme dark --self-test-screenshot /tmp/check.png \
  --sample <slug> --capture-generate --capture-view iso </dev/null
```

Inside [`scripts/capture_tutorial_screenshots.sh`](scripts/capture_tutorial_screenshots.sh), the `capture_shot` helper wraps this exact contract with dynamic free-display probing (`pick_free_x_display`), `1440x900x24` geometry, and `CAPTURE_TIMEOUT_SEC` (default `180s`).

#### Verified `chip-gui` Headless Capture Flags (`crates/chip-gui/src/main.rs` & `capture.rs`)

| Flag | Accepted Values / Purpose |
|---|---|
| `--theme <theme>` | `dark` (default) or `light` (Daylight Light). |
| `--self-test-screenshot <path>` | Render workspace, write full-window PNG, and exit cleanly. |
| `--capture-thumb <path>` | Also save a `480 px`-wide Lanczos3 thumbnail PNG (used by Sample Gallery). |
| `--capture-setup <idx>` | Select 0-indexed Setup before generating and simulating. |
| `--capture-view <view>` | `iso`, `top`, `bottom`, `front`, `back`, `right`, `left`, `setup-top`, `sketch`. |
| `--capture-focus <token>` | `project`, `setup[:idx]:<wcs\|stock\|fixtures\|rotary\|heights>`, `op[:setup]:<idx>:<tool\|geometry\|heights\|passes\|linking>`, `sketch:<idx>`, `model[:idx]`. |
| `--capture-pane <pane>` | Bottom tab: `sim`, `gcode`, `diagnostics`. |
| `--capture-modal <modal>` | `welcome`, `samples`, `tools`, `machines`, `flip-jig`, `soft-jaws`, `shortcuts`, `about`. |
| `--capture-generate` | Auto-run toolpath generation (`Ctrl+G`) and simulation synchronously before capture. |
| `--capture-isolate-op` | Hide other operations' toolpaths so only the focused operation is shown. |
| `--capture-sim-engine <eng>` | `heightmap` or `tri-dexel`. |
| `--capture-sim-backend <be>` | `auto`, `gpu`, or `cpu`. |
| `--capture-sim-resolution <r>` | `standard`, `fine`, or `ultra`. |
| `--capture-sim-stock <bool>` / `--capture-sim-cutter <bool>` | Show or hide simulated machined stock / 3D cutter & holder assembly. |
| `--capture-sim-progress <f64>` / `--capture-sim-after-op <idx>` | Scrub timeline to `[0.0, 1.0]` or exact completion of 0-indexed operation. |
| `--capture-sim-heatmap` | Enable signed stock-vs-target Error Heatmap coloring. |
| `--capture-post <profile>` | Override post profile for G-Code Preview (`grbl`, `grblhal_atc`, `linuxcnc`, `linuxcnc_4axis`, `grblhal_4axis`, `grbl_rotary_wrap`). |
| `--capture-fixtures <bool>` / `--capture-ghost-part <bool>` | Toggle translucent 3D workholding fixtures / ghost-part comparison overlay. |
| `--capture-z-planes <bool>` / `--capture-27pt-dots <bool>` | Toggle Z-height reference planes / 27-point WCS origin dots. |
| `--capture-reach-heatmap` / `--capture-measure-demo` | Enable 3D Reach/Min-R heatmap or snap exact-`f64` demo measurement. |
| `--capture-expand-machinability` / `--capture-apply-safe-fixes` | Expand Operation Inspector `Machinability & Safety` card / apply safe fixes before capture. |

#### Wiring a New Tutorial into `scripts/capture_tutorial_screenshots.sh`

1. Add a self-contained `capture_<NN>_<slug>()` function generating any temporary `.chip.toml` inside `$TMP_PROJ_DIR` (using `CHIPCUTTER_CONFIG_DIR="$TMP_PROJ_DIR/..."` if custom config is created, as in `capture_33_cli_authoring`).
2. Add `<NN>-<slug>) capture_<NN>_<slug> ;;` to the `if [[ -n "$TUTORIAL" ]]` dispatch table.
3. Add `capture_<NN>_<slug>` to the appropriate `--milestone <M>` branch **and** the `all)` branch.
4. Capture and verify:
   ```bash
   ./scripts/capture_tutorial_screenshots.sh --tutorial <NN>-<slug> --theme dark
   # Spot-check Daylight Light legibility (into a temporary copy or review before restoring dark shots):
   ./scripts/capture_tutorial_screenshots.sh --tutorial <NN>-<slug> --theme light
   ```

---

### 2.4 Stage 4 — Mandatory Visual Self-Review Checklist

**Never commit uninspected screenshots.** Open and visually examine **every captured PNG** using your multimodal image-reading tool and check all 8 criteria:

- [ ] **Dark & Daylight Light Legibility:** High-contrast text, legible borders, crisp toolpath colors, and clear fixture silhouettes in Dark theme (plus Daylight Light spot-check on any newly documented UI panel/modal).
- [ ] **Zero Overlap, Clipping, or Tofu Glyphs:** No clipped modal edges, no overflowing Inspector tables or overlapping labels, and zero missing-glyph tofu boxes.
- [ ] **Readable HUD & Metrics Badges:** Simulation status chip, Error Heatmap color scale, quantitative metrology (`RMS`, `In-Tol %`, `Part Err Vol`), and WCS datum callouts are crisp and unobstructed.
- [ ] **Clear 3D Subject & Fixture Framing:** The workpiece, active toolpath, and modeled workholding fixture fill the 3D viewport clearly—not tiny, not cropped off-screen, and not hidden behind unselected geometry.
- [ ] **Green Safety Status (`Verified Crash-Free`):** Simulation and Diagnostics shots display `0 Crashes` / `0 Gouges` / `0 Fixture Collisions` unless the step intentionally demonstrates a warning/error state (e.g., `NeedsRepick` or pre-fix physics overload).
- [ ] **Exact Prose-to-Screenshot Parity:** The focused Setup, Operation, Inspector sub-tab, cutter, and numeric parameter values visible in the PNG match the accompanying walkthrough text verbatim.
- [ ] **Logical Visual Progression:** Shots progress cleanly from starter asset/setup -> strategy/geometry configuration -> machined stock/error heatmap -> verified G-code preview.
- [ ] **Valid Non-Blank Render:** Every PNG is a crisp, full `1440×900` frame (no black/white blank Lavapipe frame or stalled loading spinner).

If any shot fails a check, adjust the `--capture-*` flags (or camera/visibility via GUI MCP first), re-capture, and re-inspect until every image passes.

---

### 2.5 Stage 5 — Automated Verification Gate (Before Committing)

Run these verification checks before staging and committing:

```bash
# 1. Docs, tutorials, starter assets, links, PNGs, CLI reference, & site parity (mandatory)
cargo test --locked -p chip-gui --test docs_samples_parity

# 2. Sample projects & checked-in tutorial asset E2E crash/gouge verification
#    (mandatory whenever any sample project or docs/tutorials/assets/* file is added/changed)
WGPU_BACKEND=vulkan cargo test --locked -p chip-project --test samples_coverage_e2e

# 3. Confirm zero unintended behavioral spec edits (behavior/RULES.md Rule 5)
git diff -- behavior/
```

When committing:
- Stage **explicit file paths** (never `git add -A`, respecting untracked local files under `torture/`).
- End the commit message with a blank line + `Co-Authored-By:` trailer per [`AGENTS.md`](AGENTS.md) §1.
- Do **not** `git push` or cut a release unless explicitly asked.

---

## Part 3 — Skill Packaging Analysis (Dedicated Skill vs. Extending `skills/chipcutter-cli/`)

ChipCutter already ships [`skills/chipcutter-cli/SKILL.md`](skills/chipcutter-cli/SKILL.md) (M137), which gives AI agents 100% parity over the `chipcutter` CLI. How should **tutorial authoring** be packaged for AI agents?

### Architectural Options Compared

| Dimension | Option 1: Thin Composable Dedicated Skill (`skills/chipcutter-tutorial-author/SKILL.md`) *(Recommended)* | Option 2: Reference Sheet Inside `skills/chipcutter-cli/` (`references/tutorial-authoring.md`) | Option 3: Repo-Only Doc (`TUTORIAL_AUTHORING.md`, No Skill) |
|---|---|---|---|
| **Target Audience Separation** | **Clean.** `chipcutter-cli` stays 100% focused on **CNC end users** machining real parts; `chipcutter-tutorial-author` serves **ChipCutter contributors** writing docs & screenshots. | **Conflated.** Mixes contributor-only repo rules (`docs_samples_parity.rs`, `capture_tutorial_screenshots.sh`, Jekyll `docs/index.html`) into the end-user CAM skill. | **Clean**, because nothing is added to `skills/chipcutter-cli/`. |
| **Automatic Agent Discovery & Routing** | **High.** Agents automatically activate `chipcutter-tutorial-author` when asked to write, update, or verify a tutorial, then compose `chipcutter-cli` on demand. | **Noisy.** Broadening `chipcutter-cli`'s description to mention tutorial writing risks false activations or diluted routing for normal CAM jobs. | **Low.** Contributors must manually remember to reference `TUTORIAL_AUTHORING.md` in every prompt; easy to forget visual review or parity checks. |
| **Context Window Efficiency** | **High.** Frontmatter + compact workflow (`<= 180` lines) delegates CLI flags to `skills/chipcutter-cli/` and deep standards to `TUTORIAL_AUTHORING.md` with zero duplication. | **Medium.** Adds an 8th reference sheet and extra routing row loaded on every everyday CAM session. | **High** when unused, but requires loading the entire guide manually every time. |
| **Test & Maintenance Coupling** | **Low.** `crates/chip-cli/tests/cli_skill_parity.rs` remains cleanly scoped to CLI command parity (`EXPECTED_REFERENCE_SHEETS` untouched). | **Coupled.** Requires modifying `cli_skill_parity.rs` (`EXPECTED_REFERENCE_SHEETS`) for non-CLI doc authoring rules. | **Minimal.** No skill file to maintain, at the cost of no skill trigger. |
| **Installation Ergonomics** | End users install only `skills/chipcutter-cli`; contributors symlink both `skills/chipcutter-cli` and `skills/chipcutter-tutorial-author` (or check into `.agents/skills/`). | Single symlink, but ships contributor internals to end users. | Zero install, manual prompting only. |

### Recommendation

Adopt **Option 1 — Thin Composable Dedicated Skill + Deep Repo Guide**:

1. Keep **`TUTORIAL_AUTHORING.md`** (this document) as the single, rich, human- and agent-readable specification for tutorial pedagogy, CNC quality gates, screenshot capture flags, and parity rules.
2. Ship **[`skills/chipcutter-tutorial-author/SKILL.md`](skills/chipcutter-tutorial-author/SKILL.md)** as a thin (`<= 180` lines), zero-duplication companion skill that:
   - Activates cleanly when a contributor asks an agent to draft, update, audit, or capture screenshots for a ChipCutter tutorial.
   - Explicitly **delegates all CAM/CLI authoring, physics validation, and simulation mechanics** to [`skills/chipcutter-cli/SKILL.md`](skills/chipcutter-cli/SKILL.md).
   - Enforces the tutorial-specific lifecycle: anti-hallucination verification -> GUI MCP spot-checks -> deterministic `scripts/capture_tutorial_screenshots.sh` capture -> mandatory visual PNG self-review -> `docs_samples_parity` + CLI smoke-test gates.
3. Leave **`skills/chipcutter-cli/`** untouched and laser-focused on end-user CNC CAM automation.
