use chip_mcp::{ResourceDefinition, ToolAnnotations, ToolDefinition};
use serde_json::json;

use super::URI_GUI_STATE;

/// Returns the 7 live desktop GUI extension tool definitions exposed exclusively by [`super::GuiMcpBackend`].
#[must_use]
pub fn gui_tool_definitions() -> Vec<ToolDefinition> {
    let ro = Some(ToolAnnotations {
        read_only_hint: Some(true),
        destructive_hint: Some(false),
        idempotent_hint: Some(true),
        open_world_hint: Some(false),
    });
    let ui_edit = Some(ToolAnnotations {
        read_only_hint: Some(false),
        destructive_hint: Some(false),
        idempotent_hint: Some(true),
        open_world_hint: Some(false),
    });
    let doc_edit = Some(ToolAnnotations {
        read_only_hint: Some(false),
        destructive_hint: Some(false),
        idempotent_hint: Some(false),
        open_world_hint: Some(false),
    });

    vec![
        ToolDefinition {
            name: "gui_get_session_state".to_string(),
            description: "Inspect live ChipCutter desktop GUI state: active project path, unsaved dirty flag, active setup/op/inspector focus, 3D viewport camera pose, layer visibility toggles, simulation status, and undo/redo depths.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            annotations: ro.clone(),
        },
        ToolDefinition {
            name: "gui_set_camera".to_string(),
            description: "Set the live 3D viewport camera using a standard view preset ('iso', 'top', 'bottom', 'front', 'back', 'right', 'left', 'setup_top', 'sketch', 'fit'), explicit eye_mm/target_mm coordinates, distance_mm, or orthographic projection toggle.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "view": {
                        "type": "string",
                        "description": "Named view preset: iso, top, bottom, front, back, right, left, setup_top, sketch, or fit."
                    },
                    "fit": {
                        "type": "boolean",
                        "description": "When true, frames the active part/stock cleanly inside the 3D viewport."
                    },
                    "eye_mm": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Explicit camera eye position [x, y, z] in world mm."
                    },
                    "target_mm": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Explicit camera look-at target [x, y, z] in world mm."
                    },
                    "eye": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Alias for eye_mm."
                    },
                    "target": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Alias for target_mm."
                    },
                    "distance_mm": {
                        "type": "number",
                        "description": "Camera orbit distance from target_mm in mm."
                    },
                    "orthographic": {
                        "type": "boolean",
                        "description": "true for parallel orthographic projection, false for perspective."
                    }
                },
                "additionalProperties": false
            }),
            annotations: ui_edit.clone(),
        },
        ToolDefinition {
            name: "gui_set_visibility".to_string(),
            description: "Selectively toggle live 3D viewport visibility layers (toolpaths/paths, rapids, stock, fixtures, ghost_part/ghost, sim_stock/sim, sim_cutter, sim_heatmap/heatmap, cutting_speed_heatmap, finish_heatmap, reach_heatmap, z_planes, grid). Only keys supplied in arguments are modified.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "toolpaths": { "type": "boolean" },
                    "paths": { "type": "boolean" },
                    "rapids": { "type": "boolean" },
                    "stock": { "type": "boolean" },
                    "fixtures": { "type": "boolean" },
                    "ghost_part": { "type": "boolean" },
                    "ghost": { "type": "boolean" },
                    "sim_stock": { "type": "boolean" },
                    "sim": { "type": "boolean" },
                    "sim_cutter": { "type": "boolean" },
                    "sim_heatmap": { "type": "boolean" },
                    "heatmap": { "type": "boolean" },
                    "cutting_speed_heatmap": { "type": "boolean" },
                    "finish_heatmap": { "type": "boolean" },
                    "reach_heatmap": { "type": "boolean" },
                    "z_planes": { "type": "boolean" },
                    "grid": { "type": "boolean" }
                },
                "additionalProperties": false
            }),
            annotations: ui_edit.clone(),
        },
        ToolDefinition {
            name: "gui_focus_item".to_string(),
            description: "Focus a Project, Setup, Operation, Sketch, Model, Fixture, Keep-Out, or Tool node in the desktop Project Tree and right-hand Inspector, optionally switching the active sub-tab.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "kind": {
                        "type": "string",
                        "enum": ["project", "setup", "operation", "op", "sketch", "model", "fixture", "keepout", "tool"],
                        "description": "Item category to focus."
                    },
                    "setup": {
                        "description": "Optional Setup ID, name, or 0-based index (defaults to active setup)."
                    },
                    "id": {
                        "description": "Target item ID, name, tool number, or 0-based index."
                    },
                    "index": {
                        "type": "integer",
                        "minimum": 0,
                        "description": "Optional explicit 0-based item index."
                    },
                    "tab": {
                        "type": "string",
                        "description": "Optional sub-tab ('wcs'|'stock'|'fixtures'|'rotary'|'heights' for setup; 'tool'|'geometry'|'heights'|'passes'|'linking' for operation)."
                    }
                },
                "required": ["kind"],
                "additionalProperties": false
            }),
            annotations: ui_edit.clone(),
        },
        ToolDefinition {
            name: "gui_capture_viewport".to_string(),
            description: "Render the current live 3D CAD/CAM viewport offscreen via wgpu and return a base64 PNG image content block alongside camera and dimension metadata.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "width": {
                        "type": "integer",
                        "minimum": 64,
                        "maximum": 1920,
                        "description": "Output image width in pixels (default 800, clamped 64..=1920)."
                    },
                    "height": {
                        "type": "integer",
                        "minimum": 64,
                        "maximum": 1080,
                        "description": "Output image height in pixels (default 600, clamped 64..=1080)."
                    }
                },
                "additionalProperties": false
            }),
            annotations: ro,
        },
        ToolDefinition {
            name: "gui_undo_redo".to_string(),
            description: "Invoke atomic Undo or Redo against the live desktop GUI UndoHistory stack and return updated history depths and dirty status.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["undo", "redo"],
                        "description": "History action to perform ('undo' or 'redo')."
                    }
                },
                "required": ["action"],
                "additionalProperties": false
            }),
            annotations: doc_edit,
        },
        ToolDefinition {
            name: "gui_open_gcode_backplot".to_string(),
            description: "Switch the live desktop GUI into isolated G-Code Backplot Mode for an external G-code file (`gcode_path`) or inline program (`gcode_text`), running non-blocking Tri-Dexel verification without mutating the active CAM project.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "gcode_path": {
                        "type": "string",
                        "description": "Path to external G-code file (.nc/.ngc/.tap/.gcode/.cnc); mutually exclusive with gcode_text."
                    },
                    "gcode_text": {
                        "type": "string",
                        "description": "Inline G-code program text; mutually exclusive with gcode_path."
                    },
                    "tools": {
                        "description": "Optional per-T# cutter geometry overrides (array of specs or map keyed by T#)."
                    },
                    "stock": {
                        "description": "Optional raw stock spec: 'auto' or {mode: 'auto'|'box'|'box_centered'|'cylinder', ...}."
                    },
                    "target_path": {
                        "type": "string",
                        "description": "Optional path to reference 3D target CAD/mesh model for Rule 2 target gouge checks."
                    },
                    "engine": {
                        "type": "string",
                        "enum": ["tri-dexel", "tri_dexel", "heightmap"],
                        "description": "Volumetric simulation engine (default 'tri-dexel')."
                    },
                    "resolution": {
                        "type": "string",
                        "enum": ["standard", "fine", "ultra"],
                        "description": "Simulation resolution tier (default 'standard')."
                    },
                    "backend": {
                        "type": "string",
                        "enum": ["auto", "cpu", "gpu"],
                        "description": "Compute backend (default 'auto')."
                    },
                    "strict": {
                        "type": "boolean",
                        "description": "When true, treat any warning as failure in the returned summary."
                    },
                    "wait_for_completion": {
                        "type": "boolean",
                        "description": "Wait for background backplot verification to finish before replying (default true)."
                    }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                read_only_hint: Some(false),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            }),
        },
        ToolDefinition {
            name: "gui_select_model".to_string(),
            description: "Select a 3D model (and optional multi-body STEP solid body index) in the desktop Project Browser and Model Properties inspector.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "model_id": { "type": "string", "description": "Target ModelEntry ID." },
                    "body_index": { "type": "integer", "description": "Optional 0-based STEP solid body index to focus." }
                },
                "required": ["model_id"],
                "additionalProperties": false
            }),
            annotations: ui_edit.clone(),
        },
        ToolDefinition {
            name: "gui_focus_setup_part".to_string(),
            description: "Select a Setup and focus a specific part model or STEP solid body inside Setup Inspector's Parts & Placement controls (optionally toggling the 3D transform gizmo).".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "setup": { "type": "string", "description": "Optional Setup ID, name, or 0-based index (defaults to active Setup)." },
                    "model_id": { "type": "string", "description": "Target part model ID." },
                    "body_index": { "type": "integer", "description": "Optional 0-based STEP solid body index." },
                    "enable_gizmo": { "type": "boolean", "description": "Optional flag to enable or disable the 3D part transform gizmo." }
                },
                "required": ["model_id"],
                "additionalProperties": false
            }),
            annotations: ui_edit,
        },
    ]
}

/// Static resource metadata for `chipcutter://gui/state`.
#[must_use]
pub fn gui_state_resource_definition() -> ResourceDefinition {
    ResourceDefinition {
        uri: URI_GUI_STATE.to_string(),
        name: "Live Desktop GUI Session State".to_string(),
        description: "Live JSON snapshot of the open ChipCutter desktop workspace (project path, dirty flag, active setup/inspector focus, camera pose, visibility toggles, simulation state, and undo/redo depths).".to_string(),
        mime_type: "application/json".to_string(),
    }
}
