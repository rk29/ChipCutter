//! `chipcutter measure` — exact `f64` B-Rep / Setup WCS geometric measurement, Setup layout &
//! workholding clearances (`--setup-clearances`), and stateless post-simulation stock caliper
//! probing (`--simulated-stock`), routed through `ProjectSession::query`.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use chip_cad::{
    CadDocument, CadMeasureTargetSpec, CadMeasurementReport, MeasureSnapTarget, MeasurementResult,
    SurfaceKind, TopologyGraph, load_model_bytes_cad_doc, snap_brep_face_to_measure_target,
};
use chip_math::{DVec3, DisplayUnit, RigidFrame3};
use chip_project::{
    AllSetupsSimRequest, ProjectDocument, ProjectQuery, ProjectSession, QueryContext, QueryError,
    QueryOutcome, SetupClearanceReport, SetupSimRequest, ToolpathCache, compose_setup_cad_document,
    resolve_setup_kinematics, setup_requires_volumetric_sim, simulate_all_setups_with_parts,
    simulate_project_setup_with_parts,
};
use chip_sim::{SimEngineKind, StockCaliperProbe, StockCaliperReport, chip_stock::RotaryUZoneSpec};
use clap::Args;
use serde::Serialize;

use crate::{
    commands::{
        author_util::{find_setup_index, find_sketch_index, print_json},
        load_project_or_chipz, load_project_part_cads, load_setup_cad_doc, parse_sim_backend,
        parse_sim_engine, parse_sim_resolution,
    },
    io::CliExitCode,
};

#[derive(Debug, Args)]
pub struct MeasureArgs {
    /// Path to a 3D CAD/mesh model (`.step`/`.stp`/`.stl`/`.obj`/`.3mf`) or `.chip.toml`/`.chipz` project.
    pub target: PathBuf,
    /// Optional Setup filter when measuring a `.chip.toml`/`.chipz` project (Setup ID, name, or 0-based index).
    #[arg(long = "setup")]
    pub setup_filter: Option<String>,
    /// Inspect a single cylindrical bore by B-Rep face ID (`--bore <face_id>`).
    #[arg(long, conflicts_with_all = ["bores", "faces", "face", "edge", "edges", "vertex", "vertices", "sketch_pair", "mesh_point", "entities", "setup_clearances", "simulated_stock"])]
    pub bore: Option<u32>,
    /// Measure center-to-center pitch and wall thickness between two bores (`--bores <id_a,id_b>`).
    #[arg(long, conflicts_with_all = ["bore", "faces", "face", "edge", "edges", "vertex", "vertices", "sketch_pair", "mesh_point", "entities", "setup_clearances", "simulated_stock"])]
    pub bores: Option<String>,
    /// Inspect a single B-Rep face (planar or cylindrical) by face ID (`--face <face_id>`).
    #[arg(long, conflicts_with_all = ["bore", "bores", "faces", "edge", "edges", "vertex", "vertices", "sketch_pair", "mesh_point", "entities", "setup_clearances", "simulated_stock"])]
    pub face: Option<u32>,
    /// Measure gap, dihedral angle, or distance between two B-Rep faces (`--faces <id_a,id_b>`).
    #[arg(long, conflicts_with_all = ["bore", "bores", "face", "edge", "edges", "vertex", "vertices", "sketch_pair", "mesh_point", "entities", "setup_clearances", "simulated_stock"])]
    pub faces: Option<String>,
    /// Inspect a single B-Rep edge (line length or circular arc radius/diameter) by edge ID (`--edge <edge_id>`).
    #[arg(long, conflicts_with_all = ["bore", "bores", "face", "faces", "edges", "vertex", "vertices", "sketch_pair", "mesh_point", "entities", "setup_clearances", "simulated_stock"])]
    pub edge: Option<u32>,
    /// Measure 3D/XY distance and delta between two B-Rep edges (`--edges <id_a,id_b>`).
    #[arg(long, conflicts_with_all = ["bore", "bores", "face", "faces", "edge", "vertex", "vertices", "sketch_pair", "mesh_point", "entities", "setup_clearances", "simulated_stock"])]
    pub edges: Option<String>,
    /// Inspect a single welded B-Rep vertex WCS coordinate (`--vertex <vertex_idx>`).
    #[arg(long, conflicts_with_all = ["bore", "bores", "face", "faces", "edge", "edges", "vertices", "sketch_pair", "mesh_point", "entities", "setup_clearances", "simulated_stock"])]
    pub vertex: Option<usize>,
    /// Measure exact 3D/XY distance and delta between two welded B-Rep vertices (`--vertices <idx_a,idx_b>`).
    #[arg(long, conflicts_with_all = ["bore", "bores", "face", "faces", "edge", "edges", "vertex", "sketch_pair", "mesh_point", "entities", "setup_clearances", "simulated_stock"])]
    pub vertices: Option<String>,
    /// Measure 3D/XY distance between two entities in a 2D Sketch Layer (`--sketch-pair <sketch>:<a,b>`).
    #[arg(long = "sketch-pair", conflicts_with_all = ["bore", "bores", "face", "faces", "edge", "edges", "vertex", "vertices", "mesh_point", "entities", "setup_clearances", "simulated_stock"])]
    pub sketch_pair: Option<String>,
    /// Inspect a 3D mesh/world surface coordinate (`--mesh-point <x,y,z>`).
    #[arg(long = "mesh-point", allow_hyphen_values = true, conflicts_with_all = ["bore", "bores", "face", "faces", "edge", "edges", "vertex", "vertices", "sketch_pair", "entities", "setup_clearances", "simulated_stock"])]
    pub mesh_point: Option<String>,
    /// List measurable B-Rep faces, grouped cylindrical holes, and edge counts.
    #[arg(long, conflicts_with_all = ["bore", "bores", "face", "faces", "edge", "edges", "vertex", "vertices", "sketch_pair", "mesh_point", "setup_clearances", "simulated_stock"])]
    pub entities: bool,
    /// Measure Setup part-to-part/pattern/nesting gaps, stock border margins, and workholding seating & clearances.
    #[arg(long = "setup-clearances", conflicts_with_all = ["bore", "bores", "face", "faces", "edge", "edges", "vertex", "vertices", "sketch_pair", "mesh_point", "entities", "simulated_stock"])]
    pub setup_clearances: bool,
    /// Probe simulated stock after running Setup simulation (requires one of `--stock-point`, `--stock-ray`, `--verify-tabs`, `--groove-section`, or `--rotary-u-zone`).
    #[arg(long = "simulated-stock", conflicts_with_all = ["bore", "bores", "face", "faces", "edge", "edges", "vertex", "vertices", "sketch_pair", "mesh_point", "entities", "setup_clearances"])]
    pub simulated_stock: bool,
    /// Post-simulation point surface probe in Setup WCS (`x,y,z`, used with `--simulated-stock`).
    #[arg(long = "stock-point", allow_hyphen_values = true)]
    pub stock_point: Option<String>,
    /// Post-simulation 3D caliper ray `ox,oy,oz,dx,dy,dz` in Setup WCS (used with `--simulated-stock`).
    #[arg(long = "stock-ray", allow_hyphen_values = true)]
    pub stock_ray: Option<String>,
    /// Verify uncut holding-tab bridge heights against adjacent cut kerfs (used with `--simulated-stock`).
    #[arg(long = "verify-tabs")]
    pub verify_tabs: bool,
    /// Measure groove cross-section width & depth `x0,y0,x1,y1,z_ref` in Setup WCS (used with `--simulated-stock`).
    #[arg(long = "groove-section", allow_hyphen_values = true)]
    pub groove_section: Option<String>,
    /// Compare rotary stock radius and target deviation across axial interval `u_min,u_max` (repeatable, used with `--simulated-stock`).
    #[arg(long = "rotary-u-zone", allow_hyphen_values = true)]
    pub rotary_u_zones: Vec<String>,
    /// Optional simulation engine override for `--simulated-stock` (`heightmap` or `tri-dexel`; auto-selected if omitted).
    #[arg(long)]
    pub engine: Option<String>,
    /// Simulation resolution for `--simulated-stock` (`standard`, `fine`, `ultra`).
    #[arg(long, default_value = "standard")]
    pub resolution: String,
    /// Simulation compute backend for `--simulated-stock` (`cpu`, `gpu`, or `auto`).
    #[arg(long, default_value = "cpu")]
    pub backend: String,
    /// Initialize simulated stock directly from the target part solid (for secondary finishing/undercut passes).
    #[arg(long = "initial-stock-from-part")]
    pub initial_stock_from_part: bool,
    /// Tolerance band in millimeters for rotary U-zone pass ratio (used with `--simulated-stock --rotary-u-zone`).
    #[arg(long, default_value_t = 0.05)]
    pub tolerance: f64,
    /// Require a pre-existing simulation result instead of running simulation on-demand (returns `unsimulated-setup`).
    #[arg(long = "require-existing-sim")]
    pub require_existing_sim: bool,
    /// Display units for human-readable output (`mm` or `in`).
    #[arg(long, default_value = "mm")]
    pub units: String,
    /// Emit structured JSON measurement report to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Serialize)]
struct FaceEntityJson {
    face_id: u32,
    kind: String,
    area_mm2: f64,
    centroid_wcs: [f64; 3],
    normal_or_axis_wcs: [f64; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    diameter_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    depth_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_internal: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    top_z_wcs: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bottom_z_wcs: Option<f64>,
}

#[derive(Debug, Serialize)]
struct LogicalHoleEntityJson {
    face_ids: Vec<u32>,
    representative_face_id: u32,
    diameter_mm: f64,
    depth_mm: f64,
    center_wcs: [f64; 3],
    axis_wcs: [f64; 3],
    top_z_wcs: f64,
    bottom_z_wcs: f64,
}

#[derive(Debug, Serialize)]
struct EntitiesReportJson {
    source: String,
    units: String,
    face_count: usize,
    edge_count: usize,
    line_edge_count: usize,
    arc_edge_count: usize,
    welded_vertex_count: usize,
    faces: Vec<FaceEntityJson>,
    logical_holes: Vec<LogicalHoleEntityJson>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum MeasurementPayloadJson {
    SingleCylinder {
        face_id: u32,
        is_internal: bool,
        diameter_mm: f64,
        radius_mm: f64,
        depth_mm: f64,
        center_wcs: [f64; 3],
        axis_wcs: [f64; 3],
        top_z_wcs: f64,
        bottom_z_wcs: f64,
    },
    SinglePlane {
        face_id: u32,
        point_wcs: [f64; 3],
        normal_wcs: [f64; 3],
        z_wcs: f64,
        area_mm2: f64,
    },
    SingleEdge {
        edge_id: u32,
        length_mm: f64,
        midpoint_wcs: [f64; 3],
        #[serde(skip_serializing_if = "Option::is_none")]
        arc_radius_mm: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        arc_diameter_mm: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        arc_center_wcs: Option<[f64; 3]>,
    },
    SinglePoint {
        pos_wcs: [f64; 3],
    },
    ParallelPlanes {
        face_a: u32,
        face_b: u32,
        p1_wcs: [f64; 3],
        p2_wcs: [f64; 3],
        normal_wcs: [f64; 3],
        perpendicular_gap_mm: f64,
        distance_3d_mm: f64,
        delta_z_wcs: f64,
        is_horizontal: bool,
    },
    AngledPlanes {
        face_a: u32,
        face_b: u32,
        p1_wcs: [f64; 3],
        p2_wcs: [f64; 3],
        normal1_wcs: [f64; 3],
        normal2_wcs: [f64; 3],
        acute_angle_deg: f64,
        supplementary_angle_deg: f64,
        intersection_dir_wcs: [f64; 3],
    },
    CylinderToCylinder {
        face_a: u32,
        face_b: u32,
        c1_wcs: [f64; 3],
        c2_wcs: [f64; 3],
        diameter1_mm: f64,
        diameter2_mm: f64,
        center_distance_3d_mm: f64,
        center_distance_xy_mm: f64,
        #[serde(skip_serializing_if = "Option::is_none")]
        perpendicular_pitch_mm: Option<f64>,
        delta_wcs: [f64; 3],
        #[serde(skip_serializing_if = "Option::is_none")]
        min_wall_thickness_mm: Option<f64>,
        parallel_axes: bool,
    },
    PointToPlane {
        face_a: u32,
        face_b: u32,
        point_wcs: [f64; 3],
        plane_point_wcs: [f64; 3],
        plane_normal_wcs: [f64; 3],
        signed_distance_mm: f64,
        abs_distance_mm: f64,
        delta_z_wcs: f64,
    },
    PointToPoint {
        face_a: u32,
        face_b: u32,
        p1_wcs: [f64; 3],
        p2_wcs: [f64; 3],
        distance_3d_mm: f64,
        distance_xy_mm: f64,
        delta_wcs: [f64; 3],
    },
}

#[derive(Debug, Serialize)]
struct MeasureReportJson {
    source: String,
    units: String,
    summary_text: String,
    measurement: MeasurementPayloadJson,
    report: CadMeasurementReport,
}

#[derive(Debug, Serialize)]
struct SimulatedStockProbeJson {
    source: String,
    setup_idx: usize,
    setup_id: String,
    setup_name: String,
    probe: StockCaliperReport,
}

fn dvec3_arr(v: DVec3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

fn emit_query_error(
    err: &QueryError,
    json: bool,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    if json {
        #[derive(Serialize)]
        struct ErrJson<'a> {
            error_code: &'a str,
            error: String,
        }
        print_json(&ErrJson {
            error_code: err.error_code(),
            error: err.to_string(),
        })?;
    }
    crate::cli_eprintln!("error [{}]: {err}", err.error_code());
    Ok(CliExitCode::FAILURE)
}

fn parse_display_unit(raw: &str) -> Result<DisplayUnit, Box<dyn std::error::Error>> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "mm" | "millimeter" | "millimeters" => Ok(DisplayUnit::Millimeter),
        "in" | "inch" | "inches" => Ok(DisplayUnit::Inch),
        other => Err(format!("invalid --units '{other}': expected 'mm' or 'in'").into()),
    }
}

fn parse_u32_pair(raw: &str, flag: &str) -> Result<(u32, u32), Box<dyn std::error::Error>> {
    let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
    if parts.len() != 2 {
        return Err(format!(
            "invalid {flag} '{raw}': expected two comma-separated IDs (`id_a,id_b`)"
        )
        .into());
    }
    let a = parts[0]
        .parse::<u32>()
        .map_err(|e| format!("invalid first ID '{}' in {flag}: {e}", parts[0]))?;
    let b = parts[1]
        .parse::<u32>()
        .map_err(|e| format!("invalid second ID '{}' in {flag}: {e}", parts[1]))?;
    Ok((a, b))
}

fn parse_usize_pair(raw: &str, flag: &str) -> Result<(usize, usize), Box<dyn std::error::Error>> {
    let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
    if parts.len() != 2 {
        return Err(format!(
            "invalid {flag} '{raw}': expected two comma-separated indices (`idx_a,idx_b`)"
        )
        .into());
    }
    let a = parts[0]
        .parse::<usize>()
        .map_err(|e| format!("invalid first index '{}' in {flag}: {e}", parts[0]))?;
    let b = parts[1]
        .parse::<usize>()
        .map_err(|e| format!("invalid second index '{}' in {flag}: {e}", parts[1]))?;
    Ok((a, b))
}

fn parse_f64_csv<const N: usize>(
    raw: &str,
    flag: &str,
) -> Result<[f64; N], Box<dyn std::error::Error>> {
    let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
    if parts.len() != N {
        return Err(format!("invalid {flag} '{raw}': expected {N} comma-separated numbers").into());
    }
    let mut out = [0.0_f64; N];
    for (i, part) in parts.iter().enumerate() {
        let v = part
            .parse::<f64>()
            .map_err(|e| format!("invalid number '{}' in {flag} '{raw}': {e}", part))?;
        if !v.is_finite() {
            return Err(format!("non-finite number '{}' in {flag} '{raw}'", part).into());
        }
        out[i] = v;
    }
    Ok(out)
}

fn is_project_input(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    name.ends_with(".chip.toml") || name.ends_with(".chipz")
}

fn resolve_setup_idx_allowing_oob(
    doc: &ProjectDocument,
    setup_filter: Option<&str>,
) -> Result<usize, Box<dyn std::error::Error>> {
    match setup_filter {
        Some(sf) => match find_setup_index(doc, Some(sf)) {
            Ok(i) => Ok(i),
            Err(err) => {
                if let Ok(raw_idx) = sf.trim().parse::<usize>() {
                    Ok(raw_idx)
                } else {
                    Err(err.into())
                }
            }
        },
        None => Ok(0),
    }
}

fn parse_sketch_pair(
    doc: &ProjectDocument,
    raw: &str,
) -> Result<(String, usize, usize), Box<dyn std::error::Error>> {
    let (sk_ref, pair_raw) = raw.split_once(':').ok_or_else(|| {
        format!("invalid --sketch-pair '{raw}': expected `<sketch>:<a,b>` (e.g. `sk_1:0,1`)")
    })?;
    let parts: Vec<&str> = pair_raw.split(',').map(str::trim).collect();
    if parts.len() != 2 || parts[0].is_empty() || parts[1].is_empty() {
        return Err(format!(
            "invalid --sketch-pair '{raw}': expected `<sketch>:<a,b>` with two entities"
        )
        .into());
    }
    match find_sketch_index(doc, sk_ref) {
        Ok(sk_idx) => {
            let sk = &doc.sketches[sk_idx];
            let resolve_ent = |tok: &str| -> Result<usize, Box<dyn std::error::Error>> {
                if let Some(i) = sk.entities.iter().position(|e| {
                    e.id.eq_ignore_ascii_case(tok) || e.name.eq_ignore_ascii_case(tok)
                }) {
                    return Ok(i);
                }
                if let Ok(i) = tok.parse::<usize>() {
                    return Ok(i);
                }
                Err(format!("entity '{tok}' not found in sketch '{}'", sk.id).into())
            };
            Ok((
                sk.id.clone(),
                resolve_ent(parts[0])?,
                resolve_ent(parts[1])?,
            ))
        }
        Err(_) => {
            // Pass unknown sketch ID through so ProjectQuery::MeasureCad emits SketchNotFound
            let a = parts[0].parse::<usize>().unwrap_or(0);
            let b = parts[1].parse::<usize>().unwrap_or(1);
            Ok((sk_ref.trim().to_string(), a, b))
        }
    }
}

fn run_list_entities(
    source: &str,
    session: &ProjectSession,
    doc: &CadDocument,
    frame: &RigidFrame3,
    display_unit: DisplayUnit,
    json: bool,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let ctx = QueryContext::empty().with_primary_cad(doc);
    let cad_rep = match session.query(
        ProjectQuery::InspectCadModel {
            model_key: None,
            include_topology: false,
            expansion_seed_face: None,
        },
        &ctx,
    ) {
        Ok(QueryOutcome::CadModelInspection(rep)) => rep,
        Ok(_) => return Err("unexpected query outcome for InspectCadModel".into()),
        Err(err) => return emit_query_error(&err, json),
    };

    let topo = TopologyGraph::build(doc);
    let mut faces_out = Vec::with_capacity(doc.faces.len());
    for face in &doc.faces {
        let centroid_wcs = frame.world_to_local_point(face.signature.centroid_mm);
        let normal_or_axis_wcs = frame
            .world_to_local_dir(face.signature.normal_or_axis)
            .normalize_or_zero();
        let (kind, diameter_mm, depth_mm, is_internal, top_z_wcs, bottom_z_wcs) = match face.surface
        {
            SurfaceKind::Plane { .. } => ("plane".to_string(), None, None, None, None, None),
            SurfaceKind::Cylinder { is_internal, .. } => {
                let snapped = snap_brep_face_to_measure_target(
                    doc,
                    &topo,
                    frame,
                    face.id,
                    face.signature.centroid_mm,
                    0.0,
                );
                let (d, depth, tz, bz) = match snapped {
                    Some(MeasureSnapTarget::BRepCylindricalFace {
                        diameter_mm,
                        depth_mm,
                        top_z_wcs,
                        bottom_z_wcs,
                        ..
                    }) => (
                        Some(diameter_mm),
                        Some(depth_mm),
                        Some(top_z_wcs),
                        Some(bottom_z_wcs),
                    ),
                    _ => (None, None, None, None),
                };
                let label = if is_internal {
                    "cylinder_internal"
                } else {
                    "cylinder_external"
                };
                (label.to_string(), d, depth, Some(is_internal), tz, bz)
            }
            SurfaceKind::Cone { .. } => ("cone".to_string(), None, None, None, None, None),
            SurfaceKind::Torus { .. } => ("torus".to_string(), None, None, None, None, None),
            SurfaceKind::OtherNurbs => ("nurbs".to_string(), None, None, None, None, None),
        };
        faces_out.push(FaceEntityJson {
            face_id: face.id.0,
            kind,
            area_mm2: face.area_mm2,
            centroid_wcs: dvec3_arr(centroid_wcs),
            normal_or_axis_wcs: dvec3_arr(normal_or_axis_wcs),
            diameter_mm,
            depth_mm,
            is_internal,
            top_z_wcs,
            bottom_z_wcs,
        });
    }

    let mut logical_holes = Vec::with_capacity(cad_rep.logical_coaxial_holes.len());
    for hole in &cad_rep.logical_coaxial_holes {
        let rep_fid = hole.primary_face_id;
        if let Some(face) = doc.face(chip_cad::FaceId(rep_fid))
            && let Some(MeasureSnapTarget::BRepCylindricalFace {
                axis_origin_wcs,
                axis_dir_wcs,
                diameter_mm,
                depth_mm,
                top_z_wcs,
                bottom_z_wcs,
                ..
            }) = snap_brep_face_to_measure_target(
                doc,
                &topo,
                frame,
                face.id,
                face.signature.centroid_mm,
                0.0,
            )
        {
            logical_holes.push(LogicalHoleEntityJson {
                face_ids: hole.face_ids.clone(),
                representative_face_id: rep_fid,
                diameter_mm,
                depth_mm,
                center_wcs: dvec3_arr(axis_origin_wcs),
                axis_wcs: dvec3_arr(axis_dir_wcs),
                top_z_wcs,
                bottom_z_wcs,
            });
        }
    }

    let report = EntitiesReportJson {
        source: source.to_string(),
        units: display_unit.suffix().to_string(),
        face_count: cad_rep.face_count,
        edge_count: cad_rep.edge_count,
        line_edge_count: cad_rep.line_edge_count,
        arc_edge_count: cad_rep.circle_arc_edge_count,
        welded_vertex_count: cad_rep.welded_vertex_count,
        faces: faces_out,
        logical_holes,
    };

    if json {
        print_json(&report)?;
    } else {
        crate::cli_println!(
            "=== ChipCutter Measurable Entities: '{}' ===",
            report.source
        );
        crate::cli_println!(
            "Faces: {} | Edges: {} ({} lines, {} arcs) | Vertices: {} | Logical Holes: {}",
            report.face_count,
            report.edge_count,
            report.line_edge_count,
            report.arc_edge_count,
            report.welded_vertex_count,
            report.logical_holes.len()
        );
        for f in &report.faces {
            if let (Some(d), Some(depth)) = (f.diameter_mm, f.depth_mm) {
                crate::cli_println!(
                    "  Face #{:<3} {:<18} Dia={} Depth={} Center=({:.2}, {:.2}, {:.2})",
                    f.face_id,
                    f.kind,
                    display_unit.format_length(d),
                    display_unit.format_length(depth),
                    f.centroid_wcs[0],
                    f.centroid_wcs[1],
                    f.centroid_wcs[2]
                );
            } else {
                crate::cli_println!(
                    "  Face #{:<3} {:<18} Area={:.2} mm^2 Centroid=({:.2}, {:.2}, {:.2}) N=({:.2}, {:.2}, {:.2})",
                    f.face_id,
                    f.kind,
                    f.area_mm2,
                    f.centroid_wcs[0],
                    f.centroid_wcs[1],
                    f.centroid_wcs[2],
                    f.normal_or_axis_wcs[0],
                    f.normal_or_axis_wcs[1],
                    f.normal_or_axis_wcs[2]
                );
            }
        }
        if !report.logical_holes.is_empty() {
            crate::cli_println!("Logical Coaxial Holes ({}):", report.logical_holes.len());
            for (i, h) in report.logical_holes.iter().enumerate() {
                crate::cli_println!(
                    "  Hole #{:<2} faces={:?} Dia={} Depth={} Center=({:.3}, {:.3}, {:.3})",
                    i + 1,
                    h.face_ids,
                    display_unit.format_length(h.diameter_mm),
                    display_unit.format_length(h.depth_mm),
                    h.center_wcs[0],
                    h.center_wcs[1],
                    h.center_wcs[2]
                );
            }
        }
    }
    Ok(CliExitCode::SUCCESS)
}

fn result_to_payload(
    id_a: u32,
    id_b: Option<u32>,
    res: &MeasurementResult,
) -> MeasurementPayloadJson {
    let fb = id_b.unwrap_or(id_a);
    match res {
        MeasurementResult::SingleEntity { target, .. } => match target {
            MeasureSnapTarget::BRepCylindricalFace {
                face_id,
                axis_origin_wcs,
                axis_dir_wcs,
                diameter_mm,
                depth_mm,
                is_internal,
                top_z_wcs,
                bottom_z_wcs,
            } => MeasurementPayloadJson::SingleCylinder {
                face_id: face_id.0,
                is_internal: *is_internal,
                diameter_mm: *diameter_mm,
                radius_mm: 0.5 * *diameter_mm,
                depth_mm: *depth_mm,
                center_wcs: dvec3_arr(*axis_origin_wcs),
                axis_wcs: dvec3_arr(*axis_dir_wcs),
                top_z_wcs: *top_z_wcs,
                bottom_z_wcs: *bottom_z_wcs,
            },
            MeasureSnapTarget::BRepPlanarFace {
                face_id,
                point_wcs,
                normal_wcs,
                z_wcs,
                area_mm2,
            } => MeasurementPayloadJson::SinglePlane {
                face_id: face_id.0,
                point_wcs: dvec3_arr(*point_wcs),
                normal_wcs: dvec3_arr(*normal_wcs),
                z_wcs: *z_wcs,
                area_mm2: *area_mm2,
            },
            MeasureSnapTarget::BRepEdge {
                edge_id,
                midpoint_wcs,
                length_mm,
                arc_radius_mm,
                arc_center_wcs,
            } => MeasurementPayloadJson::SingleEdge {
                edge_id: edge_id.0,
                length_mm: *length_mm,
                midpoint_wcs: dvec3_arr(*midpoint_wcs),
                arc_radius_mm: *arc_radius_mm,
                arc_diameter_mm: arc_radius_mm.map(|r| 2.0 * r),
                arc_center_wcs: arc_center_wcs.map(dvec3_arr),
            },
            other => MeasurementPayloadJson::SinglePoint {
                pos_wcs: dvec3_arr(other.anchor_wcs()),
            },
        },
        MeasurementResult::ParallelPlanes {
            p1_wcs,
            p2_wcs,
            normal_wcs,
            perpendicular_gap_mm,
            distance_3d_mm,
            delta_z_wcs,
            is_horizontal,
            ..
        } => MeasurementPayloadJson::ParallelPlanes {
            face_a: id_a,
            face_b: fb,
            p1_wcs: dvec3_arr(*p1_wcs),
            p2_wcs: dvec3_arr(*p2_wcs),
            normal_wcs: dvec3_arr(*normal_wcs),
            perpendicular_gap_mm: *perpendicular_gap_mm,
            distance_3d_mm: *distance_3d_mm,
            delta_z_wcs: *delta_z_wcs,
            is_horizontal: *is_horizontal,
        },
        MeasurementResult::AngledPlanes {
            p1_wcs,
            p2_wcs,
            normal1_wcs,
            normal2_wcs,
            acute_angle_deg,
            supplementary_angle_deg,
            intersection_dir_wcs,
        } => MeasurementPayloadJson::AngledPlanes {
            face_a: id_a,
            face_b: fb,
            p1_wcs: dvec3_arr(*p1_wcs),
            p2_wcs: dvec3_arr(*p2_wcs),
            normal1_wcs: dvec3_arr(*normal1_wcs),
            normal2_wcs: dvec3_arr(*normal2_wcs),
            acute_angle_deg: *acute_angle_deg,
            supplementary_angle_deg: *supplementary_angle_deg,
            intersection_dir_wcs: dvec3_arr(*intersection_dir_wcs),
        },
        MeasurementResult::CylinderToCylinder {
            c1_wcs,
            c2_wcs,
            diameter1_mm,
            diameter2_mm,
            center_distance_3d_mm,
            center_distance_xy_mm,
            perpendicular_pitch_mm,
            delta_wcs,
            min_wall_thickness_mm,
            parallel_axes,
        } => MeasurementPayloadJson::CylinderToCylinder {
            face_a: id_a,
            face_b: fb,
            c1_wcs: dvec3_arr(*c1_wcs),
            c2_wcs: dvec3_arr(*c2_wcs),
            diameter1_mm: *diameter1_mm,
            diameter2_mm: *diameter2_mm,
            center_distance_3d_mm: *center_distance_3d_mm,
            center_distance_xy_mm: *center_distance_xy_mm,
            perpendicular_pitch_mm: *perpendicular_pitch_mm,
            delta_wcs: dvec3_arr(*delta_wcs),
            min_wall_thickness_mm: *min_wall_thickness_mm,
            parallel_axes: *parallel_axes,
        },
        MeasurementResult::PointToPlane {
            point_wcs,
            plane_point_wcs,
            plane_normal_wcs,
            signed_distance_mm,
            abs_distance_mm,
            delta_z_wcs,
            ..
        } => MeasurementPayloadJson::PointToPlane {
            face_a: id_a,
            face_b: fb,
            point_wcs: dvec3_arr(*point_wcs),
            plane_point_wcs: dvec3_arr(*plane_point_wcs),
            plane_normal_wcs: dvec3_arr(*plane_normal_wcs),
            signed_distance_mm: *signed_distance_mm,
            abs_distance_mm: *abs_distance_mm,
            delta_z_wcs: *delta_z_wcs,
        },
        MeasurementResult::PointToPoint {
            p1_wcs,
            p2_wcs,
            distance_3d_mm,
            delta_wcs,
            distance_xy_mm,
        } => MeasurementPayloadJson::PointToPoint {
            face_a: id_a,
            face_b: fb,
            p1_wcs: dvec3_arr(*p1_wcs),
            p2_wcs: dvec3_arr(*p2_wcs),
            distance_3d_mm: *distance_3d_mm,
            distance_xy_mm: *distance_xy_mm,
            delta_wcs: dvec3_arr(*delta_wcs),
        },
    }
}

fn print_setup_clearances_text(rep: &SetupClearanceReport) {
    crate::cli_println!(
        "=== Setup Clearances: #{} '{}' [{}] ===",
        rep.setup_idx,
        rep.setup_name,
        rep.setup_id
    );
    crate::cli_println!(
        "Placed Instances: {} | Min Part Gap XY: {:?} mm | Polar Spacing: {:?}°",
        rep.placed_instance_count,
        rep.min_part_to_part_gap_mm,
        rep.polar_angular_spacing_deg
    );
    let m = rep.stock_border_margins;
    crate::cli_println!(
        "Stock Border Margins (mm): -X={:.3} +X={:.3} -Y={:.3} +Y={:.3} -Z={:.3} +Z={:.3} (min XY={:.3})",
        m.min_x_mm,
        m.max_x_mm,
        m.min_y_mm,
        m.max_y_mm,
        m.min_z_mm,
        m.max_z_mm,
        m.min_xy_margin_mm
    );
    if rep.min_fixture_to_fixture_gap_mm.is_some() || rep.min_stock_to_fixture_gap_mm.is_some() {
        crate::cli_println!(
            "Fixture Gaps (mm): fixture-to-fixture={:?} | stock-to-fixture={:?}",
            rep.min_fixture_to_fixture_gap_mm,
            rep.min_stock_to_fixture_gap_mm
        );
    }
    for v in &rep.vise_readouts {
        crate::cli_println!(
            "  Vise '{}': jaw_opening={:.3} mm | engagement={:.3} mm | base_clr={:.3} mm | parallels_channel={:?} mm",
            v.fixture_name,
            v.jaw_opening_mm,
            v.jaw_engagement_height_mm,
            v.stock_bottom_to_base_z_mm,
            v.built_in_parallels_channel_width_mm
        );
    }
    for p in &rep.parallels_readouts {
        crate::cli_println!(
            "  Parallels '{}': clear_channel={:.3} mm | through_cut_clr={:.3} mm | stock_bot_z={:.3} mm",
            p.fixture_name,
            p.clear_channel_width_mm,
            p.through_cut_clearance_mm,
            p.stock_bottom_z_wcs_mm
        );
    }
    for vb in &rep.vblock_readouts {
        crate::cli_println!(
            "  V-Block '{}': vertex_z={:.3} mm | center_above_vertex={:.3} mm | contacts_walls={}",
            vb.fixture_name,
            vb.v_vertex_z_wcs_mm,
            vb.stock_center_above_vertex_mm,
            vb.contacts_v_walls
        );
    }
    for c in &rep.clamp_readouts {
        crate::cli_println!(
            "  Clamp '{}': span={:.3} mm | nose_overhang={:.3} mm | top_z={:.3} mm",
            c.fixture_name,
            c.strap_span_mm,
            c.nose_overhang_mm,
            c.top_z_wcs
        );
    }
    for b in &rep.block123_readouts {
        crate::cli_println!(
            "  1-2-3 Block '{}': height={:.3} mm | pair_spacing={:?} mm",
            b.fixture_name,
            b.height_mm,
            b.pair_spacing_mm
        );
    }
    for fj in &rep.flip_jig_dowel_readouts {
        crate::cli_println!(
            "  Flip-Jig Dowels '{}': pins={} | symmetry_err={:.4} mm | min_part_clr={:.3} mm",
            fj.fixture_name,
            fj.pin_count,
            fj.symmetry_error_mm,
            fj.min_dowel_to_part_clearance_mm
        );
    }
}

fn run_setup_clearances(args: MeasureArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    if !is_project_input(&args.target) {
        return Err("--setup-clearances requires a `.chip.toml` or `.chipz` project file".into());
    }
    let loaded = load_project_or_chipz(&args.target)?;
    let setup_idx = resolve_setup_idx_allowing_oob(&loaded.proj, args.setup_filter.as_deref())?;
    let part_cads = load_project_part_cads(&loaded.proj, loaded.dir.as_deref()).unwrap_or_default();
    let session = ProjectSession::new(loaded.proj);
    let mut ctx = QueryContext::empty();
    if !part_cads.is_empty() {
        ctx = ctx.with_cad_docs(&part_cads);
    }
    if let Some(dir) = loaded.dir.as_deref() {
        ctx = ctx.with_project_dir(dir);
    }
    match session.query(ProjectQuery::MeasureSetupClearances { setup_idx }, &ctx) {
        Ok(QueryOutcome::SetupClearances(rep)) => {
            if args.json {
                print_json(&rep)?;
            } else {
                print_setup_clearances_text(&rep);
            }
            Ok(CliExitCode::SUCCESS)
        }
        Ok(_) => Err("unexpected query outcome for MeasureSetupClearances".into()),
        Err(err) => emit_query_error(&err, args.json),
    }
}

fn print_stock_caliper_text(setup_name: &str, rep: &StockCaliperReport) {
    crate::cli_println!("=== Simulated Stock Caliper Probe: '{setup_name}' ===");
    match rep {
        StockCaliperReport::Point(p) => {
            crate::cli_println!(
                "Point ({:.3}, {:.3}, {:.3}) [{}] hit={} | surface_z={:?} | remaining={:?} mm | cut_depth={:?} mm | dev={:?} mm",
                p.query_point_wcs[0],
                p.query_point_wcs[1],
                p.query_point_wcs[2],
                p.stock_kind,
                p.hit,
                p.surface_z_wcs,
                p.remaining_thickness_mm,
                p.cut_depth_mm,
                p.target_deviation_mm
            );
        }
        StockCaliperReport::Ray(r) => {
            crate::cli_println!(
                "Ray origin=({:.3},{:.3},{:.3}) dir=({:.3},{:.3},{:.3}) -> {} span(s), {} cavity(ies), max_cavity={:?} mm",
                r.origin_wcs[0],
                r.origin_wcs[1],
                r.origin_wcs[2],
                r.dir_wcs[0],
                r.dir_wcs[1],
                r.dir_wcs[2],
                r.span_count,
                r.cavities.len(),
                r.max_cavity_height_mm
            );
            for (i, sp) in r.spans.iter().enumerate() {
                crate::cli_println!(
                    "  Span #{}: t=[{:.3}, {:.3}] len={:.3} mm",
                    i + 1,
                    sp.t_enter,
                    sp.t_exit,
                    sp.length_mm
                );
            }
            for (i, cav) in r.cavities.iter().enumerate() {
                crate::cli_println!(
                    "  Cavity #{}: t=[{:.3}, {:.3}] height={:.3} mm",
                    i + 1,
                    cav.t_start,
                    cav.t_end,
                    cav.height_mm
                );
            }
        }
        StockCaliperReport::VerifyTabs(tv) => {
            crate::cli_println!(
                "Holding Tabs: {}/{} intact (passed={}) | bridge_h min={:.3} mean={:.3} max={:.3} mm | max_kerf_bot_clr={:.3} mm",
                tv.intact_tabs,
                tv.total_tabs,
                tv.passed,
                tv.min_bridge_height_mm,
                tv.mean_bridge_height_mm,
                tv.max_bridge_height_mm,
                tv.max_kerf_bottom_clearance_mm
            );
        }
        StockCaliperReport::GrooveSection(g) => {
            crate::cli_println!(
                "Groove Section ({:.2},{:.2})->({:.2},{:.2}) @ Z_ref={:.3}: depth={:.3} mm | top_w={:.3} mm | bottom_w={:.3} mm",
                g.start_xy_wcs[0],
                g.start_xy_wcs[1],
                g.end_xy_wcs[0],
                g.end_xy_wcs[1],
                g.z_ref_wcs,
                g.groove_depth_mm,
                g.top_width_mm,
                g.bottom_width_mm
            );
        }
        StockCaliperReport::RotaryUZones(rz) => {
            crate::cli_println!(
                "Rotary U-Zones ({} zone(s), {} samples): RMS={:.4} mm | bias={:+.4} mm | max_gouge={:.4} mm | in_tol={:.1}%",
                rz.zones.len(),
                rz.sample_count,
                rz.rms_mm,
                rz.signed_bias_mm,
                rz.max_gouge_mm,
                rz.in_tol_pct
            );
            for z in &rz.zones {
                crate::cli_println!(
                    "  U=[{:.2}..{:.2}]: R_min={:.3} R_mean={:.3} R_max={:.3} mm | RMS={:.4} mm",
                    z.u_min_mm,
                    z.u_max_mm,
                    z.min_radius_mm,
                    z.mean_radius_mm,
                    z.max_radius_mm,
                    z.rms_mm
                );
            }
        }
    }
}

fn run_simulated_stock_probe(args: MeasureArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    if !is_project_input(&args.target) {
        return Err("--simulated-stock requires a `.chip.toml` or `.chipz` project file".into());
    }

    let probe_count = usize::from(args.stock_point.is_some())
        + usize::from(args.stock_ray.is_some())
        + usize::from(args.verify_tabs)
        + usize::from(args.groove_section.is_some())
        + usize::from(!args.rotary_u_zones.is_empty());
    if probe_count != 1 {
        return Err(
            "--simulated-stock requires exactly one probe flag: --stock-point, --stock-ray, --verify-tabs, --groove-section, or --rotary-u-zone"
                .into(),
        );
    }

    let probe = if let Some(ref raw) = args.stock_point {
        StockCaliperProbe::Point {
            point_wcs: parse_f64_csv::<3>(raw, "--stock-point")?,
        }
    } else if let Some(ref raw) = args.stock_ray {
        let nums = parse_f64_csv::<6>(raw, "--stock-ray")?;
        StockCaliperProbe::Ray {
            origin_wcs: [nums[0], nums[1], nums[2]],
            dir_wcs: [nums[3], nums[4], nums[5]],
        }
    } else if args.verify_tabs {
        StockCaliperProbe::VerifyTabs
    } else if let Some(ref raw) = args.groove_section {
        let nums = parse_f64_csv::<5>(raw, "--groove-section")?;
        StockCaliperProbe::GrooveSection {
            start_xy_wcs: [nums[0], nums[1]],
            end_xy_wcs: [nums[2], nums[3]],
            z_ref_wcs: nums[4],
        }
    } else {
        let mut zones = Vec::with_capacity(args.rotary_u_zones.len());
        for raw in &args.rotary_u_zones {
            let pair = parse_f64_csv::<2>(raw, "--rotary-u-zone")?;
            zones.push(RotaryUZoneSpec {
                u_min_mm: pair[0],
                u_max_mm: pair[1],
            });
        }
        StockCaliperProbe::RotaryUZones {
            zones,
            tolerance_mm: args.tolerance.abs().max(1e-4),
        }
    };

    let mut opened = ProjectSession::open_or_chipz(&args.target)?;
    let proj_dir_owned = opened.dir.clone();
    let proj_dir = proj_dir_owned.as_deref();
    let setup_idx =
        resolve_setup_idx_allowing_oob(opened.session.doc(), args.setup_filter.as_deref())?;
    let part_cads = load_project_part_cads(opened.session.doc(), proj_dir).unwrap_or_default();
    let empty_cad = CadDocument::empty();

    let mut cache = ToolpathCache::new(128);
    let mut sim_results = BTreeMap::new();

    if !args.require_existing_sim && setup_idx < opened.session.doc().setups.len() {
        let batch = opened
            .session
            .generate_blocking_with_parts(&part_cads, proj_dir, &mut cache, 1);
        if !batch.errors.is_empty() {
            for (scope, msg) in &batch.errors {
                crate::cli_eprintln!("  [GEN ERROR] {scope}: {msg}");
            }
            return Ok(CliExitCode::FAILURE);
        }
        let doc = opened.session.doc();
        let primary_cad = doc
            .primary_part_model()
            .and_then(|m| part_cads.get(&m.id))
            .unwrap_or(&empty_cad);
        let sim_res = parse_sim_resolution(&args.resolution)?;
        let sim_backend = parse_sim_backend(&args.backend)?;
        let chosen_engine = match args.engine.as_deref() {
            Some(raw) => parse_sim_engine(raw)?,
            None => {
                if setup_requires_volumetric_sim(doc, setup_idx)
                    || matches!(probe, StockCaliperProbe::Ray { .. })
                    || doc.setups[setup_idx].carryover_from_setup_id.is_some()
                {
                    SimEngineKind::TriDexel
                } else {
                    SimEngineKind::Heightmap
                }
            }
        };
        let sim = if args.initial_stock_from_part {
            let composed = compose_setup_cad_document(doc, setup_idx, &part_cads)?;
            crate::commands::validate_sim_build::simulate_setup_from_part_solid(
                doc,
                setup_idx,
                &composed.doc,
                proj_dir,
                &cache,
                sim_res,
                sim_backend,
                false,
            )?
        } else if doc.setups[setup_idx].carryover_from_setup_id.is_some() {
            let all = simulate_all_setups_with_parts(
                &AllSetupsSimRequest {
                    project_dir: proj_dir,
                    resolution: sim_res,
                    engine: SimEngineKind::TriDexel,
                    backend_choice: sim_backend,
                    ..AllSetupsSimRequest::new(doc, primary_cad, 1, &cache)
                },
                &part_cads,
            )?;
            all.into_iter()
                .nth(setup_idx)
                .ok_or("failed to collect carried-over setup simulation")?
        } else {
            let req = SetupSimRequest {
                project_dir: proj_dir,
                kinematics: resolve_setup_kinematics(doc, setup_idx, proj_dir),
                resolution: sim_res,
                engine: chosen_engine,
                backend_choice: sim_backend,
                ..SetupSimRequest::new(doc, setup_idx, primary_cad, 1, &cache)
            };
            simulate_project_setup_with_parts(&req, &part_cads)?
        };
        sim_results.insert(doc.setups[setup_idx].id.clone(), sim);
    }

    let session = &opened.session;
    let source = session.doc().project_name.clone();
    let mut ctx = QueryContext::empty()
        .with_toolpath_cache(&cache, 1)
        .with_sim_results(&sim_results);
    if !part_cads.is_empty() {
        ctx = ctx.with_cad_docs(&part_cads);
    }
    if let Some(dir) = proj_dir {
        ctx = ctx.with_project_dir(dir);
    }

    match session.query(ProjectQuery::ProbeSimulatedStock { setup_idx, probe }, &ctx) {
        Ok(QueryOutcome::StockCaliper(rep)) => {
            let setup = &session.doc().setups[setup_idx];
            if args.json {
                print_json(&SimulatedStockProbeJson {
                    source,
                    setup_idx,
                    setup_id: setup.id.clone(),
                    setup_name: setup.name.clone(),
                    probe: rep,
                })?;
            } else {
                print_stock_caliper_text(&setup.name, &rep);
            }
            Ok(CliExitCode::SUCCESS)
        }
        Ok(_) => Err("unexpected query outcome for ProbeSimulatedStock".into()),
        Err(err) => emit_query_error(&err, args.json),
    }
}

#[inline(never)]
pub fn run_measure(args: MeasureArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    if args.setup_clearances {
        return run_setup_clearances(args);
    }
    if args.simulated_stock {
        return run_simulated_stock_probe(args);
    }

    let display_unit = parse_display_unit(&args.units)?;
    let (source, session, part_cads, primary_cad, setup_idx_opt, frame) =
        if is_project_input(&args.target) {
            let loaded = load_project_or_chipz(&args.target)?;
            let doc = loaded.proj;
            let setup_idx = resolve_setup_idx_allowing_oob(&doc, args.setup_filter.as_deref())?;
            let parts = load_project_part_cads(&doc, loaded.dir.as_deref()).unwrap_or_default();
            let composed = if setup_idx < doc.setups.len() {
                load_setup_cad_doc(&doc, setup_idx, loaded.dir.as_deref())?
            } else {
                CadDocument::empty()
            };
            let frame = doc
                .setups
                .get(setup_idx)
                .and_then(|s| {
                    s.resolve_with_sketches(&composed, &doc.sketches, doc.display_units)
                        .ok()
                })
                .map_or(RigidFrame3::IDENTITY, |rs| rs.frame);
            let src = doc.project_name.clone();
            (
                src,
                ProjectSession::new(doc),
                parts,
                composed,
                Some(setup_idx),
                frame,
            )
        } else {
            let bytes = std::fs::read(&args.target)?;
            let name = args
                .target
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("model.step");
            let cad = load_model_bytes_cad_doc(name, &bytes, None)?;
            let src = cad.source_name.clone();
            (
                src,
                ProjectSession::new(ProjectDocument::default()),
                BTreeMap::new(),
                cad,
                None,
                RigidFrame3::IDENTITY,
            )
        };

    let no_target = args.bore.is_none()
        && args.bores.is_none()
        && args.face.is_none()
        && args.faces.is_none()
        && args.edge.is_none()
        && args.edges.is_none()
        && args.vertex.is_none()
        && args.vertices.is_none()
        && args.sketch_pair.is_none()
        && args.mesh_point.is_none();

    if args.entities || no_target {
        return run_list_entities(
            &source,
            &session,
            &primary_cad,
            &frame,
            display_unit,
            args.json,
        );
    }

    let (id_a, id_b, target_a, target_b) = if let Some(bore_id) = args.bore {
        (
            bore_id,
            None,
            CadMeasureTargetSpec::CylindricalFace { face_id: bore_id },
            None,
        )
    } else if let Some(bores_raw) = args.bores.as_deref() {
        let (a, b) = parse_u32_pair(bores_raw, "--bores")?;
        (
            a,
            Some(b),
            CadMeasureTargetSpec::CylindricalFace { face_id: a },
            Some(CadMeasureTargetSpec::CylindricalFace { face_id: b }),
        )
    } else if let Some(face_id) = args.face {
        (face_id, None, CadMeasureTargetSpec::Face { face_id }, None)
    } else if let Some(faces_raw) = args.faces.as_deref() {
        let (a, b) = parse_u32_pair(faces_raw, "--faces")?;
        (
            a,
            Some(b),
            CadMeasureTargetSpec::Face { face_id: a },
            Some(CadMeasureTargetSpec::Face { face_id: b }),
        )
    } else if let Some(edge_id) = args.edge {
        (edge_id, None, CadMeasureTargetSpec::Edge { edge_id }, None)
    } else if let Some(edges_raw) = args.edges.as_deref() {
        let (a, b) = parse_u32_pair(edges_raw, "--edges")?;
        (
            a,
            Some(b),
            CadMeasureTargetSpec::Edge { edge_id: a },
            Some(CadMeasureTargetSpec::Edge { edge_id: b }),
        )
    } else if let Some(v_idx) = args.vertex {
        (
            v_idx as u32,
            None,
            CadMeasureTargetSpec::Vertex { vertex_idx: v_idx },
            None,
        )
    } else if let Some(verts_raw) = args.vertices.as_deref() {
        let (a, b) = parse_usize_pair(verts_raw, "--vertices")?;
        (
            a as u32,
            Some(b as u32),
            CadMeasureTargetSpec::Vertex { vertex_idx: a },
            Some(CadMeasureTargetSpec::Vertex { vertex_idx: b }),
        )
    } else if let Some(sk_raw) = args.sketch_pair.as_deref() {
        let (sketch_id, a, b) = parse_sketch_pair(session.doc(), sk_raw)?;
        (
            a as u32,
            Some(b as u32),
            CadMeasureTargetSpec::SketchEntity {
                sketch_id: sketch_id.clone(),
                entity_idx: a,
            },
            Some(CadMeasureTargetSpec::SketchEntity {
                sketch_id,
                entity_idx: b,
            }),
        )
    } else if let Some(mp_raw) = args.mesh_point.as_deref() {
        let pt = parse_f64_csv::<3>(mp_raw, "--mesh-point")?;
        (
            0,
            None,
            CadMeasureTargetSpec::MeshPoint {
                point_world: pt,
                normal_world: [0.0, 0.0, 1.0],
            },
            None,
        )
    } else {
        return run_list_entities(
            &source,
            &session,
            &primary_cad,
            &frame,
            display_unit,
            args.json,
        );
    };

    let mut qctx = QueryContext::empty().with_primary_cad(&primary_cad);
    if !part_cads.is_empty() {
        qctx = qctx.with_cad_docs(&part_cads);
    }

    let report = match session.query(
        ProjectQuery::MeasureCad {
            setup_idx: setup_idx_opt,
            target_a,
            target_b,
        },
        &qctx,
    ) {
        Ok(QueryOutcome::CadMeasurement(rep)) => rep,
        Ok(_) => return Err("unexpected query outcome for MeasureCad".into()),
        Err(err) => return emit_query_error(&err, args.json),
    };

    let summary_text = report.result.format_copy_text(display_unit);
    let payload = result_to_payload(id_a, id_b, &report.result);

    if args.json {
        let rep = MeasureReportJson {
            source,
            units: display_unit.suffix().to_string(),
            summary_text,
            measurement: payload,
            report,
        };
        print_json(&rep)?;
    } else {
        crate::cli_println!("=== ChipCutter Exact Measurement: '{source}' ===");
        crate::cli_println!("{summary_text}");
    }
    Ok(CliExitCode::SUCCESS)
}
