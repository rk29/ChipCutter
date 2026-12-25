//! 2D Sketch Dimension, Entity & Topology Inspector (`chip-sketch`, Part A5 + Tool B4).
//!
//! Evaluates per-entity 2D bounds, lengths, circle diameters, bolt-circle / linear pattern hole
//! centers, typography stroke-vs-outline / cap-height / mirror state, closed regions & preserved
//! inner islands, open chains & gap-healed diagnostics, optional face-anchored 3D WCS plane, and
//! inter-entity center/edge distances.

use chip_math::{Aabb2, ArcPolyline2D, ArcSegment2D, DVec2};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    model::{SketchDiagnosticKind, SketchEntity, SketchLayer},
    primitives::PointPatternSpec,
    typography::CustomFontMap,
};

/// Errors produced by [`inspect_sketch_layer`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SketchInspectError {
    #[error("sketch entity index {entity_idx} out of range (sketch has {entity_count} entit(ies))")]
    EntityOutOfRange {
        entity_idx: usize,
        entity_count: usize,
    },
}

/// Resolved 3D Setup WCS plane of a 2D [`SketchLayer`] (populated when resolved against a Setup/CAD).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SketchResolvedPlane {
    pub origin_wcs: [f64; 3],
    pub normal_wcs: [f64; 3],
    pub z_wcs: f64,
    pub is_face_anchored: bool,
}

/// Evaluated per-entity geometric inspection summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SketchEntityInspection {
    pub index: usize,
    pub id: String,
    pub name: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub_layer: Option<String>,
    pub is_construction: bool,
    pub aabb_min_xy: [f64; 2],
    pub aabb_max_xy: [f64; 2],
    pub size_xy: [f64; 2],
    pub closed: bool,
    pub segment_count: usize,
    pub total_length_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signed_area_mm2: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center_xy: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diameter_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arc_radii_mm: Vec<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hole_centers_xy: Vec<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hole_diameters_mm: Vec<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bolt_circle_radius_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_cap_height_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_line_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_mirror_x: Option<bool>,
}

/// Closed planar region summary (outer boundary + preserved inner island count).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SketchRegionInspection {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub_layer: Option<String>,
    pub area_mm2: f64,
    pub island_count: usize,
    pub aabb_min_xy: [f64; 2],
    pub aabb_max_xy: [f64; 2],
}

/// Exact 2D inter-entity distance measurement between two entities in the same sketch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SketchEntityPairDistance {
    pub entity_a_idx: usize,
    pub entity_b_idx: usize,
    pub entity_a_id: String,
    pub entity_b_id: String,
    pub center_a_xy: [f64; 2],
    pub center_b_xy: [f64; 2],
    pub center_distance_mm: f64,
    pub delta_xy_mm: [f64; 2],
    pub min_edge_distance_mm: f64,
}

/// Complete canonical 2D sketch inspection report (Part A5 + Tool B4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SketchInspectionReport {
    pub sketch_id: String,
    pub sketch_name: String,
    pub visible: bool,
    pub has_geometry: bool,
    pub aabb_min_xy: [f64; 2],
    pub aabb_max_xy: [f64; 2],
    pub size_xy: [f64; 2],
    pub entity_count: usize,
    pub entities: Vec<SketchEntityInspection>,
    pub closed_region_count: usize,
    pub total_inner_island_count: usize,
    pub regions: Vec<SketchRegionInspection>,
    pub open_chain_count: usize,
    pub endpoint_healed_count: usize,
    pub has_healed_endpoints: bool,
    pub circle_count: usize,
    pub sub_layers: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_plane_wcs: Option<SketchResolvedPlane>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair_distance: Option<SketchEntityPairDistance>,
}

/// Evaluates a complete [`SketchInspectionReport`] for `sketch`.
pub fn inspect_sketch_layer(
    sketch: &SketchLayer,
    custom_fonts: Option<&CustomFontMap>,
    measure_pair: Option<(usize, usize)>,
    resolved_plane_wcs: Option<SketchResolvedPlane>,
) -> Result<SketchInspectionReport, SketchInspectError> {
    if let Some((a, b)) = measure_pair {
        let n = sketch.entities.len();
        if a >= n {
            return Err(SketchInspectError::EntityOutOfRange {
                entity_idx: a,
                entity_count: n,
            });
        }
        if b >= n {
            return Err(SketchInspectError::EntityOutOfRange {
                entity_idx: b,
                entity_count: n,
            });
        }
    }

    let mut overall_aabb = Aabb2::EMPTY;
    let mut entities = Vec::with_capacity(sketch.entities.len());
    let mut cached_polylines: Vec<Vec<ArcPolyline2D>> = Vec::with_capacity(sketch.entities.len());

    for (index, entry) in sketch.entities.iter().enumerate() {
        let polys = entry.entity.to_arc_polylines(custom_fonts);
        let mut ent_aabb = Aabb2::EMPTY;
        let mut segment_count = 0usize;
        let mut total_length_mm = 0.0_f64;
        let mut arc_radii_mm = Vec::new();
        for p in &polys {
            let b = p.exact_aabb();
            if b.is_valid() {
                ent_aabb = ent_aabb.union(&b);
            }
            segment_count += p.segments.len();
            total_length_mm += polyline_length(p);
            for seg in &p.segments {
                if let ArcSegment2D::Arc { radius, .. } = *seg
                    && !arc_radii_mm
                        .iter()
                        .any(|r: &f64| (*r - radius).abs() <= 1e-5)
                {
                    arc_radii_mm.push(radius);
                }
            }
        }
        if !entry.is_construction && ent_aabb.is_valid() {
            overall_aabb = overall_aabb.union(&ent_aabb);
        }

        let closed = !polys.is_empty() && polys.iter().all(|p| p.closed);
        let signed_area_mm2 = if polys.len() == 1 && polys[0].closed {
            Some(polys[0].signed_area().abs())
        } else {
            None
        };

        let mut center_xy = ent_aabb.is_valid().then(|| {
            let c = ent_aabb.center();
            [c.x, c.y]
        });
        let mut diameter_mm = None;
        let mut radius_mm = None;
        let mut hole_centers_xy = Vec::new();
        let mut hole_diameters_mm = Vec::new();
        let mut bolt_circle_radius_mm = None;
        let mut text_mode = None;
        let mut text_cap_height_mm = None;
        let mut text_line_count = None;
        let mut text_mirror_x = None;

        match &entry.entity {
            SketchEntity::Circle { diameter, .. } => {
                if let Some(c) = entry.entity.circle_center_mm() {
                    center_xy = Some([c.x, c.y]);
                    hole_centers_xy.push([c.x, c.y]);
                }
                diameter_mm = Some(diameter.value_mm);
                radius_mm = Some(0.5 * diameter.value_mm);
                hole_diameters_mm.push(diameter.value_mm);
            }
            SketchEntity::PointPattern(pat) => {
                for h in pat.evaluate_holes() {
                    hole_centers_xy.push([h.center_xy.x, h.center_xy.y]);
                    hole_diameters_mm.push(h.diameter_mm);
                }
                if let Some(&first_d) = hole_diameters_mm.first() {
                    diameter_mm = Some(first_d);
                    radius_mm = Some(0.5 * first_d);
                }
                if let PointPatternSpec::BoltCircle {
                    center_x,
                    center_y,
                    bolt_circle_diameter,
                    ..
                } = pat
                {
                    center_xy = Some([center_x.value_mm, center_y.value_mm]);
                    bolt_circle_radius_mm = Some(0.5 * bolt_circle_diameter.value_mm.max(0.0));
                }
            }
            SketchEntity::Text(txt) => {
                text_mode = Some(if txt.font.is_single_line() {
                    "single_line_stroke".to_string()
                } else {
                    "closed_outline".to_string()
                });
                text_cap_height_mm = Some(txt.cap_height.value_mm);
                text_line_count = Some(txt.content.lines().count().max(1));
                text_mirror_x = Some(txt.mirror_x);
            }
            _ => {}
        }

        let (min_xy, max_xy, size_xy) = aabb2_arrays(ent_aabb);
        entities.push(SketchEntityInspection {
            index,
            id: entry.id.clone(),
            name: entry.name.clone(),
            kind: entry.entity.kind_label().to_string(),
            sub_layer: entry.sub_layer.clone(),
            is_construction: entry.is_construction,
            aabb_min_xy: min_xy,
            aabb_max_xy: max_xy,
            size_xy,
            closed,
            segment_count,
            total_length_mm,
            signed_area_mm2,
            center_xy,
            diameter_mm,
            radius_mm,
            arc_radii_mm,
            hole_centers_xy,
            hole_diameters_mm,
            bolt_circle_radius_mm,
            text_mode,
            text_cap_height_mm,
            text_line_count,
            text_mirror_x,
        });
        cached_polylines.push(polys);
    }

    let mut regions = Vec::with_capacity(sketch.regions.len());
    let mut total_inner_island_count = 0usize;
    for reg in &sketch.regions {
        let rb = reg.outer_ccw.exact_aabb();
        if rb.is_valid() {
            overall_aabb = overall_aabb.union(&rb);
        }
        total_inner_island_count += reg.islands_cw.len();
        let (rmin, rmax, _) = aabb2_arrays(rb);
        regions.push(SketchRegionInspection {
            id: reg.id.clone(),
            sub_layer: reg.sub_layer.clone(),
            area_mm2: reg.area_mm2,
            island_count: reg.islands_cw.len(),
            aabb_min_xy: rmin,
            aabb_max_xy: rmax,
        });
    }

    let endpoint_healed_count = sketch
        .diagnostics
        .iter()
        .filter(|d| d.kind == SketchDiagnosticKind::HealedEndpointGap)
        .count();

    let pair_distance = measure_pair.map(|(idx_a, idx_b)| {
        let ea = &entities[idx_a];
        let eb = &entities[idx_b];
        let ca = DVec2::from_array(ea.center_xy.unwrap_or([0.0, 0.0]));
        let cb = DVec2::from_array(eb.center_xy.unwrap_or([0.0, 0.0]));
        let delta = cb - ca;
        let center_distance_mm = delta.length();
        let min_edge_distance_mm = compute_min_edge_distance(
            &sketch.entities[idx_a].entity,
            &cached_polylines[idx_a],
            &sketch.entities[idx_b].entity,
            &cached_polylines[idx_b],
            center_distance_mm,
        );
        SketchEntityPairDistance {
            entity_a_idx: idx_a,
            entity_b_idx: idx_b,
            entity_a_id: ea.id.clone(),
            entity_b_id: eb.id.clone(),
            center_a_xy: [ca.x, ca.y],
            center_b_xy: [cb.x, cb.y],
            center_distance_mm,
            delta_xy_mm: [delta.x, delta.y],
            min_edge_distance_mm,
        }
    });

    let has_geometry = overall_aabb.is_valid();
    let (aabb_min_xy, aabb_max_xy, size_xy) = aabb2_arrays(overall_aabb);

    Ok(SketchInspectionReport {
        sketch_id: sketch.id.clone(),
        sketch_name: sketch.name.clone(),
        visible: sketch.visible,
        has_geometry,
        aabb_min_xy,
        aabb_max_xy,
        size_xy,
        entity_count: entities.len(),
        entities,
        closed_region_count: regions.len(),
        total_inner_island_count,
        regions,
        open_chain_count: sketch.open_chain_count(),
        endpoint_healed_count,
        has_healed_endpoints: endpoint_healed_count > 0,
        circle_count: sketch.circle_count(),
        sub_layers: sketch.sub_layer_names(),
        resolved_plane_wcs,
        pair_distance,
    })
}

fn aabb2_arrays(b: Aabb2) -> ([f64; 2], [f64; 2], [f64; 2]) {
    if b.is_valid() {
        let s = b.size();
        ([b.min.x, b.min.y], [b.max.x, b.max.y], [s.x, s.y])
    } else {
        ([0.0, 0.0], [0.0, 0.0], [0.0, 0.0])
    }
}

fn polyline_length(poly: &ArcPolyline2D) -> f64 {
    poly.segments
        .iter()
        .map(|seg| match *seg {
            ArcSegment2D::Line { start, end } => start.distance(end),
            ArcSegment2D::Arc {
                start,
                end,
                center,
                radius,
                ccw,
            } => {
                let a0 = (start.y - center.y).atan2(start.x - center.x);
                let a1 = (end.y - center.y).atan2(end.x - center.x);
                let mut d = if ccw { a1 - a0 } else { a0 - a1 };
                if d <= 1e-12 {
                    d += std::f64::consts::TAU;
                }
                radius.abs() * d
            }
        })
        .sum()
}

fn sample_polyline_points(polys: &[ArcPolyline2D]) -> Vec<DVec2> {
    let mut pts = Vec::new();
    for p in polys {
        for seg in &p.segments {
            match *seg {
                ArcSegment2D::Line { start, end } => {
                    pts.push(start);
                    pts.push(0.5 * (start + end));
                    pts.push(end);
                }
                ArcSegment2D::Arc {
                    start,
                    end,
                    center,
                    radius,
                    ccw,
                } => {
                    let a0 = (start.y - center.y).atan2(start.x - center.x);
                    let a1 = (end.y - center.y).atan2(end.x - center.x);
                    let mut sweep = if ccw { a1 - a0 } else { a0 - a1 };
                    if sweep <= 1e-12 {
                        sweep += std::f64::consts::TAU;
                    }
                    let steps = 16usize;
                    for k in 0..=steps {
                        let frac = (k as f64) / (steps as f64);
                        let ang = if ccw {
                            a0 + sweep * frac
                        } else {
                            a0 - sweep * frac
                        };
                        pts.push(center + DVec2::new(ang.cos(), ang.sin()) * radius);
                    }
                }
            }
        }
    }
    pts
}

fn compute_min_edge_distance(
    ent_a: &SketchEntity,
    polys_a: &[ArcPolyline2D],
    ent_b: &SketchEntity,
    polys_b: &[ArcPolyline2D],
    center_dist: f64,
) -> f64 {
    if let (SketchEntity::Circle { diameter: da, .. }, SketchEntity::Circle { diameter: db, .. }) =
        (ent_a, ent_b)
    {
        return (center_dist - 0.5 * da.value_mm - 0.5 * db.value_mm).max(0.0);
    }
    let pts_a = sample_polyline_points(polys_a);
    let pts_b = sample_polyline_points(polys_b);
    if pts_a.is_empty() || pts_b.is_empty() {
        return center_dist;
    }
    let mut best = f64::INFINITY;
    for &pa in &pts_a {
        for &pb in &pts_b {
            let d = pa.distance(pb);
            if d < best {
                best = d;
            }
        }
    }
    if best.is_finite() { best } else { center_dist }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_math::ParamLength;

    use super::*;
    use crate::{
        HersheyFontKind, SketchEntityEntry, SketchFontSource, SketchTextSpec, SketchTransform2D,
        SketchTransformAnchor,
    };

    #[test]
    fn inspects_bolt_circle_hershey_text_and_scaled_circle_pair_distance() {
        let mut sk = SketchLayer::new("sk_1", "Inspect Test", "setup_1");
        sk.entities.push(SketchEntityEntry {
            id: "bc".into(),
            name: "Bolt Circle".into(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::PointPattern(PointPatternSpec::BoltCircle {
                center_x: ParamLength::from_mm(0.0),
                center_y: ParamLength::from_mm(0.0),
                bolt_circle_diameter: ParamLength::from_mm(40.0),
                hole_diameter: ParamLength::from_mm(6.0),
                count: 6,
                start_angle_deg: 0.0,
            }),
        });
        sk.entities.push(SketchEntityEntry {
            id: "txt".into(),
            name: "Serial".into(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Text(SketchTextSpec {
                content: "A1\nB2".into(),
                font: SketchFontSource::Hershey {
                    font: HersheyFontKind::default(),
                },
                cap_height: ParamLength::from_mm(14.0),
                mirror_x: true,
                ..SketchTextSpec::default()
            }),
        });
        let rep = inspect_sketch_layer(&sk, None, None, None).unwrap();
        assert_eq!(rep.entities[0].hole_centers_xy.len(), 6);
        assert!((rep.entities[0].bolt_circle_radius_mm.unwrap() - 20.0).abs() < 1e-6);
        assert!((rep.entities[0].diameter_mm.unwrap() - 6.0).abs() < 1e-6);
        assert_eq!(
            rep.entities[1].text_mode.as_deref(),
            Some("single_line_stroke")
        );
        assert_eq!(rep.entities[1].text_line_count, Some(2));
        assert_eq!(rep.entities[1].text_mirror_x, Some(true));
        assert!((rep.entities[1].text_cap_height_mm.unwrap() - 14.0).abs() < 1e-6);

        // Two circles scaled by 1.5x -> distance scales from 20 mm to 30 mm
        let mut sk2 = SketchLayer::new("sk_2", "Circles", "setup_1");
        sk2.entities.push(SketchEntityEntry {
            id: "c1".into(),
            name: "C1".into(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::new_circle(
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(8.0),
            ),
        });
        sk2.entities.push(SketchEntityEntry {
            id: "c2".into(),
            name: "C2".into(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::new_circle(
                ParamLength::from_mm(20.0),
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(8.0),
            ),
        });
        sk2.transform_entities(
            &SketchTransform2D {
                scale_xy: (1.5, 1.5),
                anchor: SketchTransformAnchor::Origin,
                ..SketchTransform2D::default()
            },
            None,
        )
        .unwrap();
        let rep2 = inspect_sketch_layer(&sk2, None, Some((0, 1)), None).unwrap();
        let pair = rep2.pair_distance.unwrap();
        assert!((pair.center_distance_mm - 30.0).abs() < 1e-5);
        assert!((pair.min_edge_distance_mm - 18.0).abs() < 1e-5);

        assert!(matches!(
            inspect_sketch_layer(&sk2, None, Some((0, 5)), None),
            Err(SketchInspectError::EntityOutOfRange { entity_idx: 5, .. })
        ));
    }
}
