//! `chipcutter measure` — exact `f64` B-Rep & Setup WCS geometric measurement CLI.

use std::path::{Path, PathBuf};

use chip_cad::{
    CadDocument, CurveKind, FaceId, MeasureSnapTarget, MeasurementResult, SurfaceKind,
    TopologyGraph, group_coaxial_holes, load_model_bytes_cad_doc, measure_pair, measure_single,
    snap_brep_face_to_measure_target,
};
use chip_math::{DVec3, DisplayUnit, RigidFrame3};
use clap::Args;
use serde::Serialize;

use crate::{
    commands::{
        generate::matches_setup_filter, load_primary_cad_for_project, load_project_or_chipz,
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
    #[arg(long, conflicts_with_all = ["bores", "faces", "entities"])]
    pub bore: Option<u32>,
    /// Measure center-to-center pitch and wall thickness between two bores (`--bores <id_a,id_b>`).
    #[arg(long, conflicts_with_all = ["bore", "faces", "entities"])]
    pub bores: Option<String>,
    /// Measure gap, dihedral angle, or distance between two B-Rep faces (`--faces <id_a,id_b>`).
    #[arg(long, conflicts_with_all = ["bore", "bores", "entities"])]
    pub faces: Option<String>,
    /// List measurable B-Rep faces, grouped cylindrical holes, and edge counts.
    #[arg(long, conflicts_with_all = ["bore", "bores", "faces"])]
    pub entities: bool,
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
}

fn dvec3_arr(v: DVec3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

fn parse_display_unit(raw: &str) -> Result<DisplayUnit, Box<dyn std::error::Error>> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "mm" | "millimeter" | "millimeters" => Ok(DisplayUnit::Millimeter),
        "in" | "inch" | "inches" => Ok(DisplayUnit::Inch),
        other => Err(format!("invalid --units '{other}': expected 'mm' or 'in'").into()),
    }
}

fn parse_face_pair(raw: &str, flag: &str) -> Result<(u32, u32), Box<dyn std::error::Error>> {
    let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
    if parts.len() != 2 {
        return Err(format!(
            "invalid {flag} '{raw}': expected two comma-separated face IDs (`id_a,id_b`)"
        )
        .into());
    }
    let a = parts[0]
        .parse::<u32>()
        .map_err(|e| format!("invalid first face ID '{}' in {flag}: {e}", parts[0]))?;
    let b = parts[1]
        .parse::<u32>()
        .map_err(|e| format!("invalid second face ID '{}' in {flag}: {e}", parts[1]))?;
    Ok((a, b))
}

fn is_project_input(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    name.ends_with(".chip.toml") || name.ends_with(".chipz")
}

fn load_cad_and_frame(
    target: &Path,
    setup_filter: Option<&str>,
) -> Result<(String, CadDocument, RigidFrame3), Box<dyn std::error::Error>> {
    if is_project_input(target) {
        let loaded = load_project_or_chipz(target)?;
        let proj = loaded.proj;
        let cad_doc = load_primary_cad_for_project(&proj, loaded.dir.as_deref())?;
        let setup_idx = if let Some(sf) = setup_filter {
            proj.setups
                .iter()
                .enumerate()
                .find(|(idx, s)| matches_setup_filter(*idx, &s.id, &s.name, sf))
                .map(|(idx, _)| idx)
                .ok_or_else(|| format!("No Setup matched filter '{sf}'"))?
        } else {
            0
        };
        let frame = proj
            .setups
            .get(setup_idx)
            .and_then(|s| {
                s.resolve_with_sketches(&cad_doc, &proj.sketches, proj.display_units)
                    .ok()
            })
            .map_or(RigidFrame3::IDENTITY, |rs| rs.frame);
        Ok((proj.project_name, cad_doc, frame))
    } else {
        let bytes = std::fs::read(target)?;
        let name = target
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("model.step");
        let doc = load_model_bytes_cad_doc(name, &bytes, None)?;
        Ok((doc.source_name.clone(), doc, RigidFrame3::IDENTITY))
    }
}

fn snap_face_by_id(
    doc: &CadDocument,
    topo: &TopologyGraph,
    frame: &RigidFrame3,
    face_id_raw: u32,
) -> Result<MeasureSnapTarget, Box<dyn std::error::Error>> {
    let fid = FaceId(face_id_raw);
    let face = doc.face(fid).ok_or_else(|| {
        format!(
            "Face #{face_id_raw} does not exist (model has {} face(s))",
            doc.faces.len()
        )
    })?;
    snap_brep_face_to_measure_target(doc, topo, frame, fid, face.signature.centroid_mm, 0.0)
        .ok_or_else(|| format!("Failed to snap Face #{face_id_raw} to a measurement target").into())
}

fn run_list_entities(
    source: &str,
    doc: &CadDocument,
    topo: &TopologyGraph,
    frame: &RigidFrame3,
    display_unit: DisplayUnit,
    json: bool,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut faces_out = Vec::with_capacity(doc.faces.len());
    let mut all_cyl_ids = Vec::new();

    for face in &doc.faces {
        let centroid_wcs = frame.world_to_local_point(face.signature.centroid_mm);
        let normal_or_axis_wcs = frame
            .world_to_local_dir(face.signature.normal_or_axis)
            .normalize_or_zero();
        let (kind, diameter_mm, depth_mm, is_internal, top_z_wcs, bottom_z_wcs) = match face.surface
        {
            SurfaceKind::Plane { .. } => ("plane".to_string(), None, None, None, None, None),
            SurfaceKind::Cylinder { is_internal, .. } => {
                if is_internal {
                    all_cyl_ids.push(face.id);
                }
                let snapped = snap_brep_face_to_measure_target(
                    doc,
                    topo,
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

    let grouped_holes = group_coaxial_holes(doc, &all_cyl_ids, frame.z_axis);
    let mut logical_holes = Vec::with_capacity(grouped_holes.len());
    for hole in grouped_holes {
        let rep_fid = hole.primary_face;
        if let Ok(MeasureSnapTarget::BRepCylindricalFace {
            axis_origin_wcs,
            axis_dir_wcs,
            diameter_mm,
            depth_mm,
            top_z_wcs,
            bottom_z_wcs,
            ..
        }) = snap_face_by_id(doc, topo, frame, rep_fid.0)
        {
            logical_holes.push(LogicalHoleEntityJson {
                face_ids: hole.faces.iter().map(|f| f.0).collect(),
                representative_face_id: rep_fid.0,
                diameter_mm,
                depth_mm,
                center_wcs: dvec3_arr(axis_origin_wcs),
                axis_wcs: dvec3_arr(axis_dir_wcs),
                top_z_wcs,
                bottom_z_wcs,
            });
        }
    }

    let mut line_edge_count = 0usize;
    let mut arc_edge_count = 0usize;
    for e in &doc.edges {
        match e.curve {
            CurveKind::Line { .. } => line_edge_count += 1,
            CurveKind::CircleArc { .. } => arc_edge_count += 1,
            CurveKind::EllipseArc | CurveKind::OtherNurbs => {}
        }
    }

    let report = EntitiesReportJson {
        source: source.to_string(),
        units: display_unit.suffix().to_string(),
        face_count: doc.faces.len(),
        edge_count: doc.edges.len(),
        line_edge_count,
        arc_edge_count,
        faces: faces_out,
        logical_holes,
    };

    if json {
        crate::cli_println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        crate::cli_println!(
            "=== ChipCutter Measurable Entities: '{}' ===",
            report.source
        );
        crate::cli_println!(
            "Faces: {} | Edges: {} ({} lines, {} arcs) | Logical Holes: {}",
            report.face_count,
            report.edge_count,
            report.line_edge_count,
            report.arc_edge_count,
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
    face_a: u32,
    face_b: Option<u32>,
    res: &MeasurementResult,
) -> MeasurementPayloadJson {
    let fb = face_b.unwrap_or(face_a);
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
            face_a,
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
            face_a,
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
            face_a,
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
            face_a,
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
            face_a,
            face_b: fb,
            p1_wcs: dvec3_arr(*p1_wcs),
            p2_wcs: dvec3_arr(*p2_wcs),
            distance_3d_mm: *distance_3d_mm,
            distance_xy_mm: *distance_xy_mm,
            delta_wcs: dvec3_arr(*delta_wcs),
        },
    }
}

#[inline(never)]
pub fn run_measure(args: MeasureArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let display_unit = parse_display_unit(&args.units)?;
    let (source, doc, frame) = load_cad_and_frame(&args.target, args.setup_filter.as_deref())?;
    let topo = TopologyGraph::build(&doc);

    if args.entities || (args.bore.is_none() && args.bores.is_none() && args.faces.is_none()) {
        return run_list_entities(&source, &doc, &topo, &frame, display_unit, args.json);
    }

    let (face_a, face_b, res) = if let Some(bore_id) = args.bore {
        let target = snap_face_by_id(&doc, &topo, &frame, bore_id)?;
        if !matches!(target, MeasureSnapTarget::BRepCylindricalFace { .. }) {
            return Err(format!("Face #{bore_id} is not a cylindrical bore face").into());
        }
        (bore_id, None, measure_single(&target))
    } else if let Some(bores_raw) = args.bores.as_deref() {
        let (a, b) = parse_face_pair(bores_raw, "--bores")?;
        let t1 = snap_face_by_id(&doc, &topo, &frame, a)?;
        let t2 = snap_face_by_id(&doc, &topo, &frame, b)?;
        if !matches!(t1, MeasureSnapTarget::BRepCylindricalFace { .. }) {
            return Err(format!("Face #{a} is not a cylindrical bore face").into());
        }
        if !matches!(t2, MeasureSnapTarget::BRepCylindricalFace { .. }) {
            return Err(format!("Face #{b} is not a cylindrical bore face").into());
        }
        (a, Some(b), measure_pair(&t1, &t2))
    } else if let Some(faces_raw) = args.faces.as_deref() {
        let (a, b) = parse_face_pair(faces_raw, "--faces")?;
        let t1 = snap_face_by_id(&doc, &topo, &frame, a)?;
        let t2 = snap_face_by_id(&doc, &topo, &frame, b)?;
        (a, Some(b), measure_pair(&t1, &t2))
    } else {
        return run_list_entities(&source, &doc, &topo, &frame, display_unit, args.json);
    };

    let summary_text = res.format_copy_text(display_unit);
    let payload = result_to_payload(face_a, face_b, &res);

    if args.json {
        let rep = MeasureReportJson {
            source,
            units: display_unit.suffix().to_string(),
            summary_text,
            measurement: payload,
        };
        crate::cli_println!("{}", serde_json::to_string_pretty(&rep)?);
    } else {
        crate::cli_println!("=== ChipCutter Exact Measurement: '{source}' ===");
        crate::cli_println!("{summary_text}");
    }
    Ok(CliExitCode::SUCCESS)
}
