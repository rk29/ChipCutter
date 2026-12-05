# Tutorial 15: Machine Definitions, Global Tool Library, & Sharing

## 1. Goal & What You'll Learn

Real workshops rarely own just one "generic" CNC. A **Millennium Machines Milo v1.5** uses a 1.5 kW ER16 spindle (`10,000–24,000 RPM`) with 3 mm and 6 mm metric collets and an LDO DLC-coated aluminum endmill kit, whereas a **Makera Carvera Air** or **Makera Z1** uses a compact `1/8"` (`3.175 mm`) lever quick-change spindle (`1,000–13,000 RPM`) with an optional harmonic-drive 4th-axis rotary module and a completely different preferred bit set.

In ChipCutter's **Unified Global Tool Library** model, every built-in and custom cutter is available across all machines, while each machine profile designates its **preferred starter tool set** (`Preferred (<Active Machine>)` / `Preferred for <Machine>`), spindle RPM limits, travel envelope, 4th-axis capacity, and default post-processor.

In this tutorial you will learn how to:

- Select a target CNC machine for your project (`Generic 3/4-Axis CNC Mill`, **Millennium Machines Milo v1.5 (LDO Kit)**, **Millennium Machines Milo v2.0**, **Voron Cascade**, **Makera Carvera**, **Makera Carvera Air**, or **Makera Z1** — canonical ID `carvera-z1` with friendly alias `makera-z1`) and apply its default post-processor, 4th-axis rotary defaults, and simulation kinematics.
- Browse the **Unified Global Tool Library** via the single **`Tools`** button in the **top toolbar** using the **`All Tools`**, **`Preferred (<Active Machine>)`**, and **`My Custom Tools`** (`default.tools.toml`) filter pills and live search, assign canonical **`material_id`** cutting presets across **`13` built-in workpiece materials** (or **`Auto (Derived)`** virtual presets with **`Matches`** / **`Family`** / **`Mismatch`** quality badges), manage embedded cutters in **`Project Tools (N)`**, and pick tools quickly in the grouped **`Tool`** tab picker.
- Filter machines and post-processors rapidly using live search boxes in **Machine Manager** (`Filter machines…`), **Tool Library**, and **Post Profile Inspector** (`Filter post profiles…`).
- Switch machines safely on an existing project using the interactive **`Switch Machine — <Target Machine>`** dialog, which automatically suggests the closest compatible replacement tools from the target machine's preferred starter set.
- Understand why **built-in machine definitions and built-in catalog cutters are strictly read-only** (so application upgrades keep them up to date) and **clone any built-in machine** into `~/.config/chipcutter/machines/*.machine.toml` or **clone any built-in tool** into **`My Custom Tools`** (`~/.config/chipcutter/default.tools.toml`).
- **Export / Share** a single self-contained `.machine.toml` file (containing all machine specs + its preferred starter tools) and **Import** profiles shared by other machinists.
- Catch stock-envelope, spindle RPM, feedrate, and 4th-axis limit warnings automatically in both **Diagnostics** and the **`chipcutter`** CLI.

> [!TIP]
> **Machine-Targeted Built-In Showcases:** Explore non-generic machine setups ready to run out of the box with `chip-gui --sample rotary-crankshaft-fixture` (**Makera Carvera Air**), `--sample rotary-b-axis-fixture` (**Makera Z1**), `--sample aluminum-6063-deep-bore` (**Makera Carvera Air**), `--sample multi-setup-oriented-stock` (**Millennium Machines Milo v1.5**), and `--sample reach-measure-bosses` (**Voron Cascade**). (See also [Tutorial 30 — Unified Global Tool Library, 13 Built-In Materials, & `Auto (Derived)` Presets](30-global-tool-library-auto-presets.md) for a deep dive into physics-derived presets.)

---

## 2. Built-In Machine Profiles

ChipCutter ships with seven embedded, read-only machine definitions (also mirrored as reference TOML snapshots in [`machines/`](../../machines/)):

| Machine ID | Display Name | Travel X × Y × Z | Spindle | Tool Change | 4th Axis | Default Post | Starter Tools |
|---|---|---|---|---|---|---|---|
| `generic` | **Generic 3/4-Axis CNC Mill** | `400 × 300 × 150 mm` | `1,000–24,000 RPM` (1.5 kW, ER16/ER20) | Manual Collet | Optional `A` (`Ø120 × 250 mm`) | `grbl` (`linuxcnc_4axis` for rotary) | 8 general-purpose cutters |
| `milo-1.5` | **Millennium Machines Milo v1.5 (LDO Kit)** | `340 × 160 × 120 mm` | `10,000–24,000 RPM` (1.5 kW, ER16 `3 mm` & `6 mm`) | Manual Collet + Fixed Toolsetter | 3-Axis only | `linuxcnc` | 5 LDO DLC-coated endmills (`Ø6×12`, `Ø6×22`, `Ø3×12` 1FL flats, `Ø3` 2FL ball, `Ø6 90°` chamfer) |
| `milo-2.0` | **Millennium Machines Milo v2.0** | `348 × 210 × 120 mm` | `10,000–24,000 RPM` (1.5 kW, ER16 `3–8 mm`) | Manual Collet + Fixed Toolsetter | 3-Axis only | `linuxcnc` | 7 metric DLC cutters (`Ø6` 1FL/3FL flats, `Ø3` flat, `Ø6`/`Ø3` ball nose, `Ø6 90°` chamfer, `Ø5` stub drill) |
| `voron-cascade` | **Voron Cascade** | `275 × 220 × 90 mm` | `8,000–24,000 RPM` (1.5 kW, ER16 `3–8 mm`) | Manual Collet + Fixed Toolsetter | 3-Axis only | `grblhal_atc` | 6 aluminum & plastic cutters (`Ø6` 3FL/1FL flats, `Ø3.175` O-flute flat & ball, `Ø6 90°` chamfer/spot, `Ø5` stub drill) |
| `carvera` | **Makera Carvera** | `360 × 240 × 140 mm` | `1,000–15,000 RPM` (200 W, `1/8"` ATC; opt. `3/4/6/6.35 mm`) | 6-Tool ATC + Fixed Toolsetter | Harmonic `A` (`Ø92 × 240 mm`) | `grblhal_atc` (`grblhal_4axis` for rotary) | 26 Makera `1/8"` Essential Milling Bit Set (Extended) cutters (5 Spiral 'O' flats, 6 ball noses, 3 V-engraving, `90°` chamfer, 4 TiN drills, 4 TiN corn bits, M3/M4/M5 thread mills) |
| `carvera-air` | **Makera Carvera Air** | `300 × 200 × 130 mm` | `1,000–13,000 RPM` (200 W, `1/8"` / `3.175 mm`) | Lever Quick-Change + Auto Probe | Harmonic `A` (`Ø92 × 200 mm`) | `grblhal_atc` (`grblhal_4axis` for rotary) | 26 Makera `1/8"` Essential Milling Bit Set (Extended) cutters (5 Spiral 'O' flats, 6 ball noses, 3 V-engraving, `90°` chamfer, 4 TiN drills, 4 TiN corn bits, M3/M4/M5 thread mills) |
| `carvera-z1` *(alias: `makera-z1`)* | **Makera Z1** | `200 × 200 × 100 mm` | `1,000–13,000 RPM` (150 W, `1/8"` quick-change; opt. `3/4/6/6.35 mm`) | Lever Quick-Change + Auto Probe | Harmonic `A` (`Ø80 × 150 mm`) | `grblhal_atc` (`grblhal_4axis` for rotary) | 26 Makera `1/8"` Essential Milling Bit Set (Extended) cutters with conservative 150 W presets (5 Spiral 'O' flats, 6 ball noses, 3 V-engraving, `90°` chamfer, 4 TiN drills, 4 TiN corn bits, M3/M4/M5 thread mills) |

> [!TIP]
> **Why Built-Ins Are Read-Only:** Upgrading ChipCutter replaces built-in profiles cleanly with improvements or new starter presets without ever clobbering your shop's calibrated settings. Any **cloned** or **imported** custom machine is saved in your OS user configuration folder (`~/.config/chipcutter/machines/` on Linux, `~/Library/Application Support/chipcutter/machines/` on macOS, `%APPDATA%\chipcutter\machines\` on Windows) and is completely safe across upgrades.

---

## 3. Step-by-Step GUI Walkthrough

### Step 1 — Open the Machine Manager (`Setup → Machine Manager…`)

1. Launch ChipCutter (`chip-gui`) and open any project (or press **`Ctrl+K`** to open the Command Palette and run **`Open Machine Manager (Milo, Carvera, Voron Cascade, Custom)…`**).
2. Alternatively, choose **`Setup → Machine Manager…`** from the **top menu bar**, open **`Edit → Settings… → Machine Defaults`** (`Ctrl+,`) and click **`Open Machine Manager…`**, click **`Manage Machines…`** inside the **`Target CNC Machine`** card on a Setup's **`WCS & Post`** tab in the right **Inspector**, or click **`Manage Machines...`** inside the **Tool Library** window.

![ChipCutter Machine Manager showing built-in Generic, Milo v1.5 (LDO Kit), and Carvera Air definitions](../images/tutorials/15-machine-definitions-tool-sets/01-machine-manager-modal.png)

3. In the left **`Machines`** column of the **ChipCutter Machine Manager** window, use the live **`Filter machines…`** search box (matching machine names, manufacturers, or IDs) and click **`Millennium Machines Milo v1.5 (LDO Kit)`** to inspect its **`Specs & Kinematics`**, **`4th Axis`**, and **`Tools (5)`** tabs in the right column. *(The same live search pattern also powers **Tool Library** and **Post Profile Inspector**'s **`Filter post profiles…`** box.)*
4. Notice the amber **`Built-in preset (read-only)`** banner at the top of the right column, and the action toolbar across the top of the window:
   - Click **`Use in Current Project`** in the top action bar to bind the active project to this machine (updating its `machine_id`, default post-processor, simulation kinematics, and preferred starter tool grouping—or opening the interactive **Switch Machine** replacement dialog if existing operations use tools outside the new machine's preferred starter set).
   - Click **`Set as Default`** in the top action bar (or pick **`Default Machine`** under **`Edit → Settings… → Machine Defaults`**) to remember this machine in `prefs.toml` so every new project starts preconfigured for your shop's primary CNC.

### Step 2 — Clone a Built-In Machine to Customize & Add Your Own Cutters

1. With **`Millennium Machines Milo v1.5 (LDO Kit)`** (or **`Makera Carvera Air`**) selected in the left **`Machines`** column of **ChipCutter Machine Manager**, click **`Clone to Customize...`** in the window's top toolbar (or **`Clone to Customize`** inside the amber read-only banner) **first** so the inline **`Clone Machine:`** prompt opens below the toolbar.
2. In the **`Clone Machine:`** prompt, enter a custom **`ID:`** (e.g. `milo-1.5-shop`) and **`Name:`** (e.g. `Shop Milo v1.5 (ER16 + 2.2kW)`), then click **`Create Clone`**.
3. ChipCutter writes a brand-new, upgrade-safe `~/.config/chipcutter/machines/milo-1.5-shop.machine.toml` containing a full copy of the machine specs **and** all 5 LDO starter tools, and automatically selects your new custom machine in the list.
4. You can now edit fields directly on the **`Specs & Kinematics`** tab (`Display Name:`, `Travel X / Y / Z (mm):`, `Spindle RPM (Min / Max):`, `Collet / Holder:`, `Tool Change:`, `Toolsetter / Probe:`, `Max Rapid XY / Z (mm/min):`, `Max Cut Feed XY / Z (mm/min):`, `Accel / Tool Change Time:`, `Default Post Profile:`) and the **`4th Axis`** tab (check **`Equipped with 4th-Axis Rotary Module`** first to reveal rotary limits and `Default 4-Axis Post:`)—every change saves automatically to disk immediately as you edit.

### Step 3 — Manage the Unified Global Tool Library, Canonical Material Presets, & Project Tools

1. Open the **ChipCutter Tool Library & Cutting Presets** window via the single **`Tools`** button in the **top toolbar** (or click **`Edit…`** next to **`Active Cutter`** on any operation's **`Tool`** tab, or click **`Open in Tool Library →`** inside the **ChipCutter Machine Manager**'s **`Tools`** tab).

![Tool Library modal showing unified Global Tool Library with Preferred machine filter and LDO DLC starter endmills](../images/tutorials/15-machine-definitions-tool-sets/02-machine-scoped-tool-library.png)

2. Use the top context bar and scope filter pills inside **ChipCutter Tool Library & Cutting Presets**:
   - **Three Global Filter Pills:** Switch cleanly between **`All Tools`** (every built-in catalog cutter + your personal custom cutters across all machines), **`Preferred (<Active Machine>)`** (highlighting the active machine's preferred starter set), and **`My Custom Tools`** (editable cutters persisted in your OS user global tool library `~/.config/chipcutter/default.tools.toml`). Use the inline search input to filter by cutter name, diameter, type, or material preset.
   - **Read-Only Built-Ins vs. Editable `My Custom Tools`:** Built-in catalog tools are strictly read-only so upgrades refresh them safely—click **`Clone to My Custom Tools`** on any built-in cutter to copy it into **`My Custom Tools`** where you can edit geometry, add/edit presets, or create new cutters (**`+ New Cutter`**, **`+ New Undercut...`**, **`Import Fusion 360 (.json / .tools)…`**, **`Load .tools.toml…`**) and save directly to `default.tools.toml`.
   - **Canonical `material_id` ComboBox & `Auto (Derived)` Presets:** Every cutting preset binds to one of ChipCutter's **`13` built-in workpiece materials** via a structured `material_id` dropdown (or `Custom Material`), eliminating brittle free-text material matching. On any operation's **`Tool`** tab, you can also select **`Auto (Derived from <Material>)`** (`__auto_material__`) to compute physics-derived feeds/speeds for *any* of the 13 materials—even when the cutter has no authored preset for that alloy—and inspect the live **`PresetMatchQuality`** badge (**`Matches`**, **`Family`**, or **`Mismatch`**) alongside 1-click **`Use Derived`** and **`+ Save Preset`** actions.
   - **Machine-Specific Tool Lists:** Inside **ChipCutter Machine Manager**'s **`Tools`** tab (when a **custom** machine is selected), you can still curate that machine's preferred starter set (using **`Copy tool from:`** → **`+ Add Tool`**) so exporting `.machine.toml` bundles your preferred cutters alongside machine specs.
3. Manage project-embedded cutters directly from the left **CAM Browser → `Project Tools (N)`** folder without even opening the modal:
   - Click the **`+`** menu button on **`Project Tools (N)`** (with an inline filter box for diameter or cutter type, grouped by **`Preferred for <Machine>`** and **`All Tools`**) to embed any global cutter into the project, or click **`Remove Unused Tools (N)`** (also in the right-click menu) to clean up unreferenced embedded cutters in one undoable step.
   - Expand **`Project Tools (N)`** to see every embedded tool's live usage badge (**`1 op`**, **`2 ops`**, or amber **`unused`**); hover an unused tool to click its inline delete icon (or right-click → **`Remove from Project`**), and click any tool row to open its read-only **Project Tool Inspector** (with 2D schematic, clickable operation usage list, and sync action).
4. On any operation's **`Tool`** tab, the **`Active Cutter`** dropdown is organized into **`Project Tools`**, **`Preferred for <Machine>`**, and **`All Tools`** sections (with an inline **`Search tools…`** filter, an optional **`Show incompatible (N)`** toggle at the bottom, and an **`Edit…`** shortcut straight to the Tool Library). Selecting a tool from **`Preferred for <Machine>`** or **`All Tools`** auto-embeds a snapshot into the project for portability.

### Step 4 — Switch Target Machine & Swap Incompatible Tools Automatically

1. In the left **CAM Browser**, click **`Setup 1`** under **`Setups`**, and open the **`WCS & Post`** tab in the right **Inspector**.

![Setup Inspector Target CNC Machine card showing Makera Carvera Air travel, spindle, tool count, and default post](../images/tutorials/15-machine-definitions-tool-sets/03-setup-target-machine.png)

2. In the **`Target CNC Machine`** card at the top of the **`WCS & Post`** tab:
   - Pick any built-in or custom machine from the **`Machine`** dropdown (for example **`Makera Carvera Air`**).
   - **Interactive Machine-Switch Tool Swapping:** If existing operations reference cutters outside the newly chosen machine's preferred starter set (for example switching a project from `Generic` or `Milo v1.5`'s `Ø6 mm` cutters to `Makera Carvera Air`'s `1/8"` bit set), ChipCutter automatically opens the **`Switch Machine — <Target Machine>`** dialog:
     - Each mismatched **`Current Project Tool`** is listed beside the operations (**`Used By`**) that reference it, with the closest compatible cutter from the target machine's preferred set pre-selected under **`Matching Cutter Type`** (or choose from **`Other Machine Tools`**, or **`Keep current embedded tool`**).
     - Exact tool matches already present in the target machine's preferred set remain unchanged automatically.
     - Keep **`Remove replaced tools that are no longer used by any operation`** and **`Sync setup post-processor & rotary chuck defaults to '<Target Machine>'`** checked as needed, then click **`Switch Machine & Swap Tools`** (recorded as a single `Ctrl+Z` Undo step!).
   - You can also click **`Apply Defaults`** inside **`Target CNC Machine`** at any time to re-sync Setup post-processors and rotary defaults to the active machine.
   - Every operation's **`Tool`** tab (**`Active Cutter`** dropdown) now highlights the new machine's **`Preferred for <Machine>`** cutters while keeping **`All Tools`** from the Global Tool Library available, and **3D Simulation** automatically adopts the machine's rapid feeds, acceleration, and tool-change time for realistic cycle-time estimation.

### Step 5 — Export, Share, & Import `.machine.toml` Files

Because each `.machine.toml` file embeds **both** machine parameters and its complete `[[tools]]` array with per-material presets, sharing a complete shop setup is a single-file transfer:

- **Export / Share:** Open **ChipCutter Machine Manager** (**`Setup → Machine Manager…`** in the **top menu bar**, or **`Edit → Settings… → Machine Defaults → Open Machine Manager…`**), select any built-in or custom machine in the left **`Machines`** list, and click **`Export / Share (.machine.toml)...`** in the window's top toolbar. Send that file to a friend, makerspace member, or another workstation.
- **Import:** On the receiving workstation, open **ChipCutter Machine Manager** and click **`Import (.machine.toml)...`** in the window's top toolbar. ChipCutter validates the schema and every tool, automatically picks a non-colliding custom ID if needed, marks it editable (`is_builtin = false`), and saves it into the recipient's upgrade-safe user configuration directory.
- **Portable `.chipz` Bundles:** Whenever you export a project using a custom machine (**`File → Export Portable Bundle (.chipz)…`** in the **top menu bar**, or **`.chipz`** in the **top toolbar**), ChipCutter automatically packs `machines/<machine_id>.machine.toml` inside the archive so collaborators can open and build the exact same job offline.

---

## 4. Machine Limit Diagnostics

ChipCutter checks your active project against the target machine's physical envelope and limits (shown as non-blocking **`[Machine Limit]`** warnings in the bottom **`Diagnostics & Log`** tab and via `chipcutter validate`):

| Check | Trigger Condition |
|---|---|
| **XYZ Travel Envelope** | Setup stock `X`, `Y`, or `Z` exceeds `travel_mm.{x_mm, y_mm, z_mm}` |
| **4th-Axis Availability** | Setup enables 4th-axis rotary on a 3-axis-only machine (e.g. `milo-1.5`) |
| **Rotary Capacity** | Cylindrical stock diameter or length exceeds `rotary.{max_stock_diameter_mm, max_stock_length_mm}` |
| **Spindle RPM Window** | Operation RPM falls below `spindle.min_rpm` or above `spindle.max_rpm` (e.g. `18,000 RPM` on a `13,000 RPM` Carvera Air) |
| **Feedrate Ceilings** | Cutting feed exceeds `kinematics.max_cut_feed_xy_mm_min` or plunge feed exceeds `kinematics.max_cut_feed_z_mm_min` |

---

## 5. Headless CLI Equivalent (`chipcutter machines`)

Every Machine Manager workflow is available headlessly from the terminal:

```bash
# 1. List all built-in and user custom machines (with travel, spindle, rotary, and tool count):
chipcutter machines list

# 2. Inspect full specifications and the complete starter tool table for any built-in machine:
chipcutter machines inspect milo-1.5
chipcutter machines inspect milo-2.0
chipcutter machines inspect voron-cascade
chipcutter machines inspect carvera
chipcutter machines inspect carvera-air
chipcutter machines inspect carvera-z1
chipcutter machines inspect makera-z1   # friendly alias resolving to carvera-z1

# 2b. Browse the Unified Global Tool Library (all built-in + custom tools, or filter to preferred):
chipcutter tools list --json
chipcutter tools list --machine carvera-air --preferred-only --json

# 3. Clone a built-in machine into upgrade-safe user config space (~/.config/chipcutter/machines/):
chipcutter machines clone milo-1.5 my-milo --name "My Shop Milo v1.5"

# 4. Export a self-contained .machine.toml (machine + all tools) to share with others:
chipcutter machines export my-milo -o my-milo.machine.toml

# 5. Import a shared .machine.toml on another workstation (auto-resolves ID collisions):
chipcutter machines import my-milo.machine.toml

# 6. Seed a new sample project targeted at a specific machine, or validate any project against a machine override:
chipcutter generate-sample-step /tmp/part.step --cam-torture --project-out /tmp/job.chip.toml --machine carvera-air
chipcutter validate /tmp/job.chip.toml --machine milo-1.5
```

---

## Navigation

- **Previous:** [Tutorial 14 — Associative STEP Revision Reload (`Ctrl+R`) & Re-Pick Recovery](14-associative-step-reload.md)
- **Next:** [Tutorial 16 — Rotating, Laying Flat, Scaling, & Moving STEP & STL Models](16-model-orientation-positioning.md)
- **Index:** [All Tutorials](README.md)
