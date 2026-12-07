//! Rule 3 BDD steps for Tool Library feeds/speeds kinematics, radial chip thinning,
//! Fusion 360 `.tools`/`.json` import & path-traversal security, and cutter geometry/compatibility
//! validation (`tool_library_and_fusion_import.feature`, `tool_and_cutter_validation.feature`).

use chip_cad::{CadKernel, MonstertruckKernel, SurfaceKind};
use chip_cam::{
    BoxAnchor27, GeometrySelectionItem, Operation, OperationKind, Setup, WcsOriginMode,
    WorkOffsetSlot,
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DisplayUnit, METERS_PER_FOOT, MM_PER_INCH};
use chip_project::{
    DiagnosticSeverity, ModelEntry, ProjectDocument, ProjectValidationReport, compute_sha256_hex,
};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{
    ChipThinningHint, CoolantMode, CutterGeometry, CuttingPreset, FusionImportError,
    FusionImportReport, chipload_from_feed, feed_from_chipload, rpm_from_surface_speed,
    surface_speed_from_rpm,
};

use crate::{
    driver::DriverFeedsCalcRequest,
    registry::{StepError, StepRegistry},
    steps::{
        cad::build_parametric_plate_step,
        common::{build_stored_zip_bytes, flat_endmill, rect_ccw_centered, twist_drill},
    },
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // File 1: tool_library_and_fusion_import.feature
    reg.given(
        "a cutting tool preset with a generated cutter diameter, flute count, surface speed, and target chipload",
        given_cutting_tool_preset_params,
    );
    reg.when(
        "I update the preset surface speed, spindle speed, chipload, feedrate, and radial stepover below half the cutter diameter",
        when_update_feeds_and_speeds,
    );
    reg.then(
        "the coupled spindle speed, surface speed, feedrate, and chipload obey exact cutting kinematics",
        then_feeds_and_speeds_obey_kinematics,
    );
    reg.then(
        "radial chip thinning reports the thinned chip ratio and a higher compensated feedrate within safe limits",
        then_radial_chip_thinning_accurate,
    );
    reg.given(
        "a Fusion 360 tool library archive containing supported metric and inch cutters with presets alongside an unsupported tool type",
        given_fusion_archive_supported_and_unsupported,
    );
    reg.when(
        "I import the Fusion 360 tool library",
        when_import_fusion_library,
    );
    reg.then(
        "every supported cutter and cutting preset is converted accurately to canonical millimeter dimensions",
        then_fusion_cutters_and_presets_converted,
    );
    reg.then(
        "the import report includes a warning for the unsupported tool type without failing the import",
        then_fusion_warns_on_unsupported_type,
    );
    reg.given(
        "a malformed Fusion 360 tool library file and a Fusion 360 tool archive containing an unsafe path-traversal entry",
        given_invalid_and_traversal_fusion_archives,
    );
    reg.when(
        "I attempt to import the malformed Fusion 360 tool library",
        when_attempt_import_malformed_fusion_library,
    );
    reg.when(
        "I attempt to import the path-traversal Fusion 360 tool archive",
        when_attempt_import_traversal_fusion_archive,
    );
    reg.then(
        "importing the malformed file fails with a clear syntax or archive error",
        then_fusion_malformed_fails,
    );
    reg.then(
        "importing the path-traversal archive is rejected with an unsafe archive entry error",
        then_fusion_traversal_rejected,
    );

    // File 2: tool_and_cutter_validation.feature
    reg.given(
        "a project whose tool library contains cutters with invalid physical dimensions",
        given_project_with_invalid_dimension_cutters,
    );
    reg.then(
        "project validation fails with clear errors describing each invalid cutter dimension",
        then_validation_reports_invalid_cutter_dimensions,
    );
    reg.given(
        "a setup containing machining operations assigned incompatible cutter types",
        given_setup_with_incompatible_cutter_ops,
    );
    reg.then(
        "project validation rejects every incompatible cutter assignment with a clear error",
        then_validation_rejects_incompatible_cutters,
    );
    reg.then(
        "toolpath generation rejects every incompatible cutter assignment with a clear error",
        then_generation_rejects_incompatible_cutters,
    );
}

// ── File 1: Tool Library Feeds/Speeds & Fusion 360 Import ────────────────────────────────────────

fn given_cutting_tool_preset_params(world: &mut BddWorld) -> Result<(), StepError> {
    let d = world.rng.f64_step("fs_diameter_mm", 3.0, 12.0, 1.0);
    let flutes = world.rng.u32_range("fs_flutes", 2, 6);
    let vc0 = world
        .rng
        .f64_step("fs_vc_initial_m_min", 100.0, 260.0, 10.0);
    let fz0 = world
        .rng
        .f64_step("fs_fz_initial_mm_tooth", 0.015, 0.055, 0.005);
    let vc1 = world
        .rng
        .f64_step("fs_vc_updated_m_min", 120.0, 320.0, 15.0);
    let rpm1 = world
        .rng
        .f64_step("fs_rpm_updated", 6_000.0, 22_000.0, 500.0);
    let fz1 = world
        .rng
        .f64_step("fs_fz_updated_mm_tooth", 0.020, 0.070, 0.005);
    let vf1 = world
        .rng
        .f64_step("fs_vf_updated_mm_min", 400.0, 2_400.0, 50.0);
    let ae_frac = world.rng.f64_range("fs_ae_fraction", 0.08, 0.35);

    world.cam_2d.fs_diameter_mm = d;
    world.cam_2d.fs_flutes = flutes;
    world.cam_2d.fs_vc_initial = vc0;
    world.cam_2d.fs_fz_initial = fz0;
    world.cam_2d.fs_vc_updated = vc1;
    world.cam_2d.fs_rpm_updated = rpm1;
    world.cam_2d.fs_fz_updated = fz1;
    world.cam_2d.fs_vf_updated = vf1;
    world.cam_2d.fs_stepover_mm = d * ae_frac;
    Ok(())
}

fn when_update_feeds_and_speeds(world: &mut BddWorld) -> Result<(), StepError> {
    let req = DriverFeedsCalcRequest {
        diameter_mm: world.cam_2d.fs_diameter_mm,
        flutes: world.cam_2d.fs_flutes,
        vc_initial_m_min: world.cam_2d.fs_vc_initial,
        fz_initial_mm_tooth: world.cam_2d.fs_fz_initial,
        vc_updated_m_min: world.cam_2d.fs_vc_updated,
        rpm_updated: world.cam_2d.fs_rpm_updated,
        fz_updated_mm_tooth: world.cam_2d.fs_fz_updated,
        vf_updated_mm_min: world.cam_2d.fs_vf_updated,
        stepover_mm: world.cam_2d.fs_stepover_mm,
    };
    let res = world.driver.calculate_feeds_and_speeds(&req)?;
    world.mark_driver_exercised();

    let st = &mut world.cam_2d;
    st.fs_thinning_hint = res.thinning_hint;
    st.fs_no_thinning_hint = res.no_thinning_hint;
    st.fs_adaptive_feed = res.adaptive_feed;
    st.fs_preset_after_vc_lock = Some(res.preset_after_vc_lock);
    st.fs_preset_after_vc_unlock = Some(res.preset_after_vc_unlock);
    st.fs_preset_after_rpm = Some(res.preset_after_rpm);
    st.fs_preset_after_fz = Some(res.preset_after_fz);
    st.fs_preset_after_vf = Some(res.preset_after_vf);
    Ok(())
}

/// Verifies coupled RPM/Vc/Vf/fz kinematics on a [`CuttingPreset`] update.
/// Exposed publicly for negative unit testing.
pub fn verify_coupled_feeds_and_speeds(
    preset: &CuttingPreset,
    diameter_mm: f64,
    flutes: u32,
    expected_vc: f64,
    expected_fz: f64,
) -> Result<(), StepError> {
    let expected_rpm = rpm_from_surface_speed(expected_vc, diameter_mm)
        .ok_or_else(|| StepError::Assertion("invalid expected surface speed".to_string()))?;
    let expected_vf = feed_from_chipload(expected_rpm, flutes, expected_fz);
    if (preset.spindle_rpm - expected_rpm).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "spindle_rpm {:.4} != expected {:.4}",
            preset.spindle_rpm, expected_rpm
        )));
    }
    if (preset.cutting_feed_mm_min - expected_vf).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "cutting_feed_mm_min {:.4} != expected {:.4}",
            preset.cutting_feed_mm_min, expected_vf
        )));
    }
    if (preset.chipload_mm_tooth - expected_fz).abs() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "chipload_mm_tooth {:.6} != expected {:.6}",
            preset.chipload_mm_tooth, expected_fz
        )));
    }
    Ok(())
}

fn then_feeds_and_speeds_obey_kinematics(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let d = st.fs_diameter_mm;
    let z = st.fs_flutes;

    let p_vc_lock = st
        .fs_preset_after_vc_lock
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fs_preset_after_vc_lock".to_string()))?;
    verify_coupled_feeds_and_speeds(p_vc_lock, d, z, st.fs_vc_updated, st.fs_fz_initial)?;

    // With lock_chipload = false, cutting feed stays at initial feed while chipload recalculates!
    let p_vc_unlock = st
        .fs_preset_after_vc_unlock
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fs_preset_after_vc_unlock".to_string()))?;
    let rpm_init = rpm_from_surface_speed(st.fs_vc_initial, d)
        .ok_or_else(|| StepError::Assertion("rpm_init".to_string()))?;
    let vf_init = feed_from_chipload(rpm_init, z, st.fs_fz_initial);
    let rpm_upd = rpm_from_surface_speed(st.fs_vc_updated, d)
        .ok_or_else(|| StepError::Assertion("rpm_upd".to_string()))?;
    let expected_fz_unlock = chipload_from_feed(rpm_upd, z, vf_init)
        .ok_or_else(|| StepError::Assertion("fz_unlock".to_string()))?;
    verify_coupled_feeds_and_speeds(p_vc_unlock, d, z, st.fs_vc_updated, expected_fz_unlock)?;

    // Updating RPM recalculates surface speed & scales feed with locked chipload
    let p_rpm = st
        .fs_preset_after_rpm
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fs_preset_after_rpm".to_string()))?;
    let expected_vc_from_rpm = surface_speed_from_rpm(st.fs_rpm_updated, d)
        .ok_or_else(|| StepError::Assertion("vc_from_rpm".to_string()))?;
    verify_coupled_feeds_and_speeds(p_rpm, d, z, expected_vc_from_rpm, st.fs_fz_initial)?;

    // Updating chipload recalculates feedrate
    let p_fz = st
        .fs_preset_after_fz
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fs_preset_after_fz".to_string()))?;
    verify_coupled_feeds_and_speeds(p_fz, d, z, st.fs_vc_initial, st.fs_fz_updated)?;

    // Updating cutting feed recalculates chipload
    let p_vf = st
        .fs_preset_after_vf
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fs_preset_after_vf".to_string()))?;
    let expected_fz_from_vf = chipload_from_feed(rpm_init, z, st.fs_vf_updated)
        .ok_or_else(|| StepError::Assertion("fz_from_vf".to_string()))?;
    verify_coupled_feeds_and_speeds(p_vf, d, z, st.fs_vc_initial, expected_fz_from_vf)?;

    Ok(())
}

/// Verifies radial chip thinning ratio, thinned chip thickness, and compensated feedrate.
/// Exposed publicly for negative unit testing.
pub fn verify_radial_chip_thinning_hint(
    hint: Option<ChipThinningHint>,
    diameter_mm: f64,
    stepover_mm: f64,
    nominal_fz: f64,
    nominal_feed: f64,
) -> Result<(), StepError> {
    let h = hint.ok_or_else(|| {
        StepError::Assertion("expected radial chip thinning hint for ae < 0.5*D".to_string())
    })?;
    let ae_over_d = stepover_mm / diameter_mm;
    let expected_ratio = (2.0 * (ae_over_d * (1.0 - ae_over_d)).sqrt()).clamp(0.05, 1.0);
    let expected_hex = nominal_fz * expected_ratio;
    let expected_boost = (1.0 / expected_ratio).min(2.5);
    let expected_comp = nominal_feed * expected_boost;

    if (h.thickness_ratio - expected_ratio).abs() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "thickness_ratio {:.6} != expected {:.6}",
            h.thickness_ratio, expected_ratio
        )));
    }
    if (h.actual_hex_mm - expected_hex).abs() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "actual_hex_mm {:.6} != expected {:.6}",
            h.actual_hex_mm, expected_hex
        )));
    }
    if (h.compensated_feed_mm_min - expected_comp).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "compensated_feed_mm_min {:.4} != expected {:.4}",
            h.compensated_feed_mm_min, expected_comp
        )));
    }
    if h.compensated_feed_mm_min <= nominal_feed
        || h.compensated_feed_mm_min > nominal_feed * 2.5 + 1e-4
    {
        return Err(StepError::Assertion(format!(
            "compensated feed {:.2} out of safe range ({:.2}, {:.2}]",
            h.compensated_feed_mm_min,
            nominal_feed,
            nominal_feed * 2.5
        )));
    }
    Ok(())
}

fn then_radial_chip_thinning_accurate(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let rpm_init = rpm_from_surface_speed(st.fs_vc_initial, st.fs_diameter_mm)
        .ok_or_else(|| StepError::Assertion("rpm_init".to_string()))?;
    let vf_init = feed_from_chipload(rpm_init, st.fs_flutes, st.fs_fz_initial);

    verify_radial_chip_thinning_hint(
        st.fs_thinning_hint,
        st.fs_diameter_mm,
        st.fs_stepover_mm,
        st.fs_fz_initial,
        vf_init,
    )?;

    if st.fs_no_thinning_hint.is_some() {
        return Err(StepError::Assertion(
            "radial chip thinning should be None when stepover >= 0.5 * diameter".to_string(),
        ));
    }

    if let Some(h) = st.fs_thinning_hint
        && (st.fs_adaptive_feed - h.compensated_feed_mm_min).abs() > 1e-3
    {
        return Err(StepError::Assertion(format!(
            "adaptive thinning feed {:.3} != radial chip thinning compensated feed {:.3}",
            st.fs_adaptive_feed, h.compensated_feed_mm_min
        )));
    }
    Ok(())
}

fn given_fusion_archive_supported_and_unsupported(world: &mut BddWorld) -> Result<(), StepError> {
    let flat_d = world.rng.f64_step("fusion_flat_d_mm", 4.0, 10.0, 1.0);
    let flat_rpm = world
        .rng
        .f64_step("fusion_flat_rpm", 10_000.0, 20_000.0, 1_000.0);
    let flat_fz = world.rng.f64_step("fusion_flat_fz", 0.02, 0.05, 0.005);
    let ball_d_in = world.rng.f64_step("fusion_ball_d_in", 0.125, 0.375, 0.125);
    let ball_sfm = world.rng.f64_step("fusion_ball_sfm", 400.0, 800.0, 50.0);
    let chamfer_ang = *world
        .rng
        .pick("fusion_chamfer_ang", &[60.0_f64, 90.0_f64])
        .ok_or_else(|| StepError::Execution("pick chamfer angle".to_string()))?;
    let drill_d = world.rng.f64_step("fusion_drill_d_mm", 3.0, 8.0, 0.5);
    let tm_pitch = *world
        .rng
        .pick("fusion_tm_pitch", &[1.0_f64, 1.25_f64, 1.5_f64])
        .ok_or_else(|| StepError::Execution("pick tm pitch".to_string()))?;
    let unsupported = "form mill".to_string();

    let json = format!(
        r#"{{
  "data": [
    {{
      "type": "flat end mill",
      "unit": "millimeters",
      "description": "Metric Flat Endmill",
      "guid": "bdd-flat-1",
      "geometry": {{ "DC": {flat_d}, "LCF": 18.0, "OAL": 55.0, "SFDM": {flat_d}, "NOF": 3 }},
      "post-process": {{ "number": 1, "clockwise": true, "coolant": "air" }},
      "start-values": {{
        "presets": [{{
          "guid": "preset-al",
          "name": "Aluminum Rough",
          "n": {flat_rpm},
          "f_z": {flat_fz}
        }}]
      }}
    }},
    {{
      "type": "ball end mill",
      "unit": "inches",
      "description": "Inch Ball Endmill",
      "guid": "bdd-ball-2",
      "geometry": {{ "DC": {ball_d_in}, "LCF": 0.75, "OAL": 2.5, "SFDM": {ball_d_in}, "NOF": 2 }},
      "post-process": {{ "number": 2, "clockwise": true, "coolant": "mist" }},
      "start-values": {{
        "presets": [{{
          "guid": "preset-finish",
          "name": "3D Finish",
          "v_c": {ball_sfm},
          "f_z": 0.001
        }}]
      }}
    }},
    {{
      "type": "chamfer mill",
      "unit": "millimeters",
      "description": "Chamfer Mill",
      "guid": "bdd-chamfer-3",
      "geometry": {{ "DC": 10.0, "TPD": 0.5, "SIG": {chamfer_ang}, "LCF": 12.0, "OAL": 50.0, "NOF": 2 }},
      "post-process": {{ "number": 3 }}
    }},
    {{
      "type": "drill",
      "unit": "millimeters",
      "description": "Twist Drill",
      "guid": "bdd-drill-4",
      "geometry": {{ "DC": {drill_d}, "SIG": 118.0, "LCF": 30.0, "OAL": 65.0, "NOF": 2 }},
      "post-process": {{ "number": 4 }}
    }},
    {{
      "type": "thread mill",
      "unit": "millimeters",
      "description": "ISO Thread Mill",
      "guid": "bdd-tm-5",
      "geometry": {{ "DC": 5.0, "TP": {tm_pitch}, "LCF": 1.5, "OAL": 50.0, "ND": 3.2, "LN": 18.0, "NOF": 3 }},
      "post-process": {{ "number": 5 }}
    }},
    {{
      "type": "{unsupported}",
      "unit": "millimeters",
      "description": "Custom Exotic Form Cutter",
      "guid": "bdd-unsupported-6",
      "geometry": {{ "DC": 12.0, "LCF": 15.0, "OAL": 60.0, "NOF": 2 }},
      "post-process": {{ "number": 6 }}
    }}
  ]
}}"#
    );

    world.cam_2d.fusion_archive_bytes = build_stored_zip_bytes(&[("tools.json", json.as_bytes())]);
    world.cam_2d.fusion_metric_flat_d_mm = flat_d;
    world.cam_2d.fusion_metric_flat_rpm = flat_rpm;
    world.cam_2d.fusion_metric_flat_fz = flat_fz;
    world.cam_2d.fusion_inch_ball_d_in = ball_d_in;
    world.cam_2d.fusion_inch_ball_sfm = ball_sfm;
    world.cam_2d.fusion_chamfer_angle_deg = chamfer_ang;
    world.cam_2d.fusion_drill_d_mm = drill_d;
    world.cam_2d.fusion_thread_pitch_mm = tm_pitch;
    world.cam_2d.fusion_unsupported_type = unsupported;
    Ok(())
}

fn when_import_fusion_library(world: &mut BddWorld) -> Result<(), StepError> {
    let bytes = world.cam_2d.fusion_archive_bytes.clone();
    let report = world
        .driver
        .import_fusion_tools("tools", &bytes, "BDD Shop Tools")?
        .map_err(|e| StepError::Execution(format!("import_fusion_tools failed: {e}")))?;
    world.mark_driver_exercised();
    world.cam_2d.fusion_report = Some(report);
    Ok(())
}

fn then_fusion_cutters_and_presets_converted(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let rep = st
        .fusion_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fusion_report".to_string()))?;

    if rep.imported_tool_count != 5 {
        return Err(StepError::Assertion(format!(
            "expected 5 supported Fusion tools, got {}",
            rep.imported_tool_count
        )));
    }
    if rep.imported_preset_count != 2 {
        return Err(StepError::Assertion(format!(
            "expected 2 imported presets, got {}",
            rep.imported_preset_count
        )));
    }

    let flat = rep
        .library
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .ok_or_else(|| StepError::Assertion("missing imported FlatEndmill".to_string()))?;
    if (flat.geometry.cutting_diameter_mm() - st.fusion_metric_flat_d_mm).abs() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "imported flat diameter {:.4} != expected {:.4}",
            flat.geometry.cutting_diameter_mm(),
            st.fusion_metric_flat_d_mm
        )));
    }
    let flat_preset = flat
        .presets
        .first()
        .ok_or_else(|| StepError::Assertion("missing flat preset".to_string()))?;
    let expected_vf = feed_from_chipload(st.fusion_metric_flat_rpm, 3, st.fusion_metric_flat_fz);
    if (flat_preset.cutting_feed_mm_min - expected_vf).abs() > 1e-2 {
        return Err(StepError::Assertion(format!(
            "imported flat preset feed {:.2} != expected {:.2}",
            flat_preset.cutting_feed_mm_min, expected_vf
        )));
    }

    let ball = rep
        .library
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::BallEndmill { .. }))
        .ok_or_else(|| StepError::Assertion("missing imported BallEndmill".to_string()))?;
    let expected_ball_mm = st.fusion_inch_ball_d_in * MM_PER_INCH;
    if (ball.geometry.cutting_diameter_mm() - expected_ball_mm).abs() > 1e-4 {
        return Err(StepError::Assertion(format!(
            "imported inch ball diameter {:.4} mm != expected {:.4} mm",
            ball.geometry.cutting_diameter_mm(),
            expected_ball_mm
        )));
    }
    if ball.native_unit != DisplayUnit::Inch {
        return Err(StepError::Assertion(format!(
            "expected inch native_unit for ball mill, got {:?}",
            ball.native_unit
        )));
    }
    let ball_preset = ball
        .presets
        .first()
        .ok_or_else(|| StepError::Assertion("missing ball preset".to_string()))?;
    let expected_vc_m_min = st.fusion_inch_ball_sfm * METERS_PER_FOOT;
    if (ball_preset.surface_speed_m_min - expected_vc_m_min).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "imported inch SFM converted to {:.3} m/min != expected {:.3} m/min",
            ball_preset.surface_speed_m_min, expected_vc_m_min
        )));
    }

    let has_chamfer = rep.library.tools.iter().any(|t| {
        matches!(
            t.geometry,
            CutterGeometry::ChamferMill {
                included_angle_deg,
                ..
            } if (included_angle_deg - st.fusion_chamfer_angle_deg).abs() < 1e-3
        )
    });
    if !has_chamfer {
        return Err(StepError::Assertion(
            "missing imported ChamferMill with expected angle".to_string(),
        ));
    }
    let has_drill = rep.library.tools.iter().any(|t| {
        matches!(
            t.geometry,
            CutterGeometry::TwistDrill { diameter_mm, .. }
                if (diameter_mm - st.fusion_drill_d_mm).abs() < 1e-4
        )
    });
    if !has_drill {
        return Err(StepError::Assertion(
            "missing imported TwistDrill with expected diameter".to_string(),
        ));
    }
    let has_tm = rep.library.tools.iter().any(|t| {
        matches!(
            t.geometry,
            CutterGeometry::ThreadMill { pitch_mm, .. }
                if (pitch_mm - st.fusion_thread_pitch_mm).abs() < 1e-4
        )
    });
    if !has_tm {
        return Err(StepError::Assertion(
            "missing imported ThreadMill with expected pitch".to_string(),
        ));
    }

    Ok(())
}

fn then_fusion_warns_on_unsupported_type(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let rep = st
        .fusion_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fusion_report".to_string()))?;
    let warned = rep
        .warnings
        .iter()
        .any(|w| w.to_ascii_lowercase().contains(&st.fusion_unsupported_type));
    if !warned {
        return Err(StepError::Assertion(format!(
            "expected warning mentioning '{}', got warnings: {:?}",
            st.fusion_unsupported_type, rep.warnings
        )));
    }
    Ok(())
}

fn given_invalid_and_traversal_fusion_archives(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("fusion_bad_suffix", 100, 999);
    let malformed = format!("{{ \"data\": [ {{ \"type\": \"flat end mill\", \"broken_{suffix}");
    let valid_json = format!(
        r#"{{"data":[{{"type":"flat end mill","unit":"millimeters","description":"T{suffix}","geometry":{{"DC":6.0,"NOF":2}}}}]}}"#
    );
    let traversal_entry = format!("../escape_{suffix}/tools.json");
    let traversal_zip = build_stored_zip_bytes(&[(&traversal_entry, valid_json.as_bytes())]);

    world.cam_2d.fusion_malformed_bytes = malformed.into_bytes();
    world.cam_2d.fusion_traversal_bytes = traversal_zip;
    Ok(())
}

fn when_attempt_import_malformed_fusion_library(world: &mut BddWorld) -> Result<(), StepError> {
    let malformed = world.cam_2d.fusion_malformed_bytes.clone();
    let res_malformed = world
        .driver
        .import_fusion_tools("json", &malformed, "Malformed Fusion")?;
    world.mark_driver_exercised();
    world.cam_2d.fusion_malformed_result = Some(res_malformed);
    Ok(())
}

fn when_attempt_import_traversal_fusion_archive(world: &mut BddWorld) -> Result<(), StepError> {
    let traversal = world.cam_2d.fusion_traversal_bytes.clone();
    let res_traversal =
        world
            .driver
            .import_fusion_tools("tools", &traversal, "Traversal Fusion")?;
    world.mark_driver_exercised();
    world.cam_2d.fusion_traversal_result = Some(res_traversal);
    Ok(())
}

fn then_fusion_malformed_fails(world: &mut BddWorld) -> Result<(), StepError> {
    let res = world
        .cam_2d
        .fusion_malformed_result
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fusion_malformed_result".to_string()))?;
    match res {
        Err(FusionImportError::Json(_) | FusionImportError::Zip(_)) => Ok(()),
        Err(other) => Err(StepError::Assertion(format!(
            "expected Json or Zip error for malformed Fusion file, got: {other}"
        ))),
        Ok(_) => Err(StepError::Assertion(
            "malformed Fusion 360 file unexpectedly succeeded".to_string(),
        )),
    }
}

/// Verifies that importing a path-traversal `.tools` archive returns `UnsafeArchiveEntry`.
/// Exposed publicly for negative unit testing.
pub fn verify_fusion_traversal_rejected(
    res: &Result<FusionImportReport, FusionImportError>,
) -> Result<(), StepError> {
    match res {
        Err(FusionImportError::UnsafeArchiveEntry { .. }) => Ok(()),
        Err(other) => Err(StepError::Assertion(format!(
            "expected UnsafeArchiveEntry for path-traversal archive, got: {other}"
        ))),
        Ok(rep) => Err(StepError::Assertion(format!(
            "path-traversal Fusion `.tools` archive unexpectedly succeeded (imported {} tool(s))!",
            rep.imported_tool_count
        ))),
    }
}

fn then_fusion_traversal_rejected(world: &mut BddWorld) -> Result<(), StepError> {
    let res = world
        .cam_2d
        .fusion_traversal_result
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fusion_traversal_result".to_string()))?;
    verify_fusion_traversal_rejected(res)
}

// ── File 2: Tool Geometry & Operation Cutter Compatibility Validation ────────────────────────────

fn given_project_with_invalid_dimension_cutters(world: &mut BddWorld) -> Result<(), StepError> {
    let d_valid = world.rng.f64_step("val_tool_dia_mm", 4.0, 10.0, 1.0);
    let bad_dia = -world.rng.f64_step("val_neg_dia_mm", 0.5, 4.0, 0.5);
    let flute_len = world.rng.f64_step("val_flute_mm", 18.0, 26.0, 2.0);
    let short_stickout = flute_len - world.rng.f64_step("val_stickout_short_mm", 3.0, 8.0, 1.0);
    let bad_corner_r = 0.5 * d_valid + world.rng.f64_step("val_bad_cr_mm", 0.5, 2.0, 0.5);
    let bad_angle = world.rng.f64_step("val_bad_angle_deg", 185.0, 220.0, 5.0);

    let mut t1 = flat_endmill("bad_dia", 1, d_valid)
        .overall_length(60.0)
        .name("Negative Diameter Cutter")
        .build();
    t1.geometry = CutterGeometry::FlatEndmill {
        diameter_mm: bad_dia,
        flute_length_mm: 15.0,
        overall_length_mm: 50.0,
        shank_diameter_mm: d_valid,
        flutes: 2,
    };

    let mut t2 = flat_endmill("bad_stickout", 2, d_valid)
        .overall_length(60.0)
        .name("Short Stickout Cutter")
        .stickout(short_stickout)
        .build();
    t2.geometry = CutterGeometry::FlatEndmill {
        diameter_mm: d_valid,
        flute_length_mm: flute_len,
        overall_length_mm: 60.0,
        shank_diameter_mm: d_valid,
        flutes: 3,
    };

    let mut t3 = flat_endmill("bad_bullnose", 3, d_valid)
        .overall_length(60.0)
        .name("Oversized Corner Radius Bullnose")
        .build();
    t3.geometry = CutterGeometry::BullNoseEndmill {
        diameter_mm: d_valid,
        corner_radius_mm: bad_corner_r,
        flute_length_mm: 16.0,
        overall_length_mm: 55.0,
        shank_diameter_mm: d_valid,
        flutes: 3,
    };

    let t4 = twist_drill("bad_drill_angle", 4, d_valid)
        .point_angle(bad_angle)
        .coolant(CoolantMode::Flood)
        .flute_length(32.0)
        .overall_length(75.0)
        .name("Invalid Point Angle Drill")
        .build();

    let mut project = ProjectDocument::new("Invalid Cutter Validation Project");
    let invalid_names = vec![
        t1.name.clone(),
        t2.name.clone(),
        t3.name.clone(),
        t4.name.clone(),
    ];
    project.ensure_tool_embedded(&t1);
    project.ensure_tool_embedded(&t2);
    project.ensure_tool_embedded(&t3);
    project.ensure_tool_embedded(&t4);

    world.project = Some(project);
    world.cad_doc = None;
    world.cam_2d.invalid_tool_names = invalid_names;
    Ok(())
}

/// Verifies that every expected invalid cutter name appears in an `Error` diagnostic.
/// Exposed publicly for negative unit testing.
pub fn verify_invalid_cutter_diagnostics(
    report: &ProjectValidationReport,
    expected_tool_names: &[String],
) -> Result<(), StepError> {
    if report.error_count() == 0 {
        return Err(StepError::Assertion(
            "expected project validation to report errors for invalid cutters".to_string(),
        ));
    }
    for name in expected_tool_names {
        let found = report
            .diagnostics
            .iter()
            .any(|d| d.severity == DiagnosticSeverity::Error && d.message.contains(name.as_str()));
        if !found {
            return Err(StepError::Assertion(format!(
                "missing Error diagnostic for invalid cutter '{name}'; diagnostics: {:?}",
                report.diagnostics
            )));
        }
    }
    Ok(())
}

fn then_validation_reports_invalid_cutter_dimensions(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_invalid_cutter_diagnostics(report, &world.cam_2d.invalid_tool_names)
}

fn given_setup_with_incompatible_cutter_ops(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("incompat_lx_mm", 60.0, 80.0, 4.0);
    let ly = world.rng.f64_step("incompat_ly_mm", 50.0, 70.0, 4.0);
    let lz = world.rng.f64_step("incompat_lz_mm", 12.0, 18.0, 2.0);
    let hole_r = world.rng.f64_step("incompat_hole_r_mm", 3.0, 5.0, 0.5);
    let tool_d = world.rng.f64_step("incompat_tool_d_mm", 4.0, 6.0, 1.0);

    let step = build_parametric_plate_step(
        "bdd_incompat.step",
        [lx, ly, lz],
        0.0,
        &[(0.5 * lx, 0.5 * ly, hole_r)],
        &[],
        false,
    )?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_incompat.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load incompat STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let hole_face = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
        .ok_or_else(|| StepError::Execution("missing cylinder face".to_string()))?;
    let hole_bind = doc
        .bind_face(hole_face.id)
        .ok_or_else(|| StepError::Execution("bind cylinder face".to_string()))?;

    let flat = flat_endmill("incompat_flat", 1, tool_d)
        .overall_length(60.0)
        .build();
    let drill = twist_drill("incompat_drill", 2, tool_d)
        .point_angle(118.0)
        .coolant(CoolantMode::Flood)
        .flute_length(32.0)
        .overall_length(75.0)
        .build();

    let mut project = ProjectDocument::new("Incompatible Cutter Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_incompat.step", &sha));
    world.set_primary_model_bytes("bdd_incompat.step", step.into_bytes());
    project.ensure_tool_embedded(&flat);
    project.ensure_tool_embedded(&drill);

    let mut sk = SketchLayer::new("sk_incompat", "Pocket Sketch", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_rect".to_string(),
        name: "Rect".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_centered(0.0, 0.0, 24.0, 24.0)),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing sketch region".to_string()))?;
    project.sketches.push(sk);

    let mut setup = Setup::new("setup_1", "Setup 1 — Incompatible", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };

    // Op 1: VCarve assigned a FlatEndmill (incompatible!)
    let mut op_vcarve = Operation::new("op_bad_vcarve", "Bad VCarve", OperationKind::VCarve);
    op_vcarve.tool_id = Some(flat.id.clone());
    op_vcarve.preset_id = flat.presets.first().map(|p| p.id.clone());
    op_vcarve
        .selections
        .push(GeometrySelectionItem::SketchRegion {
            sketch_id: "sk_incompat".to_string(),
            region_id: reg_id.clone(),
        });

    // Op 2: ThreadMill assigned a FlatEndmill (incompatible!)
    let mut op_tm = Operation::new("op_bad_tm", "Bad Thread Mill", OperationKind::ThreadMill);
    op_tm.tool_id = Some(flat.id.clone());
    op_tm.preset_id = flat.presets.first().map(|p| p.id.clone());
    op_tm
        .selections
        .push(GeometrySelectionItem::CylindricalHole { binding: hole_bind });

    // Op 3: Pocket2D assigned a TwistDrill (incompatible!)
    let mut op_pkt = Operation::new("op_bad_pkt", "Bad Pocket", OperationKind::Pocket2D);
    op_pkt.tool_id = Some(drill.id.clone());
    op_pkt.preset_id = drill.presets.first().map(|p| p.id.clone());
    op_pkt.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_incompat".to_string(),
        region_id: reg_id,
    });

    setup.operations = vec![op_vcarve, op_tm, op_pkt];
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.incompatible_op_ids = vec![
        "Bad VCarve".to_string(),
        "Bad Thread Mill".to_string(),
        "Bad Pocket".to_string(),
    ];
    Ok(())
}

fn then_validation_rejects_incompatible_cutters(world: &mut BddWorld) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;

    for op_id in &world.cam_2d.incompatible_op_ids {
        let val_rejected = report.diagnostics.iter().any(|d| {
            d.severity == DiagnosticSeverity::Error
                && d.message.to_ascii_lowercase().contains("incompatible")
                && (d.scope.contains(op_id.as_str()) || d.message.contains(op_id.as_str()))
        });
        if !val_rejected {
            return Err(StepError::Assertion(format!(
                "validation did not emit incompatible cutter error for '{op_id}'; diagnostics: {:?}",
                report.diagnostics
            )));
        }
    }
    Ok(())
}

fn then_generation_rejects_incompatible_cutters(world: &mut BddWorld) -> Result<(), StepError> {
    for op_id in &world.cam_2d.incompatible_op_ids {
        let gen_rejected = world.cam_2d.last_gen_errors.iter().any(|(scope, msg)| {
            scope.contains(op_id.as_str()) && msg.to_ascii_lowercase().contains("incompatible")
        });
        if !gen_rejected {
            return Err(StepError::Assertion(format!(
                "toolpath generation did not reject incompatible cutter for '{op_id}'; errors: {:?}",
                world.cam_2d.last_gen_errors
            )));
        }
    }
    Ok(())
}
