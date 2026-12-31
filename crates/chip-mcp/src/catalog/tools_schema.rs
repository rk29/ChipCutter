//! Complete JSON Schema Draft 2020-12 definitions for all 56 core CAM tools
//! (`specs/13-mcp-automation.md` §6).

use serde_json::{Value, json};

use crate::protocol::{ToolAnnotations, ToolDefinition};

fn ro_annotations() -> Option<ToolAnnotations> {
    Some(ToolAnnotations {
        read_only_hint: Some(true),
        destructive_hint: Some(false),
        idempotent_hint: Some(true),
        open_world_hint: Some(false),
    })
}

fn rw_annotations(destructive: bool) -> Option<ToolAnnotations> {
    Some(ToolAnnotations {
        read_only_hint: Some(false),
        destructive_hint: Some(destructive),
        idempotent_hint: Some(false),
        open_world_hint: Some(false),
    })
}

fn merge_props(mut base: Value, extra: Value) -> Value {
    if let (Some(b), Value::Object(e)) = (base.as_object_mut(), extra) {
        for (k, v) in e {
            b.insert(k, v);
        }
    }
    base
}

fn tool(
    name: &str,
    description: &str,
    properties: Value,
    required: &[&str],
    annotations: Option<ToolAnnotations>,
) -> ToolDefinition {
    let mut schema = json!({
        "type": "object",
        "properties": properties,
        "additionalProperties": false
    });
    if !required.is_empty()
        && let Some(obj) = schema.as_object_mut()
    {
        obj.insert(
            "required".to_string(),
            Value::Array(
                required
                    .iter()
                    .map(|r| Value::String((*r).to_string()))
                    .collect(),
            ),
        );
    }
    ToolDefinition {
        name: name.to_string(),
        description: description.to_string(),
        input_schema: schema,
        annotations,
    }
}

fn tool_open(
    name: &str,
    description: &str,
    properties: Value,
    required: &[&str],
    annotations: Option<ToolAnnotations>,
) -> ToolDefinition {
    let mut schema = json!({
        "type": "object",
        "properties": properties
    });
    if !required.is_empty()
        && let Some(obj) = schema.as_object_mut()
    {
        obj.insert(
            "required".to_string(),
            Value::Array(
                required
                    .iter()
                    .map(|r| Value::String((*r).to_string()))
                    .collect(),
            ),
        );
    }
    ToolDefinition {
        name: name.to_string(),
        description: description.to_string(),
        input_schema: schema,
        annotations,
    }
}

/// Returns all 56 core CAM tool definitions shared between standalone headless and GUI MCP modes.
#[must_use]
pub fn core_tool_definitions() -> Vec<ToolDefinition> {
    vec![
        // ── 1. Project & Models (7) ────────────────────────────────────────────
        tool(
            "project_new",
            "Create a new in-memory (and optionally saved) schema_version=3 ChipCutter project (3D or Pure-2D sheet) with machine, workpiece material, and stock defaults.",
            json!({
                "name": { "type": "string", "description": "Project display name." },
                "output_path": { "type": "string", "description": "Optional .chip.toml path to write immediately." },
                "units": { "type": "string", "enum": ["mm", "in"], "description": "Display units (default 'mm')." },
                "machine": { "type": "string", "description": "Target machine preset ID (e.g. 'generic', 'milo-1.5', 'carvera'; mutually exclusive with machine_file)." },
                "machine_id": { "type": "string", "description": "Alias for 'machine' preset ID (mutually exclusive with machine_file)." },
                "machine_file": { "type": "string", "description": "Explicit relative external .machine.toml path (mutually exclusive with machine / machine_id)." },
                "material": { "type": "string", "description": "Workpiece material ID (e.g. 'aluminum-6061-t6', 'brass-c360')." },
                "pure_2d": { "type": "boolean", "description": "Initialize as a Pure-2D sheet job." },
                "stock_x": { "type": "number", "description": "FixedBox stock X width in mm (with stock_y)." },
                "stock_y": { "type": "number", "description": "FixedBox stock Y depth in mm (with stock_x)." },
                "stock_z": { "type": "number", "description": "Stock/sheet thickness Z in mm (default 12.0)." },
                "z_align": { "type": "string", "enum": ["top", "center", "bottom", "offset_from_top", "center_z", "offset_from_bottom"], "description": "Optional FixedBox Z alignment (defaults to top-aligned policy)." },
                "stock_diameter": { "type": "number", "description": "FixedCylinder stock diameter in mm (with stock_length)." },
                "stock_length": { "type": "number", "description": "FixedCylinder stock length in mm (with stock_diameter)." },
                "stock_axis": { "type": "string", "enum": ["x", "y", "z"], "description": "Optional FixedCylinder axis (defaults to target machine rotary axis or Z)." },
                "enable_rotary": { "type": "boolean", "description": "Explicitly enable 4th-axis rotary mode on the initial setup." }
            }),
            &[],
            rw_annotations(false),
        ),
        tool(
            "project_open",
            "Open an existing .chip.toml project or .chipz bundle into the active MCP session and load its primary CAD/mesh asset.",
            json!({
                "path": { "type": "string", "description": "Path to .chip.toml project file or .chipz bundle." }
            }),
            &["path"],
            ro_annotations(),
        ),
        tool(
            "project_save",
            "Save the active project deterministically as a schema_version=3 .chip.toml file.",
            json!({
                "output_path": { "type": "string", "description": "Optional destination .chip.toml path (defaults to current project_path)." }
            }),
            &[],
            rw_annotations(false),
        ),
        tool(
            "project_info",
            "Inspect normalized metadata for the active project (schema version, units, machine, material, preset match summary, models, sketches, keep-outs, tools, setups).",
            json!({}),
            &[],
            ro_annotations(),
        ),
        tool(
            "project_set_properties",
            "Edit project display name, units, machine association, or workpiece material, and optionally auto-match operation cutting presets.",
            json!({
                "name": { "type": "string", "description": "New project display name." },
                "units": { "type": "string", "enum": ["mm", "in"], "description": "Display units." },
                "machine": { "type": "string", "description": "Machine preset ID (mutually exclusive with machine_file)." },
                "machine_id": { "type": "string", "description": "Alias for 'machine' preset ID (mutually exclusive with machine_file)." },
                "machine_file": { "type": "string", "description": "Explicit relative external .machine.toml path (mutually exclusive with machine / machine_id)." },
                "sync_setups": { "type": "boolean", "description": "Sync setup post profiles and rotary defaults from machine." },
                "material": { "type": "string", "description": "Workpiece material ID or custom material name." },
                "apply_presets": { "type": "boolean", "description": "Auto-match cutting presets across operations for the active material." }
            }),
            &[],
            rw_annotations(false),
        ),
        tool(
            "project_swap_machine",
            "Preview (dry_run=true) or atomically apply a CNC machine switch with compatible tool remapping and optional unused-tool pruning.",
            json!({
                "machine": { "type": "string", "description": "Target machine preset ID (mutually exclusive with machine_file)." },
                "machine_id": { "type": "string", "description": "Alias for 'machine' preset ID (mutually exclusive with machine_file)." },
                "machine_file": { "type": "string", "description": "Target explicit relative external .machine.toml path (mutually exclusive with machine / machine_id)." },
                "sync_setups": { "type": "boolean", "description": "Sync setup post profiles and rotary defaults (default true)." },
                "prune_unused": { "type": "boolean", "description": "Remove embedded project tools no longer referenced by any operation (sparing active V-Carve clearing tools)." },
                "dry_run": { "type": "boolean", "description": "Preview tool swap plan without modifying the project." },
                "choices": { "type": "object", "description": "Optional map of source tool_id -> 'keep' | replacement_tool_id | SwapToolChoice object overriding automatic suggestions." }
            }),
            &[],
            rw_annotations(false),
        ),
        tool(
            "project_models",
            "List, add, remove, update metadata, transform, or reload 3D STEP/STL/OBJ/3MF models attached to the active project.",
            json!({
                "action": { "type": "string", "enum": ["list", "add", "remove", "update", "transform", "reload"], "description": "Model action to perform." },
                "path": { "type": "string", "description": "Model file path (for 'add' or optional revised STEP path for 'reload')." },
                "model_id": { "type": "string", "description": "Model ID (for 'remove', 'update', 'transform', or 'reload', or optional explicit ID for 'add')." },
                "model_idx": { "type": "integer", "description": "Optional 0-based model index (for 'update', 'transform', or 'reload')." },
                "role": { "type": "string", "enum": ["part", "fixture"], "description": "Semantic role when adding or updating a model (default 'part' on add)." },
                "unit_override": { "type": ["string", "null"], "enum": ["mm", "in", "cm", "m", "none", "auto", null], "description": "Optional mesh import unit override (pass null/'none' on 'update' to clear)." },
                "rot_xyz_deg": { "type": "array", "items": { "type": "number" }, "description": "Euler XYZ rotation degrees [rx, ry, rz] for 'transform'." },
                "translate_mm": { "type": "array", "items": { "type": "number" }, "description": "Translation vector [tx, ty, tz] in mm for 'transform'." },
                "scale": { "type": "number", "description": "Uniform scale factor for 'transform' (default 1.0)." },
                "scale_xyz": { "type": "array", "items": { "type": "number" }, "description": "Non-uniform scale factors [sx, sy, sz] for 'transform'." },
                "mirror_x": { "type": "boolean", "description": "Mirror model across the YZ plane (x -> -x) while preserving outward surface normals for 'transform'." },
                "reset": { "type": "boolean", "description": "Reset transform to identity for 'transform'." },
                "allow_needs_repick": { "type": "boolean", "description": "Allow 'reload' to succeed when one or more operations require geometry re-picking (default false)." }
            }),
            &["action"],
            rw_annotations(false),
        ),
        // ── 2. CAD, Mesh, Sketch, & Analysis (8) ───────────────────────────────
        tool(
            "cad_inspect",
            "Inspect any 3D STEP (.step/.stp), Triangle Mesh (.stl/.obj/.3mf), or 2D Vector (.dxf/.svg) file (or any loaded model in the active project, with per-body STEP details, units, watertight/signed-volume mesh diagnostics, and optional per-face surface topology & expansion previews).",
            json!({
                "path": { "type": "string", "description": "Optional file path to inspect (defaults to active project's primary model or model_id)." },
                "model_id": { "type": "string", "description": "Optional project model ID to inspect when 'path' is omitted." },
                "unit_override": { "type": "string", "enum": ["mm", "in", "cm", "m"], "description": "Optional mesh/vector unit override." },
                "include_topology": { "type": "boolean", "description": "Include per-face surface kind, outward-normal check, area, inner hole loop count, and periodic seam closure details." },
                "expand_face": { "type": "integer", "description": "Optional seed B-Rep face ID to preview coplanar faces, coaxial hole faces, tangent edge chains, and pocket wall faces." },
                "expansion_seed_face": { "type": "integer", "description": "Alias for 'expand_face'." }
            }),
            &[],
            ro_annotations(),
        ),
        tool(
            "cad_import_mesh",
            "Import a 3D triangle mesh (.stl, .obj, or .3mf) into the active project (creating a new mesh project if replace_project=true).",
            json!({
                "path": { "type": "string", "description": "Path to .stl, .obj, or .3mf mesh file." },
                "name": { "type": "string", "description": "Optional project display name." },
                "model_id": { "type": "string", "description": "Optional explicit model ID when replace_project=false." },
                "unit_override": { "type": "string", "enum": ["mm", "in", "cm", "m"], "description": "Optional unit override." },
                "replace_project": { "type": "boolean", "description": "If true (default), initialize a fresh mesh project from this file; if false, attach as a model." }
            }),
            &["path"],
            rw_annotations(false),
        ),
        tool(
            "cad_import_2d",
            "Import a 2D .dxf or .svg vector drawing into a Pure-2D sketch layer on the active project (or initialize a new Pure-2D sheet project).",
            json!({
                "path": { "type": "string", "description": "Path to .dxf or .svg vector file." },
                "sheet_thickness_mm": { "type": "number", "description": "Sheet stock thickness in mm (default 12.0)." },
                "setup": { "type": "string", "description": "Target Setup ID/name/index (default active Setup 0)." },
                "sketch_name": { "type": "string", "description": "Optional name for the imported SketchLayer." },
                "new_project": { "type": "boolean", "description": "Initialize a fresh Pure-2D sheet project instead of appending to the active project." },
                "units": { "type": "string", "enum": ["mm", "in", "cm", "auto", "auto_in"], "description": "Optional import unit override ('mm', 'in', 'cm', 'auto', or 'auto_in')." },
                "join_tol_mm": { "type": "number", "description": "DXF open-chain gap-healing join tolerance in mm." },
                "svg_dpi": { "type": "number", "description": "SVG pixel-per-inch resolution (e.g. 96.0 or 72.0)." },
                "scale": { "type": "number", "description": "Optional uniform scale factor (> 0.0) applied to the imported drawing group." },
                "fit_width_mm": { "type": "number", "description": "Optional target width in mm (> 0.0) to uniformly scale the imported drawing." },
                "fit_height_mm": { "type": "number", "description": "Optional target height in mm (> 0.0) to uniformly scale the imported drawing." },
                "center_origin": { "type": "boolean", "description": "Center imported drawing bounding box at (0, 0) after scaling/rotation." },
                "rotation_deg": { "type": "number", "description": "Counter-clockwise group rotation in degrees applied after import." }
            }),
            &["path"],
            rw_annotations(false),
        ),
        tool(
            "measure",
            "Perform exact f64 B-Rep/mesh/sketch measurements in Setup WCS, measure Setup part/pattern/nesting/workholding clearances ('layout_clearances'), or probe cached post-simulation stock with the interactive caliper (source='simulated_stock': point, ray, verify_tabs, groove_section, rotary_u_zones).",
            json!({
                "source": { "type": "string", "enum": ["cad", "simulated_stock"], "description": "Measurement source: 'cad' (default) or 'simulated_stock' for stateless post-simulation caliper probing." },
                "mode": { "type": "string", "enum": ["entities", "bore", "bores", "face", "faces", "edge", "edges", "vertex", "vertices", "sketch_pair", "mesh_point", "targets", "layout_clearances"], "description": "CAD/setup measurement mode (default 'entities', or 'targets' when target_a is supplied)." },
                "path": { "type": "string", "description": "Optional external STEP/mesh path (defaults to active project's CAD model in Setup WCS)." },
                "setup": { "type": ["string", "integer"], "description": "Setup ID, name, or 0-based index for WCS coordinate frame, layout_clearances, or simulated_stock." },
                "face_a": { "type": "integer", "description": "Primary B-Rep face ID (required for 'bore', 'bores', 'face', 'faces')." },
                "face_b": { "type": "integer", "description": "Secondary B-Rep face ID (required for 'bores' and 'faces')." },
                "edge_a": { "type": "integer", "description": "Primary B-Rep edge ID (required for 'edge', 'edges')." },
                "edge_b": { "type": "integer", "description": "Secondary B-Rep edge ID (required for 'edges')." },
                "vertex_a": { "type": "integer", "description": "Primary welded B-Rep vertex index (required for 'vertex', 'vertices')." },
                "vertex_b": { "type": "integer", "description": "Secondary welded B-Rep vertex index (required for 'vertices')." },
                "sketch_a": { "type": "string", "description": "Primary sketch ID/name/index (for 'sketch_pair')." },
                "sketch": { "type": "string", "description": "Alias for 'sketch_a'." },
                "entity_a": { "type": "integer", "description": "0-based entity index inside sketch_a (for 'sketch_pair')." },
                "sketch_b": { "type": "string", "description": "Optional secondary sketch ID/name/index (defaults to sketch_a for 'sketch_pair')." },
                "entity_b": { "type": "integer", "description": "Optional 0-based entity index inside sketch_b (for 'sketch_pair')." },
                "point_a": { "type": "array", "items": { "type": "number" }, "description": "Primary 3D mesh surface point [x, y, z] in world mm (for 'mesh_point')." },
                "normal_a": { "type": "array", "items": { "type": "number" }, "description": "Optional primary mesh normal [nx, ny, nz] (default [0, 0, 1])." },
                "point_b": { "type": "array", "items": { "type": "number" }, "description": "Optional secondary 3D mesh surface point [x, y, z] in world mm (for 'mesh_point')." },
                "normal_b": { "type": "array", "items": { "type": "number" }, "description": "Optional secondary mesh normal [nx, ny, nz] (default [0, 0, 1])." },
                "target_a": { "type": "object", "description": "Typed CadMeasureTargetSpec object for generic single/pair measurement ('targets' mode)." },
                "target_b": { "type": "object", "description": "Optional second typed CadMeasureTargetSpec object ('targets' mode)." },
                "probe_kind": { "type": "string", "enum": ["point", "ray", "verify_tabs", "groove_section", "rotary_u_zones"], "description": "Caliper probe kind when source='simulated_stock'." },
                "point_wcs": { "type": "array", "items": { "type": "number" }, "description": "3D WCS point [x, y, z] for probe_kind='point'." },
                "origin_wcs": { "type": "array", "items": { "type": "number" }, "description": "3D WCS ray origin [x, y, z] for probe_kind='ray'." },
                "dir_wcs": { "type": "array", "items": { "type": "number" }, "description": "Non-zero 3D WCS ray direction [dx, dy, dz] for probe_kind='ray'." },
                "start_xy_wcs": { "type": "array", "items": { "type": "number" }, "description": "2D WCS start point [x, y] for probe_kind='groove_section'." },
                "end_xy_wcs": { "type": "array", "items": { "type": "number" }, "description": "2D WCS end point [x, y] for probe_kind='groove_section'." },
                "z_ref_wcs": { "type": "number", "description": "Reference top Z plane in WCS mm for probe_kind='groove_section' (default 0.0)." },
                "zones": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "u_min_mm": { "type": "number" },
                            "u_max_mm": { "type": "number" }
                        },
                        "required": ["u_min_mm", "u_max_mm"]
                    },
                    "description": "Axial U-intervals [{u_min_mm, u_max_mm}] for probe_kind='rotary_u_zones'."
                },
                "tolerance_mm": { "type": "number", "description": "In-tolerance threshold in mm for probe_kind='rotary_u_zones' (default 0.05)." }
            }),
            &[],
            ro_annotations(),
        ),
        tool(
            "reach_analyze",
            "Analyze minimum internal corner radii, narrow blocked slots/holes, flute length (LOC), and stickout reach for a cutter against a Setup's geometry.",
            json!({
                "setup": { "type": "string", "description": "Setup ID, name, or 0-based index (default Setup 0)." },
                "tool": { "type": "string", "description": "Tool ID, number ('T1' or '1'), or name." },
                "op": { "type": "string", "description": "Operation ID or name whose assigned tool should be analyzed." }
            }),
            &[],
            ro_annotations(),
        ),
        tool(
            "sketch_list",
            "List all 2D Sketch Layers in the active project with entity counts, region counts, and anchor planes.",
            json!({}),
            &[],
            ro_annotations(),
        ),
        tool(
            "sketch_inspect",
            "Inspect evaluated 2D sketch entities (bounds, lengths, diameters, bolt-circle/linear hole centers, text stroke/cap-height/mirror state), closed regions & inner islands, open/healed chains, resolved face-anchored 3D WCS plane, and optional inter-entity distance.",
            json!({
                "sketch": { "type": ["string", "integer"], "description": "Target Sketch ID, name, or 0-based index." },
                "setup": { "type": ["string", "integer"], "description": "Optional Setup ID, name, or 0-based index for resolving face-anchored 3D WCS plane." },
                "entity_a": { "type": "integer", "description": "Optional 0-based first entity index for inter-entity distance measurement (requires entity_b)." },
                "entity_b": { "type": "integer", "description": "Optional 0-based second entity index for inter-entity distance measurement (requires entity_a)." },
                "measure_pair": {
                    "type": "array",
                    "items": { "type": "integer" },
                    "description": "Optional 2-element array [entity_a, entity_b] for inter-entity distance measurement."
                }
            }),
            &["sketch"],
            ro_annotations(),
        ),
        tool_open(
            "sketch_manage",
            "Create, list, inspect, update metadata/visibility/face-rebind, duplicate, remove, reorder, transform, add/edit/move/duplicate/remove/reorder parametric entities (rect, circle, slot, polygon, polyline, linear_grid, bolt_circle, text), toggle construction, rebuild, or extract 2.5D features from 2D Sketch Layers.",
            {
                let mut props = json!({
                "action": {
                    "type": "string",
                    "enum": ["list", "inspect", "create", "add_sketch", "update_sketch", "rename", "rename_sketch", "set_visibility", "rebind_face", "duplicate_sketch", "remove_sketch", "reorder_sketch", "transform", "transform_layer", "add_entity", "add_rect", "add_circle", "add_slot", "add_polygon", "add_polyline", "add_linear_grid", "add_bolt_circle", "add_text", "update_entity", "move_entity", "set_construction", "duplicate_entity", "remove_entity", "reorder_entity", "rebuild", "extract_features"],
                    "description": "Sketch action to perform."
                },
                "sketch": { "type": "string", "description": "Target Sketch ID, name, or 0-based index." },
                "setup": { "type": "string", "description": "Target Setup ID/name/index (for 'create' or 'extract_features')." },
                "id": { "type": "string", "description": "Optional explicit Sketch or Entity ID." },
                "name": { "type": "string", "description": "Optional Sketch or Entity display name." },
                "entity": { "type": "string", "description": "Target Entity ID or name (for move/set_construction/remove_entity)." },
                "sub_layer": { "type": "string", "description": "Optional logical sub-layer name for newly added entities." },
                "anchor": { "type": "string", "enum": ["center", "bottom_left", "top_left", "group_center", "origin"], "description": "Rectangle anchor mode (default 'center') or group transform pivot ('group_center' | 'origin')." },
                "x": { "type": ["number", "string"], "description": "X coordinate in mm or ParamLength expression (e.g. 'stock_x / 2')." },
                "y": { "type": ["number", "string"], "description": "Y coordinate in mm or ParamLength expression (e.g. 'stock_y / 2')." },
                "width": { "type": ["number", "string"], "description": "Rectangle/slot width in mm or ParamLength expression." },
                "height": { "type": ["number", "string"], "description": "Rectangle/text cap height in mm or ParamLength expression." },
                "diameter": { "type": ["number", "string"], "description": "Circle/polygon/hole diameter in mm or ParamLength expression." },
                "corner_radius": { "type": ["number", "string"], "description": "Corner fillet radius in mm or ParamLength expression." },
                "length": { "type": ["number", "string"], "description": "Slot overall length in mm or ParamLength expression." },
                "sides": { "type": "integer", "description": "Polygon side count (>= 3)." },
                "points": { "type": "array", "items": { "type": "array", "items": { "type": "number" } }, "description": "Polyline [[x,y], ...] coordinates in mm." },
                "closed": { "type": "boolean", "description": "Whether polyline is closed." },
                "bcd": { "type": ["number", "string"], "description": "Bolt circle diameter in mm or ParamLength expression." },
                "hole_diameter": { "type": ["number", "string"], "description": "Bolt circle hole diameter in mm or ParamLength expression (alias for 'diameter')." },
                "count": { "type": "integer", "description": "Bolt circle hole count." },
                "start_angle_deg": { "type": "number", "description": "Bolt circle first hole start angle in degrees." },
                "text": { "type": "string", "description": "Text string for add_text." },
                "font": { "type": "string", "description": "Font source for add_text ('sans_bold'/'outline', 'hershey_simplex', 'hershey_duplex', 'hershey_mono', 'hershey_script', or '@<font_path>')." },
                "h_align": { "type": "string", "enum": ["left", "center", "right"], "description": "Horizontal text alignment for add_text." },
                "v_align": { "type": "string", "enum": ["baseline", "middle", "top"], "description": "Vertical text alignment for add_text." },
                "mirror_x": { "type": "boolean", "description": "Horizontally mirror strokes for reverse signage in add_text." },
                "dx": { "type": "number", "description": "Delta X for move_entity." },
                "dy": { "type": "number", "description": "Delta Y for move_entity." },
                "is_construction": { "type": "boolean", "description": "Construction-only flag for set_construction." },
                "cut_depth_mm": { "type": ["number", "string"], "description": "Optional sketch cut depth in mm or ParamLength expression." },
                "z_offset_mm": { "type": ["number", "string"], "description": "Optional sketch plane Z offset in mm or ParamLength expression." }
                });
                if let Some(m) = props.as_object_mut()
                    && let Value::Object(extra) = json!({
                        "scale": { "type": "number", "description": "Uniform group scale factor (> 0.0) for action='transform'." },
                        "scale_x": { "type": "number", "description": "X group scale factor (> 0.0) for action='transform'." },
                        "scale_y": { "type": "number", "description": "Y group scale factor (> 0.0) for action='transform'." },
                        "fit_width_mm": { "type": "number", "description": "Target group width in mm (> 0.0) for action='transform'." },
                        "fit_height_mm": { "type": "number", "description": "Target group height in mm (> 0.0) for action='transform'." },
                        "dx_mm": { "type": "number", "description": "X translation delta in mm for action='transform'." },
                        "dy_mm": { "type": "number", "description": "Y translation delta in mm for action='transform'." },
                        "rotation_deg": { "type": "number", "description": "CCW group rotation in degrees for action='transform'." },
                        "center_origin": { "type": "boolean", "description": "Center post-scale/rotate group bounding box at (0, 0) for action='transform'." },
                        "visible": { "type": "boolean", "description": "Sketch visibility flag for update_sketch / set_visibility." },
                        "face_id": { "type": "integer", "description": "Planar B-Rep face ID for rebind_face / update_sketch / create." },
                        "to_index": { "type": "integer", "description": "Destination 0-based index for reorder_sketch / reorder_entity." },
                        "to_slot": { "type": "integer", "description": "Destination insertion slot (0..=len) for reorder_sketch / reorder_entity." }
                    })
                {
                    m.extend(extra);
                }
                props
            },
            &["action"],
            rw_annotations(false),
        ),
        // ── 3. Setups, WCS, Stock, & Rotary (7) ────────────────────────────────
        tool(
            "setup_list",
            "List all clamping Setups in the active project with WCS slot, post profile, operation count, and fixture count.",
            json!({}),
            &[],
            ro_annotations(),
        ),
        tool(
            "setup_inspect",
            "Inspect a single Setup in full detail including resolved WCS frame, stock bounding box, model pose, rotary config, fixtures, and operations.",
            json!({
                "setup": { "type": "string", "description": "Setup ID, name, or 0-based index (default Setup 0)." }
            }),
            &[],
            ro_annotations(),
        ),
        tool(
            "setup_manage",
            "Add, duplicate, remove, reorder, set post-processor profile, set target B-Rep bodies, or configure stock carryover on Setups.",
            json!({
                "action": { "type": "string", "enum": ["add", "duplicate", "remove", "reorder", "set_post", "set_target_bodies", "set_carryover", "rename"], "description": "Setup management action." },
                "setup": { "type": "string", "description": "Target Setup ID, name, or 0-based index." },
                "name": { "type": "string", "description": "New Setup name (for 'add' or 'rename')." },
                "wcs_slot": { "type": "string", "enum": ["default", "g54", "g55", "g56", "g57", "g58", "g59", "g59.1", "g59.2", "g59.3"], "description": "Work offset slot for 'add'." },
                "to_index": { "type": "integer", "description": "Destination 0-based index for 'reorder'." },
                "post": { "type": "string", "description": "Post-processor preset ID for 'add' or 'set_post' (mutually exclusive with post_profile_file)." },
                "post_profile": { "type": "string", "description": "Alias for 'post' preset ID (mutually exclusive with post_profile_file)." },
                "post_profile_file": { "type": "string", "description": "Explicit relative external .post.toml file path for 'add' or 'set_post' (mutually exclusive with post / post_profile)." },
                "target_bodies": { "type": "array", "items": { "type": "integer" }, "description": "Body IDs for 'set_target_bodies' (empty array targets all bodies)." },
                "carryover_from_setup_id": { "type": "string", "description": "Upstream Setup ID for volumetric stock carryover (empty/null clears)." }
            }),
            &["action"],
            rw_annotations(false),
        ),
        tool(
            "setup_set_stock",
            "Configure a Setup's stock geometry (relative_box, fixed_box, relative_cylinder, or fixed_cylinder/cylinder) and optional stock_transform orientation.",
            json!({
                "setup": { "type": "string", "description": "Setup ID, name, or 0-based index (default Setup 0)." },
                "mode": { "type": "string", "enum": ["relative_box", "fixed_box", "relative_cylinder", "fixed_cylinder", "cylinder"], "description": "Stock mode." },
                "side_x": { "type": "number", "description": "RelativeBox XY X-side allowance in mm." },
                "side_y": { "type": "number", "description": "RelativeBox XY Y-side allowance in mm." },
                "top_z": { "type": "number", "description": "RelativeBox top Z allowance in mm." },
                "bottom_z": { "type": "number", "description": "RelativeBox bottom Z allowance in mm." },
                "sheet_thickness_z": { "type": "number", "description": "Pure-2D sheet Z thickness in mm." },
                "round_increment_mm": { "type": "number", "description": "Optional stock dimension rounding increment in mm." },
                "width_x": { "type": "number", "description": "FixedBox X width in mm." },
                "depth_y": { "type": "number", "description": "FixedBox Y depth in mm." },
                "height_z": { "type": "number", "description": "FixedBox Z height in mm." },
                "diameter_mm": { "type": "number", "description": "FixedCylinder stock diameter in mm." },
                "length_mm": { "type": "number", "description": "FixedCylinder stock length in mm." },
                "axial_top_offset_mm": { "type": "number", "description": "FixedCylinder axial top allowance in mm." },
                "radial_offset_mm": { "type": "number", "description": "RelativeCylinder radial allowance in mm." },
                "top_offset_mm": { "type": "number", "description": "RelativeCylinder top axial allowance in mm." },
                "bottom_offset_mm": { "type": "number", "description": "RelativeCylinder bottom axial allowance in mm." },
                "axis": { "type": "string", "enum": ["x", "y", "z"], "description": "Cylinder stock axis (default 'x')." },
                "stock_rot_xyz_deg": { "type": "array", "items": { "type": "number" }, "description": "Optional oriented stock Euler XYZ rotation in degrees." },
                "stock_translate_mm": { "type": "array", "items": { "type": "number" }, "description": "Optional oriented stock translation [dx, dy, dz] in mm." }
            }),
            &[],
            rw_annotations(false),
        ),
        tool(
            "setup_set_wcs",
            "Configure a Setup's Work Coordinate System (WCS) origin, box anchor, fixture-pin datum, work offset slot, Z-flip, XY clock angle, and clearance/retract heights.",
            json!({
                "setup": { "type": "string", "description": "Setup ID, name, or 0-based index (default Setup 0)." },
                "wcs_slot": { "type": "string", "enum": ["default", "g54", "g55", "g56", "g57", "g58", "g59", "g59.1", "g59.2", "g59.3"], "description": "CNC work offset slot." },
                "origin_mode": { "type": "string", "enum": ["stock_box_point", "model_box_point", "model_origin", "fixed_point", "fixture_pin"], "description": "WCS origin reference mode." },
                "anchor": { "type": "string", "description": "27-point box anchor name (e.g. 'top_center', 'top_front_left', 'bottom_center', 'center')." },
                "fixture_id": { "type": "string", "description": "Modular fixture plate fixture ID (for origin_mode='fixture_pin')." },
                "pin_id": { "type": "string", "description": "Dowel pin ID on the fixture plate (for origin_mode='fixture_pin')." },
                "z_datum": { "type": "string", "enum": ["stock_top", "plate_top", "pin_top", "stock_bottom", "top_of_plate", "top_of_part", "bottom_of_part", "top_of_pin"], "description": "Z zero datum plane when origin_mode='fixture_pin'." },
                "emit_probe_datum_macro": { "type": "boolean", "description": "Emit opt-in G-code probing datum macro comments/blocks for the reference pin." },
                "offset_mm": { "type": "array", "items": { "type": "number" }, "description": "Additional WCS origin offset [dx, dy, dz] in mm." },
                "flip_z": { "type": "boolean", "description": "Flip Setup Z axis 180 degrees (e.g. Op-2 bottom side)." },
                "clock_deg": { "type": "number", "description": "In-plane XY rotation clock angle in degrees." },
                "clearance_z_mm": { "type": "number", "description": "Setup clearance Z height above stock top in mm." },
                "retract_z_mm": { "type": "number", "description": "Setup retract Z height above stock top in mm." }
            }),
            &[],
            rw_annotations(false),
        ),
        tool(
            "setup_set_model_pose",
            "Configure per-Setup non-destructive rigid model orientation and translation (`Setup.model_transform`).",
            json!({
                "setup": { "type": "string", "description": "Setup ID, name, or 0-based index (default Setup 0)." },
                "rot_xyz_deg": { "type": "array", "items": { "type": "number" }, "description": "Euler XYZ rotation degrees [rx, ry, rz]." },
                "rot_axis": { "type": "array", "items": { "type": "number" }, "description": "Axis vector [ax, ay, az] for axis-angle rotation around CAD AABB center (requires rot_angle_deg)." },
                "rot_angle_deg": { "type": "number", "description": "Rotation angle in degrees around rot_axis (requires rot_axis)." },
                "y_up_to_z_up": { "type": "boolean", "description": "Apply +90 deg X (Y-Up -> Z-Up) rotation around posed CAD AABB center." },
                "translate_mm": { "type": "array", "items": { "type": "number" }, "description": "Translation vector [tx, ty, tz] in mm." },
                "center_xy": { "type": "boolean", "description": "Center posed XY bounds on (0, 0)." },
                "drop_z0": { "type": "boolean", "description": "Drop posed bottom (min Z) to Z = 0." },
                "align_top_z0": { "type": "boolean", "description": "Align posed top (max Z) to Z = 0." },
                "reset": { "type": "boolean", "description": "Reset Setup model pose to identity." }
            }),
            &[],
            rw_annotations(false),
        ),
        tool(
            "setup_set_part_pose",
            "Configure per-part or per-STEP-body inclusion and rigid SE(3) placement inside a Setup (`Setup.part_placements`).",
            json!({
                "setup": { "type": "string", "description": "Setup ID, name, or 0-based index (default Setup 0)." },
                "part": { "type": "string", "description": "Target part key '<model_id>[:<body_index>][#<instance_id>]' (alternative to model_id + body_index + instance_id)." },
                "model_id": { "type": "string", "description": "Target part model ID (optional if 'part' is supplied)." },
                "body_index": { "type": "integer", "description": "Optional 0-based STEP solid body index within model_id." },
                "instance_id": { "type": "string", "description": "Optional patterned/mirrored instance identifier." },
                "included": { "type": "boolean", "description": "Include (true) or exclude (false) this part/body in the Setup." },
                "mirror_x": { "type": "boolean", "description": "Reflect part-local X coordinates (YZ plane) prior to applying transform." },
                "mirror_y": { "type": "boolean", "description": "Reflect part-local Y coordinates (XZ plane) prior to applying transform." },
                "rotate_deg": { "type": "array", "items": { "type": "number" }, "description": "Euler XYZ rotation degrees [rx, ry, rz]." },
                "rot_axis": { "description": "Rotation axis ('x'|'y'|'z' or [ax, ay, az] vector) around posed part center (requires rot_angle_deg)." },
                "rot_angle_deg": { "type": "number", "description": "Rotation angle in degrees around rot_axis (requires rot_axis)." },
                "y_up_to_z_up": { "type": "boolean", "description": "Apply +90 deg X (Y-Up -> Z-Up) rotation around posed part center." },
                "lay_flat_face": { "description": "Orient part flat by planar B-Rep face ID (integer) or cardinal direction ('+x'|'-x'|'+y'|'-y'|'+z'|'-z') pointing toward -Z." },
                "translate_mm": { "type": "array", "items": { "type": "number" }, "description": "Translation vector [tx, ty, tz] in mm." },
                "center_xy": { "type": "boolean", "description": "Center this part's posed XY bounds on (0, 0)." },
                "drop_z0": { "type": "boolean", "description": "Drop this part's posed bottom (min Z) to Z = 0." },
                "align_top_z0": { "type": "boolean", "description": "Align this part's posed top (max Z) to Z = 0." },
                "z_ground": { "description": "Optional Z-grounding mode ('zero', 'stock_bottom', or numeric Z in mm) honoring mirrored bounds." },
                "reset": { "type": "boolean", "description": "Reset this part's rigid pose to identity before applying other fields." }
            }),
            &[],
            rw_annotations(false),
        ),
        tool(
            "setup_arrange_parts",
            "Arrange included (or selected) parts in a Setup along a linear +X row, linear +Y column, or a wrapped 2D XY grid with explicit spacing and Z grounding.",
            json!({
                "setup": { "type": "string", "description": "Setup ID, name, or 0-based index (default Setup 0)." },
                "setup_id": { "type": "string", "description": "Alias for setup." },
                "mode": { "type": "string", "enum": ["linear_x", "linear_y", "grid_xy"], "description": "Arrangement mode ('linear_x' default, 'linear_y', or 'grid_xy')." },
                "gap_mm": { "type": "number", "description": "Spacing gap between parts in mm (default 5.0, must be >= 0.0)." },
                "max_row_width_mm": { "type": "number", "description": "Max row width in mm before wrapping to next +Y row (required for 'grid_xy')." },
                "ground_z": { "description": "Z-grounding target ('zero', 'stock_bottom', or numeric Z in mm; default 'zero')." },
                "parts": { "type": "array", "items": { "type": "string" }, "description": "Optional subset of part keys ('<model_id>' or '<model_id>:<body_index>')." }
            }),
            &[],
            rw_annotations(false),
        ),
        tool(
            "setup_align_parts",
            "Align selected (or all included) parts in a Setup to a shared reference plane (bottoms, tops, center_x, or center_y).",
            json!({
                "setup": { "type": "string", "description": "Setup ID, name, or 0-based index (default Setup 0)." },
                "setup_id": { "type": "string", "description": "Alias for setup." },
                "align": { "type": "string", "enum": ["bottoms", "tops", "center_x", "center_y"], "description": "Alignment mode." },
                "reference_part": { "type": "string", "description": "Optional reference part key (defaults to first target part)." },
                "parts": { "type": "array", "items": { "type": "string" }, "description": "Optional subset of part keys ('<model_id>[:<body_index>][#<instance_id>]')." }
            }),
            &["align"],
            rw_annotations(false),
        ),
        tool(
            "setup_pattern_parts",
            "Create, update, list, or clear parametric part patterns (2D rectangular array, polar circular array, or axis-mirrored copy) inside a Setup without duplicating source CAD files.",
            json!({
                "setup": { "type": "string", "description": "Setup ID, name, or 0-based index (default Setup 0)." },
                "setup_id": { "type": "string", "description": "Alias for setup." },
                "action": { "type": "string", "enum": ["apply", "clear", "remove", "list"], "description": "Pattern action (default 'apply')." },
                "mode": { "type": "string", "enum": ["rect", "rectangular", "rectangular_2d", "polar", "circular", "polar_2d", "mirror", "mirror_xy", "clear"], "description": "Pattern mode ('rect', 'polar', 'mirror', 'mirror_xy', or 'clear')." },
                "source_part": { "type": "string", "description": "Source part selector '<model_id>[:<body_index>][#<instance_id>]' (defaults to primary part)." },
                "pattern_id": { "type": "string", "description": "Optional stable pattern ID for idempotent updates or targeted clearing." },
                "count_x": { "type": "integer", "description": "Rectangular array column count along +X ('rect' mode)." },
                "count_y": { "type": "integer", "description": "Rectangular array row count along +Y ('rect' mode)." },
                "spacing_x_mm": { "type": "number", "description": "Rectangular array X pitch spacing in mm ('rect' mode)." },
                "spacing_y_mm": { "type": "number", "description": "Rectangular array Y pitch spacing in mm ('rect' mode)." },
                "alternating_mirror_x": { "type": "boolean", "description": "Alternate mirror_x on odd columns ('rect' mode)." },
                "count": { "type": "integer", "description": "Polar array total instance count ('polar' mode)." },
                "center_xy_mm": { "type": "array", "items": { "type": "number" }, "description": "Polar array center [cx, cy] in mm ('polar' mode; default [0, 0])." },
                "radius_mm": { "type": "number", "description": "Polar array orbit radius in mm ('polar' mode; 0 orbits at source's current radial offset)." },
                "start_angle_deg": { "type": "number", "description": "Polar array start angle in degrees ('polar' mode; default 0.0)." },
                "sweep_deg": { "type": "number", "description": "Polar array angular span in degrees ('polar' mode; default 360.0)." },
                "step_angle_deg": { "type": "number", "description": "Alternative to sweep_deg: angular step per instance in degrees ('polar' mode)." },
                "rotate_instances": { "type": "boolean", "description": "Rotate each polar instance around +Z as it orbits ('polar' mode; default true)." },
                "mirror_plane": { "type": "string", "enum": ["yz", "xz", "x", "y", "xy"], "description": "Mirror symmetry plane ('yz'/'x' across x = offset_mm; 'xz'/'y' across y = offset_mm; 'xy' for atomic 4-quadrant batch)." },
                "mirror_xy": { "type": "boolean", "description": "When true, apply an atomic 4-quadrant XY mirror batch under a single Undo step." },
                "offset_mm": { "type": "number", "description": "Mirror plane coordinate offset in mm ('mirror'/'mirror_xy' mode; default 0.0)." },
                "keep_original": { "type": "boolean", "description": "Keep source part included alongside mirrored instance ('mirror'/'mirror_xy' mode; default true)." },
                "clear": { "type": "boolean", "description": "Shorthand for action='clear'." },
                "clear_sheet_nest": { "type": "boolean", "description": "Also clear setup.sheet_nest metadata when clearing/removing patterns (defaults to true for action='clear')." }
            }),
            &[],
            rw_annotations(false),
        ),
        tool(
            "setup_nest_sheet",
            "Deterministically nest 3D part models and requested instance quantities onto a fixed 2D sheet using true-shape silhouettes, tool-diameter spacing, border margin, grain-direction rotation rules, optional mirror flipping, optional FixedBox stock synchronization, and overflow/utilization reporting.",
            json!({
                "setup": { "type": "string", "description": "Setup ID, name, or 0-based index (default Setup 0)." },
                "setup_id": { "type": "string", "description": "Alias for setup." },
                "sheet_width_mm": { "type": "number", "description": "Target sheet width along +X in mm (must be > 0)." },
                "sheet_height_mm": { "type": "number", "description": "Target sheet height along +Y in mm (must be > 0)." },
                "border_margin_mm": { "type": "number", "description": "Perimeter sheet border margin in mm (>= 0, default 5.0)." },
                "part_spacing_mm": { "type": "number", "description": "Explicit inter-part clearance spacing in mm (effective spacing = max(part_spacing_mm, tool_diameter_mm))." },
                "tool_diameter_mm": { "type": "number", "description": "Optional cutter diameter in mm enforcing minimum inter-part clearance." },
                "grain_rule": { "type": "string", "enum": ["locked", "parallel", "orthogonal", "free"], "description": "Grain-direction Z-rotation policy ('locked' = 0°, 'parallel' = 0°/180°, 'orthogonal' = 0°/90°/180°/270°, 'free' = angle_step_deg increments)." },
                "angle_step_deg": { "type": "number", "description": "Angular step increment in degrees when grain_rule='free' (in (0, 180], default 15.0)." },
                "allow_mirror": { "type": "boolean", "description": "Allow X-mirroring asymmetric parts during nesting (default false)." },
                "sync_stock": { "type": "boolean", "description": "Synchronize Setup stock to FixedBox matching the configured sheet dimensions (default false)." },
                "quantities": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "part": { "type": "string", "description": "Source part selector '<model_id>[:<body_index>]'." },
                            "quantity": { "type": "integer", "description": "Requested instance count (>= 1)." }
                        },
                        "required": ["part", "quantity"]
                    },
                    "description": "Optional list of per-part requested quantities (defaults to 1 of each included source part)."
                }
            }),
            &["sheet_width_mm", "sheet_height_mm"],
            rw_annotations(false),
        ),
        tool(
            "setup_set_rotary",
            "Configure 4th-axis rotary machining settings on a Setup (disabled, 2-linear, indexed, or simultaneous mode, axis A/B/C, chuck geometry, clearance radius).",
            json!({
                "setup": { "type": "string", "description": "Setup ID, name, or 0-based index (default Setup 0)." },
                "mode": { "type": "string", "enum": ["disabled", "2_linear", "indexed", "simultaneous"], "description": "Rotary drive mode ('disabled', '2_linear', 'indexed', or 'simultaneous')." },
                "enabled": { "type": "boolean", "description": "Backward-compatible toggle to enable (indexed) or disable 4th-axis rotary mode on this Setup." },
                "axis": { "type": "string", "enum": ["a", "b", "c", "x", "y", "z"], "description": "Rotary axis (A/X, B/Y, or C/Z)." },
                "chuck_diameter_mm": { "type": "number", "description": "Rotary chuck outer diameter in mm." },
                "chuck_length_mm": { "type": "number", "description": "Rotary chuck jaw length in mm." },
                "clearance_radius_mm": { "type": "number", "description": "Safe radial clearance above rotary stock radius in mm." },
                "rapid_deg_per_min": { "type": "number", "description": "Rotary axis rapid angular velocity in deg/min." }
            }),
            &[],
            rw_annotations(false),
        ),
        // ── 4. Workholding & Keep-Outs (5) ─────────────────────────────────────
        tool(
            "workholding_list",
            "List configured 3D workholding fixtures on a Setup (or all Setups) with resolved WCS bounding boxes and collision margins.",
            json!({
                "setup": { "type": "string", "description": "Optional Setup ID, name, or 0-based index filter." }
            }),
            &[],
            ro_annotations(),
        ),
        tool_open(
            "workholding_add",
            "Add or manage parametric 3D workholding hardware on a Setup: machinist vise (generic or Inception Low Profile), V-block, matched machinist parallels, 1-2-3 setup blocks, toe clamp, spoilboard, modular fixture plate, plate pin, plate clamp, 4th-axis rotary module, imported fixture model, or duplicate/reorder/update fixture and plate hardware.",
            merge_props(
                merge_props(
                    json!({
                        "action": {
                            "type": "string",
                            "enum": ["add", "update", "duplicate", "reorder", "set_auto_avoid", "update_pin", "update_clamp"],
                            "description": "Workholding action (default 'add'). Use 'update' to edit an existing fixture's ID, name, enabled flag, clearance margin, pose, or kind-specific dimensions."
                        },
                        "kind": {
                            "type": "string",
                            "enum": ["vise", "clamp", "spoilboard", "plate", "pin", "plate_clamp", "rotary", "model", "vblock", "parallels", "block_123"],
                            "description": "Fixture kind to add when action='add'."
                        },
                        "setup": { "type": "string", "description": "Setup ID, name, or 0-based index (default Setup 0)." },
                        "id": { "type": "string", "description": "Optional explicit unique fixture or plate hardware ID." },
                        "new_id": { "type": "string", "description": "Optional new unique fixture or plate hardware ID (for action='update', 'update_pin', or 'update_clamp')." },
                        "name": { "type": "string", "description": "Optional non-blank fixture or plate hardware display name." },
                        "fixture": { "type": "string", "description": "Target fixture ID, name, or 0-based index (for update, duplicate, reorder, update_pin, update_clamp)." },
                        "fixture_index": { "type": "integer", "description": "Optional explicit 0-based fixture index (for update, duplicate, or reorder)." },
                        "to_slot": { "type": "integer", "description": "Destination insertion slot (0..=fixture_count) for action='reorder'." },
                        "to_index": { "type": "integer", "description": "Destination 0-based fixture index for action='reorder'." },
                        "enabled": { "type": "boolean", "description": "Enable/disable setup auto_avoid_fixtures_on_rapids (action='set_auto_avoid') or toggle target fixture enabled state (action='update')." },
                        "margin_mm": { "type": "number", "description": "Non-negative collision clearance margin in mm." },
                        "offset_wcs_mm": { "type": "array", "items": { "type": "number" }, "description": "Optional 3-element [x, y, z] WCS translation offset in mm for imported fixture models." },
                        "rotate_deg": { "type": "array", "items": { "type": "number" }, "description": "Optional 3-element [rx, ry, rz] Euler rotation in degrees for imported fixture models." },
                        "thickness_mm": { "type": "number", "description": "Spoilboard thickness or parallel bar thickness in mm (must be > 0)." },
                        "allowed_overcut_mm": { "type": "number", "description": "Non-negative allowed spoilboard overcut depth in mm." },
                        "x_mm": { "type": "number", "description": "Clamp, pin, V-block center offset, or 1-2-3 block anchor X position in mm." },
                        "y_mm": { "type": "number", "description": "Clamp, pin, V-block center offset, or 1-2-3 block anchor Y position in mm." },
                        "z_ref": { "type": "string", "enum": ["stock_bottom", "stock_top", "wcs_origin"], "description": "Vertical Z datum reference for V-block (explicit_z), parallels top face, plate clamp, or 1-2-3 setup block." },
                        "z_offset_mm": { "type": "number", "description": "Signed vertical Z offset from z_ref in mm for V-block, parallels, plate clamp, or 1-2-3 setup block." },
                        "plate_preset": { "type": "string", "enum": ["smw_metric", "smw_carvera_air", "smw_imperial", "smw_imperial_1in", "smw_micro", "custom"], "description": "Modular fixture plate preset." }
                    }),
                    json!({
                        "fixture_id": { "type": "string", "description": "Target modular fixture plate ID (for kind='pin'/'plate_clamp' or action='update_pin'/'update_clamp')." },
                        "hardware_id": { "type": "string", "description": "Target or explicit plate dowel pin / clamp hardware ID." },
                        "pin_id": { "type": "string", "description": "Target or explicit plate dowel pin ID." },
                        "clamp_id": { "type": "string", "description": "Target or explicit plate hold-down clamp ID." },
                        "grid": { "type": "array", "items": { "type": "integer" }, "description": "Integer plate grid coordinate [col, row] for kind='pin'/'plate_clamp' or action='update_pin'/'update_clamp'." },
                        "diameter_mm": { "type": "number", "description": "Dowel pin diameter in mm for kind='pin' or action='update_pin'." },
                        "protrusion_mm": { "type": "number", "description": "Dowel pin Z protrusion height above plate top in mm for kind='pin' or action='update_pin'." },
                        "is_reference_datum": { "type": "boolean", "description": "Mark dowel pin as fixture plate reference datum pin for kind='pin' or action='update_pin'." },
                        "snap_to_nearest_valid": { "type": "boolean", "description": "Snap pin/clamp grid coord to nearest valid compatible hole slot (default false when grid specified)." },
                        "bolt_diameter_mm": { "type": "number", "description": "Hold-down bolt diameter in mm for kind='plate_clamp' or action='update_clamp' (defaults to plate threaded hole diameter)." },
                        "strap_mm": { "type": "array", "items": { "type": "number" }, "description": "Plate clamp strap dimensions [length, width, height] in mm." },
                        "strap_length_mm": { "type": "number", "description": "Plate clamp strap length in mm." },
                        "strap_width_mm": { "type": "number", "description": "Plate clamp strap width in mm." },
                        "strap_height_mm": { "type": "number", "description": "Plate clamp strap thickness/height in mm (independent of bolt_diameter_mm)." },
                        "nose_overhang_mm": { "type": "number", "description": "Plate clamp nose overhang forward from bolt center in mm." },
                        "rotary_preset": { "type": "string", "enum": ["carvera_air", "makera_z1", "generic", "custom"], "description": "Rotary module fixture preset." },
                        "chuck_diameter_mm": { "type": "number", "description": "Optional rotary chuck outer diameter override in mm for kind='rotary' (synced to setup.rotary)." },
                        "chuck_length_mm": { "type": "number", "description": "Optional rotary chuck jaw length override in mm for kind='rotary' (synced to setup.rotary)." },
                        "chuck_kind": { "type": "string", "enum": ["three_jaw", "four_jaw", "3_jaw", "4_jaw"], "description": "Optional rotary chuck jaw count override for kind='rotary'." },
                        "jaw_orientation": { "type": "string", "enum": ["forward", "reverse"], "description": "Optional rotary chuck jaw orientation override for kind='rotary'." },
                        "include_tailstock": { "type": "boolean", "description": "Optional tailstock inclusion override for kind='rotary'." },
                        "model_id": { "type": "string", "description": "Project model ID for kind='model'." }
                    }),
                ),
                json!({
                    "vise_preset": { "type": "string", "enum": ["generic", "inception_low_profile"], "description": "Catalog vise preset for kind='vise'." },
                    "jaw_mode": { "type": "string", "enum": ["serrated", "step_smooth_3mm"], "description": "Reversible jaw face mode for Inception Low Profile vise." },
                    "include_vise_body": { "type": "boolean", "description": "Include watertight vise base body beneath jaws." },
                    "axis": { "type": "string", "enum": ["x", "y"], "description": "V-block groove axis ('x' or 'y')." },
                    "v_angle_deg": { "type": "number", "description": "Included V-groove angle in degrees (30..=150, default 90)." },
                    "block_width_mm": { "type": "number", "description": "V-block transverse width in mm (must be > 0)." },
                    "block_length_mm": { "type": "number", "description": "V-block length along groove in mm (must be > 0)." },
                    "block_height_mm": { "type": "number", "description": "V-block total height in mm (must be > 0)." },
                    "groove_depth_mm": { "type": "number", "description": "V-block groove depth downward from top shoulders in mm (must be > 0)." },
                    "pair_count": { "type": "integer", "enum": [1, 2], "description": "V-block count along groove axis (1 or 2)." },
                    "stock_profile": { "type": "string", "enum": ["round_bar", "square_on_diamond"], "description": "Cross-sectional stock profile seated in V-block." },
                    "seat_mode": { "type": "string", "enum": ["auto_seat_stock", "explicit_z"], "description": "V-block vertical seating mode ('auto_seat_stock' seats stock tangent in V-cradle, 'explicit_z' places shoulders at z_ref + z_offset_mm)." },
                    "include_bridge_clamp": { "type": "boolean", "description": "Include overhead bridge strap clamp on V-block." },
                    "preset": { "type": "string", "enum": ["thin_3mm", "thin_eighth_inch", "heavy_quarter_inch", "heavy_6mm", "custom"], "description": "Machinist parallels preset for kind='parallels' (default 'thin_3mm')." },
                    "clamp_axis": { "type": "string", "enum": ["y", "x"], "description": "Clamping axis across which vise jaws or parallel bars are spaced." },
                    "height_mm": { "type": "number", "description": "Machinist parallels elevation height in mm (must be > 0)." },
                    "length_mm": { "type": "number", "description": "Machinist parallels bar length in mm (must be > 0)." },
                    "spacing_mode": { "type": "string", "enum": ["auto", "explicit"], "description": "Parallels spacing mode ('auto' aligns to stock edges, 'explicit' uses explicit_span_mm)." },
                    "explicit_span_mm": { "type": "number", "description": "Explicit outer-to-outer span across clamp_axis in mm when spacing_mode='explicit' (must be > 0)." },
                    "standard": { "type": "string", "enum": ["imperial_123", "metric_255075"], "description": "1-2-3 setup block dimensional standard." },
                    "orientation": { "type": "string", "enum": ["flat_1_up", "on_edge_2_up", "standing_3_up"], "description": "1-2-3 setup block face-up orientation." },
                    "layout": { "type": "string", "enum": ["single", "riser_pair", "end_stop"], "description": "1-2-3 setup block shop-floor layout (default 'single')." },
                    "yaw_deg": { "type": "number", "description": "Yaw rotation in Setup XY plane in degrees." },
                    "pair_spacing_mm": { "type": "number", "description": "Positive center-to-center spacing in mm between twin V-blocks (omit for auto-span) or twin 1-2-3 riser blocks." }
                }),
            ),
            &[],
            rw_annotations(false),
        ),
        tool(
            "workholding_remove",
            "Remove a configured workholding fixture (or a modular fixture-plate dowel pin / hold-down clamp when hardware_id/pin_id/clamp_id is supplied), pruning dangling references and resetting stale fixture-pin WCS origins.",
            json!({
                "setup": { "type": "string", "description": "Setup ID, name, or 0-based index (default Setup 0)." },
                "fixture": { "type": "string", "description": "Fixture ID, name, or 0-based index to remove (or target fixture plate when removing plate hardware)." },
                "fixture_id": { "type": "string", "description": "Optional target fixture plate ID when removing plate hardware." },
                "fixture_index": { "type": "integer", "description": "Optional explicit 0-based fixture index to remove." },
                "hardware_id": { "type": "string", "description": "Optional fixture-plate dowel pin or clamp hardware ID to remove from the target fixture plate." },
                "pin_id": { "type": "string", "description": "Alias for hardware_id when removing a fixture-plate dowel pin." },
                "clamp_id": { "type": "string", "description": "Alias for hardware_id when removing a fixture-plate clamp." }
            }),
            &[],
            rw_annotations(true),
        ),
        tool_open(
            "workholding_wizard",
            "Run ChipCutter's two-sided workholding wizards: dowel flip-jig, modular fixture-plate dowel flip wizard, or contoured soft jaws.",
            json!({
                "wizard": { "type": "string", "enum": ["flip_jig", "plate_flip_wizard", "fixture_plate", "soft_jaws"], "description": "Wizard to execute." },
                "setup": { "type": "string", "description": "Source Setup ID, name, or 0-based index (default Setup 0)." },
                "flip_axis": { "type": "string", "enum": ["x", "y"], "description": "Two-sided flip axis (default 'x')." },
                "pin_diameter_mm": { "type": "number", "description": "Registration dowel pin diameter in mm (default 6.0)." },
                "pin_count": { "type": "integer", "enum": [2, 4], "description": "Dowel pin count for flip_jig or plate_flip_wizard (2 or 4)." },
                "pin_fit_clearance_mm": { "type": "number", "description": "Diametral clearance for dowel holes in flip_jig." },
                "poka_yoke_offset_mm": { "type": "number", "description": "Asymmetric poka-yoke pin offset in mm for flip_jig." },
                "edge_margin_mm": { "type": "number", "description": "Minimum part-to-pin edge margin in mm for flip_jig." },
                "pin_depth_mm": { "type": "number", "description": "Dowel bore depth in mm for flip_jig." },
                "include_spoilboard_setup": { "type": "boolean", "description": "Include spoilboard dowel setup in flip_jig." },
                "plate_preset": { "type": "string", "description": "Modular fixture plate preset for plate_flip_wizard." },
                "pin_protrusion_mm": { "type": "number", "description": "Dowel pin protrusion height in mm for plate_flip_wizard." },
                "pin_bore_depth_mm": { "type": "number", "description": "Dowel bore depth in mm for plate_flip_wizard." },
                "clamp_count": { "type": "integer", "description": "Number of bolt-down clamps (0, 2, or 4) for plate_flip_wizard." },
                "include_vise_prep_setup": { "type": "boolean", "description": "Include Setup 0 vise dowel-prep in plate_flip_wizard." },
                "anchor_wcs_to_reference_pin": { "type": "boolean", "description": "Anchor Setup 1 & 2 WCS to reference pin in plate_flip_wizard." },
                "z_datum": { "type": "string", "description": "Pin WCS Z datum for plate_flip_wizard." },
                "include_localized_facing": { "type": "boolean", "description": "Generate localized facing window in plate_flip_wizard." },
                "include_perimeter_tabs": { "type": "boolean", "description": "Generate tabbed perimeter contour in plate_flip_wizard." },
                "emit_probe_datum_macro": { "type": "boolean", "description": "Emit probe datum macro in plate_flip_wizard." },
                "clamp_axis": { "type": "string", "enum": ["x", "y"], "description": "Clamping axis for soft_jaws." },
                "jaw_width_mm": { "type": "number", "description": "Soft jaw width in mm." },
                "jaw_depth_mm": { "type": "number", "description": "Soft jaw depth in mm." },
                "jaw_height_mm": { "type": "number", "description": "Soft jaw height in mm." },
                "jaw_gap_mm": { "type": "number", "description": "Soft jaw spacing gap in mm." },
                "grip_depth_mm": { "type": "number", "description": "Soft jaw pocket grip depth in mm." },
                "part_clearance_mm": { "type": "number", "description": "Soft jaw part radial clearance in mm." },
                "corner_relief_radius_mm": { "type": "number", "description": "Soft jaw dogbone corner relief radius in mm." },
                "bolt_pattern": { "type": "string", "enum": ["none", "kurt6", "milo4", "carvera", "inception_low_profile"], "description": "Optional mounting bolt counterbore pattern for soft_jaws." },
                "create_machining_setup": { "type": "boolean", "description": "Create soft-jaw machining setup in project (default true)." },
                "export_stl_dir": { "type": "string", "description": "Optional workspace-scoped directory to export fixed_jaw.stl and movable_jaw.stl." }
            }),
            &["wizard"],
            rw_annotations(false),
        ),
        tool_open(
            "keepout_manage",
            "List, add, edit, remove, link, unlink, apply, promote, detach, or reorder shared Avoid / Keep-Out regions across operations and setups.",
            json!({
                "action": { "type": "string", "enum": ["list", "add", "edit", "remove", "link", "unlink", "apply_to_setup", "promote_local", "detach_to_local", "reorder"], "description": "Keep-out action." },
                "id": { "type": "string", "description": "Keep-out region ID (or name/index for lookup)." },
                "name": { "type": "string", "description": "Display name for keep-out region." },
                "setup": { "type": "string", "description": "Target Setup ID/name/index." },
                "op": { "type": "string", "description": "Target Operation ID/name (for link/unlink/promote_local/detach_to_local or optional immediate link on add)." },
                "clearance_mm": { "type": "number", "description": "Radial keep-out clearance in mm (default 2.0 on add)." },
                "axial_clearance_mm": { "type": "number", "description": "Optional axial keep-out clearance in mm." },
                "fixture_ids": { "type": "array", "items": { "type": "string" }, "description": "Fixture IDs bound to the shared keep-out region." },
                "suppressed": { "type": "boolean", "description": "Whether the shared keep-out region is suppressed." },
                "linked": { "type": "boolean", "description": "Link (true, default) or unlink (false) when action='apply_to_setup'." },
                "avoid_all_fixtures": { "type": "boolean", "description": "Enable/disable avoid_all_fixtures across setup operations when action='apply_to_setup'." },
                "to_index": { "type": "integer", "description": "Destination 0-based index for 'reorder'." },
                "sketch_entities": { "type": "array", "items": { "type": "string" }, "description": "Sketch references (e.g. 'sk_1/entity/clamp_zone') to bind as avoid geometry." }
            }),
            &["action"],
            rw_annotations(false),
        ),
        // ── 5. Tools, Materials, Machines, & Posts (8) ─────────────────────────
        tool(
            "tools_list",
            "List tools in the active project or the Unified Global Tool Library (built-in + user custom tools).",
            json!({
                "scope": { "type": "string", "enum": ["project", "global"], "description": "Library scope (default 'project')." },
                "machine": { "type": "string", "description": "Optional machine ID to highlight preferred tools in global scope." }
            }),
            &[],
            ro_annotations(),
        ),
        tool(
            "tools_inspect",
            "Inspect canonical derived cutter dimensions, stepped holder profile table, and evaluate exact axial radius R(dZ), diameter Dia(dZ), and profile zone (tip/flute/taper/neck/shank/holder) at arbitrary axial heights dZ >= 0 above the cutter tip.",
            json!({
                "tool": { "type": "string", "description": "Tool ID, tool number ('T1' or '1'), or tool name." },
                "scope": { "type": "string", "enum": ["auto", "project", "global"], "description": "Tool lookup scope (default 'auto': checks project tools then global library)." },
                "probe_dz_mm": {
                    "type": "array",
                    "items": { "type": "number" },
                    "description": "Optional list of axial heights dZ >= 0 in mm above the cutter tip to evaluate R(dZ), Dia(dZ), and profile zone."
                }
            }),
            &["tool"],
            ro_annotations(),
        ),
        tool_open(
            "tools_manage",
            "List, add, inspect, edit, duplicate, remove, prune unused, sync from machine or global library, import Fusion 360 tools, or upsert/remove cutting presets on project or global tools.",
            json!({
                "action": { "type": "string", "enum": ["list", "inspect", "add", "edit", "duplicate", "remove", "prune_unused", "sync_from_global", "sync_from_machine", "import_fusion", "add_preset", "upsert_preset", "remove_preset"], "description": "Tool management action." },
                "scope": { "type": "string", "enum": ["project", "global"], "description": "Target scope (default 'project')." },
                "tool": { "type": "string", "description": "Tool ID, number ('T1'), or name." },
                "name": { "type": "string", "description": "Tool display name." },
                "new_id": { "type": "string", "description": "Optional explicit ID for 'duplicate' or rename in 'edit'." },
                "tool_number": { "type": "integer", "description": "Tool magazine/ATC number (e.g. 1)." },
                "cutter_type": { "type": "string", "enum": ["flat", "ball", "tapered_ball", "bull_nose", "chamfer", "drill", "face_mill", "thread_mill", "lollipop", "slot_mill", "dovetail"], "description": "Cutter geometry type for 'add'." },
                "diameter_mm": { "type": "number", "description": "Cutting diameter in mm (for 'add' or 'edit')." },
                "tip_diameter_mm": { "type": "number", "description": "Tip diameter in mm: flat tip for chamfer or ball tip for tapered_ball (for 'add' or 'edit')." },
                "taper_angle_deg": { "type": "number", "description": "Per-side taper half-angle in degrees for tapered_ball (0 < angle < 45; for 'add' or 'edit')." },
                "shank_diameter_mm": { "type": "number", "description": "Shank diameter in mm (for 'add' or 'edit')." },
                "flute_length_mm": { "type": "number", "description": "Length of cut (LOC) in mm (for 'add' or 'edit')." },
                "overall_length_mm": { "type": "number", "description": "Overall tool length in mm (for 'add' or 'edit')." },
                "stickout_mm": { "type": "number", "description": "Tool stickout below collet in mm (for 'add' or 'edit')." },
                "flutes": { "type": "integer", "description": "Flute count (for 'add' or 'edit')." },
                "corner_radius_mm": { "type": "number", "description": "Corner radius in mm (bull_nose/face_mill/slot_mill/dovetail; for 'add' or 'edit')." },
                "included_angle_deg": { "type": "number", "description": "Included angle in degrees (chamfer/drill; for 'add' or 'edit')." },
                "force": { "type": "boolean", "description": "When true on action='remove', detach primary & V-Carve clearing references, dirty dependent ops, and remove the tool." },
                "overwrite_existing": { "type": "boolean", "description": "Overwrite matching embedded project tools during sync_from_machine / sync_from_global / import_fusion (default true for sync, false for import_fusion)." },
                "prune_unused": { "type": "boolean", "description": "Prune unreferenced embedded project tools after sync_from_machine / sync_from_global." },
                "machine": { "type": "string", "description": "Optional machine ID or .machine.toml override for sync_from_machine / sync_from_global / inspect." },
                "fusion_path": { "type": "string", "description": "Path to Fusion 360 .json/.tools file (for 'import_fusion')." },
                "material_id": { "type": "string", "description": "Material ID for 'add_preset' / 'upsert_preset' (derives physics preset)." },
                "preset_id": { "type": "string", "description": "Cutting preset ID for 'upsert_preset' / 'remove_preset'." },
                "preset": { "type": "object", "description": "Optional full CuttingPreset JSON payload for 'upsert_preset' / 'add_preset'." }
            }),
            &["action"],
            rw_annotations(false),
        ),
        tool(
            "tools_calc",
            "Compute coupled spindle RPM, linear feedrate, chipload, radial chip-thinning multiplier, and effective chip thickness.",
            json!({
                "diameter_mm": { "type": "number", "description": "Cutter diameter in mm." },
                "flutes": { "type": "integer", "description": "Number of flutes." },
                "surface_speed_m_min": { "type": "number", "description": "Surface speed in m/min (Vc)." },
                "sfm": { "type": "number", "description": "Surface speed in SFM (alternative to surface_speed_m_min)." },
                "rpm": { "type": "number", "description": "Explicit spindle RPM (alternative to surface speed)." },
                "chipload_mm": { "type": "number", "description": "Target chipload per tooth in mm." },
                "feed_mm_min": { "type": "number", "description": "Explicit linear cutting feedrate in mm/min (alternative to chipload_mm; derives chipload)." },
                "ae_mm": { "type": "number", "description": "Radial engagement (stepover) in mm for chip-thinning adjustment." },
                "max_thinning_mult": { "type": "number", "description": "Maximum chip-thinning multiplier cap (default 2.5)." }
            }),
            &["diameter_mm", "flutes"],
            ro_annotations(),
        ),
        tool(
            "tools_match_preset",
            "Match a project or global tool against a workpiece material and return the best preset, match quality, and derived physics parameters.",
            json!({
                "tool": { "type": "string", "description": "Tool ID, number ('T1'), or name." },
                "material": { "type": "string", "description": "Workpiece material ID (defaults to active project's workpiece material)." },
                "scope": { "type": "string", "enum": ["project", "global"], "description": "Tool lookup scope (default 'project')." }
            }),
            &["tool"],
            ro_annotations(),
        ),
        tool(
            "materials_list",
            "List all 13 built-in workpiece materials with cutting speeds, chipload scales, specific cutting energy, and coolant defaults.",
            json!({}),
            &[],
            ro_annotations(),
        ),
        tool_open(
            "machines_manage",
            "List, inspect, clone, edit, delete, export, or import CNC machine definitions (built-in machines are strictly read-only; custom profiles persist in OS user config dir or explicit .machine.toml files).",
            json!({
                "action": { "type": "string", "enum": ["list", "inspect", "clone", "edit", "delete", "export", "import"], "description": "Machine library action." },
                "id": { "type": "string", "description": "Machine preset ID (mutually exclusive with 'file')." },
                "file": { "type": "string", "description": "Explicit .machine.toml file path for 'inspect' or 'edit' (mutually exclusive with 'id')." },
                "save_file": { "type": "string", "description": "Optional explicit destination .machine.toml file path for 'edit'." },
                "new_id": { "type": "string", "description": "New custom machine ID (for 'clone')." },
                "name": { "type": "string", "description": "Machine display name." },
                "default_post_profile": { "type": "string", "description": "Default 3-axis post-processor preset ID (for 'edit'; mutually exclusive with default_post_profile_file)." },
                "default_post_profile_file": { "type": "string", "description": "Default 3-axis post-processor external .post.toml file path (for 'edit'; mutually exclusive with default_post_profile)." },
                "default_post_profile_4axis": { "type": "string", "description": "Default 4-axis post-processor preset ID (for 'edit'; mutually exclusive with default_post_profile_4axis_file)." },
                "default_post_profile_4axis_file": { "type": "string", "description": "Default 4-axis post-processor external .post.toml file path (for 'edit'; mutually exclusive with default_post_profile_4axis)." },
                "program_header_override": { "type": ["array", "null"], "items": { "type": "string" }, "description": "Custom preamble G-code override lines (or null to inherit from linked post)." },
                "program_footer_override": { "type": ["array", "null"], "items": { "type": "string" }, "description": "Custom postamble G-code override lines (or null to inherit from linked post)." },
                "clear_preamble": { "type": "boolean", "description": "Reset custom preamble override to inherit from linked post." },
                "clear_postamble": { "type": "boolean", "description": "Reset custom postamble override to inherit from linked post." },
                "gcode_conflict_policy": { "type": "string", "enum": ["keep", "overwrite"], "description": "Policy when switching default post-processor with customized preamble/postamble (omit to receive confirmation_required divergence report)." },
                "max_rpm": { "type": "number", "description": "Spindle max RPM override (for 'edit')." },
                "min_rpm": { "type": "number", "description": "Spindle min RPM override (for 'edit')." },
                "power_watts": { "type": "number", "description": "Spindle rated power in watts (for 'edit')." },
                "travel_x_mm": { "type": "number", "description": "Machine X-axis travel envelope in mm (for 'edit')." },
                "travel_y_mm": { "type": "number", "description": "Machine Y-axis travel envelope in mm (for 'edit')." },
                "travel_z_mm": { "type": "number", "description": "Machine Z-axis travel envelope in mm (for 'edit')." },
                "travel_mm": { "type": "array", "items": { "type": "number" }, "description": "Machine XYZ travel envelope [x, y, z] in mm (for 'edit')." },
                "path": { "type": "string", "description": "File path for 'export' or 'import'." }
            }),
            &["action"],
            rw_annotations(false),
        ),
        tool_open(
            "posts_manage",
            "List, inspect, clone, edit, delete, export, or import post-processor profiles (built-in profiles are strictly read-only; custom profiles persist in OS user config dir or explicit .post.toml files).",
            json!({
                "action": { "type": "string", "enum": ["list", "inspect", "clone", "edit", "delete", "export", "import"], "description": "Post-processor action." },
                "id": { "type": "string", "description": "Post-processor preset ID (mutually exclusive with 'file')." },
                "file": { "type": "string", "description": "Explicit .post.toml file path for 'inspect' or 'edit' (mutually exclusive with 'id')." },
                "save_file": { "type": "string", "description": "Optional explicit destination .post.toml file path for 'edit'." },
                "new_id": { "type": "string", "description": "New custom post ID (for 'clone')." },
                "name": { "type": "string", "description": "Post profile display name." },
                "extension": { "type": "string", "description": "G-code file extension (e.g. 'nc', 'gcode')." },
                "units": { "type": "string", "enum": ["mm", "in"], "description": "Output units (G21 vs G20)." },
                "coord_decimals": { "type": "integer", "description": "Number of decimal places for G-code coordinate output (for 'edit')." },
                "path": { "type": "string", "description": "File path for 'export' or 'import'." }
            }),
            &["action"],
            rw_annotations(false),
        ),
        // ── 6. Operations (7) ──────────────────────────────────────────────────
        tool(
            "op_list",
            "List CAM operations in the active project (optionally filtered to a single Setup) with strategy, tool, status, and selection counts.",
            json!({
                "setup": { "type": "string", "description": "Optional Setup ID, name, or 0-based index filter." }
            }),
            &[],
            ro_annotations(),
        ),
        tool(
            "op_inspect",
            "Inspect full configuration of a CAM operation including strategy parameters, heights, passes, linking, tool, preset, and geometry selections.",
            json!({
                "op": { "type": "string", "description": "Operation ID, name, or 0-based index." },
                "setup": { "type": "string", "description": "Optional Setup disambiguator (ID, name, or index)." }
            }),
            &["op"],
            ro_annotations(),
        ),
        tool(
            "toolpath_inspect",
            "Inspect generated toolpath geometry, kinematics, spatial/rotary envelopes, distinct cutting Z levels, stepdown/stepover/cusp, entry/tab alignment, climb-vs-conventional share, corner feed slowdown, and optional minimum clearances to fixtures, keep-out regions, rotary chuck/tailstock, islands, walls, and relieved cutter neck.",
            json!({
                "op": { "type": ["string", "integer"], "description": "Operation ID, name, or 0-based index." },
                "setup": { "type": ["string", "integer"], "description": "Optional Setup ID, name, or 0-based index." },
                "include_clearances": { "type": "boolean", "description": "When true, compute minimum clearances to fixtures, keep-outs, rotary chuck/tailstock, islands, walls, and relieved cutter neck (default false)." }
            }),
            &["op"],
            ro_annotations(),
        ),
        tool_open(
            "op_add",
            "Add a new CAM operation of any of the 18 ChipCutter strategies (plus 'adaptive_2d') to a Setup with tool, preset, heights, passes, tabs, and optional strategy JSON overrides.",
            json!({
                "strategy": {
                    "type": "string",
                    "enum": [
                        "facing", "contour_2d", "pocket_2d", "adaptive_2d", "drill_bore",
                        "chamfer_trace", "vcarve", "waterline_3d", "adaptive_3d", "parallel_3d",
                        "scallop_3d", "pencil_3d", "deburr_3d", "rotary_2linear", "rotary_4axis_sim",
                        "thread_mill", "slot_undercut", "dovetail", "undercut_3d"
                    ],
                    "description": "CAM machining strategy."
                },
                "setup": { "type": "string", "description": "Target Setup ID, name, or 0-based index (default Setup 0)." },
                "id": { "type": "string", "description": "Optional explicit operation ID." },
                "name": { "type": "string", "description": "Optional display name." },
                "tool": { "type": "string", "description": "Tool ID, number ('T1'), or name (auto-embedded from global library if needed)." },
                "preset": { "type": "string", "description": "Cutting preset ID or 'auto' for physics-derived feeds/speeds." },
                "clearance": { "type": "string", "description": "Clearance Z height spec (e.g. 'setup_clearance', 'stock_top+10')." },
                "retract": { "type": "string", "description": "Retract Z height spec (e.g. 'setup_retract', 'stock_top+5')." },
                "feed_height": { "type": "string", "description": "Feed Z height spec (e.g. 'operation_top+2')." },
                "top": { "type": "string", "description": "Top Z height spec (e.g. 'from_selection', 'stock_top', 'model_top')." },
                "bottom": { "type": "string", "description": "Bottom Z height spec (e.g. 'from_selection', 'stock_bottom', 'stock_top-3')." },
                "stepdown": { "type": "string", "description": "Axial stepdown in mm or expression." },
                "multiple_depths": { "type": "boolean", "description": "Enable multi-depth axial stepping." },
                "stepover": { "type": "string", "description": "Radial stepover / optimal load in mm or expression." },
                "stock_radial": { "type": "string", "description": "Radial stock to leave in mm." },
                "stock_axial": { "type": "string", "description": "Axial stock to leave in mm." },
                "rpm": { "type": "number", "description": "Spindle speed override (RPM)." },
                "feed": { "type": "number", "description": "Cutting feedrate override (mm/min)." },
                "plunge_feed": { "type": "number", "description": "Plunge feedrate override (mm/min)." },
                "tabs_count": { "type": "integer", "description": "Holding tab count for contour_2d." },
                "tabs_width": { "type": "string", "description": "Holding tab width in mm." },
                "tabs_height": { "type": "string", "description": "Holding tab height in mm." },
                "tabs_shape": { "type": "string", "enum": ["triangular", "rectangular"], "description": "Holding tab cross-section shape for contour_2d." },
                "shared_tabs": { "type": "boolean", "description": "Bridge closely spaced adjacent nested contours with synchronized shared holding tabs on contour_2d." },
                "shared_tab_max_gap_mm": { "type": "string", "description": "Maximum wall-to-wall gap (mm or expression) between adjacent contours for shared holding tabs." },
                "params_patch": { "type": "object", "description": "Optional JSON patch merged into strategy params." }
            }),
            &["strategy"],
            rw_annotations(false),
        ),
        tool_open(
            "op_edit",
            "Edit an existing CAM operation's name, tool, preset, Z heights, passes, tabs, rest machining, feed optimization, or strategy params (propagating Rest DAG dirty flags).",
            json!({
                "op": { "type": "string", "description": "Operation ID, name, or 0-based index." },
                "setup": { "type": "string", "description": "Optional Setup disambiguator." },
                "name": { "type": "string", "description": "Updated display name." },
                "tool": { "type": "string", "description": "Updated tool ID, number ('T1'), or name." },
                "preset": { "type": "string", "description": "Updated preset ID ('auto' or 'none')." },
                "clearance": { "type": "string", "description": "Clearance Z height spec." },
                "retract": { "type": "string", "description": "Retract Z height spec." },
                "feed_height": { "type": "string", "description": "Feed Z height spec." },
                "top": { "type": "string", "description": "Top Z height spec." },
                "bottom": { "type": "string", "description": "Bottom Z height spec." },
                "stepdown": { "type": "string", "description": "Axial stepdown in mm or expression." },
                "multiple_depths": { "type": "boolean", "description": "Enable/disable multiple depths." },
                "stepover": { "type": "string", "description": "Radial stepover in mm or expression." },
                "stock_radial": { "type": "string", "description": "Radial stock to leave in mm." },
                "stock_axial": { "type": "string", "description": "Axial stock to leave in mm." },
                "rpm": { "type": "number", "description": "Spindle speed override (RPM)." },
                "feed": { "type": "number", "description": "Cutting feedrate override (mm/min)." },
                "plunge_feed": { "type": "number", "description": "Plunge feedrate override (mm/min)." },
                "rest_mode": { "type": "string", "enum": ["off", "preceding", "reference_tool"], "description": "2.5D/3D rest machining mode." },
                "feed_opt": { "type": "boolean", "description": "Enable/disable corner feedrate optimization." },
                "tabs_count": { "type": "integer", "description": "Holding tab count for contour_2d (0 disables)." },
                "tabs_width": { "type": "string", "description": "Holding tab width in mm." },
                "tabs_height": { "type": "string", "description": "Holding tab height in mm." },
                "tabs_shape": { "type": "string", "enum": ["triangular", "rectangular"], "description": "Holding tab cross-section shape for contour_2d." },
                "shared_tabs": { "type": "boolean", "description": "Enable/disable shared holding tabs bridging adjacent nested contours on contour_2d." },
                "shared_tab_max_gap_mm": { "type": "string", "description": "Maximum wall-to-wall gap (mm or expression, or 'auto') for shared holding tabs on contour_2d." },
                "tabs_enabled": { "type": "boolean", "description": "Enable/disable holding tabs on contour_2d." },
                "manual_tabs": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "contour_index": { "type": "integer" },
                            "s_norm": { "type": "number" },
                            "world_point_mm": { "type": "array", "items": { "type": "number" } }
                        },
                        "required": ["s_norm", "world_point_mm"]
                    },
                    "description": "Explicit manual holding-tab anchors for contour_2d."
                },
                "clear_feed_overrides": { "type": "boolean", "description": "Clear manual feed overrides when reassigning 'tool'." },
                "materialize_derived_preset": { "type": "boolean", "description": "Materialize a physics-derived cutting preset onto the operation's embedded tool and clear feed overrides." },
                "params_patch": { "type": "object", "description": "Optional JSON patch merged into strategy params." }
            }),
            &["op"],
            rw_annotations(false),
        ),
        tool(
            "op_select",
            "Bind 3D B-Rep faces/holes/edges or 2D sketch regions/entities/layers to a CAM operation's geometry selection.",
            json!({
                "op": { "type": "string", "description": "Operation ID, name, or 0-based index." },
                "setup": { "type": "string", "description": "Optional Setup disambiguator." },
                "target": { "type": "string", "enum": ["machining", "local_avoid"], "description": "Selection target list (default 'machining')." },
                "mode": { "type": "string", "enum": ["replace", "append", "add", "toggle", "remove", "clear"], "description": "Selection update mode (default 'replace')." },
                "faces": { "type": "array", "items": { "type": "integer" }, "description": "Planar B-Rep face IDs." },
                "holes": { "type": "array", "items": { "type": "integer" }, "description": "Cylindrical hole B-Rep face IDs." },
                "edges": { "type": "array", "items": { "type": "integer" }, "description": "B-Rep edge IDs." },
                "sketches": { "type": "array", "items": { "type": "string" }, "description": "Sketch selectors ('<sketch_id>', '<sketch_id>/entity/<entity_id>', or '<sketch_id>/region/<region_id>')." },
                "part_outer_silhouettes": { "description": "Set true for outer XY silhouettes of all included 3D parts, or an array of '<model_id>[:<body_index>][#<instance_id>]' selectors." }
            }),
            &["op"],
            rw_annotations(false),
        ),
        tool(
            "op_manage",
            "Suppress, unsuppress, duplicate, remove, reorder, or materialize a derived cutting preset on a CAM operation within its Setup (propagating Rest DAG dirty invalidation).",
            json!({
                "action": { "type": "string", "enum": ["suppress", "unsuppress", "duplicate", "remove", "reorder", "materialize_derived_preset"], "description": "Operation lifecycle/preset action." },
                "op": { "type": "string", "description": "Operation ID, name, or 0-based index." },
                "setup": { "type": "string", "description": "Optional Setup disambiguator." },
                "to_index": { "type": "integer", "description": "Destination 0-based index (for 'reorder')." },
                "machine": { "type": "string", "description": "Optional machine ID override for 'materialize_derived_preset'." },
                "max_spindle_rpm": { "type": "number", "description": "Optional spindle RPM ceiling for 'materialize_derived_preset'." }
            }),
            &["action", "op"],
            rw_annotations(false),
        ),
        // ── 7. Advisor, Pipeline, Bundles, & Samples (8) ───────────────────────
        tool(
            "advisor_check",
            "Run the cutting-physics machinability advisor (spindle power load %, MRR, tool deflection, rubbing, chip-weld, helical plunge hazards) across the active project.",
            json!({
                "machine": { "type": "string", "description": "Optional machine ID or .machine.toml override." },
                "setup": { "type": "string", "description": "Optional Setup ID, name, or 0-based index filter." },
                "op": { "type": "string", "description": "Optional Operation ID or name filter." },
                "strict": { "type": "boolean", "description": "If true, mark report failed when any Critical finding exists." }
            }),
            &[],
            ro_annotations(),
        ),
        tool(
            "advisor_fix",
            "Apply recommended cutting-physics MachinabilityFix actions (converging up to 4 passes) to operations in the active project.",
            json!({
                "machine": { "type": "string", "description": "Optional machine ID override." },
                "setup": { "type": "string", "description": "Optional Setup filter." },
                "op": { "type": "string", "description": "Optional Operation filter." },
                "all": { "type": "boolean", "description": "Apply Warning/Info fixes in addition to Critical fixes." }
            }),
            &[],
            rw_annotations(false),
        ),
        tool(
            "validate",
            "Validate the active project's model hashes, tools, Setups, WCS, selections, Z-height hierarchy, machine limits, and optional parallel toolpath generation & physics checks.",
            json!({
                "generate": { "type": "boolean", "description": "Also generate enabled toolpaths and verify non-empty CL output." },
                "machine": { "type": "string", "description": "Optional machine ID override." },
                "physics": { "type": "boolean", "description": "Include cutting-physics machinability report." },
                "strict_physics": { "type": "boolean", "description": "Fail validation if any Critical physics finding is present (implies physics=true)." }
            }),
            &[],
            ro_annotations(),
        ),
        tool(
            "generate",
            "Generate all enabled (or filtered) toolpaths in parallel (resolving Rest Machining and carryover DAG dependencies without mutating unrelated operations) and optionally emit structured JSON CL-data to a file.",
            json!({
                "setup": { "type": "string", "description": "Optional Setup ID, name, or 0-based index filter." },
                "setup_id": { "type": "string", "description": "Alias for 'setup'." },
                "op": { "type": "string", "description": "Optional Operation ID or name filter (generates target + required upstream Rest dependencies only)." },
                "op_id": { "type": "string", "description": "Alias for 'op'." },
                "emit_cl_path": { "type": "string", "description": "Optional path to write a JSON CL-data bundle." }
            }),
            &[],
            ro_annotations(),
        ),
        tool(
            "simulate",
            "Run headless stock-removal simulation (Heightmap, Tri-Dexel, or Cylindrical) with 6-rule crash/gouge/fixture verification and volumetric error metrology.",
            json!({
                "setup": { "type": "string", "description": "Optional Setup filter (default simulates active Setup 0, or all Setups when all_setups=true)." },
                "engine": { "type": "string", "enum": ["heightmap", "tri-dexel", "tri_dexel"], "description": "Simulation engine (default 'heightmap'; auto-upgrades to tri-dexel when carryover/undercuts require it)." },
                "backend": { "type": "string", "enum": ["auto", "cpu", "gpu"], "description": "Compute backend (default 'auto'; uses GPU when available with deterministic CPU fallback)." },
                "resolution": { "type": "string", "enum": ["standard", "fine", "ultra"], "description": "Grid resolution tier (default 'standard')." },
                "tolerance_mm": { "type": "number", "description": "Surface deviation pass tolerance in mm (default 0.05)." },
                "gouge_tol_mm": { "type": "number", "description": "Target-part gouge verification tolerance in mm (default 0.05)." },
                "all_setups": { "type": "boolean", "description": "Simulate all Setups sequentially with volumetric stock carryover (or query cumulative multi-setup metrics when query_only=true)." },
                "query_only": { "type": "boolean", "description": "When true, read cached per-setup simulation metrology (and optional probes) via ProjectSession::query without re-running simulation." },
                "surface_finish": { "type": "boolean", "description": "Evaluate per-vertex effective cutting speed, rubbing/dwell/spike zones, and theoretical surface finish roughness." },
                "verify_tabs": { "type": "boolean", "description": "Verify uncut holding-tab bridges remain intact." },
                "initial_stock_from_part": { "type": "boolean", "description": "Initialize volumetric Tri-Dexel stock directly from the target 3D part solid." },
                "smooth_preview": { "type": "boolean", "description": "Extract raw vs. crease-preserving smoothed preview meshes and verify metrology invariance." },
                "probe_rays": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "origin": { "type": "array", "items": { "type": "number" } },
                            "dir": { "type": "array", "items": { "type": "number" } }
                        },
                        "required": ["origin", "dir"]
                    },
                    "description": "Optional WCS rays [{origin: [x,y,z], dir: [dx,dy,dz]}] to probe solid spans in final simulated stock."
                },
                "rotary_u_zones": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "u_min_mm": { "type": "number" },
                            "u_max_mm": { "type": "number" }
                        },
                        "required": ["u_min_mm", "u_max_mm"]
                    },
                    "description": "Optional axial U-intervals [{u_min_mm, u_max_mm}] for cylindrical rotary surface metrology."
                },
                "cl_bundle_path": { "type": "string", "description": "Optional workspace-scoped path to a pre-built JSON CL-data bundle to simulate instead of regenerating toolpaths." },
                "export_stock_stl": { "type": "string", "description": "Optional path to export final stock mesh as binary STL." },
                "report_path": { "type": "string", "description": "Optional path to write JSON simulation report." }
            }),
            &[],
            ro_annotations(),
        ),
        tool(
            "verify_gcode",
            "Parse standalone external G-code (from workspace-scoped gcode_path or inline gcode_text) and execute 6-rule volumetric Tri-Dexel/Heightmap crash & gouge verification with exact 1-based line provenance.",
            json!({
                "gcode_path": { "type": "string", "description": "Workspace-scoped path to external G-code file (.nc/.ngc/.tap/.gcode/.cnc); mutually exclusive with gcode_text." },
                "gcode_text": { "type": "string", "description": "Inline G-code program text; mutually exclusive with gcode_path." },
                "tools": {
                    "description": "Optional per-T# cutter geometry overrides (array of {tool_number, diameter_mm, type ('flat'|'ball'|'tapered_ball'|'bull'|'drill'|'chamfer'), is_tapered_ball, tip_diameter_mm, included_angle_deg, taper_angle_deg, flute_length_mm, stickout_length_mm, shank_diameter_mm, corner_radius_mm, name} or map keyed by T#)."
                },
                "tool_library_path": {
                    "type": "string",
                    "description": "Optional workspace-scoped path to a ChipCutter TOML tool library (.tools.toml) used to resolve unhinted T# tool numbers."
                },
                "stock": {
                    "description": "Optional raw stock spec: 'auto' or {mode: 'auto'|'box'|'box_centered'|'cylinder', ...}."
                },
                "target_path": { "type": "string", "description": "Optional workspace-scoped reference 3D CAD/mesh model (.step/.stp/.stl/.obj/.3mf) for Rule 2 target gouge checks." },
                "machine": { "type": "string", "description": "Optional machine definition ID or .machine.toml path for travel/RPM/feed limit checks." },
                "engine": { "type": "string", "enum": ["tri-dexel", "tri_dexel", "heightmap"], "description": "Volumetric simulation engine (default 'tri-dexel')." },
                "resolution": { "type": "string", "enum": ["standard", "fine", "ultra"], "description": "Grid resolution tier (default 'standard')." },
                "backend": { "type": "string", "enum": ["auto", "cpu", "gpu"], "description": "Compute backend (default 'auto')." },
                "gouge_tol_mm": { "type": "number", "description": "Target-part gouge verification tolerance in mm (default 0.05)." },
                "rapid_crash_tol_mm": { "type": "number", "description": "Rapid-into-stock crash tolerance in mm (default 0.05)." },
                "arc_ijk": { "type": "string", "enum": ["incremental", "absolute"], "description": "Default IJK arc center mode when neither G91.1 nor G90.1 is specified (default 'incremental')." },
                "units_fallback": { "type": "string", "enum": ["mm", "in"], "description": "Fallback units when G20/G21 is omitted (default 'mm')." },
                "strict": { "type": "boolean", "description": "When true, mark passed=false if any parse, fallback-tool, machine, or simulation warning is present." },
                "report_path": { "type": "string", "description": "Optional workspace-scoped path to write deterministic JSON report." },
                "export_stock_stl": { "type": "string", "description": "Optional workspace-scoped path to export final simulated stock mesh as binary STL." }
            }),
            &[],
            ro_annotations(),
        ),
        tool(
            "build_gcode",
            "Validate, generate toolpaths, run mandatory pre-post physical simulation (blocking on any critical crash/gouge/fixture collision), and post-process verified G-code files + build_summary.json.",
            json!({
                "output_dir": { "type": "string", "description": "Destination directory for G-code output files and build_summary.json." },
                "setup": { "type": "string", "description": "Optional Setup ID/name/index filter." },
                "post": { "type": "string", "description": "Optional post-processor preset ID override (mutually exclusive with post_profile_file)." },
                "post_profile": { "type": "string", "description": "Alias for 'post' preset ID override (mutually exclusive with post_profile_file)." },
                "post_profile_file": { "type": "string", "description": "Optional explicit external .post.toml file path override (mutually exclusive with post / post_profile)." },
                "backend": { "type": "string", "enum": ["auto", "cpu", "gpu"], "description": "Compute backend for mandatory pre-post simulation (default 'auto'; uses GPU when available with deterministic CPU fallback)." },
                "allow_warnings": { "type": "boolean", "description": "Permit non-critical warnings (critical crashes/gouges always block)." }
            }),
            &["output_dir"],
            rw_annotations(false),
        ),
        tool(
            "bundle_manage",
            "Pack a .chip.toml project and its assets into a portable .chipz archive, or unpack a .chipz archive to a directory (with zip-slip protection).",
            json!({
                "action": { "type": "string", "enum": ["pack", "unpack"], "description": "Bundle action." },
                "source_path": { "type": "string", "description": "Source .chip.toml (for 'pack', defaults to active project_path) or .chipz archive (for 'unpack')." },
                "output_path": { "type": "string", "description": "Destination .chipz file (for 'pack') or output directory (for 'unpack')." },
                "allow_external_assets": { "type": "boolean", "description": "Allow packing assets outside the project directory (for 'pack')." }
            }),
            &["action", "output_path"],
            rw_annotations(false),
        ),
        tool(
            "samples_manage",
            "List all built-in ChipCutter sample/tutorial slugs or load a programmatic sample project (with its CAD/mesh asset) into the active session.",
            json!({
                "action": { "type": "string", "enum": ["list", "load"], "description": "Sample action ('list' enumerates built-in samples; 'load' opens a sample into the active session)." },
                "slug": { "type": "string", "description": "Built-in sample slug (e.g. 'machined-plate', 'pure2d-router-panel', 'cam-torture') for 'load'." },
                "empty_project": { "type": "boolean", "description": "Load sample CAD/stock without pre-populated operations." }
            }),
            &["action"],
            rw_annotations(false),
        ),
    ]
}
