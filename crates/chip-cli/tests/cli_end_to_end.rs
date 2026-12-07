#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use chip_cad::{CadKernel, MonstertruckKernel};
use chip_math::DEFAULT_TESS_CHORD_TOL_MM;
use chip_project::{ProjectDocument, compute_sha256_hex};
use chip_tools::default_starter_tool_library;

fn cli_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_chipcutter"))
}

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

/// Reads a checked-in golden snapshot normalizing CRLF -> LF so byte-for-byte
/// comparisons stay platform-independent even on Windows `core.autocrlf=true` checkouts.
fn read_golden_normalized(path: &Path) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("missing golden file {}: {e}", path.display()))
        .replace("\r\n", "\n")
}

struct TempTestDir(PathBuf);

impl TempTestDir {
    fn new(tag: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "chipcutter_m5_e2e_{tag}_{}_{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn golden_gcode_snapshots_and_chipz_portable_build_match_byte_for_byte() {
    let tmp = TempTestDir::new("golden_and_chipz");
    let step_path = tmp.path().join("torture.step");
    let proj_path = tmp.path().join("torture.chip.toml");

    // 1. Author the seeded CAM Torture Block STEP + .chip.toml via headless CLI
    let gen_out = Command::new(cli_bin())
        .args([
            "generate-sample-step",
            step_path.to_str().unwrap(),
            "--cam-torture",
            "--project-out",
            proj_path.to_str().unwrap(),
        ])
        .output()
        .expect("run generate-sample-step");
    assert!(
        gen_out.status.success(),
        "generate-sample-step failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&gen_out.stdout),
        String::from_utf8_lossy(&gen_out.stderr)
    );

    // 2. Build Grbl (manual tool-change split) and compare byte-for-byte with golden snapshots
    let grbl_out_dir = tmp.path().join("out_grbl");
    let build_grbl = Command::new(cli_bin())
        .args([
            "build",
            proj_path.to_str().unwrap(),
            "-o",
            grbl_out_dir.to_str().unwrap(),
            "--post",
            "grbl",
        ])
        .output()
        .expect("run build --post grbl");
    assert!(
        build_grbl.status.success(),
        "build --post grbl failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build_grbl.stdout),
        String::from_utf8_lossy(&build_grbl.stderr)
    );

    let expected_grbl_files = [
        "torture_01_T7_38mm_3_insert_apkt_face.nc",
        "torture_02_T1_6mm_3fl_carbide_flat_end.nc",
        "torture_03_T6_6_0mm_118_carbide_stub_d.nc",
        "torture_04_T5_6mm_90_carbide_chamfer_s.nc",
    ];
    for fname in expected_grbl_files {
        let actual = std::fs::read_to_string(grbl_out_dir.join(fname))
            .unwrap_or_else(|e| panic!("missing emitted Grbl file {fname}: {e}"));
        let golden = read_golden_normalized(&golden_dir().join("grbl").join(fname));
        assert_eq!(
            actual, golden,
            "emitted Grbl file '{fname}' drifted from golden snapshot"
        );
    }
    assert!(grbl_out_dir.join("build_summary.json").is_file());

    // 3. Build LinuxCNC RS274NGC (single ATC file) and compare byte-for-byte with golden snapshot
    let lcnc_out_dir = tmp.path().join("out_linuxcnc");
    let build_lcnc = Command::new(cli_bin())
        .args([
            "build",
            proj_path.to_str().unwrap(),
            "-o",
            lcnc_out_dir.to_str().unwrap(),
            "--post",
            "linuxcnc",
        ])
        .output()
        .expect("run build --post linuxcnc");
    assert!(
        build_lcnc.status.success(),
        "build --post linuxcnc failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build_lcnc.stdout),
        String::from_utf8_lossy(&build_lcnc.stderr)
    );

    let golden_lcnc = read_golden_normalized(&golden_dir().join("linuxcnc/torture.ngc"));
    let actual_lcnc =
        std::fs::read_to_string(lcnc_out_dir.join("torture.ngc")).expect("read actual torture.ngc");
    assert_eq!(
        actual_lcnc, golden_lcnc,
        "emitted LinuxCNC 'torture.ngc' drifted from golden snapshot"
    );

    // 4. Pack `.chipz` into an isolated directory with NO external `.step` file, then validate & build directly from `.chipz`!
    let isolated_dir = tmp.path().join("isolated_bundle");
    std::fs::create_dir_all(&isolated_dir).unwrap();
    let chipz_path = isolated_dir.join("torture.chipz");

    let pack_out = Command::new(cli_bin())
        .args([
            "bundle",
            "pack",
            proj_path.to_str().unwrap(),
            "-o",
            chipz_path.to_str().unwrap(),
        ])
        .output()
        .expect("run bundle pack");
    assert!(
        pack_out.status.success(),
        "bundle pack failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&pack_out.stdout),
        String::from_utf8_lossy(&pack_out.stderr)
    );
    assert!(chipz_path.is_file());

    // Validate `--generate` directly against the isolated `.chipz`
    let val_chipz = Command::new(cli_bin())
        .args(["validate", "--generate", chipz_path.to_str().unwrap()])
        .output()
        .expect("run validate --generate on .chipz");
    assert!(
        val_chipz.status.success(),
        "validate --generate on .chipz failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&val_chipz.stdout),
        String::from_utf8_lossy(&val_chipz.stderr)
    );

    // Build directly from the isolated `.chipz` and prove byte-for-byte identical G-code!
    let chipz_build_dir = tmp.path().join("out_from_chipz");
    let build_chipz = Command::new(cli_bin())
        .args([
            "build",
            chipz_path.to_str().unwrap(),
            "-o",
            chipz_build_dir.to_str().unwrap(),
            "--post",
            "linuxcnc",
        ])
        .output()
        .expect("run build on .chipz");
    assert!(
        build_chipz.status.success(),
        "build on .chipz failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build_chipz.stdout),
        String::from_utf8_lossy(&build_chipz.stderr)
    );
    let chipz_lcnc = std::fs::read_to_string(chipz_build_dir.join("torture.ngc"))
        .expect("read torture.ngc built from .chipz");
    assert_eq!(
        chipz_lcnc, golden_lcnc,
        "G-code built from isolated .chipz must match golden LinuxCNC G-code byte-for-byte"
    );

    // Also verify `bundle unpack` extracts `project.chip.toml` and `models/` cleanly
    let unpacked_dir = tmp.path().join("unpacked_bundle");
    let unpack_out = Command::new(cli_bin())
        .args([
            "bundle",
            "unpack",
            chipz_path.to_str().unwrap(),
            "-o",
            unpacked_dir.to_str().unwrap(),
        ])
        .output()
        .expect("run bundle unpack");
    assert!(unpack_out.status.success());
    assert!(unpacked_dir.join("project.chip.toml").is_file());
    assert!(unpacked_dir.join("models").is_dir());
}

#[test]
fn v2_golden_adaptive_rest_and_two_tool_vcarve_snapshots_match_byte_for_byte() {
    use chip_demos::{build_adaptive_rest_demo_project, build_vcarve_sign_and_inlay_demo_project};
    use chip_fixtures::sample_cam_torture_block_step;

    let tmp = TempTestDir::new("v2_goldens");
    let starter = default_starter_tool_library();
    let update_goldens = std::env::var_os("UPDATE_V2_GOLDENS").is_some();

    // 1. v2 Golden A: 2D Adaptive Roughing + 2D Rest Cleanup (`linuxcnc/v2_adaptive_rest.ngc`)
    let step_str = sample_cam_torture_block_step().unwrap();
    let step_path = tmp.path().join("torture.step");
    std::fs::write(&step_path, step_str.as_bytes()).unwrap();
    let cad_doc = MonstertruckKernel
        .load_step_bytes(
            "torture.step",
            step_str.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    let mut adap_proj = build_adaptive_rest_demo_project(
        &cad_doc,
        "torture.step".to_string(),
        &compute_sha256_hex(step_str.as_bytes()),
        &starter.tools,
    );
    for op in &mut adap_proj.setups[0].operations {
        if op.id == "op_3_open_shoulder_adaptive" {
            op.suppressed = true;
        }
    }
    let adap_toml = tmp.path().join("v2_adaptive_rest.chip.toml");
    adap_proj.save_to_path(&adap_toml).unwrap();

    let adap_out = tmp.path().join("out_adap_lcnc");
    let adap_res = Command::new(cli_bin())
        .args([
            "build",
            adap_toml.to_str().unwrap(),
            "-o",
            adap_out.to_str().unwrap(),
            "--post",
            "linuxcnc",
        ])
        .output()
        .expect("build v2_adaptive_rest");
    assert!(
        adap_res.status.success(),
        "v2_adaptive_rest build failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&adap_res.stdout),
        String::from_utf8_lossy(&adap_res.stderr)
    );
    let actual_adap = std::fs::read_to_string(adap_out.join("v2_adaptive_rest.ngc")).unwrap();
    let golden_adap_path = golden_dir().join("linuxcnc/v2_adaptive_rest.ngc");
    if update_goldens {
        std::fs::write(&golden_adap_path, &actual_adap).unwrap();
    }
    let expected_adap = read_golden_normalized(&golden_adap_path);
    assert_eq!(
        actual_adap, expected_adap,
        "v2_adaptive_rest.ngc drifted from golden snapshot"
    );

    // 2. v2 Golden B: Two-Tool V-Inlay Male Plug (`grbl` split files `T1` Stage 1 + `T8` Stage 2)
    let mut vcarve_proj = build_vcarve_sign_and_inlay_demo_project(&starter.tools);
    vcarve_proj.setups.remove(0);
    let vcarve_toml = tmp.path().join("v2_inlay.chip.toml");
    vcarve_proj.save_to_path(&vcarve_toml).unwrap();

    let vc_out = tmp.path().join("out_vc_grbl");
    let vc_res = Command::new(cli_bin())
        .args([
            "build",
            vcarve_toml.to_str().unwrap(),
            "-o",
            vc_out.to_str().unwrap(),
            "--post",
            "grbl",
        ])
        .output()
        .expect("build v2_inlay");
    assert!(
        vc_res.status.success(),
        "v2_inlay build failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&vc_res.stdout),
        String::from_utf8_lossy(&vc_res.stderr)
    );

    let v2_grbl_files = [
        "v2_inlay_01_T1_6mm_3fl_carbide_flat_end.nc",
        "v2_inlay_02_T8_6mm_60_carbide_engraving.nc",
    ];
    for fname in v2_grbl_files {
        let actual = std::fs::read_to_string(vc_out.join(fname)).unwrap_or_else(|e| {
            panic!(
                "missing emitted v2 Grbl file {fname} ({e}); stdout:\n{}",
                String::from_utf8_lossy(&vc_res.stdout)
            )
        });
        let gpath = golden_dir().join("grbl").join(fname);
        if update_goldens {
            std::fs::write(&gpath, &actual).unwrap();
        }
        let expected = read_golden_normalized(&gpath);
        assert_eq!(actual, expected, "{fname} drifted from golden snapshot");
    }
}

#[test]
fn v3_golden_3axis_mesh_surfacing_snapshots_match_byte_for_byte() {
    use chip_cam::{
        HeightReference, HeightSpec, MachiningBoundaryMode, Operation, OperationKind,
        ParallelCutDirection, StrategyParams, ToolContainmentMode,
    };
    use chip_demos::build_sculpted_mesh_dome_project;
    use chip_fixtures::sample_sculpted_dome_stl_bytes;
    use chip_math::ParamLength;

    let tmp = TempTestDir::new("v3_goldens");
    let starter = default_starter_tool_library();
    let update_goldens = std::env::var_os("UPDATE_V3_GOLDENS").is_some();

    let stl_bytes = sample_sculpted_dome_stl_bytes();
    let stl_path = tmp.path().join("sculpted_dome.stl");
    std::fs::write(&stl_path, &stl_bytes).unwrap();
    let sha = compute_sha256_hex(&stl_bytes);

    let mut proj =
        build_sculpted_mesh_dome_project("sculpted_dome.stl".to_string(), &sha, &starter.tools);
    // Replace Op 2 (Waterline) with a crisp 3D Parallel Raster finish pass so this golden exercises
    // Adaptive3D + Parallel3D + Pencil3D together while keeping golden files concise and deterministic.
    let ball_6_id = proj.setups[0].operations[1].tool_id.clone();
    let ball_6_preset = proj.setups[0].operations[1].preset_id.clone();
    let mut op_par = Operation::new(
        "op_2_parallel_3d",
        "3D Parallel Finish",
        OperationKind::Parallel3D,
    );
    op_par.tool_id = ball_6_id;
    op_par.preset_id = ball_6_preset;
    op_par.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -25.0);
    if let StrategyParams::Parallel3D(p) = op_par.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::ModelSilhouette;
        p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
        p.use_cusp_height = false;
        p.stepover = ParamLength::from_mm(3.0);
        p.pass_angle_deg = 0.0;
        p.cut_direction = ParallelCutDirection::ZigZag;
    }
    proj.setups[0].operations[1] = op_par;
    // Keep Adaptive3D coarse enough for compact deterministic golden snapshots
    if let StrategyParams::Adaptive3D(p) = proj.setups[0].operations[0].strategy_mut() {
        p.max_roughing_stepdown = ParamLength::from_mm(8.0);
        p.fine_stepdown = ParamLength::from_mm(4.0);
        p.adaptive.optimal_load = ParamLength::from_mm(2.0);
    }

    let proj_toml = tmp.path().join("v3_mesh_dome_3axis.chip.toml");
    proj.save_to_path(&proj_toml).unwrap();

    // 1. LinuxCNC ATC single-file 3-axis golden (`linuxcnc/v3_mesh_dome_3axis.ngc`)
    let lcnc_out = tmp.path().join("out_v3_lcnc");
    let lcnc_res = Command::new(cli_bin())
        .args([
            "build",
            proj_toml.to_str().unwrap(),
            "-o",
            lcnc_out.to_str().unwrap(),
            "--post",
            "linuxcnc",
        ])
        .output()
        .expect("build v3_mesh_dome_3axis linuxcnc");
    assert!(
        lcnc_res.status.success(),
        "v3 LinuxCNC build failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&lcnc_res.stdout),
        String::from_utf8_lossy(&lcnc_res.stderr)
    );
    let actual_lcnc = std::fs::read_to_string(lcnc_out.join("v3_mesh_dome_3axis.ngc")).unwrap();
    let golden_lcnc = golden_dir().join("linuxcnc/v3_mesh_dome_3axis.ngc");
    if update_goldens {
        std::fs::write(&golden_lcnc, &actual_lcnc).unwrap();
    }
    let expected_lcnc = read_golden_normalized(&golden_lcnc);
    assert_eq!(
        actual_lcnc, expected_lcnc,
        "v3_mesh_dome_3axis.ngc drifted from golden snapshot"
    );

    // 2. GRBL 3-tool split golden (`grbl/v3_mesh_dome_3axis_01..03`)
    let grbl_out = tmp.path().join("out_v3_grbl");
    let grbl_res = Command::new(cli_bin())
        .args([
            "build",
            proj_toml.to_str().unwrap(),
            "-o",
            grbl_out.to_str().unwrap(),
            "--post",
            "grbl",
        ])
        .output()
        .expect("build v3_mesh_dome_3axis grbl");
    assert!(
        grbl_res.status.success(),
        "v3 GRBL build failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&grbl_res.stdout),
        String::from_utf8_lossy(&grbl_res.stderr)
    );

    let mut nc_files: Vec<String> = std::fs::read_dir(&grbl_out)
        .unwrap()
        .filter_map(|e| {
            let name = e.ok()?.file_name().to_string_lossy().into_owned();
            name.ends_with(".nc").then_some(name)
        })
        .collect();
    nc_files.sort();
    assert_eq!(
        nc_files.len(),
        3,
        "Expected 3 split GRBL files (T1 Adaptive3D, T4 Parallel3D, T11 Pencil3D), got: {nc_files:?}"
    );
    for fname in nc_files {
        let actual = std::fs::read_to_string(grbl_out.join(&fname)).unwrap();
        let golden = golden_dir().join("grbl").join(&fname);
        if update_goldens {
            std::fs::write(&golden, &actual).unwrap();
        }
        let expected = read_golden_normalized(&golden);
        assert_eq!(actual, expected, "{fname} drifted from golden snapshot");
    }
}

#[test]
fn phase_5_v3_rotary_golden_gcode_snapshots_match_exact_expected_output() {
    use chip_cam::StrategyParams;
    use chip_demos::{
        build_rotary_helical_flute_project, build_rotary_shaft_preview_project,
        build_rotary_wrapped_engraving_project,
    };
    use chip_fixtures::{sample_helical_flute_shaft_stl_bytes, sample_rotary_shaft_stl_bytes};
    use chip_math::ParamLength;
    use chip_project::compute_sha256_hex;
    use chip_tools::default_starter_tool_library;

    let tmp = TempTestDir::new("phase5_v3_rotary_goldens");
    let update_goldens = std::env::var("CHIPCUTTER_UPDATE_GOLDENS").is_ok();
    let starter = default_starter_tool_library();

    // 1. Rotary Indexed Shaft (`linuxcnc_4axis`: continuous Z+X+A spiral + 4× Indexed 3+1 flats)
    let shaft_stl = sample_rotary_shaft_stl_bytes();
    std::fs::write(tmp.path().join("rotary_shaft.stl"), &shaft_stl).unwrap();
    let shaft_sha = compute_sha256_hex(&shaft_stl);
    let mut shaft_proj = build_rotary_shaft_preview_project(
        "rotary_shaft.stl".to_string(),
        &shaft_sha,
        &starter.tools,
    );
    // Keep golden snapshot compact while preserving full continuous spiral + 4 indexed faces
    shaft_proj.setups[0].operations[0].passes.multiple_depths = false;
    if let StrategyParams::Rotary2Linear(p) = shaft_proj.setups[0].operations[0].strategy_mut() {
        p.use_cusp_height = false;
        p.stepover = ParamLength::from_mm(8.0);
    }
    for op in &mut shaft_proj.setups[0].operations[1..] {
        op.passes.multiple_depths = false;
    }
    let shaft_toml = tmp.path().join("v3_rotary_indexed_shaft.chip.toml");
    shaft_proj.save_to_path(&shaft_toml).unwrap();

    let shaft_out = tmp.path().join("out_rotary_shaft");
    let shaft_res = Command::new(cli_bin())
        .args([
            "build",
            shaft_toml.to_str().unwrap(),
            "-o",
            shaft_out.to_str().unwrap(),
            "--post",
            "linuxcnc_4axis",
        ])
        .output()
        .expect("build v3_rotary_indexed_shaft");
    assert!(
        shaft_res.status.success(),
        "rotary shaft build failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&shaft_res.stdout),
        String::from_utf8_lossy(&shaft_res.stderr)
    );
    let actual_shaft =
        std::fs::read_to_string(shaft_out.join("v3_rotary_indexed_shaft.ngc")).unwrap();
    assert!(actual_shaft.contains("G93") && actual_shaft.contains("A90.000"));
    let golden_shaft = golden_dir().join("linuxcnc/v3_rotary_indexed_shaft.ngc");
    if update_goldens {
        std::fs::write(&golden_shaft, &actual_shaft).unwrap();
    }
    let expected_shaft = read_golden_normalized(&golden_shaft);
    assert_eq!(
        actual_shaft, expected_shaft,
        "v3_rotary_indexed_shaft.ngc drifted from golden snapshot"
    );

    // 2. Wrapped Rotary Engraving (`grbl_rotary_wrap`: Y-swapped, zero A motion words)
    let mut wrap_proj = build_rotary_wrapped_engraving_project(&starter.tools);
    // Keep the flute pocket op for a crisp single-file swapped-axis golden
    wrap_proj.setups[0].operations.remove(0);
    let wrap_toml = tmp.path().join("v3_rotary_wrapped.chip.toml");
    wrap_proj.save_to_path(&wrap_toml).unwrap();

    let wrap_out = tmp.path().join("out_rotary_wrap");
    let wrap_res = Command::new(cli_bin())
        .args([
            "build",
            wrap_toml.to_str().unwrap(),
            "-o",
            wrap_out.to_str().unwrap(),
            "--post",
            "grbl_rotary_wrap",
        ])
        .output()
        .expect("build v3_rotary_wrapped");
    assert!(
        wrap_res.status.success(),
        "rotary wrap build failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&wrap_res.stdout),
        String::from_utf8_lossy(&wrap_res.stderr)
    );
    let mut wrap_files: Vec<String> = std::fs::read_dir(&wrap_out)
        .unwrap()
        .filter_map(|e| {
            let name = e.ok()?.file_name().to_string_lossy().into_owned();
            name.ends_with(".nc").then_some(name)
        })
        .collect();
    wrap_files.sort();
    assert_eq!(wrap_files.len(), 1);
    let actual_wrap = std::fs::read_to_string(wrap_out.join(&wrap_files[0])).unwrap();
    assert!(
        actual_wrap.lines().all(|line| {
            let t = line.trim();
            t.starts_with('(')
                || t.starts_with(';')
                || !t.split_whitespace().any(|tok| tok.starts_with('A'))
        }),
        "grbl_rotary_wrap golden must contain zero A motion words"
    );
    let golden_wrap = golden_dir().join("grbl/v3_rotary_wrapped.nc");
    if update_goldens {
        std::fs::write(&golden_wrap, &actual_wrap).unwrap();
    }
    let expected_wrap = read_golden_normalized(&golden_wrap);
    assert_eq!(
        actual_wrap, expected_wrap,
        "v3_rotary_wrapped.nc drifted from golden snapshot"
    );

    // 3. Simultaneous 4-Axis Helical Flute (`grblhal_4axis`: simultaneous G93 G1 X Y Z A)
    let flute_stl = sample_helical_flute_shaft_stl_bytes();
    std::fs::write(tmp.path().join("helical_flute_shaft.stl"), &flute_stl).unwrap();
    let flute_sha = compute_sha256_hex(&flute_stl);
    let mut flute_proj = build_rotary_helical_flute_project(
        "helical_flute_shaft.stl".to_string(),
        &flute_sha,
        &starter.tools,
    );
    // Keep finishing pass with coarse stepover for a compact simultaneous 4-axis golden
    flute_proj.setups[0].operations.remove(0);
    if let StrategyParams::Rotary4AxisSim(p) = flute_proj.setups[0].operations[0].strategy_mut() {
        p.use_cusp_height = false;
        p.stepover = ParamLength::from_mm(12.0);
    }
    let flute_toml = tmp.path().join("v3_rotary_4axis_sim.chip.toml");
    flute_proj.save_to_path(&flute_toml).unwrap();

    let flute_out = tmp.path().join("out_rotary_4ax");
    let flute_res = Command::new(cli_bin())
        .args([
            "build",
            flute_toml.to_str().unwrap(),
            "-o",
            flute_out.to_str().unwrap(),
            "--post",
            "grblhal_4axis",
        ])
        .output()
        .expect("build v3_rotary_4axis_sim");
    assert!(
        flute_res.status.success(),
        "rotary 4-axis sim build failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&flute_res.stdout),
        String::from_utf8_lossy(&flute_res.stderr)
    );
    let actual_flute = std::fs::read_to_string(flute_out.join("v3_rotary_4axis_sim.nc")).unwrap();
    assert!(
        actual_flute.contains("G93")
            && actual_flute.lines().any(|l| {
                let t = l.trim();
                !t.starts_with('(')
                    && !t.starts_with(';')
                    && t.contains('X')
                    && t.contains('Y')
                    && t.contains('Z')
                    && t.contains('A')
                    && t.contains('F')
            }),
        "grblhal_4axis golden must emit simultaneous G93 X Y Z A F blocks"
    );
    let golden_flute = golden_dir().join("grbl/v3_rotary_4axis_sim.nc");
    if update_goldens {
        std::fs::write(&golden_flute, &actual_flute).unwrap();
    }
    let expected_flute = read_golden_normalized(&golden_flute);
    assert_eq!(
        actual_flute, expected_flute,
        "v3_rotary_4axis_sim.nc drifted from golden snapshot"
    );
}

#[test]
fn cli_transform_model_and_import_mesh_transform_flags_work_end_to_end() {
    use chip_fixtures::sample_sculpted_dome_stl_bytes;

    let tmp = TempTestDir::new("transform_model_m35");
    let stl_path = tmp.path().join("dome.stl");
    std::fs::write(&stl_path, sample_sculpted_dome_stl_bytes()).unwrap();

    // 1. `import-mesh` with orientation, scale, and placement flags
    let proj_path = tmp.path().join("dome_oriented.chip.toml");
    let imp = Command::new(cli_bin())
        .args([
            "import-mesh",
            stl_path.to_str().unwrap(),
            "-o",
            proj_path.to_str().unwrap(),
            "--mesh-units",
            "mm",
            "--y-up-to-z-up",
            "--scale",
            "1.5",
            "--center-xy",
            "--drop-z0",
        ])
        .output()
        .expect("import-mesh with transform flags");
    assert!(
        imp.status.success(),
        "import-mesh failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&imp.stdout),
        String::from_utf8_lossy(&imp.stderr)
    );
    let proj = ProjectDocument::load_from_path(&proj_path).unwrap();
    let xf = proj.models[0].transform;
    assert!((xf.rotate_deg[0] - 90.0).abs() < 1e-4, "xf={xf:?}");
    assert!((xf.scale[0] - 1.5).abs() < 1e-6, "xf={xf:?}");

    // 2. `transform-model` --fit-size-x 120 --center-xy --drop-z0
    let tr = Command::new(cli_bin())
        .args([
            "transform-model",
            proj_path.to_str().unwrap(),
            "--fit-size-x",
            "120",
            "--center-xy",
            "--drop-z0",
        ])
        .output()
        .expect("transform-model fit-size-x");
    assert!(
        tr.status.success(),
        "transform-model failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&tr.stdout),
        String::from_utf8_lossy(&tr.stderr)
    );
    let tr_stdout = String::from_utf8_lossy(&tr.stdout);
    assert!(
        tr_stdout.contains("120.00"),
        "expected fitted X size 120.00 in stdout:\n{tr_stdout}"
    );
}

#[test]
fn v4_golden_thread_milling_snapshots_and_tridexel_sim_match_byte_for_byte() {
    let tmp = TempTestDir::new("v4_thread_mill_goldens");
    let update_goldens = std::env::var("CHIPCUTTER_UPDATE_GOLDENS").is_ok();
    let step_path = tmp.path().join("18-threaded-manifold.step");
    let proj_path = tmp.path().join("v4_thread_mill.chip.toml");

    // 1. Generate starter STEP + seeded Thread Milling project via `--tutorial 18-thread-milling`
    let gen_out = Command::new(cli_bin())
        .args([
            "generate-sample-step",
            step_path.to_str().unwrap(),
            "--tutorial",
            "18-thread-milling",
            "--project-out",
            proj_path.to_str().unwrap(),
        ])
        .output()
        .expect("run generate-sample-step --tutorial 18-thread-milling");
    assert!(
        gen_out.status.success(),
        "generate-sample-step failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&gen_out.stdout),
        String::from_utf8_lossy(&gen_out.stderr)
    );

    // 2. Validate & generate all 6 operations
    let val_out = Command::new(cli_bin())
        .args(["validate", "--generate", proj_path.to_str().unwrap()])
        .output()
        .expect("run validate --generate on thread-mill project");
    assert!(
        val_out.status.success(),
        "validate --generate failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&val_out.stdout),
        String::from_utf8_lossy(&val_out.stderr)
    );

    // 3. Simulate cleanly (0 crashes) in BOTH Heightmap AND Tri-Dexel engines
    for engine in ["heightmap", "tri-dexel"] {
        let rep_path = tmp.path().join(format!("sim_{engine}.json"));
        let sim_out = Command::new(cli_bin())
            .args([
                "simulate",
                proj_path.to_str().unwrap(),
                "--engine",
                engine,
                "--resolution",
                "standard",
                "--tolerance",
                "0.05",
                "--report",
                rep_path.to_str().unwrap(),
            ])
            .output()
            .expect("run simulate on thread-mill project");
        assert!(
            sim_out.status.success(),
            "simulate --engine {engine} failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&sim_out.stdout),
            String::from_utf8_lossy(&sim_out.stderr)
        );
        let rep_json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&rep_path).unwrap()).unwrap();
        assert_eq!(
            rep_json["passed"], true,
            "thread-mill simulation ({engine}) must pass with 0 critical errors: {rep_json}"
        );
    }

    // 4. Build LinuxCNC ATC single-file golden (`linuxcnc/v4_thread_mill.ngc`)
    let lcnc_out = tmp.path().join("out_v4_lcnc");
    let lcnc_res = Command::new(cli_bin())
        .args([
            "build",
            proj_path.to_str().unwrap(),
            "-o",
            lcnc_out.to_str().unwrap(),
            "--post",
            "linuxcnc",
        ])
        .output()
        .expect("build v4_thread_mill linuxcnc");
    assert!(
        lcnc_res.status.success(),
        "v4 LinuxCNC build failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&lcnc_res.stdout),
        String::from_utf8_lossy(&lcnc_res.stderr)
    );
    let actual_lcnc = std::fs::read_to_string(lcnc_out.join("v4_thread_mill.ngc")).unwrap();
    assert!(
        actual_lcnc.contains("T9 M6\nG43 H9") && actual_lcnc.contains("T11 M6\nG43 H11"),
        "expected T9 and T11 thread mill tool changes in LinuxCNC output"
    );
    assert!(
        actual_lcnc
            .lines()
            .any(|l| l.starts_with("G3 ") && l.contains("Z") && l.contains("I")),
        "expected internal climb helical G3 arc with Z/I in LinuxCNC output"
    );
    assert!(
        actual_lcnc
            .lines()
            .any(|l| l.starts_with("G2 ") && l.contains("Z") && l.contains("I")),
        "expected external climb helical G2 arc with Z/I in LinuxCNC output"
    );
    let golden_lcnc = golden_dir().join("linuxcnc/v4_thread_mill.ngc");
    if update_goldens {
        std::fs::write(&golden_lcnc, &actual_lcnc).unwrap();
    }
    let expected_lcnc = read_golden_normalized(&golden_lcnc);
    assert_eq!(
        actual_lcnc, expected_lcnc,
        "v4_thread_mill.ngc drifted from golden snapshot"
    );

    // 5. Build GRBL split-by-tool goldens (`grbl/v4_thread_mill_*.nc`)
    let grbl_out = tmp.path().join("out_v4_grbl");
    let grbl_res = Command::new(cli_bin())
        .args([
            "build",
            proj_path.to_str().unwrap(),
            "-o",
            grbl_out.to_str().unwrap(),
            "--post",
            "grbl",
        ])
        .output()
        .expect("build v4_thread_mill grbl");
    assert!(
        grbl_res.status.success(),
        "v4 GRBL build failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&grbl_res.stdout),
        String::from_utf8_lossy(&grbl_res.stderr)
    );

    let mut nc_files: Vec<String> = std::fs::read_dir(&grbl_out)
        .unwrap()
        .filter_map(|e| {
            let name = e.ok()?.file_name().to_string_lossy().into_owned();
            name.ends_with(".nc").then_some(name)
        })
        .collect();
    nc_files.sort();
    assert_eq!(
        nc_files.len(),
        5,
        "Expected 5 split GRBL files (T7 Face, T1 Deck, T3 Bore, T9 Internal Thread, T11 External Thread), got: {nc_files:?}"
    );
    for fname in nc_files {
        let actual = std::fs::read_to_string(grbl_out.join(&fname)).unwrap();
        for (idx, line) in actual.lines().enumerate() {
            assert!(
                line.len() <= 80,
                "GRBL file {fname} line {} exceeds 80 chars ({}): {line}",
                idx + 1,
                line.len()
            );
        }
        let golden = golden_dir().join("grbl").join(&fname);
        if update_goldens {
            std::fs::write(&golden, &actual).unwrap();
        }
        let expected = read_golden_normalized(&golden);
        assert_eq!(actual, expected, "{fname} drifted from golden snapshot");
    }
}

#[test]
fn cli_simulate_backend_cpu_vs_gpu_json_and_benchmark_parity() {
    let tmp = TempTestDir::new("sim_backend_parity_m55");
    let step_path = tmp.path().join("cam_torture.step");
    let proj_path = tmp.path().join("cam_torture.chip.toml");

    let gen_out = Command::new(cli_bin())
        .args([
            "generate-sample-step",
            step_path.to_str().unwrap(),
            "--cam-torture",
            "--project-out",
            proj_path.to_str().unwrap(),
        ])
        .output()
        .expect("generate cam-torture project");
    assert!(
        gen_out.status.success(),
        "generate-sample-step failed:\n{}",
        String::from_utf8_lossy(&gen_out.stderr)
    );

    // 1. CPU vs GPU JSON parity on Heightmap & Tri-Dexel
    for engine in ["heightmap", "tri-dexel"] {
        let cpu_out = Command::new(cli_bin())
            .args([
                "simulate",
                proj_path.to_str().unwrap(),
                "--engine",
                engine,
                "--backend",
                "cpu",
                "--resolution",
                "standard",
                "--json",
            ])
            .output()
            .expect("run simulate --backend cpu --json");
        assert!(
            cpu_out.status.success(),
            "simulate --engine {engine} --backend cpu --json failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&cpu_out.stdout),
            String::from_utf8_lossy(&cpu_out.stderr)
        );
        let gpu_out = Command::new(cli_bin())
            .args([
                "simulate",
                proj_path.to_str().unwrap(),
                "--engine",
                engine,
                "--backend",
                "gpu",
                "--resolution",
                "standard",
                "--json",
            ])
            .output()
            .expect("run simulate --backend gpu --json");
        assert!(
            gpu_out.status.success(),
            "simulate --engine {engine} --backend gpu --json failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&gpu_out.stdout),
            String::from_utf8_lossy(&gpu_out.stderr)
        );

        let cpu_json: serde_json::Value = serde_json::from_slice(&cpu_out.stdout)
            .expect("parse stdout JSON for --backend cpu --json");
        let gpu_json: serde_json::Value = serde_json::from_slice(&gpu_out.stdout)
            .expect("parse stdout JSON for --backend gpu --json");
        assert_eq!(cpu_json["passed"], gpu_json["passed"]);

        let cpu_setup = &cpu_json["setups"][0];
        let gpu_setup = &gpu_json["setups"][0];
        assert_eq!(cpu_setup["backend"]["is_gpu"], false);
        assert_eq!(cpu_setup["backend"]["backend_api"], "CPU");
        assert!(gpu_setup["backend"]["adapter_name"].is_string());
        assert!(gpu_setup["backend"]["backend_api"].is_string());

        // Timing breakdown metadata must be present and positive
        for (tag, s) in [("cpu", cpu_setup), ("gpu", gpu_setup)] {
            let timing = &s["timing"];
            assert!(
                timing["total_ms"].as_f64().unwrap() > 0.0,
                "{engine}/{tag} total_ms must be > 0: {timing}"
            );
            assert!(
                timing["total_segments"].as_u64().unwrap() > 0,
                "{engine}/{tag} total_segments must be > 0: {timing}"
            );
            assert!(
                timing["segments_per_sec"].as_f64().unwrap() > 0.0,
                "{engine}/{tag} segments_per_sec must be > 0: {timing}"
            );
        }

        // Identical Rule 1-5 crash/gouge diagnostic counts
        assert_eq!(
            cpu_setup["critical_error_count"], gpu_setup["critical_error_count"],
            "{engine}: CPU vs GPU critical_error_count mismatch"
        );
        assert_eq!(
            cpu_setup["warning_count"], gpu_setup["warning_count"],
            "{engine}: CPU vs GPU warning_count mismatch"
        );

        // Positive removed volume parity (catches silent zero-removal shader miscompilations,
        // e.g. Windows release-mode DX12/FXC optimization bugs on Tri-Dexel).
        let cpu_init = cpu_setup["initial_stock_volume_mm3"].as_f64().unwrap();
        let cpu_rem = cpu_setup["remaining_stock_volume_mm3"].as_f64().unwrap();
        let cpu_removed = cpu_setup["removed_volume_mm3"].as_f64().unwrap();
        let gpu_init = gpu_setup["initial_stock_volume_mm3"].as_f64().unwrap();
        let gpu_rem = gpu_setup["remaining_stock_volume_mm3"].as_f64().unwrap();
        let gpu_removed = gpu_setup["removed_volume_mm3"].as_f64().unwrap();
        let gpu_adapter = gpu_setup["backend"]["adapter_name"]
            .as_str()
            .unwrap_or("<unknown>");
        let gpu_api = gpu_setup["backend"]["backend_api"]
            .as_str()
            .unwrap_or("<unknown>");
        assert!(
            cpu_removed > 100.0,
            "{engine}: expected positive CPU removed_volume_mm3, got {cpu_removed:.2} \
             (initial_stock_volume_mm3={cpu_init:.2}, remaining_stock_volume_mm3={cpu_rem:.2})"
        );
        assert!(
            gpu_removed > 100.0,
            "{engine}: expected positive GPU removed_volume_mm3, got {gpu_removed:.2} \
             (initial_stock_volume_mm3={gpu_init:.2}, remaining_stock_volume_mm3={gpu_rem:.2}, \
             adapter_name={gpu_adapter}, backend_api={gpu_api})"
        );
        let rel_removed_diff = (cpu_removed - gpu_removed).abs() / cpu_removed.max(1.0);
        assert!(
            rel_removed_diff < 0.01,
            "{engine}: CPU vs GPU removed_volume_mm3 mismatch: \
             cpu={cpu_removed:.2} (init={cpu_init:.2}, rem={cpu_rem:.2}), \
             gpu={gpu_removed:.2} (init={gpu_init:.2}, rem={gpu_rem:.2}, \
             adapter_name={gpu_adapter}, backend_api={gpu_api}), rel_diff={:.4}%",
            rel_removed_diff * 100.0
        );

        // Matching StockErrorReport metrics within f32-vs-f64 tolerance
        let cpu_err = &cpu_setup["error_report"];
        let gpu_err = &gpu_setup["error_report"];
        assert!(cpu_err.is_object() && gpu_err.is_object());
        let cpu_rms = cpu_err["rms_error_mm"].as_f64().unwrap();
        let gpu_rms = gpu_err["rms_error_mm"].as_f64().unwrap();
        assert!(
            (cpu_rms - gpu_rms).abs() < 0.05,
            "{engine}: CPU vs GPU RMS mismatch: cpu={cpu_rms:.4}, gpu={gpu_rms:.4}"
        );
        let cpu_vol = cpu_err["total_error_volume_mm3"].as_f64().unwrap();
        let gpu_vol = gpu_err["total_error_volume_mm3"].as_f64().unwrap();
        let rel_vol_diff = (cpu_vol - gpu_vol).abs() / cpu_vol.max(100.0);
        assert!(
            rel_vol_diff < 0.03,
            "{engine}: CPU vs GPU total_error_volume_mm3 mismatch: cpu={cpu_vol:.2}, gpu={gpu_vol:.2}"
        );
        let cpu_intol = cpu_err["in_tolerance_surface_pct"].as_f64().unwrap();
        let gpu_intol = gpu_err["in_tolerance_surface_pct"].as_f64().unwrap();
        assert!(
            (cpu_intol - gpu_intol).abs() < 2.0,
            "{engine}: CPU vs GPU in_tolerance_surface_pct mismatch: cpu={cpu_intol:.2}, gpu={gpu_intol:.2}"
        );
    }

    // 2. Verify `--benchmark` human-readable output format
    let bench_out = Command::new(cli_bin())
        .args([
            "simulate",
            proj_path.to_str().unwrap(),
            "--backend",
            "auto",
            "--benchmark",
        ])
        .output()
        .expect("run simulate --benchmark");
    assert!(
        bench_out.status.success(),
        "simulate --benchmark failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&bench_out.stdout),
        String::from_utf8_lossy(&bench_out.stderr)
    );
    let bench_stdout = String::from_utf8_lossy(&bench_out.stdout);
    assert!(bench_stdout.contains("Benchmark: backend="));
    assert!(bench_stdout.contains("Timing: total="));
    assert!(bench_stdout.contains("target_setup="));
    assert!(bench_stdout.contains("sweep="));
    assert!(bench_stdout.contains("metrics="));
    assert!(bench_stdout.contains("throughput="));
    assert!(bench_stdout.contains("Error Volume:"));
}

#[test]
fn cli_undercut_block_e2e_generate_validate_simulate_build_and_chipz_roundtrip() {
    let tmp = TempTestDir::new("undercut_block_e2e");
    let step_path = tmp.path().join("undercut_block.step");
    let proj_path = tmp.path().join("undercut_block.chip.toml");

    // 1. Generate programmatic Undercut & 3D Deburr STEP + seeded 6-operation `.chip.toml`
    let gen_out = Command::new(cli_bin())
        .args([
            "generate-sample-step",
            step_path.to_str().unwrap(),
            "--undercut-block",
            "--project-out",
            proj_path.to_str().unwrap(),
        ])
        .output()
        .expect("run generate-sample-step --undercut-block");
    assert!(
        gen_out.status.success(),
        "generate-sample-step --undercut-block failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&gen_out.stdout),
        String::from_utf8_lossy(&gen_out.stderr)
    );
    assert!(step_path.is_file());
    assert!(proj_path.is_file());

    // 2. Validate + generate all 6 operations cleanly
    let val_out = Command::new(cli_bin())
        .args(["validate", "--generate", proj_path.to_str().unwrap()])
        .output()
        .expect("run validate --generate");
    assert!(
        val_out.status.success(),
        "validate --generate failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&val_out.stdout),
        String::from_utf8_lossy(&val_out.stderr)
    );

    // 3. Simulate with `--engine tri-dexel --backend auto --json` and verify 0 critical errors + In-Tol >= 90%
    let sim_out = Command::new(cli_bin())
        .args([
            "simulate",
            proj_path.to_str().unwrap(),
            "--engine",
            "tri-dexel",
            "--backend",
            "auto",
            "--json",
        ])
        .output()
        .expect("run simulate --engine tri-dexel --backend auto --json");
    assert!(
        sim_out.status.success(),
        "simulate tri-dexel failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&sim_out.stdout),
        String::from_utf8_lossy(&sim_out.stderr)
    );
    let sim_json: serde_json::Value =
        serde_json::from_slice(&sim_out.stdout).expect("parse simulate JSON");
    assert_eq!(sim_json["passed"], serde_json::Value::Bool(true));
    assert_eq!(
        sim_json["setups"][0]["critical_error_count"]
            .as_u64()
            .unwrap(),
        0
    );
    let in_tol = sim_json["setups"][0]["error_report"]["in_tolerance_surface_pct"]
        .as_f64()
        .unwrap();
    assert!(
        in_tol >= 90.0,
        "CLI undercut-block Tri-Dexel In-Tol ({in_tol:.2}%) < 90%"
    );

    // 4. Build LinuxCNC and GRBL G-code (automatically verified via volumetric Tri-Dexel!)
    let lcnc_dir = tmp.path().join("out_linuxcnc");
    let build_lcnc = Command::new(cli_bin())
        .args([
            "build",
            proj_path.to_str().unwrap(),
            "-o",
            lcnc_dir.to_str().unwrap(),
            "--post",
            "linuxcnc",
        ])
        .output()
        .expect("run build --post linuxcnc");
    assert!(
        build_lcnc.status.success(),
        "build --post linuxcnc failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build_lcnc.stdout),
        String::from_utf8_lossy(&build_lcnc.stderr)
    );
    let lcnc_nc = std::fs::read_to_string(lcnc_dir.join("undercut_block.ngc"))
        .expect("read undercut_block.ngc");
    assert!(lcnc_nc.contains("G54") && lcnc_nc.contains("M6"));
    assert!(!lcnc_nc.contains("NaN") && !lcnc_nc.contains("inf"));

    let grbl_dir = tmp.path().join("out_grbl");
    let build_grbl = Command::new(cli_bin())
        .args([
            "build",
            proj_path.to_str().unwrap(),
            "-o",
            grbl_dir.to_str().unwrap(),
            "--post",
            "grbl",
        ])
        .output()
        .expect("run build --post grbl");
    assert!(
        build_grbl.status.success(),
        "build --post grbl failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build_grbl.stdout),
        String::from_utf8_lossy(&build_grbl.stderr)
    );
    assert!(grbl_dir.join("build_summary.json").is_file());

    // 5. Pack portable `.chipz` into isolated directory & verify validate + build match byte-for-byte!
    let isolated_dir = tmp.path().join("isolated_chipz");
    std::fs::create_dir_all(&isolated_dir).unwrap();
    let chipz_path = isolated_dir.join("undercut_block.chipz");
    let pack_out = Command::new(cli_bin())
        .args([
            "bundle",
            "pack",
            proj_path.to_str().unwrap(),
            "-o",
            chipz_path.to_str().unwrap(),
        ])
        .output()
        .expect("run bundle pack");
    assert!(
        pack_out.status.success(),
        "bundle pack failed:\nstderr: {}",
        String::from_utf8_lossy(&pack_out.stderr)
    );

    let chipz_build_dir = tmp.path().join("out_from_chipz");
    let build_chipz = Command::new(cli_bin())
        .args([
            "build",
            chipz_path.to_str().unwrap(),
            "-o",
            chipz_build_dir.to_str().unwrap(),
            "--post",
            "linuxcnc",
        ])
        .output()
        .expect("run build on .chipz");
    assert!(
        build_chipz.status.success(),
        "build on .chipz failed:\nstderr: {}",
        String::from_utf8_lossy(&build_chipz.stderr)
    );
    let chipz_nc = std::fs::read_to_string(chipz_build_dir.join("undercut_block.ngc"))
        .expect("read undercut_block.ngc from .chipz");
    assert_eq!(
        chipz_nc, lcnc_nc,
        "G-code built from isolated .chipz must match direct .chip.toml build byte-for-byte"
    );
}

#[test]
fn cli_m68_tutorial_starter_generators_match_checked_in_assets_byte_for_byte() {
    let tmp = TempTestDir::new("m68_tutorial_assets");
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("docs")
        .join("tutorials")
        .join("assets");

    let cases = [
        ("20-feed-opt", "20-feed-opt-pocket.step", true),
        ("21-deburr-boss", "21-sloped-boss-deburr.step", true),
        ("21-deburr-flange", "21-overhang-flange.step", true),
        ("22-undercut-block", "22-undercut-deburr-block.step", true),
        ("13-pure2d-svg", "13-badge-logo.svg", true),
        ("08-bracket-3mf", "08-bracket.3mf", true),
    ];

    for (slug, filename, test_project_out) in cases {
        let out_file = tmp.path().join(filename);
        let proj_file = tmp.path().join(format!("{slug}.chip.toml"));
        let mut cmd = Command::new(cli_bin());
        cmd.args([
            "generate-sample-step",
            "--tutorial",
            slug,
            out_file.to_str().unwrap(),
        ]);
        if test_project_out {
            cmd.args(["--project-out", proj_file.to_str().unwrap()]);
        }
        let res = cmd.output().expect("run generate-sample-step --tutorial");
        assert!(
            res.status.success(),
            "generate-sample-step --tutorial {slug} failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&res.stdout),
            String::from_utf8_lossy(&res.stderr)
        );
        let generated = std::fs::read(&out_file).expect("read generated starter asset");
        let checked_in = std::fs::read(assets_dir.join(filename))
            .unwrap_or_else(|e| panic!("read checked-in {}: {e}", filename));
        assert_eq!(
            generated, checked_in,
            "CLI --tutorial {slug} output differs from docs/tutorials/assets/{filename}"
        );
        if test_project_out {
            assert!(
                proj_file.is_file(),
                "expected --project-out to create {}",
                proj_file.display()
            );
        }
    }
}

#[test]
fn cli_build_blocks_on_simulation_warnings_unless_allow_warnings_is_passed() {
    use chip_cam::{
        BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, HeightReference, HeightSpec, Operation,
        OperationKind, Setup, StockConfig, WcsOriginMode, WorkOffsetSlot,
    };
    use chip_math::{DisplayUnit, ParamLength};
    use chip_tools::{CoolantMode, CutterGeometry, SpindleDirection, Tool, ToolId};

    let tmp = TempTestDir::new("cli_build_warning_gate");
    let mut proj = ProjectDocument::new("Warning Gate Job");
    // Short-flute flat endmill: flute_length = 4.0 mm, stickout = 30.0 mm -> single-depth 6 mm
    // facing cut triggers FluteLengthExceeded (Warning) with 0 critical errors.
    let short_flute = Tool {
        id: ToolId("t_short_flute".to_string()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: "6mm Short-Flute Endmill".to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Mist,
        stickout_length_mm: 30.0,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm: 6.0,
            flute_length_mm: 4.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: 6.0,
            flutes: 3,
        },
        presets: Vec::new(),
    };
    proj.tools = vec![short_flute];

    let mut setup = Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(60.0),
        depth_y: ParamLength::from_mm(40.0),
        height_z: ParamLength::from_mm(20.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };

    let mut op = Operation::new("op_deep_face", "Deep Face", OperationKind::Facing);
    op.tool_id = Some(ToolId("t_short_flute".to_string()));
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -6.0);
    op.passes.multiple_depths = false;
    setup.operations = vec![op];
    proj.setups = vec![setup];

    let proj_path = tmp.path().join("warn_gate.chip.toml");
    proj.save_to_path(&proj_path).unwrap();

    // 1. Confirm simulation reports >= 1 warning and 0 critical errors.
    let sim_out = Command::new(cli_bin())
        .args(["simulate", proj_path.to_str().unwrap(), "--json"])
        .output()
        .expect("run simulate");
    assert!(
        sim_out.status.success(),
        "simulate should pass with 0 critical errors"
    );
    let sim_json: serde_json::Value = serde_json::from_slice(&sim_out.stdout).unwrap();
    assert_eq!(sim_json["setups"][0]["critical_error_count"], 0);
    assert!(
        sim_json["setups"][0]["warning_count"].as_u64().unwrap_or(0) >= 1,
        "expected >= 1 simulation warning, got: {sim_json}"
    );

    // 2. Without --allow-warnings, `chipcutter build` MUST block G-code emission.
    let blocked_dir = tmp.path().join("out_blocked");
    let blocked_res = Command::new(cli_bin())
        .args([
            "build",
            proj_path.to_str().unwrap(),
            "-o",
            blocked_dir.to_str().unwrap(),
        ])
        .output()
        .expect("run build without --allow-warnings");
    assert!(
        !blocked_res.status.success(),
        "chipcutter build must fail when warnings exist without --allow-warnings"
    );
    let blocked_stderr = String::from_utf8_lossy(&blocked_res.stderr);
    assert!(
        blocked_stderr.contains("--allow-warnings"),
        "blocked build stderr must instruct --allow-warnings, got:\n{blocked_stderr}"
    );
    if blocked_dir.exists() {
        let entries: Vec<_> = std::fs::read_dir(&blocked_dir)
            .unwrap()
            .filter_map(Result::ok)
            .collect();
        assert!(
            entries.is_empty(),
            "blocked build must emit zero files, found: {entries:?}"
        );
    }

    // 3. With --allow-warnings, `chipcutter build` MUST succeed and emit G-code + build_summary.json.
    let allowed_dir = tmp.path().join("out_allowed");
    let allowed_res = Command::new(cli_bin())
        .args([
            "build",
            proj_path.to_str().unwrap(),
            "-o",
            allowed_dir.to_str().unwrap(),
            "--allow-warnings",
        ])
        .output()
        .expect("run build with --allow-warnings");
    assert!(
        allowed_res.status.success(),
        "chipcutter build --allow-warnings must succeed:\nstderr: {}",
        String::from_utf8_lossy(&allowed_res.stderr)
    );
    assert!(allowed_dir.join("build_summary.json").is_file());
    assert!(
        std::fs::read_dir(&allowed_dir)
            .unwrap()
            .filter_map(Result::ok)
            .any(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                name.ends_with(".nc") || name.ends_with(".ngc")
            }),
        "expected emitted G-code file in {}",
        allowed_dir.display()
    );
}
