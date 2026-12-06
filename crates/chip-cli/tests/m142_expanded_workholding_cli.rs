#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! End-to-end CLI tests for Phase 37 / Milestone 142 expanded workholding fixtures:
//! - `workholding add-vise --preset inception-low-profile --jaw-mode step-smooth-3mm`
//! - `workholding add-vblock`
//! - `workholding add-parallels`
//! - `workholding add-block-123`
//! - `workholding soft-jaws --bolt-pattern inception-low-profile`
//! - `workholding list --json` telemetry

use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use chip_cam::{
    Block123Layout, Block123Orientation, Block123Standard, FixtureKind, InceptionJawMode,
    ParallelsPreset, VBlockAxis, VBlockStockProfile, VisePreset,
};
use chip_cli::run_from_args;
use chip_project::ProjectDocument;
use serde_json::Value;

struct ScopedTempDir(PathBuf);

impl ScopedTempDir {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "chipcutter_m142_cli_{tag}_{}_{}",
            std::process::id(),
            id
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }
}

impl Drop for ScopedTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run_ok_json(args: &[&str]) -> Value {
    let mut argv = vec!["chipcutter"];
    argv.extend_from_slice(args);
    let out = run_from_args(argv);
    assert_eq!(
        out.exit_code, 0,
        "command {:?} failed (exit {}):\nstdout:\n{}\nstderr:\n{}",
        args, out.exit_code, out.stdout, out.stderr
    );
    serde_json::from_str(&out.stdout)
        .unwrap_or_else(|e| panic!("invalid JSON from {:?}: {e}\nstdout:\n{}", args, out.stdout))
}

#[test]
fn cli_expanded_workholding_subcommands_roundtrip_and_validate() {
    let dir = ScopedTempDir::new("fixtures");
    let proj_path = dir.0.join("expanded.chip.toml");
    let proj_str = proj_path.to_string_lossy().into_owned();

    // 1. Create a pure-2D project with fixed-box stock 80 x 60 x 20 mm
    let _ = run_ok_json(&[
        "project",
        "new",
        &proj_str,
        "--name",
        "M142 Expanded Workholding CLI",
        "--json",
    ]);
    let _ = run_ok_json(&[
        "setup",
        "set-stock",
        &proj_str,
        "--mode",
        "fixed-box",
        "--x",
        "80",
        "--y",
        "60",
        "--z",
        "20",
        "--json",
    ]);

    // 2. Add Inception Low Profile Vise with reversible 3 mm step smooth jaws
    let vise_json = run_ok_json(&[
        "workholding",
        "add-vise",
        &proj_str,
        "--preset",
        "inception-low-profile",
        "--jaw-mode",
        "step-smooth-3mm",
        "--include-body",
        "true",
        "--json",
    ]);
    assert_eq!(vise_json["kind"], "Low-Pro Vise");
    assert!(vise_json["triangle_count"].as_u64().unwrap_or(0) > 0);

    // 3. Add Precision V-Block with overhead bridge clamp
    let vb_json = run_ok_json(&[
        "workholding",
        "add-vblock",
        &proj_str,
        "--axis",
        "x",
        "--v-angle",
        "90",
        "--pair-count",
        "2",
        "--stock-profile",
        "round",
        "--bridge-clamp",
        "--json",
    ]);
    assert_eq!(vb_json["kind"], "V-Block");
    assert!(vb_json["triangle_count"].as_u64().unwrap_or(0) > 0);

    // 4. Add matched machinist parallels
    let par_json = run_ok_json(&[
        "workholding",
        "add-parallels",
        &proj_str,
        "--preset",
        "thin-3mm",
        "--axis",
        "y",
        "--json",
    ]);
    assert_eq!(par_json["kind"], "Parallels");
    assert!(par_json["triangle_count"].as_u64().unwrap_or(0) > 0);

    // 5. Add metric 1-2-3 setup blocks in explicit riser-pair layout (2-up orientation)
    let b123_json = run_ok_json(&[
        "workholding",
        "add-block-123",
        &proj_str,
        "--standard",
        "metric",
        "--orientation",
        "2-up",
        "--layout",
        "riser-pair",
        "--pair-spacing",
        "72",
        "--json",
    ]);
    assert_eq!(b123_json["kind"], "1-2-3 Block");
    assert!(b123_json["triangle_count"].as_u64().unwrap_or(0) > 0);

    // 5b. Add an individual 1-2-3 setup block using default layout (`single`)
    let b123_single_json = run_ok_json(&[
        "workholding",
        "add-block-123",
        &proj_str,
        "--x",
        "45",
        "--y",
        "-20",
        "--json",
    ]);
    assert_eq!(b123_single_json["kind"], "1-2-3 Block");
    assert_eq!(b123_single_json["triangle_count"].as_u64(), Some(12));

    // 6. Inspect via `workholding list --json`
    let list_json = run_ok_json(&["workholding", "list", &proj_str, "--json"]);
    let fixtures = list_json["setups"][0]["fixtures"].as_array().unwrap();
    assert_eq!(fixtures.len(), 5);
    assert_eq!(fixtures[0]["vise_preset"], "inception_low_profile");
    assert_eq!(fixtures[0]["jaw_mode"], "step_smooth_3mm");
    assert_eq!(fixtures[0]["max_jaw_opening_mm"], 128.0);
    assert!(fixtures[1]["vblock_v_vertex_z_wcs_mm"].is_number());
    assert!(fixtures[2]["parallels_elevation_mm"].as_f64().unwrap() >= 23.9);
    assert!((fixtures[3]["block_123_height_mm"].as_f64().unwrap() - 50.0).abs() < 1e-6);

    // 7. Reload saved `.chip.toml` and verify persisted model structs
    let reloaded = ProjectDocument::load_from_path(&proj_path).expect("reload project");
    let setup = &reloaded.setups[0];
    assert_eq!(setup.fixtures.len(), 5);
    match &setup.fixtures[0].kind {
        FixtureKind::ViseJaws {
            preset,
            jaw_mode,
            include_vise_body,
            jaw_width,
            step_shelf_depth,
            max_jaw_opening,
            ..
        } => {
            assert_eq!(*preset, VisePreset::InceptionLowProfile);
            assert_eq!(*jaw_mode, InceptionJawMode::StepSmooth3mm);
            assert!(*include_vise_body);
            assert!((jaw_width.value_mm - 75.0).abs() < 1e-6);
            assert!((step_shelf_depth.value_mm - 3.0).abs() < 1e-6);
            assert!((max_jaw_opening.value_mm - 128.0).abs() < 1e-6);
        }
        other => panic!("expected ViseJaws, got {other:?}"),
    }
    match &setup.fixtures[1].kind {
        FixtureKind::VBlock(spec) => {
            assert_eq!(spec.axis, VBlockAxis::X);
            assert_eq!(spec.pair_count, 2);
            assert_eq!(spec.stock_profile, VBlockStockProfile::RoundBar);
            assert!(spec.include_bridge_clamp);
        }
        other => panic!("expected VBlock, got {other:?}"),
    }
    match &setup.fixtures[2].kind {
        FixtureKind::ParallelsPair(spec) => {
            assert_eq!(spec.preset, ParallelsPreset::Thin3mm);
            assert!(spec.auto_space_to_stock);
        }
        other => panic!("expected ParallelsPair, got {other:?}"),
    }
    match &setup.fixtures[3].kind {
        FixtureKind::SetupBlock123(spec) => {
            assert_eq!(spec.standard, Block123Standard::Metric255075);
            assert_eq!(spec.orientation, Block123Orientation::OnEdge2Up);
            assert_eq!(spec.layout, Block123Layout::RiserPair);
        }
        other => panic!("expected SetupBlock123, got {other:?}"),
    }
    match &setup.fixtures[4].kind {
        FixtureKind::SetupBlock123(spec) => {
            assert_eq!(spec.standard, Block123Standard::Imperial123);
            assert_eq!(spec.orientation, Block123Orientation::Flat1Up);
            assert_eq!(spec.layout, Block123Layout::Single);
            assert!((spec.anchor_xy[0].value_mm - 45.0).abs() < 1e-6);
            assert!((spec.anchor_xy[1].value_mm - (-20.0)).abs() < 1e-6);
        }
        other => panic!("expected SetupBlock123, got {other:?}"),
    }

    // 8. Expand stock wider than 128 mm and verify `validate --json` fails with jaw capacity error
    let _ = run_ok_json(&[
        "setup",
        "set-stock",
        &proj_str,
        "--mode",
        "fixed-box",
        "--x",
        "80",
        "--y",
        "145",
        "--z",
        "20",
        "--json",
    ]);
    let val_out = run_from_args(["chipcutter", "validate", &proj_str, "--json"]);
    assert_ne!(val_out.exit_code, 0, "oversized stock must fail validate");
    assert!(
        val_out.stdout.contains("jaw opening"),
        "expected jaw opening error in validate JSON:\n{}",
        val_out.stdout
    );
}

#[test]
fn cli_soft_jaws_accepts_inception_low_profile_bolt_pattern() {
    let dir = ScopedTempDir::new("soft_jaws");
    let step_path = dir.0.join("sample.step");
    let proj_path = dir.0.join("sample.chip.toml");
    let stl_dir = dir.0.join("stls");

    let step_str = step_path.to_string_lossy().into_owned();
    let proj_str = proj_path.to_string_lossy().into_owned();
    let stl_str = stl_dir.to_string_lossy().into_owned();

    let gen_out = run_from_args([
        "chipcutter",
        "generate-sample-step",
        &step_str,
        "--project-out",
        &proj_str,
    ]);
    assert_eq!(gen_out.exit_code, 0, "stderr: {}", gen_out.stderr);

    let sj = run_ok_json(&[
        "workholding",
        "soft-jaws",
        &proj_str,
        "--bolt-pattern",
        "inception-low-profile",
        "--jaw-width",
        "75",
        "--jaw-height",
        "20",
        "--export-stl-dir",
        &stl_str,
        "--json",
    ]);
    assert!(sj["fixed_jaw_triangles"].as_u64().unwrap_or(0) > 0);
    assert!(sj["movable_jaw_triangles"].as_u64().unwrap_or(0) > 0);
    assert!(stl_dir.join("fixed_jaw.stl").is_file());
    assert!(stl_dir.join("movable_jaw.stl").is_file());
}
