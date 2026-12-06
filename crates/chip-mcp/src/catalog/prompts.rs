//! Guided CNC machinist prompt catalog (`specs/13-mcp-automation.md` §6).

use serde_json::Value;

use crate::protocol::{McpError, PromptArgument, PromptDefinition, PromptMessage};

/// Returns the 4 guided machinist prompts shared across headless and GUI MCP servers.
#[must_use]
pub fn core_prompt_definitions() -> Vec<PromptDefinition> {
    vec![
        PromptDefinition {
            name: "setup-new-part".to_string(),
            description: "Guide an AI machinist through inspecting a 3D STEP/mesh or 2D vector part, setting machine/material/stock/WCS/workholding, planning strategies, and verifying toolpaths safely.".to_string(),
            arguments: vec![
                PromptArgument {
                    name: "model_path".to_string(),
                    description: "Optional path to STEP/STL/OBJ/3MF/DXF/SVG file to inspect.".to_string(),
                    required: false,
                },
                PromptArgument {
                    name: "machine".to_string(),
                    description: "Optional target CNC machine ID (e.g. milo-1.5, carvera, generic).".to_string(),
                    required: false,
                },
                PromptArgument {
                    name: "material".to_string(),
                    description: "Optional workpiece material ID (e.g. aluminum-6061-t6, brass-c360).".to_string(),
                    required: false,
                },
            ],
        },
        PromptDefinition {
            name: "diagnose-machinability".to_string(),
            description: "Diagnose cutter reach, tight internal corners, flute/stickout limits, spindle load, deflection, chip-thinning, and height hierarchy issues on the active project.".to_string(),
            arguments: vec![
                PromptArgument {
                    name: "setup".to_string(),
                    description: "Optional Setup ID or name to focus diagnostics on.".to_string(),
                    required: false,
                },
                PromptArgument {
                    name: "op".to_string(),
                    description: "Optional Operation ID or name to inspect closely.".to_string(),
                    required: false,
                },
            ],
        },
        PromptDefinition {
            name: "verify-and-post".to_string(),
            description: "Run the complete ChipCutter pre-flight safety gate (advisor_check -> validate -> generate -> simulate -> build_gcode) before posting G-code to a machine.".to_string(),
            arguments: vec![
                PromptArgument {
                    name: "output_dir".to_string(),
                    description: "Target directory for verified G-code output files.".to_string(),
                    required: false,
                },
                PromptArgument {
                    name: "post".to_string(),
                    description: "Optional post-processor profile ID override (e.g. grbl, linuxcnc).".to_string(),
                    required: false,
                },
            ],
        },
        PromptDefinition {
            name: "two-sided-flip-setup".to_string(),
            description: "Plan and build a two-sided Op-1 / Op-2 machining workflow using either dowel flip-jig, modular fixture-plate dowel flip wizard, or contoured soft jaws with volumetric stock carryover.".to_string(),
            arguments: vec![
                PromptArgument {
                    name: "method".to_string(),
                    description: "Preferred flip strategy: vise-soft-jaws, dowel-flip-jig, or plate-flip-wizard.".to_string(),
                    required: false,
                },
                PromptArgument {
                    name: "flip_axis".to_string(),
                    description: "Flip axis: x or y (default x).".to_string(),
                    required: false,
                },
            ],
        },
    ]
}

fn opt_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Renders one of the 4 core machinist prompts with caller-supplied arguments.
pub fn render_core_prompt(name: &str, args: &Value) -> Result<Vec<PromptMessage>, McpError> {
    match name {
        "setup-new-part" => {
            let model = opt_str(args, "model_path").unwrap_or("<model_path>");
            let machine = opt_str(args, "machine").unwrap_or("generic");
            let material = opt_str(args, "material").unwrap_or("aluminum-6061-t6");
            let text = format!(
                "You are setting up a new CNC part in ChipCutter.\n\
                 Target model: {model}\n\
                 Target machine: {machine}\n\
                 Target material: {material}\n\n\
                 Follow this exact safety-first workflow:\n\
                 1. Inspect geometry first using `cad_inspect` and `measure` (with `mode: \"entities\"`) to identify overall bounds, planar pockets/faces, bore diameters, and depths in exact f64 mm.\n\
                 2. Create or update the project (`project_new` or `project_set_properties`) with machine `{machine}` and material `{material}`, and attach the model (`project_models` / `cad_import_mesh` / `cad_import_2d`).\n\
                 3. Configure Setup stock (`setup_set_stock`), WCS origin (`setup_set_wcs`), model pose if needed (`setup_set_model_pose`), and physical workholding (`workholding_add`).\n\
                 4. Run `reach_analyze` against candidate cutters to verify internal corner radii, flute length (LOC), and stickout clearance before adding operations.\n\
                 5. Add roughing, semi-finishing, drilling, and finishing operations (`op_add`, `op_select`) with `preset: \"auto\"` (or exact material preset) and verified Z-height hierarchy (`Clearance >= Retract >= Feed >= Top >= Bottom`).\n\
                 6. Run `advisor_check`, `validate` (`generate: true`, `strict_physics: true`), and `simulate` (use `engine: \"tri-dexel\"` for undercuts, tilted stock, or carryover) and confirm 0 critical crashes, 0 gouges, and 0 fixture collisions."
            );
            Ok(vec![PromptMessage::user_text(text)])
        }
        "diagnose-machinability" => {
            let setup = opt_str(args, "setup").unwrap_or("(all setups)");
            let op = opt_str(args, "op").unwrap_or("(all operations)");
            let text = format!(
                "Diagnose machinability and cutting-physics safety for the active ChipCutter project.\n\
                 Scope: setup={setup}, op={op}\n\n\
                 Steps:\n\
                 1. Read `chipcutter://project/summary` and inspect target setup/operations via `setup_inspect` and `op_inspect`.\n\
                 2. Run `reach_analyze` to identify tight internal corners (R_part < R_tool), narrow blocked slots/holes, and flute/stickout reach violations.\n\
                 3. Run `advisor_check` (and `validate` with `physics: true`) to evaluate spindle power load %, MRR, cantilever tool deflection, chip-thinning/rubbing, and helical plunge hazards.\n\
                 4. Summarize every Critical and Warning finding with concrete root causes (tool diameter, LOC, stickout, stepdown/stepover, RPM/feed, or height hierarchy) and recommend safe fixes (or apply via `advisor_fix` when write access is enabled)."
            );
            Ok(vec![PromptMessage::user_text(text)])
        }
        "verify-and-post" => {
            let out_dir = opt_str(args, "output_dir").unwrap_or("out");
            let post = opt_str(args, "post").unwrap_or("(setup default)");
            let text = format!(
                "Execute ChipCutter's mandatory pre-flight verification gate before posting G-code.\n\
                 Output directory: {out_dir}\n\
                 Post profile: {post}\n\n\
                 Mandatory sequence (stop immediately if any critical gate fails):\n\
                 1. Run `advisor_check` with `strict: true` and resolve any Critical physics hazards.\n\
                 2. Run `validate` with `generate: true`, `physics: true`, and `strict_physics: true`.\n\
                 3. Run `simulate` (use `engine: \"tri-dexel\"` and `all_setups: true` when multi-setup carryover, undercuts, or tilted stock exist) and confirm `critical_error_count == 0` (0 rapid crashes, 0 shank/holder crashes, 0 gouges, 0 fixture collisions).\n\
                 4. Only after all safety gates pass, call `build_gcode` with `output_dir: \"{out_dir}\"` and report the emitted G-code filenames, cycle times, and tool list."
            );
            Ok(vec![PromptMessage::user_text(text)])
        }
        "two-sided-flip-setup" => {
            let method = opt_str(args, "method").unwrap_or("plate-flip-wizard");
            let flip_axis = opt_str(args, "flip_axis").unwrap_or("x");
            let text = format!(
                "Design and verify a two-sided Op-1 / Op-2 CNC workflow in ChipCutter.\n\
                 Preferred method: {method}\n\
                 Flip axis: {flip_axis}\n\n\
                 Steps:\n\
                 1. Inspect the part via `project_info` and `measure` (`mode: \"entities\"`) to confirm part thickness, datum features, and which faces belong to Op-1 vs Op-2.\n\
                 2. Use `workholding_wizard` (`wizard: \"{method}\"`, `flip_axis: \"{flip_axis}\"`) or configure Op-1 + Op-2 setups explicitly with `setup_manage`, `setup_set_wcs`, and `setup_set_model_pose` (`carryover_from_setup_id` pointing from Op-2 to Op-1).\n\
                 3. Verify that fixture clamps/pins/jaws clear all Op-1 and Op-2 toolpaths and add shared keep-out regions (`keepout_manage`) where needed.\n\
                 4. Run `validate` (`generate: true`, `strict_physics: true`) followed by `simulate` with `engine: \"tri-dexel\"` and `all_setups: true` to verify volumetric stock carryover and cumulative error metrology across both sides."
            );
            Ok(vec![PromptMessage::user_text(text)])
        }
        other => Err(McpError::PromptNotFound(format!(
            "unknown prompt '{other}'"
        ))),
    }
}
