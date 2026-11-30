#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_cad::CadDocument;
use chip_cam::{
    BoxAnchor27, DrillBoreParams, FixedBoxXyAlign, FixedBoxZAlign, GeometrySelectionItem,
    HeightReference, HeightSpec, HoleMachiningMode, MachinabilityCheckKind, MachinabilitySeverity,
    Operation, OperationKind, StockConfig, StrategyParams, WcsOriginMode, apply_machinability_fix,
};
use chip_machines::builtin_carvera_air_machine;
use chip_math::ParamLength;
use chip_project::{
    ProjectDocument, SetupSimRequest, ToolpathCache, analyze_project_machinability,
    generate_project_blocking_in_dir, simulate_project_setup,
};
use chip_sim::{MachineKinematicsConfig, SimComputeBackendChoice, SimEngineKind, SimResolution};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{ALUMINUM_6063_T5_ID, ProjectMaterialSelection};

#[test]
fn m94_helical_bore_toml_defaults_advisor_fixes_and_tridexel_crash_free() {
    let machine = builtin_carvera_air_machine();
    let t2 = machine
        .tools
        .iter()
        .find(|t| t.tool_number == 2)
        .unwrap()
        .clone();

    let mut proj = ProjectDocument::new("BarTrim Helical Bore Regression");
    proj.machine_id = Some(machine.id.clone());
    proj.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6063_T5_ID));
    proj.tools = vec![t2.clone()];

    let mut sk = SketchLayer::new("sk_bore", "Ø5 Bore", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "hole_5mm".to_string(),
        name: "Ø5.0 mm Through-Hole".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(5.0),
        ),
    });
    proj.sketches.push(sk);

    proj.setups[0].wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    proj.setups[0].stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(30.0),
        depth_y: ParamLength::from_mm(30.0),
        height_z: ParamLength::from_mm(20.2),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    // Newly created DrillBore defaults bore_inner_arc_feed_comp = true vs legacy TOML default = false
    let mut op_bore = Operation::new(
        "op_bore",
        "Ø5 x 20.2 Through-Bore",
        OperationKind::DrillBore,
    );
    assert!(matches!(
        &op_bore.strategy,
        Some(StrategyParams::DrillBore(p)) if p.bore_inner_arc_feed_comp && p.bore_chip_clear_depth.is_none()
    ));
    let legacy_params: DrillBoreParams = toml::from_str("mode = \"helical_bore\"\n").unwrap();
    assert!(!legacy_params.bore_inner_arc_feed_comp);
    assert!(legacy_params.bore_chip_clear_depth.is_none());

    // 1. Helical-bore advisor flags overload, full-depth finish, and deep-hole chip evacuation
    op_bore.tool_id = Some(t2.id.clone());
    op_bore.preset_id = Some("carvera_al6061_deep".to_string());
    op_bore.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_bore.heights.bottom = HeightSpec::new(HeightReference::StockTop, -20.2);
    op_bore
        .selections
        .push(GeometrySelectionItem::SketchEntity {
            sketch_id: "sk_bore".to_string(),
            entity_id: "hole_5mm".to_string(),
            reverse: false,
            side_flip: false,
        });
    if let StrategyParams::DrillBore(p) = op_bore.strategy_mut() {
        p.mode = HoleMachiningMode::HelicalBore;
        p.bore_finish_pass = true;
        p.bore_inner_arc_feed_comp = false;
        p.bore_chip_clear_depth = None;
    }
    proj.setups[0].operations.push(op_bore);

    let cad = CadDocument::empty();
    let bad_report = analyze_project_machinability(&proj, &machine, Some(&cad));
    assert_eq!(bad_report.severity, MachinabilitySeverity::Critical);
    let bad_findings = &bad_report.setups[0].operations[0].findings;
    assert!(bad_findings.iter().any(
        |f| f.kind == MachinabilityCheckKind::HelicalInnerArcOverload
            && f.severity == MachinabilitySeverity::Critical
    ));
    assert!(bad_findings.iter().any(
        |f| f.kind == MachinabilityCheckKind::DeepBoreFullDepthFinish
            && f.severity == MachinabilitySeverity::Critical
    ));
    assert!(
        bad_findings
            .iter()
            .any(|f| f.kind == MachinabilityCheckKind::DeepHoleChipEvacuation
                && f.severity == MachinabilitySeverity::Warning)
    );

    // 2. Apply recommended fixes -> advisor clears to Ok
    for f in bad_findings {
        if let Some(fix) = &f.suggested_fix {
            apply_machinability_fix(&mut proj.setups[0].operations[0], fix);
        }
    }
    if let StrategyParams::DrillBore(p) = proj.setups[0].operations[0].strategy_mut() {
        assert!(!p.bore_finish_pass);
        assert!(p.bore_inner_arc_feed_comp);
        assert!(p.bore_chip_clear_depth.as_ref().unwrap().value_mm > 5.0);
        p.bore_chip_clear_depth = Some(ParamLength::from_mm(10.0));
    }
    let tuned_report = analyze_project_machinability(&proj, &machine, Some(&cad));
    assert_eq!(tuned_report.severity, MachinabilitySeverity::Ok);

    // 3. Tuned staged helical bore simulates crash-free in Tri-Dexel
    let mut cache = ToolpathCache::new(16);
    let batch = generate_project_blocking_in_dir(&mut proj, &cad, None, &mut cache, 1);
    assert!(batch.errors.is_empty(), "gen errors: {:?}", batch.errors);

    let sim = simulate_project_setup(&SetupSimRequest {
        project: &proj,
        setup_idx: 0,
        cad_doc: &cad,
        cad_revision: 1,
        cache: &cache,
        kinematics: MachineKinematicsConfig::default(),
        resolution: SimResolution::Standard,
        cancel: None,
        engine: SimEngineKind::TriDexel,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..SetupSimRequest::new(&proj, 0, &cad, 1, &cache)
    })
    .unwrap();
    assert_eq!(
        sim.critical_error_count(),
        0,
        "Tri-Dexel simulation must be crash-free, got {:?}",
        sim.diagnostics
    );
    assert!(sim.removed_volume_mm3 > 300.0);
}
