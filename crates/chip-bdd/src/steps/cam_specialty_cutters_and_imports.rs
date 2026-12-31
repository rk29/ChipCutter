//! BDD step bindings and read-only verifiers for
//! `behavior/cam/specialty_cutter_validation_and_imports.feature`.

use chip_math::DisplayUnit;
use chip_project::ProjectDocument;
use chip_tools::{CutterGeometry, CutterKind, CutterProfileZone, FusionImportError, Tool, ToolId};

use crate::{
    builders::{geometry::build_stored_zip_bytes, tools::flat_endmill},
    driver::{
        measurement_queries_types::DriverQueryEnv,
        tier3_types::{FusionAndCaliperObs, MaterialAndThreadObs, ToolValidationAndConvertObs},
    },
    registry::{StepError, StepRegistry},
    steps::params::{
        CoreToolValidationFault, CutterConversionTarget, FusionImportVariant,
        SpecialtyCaliperCutter, SpecialtyToolValidationFault, ThreadStandardCase,
        WorkpieceMaterialFamily,
    },
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    // 1. Core & specialty Tool::validate() single-fault outlines
    reg.given_param(
        "a candidate cutter configured with core validation defect {fault:CoreToolValidationFault}",
        given_core_tool_validation_defect,
    );
    reg.given_param(
        "a candidate cutter configured with specialty validation defect {fault:SpecialtyToolValidationFault}",
        given_specialty_tool_validation_defect,
    );
    reg.when(
        "I validate the candidate cutter definition",
        when_validate_candidate_cutter,
    );
    reg.then_param(
        "tool validation rejects the core defect {fault:CoreToolValidationFault}",
        |world, fault: CoreToolValidationFault| {
            let obs = require_state!(world.tier3.tool_obs.as_ref());
            verify_core_tool_validation_defect(obs, fault)
        },
    );
    reg.then_param(
        "tool validation rejects the specialty defect {fault:SpecialtyToolValidationFault}",
        |world, fault: SpecialtyToolValidationFault| {
            let obs = require_state!(world.tier3.tool_obs.as_ref());
            verify_specialty_tool_validation_defect(obs, fault)
        },
    );

    // 2. Cutter-kind conversion
    reg.given(
        "a baseline flat endmill tool for cutter conversion",
        given_baseline_flat_tool,
    );
    reg.when_param(
        "I convert the tool cutter geometry to {target:CutterConversionTarget}",
        when_convert_cutter_geometry,
    );
    reg.then_param(
        "the converted {target:CutterConversionTarget} tool passes validation with preserved cutting diameter",
        |world, target: CutterConversionTarget| {
            let obs = require_state!(world.tier3.tool_obs.as_ref());
            verify_cutter_conversion(obs, target)
        },
    );

    // 3. Workpiece material families & thread tables
    reg.given(
        "a baseline flat endmill tool for material preset derivation",
        given_baseline_flat_tool,
    );
    reg.when_param(
        "I derive cutting parameters for workpiece material {material:WorkpieceMaterialFamily}",
        when_derive_material_preset,
    );
    reg.then_param(
        "the derived cutting preset for {material:WorkpieceMaterialFamily} produces finite positive RPM, feedrate, and chipload",
        |world, _material: WorkpieceMaterialFamily| {
            let obs = require_state!(world.tier3.material_thread_obs.as_ref());
            verify_derived_material_preset(obs)
        },
    );
    reg.given("the built-in thread specification catalog", |world| {
        world.tier3.candidate_tool = Some(flat_endmill("t_thread_ref", 1, 6.0).build());
        Ok(())
    });
    reg.when_param(
        "I query the thread catalog for {standard:ThreadStandardCase}",
        when_query_thread_catalog,
    );
    reg.then_param(
        "the thread catalog result for {standard:ThreadStandardCase} matches its nominal diameter and pitch",
        |world, standard: ThreadStandardCase| {
            let obs = require_state!(world.tier3.material_thread_obs.as_ref());
            verify_thread_catalog_result(obs, standard)
        },
    );

    // 4. Fusion 360 imports & specialty cutter caliper zones
    reg.given_param(
        "a Fusion 360 tool library payload for {variant:FusionImportVariant}",
        given_fusion_payload,
    );
    reg.when(
        "I import the Fusion 360 tool library payload",
        when_import_fusion_payload,
    );
    reg.then_param(
        "the Fusion 360 import outcome matches {variant:FusionImportVariant}",
        |world, variant: FusionImportVariant| {
            let obs = require_state!(world.tier3.fusion_caliper_obs.as_ref());
            verify_fusion_import_variant(obs, variant)
        },
    );
    reg.given_param(
        "a project containing a specialty {cutter:SpecialtyCaliperCutter} tool",
        given_project_with_specialty_caliper_cutter,
    );
    reg.when_param(
        "I probe the axial profile caliper along the specialty {cutter:SpecialtyCaliperCutter} tool",
        when_probe_specialty_caliper,
    );
    reg.then_param(
        "the axial profile caliper reports expected cutter zones for {cutter:SpecialtyCaliperCutter}",
        |world, cutter: SpecialtyCaliperCutter| {
            let obs = require_state!(world.tier3.fusion_caliper_obs.as_ref());
            verify_specialty_caliper_zones(obs, cutter)
        },
    );
}

// ── Given Builders ───────────────────────────────────────────────────────────────────────────────

fn wrap_tool(id: &str, name: &str, geom: CutterGeometry, stickout: f64) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: name.to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: chip_tools::SpindleDirection::Cw,
        default_coolant: chip_tools::CoolantMode::Disabled,
        stickout_length_mm: stickout,
        geometry: geom,
        presets: Vec::new(),
    }
}

fn given_core_tool_validation_defect(
    world: &mut BddWorld,
    fault: CoreToolValidationFault,
) -> Result<(), StepError> {
    let tool = match fault {
        CoreToolValidationFault::EmptyIdentity => wrap_tool(
            " ",
            "",
            CutterGeometry::default_for_kind(CutterKind::FlatEndmill, 6.0),
            24.0,
        ),
        CoreToolValidationFault::ZeroFlutes => wrap_tool(
            "t_zf",
            "Zero Flutes",
            CutterGeometry::FlatEndmill {
                diameter_mm: 6.0,
                flute_length_mm: 18.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 6.0,
                flutes: 0,
            },
            24.0,
        ),
        CoreToolValidationFault::FluteExceedsOverall => wrap_tool(
            "t_fl_oal",
            "Bad Lengths",
            CutterGeometry::FlatEndmill {
                diameter_mm: 6.0,
                flute_length_mm: 60.0,
                overall_length_mm: 40.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
            65.0,
        ),
        CoreToolValidationFault::StickoutShorterThanFlutes => wrap_tool(
            "t_short_so",
            "Short Stickout",
            CutterGeometry::FlatEndmill {
                diameter_mm: 6.0,
                flute_length_mm: 24.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
            12.0,
        ),
        CoreToolValidationFault::BullNoseRadiusTooLarge => wrap_tool(
            "t_bn_bad",
            "Bad BullNose",
            CutterGeometry::BullNoseEndmill {
                diameter_mm: 6.0,
                corner_radius_mm: 3.2,
                flute_length_mm: 16.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
            24.0,
        ),
        CoreToolValidationFault::ChamferAngleOutOfRange => wrap_tool(
            "t_ch_ang",
            "Bad Chamfer Angle",
            CutterGeometry::ChamferMill {
                diameter_mm: 6.0,
                tip_diameter_mm: 0.5,
                included_angle_deg: 185.0,
                flute_length_mm: 10.0,
                overall_length_mm: 45.0,
                shank_diameter_mm: 6.0,
                flutes: 2,
            },
            20.0,
        ),
        CoreToolValidationFault::ChamferTipExceedsDiameter => wrap_tool(
            "t_ch_tip",
            "Bad Chamfer Tip",
            CutterGeometry::ChamferMill {
                diameter_mm: 6.0,
                tip_diameter_mm: 6.5,
                included_angle_deg: 90.0,
                flute_length_mm: 10.0,
                overall_length_mm: 45.0,
                shank_diameter_mm: 6.0,
                flutes: 2,
            },
            20.0,
        ),
        CoreToolValidationFault::FaceMillOutsideSmallerThanCutting => wrap_tool(
            "t_fm_od",
            "Bad Face Mill",
            CutterGeometry::FaceMill {
                cutting_diameter_mm: 40.0,
                outside_diameter_mm: 32.0,
                corner_radius_mm: 0.4,
                flute_length_mm: 10.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 16.0,
                flutes: 4,
            },
            28.0,
        ),
    };
    world.tier3.candidate_tool = Some(tool);
    world.tier3.core_tool_fault = Some(fault);
    world.tier3.spec_tool_fault = None;
    Ok(())
}

fn given_specialty_tool_validation_defect(
    world: &mut BddWorld,
    fault: SpecialtyToolValidationFault,
) -> Result<(), StepError> {
    let tool = match fault {
        SpecialtyToolValidationFault::ThreadMillNeckTooWide => wrap_tool(
            "t_tm_neck",
            "Bad TM Neck",
            CutterGeometry::ThreadMill {
                diameter_mm: 6.0,
                neck_diameter_mm: 6.5,
                neck_length_mm: 16.0,
                pitch_mm: 1.0,
                teeth_count: 1,
                thread_angle_deg: 60.0,
                flute_length_mm: 2.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
            24.0,
        ),
        SpecialtyToolValidationFault::ThreadMillZeroPitch => wrap_tool(
            "t_tm_pitch",
            "Bad TM Pitch",
            CutterGeometry::ThreadMill {
                diameter_mm: 6.0,
                neck_diameter_mm: 3.5,
                neck_length_mm: 16.0,
                pitch_mm: 0.0,
                teeth_count: 1,
                thread_angle_deg: 60.0,
                flute_length_mm: 2.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
            24.0,
        ),
        SpecialtyToolValidationFault::ThreadMillZeroTeeth => wrap_tool(
            "t_tm_teeth",
            "Bad TM Teeth",
            CutterGeometry::ThreadMill {
                diameter_mm: 6.0,
                neck_diameter_mm: 3.5,
                neck_length_mm: 16.0,
                pitch_mm: 1.0,
                teeth_count: 0,
                thread_angle_deg: 60.0,
                flute_length_mm: 2.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
            24.0,
        ),
        SpecialtyToolValidationFault::ThreadMillInvalidAngle => wrap_tool(
            "t_tm_ang",
            "Bad TM Angle",
            CutterGeometry::ThreadMill {
                diameter_mm: 6.0,
                neck_diameter_mm: 3.5,
                neck_length_mm: 16.0,
                pitch_mm: 1.0,
                teeth_count: 1,
                thread_angle_deg: 15.0,
                flute_length_mm: 2.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
            24.0,
        ),
        SpecialtyToolValidationFault::LollipopFluteExceedsSphere => wrap_tool(
            "t_lol_fl",
            "Bad Lollipop Height",
            CutterGeometry::LollipopEndmill {
                diameter_mm: 6.0,
                neck_diameter_mm: 3.0,
                neck_length_mm: 18.0,
                flute_length_mm: 9.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 2,
            },
            28.0,
        ),
        SpecialtyToolValidationFault::SlotMillInvalidCornerRadius => wrap_tool(
            "t_slot_cr",
            "Bad Slot CR",
            CutterGeometry::SlotMill {
                diameter_mm: 12.0,
                cutting_thickness_mm: 3.0,
                corner_radius_mm: 2.5,
                neck_diameter_mm: 5.0,
                neck_length_mm: 18.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 4,
            },
            28.0,
        ),
        SpecialtyToolValidationFault::DovetailAngleOutOfRange => wrap_tool(
            "t_dove_ang",
            "Bad Dovetail Angle",
            CutterGeometry::DovetailCutter {
                diameter_mm: 12.0,
                side_angle_deg: 10.0,
                cutting_height_mm: 4.0,
                corner_radius_mm: 0.0,
                neck_diameter_mm: 5.0,
                neck_length_mm: 18.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 4,
            },
            28.0,
        ),
        SpecialtyToolValidationFault::TaperedBallFluteTooShort => wrap_tool(
            "t_tb_short",
            "Bad Tapered Flute",
            CutterGeometry::TaperedBallEndmill {
                tip_diameter_mm: 4.0,
                taper_angle_deg: 5.0,
                flute_length_mm: 0.5,
                overall_length_mm: 50.0,
                shank_diameter_mm: 6.0,
                flutes: 2,
            },
            25.0,
        ),
    };
    world.tier3.candidate_tool = Some(tool);
    world.tier3.core_tool_fault = None;
    world.tier3.spec_tool_fault = Some(fault);
    Ok(())
}

fn given_baseline_flat_tool(world: &mut BddWorld) -> Result<(), StepError> {
    world.tier3.candidate_tool = Some(flat_endmill("t_base_6", 1, 6.0).stickout(28.0).build());
    Ok(())
}

fn given_fusion_payload(
    world: &mut BddWorld,
    variant: FusionImportVariant,
) -> Result<(), StepError> {
    let payload: (&str, Vec<u8>) = match variant {
        FusionImportVariant::BareWrappedJson => (
            "json",
            br#"{"data":[{"type":"flat end mill","unit":"millimeters","description":"6mm Flat","geometry":{"DC":6.0,"LCF":18.0,"OAL":50.0,"SFDM":6.0,"NOF":3},"post-process":{"number":1}}]}"#.to_vec(),
        ),
        FusionImportVariant::BareArrayJson => (
            "json",
            br#"[{"type":"ball end mill","unit":"millimeters","description":"4mm Ball","geometry":{"DC":4.0,"LCF":12.0,"OAL":45.0,"SFDM":4.0,"NOF":2},"post-process":{"number":2}}]"#.to_vec(),
        ),
        FusionImportVariant::TaperedBallMill => (
            "json",
            br#"{"data":[{"type":"tapered mill","unit":"millimeters","description":"Tapered Ball 1mm","geometry":{"DC":1.0,"RE":0.5,"TA":5.0,"LCF":20.0,"OAL":50.0,"SFDM":6.0,"NOF":2},"post-process":{"number":3}}]}"#.to_vec(),
        ),
        FusionImportVariant::TaperedConicalMill => (
            "json",
            br#"{"data":[{"type":"tapered mill","unit":"millimeters","description":"Conical Taper 6mm","geometry":{"DC":6.0,"TPD":0.5,"TA":15.0,"LCF":18.0,"OAL":50.0,"SFDM":6.0,"NOF":2},"post-process":{"number":4}}]}"#.to_vec(),
        ),
        FusionImportVariant::SpotDrillOmittedLengths => (
            "json",
            br#"{"data":[{"type":"spot drill","unit":"millimeters","description":"Spot 6mm","geometry":{"DC":6.0,"SIG":90.0,"NOF":2},"post-process":{"number":5}}]}"#.to_vec(),
        ),
        FusionImportVariant::MissingJsonArchiveError => (
            "tools",
            build_stored_zip_bytes(&[("readme.txt", b"no json library here")]),
        ),
    };
    world.tier3.fusion_variant = Some(variant);
    world.tier3.fusion_payload = Some((payload.0.to_string(), payload.1));
    Ok(())
}

fn given_project_with_specialty_caliper_cutter(
    world: &mut BddWorld,
    cutter: SpecialtyCaliperCutter,
) -> Result<(), StepError> {
    let kind = match cutter {
        SpecialtyCaliperCutter::ThreadMill => CutterKind::ThreadMill,
        SpecialtyCaliperCutter::LollipopEndmill => CutterKind::LollipopEndmill,
        SpecialtyCaliperCutter::SlotMill => CutterKind::SlotMill,
        SpecialtyCaliperCutter::DovetailCutter => CutterKind::DovetailCutter,
        SpecialtyCaliperCutter::TaperedBall => CutterKind::TaperedBallEndmill,
        SpecialtyCaliperCutter::FaceMill => CutterKind::FaceMill,
    };
    let dia = match cutter {
        SpecialtyCaliperCutter::TaperedBall => 2.0,
        SpecialtyCaliperCutter::FaceMill => 32.0,
        _ => 10.0,
    };
    let geom = CutterGeometry::default_for_kind(kind, dia);
    let stickout = geom.default_stickout_length_mm().max(30.0);
    let tool = wrap_tool("t_caliper_spec", "Specialty Caliper Tool", geom, stickout);
    let mut proj = ProjectDocument::new("Specialty Caliper Project");
    proj.tools = vec![tool];
    world.install_project(proj);
    world.tier3.caliper_cutter = Some(cutter);
    Ok(())
}

// ── When Actions ─────────────────────────────────────────────────────────────────────────────────

fn when_validate_candidate_cutter(world: &mut BddWorld) -> Result<(), StepError> {
    let tool = require_state!(world.tier3.candidate_tool.clone());
    let obs = world.driver.tier3_validate_or_convert_tool(&tool, None)?;
    world.mark_driver_exercised();
    world.tier3.tool_obs = Some(obs);
    Ok(())
}

fn when_convert_cutter_geometry(
    world: &mut BddWorld,
    target: CutterConversionTarget,
) -> Result<(), StepError> {
    let tool = require_state!(world.tier3.candidate_tool.clone());
    let obs = world
        .driver
        .tier3_validate_or_convert_tool(&tool, Some(target))?;
    world.mark_driver_exercised();
    world.tier3.conversion_target = Some(target);
    world.tier3.tool_obs = Some(obs);
    Ok(())
}

fn when_derive_material_preset(
    world: &mut BddWorld,
    material: WorkpieceMaterialFamily,
) -> Result<(), StepError> {
    let tool = require_state!(world.tier3.candidate_tool.clone());
    let obs = world
        .driver
        .tier3_derive_material_or_thread(&tool, Some(material), None)?;
    world.mark_driver_exercised();
    world.tier3.material_family = Some(material);
    world.tier3.material_thread_obs = Some(obs);
    Ok(())
}

fn when_query_thread_catalog(
    world: &mut BddWorld,
    standard: ThreadStandardCase,
) -> Result<(), StepError> {
    let tool = require_state!(world.tier3.candidate_tool.clone());
    let obs = world
        .driver
        .tier3_derive_material_or_thread(&tool, None, Some(standard))?;
    world.mark_driver_exercised();
    world.tier3.thread_case = Some(standard);
    world.tier3.material_thread_obs = Some(obs);
    Ok(())
}

fn when_import_fusion_payload(world: &mut BddWorld) -> Result<(), StepError> {
    let (ext, bytes) = require_state!(world.tier3.fusion_payload.clone());
    let res = world
        .driver
        .import_fusion_tools(&ext, &bytes, "Tier3 Fusion Lib")?;
    world.mark_driver_exercised();
    let obs = match res {
        Ok(rep) => FusionAndCaliperObs {
            imported_ok: true,
            imported_count: rep.imported_tool_count,
            first_kind: rep.library.tools.first().map(|t| t.geometry.kind()),
            error_kind: None,
            caliper: None,
        },
        Err(err) => FusionAndCaliperObs {
            imported_ok: false,
            imported_count: 0,
            first_kind: None,
            error_kind: Some(match err {
                FusionImportError::MissingJsonInArchive => "missing-json-in-archive".to_string(),
                _ => err.to_string(),
            }),
            caliper: None,
        },
    };
    world.tier3.fusion_caliper_obs = Some(obs);
    Ok(())
}

fn when_probe_specialty_caliper(
    world: &mut BddWorld,
    _cutter: SpecialtyCaliperCutter,
) -> Result<(), StepError> {
    let project = world.require_project()?.clone();
    let cache = world.toolpath_cache.clone();
    let empty_models = std::collections::BTreeMap::new();
    let env = DriverQueryEnv {
        project: Some(&project),
        cad_doc: None,
        primary_model_bytes: None,
        model_files: &empty_models,
        cad_revision: world.cad_revision,
        toolpath_cache: &cache,
        sim_results: &[],
        tool_library: None,
        project_dir: None,
        has_simulated_setup: false,
    };
    let probes = [0.0, 1.5, 6.0, 14.0, 26.0, 45.0];
    let rep = world
        .driver
        .query_tool_profile(&env, "t_caliper_spec", &probes)?
        .map_err(|e| StepError::Execution(format!("query_tool_profile failed: {e}")))?;
    world.mark_driver_exercised();
    world.tier3.fusion_caliper_obs = Some(FusionAndCaliperObs {
        imported_ok: true,
        imported_count: 1,
        first_kind: Some(rep.cutter_kind),
        error_kind: None,
        caliper: Some(rep),
    });
    Ok(())
}

// ── Pure Read-Only Verifiers ─────────────────────────────────────────────────────────────────────

pub fn verify_core_tool_validation_defect(
    obs: &ToolValidationAndConvertObs,
    fault: CoreToolValidationFault,
) -> Result<(), StepError> {
    ensure_step!(
        !obs.valid && obs.error_variant.as_deref() == Some(fault.as_str()),
        "expected Tool::validate() error '{}' for {fault:?}, got valid={} err={:?}",
        fault.as_str(),
        obs.valid,
        obs.error_variant
    );
    Ok(())
}

pub fn verify_specialty_tool_validation_defect(
    obs: &ToolValidationAndConvertObs,
    fault: SpecialtyToolValidationFault,
) -> Result<(), StepError> {
    ensure_step!(
        !obs.valid && obs.error_variant.as_deref() == Some(fault.as_str()),
        "expected specialty Tool::validate() error '{}' for {fault:?}, got valid={} err={:?}",
        fault.as_str(),
        obs.valid,
        obs.error_variant
    );
    Ok(())
}

pub fn verify_cutter_conversion(
    obs: &ToolValidationAndConvertObs,
    target: CutterConversionTarget,
) -> Result<(), StepError> {
    ensure_step!(
        obs.valid && obs.preserved_diameter_mm > 0.0,
        "converted cutter {target:?} failed validation (valid={}, dia={}, err={:?})",
        obs.valid,
        obs.preserved_diameter_mm,
        obs.error_message
    );
    let expected_kind = match target {
        CutterConversionTarget::BallEndmill => CutterKind::BallEndmill,
        CutterConversionTarget::BullNose => CutterKind::BullNoseEndmill,
        CutterConversionTarget::TaperedBall => CutterKind::TaperedBallEndmill,
        CutterConversionTarget::ChamferMill => CutterKind::ChamferMill,
        CutterConversionTarget::FaceMill => CutterKind::FaceMill,
        CutterConversionTarget::ThreadMill => CutterKind::ThreadMill,
        CutterConversionTarget::LollipopEndmill => CutterKind::LollipopEndmill,
        CutterConversionTarget::DovetailCutter => CutterKind::DovetailCutter,
    };
    let actual_kind = obs.converted_tool.as_ref().map(|t| t.geometry.kind());
    ensure_step!(
        actual_kind == Some(expected_kind),
        "expected converted kind {expected_kind:?}, got {actual_kind:?}"
    );
    Ok(())
}

define_capture_verifiers! {
    pub fn verify_derived_material_preset(obs: &MaterialAndThreadObs) =>
        obs.rpm.is_finite() && obs.rpm > 100.0
            && obs.feed_mm_min.is_finite() && obs.feed_mm_min > 10.0
            && obs.chipload_mm.is_finite() && obs.chipload_mm > 0.0,
        "expected finite positive RPM ({}), feed ({}), chipload ({}) for {}",
        obs.rpm, obs.feed_mm_min, obs.chipload_mm, obs.label;
}

pub fn verify_thread_catalog_result(
    obs: &MaterialAndThreadObs,
    standard: ThreadStandardCase,
) -> Result<(), StepError> {
    match standard {
        ThreadStandardCase::UncQuarter20 => {
            ensure_approx_eq!(obs.nominal_dia_mm, 6.35, 0.05, "1/4-20 UNC major diameter");
            ensure_approx_eq!(obs.pitch_mm, 1.27, 0.02, "1/4-20 UNC pitch");
        }
        ThreadStandardCase::UnfTen32 => {
            ensure_approx_eq!(obs.nominal_dia_mm, 4.826, 0.05, "#10-32 UNF major diameter");
            ensure_approx_eq!(obs.pitch_mm, 0.79375, 0.02, "#10-32 UNF pitch");
        }
        ThreadStandardCase::MetricFineM10x1 => {
            ensure_approx_eq!(obs.nominal_dia_mm, 10.0, 0.01, "M10x1.0 major diameter");
            ensure_approx_eq!(obs.pitch_mm, 1.0, 0.01, "M10x1.0 pitch");
        }
        ThreadStandardCase::HoleDiameterSuggestion => {
            ensure_step!(
                obs.suggestion_count >= 1 && obs.nominal_dia_mm > 6.8 && obs.pitch_mm > 0.5,
                "expected >= 1 thread suggestion for 6.8 mm bore, got count={} label='{}'",
                obs.suggestion_count,
                obs.label
            );
        }
    }
    Ok(())
}

pub fn verify_fusion_import_variant(
    obs: &FusionAndCaliperObs,
    variant: FusionImportVariant,
) -> Result<(), StepError> {
    match variant {
        FusionImportVariant::MissingJsonArchiveError => {
            ensure_step!(
                !obs.imported_ok && obs.error_kind.as_deref() == Some("missing-json-in-archive"),
                "expected MissingJsonInArchive error, got ok={} err={:?}",
                obs.imported_ok,
                obs.error_kind
            );
        }
        _ => {
            let expected_kind = match variant {
                FusionImportVariant::BareWrappedJson => CutterKind::FlatEndmill,
                FusionImportVariant::BareArrayJson => CutterKind::BallEndmill,
                FusionImportVariant::TaperedBallMill => CutterKind::TaperedBallEndmill,
                FusionImportVariant::TaperedConicalMill => CutterKind::ChamferMill,
                FusionImportVariant::SpotDrillOmittedLengths => CutterKind::ChamferMill,
                FusionImportVariant::MissingJsonArchiveError => unreachable!(),
            };
            ensure_step!(
                obs.imported_ok && obs.imported_count == 1 && obs.first_kind == Some(expected_kind),
                "expected Fusion import {variant:?} -> {expected_kind:?}, got ok={} count={} kind={:?}",
                obs.imported_ok,
                obs.imported_count,
                obs.first_kind
            );
        }
    }
    Ok(())
}

pub fn verify_specialty_caliper_zones(
    obs: &FusionAndCaliperObs,
    cutter: SpecialtyCaliperCutter,
) -> Result<(), StepError> {
    let cal = require_step!(obs.caliper.as_ref(), "caliper report missing");
    ensure_step!(
        cal.probes.len() == 6 && !cal.holder_steps.is_empty(),
        "expected 6 axial probes and non-empty holder steps for {cutter:?}"
    );
    let has_zone = |z: CutterProfileZone| cal.probes.iter().any(|p| p.zone == z);
    match cutter {
        SpecialtyCaliperCutter::ThreadMill
        | SpecialtyCaliperCutter::LollipopEndmill
        | SpecialtyCaliperCutter::SlotMill
        | SpecialtyCaliperCutter::DovetailCutter => {
            ensure_step!(
                cal.neck_diameter_mm.is_some() && has_zone(CutterProfileZone::Neck),
                "expected relieved Neck zone for {cutter:?}, probes={:?}",
                cal.probes
            );
        }
        SpecialtyCaliperCutter::TaperedBall => {
            ensure_step!(
                cal.taper_half_angle_deg.is_some() && has_zone(CutterProfileZone::Taper),
                "expected Taper zone for TaperedBall, probes={:?}",
                cal.probes
            );
        }
        SpecialtyCaliperCutter::FaceMill => {
            ensure_step!(
                has_zone(CutterProfileZone::Flute) && has_zone(CutterProfileZone::Holder),
                "expected Flute and Holder zones for FaceMill, probes={:?}",
                cal.probes
            );
        }
    }
    Ok(())
}
