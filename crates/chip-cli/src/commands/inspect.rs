use std::path::PathBuf;

use crate::io::CliExitCode;

use chip_cad::{
    CadDocument, CadKernel, CadModelInspectionReport, FaceTopologyDetail, MeshImportOptions,
    MeshUnitKind, MonstertruckKernel, SurfaceKind, TopologyExpansionPreview, is_mesh_extension,
    load_mesh_cad_document,
};
use chip_math::{ArcSegment2D, DEFAULT_TESS_CHORD_TOL_MM, DisplayUnit};
use chip_project::{ProjectDocument, ProjectQuery, ProjectSession, QueryContext, QueryOutcome};
use chip_sketch::{
    DxfImportOptions, SvgImportOptions, VectorImportUnits, import_dxf_path, import_svg_path,
};
use clap::Args;
use serde::Serialize;

use super::{import_mesh::parse_mesh_unit_override, load_project_or_chipz, load_setup_cad_doc};

#[derive(Debug, Args)]
pub struct InspectArgs {
    /// Path to `.step`, `.stp`, `.stl`, `.obj`, `.3mf`, `.dxf`, `.svg`, or `.chip.toml`/`.chipz` file.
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
    /// Include per-face B-Rep topology details (surface kind, area, outward normals, inner loops, periodic seam closure).
    #[arg(long)]
    pub topology: bool,
    /// Preview assistive B-Rep topology expansion from a seed face (`<mode>:<face_id>`, where `<mode>` is `coplanar`, `tangent_chain`, `coaxial_holes`, `pocket_walls`, or `all`).
    #[arg(long)]
    pub expand: Option<String>,
    /// Emit structured JSON inspection summary to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExpandMode {
    Coplanar,
    TangentChain,
    CoaxialHoles,
    PocketWalls,
    All,
}

impl ExpandMode {
    fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "coplanar" => Ok(Self::Coplanar),
            "tangent_chain" => Ok(Self::TangentChain),
            "coaxial_holes" => Ok(Self::CoaxialHoles),
            "pocket_walls" => Ok(Self::PocketWalls),
            "all" => Ok(Self::All),
            other => Err(format!(
                "invalid --expand mode '{other}': expected coplanar, tangent_chain, coaxial_holes, pocket_walls, or all"
            )),
        }
    }

    const fn slug(self) -> &'static str {
        match self {
            Self::Coplanar => "coplanar",
            Self::TangentChain => "tangent_chain",
            Self::CoaxialHoles => "coaxial_holes",
            Self::PocketWalls => "pocket_walls",
            Self::All => "all",
        }
    }

    fn select_ids(self, exp: &TopologyExpansionPreview) -> Vec<u32> {
        match self {
            Self::Coplanar => exp.coplanar_faces.clone(),
            Self::TangentChain => exp.tangent_chain_edges.clone(),
            Self::CoaxialHoles => exp.coaxial_hole_faces.clone(),
            Self::PocketWalls => exp.pocket_wall_faces.clone(),
            Self::All => {
                let mut all = exp.coplanar_faces.clone();
                all.extend_from_slice(&exp.coaxial_hole_faces);
                all.extend_from_slice(&exp.pocket_wall_faces);
                all.sort_unstable();
                all.dedup();
                all
            }
        }
    }
}

fn parse_expand_spec(raw: &str) -> Result<(ExpandMode, u32), String> {
    let (mode_str, id_str) = raw.split_once(':').ok_or_else(|| {
        format!("invalid --expand '{raw}': expected `<mode>:<face_id>` (e.g. `coplanar:0`)")
    })?;
    let mode = ExpandMode::parse(mode_str)?;
    let face_id = id_str.trim().parse::<u32>().map_err(|e| {
        format!(
            "invalid face ID '{}' in --expand '{raw}': {e}",
            id_str.trim()
        )
    })?;
    Ok((mode, face_id))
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
    welded_vertex_count: usize,
    all_face_normals_outward: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    faces_topology: Option<Vec<FaceTopologyDetail>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    topology_expansion: Option<TopologyExpansionPreview>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expand_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expanded_ids: Option<Vec<u32>>,
    cad_report: CadModelInspectionReport,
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
    all_face_normals_outward: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    faces_topology: Option<Vec<FaceTopologyDetail>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    topology_expansion: Option<TopologyExpansionPreview>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expand_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expanded_ids: Option<Vec<u32>>,
    cad_report: CadModelInspectionReport,
}

fn query_cad_report(
    doc: &CadDocument,
    include_topology: bool,
    expansion_seed_face: Option<u32>,
    json: bool,
) -> Result<Result<CadModelInspectionReport, CliExitCode>, Box<dyn std::error::Error>> {
    let session = ProjectSession::new(ProjectDocument::default());
    let ctx = QueryContext::empty().with_primary_cad(doc);
    match session.query(
        ProjectQuery::InspectCadModel {
            model_key: None,
            include_topology,
            expansion_seed_face,
        },
        &ctx,
    ) {
        Ok(QueryOutcome::CadModelInspection(rep)) => Ok(Ok(rep)),
        Ok(_) => Err("unexpected query outcome for InspectCadModel".into()),
        Err(err) => {
            if json {
                #[derive(Serialize)]
                struct ErrJson<'a> {
                    error_code: &'a str,
                    error: String,
                }
                crate::cli_println!(
                    "{}",
                    serde_json::to_string_pretty(&ErrJson {
                        error_code: err.error_code(),
                        error: err.to_string(),
                    })?
                );
            }
            crate::cli_eprintln!("error [{}]: {err}", err.error_code());
            Ok(Err(CliExitCode::FAILURE))
        }
    }
}

fn print_topology_and_expansion_text(
    rep: &CadModelInspectionReport,
    expand_mode: Option<ExpandMode>,
    expanded_ids: Option<&[u32]>,
) {
    crate::cli_println!(
        "Normals Check:  {}",
        if rep.all_face_normals_outward {
            "All face normals outward"
        } else {
            "WARNING: one or more face normals inverted"
        }
    );
    if let Some(details) = &rep.faces_topology {
        crate::cli_println!("Topology Faces ({}):", details.len());
        for d in details {
            let seam = if d.is_periodic_surface {
                if d.periodic_seam_closed {
                    " periodic:closed"
                } else {
                    " periodic:OPEN"
                }
            } else {
                ""
            };
            crate::cli_println!(
                "  Face #{:<3} [body {}] {:<8} area={:.2} mm² N=({:+.2},{:+.2},{:+.2}) outward={} inner_loops={}{seam}",
                d.face_id,
                d.body_id,
                d.surface_kind,
                d.area_mm2,
                d.normal_or_axis[0],
                d.normal_or_axis[1],
                d.normal_or_axis[2],
                d.outward_normal_ok,
                d.inner_loop_count,
            );
        }
    }
    if let (Some(exp), Some(mode), Some(ids)) = (&rep.topology_expansion, expand_mode, expanded_ids)
    {
        crate::cli_println!(
            "Expansion ({}:#{}): {:?}",
            mode.slug(),
            exp.seed_face_id,
            ids
        );
    }
}

#[inline(never)]
pub fn run_inspect(args: InspectArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let InspectArgs {
        path,
        units,
        mesh_units,
        svg_dpi,
        join_tol,
        topology,
        expand,
        json,
    } = args;
    let display_unit = match units.trim().to_ascii_lowercase().as_str() {
        "in" | "inch" | "inches" => DisplayUnit::Inch,
        _ => DisplayUnit::Millimeter,
    };

    let expand_parsed = match expand.as_deref() {
        Some(raw) => Some(parse_expand_spec(raw)?),
        None => None,
    };
    let expand_mode = expand_parsed.map(|(m, _)| m);
    let expansion_seed_face = expand_parsed.map(|(_, fid)| fid);

    let file_lower = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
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
        return inspect_3d_mesh(
            &path,
            display_unit,
            unit_override,
            topology,
            expand_mode,
            expansion_seed_face,
            json,
        );
    }

    let doc = if file_lower.ends_with(".chip.toml") || file_lower.ends_with(".chipz") {
        let loaded = load_project_or_chipz(&path)?;
        load_setup_cad_doc(&loaded.proj, 0, loaded.dir.as_deref())?
    } else {
        let bytes = std::fs::read(&path)?;
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("model.step");
        MonstertruckKernel.load_step_bytes(name, &bytes, DEFAULT_TESS_CHORD_TOL_MM)?
    };

    let cad_report = match query_cad_report(&doc, topology, expansion_seed_face, json)? {
        Ok(rep) => rep,
        Err(code) => return Ok(code),
    };
    let expanded_ids = match (expand_mode, cad_report.topology_expansion.as_ref()) {
        (Some(m), Some(exp)) => Some(m.select_ids(exp)),
        _ => None,
    };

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

    let freeform_faces = cad_report.toroidal_face_count + cad_report.freeform_face_count;
    let other_edges = cad_report.ellipse_arc_edge_count + cad_report.freeform_edge_count;

    if json {
        let payload = StepInspectJson {
            kind: "step",
            source: cad_report.source_name.clone(),
            detected_unit: cad_report.detected_unit_label.clone(),
            display_unit: display_unit.suffix().to_string(),
            solid_bodies: cad_report.body_count,
            bodies: bodies_json,
            bounds_mm: BoundsMmJson {
                min: cad_report.aabb_min_mm,
                max: cad_report.aabb_max_mm,
                size: cad_report.size_mm,
                z_min_mm: cad_report.z_range_mm[0],
                z_max_mm: cad_report.z_range_mm[1],
            },
            face_count: cad_report.face_count,
            planar_faces: cad_report.planar_face_count,
            internal_hole_faces: cad_report.internal_cylindrical_face_count,
            external_cylinder_faces: cad_report.external_cylindrical_face_count,
            cone_faces: cad_report.conical_face_count,
            freeform_faces,
            logical_hole_count: cad_report.logical_coaxial_holes.len(),
            loop_count: doc.loops.len(),
            edge_count: cad_report.edge_count,
            line_edges: cad_report.line_edge_count,
            arc_edges: cad_report.circle_arc_edge_count,
            other_edges,
            triangle_count: doc.render_mesh.indices.len() / 3,
            vertex_count: doc.render_mesh.vertices.len(),
            welded_vertex_count: cad_report.welded_vertex_count,
            all_face_normals_outward: cad_report.all_face_normals_outward,
            faces_topology: cad_report.faces_topology.clone(),
            topology_expansion: cad_report.topology_expansion.clone(),
            expand_mode: expand_mode.map(|m| m.slug().to_string()),
            expanded_ids,
            cad_report,
        };
        crate::cli_println!("{}", serde_json::to_string_pretty(&payload)?);
        return Ok(CliExitCode::SUCCESS);
    }

    crate::cli_println!("=== ChipCutter STEP Inspection ===");
    crate::cli_println!("Source:         {}", cad_report.source_name);
    crate::cli_println!("STEP File Unit: {}", cad_report.detected_unit_label);
    crate::cli_println!("Solid Bodies:   {}", cad_report.body_count);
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
        display_unit.format_length(cad_report.size_mm[0]),
        display_unit.format_length(cad_report.size_mm[1]),
        display_unit.format_length(cad_report.size_mm[2]),
    );
    crate::cli_println!(
        "Faces ({:>3}):    {} Planar, {} Cylindrical Hole Faces, {} External Cylinders, {} Cones, {} Freeform",
        cad_report.face_count,
        cad_report.planar_face_count,
        cad_report.internal_cylindrical_face_count,
        cad_report.external_cylindrical_face_count,
        cad_report.conical_face_count,
        freeform_faces
    );
    crate::cli_println!("Loops:          {}", doc.loops.len());
    crate::cli_println!(
        "Edges ({:>3}):    {} Lines, {} Circular Arcs, {} Other",
        cad_report.edge_count,
        cad_report.line_edge_count,
        cad_report.circle_arc_edge_count,
        other_edges
    );
    crate::cli_println!(
        "Tessellation:   {} triangles, {} vertices",
        doc.render_mesh.indices.len() / 3,
        doc.render_mesh.vertices.len()
    );
    if topology || expanded_ids.is_some() {
        print_topology_and_expansion_text(&cad_report, expand_mode, expanded_ids.as_deref());
    }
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
    topology: bool,
    expand_mode: Option<ExpandMode>,
    expansion_seed_face: Option<u32>,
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
    let cad_report = match query_cad_report(&doc, topology, expansion_seed_face, json)? {
        Ok(rep) => rep,
        Err(code) => return Ok(code),
    };
    let expanded_ids = match (expand_mode, cad_report.topology_expansion.as_ref()) {
        (Some(m), Some(exp)) => Some(m.select_ids(exp)),
        _ => None,
    };

    let mesh = doc
        .meshes
        .first()
        .ok_or_else(|| "mesh document contained no triangle mesh body".to_string())?;
    let sz = mesh.aabb_mm.size();
    let d = &mesh.diagnostics;
    let detected_str = mesh
        .detected_unit
        .map_or("None (unitless)", MeshUnitKind::label);

    let mut horizontal_planar_faces = 0usize;
    let mut vertical_planar_faces = 0usize;
    let mut internal_holes: Vec<MeshCylinderFeatureJson> = Vec::new();
    let mut external_cylinders: Vec<MeshCylinderFeatureJson> = Vec::new();
    for f in &doc.faces {
        match f.surface {
            SurfaceKind::Plane { normal, .. } => {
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

    let other_edges = cad_report.ellipse_arc_edge_count + cad_report.freeform_edge_count;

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
            face_count: cad_report.face_count,
            planar_faces: cad_report.planar_face_count,
            horizontal_planar_faces,
            vertical_planar_faces,
            internal_hole_faces: cad_report.internal_cylindrical_face_count,
            external_cylinder_faces: cad_report.external_cylindrical_face_count,
            logical_hole_count: cad_report.logical_coaxial_holes.len(),
            loop_count: doc.loops.len(),
            edge_count: cad_report.edge_count,
            line_edges: cad_report.line_edge_count,
            arc_edges: cad_report.circle_arc_edge_count,
            other_edges,
            internal_holes,
            external_cylinders,
            all_face_normals_outward: cad_report.all_face_normals_outward,
            faces_topology: cad_report.faces_topology.clone(),
            topology_expansion: cad_report.topology_expansion.clone(),
            expand_mode: expand_mode.map(|m| m.slug().to_string()),
            expanded_ids,
            cad_report,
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
        cad_report.face_count,
        cad_report.planar_face_count,
        horizontal_planar_faces,
        vertical_planar_faces,
        cad_report.internal_cylindrical_face_count,
        cad_report.logical_coaxial_holes.len(),
        cad_report.external_cylindrical_face_count,
    );
    crate::cli_println!(
        "2.5D Loops:     {} Loops, {} Edges ({} Lines, {} Circular Arcs, {} Other)",
        doc.loops.len(),
        cad_report.edge_count,
        cad_report.line_edge_count,
        cad_report.circle_arc_edge_count,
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
    if topology || expanded_ids.is_some() {
        print_topology_and_expansion_text(&cad_report, expand_mode, expanded_ids.as_deref());
    }
    Ok(CliExitCode::SUCCESS)
}
