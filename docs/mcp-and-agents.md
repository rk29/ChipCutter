# AI Agents, CLI Skill, & MCP Automation Guide

ChipCutter exposes its entire UI-agnostic CAM engine and live desktop workspace to AI coding/manufacturing assistants and automated pipelines—**100% offline**, with **read-only-by-default standalone MCP execution**, **stopped-by-default embedded GUI networking on launch**, **loopback-by-default HTTP security with mandatory bearer-token authentication for any network bind**, and **atomic `Ctrl+Z` Undo** on live desktop edits.

> **Related References:** [CLI Reference (`docs/cli-reference.md`)](cli-reference.md) ([Searchable Web Edition](https://rk29.github.io/ChipCutter/cli-reference.html)) · [ChipCutter CLI Agent Skill (`skills/chipcutter-cli/SKILL.md`)](../skills/chipcutter-cli/SKILL.md) · [Tutorial 33: Scriptable Headless CLI Authoring](tutorials/33-scriptable-cli-project-authoring.md) · [MCP Architecture Spec (`specs/13-mcp-automation.md`)](../specs/13-mcp-automation.md)

---

## 1. Choosing the Right Interface

| Interface | Best For | Write Access | Default Endpoint / Transport | Desktop Viewport & Undo |
|---|---|---|---|---|
| **`chipcutter` CLI + Agent Skill (`skills/chipcutter-cli/`)** | Shell-capable coding agents (Antigravity, Claude Code, Codex, CI runners), batch scripts, reproducible `--json` pipelines | Full CLI mutations on target project paths (isolate config with `CHIPCUTTER_CONFIG_DIR`) | Local process (`chipcutter <cmd> --json`) | Headless (interoperable `.chip.toml` / `.chipz`) |
| **Standalone `chipcutter mcp`** | MCP clients operating headlessly without opening a GUI window (batch verification, CAD/toolpath inspection, automated CAM authoring) | **Read-only by default** (`allow_write = false`); pass **`--allow-write`** to enable edits and file exports | **`stdio`** (default) or Streamable HTTP **`http://127.0.0.1:7842/mcp`** (configurable `--port`) | Headless (47 core CAM tools, 7 static resources, 2 templates, 4 prompts) |
| **Embedded Desktop GUI MCP Server (`chip-gui`)** | Live human + AI pair-machining in the open desktop window (inspecting selections, capturing 3D viewport PNGs, switching cameras, Undo-backed edits) | Live document edits backed by **atomic `Ctrl+Z` Undo** (**always starts stopped on launch** until explicitly started) | Streamable HTTP **`http://127.0.0.1:7843/mcp`** (configurable port; optional `0.0.0.0` requiring bearer token) | **Yes** (`53` tools = `47` core + `6` GUI tools, `8` static resources incl. `chipcutter://gui/state`, `2` templates, `4` prompts) |

---

## 2. Installing & Using the `chipcutter-cli` Agent Skill

The repository ships a portable, full-parity Agent Skill in [`skills/chipcutter-cli/`](../skills/chipcutter-cli/SKILL.md) containing `SKILL.md` (CNC safety discipline, `CHIPCUTTER_CONFIG_DIR` isolation, `--json` workflow rules, and task routing) plus 7 modular domain reference sheets under `skills/chipcutter-cli/references/`. Automated parity tests (`cli_skill_parity`) guarantee **100% coverage** of every `chipcutter` subcommand.

### Install into Your Agent Harness

From the root of your ChipCutter checkout:

```bash
# Antigravity (user-global skill directory):
mkdir -p ~/.gemini/config/skills
ln -s "$(pwd)/skills/chipcutter-cli" ~/.gemini/config/skills/chipcutter-cli

# Claude Code (user-global skill directory):
mkdir -p ~/.claude/skills
ln -s "$(pwd)/skills/chipcutter-cli" ~/.claude/skills/chipcutter-cli

# Codex / Cursor / Repo-local standard (.agents/skills/):
mkdir -p .agents/skills
ln -s "$(pwd)/skills/chipcutter-cli" .agents/skills/chipcutter-cli
```

Confirm `chipcutter` is on your `PATH` (or invoke `flatpak run --command=chipcutter io.github.rk29.ChipCutter` on Linux Flatpak):

```bash
chipcutter --version
chipcutter inspect path/to/part.step --json
```

---

## 3. Configuring Standalone `chipcutter mcp`

`chipcutter mcp` implements **MCP `2025-03-26`** (with **`2024-11-05`** fallback negotiation) over both **`stdio`** and **Streamable HTTP**.

### Safety Default: Read-Only Unless `--allow-write` Is Passed

By default, `chipcutter mcp` starts in **read-only mode (`allow_write = false`)**:
- **Allowed out of the box:** `project_open`, `project_info`, `cad_inspect`, `measure`, `reach_analyze`, `sketch_list`, `setup_list`, `setup_inspect`, `workholding_list`, `tools_list`, `tools_calc`, `tools_match_preset`, `materials_list`, `machines_manage` (`list`/`inspect`), `posts_manage` (`list`/`inspect`), `samples_manage` (`list`), `op_list`, `op_inspect`, `advisor_check`, `validate`, in-memory `generate` / `simulate` (without writing files), and all `resources/*` & `prompts/*`.
- **Blocked unless `--allow-write` is passed:** Any mutating or file-writing tool (`project_new`, `project_save`, `op_add`, `op_edit`, `sketch_manage` edits, `workholding_add`, `advisor_fix`, `build_gcode`, `bundle_manage`, `simulate` with `report_path` / `export_stock_stl`, etc.) returns a structured MCP tool error (`isError: true`) instructing you to restart with `--allow-write`.

### CLI Flags

```bash
# 1. Recommended for local MCP hosts (stdio, read-only):
chipcutter mcp --transport stdio --project /path/to/job.chip.toml

# 2. Local stdio with write/authoring & G-code export enabled + isolated config dir:
chipcutter mcp --transport stdio --allow-write --config-dir /tmp/chipcutter_agent_cfg

# 3. Local Streamable HTTP (default 127.0.0.1:7842/mcp, custom port supported):
chipcutter mcp --transport http --port 7842 --allow-write

# 4. Network-accessible Streamable HTTP (non-loopback --host STRICTLY requires --token or CHIPCUTTER_MCP_TOKEN):
export CHIPCUTTER_MCP_TOKEN="$(openssl rand -hex 32)"
chipcutter mcp --transport http --host 0.0.0.0 --port 7842 --allow-write
```

*(If port `7842` is already in use, `chipcutter mcp` exits immediately with a clear `AddrInUse` diagnostic—pass `--port <other_port>` to pick another port.)*

### Ready-to-Paste MCP Client Configs (Standalone `stdio`)

> Remove `"--allow-write"` from `args` if you want a strictly read-only inspection & verification assistant.

#### Antigravity (`~/.gemini/config/mcp_config.json`) & Claude Desktop (`claude_desktop_config.json`)

*(To scope an MCP server to a single Antigravity workspace instead of globally, place this config in `<project>/.agents/plugins/<name>/mcp_config.json`.)*

```json
{
  "mcpServers": {
    "chipcutter": {
      "command": "chipcutter",
      "args": [
        "mcp",
        "--transport",
        "stdio",
        "--allow-write"
      ],
      "env": {
        "CHIPCUTTER_CONFIG_DIR": "/tmp/chipcutter-mcp-config"
      }
    }
  }
}
```

#### Cursor (`.cursor/mcp.json`)

```json
{
  "mcpServers": {
    "chipcutter": {
      "command": "chipcutter",
      "args": ["mcp", "--transport", "stdio", "--allow-write"]
    }
  }
}
```

#### VS Code (`.vscode/mcp.json`)

```json
{
  "servers": {
    "chipcutter": {
      "type": "stdio",
      "command": "chipcutter",
      "args": ["mcp", "--transport", "stdio", "--allow-write"]
    }
  }
}
```

### Standalone Tool, Resource, & Prompt Catalog

- **47 Core CAM Tools** across Project & Models, CAD/Mesh/Sketch/Analysis (`cad_inspect`, `measure`, `reach_analyze`, `sketch_manage`), Setups/WCS/Stock/Rotary (`setup_set_model_pose`, `setup_set_stock`, `setup_set_wcs`, `setup_set_rotary`), Workholding & Keep-Outs (`workholding_add`, `workholding_wizard`, `keepout_manage`), Tools/Materials/Machines/Posts (`tools_manage`, `tools_calc`, `tools_match_preset`, `materials_list`, `machines_manage`, `posts_manage`), Operations (`op_add`, `op_edit`, `op_select`, `op_manage`), and Advisor/Pipeline/Bundles/Samples (`advisor_check`, `advisor_fix`, `validate`, `generate`, `simulate`, `build_gcode`, `bundle_manage`, `samples_manage`).
- **7 Static Resources:** `chipcutter://project/manifest`, `chipcutter://project/summary`, `chipcutter://materials`, `chipcutter://machines`, `chipcutter://posts`, `chipcutter://tools/global`, `chipcutter://samples`.
- **2 Resource Templates:** `chipcutter://setup/{setup_id}`, `chipcutter://operation/{setup_id}/{op_id}`.
- **4 Guided Machinist Prompts:** `setup-new-part`, `diagnose-machinability`, `verify-and-post`, `two-sided-flip-setup`.

---

## 4. Starting & Stopping the Embedded Desktop GUI MCP Server

ChipCutter's desktop app (`chip-gui`) embeds the exact same `chip-mcp` Streamable HTTP server so an AI assistant can collaborate live with your open workspace—inspecting the active selection, capturing rendered 3D viewport PNG screenshots, adjusting camera views and visibility layers, running non-blocking background toolpath generation/simulation, and applying edits that appear immediately in your **`Ctrl+Z` Undo** stack.

### Start or Stop via Application Settings (`Ctrl+,`) or Bottom Status Bar

The embedded server **always starts stopped when ChipCutter launches**—no socket is opened until you start it explicitly (your bind host, port, and optional bearer token are saved in `prefs.toml`, without auto-starting on launch):

1. Open **Edit -> Settings...** (or press **`Ctrl+,`**) and choose **`MCP Server`** in the left navigation rail.
2. Choose **Listen Scope**:
   - **`Localhost Only (127.0.0.1)`** *(default & recommended)*: accepts requests only from this machine. Bearer token is optional (click **`Generate Token`** if you still want token auth).
   - **`Network (0.0.0.0)`** or custom non-loopback IP: exposes the endpoint on your LAN. **Requires a non-empty bearer token**—an inline warning banner appears and **`Start Server`** / **`Apply & Restart`** stay disabled until you click **`Generate Token Now`** or enter a token.
3. Adjust **HTTP Port** if desired (default **`7843`**; any free port works, and `AddrInUse` conflicts surface cleanly in the live status badge).
4. Click **`Start Server`** to bind the listener immediately (or **`Save Settings`** to persist host/port/token without starting). While running, click **`Stop Server`** to shut down the listener cleanly, or **`Apply & Restart`** after editing host, port, or token. You can also click the **`MCP: Off`** / **`MCP: 127.0.0.1:7843`** pill in the bottom status bar for 1-click Start/Stop.
5. Click **`Copy MCP Client JSON`** to copy a ready-to-paste client snippet with the exact URL and `Authorization: Bearer <token>` header (when configured).

### Start Ephemerally via Launch Flags

Launch `chip-gui` with temporary MCP overrides (without modifying `prefs.toml`):

```bash
# Localhost-only on default port 7843 (or any custom port):
chip-gui --mcp-port 7843 path/to/job.chip.toml

# Network bind (strictly requires --mcp-token or CHIPCUTTER_MCP_TOKEN):
chip-gui --mcp-host 0.0.0.0 --mcp-port 7843 --mcp-token "$(openssl rand -hex 32)"
```

### Ready-to-Paste MCP Client Config (Embedded Desktop GUI HTTP)

> **Offline behavior:** When ChipCutter is closed or **Embedded MCP Server** is stopped, nothing listens on port `7843` and offline MCP clients do not inject ChipCutter tools into your session.

#### Antigravity (`~/.gemini/config/mcp_config.json`), Cursor (`~/.cursor/mcp.json` or `.cursor/mcp.json`), & Generic Streamable HTTP Clients

*(For workspace-scoped Antigravity isolation, put this config in `<project>/.agents/plugins/<name>/mcp_config.json`; for workspace-scoped Cursor isolation, put it in `<project>/.cursor/mcp.json`. You can also click **Copy MCP Client JSON** or expand **How to Connect an AI Client** in **Settings -> MCP Server** for a live pre-filled snippet.)*

```json
{
  "mcpServers": {
    "chipcutter-gui": {
      "url": "http://127.0.0.1:7843/mcp",
      "headers": {
        "Authorization": "Bearer <YOUR_GENERATED_TOKEN>"
      }
    }
  }
}
```

#### VS Code (`.vscode/mcp.json`)

```json
{
  "servers": {
    "chipcutter-gui": {
      "type": "http",
      "url": "http://127.0.0.1:7843/mcp",
      "headers": {
        "Authorization": "Bearer <YOUR_GENERATED_TOKEN>"
      }
    }
  }
}
```

#### Claude Code (CLI)

```bash
# Localhost without bearer token:
claude mcp add --transport http chipcutter-gui http://127.0.0.1:7843/mcp

# With bearer token (optional on localhost; mandatory for network bind):
claude mcp add --transport http chipcutter-gui http://127.0.0.1:7843/mcp \
  --header "Authorization: Bearer <YOUR_GENERATED_TOKEN>"
```

#### Codex (`~/.codex/config.toml`)

```toml
[mcp_servers.chipcutter-gui]
url = "http://127.0.0.1:7843/mcp"
# Omit http_headers when running Localhost Only without a bearer token:
http_headers = { Authorization = "Bearer <YOUR_GENERATED_TOKEN>" }
```

*(Omit the `"headers"` / `--header` / `http_headers` entries if you are running in `Localhost Only (127.0.0.1)` mode without a bearer token.)*

### Live Desktop GUI Extension Tools (`+6` Tools & `+1` Resource)

In addition to all 47 core CAM tools, the embedded GUI server exposes:

| Tool / Resource | What It Does |
|---|---|
| `gui_get_session_state` | Reads active project path, dirty flag, active setup/operation/inspector focus, camera pose & projection, visibility toggles, simulation state, and Undo/Redo depths. |
| `chipcutter://gui/state` | Live MCP resource mirroring the current desktop workspace state JSON. |
| `gui_set_camera` | Switches the 3D viewport to standard presets (`iso`, `top`, `bottom`, `front`, `back`, `right`, `left`, `setup_top`, `sketch`, `fit`) or explicit `(eye_mm, target_mm, orthographic)` coordinates. |
| `gui_set_visibility` | Toggles viewport layers (`toolpaths`, `rapids`, `stock`, `fixtures`, `ghost`, `sim_stock`, `sim_cutter`, `heatmap`, `reach_heatmap`, `z_planes`, `grid`). |
| `gui_focus_item` | Focuses Project, Setup, Operation, Sketch, Model, Fixture, Keep-Out, or Tool in the CAM Browser and right Inspector. |
| `gui_capture_viewport` | Renders the live 3D scene offscreen and returns an MCP `image/png` content block (base64-encoded PNG) plus camera/dimension metadata so vision-capable assistants can inspect setups and toolpaths visually. |
| `gui_undo_redo` | Runs atomic `undo` or `redo` on the live desktop history stack and returns updated undo/redo depths. |

Every mutating MCP tool executed against the desktop app records a labeled snapshot (`MCP: <tool>`) on the main UI thread before editing, propagates `Dirty` status across dependent operations, and refreshes the 3D viewport—so pressing **`Ctrl+Z`** immediately reverts any assistant change.

---

## 5. Security Model & Best Practices

ChipCutter enforces defense-in-depth across both standalone and embedded HTTP servers:

1. **Read-Only Default (Standalone CLI):** `chipcutter mcp` blocks all mutating and file-writing tools unless `--allow-write` is explicitly passed.
2. **Stopped by Default on Launch (Desktop GUI):** `chip-gui` always launches with the embedded MCP server stopped and never opens a listening port unless explicitly started via **Settings -> MCP Server**, the bottom status bar **MCP** pill, or `--mcp-port` / `--mcp-host` CLI launch flags.
3. **Loopback Default & Mandatory Network Bearer Token:** Both standalone HTTP (`127.0.0.1:7842`) and embedded GUI HTTP (`127.0.0.1:7843`) bind strictly to loopback by default. Binding to **any non-loopback address** (`0.0.0.0`, `::`, or a LAN IP) without a non-empty bearer token is **unconditionally refused** before opening a socket.
4. **Constant-Time Auth & `0o600` Token Storage:** Configured bearer tokens are checked on every `/mcp` request using constant-time byte comparison (`401 Unauthorized` + `WWW-Authenticate: Bearer` on mismatch/absence). On Unix systems, saving a non-empty MCP token writes `prefs.toml` with owner-only `0o600` permissions.
5. **Mode-Aware `Host` DNS-Rebinding & `Origin` Cross-Origin Defenses:**
   - In **Loopback mode**, non-loopback `Host` headers (e.g., `evil.example:7843`) and non-loopback `Origin` headers (including bypass tricks like `http://localhost.evil.com`) are rejected with **`403 Forbidden`**.
   - In **Network mode**, every `/mcp` request requires `Authorization: Bearer <token>` AND browser cross-origin `Origin` headers are still rejected with **`403 Forbidden`**. Wildcard `Access-Control-Allow-Origin: *` is never emitted.
6. **DoS Bounds & Config Isolation:** HTTP headers are capped at `16 KiB`, request bodies at `16 MiB` (`413 Payload Too Large`), socket reads time out at `30 s`, and the GUI bridge bounds pending requests (`503 Service Unavailable` when saturated). Always pass `--config-dir` or `CHIPCUTTER_CONFIG_DIR` for automated pipelines to keep personal shop tool/machine/post libraries isolated.
7. **Shop-Floor Verification Gate:** Treat AI-generated CAM setups like any new program—always confirm `validate --strict-physics` passes, verify `0 Crashes` / `0 Gouges` / `0 Fixture Collisions` in 3D simulation, inspect generated G-code, verify physical `G54` zero and fixture clearances, and dry-run / air-cut before cutting metal.
