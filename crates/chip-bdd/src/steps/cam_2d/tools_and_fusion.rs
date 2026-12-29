//! BDD steps for Tool Library feeds/speeds kinematics, radial chip thinning,
//! Fusion 360 `.tools`/`.json` import & path-traversal security, and cutter geometry/compatibility
//! validation (`tool_library_and_fusion_import.feature`, `tool_and_cutter_validation.feature`).

use chip_math::{DisplayUnit, METERS_PER_FOOT, MM_PER_INCH};
use chip_project::{DiagnosticSeverity, ProjectDocument, ProjectValidationReport};
use chip_tools::{
    ChipThinningHint, CoolantMode, CutterGeometry, CutterKind, CuttingPreset, FusionImportError,
    FusionImportReport, chipload_from_feed, feed_from_chipload, rpm_from_surface_speed,
    surface_speed_from_rpm,
};

use crate::{
    driver::DriverFeedsCalcRequest,
    registry::{StepError, StepRegistry},
    steps::{
        common::{build_stored_zip_bytes, flat_endmill, twist_drill},
        params::{FusionArchiveErrorKind, FusionArchiveFault, InvalidCutterDimensionFault},
    },
    template::StepArgs,
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // File 1: tool_library_and_fusion_import.feature
    reg.given_template(
        "a cutting tool preset with diameter {diam:VarNum} mm, {flutes:VarInt} flutes, surface speed {vc:VarNum} m/min, and chipload {fz:VarNum} mm/tooth",
        given_cutting_tool_preset_params,
    );
    reg.when(
        "I recalculate coupled cutting speeds across speed and feed edits",
        when_update_feeds_and_speeds,
    );
    reg.when_template(
        "I evaluate radial chip thinning for a stepover below half of diameter {diam:VarNum} mm",
        when_evaluate_radial_chip_thinning,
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
    reg.then_template(
        "all {tools:usize} supported Fusion 360 cutters convert to exact canonical millimeter dimensions",
        then_fusion_cutters_converted,
    );
    reg.then_template(
        "all {presets:usize} imported Fusion 360 presets preserve exact cutting parameters",
        then_fusion_presets_converted,
    );
    reg.then(
        "the import report includes a warning for the unsupported tool type without failing the import",
        then_fusion_warns_on_unsupported_type,
    );
    reg.given_param(
        "a {archive_fault:FusionArchiveFault} Fusion 360 tool archive on disk",
        given_single_invalid_fusion_archive,
    );
    reg.when(
        "I attempt to import the invalid Fusion 360 tool archive",
        when_attempt_import_invalid_fusion_archive,
    );
    reg.then_param(
        "Fusion 360 tool import fails with a {error_kind:FusionArchiveErrorKind} error",
        then_fusion_import_fails_with_error_kind,
    );

    // File 2: tool_and_cutter_validation.feature
    reg.given_param(
        "a project whose tool library contains a cutter with {fault:InvalidCutterDimensionFault}",
        given_project_with_single_invalid_dimension_cutter,
    );
}

// ── File 1: Tool Library Feeds/Speeds & Fusion 360 Import ────────────────────────────────────────

fn given_cutting_tool_preset_params(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let d = args.var_num("diam")?;
    let flutes = u32::try_from(args.var_int("flutes")?).map_err(|_| {
        StepError::InvalidParameter("flutes variable must be a positive integer".to_string())
    })?;
    let vc0 = args.var_num("vc")?;
    let fz0 = args.var_num("fz")?;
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

fn when_evaluate_radial_chip_thinning(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let d = args.var_num("diam")?;
    world.cam_2d.fs_diameter_mm = d;
    when_update_feeds_and_speeds(world)?;
    if let Some(h) = world.cam_2d.fs_thinning_hint {
        world.record_observation("thinning_ratio", format!("{:.4}", h.thickness_ratio));
        world.record_observation(
            "compensated_feed_mm_min",
            format!("{:.2}", h.compensated_feed_mm_min),
        );
    }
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

pub(super) fn when_import_fusion_library(world: &mut BddWorld) -> Result<(), StepError> {
    let bytes = world.cam_2d.fusion_archive_bytes.clone();
    let report = world
        .driver
        .import_fusion_tools("tools", &bytes, "BDD Shop Tools")?
        .map_err(|e| StepError::Execution(format!("import_fusion_tools failed: {e}")))?;
    world.mark_driver_exercised();
    world.cam_2d.fusion_report = Some(report);
    Ok(())
}

fn then_fusion_cutters_converted(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let expected_tools = args.usize("tools")?;
    let (
        imported_tool_count,
        tools,
        exp_flat_d,
        exp_ball_d_in,
        exp_chamfer_ang,
        exp_drill_d,
        exp_tm_pitch,
    ) = {
        let st = &world.cam_2d;
        let rep = st
            .fusion_report
            .as_ref()
            .ok_or_else(|| StepError::MissingState("fusion_report".to_string()))?;
        (
            rep.imported_tool_count,
            rep.library.tools.clone(),
            st.fusion_metric_flat_d_mm,
            st.fusion_inch_ball_d_in,
            st.fusion_chamfer_angle_deg,
            st.fusion_drill_d_mm,
            st.fusion_thread_pitch_mm,
        )
    };

    if imported_tool_count != expected_tools {
        return Err(StepError::Assertion(format!(
            "expected {expected_tools} supported Fusion tools, got {imported_tool_count}"
        )));
    }

    let mut proj = ProjectDocument::new("Fusion Library Profile Audit");
    for t in &tools {
        proj.ensure_tool_embedded(t);
    }
    let empty_files = std::collections::BTreeMap::new();
    let mut profiles = Vec::with_capacity(tools.len());
    for t in &tools {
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
        let prof = world
            .driver
            .query_tool_profile(&env, &t.id.0, &[])?
            .map_err(|e| {
                StepError::Assertion(format!("query_tool_profile('{}') failed: {e}", t.id.0))
            })?;
        world.mark_driver_exercised();
        profiles.push((t, prof));
    }

    let (_, flat_prof) = profiles
        .iter()
        .find(|(_, p)| p.cutter_kind == CutterKind::FlatEndmill)
        .ok_or_else(|| StepError::Assertion("missing imported FlatEndmill".to_string()))?;
    if (flat_prof.cutting_diameter_mm - exp_flat_d).abs() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "imported flat diameter {:.4} != expected {exp_flat_d:.4}",
            flat_prof.cutting_diameter_mm
        )));
    }

    let (ball, ball_prof) = profiles
        .iter()
        .find(|(_, p)| p.cutter_kind == CutterKind::BallEndmill)
        .ok_or_else(|| StepError::Assertion("missing imported BallEndmill".to_string()))?;
    let expected_ball_mm = exp_ball_d_in * MM_PER_INCH;
    if (ball_prof.cutting_diameter_mm - expected_ball_mm).abs() > 1e-4 {
        return Err(StepError::Assertion(format!(
            "imported inch ball diameter {:.4} mm != expected {expected_ball_mm:.4} mm",
            ball_prof.cutting_diameter_mm
        )));
    }
    if ball.native_unit != DisplayUnit::Inch {
        return Err(StepError::Assertion(format!(
            "expected inch native_unit for ball mill, got {:?}",
            ball.native_unit
        )));
    }

    let has_chamfer = profiles.iter().any(|(_, p)| {
        p.cutter_kind == CutterKind::ChamferMill
            && p.included_angle_deg
                .is_some_and(|a| (a - exp_chamfer_ang).abs() < 1e-3)
    });
    if !has_chamfer {
        return Err(StepError::Assertion(
            "missing imported ChamferMill with expected angle".to_string(),
        ));
    }
    let has_drill = profiles.iter().any(|(_, p)| {
        p.cutter_kind == CutterKind::TwistDrill
            && (p.cutting_diameter_mm - exp_drill_d).abs() < 1e-4
    });
    if !has_drill {
        return Err(StepError::Assertion(
            "missing imported TwistDrill with expected diameter".to_string(),
        ));
    }
    let has_tm = profiles.iter().any(|(t, p)| {
        p.cutter_kind == CutterKind::ThreadMill
            && matches!(t.geometry, CutterGeometry::ThreadMill { pitch_mm, .. } if (pitch_mm - exp_tm_pitch).abs() < 1e-4)
    });
    if !has_tm {
        return Err(StepError::Assertion(
            "missing imported ThreadMill with expected pitch".to_string(),
        ));
    }
    world.record_observation("fusion.verified_profiles", profiles.len().to_string());
    Ok(())
}

/// Verifies imported Fusion 360 cutting presets preserve exact millimeter feedrates and cutting speeds.
pub fn verify_fusion_imported_presets(
    imported_preset_count: usize,
    expected_presets: usize,
    tools: &[chip_tools::Tool],
    exp_flat_rpm: f64,
    exp_flat_fz: f64,
    exp_ball_sfm: f64,
) -> Result<(), StepError> {
    if imported_preset_count != expected_presets {
        return Err(StepError::Assertion(format!(
            "expected {expected_presets} imported presets, got {imported_preset_count}"
        )));
    }
    let flat = tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .ok_or_else(|| StepError::Assertion("missing imported FlatEndmill".to_string()))?;
    let flat_preset = flat
        .presets
        .first()
        .ok_or_else(|| StepError::Assertion("missing flat preset".to_string()))?;
    let expected_vf = feed_from_chipload(exp_flat_rpm, 3, exp_flat_fz);
    if (flat_preset.cutting_feed_mm_min - expected_vf).abs() > 1e-2 {
        return Err(StepError::Assertion(format!(
            "imported flat preset feed {:.2} != expected {expected_vf:.2}",
            flat_preset.cutting_feed_mm_min
        )));
    }
    let ball = tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::BallEndmill { .. }))
        .ok_or_else(|| StepError::Assertion("missing imported BallEndmill".to_string()))?;
    let ball_preset = ball
        .presets
        .first()
        .ok_or_else(|| StepError::Assertion("missing ball preset".to_string()))?;
    let expected_vc_m_min = exp_ball_sfm * METERS_PER_FOOT;
    if (ball_preset.surface_speed_m_min - expected_vc_m_min).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "imported inch SFM converted to {:.3} m/min != expected {expected_vc_m_min:.3} m/min",
            ball_preset.surface_speed_m_min
        )));
    }
    Ok(())
}

fn then_fusion_presets_converted(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let expected_presets = args.usize("presets")?;
    let st = &world.cam_2d;
    let rep = st
        .fusion_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fusion_report".to_string()))?;
    verify_fusion_imported_presets(
        rep.imported_preset_count,
        expected_presets,
        &rep.library.tools,
        st.fusion_metric_flat_rpm,
        st.fusion_metric_flat_fz,
        st.fusion_inch_ball_sfm,
    )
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

fn given_single_invalid_fusion_archive(
    world: &mut BddWorld,
    fault: FusionArchiveFault,
) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("fusion_bad_suffix", 100, 999);
    world.cam_2d.fusion_malformed_bytes.clear();
    world.cam_2d.fusion_traversal_bytes.clear();
    world.cam_2d.fusion_malformed_result = None;
    world.cam_2d.fusion_traversal_result = None;

    match fault {
        FusionArchiveFault::MalformedArchive => {
            let malformed =
                format!("{{ \"data\": [ {{ \"type\": \"flat end mill\", \"broken_{suffix}");
            world.cam_2d.fusion_malformed_bytes = malformed.into_bytes();
        }
        FusionArchiveFault::PathTraversalArchive => {
            let valid_json = format!(
                r#"{{"data":[{{"type":"flat end mill","unit":"millimeters","description":"T{suffix}","geometry":{{"DC":6.0,"NOF":2}}}}]}}"#
            );
            let traversal_entry = format!("../escape_{suffix}/tools.json");
            let traversal_zip =
                build_stored_zip_bytes(&[(&traversal_entry, valid_json.as_bytes())]);
            world.cam_2d.fusion_traversal_bytes = traversal_zip;
        }
    }
    Ok(())
}

fn when_attempt_import_invalid_fusion_archive(world: &mut BddWorld) -> Result<(), StepError> {
    if !world.cam_2d.fusion_malformed_bytes.is_empty() {
        let malformed = world.cam_2d.fusion_malformed_bytes.clone();
        let res = world
            .driver
            .import_fusion_tools("json", &malformed, "Malformed Fusion")?;
        world.mark_driver_exercised();
        world.cam_2d.fusion_malformed_result = Some(res);
        return Ok(());
    }
    if !world.cam_2d.fusion_traversal_bytes.is_empty() {
        let traversal = world.cam_2d.fusion_traversal_bytes.clone();
        let res = world
            .driver
            .import_fusion_tools("tools", &traversal, "Traversal Fusion")?;
        world.mark_driver_exercised();
        world.cam_2d.fusion_traversal_result = Some(res);
        return Ok(());
    }
    Err(StepError::MissingState(
        "invalid Fusion 360 archive bytes".to_string(),
    ))
}

/// Verifies that importing a malformed Fusion 360 file returns `Json` or `Zip` parse error.
pub fn verify_fusion_malformed_rejected(
    res: &Result<FusionImportReport, FusionImportError>,
) -> Result<(), StepError> {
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

fn then_fusion_import_fails_with_error_kind(
    world: &mut BddWorld,
    error_kind: FusionArchiveErrorKind,
) -> Result<(), StepError> {
    match error_kind {
        FusionArchiveErrorKind::ArchiveParseError => {
            let res = world
                .cam_2d
                .fusion_malformed_result
                .as_ref()
                .ok_or_else(|| StepError::MissingState("fusion_malformed_result".to_string()))?;
            verify_fusion_malformed_rejected(res)
        }
        FusionArchiveErrorKind::UnsafeArchivePathError => {
            let res = world
                .cam_2d
                .fusion_traversal_result
                .as_ref()
                .ok_or_else(|| StepError::MissingState("fusion_traversal_result".to_string()))?;
            verify_fusion_traversal_rejected(res)
        }
    }
}

// ── File 2: Tool Geometry & Operation Cutter Compatibility Validation ────────────────────────────

fn given_project_with_single_invalid_dimension_cutter(
    world: &mut BddWorld,
    fault: InvalidCutterDimensionFault,
) -> Result<(), StepError> {
    let d_valid = world.rng.f64_step("val_tool_dia_mm", 4.0, 10.0, 1.0);
    let bad_tool = match fault {
        InvalidCutterDimensionFault::NegativeDiameter => {
            let bad_dia = -world.rng.f64_step("val_neg_dia_mm", 0.5, 4.0, 0.5);
            let mut t = flat_endmill("bad_dia", 1, d_valid)
                .overall_length(60.0)
                .name("Negative Diameter Cutter")
                .build();
            t.geometry = CutterGeometry::FlatEndmill {
                diameter_mm: bad_dia,
                flute_length_mm: 15.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: d_valid,
                flutes: 2,
            };
            t
        }
        InvalidCutterDimensionFault::StickoutShorterThanFlutes => {
            let flute_len = world.rng.f64_step("val_flute_mm", 18.0, 26.0, 2.0);
            let short_stickout =
                flute_len - world.rng.f64_step("val_stickout_short_mm", 3.0, 8.0, 1.0);
            let mut t = flat_endmill("bad_stickout", 2, d_valid)
                .overall_length(60.0)
                .name("Short Stickout Cutter")
                .stickout(short_stickout)
                .build();
            t.geometry = CutterGeometry::FlatEndmill {
                diameter_mm: d_valid,
                flute_length_mm: flute_len,
                overall_length_mm: 60.0,
                shank_diameter_mm: d_valid,
                flutes: 3,
            };
            t
        }
        InvalidCutterDimensionFault::OversizedCornerRadius => {
            let bad_corner_r = 0.5 * d_valid + world.rng.f64_step("val_bad_cr_mm", 0.5, 2.0, 0.5);
            let mut t = flat_endmill("bad_bullnose", 3, d_valid)
                .overall_length(60.0)
                .name("Oversized Corner Radius Bullnose")
                .build();
            t.geometry = CutterGeometry::BullNoseEndmill {
                diameter_mm: d_valid,
                corner_radius_mm: bad_corner_r,
                flute_length_mm: 16.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: d_valid,
                flutes: 3,
            };
            t
        }
        InvalidCutterDimensionFault::InvalidDrillPointAngle => {
            let bad_angle = world.rng.f64_step("val_bad_angle_deg", 185.0, 220.0, 5.0);
            twist_drill("bad_drill_angle", 4, d_valid)
                .point_angle(bad_angle)
                .coolant(CoolantMode::Flood)
                .flute_length(32.0)
                .overall_length(75.0)
                .name("Invalid Point Angle Drill")
                .build()
        }
    };

    let mut project = ProjectDocument::new("Invalid Cutter Validation Project");
    let invalid_names = vec![bad_tool.name.clone()];
    project.ensure_tool_embedded(&bad_tool);

    world.install_project(project);
    world.cad_doc = None;
    world.cam_2d.invalid_tool_names = invalid_names;
    world.cam_2d.expected_validation_error =
        Some(then_validation_reports_invalid_cutter_dimensions);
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

pub(crate) fn then_validation_reports_invalid_cutter_dimensions(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_invalid_cutter_diagnostics(report, &world.cam_2d.invalid_tool_names)
}

pub(crate) fn then_validation_rejects_incompatible_cutters(
    world: &mut BddWorld,
) -> Result<(), StepError> {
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

pub(crate) fn then_generation_rejects_incompatible_cutters(
    world: &mut BddWorld,
) -> Result<(), StepError> {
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
