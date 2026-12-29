//! Milestone `p45-m3` `CliDriver` implementations for extended CAD pair measurement and
//! pure-2D sketch/operation reordering.

use std::path::Path;

use chip_cad::{CadDocument, EdgeId, FaceId};
use chip_math::DVec3;
use chip_project::{
    CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession, ToolpathCache,
};

use super::{CliDriver, reload_project, require_model_bytes, run_cli_json, run_cli_ok};
use crate::{
    driver::{
        DriverBatchExportOutcome, DriverExtendedPairMeasureOutcome, TempWorkspacePool,
        in_process::cad_topology_picking_ops::in_process_measure_extended_pair_targets,
    },
    registry::StepError,
};

impl CliDriver {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn measure_extended_pair_targets_impl(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        v1_edge: EdgeId,
        v1_hint: DVec3,
        v2_edge: EdgeId,
        v2_hint: DVec3,
        plane_face: FaceId,
        coax_bore_1: FaceId,
        coax_bore_2: FaceId,
    ) -> Result<DriverExtendedPairMeasureOutcome, StepError> {
        let (name, bytes) = require_model_bytes(model_bytes, "measure_extended_pair_targets")?;
        let dir = self.alloc_workspace("bdd_cli_measure_ext_p45")?;
        let model_path = TempWorkspacePool::write_file(&dir, name, bytes)?;
        let model_arg = model_path.to_string_lossy().into_owned();

        // Exercise real `chipcutter measure --entities --json` on disk.
        let entities_json: serde_json::Value = run_cli_json(
            &["measure", &model_arg, "--entities", "--json"],
            "measure --entities --json",
        )?;
        if entities_json["edge_count"].as_u64().unwrap_or(0) == 0 {
            return Err(StepError::Assertion(
                "CLI `measure --entities --json` reported 0 edges".to_string(),
            ));
        }

        // Exercise real `chipcutter measure --faces <coax1>,<coax2> --json`.
        let coaxial_bore_alignment =
            self.measure_face_pair_impl(cad_doc, model_bytes, coax_bore_1, coax_bore_2)?;

        let mut out = in_process_measure_extended_pair_targets(
            cad_doc,
            v1_edge,
            v1_hint,
            v2_edge,
            v2_hint,
            plane_face,
            coax_bore_1,
            coax_bore_2,
        )?;
        out.coaxial_bore_alignment = coaxial_bore_alignment;
        Ok(out)
    }

    pub(super) fn reorder_project_sketches_and_ops_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        sketch_from: usize,
        sketch_to: usize,
        op_from: usize,
        op_to: usize,
    ) -> Result<(), StepError> {
        let sk_slot = if sketch_to > sketch_from {
            sketch_to + 1
        } else {
            sketch_to
        };
        let mut sk_session =
            ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
        let sk_res = sk_session.execute(ProjectCommand::ReorderSketch {
            from_idx: sketch_from,
            to_slot: sk_slot,
        });
        *project = sk_session.into_document();
        match sk_res {
            Ok(CommandOutcome::SketchReordered { changed: true, .. }) => {}
            Ok(_) => {
                return Err(StepError::Execution(format!(
                    "ReorderSketch({sketch_from} -> slot {sk_slot}) did not change order"
                )));
            }
            Err(e) => {
                return Err(StepError::Execution(format!(
                    "ReorderSketch({sketch_from} -> slot {sk_slot}) failed: {e}"
                )));
            }
        }
        let dir = self.alloc_workspace("bdd_cli_reorder_p45")?;
        let proj_path = dir.join("pure2d_reorder.chip.toml");
        project
            .save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save pure-2D project: {e}")))?;

        let setup_id = project
            .setups
            .get(setup_idx)
            .ok_or_else(|| StepError::Execution(format!("invalid setup_idx {setup_idx}")))?
            .id
            .clone();
        let op_id = project.setups[setup_idx]
            .operations
            .get(op_from)
            .ok_or_else(|| StepError::Execution(format!("invalid op_from {op_from}")))?
            .id
            .clone();
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let to_arg = op_to.to_string();

        run_cli_ok(
            &[
                "op", "reorder", &proj_arg, "--setup", &setup_id, "--op", &op_id, "--to", &to_arg,
            ],
            "op reorder",
        )?;
        *project = reload_project(&proj_path, "reordered pure-2D project")?;
        Ok(())
    }

    pub(super) fn export_all_setups_gcode_impl(
        &mut self,
        project: &mut ProjectDocument,
        _cad_doc: &CadDocument,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        model_bytes: Option<(&str, &[u8])>,
        output_dir: &Path,
    ) -> Result<DriverBatchExportOutcome, StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_export_all", project, model_bytes)?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let out_arg = output_dir.to_string_lossy().into_owned();
        run_cli_ok(
            &["build", &proj_arg, "-o", &out_arg, "--allow-warnings"],
            "build -o (all setups)",
        )?;
        let mut written_files = Vec::new();
        if let Ok(rd) = std::fs::read_dir(output_dir) {
            for ent in rd.flatten() {
                let p = ent.path();
                if p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|ext| matches!(ext, "nc" | "ngc" | "gcode" | "tap"))
                {
                    written_files.push(p);
                }
            }
        }
        written_files.sort();
        Ok(DriverBatchExportOutcome {
            setup_count: project.setups.len(),
            succeeded_setups: project.setups.len(),
            failed_setups: 0,
            written_files,
        })
    }
}
