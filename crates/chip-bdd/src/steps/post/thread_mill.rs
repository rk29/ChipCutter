//! BDD steps for `behavior/post/thread_mill_posting.feature` (S15).

use chip_cad::CadDocument;
use chip_cam::{
    BoxAnchor27, GeometrySelectionItem, HeightReference, Operation, OperationKind, Setup,
    WcsOriginMode, WorkOffsetSlot,
};
use chip_math::ParamLength;
use chip_post::{PostOutputFile, PostProfile, resolve_post_profile};
use chip_project::ProjectDocument;
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{CutterGeometry, default_starter_tool_library};

use crate::{
    driver::DriverPostRequest,
    registry::{StepError, StepRegistry},
    steps::params::ThreadMillArcMode,
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── behavior/post/thread_mill_posting.feature ────────────────────────────────────────────
    reg.given(
        "a pure-2d helical thread-milling project with internal hole and external boss operations",
        setup_internal_and_external_thread_mill_ops,
    );
    reg.when_param(
        "I post G-code using a {mode:ThreadMillArcMode} thread-milling post-processor",
        when_post_thread_mill_for_mode,
    );
    reg.then_param(
        "the {mode:ThreadMillArcMode} thread milling G-code emits valid helical passes within line-length limits",
        then_verify_thread_mill_posting_for_mode,
    );
}

fn then_verify_thread_mill_posting_for_mode(
    world: &mut BddWorld,
    mode: ThreadMillArcMode,
) -> Result<(), StepError> {
    match mode {
        ThreadMillArcMode::NativeHelical => then_verify_thread_mill_native_helical_posting(world),
        ThreadMillArcMode::ArcSplitting => then_verify_thread_mill_arc_splitting_posting(world),
    }
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// S15: Helical Thread-Milling Post-Processing
// ════════════════════════════════════════════════════════════════════════════════════════════════

/// Counts emitted G-code lines containing synchronized helical arc coordinates
/// (`Z` paired with in-plane `X`/`Y` endpoint and `I`/`J` center offsets).
fn count_helical_arc_lines(gcode: &str) -> usize {
    gcode
        .lines()
        .filter(|l| {
            let t = l.trim();
            !t.starts_with('(')
                && (t.contains('X') || t.contains('Y'))
                && t.contains('Z')
                && t.contains('I')
                && t.contains('J')
        })
        .count()
}

/// Verifies the native-helical output emits both G3/G2 helical arcs within line limits and
/// returns its helical arc block count for arc-splitting comparison.
pub fn verify_thread_mill_native_helical_post(
    native_output: &(String, PostProfile, Vec<PostOutputFile>),
    min_unsplit_arcs: usize,
    tool_number: u32,
) -> Result<usize, StepError> {
    let (native_id, native_profile, native_files) = native_output;
    if native_files.len() != 1 {
        return Err(StepError::Assertion(format!(
            "{native_id}: expected 1 output file, got {}",
            native_files.len()
        )));
    }
    let native_nc = &native_files[0].content;
    if !native_nc.contains("G3 ") || !native_nc.contains("G2 ") {
        return Err(StepError::Assertion(format!(
            "{native_id}: must emit both G3 (internal) and G2 (external) helical arcs"
        )));
    }
    let native_helical_count = count_helical_arc_lines(native_nc);
    if native_helical_count < min_unsplit_arcs {
        return Err(StepError::Assertion(format!(
            "{native_id}: expected >= {min_unsplit_arcs} synchronized helical arcs, got {native_helical_count}"
        )));
    }
    if let Some(max_len) = native_profile.max_line_length
        && native_files[0].max_line_chars > max_len
    {
        return Err(StepError::Assertion(format!(
            "{native_id}: line length {} exceeds max_line_length {max_len}",
            native_files[0].max_line_chars
        )));
    }
    let expected_t_h = format!("T{tool_number} M6\nG43 H{tool_number}");
    if !native_nc.contains(&expected_t_h) {
        return Err(StepError::Assertion(format!(
            "{native_id}: missing tool change + length comp '{expected_t_h}'"
        )));
    }
    Ok(native_helical_count)
}

/// Verifies arc-splitting outputs stay within line limits and split helical arcs into strictly
/// more blocks than the native-helical baseline.
pub fn verify_thread_mill_arc_splitting_post(
    split_outputs: &[(String, PostProfile, Vec<PostOutputFile>)],
    native_helical_count: usize,
    tool_number: u32,
) -> Result<(), StepError> {
    if split_outputs.is_empty() {
        return Err(StepError::Assertion(
            "expected at least one arc-splitting thread milling output".to_string(),
        ));
    }
    for (post_id, profile, files) in split_outputs {
        if files.len() != 1 {
            return Err(StepError::Assertion(format!(
                "{post_id}: expected 1 output file, got {}",
                files.len()
            )));
        }
        let nc = &files[0].content;
        if let Some(max_len) = profile.max_line_length {
            if files[0].max_line_chars > max_len {
                return Err(StepError::Assertion(format!(
                    "{post_id}: max_line_chars {} exceeds limit {max_len}",
                    files[0].max_line_chars
                )));
            }
            for line in nc.lines() {
                if line.len() > max_len {
                    return Err(StepError::Assertion(format!(
                        "{post_id}: emitted line exceeds {max_len} chars: {line}"
                    )));
                }
            }
        }
        if !nc.contains("G3 ") || !nc.contains("G2 ") {
            return Err(StepError::Assertion(format!(
                "{post_id}: must emit both G3 and G2 helical arcs"
            )));
        }
        let split_helical_count = count_helical_arc_lines(nc);
        if split_helical_count <= native_helical_count {
            return Err(StepError::Assertion(format!(
                "{post_id}: arc-splitting profile must split 180° helical arcs into strictly more blocks than native ({split_helical_count} <= {native_helical_count})"
            )));
        }
        if post_id == "grblhal_atc" {
            let expected_m6 = format!("T{tool_number} M6");
            if !nc.contains(&expected_m6) {
                return Err(StepError::Assertion(format!(
                    "{post_id}: missing ATC tool change '{expected_m6}'"
                )));
            }
        }
    }
    Ok(())
}

/// Verifies posted helical thread-milling outputs emit both G3/G2 helical arcs within line limits
/// and split arcs cleanly when required by the post-processor.
#[cfg(test)]
pub fn verify_thread_mill_helical_post(
    split_outputs: &[(String, PostProfile, Vec<PostOutputFile>)],
    native_output: &(String, PostProfile, Vec<PostOutputFile>),
    min_unsplit_arcs: usize,
    tool_number: u32,
) -> Result<(), StepError> {
    let native_helical_count =
        verify_thread_mill_native_helical_post(native_output, min_unsplit_arcs, tool_number)?;
    if !split_outputs.is_empty() {
        verify_thread_mill_arc_splitting_post(split_outputs, native_helical_count, tool_number)?;
    }
    Ok(())
}

pub(crate) fn setup_internal_and_external_thread_mill_ops(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let lib = default_starter_tool_library();
    let mut tm = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::ThreadMill { .. }))
        .cloned()
        .ok_or_else(|| {
            StepError::Execution("starter tool library missing ThreadMill cutter".to_string())
        })?;
    let tm_dia = tm.geometry.cutting_diameter_mm();

    let cx = world.rng.f64_step("tm_cx_mm", 20.0, 40.0, 5.0);
    let cy = world.rng.f64_step("tm_cy_mm", 20.0, 40.0, 5.0);
    let pitch = *world
        .rng
        .pick("tm_pitch_mm", &[1.0_f64, 1.25_f64, 1.5_f64])
        .ok_or_else(|| StepError::Execution("failed to pick pitch".to_string()))?;
    let revs = world.rng.usize_range("tm_revs", 3, 5);
    // Keep tool pitch compatible if multi-form, or ensure single-point cutter handles any pitch.
    if let CutterGeometry::ThreadMill {
        pitch_mm,
        teeth_count,
        ..
    } = &mut tm.geometry
        && *teeth_count > 1
    {
        *pitch_mm = pitch;
    }

    let mut project = ProjectDocument::new("Thread Mill Post Project");
    let mut rough_tool = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .cloned()
        .ok_or_else(|| {
            StepError::Execution("starter tool library missing FlatEndmill cutter".to_string())
        })?;
    rough_tool.id = chip_tools::ToolId("t_prep_flat_4mm".to_string());
    rough_tool.tool_number = 1;
    if let CutterGeometry::FlatEndmill {
        diameter_mm,
        flute_length_mm,
        shank_diameter_mm,
        ..
    } = &mut rough_tool.geometry
    {
        *diameter_mm = 4.0;
        *flute_length_mm = 22.0;
        *shank_diameter_mm = 4.0;
    }
    rough_tool.stickout_length_mm = 28.0;
    project.ensure_tool_embedded(&rough_tool);
    project.ensure_tool_embedded(&tm);
    let rough_preset_id = rough_tool.presets.first().map(|p| p.id.clone());
    let preset_id = tm.presets.first().map(|p| p.id.clone());

    let stock_cfg = crate::steps::common::fixed_box_stock(120.0, 120.0, 24.0);
    let mut setup_prep = Setup::new(
        "setup_prep",
        "Setup 0 - Prep Pilot & Boss",
        WorkOffsetSlot::G54,
    );
    setup_prep.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup_prep.stock = stock_cfg.clone();

    let mut setup = Setup::new("setup_1", "Setup 1 - Threads", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = stock_cfg;
    setup.carryover_from_setup_id = Some(setup_prep.id.clone());

    let int_major_d = (tm_dia + 5.0).max(11.0);
    let pilot_d = int_major_d - 1.05 * pitch;
    let ext_major_d = 10.0;
    let thread_depth = (revs as f64 + 1.0) * pitch;
    let prep_depth = thread_depth + 3.0;
    let int_x = cx - 35.0;
    let int_y = cy - 30.0;
    let ext_x = cx + 5.0;
    let ext_y = cy - 30.0;

    let mut sk_prep = SketchLayer::new("sk_prep", "Prep Pilot & Boss Clearance", "setup_prep");
    sk_prep.entities.push(SketchEntityEntry {
        id: "e_pilot_hole".to_string(),
        name: "Pilot Hole".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(int_x),
            ParamLength::from_mm(int_y),
            ParamLength::from_mm(pilot_d),
        ),
    });
    sk_prep.entities.push(SketchEntityEntry {
        id: "e_boss_clear_outer".to_string(),
        name: "External Boss Clearance Outer".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(ext_x),
            ParamLength::from_mm(ext_y),
            ParamLength::from_mm(ext_major_d + 24.0),
        ),
    });
    sk_prep.entities.push(SketchEntityEntry {
        id: "e_boss_clear_island".to_string(),
        name: "External Boss Island".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(ext_x),
            ParamLength::from_mm(ext_y),
            ParamLength::from_mm(ext_major_d),
        ),
    });
    sk_prep.rebuild_regions(None);
    let prep_region_ids: Vec<String> = sk_prep.regions.iter().map(|r| r.id.clone()).collect();
    project.sketches.push(sk_prep);

    let mut op_prep = Operation::new(
        "op_prep_pockets",
        "Prep Pilot & Boss",
        OperationKind::Pocket2D,
    );
    op_prep.tool_id = Some(rough_tool.id.clone());
    op_prep.preset_id = rough_preset_id;
    for rid in prep_region_ids {
        op_prep
            .selections
            .push(GeometrySelectionItem::SketchRegion {
                sketch_id: "sk_prep".to_string(),
                region_id: rid,
            });
    }
    op_prep.heights.top = chip_cam::HeightSpec::new(HeightReference::StockTop, 0.0);
    op_prep.heights.bottom = chip_cam::HeightSpec::new(HeightReference::StockTop, -prep_depth);
    op_prep.passes.multiple_depths = true;
    op_prep.passes.max_stepdown = ParamLength::from_mm(3.0);
    op_prep.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_prep.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    setup_prep.operations = vec![op_prep];

    let mut sk = SketchLayer::new("sk_threads", "Thread Features", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "e_int_hole".to_string(),
        name: "Internal Thread Hole".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(int_x),
            ParamLength::from_mm(int_y),
            ParamLength::from_mm(int_major_d),
        ),
    });
    sk.entities.push(SketchEntityEntry {
        id: "e_ext_boss".to_string(),
        name: "External Thread Boss".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(ext_x),
            ParamLength::from_mm(ext_y),
            ParamLength::from_mm(ext_major_d),
        ),
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);

    let mut op_int = Operation::new(
        "op_tm_int",
        "Internal Helical Thread",
        OperationKind::ThreadMill,
    );
    op_int.tool_id = Some(tm.id.clone());
    op_int.preset_id = preset_id.clone();
    op_int.selections.push(GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_threads".to_string(),
        entity_id: "e_int_hole".to_string(),
        reverse: false,
        side_flip: false,
    });
    op_int.heights.top = chip_cam::HeightSpec::new(HeightReference::StockTop, 0.0);
    op_int.heights.bottom = chip_cam::HeightSpec::new(HeightReference::StockTop, -thread_depth);
    op_int.strategy = Some(chip_cam::StrategyParams::ThreadMill(
        chip_cam::ThreadMillParams {
            form: chip_cam::ThreadFormKind::InternalHole,
            handedness: chip_cam::ThreadHandedness::RightHand,
            cut_direction: chip_cam::ThreadCutDirection::Climb,
            major_diameter: ParamLength::from_mm(int_major_d),
            pitch: ParamLength::from_mm(pitch),
            ..Default::default()
        },
    ));

    let mut op_ext = Operation::new(
        "op_tm_ext",
        "External Helical Thread",
        OperationKind::ThreadMill,
    );
    op_ext.tool_id = Some(tm.id.clone());
    op_ext.preset_id = preset_id;
    op_ext.selections.push(GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_threads".to_string(),
        entity_id: "e_ext_boss".to_string(),
        reverse: false,
        side_flip: false,
    });
    op_ext.heights.top = chip_cam::HeightSpec::new(HeightReference::StockTop, 0.0);
    op_ext.heights.bottom = chip_cam::HeightSpec::new(HeightReference::StockTop, -thread_depth);
    op_ext.strategy = Some(chip_cam::StrategyParams::ThreadMill(
        chip_cam::ThreadMillParams {
            form: chip_cam::ThreadFormKind::ExternalBoss,
            handedness: chip_cam::ThreadHandedness::RightHand,
            cut_direction: chip_cam::ThreadCutDirection::Climb,
            major_diameter: ParamLength::from_mm(ext_major_d),
            pitch: ParamLength::from_mm(pitch),
            ..Default::default()
        },
    ));

    setup.operations = vec![op_int, op_ext];
    project.setups = vec![setup_prep, setup];

    world.install_project(project);
    world.cad_doc = Some(CadDocument::empty());
    world.post_state.thread_tool = Some(tm);
    world.post_state.thread_pitch_mm = pitch;
    world.post_state.thread_revs = revs;
    Ok(())
}

fn when_post_thread_mill_for_mode(
    world: &mut BddWorld,
    mode: ThreadMillArcMode,
) -> Result<(), StepError> {
    match mode {
        ThreadMillArcMode::NativeHelical => when_post_thread_mill_native_helical(world),
        ThreadMillArcMode::ArcSplitting => when_post_thread_mill_arc_splitting(world),
    }
}

fn when_post_thread_mill_arc_splitting(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .cloned()
        .ok_or_else(|| StepError::Execution("missing thread mill project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing thread mill CAD doc".to_string()))?;

    let mut split_outputs = Vec::new();
    for post_id in ["grbl", "grblhal_atc"] {
        let mut profile = resolve_post_profile(post_id, None)
            .map_err(|e| StepError::Execution(format!("resolve {post_id} profile failed: {e}")))?;
        if profile.max_arc_sweep_deg > 90.0 {
            profile.max_arc_sweep_deg = 90.0;
            profile.is_builtin = false;
        }
        let files = world
            .driver
            .post_project_setup(DriverPostRequest {
                project: &project,
                setup_idx: 1,
                cad_doc: doc,
                cad_revision: world.cad_revision,
                cache: &world.toolpath_cache,
                model_bytes: None,
                extra_model_files: None,
                post_profile: &profile,
                program_stem: "thread_mill_job",
            })?
            .map_err(|e| StepError::Execution(format!("post {post_id} failed: {e}")))?;
        split_outputs.push((post_id.to_string(), profile, files));
    }
    world.mark_driver_exercised();
    world.post_state.thread_posted_split = split_outputs;
    Ok(())
}

fn when_post_thread_mill_native_helical(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .cloned()
        .ok_or_else(|| StepError::Execution("missing thread mill project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing thread mill CAD doc".to_string()))?;

    let linuxcnc = resolve_post_profile("linuxcnc", None)
        .map_err(|e| StepError::Execution(format!("resolve linuxcnc profile failed: {e}")))?;
    let lc_files = world
        .driver
        .post_project_setup(DriverPostRequest {
            project: &project,
            setup_idx: 1,
            cad_doc: doc,
            cad_revision: world.cad_revision,
            cache: &world.toolpath_cache,
            model_bytes: None,
            extra_model_files: None,
            post_profile: &linuxcnc,
            program_stem: "thread_mill_job",
        })?
        .map_err(|e| StepError::Execution(format!("post linuxcnc failed: {e}")))?;
    world.mark_driver_exercised();
    world.post_state.thread_posted_native = Some(("linuxcnc".to_string(), linuxcnc, lc_files));
    Ok(())
}

fn then_verify_thread_mill_native_helical_posting(world: &mut BddWorld) -> Result<(), StepError> {
    let tm = world
        .post_state
        .thread_tool
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing thread mill tool".to_string()))?;
    let native = world
        .post_state
        .thread_posted_native
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing native helical post output".to_string()))?;
    let min_unsplit_arcs = 2 * world.post_state.thread_revs;
    let _ = verify_thread_mill_native_helical_post(native, min_unsplit_arcs, tm.tool_number)?;
    Ok(())
}

fn then_verify_thread_mill_arc_splitting_posting(world: &mut BddWorld) -> Result<(), StepError> {
    let tm = world
        .post_state
        .thread_tool
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing thread mill tool".to_string()))?;
    // Each unsplit 360-degree revolution emits 2 x 180-degree arcs across internal + external
    // threads (4 * revs baseline); 90-degree splitting must emit strictly more helical arc blocks.
    let unsplit_baseline = world
        .post_state
        .thread_posted_native
        .as_ref()
        .and_then(|(_, _, files)| files.first())
        .map_or(4 * world.post_state.thread_revs, |f| {
            count_helical_arc_lines(&f.content)
        });
    verify_thread_mill_arc_splitting_post(
        &world.post_state.thread_posted_split,
        unsplit_baseline,
        tm.tool_number,
    )
}

#[cfg(test)]
mod tests {
    use chip_post::{PostOutputFile, resolve_post_profile};

    use super::*;

    #[test]
    fn negative_thread_post_verifier_rejects_missing_helical_direction() {
        let Ok(profile) = resolve_post_profile("linuxcnc", None) else {
            panic!("linuxcnc profile must resolve");
        };
        let bad_native = (
            "linuxcnc".to_string(),
            profile,
            vec![PostOutputFile {
                filename: "bad.ngc".to_string(),
                content: "T9 M6\nG43 H9\nG3 X10 Y10 Z-1 I1 J0 F200\nM30\n".to_string(),
                tool_numbers: vec![9],
                operation_names: vec!["Thread".to_string()],
                est_time_sec: 1.0,
                line_count: 4,
                max_line_chars: 28,
                warnings: Vec::new(),
            }],
        );
        // Missing G2 external helical arc -> MUST fail!
        assert!(matches!(
            verify_thread_mill_helical_post(&[], &bad_native, 1, 9),
            Err(StepError::Assertion(_))
        ));
    }
}
