//! Orientation, stock placement, machine alias lookup, rotary module fixtures, and
//! `.chip.toml` round-trip persistence MCP driver implementations.

use chip_cad::CadDocument;
use chip_cam::{
    FixtureKind, RotaryChuckKind, RotaryFixturePreset, RotaryJawOrientation, StockTransform,
};
use chip_machines::MachineDefinition;
use chip_project::ProjectDocument;
use serde_json::json;

use crate::{
    driver::{
        DriverModelPoseSpec,
        mcp::{McpDriver, McpSession, setup_id_at},
    },
    registry::StepError,
};

fn rotary_preset_mcp_arg(preset: RotaryFixturePreset) -> &'static str {
    match preset {
        RotaryFixturePreset::CarveraAir4thAxis => "carvera_air",
        RotaryFixturePreset::MakeraZ14thAxis => "makera_z1",
        RotaryFixturePreset::Custom => "generic",
    }
}

fn rotary_chuck_mcp_arg(chuck: RotaryChuckKind) -> &'static str {
    match chuck {
        RotaryChuckKind::ThreeJaw => "three_jaw",
        RotaryChuckKind::FourJaw => "four_jaw",
    }
}

fn rotary_jaws_mcp_arg(jaws: RotaryJawOrientation) -> &'static str {
    match jaws {
        RotaryJawOrientation::Forward => "forward",
        RotaryJawOrientation::Reverse => "reverse",
    }
}

impl McpDriver {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn add_rotary_module_fixture_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        preset: RotaryFixturePreset,
        chuck_override: Option<RotaryChuckKind>,
        jaw_override: Option<RotaryJawOrientation>,
        include_tailstock: bool,
    ) -> Result<usize, StepError> {
        let setup_id = setup_id_at(project, setup_idx)?;
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_add_rotary", project, model_bytes, None)?;

        let mut args = json!({
            "kind": "rotary",
            "setup": setup_id,
            "rotary_preset": rotary_preset_mcp_arg(preset),
            "include_tailstock": include_tailstock,
        });
        if let Some(obj) = args.as_object_mut() {
            if let Some(chuck) = chuck_override {
                obj.insert("chuck_kind".to_string(), json!(rotary_chuck_mcp_arg(chuck)));
            }
            if let Some(jaws) = jaw_override {
                obj.insert(
                    "jaw_orientation".to_string(),
                    json!(rotary_jaws_mcp_arg(jaws)),
                );
            }
        }
        let _ = session.call_tool_ok("workholding_add", args)?;
        let reloaded = session.read_project_manifest()?;
        let f_idx = reloaded.setups[setup_idx]
            .fixtures
            .iter()
            .rposition(|f| matches!(f.kind, FixtureKind::RotaryModule(_)))
            .ok_or_else(|| {
                StepError::Assertion(
                    "MCP workholding_add(rotary) did not persist RotaryModule fixture".to_string(),
                )
            })?;
        *project = reloaded;
        Ok(f_idx)
    }

    pub(super) fn resolve_machine_profile_impl(
        &mut self,
        id_or_alias: &str,
    ) -> Result<MachineDefinition, StepError> {
        let cfg_dir = self.alloc_config_dir("bdd_mcp_machine_resolve")?;
        let mut session = McpSession::start(None, Some(cfg_dir), true)?;
        session.call_tool_typed(
            "machines_manage",
            json!({ "action": "inspect", "id": id_or_alias }),
        )
    }

    pub(super) fn set_setup_model_pose_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        spec: &DriverModelPoseSpec,
    ) -> Result<(), StepError> {
        let setup_id = setup_id_at(project, setup_idx)?;
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_model_pose", project, model_bytes, None)?;

        let args = match spec {
            DriverModelPoseSpec::AxisAngle {
                axis,
                angle_deg,
                translate_mm,
            } => json!({
                "setup": setup_id,
                "rot_axis": axis,
                "rot_angle_deg": angle_deg,
                "translate_mm": translate_mm,
            }),
            DriverModelPoseSpec::Euler {
                euler_deg,
                translate_mm,
            } => json!({
                "setup": setup_id,
                "rot_xyz_deg": euler_deg,
                "translate_mm": translate_mm,
            }),
        };
        let _ = session.call_tool_ok("setup_set_model_pose", args)?;
        *project = session.read_project_manifest()?;
        Ok(())
    }

    pub(super) fn revert_setup_model_pose_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<bool, StepError> {
        let setup_id = setup_id_at(project, setup_idx)?;
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_pose_reset", project, model_bytes, None)?;
        let _ = session.call_tool_ok(
            "setup_set_model_pose",
            json!({ "setup": setup_id, "reset": true }),
        )?;
        *project = session.read_project_manifest()?;
        Ok(true)
    }

    pub(super) fn set_setup_stock_transform_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        transform: StockTransform,
    ) -> Result<(), StepError> {
        let setup_id = setup_id_at(project, setup_idx)?;
        let (_dir, _proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_set_stock", project, model_bytes, None)?;
        let _ = session.call_tool_ok(
            "setup_set_stock",
            json!({
                "setup": setup_id,
                "stock_rot_xyz_deg": transform.rotate_deg,
                "stock_translate_mm": transform.translate_mm,
            }),
        )?;
        *project = session.read_project_manifest()?;
        Ok(())
    }

    pub(super) fn save_and_reload_project_impl(
        &mut self,
        project: &ProjectDocument,
    ) -> Result<ProjectDocument, StepError> {
        let (dir, _in_path, mut session) =
            self.open_session_for_project("bdd_mcp_roundtrip", project, None, None)?;
        let out_path = dir.join("saved.chip.toml");
        let _ = session.call_tool_ok(
            "project_save",
            json!({ "output_path": out_path.display().to_string() }),
        )?;
        let _ = session.call_tool_ok(
            "project_open",
            json!({ "path": out_path.display().to_string() }),
        )?;
        let _ = session.call_tool_ok("project_info", json!({}))?;
        session.read_project_manifest()
    }
}
