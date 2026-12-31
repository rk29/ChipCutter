//! BDD step bindings and read-only verifiers for
//! `behavior/sketches/sketch_scaling_dxf_blocks_and_healing.feature`.

use chip_math::{ArcPolyline2D, ArcSegment2D, DVec2, ParamLength};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};

use crate::{
    driver::tier3_types::SketchExtendedObs,
    registry::{StepError, StepRegistry},
    steps::params::{
        DxfExtendedFixtureKind, SketchPivotMode, SketchTransformFault,
        SketchTypographyAndPrimitiveKind,
    },
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    // 1. Non-uniform XY scaling with randomized $sx and $sy
    reg.given(
        "a pure-2d sketch containing a circle and a circular arc",
        given_circle_and_arc_sketch,
    );
    reg.when_template(
        "I apply non-uniform XY scale {sx:VarNum} by {sy:VarNum} to the sketch layer",
        |world, args| {
            let sx = args.var_num("sx")?;
            let sy = args.var_num("sy")?;
            let layer = require_state!(world.tier3.sketch_layer.clone());
            let obs = world.driver.tier3_sketch_transform_or_import(
                Some(&layer),
                Some((sx, sy)),
                None,
                None,
                None,
                None,
            )?;
            world.mark_driver_exercised();
            world.tier3.sketch_obs = Some(obs);
            Ok(())
        },
    );
    reg.then_template(
        "the transformed sketch layer width scales by {sx:VarNum} and height scales by {sy:VarNum}",
        |world, args| {
            let sx = args.var_num("sx")?;
            let sy = args.var_num("sy")?;
            let obs = require_state!(world.tier3.sketch_obs.as_ref());
            verify_non_uniform_scale_bounds(obs, sx, sy)
        },
    );

    // 2. Pivot anchor rotation
    reg.given(
        "a pure-2d sketch containing an offset rectangle for pivot transform",
        given_offset_rect_sketch,
    );
    reg.when_param(
        "I rotate the sketch layer around the {anchor:SketchPivotMode} pivot",
        |world, anchor: SketchPivotMode| {
            let layer = require_state!(world.tier3.sketch_layer.clone());
            let obs = world.driver.tier3_sketch_transform_or_import(
                Some(&layer),
                None,
                Some(anchor),
                None,
                None,
                None,
            )?;
            world.mark_driver_exercised();
            world.tier3.sketch_pivot_mode = Some(anchor);
            world.tier3.sketch_obs = Some(obs);
            Ok(())
        },
    );
    reg.then_param(
        "the rotated sketch layer bounds match the {anchor:SketchPivotMode} pivot transform",
        |world, anchor: SketchPivotMode| {
            let obs = require_state!(world.tier3.sketch_obs.as_ref());
            verify_pivot_rotation_bounds(obs, anchor)
        },
    );

    // 3. Single-fault sketch transform errors
    reg.given_param(
        "a sketch transform setup configured for single fault {fault:SketchTransformFault}",
        given_sketch_transform_fault_layer,
    );
    reg.when(
        "I attempt to apply the faulty sketch group transform",
        |world| {
            let fault = require_state!(world.tier3.sketch_fault);
            let layer = require_state!(world.tier3.sketch_layer.clone());
            let obs = world.driver.tier3_sketch_transform_or_import(
                Some(&layer),
                None,
                None,
                Some(fault),
                None,
                None,
            )?;
            world.mark_driver_exercised();
            world.tier3.sketch_obs = Some(obs);
            Ok(())
        },
    );
    reg.then_param(
        "the sketch group transform reports the {fault:SketchTransformFault} error",
        |world, fault: SketchTransformFault| {
            let obs = require_state!(world.tier3.sketch_obs.as_ref());
            verify_sketch_transform_fault(obs, fault)
        },
    );

    // 4. Extended DXF import fixtures (INSERT blocks, layers, OCS, NURBS, units, healing)
    reg.given_param(
        "a DXF vector drawing fixture for {fixture:DxfExtendedFixtureKind}",
        |world, fixture: DxfExtendedFixtureKind| {
            world.tier3.dxf_fixture_kind = Some(fixture);
            Ok(())
        },
    );
    reg.when_param(
        "I import the extended DXF vector fixture for {fixture:DxfExtendedFixtureKind}",
        |world, fixture: DxfExtendedFixtureKind| {
            let obs = world.driver.tier3_sketch_transform_or_import(
                None,
                None,
                None,
                None,
                Some(fixture),
                None,
            )?;
            world.mark_driver_exercised();
            world.tier3.sketch_obs = Some(obs);
            Ok(())
        },
    );
    reg.then_param(
        "the imported DXF sketch matches the {fixture:DxfExtendedFixtureKind} geometry and diagnostic expectations",
        |world, fixture: DxfExtendedFixtureKind| {
            let obs = require_state!(world.tier3.sketch_obs.as_ref());
            verify_dxf_extended_fixture(obs, fixture)
        },
    );

    // 5. Typography & rounded primitives
    reg.when_param(
        "I generate the extended sketch primitive or typography {kind:SketchTypographyAndPrimitiveKind}",
        |world, kind: SketchTypographyAndPrimitiveKind| {
            let obs = world.driver.tier3_sketch_transform_or_import(
                None,
                None,
                None,
                None,
                None,
                Some(kind),
            )?;
            world.mark_driver_exercised();
            world.tier3.sketch_typo_kind = Some(kind);
            world.tier3.sketch_obs = Some(obs);
            Ok(())
        },
    );
    reg.then_param(
        "the generated {kind:SketchTypographyAndPrimitiveKind} contours match their expected curve and region structure",
        |world, kind: SketchTypographyAndPrimitiveKind| {
            let obs = require_state!(world.tier3.sketch_obs.as_ref());
            verify_sketch_typography_or_primitive(obs, kind)
        },
    );
}

// ── Given Builders ───────────────────────────────────────────────────────────────────────────────

fn given_circle_and_arc_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    let mut sk = SketchLayer::new("sk_nonuniform", "Circle and Arc", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "c1".to_string(),
        name: "Circle".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(20.0),
        ),
    });
    let arc_poly = ArcPolyline2D {
        segments: vec![ArcSegment2D::Arc {
            start: DVec2::new(10.0, 0.0),
            end: DVec2::new(0.0, 10.0),
            center: DVec2::new(0.0, 0.0),
            radius: 10.0,
            ccw: true,
        }],
        closed: false,
    };
    sk.entities.push(SketchEntityEntry {
        id: "a1".to_string(),
        name: "Arc".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(arc_poly),
    });
    sk.rebuild_regions(None);
    world.tier3.sketch_layer = Some(sk);
    Ok(())
}

fn given_offset_rect_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    let mut sk = SketchLayer::new("sk_pivot", "Offset Rect", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "r1".to_string(),
        name: "Rect".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            x: ParamLength::from_mm(20.0),
            y: ParamLength::from_mm(10.0),
            width: ParamLength::from_mm(16.0),
            height: ParamLength::from_mm(8.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
            anchor: RectAnchorMode::Center,
        },
    });
    sk.rebuild_regions(None);
    world.tier3.sketch_layer = Some(sk);
    Ok(())
}

fn given_sketch_transform_fault_layer(
    world: &mut BddWorld,
    fault: SketchTransformFault,
) -> Result<(), StepError> {
    let mut sk = SketchLayer::new("sk_fault", "Fault Sketch", "setup_1");
    match fault {
        SketchTransformFault::EmptyLayer => {}
        SketchTransformFault::ZeroExtentForFit => {
            // Horizontal line has zero Y extent -> fit_height triggers ZeroExtentForFit
            sk.entities.push(SketchEntityEntry {
                id: "hline".to_string(),
                name: "Horizontal Line".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_polyline(ArcPolyline2D {
                    segments: vec![ArcSegment2D::Line {
                        start: DVec2::new(0.0, 5.0),
                        end: DVec2::new(20.0, 5.0),
                    }],
                    closed: false,
                }),
            });
        }
        SketchTransformFault::UnsupportedNonUniformScale => {
            sk.entities.push(SketchEntityEntry {
                id: "bc_nonuni".to_string(),
                name: "Bolt Circle".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::PointPattern(chip_sketch::PointPatternSpec::BoltCircle {
                    center_x: ParamLength::from_mm(0.0),
                    center_y: ParamLength::from_mm(0.0),
                    bolt_circle_diameter: ParamLength::from_mm(30.0),
                    count: 6,
                    start_angle_deg: 0.0,
                    hole_diameter: ParamLength::from_mm(4.0),
                }),
            });
        }
        _ => {
            sk.entities.push(SketchEntityEntry {
                id: "r_ok".to_string(),
                name: "Rect".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::Rectangle {
                    x: ParamLength::from_mm(0.0),
                    y: ParamLength::from_mm(0.0),
                    width: ParamLength::from_mm(20.0),
                    height: ParamLength::from_mm(10.0),
                    corner_radius: ParamLength::from_mm(0.0),
                    rotation_deg: 0.0,
                    anchor: RectAnchorMode::Center,
                },
            });
        }
    }
    sk.rebuild_regions(None);
    world.tier3.sketch_layer = Some(sk);
    world.tier3.sketch_fault = Some(fault);
    Ok(())
}

// ── Pure Read-Only Verifiers ─────────────────────────────────────────────────────────────────────

pub fn verify_non_uniform_scale_bounds(
    obs: &SketchExtendedObs,
    sx: f64,
    sy: f64,
) -> Result<(), StepError> {
    ensure_step!(
        obs.ok && obs.before_width_mm > 1.0 && obs.before_height_mm > 1.0,
        "non-uniform scale failed: ok={}, before=({:.2}, {:.2})",
        obs.ok,
        obs.before_width_mm,
        obs.before_height_mm
    );
    ensure_approx_eq!(
        obs.after_width_mm,
        obs.before_width_mm * sx,
        0.35,
        "non-uniform scaled width"
    );
    ensure_approx_eq!(
        obs.after_height_mm,
        obs.before_height_mm * sy,
        0.35,
        "non-uniform scaled height"
    );
    Ok(())
}

pub fn verify_pivot_rotation_bounds(
    obs: &SketchExtendedObs,
    anchor: SketchPivotMode,
) -> Result<(), StepError> {
    ensure_step!(obs.ok, "pivot rotation failed");
    // Rotating 16x8 rect by 90 deg swaps width and height to 8x16
    ensure_approx_eq!(obs.after_width_mm, 8.0, 0.2, "rotated width");
    ensure_approx_eq!(obs.after_height_mm, 16.0, 0.2, "rotated height");
    match anchor {
        SketchPivotMode::Origin => {
            // (20, 10) rotated +90 deg about (0, 0) -> (-10, 20)
            ensure_approx_eq!(obs.after_center_xy[0], -10.0, 0.2, "origin pivot center X");
            ensure_approx_eq!(obs.after_center_xy[1], 20.0, 0.2, "origin pivot center Y");
        }
        SketchPivotMode::GroupCenter => {
            ensure_approx_eq!(obs.after_center_xy[0], 20.0, 0.2, "group center X");
            ensure_approx_eq!(obs.after_center_xy[1], 10.0, 0.2, "group center Y");
        }
        SketchPivotMode::CustomPoint => {
            // (20, 10) rotated +90 deg about (10, 10) -> (10, 20)
            ensure_approx_eq!(obs.after_center_xy[0], 10.0, 0.2, "custom pivot center X");
            ensure_approx_eq!(obs.after_center_xy[1], 20.0, 0.2, "custom pivot center Y");
        }
    }
    Ok(())
}

pub fn verify_sketch_transform_fault(
    obs: &SketchExtendedObs,
    fault: SketchTransformFault,
) -> Result<(), StepError> {
    ensure_step!(
        !obs.ok && obs.error_kind.as_deref() == Some(fault.as_str()),
        "expected SketchError '{}' for {fault:?}, got ok={} err={:?}",
        fault.as_str(),
        obs.ok,
        obs.error_kind
    );
    Ok(())
}

pub fn verify_dxf_extended_fixture(
    obs: &SketchExtendedObs,
    fixture: DxfExtendedFixtureKind,
) -> Result<(), StepError> {
    ensure_step!(
        obs.ok && obs.entity_count >= 1,
        "DXF fixture {fixture:?} failed import (ok={}, entities={})",
        obs.ok,
        obs.entity_count
    );
    match fixture {
        DxfExtendedFixtureKind::RotatedInsertBlock => {
            // 20x10 block rotated 90 deg -> 10x20
            ensure_approx_eq!(obs.after_width_mm, 10.0, 0.3, "rotated block width");
            ensure_approx_eq!(obs.after_height_mm, 20.0, 0.3, "rotated block height");
        }
        DxfExtendedFixtureKind::ArrayedInsertBlock => {
            ensure_step!(
                obs.region_count == 4,
                "expected 4 closed regions from 2x2 arrayed INSERT, got {}",
                obs.region_count
            );
        }
        DxfExtendedFixtureKind::NonUniformScaledInsert => {
            ensure_approx_eq!(
                obs.after_width_mm,
                40.0,
                0.5,
                "non-uniform scaled ellipse width"
            );
            ensure_approx_eq!(
                obs.after_height_mm,
                20.0,
                0.5,
                "non-uniform scaled ellipse height"
            );
        }
        DxfExtendedFixtureKind::SelectiveLayerFilter => {
            ensure_step!(
                obs.region_count == 1
                    && obs.available_layers.len() >= 2
                    && (obs.after_width_mm - 20.0).abs() <= 0.3,
                "expected selective layer filter to keep only PROFILE (20mm), got regions={} layers={:?} w={:.2}",
                obs.region_count,
                obs.available_layers,
                obs.after_width_mm
            );
        }
        DxfExtendedFixtureKind::MirroredOcsArc => {
            ensure_step!(
                obs.after_width_mm > 5.0 && obs.after_height_mm > 5.0,
                "expected mirrored OCS arc bounds > 5mm, got ({:.2}, {:.2})",
                obs.after_width_mm,
                obs.after_height_mm
            );
        }
        DxfExtendedFixtureKind::Over180DegArcAndNurbs => {
            ensure_step!(
                obs.entity_count >= 2 && obs.after_width_mm > 35.0,
                "expected >180 deg arc + weighted NURBS entities, got count={} w={:.2}",
                obs.entity_count,
                obs.after_width_mm
            );
        }
        DxfExtendedFixtureKind::ImperialAndCmUnits => {
            ensure_approx_eq!(obs.unit_scale_to_mm, 25.4, 0.01, "imperial DXF scale");
            ensure_approx_eq!(obs.after_width_mm, 50.8, 0.3, "2 inch DXF width in mm");
        }
        DxfExtendedFixtureKind::DuplicateAndOpenChainHeal => {
            ensure_step!(
                obs.duplicate_removed_count >= 1 && obs.open_chain_count >= 1,
                "expected duplicate removal (>=1) and open chain (>=1), got dup={} open={}",
                obs.duplicate_removed_count,
                obs.open_chain_count
            );
        }
    }
    Ok(())
}

pub fn verify_sketch_typography_or_primitive(
    obs: &SketchExtendedObs,
    kind: SketchTypographyAndPrimitiveKind,
) -> Result<(), StepError> {
    ensure_step!(
        obs.ok && obs.entity_count >= 1 && obs.after_width_mm > 1.0 && obs.after_height_mm > 1.0,
        "expected valid sketch output for {kind:?} (ok={}, count={}, w={:.2}, h={:.2})",
        obs.ok,
        obs.entity_count,
        obs.after_width_mm,
        obs.after_height_mm
    );
    match kind {
        SketchTypographyAndPrimitiveKind::KernedWeldedTtf
        | SketchTypographyAndPrimitiveKind::MirroredTtf => {
            ensure_step!(
                obs.region_count >= 1,
                "expected closed TTF regions for {kind:?}, got {}",
                obs.region_count
            );
        }
        SketchTypographyAndPrimitiveKind::HersheySerifText => {
            ensure_step!(
                obs.open_chain_count >= 1,
                "expected open Hershey serif strokes, got open_chain_count={}",
                obs.open_chain_count
            );
        }
        SketchTypographyAndPrimitiveKind::RoundedRectangleAndSlot => {
            ensure_step!(
                obs.region_count >= 2 && obs.arc_count >= 6,
                "expected >= 2 regions and >= 6 fillet/slot arcs, got regions={} arcs={}",
                obs.region_count,
                obs.arc_count
            );
        }
        SketchTypographyAndPrimitiveKind::InscribedAndCircumscribedPoly => {
            ensure_step!(
                obs.region_count >= 2 && obs.after_width_mm > 40.0,
                "expected >= 2 polygon regions spanning > 40mm, got regions={} w={:.2}",
                obs.region_count,
                obs.after_width_mm
            );
        }
    }
    Ok(())
}
