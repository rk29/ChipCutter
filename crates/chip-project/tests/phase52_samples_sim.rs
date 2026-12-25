#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! End-to-end validation, toolpath generation, and `chip-sim` stock-simulation verification for
//! the two built-in showcase samples:
//! - `vertical-wall-bar-rounding`: single vertical convex cylindrical & planar face open pockets
//! - `stl-prismatic-25d`: pure-Rust binary STL 2.5D feature extraction + full 2.5D CAM pipeline

use chip_cad::{SurfaceKind, load_model_bytes_cad_doc};
use chip_cam::SegmentMotion3D;
use chip_demos::{SampleBuildContext, SampleId};
use chip_project::{
    SetupSimRequest, ToolpathCache, compute_sha256_hex, generate_project_blocking,
    simulate_project_setup, validate_project,
};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution, SimVerificationConfig};
use chip_tools::default_starter_tool_library;

fn verify_sample_end_to_end(sample_id: SampleId, engine: SimEngineKind) {
    let spec = sample_id.spec();
    let slug = spec.canonical_slug;
    let bytes = sample_id
        .generate_asset_bytes()
        .unwrap()
        .expect("sample has 3D asset bytes");
    let sha = compute_sha256_hex(&bytes);
    let doc = load_model_bytes_cad_doc(spec.default_filename, &bytes, None).unwrap();
    let tools = default_starter_tool_library().tools;

    let mut proj = sample_id
        .build_project(&SampleBuildContext {
            doc: Some(&doc),
            topo: None,
            asset_path: None,
            sha256_hex: &sha,
            available_tools: &tools,
            empty_project: false,
        })
        .unwrap();

    // 1. Project validation (0 errors, 0 warnings)
    let val = validate_project(&proj, None, Some(&doc));
    assert!(
        val.diagnostics.is_empty(),
        "[{slug}] unexpected validation diagnostics: {:?}",
        val.diagnostics
    );

    // 2. Toolpath generation (0 errors across all operations)
    let mut cache = ToolpathCache::new(32);
    let gen_rep = generate_project_blocking(&mut proj, &doc, &mut cache, 1);
    assert!(
        gen_rep.is_ok(),
        "[{slug}] toolpath generation errors: {:?}",
        gen_rep.errors
    );
    assert!(
        !proj.setups[0].operations.is_empty(),
        "[{slug}] expected >= 1 seeded operation"
    );

    for (op_idx, op) in proj.setups[0].operations.iter().enumerate() {
        let (_, tp) = cache
            .get_for_operation(&proj, 0, op_idx, 1)
            .unwrap_or_else(|| {
                panic!(
                    "[{slug}] missing cached toolpath for op {op_idx} '{}'",
                    op.name
                )
            });
        assert!(
            !tp.segments_wcs.is_empty(),
            "[{slug}] op {op_idx} '{}' emitted zero segments",
            op.name
        );
    }

    // For stl-prismatic-25d, assert zero STEP B-Rep bodies, extracted features, and exact G2/G3 arcs
    if sample_id == SampleId::StlPrismatic25d {
        assert!(
            doc.bodies.is_empty() && doc.meshes.len() == 1,
            "[{slug}] expected pure STL mesh with zero STEP bodies"
        );
        let hole_count = doc
            .faces
            .iter()
            .filter(|f| {
                matches!(
                    f.surface,
                    SurfaceKind::Cylinder {
                        is_internal: true,
                        ..
                    }
                )
            })
            .count();
        let ext_cyl_count = doc
            .faces
            .iter()
            .filter(|f| {
                matches!(
                    f.surface,
                    SurfaceKind::Cylinder {
                        is_internal: false,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(
            hole_count, 3,
            "[{slug}] expected 3 extracted internal STL holes"
        );
        assert!(
            ext_cyl_count >= 1,
            "[{slug}] expected >= 1 extracted external rounded-end cylinder"
        );

        let last_op_idx = proj.setups[0].operations.len() - 1;
        let (_, contour_tp) = cache
            .get_for_operation(&proj, 0, last_op_idx, 1)
            .expect("contour op cached");
        let arc_count = contour_tp
            .segments_wcs
            .iter()
            .filter(|s| matches!(s.motion, SegmentMotion3D::Arc { .. }))
            .count();
        assert!(
            arc_count >= 2,
            "[{slug}] expected exact circular arc segments on STL outer silhouette, got {arc_count}"
        );
        assert!(
            contour_tp.tab_markers_wcs.len() >= 4,
            "[{slug}] expected >= 4 holding tabs, got {}",
            contour_tp.tab_markers_wcs.len()
        );
    }

    // 3. chip-sim stock simulation: 0 critical errors, 0 rapid collisions, 0 gouges
    let mut sim_req = SetupSimRequest::new(&proj, 0, &doc, 1, &cache);
    sim_req.engine = engine;
    sim_req.backend_choice = SimComputeBackendChoice::Cpu;
    sim_req.resolution = SimResolution::Standard;
    sim_req.verify_config = SimVerificationConfig {
        gouge_tol_mm: 0.15,
        ..SimVerificationConfig::default()
    };
    let sim = simulate_project_setup(&sim_req)
        .unwrap_or_else(|e| panic!("[{slug}] ({engine:?}) chip-sim failed: {e}"));

    assert_eq!(
        sim.critical_error_count(),
        0,
        "[{slug}] ({engine:?}) critical simulation diagnostics: {:#?}",
        sim.diagnostics
    );
    assert!(
        sim.passed(),
        "[{slug}] ({engine:?}) simulation did not pass: {:#?}",
        sim.diagnostics
    );
    assert!(
        sim.removed_volume_mm3 > 100.0,
        "[{slug}] ({engine:?}) expected substantial material removal, got {:.2} mm^3",
        sim.removed_volume_mm3
    );
    if let Some(ref err_rep) = sim.error_report {
        eprintln!(
            "[{slug}] ({engine:?}) removed={:.1}mm^3, max_gouge={:.4}mm at {:?}, gouge_vol={:.3}mm^3, rms={:.4}mm",
            sim.removed_volume_mm3,
            err_rep.max_gouge_mm,
            err_rep.max_gouge_location_wcs,
            err_rep.gouge_volume_mm3,
            err_rep.rms_error_mm,
        );
        if engine == SimEngineKind::TriDexel {
            assert!(
                err_rep.max_gouge_mm <= 0.15,
                "[{slug}] ({engine:?}) max_gouge_mm {:.4} exceeded 0.15 mm at {:?}",
                err_rep.max_gouge_mm,
                err_rep.max_gouge_location_wcs
            );
        }
    }
}

#[test]
fn vertical_wall_bar_rounding_simulates_cleanly_heightmap_and_tridexel() {
    verify_sample_end_to_end(SampleId::VerticalWallBarRounding, SimEngineKind::Heightmap);
    verify_sample_end_to_end(SampleId::VerticalWallBarRounding, SimEngineKind::TriDexel);
}

#[test]
fn stl_prismatic_25d_simulates_cleanly_heightmap_and_tridexel() {
    verify_sample_end_to_end(SampleId::StlPrismatic25d, SimEngineKind::Heightmap);
    verify_sample_end_to_end(SampleId::StlPrismatic25d, SimEngineKind::TriDexel);
}
