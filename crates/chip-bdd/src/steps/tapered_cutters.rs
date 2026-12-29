//! Phase 49 (`p49-m6`) 4-driver BDD steps for:
//! - `behavior/cam/tapered_cutter_geometry_and_imports.feature` (8 scenarios)
//! - `behavior/simulation/tapered_cutter_stock_simulation.feature` (6 scenarios)
//!
//! Routes 100% through `world.driver` (`BddDriver`) with zero direct GUI/crate bypasses and
//! records key observed values via `world.record_observation(...)` for failure diagnostics.

use std::collections::BTreeMap;

use chip_cam::{
    BoxAnchor27, ChamferTraceMode, ChamferTraceParams, GeometrySelectionItem, HeightReference,
    HeightSpec, Operation, OperationKind, Parallel3DParams, ParallelCutDirection, RotaryAxisKind,
    RotaryCutDirection, RotaryDriveMode, RotaryPatternMode, StockAxis, StockConfig, StrategyParams,
    WcsOrientationMode, WcsOriginMode,
};
use chip_machines::CARVERA_MACHINE_ID;
use chip_math::{DVec2, DVec3, DisplayUnit, ParamLength};
use chip_project::ProjectDocument;
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution};
use chip_sketch::{SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef};
#[cfg(test)]
use chip_tools::FusionImportReport;
use chip_tools::{
    CoolantMode, CutterGeometry, CutterKind, CutterProfileZone, SpindleDirection, Tool, ToolId,
    ToolProfileReport,
};

use crate::{
    builders::{
        geometry::open_polyline,
        project::fixed_box_stock,
        world_context::{
            ContextSetupKind, ContextStockPreset, active_setup_mut, add_contextual_setup,
        },
    },
    context::{OpTag, SetupTag},
    driver::{
        BackplotRunObservation, DriverBackplotRequest, DriverSimResult,
        tapered_cutters_types::{
            P49ToolRejectOutcome, TaperedCuttersOutcome, TaperedCuttersRequest,
            build_groove_metrology_tool, theoretical_groove_top_width_mm,
        },
    },
    registry::{StepError, StepRegistry},
    steps::params::{
        FusionTaperedCutterKind, ImportedTaperedKind, TaperedBallFault, TaperedGrooveCutter,
        TaperedSimMode,
    },
    template::StepArgs,
    world::BddWorld,
};

#[cfg(test)]
pub use tests::verify_3d_finishing_has_positive_passes;

fn query_standalone_tool_profile(
    world: &mut BddWorld,
    tool: &Tool,
    probe_dz_mm: &[f64],
) -> Result<ToolProfileReport, StepError> {
    let mut proj = ProjectDocument::new("Tool Profile Caliper");
    proj.ensure_tool_embedded(tool);
    let empty_files = BTreeMap::new();
    let env = crate::driver::measurement_queries_types::DriverQueryEnv {
        project: Some(&proj),
        cad_doc: None,
        primary_model_bytes: None,
        model_files: &empty_files,
        cad_revision: world.cad_revision,
        toolpath_cache: &world.toolpath_cache,
        sim_results: &[],
        tool_library: None,
        project_dir: None,
        has_simulated_setup: false,
    };
    let rep = world
        .driver
        .query_tool_profile(&env, &tool.id.0, probe_dz_mm)?
        .map_err(|e| {
            StepError::Assertion(format!("query_tool_profile('{}') failed: {e}", tool.id.0))
        })?;
    world.mark_driver_exercised();
    Ok(rep)
}

pub fn register(reg: &mut StepRegistry) {
    // ── Tapered ball-nose authoring & single-fault validation ────────────────────────────────────
    reg.given("a new empty project", given_new_empty_project);
    reg.when_template(
        "I add a tapered-ball-nose cutter with tip diameter {tip_dia:VarNum} mm, taper angle {taper_deg:VarNum} degrees, and flute length {flute_len:VarNum} mm",
        when_add_tapered_ball_cutter,
    );
    reg.then(
        "the added project tool is a tapered-ball-nose cutter",
        then_added_tool_is_tapered_ball,
    );
    reg.then_template(
        "the added project tool has tip diameter {tip_dia:VarNum} mm",
        then_added_tool_has_tip_diameter,
    );
    reg.then_template(
        "the added project tool has taper angle {taper_deg:VarNum} degrees",
        then_added_tool_has_taper_angle,
    );
    reg.then_template(
        "the added project tool derived upper cutting diameter exceeds {tip_dia:VarNum} mm and stays at or below its shank diameter",
        then_added_tool_derived_upper_diameter_valid,
    );

    reg.when_param(
        "I attempt to add a tapered-ball-nose cutter with the {fault:TaperedBallFault} defect",
        when_attempt_add_invalid_tapered_ball,
    );
    reg.then_param(
        "tool validation rejects the tapered-ball-nose cutter with the {fault:TaperedBallFault} error",
        then_tool_validation_rejects_fault,
    );

    // ── Fusion 360 tapered / engraving import ────────────────────────────────────────────────────
    reg.given_template(
        "a Fusion 360 tool library file defining a {fusion_kind:FusionTaperedCutterKind} cutter with tip diameter {tip_dia:VarNum} mm and taper half-angle {half_angle:VarNum} degrees",
        given_fusion_tapered_library,
    );
    reg.when(
        "I import the Fusion 360 tool library",
        when_import_p49_fusion_library,
    );
    reg.then_param(
        "the imported cutter has kind {expected_kind:ImportedTaperedKind}",
        then_imported_cutter_has_kind,
    );
    reg.then_template(
        "the imported cutter has tip diameter {tip_dia:VarNum} mm",
        then_imported_cutter_has_tip_diameter,
    );
    reg.then_template(
        "the imported cutter preserves taper half-angle {half_angle:VarNum} degrees",
        then_imported_cutter_preserves_half_angle,
    );

    // ── 3D steep-wall protection with tapered ball-nose cutter ───────────────────────────────────
    reg.given_template(
        "a parallel-3d operation with a tapered-ball-nose cutter at {taper_deg:VarNum} degrees taper",
        given_parallel_3d_tapered_ball_op,
    );
    reg.then(
        "the 3D finishing toolpath produces positive cutting passes",
        then_3d_finishing_produces_positive_passes,
    );
    reg.then(
        "no tapered ball-nose cutting pass gouges the vertical boss walls beyond tolerance",
        then_no_tapered_ball_wall_gouge,
    );

    // ── Makera Carvera preferred tool catalog ────────────────────────────────────────────────────
    reg.given(
        "the built-in Makera Carvera machine profile",
        given_builtin_carvera_machine_profile,
    );
    reg.when(
        "I inspect the preferred tools for the active machine",
        when_inspect_preferred_tools_for_machine,
    );
    reg.then(
        "the preferred tool catalog includes a 20 degree engraving bit with 0.1 mm tip diameter",
        then_preferred_includes_carvera_v20_bit,
    );
    reg.then(
        "the preferred tool catalog includes a 5 degree tapered ball-nose cutter",
        then_preferred_includes_carvera_tapered_ball,
    );

    // ── CPU/GPU tapered groove-width stock simulation ────────────────────────────────────────────
    reg.given_template(
        "a single-slot engraving pass using a {cutter:TaperedGrooveCutter} cutter at depth {cut_depth:VarNum} mm",
        given_single_slot_tapered_engraving_pass,
    );
    reg.then_template(
        "the simulated groove top width matches the theoretical {cutter:TaperedGrooveCutter} width at depth {cut_depth:VarNum} mm",
        then_simulated_groove_width_matches_theoretical,
    );
    reg.then_param(
        "GPU-accelerated {sim_mode:TaperedSimMode} stock simulation matches standard remaining-stock volume within tolerance",
        then_gpu_sim_matches_cpu_volume_parity,
    );

    // ── Standalone G-code backplot tapered-ball header preservation ──────────────────────────────
    reg.given_template(
        "a standalone G-code program with a tapered-ball-nose header using tip diameter {tip_dia:VarNum} mm and taper angle {taper_deg:VarNum} degrees",
        given_standalone_tapered_ball_gcode,
    );
    reg.when(
        "I run standalone G-code backplot verification",
        when_run_p49_standalone_backplot,
    );
    reg.then_template(
        "the resolved backplot cutter is a tapered-ball-nose cutter with tip diameter {tip_dia:VarNum} mm",
        then_backplot_cutter_is_tapered_ball_with_tip,
    );
    reg.then_template(
        "the resolved backplot cutter has taper angle {taper_deg:VarNum} degrees",
        then_backplot_cutter_has_taper_angle,
    );
    reg.then(
        "standalone G-code backplot reports zero critical crash errors",
        then_backplot_reports_zero_critical_errors,
    );

    // ── 4th-axis rotary CPU/GPU tapered ball-nose stock simulation ───────────────────────────────
    reg.given(
        "a 4th-axis rotary setup with cylindrical stock",
        given_4th_axis_rotary_cylindrical_setup,
    );
    reg.given(
        "a rotary-finishing operation with a tapered-ball-nose cutter",
        given_rotary_finishing_tapered_ball_op,
    );
    reg.then(
        "rotary stock simulation reports positive material removal and zero critical errors",
        then_rotary_sim_positive_removal_zero_critical,
    );
    reg.then(
        "GPU-accelerated rotary stock simulation matches standard remaining-stock volume within tolerance",
        then_gpu_rotary_matches_cpu_volume_parity,
    );
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// 1. Tapered Ball-Nose Authoring & Single-Fault Validation
// ════════════════════════════════════════════════════════════════════════════════════════════════

fn given_new_empty_project(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
    let mut project = world.edit_contextual_project();
    project.tools.clear();
    drop(project);
    world.tapered_cutters.added_tool = None;
    world.tapered_cutters.tool_reject = None;
    Ok(())
}

fn when_add_tapered_ball_cutter(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let tip_dia = args.var_num("tip_dia")?;
    let taper_deg = args.var_num("taper_deg")?;
    let flute_len = args.var_num("flute_len")?;
    let shank_dia = (tip_dia + 2.0 * flute_len * taper_deg.to_radians().tan())
        .clamp(6.0, 12.0)
        .max(tip_dia + 1.0);
    let overall_len = (flute_len + 24.0).max(50.0);

    let outcome = world.dispatch_tapered_cutters(TaperedCuttersRequest::AddTaperedBallTool {
        tip_diameter_mm: tip_dia,
        taper_angle_deg: taper_deg,
        flute_length_mm: flute_len,
        shank_diameter_mm: shank_dia,
        overall_length_mm: overall_len,
    })?;
    world.mark_driver_exercised();
    match outcome {
        TaperedCuttersOutcome::ToolAdded(tool) => {
            world.record_observation("added_tool_id", &tool.id.0);
            world.record_observation("added_tool_kind", tool.geometry.kind_label());
            world.record_observation(
                "added_tool_upper_dia_mm",
                format!("{:.4}", tool.geometry.max_cutting_diameter_mm()),
            );
            world.tapered_cutters.added_tool = Some(tool);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected outcome for AddTaperedBallTool: {other:?}"
        ))),
    }
}

#[cfg(test)]
pub fn verify_tool_is_tapered_ball(tool: &Tool) -> Result<(), StepError> {
    match tool.geometry {
        CutterGeometry::TaperedBallEndmill { .. } => Ok(()),
        ref other => Err(StepError::Assertion(format!(
            "expected TaperedBallEndmill, got {}",
            other.kind_label()
        ))),
    }
}

#[cfg(test)]
pub fn verify_tool_tip_diameter(tool: &Tool, expected_tip_mm: f64) -> Result<(), StepError> {
    let actual = tool.geometry.tip_diameter_mm();
    if !actual.is_finite() || (actual - expected_tip_mm).abs() > 0.02 {
        return Err(StepError::Assertion(format!(
            "tool '{}' tip diameter {actual:.4} mm does not match expected {expected_tip_mm:.4} mm",
            tool.name
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_tool_taper_angle(tool: &Tool, expected_deg: f64) -> Result<(), StepError> {
    let actual = match tool.geometry {
        CutterGeometry::TaperedBallEndmill {
            taper_angle_deg, ..
        } => taper_angle_deg,
        ref other => {
            return Err(StepError::Assertion(format!(
                "expected TaperedBallEndmill for taper angle check, got {}",
                other.kind_label()
            )));
        }
    };
    if !actual.is_finite() || (actual - expected_deg).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "tool '{}' taper angle {actual:.4} deg does not match expected {expected_deg:.4} deg",
            tool.name
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_tapered_ball_derived_upper_diameter(
    tool: &Tool,
    expected_tip_mm: f64,
) -> Result<(), StepError> {
    let shank_mm = tool.geometry.shank_diameter_mm();
    let upper_mm = tool.geometry.max_cutting_diameter_mm();
    if !upper_mm.is_finite() || upper_mm <= expected_tip_mm + 1e-4 {
        return Err(StepError::Assertion(format!(
            "derived upper cutting diameter {upper_mm:.4} mm does not exceed tip diameter {expected_tip_mm:.4} mm"
        )));
    }
    if upper_mm > shank_mm + 1e-4 {
        return Err(StepError::Assertion(format!(
            "derived upper cutting diameter {upper_mm:.4} mm exceeds shank diameter {shank_mm:.4} mm"
        )));
    }
    Ok(())
}

fn then_added_tool_is_tapered_ball(world: &mut BddWorld) -> Result<(), StepError> {
    let tool_id = world
        .tapered_cutters
        .added_tool
        .as_ref()
        .map(|t| t.id.0.clone())
        .ok_or_else(|| StepError::MissingState("p49.added_tool".to_string()))?;
    let rep = world
        .query_with_driver(|drv, env| drv.query_tool_profile(env, &tool_id, &[]))?
        .map_err(|e| {
            StepError::Assertion(format!("query_tool_profile('{tool_id}') failed: {e}"))
        })?;
    world.record_observation("tool_profile.kind", rep.cutter_kind.label());
    if rep.cutter_kind != CutterKind::TaperedBallEndmill {
        return Err(StepError::Assertion(format!(
            "expected TaperedBallEndmill, got {}",
            rep.cutter_kind.label()
        )));
    }
    Ok(())
}

fn then_added_tool_has_tip_diameter(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let tip_dia = args.var_num("tip_dia")?;
    let tool_id = world
        .tapered_cutters
        .added_tool
        .as_ref()
        .map(|t| t.id.0.clone())
        .ok_or_else(|| StepError::MissingState("p49.added_tool".to_string()))?;
    let rep = world
        .query_with_driver(|drv, env| drv.query_tool_profile(env, &tool_id, &[]))?
        .map_err(|e| {
            StepError::Assertion(format!("query_tool_profile('{tool_id}') failed: {e}"))
        })?;
    let actual = rep.tip_diameter_mm.unwrap_or(rep.cutting_diameter_mm);
    world.record_observation("tool_profile.tip_diameter_mm", format!("{actual:.4}"));
    if !actual.is_finite() || (actual - tip_dia).abs() > 0.02 {
        return Err(StepError::Assertion(format!(
            "tool '{}' tip diameter {actual:.4} mm does not match expected {tip_dia:.4} mm",
            rep.tool_name
        )));
    }
    Ok(())
}

fn then_added_tool_has_taper_angle(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let taper_deg = args.var_num("taper_deg")?;
    let tool_id = world
        .tapered_cutters
        .added_tool
        .as_ref()
        .map(|t| t.id.0.clone())
        .ok_or_else(|| StepError::MissingState("p49.added_tool".to_string()))?;
    let rep = world
        .query_with_driver(|drv, env| drv.query_tool_profile(env, &tool_id, &[]))?
        .map_err(|e| {
            StepError::Assertion(format!("query_tool_profile('{tool_id}') failed: {e}"))
        })?;
    let actual = rep.taper_half_angle_deg.ok_or_else(|| {
        StepError::Assertion(format!(
            "tool '{}' ({}) missing taper_half_angle_deg",
            rep.tool_name,
            rep.cutter_kind.label()
        ))
    })?;
    world.record_observation("tool_profile.taper_half_angle_deg", format!("{actual:.4}"));
    if !actual.is_finite() || (actual - taper_deg).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "tool '{}' taper angle {actual:.4} deg does not match expected {taper_deg:.4} deg",
            rep.tool_name
        )));
    }
    Ok(())
}

fn then_added_tool_derived_upper_diameter_valid(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let tip_dia = args.var_num("tip_dia")?;
    let tool_id = world
        .tapered_cutters
        .added_tool
        .as_ref()
        .map(|t| t.id.0.clone())
        .ok_or_else(|| StepError::MissingState("p49.added_tool".to_string()))?;
    let rep = world
        .query_with_driver(|drv, env| drv.query_tool_profile(env, &tool_id, &[5.0]))?
        .map_err(|e| {
            StepError::Assertion(format!("query_tool_profile('{tool_id}') failed: {e}"))
        })?;
    world.record_observation(
        "tool_profile.upper_diameter_mm",
        format!("{:.4}", rep.upper_diameter_mm),
    );
    if !rep.upper_diameter_mm.is_finite() || rep.upper_diameter_mm <= tip_dia + 1e-4 {
        return Err(StepError::Assertion(format!(
            "derived upper cutting diameter {:.4} mm does not exceed tip diameter {tip_dia:.4} mm",
            rep.upper_diameter_mm
        )));
    }
    if rep.upper_diameter_mm > rep.shank_diameter_mm + 1e-4 {
        return Err(StepError::Assertion(format!(
            "derived upper cutting diameter {:.4} mm exceeds shank diameter {:.4} mm",
            rep.upper_diameter_mm, rep.shank_diameter_mm
        )));
    }
    Ok(())
}

fn when_attempt_add_invalid_tapered_ball(
    world: &mut BddWorld,
    fault: TaperedBallFault,
) -> Result<(), StepError> {
    let (tip_dia, taper_deg, flute_len, shank_dia, overall_len) = match fault {
        TaperedBallFault::ZeroTipDiameter => (0.0, 5.0, 15.0, 6.0, 50.0),
        TaperedBallFault::TaperAngleOutOfRange => (1.0, 50.0, 15.0, 6.0, 50.0),
        TaperedBallFault::TipWiderThanShank => (8.0, 5.0, 15.0, 6.0, 50.0),
    };
    let outcome =
        world.dispatch_tapered_cutters(TaperedCuttersRequest::AttemptInvalidTaperedBallTool {
            tip_diameter_mm: tip_dia,
            taper_angle_deg: taper_deg,
            flute_length_mm: flute_len,
            shank_diameter_mm: shank_dia,
            overall_length_mm: overall_len,
        })?;
    world.mark_driver_exercised();
    match outcome {
        TaperedCuttersOutcome::ToolRejected(rej) => {
            world.record_observation("tapered_ball_reject_rejected", rej.rejected.to_string());
            world.record_observation("tapered_ball_reject_msg", &rej.error_message);
            world.tapered_cutters.tool_reject = Some(rej);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected outcome for AttemptInvalidTaperedBallTool: {other:?}"
        ))),
    }
}

pub fn verify_tapered_ball_fault_rejected(
    rej: &P49ToolRejectOutcome,
    fault: TaperedBallFault,
) -> Result<(), StepError> {
    if !rej.rejected {
        return Err(StepError::Assertion(format!(
            "invalid tapered ball-nose cutter ({fault:?}) was unexpectedly accepted"
        )));
    }
    if !rej.tool_count_unchanged {
        return Err(StepError::Assertion(format!(
            "rejected tapered ball-nose cutter ({fault:?}) mutated project tool list"
        )));
    }
    let low = rej.error_message.to_ascii_lowercase();
    let matches_reason = match fault {
        TaperedBallFault::ZeroTipDiameter => {
            low.contains("diameter") || low.contains("tip") || low.contains("positive")
        }
        TaperedBallFault::TaperAngleOutOfRange => low.contains("angle") || low.contains("taper"),
        TaperedBallFault::TipWiderThanShank => {
            low.contains("shank") || low.contains("tip") || low.contains("dimension")
        }
    };
    if !matches_reason {
        return Err(StepError::Assertion(format!(
            "rejection error for {fault:?} did not mention the specific defect: '{}'",
            rej.error_message
        )));
    }
    Ok(())
}

fn then_tool_validation_rejects_fault(
    world: &mut BddWorld,
    fault: TaperedBallFault,
) -> Result<(), StepError> {
    let rej = world
        .tapered_cutters
        .tool_reject
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p49.tool_reject".to_string()))?;
    verify_tapered_ball_fault_rejected(rej, fault)
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// 2. Fusion 360 Tapered & Engraving Tool Library Import
// ════════════════════════════════════════════════════════════════════════════════════════════════

fn given_fusion_tapered_library(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let fusion_kind: FusionTaperedCutterKind = args.param("fusion_kind")?;
    let tip_dia = args.var_num("tip_dia")?;
    let half_angle = args.var_num("half_angle")?;

    let payload = match fusion_kind {
        FusionTaperedCutterKind::TaperedBallNose => serde_json::json!({
            "data": [{
                "type": "tapered mill",
                "unit": "millimeters",
                "description": "Fusion Tapered Ball Nose",
                "guid": "p49-fusion-tb-01",
                "geometry": {
                    "DC": tip_dia,
                    "RE": 0.5 * tip_dia,
                    "TA": half_angle,
                    "LCF": 15.0,
                    "OAL": 50.0,
                    "LB": 20.0,
                    "SFDM": 6.0,
                    "NOF": 2
                },
                "post-process": { "number": 11 }
            }]
        }),
        FusionTaperedCutterKind::EngravingVBit => serde_json::json!({
            "data": [{
                "type": "engraving",
                "unit": "millimeters",
                "description": "Fusion Engraving V-Bit",
                "guid": "p49-fusion-eng-01",
                "geometry": {
                    "DC": tip_dia,
                    "TA": half_angle,
                    "SIG": 0.0,
                    "LCF": 12.0,
                    "OAL": 40.0,
                    "LB": 18.0,
                    "SFDM": 3.175,
                    "NOF": 1
                },
                "post-process": { "number": 12 }
            }]
        }),
    };
    let bytes = serde_json::to_vec_pretty(&payload)
        .map_err(|e| StepError::Execution(format!("serialize Fusion 360 JSON: {e}")))?;
    world.tapered_cutters.fusion_json_bytes = Some(bytes);
    world.tapered_cutters.fusion_import_report = None;
    Ok(())
}

fn when_import_p49_fusion_library(world: &mut BddWorld) -> Result<(), StepError> {
    let bytes = world
        .tapered_cutters
        .fusion_json_bytes
        .clone()
        .ok_or_else(|| StepError::MissingState("p49.fusion_json_bytes".to_string()))?;
    let rep = world
        .driver
        .import_fusion_tools("json", &bytes, "p49_fusion_tapered")?
        .map_err(|e| StepError::Execution(format!("Fusion 360 import failed: {e}")))?;
    world.mark_driver_exercised();
    world.record_observation("fusion_imported_count", rep.imported_tool_count.to_string());
    if let Some(t) = rep.library.tools.first() {
        world.record_observation("fusion_imported_kind", t.geometry.kind_label());
        world.record_observation(
            "fusion_imported_tip_mm",
            format!("{:.4}", t.geometry.tip_diameter_mm()),
        );
    }
    world.tapered_cutters.fusion_import_report = Some(rep);
    Ok(())
}

#[cfg(test)]
pub fn verify_imported_tapered_kind(
    rep: &FusionImportReport,
    expected: ImportedTaperedKind,
) -> Result<(), StepError> {
    let tool =
        rep.library.tools.first().ok_or_else(|| {
            StepError::Assertion("Fusion 360 import produced zero tools".to_string())
        })?;
    let ok = match expected {
        ImportedTaperedKind::TaperedBallNose => {
            matches!(tool.geometry, CutterGeometry::TaperedBallEndmill { .. })
        }
        ImportedTaperedKind::ChamferMill => {
            matches!(tool.geometry, CutterGeometry::ChamferMill { .. })
        }
    };
    if !ok {
        return Err(StepError::Assertion(format!(
            "expected imported cutter kind {expected:?}, got {}",
            tool.geometry.kind_label()
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_imported_tip_diameter(
    rep: &FusionImportReport,
    expected_tip_mm: f64,
) -> Result<(), StepError> {
    let tool =
        rep.library.tools.first().ok_or_else(|| {
            StepError::Assertion("Fusion 360 import produced zero tools".to_string())
        })?;
    verify_tool_tip_diameter(tool, expected_tip_mm)
}

#[cfg(test)]
pub fn verify_imported_taper_half_angle(
    rep: &FusionImportReport,
    expected_half_angle_deg: f64,
) -> Result<(), StepError> {
    let tool =
        rep.library.tools.first().ok_or_else(|| {
            StepError::Assertion("Fusion 360 import produced zero tools".to_string())
        })?;
    let actual_half_deg = match tool.geometry {
        CutterGeometry::TaperedBallEndmill {
            taper_angle_deg, ..
        } => taper_angle_deg,
        CutterGeometry::ChamferMill {
            included_angle_deg, ..
        } => 0.5 * included_angle_deg,
        ref other => {
            return Err(StepError::Assertion(format!(
                "imported cutter '{}' ({}) has no taper half-angle",
                tool.name,
                other.kind_label()
            )));
        }
    };
    if !actual_half_deg.is_finite() || (actual_half_deg - expected_half_angle_deg).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "imported cutter taper half-angle {actual_half_deg:.4} deg does not match expected {expected_half_angle_deg:.4} deg"
        )));
    }
    Ok(())
}

fn then_imported_cutter_has_kind(
    world: &mut BddWorld,
    expected: ImportedTaperedKind,
) -> Result<(), StepError> {
    let tool = world
        .tapered_cutters
        .fusion_import_report
        .as_ref()
        .and_then(|r| r.library.tools.first())
        .cloned()
        .ok_or_else(|| StepError::MissingState("p49.fusion_import_report tool".to_string()))?;
    let prof = query_standalone_tool_profile(world, &tool, &[])?;
    world.record_observation("fusion_profile.kind", prof.cutter_kind.label());
    let expected_kind = match expected {
        ImportedTaperedKind::TaperedBallNose => CutterKind::TaperedBallEndmill,
        ImportedTaperedKind::ChamferMill => CutterKind::ChamferMill,
    };
    if prof.cutter_kind != expected_kind {
        return Err(StepError::Assertion(format!(
            "expected imported cutter kind {expected:?}, got {}",
            prof.cutter_kind.label()
        )));
    }
    Ok(())
}

fn then_imported_cutter_has_tip_diameter(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let tip_dia = args.var_num("tip_dia")?;
    let tool = world
        .tapered_cutters
        .fusion_import_report
        .as_ref()
        .and_then(|r| r.library.tools.first())
        .cloned()
        .ok_or_else(|| StepError::MissingState("p49.fusion_import_report tool".to_string()))?;
    let prof = query_standalone_tool_profile(world, &tool, &[])?;
    let actual = prof.tip_diameter_mm.unwrap_or(prof.cutting_diameter_mm);
    world.record_observation("fusion_profile.tip_diameter_mm", format!("{actual:.4}"));
    if !actual.is_finite() || (actual - tip_dia).abs() > 0.02 {
        return Err(StepError::Assertion(format!(
            "imported cutter '{}' tip diameter {actual:.4} mm does not match expected {tip_dia:.4} mm",
            prof.tool_name
        )));
    }
    Ok(())
}

fn then_imported_cutter_preserves_half_angle(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let half_angle = args.var_num("half_angle")?;
    let tool = world
        .tapered_cutters
        .fusion_import_report
        .as_ref()
        .and_then(|r| r.library.tools.first())
        .cloned()
        .ok_or_else(|| StepError::MissingState("p49.fusion_import_report tool".to_string()))?;
    let prof = query_standalone_tool_profile(world, &tool, &[])?;
    let actual = prof.taper_half_angle_deg.ok_or_else(|| {
        StepError::Assertion(format!(
            "imported cutter '{}' ({}) has no taper_half_angle_deg",
            prof.tool_name,
            prof.cutter_kind.label()
        ))
    })?;
    world.record_observation(
        "fusion_profile.taper_half_angle_deg",
        format!("{actual:.4}"),
    );
    if !actual.is_finite() || (actual - half_angle).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "imported cutter taper half-angle {actual:.4} deg does not match expected {half_angle:.4} deg"
        )));
    }
    Ok(())
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// 3. 3D Surface Finishing Steep-Wall Protection
// ════════════════════════════════════════════════════════════════════════════════════════════════

fn given_parallel_3d_tapered_ball_op(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let taper_deg = args.var_num("taper_deg")?;
    let tip_dia = 2.0_f64;
    let flute_len = 16.0_f64;
    let shank_dia = (tip_dia + 2.0 * flute_len * taper_deg.to_radians().tan()).clamp(6.0, 12.0);
    let tool = Tool {
        id: ToolId("p49_steep_wall_tapered_ball".to_string()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: format!("T1 Tapered Ball {taper_deg:.1}deg"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm: 24.0,
        geometry: CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm: tip_dia,
            taper_angle_deg: taper_deg,
            flute_length_mm: flute_len,
            overall_length_mm: 55.0,
            shank_diameter_mm: shank_dia,
            flutes: 2,
        },
        presets: Vec::new(),
    };
    let tool_id = tool.id.clone();

    let active_setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    project.ensure_tool_embedded(&tool);
    let setup_idx = active_setup_idx;
    let setup = project
        .setups
        .get_mut(setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    let op_id = format!("p49_par3d_{}", setup.operations.len() + 1);
    let mut op = Operation::new(
        &op_id,
        "Parallel 3D Tapered Ball",
        OperationKind::Parallel3D,
    );
    op.tool_id = Some(tool_id);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.strategy = Some(StrategyParams::Parallel3D(Parallel3DParams {
        stepover: ParamLength::from_mm(2.0),
        use_cusp_height: false,
        pass_angle_deg: 0.0,
        cut_direction: ParallelCutDirection::ZigZag,
        ..Parallel3DParams::default()
    }));
    setup.operations.push(op);
    let op_idx = setup.operations.len() - 1;
    drop(project);
    world.cursor.active_op_idx = Some(op_idx);
    world.cursor.tag_op(OpTag::PrimaryFinish, setup_idx, op_idx);
    world.tapered_cutters.steep_wall_taper_deg = Some(taper_deg);
    Ok(())
}

fn then_3d_finishing_produces_positive_passes(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_idx, o_idx) = world
        .cursor
        .op_tags
        .get(&OpTag::PrimaryFinish)
        .copied()
        .unwrap_or((world.active_setup_idx, 0));
    let summary = world
        .query_with_driver(|drv, env| drv.query_toolpath_summary(env, s_idx, Some(o_idx)))?
        .map_err(|e| {
            StepError::Assertion(format!("query Parallel3D toolpath summary failed: {e}"))
        })?;
    let op_sum = summary.operations.first().ok_or_else(|| {
        StepError::Assertion("toolpath summary returned 0 operations".to_string())
    })?;
    world.record_observation(
        "parallel_3d_cutting_distance_mm",
        format!("{:.3}", op_sum.cutting_distance_mm),
    );
    let cutting_moves = op_sum.cut_move_count + op_sum.finish_cut_move_count;
    if cutting_moves == 0 || op_sum.cutting_distance_mm <= 5.0 {
        return Err(StepError::Assertion(format!(
            "3D finishing produced insufficient cutting passes: {cutting_moves} moves, {:.3} mm",
            op_sum.cutting_distance_mm
        )));
    }
    Ok(())
}

fn then_no_tapered_ball_wall_gouge(world: &mut BddWorld) -> Result<(), StepError> {
    let (s_idx, o_idx) = world
        .cursor
        .op_tags
        .get(&OpTag::PrimaryFinish)
        .copied()
        .unwrap_or((world.active_setup_idx, 0));
    let (tool_id, boss_h) = {
        let project = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let features = world
            .cursor
            .model_features
            .as_ref()
            .ok_or_else(|| StepError::MissingState("model_features".to_string()))?;
        let deck_z = features
            .deck_z_mm
            .ok_or_else(|| StepError::MissingState("deck_z_mm".to_string()))?;
        let boss_top_z = features
            .boss_top_z_mm
            .ok_or_else(|| StepError::MissingState("boss_top_z_mm".to_string()))?;
        let tid = project.setups[s_idx].operations[o_idx]
            .tool_id
            .as_ref()
            .ok_or_else(|| StepError::MissingState("op.tool_id".to_string()))?
            .0
            .clone();
        (tid, (boss_top_z - deck_z).max(2.0))
    };

    let setup_insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, s_idx))?
        .map_err(|e| StepError::Assertion(format!("query_setup_inspection failed: {e}")))?;
    let tp_insp = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, s_idx, o_idx, true))?
        .map_err(|e| StepError::Assertion(format!("query_toolpath_inspection failed: {e}")))?;
    let probe_dz = (boss_h * 0.5).max(1.5);
    let tool_prof = world
        .query_with_driver(|drv, env| drv.query_tool_profile(env, &tool_id, &[probe_dz]))?
        .map_err(|e| StepError::Assertion(format!("query_tool_profile failed: {e}")))?;

    let cutting_moves = tp_insp.summary.cut_move_count + tp_insp.summary.finish_cut_move_count;
    if cutting_moves == 0 || tp_insp.summary.cutting_distance_mm <= 5.0 {
        return Err(StepError::Assertion(format!(
            "3D finishing toolpath produced insufficient cutting passes ({cutting_moves} moves, {:.3} mm)",
            tp_insp.summary.cutting_distance_mm
        )));
    }
    let model_top_wcs = setup_insp.model_aabb_max_wcs[2];
    let deck_z_wcs = model_top_wcs - boss_h;
    if tp_insp.cutting_bounds_min_wcs[2] < deck_z_wcs - 0.15 {
        return Err(StepError::Assertion(format!(
            "tapered ball-nose cutting pass gouged below deck Z: min_z={:.4} < deck={deck_z_wcs:.4} - 0.15",
            tp_insp.cutting_bounds_min_wcs[2]
        )));
    }
    if tp_insp.cutting_bounds_max_wcs[2] < model_top_wcs - 0.15 {
        return Err(StepError::Assertion(format!(
            "tapered ball-nose cutting pass did not climb over boss top: max_z={:.4} < top={model_top_wcs:.4} - 0.15",
            tp_insp.cutting_bounds_max_wcs[2]
        )));
    }
    let tip_d = tool_prof
        .tip_diameter_mm
        .unwrap_or(tool_prof.cutting_diameter_mm);
    let probe = tool_prof.probes.first().ok_or_else(|| {
        StepError::Assertion("tool profile probe missing for tapered ball-nose".to_string())
    })?;
    if tool_prof.cutter_kind != CutterKind::TaperedBallEndmill
        || probe.zone != CutterProfileZone::Taper
        || probe.diameter_mm <= tip_d
    {
        return Err(StepError::Assertion(format!(
            "tapered ball-nose profile caliper at dZ={probe_dz:.2} mm unexpected: kind={:?}, zone={:?}, dia={:.4} vs tip={tip_d:.4}",
            tool_prof.cutter_kind, probe.zone, probe.diameter_mm
        )));
    }
    world.record_observation(
        "tapered_ball_min_cut_z_wcs",
        format!("{:.4}", tp_insp.cutting_bounds_min_wcs[2]),
    );
    world.record_observation(
        "tapered_ball_probe_dia_mm",
        format!("{:.4}", probe.diameter_mm),
    );
    Ok(())
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// 4. Built-in Makera Carvera Preferred Tool Catalog
// ════════════════════════════════════════════════════════════════════════════════════════════════

fn given_builtin_carvera_machine_profile(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
    let mut project = world.edit_contextual_project();
    project.machine_id = Some(CARVERA_MACHINE_ID.to_string());
    drop(project);
    world.tapered_cutters.active_machine_id = Some(CARVERA_MACHINE_ID.to_string());
    world.tapered_cutters.preferred_tools = None;
    Ok(())
}

fn when_inspect_preferred_tools_for_machine(world: &mut BddWorld) -> Result<(), StepError> {
    let machine_id = world
        .tapered_cutters
        .active_machine_id
        .clone()
        .unwrap_or_else(|| CARVERA_MACHINE_ID.to_string());
    world.ensure_contextual_project();
    let outcome =
        world.dispatch_tapered_cutters(TaperedCuttersRequest::InspectMachinePreferredTools {
            machine_id,
        })?;
    world.mark_driver_exercised();
    match outcome {
        TaperedCuttersOutcome::PreferredTools(tools) => {
            world.record_observation("preferred_tool_count", tools.len().to_string());
            world.tapered_cutters.preferred_tools = Some(tools);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected outcome for InspectMachinePreferredTools: {other:?}"
        ))),
    }
}

#[cfg(test)]
pub fn verify_preferred_catalog_has_20deg_engraving_bit(tools: &[Tool]) -> Result<(), StepError> {
    let found = tools.iter().any(|t| {
        matches!(
            t.geometry,
            CutterGeometry::ChamferMill {
                included_angle_deg,
                tip_diameter_mm,
                ..
            } if (included_angle_deg - 20.0).abs() <= 0.1 && (tip_diameter_mm - 0.1).abs() <= 0.01
        )
    });
    if !found {
        return Err(StepError::Assertion(
            "preferred tool catalog does not include a 20 degree engraving bit with 0.1 mm tip diameter".to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_preferred_catalog_has_5deg_tapered_ball(tools: &[Tool]) -> Result<(), StepError> {
    let found = tools.iter().any(|t| {
        matches!(
            t.geometry,
            CutterGeometry::TaperedBallEndmill {
                taper_angle_deg,
                ..
            } if (taper_angle_deg - 5.0).abs() <= 0.1
        )
    });
    if !found {
        return Err(StepError::Assertion(
            "preferred tool catalog does not include a 5 degree tapered ball-nose cutter"
                .to_string(),
        ));
    }
    Ok(())
}

fn then_preferred_includes_carvera_v20_bit(world: &mut BddWorld) -> Result<(), StepError> {
    let tools = world
        .tapered_cutters
        .preferred_tools
        .clone()
        .ok_or_else(|| StepError::MissingState("p49.preferred_tools".to_string()))?;
    let candidate = tools.iter().find(|t| {
        matches!(
            t.geometry,
            CutterGeometry::ChamferMill {
                included_angle_deg,
                tip_diameter_mm,
                ..
            } if (included_angle_deg - 20.0).abs() <= 0.1 && (tip_diameter_mm - 0.1).abs() <= 0.01
        )
    });
    let tool = candidate.ok_or_else(|| {
        StepError::Assertion(
            "preferred tool catalog does not include a 20 degree engraving bit with 0.1 mm tip diameter".to_string(),
        )
    })?;
    let prof = query_standalone_tool_profile(world, tool, &[])?;
    world.record_observation(
        "carvera_v20_included_deg",
        format!("{:?}", prof.included_angle_deg),
    );
    if prof.cutter_kind != CutterKind::ChamferMill
        || prof
            .included_angle_deg
            .is_none_or(|a| (a - 20.0).abs() > 0.1)
        || prof.tip_diameter_mm.is_none_or(|d| (d - 0.1).abs() > 0.01)
    {
        return Err(StepError::Assertion(format!(
            "Carvera 20-deg engraving bit profile mismatch: kind={:?}, inc={:?}, tip={:?}",
            prof.cutter_kind, prof.included_angle_deg, prof.tip_diameter_mm
        )));
    }
    Ok(())
}

fn then_preferred_includes_carvera_tapered_ball(world: &mut BddWorld) -> Result<(), StepError> {
    let tools = world
        .tapered_cutters
        .preferred_tools
        .clone()
        .ok_or_else(|| StepError::MissingState("p49.preferred_tools".to_string()))?;
    let candidate = tools.iter().find(|t| {
        matches!(
            t.geometry,
            CutterGeometry::TaperedBallEndmill {
                taper_angle_deg,
                ..
            } if (taper_angle_deg - 5.0).abs() <= 0.1
        )
    });
    let tool = candidate.ok_or_else(|| {
        StepError::Assertion(
            "preferred tool catalog does not include a 5 degree tapered ball-nose cutter"
                .to_string(),
        )
    })?;
    let prof = query_standalone_tool_profile(world, tool, &[])?;
    world.record_observation(
        "carvera_tapered_ball_deg",
        format!("{:?}", prof.taper_half_angle_deg),
    );
    if prof.cutter_kind != CutterKind::TaperedBallEndmill
        || prof
            .taper_half_angle_deg
            .is_none_or(|a| (a - 5.0).abs() > 0.1)
    {
        return Err(StepError::Assertion(format!(
            "Carvera 5-deg tapered ball profile mismatch: kind={:?}, taper={:?}",
            prof.cutter_kind, prof.taper_half_angle_deg
        )));
    }
    Ok(())
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// 5. CPU/GPU Tapered Cutter Groove-Width Stock Simulation
// ════════════════════════════════════════════════════════════════════════════════════════════════

fn given_single_slot_tapered_engraving_pass(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let cutter: TaperedGrooveCutter = args.param("cutter")?;
    let cut_depth = args.var_num("cut_depth")?;
    let tool = build_groove_metrology_tool(cutter);
    let tool_id = tool.id.clone();

    let stock_w = 20.0_f64;
    let stock_h = 12.0_f64;
    let stock_z = 6.0_f64;
    let y_center = 0.5 * stock_h;
    let x_mid = 0.5 * stock_w;

    let setup_idx = world.active_setup_idx;
    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&tool);

        let setup_id = project.setups[setup_idx].id.clone();
        let line_poly = open_polyline(&[
            DVec2::new(3.0, y_center),
            DVec2::new(stock_w - 3.0, y_center),
        ]);
        let mut sketch = SketchLayer::new("p49_groove_slot_sk", "Groove Slot Sketch", &setup_id);
        sketch.anchor = SketchAnchor::SetupXy {
            setup_id: setup_id.clone(),
            plane_ref: SketchPlaneRef::StockTop,
            z_offset: ParamLength::from_mm(0.0),
        };
        sketch.entities.push(SketchEntityEntry {
            id: "p49_groove_line".to_string(),
            name: "Slot Centerline".to_string(),
            is_construction: false,
            sub_layer: None,
            entity: SketchEntity::new_polyline(line_poly),
        });
        sketch.rebuild_regions(None);
        project.sketches.push(sketch);

        let setup = &mut project.setups[setup_idx];
        setup.stock = fixed_box_stock(stock_w, stock_h, stock_z, 0.0);
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_FRONT_LEFT,
        };

        let mut op = Operation::new(
            "p49_groove_trace",
            "Single-Slot Tapered Pass",
            OperationKind::ChamferTrace,
        );
        op.tool_id = Some(tool_id);
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cut_depth);
        op.selections.push(GeometrySelectionItem::SketchEntity {
            sketch_id: "p49_groove_slot_sk".to_string(),
            entity_id: "p49_groove_line".to_string(),
            reverse: false,
            side_flip: false,
        });
        op.strategy = Some(StrategyParams::ChamferTrace(ChamferTraceParams {
            mode: ChamferTraceMode::CurveTrace,
            trace_axial_offset: ParamLength::from_mm(0.0),
            ..ChamferTraceParams::default()
        }));
        setup.operations.push(op);
    }

    let mut probe_ys = Vec::new();
    let half_span = 1.4_f64;
    let step = 0.04_f64;
    let count = ((2.0 * half_span) / step).round() as usize;
    for i in 0..=count {
        let y = (y_center - half_span) + (i as f64) * step;
        probe_ys.push(y);
    }

    world.cursor.sim_plan.preferred_resolution = Some(SimResolution::Fine);
    world.cursor.sim_plan.post_sim_observer =
        crate::context::PostSimObserver::TaperedGrooveMetrology;
    world.tapered_cutters.groove_cutter = Some(cutter);
    world.tapered_cutters.groove_cut_depth_mm = Some(cut_depth);
    world.tapered_cutters.groove_stock_top_z_mm = Some(0.0);
    world.tapered_cutters.groove_slot_x_mid_mm = Some(x_mid);
    world.tapered_cutters.groove_slot_y_center_mm = Some(y_center);
    world.tapered_cutters.groove_probe_ys_mm = probe_ys;
    world.tapered_cutters.groove_cpu_sim = None;
    world.tapered_cutters.groove_gpu_sim = None;
    world.tapered_cutters.groove_cpu_measured_width_mm = None;
    world.tapered_cutters.groove_gpu_measured_width_mm = None;
    Ok(())
}

/// Measures carved groove top width (`mm`) from vertical `-Z` ray probes across Y.
#[cfg(test)]
pub fn measure_groove_top_width_from_probes(
    probes: &[crate::driver::DriverRayProbeResult],
    probe_ys: &[f64],
    stock_top_z_mm: f64,
) -> Result<f64, StepError> {
    if probes.len() != probe_ys.len() || probes.len() < 3 {
        return Err(StepError::Assertion(format!(
            "groove ray probe count mismatch: {} probes vs {} Y coordinates",
            probes.len(),
            probe_ys.len()
        )));
    }
    let is_cut: Vec<bool> = probes
        .iter()
        .map(|p| {
            if !p.hit || p.spans.is_empty() {
                true
            } else {
                let top_z = p
                    .spans
                    .iter()
                    .map(|s| s.entry_wcs[2].max(s.exit_wcs[2]))
                    .fold(f64::NEG_INFINITY, f64::max);
                top_z < stock_top_z_mm - 0.03
            }
        })
        .collect();

    let first_cut = is_cut.iter().position(|&c| c).ok_or_else(|| {
        StepError::Assertion("no carved groove detected across Y ray probes".to_string())
    })?;
    let last_cut = is_cut.iter().rposition(|&c| c).ok_or_else(|| {
        StepError::Assertion("no carved groove detected across Y ray probes".to_string())
    })?;

    let left_edge = if first_cut > 0 {
        0.5 * (probe_ys[first_cut - 1] + probe_ys[first_cut])
    } else {
        probe_ys[first_cut]
    };
    let right_edge = if last_cut + 1 < probe_ys.len() {
        0.5 * (probe_ys[last_cut] + probe_ys[last_cut + 1])
    } else {
        probe_ys[last_cut]
    };
    Ok((right_edge - left_edge).max(0.0))
}

#[cfg(test)]
pub fn verify_groove_width_matches_theory(
    sim: &DriverSimResult,
    probe_ys: &[f64],
    stock_top_z_mm: f64,
    cutter: TaperedGrooveCutter,
    cut_depth_mm: f64,
    tol_mm: f64,
) -> Result<(f64, f64), StepError> {
    let measured = measure_groove_top_width_from_probes(&sim.ray_probes, probe_ys, stock_top_z_mm)?;
    let expected = theoretical_groove_top_width_mm(cutter, cut_depth_mm);
    if !measured.is_finite() || (measured - expected).abs() > tol_mm {
        return Err(StepError::Assertion(format!(
            "simulated groove top width {measured:.3} mm for {cutter:?} at depth {cut_depth_mm:.3} mm disagrees with theoretical {expected:.3} mm (tol {tol_mm:.3} mm)"
        )));
    }
    Ok((measured, expected))
}

pub(crate) fn probe_groove_top_width_via_driver(world: &mut BddWorld) -> Result<f64, StepError> {
    let x_mid = world
        .tapered_cutters
        .groove_slot_x_mid_mm
        .ok_or_else(|| StepError::MissingState("p49.groove_slot_x_mid_mm".into()))?;
    let y_center = world
        .tapered_cutters
        .groove_slot_y_center_mm
        .ok_or_else(|| StepError::MissingState("p49.groove_slot_y_center_mm".into()))?;
    let z_ref = world.tapered_cutters.groove_stock_top_z_mm.unwrap_or(0.0);
    let setup_idx = world.active_setup_idx;
    let rep = world
        .query_with_driver(|drv, env| {
            drv.probe_simulated_stock(
                env,
                setup_idx,
                crate::driver::measurement_queries_types::StockCaliperProbe::GrooveSection {
                    start_xy_wcs: [x_mid, y_center - 1.4],
                    end_xy_wcs: [x_mid, y_center + 1.4],
                    z_ref_wcs: z_ref,
                },
            )
        })?
        .map_err(|e| StepError::Assertion(format!("groove cross-section caliper failed: {e}")))?;
    let crate::driver::measurement_queries_types::StockCaliperReport::GrooveSection(g) = rep else {
        return Err(StepError::Assertion(
            "expected StockCaliperReport::GrooveSection".into(),
        ));
    };
    Ok(g.top_width_mm)
}

fn then_simulated_groove_width_matches_theoretical(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let cutter: TaperedGrooveCutter = args.param("cutter")?;
    let cut_depth = args.var_num("cut_depth")?;
    let cpu_w = world
        .tapered_cutters
        .groove_cpu_measured_width_mm
        .ok_or_else(|| StepError::MissingState("p49.groove_cpu_measured_width_mm".to_string()))?;
    let gpu_w = match world.tapered_cutters.groove_gpu_measured_width_mm {
        Some(w) => w,
        None => probe_groove_top_width_via_driver(world)?,
    };

    let expected_w = theoretical_groove_top_width_mm(cutter, cut_depth);
    let tol_mm = 0.24;
    for (label, measured) in [("CPU", cpu_w), ("GPU", gpu_w)] {
        if !measured.is_finite() || (measured - expected_w).abs() > tol_mm {
            return Err(StepError::Assertion(format!(
                "{label} simulated groove top width {measured:.3} mm for {cutter:?} at depth {cut_depth:.3} mm disagrees with theoretical {expected_w:.3} mm (tol {tol_mm:.3} mm)"
            )));
        }
    }

    world.record_observation("groove_theoretical_width_mm", format!("{expected_w:.4}"));
    world.record_observation("groove_cpu_width_mm", format!("{cpu_w:.4}"));
    world.record_observation("groove_gpu_width_mm", format!("{gpu_w:.4}"));
    Ok(())
}

pub fn verify_gpu_vs_cpu_volume_parity(
    cpu: &DriverSimResult,
    gpu: &DriverSimResult,
    label: &str,
) -> Result<f64, StepError> {
    if cpu.removed_volume_mm3 <= 0.0 || gpu.removed_volume_mm3 <= 0.0 {
        return Err(StepError::Assertion(format!(
            "{label}: expected positive material removal (cpu={:.3} mm3, gpu={:.3} mm3)",
            cpu.removed_volume_mm3, gpu.removed_volume_mm3
        )));
    }
    let denom = cpu.initial_stock_volume_mm3.max(1.0);
    let rel_rem_diff =
        (cpu.remaining_stock_volume_mm3 - gpu.remaining_stock_volume_mm3).abs() / denom;
    let removed_diff = (cpu.removed_volume_mm3 - gpu.removed_volume_mm3).abs();
    let rel_removed_diff = removed_diff / cpu.removed_volume_mm3.max(1.0);
    if rel_rem_diff > 0.02 || rel_removed_diff > 0.12 {
        return Err(StepError::Assertion(format!(
            "{label}: GPU vs CPU stock volume mismatch: cpu_rem={:.2} mm3, gpu_rem={:.2} mm3 (rel={:.4}), cpu_removed={:.2} mm3, gpu_removed={:.2} mm3 (rel={:.4})",
            cpu.remaining_stock_volume_mm3,
            gpu.remaining_stock_volume_mm3,
            rel_rem_diff,
            cpu.removed_volume_mm3,
            gpu.removed_volume_mm3,
            rel_removed_diff,
        )));
    }
    Ok(rel_rem_diff)
}

fn then_gpu_sim_matches_cpu_volume_parity(
    world: &mut BddWorld,
    sim_mode: TaperedSimMode,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let gpu_m = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| {
            StepError::Assertion(format!("GPU sim query_simulation_metrics failed: {e}"))
        })?;
    let cpu = world
        .tapered_cutters
        .groove_cpu_sim
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p49.groove_cpu_sim".to_string()))?;
    let mut gpu = world
        .tapered_cutters
        .groove_gpu_sim
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p49.groove_gpu_sim".to_string()))?
        .clone_summary();
    gpu.initial_stock_volume_mm3 = gpu_m.initial_stock_volume_mm3;
    gpu.remaining_stock_volume_mm3 = gpu_m.remaining_stock_volume_mm3;
    gpu.removed_volume_mm3 = gpu_m.removed_volume_mm3;
    let label = match sim_mode {
        TaperedSimMode::TopDown25d => "top-down-25d",
        TaperedSimMode::Volumetric3d => "volumetric-3d",
    };
    let rel_diff = verify_gpu_vs_cpu_volume_parity(cpu, &gpu, label)?;
    world.record_observation("gpu_cpu_rel_volume_diff", format!("{rel_diff:.6}"));
    Ok(())
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// 6. Standalone G-Code Backplot Tapered-Ball Header Preservation
// ════════════════════════════════════════════════════════════════════════════════════════════════

fn given_standalone_tapered_ball_gcode(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let tip_dia = args.var_num("tip_dia")?;
    let taper_deg = args.var_num("taper_deg")?;
    let gcode = format!(
        "(Generated by ChipCutter)\n\
         (T1  D={tip_dia:.4}mm  TIP={tip_dia:.4}mm  TAPER={taper_deg:.4}deg  LOC=15.0mm  SHANK=3.175mm  STICKOUT=22.0mm  Tapered Ball Endmill)\n\
         G90 G21 G17\n\
         T1 M6\n\
         S12000 M3\n\
         G0 Z10.000\n\
         G0 X0.000 Y0.000\n\
         G0 Z2.000\n\
         G1 Z-1.000 F200\n\
         G1 X24.000 Y0.000 F600\n\
         G1 X24.000 Y10.000 F600\n\
         G0 Z10.000\n\
         M5\n\
         M30\n"
    );
    world.tapered_cutters.backplot_gcode_text = Some(gcode);
    world.tapered_cutters.backplot_obs = None;
    Ok(())
}

fn when_run_p49_standalone_backplot(world: &mut BddWorld) -> Result<(), StepError> {
    let gcode = world
        .tapered_cutters
        .backplot_gcode_text
        .clone()
        .ok_or_else(|| StepError::MissingState("p49.backplot_gcode_text".to_string()))?;
    let overrides = BTreeMap::new();
    let obs = world
        .driver
        .run_standalone_backplot(&DriverBackplotRequest {
            label: "p49_tapered_ball_header.nc",
            gcode_text: &gcode,
            tool_overrides: &overrides,
            cli_tool_specs: &[],
            tool_library: None,
            stock: chip_project::BackplotStockSpec::BoxCentered {
                size_mm: DVec3::new(36.0, 22.0, 8.0),
                z_top_mm: 0.0,
            },
            machine_id: None,
            target_stl_bytes: None,
            engine: SimEngineKind::TriDexel,
            backend_choice: SimComputeBackendChoice::Cpu,
            resolution: SimResolution::Standard,
        })?;
    world.mark_driver_exercised();
    if let Some(d) = obs.resolved_tool_details.get(&1) {
        world.record_observation("backplot_t1_kind", &d.kind);
        world.record_observation("backplot_t1_tip_mm", format!("{:?}", d.tip_diameter_mm));
        world.record_observation("backplot_t1_taper_deg", format!("{:?}", d.taper_angle_deg));
    }
    world.record_observation(
        "backplot_critical_errors",
        obs.critical_error_count.to_string(),
    );
    world.tapered_cutters.backplot_obs = Some(obs);
    Ok(())
}

pub fn verify_backplot_resolved_tapered_ball_tip(
    obs: &BackplotRunObservation,
    expected_tip_mm: f64,
) -> Result<(), StepError> {
    let detail = obs.resolved_tool_details.get(&1).ok_or_else(|| {
        StepError::Assertion("standalone backplot did not resolve T1 tool details".to_string())
    })?;
    if !detail.kind.to_ascii_lowercase().contains("tapered ball") {
        return Err(StepError::Assertion(format!(
            "expected T1 to resolve as Tapered Ball Endmill, got '{}'",
            detail.kind
        )));
    }
    let tip = detail.tip_diameter_mm.unwrap_or(detail.diameter_mm);
    if !tip.is_finite() || (tip - expected_tip_mm).abs() > 0.02 {
        return Err(StepError::Assertion(format!(
            "resolved backplot T1 tip diameter {tip:.4} mm does not match expected {expected_tip_mm:.4} mm"
        )));
    }
    Ok(())
}

pub fn verify_backplot_resolved_taper_angle(
    obs: &BackplotRunObservation,
    expected_deg: f64,
) -> Result<(), StepError> {
    let detail = obs.resolved_tool_details.get(&1).ok_or_else(|| {
        StepError::Assertion("standalone backplot did not resolve T1 tool details".to_string())
    })?;
    let taper = detail.taper_angle_deg.ok_or_else(|| {
        StepError::Assertion(format!(
            "resolved backplot T1 ('{}') did not preserve taper_angle_deg",
            detail.kind
        ))
    })?;
    if !taper.is_finite() || (taper - expected_deg).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "resolved backplot T1 taper angle {taper:.4} deg does not match expected {expected_deg:.4} deg"
        )));
    }
    Ok(())
}

pub fn verify_backplot_zero_critical_errors(obs: &BackplotRunObservation) -> Result<(), StepError> {
    if obs.critical_error_count > 0 || !obs.passed {
        return Err(StepError::Assertion(format!(
            "standalone backplot reported {} critical error(s) (passed={})",
            obs.critical_error_count, obs.passed
        )));
    }
    Ok(())
}

fn then_backplot_cutter_is_tapered_ball_with_tip(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let tip_dia = args.var_num("tip_dia")?;
    let obs = world
        .tapered_cutters
        .backplot_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p49.backplot_obs".to_string()))?;
    verify_backplot_resolved_tapered_ball_tip(obs, tip_dia)
}

fn then_backplot_cutter_has_taper_angle(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let taper_deg = args.var_num("taper_deg")?;
    let obs = world
        .tapered_cutters
        .backplot_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p49.backplot_obs".to_string()))?;
    verify_backplot_resolved_taper_angle(obs, taper_deg)
}

fn then_backplot_reports_zero_critical_errors(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .tapered_cutters
        .backplot_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p49.backplot_obs".to_string()))?;
    verify_backplot_zero_critical_errors(obs)
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// 7. 4th-Axis Rotary CPU/GPU Tapered Ball-Nose Stock Simulation
// ════════════════════════════════════════════════════════════════════════════════════════════════

fn given_4th_axis_rotary_cylindrical_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = add_contextual_setup(
        world,
        ContextSetupKind::FourAxisRotary,
        ContextStockPreset::Cylindrical,
        Some(SetupTag::CylindricalStock),
    )?;
    let features = world.cursor.model_features.clone();
    let (shaft_len, outer_r) = features.as_ref().map_or((50.0, 14.0), |f| {
        let len = (f.max_mm.x - f.min_mm.x).max(30.0);
        let r = f.outer_radius_mm.unwrap_or(14.0);
        (len, r)
    });
    let stock_dia = (2.0 * (outer_r + 1.5)).ceil();
    let mut setup = active_setup_mut(world)?;
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.wcs.orientation = WcsOrientationMode::ModelOrientation {
        flip_z: false,
        flip_x: false,
        clock_90: 0,
        extra_z_rot_deg: 0.0,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_dia),
        length: ParamLength::from_mm(shaft_len),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.mode = RotaryDriveMode::TwoLinearPlusRotary;
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(12.0);
    drop(setup);
    world.set_active_setup(setup_idx);
    Ok(())
}

fn given_rotary_finishing_tapered_ball_op(world: &mut BddWorld) -> Result<(), StepError> {
    let tool = build_groove_metrology_tool(TaperedGrooveCutter::TaperedBallNose);
    let tool_id = tool.id.clone();
    let active_setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    project.ensure_tool_embedded(&tool);
    let setup_idx = active_setup_idx;
    let setup = &mut project.setups[setup_idx];
    let mut op = Operation::new(
        "p49_rotary_tapered_ball",
        "Rotary Finishing Tapered Ball",
        OperationKind::Rotary2Linear,
    );
    op.tool_id = Some(tool_id);
    op.strategy = Some(StrategyParams::Rotary2Linear(
        chip_cam::Rotary2LinearParams {
            pattern: RotaryPatternMode::ContinuousSpiral,
            cut_direction: RotaryCutDirection::Climb,
            stepover: ParamLength::from_mm(2.0),
            use_cusp_height: false,
            angular_sample_deg: 10.0,
            ..chip_cam::Rotary2LinearParams::default()
        },
    ));
    setup.operations.push(op);
    let new_op_idx = setup.operations.len() - 1;
    drop(project);
    world.cursor.active_op_idx = Some(new_op_idx);
    world.cursor.sim_plan.post_sim_observer = crate::context::PostSimObserver::TaperedRotaryParity;
    world.tapered_cutters.rotary_cpu_sim = None;
    world.tapered_cutters.rotary_gpu_sim = None;
    Ok(())
}

pub(crate) fn record_sim_observation(
    world: &mut BddWorld,
    observer: crate::context::PostSimObserver,
    summary: &DriverSimResult,
    is_baseline: bool,
) -> Result<(), StepError> {
    match observer {
        crate::context::PostSimObserver::None => Ok(()),
        crate::context::PostSimObserver::TaperedGrooveMetrology => {
            let measured = probe_groove_top_width_via_driver(world)?;
            if !is_baseline && summary.backend_is_gpu {
                world.tapered_cutters.groove_gpu_sim = Some(summary.clone_summary());
                world.tapered_cutters.groove_gpu_measured_width_mm = Some(measured);
            } else {
                world.tapered_cutters.groove_cpu_sim = Some(summary.clone_summary());
                world.tapered_cutters.groove_cpu_measured_width_mm = Some(measured);
            }
            Ok(())
        }
        crate::context::PostSimObserver::TaperedRotaryParity => {
            if !is_baseline && summary.backend_is_gpu {
                world.tapered_cutters.rotary_gpu_sim = Some(summary.clone_summary());
            } else {
                world.tapered_cutters.rotary_cpu_sim = Some(summary.clone_summary());
            }
            Ok(())
        }
    }
}

pub fn verify_rotary_positive_removal_zero_critical(
    cpu: &DriverSimResult,
    gpu: &DriverSimResult,
) -> Result<(), StepError> {
    if cpu.removed_volume_mm3 <= 0.0 || gpu.removed_volume_mm3 <= 0.0 {
        return Err(StepError::Assertion(format!(
            "rotary stock simulation removed non-positive volume (cpu={:.3} mm3, gpu={:.3} mm3)",
            cpu.removed_volume_mm3, gpu.removed_volume_mm3
        )));
    }
    if cpu.critical_error_count > 0 || gpu.critical_error_count > 0 {
        return Err(StepError::Assertion(format!(
            "rotary stock simulation reported critical errors (cpu={}, gpu={})",
            cpu.critical_error_count, gpu.critical_error_count
        )));
    }
    Ok(())
}

fn then_rotary_sim_positive_removal_zero_critical(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let gpu_m = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| {
            StepError::Assertion(format!("rotary query_simulation_metrics failed: {e}"))
        })?;
    let cpu = world
        .tapered_cutters
        .rotary_cpu_sim
        .clone()
        .ok_or_else(|| StepError::MissingState("p49.rotary_cpu_sim".to_string()))?;
    let mut gpu = world
        .tapered_cutters
        .rotary_gpu_sim
        .clone()
        .ok_or_else(|| StepError::MissingState("p49.rotary_gpu_sim".to_string()))?;
    gpu.removed_volume_mm3 = gpu_m.removed_volume_mm3;
    gpu.remaining_stock_volume_mm3 = gpu_m.remaining_stock_volume_mm3;
    gpu.critical_error_count = gpu_m.critical_error_count;
    world.record_observation(
        "rotary_cpu_removed_mm3",
        format!("{:.3}", cpu.removed_volume_mm3),
    );
    world.record_observation(
        "rotary_gpu_removed_mm3",
        format!("{:.3}", gpu.removed_volume_mm3),
    );
    verify_rotary_positive_removal_zero_critical(&cpu, &gpu)
}

fn then_gpu_rotary_matches_cpu_volume_parity(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let gpu_m = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| {
            StepError::Assertion(format!("rotary query_simulation_metrics failed: {e}"))
        })?;
    let cpu = world
        .tapered_cutters
        .rotary_cpu_sim
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p49.rotary_cpu_sim".to_string()))?;
    let mut gpu = world
        .tapered_cutters
        .rotary_gpu_sim
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p49.rotary_gpu_sim".to_string()))?
        .clone_summary();
    gpu.initial_stock_volume_mm3 = gpu_m.initial_stock_volume_mm3;
    gpu.remaining_stock_volume_mm3 = gpu_m.remaining_stock_volume_mm3;
    gpu.removed_volume_mm3 = gpu_m.removed_volume_mm3;
    let rel_diff = verify_gpu_vs_cpu_volume_parity(cpu, &gpu, "rotary-cylindrical")?;
    world.record_observation("rotary_gpu_cpu_rel_volume_diff", format!("{rel_diff:.6}"));
    Ok(())
}

#[cfg(test)]
pub fn verify_tapered_ball_no_boss_wall_gouge(
    tp: &chip_cam::GeneratedToolpath,
    tool: &Tool,
    boss_min_xy: DVec2,
    boss_max_xy: DVec2,
    deck_z_mm: f64,
    boss_top_z_mm: f64,
    tol_mm: f64,
) -> Result<f64, StepError> {
    if tp.stats.cutting_distance_mm <= 0.0 {
        return Err(StepError::Assertion(format!(
            "3D finishing toolpath produced no positive cutting passes (cutting_dist={:.3} mm)",
            tp.stats.cutting_distance_mm
        )));
    }
    let max_gouge = crate::driver::tapered_cutters_types::compute_tapered_boss_wall_max_gouge_mm(
        tp,
        tool,
        boss_min_xy,
        boss_max_xy,
        deck_z_mm,
        boss_top_z_mm,
    );
    if !max_gouge.is_finite() || max_gouge > tol_mm {
        return Err(StepError::Assertion(format!(
            "tapered ball-nose cutting pass gouged vertical boss walls by {max_gouge:.4} mm (tolerance {tol_mm:.3} mm)"
        )));
    }
    Ok(max_gouge)
}

#[cfg(test)]
mod tests {
    use chip_cam::{GeneratedToolpath, SegmentMotion3D};

    use super::*;

    pub fn verify_3d_finishing_has_positive_passes(
        tp: &GeneratedToolpath,
    ) -> Result<(), StepError> {
        let cutting_segs = tp
            .segments_wcs
            .iter()
            .filter(|s| !matches!(s.motion, SegmentMotion3D::Rapid))
            .count();
        if cutting_segs == 0 || tp.stats.cutting_distance_mm <= 0.0 {
            return Err(StepError::Assertion(format!(
                "3D finishing toolpath produced no positive cutting passes (cutting_segs={cutting_segs}, cutting_dist={:.3} mm)",
                tp.stats.cutting_distance_mm
            )));
        }
        Ok(())
    }
}
