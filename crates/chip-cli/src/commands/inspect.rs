use std::path::PathBuf;

use crate::io::CliExitCode;

use chip_cad::{
    CadKernel, CurveKind, FaceId, MeshImportOptions, MeshUnitKind, MonstertruckKernel, SurfaceKind,
    group_coaxial_holes, is_mesh_extension, load_mesh_cad_document,
};
use chip_math::{ArcSegment2D, DEFAULT_TESS_CHORD_TOL_MM, DVec3, DisplayUnit};
use chip_sketch::{
    DxfImportOptions, SvgImportOptions, VectorImportUnits, import_dxf_path, import_svg_path,
};
use clap::Args;
use serde::Serialize;

use super::import_mesh::parse_mesh_unit_override;

#[derive(Debug, Args)]
pub struct InspectArgs {
    /// Path to `.step`, `.stp`, `.stl`, `.obj`, `.3mf`, `.dxf`, or `.svg` file.
    pub path: PathBuf,
    /// Display unit for dimensions (`mm` or `in`).
    #[arg(long, default_value = "mm")]
    pub units: String,
    /// Optional mesh unit override (`auto`, `mm`, `in`, `cm`, `m`, `ft`, `um`) for `.stl`/`.obj`/`.3mf`.
    #[arg(long, default_value = "auto")]
    pub mesh_units: String,
    /// SVG unitless pixel DPI (`96` CSS/Inkscape, `72` Illustrator, `90` legacy Inkscape).
    #[arg(long, default_value_t = 96.0)]
    pub svg_dpi: f64,
    /// Endpoint gap-healing join tolerance in millimeters (`0.0` disables gap healing).
    #[arg(long, default_value_t = 0.05)]
    pub join_tol: f64,
    /// Emit structured JSON inspection summary to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Serialize)]
struct BoundsMmJson {
    min: [f64; 3],
    max: [f64; 3],
    size: [f64; 3],
    z_min_mm: f64,
    z_max_mm: f64,
}

#[derive(Debug, Serialize)]
struct StepBodyInspectJson {
    body_index: usize,
    id: u32,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    step_entity_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    occurrence_key: Option<String>,
    faces: usize,
    edges: usize,
    aabb_min_mm: [f64; 3],
    aabb_max_mm: [f64; 3],
    aabb_size_mm: [f64; 3],
}

#[derive(Debug, Serialize)]
struct StepInspectJson {
    kind: &'static str,
    source: String,
    detected_unit: String,
    display_unit: String,
    solid_bodies: usize,
    bodies: Vec<StepBodyInspectJson>,
    bounds_mm: BoundsMmJson,
    face_count: usize,
    planar_faces: usize,
    internal_hole_faces: usize,
    external_cylinder_faces: usize,
    cone_faces: usize,
    freeform_faces: usize,
    logical_hole_count: usize,
    loop_count: usize,
    edge_count: usize,
    line_edges: usize,
    arc_edges: usize,
    other_edges: usize,
    triangle_count: usize,
    vertex_count: usize,
}

#[derive(Debug, Serialize)]
struct Vector2dInspectJson {
    kind: &'static str,
    source: String,
    format: String,
    scale_info: String,
    display_unit: String,
    bounds_mm: BoundsMmJson,
    layers: Vec<String>,
    entity_count: usize,
    circle_count: usize,
    closed_loop_count: usize,
    open_chain_count: usize,
    line_segment_count: usize,
    arc_segment_count: usize,
    region_count: usize,
    island_count: usize,
    diagnostics: Vec<String>,
}

#[derive(Debug, Serialize)]
struct MeshCylinderFeatureJson {
    face_id: u32,
    diameter_mm: f64,
    center_mm: [f64; 3],
    axis: [f64; 3],
    is_internal: bool,
}

#[derive(Debug, Serialize)]
struct MeshInspectJson {
    kind: &'static str,
    source: String,
    format: String,
    mesh_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    detected_unit: Option<String>,
    applied_unit: String,
    display_unit: String,
    bounds_mm: BoundsMmJson,
    valid_triangle_count: usize,
    raw_triangle_count: usize,
    degenerate_triangles_removed: usize,
    welded_vertex_count: usize,
    is_watertight: bool,
    open_boundary_edges: usize,
    non_manifold_edges: usize,
    signed_volume_mm3: f64,
    face_count: usize,
    planar_faces: usize,
    horizontal_planar_faces: usize,
    vertical_planar_faces: usize,
    internal_hole_faces: usize,
    external_cylinder_faces: usize,
    logical_hole_count: usize,
    loop_count: usize,
    edge_count: usize,
    line_edges: usize,
    arc_edges: usize,
    other_edges: usize,
    internal_holes: Vec<MeshCylinderFeatureJson>,
    external_cylinders: Vec<MeshCylinderFeatureJson>,
}

#[inline(never)]
pub fn run_inspect(args: InspectArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let InspectArgs {
        path,
        units,
        mesh_units,
        svg_dpi,
        join_tol,
        json,
    } = args;
    let display_unit = match units.trim().to_ascii_lowercase().as_str() {
        "in" | "inch" | "inches" => DisplayUnit::Inch,
        _ => DisplayUnit::Millimeter,
    };

    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if ext == "dxf" || ext == "svg" {
        return inspect_2d_vector(&path, &ext, display_unit, svg_dpi, join_tol, json);
    }
    if is_mesh_extension(&ext) {
        let unit_override = parse_mesh_unit_override(&mesh_units)?;
        return inspect_3d_mesh(&path, display_unit, unit_override, json);
    }

    let bytes = std::fs::read(&path)?;
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("model.step");

    let doc = MonstertruckKernel.load_step_bytes(name, &bytes, DEFAULT_TESS_CHORD_TOL_MM)?;
    let size = doc.aabb_mm.size();

    let mut planes = 0usize;
    let mut internal_holes = 0usize;
    let mut external_cyls = 0usize;
    let mut cones = 0usize;
    let mut other_faces = 0usize;
    let mut hole_face_ids = Vec::new();
    for f in &doc.faces {
        match f.surface {
            SurfaceKind::Plane { .. } => planes += 1,
            SurfaceKind::Cylinder {
                is_internal: true, ..
            } => {
                internal_holes += 1;
                hole_face_ids.push(f.id);
            }
            SurfaceKind::Cylinder {
                is_internal: false, ..
            } => external_cyls += 1,
            SurfaceKind::Cone { .. } => cones += 1,
            SurfaceKind::Torus { .. } | SurfaceKind::OtherNurbs => other_faces += 1,
        }
    }
    let logical_hole_count = group_coaxial_holes(&doc, &hole_face_ids, DVec3::Z).len();

    let mut line_edges = 0usize;
    let mut arc_edges = 0usize;
    let mut other_edges = 0usize;
    for e in &doc.edges {
        match e.curve {
            CurveKind::Line { .. } => line_edges += 1,
            CurveKind::CircleArc { .. } => arc_edges += 1,
            CurveKind::EllipseArc | CurveKind::OtherNurbs => other_edges += 1,
        }
    }

    let bodies_json: Vec<StepBodyInspectJson> = doc
        .bodies
        .iter()
        .enumerate()
        .map(|(body_index, body)| {
            let b_edges = doc.edges.iter().filter(|e| e.body_id == body.id).count();
            let bsz = body.aabb_mm.size();
            StepBodyInspectJson {
                body_index,
                id: body.id.0,
                name: body.name.clone(),
                step_entity_id: body.step_entity_id,
                occurrence_key: body.occurrence_key.clone(),
                faces: body.faces.len(),
                edges: b_edges,
                aabb_min_mm: [body.aabb_mm.min.x, body.aabb_mm.min.y, body.aabb_mm.min.z],
                aabb_max_mm: [body.aabb_mm.max.x, body.aabb_mm.max.y, body.aabb_mm.max.z],
                aabb_size_mm: [bsz.x, bsz.y, bsz.z],
            }
        })
        .collect();

    if json {
        let payload = StepInspectJson {
            kind: "step",
            source: doc.source_name,
            detected_unit: doc.detected_unit.label().to_string(),
            display_unit: display_unit.suffix().to_string(),
            solid_bodies: doc.bodies.len(),
            bodies: bodies_json,
            bounds_mm: BoundsMmJson {
                min: [doc.aabb_mm.min.x, doc.aabb_mm.min.y, doc.aabb_mm.min.z],
                max: [doc.aabb_mm.max.x, doc.aabb_mm.max.y, doc.aabb_mm.max.z],
                size: [size.x, size.y, size.z],
                z_min_mm: doc.aabb_mm.min.z,
                z_max_mm: doc.aabb_mm.max.z,
            },
            face_count: doc.faces.len(),
            planar_faces: planes,
            internal_hole_faces: internal_holes,
            external_cylinder_faces: external_cyls,
            cone_faces: cones,
            freeform_faces: other_faces,
            logical_hole_count,
            loop_count: doc.loops.len(),
            edge_count: doc.edges.len(),
            line_edges,
            arc_edges,
            other_edges,
            triangle_count: doc.render_mesh.indices.len() / 3,
            vertex_count: doc.render_mesh.vertices.len(),
        };
        crate::cli_println!("{}", serde_json::to_string_pretty(&payload)?);
        return Ok(CliExitCode::SUCCESS);
    }

    crate::cli_println!("=== ChipCutter STEP Inspection ===");
    crate::cli_println!("Source:         {}", doc.source_name);
    crate::cli_println!("STEP File Unit: {}", doc.detected_unit.label());
    crate::cli_println!("Solid Bodies:   {}", doc.bodies.len());
    if doc.bodies.len() > 1 {
        for b in &bodies_json {
            crate::cli_println!(
                "  Body [{}] '{}' ({} faces, {} edges): X=[{:.2}..{:.2}] Y=[{:.2}..{:.2}] Z=[{:.2}..{:.2}] mm",
                b.id,
                b.name,
                b.faces,
                b.edges,
                b.aabb_min_mm[0],
                b.aabb_max_mm[0],
                b.aabb_min_mm[1],
                b.aabb_max_mm[1],
                b.aabb_min_mm[2],
                b.aabb_max_mm[2],
            );
        }
    }
    crate::cli_println!(
        "Bounding Box:   X={}  Y={}  Z={}",
        display_unit.format_length(size.x),
        display_unit.format_length(size.y),
        display_unit.format_length(size.z),
    );
    crate::cli_println!(
        "Faces ({:>3}):    {} Planar, {} Cylindrical Hole Faces, {} External Cylinders, {} Cones, {} Freeform",
        doc.faces.len(),
        planes,
        internal_holes,
        external_cyls,
        cones,
        other_faces
    );
    crate::cli_println!("Loops:          {}", doc.loops.len());
    crate::cli_println!(
        "Edges ({:>3}):    {} Lines, {} Circular Arcs, {} Other",
        doc.edges.len(),
        line_edges,
        arc_edges,
        other_edges
    );
    crate::cli_println!(
        "Tessellation:   {} triangles, {} vertices",
        doc.render_mesh.indices.len() / 3,
        doc.render_mesh.vertices.len()
    );
    Ok(CliExitCode::SUCCESS)
}

fn inspect_2d_vector(
    path: &std::path::Path,
    ext: &str,
    display_unit: DisplayUnit,
    svg_dpi: f64,
    join_tol: f64,
    json: bool,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let (sketch, fmt_label, scale_info, layers) = if ext == "dxf" {
        let rep = import_dxf_path(
            path,
            DxfImportOptions {
                join_tolerance_mm: join_tol,
                units: VectorImportUnits::AutoDetect {
                    fallback: display_unit,
                },
                ..DxfImportOptions::default()
            },
        )?;
        (
            rep.sketch,
            "AutoCAD DXF",
            rep.detected_dxf_units,
            rep.available_layers,
        )
    } else {
        let rep = import_svg_path(
            path,
            SvgImportOptions {
                svg_dpi,
                join_tolerance_mm: join_tol,
                ..SvgImportOptions::default()
            },
        )?;
        let layers = rep.sketch.sub_layer_names();
        (rep.sketch, "W3C SVG", rep.scale_description, layers)
    };

    let aabb = sketch.exact_aabb();
    let sz = aabb.size();
    let mut arc_seg_count = 0usize;
    let mut line_seg_count = 0usize;
    for ent in &sketch.entities {
        for poly in ent.entity.to_arc_polylines(None) {
            for seg in poly.segments {
                match seg {
                    ArcSegment2D::Arc { .. } => arc_seg_count += 1,
                    ArcSegment2D::Line { .. } => line_seg_count += 1,
                }
            }
        }
    }
    let island_count: usize = sketch.regions.iter().map(|r| r.islands_cw.len()).sum();

    if json {
        let payload = Vector2dInspectJson {
            kind: "vector_2d",
            source: path.display().to_string(),
            format: fmt_label.to_string(),
            scale_info,
            display_unit: display_unit.suffix().to_string(),
            bounds_mm: BoundsMmJson {
                min: [aabb.min.x, aabb.min.y, 0.0],
                max: [aabb.max.x, aabb.max.y, 0.0],
                size: [sz.x, sz.y, 0.0],
                z_min_mm: 0.0,
                z_max_mm: 0.0,
            },
            layers,
            entity_count: sketch.entities.len(),
            circle_count: sketch.circle_count(),
            closed_loop_count: sketch.closed_loop_count(),
            open_chain_count: sketch.open_chain_count(),
            line_segment_count: line_seg_count,
            arc_segment_count: arc_seg_count,
            region_count: sketch.regions.len(),
            island_count,
            diagnostics: sketch
                .diagnostics
                .iter()
                .map(|d| d.message.clone())
                .collect(),
        };
        crate::cli_println!("{}", serde_json::to_string_pretty(&payload)?);
        return Ok(CliExitCode::SUCCESS);
    }

    crate::cli_println!("=== ChipCutter 2D Vector Inspection ===");
    crate::cli_println!("Source:         {} ({fmt_label})", path.display());
    crate::cli_println!("Units / Scale:  {scale_info}");
    crate::cli_println!(
        "2D Bounds:      X={}  Y={}",
        display_unit.format_length(sz.x),
        display_unit.format_length(sz.y)
    );
    if !layers.is_empty() {
        crate::cli_println!("Layers ({:>2}):    {}", layers.len(), layers.join(", "));
    }
    crate::cli_println!(
        "Entities ({:>3}): {} Circles, {} Closed Loops, {} Open Chains ({line_seg_count} lines, {arc_seg_count} circular arcs)",
        sketch.entities.len(),
        sketch.circle_count(),
        sketch.closed_loop_count(),
        sketch.open_chain_count(),
    );
    crate::cli_println!(
        "Regions ({:>3}):  {} Planar Regions ({} interior island(s))",
        sketch.regions.len(),
        sketch.regions.len(),
        island_count
    );
    for d in &sketch.diagnostics {
        crate::cli_println!("  [DIAG] {}", d.message);
    }
    Ok(CliExitCode::SUCCESS)
}

fn inspect_3d_mesh(
    path: &std::path::Path,
    display_unit: DisplayUnit,
    unit_override: Option<MeshUnitKind>,
    json: bool,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let bytes = std::fs::read(path)?;
    let source_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("mesh.stl");
    let doc = load_mesh_cad_document(
        source_name,
        &bytes,
        &MeshImportOptions {
            unit_override,
            ..MeshImportOptions::default()
        },
    )?;
    let mesh = doc
        .meshes
        .first()
        .ok_or_else(|| "mesh document contained no triangle mesh body".to_string())?;
    let sz = mesh.aabb_mm.size();
    let d = &mesh.diagnostics;
    let detected_str = mesh
        .detected_unit
        .map_or("None (unitless)", MeshUnitKind::label);

    let mut planar_faces = 0usize;
    let mut horizontal_planar_faces = 0usize;
    let mut vertical_planar_faces = 0usize;
    let mut internal_hole_faces = 0usize;
    let mut external_cylinder_faces = 0usize;
    let mut hole_face_ids: Vec<FaceId> = Vec::new();
    let mut internal_holes: Vec<MeshCylinderFeatureJson> = Vec::new();
    let mut external_cylinders: Vec<MeshCylinderFeatureJson> = Vec::new();
    for f in &doc.faces {
        match f.surface {
            SurfaceKind::Plane { normal, .. } => {
                planar_faces += 1;
                if normal.z.abs() >= 0.99 {
                    horizontal_planar_faces += 1;
                } else if normal.z.abs() <= 0.01 {
                    vertical_planar_faces += 1;
                }
            }
            SurfaceKind::Cylinder {
                axis_origin_mm,
                axis_dir,
                radius_mm,
                is_internal: true,
            } => {
                internal_hole_faces += 1;
                hole_face_ids.push(f.id);
                internal_holes.push(MeshCylinderFeatureJson {
                    face_id: f.id.0,
                    diameter_mm: radius_mm * 2.0,
                    center_mm: [axis_origin_mm.x, axis_origin_mm.y, axis_origin_mm.z],
                    axis: [axis_dir.x, axis_dir.y, axis_dir.z],
                    is_internal: true,
                });
            }
            SurfaceKind::Cylinder {
                axis_origin_mm,
                axis_dir,
                radius_mm,
                is_internal: false,
            } => {
                external_cylinder_faces += 1;
                external_cylinders.push(MeshCylinderFeatureJson {
                    face_id: f.id.0,
                    diameter_mm: radius_mm * 2.0,
                    center_mm: [axis_origin_mm.x, axis_origin_mm.y, axis_origin_mm.z],
                    axis: [axis_dir.x, axis_dir.y, axis_dir.z],
                    is_internal: false,
                });
            }
            _ => {}
        }
    }
    let logical_hole_count = group_coaxial_holes(&doc, &hole_face_ids, DVec3::Z).len();

    let mut line_edges = 0usize;
    let mut arc_edges = 0usize;
    let mut other_edges = 0usize;
    for e in &doc.edges {
        match e.curve {
            CurveKind::Line { .. } => line_edges += 1,
            CurveKind::CircleArc { .. } => arc_edges += 1,
            CurveKind::EllipseArc | CurveKind::OtherNurbs => other_edges += 1,
        }
    }

    if json {
        let payload = MeshInspectJson {
            kind: "mesh",
            source: path.display().to_string(),
            format: mesh.format.label().to_string(),
            mesh_name: mesh.name.clone(),
            detected_unit: mesh.detected_unit.map(|u| u.label().to_string()),
            applied_unit: mesh.applied_unit.label().to_string(),
            display_unit: display_unit.suffix().to_string(),
            bounds_mm: BoundsMmJson {
                min: [mesh.aabb_mm.min.x, mesh.aabb_mm.min.y, mesh.aabb_mm.min.z],
                max: [mesh.aabb_mm.max.x, mesh.aabb_mm.max.y, mesh.aabb_mm.max.z],
                size: [sz.x, sz.y, sz.z],
                z_min_mm: mesh.aabb_mm.min.z,
                z_max_mm: mesh.aabb_mm.max.z,
            },
            valid_triangle_count: d.valid_triangle_count,
            raw_triangle_count: d.raw_triangle_count,
            degenerate_triangles_removed: d.degenerate_triangles_removed,
            welded_vertex_count: d.welded_vertex_count,
            is_watertight: d.is_watertight,
            open_boundary_edges: d.open_boundary_edges,
            non_manifold_edges: d.non_manifold_edges,
            signed_volume_mm3: d.signed_volume_mm3,
            face_count: doc.faces.len(),
            planar_faces,
            horizontal_planar_faces,
            vertical_planar_faces,
            internal_hole_faces,
            external_cylinder_faces,
            logical_hole_count,
            loop_count: doc.loops.len(),
            edge_count: doc.edges.len(),
            line_edges,
            arc_edges,
            other_edges,
            internal_holes,
            external_cylinders,
        };
        crate::cli_println!("{}", serde_json::to_string_pretty(&payload)?);
        return Ok(CliExitCode::SUCCESS);
    }

    crate::cli_println!("=== ChipCutter 3D Mesh Inspection ===");
    crate::cli_println!(
        "Source:         {} ({})",
        path.display(),
        mesh.format.label()
    );
    crate::cli_println!("Mesh Name:      {}", mesh.name);
    crate::cli_println!("Detected Unit:  {detected_str}");
    crate::cli_println!("Applied Unit:   {}", mesh.applied_unit.label());
    crate::cli_println!(
        "Bounding Box:   X={}  Y={}  Z={}",
        display_unit.format_length(sz.x),
        display_unit.format_length(sz.y),
        display_unit.format_length(sz.z),
    );
    crate::cli_println!(
        "Topology:       {} triangles ({} raw, {} degenerate removed), {} welded vertices",
        d.valid_triangle_count,
        d.raw_triangle_count,
        d.degenerate_triangles_removed,
        d.welded_vertex_count
    );
    crate::cli_println!(
        "Manifold Check: {} (open boundary edges: {}, non-manifold edges: {})",
        if d.is_watertight {
            "Watertight"
        } else {
            "Not Watertight"
        },
        d.open_boundary_edges,
        d.non_manifold_edges
    );
    crate::cli_println!("Signed Volume:  {:.2} mm³", d.signed_volume_mm3);
    crate::cli_println!(
        "2.5D Faces ({:>2}): {} Planar ({} horiz, {} vert), {} Internal Hole Faces ({} logical), {} External Cylinders",
        doc.faces.len(),
        planar_faces,
        horizontal_planar_faces,
        vertical_planar_faces,
        internal_hole_faces,
        logical_hole_count,
        external_cylinder_faces,
    );
    crate::cli_println!(
        "2.5D Loops:     {} Loops, {} Edges ({} Lines, {} Circular Arcs, {} Other)",
        doc.loops.len(),
        doc.edges.len(),
        line_edges,
        arc_edges,
        other_edges,
    );
    if !internal_holes.is_empty() {
        let hole_list: Vec<String> = internal_holes
            .iter()
            .map(|h| {
                format!(
                    "#{} D={}",
                    h.face_id,
                    display_unit.format_length(h.diameter_mm)
                )
            })
            .collect();
        crate::cli_println!("Internal Holes: {}", hole_list.join(", "));
    }
    if !external_cylinders.is_empty() {
        let boss_list: Vec<String> = external_cylinders
            .iter()
            .map(|c| {
                format!(
                    "#{} D={}",
                    c.face_id,
                    display_unit.format_length(c.diameter_mm)
                )
            })
            .collect();
        crate::cli_println!("External Bosses: {}", boss_list.join(", "));
    }
    Ok(CliExitCode::SUCCESS)
}
