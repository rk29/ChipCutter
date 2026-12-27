#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! End-to-end `chip-sim` stock-simulation and shared holding-tab verification for all 4 Phase 47
//! built-in showcase samples (`sheet-nesting-shared-tabs`, `mirrored-pair-brackets`,
//! `batch-rectangular-array`, `polar-radial-array`).

use chip_cad::{CadDocument, load_model_bytes_cad_doc};
use chip_demos::{SampleBuildContext, SampleId};
use chip_project::{
    CommandOutcome, ProjectCommand, ProjectSession, QueryContext, SetupSimRequest, ToolpathCache,
    compute_sha256_hex, generate_project_blocking_with_parts, load_project_part_cads,
    simulate_project_setup_with_parts, validate_project_with_parts,
};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution, SimVerificationConfig};
use chip_tools::default_starter_tool_library;

fn verify_phase47_sample_end_to_end(sample_id: SampleId, expect_shared_bridges: bool) {
    let spec = sample_id.spec();
    let slug = spec.canonical_slug;
    let bytes = sample_id
        .generate_asset_bytes()
        .unwrap()
        .expect("Phase 47 showcase sample has STEP asset bytes");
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

    let part_cads = load_project_part_cads(&proj, None).unwrap();

    // 1. Project validation (0 errors, 0 warnings)
    let val = validate_project_with_parts(&proj, None, Some(&part_cads));
    assert!(
        val.diagnostics.is_empty(),
        "[{slug}] unexpected validation diagnostics: {:?}",
        val.diagnostics
    );

    // 2. If sheet-nested, verify re-nesting metrics deterministically
    if let Some(nest_spec) = proj.setups[0].sheet_nest.clone() {
        let mut session = ProjectSession::new(proj.clone());
        let ctx = QueryContext::empty().with_cad_docs(&part_cads);
        let rep = match session
            .execute_with_context(
                ProjectCommand::NestSetupSheet {
                    setup_idx: 0,
                    spec: Box::new(nest_spec),
                },
                &ctx,
            )
            .unwrap()
        {
            CommandOutcome::SetupSheetNested { report, .. } => report,
            other => panic!("expected SetupSheetNested, got {other:?}"),
        };
        assert_eq!(rep.placed_count, 5, "[{slug}] expected 5 nested parts");
        assert!(
            rep.unplaced_overflow.is_empty(),
            "[{slug}] unexpected unplaced overflow: {:?}",
            rep.unplaced_overflow
        );
        assert!(
            !rep.shared_tab_pairs.is_empty(),
            "[{slug}] expected >= 1 shared_tab_pairs in sheet nest report"
        );
        eprintln!(
            "[{slug}] sheet_nest: placed={}, utilization={:.1}%, shared_tab_pairs={}",
            rep.placed_count,
            rep.utilization_pct,
            rep.shared_tab_pairs.len()
        );
    }

    // 3. Toolpath generation (0 errors across all operations)
    let mut cache = ToolpathCache::new(32);
    let gen_rep = generate_project_blocking_with_parts(&mut proj, &part_cads, None, &mut cache, 1);
    assert!(
        gen_rep.is_ok(),
        "[{slug}] toolpath generation errors: {:?}",
        gen_rep.errors
    );

    let last_op_idx = proj.setups[0].operations.len() - 1;
    let (_, contour_tp) = cache
        .get_for_operation(&proj, 0, last_op_idx, 1)
        .expect("contour operation toolpath cached");
    let shared_markers: Vec<_> = contour_tp
        .tab_markers_wcs
        .iter()
        .filter(|m| m.is_shared_bridge)
        .collect();
    let total_tabs = contour_tp.tab_markers_wcs.len();
    eprintln!(
        "[{slug}] placements={}, ops={}, total_tabs={}, shared_bridges={}",
        proj.setups[0].part_placements.len(),
        proj.setups[0].operations.len(),
        total_tabs,
        shared_markers.len()
    );
    if expect_shared_bridges {
        assert!(
            !shared_markers.is_empty(),
            "[{slug}] expected > 0 shared-bridge TabMarker3D entries (all markers: {total_tabs})"
        );
    } else {
        assert!(
            total_tabs >= 6,
            "[{slug}] expected >= 6 holding tab markers, got {total_tabs}"
        );
    }

    // 4. chip-sim heightmap stock simulation: 0 critical errors, 0 rapid collisions, 0 gouges
    let empty_doc = CadDocument::empty();
    let mut sim_req = SetupSimRequest::new(&proj, 0, &empty_doc, 1, &cache);
    sim_req.engine = SimEngineKind::Heightmap;
    sim_req.backend_choice = SimComputeBackendChoice::Cpu;
    sim_req.resolution = SimResolution::Fine;
    sim_req.verify_config = SimVerificationConfig {
        gouge_tol_mm: 0.15,
        ..SimVerificationConfig::default()
    };
    let sim = simulate_project_setup_with_parts(&sim_req, &part_cads)
        .unwrap_or_else(|e| panic!("[{slug}] chip-sim failed: {e}"));

    assert_eq!(
        sim.critical_error_count(),
        0,
        "[{slug}] critical simulation diagnostics: {:#?}",
        sim.diagnostics
    );
    assert!(
        sim.passed(),
        "[{slug}] simulation did not pass: {:#?}",
        sim.diagnostics
    );
    if let Some(ref err_rep) = sim.error_report {
        eprintln!(
            "[{slug}] sim: max_gouge={:.4}mm at {:?}, gouge_vol={:.3}mm^3, diag_count={}",
            err_rep.max_gouge_mm,
            err_rep.max_gouge_location_wcs,
            err_rep.gouge_volume_mm3,
            sim.diagnostics.len()
        );
        for d in &sim.diagnostics {
            eprintln!("  diag: {:?}", d);
        }
        assert!(
            err_rep.max_gouge_mm <= 0.15,
            "[{slug}] max_gouge_mm {:.4} exceeded 0.15 mm",
            err_rep.max_gouge_mm
        );
    }

    // 5. Verify every shared holding bridge remains intact in simulated stock
    for (idx, m) in shared_markers.iter().enumerate() {
        let bottom_z = m.center_wcs.z;
        let expected_top_z = bottom_z + m.height_mm;
        let center_z = sim
            .final_stock
            .sample_stock_z(m.center_wcs.x, m.center_wcs.y)
            .unwrap_or_else(|| {
                panic!(
                    "[{slug}] shared bridge #{idx} at ({:.2}, {:.2}) fell outside simulated stock",
                    m.center_wcs.x, m.center_wcs.y
                )
            });
        assert!(
            center_z >= expected_top_z - 0.15,
            "[{slug}] shared bridge #{idx} at ({:.2}, {:.2}) was severed! stock Z={center_z:.3} < {:.3}",
            m.center_wcs.x,
            m.center_wcs.y,
            expected_top_z - 0.15
        );
    }
}

#[test]
fn phase47_sheet_nesting_shared_tabs_simulates_cleanly_with_intact_bridges() {
    verify_phase47_sample_end_to_end(SampleId::SheetNestingSharedTabs, true);
}

#[test]
fn phase47_mirrored_pair_brackets_simulates_cleanly_with_intact_bridges() {
    verify_phase47_sample_end_to_end(SampleId::MirroredPairBrackets, true);
}

#[test]
fn phase47_batch_rectangular_array_simulates_cleanly_with_intact_bridges() {
    verify_phase47_sample_end_to_end(SampleId::BatchRectangularArray, true);
}

#[test]
fn phase47_polar_radial_array_simulates_cleanly() {
    verify_phase47_sample_end_to_end(SampleId::PolarRadialArray, false);
}
