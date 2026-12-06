---
name: chipcutter-tutorial-author
description: Author, update, visually verify, and validate illustrated ChipCutter CNC tutorials under docs/tutorials/ using the chipcutter CLI, embedded GUI MCP viewport tools, headless Vulkan screenshot captures, and docs_samples_parity checks.
---

# ChipCutter Tutorial Authoring Skill

Thin, composable contributor skill for drafting or updating illustrated ChipCutter tutorials (`docs/tutorials/<NN>-<slug>.md`).

- **Authoritative Full Guidelines:** Read [TUTORIAL_AUTHORING.md](../../TUTORIAL_AUTHORING.md) for the complete 7-part pedagogy, CNC quality standards, capture flag table, and index synchronization rules.
- **Delegated CAM & CLI Mechanics:** Delegate all `chipcutter` project authoring, workholding, strategy flags, physics advisor checks, simulation, and `--json` parsing to [skills/chipcutter-cli/SKILL.md](../chipcutter-cli/SKILL.md) (never duplicate CLI flag references here).
- **MCP Reference:** See [docs/mcp-and-agents.md](../../docs/mcp-and-agents.md) (client setup & usage) and [specs/13-mcp-automation.md](../../specs/13-mcp-automation.md) for standalone `chipcutter mcp` and embedded `chip-gui --mcp-port` protocols.

---

## Non-Negotiable Accuracy & Safety Guardrails

1. **Zero Hallucinated Labels or Flags:** Verify every GUI menu path, tab title, and field name against `crates/chip-gui/src/`, and every CLI subcommand/flag against [docs/cli-reference.md](../../docs/cli-reference.md) or [skills/chipcutter-cli/SKILL.md](../chipcutter-cli/SKILL.md).
2. **Real Metrology Only:** Every reported `In-Tol %`, `RMS`, `Part Err Vol`, `Max Gouge`, or cycle time MUST come from an actual `chipcutter simulate --report` / `build` run on the documented project.
3. **Shop-Floor CNC Quality Gate:** Every tutorial sample/workflow must pass `0 Crashes`, `0 Gouges`, `0 Fixture Collisions` (Rule 6), and `validate --generate --physics --strict-physics --json`. Explicitly check full-circumference/multi-face coverage, rotary inter-op unwinds, chuck jaw clearances (`>= 4 mm` past grip depth), and Tri-Dexel verification on tilted stock, undercuts, or off-axis rotary jobs.
4. **Isolated Config Always:** Run all CLI authoring and snippet smoke tests with `CHIPCUTTER_CONFIG_DIR="$TMP_DIR/config"` so personal `~/.config/chipcutter` presets are never touched.
5. **No Blind Screenshots:** Visually open and inspect **every** captured PNG before committing.

---

## 6-Step Agentic Tutorial Workflow

### 1. Ground Truth & Scope Check
- Inspect [docs/tutorials/README.md](../../docs/tutorials/README.md) for the next contiguous `<NN>-<slug>` number and starter asset conventions.
- Check exact GUI strings in `crates/chip-gui/src/` and CLI flags in [docs/cli-reference.md](../../docs/cli-reference.md).
- Respect [crates/chip-gui/tests/docs_samples_parity.rs](../../crates/chip-gui/tests/docs_samples_parity.rs): every `*.md` directly inside `docs/tutorials/` (except `README.md`) MUST be a contiguously numbered tutorial indexed in `docs/tutorials/README.md`.

### 2. Author & Verify the CAM Workflow (`skills/chipcutter-cli/`)
- Follow [skills/chipcutter-cli/SKILL.md](../chipcutter-cli/SKILL.md) inside an isolated `CHIPCUTTER_CONFIG_DIR`.
- Gate the project before writing prose:
  ```bash
  chipcutter advisor check "$PROJ" --strict --json
  chipcutter validate "$PROJ" --generate --physics --strict-physics --json
  chipcutter simulate "$PROJ" --all-setups --engine tri-dexel --report "$TMP/sim.json" --json
  chipcutter build "$PROJ" -o "$TMP/gcode"
  ```
- Confirm `passed == true`, `critical_error_count == 0`, and capture exact metrology values from `$TMP/sim.json`.

### 3. Draft the 7-Part Tutorial Markdown
Structure `docs/tutorials/<NN>-<slug>.md` with:
1. `[<- Back to Tutorials Index](README.md)` + **Goal & What You'll Learn** + hero screenshot.
2. **Prerequisites & Starter Project** (`chip-gui --sample <slug>` / minimal starter asset).
3. **Step-by-Step GUI Walkthrough** with verified menu/tab/field paths and progressive screenshots.
4. **Key Parameters & Engineering Takeaways** (table tying values to real CNC physics & safety).
5. **Generate (`Ctrl+G`), 3D Simulation Verification, & Post-Processing** (engine choice, 6-rule safety, metrology, GRBL/LinuxCNC checks).
6. **Troubleshooting / Common Mistakes** (3–5 concrete shop-floor Q&As).
7. **Headless CLI Equivalent (`chipcutter`)** (copy-pasteable, isolated, smoke-tested to exit `0`) + **Next Steps** cross-links.

### 4. Frame with GUI MCP & Capture Deterministic Screenshots
- **Fast visual framing & spot-checks (optional interactive loop):** Connect to `chip-gui --sample <slug> --mcp-port 7843` (loopback `127.0.0.1:7843/mcp`, disabled by default) and use `gui_focus_item`, `gui_set_camera`, `gui_set_visibility`, and `gui_capture_viewport` (plus `gui_undo_redo`) to dial in clean camera angles and overlays.
- **Final checked-in screenshots (mandatory):** Add a `capture_<NN>_<slug>()` function to [scripts/capture_tutorial_screenshots.sh](../../scripts/capture_tutorial_screenshots.sh), wire it into `--tutorial`, `--milestone`, and `all`, and capture under headless Xvfb + Vulkan Lavapipe:
  ```bash
  # Direct invocation pattern (wrapped by capture_tutorial_screenshots.sh):
  WAYLAND_DISPLAY= WINIT_UNIX_BACKEND=x11 WGPU_BACKEND=vulkan \
    timeout --foreground -k 5 180s \
    xvfb-run -a -s "-screen 0 1440x900x24" chip-gui ... </dev/null

  # Standard script execution:
  ./scripts/capture_tutorial_screenshots.sh --tutorial <NN>-<slug> --theme dark
  ```
  Spot-check Daylight Light (`--theme light`) on any newly documented panel or modal.

### 5. Mandatory Visual Self-Review Checklist
Open every PNG under `docs/images/tutorials/<NN>-<slug>/` and verify:
- [ ] Crisp Dark + Daylight Light legibility; zero text overlap, clipped modals, or tofu boxes.
- [ ] Readable HUD, Error Heatmap scale, metrology badges, and WCS datum callouts.
- [ ] Workpiece, active toolpath, and fixtures clearly framed without clipping.
- [ ] Green `Verified Crash-Free` (`0 Crashes`, `0 Gouges`, `0 Fixture Collisions`) unless illustrating an intentional warning step.
- [ ] Visible Inspector tab, operation, tool, and parameters match the walkthrough prose verbatim.

### 6. Smoke-Test CLI Snippets & Run Parity Gates
1. Execute the tutorial's `## 7. Headless CLI Equivalent` Bash snippet verbatim inside an isolated `CHIPCUTTER_CONFIG_DIR` and verify exit `0`.
2. Update synchronized indexes when adding a new numbered tutorial: `docs/tutorials/README.md`, `docs/samples/README.md` (if new sample), `README.md`, `docs/index.html`, and `EXPECTED_TUTORIAL_COUNT` in `docs_samples_parity.rs`.
3. Run automated verification:
   ```bash
   cargo test --locked -p chip-gui --test docs_samples_parity
   WGPU_BACKEND=vulkan cargo test --locked -p chip-project --test samples_coverage_e2e
   git diff -- behavior/   # Must be empty unless user explicitly approved BDD edits
   ```
4. Stage explicit file paths only (never `git add -A`) and include `Co-Authored-By:` in the commit message.

---

## Installing This Skill

Symlink alongside `skills/chipcutter-cli` (contributors only; end-user machinists only need `chipcutter-cli`):

```bash
# Antigravity (user-global):
ln -s "$(pwd)/skills/chipcutter-tutorial-author" ~/.gemini/config/skills/chipcutter-tutorial-author

# Claude Code (user-global):
ln -s "$(pwd)/skills/chipcutter-tutorial-author" ~/.claude/skills/chipcutter-tutorial-author

# Codex / Repo-Local Standard (.agents/skills/):
mkdir -p .agents/skills
ln -s "$(pwd)/skills/chipcutter-tutorial-author" .agents/skills/chipcutter-tutorial-author
```
