//! Multi-model shared stock, per-setup part inclusion/exclusion, persistence/bundle roundtrip,
//! cross-part gouge attribution, and carryover relative-placement warning BDD steps
//! (`behavior/setups/multi_model_shared_stock.feature`, Milestone `p42-m3`).

use chip_cad::{PartKey, SurfaceKind};
use chip_cam::{
    GeometrySelectionItem, Operation, OperationKind, Setup, SetupModelTransform,
    SetupPartPlacement, StockConfig, WorkOffsetSlot,
};
use chip_math::{Aabb3, DVec2, DVec3, ParamLength};
use chip_project::{
    DiagnosticSeverity, ModelEntry, ProjectDocument, ProjectValidationReport, TempExtractGuard,
    compute_sha256_hex, create_private_temp_extract_dir,
};
use chip_sim::{SimDiagnostic, SimIssueKind, SimSeverity};

use crate::{
    builders::{geometry::build_parametric_multi_body_step, tools::flat_endmill},
    driver::{DriverBundleRoundtripOutcome, DriverGenerateRequest},
    registry::{StepError, StepRegistry},
    steps::project::verify_project_roundtrip_deterministic,
    world::BddWorld,
};

/// Geometric tolerance (`mm`) for multi-model shared stock bounds assertions.
pub const MULTIMODEL_STOCK_TOL_MM: f64 = 0.08;

/// Scenario state for `behavior/setups/multi_model_shared_stock.feature`.
#[derive(Debug, Clone, Default)]
pub struct MultiModelSetupState {
    pub part_a_size: [f64; 3],
    pub part_b_size: [f64; 3],
    pub part_a_pose: SetupModelTransform,
    pub part_b_pose: SetupModelTransform,
    pub stock_side_pad_mm: f64,
    pub stock_top_pad_mm: f64,
    pub stock_bottom_pad_mm: f64,
    pub expected_gouged_sibling_id: String,
    pub expected_source_setup_id: String,
    pub expected_dest_setup_id: String,
    pub original_persistence_project: Option<ProjectDocument>,
}

pub fn register(reg: &mut StepRegistry) {
    // shared stock sizing + gouge-free simulation
    reg.given(
        "a multi-model project with multiple part models placed independently in one 3-axis setup",
        given_multimodel_one_setup,
    );
    reg.given(
        "relative box stock enclosing all included parts in the setup",
        given_relative_box_stock_for_included_parts,
    );
    reg.then(
        "the shared stock bounds enclose all included part models with the configured allowance",
        then_shared_stock_encloses_included_parts,
    );

    // per-setup inclusion/exclusion across two setups
    reg.given(
        "a multi-model project with two part models across two 3-axis setups",
        given_two_parts_across_two_setups,
    );
    reg.when(
        "I exclude the second part model from Setup 1 and include it in Setup 2",
        when_exclude_second_part_from_setup1_include_in_setup2,
    );
    reg.when(
        "I generate toolpaths for all setups",
        when_generate_toolpaths_for_all_setups,
    );
    reg.then(
        "Setup 1 shared stock bounds enclose only the first part model",
        then_setup1_stock_encloses_only_first_part,
    );
    reg.then(
        "Setup 1 toolpaths machine only the first part model",
        then_setup1_toolpaths_machine_only_first_part,
    );
    reg.then(
        "Setup 2 remains able to enclose and machine the second part model independently",
        then_setup2_encloses_and_machines_second_part,
    );

    // save/reload + .chipz bundle persistence
    reg.given(
        "a multi-model project with multiple part models, independent per-part setup placements, and mixed inclusion states",
        given_multimodel_project_for_persistence,
    );
    reg.then_template(
        "the reloaded multi-model project preserves all {count:usize} part models, placement coordinates, and inclusion flags",
        then_reloaded_multimodel_project_preserves_parts,
    );
    reg.then(
        "the unpacked portable .chipz bundle preserves all part models, per-part setup placements, and inclusion states identically",
        then_unpacked_chipz_preserves_multimodel_state,
    );

    // cross-part sibling gouge detection & attribution
    reg.given(
        "a multi-model project with two adjacent part models included in one 3-axis setup",
        given_two_adjacent_parts_in_one_setup,
    );
    reg.given(
        "a machining operation targeting the first part model whose cut encroaches into the adjacent sibling part",
        given_op_encroaching_into_sibling_part,
    );
    reg.then(
        "the target-part gouge diagnostic identifies the gouged sibling part model",
        then_gouge_diagnostic_identifies_sibling_part,
    );

    // carryover relative placement mismatch warning
    reg.given(
        "a multi-model project with two part models and stock carryover from Setup 1 to Setup 2",
        given_two_parts_with_stock_carryover,
    );
    reg.when(
        "I alter the relative placement between the two part models in Setup 2",
        when_alter_relative_placement_in_setup2,
    );
    reg.then(
        "project validation reports a carryover-placement-mismatch warning",
        then_carryover_warning_explains_relative_placement_mismatch,
    );
    reg.then(
        "the carryover validation warning explains that relative part placements differ between the source and destination setups",
        then_carryover_warning_explains_relative_placement_mismatch,
    );
}

fn single_box_step_bytes(file_name: &str, body_name: &str, size_mm: [f64; 3]) -> Vec<u8> {
    build_parametric_multi_body_step(file_name, &[(body_name, [0.0, 0.0, 0.0], size_mm)])
        .into_bytes()
}

fn relative_box_stock(side_mm: f64, top_mm: f64, bottom_mm: f64) -> StockConfig {
    StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(side_mm),
        side_neg_x: ParamLength::from_mm(side_mm),
        side_pos_y: ParamLength::from_mm(side_mm),
        side_neg_y: ParamLength::from_mm(side_mm),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(top_mm),
        bottom_offset_z: ParamLength::from_mm(bottom_mm),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    }
}

fn posed_box_aabb(size_mm: [f64; 3], pose: &SetupModelTransform) -> Aabb3 {
    let mut out = Aabb3::EMPTY;
    for x in [0.0, size_mm[0]] {
        for y in [0.0, size_mm[1]] {
            for z in [0.0, size_mm[2]] {
                out.extend_point(pose.transform_point(DVec3::new(x, y, z)));
            }
        }
    }
    out
}

fn cutting_bounds_wcs_to_world_xy(
    min_wcs: [f64; 3],
    max_wcs: [f64; 3],
    wcs_posed: &chip_math::RigidFrame3,
) -> Option<(DVec2, DVec2)> {
    let mut min_xy = DVec2::splat(f64::INFINITY);
    let mut max_xy = DVec2::splat(f64::NEG_INFINITY);
    for x in [min_wcs[0], max_wcs[0]] {
        for y in [min_wcs[1], max_wcs[1]] {
            for z in [min_wcs[2], max_wcs[2]] {
                let w = wcs_posed.local_to_world_point(DVec3::new(x, y, z));
                min_xy = min_xy.min(DVec2::new(w.x, w.y));
                max_xy = max_xy.max(DVec2::new(w.x, w.y));
            }
        }
    }
    (min_xy.x.is_finite() && max_xy.x.is_finite()).then_some((min_xy, max_xy))
}

// ── Shared Stock & Gouge-Free Toolpaths ──────────────────────────────────────────────

fn given_multimodel_one_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let lx_a = world.rng.f64_step("mm1_lx_a", 28.0, 40.0, 2.0);
    let ly_a = world.rng.f64_step("mm1_ly_a", 22.0, 32.0, 2.0);
    let lx_b = world.rng.f64_step("mm1_lx_b", 24.0, 36.0, 2.0);
    let ly_b = world.rng.f64_step("mm1_ly_b", 20.0, 30.0, 2.0);
    let lz = world.rng.f64_step("mm1_lz", 10.0, 16.0, 2.0);
    let gap_x = world.rng.f64_step("mm1_gap_x", 18.0, 28.0, 2.0);
    let shift_b_y = world.rng.f64_step("mm1_shift_b_y", -6.0, 10.0, 2.0);

    let bytes_a = single_box_step_bytes("part_a.step", "PartA", [lx_a, ly_a, lz]);
    let bytes_b = single_box_step_bytes("part_b.step", "PartB", [lx_b, ly_b, lz]);
    let doc_a = world.driver.import_step("part_a.step", &bytes_a)?;
    world.mark_driver_exercised();

    let pose_a = SetupModelTransform::IDENTITY;
    let pose_b =
        SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [lx_a + gap_x, shift_b_y, 0.0]);

    let mut project = ProjectDocument::new("Shared Stock Multi-Model");
    project.models.push(ModelEntry::new(
        "part_a",
        "part_a.step",
        compute_sha256_hex(&bytes_a),
    ));
    project.models.push(ModelEntry::new(
        "part_b",
        "part_b.step",
        compute_sha256_hex(&bytes_b),
    ));

    let tool = flat_endmill("em_6mm", 1, 6.0).flute_length(20.0).build();
    let tool_id = tool.id.clone();
    project.ensure_tool_embedded(&tool);

    let mut setup = Setup::new("setup_1", "Shared Stock Setup", WorkOffsetSlot::G54);
    setup.part_placements = vec![
        SetupPartPlacement {
            model_id: "part_a".to_string(),
            body_index: None,
            body_name_hint: None,
            included: true,
            transform: pose_a,
            ..SetupPartPlacement::default()
        },
        SetupPartPlacement {
            model_id: "part_b".to_string(),
            body_index: None,
            body_name_hint: None,
            included: true,
            transform: pose_b,
            ..SetupPartPlacement::default()
        },
    ];

    // Op 1: Facing pass removing top stock allowance cleanly across both included parts.
    let mut op_face = Operation::new("op_face_shared", "Face Shared Top", OperationKind::Facing);
    op_face.tool_id = Some(tool_id.clone());
    op_face.passes.max_stepdown = ParamLength::from_mm(2.0);
    setup.operations.push(op_face);

    // Op 2: Contour pass around Part A (clear of Part B since gap_x >= 18 mm > tool_dia = 6 mm).
    let top_face_a = doc_a
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z > 0.9))
        .ok_or_else(|| StepError::Execution("part_a missing top planar face".into()))?;
    let top_loop_a = top_face_a
        .outer_loop
        .ok_or_else(|| StepError::Execution("part_a top face missing outer loop".into()))?;
    let bind_a = doc_a
        .bind_loop_for_model(Some("part_a"), top_loop_a)
        .ok_or_else(|| StepError::Execution("bind part_a outer loop".into()))?;
    let mut op_cont = Operation::new("op_contour_a", "Contour Part A", OperationKind::Contour2D);
    op_cont.tool_id = Some(tool_id);
    op_cont.selections.push(GeometrySelectionItem::ClosedLoop {
        binding: bind_a,
        reverse: false,
        side_flip: false,
    });
    op_cont.passes.max_stepdown = ParamLength::from_mm(4.0);
    op_cont.heights.bottom = chip_cam::HeightSpec::new(chip_cam::HeightReference::ModelTop, -4.0);
    setup.operations.push(op_cont);

    project.setups = vec![setup];

    world.setups_state.multi_model = MultiModelSetupState {
        part_a_size: [lx_a, ly_a, lz],
        part_b_size: [lx_b, ly_b, lz],
        part_a_pose: pose_a,
        part_b_pose: pose_b,
        ..MultiModelSetupState::default()
    };
    world.cad_doc = Some(doc_a);
    world.install_project(project);
    world.set_primary_model_bytes("part_a.step", bytes_a);
    world.register_model_bytes("part_b.step", bytes_b);
    world.active_setup_idx = 0;
    world.cad_revision = 1;
    Ok(())
}

fn given_relative_box_stock_for_included_parts(world: &mut BddWorld) -> Result<(), StepError> {
    let side = world.rng.f64_step("mm1_stock_side", 2.0, 5.0, 0.5);
    let top = world.rng.f64_step("mm1_stock_top", 1.0, 2.0, 0.5);
    let bottom = world.rng.f64_step("mm1_stock_bottom", 0.0, 2.0, 0.5);

    let mut project = world.edit_project_doc()?;
    project.setups[0].stock = relative_box_stock(side, top, bottom);
    drop(project);
    world.setups_state.multi_model.stock_side_pad_mm = side;
    world.setups_state.multi_model.stock_top_pad_mm = top;
    world.setups_state.multi_model.stock_bottom_pad_mm = bottom;
    Ok(())
}

/// Public verifier asserting shared stock AABB matches the union of all included parts + allowance (reusable step library).
pub fn verify_shared_stock_encloses_parts(
    stock_aabb_world: &Aabb3,
    included_part_aabbs: &[Aabb3],
    side_pad_mm: f64,
    top_pad_mm: f64,
    bottom_pad_mm: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    if included_part_aabbs.is_empty() {
        return Err(StepError::Assertion(
            "expected at least one included part AABB".to_string(),
        ));
    }
    let mut union = Aabb3::EMPTY;
    for bb in included_part_aabbs {
        union = union.union(bb);
    }
    let expected_min = DVec3::new(
        union.min.x - side_pad_mm,
        union.min.y - side_pad_mm,
        union.min.z - bottom_pad_mm,
    );
    let expected_max = DVec3::new(
        union.max.x + side_pad_mm,
        union.max.y + side_pad_mm,
        union.max.z + top_pad_mm,
    );
    let min_err = (stock_aabb_world.min - expected_min).abs().max_element();
    let max_err = (stock_aabb_world.max - expected_max).abs().max_element();
    if min_err > tol_mm || max_err > tol_mm {
        return Err(StepError::Assertion(format!(
            "shared stock world AABB {:?}..{:?} differs from expected {:?}..{:?} (errs {:.4}/{:.4} mm > tol {:.4} mm)",
            stock_aabb_world.min,
            stock_aabb_world.max,
            expected_min,
            expected_max,
            min_err,
            max_err,
            tol_mm
        )));
    }
    Ok(())
}

fn inspection_frame_and_stock_world(
    insp: &crate::driver::measurement_queries_types::SetupInspectionReport,
) -> (chip_math::RigidFrame3, Aabb3) {
    let frame = chip_math::RigidFrame3 {
        origin_mm: DVec3::from_array(insp.wcs_origin_world_mm),
        x_axis: DVec3::from_array(insp.wcs_x_axis),
        y_axis: DVec3::from_array(insp.wcs_y_axis),
        z_axis: DVec3::from_array(insp.wcs_z_axis),
    };
    let smin = insp.stock_aabb_min_wcs;
    let smax = insp.stock_aabb_max_wcs;
    let mut stock_world = Aabb3::EMPTY;
    for &x in &[smin[0], smax[0]] {
        for &y in &[smin[1], smax[1]] {
            for &z in &[smin[2], smax[2]] {
                stock_world.extend_point(frame.local_to_world_point(DVec3::new(x, y, z)));
            }
        }
    }
    (frame, stock_world)
}

fn then_shared_stock_encloses_included_parts(world: &mut BddWorld) -> Result<(), StepError> {
    let insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Execution(format!("inspect setup 0: {e}")))?;
    let (_, stock_world) = inspection_frame_and_stock_world(&insp);
    let st = &world.setups_state.multi_model;
    let bb_a = posed_box_aabb(st.part_a_size, &st.part_a_pose);
    let bb_b = posed_box_aabb(st.part_b_size, &st.part_b_pose);
    verify_shared_stock_encloses_parts(
        &stock_world,
        &[bb_a, bb_b],
        st.stock_side_pad_mm,
        st.stock_top_pad_mm,
        st.stock_bottom_pad_mm,
        MULTIMODEL_STOCK_TOL_MM,
    )
}

// ── Per-Setup Inclusion/Exclusion ────────────────────────────────────────────────────

fn given_two_parts_across_two_setups(world: &mut BddWorld) -> Result<(), StepError> {
    let lx_a = world.rng.f64_step("mm2_lx_a", 28.0, 38.0, 2.0);
    let ly_a = world.rng.f64_step("mm2_ly_a", 22.0, 30.0, 2.0);
    let lx_b = world.rng.f64_step("mm2_lx_b", 26.0, 36.0, 2.0);
    let ly_b = world.rng.f64_step("mm2_ly_b", 20.0, 28.0, 2.0);
    let lz = world.rng.f64_step("mm2_lz", 10.0, 16.0, 2.0);
    let sep_x = world.rng.f64_step("mm2_sep_x", 60.0, 90.0, 2.0);
    let pad = world.rng.f64_step("mm2_pad", 2.0, 4.0, 0.5);

    let bytes_a = single_box_step_bytes("part_a.step", "PartA", [lx_a, ly_a, lz]);
    let bytes_b = single_box_step_bytes("part_b.step", "PartB", [lx_b, ly_b, lz]);
    let doc_a = world.driver.import_step("part_a.step", &bytes_a)?;
    world.mark_driver_exercised();

    let pose_a = SetupModelTransform::IDENTITY;
    let pose_b = SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [lx_a + sep_x, 0.0, 0.0]);

    let mut project = ProjectDocument::new("Per-Setup Inclusion Project");
    project.models.push(ModelEntry::new(
        "part_a",
        "part_a.step",
        compute_sha256_hex(&bytes_a),
    ));
    project.models.push(ModelEntry::new(
        "part_b",
        "part_b.step",
        compute_sha256_hex(&bytes_b),
    ));
    let tool = flat_endmill("em_6mm", 1, 6.0).flute_length(20.0).build();
    let tool_id = tool.id.clone();
    project.ensure_tool_embedded(&tool);

    let stock = relative_box_stock(pad, 1.0, 0.0);

    let base_placements = vec![
        SetupPartPlacement {
            model_id: "part_a".to_string(),
            body_index: None,
            body_name_hint: None,
            included: true,
            transform: pose_a,
            ..SetupPartPlacement::default()
        },
        SetupPartPlacement {
            model_id: "part_b".to_string(),
            body_index: None,
            body_name_hint: None,
            included: true,
            transform: pose_b,
            ..SetupPartPlacement::default()
        },
    ];

    let mut s1 = Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G54);
    s1.stock = stock.clone();
    s1.part_placements = base_placements.clone();
    let mut op1 = Operation::new("op_s1_face", "Face Setup 1", OperationKind::Facing);
    op1.tool_id = Some(tool_id.clone());
    s1.operations.push(op1);

    let mut s2 = Setup::new("setup_2", "Setup 2", WorkOffsetSlot::G55);
    s2.stock = stock;
    s2.part_placements = base_placements;
    let mut op2 = Operation::new("op_s2_face", "Face Setup 2", OperationKind::Facing);
    op2.tool_id = Some(tool_id);
    s2.operations.push(op2);

    project.setups = vec![s1, s2];

    world.setups_state.multi_model = MultiModelSetupState {
        part_a_size: [lx_a, ly_a, lz],
        part_b_size: [lx_b, ly_b, lz],
        part_a_pose: pose_a,
        part_b_pose: pose_b,
        stock_side_pad_mm: pad,
        stock_top_pad_mm: 1.0,
        stock_bottom_pad_mm: 0.0,
        ..MultiModelSetupState::default()
    };
    world.cad_doc = Some(doc_a);
    world.install_project(project);
    world.set_primary_model_bytes("part_a.step", bytes_a);
    world.register_model_bytes("part_b.step", bytes_b);
    world.cad_revision = 1;
    Ok(())
}

fn when_exclude_second_part_from_setup1_include_in_setup2(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let mut project = world
        .take_project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    // Setup 1: exclude part_b
    world.driver.set_setup_part_pose(
        &mut project,
        0,
        &PartKey::whole_model("part_b"),
        Some(false),
        None,
        &world.model_files,
    )?;
    // Setup 2: exclude part_a and explicitly include part_b so Setup 2 machines part_b independently
    world.driver.set_setup_part_pose(
        &mut project,
        1,
        &PartKey::whole_model("part_a"),
        Some(false),
        None,
        &world.model_files,
    )?;
    world.driver.set_setup_part_pose(
        &mut project,
        1,
        &PartKey::whole_model("part_b"),
        Some(true),
        None,
        &world.model_files,
    )?;
    world.mark_driver_exercised();
    world.install_project(project);
    world.cad_revision += 1;
    Ok(())
}

fn when_generate_toolpaths_for_all_setups(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .take_project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let extra = (!world.model_files.is_empty()).then_some(&world.model_files);
    let out = world.driver.generate_project(DriverGenerateRequest {
        project: &mut project,
        cad_doc,
        cad_revision: world.cad_revision,
        cache: &mut world.toolpath_cache,
        model_bytes: model_ref,
        extra_model_files: extra,
        setup_filter: None,
        op_filter: None,
    })?;
    world.mark_driver_exercised();
    world.install_project(project);
    if !out.is_ok() {
        return Err(StepError::Execution(format!(
            "generate all setups errors: {:?}",
            out.errors
        )));
    }
    if out.generated.is_empty() {
        return Err(StepError::Execution(
            "generate all setups produced zero toolpaths".to_string(),
        ));
    }
    Ok(())
}

/// Public verifier checking a Setup's stock and toolpath enclose ONLY `included_aabb` and stay
/// completely clear of `excluded_aabb` (negative-testable).
pub fn verify_setup_stock_encloses_only_included_part(
    setup_label: &str,
    stock_world: &Aabb3,
    included_aabb: &Aabb3,
    excluded_aabb: &Aabb3,
    pads_side_top_bottom_mm: [f64; 3],
) -> Result<(), StepError> {
    let [side_pad_mm, top_pad_mm, bottom_pad_mm] = pads_side_top_bottom_mm;
    verify_shared_stock_encloses_parts(
        stock_world,
        std::slice::from_ref(included_aabb),
        side_pad_mm,
        top_pad_mm,
        bottom_pad_mm,
        MULTIMODEL_STOCK_TOL_MM,
    )?;
    let overlaps_excluded_x =
        stock_world.max.x >= excluded_aabb.min.x && stock_world.min.x <= excluded_aabb.max.x;
    if overlaps_excluded_x {
        return Err(StepError::Assertion(format!(
            "{setup_label} stock X [{:.2}, {:.2}] overlaps excluded part X [{:.2}, {:.2}]",
            stock_world.min.x, stock_world.max.x, excluded_aabb.min.x, excluded_aabb.max.x
        )));
    }
    Ok(())
}

pub fn verify_setup_toolpath_machines_only_included_part(
    setup_label: &str,
    tp_xy_world: (DVec2, DVec2),
    included_aabb: &Aabb3,
    excluded_aabb: &Aabb3,
) -> Result<(), StepError> {
    let (tp_min, tp_max) = tp_xy_world;
    if tp_max.x < included_aabb.min.x || tp_min.x > included_aabb.max.x {
        return Err(StepError::Assertion(format!(
            "{setup_label} toolpath X [{:.2}, {:.2}] does not machine included part X [{:.2}, {:.2}]",
            tp_min.x, tp_max.x, included_aabb.min.x, included_aabb.max.x
        )));
    }
    let tp_overlaps_excluded = tp_max.x >= excluded_aabb.min.x && tp_min.x <= excluded_aabb.max.x;
    if tp_overlaps_excluded {
        return Err(StepError::Assertion(format!(
            "{setup_label} toolpath X [{:.2}, {:.2}] encroaches into excluded part X [{:.2}, {:.2}]",
            tp_min.x, tp_max.x, excluded_aabb.min.x, excluded_aabb.max.x
        )));
    }
    Ok(())
}

pub fn verify_setup_encloses_only_included_part(
    setup_label: &str,
    stock_world: &Aabb3,
    tp_xy_world: (DVec2, DVec2),
    included_aabb: &Aabb3,
    excluded_aabb: &Aabb3,
    pads_side_top_bottom_mm: [f64; 3],
) -> Result<(), StepError> {
    verify_setup_stock_encloses_only_included_part(
        setup_label,
        stock_world,
        included_aabb,
        excluded_aabb,
        pads_side_top_bottom_mm,
    )?;
    verify_setup_toolpath_machines_only_included_part(
        setup_label,
        tp_xy_world,
        included_aabb,
        excluded_aabb,
    )
}

fn then_setup1_stock_encloses_only_first_part(world: &mut BddWorld) -> Result<(), StepError> {
    let insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Execution(format!("inspect setup 1: {e}")))?;
    let (_frame, stock_world) = inspection_frame_and_stock_world(&insp);
    let st = &world.setups_state.multi_model;
    let bb_a = posed_box_aabb(st.part_a_size, &st.part_a_pose);
    let bb_b = posed_box_aabb(st.part_b_size, &st.part_b_pose);
    verify_setup_stock_encloses_only_included_part(
        "Setup 1",
        &stock_world,
        &bb_a,
        &bb_b,
        [
            st.stock_side_pad_mm,
            st.stock_top_pad_mm,
            st.stock_bottom_pad_mm,
        ],
    )
}

fn then_setup1_toolpaths_machine_only_first_part(world: &mut BddWorld) -> Result<(), StepError> {
    let insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Execution(format!("inspect setup 1: {e}")))?;
    let (frame, _stock_world) = inspection_frame_and_stock_world(&insp);
    let tp_rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, 0, 0, false))?
        .map_err(|e| StepError::Assertion(format!("inspect Setup 1 toolpath: {e}")))?;
    if tp_rep.summary.segment_count == 0 {
        return Err(StepError::Assertion(
            "Setup 1 toolpath has no cutting segments".into(),
        ));
    }
    let tp_xy = cutting_bounds_wcs_to_world_xy(
        tp_rep.cutting_bounds_min_wcs,
        tp_rep.cutting_bounds_max_wcs,
        &frame,
    )
    .ok_or_else(|| StepError::Assertion("Setup 1 toolpath has no cutting segments".into()))?;
    let st = &world.setups_state.multi_model;
    let bb_a = posed_box_aabb(st.part_a_size, &st.part_a_pose);
    let bb_b = posed_box_aabb(st.part_b_size, &st.part_b_pose);
    verify_setup_toolpath_machines_only_included_part("Setup 1", tp_xy, &bb_a, &bb_b)
}

fn then_setup2_encloses_and_machines_second_part(world: &mut BddWorld) -> Result<(), StepError> {
    let insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 1))?
        .map_err(|e| StepError::Execution(format!("inspect setup 2: {e}")))?;
    let (frame, stock_world) = inspection_frame_and_stock_world(&insp);
    let tp_rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, 1, 0, false))?
        .map_err(|e| StepError::Assertion(format!("inspect Setup 2 toolpath: {e}")))?;
    if tp_rep.summary.segment_count == 0 {
        return Err(StepError::Assertion(
            "Setup 2 toolpath has no cutting segments".into(),
        ));
    }
    let tp_xy = cutting_bounds_wcs_to_world_xy(
        tp_rep.cutting_bounds_min_wcs,
        tp_rep.cutting_bounds_max_wcs,
        &frame,
    )
    .ok_or_else(|| StepError::Assertion("Setup 2 toolpath has no cutting segments".into()))?;
    let st = &world.setups_state.multi_model;
    let bb_a = posed_box_aabb(st.part_a_size, &st.part_a_pose);
    let bb_b = posed_box_aabb(st.part_b_size, &st.part_b_pose);
    verify_setup_encloses_only_included_part(
        "Setup 2",
        &stock_world,
        tp_xy,
        &bb_b,
        &bb_a,
        [
            st.stock_side_pad_mm,
            st.stock_top_pad_mm,
            st.stock_bottom_pad_mm,
        ],
    )
}

// ── Save/Reload & .chipz Bundle Persistence ──────────────────────────────────────────

fn given_multimodel_project_for_persistence(world: &mut BddWorld) -> Result<(), StepError> {
    let lx_a = world.rng.f64_step("mm3_lx_a", 24.0, 38.0, 2.0);
    let ly_a = world.rng.f64_step("mm3_ly_a", 20.0, 30.0, 2.0);
    let lz_a = world.rng.f64_step("mm3_lz_a", 10.0, 16.0, 2.0);
    let lx_b = world.rng.f64_step("mm3_lx_b", 22.0, 34.0, 2.0);
    let ly_b = world.rng.f64_step("mm3_ly_b", 18.0, 28.0, 2.0);
    let lz_b = world.rng.f64_step("mm3_lz_b", 8.0, 14.0, 2.0);
    let tx_b = lx_a + world.rng.f64_step("mm3_gap_b", 14.0, 26.0, 2.0);
    let ty_b = world.rng.f64_step("mm3_ty_b", -10.0, 12.0, 2.0);
    let rot_z_b = world.rng.f64_step("mm3_rotz_b", 15.0, 90.0, 15.0);

    let bytes_a = single_box_step_bytes("part_a.step", "PartA", [lx_a, ly_a, lz_a]);
    let bytes_b = single_box_step_bytes("part_b.step", "PartB", [lx_b, ly_b, lz_b]);

    let src_dir = create_private_temp_extract_dir("bdd_mm_persist_src")
        .map_err(|e| StepError::Execution(format!("create src temp dir: {e}")))?;
    world
        .project_state
        .temp_guards
        .push(TempExtractGuard::new(src_dir.clone()));
    std::fs::write(src_dir.join("part_a.step"), &bytes_a)
        .map_err(|e| StepError::Execution(format!("write part_a.step: {e}")))?;
    std::fs::write(src_dir.join("part_b.step"), &bytes_b)
        .map_err(|e| StepError::Execution(format!("write part_b.step: {e}")))?;

    let mut project = ProjectDocument::new("Multi-Model Persistence Job");
    project.models.push(ModelEntry::new(
        "part_a",
        "part_a.step",
        compute_sha256_hex(&bytes_a),
    ));
    project.models.push(ModelEntry::new(
        "part_b",
        "part_b.step",
        compute_sha256_hex(&bytes_b),
    ));
    let tool = flat_endmill("em_6mm", 1, 6.0).flute_length(20.0).build();
    let tool_id = tool.id.clone();
    project.ensure_tool_embedded(&tool);

    let mut s1 = Setup::new("setup_1", "Setup 1 Mixed", WorkOffsetSlot::G54);
    s1.part_placements = vec![
        SetupPartPlacement {
            model_id: "part_a".to_string(),
            body_index: None,
            body_name_hint: None,
            included: true,
            transform: SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [4.0, -2.0, 0.0]),
            ..SetupPartPlacement::default()
        },
        SetupPartPlacement {
            model_id: "part_b".to_string(),
            body_index: None,
            body_name_hint: None,
            included: false,
            transform: SetupModelTransform::with_euler_deg([0.0, 0.0, rot_z_b], [tx_b, ty_b, 0.0]),
            ..SetupPartPlacement::default()
        },
    ];
    let mut op1 = Operation::new("op_s1_face", "Face S1", OperationKind::Facing);
    op1.tool_id = Some(tool_id.clone());
    s1.operations.push(op1);

    let mut s2 = Setup::new("setup_2", "Setup 2 Both", WorkOffsetSlot::G55);
    s2.part_placements = vec![
        SetupPartPlacement {
            model_id: "part_a".to_string(),
            body_index: None,
            body_name_hint: None,
            included: true,
            transform: SetupModelTransform::IDENTITY,
            ..SetupPartPlacement::default()
        },
        SetupPartPlacement {
            model_id: "part_b".to_string(),
            body_index: None,
            body_name_hint: None,
            included: true,
            transform: SetupModelTransform::with_euler_deg([0.0, 0.0, rot_z_b], [tx_b, ty_b, 0.0]),
            ..SetupPartPlacement::default()
        },
    ];
    let mut op2 = Operation::new("op_s2_face", "Face S2", OperationKind::Facing);
    op2.tool_id = Some(tool_id);
    s2.operations.push(op2);

    project.setups = vec![s1, s2];
    project
        .save_to_path(&src_dir.join("job.chip.toml"))
        .map_err(|e| StepError::Execution(format!("save src project: {e}")))?;

    world.setups_state.multi_model.original_persistence_project = Some(project.clone());
    world.project_state.bundle_src_dir = Some(src_dir.clone());
    world.project_state.bundle_src_project = Some(project.clone());
    world.project_state.active_validation_dir = Some(src_dir);
    world.cam_2d.expected_reload_check = Some(then_multimodel_saved_project_preserves_state);
    world.install_project(project);
    world.set_primary_model_bytes("part_a.step", bytes_a);
    world.register_model_bytes("part_b.step", bytes_b);
    Ok(())
}

fn then_reloaded_multimodel_project_preserves_parts(
    world: &mut BddWorld,
    args: &crate::template::StepArgs,
) -> Result<(), StepError> {
    let expected_count = args.usize("count")?;
    let original = world
        .setups_state
        .multi_model
        .original_persistence_project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("original_persistence_project".to_string()))?;
    let reloaded = world
        .project_state
        .reloaded_project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reloaded_project".to_string()))?;
    if reloaded.models.len() != expected_count {
        return Err(StepError::Assertion(format!(
            "expected {expected_count} reloaded part models, got {}",
            reloaded.models.len()
        )));
    }
    verify_project_roundtrip_deterministic(
        original,
        reloaded,
        &world.project_state.saved_toml,
        &world.project_state.resaved_toml,
    )
}

fn then_multimodel_saved_project_preserves_state(world: &mut BddWorld) -> Result<(), StepError> {
    let original = world
        .setups_state
        .multi_model
        .original_persistence_project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("original_persistence_project".to_string()))?;
    let reloaded = world
        .project_state
        .reloaded_project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reloaded_project".to_string()))?;
    verify_project_roundtrip_deterministic(
        original,
        reloaded,
        &world.project_state.saved_toml,
        &world.project_state.resaved_toml,
    )
}

/// Public verifier checking unpacked `.chipz` bundle preserves all part models, per-part placements,
/// inclusion states, and concrete model files on disk (negative-testable).
pub fn verify_unpacked_chipz_multimodel_state(
    original: &ProjectDocument,
    roundtrip: &DriverBundleRoundtripOutcome,
) -> Result<(), StepError> {
    let unpacked = &roundtrip.unpacked_project;
    if unpacked.models.len() != original.models.len() {
        return Err(StepError::Assertion(format!(
            "unpacked bundle model count {} != original {}",
            unpacked.models.len(),
            original.models.len()
        )));
    }
    for (orig_m, unp_m) in original.models.iter().zip(unpacked.models.iter()) {
        if orig_m.id != unp_m.id || orig_m.role != unp_m.role || orig_m.sha256 != unp_m.sha256 {
            return Err(StepError::Assertion(format!(
                "unpacked model mismatch: got {unp_m:?}, expected {orig_m:?}"
            )));
        }
        let disk_path = chip_project::resolve_model_path(Some(&roundtrip.extract_dir), &unp_m.path);
        if !disk_path.is_file() {
            return Err(StepError::Assertion(format!(
                "unpacked bundle missing concrete model file '{}' for '{}'",
                disk_path.display(),
                unp_m.id
            )));
        }
    }
    if unpacked.setups.len() != original.setups.len() {
        return Err(StepError::Assertion(format!(
            "unpacked setup count {} != original {}",
            unpacked.setups.len(),
            original.setups.len()
        )));
    }
    for (orig_s, unp_s) in original.setups.iter().zip(unpacked.setups.iter()) {
        if orig_s.part_placements != unp_s.part_placements {
            return Err(StepError::Assertion(format!(
                "unpacked setup '{}' part_placements {:?} != original {:?}",
                unp_s.id, unp_s.part_placements, orig_s.part_placements
            )));
        }
    }
    Ok(())
}

fn then_unpacked_chipz_preserves_multimodel_state(world: &mut BddWorld) -> Result<(), StepError> {
    let original = world
        .setups_state
        .multi_model
        .original_persistence_project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("original_persistence_project".to_string()))?;
    let roundtrip = world
        .project_state
        .bundle_roundtrip
        .as_ref()
        .ok_or_else(|| StepError::MissingState("bundle_roundtrip".to_string()))?;
    verify_unpacked_chipz_multimodel_state(original, roundtrip)
}

// ── Cross-Part Sibling Gouge Detection & Attribution ─────────────────────────────────

fn given_two_adjacent_parts_in_one_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("mm4_lx", 26.0, 36.0, 2.0);
    let ly = world.rng.f64_step("mm4_ly", 22.0, 30.0, 2.0);
    let lz = world.rng.f64_step("mm4_lz", 12.0, 16.0, 2.0);
    // Narrow 1.5..2.5 mm gap so a 10 mm endmill contouring part_a cuts deeply into part_b!
    let gap = world.rng.f64_step("mm4_gap", 1.5, 2.5, 0.5);

    let bytes_a = single_box_step_bytes("part_a.step", "PartA", [lx, ly, lz]);
    let bytes_b = single_box_step_bytes("part_b.step", "PartB", [lx, ly, lz]);
    let doc_a = world.driver.import_step("part_a.step", &bytes_a)?;
    world.mark_driver_exercised();

    let pose_a = SetupModelTransform::IDENTITY;
    let pose_b = SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [lx + gap, 0.0, 0.0]);

    let mut project = ProjectDocument::new("Sibling Gouge Project");
    project.models.push(ModelEntry::new(
        "part_a",
        "part_a.step",
        compute_sha256_hex(&bytes_a),
    ));
    project.models.push(ModelEntry::new(
        "part_b",
        "part_b.step",
        compute_sha256_hex(&bytes_b),
    ));
    let tool = flat_endmill("em_10mm", 1, 10.0).flute_length(24.0).build();
    project.ensure_tool_embedded(&tool);

    let mut setup = Setup::new("setup_1", "Adjacent Parts Setup", WorkOffsetSlot::G54);
    setup.stock = relative_box_stock(4.0, 0.5, 0.0);
    setup.part_placements = vec![
        SetupPartPlacement {
            model_id: "part_a".to_string(),
            body_index: None,
            body_name_hint: None,
            included: true,
            transform: pose_a,
            ..SetupPartPlacement::default()
        },
        SetupPartPlacement {
            model_id: "part_b".to_string(),
            body_index: None,
            body_name_hint: None,
            included: true,
            transform: pose_b,
            ..SetupPartPlacement::default()
        },
    ];
    project.setups = vec![setup];

    world.setups_state.multi_model = MultiModelSetupState {
        part_a_size: [lx, ly, lz],
        part_b_size: [lx, ly, lz],
        part_a_pose: pose_a,
        part_b_pose: pose_b,
        expected_gouged_sibling_id: "PartB".to_string(),
        ..MultiModelSetupState::default()
    };
    world.cad_doc = Some(doc_a);
    world.install_project(project);
    world.set_primary_model_bytes("part_a.step", bytes_a);
    world.register_model_bytes("part_b.step", bytes_b);
    world.active_setup_idx = 0;
    world.cad_revision = 1;
    Ok(())
}

fn given_op_encroaching_into_sibling_part(world: &mut BddWorld) -> Result<(), StepError> {
    let doc_a = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let top_face_a = doc_a
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z > 0.9))
        .ok_or_else(|| StepError::Execution("part_a missing top planar face".into()))?;
    let top_loop_a = top_face_a
        .outer_loop
        .ok_or_else(|| StepError::Execution("part_a top face missing outer loop".into()))?;
    let bind_a = doc_a
        .bind_loop_for_model(Some("part_a"), top_loop_a)
        .ok_or_else(|| StepError::Execution("bind part_a outer loop".into()))?;

    let mut project = world.edit_project_doc()?;
    let tool_id = project
        .tools
        .first()
        .map(|t| t.id.clone())
        .ok_or_else(|| StepError::MissingState("tool".to_string()))?;

    let mut op = Operation::new(
        "op_contour_encroach",
        "Encroaching Contour on Part A",
        OperationKind::Contour2D,
    );
    op.tool_id = Some(tool_id);
    op.selections.push(GeometrySelectionItem::ClosedLoop {
        binding: bind_a,
        reverse: false,
        side_flip: false,
    });
    op.passes.max_stepdown = ParamLength::from_mm(3.0);
    op.heights.bottom = chip_cam::HeightSpec::new(chip_cam::HeightReference::ModelTop, -6.0);
    project.setups[0].operations.push(op);
    Ok(())
}

/// Public verifier checking a critical `TargetModelGouge` diagnostic names the gouged sibling part (reusable step library).
pub fn verify_target_part_gouge_identifies_part(
    diagnostics: &[SimDiagnostic],
    expected_part_substring: &str,
) -> Result<(), StepError> {
    let needle = expected_part_substring.to_ascii_lowercase();
    let gouges: Vec<&SimDiagnostic> = diagnostics
        .iter()
        .filter(|d| {
            d.severity == SimSeverity::CriticalError && d.kind == SimIssueKind::TargetModelGouge
        })
        .collect();
    if gouges.is_empty() {
        return Err(StepError::Assertion(
            "expected at least one Critical TargetPartGouge diagnostic".to_string(),
        ));
    }
    let matched = gouges.iter().any(|d| {
        d.part_name
            .as_deref()
            .is_some_and(|pn| pn.to_ascii_lowercase().contains(&needle))
    });
    if !matched {
        let seen: Vec<Option<&str>> = gouges.iter().map(|d| d.part_name.as_deref()).collect();
        return Err(StepError::Assertion(format!(
            "TargetPartGouge diagnostics did not identify gouged sibling part '{expected_part_substring}'; saw part_name values: {seen:?}"
        )));
    }
    Ok(())
}

fn then_gouge_diagnostic_identifies_sibling_part(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    let expected = &world.setups_state.multi_model.expected_gouged_sibling_id;
    verify_target_part_gouge_identifies_part(&sim.diagnostics, expected)
}

// ── Carryover Relative Placement Mismatch Warning ────────────────────────────────────

fn given_two_parts_with_stock_carryover(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("mm5_lx", 24.0, 36.0, 2.0);
    let ly = world.rng.f64_step("mm5_ly", 20.0, 28.0, 2.0);
    let lz = world.rng.f64_step("mm5_lz", 10.0, 16.0, 2.0);
    let gap = world.rng.f64_step("mm5_gap", 18.0, 30.0, 2.0);

    let bytes_a = single_box_step_bytes("part_a.step", "PartA", [lx, ly, lz]);
    let bytes_b = single_box_step_bytes("part_b.step", "PartB", [lx, ly, lz]);
    let doc_a = world.driver.import_step("part_a.step", &bytes_a)?;
    world.mark_driver_exercised();

    let dir = create_private_temp_extract_dir("bdd_mm_carryover")
        .map_err(|e| StepError::Execution(format!("create carryover temp dir: {e}")))?;
    world
        .project_state
        .temp_guards
        .push(TempExtractGuard::new(dir.clone()));
    std::fs::write(dir.join("part_a.step"), &bytes_a)
        .map_err(|e| StepError::Execution(format!("write part_a.step: {e}")))?;
    std::fs::write(dir.join("part_b.step"), &bytes_b)
        .map_err(|e| StepError::Execution(format!("write part_b.step: {e}")))?;

    let pose_a = SetupModelTransform::IDENTITY;
    let pose_b = SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [lx + gap, 0.0, 0.0]);
    let placements = vec![
        SetupPartPlacement {
            model_id: "part_a".to_string(),
            body_index: None,
            body_name_hint: None,
            included: true,
            transform: pose_a,
            ..SetupPartPlacement::default()
        },
        SetupPartPlacement {
            model_id: "part_b".to_string(),
            body_index: None,
            body_name_hint: None,
            included: true,
            transform: pose_b,
            ..SetupPartPlacement::default()
        },
    ];

    let mut project = ProjectDocument::new("Multi-Model Carryover Job");
    project.models.push(ModelEntry::new(
        "part_a",
        "part_a.step",
        compute_sha256_hex(&bytes_a),
    ));
    project.models.push(ModelEntry::new(
        "part_b",
        "part_b.step",
        compute_sha256_hex(&bytes_b),
    ));
    let tool = flat_endmill("em_6mm", 1, 6.0).flute_length(20.0).build();
    let tool_id = tool.id.clone();
    project.ensure_tool_embedded(&tool);

    let mut s1 = Setup::new("setup_1", "Setup 1 Top", WorkOffsetSlot::G54);
    s1.part_placements = placements.clone();
    let mut op1 = Operation::new("op_s1", "Face S1", OperationKind::Facing);
    op1.tool_id = Some(tool_id.clone());
    s1.operations.push(op1);

    let mut s2 = Setup::new("setup_2", "Setup 2 Flip", WorkOffsetSlot::G55);
    s2.carryover_from_setup_id = Some("setup_1".to_string());
    s2.part_placements = placements;
    let mut op2 = Operation::new("op_s2", "Face S2", OperationKind::Facing);
    op2.tool_id = Some(tool_id);
    s2.operations.push(op2);

    project.setups = vec![s1, s2];

    world.setups_state.multi_model = MultiModelSetupState {
        part_a_size: [lx, ly, lz],
        part_b_size: [lx, ly, lz],
        part_a_pose: pose_a,
        part_b_pose: pose_b,
        expected_source_setup_id: "setup_1".to_string(),
        expected_dest_setup_id: "setup_2".to_string(),
        ..MultiModelSetupState::default()
    };
    world.project_state.active_validation_dir = Some(dir);
    world.cad_doc = Some(doc_a);
    world.install_project(project);
    world.set_primary_model_bytes("part_a.step", bytes_a);
    world.register_model_bytes("part_b.step", bytes_b);
    Ok(())
}

fn when_alter_relative_placement_in_setup2(world: &mut BddWorld) -> Result<(), StepError> {
    let shift_x = world.rng.f64_step("mm5_shift_dx", 12.0, 24.0, 2.0);
    let shift_y = world.rng.f64_step("mm5_shift_dy", 6.0, 16.0, 2.0);
    let orig_b = world.setups_state.multi_model.part_b_pose;
    let altered_b = SetupModelTransform::with_euler_deg(
        orig_b.rotate_deg,
        [
            orig_b.translate_mm[0] + shift_x,
            orig_b.translate_mm[1] + shift_y,
            orig_b.translate_mm[2],
        ],
    );

    let mut project = world
        .take_project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    world.driver.set_setup_part_pose(
        &mut project,
        1,
        &PartKey::whole_model("part_b"),
        Some(true),
        Some(altered_b),
        &world.model_files,
    )?;
    world.mark_driver_exercised();
    world.install_project(project);
    Ok(())
}

/// Public verifier checking carryover relative-placement mismatch warning text (reusable step library).
pub fn verify_carryover_relative_placement_warning(
    report: &ProjectValidationReport,
) -> Result<(), StepError> {
    let warnings: Vec<&str> = report
        .diagnostics
        .iter()
        .filter(|i| i.severity == DiagnosticSeverity::Warning)
        .map(|i| i.message.as_str())
        .collect();
    let matched = warnings.iter().any(|msg| {
        let lower = msg.to_ascii_lowercase();
        lower.contains("carryover")
            && (lower.contains("relative") || lower.contains("placement") || lower.contains("pose"))
    });
    if !matched {
        return Err(StepError::Assertion(format!(
            "expected carryover relative-placement validation warning; got warnings: {warnings:?}"
        )));
    }
    Ok(())
}

fn then_carryover_warning_explains_relative_placement_mismatch(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_carryover_relative_placement_warning(report)
}
