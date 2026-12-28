//! Milestone `p45-m2` honest Hershey single-line engraving fonts, mirrored multi-line signage,
//! interactive 2D sketch snapping & entity picking, and empty-DXF / malformed-SVG rejection BDD
//! steps (`behavior/sketches/hershey_fonts_snapping_and_picking.feature`).

use std::collections::BTreeMap;

use chip_cam::{Setup, WorkOffsetSlot};
use chip_math::{Aabb2, ArcPolyline2D, ArcSegment2D, DVec2, ParamLength};
use chip_project::ProjectDocument;
use chip_sketch::{
    HersheyFontKind, RectAnchorMode, SketchEntity, SketchEntityEntry, SketchFontSource,
    SketchLayer, SketchPickHit, SketchSnapResult, SketchTextSpec, SnapKind, TextHAlign, TextVAlign,
    VectorImportUnits,
};

use crate::{
    builders::project::fixed_box_stock,
    registry::{StepError, StepRegistry},
    steps::params::{
        HersheyFontChoice, SketchPickEntityKind, SketchSnapTarget, VectorErrorFixture,
        VectorParseErrorKind,
    },
    template::StepArgs,
    world::BddWorld,
};

/// Recorded observation for a single built-in Hershey font placement.
#[derive(Debug, Clone)]
pub struct HersheyFontObservation {
    pub font: HersheyFontChoice,
    pub cap_height_mm: f64,
    pub strokes: Vec<ArcPolyline2D>,
    pub region_count: usize,
}

/// Recorded observation for mirrored multi-line Hershey signage text.
#[derive(Debug, Clone)]
pub struct MirroredMultilineObservation {
    pub cap_height_mm: f64,
    pub line_spacing_factor: f64,
    pub mirrored_strokes: Vec<ArcPolyline2D>,
    pub unmirrored_reference_strokes: Vec<ArcPolyline2D>,
}

/// Recorded observation for a single 2D sketch snap target probe.
#[derive(Debug, Clone)]
pub struct SketchSnapObservation {
    pub target: SketchSnapTarget,
    pub expected_point: DVec2,
    pub expected_kind: SnapKind,
    pub result: SketchSnapResult,
}

/// Recorded observation for a single 2D sketch entity pick probe.
#[derive(Debug, Clone)]
pub struct SketchPickObservation {
    pub entity_kind: SketchPickEntityKind,
    pub expected_entity_id: String,
    pub hit: Option<SketchPickHit>,
    pub region_hit: Option<SketchPickHit>,
}

/// Scenario state carried on [`super::sketches::SketchesState`] for `p45-m2`.
#[derive(Debug, Clone, Default)]
pub struct SketchesHersheySnapP45State {
    // Scenario 1: All 4 built-in Hershey fonts
    pub hershey_cap_height_mm: Option<f64>,
    pub hershey_observations: BTreeMap<HersheyFontChoice, HersheyFontObservation>,

    // Scenario 2: Mirrored multi-line Hershey signage
    pub mirrored_multiline: Option<MirroredMultilineObservation>,

    // Scenario 3: Interactive 2D sketch snapping
    pub snap_sketch: Option<SketchLayer>,
    pub snap_stock_bounds: Option<Aabb2>,
    pub snap_grid_step_mm: f64,
    pub snap_targets_xy: BTreeMap<SketchSnapTarget, (DVec2, DVec2, SnapKind)>,
    pub snap_observations: Vec<SketchSnapObservation>,

    // Scenario 4: Interactive 2D sketch entity picking
    pub pick_sketch: Option<SketchLayer>,
    pub pick_targets: BTreeMap<SketchPickEntityKind, (String, DVec2, Option<DVec2>)>,
    pub pick_observations: Vec<SketchPickObservation>,

    // Scenario 5: Empty DXF & malformed SVG rejection
    pub pending_vector_errors: BTreeMap<VectorErrorFixture, Vec<u8>>,
    pub vector_error_results: BTreeMap<VectorErrorFixture, Option<String>>,
}

/// Registers all `p45-m2` Hershey font, 2D snap/pick, and invalid vector rejection steps.
pub fn register(reg: &mut StepRegistry) {
    // Scenario Outline 1: Built-in Hershey single-line fonts
    reg.when_template(
        "I place lowercase, digit, and punctuation text at height {height:VarNum} mm using the {font:HersheyFontChoice} single-line font",
        when_place_hershey_lowercase_digits_punct,
    );
    reg.then_template(
        "the {font:HersheyFontChoice} single-line engraving font produces open single-pass strokes covering lowercase letters, digits, and punctuation at height {height:VarNum} mm",
        then_single_hershey_font_produces_open_strokes,
    );

    // Scenario 2: Mirrored multi-line Hershey signage
    reg.when_template(
        "I place mirrored multi-line single-line engraving text at height {height:VarNum} mm",
        when_place_mirrored_multiline_hershey,
    );
    reg.then_template(
        "the engraved strokes span two stacked lines for height {height:VarNum} mm with horizontally mirrored X extents",
        then_mirrored_multiline_strokes_verified,
    );

    // Scenario Outline 3: 2D sketch snapping
    reg.given(
        "a pure-2D sketch containing lines and a circle at generated coordinates",
        given_sketch_with_lines_and_circle_for_snapping,
    );
    reg.when_param(
        "I snap a sketch point near the {target:SketchSnapTarget} target",
        when_snap_sketch_point_near_target,
    );
    reg.then_param(
        "the {target:SketchSnapTarget} sketch snap resolves to the exact geometric target coordinates within tolerance",
        then_single_sketch_snap_resolves,
    );

    // Scenario Outline 4: 2D sketch entity picking
    reg.given(
        "a pure-2D sketch containing a line, an arc, a circle, a rectangle, and text at generated coordinates",
        given_sketch_with_five_entities_for_picking,
    );
    reg.when_param(
        "I pick the {entity:SketchPickEntityKind} entity in the 2D sketch",
        when_pick_sketch_entity,
    );
    reg.then_param(
        "the 2D sketch pick identifies the exact targeted {entity:SketchPickEntityKind} entity",
        then_single_sketch_pick_identifies_exact_entity,
    );

    // Scenario Outlines 5 & DXF/SVG error: Empty/malformed DXF & SVG rejection
    reg.given_param(
        "{fixture:VectorErrorFixture} on disk",
        given_vector_error_fixture_on_disk,
    );
    reg.when(
        "I attempt to import the invalid vector file",
        when_attempt_import_invalid_vector_file,
    );
    reg.then_param(
        "attempting to import the invalid vector file fails with a {error_kind:VectorParseErrorKind} error",
        then_attempt_import_fails_with_vector_parse_error,
    );
}

// ── Helper: Ensure a clean Pure-2D lettering project exists on `world` ───────────────────────────

fn take_or_init_lettering_project(world: &mut BddWorld) -> (ProjectDocument, String) {
    let mut project = world.project.take().unwrap_or_else(|| {
        let mut p = ProjectDocument::new("Hershey Typography Project");
        let mut setup = Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G54);
        setup.stock = fixed_box_stock(160.0, 100.0, 12.0, 0.0);
        p.setups.push(setup);
        p
    });
    let sketch_id = if let Some(existing) = project.sketches.first() {
        existing.id.clone()
    } else {
        let sk = world
            .sketches
            .typography
            .as_ref()
            .map(|t| t.sketch.clone())
            .unwrap_or_else(|| SketchLayer::new("sk_text_1", "Lettering Sketch", "setup_1"));
        let id = sk.id.clone();
        project.sketches.push(sk);
        id
    };
    (project, sketch_id)
}

fn polylines_aabb(polys: &[ArcPolyline2D]) -> Aabb2 {
    let mut tmp = SketchLayer::new("tmp_bounds", "Bounds", "setup_1");
    for (idx, poly) in polys.iter().enumerate() {
        tmp.entities.push(chip_sketch::SketchEntityEntry {
            id: format!("e_{idx}"),
            name: format!("e_{idx}"),
            sub_layer: None,
            is_construction: false,
            entity: chip_sketch::SketchEntity::new_polyline(poly.clone()),
        });
    }
    match chip_sketch::inspect_sketch_layer(&tmp, None, None, None) {
        Ok(rep) if rep.has_geometry => Aabb2 {
            min: DVec2::new(rep.aabb_min_xy[0], rep.aabb_min_xy[1]),
            max: DVec2::new(rep.aabb_max_xy[0], rep.aabb_max_xy[1]),
        },
        _ => Aabb2::EMPTY,
    }
}

// ── Scenario 1: All 4 Hershey fonts with lowercase, digits, and punctuation ──────────────────────

/// Full ASCII pangram exercising every lowercase, uppercase, digit, and punctuation glyph table
/// entry in `chip-sketch/src/typography/hershey.rs`.
const HERSHEY_FULL_SAMPLE: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ abcdefghijklmnopqrstuvwxyz 0123456789 +-*/=()[]{}<>:;,.'\"?@#%&_~^|\\`°Ø";

fn when_place_hershey_lowercase_digits_punct(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let font = args.param::<HersheyFontChoice>("font")?;
    let cap_h = args.var_num("height")?;
    world.sketches.p45_m2.hershey_cap_height_mm = Some(cap_h);
    let font_kind = font.to_font_kind();
    let _label = font_kind.label();

    let (mut project, sketch_id) = take_or_init_lettering_project(world);
    let spec = SketchTextSpec {
        content: HERSHEY_FULL_SAMPLE.to_string(),
        font: SketchFontSource::Hershey { font: font_kind },
        cap_height: ParamLength::from_mm(cap_h),
        x: ParamLength::from_mm(0.0),
        y: ParamLength::from_mm(0.0),
        h_align: TextHAlign::Left,
        v_align: TextVAlign::Baseline,
        letter_spacing: ParamLength::from_mm(0.4),
        line_spacing_factor: 1.35,
        rotation_deg: 0.0,
        mirror_x: false,
        ..SketchTextSpec::default()
    };

    let strokes = world
        .driver
        .attempt_add_typography_sketch(&mut project, &sketch_id, &spec)?
        .map_err(|e| StepError::Execution(format!("Hershey {font:?} placement failed: {e}")))?;
    world.mark_driver_exercised();

    let region_count = project
        .sketches
        .iter()
        .find(|s| s.id == sketch_id)
        .map_or(0, |s| s.regions.len());
    world.install_project(project);
    world.record_observation("hershey_stroke_count", strokes.len().to_string());
    world.record_observation("hershey_region_count", region_count.to_string());

    world.sketches.p45_m2.hershey_observations.insert(
        font,
        HersheyFontObservation {
            font,
            cap_height_mm: cap_h,
            strokes,
            region_count,
        },
    );
    Ok(())
}

/// Verifies a single Hershey font produced open single-pass strokes covering lowercase, digits,
/// and punctuation at the expected cap height with zero filled outline regions.
#[allow(dead_code)]
pub fn verify_single_hershey_font_open_strokes(
    obs: &HersheyFontObservation,
    expected_cap_height_mm: f64,
) -> Result<(), StepError> {
    let font = obs.font;
    if obs.region_count != 0 {
        return Err(StepError::Assertion(format!(
            "Hershey {font:?} single-line font unexpectedly produced {} filled outline region(s)",
            obs.region_count
        )));
    }
    if obs.strokes.len() < 80 {
        return Err(StepError::Assertion(format!(
            "Hershey {font:?} produced too few stroke chains ({}) for full lowercase/digit/punctuation text",
            obs.strokes.len()
        )));
    }
    let open_count = obs.strokes.iter().filter(|p| !p.closed).count();
    if open_count < 50 {
        return Err(StepError::Assertion(format!(
            "Hershey {font:?} single-line font produced only {open_count} open strokes (expected >= 50)"
        )));
    }
    let bb = polylines_aabb(&obs.strokes);
    if !bb.is_valid() {
        return Err(StepError::Assertion(format!(
            "Hershey {font:?} produced invalid stroke bounding box"
        )));
    }
    if (bb.max.y - expected_cap_height_mm).abs() > 0.25 * expected_cap_height_mm {
        return Err(StepError::Assertion(format!(
            "Hershey {font:?} cap height max.y={:.3} mm differs from expected {:.3} mm",
            bb.max.y, expected_cap_height_mm
        )));
    }
    if bb.min.y >= -0.05 * expected_cap_height_mm {
        return Err(StepError::Assertion(format!(
            "Hershey {font:?} missing lowercase descenders (min.y={:.3} mm)",
            bb.min.y
        )));
    }
    Ok(())
}

/// Verifies all 4 built-in Hershey fonts produced open single-pass strokes covering lowercase,
/// digits, and punctuation at the generated cap height with zero filled outline regions.
#[cfg(test)]
pub fn verify_all_hershey_fonts_open_strokes(
    observations: &BTreeMap<HersheyFontChoice, HersheyFontObservation>,
) -> Result<(), StepError> {
    let required = [
        HersheyFontChoice::SimplexSans,
        HersheyFontChoice::DuplexRoman,
        HersheyFontChoice::Monospace,
        HersheyFontChoice::Script,
    ];
    for font in required {
        let obs = observations.get(&font).ok_or_else(|| {
            StepError::Assertion(format!("missing Hershey font observation for {font:?}"))
        })?;
        verify_single_hershey_font_open_strokes(obs, obs.cap_height_mm)?;
    }
    Ok(())
}

fn then_single_hershey_font_produces_open_strokes(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let font = args.param::<HersheyFontChoice>("font")?;
    let expected_h = args.var_num("height")?;
    let sketch_id = world
        .project
        .as_ref()
        .and_then(|p| p.sketches.first())
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("Hershey sketch".to_string()))?;
    let rep = world
        .query_with_driver(|drv, env| drv.query_sketch_inspection(env, &sketch_id, None, None))?
        .map_err(|e| StepError::Assertion(format!("Hershey sketch inspection failed: {e}")))?;
    world.record_observation("hershey.open_chains", rep.open_chain_count.to_string());
    world.record_observation("hershey.max_y_mm", format!("{:.3}", rep.aabb_max_xy[1]));
    if rep.closed_region_count != 0 {
        return Err(StepError::Assertion(format!(
            "Hershey {font:?} single-line font unexpectedly produced {} filled outline region(s)",
            rep.closed_region_count
        )));
    }
    if rep.open_chain_count < 50 {
        return Err(StepError::Assertion(format!(
            "Hershey {font:?} single-line font produced only {} open strokes (expected >= 50)",
            rep.open_chain_count
        )));
    }
    if !rep.has_geometry {
        return Err(StepError::Assertion(format!(
            "Hershey {font:?} produced no sketch geometry"
        )));
    }
    if (rep.aabb_max_xy[1] - expected_h).abs() > 0.25 * expected_h {
        return Err(StepError::Assertion(format!(
            "Hershey {font:?} cap height max.y={:.3} mm differs from expected {expected_h:.3} mm",
            rep.aabb_max_xy[1]
        )));
    }
    if rep.aabb_min_xy[1] >= -0.05 * expected_h {
        return Err(StepError::Assertion(format!(
            "Hershey {font:?} missing lowercase descenders (min.y={:.3} mm)",
            rep.aabb_min_xy[1]
        )));
    }
    Ok(())
}

// ── Scenario 2: Mirrored multi-line single-line engraving signage ────────────────────────────────

fn when_place_mirrored_multiline_hershey(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let cap_h = args.var_num("height")?;
    let line_spacing_factor = 1.35;
    let content = "FL7\n29".to_string();

    let (mut project, sketch_id) = take_or_init_lettering_project(world);
    let mirrored_spec = SketchTextSpec {
        content: content.clone(),
        font: SketchFontSource::Hershey {
            font: HersheyFontKind::SimplexSans,
        },
        cap_height: ParamLength::from_mm(cap_h),
        x: ParamLength::from_mm(0.0),
        y: ParamLength::from_mm(0.0),
        h_align: TextHAlign::Left,
        v_align: TextVAlign::Top,
        letter_spacing: ParamLength::from_mm(0.5),
        line_spacing_factor,
        rotation_deg: 0.0,
        mirror_x: true,
        ..SketchTextSpec::default()
    };
    let unmirrored_spec = SketchTextSpec {
        mirror_x: false,
        ..mirrored_spec.clone()
    };

    let mirrored_strokes = world
        .driver
        .attempt_add_typography_sketch(&mut project, &sketch_id, &mirrored_spec)?
        .map_err(|e| StepError::Execution(format!("mirrored multi-line Hershey failed: {e}")))?;
    world.mark_driver_exercised();
    world.install_project(project);

    let unmirrored_reference_strokes = unmirrored_spec.evaluate_polylines(None);
    let m_bb = polylines_aabb(&mirrored_strokes);
    world.record_observation(
        "mirrored_x_range_mm",
        format!("[{:.3}, {:.3}]", m_bb.min.x, m_bb.max.x),
    );
    world.record_observation("mirrored_y_span_mm", format!("{:.3}", m_bb.size().y));
    world.sketches.p45_m2.mirrored_multiline = Some(MirroredMultilineObservation {
        cap_height_mm: cap_h,
        line_spacing_factor,
        mirrored_strokes,
        unmirrored_reference_strokes,
    });
    Ok(())
}

/// Verifies `obs` spans multiple vertical lines and is horizontally mirrored (`x -> -x`) relative
/// to the unmirrored reference with matching bounding width.
#[allow(dead_code)]
pub fn verify_mirrored_multiline_hershey(
    obs: &MirroredMultilineObservation,
) -> Result<(), StepError> {
    if obs.mirrored_strokes.is_empty() {
        return Err(StepError::Assertion(
            "mirrored multi-line Hershey produced zero strokes".to_string(),
        ));
    }
    if !obs.mirrored_strokes.iter().all(|p| !p.closed) {
        return Err(StepError::Assertion(
            "mirrored multi-line Hershey produced closed contours instead of open strokes"
                .to_string(),
        ));
    }
    let m_bb = polylines_aabb(&obs.mirrored_strokes);
    let u_bb = polylines_aabb(&obs.unmirrored_reference_strokes);
    if !m_bb.is_valid() || !u_bb.is_valid() {
        return Err(StepError::Assertion(
            "mirrored multi-line Hershey produced invalid bounding box".to_string(),
        ));
    }
    // 2 lines span `cap_height + cap_height * line_spacing_factor` (~2.35 * cap_h).
    let expected_min_h = obs.cap_height_mm * (1.0 + 0.85 * obs.line_spacing_factor);
    if m_bb.size().y < expected_min_h {
        return Err(StepError::Assertion(format!(
            "mirrored multi-line Y span {:.3} mm is too small for 2 stacked lines (expected >= {expected_min_h:.3} mm)",
            m_bb.size().y
        )));
    }
    if (m_bb.size().x - u_bb.size().x).abs() > 0.1 {
        return Err(StepError::Assertion(format!(
            "mirrored bounding width {:.3} mm differs from unmirrored width {:.3} mm",
            m_bb.size().x,
            u_bb.size().x
        )));
    }
    // Under Left alignment at x=0, unmirrored strokes lie in X >= 0 while mirrored strokes reflect to X <= 0!
    let min_x_err = (m_bb.min.x - (-u_bb.max.x)).abs();
    let max_x_err = (m_bb.max.x - (-u_bb.min.x)).abs();
    if min_x_err > 0.1 || max_x_err > 0.1 {
        return Err(StepError::Assertion(format!(
            "mirrored X range [{:.3}, {:.3}] is not the horizontal mirror of [{:.3}, {:.3}]",
            m_bb.min.x, m_bb.max.x, u_bb.min.x, u_bb.max.x
        )));
    }
    Ok(())
}

fn then_mirrored_multiline_strokes_verified(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected_h = args.var_num("height")?;
    let (sketch_id, line_spacing_factor, u_bb) = {
        let obs = world
            .sketches
            .p45_m2
            .mirrored_multiline
            .as_ref()
            .ok_or_else(|| StepError::MissingState("mirrored_multiline observation".to_string()))?;
        let sid = world
            .project
            .as_ref()
            .and_then(|p| p.sketches.first())
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::MissingState("mirrored Hershey sketch".to_string()))?;
        (
            sid,
            obs.line_spacing_factor,
            polylines_aabb(&obs.unmirrored_reference_strokes),
        )
    };
    let rep = world
        .query_with_driver(|drv, env| drv.query_sketch_inspection(env, &sketch_id, None, None))?
        .map_err(|e| {
            StepError::Assertion(format!("mirrored Hershey sketch inspection failed: {e}"))
        })?;
    world.record_observation("mirrored.open_chains", rep.open_chain_count.to_string());
    world.record_observation("mirrored.y_span_mm", format!("{:.3}", rep.size_xy[1]));
    if rep.closed_region_count != 0 || rep.open_chain_count == 0 {
        return Err(StepError::Assertion(format!(
            "mirrored multi-line Hershey expected open strokes with 0 closed regions, got {} open / {} closed",
            rep.open_chain_count, rep.closed_region_count
        )));
    }
    let has_mirrored_multiline = rep.entities.iter().any(|e| {
        e.text_mode.as_deref() == Some("single_line_stroke")
            && e.text_mirror_x == Some(true)
            && e.text_line_count.unwrap_or(0) >= 2
    });
    if !has_mirrored_multiline {
        return Err(StepError::Assertion(
            "inspected sketch did not report a mirrored multi-line single_line_stroke text entity"
                .to_string(),
        ));
    }
    let expected_min_h = expected_h * (1.0 + 0.85 * line_spacing_factor);
    if rep.size_xy[1] < expected_min_h {
        return Err(StepError::Assertion(format!(
            "mirrored multi-line Y span {:.3} mm is too small for 2 stacked lines (expected >= {expected_min_h:.3} mm)",
            rep.size_xy[1]
        )));
    }
    if (rep.size_xy[0] - u_bb.size().x).abs() > 0.1 {
        return Err(StepError::Assertion(format!(
            "mirrored bounding width {:.3} mm differs from unmirrored width {:.3} mm",
            rep.size_xy[0],
            u_bb.size().x
        )));
    }
    let min_x_err = (rep.aabb_min_xy[0] - (-u_bb.max.x)).abs();
    let max_x_err = (rep.aabb_max_xy[0] - (-u_bb.min.x)).abs();
    if min_x_err > 0.1 || max_x_err > 0.1 {
        return Err(StepError::Assertion(format!(
            "mirrored X range [{:.3}, {:.3}] is not the horizontal mirror of [{:.3}, {:.3}]",
            rep.aabb_min_xy[0], rep.aabb_max_xy[0], u_bb.min.x, u_bb.max.x
        )));
    }
    Ok(())
}

// ── Scenario 3: Interactive 2D sketch snapping (`IP` + `GUI`; `CLI`/`MCP` -> N/A) ────────────────

fn given_sketch_with_lines_and_circle_for_snapping(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_sketch_with_lines_and_circle_for_snapping")?;

    let grid_step = 5.0;
    let line_x0 = world.rng.f64_step("snap_line_x0", 12.0, 22.0, 2.0);
    let line_y0 = world.rng.f64_step("snap_line_y0", 14.0, 24.0, 2.0);
    let line_len = world.rng.f64_step("snap_line_len", 20.0, 32.0, 4.0);
    let line_start = DVec2::new(line_x0, line_y0);
    let line_end = DVec2::new(line_x0 + line_len, line_y0);
    let line_mid = 0.5 * (line_start + line_end);

    let circ_cx = world.rng.f64_step("snap_circ_cx", 64.0, 78.0, 2.0);
    let circ_cy = world.rng.f64_step("snap_circ_cy", 42.0, 56.0, 2.0);
    let circ_r = world.rng.f64_step("snap_circ_r", 10.0, 16.0, 2.0);
    let circ_center = DVec2::new(circ_cx, circ_cy);
    // Circle evaluates as 2 semicircular arcs -> top quadrant (cx, cy + r) is arc midpoint,
    // east quadrant (cx + r, cy) is arc endpoint.
    let circ_top_quadrant = DVec2::new(circ_cx, circ_cy + circ_r);

    let mut sk = SketchLayer::new("sk_snap_1", "Snap Test Sketch", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_snap_line".to_string(),
        name: "Snap Line".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Polyline {
            polyline: ArcPolyline2D {
                segments: vec![ArcSegment2D::Line {
                    start: line_start,
                    end: line_end,
                }],
                closed: false,
            },
            translate_x: ParamLength::from_mm(0.0),
            translate_y: ParamLength::from_mm(0.0),
            scale: 1.0,
            rotation_deg: 0.0,
        },
    });
    sk.entities.push(SketchEntityEntry {
        id: "ent_snap_circle".to_string(),
        name: "Snap Circle".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Circle {
            center_x: ParamLength::from_mm(circ_cx),
            center_y: ParamLength::from_mm(circ_cy),
            center_xy: None,
            diameter: ParamLength::from_mm(2.0 * circ_r),
        },
    });
    sk.rebuild_regions(None);

    let mut targets = BTreeMap::new();
    // Grid probe far from origin, line, circle, and stock bounds -> falls through to Grid snap!
    targets.insert(
        SketchSnapTarget::Grid,
        (
            DVec2::new(-34.2, -26.1),
            DVec2::new(-35.0, -25.0),
            SnapKind::Grid,
        ),
    );
    targets.insert(
        SketchSnapTarget::Origin,
        (DVec2::new(0.45, -0.35), DVec2::ZERO, SnapKind::Origin),
    );
    targets.insert(
        SketchSnapTarget::Endpoint,
        (
            line_start + DVec2::new(-0.4, 0.3),
            line_start,
            SnapKind::Endpoint,
        ),
    );
    targets.insert(
        SketchSnapTarget::Midpoint,
        (
            line_mid + DVec2::new(0.25, -0.45),
            line_mid,
            SnapKind::Midpoint,
        ),
    );
    targets.insert(
        SketchSnapTarget::Center,
        (
            circ_center + DVec2::new(0.35, 0.4),
            circ_center,
            SnapKind::Center,
        ),
    );
    targets.insert(
        SketchSnapTarget::Quadrant,
        (
            circ_top_quadrant + DVec2::new(-0.3, 0.4),
            circ_top_quadrant,
            SnapKind::Midpoint,
        ),
    );

    let st = &mut world.sketches.p45_m2;
    st.snap_sketch = Some(sk);
    // Distant stock box so `StockCorner`/`StockCenter` paths run without interfering with probes.
    st.snap_stock_bounds = Some(Aabb2::from_points([
        DVec2::new(200.0, 200.0),
        DVec2::new(300.0, 280.0),
    ]));
    st.snap_grid_step_mm = grid_step;
    st.snap_targets_xy = targets;
    st.snap_observations.clear();
    Ok(())
}

fn when_snap_sketch_point_near_target(
    world: &mut BddWorld,
    target: SketchSnapTarget,
) -> Result<(), StepError> {
    let sk = world
        .sketches
        .p45_m2
        .snap_sketch
        .clone()
        .ok_or_else(|| StepError::MissingState("snap_sketch".to_string()))?;
    let (query_xy, expected_point, expected_kind) = world
        .sketches
        .p45_m2
        .snap_targets_xy
        .get(&target)
        .copied()
        .ok_or_else(|| StepError::MissingState(format!("snap target {target:?}")))?;
    let stock_bounds = world.sketches.p45_m2.snap_stock_bounds;
    let grid_step = Some(world.sketches.p45_m2.snap_grid_step_mm);
    let cad_pts = [DVec2::new(250.0, 240.0)];

    let result =
        world
            .driver
            .snap_sketch_point_2d(&sk, query_xy, stock_bounds, &cad_pts, 2.0, grid_step)?;
    world.mark_driver_exercised();

    world
        .sketches
        .p45_m2
        .snap_observations
        .push(SketchSnapObservation {
            target,
            expected_point,
            expected_kind,
            result,
        });
    Ok(())
}

/// Verifies every recorded 2D sketch snap hit its exact expected [`SnapKind`] and coordinates.
pub fn verify_sketch_snap_observations(
    observations: &[SketchSnapObservation],
    expected_count: usize,
    tol_mm: f64,
) -> Result<(), StepError> {
    if observations.len() < expected_count {
        return Err(StepError::Assertion(format!(
            "expected at least {expected_count} sketch snap observations, got {}",
            observations.len()
        )));
    }
    for obs in observations {
        let Some(actual_kind) = obs.result.kind else {
            return Err(StepError::Assertion(format!(
                "snap target {:?} failed to snap (kind=None)",
                obs.target
            )));
        };
        let badge = actual_kind.badge();
        if badge.is_empty() {
            return Err(StepError::Assertion(format!(
                "snap target {:?} returned empty SnapKind badge for {:?}",
                obs.target, actual_kind
            )));
        }
        if actual_kind != obs.expected_kind {
            return Err(StepError::Assertion(format!(
                "snap target {:?} resolved as {:?} ('{}'), expected {:?} ('{}')",
                obs.target,
                actual_kind,
                actual_kind.badge(),
                obs.expected_kind,
                obs.expected_kind.badge()
            )));
        }
        let err = obs.result.point_xy.distance(obs.expected_point);
        if err > tol_mm {
            return Err(StepError::Assertion(format!(
                "snap target {:?} landed at {:?}, expected {:?} (err {err:.5} mm > tol {tol_mm})",
                obs.target, obs.result.point_xy, obs.expected_point
            )));
        }
    }
    Ok(())
}

fn then_single_sketch_snap_resolves(
    world: &mut BddWorld,
    target: SketchSnapTarget,
) -> Result<(), StepError> {
    let matching: Vec<SketchSnapObservation> = world
        .sketches
        .p45_m2
        .snap_observations
        .iter()
        .filter(|o| o.target == target)
        .cloned()
        .collect();
    verify_sketch_snap_observations(&matching, 1, 1e-4)
}

// ── Scenario 4: Interactive 2D sketch entity picking (`IP` + `GUI`; `CLI`/`MCP` -> N/A) ──────────

fn given_sketch_with_five_entities_for_picking(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_sketch_with_five_entities_for_picking")?;

    let offset_x = world.rng.f64_step("pick_offset_x_mm", 4.0, 10.0, 2.0);
    let offset_y = world.rng.f64_step("pick_offset_y_mm", 4.0, 10.0, 2.0);

    // 5 cleanly separated entities so every cursor query has a single unambiguous hit:
    let line_p0 = DVec2::new(offset_x, offset_y);
    let line_p1 = DVec2::new(offset_x + 20.0, offset_y);
    let line_query = DVec2::new(offset_x + 10.0, offset_y + 0.15);

    let arc_center = DVec2::new(offset_x + 40.0, offset_y);
    let arc_r = 10.0;
    let arc_start = DVec2::new(arc_center.x + arc_r, arc_center.y);
    let arc_end = DVec2::new(arc_center.x - arc_r, arc_center.y);
    let arc_query = DVec2::new(arc_center.x, arc_center.y + arc_r + 0.1);

    let circ_center = DVec2::new(offset_x + 80.0, offset_y + 10.0);
    let circ_r = 9.0;
    let circ_query = DVec2::new(circ_center.x + circ_r, circ_center.y + 0.1);

    let rect_center = DVec2::new(offset_x + 20.0, offset_y + 45.0);
    let rect_w = 24.0;
    let rect_h = 16.0;
    let rect_edge_query = DVec2::new(rect_center.x, rect_center.y + 0.5 * rect_h + 0.1);
    let rect_interior_query = rect_center;

    let text_spec = SketchTextSpec {
        content: "H".to_string(),
        font: SketchFontSource::Hershey {
            font: HersheyFontKind::SimplexSans,
        },
        cap_height: ParamLength::from_mm(12.0),
        x: ParamLength::from_mm(offset_x + 70.0),
        y: ParamLength::from_mm(offset_y + 40.0),
        h_align: TextHAlign::Left,
        v_align: TextVAlign::Baseline,
        ..SketchTextSpec::default()
    };
    let text_strokes = text_spec.evaluate_polylines(None);
    let text_query = text_strokes
        .first()
        .and_then(|p| p.segments.first())
        .map(|s| s.start())
        .ok_or_else(|| {
            StepError::Execution(
                "failed to sample stroke point for pickable text entity".to_string(),
            )
        })?;

    let mut sk = SketchLayer::new("sk_pick_1", "Entity Pick Sketch", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_pick_line".to_string(),
        name: "Pick Line".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Polyline {
            polyline: ArcPolyline2D {
                segments: vec![ArcSegment2D::Line {
                    start: line_p0,
                    end: line_p1,
                }],
                closed: false,
            },
            translate_x: ParamLength::from_mm(0.0),
            translate_y: ParamLength::from_mm(0.0),
            scale: 1.0,
            rotation_deg: 0.0,
        },
    });
    sk.entities.push(SketchEntityEntry {
        id: "ent_pick_arc".to_string(),
        name: "Pick Arc".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Polyline {
            polyline: ArcPolyline2D {
                segments: vec![ArcSegment2D::Arc {
                    start: arc_start,
                    end: arc_end,
                    center: arc_center,
                    radius: arc_r,
                    ccw: true,
                }],
                closed: false,
            },
            translate_x: ParamLength::from_mm(0.0),
            translate_y: ParamLength::from_mm(0.0),
            scale: 1.0,
            rotation_deg: 0.0,
        },
    });
    sk.entities.push(SketchEntityEntry {
        id: "ent_pick_circle".to_string(),
        name: "Pick Circle".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Circle {
            center_x: ParamLength::from_mm(circ_center.x),
            center_y: ParamLength::from_mm(circ_center.y),
            center_xy: None,
            diameter: ParamLength::from_mm(2.0 * circ_r),
        },
    });
    sk.entities.push(SketchEntityEntry {
        id: "ent_pick_rect".to_string(),
        name: "Pick Rectangle".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(rect_center.x),
            y: ParamLength::from_mm(rect_center.y),
            width: ParamLength::from_mm(rect_w),
            height: ParamLength::from_mm(rect_h),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.entities.push(SketchEntityEntry {
        id: "ent_pick_text".to_string(),
        name: "Pick Text".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Text(text_spec),
    });
    sk.rebuild_regions(None);

    let mut targets = BTreeMap::new();
    targets.insert(
        SketchPickEntityKind::Line,
        ("ent_pick_line".to_string(), line_query, None),
    );
    targets.insert(
        SketchPickEntityKind::Arc,
        ("ent_pick_arc".to_string(), arc_query, None),
    );
    targets.insert(
        SketchPickEntityKind::Circle,
        ("ent_pick_circle".to_string(), circ_query, Some(circ_center)),
    );
    targets.insert(
        SketchPickEntityKind::Rectangle,
        (
            "ent_pick_rect".to_string(),
            rect_edge_query,
            Some(rect_interior_query),
        ),
    );
    targets.insert(
        SketchPickEntityKind::Text,
        ("ent_pick_text".to_string(), text_query, None),
    );

    let st = &mut world.sketches.p45_m2;
    st.pick_sketch = Some(sk);
    st.pick_targets = targets;
    st.pick_observations.clear();
    Ok(())
}

fn when_pick_sketch_entity(
    world: &mut BddWorld,
    entity: SketchPickEntityKind,
) -> Result<(), StepError> {
    let sk = world
        .sketches
        .p45_m2
        .pick_sketch
        .clone()
        .ok_or_else(|| StepError::MissingState("pick_sketch".to_string()))?;
    let (expected_entity_id, edge_query, interior_query) = world
        .sketches
        .p45_m2
        .pick_targets
        .get(&entity)
        .cloned()
        .ok_or_else(|| StepError::MissingState(format!("pick target {entity:?}")))?;

    let hit = world
        .driver
        .pick_sketch_entity_2d(&sk, edge_query, 1.5, false)?;
    let region_hit = if let Some(int_xy) = interior_query {
        let prefer_regions = entity == SketchPickEntityKind::Rectangle;
        world
            .driver
            .pick_sketch_entity_2d(&sk, int_xy, 1.5, prefer_regions)?
    } else {
        None
    };
    world.mark_driver_exercised();

    world
        .sketches
        .p45_m2
        .pick_observations
        .push(SketchPickObservation {
            entity_kind: entity,
            expected_entity_id,
            hit,
            region_hit,
        });
    Ok(())
}

/// Verifies every recorded 2D sketch pick returned `SketchPickHit::Entity` for the exact targeted
/// entity ID (and `SketchPickHit::Region` when an interior region pick was performed).
pub fn verify_sketch_pick_observations(
    observations: &[SketchPickObservation],
    expected_count: usize,
) -> Result<(), StepError> {
    if observations.len() < expected_count {
        return Err(StepError::Assertion(format!(
            "expected at least {expected_count} 2D sketch pick observations, got {}",
            observations.len()
        )));
    }
    for obs in observations {
        match &obs.hit {
            Some(SketchPickHit::Entity {
                entity_id,
                distance_mm,
                ..
            }) if entity_id == &obs.expected_entity_id && *distance_mm <= 1.5 => {}
            other => {
                return Err(StepError::Assertion(format!(
                    "2D pick for {:?} expected Entity('{}'), got {other:?}",
                    obs.entity_kind, obs.expected_entity_id
                )));
            }
        }
        if matches!(
            obs.entity_kind,
            SketchPickEntityKind::Rectangle | SketchPickEntityKind::Circle
        ) && !matches!(obs.region_hit, Some(SketchPickHit::Region { area_mm2, .. }) if area_mm2 > 1.0)
        {
            return Err(StepError::Assertion(format!(
                "interior region pick on {:?} expected SketchPickHit::Region with area > 1, got {:?}",
                obs.entity_kind, obs.region_hit
            )));
        }
    }
    Ok(())
}

fn then_single_sketch_pick_identifies_exact_entity(
    world: &mut BddWorld,
    entity: SketchPickEntityKind,
) -> Result<(), StepError> {
    let matching: Vec<SketchPickObservation> = world
        .sketches
        .p45_m2
        .pick_observations
        .iter()
        .filter(|o| o.entity_kind == entity)
        .cloned()
        .collect();
    verify_sketch_pick_observations(&matching, 1)
}

// ── Scenario 5 & DXF/SVG invalid vector rejection (all 4 drivers) ────────────────────────────────

fn given_vector_error_fixture_on_disk(
    world: &mut BddWorld,
    fixture: VectorErrorFixture,
) -> Result<(), StepError> {
    let payload = match fixture {
        VectorErrorFixture::MalformedDxfFile => {
            b"NOT_A_VALID_GROUP_CODE\nCORRUPT_DXF_CONTENT\n".to_vec()
        }
        VectorErrorFixture::MalformedSvgFile => b"THIS IS DEFINITELY NOT AN SVG DOCUMENT".to_vec(),
        VectorErrorFixture::EmptyDxfFile => Vec::new(),
        VectorErrorFixture::MalformedSvgXml => {
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"><path d=\"M 0 0 L 10 10\" unclosed".to_vec()
        }
    };
    world.sketches.p45_m2.pending_vector_errors.clear();
    world.sketches.p45_m2.vector_error_results.clear();
    world
        .sketches
        .p45_m2
        .pending_vector_errors
        .insert(fixture, payload);
    Ok(())
}

fn when_attempt_import_invalid_vector_file(world: &mut BddWorld) -> Result<(), StepError> {
    let fixtures: Vec<(VectorErrorFixture, Vec<u8>)> = world
        .sketches
        .p45_m2
        .pending_vector_errors
        .iter()
        .map(|(&k, v)| (k, v.clone()))
        .collect();
    if fixtures.is_empty() {
        return Err(StepError::MissingState(
            "pending invalid vector fixture".to_string(),
        ));
    }
    for (fixture, payload) in fixtures {
        let err = match fixture {
            VectorErrorFixture::MalformedDxfFile | VectorErrorFixture::EmptyDxfFile => world
                .driver
                .import_dxf(&payload, VectorImportUnits::Millimeters, 0.05)?
                .err(),
            VectorErrorFixture::MalformedSvgFile | VectorErrorFixture::MalformedSvgXml => {
                world.driver.import_svg(&payload, 96.0)?.err()
            }
        };
        world.mark_driver_exercised();
        world
            .sketches
            .p45_m2
            .vector_error_results
            .insert(fixture, err);
    }
    Ok(())
}

/// Verifies `err` is `Some(non_empty)` matching the expected `VectorParseErrorKind`.
pub fn verify_vector_parse_error(
    error_kind: VectorParseErrorKind,
    fixture: VectorErrorFixture,
    err: Option<&str>,
) -> Result<(), StepError> {
    let expected_dxf = matches!(
        fixture,
        VectorErrorFixture::MalformedDxfFile | VectorErrorFixture::EmptyDxfFile
    );
    match error_kind {
        VectorParseErrorKind::DxfParseError if !expected_dxf => {
            return Err(StepError::Assertion(format!(
                "expected DXF parse error, but fixture {fixture:?} is not a DXF file"
            )));
        }
        VectorParseErrorKind::SvgParseError if expected_dxf => {
            return Err(StepError::Assertion(format!(
                "expected SVG parse error, but fixture {fixture:?} is not an SVG file"
            )));
        }
        _ => {}
    }
    verify_vector_error_fixture_rejected(fixture, err)
}

/// Verifies `err` is `Some(non_empty)` rejecting an empty/malformed DXF or SVG vector file.
pub fn verify_vector_error_fixture_rejected(
    fault: VectorErrorFixture,
    err: Option<&str>,
) -> Result<(), StepError> {
    let msg = err.ok_or_else(|| {
        StepError::Assertion(format!(
            "expected invalid vector fixture {fault:?} to be rejected, but import succeeded"
        ))
    })?;
    if msg.trim().is_empty() {
        return Err(StepError::Assertion(format!(
            "invalid vector fixture {fault:?} returned an empty error message"
        )));
    }
    Ok(())
}

fn then_attempt_import_fails_with_vector_parse_error(
    world: &mut BddWorld,
    error_kind: VectorParseErrorKind,
) -> Result<(), StepError> {
    let (&fixture, err_opt) = world
        .sketches
        .p45_m2
        .vector_error_results
        .iter()
        .next()
        .ok_or_else(|| StepError::MissingState("vector_error_results".to_string()))?;
    verify_vector_parse_error(error_kind, fixture, err_opt.as_deref())
}
