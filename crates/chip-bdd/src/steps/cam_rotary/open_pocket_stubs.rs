//! `Then` verification steps and pure `verify_*` helpers for indexed `3+1` rotary open-pocket
//! holding-stub preservation and chuck/tailstock keep-out guard clearance
//! (`behavior/cam/rotary_open_pocket_holding_stubs.feature`).

use chip_cam::ToolpathInspectionReport;
#[cfg(test)]
use chip_cam::{
    GeneratedToolpath, ResolvedRotaryConfig, RotaryAxisKind, rotary_chuck_guard_u,
    rotary_tailstock_guard_u,
};

#[cfg(test)]
use crate::steps::common::is_cut_or_finish_motion;
use crate::{
    context::OpTag,
    driver::{
        DriverRayProbeResult,
        measurement_queries_types::{
            StockCaliperProbe, StockCaliperReport, stock_ray_report_to_driver_probe,
        },
    },
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.then(
        "the indexed open pocket clears past the cross-axis bar corners",
        then_indexed_open_pocket_clears_cross_axis,
    );
    reg.then(
        "the indexed open pocket stays within the feature axial span plus overhang",
        then_indexed_open_pocket_stays_within_axial_span,
    );
    reg.then(
        "every rotary cutting move stays clear of the rotary chuck and tailstock keep-out guards",
        then_rotary_cuts_clear_chuck_and_tailstock_guards,
    );
    reg.then(
        "simulated rotary stock preserves both unmachined axial holding stubs",
        then_simulated_rotary_stock_preserves_holding_stubs,
    );
}

/// Verifies an indexed `3+1` X-axis open pocket breaks cleanly past both cross-axis (`±Y`) bar
/// corners via [`ToolpathInspectionReport`].
pub fn verify_indexed_open_pocket_cross_axis_report(
    rep: &ToolpathInspectionReport,
    stock_half_y: f64,
    tool_r: f64,
) -> Result<(), StepError> {
    if rep.summary.cut_move_count + rep.summary.finish_cut_move_count == 0 {
        return Err(StepError::Assertion(
            "indexed open pocket produced zero cutting segments".to_string(),
        ));
    }
    let min_y = rep.cutting_bounds_min_wcs[1];
    let max_y = rep.cutting_bounds_max_wcs[1];
    let req_cross_y = stock_half_y + tool_r - 0.15;
    if min_y > -req_cross_y || max_y < req_cross_y {
        return Err(StepError::Assertion(format!(
            "indexed open pocket cross-axis Y span [{min_y:.2}, {max_y:.2}] did not clear bar corners ±{req_cross_y:.2} (stock_half_y={stock_half_y:.2}, tool_r={tool_r:.2})"
        )));
    }
    Ok(())
}

/// Verifies an indexed `3+1` X-axis open pocket confines all cutting moves axially (`X`) to the
/// feature span plus overhang via [`ToolpathInspectionReport`].
pub fn verify_indexed_open_pocket_axial_bounds_report(
    rep: &ToolpathInspectionReport,
    part_half_x: f64,
    tool_r: f64,
    open_overhang: f64,
) -> Result<(), StepError> {
    if rep.summary.cut_move_count + rep.summary.finish_cut_move_count == 0 {
        return Err(StepError::Assertion(
            "indexed open pocket produced zero cutting segments".to_string(),
        ));
    }
    let min_x = rep.cutting_bounds_min_wcs[0];
    let max_x = rep.cutting_bounds_max_wcs[0];
    let max_allowed_x = part_half_x + open_overhang + 0.5;
    if min_x < -max_allowed_x || max_x > max_allowed_x {
        return Err(StepError::Assertion(format!(
            "indexed open pocket axial X span [{min_x:.2}, {max_x:.2}] spilled past feature span ±{max_allowed_x:.2} into axial holding stubs"
        )));
    }
    if min_x > -(part_half_x - tool_r - 0.5) || max_x < (part_half_x - tool_r - 0.5) {
        return Err(StepError::Assertion(format!(
            "indexed open pocket axial X span [{min_x:.2}, {max_x:.2}] failed to cover central feature ±{part_half_x:.2}"
        )));
    }
    Ok(())
}

/// Verifies every rotary cutting move stays clear of both the chuck and tailstock keep-out guards
/// via [`ToolpathInspectionReport`].
pub fn verify_rotary_chuck_and_tailstock_guards_report(
    rep: &ToolpathInspectionReport,
) -> Result<(), StepError> {
    if rep.summary.cut_move_count + rep.summary.finish_cut_move_count == 0 {
        return Err(StepError::Assertion(
            "rotary toolpath contains zero cutting segments to verify against chuck/tailstock guards"
                .to_string(),
        ));
    }
    let chuck_clr = rep.min_chuck_clearance_mm.ok_or_else(|| {
        StepError::Assertion(
            "expected ToolpathInspectionReport.min_chuck_clearance_mm to be Some".to_string(),
        )
    })?;
    let tail_clr = rep.min_tailstock_clearance_mm.ok_or_else(|| {
        StepError::Assertion(
            "expected ToolpathInspectionReport.min_tailstock_clearance_mm to be Some".to_string(),
        )
    })?;
    let tol = 0.05;
    if chuck_clr < -tol {
        return Err(StepError::Assertion(format!(
            "rotary cutting move violated chuck keep-out clearance: min_chuck_clearance_mm={chuck_clr:.3} mm"
        )));
    }
    if tail_clr < -tol {
        return Err(StepError::Assertion(format!(
            "rotary cutting move violated tailstock keep-out clearance: min_tailstock_clearance_mm={tail_clr:.3} mm"
        )));
    }
    Ok(())
}

/// Verifies an indexed `3+1` X-axis open pocket breaks cleanly past both cross-axis (`±Y`) bar
/// corners while confining all cutting moves axially (`X`) to the feature span plus overhang.
#[cfg(test)]
fn collect_indexed_open_pocket_cut_bounds(
    tp: &GeneratedToolpath,
) -> Result<(f64, f64, f64, f64), StepError> {
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut cut_count = 0usize;

    for seg in &tp.segments_wcs {
        if !is_cut_or_finish_motion(seg) {
            continue;
        }
        cut_count += 1;
        for pt in [seg.start_wcs, seg.sample_point(0.5), seg.end_wcs] {
            min_x = min_x.min(pt.x);
            max_x = max_x.max(pt.x);
            min_y = min_y.min(pt.y);
            max_y = max_y.max(pt.y);
        }
    }

    if cut_count == 0 {
        return Err(StepError::Assertion(
            "indexed open pocket produced zero cutting segments".to_string(),
        ));
    }
    Ok((min_x, max_x, min_y, max_y))
}

#[cfg(test)]
pub fn verify_indexed_open_pocket_cross_axis(
    tp: &GeneratedToolpath,
    stock_half_y: f64,
    tool_r: f64,
) -> Result<(), StepError> {
    let (_, _, min_y, max_y) = collect_indexed_open_pocket_cut_bounds(tp)?;
    let req_cross_y = stock_half_y + tool_r - 0.15;
    if min_y > -req_cross_y || max_y < req_cross_y {
        return Err(StepError::Assertion(format!(
            "indexed open pocket cross-axis Y span [{min_y:.2}, {max_y:.2}] did not clear bar corners ±{req_cross_y:.2} (stock_half_y={stock_half_y:.2}, tool_r={tool_r:.2})"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_indexed_open_pocket_axial_bounds(
    tp: &GeneratedToolpath,
    part_half_x: f64,
    tool_r: f64,
    open_overhang: f64,
) -> Result<(), StepError> {
    let (min_x, max_x, _, _) = collect_indexed_open_pocket_cut_bounds(tp)?;
    let max_allowed_x = part_half_x + open_overhang + 0.5;
    if min_x < -max_allowed_x || max_x > max_allowed_x {
        return Err(StepError::Assertion(format!(
            "indexed open pocket axial X span [{min_x:.2}, {max_x:.2}] spilled past feature span ±{max_allowed_x:.2} into axial holding stubs"
        )));
    }
    if min_x > -(part_half_x - tool_r - 0.5) || max_x < (part_half_x - tool_r - 0.5) {
        return Err(StepError::Assertion(format!(
            "indexed open pocket axial X span [{min_x:.2}, {max_x:.2}] failed to cover central feature ±{part_half_x:.2}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_indexed_open_pocket_cross_and_axial_bounds(
    tp: &GeneratedToolpath,
    part_half_x: f64,
    stock_half_y: f64,
    tool_r: f64,
    open_overhang: f64,
) -> Result<(), StepError> {
    verify_indexed_open_pocket_cross_axis(tp, stock_half_y, tool_r)?;
    verify_indexed_open_pocket_axial_bounds(tp, part_half_x, tool_r, open_overhang)
}

/// Verifies every cutting move in `tp` stays strictly clear of both the chuck jaw keep-out plane
/// (`rotary_chuck_guard_u`) and tailstock live-center keep-out plane (`rotary_tailstock_guard_u`).
#[cfg(test)]
pub fn verify_rotary_chuck_and_tailstock_guards(
    tp: &GeneratedToolpath,
    rot: &ResolvedRotaryConfig,
    tool_d: f64,
) -> Result<(), StepError> {
    let chuck_u = rotary_chuck_guard_u(rot, tool_d);
    let tailstock_u = rotary_tailstock_guard_u(rot, tool_d).ok_or_else(|| {
        StepError::Assertion(
            "expected active rotary tailstock keep-out guard, but tailstock_tip_u_mm was None"
                .to_string(),
        )
    })?;

    let mut cut_count = 0usize;
    let tol = 0.05;
    for (idx, seg) in tp.segments_wcs.iter().enumerate() {
        if !is_cut_or_finish_motion(seg) {
            continue;
        }
        cut_count += 1;
        for pt in [seg.start_wcs, seg.sample_point(0.5), seg.end_wcs] {
            let u = match rot.axis {
                RotaryAxisKind::XAxis => pt.x,
                RotaryAxisKind::YAxis => pt.y,
                RotaryAxisKind::ZAxis => pt.z,
            };
            if rot.chuck_end_positive {
                if u > chuck_u + tol {
                    return Err(StepError::Assertion(format!(
                        "segment #{idx} at U={u:.3} mm violated +U chuck guard {chuck_u:.3} mm"
                    )));
                }
                if u < tailstock_u - tol {
                    return Err(StepError::Assertion(format!(
                        "segment #{idx} at U={u:.3} mm violated -U tailstock guard {tailstock_u:.3} mm"
                    )));
                }
            } else {
                if u < chuck_u - tol {
                    return Err(StepError::Assertion(format!(
                        "segment #{idx} at U={u:.3} mm violated -U chuck guard {chuck_u:.3} mm"
                    )));
                }
                if u > tailstock_u + tol {
                    return Err(StepError::Assertion(format!(
                        "segment #{idx} at U={u:.3} mm violated +U tailstock guard {tailstock_u:.3} mm"
                    )));
                }
            }
        }
    }
    if cut_count == 0 {
        return Err(StepError::Assertion(
            "rotary toolpath contains zero cutting segments to verify against chuck/tailstock guards"
                .to_string(),
        ));
    }
    Ok(())
}

/// Verifies ray probes on simulated rotary bar stock show full unmachined bar height on both `-X`
/// and `+X` axial holding stubs while the central flat and cross-axis bar corners are milled flat.
pub fn verify_rotary_holding_stub_probes(
    probes: &[DriverRayProbeResult],
    full_stock_top_z: f64,
    machined_flat_z: f64,
) -> Result<(), StepError> {
    if probes.len() < 5 {
        return Err(StepError::Assertion(format!(
            "expected at least 5 rotary holding-stub stock probes, got {}",
            probes.len()
        )));
    }
    for (idx, label) in [
        (0usize, "-X chuck-side stub"),
        (1usize, "+X tailstock-side stub"),
    ] {
        let top_z = probe_max_z(&probes[idx]).ok_or_else(|| {
            StepError::Assertion(format!(
                "{label} ray probe missed stock completely (holding stub was cut away)"
            ))
        })?;
        if top_z < full_stock_top_z - 0.30 {
            return Err(StepError::Assertion(format!(
                "{label} was cut down to Z={top_z:.3} mm (expected preserved stock height >= {:.3} mm)",
                full_stock_top_z - 0.30
            )));
        }
    }
    for (idx, label) in [
        (2usize, "central flat"),
        (3usize, "-Y cross-axis bar corner"),
        (4usize, "+Y cross-axis bar corner"),
    ] {
        let top_z = probe_max_z(&probes[idx]).ok_or_else(|| {
            StepError::Assertion(format!(
                "{label} ray probe missed solid bar stock completely"
            ))
        })?;
        if top_z > machined_flat_z + 0.35 {
            return Err(StepError::Assertion(format!(
                "{label} remained uncut at Z={top_z:.3} mm (expected milled flat <= {:.3} mm)",
                machined_flat_z + 0.35
            )));
        }
    }
    Ok(())
}

fn then_indexed_open_pocket_clears_cross_axis(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.op_by_tag(OpTag::IndexedOpenFlatStubs)?;
    let p = world.cursor.op_params_by_tag(OpTag::IndexedOpenFlatStubs)?;
    let stock_half = p
        .stock_half_xy_mm
        .ok_or_else(|| StepError::MissingState("indexed-open-flat stock_half_xy_mm".to_string()))?;
    let tool_r = p
        .tool_radius_mm
        .ok_or_else(|| StepError::MissingState("indexed-open-flat tool_radius_mm".to_string()))?;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, op_idx, false))?
        .map_err(|e| {
            StepError::Assertion(format!(
                "indexed open pocket cross-axis inspect failed: {e}"
            ))
        })?;
    world.record_observation(
        "indexed_open_pocket.cut_y_span_mm",
        format!(
            "[{:.3}, {:.3}]",
            rep.cutting_bounds_min_wcs[1], rep.cutting_bounds_max_wcs[1]
        ),
    );
    verify_indexed_open_pocket_cross_axis_report(&rep, stock_half.y, tool_r)
}

fn then_indexed_open_pocket_stays_within_axial_span(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.op_by_tag(OpTag::IndexedOpenFlatStubs)?;
    let p = world.cursor.op_params_by_tag(OpTag::IndexedOpenFlatStubs)?;
    let size = p.region_size_xy_mm.ok_or_else(|| {
        StepError::MissingState("indexed-open-flat region_size_xy_mm".to_string())
    })?;
    let tool_r = p
        .tool_radius_mm
        .ok_or_else(|| StepError::MissingState("indexed-open-flat tool_radius_mm".to_string()))?;
    let overhang = p.open_edge_overhang_mm.ok_or_else(|| {
        StepError::MissingState("indexed-open-flat open_edge_overhang_mm".to_string())
    })?;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, op_idx, false))?
        .map_err(|e| {
            StepError::Assertion(format!("indexed open pocket axial inspect failed: {e}"))
        })?;
    world.record_observation(
        "indexed_open_pocket.cut_x_span_mm",
        format!(
            "[{:.3}, {:.3}]",
            rep.cutting_bounds_min_wcs[0], rep.cutting_bounds_max_wcs[0]
        ),
    );
    verify_indexed_open_pocket_axial_bounds_report(&rep, 0.5 * size.x, tool_r, overhang)
}

fn then_rotary_cuts_clear_chuck_and_tailstock_guards(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.op_by_tag(OpTag::IndexedOpenFlatStubs)?;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, op_idx, true))?
        .map_err(|e| StepError::Assertion(format!("rotary chuck/tailstock inspect failed: {e}")))?;
    world.record_observation(
        "indexed_open_pocket.min_chuck_tailstock_clr_mm",
        format!(
            "chuck={:?}, tailstock={:?}",
            rep.min_chuck_clearance_mm, rep.min_tailstock_clearance_mm
        ),
    );
    verify_rotary_chuck_and_tailstock_guards_report(&rep)
}

fn then_simulated_rotary_stock_preserves_holding_stubs(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let features = world.cursor.require_model_features()?.clone();
    let [
        part_len_x,
        part_w_y,
        part_h_z,
        stub_len_x,
        cross_margin_y,
        _top_cut_depth_z,
    ] = features
        .rotary_stub_bar_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.rotary_stub_bar_spec".to_string()))?;
    let stock_half_y = 0.5 * part_w_y + cross_margin_y;
    let full_stock_top_z = stock_half_y;
    let machined_flat_z = 0.5 * part_h_z;
    let stub_probe_x = 0.5 * part_len_x + 0.65 * stub_len_x;
    let z_origin = -(stock_half_y + 5.0);

    let ray_origins = [
        [-stub_probe_x, 0.0, z_origin],
        [stub_probe_x, 0.0, z_origin],
        [0.0, 0.0, z_origin],
        [0.0, -(stock_half_y - 1.0), z_origin],
        [0.0, stock_half_y - 1.0, z_origin],
    ];
    let setup_idx = world.active_setup_idx;
    let mut probes = Vec::with_capacity(ray_origins.len());
    for origin_wcs in ray_origins {
        let rep = world
            .query_with_driver(|drv, env| {
                drv.probe_simulated_stock(
                    env,
                    setup_idx,
                    StockCaliperProbe::Ray {
                        origin_wcs,
                        dir_wcs: [0.0, 0.0, 1.0],
                    },
                )
            })?
            .map_err(|e| StepError::Assertion(format!("rotary stub caliper ray failed: {e}")))?;
        let StockCaliperReport::Ray(ray) = rep else {
            return Err(StepError::Assertion(
                "expected StockCaliperReport::Ray".into(),
            ));
        };
        probes.push(stock_ray_report_to_driver_probe(&ray));
    }
    verify_rotary_holding_stub_probes(&probes, full_stock_top_z, machined_flat_z)
}

fn probe_max_z(probe: &DriverRayProbeResult) -> Option<f64> {
    probe
        .spans
        .iter()
        .map(|s| s.entry_wcs[2].max(s.exit_wcs[2]))
        .fold(None, |acc: Option<f64>, z| {
            Some(acc.map_or(z, |cur| cur.max(z)))
        })
}

#[cfg(test)]
mod p54_m7_tests {
    use chip_cam::{
        Operation, OperationKind, ToolpathBuilder, ToolpathInspectContext, inspect_toolpath,
    };
    use chip_math::DisplayUnit;

    use super::*;

    #[test]
    fn negative_open_pocket_report_verifiers_reject_empty_reports() {
        let op = Operation::new("op_o", "Open", OperationKind::Pocket2D);
        let rep = inspect_toolpath(&ToolpathInspectContext {
            op: &op,
            toolpath: &ToolpathBuilder::new("op_o").finish(),
            resolved_setup: None,
            tool: None,
            doc: None,
            sketches: &[],
            shared_avoid_regions: &[],
            fixtures: &[],
            display_unit: DisplayUnit::Millimeter,
            include_clearances: false,
        });
        assert!(verify_indexed_open_pocket_cross_axis_report(&rep, 15.0, 3.0).is_err());
        assert!(verify_indexed_open_pocket_axial_bounds_report(&rep, 20.0, 3.0, 2.0).is_err());
        assert!(verify_rotary_chuck_and_tailstock_guards_report(&rep).is_err());
    }
}
