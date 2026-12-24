#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Flat-depth V-Carve CL-data & simulation arc-hygiene torture tests over curved TrueType outline
//! typography and biarc-fitted curved SVG paths.

use std::sync::atomic::AtomicBool;

use chip_cad::CadDocument;
use chip_cam::{
    GeometrySelectionItem, Operation, OperationGenRequest, OperationKind, SegmentMotion3D, Setup,
    StockConfig, StrategyParams, WorkOffsetSlot, generate_operation_toolpath_with_rest,
};
use chip_math::{Aabb2, DVec2, DisplayUnit, ParamLength};
use chip_sim::{
    SetupSimulationInput, SimIssueKind, SimOperationInput, SimResolution, run_setup_simulation,
};
use chip_sketch::{
    SketchAnchor, SketchEntity, SketchEntityEntry, SketchFontSource, SketchLayer, SketchPlaneRef,
    SketchTextSpec, SvgImportOptions, import_svg_bytes,
};
use chip_tools::default_starter_tool_library;

const CURVED_SVG_ARTWORK: &str = r##"
<svg xmlns="http://www.w3.org/2000/svg" width="80mm" height="50mm" viewBox="0 0 80 50">
  <path d="M 10,25 C 10,8 35,8 35,25 C 35,42 10,42 10,25 Z M 18,25 C 18,16 27,16 27,25 C 27,34 18,34 18,25 Z" fill="black"/>
  <path d="M 44,12 Q 58,4 70,15 C 76,22 68,36 56,38 Q 44,40 44,28 C 44,21 52,18 58,22 C 64,26 56,32 50,28 L 44,12 Z" fill="black"/>
</svg>
"##;

fn assert_cl_arc_hygiene_and_sim(sketch: &SketchLayer, flat_depth_mm: f64, label: &str) {
    let starter = default_starter_tool_library();
    let vbit = &starter.tools[7]; // 6mm 60deg V-bit
    let cutter_radius = 0.5 * vbit.geometry.cutting_diameter_mm();

    let mut setup = Setup::new("setup_vc", "V-Carve Torture", WorkOffsetSlot::G54);
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(10.0),
        side_neg_x: ParamLength::from_mm(10.0),
        side_pos_y: ParamLength::from_mm(10.0),
        side_neg_y: ParamLength::from_mm(10.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };

    let empty_cad = CadDocument::empty();
    let resolved = setup
        .resolve_with_sketches(
            &empty_cad,
            std::slice::from_ref(sketch),
            DisplayUnit::Millimeter,
        )
        .unwrap();

    let mut op = Operation::new("vc_torture", label, OperationKind::VCarve);
    op.tool_id = Some(vbit.id.clone());
    for reg in &sketch.regions {
        op.selections.push(GeometrySelectionItem::SketchRegion {
            sketch_id: sketch.id.clone(),
            region_id: reg.id.clone(),
        });
    }
    if let Some(StrategyParams::VCarve(ref mut vp)) = op.strategy {
        vp.flat_depth = Some(ParamLength::from_mm(flat_depth_mm));
    }

    let cancel = AtomicBool::new(false);
    let req = OperationGenRequest {
        doc: &empty_cad,
        sketches: std::slice::from_ref(sketch),
        setup: &resolved,
        op: &op,
        tool: vbit,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    };
    let tp = generate_operation_toolpath_with_rest(&req).unwrap();
    assert!(
        !tp.segments_wcs.is_empty(),
        "{label}: expected non-empty V-Carve toolpath"
    );

    // Compute tight artwork AABB transformed into Setup WCS via `resolved.frame`
    let mut art_box = Aabb2::EMPTY;
    for reg in &sketch.regions {
        let local_bb = reg.outer_ccw.exact_aabb();
        for p in [
            chip_math::DVec3::new(local_bb.min.x, local_bb.min.y, 0.0),
            chip_math::DVec3::new(local_bb.max.x, local_bb.max.y, 0.0),
        ] {
            let wcs = resolved.frame.world_to_local_point(p);
            art_box.extend_point(DVec2::new(wcs.x, wcs.y));
        }
    }
    let min_x = art_box.min.x - cutter_radius - 0.5;
    let max_x = art_box.max.x + cutter_radius + 0.5;
    let min_y = art_box.min.y - cutter_radius - 0.5;
    let max_y = art_box.max.y + cutter_radius + 0.5;

    for seg in &tp.segments_wcs {
        match seg.motion {
            SegmentMotion3D::Arc {
                radius_mm,
                signed_sweep_rad,
                ..
            } => {
                assert!(
                    (1e-4..=5_000.0).contains(&radius_mm),
                    "{label}: out-of-range CL arc radius {radius_mm} mm"
                );
                assert!(
                    signed_sweep_rad.abs() < std::f64::consts::TAU - 1e-4
                        || DVec2::new(seg.start_wcs.x, seg.start_wcs.y)
                            .distance(DVec2::new(seg.end_wcs.x, seg.end_wcs.y))
                            <= 1e-6,
                    "{label}: non-coincident CL arc promoted to 360° (sweep={signed_sweep_rad})"
                );
                for k in 0..=8 {
                    let pt = seg.sample_point(k as f64 / 8.0);
                    assert!(
                        pt.x >= min_x && pt.x <= max_x && pt.y >= min_y && pt.y <= max_y,
                        "{label}: CL arc excursion at {pt:?} outside artwork+radius [{min_x:.2}..{max_x:.2}]x[{min_y:.2}..{max_y:.2}]"
                    );
                }
            }
            SegmentMotion3D::Linear { .. } => {
                for pt in [seg.start_wcs, seg.end_wcs] {
                    if pt.z < resolved.stock.aabb_wcs().max.z - 1e-3 {
                        assert!(
                            pt.x >= min_x && pt.x <= max_x && pt.y >= min_y && pt.y <= max_y,
                            "{label}: CL linear cut excursion at {pt:?}"
                        );
                    }
                }
            }
            SegmentMotion3D::Rapid => {}
        }
    }

    // Verify zero rapid-into-stock crashes in `chip-sim`
    let sim_ops = [SimOperationInput {
        op_id: &op.id,
        op_name: &op.name,
        tool: vbit,
        fallback_spindle_rpm: 18_000.0,
        intentional_edge_break_mm: 0.0,
        toolpath: &tp,
        source_provenance: None,
    }];
    let mut sim_in = SetupSimulationInput::new(&empty_cad, &resolved, &sim_ops);
    sim_in.resolution = SimResolution::Standard;
    let sim = run_setup_simulation(&sim_in).unwrap();
    let rapid_crashes: Vec<_> = sim
        .diagnostics
        .iter()
        .filter(|d| d.kind == SimIssueKind::RapidIntoStock)
        .collect();
    assert!(
        rapid_crashes.is_empty(),
        "{label}: rapid-into-stock crashes detected: {rapid_crashes:?}"
    );
    assert!(
        sim.removed_volume_mm3 > 1.0,
        "{label}: expected positive carved material volume, got {}",
        sim.removed_volume_mm3
    );
}

#[test]
fn flat_depth_vcarve_curved_ttf_text_has_hygienic_cl_arcs_and_clean_sim() {
    let mut sketch = SketchLayer::new("sk_ttf", "Curved TTF Text", "setup_vc");
    sketch.entities.push(SketchEntityEntry {
        id: "txt_1".to_string(),
        name: "Curved Glyphs".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Text(SketchTextSpec {
            content: "CO8S".to_string(),
            font: SketchFontSource::BuiltinSansBold,
            cap_height: ParamLength::from_mm(22.0),
            ..SketchTextSpec::default()
        }),
    });
    sketch.rebuild_regions(None);
    assert!(!sketch.regions.is_empty());

    assert_cl_arc_hygiene_and_sim(&sketch, 2.0, "TTF CO8S flat_depth=2.0mm");
}

#[test]
fn flat_depth_vcarve_biarc_svg_curves_has_hygienic_cl_arcs_and_clean_sim() {
    let mut report =
        import_svg_bytes(CURVED_SVG_ARTWORK.as_bytes(), &SvgImportOptions::default()).unwrap();
    report.sketch.id = "sk_svg".to_string();
    report.sketch.anchor = SketchAnchor::SetupXy {
        setup_id: "setup_vc".to_string(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    report.sketch.rebuild_regions(None);
    assert!(!report.sketch.regions.is_empty());

    assert_cl_arc_hygiene_and_sim(&report.sketch, 1.8, "SVG Biarc Curves flat_depth=1.8mm");
}
