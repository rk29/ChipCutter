//! Honest CLI subcommand BDD step bindings for Phase 45 Wave 2.5 Remediation `p45-r2`:
//! - `behavior/automation/cli_sketch_and_tool_commands.feature`
//! - `behavior/automation/cli_setup_op_workholding_commands.feature`
//! - `behavior/automation/cli_project_pipeline_and_profiles.feature`
//!
//! Routes 100% through `world.driver.cli_run_r2_action(...)` (`CliDriver` executes real
//! `chip_cli::run_from_args(...)`; `InProcess`, `Gui`, and `Mcp` return
//! `StepError::NotApplicableToDriver`).

use crate::{
    driver::remediation_r2_types::{
        CliR2Action, CliR2OperationsCapture, CliR2Outcome, CliR2PipelineVerifyCapture,
        CliR2PresetsCalcFusionCapture, CliR2ProfilesCapture, CliR2ProjectKeepoutCapture,
        CliR2RotaryPoseTransformCapture, CliR2SketchAuthoringCapture, CliR2SketchErrorsCapture,
        CliR2StockWcsCapture, CliR2ToolGeometriesCapture, CliR2ValidateSimBundleCapture,
        CliR2WorkholdingWizardsCapture,
    },
    registry::{StepError, StepRegistry},
    steps::params::{CliProfileDomain, CliStockMode, CliTransformScope},
    world::BddWorld,
};

/// Mutable per-scenario state slot on [`BddWorld`] for `p45-r2` CLI scenarios.
#[derive(Debug, Default)]
pub struct CliRemediationR2State {
    pub sketch_authoring: CliR2SketchAuthoringCapture,
    pub sketch_errors: Option<CliR2SketchErrorsCapture>,
    pub tool_geometries: Option<CliR2ToolGeometriesCapture>,
    pub presets_calc_fusion: CliR2PresetsCalcFusionCapture,
    pub stock_wcs: CliR2StockWcsCapture,
    pub rotary_pose_transform: CliR2RotaryPoseTransformCapture,
    pub operations: CliR2OperationsCapture,
    pub workholding_wizards: CliR2WorkholdingWizardsCapture,
    pub project_keepout: CliR2ProjectKeepoutCapture,
    pub profiles: CliR2ProfilesCapture,
    pub pipeline_verify: CliR2PipelineVerifyCapture,
    pub validate_sim_bundle: CliR2ValidateSimBundleCapture,
}

/// Registers all `p45-r2` CLI step bindings on `reg`.
pub fn register(reg: &mut StepRegistry) {
    // ── Feature 1: Sketches & Tools ──────────────────────────────────────────────────────────────
    reg.when(
        "I create setup-anchored and planar-face 2D sketches via the command-line",
        when_sketch_create_layers,
    );
    reg.when(
        "I add parametric rectangle, circle, slot, polygon, polyline, bolt-circle, and text entities to the sketch via the command-line",
        when_sketch_add_entities,
    );
    reg.when(
        "I move, reorder, toggle construction state, remove an entity, rebuild, list, inspect, and extract features from the sketch in human-readable and structured-json output",
        when_sketch_edit_inspect_extract,
    );
    reg.then(
        "every command-line sketch entity, region rebuild, and extracted feature matches the authored 2D geometry",
        then_sketch_authoring_valid,
    );

    reg.when(
        "I submit invalid 2D sketch authoring inputs and extract features from a side-face sketch misaligned with the setup spindle axis via the command-line",
        when_sketch_invalid_and_misaligned,
    );
    reg.then(
        "command-line sketch validation rejects every invalid input and reports the spindle-axis misalignment clearly",
        then_sketch_errors_valid,
    );

    reg.when(
        "I add and edit every cutter geometry type across project and global tool libraries in human-readable and structured-json output",
        when_tools_all_geometries,
    );
    reg.then(
        "every added and edited cutter persists with accurate dimensions, flute counts, spindle direction, and coolant settings while invalid cutter types are rejected",
        then_tool_geometries_valid,
    );

    reg.when(
        "I author and delete manual and material-derived cutting presets via the command-line",
        when_tools_presets,
    );
    reg.when(
        "I calculate speeds and feeds with radial chip thinning, match tool presets across materials, and import a Fusion tool library in human-readable and structured-json output",
        when_tools_calc_match_fusion,
    );
    reg.then(
        "command-line cutting presets, speeds-and-feeds calculations, material matches, and imported Fusion tools agree with expected shop physics and reject invalid parameters",
        then_presets_calc_fusion_valid,
    );

    // ── Feature 2: Setup, Transform, Operations, Workholding ─────────────────────────────────────
    reg.when_param(
        "I configure {mode:CliStockMode} stock on the setup via the command-line",
        when_setup_configure_stock,
    );
    reg.when(
        "I configure setup work coordinate slots, box anchors, feature and datum-pin origins, orientation alignments, and stock carryover via the command-line",
        when_setup_configure_wcs_carryover,
    );
    reg.then(
        "every command-line stock mode, work coordinate origin, orientation alignment, and carryover configuration persists accurately and rejects invalid inputs",
        then_stock_wcs_valid,
    );

    reg.when(
        "I configure 4th-axis rotary kinematics and target bodies on the setup via the command-line",
        when_setup_rotary_bodies,
    );
    reg.when_param(
        "I apply command-line model transforms at {scope:CliTransformScope} scope",
        when_transform_at_scope,
    );
    reg.then(
        "setup rotary kinematics, rigid setup poses, per-part placements, and project-wide model scaling and alignment persist cleanly while rejecting non-rigid setup scaling",
        then_rotary_pose_transform_valid,
    );

    reg.when(
        "I add and edit command-line operations across 2.5D, 3D, specialty, and rotary strategies with heights, passes, boundaries, holding tabs, rest machining, feed optimization, and rotary modes",
        when_op_add_edit_strategies,
    );
    reg.when(
        "I bind CAD faces, edges, cylindrical holes, and 2D sketch selections and exercise operation list, inspect, suppress, duplicate, reorder, and remove commands",
        when_op_select_lifecycle,
    );
    reg.then(
        "every command-line operation strategy, parameter override, geometry selection, and lifecycle update persists cleanly while rejecting invalid operation inputs",
        then_operations_valid,
    );

    reg.when(
        "I add parametric vises, toe clamps, spoilboards, V-blocks, parallels, setup blocks, and rotary workholding fixtures via the command-line",
        when_workholding_parametric,
    );
    reg.when(
        "I build a modular fixture plate with snapped dowel pins and bolt-down clamps and run the flip-jig, plate-flip, and soft-jaw wizards via the command-line",
        when_workholding_plate_wizards,
    );
    reg.then(
        "every command-line workholding fixture, fixture plate assembly, and generated wizard setup resolves with valid bounds and persists cleanly",
        then_workholding_wizards_valid,
    );

    // ── Feature 3: Project, Keepout, Profiles, Pipeline ──────────────────────────────────────────
    reg.when(
        "I create 3D and pure-2D projects, update project properties, preview and apply machine swaps, manage project models, and save canonically via the command-line",
        when_project_manage,
    );
    reg.when(
        "I author, edit, link, unlink, apply to setup, and remove shared keep-out regions via the command-line",
        when_keepout_manage,
    );
    reg.then(
        "command-line project management, machine swap workflows, shared keep-out regions, and canonical saves persist cleanly",
        then_project_keepout_valid,
    );

    reg.when_param(
        "I manage custom {domain:CliProfileDomain} profiles through clone, edit, export, import, inspect, and delete commands via the command-line",
        when_profile_manage,
    );
    reg.then(
        "custom post-processor and machine profiles round-trip cleanly in human-readable and structured output while built-in profiles remain read-only",
        then_profiles_valid,
    );

    reg.when(
        "I run filtered command-line toolpath generation with CL-data export and inspect CAD and mesh files in metric and imperial units",
        when_pipeline_gen_inspect,
    );
    reg.when(
        "I run command-line machinability advisor checks and auto-fixes, cutter reach analysis, and standalone G-code verification across stock shapes and tool overrides",
        when_pipeline_advisor_reach_verify,
    );
    reg.then(
        "filtered generation exports valid CL-data, the machinability advisor detects and fixes aggressive cuts, reach analysis reports cutter limits, and G-code verification succeeds across stock and tool options",
        then_pipeline_verify_valid,
    );

    reg.when(
        "I run command-line project validation with toolpath generation and cutting physics in human-readable and structured output",
        when_pipeline_validate_physics,
    );
    reg.when(
        "I run command-line stock simulations with ray probes, smooth preview, surface finish, cumulative multi-setup carryover, G-code builds, CAD reloads, and portable bundle archives",
        when_pipeline_sim_build_reload_bundle,
    );
    reg.then(
        "command-line validation, simulation metrology, filtered and carryover G-code builds, associative CAD reloads, and portable bundle round-trips all report valid results",
        then_validate_sim_bundle_valid,
    );
}

// ── Shared Dispatch Helper ───────────────────────────────────────────────────────────────────────

fn dispatch_r2(world: &mut BddWorld, action: CliR2Action) -> Result<CliR2Outcome, StepError> {
    let mut project = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let outcome =
        world
            .driver
            .cli_run_r2_action(action, &mut project, model_bytes, &world.model_files)?;
    world.mark_driver_exercised();
    world.project = Some(project);
    Ok(outcome)
}

fn unexpected_outcome(expected: &str) -> StepError {
    StepError::Execution(format!(
        "unexpected CliR2Outcome variant; expected {expected}"
    ))
}

// ── When Steps ───────────────────────────────────────────────────────────────────────────────────

fn when_sketch_create_layers(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r2(world, CliR2Action::SketchCreateLayers)? {
        CliR2Outcome::SketchLayers(part) => {
            world.cli_r2.sketch_authoring.layers = Some(part);
            Ok(())
        }
        _ => Err(unexpected_outcome("SketchLayers")),
    }
}

fn when_sketch_add_entities(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r2(world, CliR2Action::SketchAddEntities)? {
        CliR2Outcome::SketchEntities(part) => {
            world.cli_r2.sketch_authoring.entities = Some(part);
            Ok(())
        }
        _ => Err(unexpected_outcome("SketchEntities")),
    }
}

fn when_sketch_edit_inspect_extract(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r2(world, CliR2Action::SketchEditInspectExtract)? {
        CliR2Outcome::SketchEditExtract(part) => {
            world.cli_r2.sketch_authoring.edit_extract = Some(part);
            Ok(())
        }
        _ => Err(unexpected_outcome("SketchEditExtract")),
    }
}

fn when_sketch_invalid_and_misaligned(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r2(world, CliR2Action::SketchInvalidAndMisaligned)? {
        CliR2Outcome::SketchErrors(cap) => {
            world.cli_r2.sketch_errors = Some(cap);
            Ok(())
        }
        _ => Err(unexpected_outcome("SketchErrors")),
    }
}

fn when_tools_all_geometries(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r2(world, CliR2Action::ToolsAllGeometriesAndGlobal)? {
        CliR2Outcome::ToolGeometries(cap) => {
            world.cli_r2.tool_geometries = Some(cap);
            Ok(())
        }
        _ => Err(unexpected_outcome("ToolGeometries")),
    }
}

fn when_tools_presets(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r2(world, CliR2Action::ToolsPresetsAuthorAndDelete)? {
        CliR2Outcome::Presets(part) => {
            world.cli_r2.presets_calc_fusion.presets = Some(part);
            Ok(())
        }
        _ => Err(unexpected_outcome("Presets")),
    }
}

fn when_tools_calc_match_fusion(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r2(world, CliR2Action::ToolsCalcMatchAndFusion)? {
        CliR2Outcome::CalcMatchFusion(part) => {
            world.cli_r2.presets_calc_fusion.calc_match_fusion = Some(part);
            Ok(())
        }
        _ => Err(unexpected_outcome("CalcMatchFusion")),
    }
}

fn when_setup_configure_stock(world: &mut BddWorld, mode: CliStockMode) -> Result<(), StepError> {
    match dispatch_r2(world, CliR2Action::SetupConfigureStock(mode))? {
        CliR2Outcome::StockMode(rec) => {
            world.cli_r2.stock_wcs.stock_modes.push(rec);
            Ok(())
        }
        _ => Err(unexpected_outcome("StockMode")),
    }
}

fn when_setup_configure_wcs_carryover(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r2(world, CliR2Action::SetupConfigureWcsAndCarryover)? {
        CliR2Outcome::WcsCarryover(part) => {
            world.cli_r2.stock_wcs.wcs_carryover = Some(part);
            Ok(())
        }
        _ => Err(unexpected_outcome("WcsCarryover")),
    }
}

fn when_setup_rotary_bodies(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r2(world, CliR2Action::SetupRotaryAndTargetBodies)? {
        CliR2Outcome::RotaryBodies(part) => {
            world.cli_r2.rotary_pose_transform.rotary_bodies = Some(part);
            Ok(())
        }
        _ => Err(unexpected_outcome("RotaryBodies")),
    }
}

fn when_transform_at_scope(
    world: &mut BddWorld,
    scope: CliTransformScope,
) -> Result<(), StepError> {
    match dispatch_r2(world, CliR2Action::TransformAtScope(scope))? {
        CliR2Outcome::TransformScope(rec) => {
            world.cli_r2.rotary_pose_transform.transforms.push(rec);
            Ok(())
        }
        _ => Err(unexpected_outcome("TransformScope")),
    }
}

fn when_op_add_edit_strategies(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r2(world, CliR2Action::OpAddEditAllStrategies)? {
        CliR2Outcome::OpStrategies(part) => {
            world.cli_r2.operations.strategies = Some(part);
            Ok(())
        }
        _ => Err(unexpected_outcome("OpStrategies")),
    }
}

fn when_op_select_lifecycle(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r2(world, CliR2Action::OpSelectAndLifecycle)? {
        CliR2Outcome::OpSelectLifecycle(part) => {
            world.cli_r2.operations.select_lifecycle = Some(part);
            Ok(())
        }
        _ => Err(unexpected_outcome("OpSelectLifecycle")),
    }
}

fn when_workholding_parametric(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r2(world, CliR2Action::WorkholdingParametricFixtures)? {
        CliR2Outcome::WorkholdingParametric(part) => {
            world.cli_r2.workholding_wizards.parametric = Some(part);
            Ok(())
        }
        _ => Err(unexpected_outcome("WorkholdingParametric")),
    }
}

fn when_workholding_plate_wizards(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r2(world, CliR2Action::WorkholdingPlateAndWizards)? {
        CliR2Outcome::WorkholdingPlateWizards(part) => {
            world.cli_r2.workholding_wizards.plate_wizards = Some(part);
            Ok(())
        }
        _ => Err(unexpected_outcome("WorkholdingPlateWizards")),
    }
}

fn when_project_manage(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r2(world, CliR2Action::ProjectLifecycleAndMachineSwap)? {
        CliR2Outcome::ProjectManage(part) => {
            world.cli_r2.project_keepout.project = Some(part);
            Ok(())
        }
        _ => Err(unexpected_outcome("ProjectManage")),
    }
}

fn when_keepout_manage(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r2(world, CliR2Action::KeepoutAuthorAndApply)? {
        CliR2Outcome::KeepoutManage(part) => {
            world.cli_r2.project_keepout.keepout = Some(part);
            Ok(())
        }
        _ => Err(unexpected_outcome("KeepoutManage")),
    }
}

fn when_profile_manage(world: &mut BddWorld, domain: CliProfileDomain) -> Result<(), StepError> {
    match dispatch_r2(world, CliR2Action::ProfileManage(domain))? {
        CliR2Outcome::ProfileDomain(rec) => {
            world.cli_r2.profiles.records.push(rec);
            Ok(())
        }
        _ => Err(unexpected_outcome("ProfileDomain")),
    }
}

fn when_pipeline_gen_inspect(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r2(world, CliR2Action::PipelineGenerateAndInspect)? {
        CliR2Outcome::PipelineGenInspect(part) => {
            world.cli_r2.pipeline_verify.gen_inspect = Some(part);
            Ok(())
        }
        _ => Err(unexpected_outcome("PipelineGenInspect")),
    }
}

fn when_pipeline_advisor_reach_verify(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r2(world, CliR2Action::PipelineAdvisorReachVerify)? {
        CliR2Outcome::PipelineAdvisorReachVerify(part) => {
            world.cli_r2.pipeline_verify.advisor_reach_verify = Some(part);
            Ok(())
        }
        _ => Err(unexpected_outcome("PipelineAdvisorReachVerify")),
    }
}

fn when_pipeline_validate_physics(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r2(world, CliR2Action::PipelineValidatePhysics)? {
        CliR2Outcome::ValidatePhysics(part) => {
            world.cli_r2.validate_sim_bundle.validate_physics = Some(part);
            Ok(())
        }
        _ => Err(unexpected_outcome("ValidatePhysics")),
    }
}

fn when_pipeline_sim_build_reload_bundle(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_r2(world, CliR2Action::PipelineSimulateBuildReloadBundle)? {
        CliR2Outcome::SimBuildReloadBundle(part) => {
            world.cli_r2.validate_sim_bundle.sim_build_reload_bundle = Some(part);
            Ok(())
        }
        _ => Err(unexpected_outcome("SimBuildReloadBundle")),
    }
}

// ── Pure Read-Only Verifiers (public for Rule 4 negative tests) ──────────────────────────────────

pub fn verify_r2_sketch_authoring(cap: &CliR2SketchAuthoringCapture) -> Result<(), StepError> {
    let layers = cap
        .layers
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing sketch layer creation capture".to_string()))?;
    if layers.setup_xy_sketch_id.is_empty()
        || layers.planar_face_sketch_id.is_empty()
        || layers.plane_refs_created < 4
        || !layers.human_output_non_empty
        || !layers.json_output_valid
    {
        return Err(StepError::Assertion(format!(
            "sketch layer creation incomplete: {layers:?}"
        )));
    }
    let ents = cap
        .entities
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing sketch entities capture".to_string()))?;
    for required in [
        "rectangle",
        "circle",
        "slot",
        "polygon",
        "polyline",
        "bolt-circle",
        "text",
    ] {
        if !ents.added_entity_kinds.contains(required) {
            return Err(StepError::Assertion(format!(
                "missing authored sketch entity kind '{required}'"
            )));
        }
    }
    if ents.entity_count < 7
        || ents.region_count == 0
        || ents.hole_count == 0
        || !ents.human_and_json_ok
    {
        return Err(StepError::Assertion(format!(
            "sketch entities did not rebuild expected regions/holes: {ents:?}"
        )));
    }
    let edit = cap.edit_extract.as_ref().ok_or_else(|| {
        StepError::Assertion("missing sketch edit/inspect/extract capture".to_string())
    })?;
    if edit.moved_entity_kinds < 6
        || !edit.reordered_entity_ok
        || !edit.construction_toggled_ok
        || !edit.removed_entity_ok
        || !edit.rebuilt_single_and_all_ok
        || !edit.list_human_and_json_ok
        || !edit.inspect_human_and_json_ok
        || edit.extracted_feature_count == 0
        || !edit.extract_human_and_json_ok
    {
        return Err(StepError::Assertion(format!(
            "sketch edit/inspect/extract incomplete: {edit:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_sketch_errors(cap: &CliR2SketchErrorsCapture) -> Result<(), StepError> {
    if cap.expected_error_cases < 8
        || cap.rejected_error_cases < cap.expected_error_cases
        || !cap.misaligned_json_flagged
        || !cap.misaligned_human_failed
        || !cap.all_messages_non_empty
    {
        return Err(StepError::Assertion(format!(
            "sketch validation/misalignment verification failed: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_tool_geometries(cap: &CliR2ToolGeometriesCapture) -> Result<(), StepError> {
    for kind in [
        "flat",
        "bull-nose",
        "ball",
        "chamfer",
        "drill",
        "face-mill",
        "thread-mill",
        "lollipop",
        "slot-mill",
        "dovetail",
    ] {
        if !cap.added_geometry_types.contains(kind) {
            return Err(StepError::Assertion(format!(
                "missing cutter geometry type '{kind}' in CLI tool library test"
            )));
        }
    }
    if cap.edited_geometry_groups < 6
        || !cap.global_library_crud_ok
        || !cap.preferred_filter_ok
        || !cap.human_and_json_outputs_ok
        || !cap.invalid_type_rejected
        || !cap.duplicate_id_rejected
    {
        return Err(StepError::Assertion(format!(
            "tool geometry/global library check failed: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_presets_calc_fusion(cap: &CliR2PresetsCalcFusionCapture) -> Result<(), StepError> {
    let presets = cap
        .presets
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing presets capture".to_string()))?;
    if presets.manual_presets_saved < 2
        || presets.derived_presets_saved < 2
        || !presets.preset_overwritten_ok
        || !presets.preset_deleted_ok
        || !presets.human_and_json_ok
        || presets.rejected_invalid_cases < 6
    {
        return Err(StepError::Assertion(format!(
            "cutting preset workflow failed: {presets:?}"
        )));
    }
    let cmf = cap
        .calc_match_fusion
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing calc/match/fusion capture".to_string()))?;
    if !cmf.calc_sfm_chipload_ok
        || !cmf.calc_rpm_feed_ok
        || !cmf.calc_thinning_active_boosted
        || !cmf.calc_thinning_inactive_unity
        || !cmf.calc_human_and_json_ok
        || cmf.calc_errors_rejected < 5
        || !cmf.match_preset_project_and_global_ok
        || !cmf.match_preset_derived_fallback_ok
        || cmf.fusion_imported_tool_count == 0
        || cmf.fusion_imported_preset_count == 0
    {
        return Err(StepError::Assertion(format!(
            "speeds/feeds calc, match-preset, or Fusion import failed: {cmf:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_stock_wcs(cap: &CliR2StockWcsCapture) -> Result<(), StepError> {
    for expected in [
        "relative-box",
        "fixed-box",
        "relative-cylinder",
        "fixed-cylinder",
    ] {
        let rec = cap
            .stock_modes
            .iter()
            .find(|r| r.mode == expected)
            .ok_or_else(|| StepError::Assertion(format!("missing stock mode '{expected}'")))?;
        if !rec.configured_ok
            || !rec.persisted_kind_matches
            || !rec.human_and_json_ok
            || !rec.stock_transform_applied
        {
            return Err(StepError::Assertion(format!(
                "stock mode '{expected}' check failed: {rec:?}"
            )));
        }
    }
    let wcs = cap
        .wcs_carryover
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing WCS/carryover capture".to_string()))?;
    if wcs.wcs_slots_verified < 6
        || wcs.box_anchors_verified < 6
        || wcs.feature_origins_verified < 5
        || !wcs.fixture_pin_origin_verified
        || wcs.orientation_modes_verified < 3
        || !wcs.carryover_set_and_cleared_ok
        || wcs.invalid_inputs_rejected < 5
        || !wcs.human_and_json_ok
    {
        return Err(StepError::Assertion(format!(
            "WCS/carryover verification failed: {wcs:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_rotary_pose_transform(
    cap: &CliR2RotaryPoseTransformCapture,
) -> Result<(), StepError> {
    let rb = cap
        .rotary_bodies
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing rotary/target-bodies capture".to_string()))?;
    if rb.rotary_modes_verified < 4
        || !rb.rotary_axes_and_unwinds_ok
        || !rb.set_post_human_and_json_ok
        || !rb.target_bodies_set_and_cleared_ok
        || rb.rotary_invalid_inputs_rejected < 5
    {
        return Err(StepError::Assertion(format!(
            "rotary/target-bodies check failed: {rb:?}"
        )));
    }
    for scope in ["project-model", "setup-pose", "part-placement"] {
        let rec = cap
            .transforms
            .iter()
            .find(|r| r.scope == scope)
            .ok_or_else(|| StepError::Assertion(format!("missing transform scope '{scope}'")))?;
        if !rec.applied_ok || !rec.persisted_matches || !rec.human_or_json_ok {
            return Err(StepError::Assertion(format!(
                "transform scope '{scope}' failed: {rec:?}"
            )));
        }
        if scope == "setup-pose" && !rec.non_rigid_setup_rejected {
            return Err(StepError::Assertion(
                "non-rigid scaling on --setup transform-model was not rejected".to_string(),
            ));
        }
    }
    Ok(())
}

pub fn verify_r2_operations(cap: &CliR2OperationsCapture) -> Result<(), StepError> {
    let strats = cap
        .strategies
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing op strategies capture".to_string()))?;
    if strats.added_strategy_count < 19
        || !strats.heights_and_passes_verified
        || !strats.boundaries_and_tabs_verified
        || !strats.rest_and_feed_opt_verified
        || !strats.rotary_op_modes_verified
        || !strats.json_patches_and_overrides_cleared
        || strats.invalid_op_inputs_rejected < 6
    {
        return Err(StepError::Assertion(format!(
            "operation strategies check failed: {strats:?}"
        )));
    }
    let sel = cap
        .select_lifecycle
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing op select/lifecycle capture".to_string()))?;
    if !sel.cad_face_edge_hole_bound
        || sel.sketch_specs_bound < 5
        || !sel.list_and_inspect_human_json_ok
        || !sel.suppress_duplicate_reorder_remove_ok
        || sel.invalid_selection_inputs_rejected < 4
    {
        return Err(StepError::Assertion(format!(
            "operation select/lifecycle check failed: {sel:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_workholding_wizards(
    cap: &CliR2WorkholdingWizardsCapture,
) -> Result<(), StepError> {
    let param = cap.parametric.as_ref().ok_or_else(|| {
        StepError::Assertion("missing parametric workholding capture".to_string())
    })?;
    for kind in [
        "vise",
        "clamp",
        "spoilboard",
        "vblock",
        "parallels",
        "block-123",
        "rotary",
    ] {
        if !param.fixture_kinds_added.contains(kind) {
            return Err(StepError::Assertion(format!(
                "missing parametric fixture kind '{kind}'"
            )));
        }
    }
    if !param.list_human_and_json_ok
        || !param.remove_human_and_json_ok
        || param.invalid_workholding_inputs_rejected < 6
    {
        return Err(StepError::Assertion(format!(
            "parametric workholding check failed: {param:?}"
        )));
    }
    let pw = cap
        .plate_wizards
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing plate/wizards capture".to_string()))?;
    if pw.plate_presets_verified < 5
        || !pw.pin_and_clamp_snapped_ok
        || !pw.flip_jig_wizard_ok
        || !pw.plate_flip_wizard_ok
        || !pw.soft_jaws_setup_and_stl_ok
        || !pw.human_and_json_ok
        || pw.invalid_plate_inputs_rejected < 5
    {
        return Err(StepError::Assertion(format!(
            "fixture plate / wizards check failed: {pw:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_project_keepout(cap: &CliR2ProjectKeepoutCapture) -> Result<(), StepError> {
    let proj = cap
        .project
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing project management capture".to_string()))?;
    if !proj.created_3d_and_pure_2d_ok
        || !proj.info_human_and_json_ok
        || !proj.set_properties_ok
        || !proj.swap_machine_dry_run_and_apply_ok
        || !proj.model_add_list_remove_ok
        || !proj.canonical_save_ok
        || proj.invalid_project_inputs_rejected < 4
    {
        return Err(StepError::Assertion(format!(
            "project management check failed: {proj:?}"
        )));
    }
    let ko = cap
        .keepout
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing keep-out capture".to_string()))?;
    if !ko.added_box_and_geom_keepouts
        || !ko.edited_and_cleared_ok
        || !ko.linked_unlinked_applied_ok
        || !ko.list_and_remove_human_json_ok
        || ko.invalid_keepout_inputs_rejected < 4
    {
        return Err(StepError::Assertion(format!(
            "keep-out management check failed: {ko:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_profiles(cap: &CliR2ProfilesCapture) -> Result<(), StepError> {
    for domain in ["post-processor", "machine-definition"] {
        let rec = cap
            .records
            .iter()
            .find(|r| r.domain == domain)
            .ok_or_else(|| StepError::Assertion(format!("missing profile record '{domain}'")))?;
        if !rec.list_and_inspect_human_json_ok
            || !rec.cloned_ok
            || !rec.edited_all_fields_ok
            || !rec.exported_and_imported_ok
            || !rec.deleted_ok
            || !rec.builtin_edit_and_delete_rejected
            || rec.invalid_flag_inputs_rejected < 3
        {
            return Err(StepError::Assertion(format!(
                "profile management check failed for '{domain}': {rec:?}"
            )));
        }
    }
    Ok(())
}

pub fn verify_r2_pipeline_verify(cap: &CliR2PipelineVerifyCapture) -> Result<(), StepError> {
    let gi = cap
        .gen_inspect
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing generate/inspect capture".to_string()))?;
    if !gi.filtered_generate_passed
        || !gi.emitted_cl_bundle_valid
        || !gi.suppressed_op_reported
        || gi.generate_filter_errors_rejected < 3
        || !gi.inspect_step_mesh_vector_ok
        || !gi.measure_faces_and_units_ok
    {
        return Err(StepError::Assertion(format!(
            "generate/inspect/measure check failed: {gi:?}"
        )));
    }
    let arv = cap.advisor_reach_verify.as_ref().ok_or_else(|| {
        StepError::Assertion("missing advisor/reach/verify-gcode capture".to_string())
    })?;
    if !arv.advisor_check_strict_failed_on_aggressive
        || arv.advisor_fix_applied_count == 0
        || !arv.advisor_fix_human_and_json_ok
        || !arv.reach_tool_op_default_ok
        || !arv.reach_human_and_json_ok
        || !arv.verify_gcode_box_bounds_cyl_ok
        || !arv.verify_gcode_tool_specs_and_lib_ok
        || !arv.verify_gcode_human_warnings_and_errors_ok
        || arv.invalid_pipeline_inputs_rejected < 6
    {
        return Err(StepError::Assertion(format!(
            "advisor/reach/verify-gcode check failed: {arv:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_validate_sim_bundle(cap: &CliR2ValidateSimBundleCapture) -> Result<(), StepError> {
    let vp = cap
        .validate_physics
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing validate/physics capture".to_string()))?;
    if !vp.human_generate_physics_ok
        || !vp.json_physics_ok
        || !vp.strict_physics_rejected_aggressive
        || !vp.invalid_project_validation_failed
    {
        return Err(StepError::Assertion(format!(
            "validate/physics check failed: {vp:?}"
        )));
    }
    let sb = cap.sim_build_reload_bundle.as_ref().ok_or_else(|| {
        StepError::Assertion("missing simulate/build/reload/bundle capture".to_string())
    })?;
    if !sb.tridexel_oblique_probe_and_human_metrics_ok
        || !sb.heightmap_oblique_probe_and_json_ok
        || !sb.initial_stock_from_part_ok
        || !sb.all_setups_carryover_human_ok
        || !sb.filtered_and_carryover_builds_ok
        || !sb.reload_step_inplace_human_and_json_ok
        || !sb.bundle_pack_and_unpack_ok
        || sb.invalid_sim_and_build_inputs_rejected < 6
    {
        return Err(StepError::Assertion(format!(
            "simulate/build/reload/bundle check failed: {sb:?}"
        )));
    }
    Ok(())
}

// ── Then Steps (strictly read-only) ──────────────────────────────────────────────────────────────

fn then_sketch_authoring_valid(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r2_sketch_authoring(&world.cli_r2.sketch_authoring)
}

fn then_sketch_errors_valid(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_r2
        .sketch_errors
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cli_r2.sketch_errors".to_string()))?;
    verify_r2_sketch_errors(cap)
}

fn then_tool_geometries_valid(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_r2
        .tool_geometries
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cli_r2.tool_geometries".to_string()))?;
    verify_r2_tool_geometries(cap)
}

fn then_presets_calc_fusion_valid(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r2_presets_calc_fusion(&world.cli_r2.presets_calc_fusion)
}

fn then_stock_wcs_valid(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r2_stock_wcs(&world.cli_r2.stock_wcs)
}

fn then_rotary_pose_transform_valid(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r2_rotary_pose_transform(&world.cli_r2.rotary_pose_transform)
}

fn then_operations_valid(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r2_operations(&world.cli_r2.operations)
}

fn then_workholding_wizards_valid(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r2_workholding_wizards(&world.cli_r2.workholding_wizards)
}

fn then_project_keepout_valid(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r2_project_keepout(&world.cli_r2.project_keepout)
}

fn then_profiles_valid(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r2_profiles(&world.cli_r2.profiles)
}

fn then_pipeline_verify_valid(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r2_pipeline_verify(&world.cli_r2.pipeline_verify)
}

fn then_validate_sim_bundle_valid(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r2_validate_sim_bundle(&world.cli_r2.validate_sim_bundle)
}
