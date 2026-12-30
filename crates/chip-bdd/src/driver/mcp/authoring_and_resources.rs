//! `McpDriver` implementations for MCP face-anchored sketch authoring, entity/layer mutations,
//! CAD/toolpath inspection, tool calculator/presets/resources, operation boundaries, setup modes,
//! and fixture plate clamp updates.

use chip_cad::CadMeasurementReport;
use chip_cam::{
    FixtureKind, GeometrySelectionItem, RestMachiningMode, RotaryDriveMode, StockConfig,
    StrategyParams, ToolpathInspectionReport,
};
use chip_mcp::catalog::resources::{URI_MACHINES, URI_MATERIALS, URI_TOOLS_GLOBAL};
use chip_sketch::{FaceSketchOriginMode, SketchAnchor, SketchInspectionReport};
use serde_json::{Value, json};

use crate::{
    driver::{
        TempWorkspacePool,
        cli_mcp_authoring_types::{
            McpAutoAvoidObs, McpBoundaryTargetObs, McpCadInspectAssetObs, McpCadMeasureObs,
            McpContourTabsOrSilObs, McpFaceAnchoredSketchObs, McpFaceSelectModeObs,
            McpFixtureUpdateObs, McpGlobalToolActionObs, McpLayoutClearancesObs,
            McpRemovePresetObs, McpRestSourceObs, McpSetupModeObs, McpSketchEntityMutationObs,
            McpSketchFaultObs, McpSketchInspectObs, McpSketchLayerMutationObs,
            McpSpecialtyCutterEditObs, McpStaticCatalogResourceObs, McpSyncMachineToolsObs,
            McpToolProfileProbeObs, McpToolpathInspectObs, McpToolsCalcObs, McpToolsMatchPresetObs,
            McpUpdateClampObs, SurfaceProjectEnv,
        },
        mcp::{McpDriver, error_payload_text},
    },
    registry::StepError,
    steps::params::{
        CliSpecialtyCutterKind, McpCadInspectTarget, McpCadMeasureTarget, McpCatalogResourceUri,
        McpFaceOriginMode, McpFixtureUpdateKind, McpRestSourceMode, McpSelectionEditMode,
        McpSelectionTargetMode, McpSetupModeKind, McpSketchEntityMutation, McpSketchFaultKind,
        McpSketchLayerMutation,
    },
};

fn first_planar_face_ids(entities_payload: &Value) -> Result<Vec<u32>, StepError> {
    let faces = entities_payload["faces"].as_array().ok_or_else(|| {
        StepError::Execution(format!(
            "measure entities missing faces array: {entities_payload}"
        ))
    })?;
    let ids: Vec<u32> = faces
        .iter()
        .filter(|f| f["kind"].as_str() == Some("plane"))
        .filter_map(|f| f["face_id"].as_u64().and_then(|v| u32::try_from(v).ok()))
        .collect();
    if ids.is_empty() {
        return Err(StepError::Execution(
            "loaded CAD model has no planar faces for MCP authoring".to_string(),
        ));
    }
    Ok(ids)
}

impl McpDriver {
    pub(super) fn mcp_create_face_anchored_sketch_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        origin_mode: McpFaceOriginMode,
    ) -> Result<McpFaceAnchoredSketchObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_face_sketch", env.project, env.model_bytes)?;
        let entities = session.call_tool_ok("measure", json!({ "mode": "entities" }))?;
        let face_id = first_planar_face_ids(&entities)?[0];
        let origin_str = match origin_mode {
            McpFaceOriginMode::FaceCentroid => "face_centroid",
            McpFaceOriginMode::SetupWcsProjected => "setup_wcs_projected",
        };
        let created = session.call_tool_ok(
            "sketch_manage",
            json!({
                "action": "create",
                "setup": "0",
                "name": "Face Anchored Sketch",
                "face_id": face_id,
                "origin_mode": origin_str,
                "x_axis_clock_deg": 15.0,
                "z_offset_mm": 0.0
            }),
        )?;
        let sketch_id = created["sketch_id"]
            .as_str()
            .ok_or_else(|| StepError::Execution(format!("missing sketch_id: {created}")))?
            .to_string();
        let inspect: SketchInspectionReport = session.call_tool_typed(
            "sketch_inspect",
            json!({ "sketch": sketch_id, "setup": "0" }),
        )?;
        let plane = inspect.resolved_plane_wcs.ok_or_else(|| {
            StepError::Execution("sketch_inspect missing resolved_plane_wcs".to_string())
        })?;
        let manifest = session.read_project_manifest()?;
        let expected_origin_mode_persisted = manifest
            .sketches
            .iter()
            .find(|s| s.id == sketch_id)
            .is_some_and(|s| {
                matches!(
                    (&s.anchor, origin_mode),
                    (
                        SketchAnchor::PlanarFace {
                            origin_mode: FaceSketchOriginMode::FaceCentroid,
                            ..
                        },
                        McpFaceOriginMode::FaceCentroid
                    ) | (
                        SketchAnchor::PlanarFace {
                            origin_mode: FaceSketchOriginMode::SetupWcsProjected,
                            ..
                        },
                        McpFaceOriginMode::SetupWcsProjected
                    )
                )
            });

        Ok(McpFaceAnchoredSketchObs {
            origin_mode,
            sketch_id,
            host_face_id: face_id,
            plane_origin_wcs: plane.origin_wcs,
            plane_normal_wcs: plane.normal_wcs,
            expected_origin_mode_persisted: expected_origin_mode_persisted
                && plane.is_face_anchored,
        })
    }

    pub(super) fn mcp_mutate_sketch_entity_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        mutation: McpSketchEntityMutation,
    ) -> Result<McpSketchEntityMutationObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_sketch_ent_mut", env.project, env.model_bytes)?;
        let sk = env
            .project
            .sketches
            .first()
            .ok_or_else(|| StepError::MissingState("automation sketch".to_string()))?;
        let sketch_id = sk.id.clone();
        let orig_first = sk
            .entities
            .first()
            .map(|e| e.id.clone())
            .ok_or_else(|| StepError::MissingState("first sketch entity".to_string()))?;
        let orig_second = sk
            .entities
            .get(1)
            .map(|e| e.id.clone())
            .ok_or_else(|| StepError::MissingState("second sketch entity".to_string()))?;

        let args = match mutation {
            McpSketchEntityMutation::Add => json!({
                "action": "add_circle",
                "sketch": sketch_id,
                "name": "Added Pilot Hole",
                "x": 0.0,
                "y": 0.0,
                "diameter": 6.0
            }),
            McpSketchEntityMutation::Update => json!({
                "action": "update_entity",
                "sketch": sketch_id,
                "entity": orig_first,
                "name": "Renamed Outer Profile",
                "is_construction": false
            }),
            McpSketchEntityMutation::Duplicate => json!({
                "action": "duplicate_entity",
                "sketch": sketch_id,
                "entity": orig_first
            }),
            McpSketchEntityMutation::Reorder => json!({
                "action": "reorder_entity",
                "sketch": sketch_id,
                "entity": orig_second,
                "to_index": 0
            }),
        };
        let resp = session.call_tool_ok("sketch_manage", args)?;
        let manifest = session.read_project_manifest()?;
        let updated_sk = manifest
            .sketches
            .iter()
            .find(|s| s.id == sketch_id)
            .ok_or_else(|| StepError::Execution("updated sketch missing from manifest".into()))?;
        let first_id = updated_sk
            .entities
            .first()
            .map(|e| e.id.clone())
            .unwrap_or_default();
        let second_id = updated_sk
            .entities
            .get(1)
            .map(|e| e.id.clone())
            .unwrap_or_default();
        let updated_name = updated_sk.entities.first().map(|e| e.name.clone());
        let changed = resp["changed"].as_bool().unwrap_or(true);

        Ok(McpSketchEntityMutationObs {
            mutation,
            entity_count: updated_sk.entities.len(),
            updated_name,
            first_entity_id: first_id,
            second_entity_id: second_id,
            original_first_entity_id: orig_first,
            changed,
        })
    }

    pub(super) fn mcp_mutate_sketch_layer_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        mutation: McpSketchLayerMutation,
    ) -> Result<McpSketchLayerMutationObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_sketch_layer_mut", env.project, env.model_bytes)?;
        let orig_first = env
            .project
            .sketches
            .first()
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::MissingState("first sketch layer".to_string()))?;
        let orig_second = env
            .project
            .sketches
            .get(1)
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::MissingState("second sketch layer".to_string()))?;

        let args = match mutation {
            McpSketchLayerMutation::Duplicate => json!({
                "action": "duplicate_sketch",
                "sketch": orig_first
            }),
            McpSketchLayerMutation::Reorder => json!({
                "action": "reorder_sketch",
                "sketch": orig_second,
                "to_index": 0
            }),
            McpSketchLayerMutation::Update => json!({
                "action": "update_sketch",
                "sketch": orig_first,
                "name": "Updated Engraving Layer",
                "visible": false,
                "cut_depth_mm": 3.5
            }),
        };
        let resp = session.call_tool_ok("sketch_manage", args)?;
        let manifest = session.read_project_manifest()?;
        let first_after = manifest.sketches.first();
        let changed = resp["changed"].as_bool().unwrap_or(true);

        Ok(McpSketchLayerMutationObs {
            mutation,
            sketch_count: manifest.sketches.len(),
            first_sketch_id: first_after.map(|s| s.id.clone()).unwrap_or_default(),
            original_first_sketch_id: orig_first,
            updated_name: first_after.map(|s| s.name.clone()),
            updated_visible: first_after.map(|s| s.visible),
            changed,
        })
    }

    pub(super) fn mcp_inspect_authored_sketch_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
    ) -> Result<McpSketchInspectObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_sketch_inspect", env.project, env.model_bytes)?;
        let sk_id = env
            .project
            .sketches
            .first()
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::MissingState("authored sketch".to_string()))?;
        let rep: SketchInspectionReport = session.call_tool_typed(
            "sketch_inspect",
            json!({ "sketch": sk_id, "setup": "0", "measure_pair": [0, 1] }),
        )?;
        Ok(McpSketchInspectObs {
            sketch_id: rep.sketch_id,
            entity_count: rep.entity_count,
            closed_region_count: rep.closed_region_count,
            bbox_width_mm: rep.size_xy[0],
            bbox_height_mm: rep.size_xy[1],
        })
    }

    pub(super) fn mcp_probe_sketch_fault_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        fault: McpSketchFaultKind,
    ) -> Result<McpSketchFaultObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_sketch_fault", env.project, env.model_bytes)?;
        let sk_id = env
            .project
            .sketches
            .first()
            .map(|s| s.id.clone())
            .unwrap_or_else(|| "0".to_string());
        let args = match fault {
            McpSketchFaultKind::OutOfRangeEntityIndex => json!({
                "action": "reorder_entity",
                "sketch": sk_id,
                "entity": "99",
                "to_index": 0
            }),
            McpSketchFaultKind::OutOfRangeSketchIndex => json!({
                "action": "reorder_sketch",
                "sketch": sk_id,
                "to_index": 99
            }),
            McpSketchFaultKind::InvalidHostFaceId => json!({
                "action": "create",
                "setup": "0",
                "name": "Bad Host Face Sketch",
                "face_id": 999_999
            }),
        };
        let (is_err, payload) = session.call_tool("sketch_manage", args)?;
        let manifest = session.read_project_manifest()?;
        Ok(McpSketchFaultObs {
            fault,
            rejected: is_err,
            error_message: error_payload_text(&payload),
            sketch_count_after: manifest.sketches.len(),
        })
    }

    pub(super) fn mcp_measure_cad_target_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        target: McpCadMeasureTarget,
    ) -> Result<McpCadMeasureObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_cad_measure", env.project, env.model_bytes)?;
        let sk_id = env
            .project
            .sketches
            .first()
            .map(|s| s.id.clone())
            .unwrap_or_else(|| "sk_pair".to_string());
        let args = match target {
            McpCadMeasureTarget::Edge => json!({ "mode": "edge", "edge_a": 0 }),
            McpCadMeasureTarget::Edges => json!({ "mode": "edges", "edge_a": 0, "edge_b": 1 }),
            McpCadMeasureTarget::Vertex => json!({ "mode": "vertex", "vertex_a": 0 }),
            McpCadMeasureTarget::Vertices => {
                json!({ "mode": "vertices", "vertex_a": 0, "vertex_b": 1 })
            }
            McpCadMeasureTarget::MeshPoint => json!({
                "mode": "mesh_point",
                "point_a": [0.0, 0.0, 0.0],
                "normal_a": [0.0, 0.0, 1.0],
                "point_b": [15.0, 0.0, 0.0],
                "normal_b": [0.0, 0.0, 1.0]
            }),
            McpCadMeasureTarget::SketchPair => json!({
                "mode": "sketch_pair",
                "sketch_a": sk_id,
                "entity_a": 0,
                "sketch_b": sk_id,
                "entity_b": 1
            }),
        };
        let rep: CadMeasurementReport = session.call_tool_typed("measure", args)?;
        let metric = rep
            .distance_3d_mm
            .or(rep.primary_value_mm)
            .or(rep.perpendicular_gap_mm)
            .or(rep.distance_xy_mm)
            .unwrap_or_else(|| {
                (rep.anchor_a_wcs[0].hypot(rep.anchor_a_wcs[1])).hypot(rep.anchor_a_wcs[2])
            });
        Ok(McpCadMeasureObs {
            target,
            has_measurement_payload: !rep.summary_mm.trim().is_empty(),
            primary_metric_mm: metric,
            distance_mm: rep.distance_3d_mm.or(rep.distance_xy_mm),
            metric_label: rep.summary_mm,
        })
    }

    pub(super) fn mcp_inspect_generated_toolpath_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
    ) -> Result<McpToolpathInspectObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_tp_inspect", env.project, env.model_bytes)?;
        let op_id = env
            .project
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .map(|o| o.id.clone())
            .ok_or_else(|| StepError::MissingState("operation for toolpath_inspect".into()))?;
        let _gen = session.call_tool_ok("generate", json!({ "setup": "0" }))?;
        let rep: ToolpathInspectionReport = session.call_tool_typed(
            "toolpath_inspect",
            json!({ "setup": "0", "op": op_id, "include_clearances": true }),
        )?;
        let clearance_z = env
            .project
            .setups
            .first()
            .map(|s| s.heights.clearance.offset.value_mm)
            .unwrap_or(15.0);
        Ok(McpToolpathInspectObs {
            op_id: rep.summary.op_id,
            segment_count: rep.summary.segment_count,
            rapid_move_count: rep.summary.rapid_move_count,
            linear_move_count: rep.summary.linear_move_count,
            cutting_z_min_wcs: rep.cutting_bounds_min_wcs[2],
            cutting_z_max_wcs: rep.cutting_bounds_max_wcs[2],
            clearance_z_wcs: clearance_z,
        })
    }

    pub(super) fn mcp_run_tools_calc_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        diameter_mm: f64,
        sfm_m_min: f64,
        chipload_mm: f64,
    ) -> Result<McpToolsCalcObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_tools_calc", env.project, env.model_bytes)?;
        let ae_mm = diameter_mm * 0.15;
        let resp = session.call_tool_ok(
            "tools_calc",
            json!({
                "diameter_mm": diameter_mm,
                "flutes": 3,
                "surface_speed_m_min": sfm_m_min,
                "chipload_mm": chipload_mm,
                "ae_mm": ae_mm,
                "max_thinning_mult": 2.5
            }),
        )?;
        let ct = &resp["chip_thinning"];
        Ok(McpToolsCalcObs {
            diameter_mm: resp["diameter_mm"].as_f64().unwrap_or(0.0),
            rpm: resp["rpm"].as_f64().unwrap_or(0.0),
            surface_speed_m_min: resp["surface_speed_m_min"].as_f64().unwrap_or(0.0),
            sfm: resp["sfm"].as_f64().unwrap_or(0.0),
            chipload_mm: resp["chipload_mm"].as_f64().unwrap_or(0.0),
            base_feed_mm_min: resp["feed_mm_min"].as_f64().unwrap_or(0.0),
            thinning_active: ct["thinning_active"].as_bool().unwrap_or(false),
            compensated_feed_mm_min: ct["compensated_feed_mm_min"].as_f64().unwrap_or(0.0),
            applied_multiplier: ct["applied_multiplier"].as_f64().unwrap_or(0.0),
        })
    }

    pub(super) fn mcp_match_tool_preset_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
    ) -> Result<McpToolsMatchPresetObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_match_preset", env.project, env.model_bytes)?;
        let tool_id = env
            .project
            .tools
            .first()
            .map(|t| t.id.0.clone())
            .ok_or_else(|| StepError::MissingState("primary project tool".into()))?;
        let resp = session.call_tool_ok(
            "tools_match_preset",
            json!({
                "tool": tool_id,
                "scope": "project",
                "material": "aluminum-6061-t6"
            }),
        )?;
        let dp = &resp["derived_preset"];
        Ok(McpToolsMatchPresetObs {
            tool_id: resp["tool_id"].as_str().unwrap_or_default().to_string(),
            material_id: resp["material_id"].as_str().unwrap_or_default().to_string(),
            derived_rpm: dp["spindle_rpm"].as_f64().unwrap_or(0.0),
            derived_feed_mm_min: dp["cutting_feed_mm_min"].as_f64().unwrap_or(0.0),
            derived_chipload_mm: dp["chipload_mm_tooth"].as_f64().unwrap_or(0.0),
        })
    }

    pub(super) fn mcp_remove_tool_preset_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        preset_id: &str,
    ) -> Result<McpRemovePresetObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_remove_preset", env.project, env.model_bytes)?;
        let tool_id = env
            .project
            .tools
            .first()
            .map(|t| t.id.0.clone())
            .ok_or_else(|| StepError::MissingState("primary project tool".into()))?;
        let resp = session.call_tool_ok(
            "tools_manage",
            json!({
                "action": "remove_preset",
                "tool": tool_id,
                "preset_id": preset_id
            }),
        )?;
        let manifest = session.read_project_manifest()?;
        let remaining_preset_ids = manifest
            .tools
            .iter()
            .find(|t| t.id.0 == tool_id)
            .map(|t| t.presets.iter().map(|p| p.id.clone()).collect())
            .unwrap_or_default();
        Ok(McpRemovePresetObs {
            tool_id,
            removed_preset_id: resp["removed_preset_id"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            remaining_preset_ids,
        })
    }

    pub(super) fn mcp_sync_tools_from_machine_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
    ) -> Result<McpSyncMachineToolsObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_sync_machine_tools", env.project, env.model_bytes)?;
        let machine_id = "milo-1.5";
        let expected_machine_tool_count =
            chip_machines::resolve_machine_definition_in(machine_id, None, None)
                .map(|m| m.tools.len())
                .unwrap_or(1);
        let resp = session.call_tool_ok(
            "tools_manage",
            json!({
                "action": "sync_from_machine",
                "machine": machine_id,
                "overwrite_existing": true,
                "prune_unused": false
            }),
        )?;
        let added = resp["added_count"].as_u64().unwrap_or(0) as usize;
        let updated = resp["updated_count"].as_u64().unwrap_or(0) as usize;
        let total = resp["total_project_tools"].as_u64().unwrap_or(0) as usize;
        Ok(McpSyncMachineToolsObs {
            machine_id: resp["machine_id"].as_str().unwrap_or_default().to_string(),
            expected_machine_tool_count,
            total_project_tools: total,
            added_or_updated_count: added + updated,
        })
    }

    pub(super) fn mcp_read_static_catalog_resource_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        resource: McpCatalogResourceUri,
    ) -> Result<McpStaticCatalogResourceObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_static_resource", env.project, env.model_bytes)?;
        let uri = match resource {
            McpCatalogResourceUri::Machines => URI_MACHINES,
            McpCatalogResourceUri::Materials => URI_MATERIALS,
            McpCatalogResourceUri::GlobalTools => URI_TOOLS_GLOBAL,
        };
        let payload: Value = session.read_resource_json(uri)?;
        let (item_count, contains_expected_builtin) = match resource {
            McpCatalogResourceUri::Machines => {
                let arr = payload["machines"]
                    .as_array()
                    .or_else(|| payload.as_array());
                let n = arr.map_or(0, Vec::len);
                let has =
                    arr.is_some_and(|a| a.iter().any(|m| m["id"].as_str() == Some("generic")));
                (n, has)
            }
            McpCatalogResourceUri::Materials => {
                let arr = payload["materials"]
                    .as_array()
                    .or_else(|| payload.as_array());
                let n = arr.map_or(0, Vec::len);
                let has = arr.is_some_and(|a| {
                    a.iter()
                        .any(|m| m["id"].as_str() == Some("aluminum-6061-t6"))
                });
                (n, has)
            }
            McpCatalogResourceUri::GlobalTools => {
                let arr = payload["tools"].as_array().or_else(|| payload.as_array());
                let n = arr.map_or(0, Vec::len);
                let has = arr.is_some_and(|a| {
                    a.iter().any(|t| {
                        t["geometry"].is_object() && t["id"].as_str().is_some_and(|s| !s.is_empty())
                    })
                });
                (n, has)
            }
        };
        Ok(McpStaticCatalogResourceObs {
            resource,
            uri: uri.to_string(),
            item_count,
            contains_expected_builtin,
        })
    }

    pub(super) fn mcp_apply_face_selection_mode_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        mode: McpSelectionEditMode,
    ) -> Result<McpFaceSelectModeObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_op_select_mode", env.project, env.model_bytes)?;
        let entities = session.call_tool_ok("measure", json!({ "mode": "entities" }))?;
        let planar_ids = first_planar_face_ids(&entities)?;
        let f0 = planar_ids[0];
        let f1 = planar_ids.get(1).copied().unwrap_or(f0);
        let op_id = env
            .project
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .map(|o| o.id.clone())
            .ok_or_else(|| StepError::MissingState("operation for op_select".into()))?;
        let _seed = session.call_tool_ok(
            "op_select",
            json!({ "op": op_id, "mode": "replace", "target": "machining", "faces": [f0] }),
        )?;
        let (mode_str, target_face, expected_count) = match mode {
            McpSelectionEditMode::Append => ("append", f1, if f1 != f0 { 2 } else { 1 }),
            McpSelectionEditMode::Toggle => ("toggle", f0, 0),
        };
        let resp = session.call_tool_ok(
            "op_select",
            json!({ "op": op_id, "mode": mode_str, "target": "machining", "faces": [target_face] }),
        )?;
        let manifest = session.read_project_manifest()?;
        let selection_count = manifest
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .map(|o| o.selections.len())
            .unwrap_or(0);
        Ok(McpFaceSelectModeObs {
            mode,
            selection_count,
            expected_count,
            changed: resp["changed"].as_bool().unwrap_or(false),
        })
    }

    pub(super) fn mcp_assign_boundary_target_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        target: McpSelectionTargetMode,
    ) -> Result<McpBoundaryTargetObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_op_boundary_target", env.project, env.model_bytes)?;
        let entities = session.call_tool_ok("measure", json!({ "mode": "entities" }))?;
        let f0 = first_planar_face_ids(&entities)?[0];
        let op_id = env
            .project
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .map(|o| o.id.clone())
            .ok_or_else(|| StepError::MissingState("operation for boundary target".into()))?;
        let target_str = match target {
            McpSelectionTargetMode::LocalAvoid => "local_avoid",
            McpSelectionTargetMode::Machining => "machining",
        };
        let resp = session.call_tool_ok(
            "op_select",
            json!({ "op": op_id, "mode": "replace", "target": target_str, "faces": [f0] }),
        )?;
        let manifest = session.read_project_manifest()?;
        let op = manifest
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .ok_or_else(|| StepError::Execution("op missing from manifest".into()))?;
        Ok(McpBoundaryTargetObs {
            target,
            local_avoid_count: op.avoid.selections.len(),
            machining_count: op.selections.len(),
            changed: resp["changed"].as_bool().unwrap_or(false),
        })
    }

    pub(super) fn mcp_configure_rest_source_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        mode: McpRestSourceMode,
    ) -> Result<McpRestSourceObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_rest_source", env.project, env.model_bytes)?;
        let op_id = env
            .project
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .map(|o| o.id.clone())
            .ok_or_else(|| StepError::MissingState("operation for rest source".into()))?;
        let rest_str = match mode {
            McpRestSourceMode::Preceding => "preceding",
            McpRestSourceMode::ReferenceTool => "reference_tool",
        };
        let _resp =
            session.call_tool_ok("op_edit", json!({ "op": op_id, "rest_mode": rest_str }))?;
        let manifest = session.read_project_manifest()?;
        let op = manifest
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .ok_or_else(|| StepError::Execution("op missing from manifest".into()))?;
        let (is_prec, is_prev, prev_dia) = match &op.passes.rest_machining.mode {
            RestMachiningMode::FromPrecedingOperations { .. } => (true, false, None),
            RestMachiningMode::FromPreviousTool {
                prev_tool_diameter, ..
            } => (false, true, Some(prev_tool_diameter.value_mm)),
            RestMachiningMode::Disabled => (false, false, None),
        };
        Ok(McpRestSourceObs {
            mode,
            persisted_is_preceding: is_prec,
            persisted_is_prev_tool: is_prev,
            prev_tool_dia_mm: prev_dia,
        })
    }

    pub(super) fn mcp_configure_setup_mode_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        mode: McpSetupModeKind,
    ) -> Result<McpSetupModeObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_setup_mode", env.project, env.model_bytes)?;
        let resp = match mode {
            McpSetupModeKind::RelativeBox => session.call_tool_ok(
                "setup_set_stock",
                json!({
                    "setup": "0",
                    "mode": "relative_box",
                    "side_x": 3.0,
                    "side_y": 4.0,
                    "top_z": 1.5,
                    "bottom_z": 2.0,
                    "round_increment_mm": 1.0
                }),
            )?,
            McpSetupModeKind::Indexed3Plus1 => session.call_tool_ok(
                "setup_set_rotary",
                json!({
                    "setup": "0",
                    "mode": "indexed_3plus1",
                    "axis": "a",
                    "chuck_diameter_mm": 80.0,
                    "chuck_length_mm": 55.0,
                    "clearance_radius_mm": 48.0
                }),
            )?,
            McpSetupModeKind::FixedBox => session.call_tool_ok(
                "setup_set_stock",
                json!({
                    "setup": "0",
                    "mode": "fixed_box",
                    "width_x": 110.0,
                    "depth_y": 80.0,
                    "height_z": 24.0
                }),
            )?,
            McpSetupModeKind::RelativeCylinder => session.call_tool_ok(
                "setup_set_stock",
                json!({
                    "setup": "0",
                    "mode": "relative_cylinder",
                    "axis": "x",
                    "radial_offset_mm": 2.5,
                    "top_offset_mm": 1.5,
                    "bottom_offset_mm": 1.0
                }),
            )?,
        };
        let manifest = session.read_project_manifest()?;
        let setup = manifest
            .setups
            .first()
            .ok_or_else(|| StepError::Execution("setup missing from manifest".into()))?;
        Ok(McpSetupModeObs {
            mode,
            is_relative_box: matches!(setup.stock, StockConfig::RelativeBox { .. }),
            is_indexed_3plus1: setup.rotary.mode == RotaryDriveMode::Indexed3Plus1,
            is_fixed_box: matches!(setup.stock, StockConfig::FixedBox { .. }),
            is_relative_cylinder: matches!(setup.stock, StockConfig::RelativeCylinder { .. }),
            changed: resp["changed"].as_bool().unwrap_or(false),
        })
    }

    pub(super) fn mcp_enable_auto_avoid_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
    ) -> Result<McpAutoAvoidObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_auto_avoid", env.project, env.model_bytes)?;
        let resp = session.call_tool_ok(
            "workholding_add",
            json!({
                "action": "set_auto_avoid",
                "setup": "0",
                "enabled": true
            }),
        )?;
        let manifest = session.read_project_manifest()?;
        let persisted_enabled = manifest
            .setups
            .first()
            .is_some_and(|s| s.auto_avoid_fixtures_on_rapids);
        Ok(McpAutoAvoidObs {
            enabled_in_response: resp["enabled"].as_bool().unwrap_or(false),
            persisted_enabled,
        })
    }

    pub(super) fn mcp_update_plate_clamp_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
    ) -> Result<McpUpdateClampObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_update_clamp", env.project, env.model_bytes)?;
        let expected_col = 2_i32;
        let expected_row = 2_i32;
        let expected_bolt_dia = 8.0_f64;
        let resp = session.call_tool_ok(
            "workholding_add",
            json!({
                "action": "update_clamp",
                "setup": "0",
                "clamp_idx": 0,
                "grid": [expected_col, expected_row],
                "bolt_diameter_mm": expected_bolt_dia,
                "yaw_deg": 90.0,
                "snap_to_nearest_valid": true
            }),
        )?;
        let manifest = session.read_project_manifest()?;
        let clamp = manifest
            .setups
            .first()
            .and_then(|s| {
                s.fixtures.iter().find_map(|f| match &f.kind {
                    FixtureKind::FixturePlate { clamps, .. } => clamps.first(),
                    _ => None,
                })
            })
            .ok_or_else(|| StepError::Execution("plate clamp missing from manifest".into()))?;
        Ok(McpUpdateClampObs {
            clamp_id: clamp.id.clone(),
            grid_col: clamp.bolt_grid.col,
            grid_row: clamp.bolt_grid.row,
            expected_col,
            expected_row,
            bolt_diameter_mm: clamp.bolt_diameter.value_mm,
            expected_bolt_diameter_mm: expected_bolt_dia,
            changed: resp["changed"].as_bool().unwrap_or(false),
        })
    }

    pub(super) fn mcp_inspect_cad_asset_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        target: McpCadInspectTarget,
    ) -> Result<McpCadInspectAssetObs, StepError> {
        let (dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_cad_inspect_asset", env.project, env.model_bytes)?;
        let args = match target {
            McpCadInspectTarget::Dxf => {
                let dxf = "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
                           0\nSECTION\n2\nENTITIES\n\
                           0\nCIRCLE\n8\n0\n10\n0.0\n20\n0.0\n40\n12.0\n\
                           0\nENDSEC\n0\nEOF\n";
                let p = TempWorkspacePool::write_file(&dir, "asset.dxf", dxf.as_bytes())?;
                json!({ "path": p.to_string_lossy() })
            }
            McpCadInspectTarget::Svg => {
                let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="30mm" viewBox="0 0 40 30"><rect x="2" y="2" width="36" height="26"/></svg>"#;
                let p = TempWorkspacePool::write_file(&dir, "asset.svg", svg.as_bytes())?;
                json!({ "path": p.to_string_lossy() })
            }
            McpCadInspectTarget::Stl => {
                let stl = crate::builders::geometry::box_stl_bytes(0.0, 0.0, 0.0, 30.0, 20.0, 10.0);
                let p = TempWorkspacePool::write_file(&dir, "asset.stl", &stl)?;
                json!({ "path": p.to_string_lossy(), "unit_override": "mm" })
            }
            McpCadInspectTarget::ProjectModelId => {
                let mid = env
                    .project
                    .primary_part_model()
                    .map(|m| m.id.clone())
                    .unwrap_or_else(|| "model_1".to_string());
                json!({ "model_id": mid, "include_topology": true, "expand_face": 0 })
            }
        };
        let resp = session.call_tool_ok("cad_inspect", args)?;
        let (format_label, geometry_count) = match target {
            McpCadInspectTarget::Dxf | McpCadInspectTarget::Svg => (
                resp["format"].as_str().unwrap_or_default().to_string(),
                resp["entity_count"].as_u64().unwrap_or(0) as usize,
            ),
            McpCadInspectTarget::Stl => (
                "stl".to_string(),
                resp["triangle_count"].as_u64().unwrap_or(0) as usize,
            ),
            McpCadInspectTarget::ProjectModelId => (
                "project_model".to_string(),
                resp["face_count"].as_u64().unwrap_or(0) as usize,
            ),
        };
        Ok(McpCadInspectAssetObs {
            target,
            format_label,
            geometry_count,
        })
    }

    pub(super) fn mcp_query_layout_clearances_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
    ) -> Result<McpLayoutClearancesObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_layout_clearances", env.project, env.model_bytes)?;
        let resp = session.call_tool_ok(
            "measure",
            json!({ "mode": "layout_clearances", "setup": "0" }),
        )?;
        let border = &resp["stock_border_margins"];
        let margin_keys = [
            "min_x_mm",
            "max_x_mm",
            "min_y_mm",
            "max_y_mm",
            "min_z_mm",
            "max_z_mm",
            "min_xy_margin_mm",
        ];
        let vals: Vec<f64> = margin_keys
            .iter()
            .filter_map(|k| border[*k].as_f64())
            .collect();
        Ok(McpLayoutClearancesObs {
            stock_margin_count: vals.len(),
            all_margins_finite: !vals.is_empty() && vals.iter().all(|v| v.is_finite()),
        })
    }

    pub(super) fn mcp_query_tool_profile_probes_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
    ) -> Result<McpToolProfileProbeObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_tool_profile", env.project, env.model_bytes)?;
        let tool_id = env
            .project
            .tools
            .first()
            .map(|t| t.id.0.clone())
            .ok_or_else(|| StepError::MissingState("project tool".into()))?;
        let resp = session.call_tool_ok(
            "tools_inspect",
            json!({
                "tool": tool_id,
                "scope": "auto",
                "probe_dz_mm": [0.0, 2.0, 6.0]
            }),
        )?;
        let probes = resp["probes"].as_array().map_or(0, Vec::len);
        let max_dia = resp["probes"]
            .as_array()
            .and_then(|arr| {
                arr.iter()
                    .filter_map(|p| p["diameter_mm"].as_f64())
                    .reduce(f64::max)
            })
            .unwrap_or(0.0);
        Ok(McpToolProfileProbeObs {
            tool_id,
            probe_count: probes,
            max_probed_diameter_mm: max_dia,
        })
    }

    pub(super) fn mcp_edit_specialty_cutter_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        cutter: CliSpecialtyCutterKind,
    ) -> Result<McpSpecialtyCutterEditObs, StepError> {
        let (_dir, _proj, _step, mut session) = self.open_surface_session(
            "bdd_mcp_edit_specialty_cutter",
            env.project,
            env.model_bytes,
        )?;
        let tool_id = env
            .project
            .tools
            .last()
            .map(|t| t.id.0.clone())
            .ok_or_else(|| StepError::MissingState("specialty project tool".into()))?;
        let args = match cutter {
            CliSpecialtyCutterKind::Ball => json!({
                "action": "edit", "tool": tool_id, "diameter_mm": 6.5, "flute_length_mm": 19.0,
                "overall_length_mm": 54.0, "shank_diameter_mm": 6.5, "flutes": 2
            }),
            CliSpecialtyCutterKind::BullNose => json!({
                "action": "edit", "tool": tool_id, "diameter_mm": 8.5, "corner_radius_mm": 1.2,
                "flute_length_mm": 22.0, "overall_length_mm": 60.0, "shank_diameter_mm": 8.5, "flutes": 4
            }),
            CliSpecialtyCutterKind::Chamfer => json!({
                "action": "edit", "tool": tool_id, "diameter_mm": 10.5, "tip_diameter_mm": 1.2,
                "included_angle_deg": 90.0, "flute_length_mm": 12.0, "overall_length_mm": 52.0,
                "shank_diameter_mm": 10.5, "flutes": 3
            }),
            CliSpecialtyCutterKind::Lollipop => json!({
                "action": "edit", "tool": tool_id, "diameter_mm": 6.5, "flute_length_mm": 6.5,
                "overall_length_mm": 55.0, "shank_diameter_mm": 6.5, "flutes": 4
            }),
            CliSpecialtyCutterKind::Dovetail => json!({
                "action": "edit", "tool": tool_id, "diameter_mm": 14.0, "flute_length_mm": 5.0,
                "corner_radius_mm": 0.3, "overall_length_mm": 56.0, "shank_diameter_mm": 8.0, "flutes": 4
            }),
            CliSpecialtyCutterKind::SlotMill => json!({
                "action": "edit", "tool": tool_id, "diameter_mm": 16.5, "flute_length_mm": 3.2,
                "corner_radius_mm": 0.25, "overall_length_mm": 58.0, "shank_diameter_mm": 8.0, "flutes": 4
            }),
            CliSpecialtyCutterKind::ThreadMill => json!({
                "action": "edit", "tool": tool_id, "diameter_mm": 6.2, "flute_length_mm": 10.0,
                "overall_length_mm": 54.0, "shank_diameter_mm": 6.2, "flutes": 3
            }),
            CliSpecialtyCutterKind::TaperedBall => json!({
                "action": "edit", "tool": tool_id, "tip_diameter_mm": 1.8, "taper_angle_deg": 5.5,
                "flute_length_mm": 26.0, "overall_length_mm": 66.0, "shank_diameter_mm": 6.0, "flutes": 2
            }),
        };
        let resp = session.call_tool_ok("tools_manage", args)?;
        let manifest = session.read_project_manifest()?;
        let updated = manifest
            .tools
            .iter()
            .find(|t| t.id.0 == tool_id)
            .ok_or_else(|| StepError::Execution("updated specialty tool missing".into()))?;
        Ok(McpSpecialtyCutterEditObs {
            cutter,
            updated_tool_id: resp["updated_tool_id"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            changed: resp["changed"].as_bool().unwrap_or(false),
            diameter_or_tip_mm: updated.geometry.cutting_diameter_mm(),
        })
    }

    pub(super) fn mcp_duplicate_global_tool_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
    ) -> Result<McpGlobalToolActionObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_dup_global_tool", env.project, env.model_bytes)?;
        let list = session.call_tool_ok("tools_list", json!({ "scope": "global" }))?;
        let first_id = list["tools"]
            .as_array()
            .and_then(|arr| arr.first())
            .and_then(|t| t["id"].as_str())
            .ok_or_else(|| StepError::Execution("global tools list empty".into()))?
            .to_string();
        let dup = session.call_tool_ok(
            "tools_manage",
            json!({
                "action": "duplicate",
                "scope": "global",
                "tool": first_id,
                "new_id": "bdd_global_clone",
                "name": "Cloned Global Cutter",
                "tool_number": 88
            }),
        )?;
        Ok(McpGlobalToolActionObs {
            duplicated_tool_id: dup["duplicated_tool_id"].as_str().map(ToOwned::to_owned),
            tool_count: dup["tool_count"].as_u64().unwrap_or(0) as usize,
            synced_count: 0,
        })
    }

    pub(super) fn mcp_sync_tools_from_global_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
    ) -> Result<McpGlobalToolActionObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_sync_global_tools", env.project, env.model_bytes)?;
        let resp = session.call_tool_ok(
            "tools_manage",
            json!({
                "action": "sync_from_global",
                "overwrite_existing": true,
                "prune_unused": false
            }),
        )?;
        let added = resp["added_count"].as_u64().unwrap_or(0) as usize;
        let updated = resp["updated_count"].as_u64().unwrap_or(0) as usize;
        Ok(McpGlobalToolActionObs {
            duplicated_tool_id: None,
            tool_count: resp["total_project_tools"].as_u64().unwrap_or(0) as usize,
            synced_count: added + updated,
        })
    }

    pub(super) fn mcp_configure_contour_tabs_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
    ) -> Result<McpContourTabsOrSilObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_contour_tabs", env.project, env.model_bytes)?;
        let op_id = env
            .project
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .map(|o| o.id.clone())
            .ok_or_else(|| StepError::MissingState("contour operation".into()))?;
        let _ = session.call_tool_ok(
            "op_edit",
            json!({
                "op": op_id,
                "tabs_count": 4,
                "tabs_width": "5.0",
                "tabs_height": "2.0",
                "tabs_shape": "triangular",
                "shared_tabs": true,
                "shared_tab_max_gap_mm": 12.0,
                "feed_opt": true
            }),
        )?;
        let manifest = session.read_project_manifest()?;
        let op = manifest
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .ok_or_else(|| StepError::Execution("contour op missing".into()))?;
        let (tabs_enabled, shared_tabs_enabled) = match &op.strategy {
            Some(StrategyParams::Contour2D(c)) => (c.tabs.enabled, c.tabs.shared_tabs),
            _ => (false, false),
        };
        Ok(McpContourTabsOrSilObs {
            tabs_enabled,
            shared_tabs_enabled,
            has_outer_silhouette: false,
            selection_count: op.selections.len(),
        })
    }

    pub(super) fn mcp_select_part_outer_silhouettes_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
    ) -> Result<McpContourTabsOrSilObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_part_outer_sil", env.project, env.model_bytes)?;
        let op_id = env
            .project
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .map(|o| o.id.clone())
            .ok_or_else(|| StepError::MissingState("contour operation".into()))?;
        let _ = session.call_tool_ok(
            "op_select",
            json!({
                "op": op_id,
                "mode": "replace",
                "target": "machining",
                "part_outer_silhouettes": true
            }),
        )?;
        let manifest = session.read_project_manifest()?;
        let op = manifest
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .ok_or_else(|| StepError::Execution("contour op missing".into()))?;
        let has_outer_silhouette = op
            .selections
            .iter()
            .any(|s| matches!(s, GeometrySelectionItem::PartOuterSilhouettes { .. }));
        Ok(McpContourTabsOrSilObs {
            tabs_enabled: false,
            shared_tabs_enabled: false,
            has_outer_silhouette,
            selection_count: op.selections.len(),
        })
    }

    pub(super) fn mcp_update_fixture_kind_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        kind: McpFixtureUpdateKind,
    ) -> Result<McpFixtureUpdateObs, StepError> {
        let (_dir, _proj, _step, mut session) =
            self.open_surface_session("bdd_mcp_fixture_update", env.project, env.model_bytes)?;
        let fixture_id = env
            .project
            .setups
            .first()
            .and_then(|s| s.fixtures.first())
            .map(|f| f.id.clone())
            .ok_or_else(|| StepError::MissingState("setup fixture".into()))?;
        let args = match kind {
            McpFixtureUpdateKind::Clamp => json!({
                "action": "update", "setup": "0", "id": fixture_id,
                "x_mm": 22.0, "y_mm": -14.0, "z_ref": "stock_top", "z_offset_mm": 1.0,
                "yaw_deg": 45.0, "strap_length_mm": 44.0, "strap_width_mm": 18.0,
                "strap_height_mm": 10.0, "nose_overhang_mm": 6.0
            }),
            McpFixtureUpdateKind::Spoilboard => json!({
                "action": "update", "setup": "0", "id": fixture_id,
                "z_ref": "stock_bottom", "z_offset_mm": -0.5, "thickness_mm": 19.0, "margin_xy_mm": 25.0
            }),
            McpFixtureUpdateKind::BoxKeepOut => json!({
                "action": "update", "setup": "0", "id": fixture_id,
                "center_wcs_mm": [10.0, 5.0, 2.0], "size_wcs_mm": [22.0, 14.0, 12.0], "yaw_deg": 30.0
            }),
            McpFixtureUpdateKind::CylinderKeepOut => json!({
                "action": "update", "setup": "0", "id": fixture_id,
                "x_mm": 12.0, "y_mm": -8.0, "z_bottom_mm": 0.0, "z_top_mm": 18.0, "diameter_mm": 16.0
            }),
            McpFixtureUpdateKind::FixturePlate => json!({
                "action": "update", "setup": "0", "id": fixture_id,
                "z_ref": "stock_bottom", "z_offset_mm": 0.0, "x_mm": 4.0, "y_mm": -4.0,
                "plate_width_x_mm": 240.0, "plate_depth_y_mm": 180.0, "plate_thickness_mm": 16.0
            }),
            McpFixtureUpdateKind::RotaryModule => json!({
                "action": "update", "setup": "0", "id": fixture_id,
                "chuck_kind": "4_jaw", "jaw_orientation": "reverse", "include_tailstock": false,
                "chuck_diameter_mm": 75.0, "chuck_length_mm": 52.0
            }),
        };
        let resp = session.call_tool_ok("workholding_add", args)?;
        let manifest = session.read_project_manifest()?;
        let updated = manifest
            .setups
            .first()
            .and_then(|s| s.fixtures.iter().find(|f| f.id == fixture_id))
            .ok_or_else(|| StepError::Execution("updated fixture missing".into()))?;
        let verified_override = match (&updated.kind, kind) {
            (FixtureKind::ToeClamp { strap_length, .. }, McpFixtureUpdateKind::Clamp) => {
                (strap_length.value_mm - 44.0).abs() < 1e-4
            }
            (FixtureKind::Spoilboard { thickness, .. }, McpFixtureUpdateKind::Spoilboard) => {
                (thickness.value_mm - 19.0).abs() < 1e-4
            }
            (FixtureKind::BoxKeepOut { yaw_deg, .. }, McpFixtureUpdateKind::BoxKeepOut) => {
                (*yaw_deg - 30.0).abs() < 1e-4
            }
            (
                FixtureKind::CylinderKeepOut { diameter, .. },
                McpFixtureUpdateKind::CylinderKeepOut,
            ) => (diameter.value_mm - 16.0).abs() < 1e-4,
            (
                FixtureKind::FixturePlate { plate_width_x, .. },
                McpFixtureUpdateKind::FixturePlate,
            ) => (plate_width_x.value_mm - 240.0).abs() < 1e-4,
            (FixtureKind::RotaryModule(spec), McpFixtureUpdateKind::RotaryModule) => {
                !spec.include_tailstock && (spec.chuck_diameter.value_mm - 75.0).abs() < 1e-4
            }
            _ => false,
        };
        Ok(McpFixtureUpdateObs {
            kind,
            fixture_id,
            changed: resp["changed"].as_bool().unwrap_or(false),
            verified_override,
        })
    }
}
