//! Setup Clearance & Layout Measurement Tool (`ProjectQuery::MeasureSetupClearances`, Tool B3).
//!
//! Computes part-to-part / rectangular & polar pattern / nested sheet gap matrices, stock border
//! margins, vise jaw engagement & base Z clearance, parallels open channel width & elevation,
//! V-block tangency height, clamp span, 1-2-3 setup block spacing, flip-jig dowel symmetry &
//! dowel-to-part clearance, and multi-body instance poses.

use std::collections::BTreeMap;

use chip_cad::CadDocument;
use chip_cam::{
    Block123Layout, FixtureKind, PartPatternSpec, ViseClampAxis, grid_coord_to_xy_mm,
    resolve_setup_fixtures,
};
use chip_math::{Aabb3, DVec2, DVec3};
use serde::{Deserialize, Serialize};

use crate::document::ProjectDocument;

use super::{
    QueryContext, QueryError, get_setup, resolve_effective_cad_for_setup, setup::aabb3_parts,
};

/// Posed bounding-box and transform summary for a single included part/body/pattern instance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartInstancePoseSummary {
    pub part_key: String,
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_index: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern_id: Option<String>,
    pub included: bool,
    pub aabb_min_wcs: [f64; 3],
    pub aabb_max_wcs: [f64; 3],
    pub size_mm: [f64; 3],
    pub center_wcs: [f64; 3],
    pub rotate_deg: [f64; 3],
    pub translate_mm: [f64; 3],
    pub mirror_x: bool,
    pub mirror_y: bool,
}

/// Pairwise XY & 3D clearance gap between two placed part instances in the same Setup.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartPairGap {
    pub part_a: String,
    pub part_b: String,
    pub gap_xy_mm: f64,
    pub gap_3d_mm: f64,
}

/// Signed margins from placed parts' combined bounding box to the Setup's stock faces.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StockBorderMargins {
    pub min_x_mm: f64,
    pub max_x_mm: f64,
    pub min_y_mm: f64,
    pub max_y_mm: f64,
    pub min_z_mm: f64,
    pub max_z_mm: f64,
    pub min_xy_margin_mm: f64,
}

/// Vise jaw clamping engagement and base clearance readout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViseClearanceReadout {
    pub fixture_id: String,
    pub fixture_name: String,
    pub jaw_engagement_height_mm: f64,
    pub stock_bottom_to_base_z_mm: f64,
    pub jaw_opening_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub built_in_parallels_channel_width_mm: Option<f64>,
}

/// Matched machinist parallels elevation and open through-cut channel readout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParallelsClearanceReadout {
    pub fixture_id: String,
    pub fixture_name: String,
    pub clear_channel_width_mm: f64,
    pub through_cut_clearance_mm: f64,
    pub stock_bottom_z_wcs_mm: f64,
    pub bed_z_wcs_mm: f64,
}

/// V-block seating height and wall-contact readout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VBlockClearanceReadout {
    pub fixture_id: String,
    pub fixture_name: String,
    pub v_vertex_z_wcs_mm: f64,
    pub block_top_z_wcs_mm: f64,
    pub stock_center_above_vertex_mm: f64,
    pub contacts_v_walls: bool,
}

/// Toe / strap clamp span and top Z readout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClampClearanceReadout {
    pub fixture_id: String,
    pub fixture_name: String,
    pub strap_span_mm: f64,
    pub nose_overhang_mm: f64,
    pub top_z_wcs: f64,
}

/// 1-2-3 setup block height and riser pair spacing readout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Block123ClearanceReadout {
    pub fixture_id: String,
    pub fixture_name: String,
    pub height_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair_spacing_mm: Option<f64>,
}

/// Modular fixture plate / two-sided flip-jig dowel pin symmetry & part clearance readout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlipJigDowelReadout {
    pub fixture_id: String,
    pub fixture_name: String,
    pub pin_count: usize,
    pub symmetry_error_mm: f64,
    pub min_dowel_to_part_clearance_mm: f64,
}

/// Complete Setup layout, nesting, pattern, and workholding clearance report (Tool B3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetupClearanceReport {
    pub setup_idx: usize,
    pub setup_id: String,
    pub setup_name: String,
    pub placed_instance_count: usize,
    pub instances: Vec<PartInstancePoseSummary>,
    pub part_pair_gaps: Vec<PartPairGap>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_part_to_part_gap_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polar_angular_spacing_deg: Option<f64>,
    pub stock_border_margins: StockBorderMargins,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_fixture_to_fixture_gap_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_stock_to_fixture_gap_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vise_readouts: Vec<ViseClearanceReadout>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parallels_readouts: Vec<ParallelsClearanceReadout>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vblock_readouts: Vec<VBlockClearanceReadout>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clamp_readouts: Vec<ClampClearanceReadout>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub block123_readouts: Vec<Block123ClearanceReadout>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flip_jig_dowel_readouts: Vec<FlipJigDowelReadout>,
}

pub(crate) fn handle_measure_setup_clearances(
    doc: &ProjectDocument,
    ctx: &QueryContext<'_>,
    setup_idx: usize,
) -> Result<SetupClearanceReport, QueryError> {
    let setup = get_setup(doc, setup_idx)?;
    let cad = resolve_effective_cad_for_setup(doc, setup_idx, ctx);
    let resolved = setup
        .resolve_with_sketches(&cad, &doc.sketches, doc.display_units)
        .map_err(|e| QueryError::SetupResolutionFailed {
            setup_id: setup.id.clone(),
            reason: e.to_string(),
        })?;

    let stock_aabb = resolved.stock.aabb_wcs();
    let setup_eval = resolved.eval_context(doc.display_units);

    // 1. Collect per-instance posed WCS AABBs (multi-part / pattern / nested / multi-body)
    let mut instances: Vec<PartInstancePoseSummary> = Vec::new();
    let mut instance_aabbs_wcs: Vec<(String, Aabb3)> = Vec::new();

    if !setup.part_placements.is_empty() {
        for p in &setup.part_placements {
            if !p.included {
                continue;
            }
            let posed_world = if let Some(docs) = ctx.cad_docs {
                p.posed_aabb_in_map(docs)
            } else if let Some(primary) = ctx.primary_cad {
                p.posed_aabb_for_own_body(primary)
            } else {
                Aabb3::EMPTY
            };
            let wcs_aabb = transform_aabb_to_wcs(posed_world, &resolved.frame);
            let key = chip_cam::PartSelector::from_part_key(&p.part_key()).to_selector_string();
            let (amin, amax, sz) = aabb3_parts(wcs_aabb);
            let ctr = if wcs_aabb.is_valid() {
                let c = wcs_aabb.center();
                [c.x, c.y, c.z]
            } else {
                [0.0; 3]
            };
            if wcs_aabb.is_valid() {
                instance_aabbs_wcs.push((key.clone(), wcs_aabb));
            }
            instances.push(PartInstancePoseSummary {
                part_key: key,
                model_id: p.model_id.clone(),
                body_index: p.body_index,
                instance_id: p.instance_id.clone(),
                pattern_id: p.pattern_id.clone(),
                included: p.included,
                aabb_min_wcs: amin,
                aabb_max_wcs: amax,
                size_mm: sz,
                center_wcs: ctr,
                rotate_deg: p.transform.rotate_deg,
                translate_mm: p.transform.translate_mm,
                mirror_x: p.mirror_x,
                mirror_y: p.mirror_y,
            });
        }
    } else if !cad.bodies.is_empty() {
        let model_id = doc
            .models
            .iter()
            .find(|m| m.role.is_part())
            .map_or_else(|| "primary".to_string(), |m| m.id.clone());
        for body in &cad.bodies {
            if !setup.target_bodies.is_empty() && !setup.target_bodies.contains(&body.id) {
                continue;
            }
            let wcs_aabb = transform_aabb_to_wcs(body.aabb_mm, &resolved.frame);
            let key = format!("{model_id}:{}", body.id.0);
            let (amin, amax, sz) = aabb3_parts(wcs_aabb);
            let ctr = if wcs_aabb.is_valid() {
                let c = wcs_aabb.center();
                [c.x, c.y, c.z]
            } else {
                [0.0; 3]
            };
            if wcs_aabb.is_valid() {
                instance_aabbs_wcs.push((key.clone(), wcs_aabb));
            }
            instances.push(PartInstancePoseSummary {
                part_key: key,
                model_id: model_id.clone(),
                body_index: Some(body.id.0),
                instance_id: None,
                pattern_id: None,
                included: true,
                aabb_min_wcs: amin,
                aabb_max_wcs: amax,
                size_mm: sz,
                center_wcs: ctr,
                rotate_deg: setup.model_transform.rotate_deg,
                translate_mm: setup.model_transform.translate_mm,
                mirror_x: false,
                mirror_y: false,
            });
        }
    } else if resolved.model_aabb_wcs.is_valid() {
        let (amin, amax, sz) = aabb3_parts(resolved.model_aabb_wcs);
        let c = resolved.model_aabb_wcs.center();
        instance_aabbs_wcs.push(("model".to_string(), resolved.model_aabb_wcs));
        instances.push(PartInstancePoseSummary {
            part_key: "model".to_string(),
            model_id: "primary".to_string(),
            body_index: None,
            instance_id: None,
            pattern_id: None,
            included: true,
            aabb_min_wcs: amin,
            aabb_max_wcs: amax,
            size_mm: sz,
            center_wcs: [c.x, c.y, c.z],
            rotate_deg: setup.model_transform.rotate_deg,
            translate_mm: setup.model_transform.translate_mm,
            mirror_x: false,
            mirror_y: false,
        });
    }

    // 2. Part-to-part pairwise gap matrix
    let mut part_pair_gaps = Vec::new();
    let mut min_part_gap = f64::INFINITY;
    for i in 0..instance_aabbs_wcs.len() {
        for j in (i + 1)..instance_aabbs_wcs.len() {
            let (gap_xy, gap_3d) = aabb_pair_gap(instance_aabbs_wcs[i].1, instance_aabbs_wcs[j].1);
            min_part_gap = min_part_gap.min(gap_xy);
            part_pair_gaps.push(PartPairGap {
                part_a: instance_aabbs_wcs[i].0.clone(),
                part_b: instance_aabbs_wcs[j].0.clone(),
                gap_xy_mm: gap_xy,
                gap_3d_mm: gap_3d,
            });
        }
    }

    // 3. Polar pattern angular spacing (from actual instance centers around pattern center)
    let polar_angular_spacing_deg =
        compute_polar_angular_spacing_deg(&setup.part_patterns, &instances);

    // 4. Stock border margins
    let parts_union = instance_aabbs_wcs
        .iter()
        .fold(Aabb3::EMPTY, |acc, (_, b)| acc.union(b));
    let ref_model = if parts_union.is_valid() {
        parts_union
    } else {
        resolved.model_aabb_wcs
    };
    let stock_border_margins = if stock_aabb.is_valid() && ref_model.is_valid() {
        let min_x = ref_model.min.x - stock_aabb.min.x;
        let max_x = stock_aabb.max.x - ref_model.max.x;
        let min_y = ref_model.min.y - stock_aabb.min.y;
        let max_y = stock_aabb.max.y - ref_model.max.y;
        let min_z = ref_model.min.z - stock_aabb.min.z;
        let max_z = stock_aabb.max.z - ref_model.max.z;
        StockBorderMargins {
            min_x_mm: min_x,
            max_x_mm: max_x,
            min_y_mm: min_y,
            max_y_mm: max_y,
            min_z_mm: min_z,
            max_z_mm: max_z,
            min_xy_margin_mm: min_x.min(max_x).min(min_y).min(max_y),
        }
    } else {
        StockBorderMargins {
            min_x_mm: 0.0,
            max_x_mm: 0.0,
            min_y_mm: 0.0,
            max_y_mm: 0.0,
            min_z_mm: 0.0,
            max_z_mm: 0.0,
            min_xy_margin_mm: 0.0,
        }
    };

    // 5. Resolve enabled fixtures & compute fixture-to-fixture, stock-to-fixture, and per-kind readouts
    let fixture_docs: BTreeMap<String, CadDocument> = if setup
        .fixtures
        .iter()
        .any(|f| f.enabled && matches!(f.kind, FixtureKind::ImportedModel { .. }))
    {
        doc.load_fixture_cad_documents(ctx.project_dir)
    } else {
        BTreeMap::new()
    };
    let resolved_fixtures = resolve_setup_fixtures(setup, &resolved, doc.display_units, |id| {
        fixture_docs.get(id)
    })
    .unwrap_or_default();

    let mut min_fix_fix = f64::INFINITY;
    for i in 0..resolved_fixtures.len() {
        for j in (i + 1)..resolved_fixtures.len() {
            let (_, d3) =
                aabb_pair_gap(resolved_fixtures[i].aabb_wcs, resolved_fixtures[j].aabb_wcs);
            min_fix_fix = min_fix_fix.min(d3);
        }
    }
    let mut min_stock_fix = f64::INFINITY;
    if stock_aabb.is_valid() {
        for rf in &resolved_fixtures {
            if rf.aabb_wcs.is_valid() {
                let (_, d3) = aabb_pair_gap(stock_aabb, rf.aabb_wcs);
                min_stock_fix = min_stock_fix.min(d3);
            }
        }
    }

    let mut vise_readouts = Vec::new();
    let mut parallels_readouts = Vec::new();
    let mut vblock_readouts = Vec::new();
    let mut clamp_readouts = Vec::new();
    let mut block123_readouts = Vec::new();
    let mut flip_jig_dowel_readouts = Vec::new();
    let mut standalone_dowel_pins: Vec<(String, String, DVec2, f64)> = Vec::new();

    for f in &setup.fixtures {
        if !f.enabled {
            continue;
        }
        let mut ef = f.clone();
        ef.reevaluate(&setup_eval);
        let rf = resolved_fixtures.iter().find(|r| r.fixture_id == f.id);

        match &ef.kind {
            FixtureKind::ViseJaws {
                clamp_axis,
                jaw_height,
                grip_depth,
                include_parallels,
                parallel_thickness,
                ..
            } => {
                let jaw_opening = if stock_aabb.is_valid() {
                    match clamp_axis {
                        ViseClampAxis::Y => (stock_aabb.max.y - stock_aabb.min.y).max(0.0),
                        ViseClampAxis::X => (stock_aabb.max.x - stock_aabb.min.x).max(0.0),
                    }
                } else {
                    0.0
                };
                let grip = grip_depth.value_mm.max(0.0);
                let base_z_clr = (jaw_height.value_mm - grip).max(0.0);
                let built_in_channel = if *include_parallels {
                    let ch = (jaw_opening - 2.0 * parallel_thickness.value_mm.max(0.0)).max(0.0);
                    // Also surface built-in vise parallels in `parallels_readouts`!
                    parallels_readouts.push(ParallelsClearanceReadout {
                        fixture_id: f.id.clone(),
                        fixture_name: f.name.clone(),
                        clear_channel_width_mm: ch,
                        through_cut_clearance_mm: base_z_clr,
                        stock_bottom_z_wcs_mm: stock_aabb.min.z,
                        bed_z_wcs_mm: stock_aabb.min.z - base_z_clr,
                    });
                    Some(ch)
                } else {
                    None
                };
                vise_readouts.push(ViseClearanceReadout {
                    fixture_id: f.id.clone(),
                    fixture_name: f.name.clone(),
                    jaw_engagement_height_mm: grip,
                    stock_bottom_to_base_z_mm: base_z_clr,
                    jaw_opening_mm: jaw_opening,
                    built_in_parallels_channel_width_mm: built_in_channel,
                });
            }
            FixtureKind::ParallelsPair(spec) => {
                let sum = spec.resolved_elevation_summary(&resolved.stock);
                parallels_readouts.push(ParallelsClearanceReadout {
                    fixture_id: f.id.clone(),
                    fixture_name: f.name.clone(),
                    clear_channel_width_mm: sum.clear_channel_width_mm,
                    through_cut_clearance_mm: sum.through_cut_clearance_mm,
                    stock_bottom_z_wcs_mm: sum.stock_bottom_z_wcs_mm,
                    bed_z_wcs_mm: sum.bed_z_wcs_mm,
                });
            }
            FixtureKind::VBlock(spec) => {
                let sum = spec.resolve_seating(&resolved.stock);
                vblock_readouts.push(VBlockClearanceReadout {
                    fixture_id: f.id.clone(),
                    fixture_name: f.name.clone(),
                    v_vertex_z_wcs_mm: sum.v_vertex_z_wcs_mm,
                    block_top_z_wcs_mm: sum.block_top_z_wcs_mm,
                    stock_center_above_vertex_mm: sum.stock_center_above_vertex_mm,
                    contacts_v_walls: sum.contacts_v_walls,
                });
            }
            FixtureKind::ToeClamp {
                strap_length,
                nose_overhang,
                ..
            } => {
                let top_z = rf.map_or(0.0, |r| r.aabb_wcs.max.z);
                clamp_readouts.push(ClampClearanceReadout {
                    fixture_id: f.id.clone(),
                    fixture_name: f.name.clone(),
                    strap_span_mm: strap_length.value_mm,
                    nose_overhang_mm: nose_overhang.value_mm,
                    top_z_wcs: top_z,
                });
            }
            FixtureKind::SetupBlock123(spec) => {
                let spacing = (spec.layout == Block123Layout::RiserPair)
                    .then_some(spec.pair_spacing.value_mm);
                block123_readouts.push(Block123ClearanceReadout {
                    fixture_id: f.id.clone(),
                    fixture_name: f.name.clone(),
                    height_mm: spec.height_mm(),
                    pair_spacing_mm: spacing,
                });
            }
            FixtureKind::FixturePlate {
                hole_pattern,
                grid_pitch,
                origin_xy_wcs,
                pins,
                clamps,
                ..
            } => {
                let pitch = grid_pitch.value_mm;
                let plate_origin = DVec2::new(origin_xy_wcs[0].value_mm, origin_xy_wcs[1].value_mm)
                    + resolved.fixture_plate_wcs_shift_xy_mm;
                for cl in clamps {
                    clamp_readouts.push(ClampClearanceReadout {
                        fixture_id: format!("{}:{}", f.id, cl.id),
                        fixture_name: cl.name.clone(),
                        strap_span_mm: cl.strap_length.value_mm,
                        nose_overhang_mm: cl.nose_overhang.value_mm,
                        top_z_wcs: rf.map_or(0.0, |r| r.aabb_wcs.max.z),
                    });
                }
                if pins.len() >= 2 && pitch.is_finite() && pitch > 1e-6 {
                    let pin_circles: Vec<(DVec2, f64)> = pins
                        .iter()
                        .map(|p| {
                            (
                                grid_coord_to_xy_mm(plate_origin, pitch, *hole_pattern, p.grid),
                                0.5 * p.diameter.value_mm.max(0.0),
                            )
                        })
                        .collect();
                    let (sym_err, min_part_clr) =
                        compute_dowel_symmetry_and_part_clearance(&pin_circles, ref_model);
                    flip_jig_dowel_readouts.push(FlipJigDowelReadout {
                        fixture_id: f.id.clone(),
                        fixture_name: f.name.clone(),
                        pin_count: pins.len(),
                        symmetry_error_mm: sym_err,
                        min_dowel_to_part_clearance_mm: min_part_clr,
                    });
                }
            }
            FixtureKind::CylinderKeepOut {
                center_xy_wcs,
                diameter,
                ..
            } => {
                standalone_dowel_pins.push((
                    f.id.clone(),
                    f.name.clone(),
                    DVec2::new(center_xy_wcs[0].value_mm, center_xy_wcs[1].value_mm),
                    0.5 * diameter.value_mm.max(0.0),
                ));
            }
            _ => {}
        }
    }

    // Also evaluate standalone flip-jig CylinderKeepOut dowel pins (created by `apply_flip_jig_plan`)
    if standalone_dowel_pins.len() >= 2 {
        let pin_circles: Vec<(DVec2, f64)> = standalone_dowel_pins
            .iter()
            .map(|(_, _, c, r)| (*c, *r))
            .collect();
        let (sym_err, min_part_clr) =
            compute_dowel_symmetry_and_part_clearance(&pin_circles, ref_model);
        flip_jig_dowel_readouts.push(FlipJigDowelReadout {
            fixture_id: "flip_jig_dowels".to_string(),
            fixture_name: "Flip-Jig Dowel Pins".to_string(),
            pin_count: standalone_dowel_pins.len(),
            symmetry_error_mm: sym_err,
            min_dowel_to_part_clearance_mm: min_part_clr,
        });
    }

    // If a ViseJaws has internal parallels & jaws, or 2+ fixtures exist, note that a single
    // ViseJaws fixture has two opposing jaws separated by `jaw_opening_mm` while distinct
    // fixtures have pairwise gap `min_fix_fix`.
    let min_fixture_to_fixture_gap_mm = if min_fix_fix.is_finite() {
        Some(min_fix_fix)
    } else {
        vise_readouts.first().map(|v| v.jaw_opening_mm)
    };

    Ok(SetupClearanceReport {
        setup_idx,
        setup_id: setup.id.clone(),
        setup_name: setup.name.clone(),
        placed_instance_count: instances.len(),
        instances,
        part_pair_gaps,
        min_part_to_part_gap_mm: min_part_gap.is_finite().then_some(min_part_gap),
        polar_angular_spacing_deg,
        stock_border_margins,
        min_fixture_to_fixture_gap_mm,
        min_stock_to_fixture_gap_mm: min_stock_fix.is_finite().then_some(min_stock_fix),
        vise_readouts,
        parallels_readouts,
        vblock_readouts,
        clamp_readouts,
        block123_readouts,
        flip_jig_dowel_readouts,
    })
}

fn transform_aabb_to_wcs(aabb_world: Aabb3, frame: &chip_math::RigidFrame3) -> Aabb3 {
    if !aabb_world.is_valid() {
        return Aabb3::EMPTY;
    }
    let mut out = Aabb3::EMPTY;
    for x in [aabb_world.min.x, aabb_world.max.x] {
        for y in [aabb_world.min.y, aabb_world.max.y] {
            for z in [aabb_world.min.z, aabb_world.max.z] {
                out.extend_point(frame.world_to_local_point(DVec3::new(x, y, z)));
            }
        }
    }
    out
}

fn aabb_pair_gap(a: Aabb3, b: Aabb3) -> (f64, f64) {
    if !a.is_valid() || !b.is_valid() {
        return (0.0, 0.0);
    }
    let dx = (b.min.x - a.max.x).max(a.min.x - b.max.x).max(0.0);
    let dy = (b.min.y - a.max.y).max(a.min.y - b.max.y).max(0.0);
    let dz = (b.min.z - a.max.z).max(a.min.z - b.max.z).max(0.0);
    let gap_xy = dx.hypot(dy);
    let gap_3d = gap_xy.hypot(dz);
    (gap_xy, gap_3d)
}

fn compute_polar_angular_spacing_deg(
    patterns: &[PartPatternSpec],
    instances: &[PartInstancePoseSummary],
) -> Option<f64> {
    for pat in patterns {
        if let PartPatternSpec::Polar2D {
            count,
            center_xy_mm,
            sweep_deg,
            ..
        } = pat
        {
            if *count < 2 {
                continue;
            }
            // Measure actual angular spacing from placed instance centers when available
            let c = DVec2::from_array(*center_xy_mm);
            let mut angles: Vec<f64> = instances
                .iter()
                .filter_map(|inst| {
                    let rel = DVec2::new(inst.center_wcs[0], inst.center_wcs[1]) - c;
                    (rel.length_squared() > 1e-6)
                        .then(|| rel.y.atan2(rel.x).to_degrees().rem_euclid(360.0))
                })
                .collect();
            if angles.len() >= 2 {
                angles.sort_by(f64::total_cmp);
                let mut gaps = Vec::with_capacity(angles.len());
                for w in angles.windows(2) {
                    gaps.push(w[1] - w[0]);
                }
                if (sweep_deg - 360.0).abs() <= 1e-3 {
                    gaps.push((angles[0] + 360.0) - angles[angles.len() - 1]);
                }
                let mean = gaps.iter().sum::<f64>() / (gaps.len() as f64);
                return Some(mean);
            }
            let denom = if (sweep_deg - 360.0).abs() <= 1e-3 {
                *count as f64
            } else {
                (*count - 1) as f64
            };
            return Some(sweep_deg / denom);
        }
    }
    None
}

fn compute_dowel_symmetry_and_part_clearance(
    pins: &[(DVec2, f64)],
    part_aabb_wcs: Aabb3,
) -> (f64, f64) {
    let part_center = if part_aabb_wcs.is_valid() {
        let c = part_aabb_wcs.center();
        DVec2::new(c.x, c.y)
    } else {
        DVec2::ZERO
    };

    // Evaluate best mirror symmetry across X = part_center.x or Y = part_center.y
    let mirror_err = |flip_x: bool| -> f64 {
        let mut max_err = 0.0_f64;
        for &(p, _) in pins {
            let mirrored = if flip_x {
                DVec2::new(2.0 * part_center.x - p.x, p.y)
            } else {
                DVec2::new(p.x, 2.0 * part_center.y - p.y)
            };
            let best = pins
                .iter()
                .map(|&(q, _)| q.distance(mirrored))
                .fold(f64::INFINITY, f64::min);
            max_err = max_err.max(best);
        }
        max_err
    };
    let sym_err = mirror_err(true).min(mirror_err(false));

    let mut min_clr = f64::INFINITY;
    if part_aabb_wcs.is_valid() {
        for &(c, r) in pins {
            let dx = (part_aabb_wcs.min.x - c.x)
                .max(0.0)
                .max(c.x - part_aabb_wcs.max.x);
            let dy = (part_aabb_wcs.min.y - c.y)
                .max(0.0)
                .max(c.y - part_aabb_wcs.max.y);
            let dist = dx.hypot(dy) - r;
            min_clr = min_clr.min(dist);
        }
    }
    (sym_err, if min_clr.is_finite() { min_clr } else { 0.0 })
}
