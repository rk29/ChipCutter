//! Phase 54 (`p54-m7`) Setup Resolved Readout & Layout Clearance Measurement bindings for
//! `behavior/setups/setup_layout_clearance_measurement.feature`.
//!
//! Every `When` and `Then` verifier routes exclusively through `world.query_with_driver` calling
//! `BddDriver::query_setup_inspection` and `BddDriver::query_setup_clearances` across all four
//! drivers (`InProcess`, `CLI`, `GUI`, `MCP`), logging exact observed metrics to `world.value_log`.

use std::collections::BTreeMap;

use chip_cam::{
    FixtureBody, FixtureKind, GrainDirectionRule, PartPatternSpec, PartSelector, SheetNestQuantity,
    SheetNestSpec, StockConfig,
};
use chip_math::ParamLength;
use chip_project::{
    CommandOutcome, FlipAxis, FlipJigConfig, FlipJigPinCount, ProjectCommand, ProjectDocument,
    ProjectSession, QueryContext,
};

use crate::{
    builders::world_context::add_contextual_setup,
    driver::p54_types::{SetupClearanceReport, SetupInspectionReport},
    registry::{StepError, StepRegistry},
    steps::{
        p54_quant_stats::{QuantCmp, assert_quant_between, assert_quant_metric},
        params::{SetupKind, StockPreset},
    },
    template::StepArgs,
    world::BddWorld,
};

/// Registers all Setup Resolved Readout & Layout Clearance Measurement steps on `reg`.
pub fn register(reg: &mut StepRegistry) {
    // Given preconditions
    reg.given_template(
        "a {kind:SetupKind} setup with relative box stock margins {mx:VarNum} mm in X and {my:VarNum} mm in Y",
        given_setup_with_relative_xy_margins,
    );
    reg.given_template(
        "a {kind:SetupKind} setup with nested sheet layout using {part_gap:VarNum} mm part spacing and {border_margin:VarNum} mm border margin",
        given_setup_with_nested_sheet_layout,
    );
    reg.given_template(
        "a {kind:SetupKind} setup with a polar part pattern of {count:VarInt} instances at radius {radius:VarNum} mm",
        given_setup_with_polar_part_pattern,
    );
    reg.given_template(
        "a {kind:SetupKind} setup with {stock:StockPreset} stock held in a vise on machinist parallels",
        given_setup_held_in_vise_on_parallels,
    );
    reg.given_template(
        "a {kind:SetupKind} setup with {stock:StockPreset} stock and a two-sided flip jig with dowel pins",
        given_setup_with_two_sided_flip_jig,
    );

    // When actions
    reg.when(
        "I inspect the resolved active setup",
        when_inspect_resolved_active_setup,
    );
    reg.when(
        "I measure setup layout clearances for the active setup",
        when_measure_setup_layout_clearances,
    );
    reg.when(
        "I submit an out-of-range setup index layout clearance query",
        when_submit_oob_layout_clearance_query,
    );

    // Then verifiers (Part A3 setup inspection + Tool B3 layout clearances)
    reg.then_template(
        "I expect that setup stock size X exceeds model size X by {delta:VarNum} mm within {tol:VarNum} mm",
        then_setup_stock_exceeds_model_x,
    );
    reg.then_template(
        "I expect that setup stock size Y exceeds model size Y by {delta:VarNum} mm within {tol:VarNum} mm",
        then_setup_stock_exceeds_model_y,
    );
    reg.then(
        "I expect that setup clearance height is > setup retract height",
        then_setup_clearance_gt_retract,
    );
    reg.then_template(
        "I expect that layout minimum part-to-part gap is >= {bound:VarNum} mm",
        then_layout_min_part_gap_ge,
    );
    reg.then_template(
        "I expect that layout minimum stock border margin is >= {bound:VarNum} mm",
        then_layout_min_stock_border_margin_ge,
    );
    reg.then_template(
        "I expect that layout placed instance count is {count:VarInt}",
        then_layout_placed_instance_count_eq,
    );
    reg.then_template(
        "I expect that layout polar angular spacing is between {low:VarNum} and {high:VarNum} degrees",
        then_layout_polar_angular_spacing_between,
    );
    reg.then_template(
        "I expect that layout vise jaw engagement height is > {bound:VarNum} mm",
        then_layout_vise_jaw_engagement_gt,
    );
    reg.then_template(
        "I expect that layout parallels open channel width is > {bound:VarNum} mm",
        then_layout_parallels_channel_width_gt,
    );
    reg.then_template(
        "I expect that layout minimum fixture-to-fixture gap is > {bound:VarNum} mm",
        then_layout_min_fixture_gap_gt,
    );
    reg.then_template(
        "I expect that layout flip-jig dowel symmetry error is <= {bound:VarNum} mm",
        then_layout_flip_jig_dowel_symmetry_le,
    );
    reg.then_template(
        "I expect that layout minimum dowel-to-part clearance is > {bound:VarNum} mm",
        then_layout_min_dowel_part_clearance_gt,
    );
    reg.then(
        "the layout clearance query is rejected with an out-of-range-setup-index error",
        then_layout_clearance_query_rejected_oob,
    );
}

// ── Shared Query Helpers ─────────────────────────────────────────────────────────────────────────

/// Executes `BddDriver::query_setup_inspection` and records the report on `world.p54`.
pub(crate) fn query_setup_inspection_ok(
    world: &mut BddWorld,
    setup_idx: usize,
) -> Result<SetupInspectionReport, StepError> {
    let rep = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, setup_idx))?
        .map_err(|e| {
            StepError::Assertion(format!(
                "query_setup_inspection({setup_idx}) returned error [{}]: {e}",
                e.error_code()
            ))
        })?;
    world.p54.last_setup_inspection = Some(rep.clone());
    Ok(rep)
}

/// Executes `BddDriver::query_setup_clearances` and records the report on `world.p54`.
pub(crate) fn query_setup_clearances_ok(
    world: &mut BddWorld,
    setup_idx: usize,
) -> Result<SetupClearanceReport, StepError> {
    let rep = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, setup_idx))?
        .map_err(|e| {
            StepError::Assertion(format!(
                "query_setup_clearances({setup_idx}) returned error [{}]: {e}",
                e.error_code()
            ))
        })?;
    world.p54.last_setup_clearances = Some(rep.clone());
    Ok(rep)
}

// ── Given Builders ───────────────────────────────────────────────────────────────────────────────

fn given_setup_with_relative_xy_margins(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let kind: SetupKind = args.param("kind")?;
    let mx = args.var_num("mx")?;
    let my = args.var_num("my")?;

    let setup_idx = add_contextual_setup(
        world,
        kind.to_context(),
        StockPreset::RectangularBox.to_context(),
        None,
    )?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    project.setups[setup_idx].stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(mx),
        side_neg_x: ParamLength::from_mm(mx),
        side_pos_y: ParamLength::from_mm(my),
        side_neg_y: ParamLength::from_mm(my),
        symmetric_xy: false,
        top_offset_z: ParamLength::from_mm(1.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        round_increment_mm: None,
        sheet_thickness_z: ParamLength::from_mm(0.0),
    };
    world.record_observation("setup.margin_x_mm", format!("{mx:.3}"));
    world.record_observation("setup.margin_y_mm", format!("{my:.3}"));
    Ok(())
}

fn given_setup_with_nested_sheet_layout(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let kind: SetupKind = args.param("kind")?;
    let part_gap = args.var_num("part_gap")?;
    let border_margin = args.var_num("border_margin")?;

    let setup_idx = add_contextual_setup(
        world,
        kind.to_context(),
        StockPreset::RectangularBox.to_context(),
        None,
    )?;
    let cad_doc = world
        .cad_doc
        .clone()
        .ok_or_else(|| StepError::MissingState("cad_doc".into()))?;
    let part_size = cad_doc.aabb_mm.size();
    let sheet_w = (2.0 * part_size.x + part_gap + 2.0 * border_margin + 20.0).ceil();
    let sheet_h = (2.0 * part_size.y + part_gap + 2.0 * border_margin + 20.0).ceil();

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let model_id = project
        .models
        .iter()
        .find(|m| m.role.is_part())
        .map(|m| m.id.clone())
        .ok_or_else(|| StepError::MissingState("primary part model_id".into()))?;

    let mut part_cads = BTreeMap::new();
    part_cads.insert(model_id.clone(), cad_doc);

    let spec = SheetNestSpec {
        sheet_width_mm: sheet_w,
        sheet_height_mm: sheet_h,
        border_margin_mm: border_margin,
        part_spacing_mm: part_gap,
        tool_diameter_mm: None,
        grain_rule: GrainDirectionRule::Locked0,
        allow_mirror: false,
        sync_stock: true,
        quantities: vec![SheetNestQuantity {
            part: PartSelector::whole_model(model_id),
            quantity: 4,
        }],
    };
    let mut session = ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
    let ctx = QueryContext::empty().with_cad_docs(&part_cads);
    let res = session.execute_with_context(
        ProjectCommand::NestSetupSheet {
            setup_idx,
            spec: Box::new(spec),
        },
        &ctx,
    );
    *project = session.into_document();
    let report =
        match res.map_err(|e| StepError::Execution(format!("NestSetupSheet failed: {e}")))? {
            CommandOutcome::SetupSheetNested { report, .. } => report,
            other => {
                return Err(StepError::Execution(format!(
                    "unexpected NestSetupSheet outcome: {other:?}"
                )));
            }
        };
    if report.placed_count < 2 {
        return Err(StepError::Execution(format!(
            "expected >= 2 nested instances, got {}",
            report.placed_count
        )));
    }
    world.record_observation(
        "nested_sheet.placed_count",
        format!("{}", report.placed_count),
    );
    world.record_observation("nested_sheet.part_gap_mm", format!("{part_gap:.3}"));
    world.record_observation(
        "nested_sheet.border_margin_mm",
        format!("{border_margin:.3}"),
    );
    Ok(())
}

fn given_setup_with_polar_part_pattern(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let kind: SetupKind = args.param("kind")?;
    let count = args.var_int("count")?;
    let radius = args.var_num("radius")?;
    if count < 2 {
        return Err(StepError::InvalidParameter(format!(
            "polar pattern instance_count must be >= 2, got {count}"
        )));
    }

    let setup_idx = add_contextual_setup(
        world,
        kind.to_context(),
        StockPreset::RectangularBox.to_context(),
        None,
    )?;
    let cad_doc = world
        .cad_doc
        .clone()
        .ok_or_else(|| StepError::MissingState("cad_doc".into()))?;

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let model_id = project
        .models
        .iter()
        .find(|m| m.role.is_part())
        .map(|m| m.id.clone())
        .ok_or_else(|| StepError::MissingState("primary part model_id".into()))?;

    let mut part_cads = BTreeMap::new();
    part_cads.insert(model_id.clone(), cad_doc);

    let spec = PartPatternSpec::Polar2D {
        pattern_id: "pat_p54_polar".to_string(),
        source: PartSelector::whole_model(model_id),
        count: count as u32,
        center_xy_mm: [0.0, 0.0],
        radius_mm: radius,
        start_angle_deg: 0.0,
        sweep_deg: 360.0,
        rotate_instances: true,
    };
    let mut session = ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
    let ctx = QueryContext::empty().with_cad_docs(&part_cads);
    let res = session.execute_with_context(
        ProjectCommand::ApplyPartPattern {
            setup_idx,
            specs: vec![spec],
            undo_label: None,
        },
        &ctx,
    );
    *project = session.into_document();
    let report = match res
        .map_err(|e| StepError::Execution(format!("ApplyPartPattern polar failed: {e}")))?
    {
        CommandOutcome::PartPatternApplied { mut reports, .. } => reports.remove(0),
        other => {
            return Err(StepError::Execution(format!(
                "unexpected ApplyPartPattern outcome: {other:?}"
            )));
        }
    };
    world.record_observation("polar_pattern.count", format!("{count}"));
    world.record_observation("polar_pattern.radius_mm", format!("{radius:.3}"));
    world.record_observation(
        "polar_pattern.derived_count",
        format!("{}", report.derived_count),
    );
    Ok(())
}

fn given_setup_held_in_vise_on_parallels(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let kind: SetupKind = args.param("kind")?;
    let stock: StockPreset = args.param("stock")?;

    let setup_idx = add_contextual_setup(world, kind.to_context(), stock.to_context(), None)?;

    let mut vise =
        FixtureBody::default_vise("fix_p54_vise_parallels", "Vise on Machinist Parallels");
    if let FixtureKind::ViseJaws {
        grip_depth,
        include_parallels,
        parallel_thickness,
        ..
    } = &mut vise.kind
    {
        *grip_depth = ParamLength::from_mm(6.0);
        *include_parallels = true;
        *parallel_thickness = ParamLength::from_mm(4.0);
    }
    vise.enabled = true;
    world.execute_project_command(ProjectCommand::AddFixture {
        setup_idx,
        fixture: Box::new(vise),
        register_fixture_model: None,
        undo_label: None,
    })?;
    world.record_observation("setup.fixture_preset", "vise-on-parallels");
    Ok(())
}

fn given_setup_with_two_sided_flip_jig(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let kind: SetupKind = args.param("kind")?;
    let stock: StockPreset = args.param("stock")?;

    let setup_idx = add_contextual_setup(world, kind.to_context(), stock.to_context(), None)?;
    let cad_doc = world
        .cad_doc
        .clone()
        .ok_or_else(|| StepError::MissingState("cad_doc".into()))?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;

    let cfg = FlipJigConfig {
        flip_axis: FlipAxis::XAxis,
        pin_diameter_mm: 6.0,
        pin_count: FlipJigPinCount::FourSymmetric,
        edge_margin_mm: 6.0,
        poka_yoke_offset_mm: 0.0,
        expand_stock_if_needed: true,
        include_spoilboard_setup: false,
        ..FlipJigConfig::default()
    };
    let mut session = ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
    let ctx = QueryContext::empty().with_primary_cad(&cad_doc);
    let res = session.execute_with_context(
        ProjectCommand::ApplyFlipJigWizard {
            setup_idx,
            config: Box::new(cfg),
        },
        &ctx,
    );
    *project = session.into_document();
    let setup2_idx =
        match res.map_err(|e| StepError::Execution(format!("ApplyFlipJigWizard failed: {e}")))? {
            CommandOutcome::FlipJigWizardApplied { flip_setup_idx, .. } => flip_setup_idx,
            other => {
                return Err(StepError::Execution(format!(
                    "unexpected ApplyFlipJigWizard outcome: {other:?}"
                )));
            }
        };
    world.set_active_setup(setup2_idx);
    world.record_observation("flip_jig.active_setup_idx", format!("{setup2_idx}"));
    Ok(())
}

// ── When Actions ─────────────────────────────────────────────────────────────────────────────────

fn when_inspect_resolved_active_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let rep = query_setup_inspection_ok(world, setup_idx)?;
    world.record_observation(
        "setup_inspect.stock_size_mm",
        format!(
            "[{:.3}, {:.3}, {:.3}]",
            rep.stock_size_mm[0], rep.stock_size_mm[1], rep.stock_size_mm[2]
        ),
    );
    world.record_observation(
        "setup_inspect.model_size_mm",
        format!(
            "[{:.3}, {:.3}, {:.3}]",
            rep.model_size_mm[0], rep.model_size_mm[1], rep.model_size_mm[2]
        ),
    );
    world.record_observation(
        "setup_inspect.clearance_vs_retract_z",
        format!(
            "clearance={:.3} mm, retract={:.3} mm",
            rep.clearance_z_wcs, rep.retract_z_wcs
        ),
    );
    Ok(())
}

fn when_measure_setup_layout_clearances(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let rep = query_setup_clearances_ok(world, setup_idx)?;
    world.record_observation(
        "layout_clearances.placed_instance_count",
        format!("{}", rep.placed_instance_count),
    );
    if let Some(gap) = rep.min_part_to_part_gap_mm {
        world.record_observation("layout_clearances.min_part_gap_mm", format!("{gap:.4}"));
    }
    world.record_observation(
        "layout_clearances.min_xy_stock_margin_mm",
        format!("{:.4}", rep.stock_border_margins.min_xy_margin_mm),
    );
    Ok(())
}

fn when_submit_oob_layout_clearance_query(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = world.query_with_driver(|drv, env| drv.query_setup_clearances(env, 99))?;
    match outcome {
        Ok(rep) => {
            world.p54.last_setup_clearances = Some(rep);
            world.p54.last_query_error = None;
        }
        Err(qerr) => {
            world.record_observation("layout_clearances.rejected_code", qerr.error_code());
            world.p54.last_query_error = Some(qerr);
        }
    }
    Ok(())
}

// ── Public Pure Verifiers (Negative-Tested) & Then Handlers ──────────────────────────────────────

/// Verifies `stock_size_mm[axis] - model_size_mm[axis]` equals `expected_delta` within `tol`.
pub fn verify_setup_stock_exceeds_model_axis(
    rep: &SetupInspectionReport,
    axis: usize,
    expected_delta: f64,
    tol: f64,
) -> Result<f64, StepError> {
    let axis_name = match axis {
        0 => "X",
        1 => "Y",
        2 => "Z",
        _ => "?",
    };
    let diff = rep.stock_size_mm[axis] - rep.model_size_mm[axis];
    if !diff.is_finite() || (diff - expected_delta).abs() > tol {
        return Err(StepError::Assertion(format!(
            "setup stock size {axis_name} ({:.4}) - model size {axis_name} ({:.4}) = {diff:.4} mm, expected {expected_delta:.4} ± {tol:.4} mm",
            rep.stock_size_mm[axis], rep.model_size_mm[axis]
        )));
    }
    Ok(diff)
}

/// Verifies `clearance_z_wcs > retract_z_wcs`.
pub fn verify_setup_clearance_gt_retract(rep: &SetupInspectionReport) -> Result<(), StepError> {
    if !rep.clearance_z_wcs.is_finite()
        || !rep.retract_z_wcs.is_finite()
        || rep.clearance_z_wcs <= rep.retract_z_wcs
    {
        return Err(StepError::Assertion(format!(
            "setup clearance Z ({:.4} mm) must be > retract Z ({:.4} mm)",
            rep.clearance_z_wcs, rep.retract_z_wcs
        )));
    }
    Ok(())
}

/// Verifies layout clearance report error rejection matches `"out-of-range-setup-index"`.
pub fn verify_layout_clearance_oob_error(
    err: Option<&chip_project::QueryError>,
) -> Result<&'static str, StepError> {
    let qerr = err.ok_or_else(|| {
        StepError::Assertion(
            "expected layout clearance query rejection `out-of-range-setup-index`, but query succeeded"
                .into(),
        )
    })?;
    let code = qerr.error_code();
    if code != "out-of-range-setup-index" {
        return Err(StepError::Assertion(format!(
            "expected error code `out-of-range-setup-index`, got `{code}` ({qerr})"
        )));
    }
    Ok(code)
}

fn require_last_setup_inspection(world: &mut BddWorld) -> Result<SetupInspectionReport, StepError> {
    if let Some(rep) = world.p54.last_setup_inspection.clone() {
        return Ok(rep);
    }
    query_setup_inspection_ok(world, world.active_setup_idx)
}

fn require_last_setup_clearances(world: &mut BddWorld) -> Result<SetupClearanceReport, StepError> {
    if let Some(rep) = world.p54.last_setup_clearances.clone() {
        return Ok(rep);
    }
    query_setup_clearances_ok(world, world.active_setup_idx)
}

fn then_setup_stock_exceeds_model_x(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let delta = args.var_num("delta")?;
    let tol = args.var_num("tol")?;
    let rep = require_last_setup_inspection(world)?;
    let observed = verify_setup_stock_exceeds_model_axis(&rep, 0, delta, tol)?;
    world.record_observation(
        "setup.stock_minus_model_x_mm",
        format!("{observed:.4} (expected {delta:.4} ± {tol:.4})"),
    );
    Ok(())
}

fn then_setup_stock_exceeds_model_y(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let delta = args.var_num("delta")?;
    let tol = args.var_num("tol")?;
    let rep = require_last_setup_inspection(world)?;
    let observed = verify_setup_stock_exceeds_model_axis(&rep, 1, delta, tol)?;
    world.record_observation(
        "setup.stock_minus_model_y_mm",
        format!("{observed:.4} (expected {delta:.4} ± {tol:.4})"),
    );
    Ok(())
}

fn then_setup_clearance_gt_retract(world: &mut BddWorld) -> Result<(), StepError> {
    let rep = require_last_setup_inspection(world)?;
    verify_setup_clearance_gt_retract(&rep)?;
    assert_quant_metric(
        world,
        "setup.clearance_z_wcs",
        rep.clearance_z_wcs,
        QuantCmp::Gt,
        rep.retract_z_wcs,
        "mm",
    )
}

fn then_layout_min_part_gap_ge(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let rep = require_last_setup_clearances(world)?;
    let gap = rep.min_part_to_part_gap_mm.ok_or_else(|| {
        StepError::Assertion("SetupClearanceReport missing min_part_to_part_gap_mm".into())
    })?;
    assert_quant_metric(
        world,
        "layout.min_part_to_part_gap_mm",
        gap,
        QuantCmp::Ge,
        bound,
        "mm",
    )
}

fn then_layout_min_stock_border_margin_ge(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let rep = require_last_setup_clearances(world)?;
    assert_quant_metric(
        world,
        "layout.min_stock_border_margin_mm",
        rep.stock_border_margins.min_xy_margin_mm,
        QuantCmp::Ge,
        bound,
        "mm",
    )
}

fn then_layout_placed_instance_count_eq(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected = args.var_int("count")? as usize;
    let rep = require_last_setup_clearances(world)?;
    world.record_observation(
        "layout.placed_instance_count",
        format!("{} (expected {expected})", rep.placed_instance_count),
    );
    if rep.placed_instance_count != expected {
        return Err(StepError::Assertion(format!(
            "layout placed_instance_count = {}, expected {expected}",
            rep.placed_instance_count
        )));
    }
    Ok(())
}

fn then_layout_polar_angular_spacing_between(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let low = args.var_num("low")?;
    let high = args.var_num("high")?;
    let rep = require_last_setup_clearances(world)?;
    let spacing = rep.polar_angular_spacing_deg.ok_or_else(|| {
        StepError::Assertion("SetupClearanceReport missing polar_angular_spacing_deg".into())
    })?;
    assert_quant_between(
        world,
        "layout.polar_angular_spacing_deg",
        spacing,
        low,
        high,
        "deg",
    )
}

fn then_layout_vise_jaw_engagement_gt(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let rep = require_last_setup_clearances(world)?;
    let vise = rep.vise_readouts.first().ok_or_else(|| {
        StepError::Assertion("SetupClearanceReport contains no vise_readouts".into())
    })?;
    assert_quant_metric(
        world,
        "layout.vise_jaw_engagement_height_mm",
        vise.jaw_engagement_height_mm,
        QuantCmp::Gt,
        bound,
        "mm",
    )
}

fn then_layout_parallels_channel_width_gt(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let rep = require_last_setup_clearances(world)?;
    let par = rep.parallels_readouts.first().ok_or_else(|| {
        StepError::Assertion("SetupClearanceReport contains no parallels_readouts".into())
    })?;
    assert_quant_metric(
        world,
        "layout.parallels_open_channel_width_mm",
        par.clear_channel_width_mm,
        QuantCmp::Gt,
        bound,
        "mm",
    )
}

fn then_layout_min_fixture_gap_gt(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let rep = require_last_setup_clearances(world)?;
    let gap = rep.min_fixture_to_fixture_gap_mm.ok_or_else(|| {
        StepError::Assertion("SetupClearanceReport missing min_fixture_to_fixture_gap_mm".into())
    })?;
    assert_quant_metric(
        world,
        "layout.min_fixture_to_fixture_gap_mm",
        gap,
        QuantCmp::Gt,
        bound,
        "mm",
    )
}

fn then_layout_flip_jig_dowel_symmetry_le(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let rep = require_last_setup_clearances(world)?;
    let fj = rep.flip_jig_dowel_readouts.first().ok_or_else(|| {
        StepError::Assertion("SetupClearanceReport contains no flip_jig_dowel_readouts".into())
    })?;
    assert_quant_metric(
        world,
        "layout.flip_jig_dowel_symmetry_error_mm",
        fj.symmetry_error_mm,
        QuantCmp::Le,
        bound,
        "mm",
    )
}

fn then_layout_min_dowel_part_clearance_gt(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let rep = require_last_setup_clearances(world)?;
    let fj = rep.flip_jig_dowel_readouts.first().ok_or_else(|| {
        StepError::Assertion("SetupClearanceReport contains no flip_jig_dowel_readouts".into())
    })?;
    assert_quant_metric(
        world,
        "layout.min_dowel_to_part_clearance_mm",
        fj.min_dowel_to_part_clearance_mm,
        QuantCmp::Gt,
        bound,
        "mm",
    )
}

fn then_layout_clearance_query_rejected_oob(world: &mut BddWorld) -> Result<(), StepError> {
    let code = verify_layout_clearance_oob_error(world.p54.last_query_error.as_ref())?;
    world.record_observation("layout_clearances.error_code", code);
    Ok(())
}

#[cfg(test)]
mod tests {
    use chip_cam::WorkOffsetSlot;
    use chip_project::QueryError;

    use super::*;

    fn sample_setup_inspection() -> SetupInspectionReport {
        SetupInspectionReport {
            setup_idx: 0,
            setup_id: "setup_1".into(),
            setup_name: "Setup 1".into(),
            wcs_slot: WorkOffsetSlot::G54,
            post_profile: "grbl".into(),
            wcs_origin_world_mm: [0.0; 3],
            wcs_x_axis: [1.0, 0.0, 0.0],
            wcs_y_axis: [0.0, 1.0, 0.0],
            wcs_z_axis: [0.0, 0.0, 1.0],
            model_aabb_min_wcs: [-20.0, -15.0, -10.0],
            model_aabb_max_wcs: [20.0, 15.0, 0.0],
            model_size_mm: [40.0, 30.0, 10.0],
            stock_kind: "box".into(),
            stock_aabb_min_wcs: [-24.0, -20.0, -10.0],
            stock_aabb_max_wcs: [24.0, 20.0, 1.0],
            stock_size_mm: [48.0, 40.0, 11.0],
            stock_cylinder_radius_mm: None,
            stock_cylinder_length_mm: None,
            clearance_z_wcs: 15.0,
            retract_z_wcs: 5.0,
            rotary: None,
            probed_pin_datum: None,
            fixture_plate_wcs_shift_xy_mm: None,
            placement_count: 1,
            enabled_fixture_count: 0,
            operation_count: 0,
            fixtures: Vec::new(),
        }
    }

    #[test]
    fn negative_setup_inspection_verifiers_reject_wrong_margins_and_inverted_heights() {
        let mut rep = sample_setup_inspection();
        assert!(verify_setup_stock_exceeds_model_axis(&rep, 0, 8.0, 0.05).is_ok());
        assert!(verify_setup_stock_exceeds_model_axis(&rep, 0, 10.0, 0.05).is_err());
        assert!(verify_setup_stock_exceeds_model_axis(&rep, 1, 10.0, 0.05).is_ok());
        assert!(verify_setup_stock_exceeds_model_axis(&rep, 1, 6.0, 0.05).is_err());

        assert!(verify_setup_clearance_gt_retract(&rep).is_ok());
        rep.clearance_z_wcs = rep.retract_z_wcs;
        assert!(verify_setup_clearance_gt_retract(&rep).is_err());
        rep.clearance_z_wcs = rep.retract_z_wcs - 2.0;
        assert!(verify_setup_clearance_gt_retract(&rep).is_err());
    }

    #[test]
    fn negative_oob_error_verifier_rejects_none_and_wrong_code() {
        assert!(verify_layout_clearance_oob_error(None).is_err());
        let wrong = QueryError::SketchNotFound {
            sketch_id: "sk1".into(),
        };
        assert!(verify_layout_clearance_oob_error(Some(&wrong)).is_err());
        let right = QueryError::SetupOutOfRange {
            setup_idx: 99,
            setup_count: 1,
        };
        assert_eq!(
            verify_layout_clearance_oob_error(Some(&right)).unwrap_or(""),
            "out-of-range-setup-index"
        );
    }

    #[test]
    fn negative_m7_layout_clearance_report_verifiers_reject_defective_reports() {
        use chip_cam::{
            Operation, OperationKind, ToolpathBuilder, ToolpathInspectContext, inspect_toolpath,
        };
        use chip_math::DisplayUnit;
        use chip_project::StockBorderMargins;

        let op = Operation::new("op_t", "Test", OperationKind::Contour2D);
        let empty_tp = ToolpathBuilder::new("op_t").finish();
        let empty_rep = inspect_toolpath(&ToolpathInspectContext {
            op: &op,
            toolpath: &empty_tp,
            resolved_setup: None,
            tool: None,
            doc: None,
            sketches: &[],
            shared_avoid_regions: &[],
            fixtures: &[],
            display_unit: DisplayUnit::Millimeter,
            include_clearances: false,
        });
        let empty_clr = SetupClearanceReport {
            setup_idx: 0,
            setup_id: "setup_1".into(),
            setup_name: "Setup 1".into(),
            placed_instance_count: 0,
            instances: Vec::new(),
            part_pair_gaps: Vec::new(),
            min_part_to_part_gap_mm: None,
            polar_angular_spacing_deg: None,
            stock_border_margins: StockBorderMargins {
                min_x_mm: 0.0,
                max_x_mm: 0.0,
                min_y_mm: 0.0,
                max_y_mm: 0.0,
                min_z_mm: 0.0,
                max_z_mm: 0.0,
                min_xy_margin_mm: 0.0,
            },
            min_fixture_to_fixture_gap_mm: None,
            min_stock_to_fixture_gap_mm: None,
            vise_readouts: Vec::new(),
            parallels_readouts: Vec::new(),
            vblock_readouts: Vec::new(),
            clamp_readouts: Vec::new(),
            block123_readouts: Vec::new(),
            flip_jig_dowel_readouts: Vec::new(),
        };
        assert!(
            crate::steps::cad::multi_body_step::verify_multibody_selectable_entries_report(
                &empty_clr, 2
            )
            .is_err()
        );
        assert!(
            crate::steps::setups::p47_nesting_patterns::verify_toolpath_reports_cover_instances(
                std::slice::from_ref(&empty_rep),
                &empty_clr,
                "TestArray"
            )
            .is_err()
        );
        assert!(
            crate::steps::setups::p47_nesting_patterns::verify_contour_lifts_over_shared_bridges_report(
                &empty_rep
            )
            .is_err()
        );
    }
}
