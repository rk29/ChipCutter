//! Declarative MCP tool schemas, static resources, resource templates, and guided machinist prompts
//! shared across standalone headless (`HeadlessMcpBackend`) and embedded GUI (`GuiMcpBackend`) modes.

pub mod prompts;
pub mod resources;
pub mod tools_schema;

use serde_json::Value;

pub use prompts::{core_prompt_definitions, render_core_prompt};
pub use resources::{core_resource_templates, core_static_resources};
pub use tools_schema::core_tool_definitions;

/// Pure mutation-classification helper returning `true` when invoking `tool_name` with `args`
/// mutates project state, user config libraries, or writes files to disk.
///
/// Used by callers such as `chip-gui`'s MCP bridge so non-mutating actions on mixed tools
/// (e.g. `project_models(action="list")`, `project_swap_machine(dry_run=true)`,
/// `tools_manage(action="list"|"inspect")`, `machines_manage(action="list"|"inspect")`)
/// skip spurious dirty-propagation, Undo snapshots, and viewport re-sync.
#[must_use]
pub fn tool_mutates_project(tool_name: &str, args: &Value) -> bool {
    let action = args
        .get("action")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");

    match tool_name {
        // Strictly read-only inspection, analysis, calculation, and validation tools
        "project_open" | "project_info" | "cad_inspect" | "measure" | "reach_analyze"
        | "sketch_list" | "sketch_inspect" | "setup_list" | "setup_inspect"
        | "workholding_list" | "tools_list" | "tools_inspect" | "tools_calc"
        | "tools_match_preset" | "materials_list" | "op_list" | "op_inspect"
        | "toolpath_inspect" | "advisor_check" | "validate" => false,

        // In-memory execution unless a file export path is requested
        "generate" => args
            .get("emit_cl_path")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty()),
        "simulate" | "verify_gcode" => {
            args.get("export_stock_stl")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.trim().is_empty())
                || args
                    .get("report_path")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty())
        }

        // Mixed read/write management tools: distinguish inspection actions from mutations/exports
        "project_models" => !matches!(action, "list"),
        "setup_pattern_parts" => !matches!(action, "list"),
        "sketch_manage" => !matches!(action, "list" | "inspect" | "extract_features"),
        "keepout_manage" => !matches!(action, "list"),
        "tools_manage" | "machines_manage" | "posts_manage" => {
            !matches!(action, "list" | "inspect")
        }
        "samples_manage" => !matches!(action, "list"),
        "project_swap_machine" => !args
            .get("dry_run")
            .and_then(Value::as_bool)
            .unwrap_or(false),

        // All other authoring, fixing, building, and archive tools mutate state or write files
        _ => true,
    }
}
