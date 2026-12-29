//! Async valid asset loaders (STEP, second part, associative reload, `.chip.toml`, `.chipz`,
//! STL mesh & unit reload) and isolated negative corrupt-asset error handling.

use chip_cad::{MeshUnitKind, ModelTransform};
use chip_demos::SampleId;
use chip_gui::app::ChipCutterApp;

use crate::{
    driver::{GuiR4AsyncLoaderCapture, GuiShellPanelsOutcome},
    registry::StepError,
    steps::params::AsyncCorruptAssetParam,
};

use super::super::{HEADLESS_GUI_TIMEOUT, make_temp_dir};

pub(crate) fn run_async_valid_loaders(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiShellPanelsOutcome, StepError> {
    let mut cap = GuiR4AsyncLoaderCapture::default();
    let dir = make_temp_dir("async_valid_loader")?;

    let step_bytes = SampleId::MachinedPlate
        .generate_asset_bytes()
        .map_err(|e| StepError::Execution(format!("build sample STEP: {e}")))?
        .ok_or_else(|| StepError::Execution("MachinedPlate has no STEP bytes".to_string()))?;
    let step_path = dir.join("plate_part.step");
    std::fs::write(&step_path, &step_bytes)
        .map_err(|e| StepError::Execution(format!("write STEP: {e}")))?;

    app.spawn_step_file_load_headless(step_path, ctx);
    let settled = app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT);
    if settled && let Some((doc, _)) = app.effective_cad_doc_and_rev() {
        cap.step_disk_loaded = !doc.faces.is_empty();
        cap.step_face_count = doc.faces.len();
    }

    let step2_path = dir.join("second_part.step");
    std::fs::write(&step2_path, &step_bytes)
        .map_err(|e| StepError::Execution(format!("write second STEP: {e}")))?;
    let models_before = app.project().models.len();
    app.spawn_add_part_model_file_load_headless(step2_path, ctx);
    let settled2 = app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT);
    cap.second_part_added = settled2 && app.project().models.len() > models_before;

    app.reload_active_step_headless(ctx);
    cap.step_reloaded_associatively = app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT)
        && app.last_load_error().is_none();

    let proj_path = dir.join("shop_job.chip.toml");
    app.save_project_file(&proj_path);
    app.open_project_file(&proj_path, ctx.clone());
    cap.project_saved_and_reloaded = proj_path.is_file()
        && app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT)
        && app.effective_cad_doc_and_rev().is_some();

    let chipz_path = dir.join("shop_job.chipz");
    app.export_chipz_summary_headless(&chipz_path, true)
        .map_err(|e| StepError::Execution(format!("export .chipz: {e}")))?;
    app.open_chipz_async_headless(&chipz_path, ctx);
    cap.chipz_bundle_unpacked = app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT)
        && app.effective_cad_doc_and_rev().is_some();

    let stl_bytes = build_valid_cube_stl_bytes();
    let stl_path = dir.join("cube_mesh.stl");
    std::fs::write(&stl_path, &stl_bytes)
        .map_err(|e| StepError::Execution(format!("write STL: {e}")))?;
    app.spawn_mesh_bytes_load_headless(
        "cube_mesh.stl".to_string(),
        stl_bytes.clone(),
        Some(stl_path.clone()),
        Some(MeshUnitKind::Millimeter),
        ModelTransform::IDENTITY,
        ctx,
    );
    cap.mesh_bytes_loaded = app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT)
        && app
            .effective_cad_doc_and_rev()
            .is_some_and(|(d, _)| !d.meshes.is_empty());

    app.spawn_mesh_unit_reload_headless(
        "cube_mesh.stl".to_string(),
        stl_bytes,
        Some(stl_path),
        Some(MeshUnitKind::Inch),
        ctx,
    );
    cap.mesh_unit_reloaded = app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT)
        && app.last_load_error().is_none();

    let _ = std::fs::remove_dir_all(&dir);
    Ok(GuiShellPanelsOutcome::AsyncLoaderAndErrors(cap))
}

pub(crate) fn run_async_corrupt_asset(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    kind: AsyncCorruptAssetParam,
) -> Result<GuiShellPanelsOutcome, StepError> {
    let mut cap = GuiR4AsyncLoaderCapture::default();
    let dir = make_temp_dir("async_corrupt_asset")?;

    match kind {
        AsyncCorruptAssetParam::MissingStep => {
            let missing_step = dir.join("does_not_exist.step");
            app.spawn_step_file_load_headless(missing_step, ctx);
            let _ = app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT);
            cap.missing_file_error_reported = app.last_load_error().is_some();
        }
        AsyncCorruptAssetParam::CorruptMesh => {
            app.spawn_mesh_bytes_load_headless(
                "corrupt.stl".to_string(),
                b"NOT A VALID STL MESH PAYLOAD".to_vec(),
                None,
                None,
                ModelTransform::IDENTITY,
                ctx,
            );
            let _ = app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT);
            cap.corrupt_mesh_error_reported = app.last_load_error().is_some();
        }
        AsyncCorruptAssetParam::MalformedProject => {
            let bad_proj = dir.join("broken.chip.toml");
            std::fs::write(&bad_proj, "this is = [ not valid toml !!!")
                .map_err(|e| StepError::Execution(format!("write broken toml: {e}")))?;
            let logs_before_bad = app.logs().len();
            app.open_any_path_headless(&bad_proj, ctx);
            cap.malformed_project_error_logged = app
                .logs()
                .iter()
                .skip(logs_before_bad)
                .any(|l| l.contains("ERROR"));
        }
        AsyncCorruptAssetParam::InvalidBuiltinUri => {
            app.spawn_builtin_model_load_headless(
                "builtin://nonexistent_sample_xyz.step".to_string(),
                ctx,
            );
            let _ = app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT);
            cap.invalid_builtin_uri_error_reported = app.last_load_error().is_some();
        }
    }

    let _ = std::fs::remove_dir_all(&dir);
    Ok(GuiShellPanelsOutcome::AsyncLoaderAndErrors(cap))
}

fn build_valid_cube_stl_bytes() -> Vec<u8> {
    let pts = [
        [0.0, 0.0, 0.0],
        [20.0, 0.0, 0.0],
        [20.0, 20.0, 0.0],
        [0.0, 20.0, 0.0],
        [0.0, 0.0, 10.0],
        [20.0, 0.0, 10.0],
        [20.0, 20.0, 10.0],
        [0.0, 20.0, 10.0],
    ];
    let tris: &[([usize; 3], [f64; 3])] = &[
        ([0, 2, 1], [0.0, 0.0, -1.0]),
        ([0, 3, 2], [0.0, 0.0, -1.0]),
        ([4, 5, 6], [0.0, 0.0, 1.0]),
        ([4, 6, 7], [0.0, 0.0, 1.0]),
        ([0, 1, 5], [0.0, -1.0, 0.0]),
        ([0, 5, 4], [0.0, -1.0, 0.0]),
        ([2, 3, 7], [0.0, 1.0, 0.0]),
        ([2, 7, 6], [0.0, 1.0, 0.0]),
        ([1, 2, 6], [1.0, 0.0, 0.0]),
        ([1, 6, 5], [1.0, 0.0, 0.0]),
        ([3, 0, 4], [-1.0, 0.0, 0.0]),
        ([3, 4, 7], [-1.0, 0.0, 0.0]),
    ];
    let mut s = String::from("solid cube\n");
    for &(idx, n) in tris {
        s.push_str(&format!(
            "  facet normal {} {} {}\n    outer loop\n",
            n[0], n[1], n[2]
        ));
        for i in idx {
            let p = pts[i];
            s.push_str(&format!("      vertex {} {} {}\n", p[0], p[1], p[2]));
        }
        s.push_str("    endloop\n  endfacet\n");
    }
    s.push_str("endsolid cube\n");
    s.into_bytes()
}
