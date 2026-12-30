//! Step bindings and pure read-only verifiers for MCP face-anchored sketch authoring,
//! entity/layer mutations, CAD/toolpath inspection, tool calculator/presets/resources,
//! operation selections/boundaries/rest sources, setup modes, and fixture clamp updates.

use chip_cam::{
    FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePreset, GeometrySelectionItem,
    GridCoord, Operation, OperationKind, RotaryFixturePreset,
};
use chip_math::{DVec2, DVec3, ParamLength};
use chip_sketch::{
    RectAnchorMode, SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef,
};
use chip_tools::{CutterGeometry, CutterKind, CuttingPreset, SurfaceSpeedPresetSpec};

use crate::{
    driver::cli_mcp_authoring_types::{
        McpAutoAvoidObs, McpBoundaryTargetObs, McpCadInspectAssetObs, McpCadMeasureObs,
        McpContourTabsOrSilObs, McpFaceAnchoredSketchObs, McpFaceSelectModeObs,
        McpFixtureUpdateObs, McpGlobalToolActionObs, McpLayoutClearancesObs, McpRemovePresetObs,
        McpRestSourceObs, McpSetupModeObs, McpSketchEntityMutationObs, McpSketchFaultObs,
        McpSketchInspectObs, McpSketchLayerMutationObs, McpSpecialtyCutterEditObs,
        McpStaticCatalogResourceObs, McpSyncMachineToolsObs, McpToolProfileProbeObs,
        McpToolpathInspectObs, McpToolsCalcObs, McpToolsMatchPresetObs, McpUpdateClampObs,
        SurfaceProjectEnv,
    },
    registry::{StepError, StepRegistry},
    steps::params::{
        CliSpecialtyCutterKind, McpCadInspectTarget, McpCadMeasureTarget, McpCatalogResourceUri,
        McpFaceOriginMode, McpFixtureUpdateKind, McpRestSourceMode, McpSelectionEditMode,
        McpSelectionTargetMode, McpSetupModeKind, McpSketchEntityMutation, McpSketchFaultKind,
        McpSketchLayerMutation,
    },
    template::StepArgs,
    world::BddWorld,
};

const CUSTOM_REMOVABLE_PRESET_ID: &str = "bdd_mcp_removable_preset";

/// Pure-data per-scenario state slot on [`BddWorld`] for MCP authoring and resource scenarios.
#[derive(Debug, Clone, Default)]
pub struct McpAuthoringState {
    pub face_sketch: Option<McpFaceAnchoredSketchObs>,
    pub sketch_entity_mut: Option<McpSketchEntityMutationObs>,
    pub sketch_layer_mut: Option<McpSketchLayerMutationObs>,
    pub sketch_inspect: Option<McpSketchInspectObs>,
    pub sketch_fault: Option<McpSketchFaultObs>,
    pub cad_measure: Option<McpCadMeasureObs>,
    pub toolpath_inspect: Option<McpToolpathInspectObs>,
    pub tools_calc: Option<McpToolsCalcObs>,
    pub tools_match: Option<McpToolsMatchPresetObs>,
    pub remove_preset: Option<McpRemovePresetObs>,
    pub sync_machine_tools: Option<McpSyncMachineToolsObs>,
    pub static_resource: Option<McpStaticCatalogResourceObs>,
    pub face_select_mode: Option<McpFaceSelectModeObs>,
    pub boundary_target: Option<McpBoundaryTargetObs>,
    pub rest_source: Option<McpRestSourceObs>,
    pub setup_mode: Option<McpSetupModeObs>,
    pub auto_avoid: Option<McpAutoAvoidObs>,
    pub update_clamp: Option<McpUpdateClampObs>,
    pub cad_inspect_asset: Option<McpCadInspectAssetObs>,
    pub layout_clearances: Option<McpLayoutClearancesObs>,
    pub tool_profile_probe: Option<McpToolProfileProbeObs>,
    pub specialty_cutter_edit: Option<McpSpecialtyCutterEditObs>,
    pub global_tool_action: Option<McpGlobalToolActionObs>,
    pub contour_tabs_or_sil: Option<McpContourTabsOrSilObs>,
    pub fixture_update: Option<McpFixtureUpdateObs>,
}

/// Registers all MCP authoring, measurement, tool presets/calc/resources, and boundary/setup-mode steps.
pub fn register(reg: &mut StepRegistry) {
    // ── Given ────────────────────────────────────────────────────────────────────────────────────
    reg.given_template(
        "an automation sketch containing two rectangular entities of width {w:VarNum} mm and height {h:VarNum} mm",
        given_automation_sketch_two_rects,
    );
    reg.given(
        "two automation sketch layers exist in the project",
        given_two_automation_sketches,
    );
    reg.given_template(
        "an automation sketch with two circles separated by {dx:VarNum} mm along X",
        given_automation_sketch_two_circles,
    );
    reg.given(
        "a custom cutting preset exists on the primary project tool",
        given_custom_preset_on_primary_tool,
    );
    reg.given(
        "a pocket operation with one preselected planar face",
        given_pocket_op_with_one_face,
    );
    reg.given(
        "automatic fixture avoidance is disabled on the setup",
        given_auto_avoid_disabled,
    );
    reg.given(
        "a modular fixture plate with a bolt-down clamp exists on the setup",
        given_fixture_plate_with_clamp,
    );
    reg.given_param(
        "a specialty {cutter:CliSpecialtyCutterKind} cutter exists in the project tool library",
        given_specialty_cutter_in_project,
    );
    reg.given(
        "a 2D contour operation exists on the setup",
        given_contour_op_on_setup,
    );
    reg.given_param(
        "an automation {kind:McpFixtureUpdateKind} fixture exists on the setup",
        given_automation_fixture_on_setup,
    );

    // ── When ─────────────────────────────────────────────────────────────────────────────────────
    reg.when_param(
        "I create a face-anchored sketch using origin mode {mode:McpFaceOriginMode} through local automation",
        when_create_face_anchored_sketch,
    );
    reg.when_param(
        "I run automation sketch entity mutation {mutation:McpSketchEntityMutation}",
        when_mutate_sketch_entity,
    );
    reg.when_param(
        "I run automation sketch layer mutation {mutation:McpSketchLayerMutation}",
        when_mutate_sketch_layer,
    );
    reg.when(
        "I inspect the authored sketch through local automation",
        when_inspect_authored_sketch,
    );
    reg.when_param(
        "I submit an automation sketch request with fault {fault:McpSketchFaultKind}",
        when_probe_sketch_fault,
    );
    reg.when_param(
        "I measure CAD target {target:McpCadMeasureTarget} through local automation",
        when_measure_cad_target,
    );
    reg.when(
        "I inspect the generated operation toolpath through local automation",
        when_inspect_generated_toolpath,
    );
    reg.when_template(
        "I calculate feeds for {dia:VarNum} mm at {sfm:VarNum} m/min and {fz:VarNum} mm/tooth via local automation",
        when_run_tools_calc,
    );
    reg.when(
        "I match a cutting preset for the primary tool through local automation",
        when_match_tool_preset,
    );
    reg.when(
        "I remove the custom cutting preset from the primary tool through local automation",
        when_remove_tool_preset,
    );
    reg.when(
        "I synchronize project tools from the active machine through local automation",
        when_sync_tools_from_machine,
    );
    reg.when_param(
        "I read static catalog resource {resource:McpCatalogResourceUri} through local automation",
        when_read_static_resource,
    );
    reg.when_param(
        "I apply automation face selection mode {mode:McpSelectionEditMode} on the operation",
        when_apply_face_selection_mode,
    );
    reg.when_param(
        "I assign operation boundary target {target:McpSelectionTargetMode} through local automation",
        when_assign_boundary_target,
    );
    reg.when_param(
        "I configure operation rest-machining source {mode:McpRestSourceMode} through local automation",
        when_configure_rest_source,
    );
    reg.when_param(
        "I configure setup mode {mode:McpSetupModeKind} through local automation",
        when_configure_setup_mode,
    );
    reg.when(
        "I enable setup auto-avoid fixtures through local automation",
        when_enable_auto_avoid,
    );
    reg.when(
        "I update the modular fixture plate clamp through local automation",
        when_update_plate_clamp,
    );
    reg.when_param(
        "I inspect CAD asset target {target:McpCadInspectTarget} through local automation",
        |world, target| {
            let obs = with_surface_env(world, |drv, env| drv.mcp_inspect_cad_asset(env, target))?;
            world.mcp_authoring.cad_inspect_asset = Some(obs);
            Ok(())
        },
    );
    reg.when(
        "I query setup layout clearances through local automation",
        |world| {
            let obs = with_surface_env(world, |drv, env| drv.mcp_query_layout_clearances(env))?;
            world.mcp_authoring.layout_clearances = Some(obs);
            Ok(())
        },
    );
    reg.when(
        "I query the primary cutter axial profile through local automation",
        |world| {
            let obs = with_surface_env(world, |drv, env| drv.mcp_query_tool_profile_probes(env))?;
            world.mcp_authoring.tool_profile_probe = Some(obs);
            Ok(())
        },
    );
    reg.when_param(
        "I edit specialty {cutter:CliSpecialtyCutterKind} cutter geometry through local automation",
        |world, cutter| {
            let obs =
                with_surface_env(world, |drv, env| drv.mcp_edit_specialty_cutter(env, cutter))?;
            world.mcp_authoring.specialty_cutter_edit = Some(obs);
            Ok(())
        },
    );
    reg.when(
        "I duplicate a built-in cutter in the global library through local automation",
        |world| {
            let obs = with_surface_env(world, |drv, env| drv.mcp_duplicate_global_tool(env))?;
            world.mcp_authoring.global_tool_action = Some(obs);
            Ok(())
        },
    );
    reg.when(
        "I synchronize project tools from the global library through local automation",
        |world| {
            let obs = with_surface_env(world, |drv, env| drv.mcp_sync_tools_from_global(env))?;
            world.mcp_authoring.global_tool_action = Some(obs);
            Ok(())
        },
    );
    reg.when(
        "I configure holding tabs on the contour operation via local automation",
        |world| {
            let obs = with_surface_env(world, |drv, env| drv.mcp_configure_contour_tabs(env))?;
            world.mcp_authoring.contour_tabs_or_sil = Some(obs);
            Ok(())
        },
    );
    reg.when(
        "I select part outer silhouettes on the contour operation via local automation",
        |world| {
            let obs =
                with_surface_env(world, |drv, env| drv.mcp_select_part_outer_silhouettes(env))?;
            world.mcp_authoring.contour_tabs_or_sil = Some(obs);
            Ok(())
        },
    );
    reg.when_param(
        "I update the {kind:McpFixtureUpdateKind} fixture dimensions through local automation",
        |world, kind| {
            let obs = with_surface_env(world, |drv, env| drv.mcp_update_fixture_kind(env, kind))?;
            world.mcp_authoring.fixture_update = Some(obs);
            Ok(())
        },
    );

    // ── Then ─────────────────────────────────────────────────────────────────────────────────────
    reg.then_param(
        "local automation reports a face-anchored sketch plane matching origin mode {mode:McpFaceOriginMode}",
        |world, mode| {
            let obs = require_state!(world.mcp_authoring.face_sketch.as_ref());
            verify_mcp_face_sketch_origin_mode(obs, mode)
        },
    );
    reg.then(
        "local automation reports a finite 3D plane origin on the host planar face",
        then_slot!(mcp_authoring.face_sketch => verify_mcp_face_sketch_plane_finite),
    );
    reg.then_param(
        "local automation confirms sketch entity mutation {mutation:McpSketchEntityMutation} on the current sketch state",
        |world, mutation| {
            let obs = require_state!(world.mcp_authoring.sketch_entity_mut.as_ref());
            verify_mcp_sketch_entity_mutation(obs, mutation)
        },
    );
    reg.then_param(
        "local automation confirms sketch layer mutation {mutation:McpSketchLayerMutation} on the current project state",
        |world, mutation| {
            let obs = require_state!(world.mcp_authoring.sketch_layer_mut.as_ref());
            verify_mcp_sketch_layer_mutation(obs, mutation)
        },
    );
    reg.then(
        "local automation sketch inspection reports 2 entities and at least 1 closed region",
        then_slot!(mcp_authoring.sketch_inspect => verify_mcp_sketch_inspect_counts),
    );
    reg.then_template(
        "local automation sketch inspection dimensions match {w:VarNum} mm width and {h:VarNum} mm height",
        |world, args| {
            let obs = require_state!(world.mcp_authoring.sketch_inspect.as_ref());
            verify_mcp_sketch_inspect_dims(obs, args.var_num("w")?, args.var_num("h")?)
        },
    );
    reg.then_param(
        "local automation rejects the sketch request for fault {fault:McpSketchFaultKind}",
        |world, fault| {
            let obs = require_state!(world.mcp_authoring.sketch_fault.as_ref());
            verify_mcp_sketch_fault_rejected(obs, fault)
        },
    );
    reg.then_template(
        "the project sketch count remains unchanged at {count:usize}",
        |world, args| {
            let obs = require_state!(world.mcp_authoring.sketch_fault.as_ref());
            verify_mcp_sketch_count_unchanged(obs, args.usize("count")?)
        },
    );
    reg.then_param(
        "local automation CAD measurement returns finite geometry values for target {target:McpCadMeasureTarget}",
        |world, target| {
            let obs = require_state!(world.mcp_authoring.cad_measure.as_ref());
            verify_mcp_cad_measure_finite(obs, target)
        },
    );
    reg.then_template(
        "local automation sketch pair center distance matches {pitch:VarNum} mm within 0.05 mm",
        |world, args| {
            let obs = require_state!(world.mcp_authoring.cad_measure.as_ref());
            verify_mcp_sketch_pair_distance(obs, args.var_num("pitch")?, 0.05)
        },
    );
    reg.then(
        "local automation toolpath inspection reports positive rapid and linear motion counts",
        then_slot!(mcp_authoring.toolpath_inspect => verify_mcp_toolpath_motion_counts),
    );
    reg.then(
        "local automation toolpath inspection reports finite cutting Z bounds below rapid clearance",
        then_slot!(mcp_authoring.toolpath_inspect => verify_mcp_toolpath_z_bounds),
    );
    reg.then_template(
        "local automation tool calculator reports positive RPM matching {sfm:VarNum} m/min for diameter {dia:VarNum} mm",
        |world, args| {
            let obs = require_state!(world.mcp_authoring.tools_calc.as_ref());
            verify_mcp_tools_calc_rpm(obs, args.var_num("sfm")?, args.var_num("dia")?)
        },
    );
    reg.then(
        "local automation tool calculator reports active radial chip-thinning feed boost above base feed",
        then_slot!(mcp_authoring.tools_calc => verify_mcp_tools_calc_thinning),
    );
    reg.then(
        "local automation preset match returns a finite derived cutting preset with positive RPM and feed",
        then_slot!(mcp_authoring.tools_match => verify_mcp_tools_match_preset),
    );
    reg.then(
        "the primary tool no longer contains the removed custom cutting preset",
        then_slot!(mcp_authoring.remove_preset => verify_mcp_remove_preset),
    );
    reg.then(
        "local automation tool sync reports a positive project tool count matching the machine catalog",
        then_slot!(mcp_authoring.sync_machine_tools => verify_mcp_sync_machine_tools),
    );
    reg.then_param(
        "static catalog resource {resource:McpCatalogResourceUri} returns non-empty built-in definitions",
        |world, resource| {
            let obs = require_state!(world.mcp_authoring.static_resource.as_ref());
            verify_mcp_static_catalog_resource(obs, resource)
        },
    );
    reg.then_param(
        "local automation confirms exact selected face count for selection mode {mode:McpSelectionEditMode}",
        |world, mode| {
            let obs = require_state!(world.mcp_authoring.face_select_mode.as_ref());
            verify_mcp_face_select_mode(obs, mode)
        },
    );
    reg.then_param(
        "local automation confirms operation boundary target {target:McpSelectionTargetMode} persisted on the operation",
        |world, target| {
            let obs = require_state!(world.mcp_authoring.boundary_target.as_ref());
            verify_mcp_boundary_target(obs, target)
        },
    );
    reg.then_param(
        "the operation persists rest-machining source {mode:McpRestSourceMode}",
        |world, mode| {
            let obs = require_state!(world.mcp_authoring.rest_source.as_ref());
            verify_mcp_rest_source(obs, mode)
        },
    );
    reg.then_param(
        "the setup persists configuration mode {mode:McpSetupModeKind}",
        |world, mode| {
            let obs = require_state!(world.mcp_authoring.setup_mode.as_ref());
            verify_mcp_setup_mode(obs, mode)
        },
    );
    reg.then(
        "local automation confirms setup auto-avoid fixtures is enabled",
        then_slot!(mcp_authoring.auto_avoid => verify_mcp_auto_avoid_enabled),
    );
    reg.then(
        "local automation confirms the updated fixture plate clamp grid position and bolt diameter",
        then_slot!(mcp_authoring.update_clamp => verify_mcp_update_clamp),
    );
    reg.then_param(
        "local automation CAD asset inspection reports positive geometry counts for {target:McpCadInspectTarget}",
        |world, target| {
            let obs = require_state!(world.mcp_authoring.cad_inspect_asset.as_ref());
            verify_mcp_cad_inspect_asset(obs, target)
        },
    );
    reg.then(
        "local automation reports finite setup stock margins",
        then_slot!(mcp_authoring.layout_clearances => verify_mcp_layout_clearances),
    );
    reg.then(
        "local automation reports positive cutter profile diameter at probed heights",
        then_slot!(mcp_authoring.tool_profile_probe => verify_mcp_tool_profile_probes),
    );
    reg.then_param(
        "local automation confirms updated geometry persisted on the {cutter:CliSpecialtyCutterKind} cutter",
        |world, cutter| {
            let obs = require_state!(world.mcp_authoring.specialty_cutter_edit.as_ref());
            verify_mcp_specialty_cutter_edit(obs, cutter)
        },
    );
    reg.then(
        "local automation confirms the cloned global cutter ID and positive library count",
        then_slot!(mcp_authoring.global_tool_action => verify_mcp_global_tool_duplicated),
    );
    reg.then(
        "local automation confirms synchronized project tool count from the global library",
        then_slot!(mcp_authoring.global_tool_action => verify_mcp_global_tools_synced),
    );
    reg.then(
        "local automation confirms holding tabs persisted on the contour operation",
        then_slot!(mcp_authoring.contour_tabs_or_sil => verify_mcp_contour_tabs_persisted),
    );
    reg.then(
        "local automation confirms outer-silhouette selection persisted on the contour operation",
        then_slot!(mcp_authoring.contour_tabs_or_sil => verify_mcp_outer_silhouettes_persisted),
    );
    reg.then_param(
        "local automation confirms updated dimensions on the {kind:McpFixtureUpdateKind} fixture",
        |world, kind| {
            let obs = require_state!(world.mcp_authoring.fixture_update.as_ref());
            verify_mcp_fixture_update(obs, kind)
        },
    );
}

// ── Given Helpers ────────────────────────────────────────────────────────────────────────────────

fn given_automation_sketch_two_rects(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let width = args.var_num("w")?;
    let height = args.var_num("h")?;
    let mut proj = world.edit_project_doc()?;
    let setup_id = proj
        .setups
        .first()
        .map(|s| s.id.clone())
        .unwrap_or_else(|| "setup_1".to_string());
    let mut sk = SketchLayer::new("sk_auto_1", "Automation Sketch", setup_id.clone());
    sk.anchor = SketchAnchor::SetupXy {
        setup_id,
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "ent_outer".to_string(),
        name: "Outer Rect".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(width),
            height: ParamLength::from_mm(height),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.entities.push(SketchEntityEntry {
        id: "ent_inner".to_string(),
        name: "Inner Rect".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm((width * 0.4).max(4.0)),
            height: ParamLength::from_mm((height * 0.4).max(4.0)),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    proj.sketches.push(sk);
    Ok(())
}

fn given_two_automation_sketches(world: &mut BddWorld) -> Result<(), StepError> {
    let mut proj = world.edit_project_doc()?;
    let setup_id = proj
        .setups
        .first()
        .map(|s| s.id.clone())
        .unwrap_or_else(|| "setup_1".to_string());
    for (idx, (id, name)) in [("sk_alpha", "Alpha Layer"), ("sk_beta", "Beta Layer")]
        .into_iter()
        .enumerate()
    {
        let mut sk = SketchLayer::new(id, name, setup_id.clone());
        sk.entities.push(SketchEntityEntry {
            id: format!("ent_{idx}"),
            name: format!("Rect {idx}"),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Rectangle {
                anchor: RectAnchorMode::Center,
                x: ParamLength::from_mm(0.0),
                y: ParamLength::from_mm(0.0),
                width: ParamLength::from_mm(20.0 + (idx as f64) * 6.0),
                height: ParamLength::from_mm(14.0),
                corner_radius: ParamLength::from_mm(0.0),
                rotation_deg: 0.0,
            },
        });
        sk.rebuild_regions(None);
        proj.sketches.push(sk);
    }
    Ok(())
}

fn given_automation_sketch_two_circles(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let spacing = args.var_num("dx")?;
    let mut proj = world.edit_project_doc()?;
    let setup_id = proj
        .setups
        .first()
        .map(|s| s.id.clone())
        .unwrap_or_else(|| "setup_1".to_string());
    let mut sk = SketchLayer::new("sk_circles", "Paired Circles", setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "circ_a".to_string(),
        name: "Circle A".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(-spacing * 0.5),
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(8.0),
        ),
    });
    sk.entities.push(SketchEntityEntry {
        id: "circ_b".to_string(),
        name: "Circle B".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(spacing * 0.5),
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(8.0),
        ),
    });
    sk.rebuild_regions(None);
    proj.sketches.push(sk);
    Ok(())
}

fn given_custom_preset_on_primary_tool(world: &mut BddWorld) -> Result<(), StepError> {
    let mut proj = world.edit_project_doc()?;
    if proj.tools.is_empty() {
        proj.tools
            .push(crate::builders::tools::flat_endmill("t_mcp_preset_1", 1, 6.0).build());
    }
    let tool = &mut proj.tools[0];
    let dia = tool.geometry.cutting_diameter_mm();
    let flutes = tool.geometry.flutes();
    let preset = CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
        id: CUSTOM_REMOVABLE_PRESET_ID,
        name: "Custom Removable Preset",
        material: "Aluminum 6061-T6",
        diameter_mm: dia,
        flutes,
        surface_speed_m_min: 180.0,
        chipload_mm_tooth: 0.03,
        default_stepdown_mm: 2.0,
        default_stepover_mm: dia * 0.4,
        coolant_override: None,
    })
    .with_material_id("aluminum-6061-t6");
    tool.presets.push(preset);
    Ok(())
}

fn given_pocket_op_with_one_face(world: &mut BddWorld) -> Result<(), StepError> {
    let first_face = world
        .cad_doc
        .as_ref()
        .and_then(|doc| {
            doc.faces.iter().find_map(|f| {
                matches!(f.surface, chip_cad::SurfaceKind::Plane { .. })
                    .then(|| doc.bind_face(f.id))
                    .flatten()
            })
        })
        .ok_or_else(|| StepError::MissingState("planar CAD face for pocket op".into()))?;
    let mut proj = world.edit_project_doc()?;
    let tool_id = proj.tools.first().map(|t| t.id.clone());
    let mut op = Operation::new(
        "op_pocket_sel",
        "Face Selection Pocket",
        OperationKind::Pocket2D,
    );
    op.tool_id = tool_id;
    op.selections.push(GeometrySelectionItem::PlanarFace {
        binding: first_face,
    });
    proj.setups[0].operations.push(op);
    Ok(())
}

fn given_auto_avoid_disabled(world: &mut BddWorld) -> Result<(), StepError> {
    let mut proj = world.edit_project_doc()?;
    proj.setups[0].auto_avoid_fixtures_on_rapids = false;
    Ok(())
}

fn given_fixture_plate_with_clamp(world: &mut BddWorld) -> Result<(), StepError> {
    let mut proj = world.edit_project_doc()?;
    let mut body = FixtureBody::default_fixture_plate(
        "plate_1",
        "SMW Metric Plate",
        FixturePlatePreset::SmwMetric20mm,
    );
    if let FixtureKind::FixturePlate { ref mut clamps, .. } = body.kind {
        clamps.push(FixturePlateClamp::default_at(
            "clamp_initial",
            "Initial Plate Clamp",
            GridCoord::new(-2, 0),
            0.0,
            6.0,
        ));
    }
    proj.setups[0].fixtures.push(body);
    Ok(())
}

fn given_specialty_cutter_in_project(
    world: &mut BddWorld,
    cutter: CliSpecialtyCutterKind,
) -> Result<(), StepError> {
    let mut proj = world.edit_project_doc()?;
    let (kind, base_d) = match cutter {
        CliSpecialtyCutterKind::Ball => (CutterKind::BallEndmill, 6.0),
        CliSpecialtyCutterKind::BullNose => (CutterKind::BullNoseEndmill, 8.0),
        CliSpecialtyCutterKind::Chamfer => (CutterKind::ChamferMill, 10.0),
        CliSpecialtyCutterKind::Lollipop => (CutterKind::LollipopEndmill, 6.0),
        CliSpecialtyCutterKind::Dovetail => (CutterKind::DovetailCutter, 12.0),
        CliSpecialtyCutterKind::SlotMill => (CutterKind::SlotMill, 16.0),
        CliSpecialtyCutterKind::ThreadMill => (CutterKind::ThreadMill, 6.0),
        CliSpecialtyCutterKind::TaperedBall => (CutterKind::TaperedBallEndmill, 1.5),
    };
    let geom = CutterGeometry::default_for_kind(kind, base_d);
    let tool_num = (proj.tools.len() as u32) + 20;
    let id = format!("spec_seed_{}", cutter.as_str().replace('-', "_"));
    let name = format!("Seed {}", cutter.as_str());
    let mut tool = crate::builders::tools::flat_endmill(&id, tool_num, base_d)
        .name(name)
        .build();
    tool.geometry = geom;
    proj.tools.push(tool);
    Ok(())
}

fn given_contour_op_on_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let mut proj = world.edit_project_doc()?;
    if proj.tools.is_empty() {
        proj.tools
            .push(crate::builders::tools::flat_endmill("t_contour_1", 1, 6.0).build());
    }
    let tool_id = proj.tools[0].id.clone();
    let mut op = Operation::new("op_contour_mcp", "Contour Op", OperationKind::Contour2D);
    op.tool_id = Some(tool_id);
    proj.setups[0].operations.push(op);
    Ok(())
}

fn given_automation_fixture_on_setup(
    world: &mut BddWorld,
    kind: McpFixtureUpdateKind,
) -> Result<(), StepError> {
    let mut proj = world.edit_project_doc()?;
    let body = match kind {
        McpFixtureUpdateKind::Clamp => {
            FixtureBody::default_toe_clamp("fix_clamp_1", "Toe Clamp", DVec2::new(18.0, 0.0), 0.0)
        }
        McpFixtureUpdateKind::Spoilboard => {
            FixtureBody::default_spoilboard("fix_spoil_1", "Spoilboard")
        }
        McpFixtureUpdateKind::BoxKeepOut => {
            FixtureBody::default_box_keepout("fix_box_1", "Box KeepOut", DVec3::ZERO)
        }
        McpFixtureUpdateKind::CylinderKeepOut => FixtureBody::default_cylinder_keepout(
            "fix_cyl_1",
            "Cylinder KeepOut",
            DVec2::ZERO,
            0.0,
            12.0,
        ),
        McpFixtureUpdateKind::FixturePlate => FixtureBody::default_fixture_plate(
            "fix_plate_1",
            "Modular Plate",
            FixturePlatePreset::SmwMetric20mm,
        ),
        McpFixtureUpdateKind::RotaryModule => FixtureBody::default_rotary_module(
            "fix_rotary_1",
            "Rotary Module",
            RotaryFixturePreset::CarveraAir4thAxis,
        ),
    };
    proj.setups[0].fixtures.push(body);
    Ok(())
}

// ── When Helpers ─────────────────────────────────────────────────────────────────────────────────

fn with_surface_env<T>(
    world: &mut BddWorld,
    f: impl FnOnce(&mut dyn crate::driver::BddDriver, &SurfaceProjectEnv<'_>) -> Result<T, StepError>,
) -> Result<T, StepError> {
    let project = require_state!(world.project_doc().cloned(), "project");
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let env = SurfaceProjectEnv {
        project: &project,
        model_bytes,
        extra_model_files: &world.model_files,
    };
    let out = f(world.driver.as_mut(), &env)?;
    world.mark_driver_exercised();
    Ok(out)
}

fn when_create_face_anchored_sketch(
    world: &mut BddWorld,
    mode: McpFaceOriginMode,
) -> Result<(), StepError> {
    let obs = with_surface_env(world, |drv, env| {
        drv.mcp_create_face_anchored_sketch(env, mode)
    })?;
    world.mcp_authoring.face_sketch = Some(obs);
    Ok(())
}

fn when_mutate_sketch_entity(
    world: &mut BddWorld,
    mutation: McpSketchEntityMutation,
) -> Result<(), StepError> {
    let obs = with_surface_env(world, |drv, env| {
        drv.mcp_mutate_sketch_entity(env, mutation)
    })?;
    world.mcp_authoring.sketch_entity_mut = Some(obs);
    Ok(())
}

fn when_mutate_sketch_layer(
    world: &mut BddWorld,
    mutation: McpSketchLayerMutation,
) -> Result<(), StepError> {
    let obs = with_surface_env(world, |drv, env| drv.mcp_mutate_sketch_layer(env, mutation))?;
    world.mcp_authoring.sketch_layer_mut = Some(obs);
    Ok(())
}

fn when_inspect_authored_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = with_surface_env(world, |drv, env| drv.mcp_inspect_authored_sketch(env))?;
    world.mcp_authoring.sketch_inspect = Some(obs);
    Ok(())
}

fn when_probe_sketch_fault(
    world: &mut BddWorld,
    fault: McpSketchFaultKind,
) -> Result<(), StepError> {
    let obs = with_surface_env(world, |drv, env| drv.mcp_probe_sketch_fault(env, fault))?;
    world.mcp_authoring.sketch_fault = Some(obs);
    Ok(())
}

fn when_measure_cad_target(
    world: &mut BddWorld,
    target: McpCadMeasureTarget,
) -> Result<(), StepError> {
    let obs = with_surface_env(world, |drv, env| drv.mcp_measure_cad_target(env, target))?;
    world.mcp_authoring.cad_measure = Some(obs);
    Ok(())
}

fn when_inspect_generated_toolpath(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = with_surface_env(world, |drv, env| drv.mcp_inspect_generated_toolpath(env))?;
    world.mcp_authoring.toolpath_inspect = Some(obs);
    Ok(())
}

fn when_run_tools_calc(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let dia = args.var_num("dia")?;
    let sfm = args.var_num("sfm")?;
    let fz = args.var_num("fz")?;
    let obs = with_surface_env(world, |drv, env| drv.mcp_run_tools_calc(env, dia, sfm, fz))?;
    world.mcp_authoring.tools_calc = Some(obs);
    Ok(())
}

fn when_match_tool_preset(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = with_surface_env(world, |drv, env| drv.mcp_match_tool_preset(env))?;
    world.mcp_authoring.tools_match = Some(obs);
    Ok(())
}

fn when_remove_tool_preset(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = with_surface_env(world, |drv, env| {
        drv.mcp_remove_tool_preset(env, CUSTOM_REMOVABLE_PRESET_ID)
    })?;
    world.mcp_authoring.remove_preset = Some(obs);
    Ok(())
}

fn when_sync_tools_from_machine(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = with_surface_env(world, |drv, env| drv.mcp_sync_tools_from_machine(env))?;
    world.mcp_authoring.sync_machine_tools = Some(obs);
    Ok(())
}

fn when_read_static_resource(
    world: &mut BddWorld,
    resource: McpCatalogResourceUri,
) -> Result<(), StepError> {
    let obs = with_surface_env(world, |drv, env| {
        drv.mcp_read_static_catalog_resource(env, resource)
    })?;
    world.mcp_authoring.static_resource = Some(obs);
    Ok(())
}

fn when_apply_face_selection_mode(
    world: &mut BddWorld,
    mode: McpSelectionEditMode,
) -> Result<(), StepError> {
    let obs = with_surface_env(world, |drv, env| {
        drv.mcp_apply_face_selection_mode(env, mode)
    })?;
    world.mcp_authoring.face_select_mode = Some(obs);
    Ok(())
}

fn when_assign_boundary_target(
    world: &mut BddWorld,
    target: McpSelectionTargetMode,
) -> Result<(), StepError> {
    let obs = with_surface_env(world, |drv, env| {
        drv.mcp_assign_boundary_target(env, target)
    })?;
    world.mcp_authoring.boundary_target = Some(obs);
    Ok(())
}

fn when_configure_rest_source(
    world: &mut BddWorld,
    mode: McpRestSourceMode,
) -> Result<(), StepError> {
    let obs = with_surface_env(world, |drv, env| drv.mcp_configure_rest_source(env, mode))?;
    world.mcp_authoring.rest_source = Some(obs);
    Ok(())
}

fn when_configure_setup_mode(
    world: &mut BddWorld,
    mode: McpSetupModeKind,
) -> Result<(), StepError> {
    let obs = with_surface_env(world, |drv, env| drv.mcp_configure_setup_mode(env, mode))?;
    world.mcp_authoring.setup_mode = Some(obs);
    Ok(())
}

fn when_enable_auto_avoid(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = with_surface_env(world, |drv, env| drv.mcp_enable_auto_avoid(env))?;
    world.mcp_authoring.auto_avoid = Some(obs);
    Ok(())
}

fn when_update_plate_clamp(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = with_surface_env(world, |drv, env| drv.mcp_update_plate_clamp(env))?;
    world.mcp_authoring.update_clamp = Some(obs);
    Ok(())
}

// ── Pure Read-Only Verifiers (public for negative tests) ─────────────────────────────────────────

define_multi_verifiers! {
    pub fn verify_mcp_face_sketch_origin_mode(obs: &McpFaceAnchoredSketchObs, expected: McpFaceOriginMode) {
        obs.origin_mode == expected => "origin mode mismatch: expected {:?}, got {:?}", expected, obs.origin_mode;
        !obs.sketch_id.trim().is_empty() => "face-anchored sketch_id must be non-empty";
        obs.expected_origin_mode_persisted => "face-anchored sketch origin mode did not persist as PlanarFace ({:?})", expected;
    }

    pub fn verify_mcp_face_sketch_plane_finite(obs: &McpFaceAnchoredSketchObs) {
        obs.plane_origin_wcs.iter().all(|v| v.is_finite()) => "plane origin contains non-finite coordinate: {:?}", obs.plane_origin_wcs;
        obs.plane_normal_wcs.iter().all(|v| v.is_finite()) => "plane normal contains non-finite coordinate: {:?}", obs.plane_normal_wcs;
        {
            let len = (obs.plane_normal_wcs[0].powi(2) + obs.plane_normal_wcs[1].powi(2) + obs.plane_normal_wcs[2].powi(2)).sqrt();
            (len - 1.0).abs() <= 0.05
        } => "plane normal is not unit-length: {:?}", obs.plane_normal_wcs;
    }

    pub fn verify_mcp_sketch_inspect_counts(obs: &McpSketchInspectObs) {
        obs.entity_count == 2 => "expected 2 sketch entities, got {}", obs.entity_count;
        obs.closed_region_count >= 1 => "expected at least 1 closed region, got {}", obs.closed_region_count;
    }

    pub fn verify_mcp_sketch_fault_rejected(obs: &McpSketchFaultObs, fault: McpSketchFaultKind) {
        obs.fault == fault => "fault kind mismatch: expected {:?}, got {:?}", fault, obs.fault;
        obs.rejected => "expected MCP sketch request for {:?} to be rejected", fault;
        !obs.error_message.trim().is_empty() => "expected non-empty error message for {:?}", fault;
    }

    pub fn verify_mcp_sketch_count_unchanged(obs: &McpSketchFaultObs, expected_count: usize) {
        obs.sketch_count_after == expected_count => "expected sketch count {expected_count}, got {}", obs.sketch_count_after;
    }

    pub fn verify_mcp_cad_measure_finite(obs: &McpCadMeasureObs, target: McpCadMeasureTarget) {
        obs.target == target => "measure target mismatch: expected {:?}, got {:?}", target, obs.target;
        obs.has_measurement_payload => "CAD measure payload missing summary text for {:?}", target;
        obs.primary_metric_mm.is_finite() => "CAD measure metric is non-finite for {:?}: {}", target, obs.primary_metric_mm;
    }

    pub fn verify_mcp_toolpath_motion_counts(obs: &McpToolpathInspectObs) {
        !obs.op_id.trim().is_empty() => "toolpath_inspect op_id must be non-empty";
        obs.segment_count > 0 => "expected positive segment_count, got 0";
        obs.rapid_move_count > 0 => "expected positive rapid_move_count, got 0";
        obs.linear_move_count > 0 => "expected positive linear_move_count, got 0";
    }

    pub fn verify_mcp_toolpath_z_bounds(obs: &McpToolpathInspectObs) {
        obs.cutting_z_min_wcs.is_finite() && obs.cutting_z_max_wcs.is_finite() => "cutting Z bounds non-finite: [{}, {}]", obs.cutting_z_min_wcs, obs.cutting_z_max_wcs;
        obs.cutting_z_min_wcs <= obs.cutting_z_max_wcs + 1e-6 => "cutting Z min {} exceeds Z max {}", obs.cutting_z_min_wcs, obs.cutting_z_max_wcs;
        obs.cutting_z_max_wcs < obs.clearance_z_wcs => "cutting Z max {} not below rapid clearance {}", obs.cutting_z_max_wcs, obs.clearance_z_wcs;
    }

    pub fn verify_mcp_tools_calc_thinning(obs: &McpToolsCalcObs) {
        obs.thinning_active => "expected radial chip thinning to be active";
        obs.base_feed_mm_min.is_finite() && obs.base_feed_mm_min > 0.0 => "expected positive base feed, got {}", obs.base_feed_mm_min;
        obs.compensated_feed_mm_min > obs.base_feed_mm_min => "expected compensated feed {} > base feed {}", obs.compensated_feed_mm_min, obs.base_feed_mm_min;
        obs.applied_multiplier > 1.0 && obs.applied_multiplier <= 2.501 => "unexpected thinning multiplier {}", obs.applied_multiplier;
    }

    pub fn verify_mcp_tools_match_preset(obs: &McpToolsMatchPresetObs) {
        !obs.tool_id.trim().is_empty() => "match_preset tool_id empty";
        !obs.material_id.trim().is_empty() => "match_preset material_id empty";
        obs.derived_rpm.is_finite() && obs.derived_rpm > 0.0 => "derived_rpm must be finite and positive, got {}", obs.derived_rpm;
        obs.derived_feed_mm_min.is_finite() && obs.derived_feed_mm_min > 0.0 => "derived_feed must be finite and positive, got {}", obs.derived_feed_mm_min;
        obs.derived_chipload_mm.is_finite() && obs.derived_chipload_mm > 0.0 => "derived_chipload must be finite and positive, got {}", obs.derived_chipload_mm;
    }

    pub fn verify_mcp_remove_preset(obs: &McpRemovePresetObs) {
        !obs.removed_preset_id.trim().is_empty() => "removed_preset_id must be non-empty";
        !obs.remaining_preset_ids.iter().any(|p| p == &obs.removed_preset_id) => "removed preset '{}' still present in {:?}", obs.removed_preset_id, obs.remaining_preset_ids;
    }

    pub fn verify_mcp_sync_machine_tools(obs: &McpSyncMachineToolsObs) {
        !obs.machine_id.trim().is_empty() => "sync_from_machine machine_id empty";
        obs.total_project_tools >= obs.expected_machine_tool_count && obs.total_project_tools > 0 => "expected >= {} project tools after machine sync, got {}", obs.expected_machine_tool_count, obs.total_project_tools;
        obs.added_or_updated_count > 0 => "expected at least one added or updated tool from machine sync";
    }

    pub fn verify_mcp_static_catalog_resource(obs: &McpStaticCatalogResourceObs, expected: McpCatalogResourceUri) {
        obs.resource == expected => "resource kind mismatch: expected {:?}, got {:?}", expected, obs.resource;
        obs.item_count > 0 => "static resource '{}' returned 0 items", obs.uri;
        obs.contains_expected_builtin => "static resource '{}' missing expected built-in definition", obs.uri;
    }

    pub fn verify_mcp_face_select_mode(obs: &McpFaceSelectModeObs, mode: McpSelectionEditMode) {
        obs.mode == mode => "selection mode mismatch: expected {:?}, got {:?}", mode, obs.mode;
        obs.changed => "op_select ({:?}) reported changed=false", mode;
        obs.selection_count == obs.expected_count => "op_select ({:?}) expected {} selections, got {}", mode, obs.expected_count, obs.selection_count;
    }

    pub fn verify_mcp_auto_avoid_enabled(obs: &McpAutoAvoidObs) {
        obs.enabled_in_response => "set_auto_avoid response did not report enabled=true";
        obs.persisted_enabled => "setup auto_avoid_fixtures did not persist as enabled";
    }

    pub fn verify_mcp_update_clamp(obs: &McpUpdateClampObs) {
        obs.changed => "update_clamp reported changed=false";
        !obs.clamp_id.trim().is_empty() => "updated clamp_id empty";
        obs.grid_col == obs.expected_col && obs.grid_row == obs.expected_row => "clamp grid mismatch: expected ({}, {}), got ({}, {})", obs.expected_col, obs.expected_row, obs.grid_col, obs.grid_row;
        (obs.bolt_diameter_mm - obs.expected_bolt_diameter_mm).abs() <= 1e-4 => "clamp bolt diameter mismatch: expected {}, got {}", obs.expected_bolt_diameter_mm, obs.bolt_diameter_mm;
    }
}

pub fn verify_mcp_sketch_entity_mutation(
    obs: &McpSketchEntityMutationObs,
    mutation: McpSketchEntityMutation,
) -> Result<(), StepError> {
    ensure_step!(
        obs.mutation == mutation,
        "mutation kind mismatch: expected {:?}, got {:?}",
        mutation,
        obs.mutation
    );
    match mutation {
        McpSketchEntityMutation::Add | McpSketchEntityMutation::Duplicate => {
            ensure_step!(
                obs.entity_count == 3,
                "expected 3 entities after {:?}, got {}",
                mutation,
                obs.entity_count
            );
        }
        McpSketchEntityMutation::Update => {
            ensure_step!(
                obs.changed && obs.updated_name.as_deref() == Some("Renamed Outer Profile"),
                "expected updated entity name 'Renamed Outer Profile' (changed={}), got {:?}",
                obs.changed,
                obs.updated_name
            );
        }
        McpSketchEntityMutation::Reorder => {
            ensure_step!(
                obs.changed && obs.first_entity_id != obs.original_first_entity_id,
                "expected entity reorder to move second entity to index 0 (first={}, orig={})",
                obs.first_entity_id,
                obs.original_first_entity_id
            );
        }
    }
    Ok(())
}

pub fn verify_mcp_sketch_layer_mutation(
    obs: &McpSketchLayerMutationObs,
    mutation: McpSketchLayerMutation,
) -> Result<(), StepError> {
    ensure_step!(
        obs.mutation == mutation,
        "layer mutation kind mismatch: expected {:?}, got {:?}",
        mutation,
        obs.mutation
    );
    match mutation {
        McpSketchLayerMutation::Duplicate => {
            ensure_step!(
                obs.sketch_count == 3,
                "expected 3 sketch layers after duplicate, got {}",
                obs.sketch_count
            );
        }
        McpSketchLayerMutation::Reorder => {
            ensure_step!(
                obs.changed && obs.first_sketch_id != obs.original_first_sketch_id,
                "expected sketch reorder to move second layer to index 0 (first={}, orig={})",
                obs.first_sketch_id,
                obs.original_first_sketch_id
            );
        }
        McpSketchLayerMutation::Update => {
            ensure_step!(
                obs.changed
                    && obs.updated_name.as_deref() == Some("Updated Engraving Layer")
                    && obs.updated_visible == Some(false),
                "expected updated sketch metadata (name={:?}, visible={:?}, changed={})",
                obs.updated_name,
                obs.updated_visible,
                obs.changed
            );
        }
    }
    Ok(())
}

pub fn verify_mcp_sketch_inspect_dims(
    obs: &McpSketchInspectObs,
    expected_w: f64,
    expected_h: f64,
) -> Result<(), StepError> {
    ensure_approx_eq!(obs.bbox_width_mm, expected_w, 0.1, "sketch bbox width");
    ensure_approx_eq!(obs.bbox_height_mm, expected_h, 0.1, "sketch bbox height");
    Ok(())
}

pub fn verify_mcp_sketch_pair_distance(
    obs: &McpCadMeasureObs,
    expected_pitch_mm: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    ensure_step!(
        obs.target == McpCadMeasureTarget::SketchPair,
        "expected SketchPair measurement, got {:?}",
        obs.target
    );
    let dist = require_step!(
        obs.distance_mm,
        "sketch_pair measurement missing distance_mm"
    );
    ensure_approx_eq!(dist, expected_pitch_mm, tol_mm, "sketch_pair center pitch");
    Ok(())
}

pub fn verify_mcp_tools_calc_rpm(
    obs: &McpToolsCalcObs,
    expected_sfm_m_min: f64,
    expected_dia_mm: f64,
) -> Result<(), StepError> {
    ensure_step!(
        obs.rpm.is_finite() && obs.rpm > 0.0,
        "tools_calc RPM must be finite and positive, got {}",
        obs.rpm
    );
    let expected_rpm = (expected_sfm_m_min * 1000.0) / (std::f64::consts::PI * expected_dia_mm);
    ensure_approx_eq!(obs.rpm, expected_rpm, 5.0, "tools_calc RPM from Vc");
    Ok(())
}

pub fn verify_mcp_boundary_target(
    obs: &McpBoundaryTargetObs,
    target: McpSelectionTargetMode,
) -> Result<(), StepError> {
    ensure_step!(
        obs.target == target && obs.changed,
        "boundary target {:?} failed (got {:?}, changed={})",
        target,
        obs.target,
        obs.changed
    );
    match target {
        McpSelectionTargetMode::LocalAvoid => {
            ensure_step!(
                obs.local_avoid_count >= 1,
                "expected >= 1 local_avoid selection, got 0"
            );
        }
        McpSelectionTargetMode::Machining => {
            ensure_step!(
                obs.machining_count >= 1,
                "expected >= 1 machining selection, got 0"
            );
        }
    }
    Ok(())
}

pub fn verify_mcp_rest_source(
    obs: &McpRestSourceObs,
    mode: McpRestSourceMode,
) -> Result<(), StepError> {
    ensure_step!(
        obs.mode == mode,
        "rest source mismatch: expected {:?}, got {:?}",
        mode,
        obs.mode
    );
    match mode {
        McpRestSourceMode::Preceding => {
            ensure_step!(
                obs.persisted_is_preceding,
                "expected FromPrecedingOperations rest mode to persist"
            );
        }
        McpRestSourceMode::ReferenceTool => {
            ensure_step!(
                obs.persisted_is_prev_tool
                    && obs
                        .prev_tool_dia_mm
                        .is_some_and(|d| d.is_finite() && d > 0.0),
                "expected FromPreviousTool rest mode with positive diameter, got {:?}",
                obs.prev_tool_dia_mm
            );
        }
    }
    Ok(())
}

pub fn verify_mcp_setup_mode(
    obs: &McpSetupModeObs,
    mode: McpSetupModeKind,
) -> Result<(), StepError> {
    ensure_step!(
        obs.mode == mode,
        "setup mode mismatch: expected {:?}, got {:?}",
        mode,
        obs.mode
    );
    match mode {
        McpSetupModeKind::RelativeBox => {
            ensure_step!(
                obs.is_relative_box && obs.changed,
                "expected RelativeBox stock mode persisted (is_rel={}, changed={})",
                obs.is_relative_box,
                obs.changed
            );
        }
        McpSetupModeKind::Indexed3Plus1 => {
            ensure_step!(
                obs.is_indexed_3plus1 && obs.changed,
                "expected Indexed3Plus1 rotary mode persisted (is_idx={}, changed={})",
                obs.is_indexed_3plus1,
                obs.changed
            );
        }
        McpSetupModeKind::FixedBox => {
            ensure_step!(
                obs.is_fixed_box && obs.changed,
                "expected FixedBox stock mode persisted (is_fixed={}, changed={})",
                obs.is_fixed_box,
                obs.changed
            );
        }
        McpSetupModeKind::RelativeCylinder => {
            ensure_step!(
                obs.is_relative_cylinder && obs.changed,
                "expected RelativeCylinder stock mode persisted (is_cyl={}, changed={})",
                obs.is_relative_cylinder,
                obs.changed
            );
        }
    }
    Ok(())
}

define_multi_verifiers! {
    pub fn verify_mcp_cad_inspect_asset(obs: &McpCadInspectAssetObs, target: McpCadInspectTarget) {
        obs.target == target => "cad_inspect target mismatch: expected {:?}, got {:?}", target, obs.target;
        !obs.format_label.trim().is_empty() => "cad_inspect format_label empty";
        obs.geometry_count > 0 => "cad_inspect reported 0 geometry items for {:?}", target;
    }

    pub fn verify_mcp_layout_clearances(obs: &McpLayoutClearancesObs) {
        obs.stock_margin_count > 0 => "expected positive stock margin entry count, got 0";
        obs.all_margins_finite => "layout clearances contained non-finite margin values";
    }

    pub fn verify_mcp_tool_profile_probes(obs: &McpToolProfileProbeObs) {
        !obs.tool_id.trim().is_empty() => "tool profile tool_id empty";
        obs.probe_count >= 3 => "expected >= 3 probed heights, got {}", obs.probe_count;
        obs.max_probed_diameter_mm.is_finite() && obs.max_probed_diameter_mm > 0.0 => "expected positive probed diameter, got {}", obs.max_probed_diameter_mm;
    }

    pub fn verify_mcp_specialty_cutter_edit(obs: &McpSpecialtyCutterEditObs, cutter: CliSpecialtyCutterKind) {
        obs.cutter == cutter => "specialty edit cutter mismatch: expected {:?}, got {:?}", cutter, obs.cutter;
        obs.changed => "specialty cutter edit reported changed=false";
        !obs.updated_tool_id.trim().is_empty() => "updated_tool_id empty";
        obs.diameter_or_tip_mm.is_finite() && obs.diameter_or_tip_mm > 0.0 => "updated diameter must be positive, got {}", obs.diameter_or_tip_mm;
    }

    pub fn verify_mcp_global_tool_duplicated(obs: &McpGlobalToolActionObs) {
        obs.duplicated_tool_id.as_deref().is_some_and(|s| !s.trim().is_empty()) => "duplicated_tool_id missing";
        obs.tool_count > 0 => "expected positive global library tool_count";
    }

    pub fn verify_mcp_global_tools_synced(obs: &McpGlobalToolActionObs) {
        obs.tool_count > 0 => "expected positive project tool_count after global sync";
        obs.synced_count > 0 => "expected positive added/updated count from global sync";
    }

    pub fn verify_mcp_contour_tabs_persisted(obs: &McpContourTabsOrSilObs) {
        obs.tabs_enabled => "holding tabs were not enabled on contour operation";
        obs.shared_tabs_enabled => "shared holding tabs were not enabled on contour operation";
    }

    pub fn verify_mcp_outer_silhouettes_persisted(obs: &McpContourTabsOrSilObs) {
        obs.has_outer_silhouette => "part outer silhouettes selection did not persist";
        obs.selection_count >= 1 => "expected >= 1 selection after part_outer_silhouettes";
    }

    pub fn verify_mcp_fixture_update(obs: &McpFixtureUpdateObs, kind: McpFixtureUpdateKind) {
        obs.kind == kind => "fixture update kind mismatch: expected {:?}, got {:?}", kind, obs.kind;
        obs.changed => "fixture update reported changed=false for {:?}", kind;
        obs.verified_override => "updated fixture override did not persist for {:?}", kind;
    }
}
