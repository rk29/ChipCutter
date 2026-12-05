[<- Back to Tutorials Index](README.md)

# Tutorial 30: Unified Global Tool Library, 13 Built-In Materials, & `Auto (Derived)` Presets

## 1. Goal & What You'll Learn

Older CAM workflows trapped cutters inside per-machine silos and relied on fragile string matching for cutting presets — meaning switching from **Aluminum 6061-T6** to **Aluminum 6063-T5 Extrusion**, **Epoxy / Tooling Board**, or **Machinable Wax** could silently leave steel or wax feeds active on an aluminum cut.

In this tutorial you will master ChipCutter's Phase 33 **Unified Global Tool Library** and **Physics-Derived Material Preset** system:

1. **Unified Global Tool Library (`All Tools` | `Preferred for <Machine>` | `My Custom Tools`):** Access every built-in and custom cutter on any CNC machine while keeping each machine's curated starter set highlighted, and persist your custom cutters cleanly in OS user config space (`default.tools.toml`) without ever cloning a read-only built-in machine.
2. **13 Built-In Workpiece Materials & Canonical `material_id`:** Explore all 13 curated material physics profiles (including **`Aluminum 6063-T5 Extrusion`**, **`Epoxy / Tooling Board`**, and **`Machinable Wax`**) with honest **`PresetMatchQuality`** diagnostics (`Matches`, `Family`, `Mismatch`).
3. **Dynamic `Auto (Derived)` Presets (`__auto_material__`) & `+ Save Preset`:** Synthesize safe, spindle-clamped feeds, speeds, stepdowns, and stepovers live from `(Tool, WorkpieceMaterialProfile, machine_max_rpm)` — then materialize any derived recipe onto a tool in one click.
4. **Machinability Advisor Mismatch Fix & Machine Switching:** Catch and fix material-preset mismatches atomically (`Apply Safe Fix`) and switch machines via the guided **Switch Machine** dialog while keeping global cutters available.

![Aluminum 6063-T5 Deep Helical Bore & Bar Trim — Zero Critical Advisor Alerts](../images/samples/aluminum-6063-deep-bore/hero.png)

---

## 2. Prerequisites & Starter Projects

Launch the built-in **Aluminum 6063-T5 Deep Helical Bore & Bar Trim** showcase on **Makera Carvera Air**, which pairs an exact canonical preset (Op 1) side-by-side with an **`Auto (Derived)`** preset (Op 2):

```bash
chip-gui --sample aluminum-6063-deep-bore
```

You can also inspect the two new soft-material built-in showcases to see `Epoxy / Tooling Board` and `Machinable Wax` running on `Auto (Derived)` presets:

- `chip-gui --sample rotary-crankshaft-fixture` (**Epoxy / Tooling Board**, `epoxy-tooling-board` on **Makera Carvera Air**)
- `chip-gui --sample rotary-b-axis-fixture` (**Machinable Wax**, `machinable-wax` on **Makera Z1**)

*(See also [Sample Gallery: Aluminum 6063-T5 Deep Helical Bore & Bar Trim](../samples/aluminum-6063-deep-bore.md).)*

---

## 3. Step-by-Step GUI Walkthrough

### Step 1 — Navigate the Unified Global Tool Library (`Tools -> Tool Library...`)

1. Open **`Tools -> Tool Library...`** (or click **`Tools`** in the top toolbar).
2. Notice the three top filter pills and live search bar:
   - **`All Tools`:** Shows every built-in cutter across all machine catalogs plus your custom cutters — **every cutter is usable on every machine**.
   - **`Preferred for Makera Carvera Air`** *(tracks the active machine)*: Highlights the curated starter cutters shipped for the active machine (e.g., Carvera `1/8"` 1FL O-flutes, ball mills, and engravers).
   - **`My Custom Tools`:** Your personal editable cutters persisted in `$CONFIG_DIR/chipcutter/default.tools.toml` (e.g., `~/.config/chipcutter/default.tools.toml` on Linux). Built-in catalog tools are strictly read-only so application upgrades stay clean.
3. Try the live search box (e.g. type `O-Flute` or `3.175`) to filter across tool names, vendors, and cutter kinds instantaneously.
4. Select any built-in cutter and click **`Clone to My Custom Tools`** to create an editable copy (`T<n>`) in `My Custom Tools`, then open its **Cutting Presets** tab:
   - Click **`+ Add Preset`** and pick a target alloy from the categorized **13-material `ComboBox`**. ChipCutter stores both the canonical `material_id` (e.g. `aluminum-6063-t5`) and display name so matching never depends on fragile free-text parsing.

![Unified Global Tool Library Modal — All Tools, Preferred for Machine, & My Custom Tools](../images/tutorials/30-global-tool-library-auto-presets/01-global-tool-library.png)

### Step 2 — Inspect Project Material & Honest `PresetMatchQuality` Summary

1. Click the root **Project** node in the **CAM Browser** (or open **`Edit -> Project Properties...`**).
2. Review **`Target CNC Machine = Makera Carvera Air`** (`1,000–13,000 RPM`, `200 W`) and **`Workpiece Material = Aluminum 6063-T5 Extrusion`** (`aluminum-6063-t5`, `u_s = 0.85 J/mm³`, `K_c = 850 N/mm²`, `h_min = 0.010 mm`, `Air Blast [Weld Risk]`).
3. Inspect the **`Preset Match Summary`** breakdown right underneath the material picker:
   - **`Matches` (`Exact`):** Operation's preset has the exact canonical `material_id` (`aluminum-6063-t5`) or uses `Auto (Derived)`.
   - **`Family` (`FamilyFallback`):** Operation uses a preset from the same material category (e.g. `6061-T6` preset on a `6063-T5` project).
   - **`Mismatch`:** Operation uses a preset from an unrelated material family (e.g. `Machinable Wax` on an `Aluminum` project).
4. Try temporarily switching **Workpiece Material** to **`Epoxy / Tooling Board`** (`epoxy-tooling-board`) and observe how the summary updates immediately. Clicking **`Apply Matching Presets to Ops`** updates every operation's `preset_id` to the best match — switching unmatched tools cleanly to **`Auto (Derived)`** while **never clobbering** explicit user `feed_overrides`! Press **`Ctrl+Z`** to undo back to `Aluminum 6063-T5 Extrusion`.

![Project Inspector — Aluminum 6063-T5 Extrusion & Honest Preset Match Summary](../images/tutorials/30-global-tool-library-auto-presets/02-project-material-summary.png)

### Step 3 — Compare Exact Canonical Preset vs. `Auto (Derived)` & `+ Save Preset`

1. Select **Op 1 — Bar-End Perimeter Trim (`Contour2D`)** and open **`Operation Inspector -> [Tool]`**:
   - Assigned tool: **`T2 — 3.175mm (1/8") x 25mm 1FL O-Flute Flat`** (`28 mm` stickout, `L/D = 8.8x`).
   - Assigned preset: **`carvera_al6063_deep`**, showing a green **`Matches`** badge because its `material_id` equals `aluminum-6063-t5`.

![Op 1 — Bar-End Perimeter Trim (6063-T5 Exact Preset)](../images/samples/aluminum-6063-deep-bore/op_01_bar_trim.png)

2. Now select **Op 2 — Deep `Ø5 × 20 mm` Helical Bore (`DrillBore`)** and open **`Operation Inspector -> [Tool]`**:
   - Assigned preset: **`Auto (Derived from Aluminum 6063-T5 Extrusion)`** (serialized as `preset_id = "__auto_material__"`).
   - ChipCutter dynamically computes RPM (clamped to Carvera Air's `13,000 RPM` ceiling — or up to `24,000 RPM` if you switch to **Milo v1.5**!), chipload, feedrate, axial stepdown, radial stepover, and recommended coolant straight from the tool geometry and material physics profile.
   - Click **`+ Save Preset`** next to the preset dropdown whenever you want to freeze and materialize an `Auto (Derived)` recipe into a permanent authored preset on that cutter (reversible via `Ctrl+Z`).

![Op 2 — Deep Ø5x20mm Helical Through-Bore (Auto Derived + Inner-Arc Feed Comp)](../images/tutorials/30-global-tool-library-auto-presets/03-auto-derived-preset-op2.png)

### Step 4 — Trigger & Fix a Material-Preset Mismatch with the Machinability Advisor

1. On **Op 1**, intentionally pick an unrelated preset (such as a `Machinable Wax` or `Hardwood` preset) from the preset dropdown:
   - Notice the **`Mismatch`** badge appears immediately next to the preset selector, alongside quick **`Use Derived`** and **`+ Save Preset`** buttons.
   - Scroll down to **`Machinability & Safety`**: the **Machinability Advisor** flags the material-preset mismatch and shows its computed cutting load / deflection impact.
2. Click **`Apply Safe Fix`** (atomic Undo!) to switch the operation safely back to a matching or `Auto (Derived)` preset and clear the advisory in one click.

### Step 5 — Guided Machine Switching with Global Tool Availability

1. Open **`Edit -> Project Properties...`** (or **`Machine -> Switch Machine...`**) and switch from **`Makera Carvera Air`** (`13,000 RPM`) to **`Millennium Machines Milo v1.5`** (`24,000 RPM`) or **`Makera Z1`**.
2. In the guided **Switch Machine** dialog:
   - Review the per-tool compatibility table: you can either swap to the new machine's preferred cutters OR keep your existing global cutters (since every tool in the Global Tool Library works on any machine) while `Auto (Derived)` presets automatically re-clamp RPM/feeds to the new machine's spindle limits.
   - Click **`Cancel`** (or **`Ctrl+Z`** after testing) to keep the Carvera Air baseline.

---

## 4. Reference: All 13 Built-In Workpiece Materials

| Canonical `material_id` | Display Name | Category | `u_s` (`J/mm³`) | `K_c` (`N/mm²`) | `h_min` (`mm`) | `V_c` (`m/min`) |
|---|---|---|---:|---:|---:|---:|
| `aluminum-6061-t6` | Aluminum 6061-T6 | Aluminum | `0.75` | `750` | `0.0080` | `120–350` |
| `aluminum-6063-t5` | Aluminum 6063-T5 Extrusion | Aluminum | `0.85` | `850` | `0.0100` | `90–260` |
| `aluminum-7075-t6` | Aluminum 7075-T6 | Aluminum | `0.90` | `900` | `0.0070` | `110–320` |
| `brass-c360` | Brass C360 (Free-Machining) | Non-Ferrous Metal | `0.95` | `950` | `0.0060` | `80–220` |
| `acetal-delrin` | Acetal / Delrin (POM) | Engineering Plastic | `0.25` | `250` | `0.0120` | `120–350` |
| `acrylic-pmma` | Acrylic (PMMA) | Engineering Plastic | `0.30` | `300` | `0.0150` | `100–300` |
| `hdpe-plastic` | HDPE / Engineering Plastic | Engineering Plastic | `0.22` | `220` | `0.0150` | `120–360` |
| `machinable-wax` | Machinable Wax | Engineering Plastic | `0.08` | `80` | `0.0150` | `150–450` |
| `hardwood-plywood` | Hardwood / Baltic Birch Plywood | Wood & Sheet Goods | `0.15` | `150` | `0.0150` | `150–450` |
| `mdf` | MDF / Softwood | Wood & Sheet Goods | `0.12` | `120` | `0.0180` | `180–500` |
| `g10-carbon-fiber` | G10 / FR4 / Carbon Fiber | Composite / PCB | `0.55` | `550` | `0.0080` | `60–180` |
| `epoxy-tooling-board` | Epoxy / Tooling Board | Composite / PCB | `0.20` | `200` | `0.0120` | `140–420` |
| `mild-steel-1018` | Mild Steel 1018 | Steel | `2.60` | `2600` | `0.0080` | `50–140` |

---

## 5. Generate (`Ctrl+G`) & Simulation Verification

1. Press **`Ctrl+G`** to regenerate Op 1 and Op 2 on `aluminum-6063-deep-bore`.
2. Open the **`Diagnostics & Log`** dock and confirm **`0 Critical`** Machinability Advisor alerts across both the bar-end trim and the deep `Ø5 × 20 mm` helical through-bore (with **`Inner-Arc Feed Comp`** and **`Chip-Clear Retract`** active).
3. Run 3D Simulation and verify **`0 Crashes`** and **`0 Gouges`**.

![Diagnostics & Log Setup-Wide Machinability Table & Tri-Dexel Simulation](../images/tutorials/30-global-tool-library-auto-presets/04-advisor-and-simulation.png)

---

## 6. Post-Processing & Troubleshooting

1. Post Setup 1 (`grbl` or `grblhal_atc`) and inspect the header comments: each tool's effective RPM and cutting feedrate reflect either the exact canonical `carvera_al6063_deep` preset (Op 1) or the Carvera-clamped `Auto (Derived)` values (Op 2).

### Troubleshooting

- **"Why can't I edit a built-in cutter directly?"** — Built-in tool catalogs are strictly read-only so ChipCutter updates can improve presets cleanly without overwriting your shop data. Click **`Clone to My Custom Tools`** to save an editable copy in `default.tools.toml`.
- **"My custom tool doesn't appear under `Preferred for <Machine>`."** — Custom tools always appear under **`All Tools`** and **`My Custom Tools`** (and are selectable in every operation's `[Tool]` picker regardless of active machine).
- **"`Apply Matching Presets to Ops` didn't change my manually tuned feedrate."** — By design! Explicit per-operation `feed_overrides` are preserved unless you clear overrides explicitly (`Clear Overrides` in `[Tool]` or `--clear-overrides` in the CLI).

---

## 7. Headless CLI Equivalent (`chipcutter`)

```bash
# 1. List the unified global tool library (all tools vs. preferred for Carvera Air)
chipcutter tools list --machine carvera-air --json
chipcutter tools list --machine carvera-air --preferred-only --json

# 2. List all 13 built-in workpiece materials & physics constants
chipcutter tools materials --json

# 3. Export the aluminum-6063-deep-bore showcase and test preset matching & derivation
chipcutter generate-sample-step /tmp/al6063.chip.toml --tutorial aluminum-6063-deep-bore

# Inspect best preset match for a project tool (with physics derivation fallback)
chipcutter tools match-preset --project /tmp/al6063.chip.toml \
  --tool T2 --material epoxy-tooling-board --derive-if-mismatch --json

# Or inspect against a machine catalog directly (use --machine without --project)
chipcutter tools match-preset --machine carvera-air \
  --tool T1 --material machinable-wax --derive-if-mismatch --json

# Materialize a permanent physics-derived preset onto T2
chipcutter tools preset add --project /tmp/al6063.chip.toml \
  --tool T2 --material-id epoxy-tooling-board --derive --machine carvera-air --json

# Switch Op 2 explicitly to dynamic Auto (Derived) (__auto_material__)
chipcutter op edit /tmp/al6063.chip.toml --op 1 --preset auto --json

# Gate cutting physics headlessly (exit non-zero on any Critical advisor finding)
chipcutter validate /tmp/al6063.chip.toml --physics --strict-physics --json
```

---

## Next Steps

- Continue to [Tutorial 31: Overhang-Safe Milling, Face-Anchored Sketches, Multi-Body Filtering, Boss Clearing, & Imported 3D Fixtures](31-overhang-safe-milling-and-advanced-cad.md).
- Revisit [Tutorial 15: Machine Definitions, Per-Machine Tool Sets, & Sharing](15-machine-definitions-tool-sets.md) and [Tutorial 26: Aluminum 6063-T5 Extrusions, Deep Helical Bore Safety, & Custom Post Profiles](26-aluminum-6063-helical-bore-safety.md) for deep helical boring physics and custom `.post.toml` workflows.
