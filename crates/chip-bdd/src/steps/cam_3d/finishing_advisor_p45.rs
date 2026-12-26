//! Milestone `p45-m4` 3D finishing & Machinability Advisor BDD steps
//! (`behavior/cam/extended_presets_finishing_and_advisor.feature`):
//! - `BullNose` 3D parallel finishing with cusp-height stepover (`surface3d/chords.rs`, `parallel3d.rs`)
//! - Machinability Advisor `DeepBoreFullDepthFinish`, `DeepHoleChipEvacuation`, and
//!   `HelicalInnerArcOverload` detection + fix resolution (`machinability_advisor.rs`).

use chip_cam::{
    DrillBoreParams, DrillCycleKind, GeometrySelectionItem, HeightReference, HeightSpec,
    HoleMachiningMode, MachinabilityCheckKind, MachinabilitySeverity, SetupMachinabilityReport,
    StrategyParams,
};
use chip_machines::builtin_carvera_air_machine;
use chip_math::ParamLength;
use chip_sketch::{SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef};
use chip_tools::CutterGeometry;

use crate::{
    builders::world_context::active_op_mut,
    registry::{StepError, StepRegistry},
    steps::{
        cam_3d::state::{BullNoseCuspState, MachinabilityAdvisorState},
        p54_toolpath_inspector::query_toolpath_inspection_ok,
    },
    world::BddWorld,
};

#[cfg(test)]
pub use self::tests::verify_bull_nose_cusp_height_parallel;

pub(super) fn register(reg: &mut StepRegistry) {
    // Scenario 3: Bull-Nose 3D Parallel cusp-height finishing
    reg.given(
        "cusp-height stepover control is enabled on the finishing pass",
        given_parallel_3d_cusp_height_enabled,
    );
    reg.then(
        "the bull-nose 3D parallel toolpath adapts pass spacing to maintain the target cusp height",
        then_bull_nose_parallel_honors_cusp_height,
    );

    // Scenario 5: Machinability Advisor deep bore + deep hole + inner-arc overload + fixes
    reg.given(
        "the helical bore uses full-depth finishing without inner-arc feed compensation",
        given_helical_bore_full_depth_uncompensated,
    );
    reg.given(
        "the deep hole uses non-pecking continuous plunge drilling",
        given_deep_hole_non_pecking_plunge,
    );
    reg.then(
        "the Machinability Advisor flags deep-bore full-depth finish, deep-hole chip evacuation, and helical inner-arc overload hazards",
        then_advisor_flags_deep_bore_and_inner_arc_hazards,
    );
    reg.then(
        "applying the recommended fixes clears deep-bore full-depth finish, deep-hole chip evacuation, and helical inner-arc overload hazards",
        then_advisor_fixes_resolve_deep_bore_hazards,
    );
}

// ── Scenario 3: Bull-Nose 3D Parallel Cusp-Height Finishing ──────────────────────────────────────

fn given_parallel_3d_cusp_height_enabled(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let target_cusp = world
        .rng
        .f64_step("p45_bull_nose_target_cusp_mm", 0.05, 0.08, 0.01);

    let (tool_d, corner_r) = {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let tid = project.setups[setup_idx].operations[op_idx]
            .tool_id
            .as_ref()
            .ok_or_else(|| StepError::MissingState("parallel3d tool_id".to_string()))?;
        let tool = project
            .tool(tid)
            .ok_or_else(|| StepError::MissingState(format!("tool {}", tid.0)))?;
        match &tool.geometry {
            CutterGeometry::BullNoseEndmill {
                diameter_mm,
                corner_radius_mm,
                ..
            } => (*diameter_mm, *corner_radius_mm),
            other => {
                return Err(StepError::InvalidParameter(format!(
                    "expected BullNoseEndmill cutter, got {other:?}"
                )));
            }
        }
    };

    let fallback_stepover = 0.70 * tool_d;
    let op = active_op_mut(world)?;
    if let StrategyParams::Parallel3D(p) = op.strategy_mut() {
        p.use_cusp_height = true;
        p.cusp_height = ParamLength::from_mm(target_cusp);
        p.stepover = ParamLength::from_mm(fallback_stepover);
    } else {
        return Err(StepError::MissingState(
            "active Parallel3D operation".to_string(),
        ));
    }

    world.cam_3d.bull_nose_cusp = Some(BullNoseCuspState {
        op_idx,
        tool_d_mm: tool_d,
        corner_r_mm: corner_r,
        target_cusp_mm: target_cusp,
        fallback_stepover_mm: fallback_stepover,
    });
    Ok(())
}

fn then_bull_nose_parallel_honors_cusp_height(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .bull_nose_cusp
        .as_ref()
        .ok_or_else(|| StepError::MissingState("bull_nose_cusp".to_string()))?
        .clone();
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, st.op_idx, false)?;

    let r = st.corner_r_mm.max(1e-4);
    let h = st.target_cusp_mm.clamp(0.0005, 0.9 * r);
    let max_step = (0.75 * st.tool_d_mm.max(0.2)).max(0.1);
    let min_step = 0.05_f64.min(max_step);
    let expected_step = (2.0 * (2.0 * r * h - h * h).max(0.0).sqrt()).clamp(min_step, max_step);

    if rep.summary.pass_count < 4 {
        return Err(StepError::Assertion(format!(
            "expected >= 4 bull-nose 3D parallel raster passes, got {}",
            rep.summary.pass_count
        )));
    }
    let y_span = (rep.cutting_bounds_max_wcs[1] - rep.cutting_bounds_min_wcs[1]).abs();
    let avg_step = y_span / (rep.summary.pass_count.saturating_sub(1).max(1) as f64);
    let tol = (expected_step * 0.20).max(0.15);
    if (avg_step - expected_step).abs() > tol {
        return Err(StepError::Assertion(format!(
            "bull-nose 3D parallel average pass spacing ({avg_step:.3} mm over {} passes, y_span={y_span:.2} mm) diverged from cusp-height stepover ({expected_step:.3} mm, tol={tol:.3} mm)",
            rep.summary.pass_count
        )));
    }
    if avg_step >= st.fallback_stepover_mm - 0.1 {
        return Err(StepError::Assertion(format!(
            "bull-nose 3D parallel pass spacing ({avg_step:.3} mm) was not tighter than fixed fallback ({:.3} mm)",
            st.fallback_stepover_mm
        )));
    }
    if let Some(cusp) = rep.theoretical_cusp_mm
        && cusp > st.target_cusp_mm * 1.45 + 0.02
    {
        return Err(StepError::Assertion(format!(
            "bull-nose 3D parallel theoretical cusp ({cusp:.4} mm) exceeded target ({:.4} mm)",
            st.target_cusp_mm
        )));
    }
    Ok(())
}

// ── Scenario 5: Machinability Advisor Deep-Bore, Chip-Evac & Inner-Arc Hazards + Fixes ───────────

fn given_helical_bore_full_depth_uncompensated(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let bore_depth = features.size_mm.z.max(22.0);

    let (setup_id, tool_d) = {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup = project
            .setups
            .get(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup {setup_idx}")))?;
        let td = setup
            .operations
            .get(op_idx)
            .and_then(|o| o.tool_id.as_ref())
            .and_then(|tid| project.tool(tid))
            .map_or(6.0, |t| t.geometry.cutting_diameter_mm());
        (setup.id.clone(), td)
    };
    // Keep annulus `< 1.5 mm/side` (`hole_d = actual_tool_d + 2.0 mm` -> annulus = 1.0 mm/side)
    // and `effective_depth > 2.5 * hole_d` so ALL 3 advisor checks fire reliably for every seed!
    let hole_d = tool_d + 2.0;
    let effective_depth = bore_depth.max(2.6 * hole_d + 2.0).max(2.6 * tool_d + 2.0);

    // Bind the bore via a 2D sketch circle so `advisor check` works identically across InProcess,
    // CLI, GUI, and MCP even when `cad_doc` is not loaded on disk!
    let mut sk = SketchLayer::new("sk_p45_deep_bore", "Deep Bore Circle", &setup_id);
    sk.anchor = SketchAnchor::SetupXy {
        setup_id: setup_id.clone(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "ent_deep_bore".to_string(),
        name: "Deep Bore".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(hole_d),
        ),
    });
    sk.rebuild_regions(None);

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.sketches.push(sk);
    }

    let op = active_op_mut(world)?;
    op.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_p45_deep_bore".to_string(),
        entity_id: "ent_deep_bore".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -effective_depth);
    op.strategy = Some(StrategyParams::DrillBore(DrillBoreParams {
        mode: HoleMachiningMode::HelicalBore,
        bore_inner_arc_feed_comp: false,
        bore_finish_pass: true,
        bore_chip_clear_depth: None,
        ..DrillBoreParams::default()
    }));

    world.cam_3d.advisor = Some(MachinabilityAdvisorState {
        machine: builtin_carvera_air_machine(),
        initial_report: None,
        applied_fix_kind: None,
        applied_fix: None,
        after_fix_report: None,
        apply_all_fixes: true,
        initial_setup_report: None,
        after_setup_report: None,
    });
    let _ = op_idx;
    Ok(())
}

fn given_deep_hole_non_pecking_plunge(world: &mut BddWorld) -> Result<(), StepError> {
    let features = world.cursor.require_model_features()?.clone();
    let bore_depth = features.size_mm.z.max(22.0);
    let op = active_op_mut(world)?;
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -bore_depth);
    op.strategy = Some(StrategyParams::DrillBore(DrillBoreParams {
        mode: HoleMachiningMode::Drill,
        cycle_kind: DrillCycleKind::Simple,
        ..DrillBoreParams::default()
    }));
    Ok(())
}

/// Verifies `setup_report` flags all 3 target hazards (`DeepBoreFullDepthFinish`,
/// `DeepHoleChipEvacuation`, `HelicalInnerArcOverload`) with actionable suggested fixes.
pub fn verify_deep_bore_three_hazards_flagged(
    setup_report: &SetupMachinabilityReport,
) -> Result<(), StepError> {
    let all_findings: Vec<_> = setup_report
        .operations
        .iter()
        .flat_map(|op| op.findings.iter())
        .collect();

    let has_full_finish = all_findings.iter().any(|f| {
        f.kind == MachinabilityCheckKind::DeepBoreFullDepthFinish
            && f.suggested_fix.is_some()
            && matches!(
                f.severity,
                MachinabilitySeverity::Critical | MachinabilitySeverity::Warning
            )
    });
    let has_chip_evac = all_findings.iter().any(|f| {
        f.kind == MachinabilityCheckKind::DeepHoleChipEvacuation
            && f.suggested_fix.is_some()
            && matches!(
                f.severity,
                MachinabilitySeverity::Critical | MachinabilitySeverity::Warning
            )
    });
    let has_inner_arc = all_findings.iter().any(|f| {
        f.kind == MachinabilityCheckKind::HelicalInnerArcOverload
            && f.suggested_fix.is_some()
            && matches!(
                f.severity,
                MachinabilitySeverity::Critical | MachinabilitySeverity::Warning
            )
    });

    if !(has_full_finish && has_chip_evac && has_inner_arc) {
        return Err(StepError::Assertion(format!(
            "missing expected advisor hazards (full_depth_finish={has_full_finish}, chip_evac={has_chip_evac}, inner_arc={has_inner_arc}); got: {all_findings:?}"
        )));
    }
    Ok(())
}

/// Verifies applying all recommended fixes cleared all 3 hazards from `after_setup_report`.
pub fn verify_deep_bore_three_hazards_resolved(
    after_setup_report: &SetupMachinabilityReport,
) -> Result<(), StepError> {
    let target_kinds = [
        MachinabilityCheckKind::DeepBoreFullDepthFinish,
        MachinabilityCheckKind::DeepHoleChipEvacuation,
        MachinabilityCheckKind::HelicalInnerArcOverload,
    ];
    let remaining: Vec<_> = after_setup_report
        .operations
        .iter()
        .flat_map(|op| op.findings.iter())
        .filter(|f| target_kinds.contains(&f.kind))
        .collect();
    if !remaining.is_empty() {
        return Err(StepError::Assertion(format!(
            "expected all 3 deep-bore hazards to be resolved after applying advisor fixes, still found: {remaining:?}"
        )));
    }
    Ok(())
}

fn then_advisor_flags_deep_bore_and_inner_arc_hazards(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .advisor
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor".to_string()))?;
    let initial = st
        .initial_setup_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("initial_setup_report".to_string()))?;
    verify_deep_bore_three_hazards_flagged(initial)
}

pub(super) fn then_advisor_fixes_resolve_deep_bore_hazards(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .advisor
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor".to_string()))?;
    let after = st
        .after_setup_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("after_setup_report".to_string()))?;
    verify_deep_bore_three_hazards_resolved(after)
}

#[cfg(test)]
mod tests {
    use chip_cam::{GeneratedToolpath, MotionRole, SegmentMotion3D};

    use crate::registry::StepError;

    pub fn verify_bull_nose_cusp_height_parallel(
        tp: &GeneratedToolpath,
        tool_d_mm: f64,
        corner_r_mm: f64,
        target_cusp_mm: f64,
        fallback_stepover_mm: f64,
    ) -> Result<(), StepError> {
        let r = corner_r_mm.max(1e-4);
        let h = target_cusp_mm.clamp(0.0005, 0.9 * r);
        let max_step = (0.75 * tool_d_mm.max(0.2)).max(0.1);
        let min_step = 0.05_f64.min(max_step);
        let expected_step = (2.0 * (2.0 * r * h - h * h).max(0.0).sqrt()).clamp(min_step, max_step);

        let mut pass_ys: Vec<f64> = Vec::new();
        for seg in &tp.segments_wcs {
            if matches!(
                seg.motion,
                SegmentMotion3D::Linear {
                    role: MotionRole::Cut | MotionRole::FinishCut,
                    ..
                }
            ) {
                let dx = (seg.end_wcs.x - seg.start_wcs.x).abs();
                let dy = (seg.end_wcs.y - seg.start_wcs.y).abs();
                if dx > 0.25 && dy < 0.05 {
                    let y = 0.5 * (seg.start_wcs.y + seg.end_wcs.y);
                    if pass_ys.iter().all(|&py| (py - y).abs() > 0.05) {
                        pass_ys.push(y);
                    }
                }
            }
        }
        pass_ys.sort_by(|a, b| a.total_cmp(b));
        if pass_ys.len() < 4 {
            return Err(StepError::Assertion(format!(
                "expected >= 4 bull-nose 3D parallel raster passes, got {}",
                pass_ys.len()
            )));
        }
        let mut spacings: Vec<f64> = pass_ys
            .windows(2)
            .map(|w| w[1] - w[0])
            .filter(|&d| d > 0.05)
            .collect();
        spacings.sort_by(|a, b| a.total_cmp(b));
        let median_step = spacings[spacings.len() / 2];

        let tol = (expected_step * 0.15).max(0.15);
        if (median_step - expected_step).abs() > tol {
            return Err(StepError::Assertion(format!(
                "bull-nose 3D parallel median pass spacing ({median_step:.3} mm) diverged from cusp-height stepover ({expected_step:.3} mm, tol={tol:.3} mm)"
            )));
        }
        if median_step >= fallback_stepover_mm - 0.1 {
            return Err(StepError::Assertion(format!(
                "bull-nose 3D parallel pass spacing ({median_step:.3} mm) was not tighter than fixed fallback ({fallback_stepover_mm:.3} mm)"
            )));
        }
        Ok(())
    }
}
