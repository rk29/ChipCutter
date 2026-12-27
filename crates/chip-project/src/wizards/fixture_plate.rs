//! Vise-to-Fixture-Plate Dowel Flip Workflow Wizard (`chip-project`, Milestone 108).
//!
//! Automates rough-stock multi-setup machining on modular fixture plates (SMW metric/imperial/micro
//! and custom grids):
//! 1. **Setup 0 (Optional Vise Dowel Prep):** Pre-bores precision dowel registration holes at exact
//!    `N × grid_pitch` coordinates in a machinist vise with parallels.
//! 2. **Setup 1 (Fixture Plate Top-Side):** Drops the billet onto grid-snapped reamed dowel pins
//!    and auto-placed low-profile bolt-down clamps on valid threaded holes, anchors WCS to Pin 1
//!    (`WcsOriginMode::FixtureDatumPin`) or retains part/stock WCS with Pin 1 datum callouts, links
//!    a shared fixture-plate avoid region, and generates optional localized facing + tabbed perimeter
//!    contouring.
//! 3. **Setup 2 (180°-Flipped Bottom-Side):** Flips the part `180°` around `flip_axis` with
//!    mathematically flip-invariant pin registration (`hole_kind_at(pattern, mirror(coord))` ∈
//!    `{ReamedDowel, CombinedThreadedAndDowel}`), mirrored threaded-hole clamps, Tri-Dexel stock
//!    carryover, and optional bottom-side hat-removal facing.

use chip_cad::CadDocument;
use chip_cam::{
    BoxAnchor27, CamError, ContourCompensation, FixtureBody, FixtureGridPattern,
    FixturePlatePreset, GeometrySelectionItem, GridCoord, HeightReference, HeightSpec,
    HoldingTabsConfig, MachiningBoundaryMode, Operation, OperationKind, PinWcsZDatum, Setup,
    SharedAvoidRegion, StockConfig, StrategyParams, TabPlacementMode, TabProfileKind,
    ToolContainmentMode, WcsConfig, WcsOriginMode, WorkOffsetSlot, grid_coord_to_xy_mm,
};
use chip_math::{Aabb2, DVec2, DisplayUnit, ParamLength};
use chip_sketch::SketchLayer;
use chip_tools::{CutterGeometry, Tool, ToolId};
use serde::{Deserialize, Serialize};

use super::{
    FlipAxis, FlipJigPinCount,
    fixture_plate_builders::{
        build_facing_window_sketch, build_fixture_plate_body, build_perimeter_sketch,
        build_plate_clamps, build_plate_pins, build_setup2_flipped, build_vise_prep_and_pin_sketch,
        clean_zero, verify_plate_has_no_slot_issues,
    },
    fixture_plate_grid::{
        PlacedClampCandidate, PlateSpec, clamp_dimensions_for_plate, compute_facing_window_raw,
        compute_stock_coverage_raw, place_plate_clamps, search_flip_invariant_pin_layouts,
    },
    region_set_aabb,
    silhouette::extract_part_silhouette_2d,
    validate_non_negative_wiz, validate_positive_wiz,
};

pub use super::fixture_plate_grid::{is_valid_dowel_hole, mirror_grid_coord};

const WIZARD_NAME: &str = "Fixture-Plate Dowel Flip Wizard";
const MIN_BORE_CLEARANCE_ABOVE_PROTRUSION_MM: f64 = 0.5;

/// Configuration for [`build_fixture_plate_workflow`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FixturePlateWorkflowConfig {
    /// Modular fixture plate catalog preset (`SmwMetric20mm`, `SmwImperialHalfInch`,
    /// `SmwImperialOneInch`, `SmwMicro10mm`, or `Custom`).
    pub plate_preset: FixturePlatePreset,
    /// Optional override for grid hole pitch (`mm`); defaults to `plate_preset.default_pitch_mm()`.
    pub grid_pitch_mm: Option<f64>,
    /// Optional override for grid hole layout pattern; defaults to `AlternatingCheckerboard`.
    pub hole_pattern: Option<FixtureGridPattern>,
    /// Optional override for plate X width (`mm`).
    pub plate_width_x_mm: Option<f64>,
    /// Optional override for plate Y depth (`mm`).
    pub plate_depth_y_mm: Option<f64>,
    /// Optional override for plate slab thickness (`mm`).
    pub plate_thickness_mm: Option<f64>,
    /// Flip axis around which the workpiece is rotated `180°` between Setup 1 and Setup 2.
    pub flip_axis: FlipAxis,
    /// 2-pin on flip centerline or 4-pin mirrored symmetric rectangle.
    pub pin_count: FlipJigPinCount,
    /// Nominal locating dowel pin diameter (`mm`).
    pub pin_diameter_mm: f64,
    /// Slip/press clearance added to pre-bored pin hole diameter (`mm`, default `0.02`).
    pub pin_fit_clearance_mm: f64,
    /// Pin protrusion height above fixture plate top (`mm`).
    pub pin_protrusion_mm: f64,
    /// Dowel hole bore depth into stock (`mm`, must be `>= pin_protrusion_mm + 0.5`).
    pub pin_bore_depth_mm: f64,
    /// Minimum radial clearance (`mm`) between dowel pin outer rim and part 2D silhouette.
    pub pin_clearance_from_part_mm: f64,
    /// Number of low-profile bolt-down clamps to auto-place (`0`, `2`, or `4`).
    pub clamp_count: u8,
    /// Generate Setup 0 (Vise Dowel-Prep) for rough / bandsaw-cut stock.
    pub include_vise_prep_setup: bool,
    /// Anchor Setup 1 & Setup 2 WCS directly to Pin 1 (`WcsOriginMode::FixtureDatumPin`);
    /// when `false`, preserves stock/part WCS and marks Pin 1 `is_reference_datum = true`.
    pub anchor_wcs_to_reference_pin: bool,
    /// Z zero plane when `anchor_wcs_to_reference_pin` is `true`.
    pub z_datum: PinWcsZDatum,
    /// Emit opt-in G-code probing macro block for Pin 1 on Setup 1 & Setup 2.
    pub emit_probe_datum_macro: bool,
    /// Emit a Setup 1 localized `Facing` op bounded by a window clear of pins & clamps.
    pub include_localized_facing: bool,
    /// Emit a Setup 1 perimeter `Contour2D` op with `HoldingTabsConfig` enabled.
    pub include_perimeter_tabs: bool,
    /// Emit a Setup 2 bottom-side hat-removal `Facing` op when bottom stock allowance exists.
    pub include_setup2_hat_facing: bool,
    /// Number of perimeter holding tabs when `include_perimeter_tabs` is `true`.
    pub tab_count: usize,
    /// Width of each holding tab (`mm`).
    pub tab_width_mm: f64,
    /// Height of each holding tab (`mm`).
    pub tab_height_mm: f64,
    /// Optional explicit drill / boring endmill ID for Setup 0 dowel holes.
    pub pin_tool_id: Option<ToolId>,
    /// Optional diameter (`mm`) of `pin_tool_id` for Drill vs. HelicalBore selection.
    pub pin_tool_diameter_mm: Option<f64>,
    /// Optional explicit flat endmill ID for localized facing & perimeter contouring.
    pub milling_tool_id: Option<ToolId>,
    /// Optional diameter (`mm`) of `milling_tool_id` for clearance calculations.
    pub milling_tool_diameter_mm: Option<f64>,
    /// Optional explicit Setup ID for Setup 0 (defaults to `"setup_0_vise_dowel_prep"`).
    pub vise_prep_setup_id: Option<String>,
    /// Controller work offset for Setup 0 (defaults to `G54`).
    pub vise_prep_wcs_slot: WorkOffsetSlot,
    /// Optional explicit Setup ID for Setup 2 (defaults to `"setup_2_plate_flip"`).
    pub setup2_id: Option<String>,
    /// Controller work offset for Setup 2 (defaults to `G55`).
    pub setup2_wcs_slot: WorkOffsetSlot,
}

impl Default for FixturePlateWorkflowConfig {
    fn default() -> Self {
        Self::for_preset(FixturePlatePreset::SmwMetric20mm)
    }
}

impl FixturePlateWorkflowConfig {
    /// Builds sensible rough-stock defaults tailored to `preset` (matching its reamed dowel
    /// diameter and proportional pin protrusion / bore depth).
    pub fn for_preset(preset: FixturePlatePreset) -> Self {
        let (_threaded_dia, dowel_dia) = preset.default_hole_diameters_mm();
        let is_micro = matches!(preset, FixturePlatePreset::SmwMicro10mm);
        let pin_protrusion_mm = if is_micro { 4.0 } else { 6.0 };
        let pin_bore_depth_mm = if is_micro { 5.5 } else { 8.0 };
        let pin_clearance_from_part_mm = if is_micro { 4.0 } else { 6.0 };
        Self {
            plate_preset: preset,
            grid_pitch_mm: None,
            hole_pattern: Some(preset.default_pattern()),
            plate_width_x_mm: None,
            plate_depth_y_mm: None,
            plate_thickness_mm: None,
            flip_axis: FlipAxis::XAxis,
            pin_count: FlipJigPinCount::TwoOnAxis,
            pin_diameter_mm: dowel_dia,
            pin_fit_clearance_mm: 0.02,
            pin_protrusion_mm,
            pin_bore_depth_mm,
            pin_clearance_from_part_mm,
            clamp_count: 2,
            include_vise_prep_setup: true,
            anchor_wcs_to_reference_pin: true,
            z_datum: PinWcsZDatum::PlateTop,
            emit_probe_datum_macro: false,
            include_localized_facing: true,
            include_perimeter_tabs: true,
            include_setup2_hat_facing: true,
            tab_count: 4,
            tab_width_mm: 6.0,
            tab_height_mm: 2.0,
            pin_tool_id: None,
            pin_tool_diameter_mm: None,
            milling_tool_id: None,
            milling_tool_diameter_mm: None,
            vise_prep_setup_id: None,
            vise_prep_wcs_slot: WorkOffsetSlot::G54,
            setup2_id: None,
            setup2_wcs_slot: WorkOffsetSlot::G55,
        }
    }
}

/// Concrete ready-to-apply multi-setup plan emitted by [`build_fixture_plate_workflow`].
#[derive(Debug, Clone)]
pub struct FixturePlateWorkflowPlan {
    pub flip_axis: FlipAxis,
    pub grid_pitch_mm: f64,
    pub hole_pattern: FixtureGridPattern,
    pub pin_hole_diameter_mm: f64,
    /// Setup 1 dowel pin grid coordinates (exact `ReamedDowel` or `CombinedThreadedAndDowel`).
    pub pin_grid_coords: Vec<GridCoord>,
    /// Setup 2 mirrored dowel pin grid coordinates after `180°` flip around `flip_axis`.
    pub setup2_pin_grid_coords: Vec<GridCoord>,
    /// Exact `N × grid_pitch_mm` dowel pin spacing along the flip axis.
    pub pin_spacing_mm: f64,
    /// Setup 1 bolt-down clamp grid coordinates (exact `Threaded` or `CombinedThreadedAndDowel`).
    pub clamp_grid_coords: Vec<GridCoord>,
    /// Setup 2 mirrored bolt-down clamp grid coordinates.
    pub setup2_clamp_grid_coords: Vec<GridCoord>,
    /// Minimum clear distance (`mm`) from any pin outer rim to the target part 2D silhouette.
    pub min_pin_part_clearance_mm: f64,
    /// Minimum clear distance (`mm`) from any clamp strap / bolt to the target part 2D silhouette.
    pub min_clamp_part_clearance_mm: f64,
    /// World-space 3D alignment residual (`mm`) between Setup 1 and `180°`-flipped Setup 2 pins (`< 1e-9 mm`).
    pub max_flip_alignment_error_mm: f64,
    /// Updated `StockConfig` when rough stock had to expand to enclose pins + wall rim.
    pub expanded_stock: Option<StockConfig>,
    /// `"Fixture-Plate Dowel Pin Holes"` sketch with circles at exact `N × grid_pitch` spacing.
    pub pin_sketch: SketchLayer,
    /// Optional localized Setup 1 facing window sketch clearing all pins and clamps.
    pub facing_window_sketch: Option<SketchLayer>,
    /// Optional Setup 1 part perimeter silhouette sketch for tabbed `Contour2D` profiling.
    pub perimeter_sketch: Option<SketchLayer>,
    /// Optional **Setup 0** (Vise Dowel Prep) holding rough stock in `ViseJaws` with parallels.
    pub vise_prep_setup: Option<Setup>,
    /// Modular `FixtureKind::FixturePlate` body attached to Setup 1 (Pin 1 = reference datum).
    pub setup1_plate_fixture: FixtureBody,
    /// WCS override applied to Setup 1 (probed Pin 1 datum or preserved WCS).
    pub setup1_wcs_override: WcsConfig,
    /// Whether `emit_probe_datum_macro` should be enabled on Setup 1.
    pub setup1_emit_probe_datum_macro: bool,
    /// Project-level [`SharedAvoidRegion`] referencing `setup1_plate_fixture`.
    pub setup1_shared_avoid: SharedAvoidRegion,
    /// Setup 1 operations generated by the wizard (localized `Facing` and/or tabbed `Contour2D`).
    pub setup1_extra_ops: Vec<Operation>,
    /// **Setup 2** (`180°` flipped) with stock carryover, mirrored plate/pins/clamps, and optional hat facing.
    pub setup2_flip_setup: Setup,
    /// Non-fatal setup/tooling warnings (e.g., missing compatible pin tool or zero bottom hat).
    pub warnings: Vec<String>,
}

/// Summary returned by [`crate::apply_fixture_plate_workflow_plan`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixturePlateApplyReport {
    pub vise_prep_setup_idx: Option<usize>,
    pub setup1_idx: usize,
    pub setup2_idx: usize,
    pub pin_sketch_id: String,
    pub facing_window_sketch_id: Option<String>,
    pub perimeter_sketch_id: Option<String>,
    pub shared_avoid_id: String,
    pub setup1_plate_fixture_id: String,
    pub setup1_extra_op_ids: Vec<String>,
    pub warnings: Vec<String>,
}

/// Builds a complete **Vise-to-Fixture-Plate Dowel Flip** multi-setup plan from `doc`, `setup1`,
/// existing `sketches`, available `tools`, and `config`.
pub fn build_fixture_plate_workflow(
    doc: &CadDocument,
    setup1: &Setup,
    sketches: &[SketchLayer],
    tools: &[Tool],
    display_unit: DisplayUnit,
    config: &FixturePlateWorkflowConfig,
) -> Result<FixturePlateWorkflowPlan, CamError> {
    let plate = resolve_and_validate_config(config)?;
    let pin_hole_dia_mm = config.pin_diameter_mm + config.pin_fit_clearance_mm;
    let pin_r = 0.5 * pin_hole_dia_mm;
    let clamp_dims = clamp_dimensions_for_plate(&plate);

    let mut warnings = Vec::new();
    let (pin_tool_id, pin_tool_dia_mm) =
        resolve_pin_tool(tools, pin_hole_dia_mm, config, &mut warnings);
    let (milling_tool_id, milling_tool_dia_mm) = resolve_milling_tool(tools, config, &mut warnings);
    let milling_tool_r = 0.5 * milling_tool_dia_mm.unwrap_or(6.0).max(1.0);

    // 1. Resolve Setup 1 initially and extract exact 2D part silhouette
    let resolved1_raw = setup1.resolve_with_sketches(doc, sketches, display_unit)?;
    let part_sil_raw = extract_part_silhouette_2d(doc, setup1, &resolved1_raw, None)?;
    let part_aabb_raw = region_set_aabb(&part_sil_raw).unwrap_or_else(|| Aabb2 {
        min: DVec2::new(
            resolved1_raw.model_aabb_wcs.min.x,
            resolved1_raw.model_aabb_wcs.min.y,
        ),
        max: DVec2::new(
            resolved1_raw.model_aabb_wcs.max.x,
            resolved1_raw.model_aabb_wcs.max.y,
        ),
    });
    let stock1_aabb_raw = resolved1_raw.stock.aabb_wcs();

    // Plate grid (0, 0) aligns to `model_aabb.center().xy` (and symmetric stock center) so
    // `180°` flip around `flip_axis` maps `(col, row)` onto `mirror_grid_coord((col, row))` with
    // zero drift!
    let center_ref = DVec2::new(
        resolved1_raw.model_aabb_wcs.center().x,
        resolved1_raw.model_aabb_wcs.center().y,
    );
    let pin_wall_margin = pin_r + if plate.pitch_mm <= 12.0 { 4.5 } else { 6.0 };
    let clamp_part_clearance = if plate.pitch_mm <= 12.0 {
        (milling_tool_r + 1.5).max(3.0)
    } else {
        (milling_tool_r + 3.0).max(5.5)
    };

    // 2. Search flip-invariant dowel pin layouts & jointly verify clamp placement fits on plate
    let pin_candidates = search_flip_invariant_pin_layouts(
        &plate,
        &part_sil_raw,
        center_ref,
        pin_r + config.pin_clearance_from_part_mm,
        config.flip_axis,
        config.pin_count,
    );
    if pin_candidates.is_empty() {
        return Err(CamError::InvalidFixture {
            fixture_name: WIZARD_NAME.to_string(),
            reason: format!(
                "{} ({:.1} × {:.1} mm, pitch {:.2} mm) is too small to place {} flip-invariant {:?} dowel pins with {:.1} mm clearance outside the {:.1} × {:.1} mm part silhouette",
                plate.preset.short_name(),
                plate.width_x_mm,
                plate.depth_y_mm,
                plate.pitch_mm,
                config.pin_count.count(),
                config.flip_axis,
                config.pin_clearance_from_part_mm,
                part_aabb_raw.size().x,
                part_aabb_raw.size().y,
            ),
        });
    }

    struct GridSolution {
        pin_grid_coords: Vec<GridCoord>,
        pin_spacing_mm: f64,
        placed_clamps: Vec<PlacedClampCandidate>,
        eff_stock_aabb_raw: Aabb2,
        expanded_stock: Option<StockConfig>,
    }

    let mut chosen_solution: Option<GridSolution> = None;

    for (pin_coords, pin_spacing_mm) in pin_candidates {
        let (expanded_stock_opt, eff_stock_aabb_raw) = compute_stock_coverage_raw(
            &setup1.stock,
            &resolved1_raw.model_aabb_wcs,
            &stock1_aabb_raw,
            center_ref,
            &pin_coords,
            plate.pitch_mm,
            plate.pattern,
            pin_wall_margin,
        );

        if let Some(clamps) = place_plate_clamps(
            &plate,
            &clamp_dims,
            &part_sil_raw,
            center_ref,
            eff_stock_aabb_raw,
            &pin_coords,
            pin_r + 1.5,
            clamp_part_clearance,
            config.flip_axis,
            config.clamp_count,
        ) {
            chosen_solution = Some(GridSolution {
                pin_grid_coords: pin_coords,
                pin_spacing_mm,
                placed_clamps: clamps,
                eff_stock_aabb_raw,
                expanded_stock: expanded_stock_opt,
            });
            break;
        }
    }

    let Some(GridSolution {
        pin_grid_coords,
        pin_spacing_mm,
        placed_clamps,
        eff_stock_aabb_raw,
        expanded_stock,
    }) = chosen_solution
    else {
        return Err(CamError::InvalidFixture {
            fixture_name: WIZARD_NAME.to_string(),
            reason: format!(
                "{} ({:.1} × {:.1} mm) cannot fit {} non-colliding bolt-down clamps on valid threaded holes clear of the part silhouette and dowel pins",
                plate.preset.short_name(),
                plate.width_x_mm,
                plate.depth_y_mm,
                config.clamp_count,
            ),
        });
    };

    let min_pin_part_clearance_mm = pin_grid_coords
        .iter()
        .map(|&coord| {
            let pt = grid_coord_to_xy_mm(center_ref, plate.pitch_mm, plate.pattern, coord);
            part_sil_raw.min_distance_to_boundary(pt) - pin_r
        })
        .fold(f64::INFINITY, f64::min);

    let min_clamp_part_clearance_mm = if placed_clamps.is_empty() {
        f64::INFINITY
    } else {
        placed_clamps
            .iter()
            .map(|c| c.min_part_clearance_mm)
            .fold(f64::INFINITY, f64::min)
    };

    // 3. Build Setup 1 effective stock + plate fixture + WCS override
    let mut effective_setup1 = setup1.clone();
    if let Some(ref stk) = expanded_stock {
        effective_setup1.stock = stk.clone();
    }
    effective_setup1.auto_avoid_fixtures_on_rapids = true;
    effective_setup1.emit_probe_datum_macro = config.emit_probe_datum_macro;

    let setup1_plate_id = format!("plate_s1_{}", setup1.id);
    let setup1_pins = build_plate_pins(&pin_grid_coords, config);
    let setup1_clamps = build_plate_clamps(&placed_clamps, &clamp_dims);

    let mut setup1_wcs_override = setup1.wcs.clone();
    let plate1_origin_xy_wcs = if config.anchor_wcs_to_reference_pin {
        setup1_wcs_override.origin = WcsOriginMode::FixtureDatumPin {
            fixture_id: setup1_plate_id.clone(),
            pin_id: setup1_pins[0].id.clone(),
            z_datum: config.z_datum,
        };
        DVec2::ZERO
    } else {
        if matches!(
            setup1_wcs_override.origin,
            WcsOriginMode::FixtureDatumPin { .. }
        ) {
            setup1_wcs_override.origin = WcsOriginMode::StockBoxPoint {
                anchor: BoxAnchor27::TOP_CENTER,
            };
        }
        let mut probe_s1 = effective_setup1.clone();
        probe_s1.wcs = setup1_wcs_override.clone();
        let resolved_probe = probe_s1.resolve_with_sketches(doc, sketches, display_unit)?;
        let sc = resolved_probe.stock.aabb_wcs().center();
        DVec2::new(clean_zero(sc.x), clean_zero(sc.y))
    };

    let setup1_plate_fixture = build_fixture_plate_body(
        setup1_plate_id.clone(),
        format!("{} (Setup 1)", plate.preset.short_name()),
        &plate,
        plate1_origin_xy_wcs,
        setup1_pins,
        setup1_clamps,
    );
    verify_plate_has_no_slot_issues(&setup1_plate_fixture)?;

    effective_setup1.wcs = setup1_wcs_override.clone();
    effective_setup1
        .fixtures
        .retain(|f| f.id != setup1_plate_id);
    effective_setup1.fixtures.push(setup1_plate_fixture.clone());
    let resolved1_final = effective_setup1.resolve_with_sketches(doc, sketches, display_unit)?;
    let stock1_final_aabb = resolved1_final.stock.aabb_wcs();

    // 4. Build Setup 0 (Vise Dowel-Prep) and `pin_sketch`
    let (vise_prep_setup, pin_sketch) = build_vise_prep_and_pin_sketch(
        doc,
        setup1,
        &effective_setup1,
        &resolved1_raw,
        &resolved1_final,
        sketches,
        display_unit,
        config,
        &plate,
        center_ref,
        &pin_grid_coords,
        pin_hole_dia_mm,
        pin_tool_id.as_ref(),
        pin_tool_dia_mm,
    )?;

    // 5. Build Setup 1 SharedAvoidRegion, localized facing window, and tabbed perimeter contour
    let mut setup1_shared_avoid = SharedAvoidRegion::new(
        format!("avoid_plate_{}", setup1.id),
        format!("Fixture Plate Pins & Clamps ({})", setup1.name),
    );
    setup1_shared_avoid.fixture_ids = vec![setup1_plate_id.clone()];
    setup1_shared_avoid.radial_clearance = Some(ParamLength::from_mm(1.5));
    setup1_shared_avoid.axial_clearance = Some(ParamLength::from_mm(1.0));

    let mut setup1_extra_ops = Vec::new();
    let facing_window_sketch = if config.include_localized_facing {
        let win_aabb_raw = compute_facing_window_raw(
            part_aabb_raw,
            eff_stock_aabb_raw,
            center_ref,
            plate.pitch_mm,
            plate.pattern,
            &pin_grid_coords,
            pin_r,
            &placed_clamps,
            &clamp_dims,
            milling_tool_r,
        );
        let (sk, ent_id) =
            build_facing_window_sketch(doc, setup1, &resolved1_raw, &resolved1_final, win_aabb_raw);
        let has_top_stock = stock1_final_aabb.max.z > resolved1_final.model_aabb_wcs.max.z + 0.05;
        if has_top_stock {
            let mut face_op = Operation::new(
                "op_fixture_plate_facing",
                "Localized Facing (Clear of Pins & Clamps)",
                OperationKind::Facing,
            );
            face_op.tool_id = milling_tool_id.clone();
            face_op.selections = vec![GeometrySelectionItem::SketchEntity {
                sketch_id: sk.id.clone(),
                entity_id: ent_id,
                reverse: false,
                side_flip: false,
            }];
            face_op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            face_op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
            face_op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
            face_op.avoid.shared_region_ids = vec![setup1_shared_avoid.id.clone()];
            if let StrategyParams::Facing(p) = face_op.strategy_mut() {
                p.boundary.boundary_mode = MachiningBoundaryMode::SelectedRegions;
                p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
                p.boundary.boundary_offset = ParamLength::from_mm(0.0);
            }
            setup1_extra_ops.push(face_op);
        } else {
            warnings.push(
                "Setup 1 top stock allowance is <= 0.05 mm; localized facing operation omitted."
                    .to_string(),
            );
        }
        Some(sk)
    } else {
        None
    };

    let perimeter_sketch = if config.include_perimeter_tabs {
        let (sk, sels) =
            build_perimeter_sketch(doc, setup1, &resolved1_raw, &resolved1_final, &part_sil_raw);
        if !sels.is_empty() {
            let mut contour_op = Operation::new(
                "op_fixture_plate_perimeter",
                "Perimeter Profile (Holding Tabs)",
                OperationKind::Contour2D,
            );
            contour_op.tool_id = milling_tool_id.clone();
            contour_op.selections = sels;
            contour_op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            contour_op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
            contour_op.passes.multiple_depths = true;
            contour_op.passes.max_stepdown = ParamLength::from_mm(2.0);
            contour_op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
            contour_op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
            contour_op.avoid.shared_region_ids = vec![setup1_shared_avoid.id.clone()];
            if let StrategyParams::Contour2D(p) = contour_op.strategy_mut() {
                p.compensation = ContourCompensation::LeftClimb;
                p.tabs = HoldingTabsConfig {
                    enabled: true,
                    placement: TabPlacementMode::Automatic {
                        count: config.tab_count.min(u32::MAX as usize) as u32,
                        by_spacing: false,
                        target_spacing: ParamLength::from_mm(60.0),
                    },
                    manual_anchors: Vec::new(),
                    profile: TabProfileKind::Rectangular,
                    width: ParamLength::from_mm(config.tab_width_mm),
                    height: ParamLength::from_mm(config.tab_height_mm),
                    shared_tabs: false,
                    shared_tab_max_gap_mm: None,
                };
            }
            setup1_extra_ops.push(contour_op);
        }
        Some(sk)
    } else {
        None
    };

    // 6. Build 180°-flipped Setup 2 with mirrored pins/clamps and verify world-space alignment
    let setup2_pin_grid_coords: Vec<GridCoord> = pin_grid_coords
        .iter()
        .map(|&c| mirror_grid_coord(plate.pattern, config.flip_axis, c))
        .collect();
    let setup2_clamp_grid_coords: Vec<GridCoord> = placed_clamps
        .iter()
        .map(|c| mirror_grid_coord(plate.pattern, config.flip_axis, c.grid))
        .collect();

    let (setup2_flip_setup, max_flip_alignment_error_mm) = build_setup2_flipped(
        doc,
        setup1,
        &effective_setup1,
        &resolved1_final,
        sketches,
        display_unit,
        config,
        &plate,
        &clamp_dims,
        &pin_grid_coords,
        &setup2_pin_grid_coords,
        &placed_clamps,
        milling_tool_id.as_ref(),
        &mut warnings,
    )?;

    if max_flip_alignment_error_mm > 1e-6 {
        return Err(CamError::InvalidFixture {
            fixture_name: WIZARD_NAME.to_string(),
            reason: format!(
                "Setup 1 <-> Setup 2 mirrored pin world alignment error ({max_flip_alignment_error_mm:.3e} mm) exceeded 1e-6 mm"
            ),
        });
    }

    Ok(FixturePlateWorkflowPlan {
        flip_axis: config.flip_axis,
        grid_pitch_mm: plate.pitch_mm,
        hole_pattern: plate.pattern,
        pin_hole_diameter_mm: pin_hole_dia_mm,
        pin_grid_coords,
        setup2_pin_grid_coords,
        pin_spacing_mm,
        clamp_grid_coords: placed_clamps.iter().map(|c| c.grid).collect(),
        setup2_clamp_grid_coords,
        min_pin_part_clearance_mm,
        min_clamp_part_clearance_mm,
        max_flip_alignment_error_mm,
        expanded_stock,
        pin_sketch,
        facing_window_sketch,
        perimeter_sketch,
        vise_prep_setup,
        setup1_plate_fixture,
        setup1_wcs_override,
        setup1_emit_probe_datum_macro: config.emit_probe_datum_macro,
        setup1_shared_avoid,
        setup1_extra_ops,
        setup2_flip_setup,
        warnings,
    })
}

fn resolve_and_validate_config(config: &FixturePlateWorkflowConfig) -> Result<PlateSpec, CamError> {
    let pitch_mm = validate_positive_wiz(
        WIZARD_NAME,
        "grid_pitch_mm",
        config
            .grid_pitch_mm
            .unwrap_or_else(|| config.plate_preset.default_pitch_mm()),
    )?;
    let (def_w, def_d, def_t) = config.plate_preset.default_slab_dims_mm();
    let width_x_mm = validate_positive_wiz(
        WIZARD_NAME,
        "plate_width_x_mm",
        config.plate_width_x_mm.unwrap_or(def_w),
    )?;
    let depth_y_mm = validate_positive_wiz(
        WIZARD_NAME,
        "plate_depth_y_mm",
        config.plate_depth_y_mm.unwrap_or(def_d),
    )?;
    let thickness_mm = validate_positive_wiz(
        WIZARD_NAME,
        "plate_thickness_mm",
        config.plate_thickness_mm.unwrap_or(def_t),
    )?;

    validate_positive_wiz(WIZARD_NAME, "pin_diameter_mm", config.pin_diameter_mm)?;
    validate_non_negative_wiz(
        WIZARD_NAME,
        "pin_fit_clearance_mm",
        config.pin_fit_clearance_mm,
    )?;
    validate_positive_wiz(WIZARD_NAME, "pin_protrusion_mm", config.pin_protrusion_mm)?;
    validate_positive_wiz(WIZARD_NAME, "pin_bore_depth_mm", config.pin_bore_depth_mm)?;
    validate_non_negative_wiz(
        WIZARD_NAME,
        "pin_clearance_from_part_mm",
        config.pin_clearance_from_part_mm,
    )?;

    let min_bore = config.pin_protrusion_mm + MIN_BORE_CLEARANCE_ABOVE_PROTRUSION_MM;
    if config.pin_bore_depth_mm + 1e-6 < min_bore {
        return Err(CamError::InvalidFixture {
            fixture_name: WIZARD_NAME.to_string(),
            reason: format!(
                "pin_bore_depth_mm ({:.2} mm) must be >= pin_protrusion_mm + 0.5 mm ({:.2} mm) so the billet seats flush on the fixture plate",
                config.pin_bore_depth_mm, min_bore
            ),
        });
    }

    if !matches!(config.clamp_count, 0 | 2 | 4) {
        return Err(CamError::InvalidFixture {
            fixture_name: WIZARD_NAME.to_string(),
            reason: format!(
                "clamp_count must be 0, 2, or 4 for balanced workholding (got {})",
                config.clamp_count
            ),
        });
    }

    if config.include_perimeter_tabs {
        if config.tab_count == 0 {
            return Err(CamError::InvalidFixture {
                fixture_name: WIZARD_NAME.to_string(),
                reason: "tab_count must be >= 1 when include_perimeter_tabs is enabled".to_string(),
            });
        }
        validate_positive_wiz(WIZARD_NAME, "tab_width_mm", config.tab_width_mm)?;
        validate_positive_wiz(WIZARD_NAME, "tab_height_mm", config.tab_height_mm)?;
    }

    let (threaded_hole_dia_mm, dowel_hole_dia_mm) = config.plate_preset.default_hole_diameters_mm();
    let pattern = config
        .hole_pattern
        .unwrap_or_else(|| config.plate_preset.default_pattern());

    let row_pitch = if pattern.is_staggered() {
        0.5 * pitch_mm
    } else {
        pitch_mm
    };
    let pin_edge_r = 0.5 * dowel_hole_dia_mm.max(config.pin_diameter_mm);
    let clamp_edge_r = 0.5 * threaded_hole_dia_mm;
    let max_pin_col = (((0.5 * width_x_mm - pin_edge_r).max(0.0) + 1e-6) / pitch_mm).floor() as i32;
    let max_pin_row =
        (((0.5 * depth_y_mm - pin_edge_r).max(0.0) + 1e-6) / row_pitch).floor() as i32;
    let max_clamp_col =
        (((0.5 * width_x_mm - clamp_edge_r).max(0.0) + 1e-6) / pitch_mm).floor() as i32;
    let max_clamp_row =
        (((0.5 * depth_y_mm - clamp_edge_r).max(0.0) + 1e-6) / row_pitch).floor() as i32;

    if max_pin_col < 1 && max_pin_row < 1 {
        return Err(CamError::InvalidFixture {
            fixture_name: WIZARD_NAME.to_string(),
            reason: format!(
                "plate dimensions ({width_x_mm:.1} × {depth_y_mm:.1} mm) are too small for grid pitch {pitch_mm:.2} mm"
            ),
        });
    }

    Ok(PlateSpec {
        preset: config.plate_preset,
        pitch_mm,
        pattern,
        width_x_mm,
        depth_y_mm,
        thickness_mm,
        threaded_hole_dia_mm,
        dowel_hole_dia_mm,
        pin_edge_r,
        max_pin_col,
        max_pin_row,
        max_clamp_col,
        max_clamp_row,
    })
}

fn resolve_pin_tool(
    tools: &[Tool],
    pin_hole_dia_mm: f64,
    config: &FixturePlateWorkflowConfig,
    warnings: &mut Vec<String>,
) -> (Option<ToolId>, Option<f64>) {
    if let Some(ref tid) = config.pin_tool_id {
        let dia = config.pin_tool_diameter_mm.or_else(|| {
            tools
                .iter()
                .find(|t| &t.id == tid)
                .map(|t| t.geometry.cutting_diameter_mm())
        });
        return (Some(tid.clone()), dia);
    }

    if let Some(drill) = tools.iter().find(|t| {
        matches!(
            t.geometry,
            CutterGeometry::TwistDrill { diameter_mm, .. }
            if (diameter_mm - pin_hole_dia_mm).abs() <= 0.15
        )
    }) {
        return (
            Some(drill.id.clone()),
            Some(drill.geometry.cutting_diameter_mm()),
        );
    }
    if let Some(em) = tools.iter().find(|t| {
        matches!(
            t.geometry,
            CutterGeometry::FlatEndmill { diameter_mm, .. }
            if diameter_mm < pin_hole_dia_mm - 0.15
        )
    }) {
        return (Some(em.id.clone()), Some(em.geometry.cutting_diameter_mm()));
    }

    if config.include_vise_prep_setup {
        warnings.push(format!(
            "No compatible twist drill or smaller flat endmill found for Ø{pin_hole_dia_mm:.2} mm dowel holes; assign a pin boring tool on Setup 0 before toolpath generation."
        ));
    }
    (None, None)
}

fn resolve_milling_tool(
    tools: &[Tool],
    config: &FixturePlateWorkflowConfig,
    warnings: &mut Vec<String>,
) -> (Option<ToolId>, Option<f64>) {
    if let Some(ref tid) = config.milling_tool_id {
        let dia = config.milling_tool_diameter_mm.or_else(|| {
            tools
                .iter()
                .find(|t| &t.id == tid)
                .map(|t| t.geometry.cutting_diameter_mm())
        });
        return (Some(tid.clone()), dia);
    }

    if let Some(em) = tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
    {
        return (Some(em.id.clone()), Some(em.geometry.cutting_diameter_mm()));
    }

    if config.include_localized_facing
        || config.include_perimeter_tabs
        || config.include_setup2_hat_facing
    {
        warnings.push(
            "No Flat Endmill found in tool library; assign a milling cutter to generated facing/contour operations before generation."
                .to_string(),
        );
    }
    (None, None)
}
