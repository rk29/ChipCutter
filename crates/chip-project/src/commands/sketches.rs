//! D6 2D Sketches, Typography, Vector Import, & Sketch Layer Transform command handlers
//! (`AddSketch`, `UpdateSketchMetadata`, `DuplicateSketch`, `RemoveSketch`, `ReorderSketch`,
//! `AddSketchEntity`, `UpdateSketchEntity`, `MoveSketchEntity`, `DuplicateSketchEntity`,
//! `RemoveSketchEntity`, `ReorderSketchEntity`, `TransformSketchLayer`, `RebuildSketches`).

use std::{borrow::Cow, collections::BTreeSet};

use chip_math::{ArcSegment2D, DVec2, EvalContext, ParamLength};
use chip_sketch::{
    CustomFontMap, PointPatternSpec, SketchAnchor, SketchEntity, SketchEntityEntry, SketchError,
    SketchLayer, SketchTransform2D, create_default_sketch_entity,
};
use serde::{Deserialize, Serialize};

use crate::{
    commands::{
        CommandError, CommandOutcome, validate_finite, validate_slot, validate_trimmed_id,
        validate_trimmed_name,
    },
    document::ProjectDocument,
    history::UndoHistory,
    mutations::{mark_sketch_dependent_ops_dirty_with_carryover, move_sketch_to_slot_in_project},
    query::{QueryContext, resolve_effective_cad_for_setup},
};

/// Payload inserted by [`crate::ProjectCommand::AddSketchEntity`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum SketchEntityInsert {
    /// Insert a complete [`SketchEntityEntry`] (allocates a collision-free ID when `entry.id` is empty).
    Entry { entry: Box<SketchEntityEntry> },
    /// Insert a quick preset (`0`=Rectangle, `1`=Circle, `2`=Slot, `3`=Hexagon, `4`=BoltCircle, `5`=Text).
    Preset {
        spec: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sub_layer: Option<String>,
    },
}

pub(crate) struct UpdateSketchMetadataArgs {
    pub sketch_idx: usize,
    pub name: Option<String>,
    pub visible: Option<bool>,
    pub cut_depth_default: Option<ParamLength>,
    pub anchor: Option<SketchAnchor>,
    pub undo_label: Option<String>,
    pub undo_coalesce_key: Option<String>,
}

pub(crate) struct UpdateSketchEntityArgs {
    pub sketch_idx: usize,
    pub entity_idx: usize,
    pub id: Option<String>,
    pub name: Option<String>,
    pub sub_layer: Option<Option<String>>,
    pub is_construction: Option<bool>,
    pub entity: Option<Box<SketchEntity>>,
    pub undo_label: Option<String>,
    pub undo_coalesce_key: Option<String>,
}

fn validate_sketch_idx(doc: &ProjectDocument, sketch_idx: usize) -> Result<usize, CommandError> {
    let sketch_count = doc.sketches.len();
    if sketch_idx >= sketch_count {
        return Err(CommandError::SketchOutOfRange {
            sketch_idx,
            sketch_count,
        });
    }
    Ok(sketch_count)
}

fn validate_entity_idx(
    doc: &ProjectDocument,
    sketch_idx: usize,
    entity_idx: usize,
) -> Result<usize, CommandError> {
    validate_sketch_idx(doc, sketch_idx)?;
    let entity_count = doc.sketches[sketch_idx].entities.len();
    if entity_idx >= entity_count {
        return Err(CommandError::EntityOutOfRange {
            sketch_idx,
            entity_idx,
            entity_count,
        });
    }
    Ok(entity_count)
}

/// Collision-free sketch ID generator (`sketch_<n>`), retiring all `len + 1` post-deletion collisions.
pub(crate) fn next_unique_sketch_id(doc: &ProjectDocument) -> String {
    let mut n = doc.sketches.len() + 1;
    loop {
        let cand = format!("sketch_{n}");
        if !doc.sketches.iter().any(|s| s.id == cand) {
            return cand;
        }
        n += 1;
    }
}

/// Collision-free sketch entity ID generator (`<prefix>_<n>`), retiring all `len + 1` collisions.
pub(crate) fn next_unique_entity_id(sketch: &SketchLayer, prefix: &str) -> String {
    let mut n = sketch.entities.len() + 1;
    loop {
        let cand = format!("{prefix}_{n}");
        if !sketch.entities.iter().any(|e| e.id == cand) {
            return cand;
        }
        n += 1;
    }
}

fn default_prefix_for_entity(entity: &SketchEntity) -> &'static str {
    match entity {
        SketchEntity::Rectangle { .. } => "rect",
        SketchEntity::Circle { .. } => "circle",
        SketchEntity::Slot { .. } => "slot",
        SketchEntity::RegularPolygon { .. } => "poly",
        SketchEntity::Polyline { .. } => "curve",
        SketchEntity::PointPattern(_) => "pattern",
        SketchEntity::Text(_) => "text",
    }
}

fn validate_anchor(doc: &ProjectDocument, anchor: &SketchAnchor) -> Result<(), CommandError> {
    let setup_id = anchor.setup_id().trim();
    if setup_id.is_empty() {
        return Err(CommandError::EmptyId { entity: "setup" });
    }
    if !doc.setups.is_empty() && !doc.setups.iter().any(|s| s.id == setup_id) {
        return Err(CommandError::UnknownSetupId {
            setup_id: setup_id.to_string(),
        });
    }
    match anchor {
        SketchAnchor::SetupXy { z_offset, .. } => {
            validate_finite(z_offset.value_mm, "anchor.z_offset")?;
        }
        SketchAnchor::PlanarFace {
            face_binding,
            x_axis_clock_deg,
            z_offset,
            ..
        } => {
            validate_finite(z_offset.value_mm, "anchor.z_offset")?;
            validate_finite(*x_axis_clock_deg, "anchor.x_axis_clock_deg")?;
            validate_finite(face_binding.area_mm2, "anchor.face_binding.area_mm2")?;
            if !face_binding.normal_world.is_finite()
                || face_binding.normal_world.length_squared() <= 1e-12
            {
                return Err(CommandError::InvalidSketchEntity {
                    reason: "planar face anchor normal must be finite and non-zero".to_string(),
                });
            }
            if !face_binding.centroid_world_mm.is_finite() {
                return Err(CommandError::NonFiniteCoordinate {
                    field: "anchor.face_binding.centroid_world_mm",
                });
            }
        }
    }
    Ok(())
}

fn validate_sketch_entity(entity: &SketchEntity) -> Result<(), CommandError> {
    match entity {
        SketchEntity::Rectangle {
            x,
            y,
            width,
            height,
            corner_radius,
            rotation_deg,
            ..
        } => {
            validate_finite(x.value_mm, "rectangle.x")?;
            validate_finite(y.value_mm, "rectangle.y")?;
            validate_finite(width.value_mm, "rectangle.width")?;
            validate_finite(height.value_mm, "rectangle.height")?;
            validate_finite(corner_radius.value_mm, "rectangle.corner_radius")?;
            validate_finite(*rotation_deg, "rectangle.rotation_deg")?;
            if width.value_mm <= 0.0 || height.value_mm <= 0.0 {
                return Err(CommandError::InvalidSketchEntity {
                    reason: "rectangle width and height must be positive (> 0)".to_string(),
                });
            }
            if corner_radius.value_mm < 0.0 {
                return Err(CommandError::InvalidSketchEntity {
                    reason: "rectangle corner_radius must be >= 0".to_string(),
                });
            }
        }
        SketchEntity::Circle {
            center_x,
            center_y,
            center_xy,
            diameter,
        } => {
            validate_finite(center_x.value_mm, "circle.center_x")?;
            validate_finite(center_y.value_mm, "circle.center_y")?;
            if let Some(c) = center_xy {
                validate_finite(c.x, "circle.center_xy.x")?;
                validate_finite(c.y, "circle.center_xy.y")?;
            }
            validate_finite(diameter.value_mm, "circle.diameter")?;
            if diameter.value_mm <= 0.0 {
                return Err(CommandError::InvalidSketchEntity {
                    reason: "circle diameter must be positive (> 0)".to_string(),
                });
            }
        }
        SketchEntity::Slot {
            x,
            y,
            length,
            width,
            angle_deg,
            ..
        } => {
            validate_finite(x.value_mm, "slot.x")?;
            validate_finite(y.value_mm, "slot.y")?;
            validate_finite(length.value_mm, "slot.length")?;
            validate_finite(width.value_mm, "slot.width")?;
            validate_finite(*angle_deg, "slot.angle_deg")?;
            if length.value_mm <= 0.0 || width.value_mm <= 0.0 {
                return Err(CommandError::InvalidSketchEntity {
                    reason: "slot length and width must be positive (> 0)".to_string(),
                });
            }
        }
        SketchEntity::RegularPolygon {
            center_x,
            center_y,
            sides,
            diameter,
            corner_radius,
            rotation_deg,
            ..
        } => {
            validate_finite(center_x.value_mm, "polygon.center_x")?;
            validate_finite(center_y.value_mm, "polygon.center_y")?;
            validate_finite(diameter.value_mm, "polygon.diameter")?;
            validate_finite(corner_radius.value_mm, "polygon.corner_radius")?;
            validate_finite(*rotation_deg, "polygon.rotation_deg")?;
            if *sides < 3 {
                return Err(CommandError::InvalidSketchEntity {
                    reason: "regular polygon must have at least 3 sides".to_string(),
                });
            }
            if diameter.value_mm <= 0.0 {
                return Err(CommandError::InvalidSketchEntity {
                    reason: "regular polygon diameter must be positive (> 0)".to_string(),
                });
            }
            if corner_radius.value_mm < 0.0 {
                return Err(CommandError::InvalidSketchEntity {
                    reason: "regular polygon corner_radius must be >= 0".to_string(),
                });
            }
        }
        SketchEntity::Polyline {
            polyline,
            translate_x,
            translate_y,
            scale,
            rotation_deg,
        } => {
            validate_finite(translate_x.value_mm, "polyline.translate_x")?;
            validate_finite(translate_y.value_mm, "polyline.translate_y")?;
            validate_finite(*scale, "polyline.scale")?;
            validate_finite(*rotation_deg, "polyline.rotation_deg")?;
            if *scale <= 0.0 {
                return Err(CommandError::InvalidSketchEntity {
                    reason: "polyline scale must be positive (> 0)".to_string(),
                });
            }
            for seg in &polyline.segments {
                match *seg {
                    ArcSegment2D::Line { start, end } => {
                        if !start.is_finite() || !end.is_finite() {
                            return Err(CommandError::NonFiniteCoordinate {
                                field: "polyline.segment",
                            });
                        }
                    }
                    ArcSegment2D::Arc {
                        start,
                        end,
                        center,
                        radius,
                        ..
                    } => {
                        if !start.is_finite()
                            || !end.is_finite()
                            || !center.is_finite()
                            || !radius.is_finite()
                        {
                            return Err(CommandError::NonFiniteCoordinate {
                                field: "polyline.arc",
                            });
                        }
                        if radius <= 0.0 {
                            return Err(CommandError::InvalidSketchEntity {
                                reason: "polyline arc radius must be positive (> 0)".to_string(),
                            });
                        }
                    }
                }
            }
        }
        SketchEntity::PointPattern(pat) => match pat {
            PointPatternSpec::Single {
                x,
                y,
                hole_diameter,
            } => {
                validate_finite(x.value_mm, "point_pattern.x")?;
                validate_finite(y.value_mm, "point_pattern.y")?;
                validate_finite(hole_diameter.value_mm, "point_pattern.hole_diameter")?;
                if hole_diameter.value_mm <= 0.0 {
                    return Err(CommandError::InvalidSketchEntity {
                        reason: "point pattern hole_diameter must be positive (> 0)".to_string(),
                    });
                }
            }
            PointPatternSpec::LinearGrid {
                origin_x,
                origin_y,
                count_x,
                count_y,
                spacing_x,
                spacing_y,
                angle_deg,
                hole_diameter,
            } => {
                validate_finite(origin_x.value_mm, "linear_grid.origin_x")?;
                validate_finite(origin_y.value_mm, "linear_grid.origin_y")?;
                validate_finite(spacing_x.value_mm, "linear_grid.spacing_x")?;
                validate_finite(spacing_y.value_mm, "linear_grid.spacing_y")?;
                validate_finite(*angle_deg, "linear_grid.angle_deg")?;
                validate_finite(hole_diameter.value_mm, "linear_grid.hole_diameter")?;
                if *count_x == 0 || *count_y == 0 {
                    return Err(CommandError::InvalidSketchEntity {
                        reason: "linear grid counts must be >= 1".to_string(),
                    });
                }
                if hole_diameter.value_mm <= 0.0 {
                    return Err(CommandError::InvalidSketchEntity {
                        reason: "linear grid hole_diameter must be positive (> 0)".to_string(),
                    });
                }
            }
            PointPatternSpec::BoltCircle {
                center_x,
                center_y,
                bolt_circle_diameter,
                count,
                start_angle_deg,
                hole_diameter,
                ..
            } => {
                validate_finite(center_x.value_mm, "bolt_circle.center_x")?;
                validate_finite(center_y.value_mm, "bolt_circle.center_y")?;
                validate_finite(
                    bolt_circle_diameter.value_mm,
                    "bolt_circle.bolt_circle_diameter",
                )?;
                validate_finite(*start_angle_deg, "bolt_circle.start_angle_deg")?;
                validate_finite(hole_diameter.value_mm, "bolt_circle.hole_diameter")?;
                if *count == 0 {
                    return Err(CommandError::InvalidSketchEntity {
                        reason: "bolt circle hole count must be >= 1".to_string(),
                    });
                }
                if bolt_circle_diameter.value_mm <= 0.0 || hole_diameter.value_mm <= 0.0 {
                    return Err(CommandError::InvalidSketchEntity {
                        reason: "bolt circle diameters must be positive (> 0)".to_string(),
                    });
                }
            }
        },
        SketchEntity::Text(txt) => {
            validate_finite(txt.x.value_mm, "text.x")?;
            validate_finite(txt.y.value_mm, "text.y")?;
            validate_finite(txt.cap_height.value_mm, "text.cap_height")?;
            validate_finite(txt.letter_spacing.value_mm, "text.letter_spacing")?;
            validate_finite(txt.rotation_deg, "text.rotation_deg")?;
            if txt.cap_height.value_mm <= 0.0 {
                return Err(CommandError::InvalidSketchEntity {
                    reason: "text cap_height must be positive (> 0)".to_string(),
                });
            }
        }
    }
    Ok(())
}

fn map_sketch_transform_err(err: SketchError) -> CommandError {
    match err {
        SketchError::NonFiniteInput { field, .. } => CommandError::NonFiniteCoordinate { field },
        other => CommandError::InvalidSketchTransform {
            reason: other.to_string(),
        },
    }
}

/// Resolves custom TrueType/OpenType fonts from [`QueryContext::custom_fonts`], falling back to
/// loading on-disk custom font files relative to [`QueryContext::project_dir`] when needed.
fn resolve_custom_fonts<'a>(
    doc: &ProjectDocument,
    ctx: &'a QueryContext<'a>,
) -> Option<Cow<'a, CustomFontMap>> {
    if let Some(fonts) = ctx.custom_fonts {
        return Some(Cow::Borrowed(fonts));
    }
    if let Some(dir) = ctx.project_dir {
        let loaded = doc.load_custom_fonts(Some(dir));
        if !loaded.is_empty() {
            return Some(Cow::Owned(loaded));
        }
    }
    None
}

/// Resolves the parametric [`EvalContext`] (`stock_x`, `stock_y`, `stock_z`, display units) for
/// `sketch` anchored to its owning setup.
fn resolve_eval_context_for_sketch(
    doc: &ProjectDocument,
    sketch: &SketchLayer,
    ctx: &QueryContext<'_>,
) -> EvalContext {
    let target_id = sketch.anchor.setup_id();
    let setup_idx = doc
        .setups
        .iter()
        .position(|s| s.id == target_id)
        .or_else(|| (!doc.setups.is_empty()).then_some(0));

    if let Some(s_idx) = setup_idx {
        let cad = resolve_effective_cad_for_setup(doc, s_idx, ctx);
        if let Ok(resolved) =
            doc.setups[s_idx].resolve_with_sketches(&cad, &doc.sketches, doc.display_units)
        {
            return resolved.eval_context(doc.display_units);
        }
    }
    EvalContext::new(doc.display_units)
}

/// Canonical single finalizer for all D6 sketch mutations:
/// 1. Evaluates parametric expressions against the owning setup's [`EvalContext`],
/// 2. Rebuilds closed [`chip_sketch::PlanarVectorRegion`]s preserving `ctx.custom_fonts`,
/// 3. Marks all dependent operations + downstream Rest Machining + transitive carryover setups `Dirty`.
pub(crate) fn finalize_sketch_in_project(
    doc: &mut ProjectDocument,
    sketch_idx: usize,
    ctx: &QueryContext<'_>,
) -> (Vec<String>, Vec<String>) {
    let eval_ctx = resolve_eval_context_for_sketch(doc, &doc.sketches[sketch_idx], ctx);
    let fonts = resolve_custom_fonts(doc, ctx);
    let sk = &mut doc.sketches[sketch_idx];
    sk.reevaluate(&eval_ctx);
    sk.rebuild_regions(fonts.as_deref());
    let sk_id = sk.id.clone();
    mark_sketch_dependent_ops_dirty_with_carryover(doc, &sk_id)
}

/// Re-evaluates all sketches in `doc` using `ctx.custom_fonts` and marks all sketch-dependent
/// operations + Rest + transitive carryover setups dirty (shared by `UpdateProjectProperties` and
/// `RebuildSketches`).
pub(crate) fn reevaluate_all_sketches_and_dirty(
    doc: &mut ProjectDocument,
    ctx: &QueryContext<'_>,
) -> (Vec<String>, Vec<String>) {
    let mut inv_setups = Vec::new();
    let mut inv_ops = Vec::new();
    for idx in 0..doc.sketches.len() {
        let (s_ids, o_ids) = finalize_sketch_in_project(doc, idx, ctx);
        for s in s_ids {
            if !inv_setups.iter().any(|x| x == &s) {
                inv_setups.push(s);
            }
        }
        for o in o_ids {
            if !inv_ops.iter().any(|x| x == &o) {
                inv_ops.push(o);
            }
        }
    }
    (inv_setups, inv_ops)
}

pub(crate) fn handle_add_sketch(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    sketch: SketchLayer,
    initial_transform: Option<SketchTransform2D>,
    undo_label: Option<String>,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    let trimmed_name = validate_trimmed_name(&sketch.name, "sketch")?;
    validate_finite(sketch.cut_depth_default.value_mm, "cut_depth_default")?;
    validate_anchor(doc, &sketch.anchor)?;

    let mut candidate = sketch;
    candidate.name = trimmed_name;

    // Allocate collision-free sketch ID when empty, or reject duplicates.
    let trimmed_id = candidate.id.trim().to_string();
    if trimmed_id.is_empty() {
        candidate.id = next_unique_sketch_id(doc);
    } else {
        if doc.sketches.iter().any(|s| s.id == trimmed_id) {
            return Err(CommandError::DuplicateId {
                entity: "sketch",
                id: trimmed_id,
            });
        }
        candidate.id = trimmed_id;
    }

    // Validate all pre-populated entities and ensure unique entity IDs.
    let mut seen_ent_ids = BTreeSet::new();
    for idx in 0..candidate.entities.len() {
        validate_sketch_entity(&candidate.entities[idx].entity)?;
        let eid = candidate.entities[idx].id.trim().to_string();
        if eid.is_empty() {
            let prefix = default_prefix_for_entity(&candidate.entities[idx].entity);
            let mut n = idx + 1;
            let allocated = loop {
                let c = format!("{prefix}_{n}");
                if !seen_ent_ids.contains(&c) && !candidate.entities.iter().any(|e| e.id == c) {
                    break c;
                }
                n += 1;
            };
            candidate.entities[idx].id = allocated.clone();
            seen_ent_ids.insert(allocated);
        } else {
            if !seen_ent_ids.insert(eid.clone()) {
                return Err(CommandError::DuplicateId {
                    entity: "sketch entity",
                    id: eid,
                });
            }
            candidate.entities[idx].id = eid;
        }
    }

    let eval_ctx = resolve_eval_context_for_sketch(doc, &candidate, ctx);
    let fonts = resolve_custom_fonts(doc, ctx);
    candidate.reevaluate(&eval_ctx);

    let bounds_mm = if let Some(xform) = initial_transform {
        let aabb = candidate
            .transform_entities(&xform, fonts.as_deref())
            .map_err(map_sketch_transform_err)?;
        Some([aabb.min.x, aabb.min.y, aabb.max.x, aabb.max.y])
    } else {
        candidate.rebuild_regions(fonts.as_deref());
        candidate
            .bounding_box_2d_with_fonts(fonts.as_deref())
            .map(|b| [b.min.x, b.min.y, b.max.x, b.max.y])
    };

    let sketch_id = candidate.id.clone();
    let name = candidate.name.clone();
    let region_count = candidate.regions.len();
    let entity_count = candidate.entities.len();

    let label = undo_label.unwrap_or_else(|| format!("Add Sketch '{name}'"));
    history.record_before_edit(label, None, doc);
    doc.sketches.push(candidate);
    let sketch_idx = doc.sketches.len() - 1;

    Ok(CommandOutcome::SketchAdded {
        sketch_idx,
        sketch_id,
        name,
        region_count,
        entity_count,
        bounds_mm,
    })
}

pub(crate) fn handle_update_sketch_metadata(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    args: UpdateSketchMetadataArgs,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    validate_sketch_idx(doc, args.sketch_idx)?;
    if args.name.is_none()
        && args.visible.is_none()
        && args.cut_depth_default.is_none()
        && args.anchor.is_none()
    {
        return Err(CommandError::EmptyUpdate {
            command: "UpdateSketchMetadata",
        });
    }

    let validated_name = args
        .name
        .map(|n| validate_trimmed_name(&n, "sketch"))
        .transpose()?;
    if let Some(ref depth) = args.cut_depth_default {
        validate_finite(depth.value_mm, "cut_depth_default")?;
    }
    if let Some(ref anchor) = args.anchor {
        validate_anchor(doc, anchor)?;
    }

    let existing = &doc.sketches[args.sketch_idx];
    let name_changed = validated_name.as_ref().is_some_and(|n| n != &existing.name);
    let visible_changed = args.visible.is_some_and(|v| v != existing.visible);
    let depth_changed = args
        .cut_depth_default
        .as_ref()
        .is_some_and(|d| d != &existing.cut_depth_default);
    let anchor_changed = args.anchor.as_ref().is_some_and(|a| a != &existing.anchor);

    if !name_changed && !visible_changed && !depth_changed && !anchor_changed {
        return Ok(CommandOutcome::SketchMetadataUpdated {
            sketch_idx: args.sketch_idx,
            sketch_id: existing.id.clone(),
            changed: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    let default_label = if visible_changed && !name_changed && !depth_changed && !anchor_changed {
        "Toggle Sketch Visibility"
    } else if name_changed && !visible_changed && !depth_changed && !anchor_changed {
        "Rename Sketch"
    } else {
        "Update Sketch Properties"
    };
    let label = args.undo_label.unwrap_or_else(|| default_label.to_string());
    history.record_before_edit(label, args.undo_coalesce_key.as_deref(), doc);

    let sk = &mut doc.sketches[args.sketch_idx];
    if let Some(n) = validated_name {
        sk.name = n;
    }
    if let Some(v) = args.visible {
        sk.visible = v;
    }
    if let Some(d) = args.cut_depth_default {
        sk.cut_depth_default = d;
    }
    if let Some(a) = args.anchor {
        sk.anchor = a;
    }
    let sketch_id = sk.id.clone();

    let (inv_setups, inv_ops) = if anchor_changed || depth_changed {
        finalize_sketch_in_project(doc, args.sketch_idx, ctx)
    } else {
        (Vec::new(), Vec::new())
    };

    Ok(CommandOutcome::SketchMetadataUpdated {
        sketch_idx: args.sketch_idx,
        sketch_id,
        changed: true,
        invalidated_setup_ids: inv_setups,
        invalidated_op_ids: inv_ops,
    })
}

pub(crate) fn handle_duplicate_sketch(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    sketch_idx: usize,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    validate_sketch_idx(doc, sketch_idx)?;

    let mut copy = doc.sketches[sketch_idx].clone();
    copy.id = next_unique_sketch_id(doc);
    copy.name = format!("{} (Copy)", copy.name);

    let eval_ctx = resolve_eval_context_for_sketch(doc, &copy, ctx);
    let fonts = resolve_custom_fonts(doc, ctx);
    copy.reevaluate(&eval_ctx);
    copy.rebuild_regions(fonts.as_deref());

    let new_sketch_id = copy.id.clone();
    let new_name = copy.name.clone();
    let new_idx = sketch_idx + 1;

    history.record_before_edit("Duplicate Sketch Layer", None, doc);
    doc.sketches.insert(new_idx, copy);

    Ok(CommandOutcome::SketchDuplicated {
        source_idx: sketch_idx,
        new_idx,
        new_sketch_id,
        new_name,
    })
}

pub(crate) fn handle_remove_sketch(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    sketch_idx: usize,
) -> Result<CommandOutcome, CommandError> {
    validate_sketch_idx(doc, sketch_idx)?;

    history.record_before_edit("Remove Sketch Layer", None, doc);
    let removed = doc.sketches.remove(sketch_idx);
    let (inv_setups, inv_ops) = mark_sketch_dependent_ops_dirty_with_carryover(doc, &removed.id);

    Ok(CommandOutcome::SketchRemoved {
        removed_sketch_id: removed.id,
        removed_name: removed.name,
        remaining_sketches: doc.sketches.len(),
        invalidated_setup_ids: inv_setups,
        invalidated_op_ids: inv_ops,
    })
}

pub(crate) fn handle_reorder_sketch(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    from_idx: usize,
    to_slot: usize,
) -> Result<CommandOutcome, CommandError> {
    let count = validate_sketch_idx(doc, from_idx)?;
    validate_slot(to_slot, count)?;

    if to_slot == from_idx || to_slot == from_idx + 1 {
        return Ok(CommandOutcome::SketchReordered {
            from_idx,
            to_idx: from_idx,
            changed: false,
        });
    }

    history.record_before_edit("Reorder Sketch Layer", None, doc);
    let to_idx = move_sketch_to_slot_in_project(doc, from_idx, to_slot).unwrap_or(from_idx);

    Ok(CommandOutcome::SketchReordered {
        from_idx,
        to_idx,
        changed: true,
    })
}

pub(crate) fn handle_add_sketch_entity(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    sketch_idx: usize,
    insert: SketchEntityInsert,
    undo_label: Option<String>,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    validate_sketch_idx(doc, sketch_idx)?;

    let entry = match insert {
        SketchEntityInsert::Entry { entry } => {
            let mut candidate = *entry;
            validate_sketch_entity(&candidate.entity)?;
            let trimmed_name = validate_trimmed_name(&candidate.name, "sketch entity")?;
            candidate.name = trimmed_name;

            let trimmed_id = candidate.id.trim().to_string();
            if trimmed_id.is_empty() {
                let prefix = default_prefix_for_entity(&candidate.entity);
                candidate.id = next_unique_entity_id(&doc.sketches[sketch_idx], prefix);
            } else {
                if doc.sketches[sketch_idx]
                    .entities
                    .iter()
                    .any(|e| e.id == trimmed_id)
                {
                    return Err(CommandError::DuplicateId {
                        entity: "sketch entity",
                        id: trimmed_id,
                    });
                }
                candidate.id = trimmed_id;
            }
            candidate
        }
        SketchEntityInsert::Preset { spec, sub_layer } => {
            let sk = &doc.sketches[sketch_idx];
            let mut n = sk.entities.len() + 1;
            loop {
                let cand = create_default_sketch_entity(n, spec, sub_layer.as_deref());
                if !sk.entities.iter().any(|e| e.id == cand.id) {
                    break cand;
                }
                n += 1;
            }
        }
    };

    let entity_id = entry.id.clone();
    let label = undo_label.unwrap_or_else(|| format!("Add Sketch {}", entry.entity.kind_label()));
    history.record_before_edit(label, None, doc);

    doc.sketches[sketch_idx].entities.push(entry);
    let entity_idx = doc.sketches[sketch_idx].entities.len() - 1;
    let (inv_setups, inv_ops) = finalize_sketch_in_project(doc, sketch_idx, ctx);

    Ok(CommandOutcome::SketchEntityAdded {
        sketch_idx,
        sketch_id: doc.sketches[sketch_idx].id.clone(),
        entity_idx,
        entity_id,
        region_count: doc.sketches[sketch_idx].regions.len(),
        invalidated_setup_ids: inv_setups,
        invalidated_op_ids: inv_ops,
    })
}

pub(crate) fn handle_update_sketch_entity(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    args: UpdateSketchEntityArgs,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    validate_entity_idx(doc, args.sketch_idx, args.entity_idx)?;
    if args.id.is_none()
        && args.name.is_none()
        && args.sub_layer.is_none()
        && args.is_construction.is_none()
        && args.entity.is_none()
    {
        return Err(CommandError::EmptyUpdate {
            command: "UpdateSketchEntity",
        });
    }

    let existing = &doc.sketches[args.sketch_idx].entities[args.entity_idx];
    let mut updated = existing.clone();

    if let Some(raw_id) = args.id {
        let trimmed_id = validate_trimmed_id(&raw_id, "sketch entity")?;
        if trimmed_id != existing.id
            && doc.sketches[args.sketch_idx]
                .entities
                .iter()
                .enumerate()
                .any(|(i, e)| i != args.entity_idx && e.id == trimmed_id)
        {
            return Err(CommandError::DuplicateId {
                entity: "sketch entity",
                id: trimmed_id,
            });
        }
        updated.id = trimmed_id;
    }

    if let Some(raw_name) = args.name {
        updated.name = validate_trimmed_name(&raw_name, "sketch entity")?;
    }

    if let Some(sub) = args.sub_layer {
        updated.sub_layer = sub.and_then(|s| {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        });
    }

    if let Some(is_c) = args.is_construction {
        updated.is_construction = is_c;
    }

    if let Some(ent) = args.entity {
        validate_sketch_entity(&ent)?;
        updated.entity = *ent;
    }

    if &updated == existing {
        return Ok(CommandOutcome::SketchEntityUpdated {
            sketch_idx: args.sketch_idx,
            sketch_id: doc.sketches[args.sketch_idx].id.clone(),
            entity_idx: args.entity_idx,
            entity_id: existing.id.clone(),
            changed: false,
            region_count: doc.sketches[args.sketch_idx].regions.len(),
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    let affects_geometry = updated.id != existing.id
        || updated.sub_layer != existing.sub_layer
        || updated.is_construction != existing.is_construction
        || updated.entity != existing.entity;

    let label = args
        .undo_label
        .unwrap_or_else(|| "Update Sketch Entity".to_string());
    history.record_before_edit(label, args.undo_coalesce_key.as_deref(), doc);

    let entity_id = updated.id.clone();
    doc.sketches[args.sketch_idx].entities[args.entity_idx] = updated;

    let (inv_setups, inv_ops) = if affects_geometry {
        finalize_sketch_in_project(doc, args.sketch_idx, ctx)
    } else {
        (Vec::new(), Vec::new())
    };

    Ok(CommandOutcome::SketchEntityUpdated {
        sketch_idx: args.sketch_idx,
        sketch_id: doc.sketches[args.sketch_idx].id.clone(),
        entity_idx: args.entity_idx,
        entity_id,
        changed: true,
        region_count: doc.sketches[args.sketch_idx].regions.len(),
        invalidated_setup_ids: inv_setups,
        invalidated_op_ids: inv_ops,
    })
}

pub(crate) struct MoveSketchEntityArgs {
    pub sketch_idx: usize,
    pub entity_idx: usize,
    pub dx: f64,
    pub dy: f64,
    pub undo_label: Option<String>,
    pub undo_coalesce_key: Option<String>,
}

pub(crate) fn handle_move_sketch_entity(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    args: MoveSketchEntityArgs,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    let MoveSketchEntityArgs {
        sketch_idx,
        entity_idx,
        dx,
        dy,
        undo_label,
        undo_coalesce_key,
    } = args;
    validate_entity_idx(doc, sketch_idx, entity_idx)?;
    validate_finite(dx, "dx")?;
    validate_finite(dy, "dy")?;

    let sketch_id = doc.sketches[sketch_idx].id.clone();
    let entity_id = doc.sketches[sketch_idx].entities[entity_idx].id.clone();

    if dx == 0.0 && dy == 0.0 {
        return Ok(CommandOutcome::SketchEntityMoved {
            sketch_idx,
            sketch_id,
            entity_idx,
            entity_id,
            changed: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    let label = undo_label.unwrap_or_else(|| "Move Sketch Entity".to_string());
    history.record_before_edit(label, undo_coalesce_key.as_deref(), doc);

    match &mut doc.sketches[sketch_idx].entities[entity_idx].entity {
        SketchEntity::Rectangle { x, y, .. } | SketchEntity::Slot { x, y, .. } => {
            *x = ParamLength::from_mm(x.value_mm + dx);
            *y = ParamLength::from_mm(y.value_mm + dy);
        }
        SketchEntity::Circle {
            center_x,
            center_y,
            center_xy,
            ..
        } => {
            // Normalize legacy `center_xy` into canonical parametric `center_x`/`center_y`.
            let base = center_xy
                .take()
                .unwrap_or_else(|| DVec2::new(center_x.value_mm, center_y.value_mm));
            *center_x = ParamLength::from_mm(base.x + dx);
            *center_y = ParamLength::from_mm(base.y + dy);
        }
        SketchEntity::RegularPolygon {
            center_x, center_y, ..
        } => {
            *center_x = ParamLength::from_mm(center_x.value_mm + dx);
            *center_y = ParamLength::from_mm(center_y.value_mm + dy);
        }
        SketchEntity::Polyline {
            translate_x,
            translate_y,
            ..
        } => {
            *translate_x = ParamLength::from_mm(translate_x.value_mm + dx);
            *translate_y = ParamLength::from_mm(translate_y.value_mm + dy);
        }
        SketchEntity::Text(spec) => {
            spec.x = ParamLength::from_mm(spec.x.value_mm + dx);
            spec.y = ParamLength::from_mm(spec.y.value_mm + dy);
        }
        SketchEntity::PointPattern(PointPatternSpec::BoltCircle {
            center_x, center_y, ..
        }) => {
            *center_x = ParamLength::from_mm(center_x.value_mm + dx);
            *center_y = ParamLength::from_mm(center_y.value_mm + dy);
        }
        SketchEntity::PointPattern(PointPatternSpec::LinearGrid {
            origin_x, origin_y, ..
        }) => {
            *origin_x = ParamLength::from_mm(origin_x.value_mm + dx);
            *origin_y = ParamLength::from_mm(origin_y.value_mm + dy);
        }
        SketchEntity::PointPattern(PointPatternSpec::Single { x, y, .. }) => {
            *x = ParamLength::from_mm(x.value_mm + dx);
            *y = ParamLength::from_mm(y.value_mm + dy);
        }
    }

    let (inv_setups, inv_ops) = finalize_sketch_in_project(doc, sketch_idx, ctx);

    Ok(CommandOutcome::SketchEntityMoved {
        sketch_idx,
        sketch_id,
        entity_idx,
        entity_id,
        changed: true,
        invalidated_setup_ids: inv_setups,
        invalidated_op_ids: inv_ops,
    })
}

pub(crate) fn handle_duplicate_sketch_entity(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    sketch_idx: usize,
    entity_idx: usize,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    validate_entity_idx(doc, sketch_idx, entity_idx)?;

    let mut copy = doc.sketches[sketch_idx].entities[entity_idx].clone();
    let base_id = copy.id.clone();
    let mut n = doc.sketches[sketch_idx].entities.len() + 1;
    copy.id = loop {
        let cand = format!("{base_id}_copy_{n}");
        if !doc.sketches[sketch_idx]
            .entities
            .iter()
            .any(|e| e.id == cand)
        {
            break cand;
        }
        n += 1;
    };
    copy.name = format!("{} (Copy)", copy.name);

    let new_entity_id = copy.id.clone();
    let new_idx = entity_idx + 1;

    history.record_before_edit("Duplicate Sketch Entity", None, doc);
    doc.sketches[sketch_idx].entities.insert(new_idx, copy);
    let (inv_setups, inv_ops) = finalize_sketch_in_project(doc, sketch_idx, ctx);

    Ok(CommandOutcome::SketchEntityDuplicated {
        sketch_idx,
        sketch_id: doc.sketches[sketch_idx].id.clone(),
        source_idx: entity_idx,
        new_idx,
        new_entity_id,
        invalidated_setup_ids: inv_setups,
        invalidated_op_ids: inv_ops,
    })
}

pub(crate) fn handle_remove_sketch_entity(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    sketch_idx: usize,
    entity_idx: usize,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    validate_entity_idx(doc, sketch_idx, entity_idx)?;

    history.record_before_edit("Remove Sketch Entity", None, doc);
    let removed = doc.sketches[sketch_idx].entities.remove(entity_idx);
    let (inv_setups, inv_ops) = finalize_sketch_in_project(doc, sketch_idx, ctx);

    Ok(CommandOutcome::SketchEntityRemoved {
        sketch_idx,
        sketch_id: doc.sketches[sketch_idx].id.clone(),
        removed_entity_id: removed.id,
        remaining_entities: doc.sketches[sketch_idx].entities.len(),
        invalidated_setup_ids: inv_setups,
        invalidated_op_ids: inv_ops,
    })
}

pub(crate) fn handle_reorder_sketch_entity(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    sketch_idx: usize,
    from_idx: usize,
    to_slot: usize,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    let count = validate_entity_idx(doc, sketch_idx, from_idx)?;
    validate_slot(to_slot, count)?;

    let sketch_id = doc.sketches[sketch_idx].id.clone();
    if to_slot == from_idx || to_slot == from_idx + 1 {
        return Ok(CommandOutcome::SketchEntityReordered {
            sketch_idx,
            sketch_id,
            from_idx,
            to_idx: from_idx,
            changed: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    let to_idx = if to_slot > from_idx {
        to_slot - 1
    } else {
        to_slot
    };

    history.record_before_edit("Reorder Sketch Entity", None, doc);
    let moved = doc.sketches[sketch_idx].entities.remove(from_idx);
    doc.sketches[sketch_idx].entities.insert(to_idx, moved);
    let (inv_setups, inv_ops) = finalize_sketch_in_project(doc, sketch_idx, ctx);

    Ok(CommandOutcome::SketchEntityReordered {
        sketch_idx,
        sketch_id,
        from_idx,
        to_idx,
        changed: true,
        invalidated_setup_ids: inv_setups,
        invalidated_op_ids: inv_ops,
    })
}

pub(crate) fn handle_transform_sketch_layer(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    sketch_idx: usize,
    transform: SketchTransform2D,
    undo_label: Option<String>,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    validate_sketch_idx(doc, sketch_idx)?;

    let mut candidate = doc.sketches[sketch_idx].clone();
    let eval_ctx = resolve_eval_context_for_sketch(doc, &candidate, ctx);
    let fonts = resolve_custom_fonts(doc, ctx);
    candidate.reevaluate(&eval_ctx);

    let aabb = candidate
        .transform_entities(&transform, fonts.as_deref())
        .map_err(map_sketch_transform_err)?;

    let sketch_id = candidate.id.clone();
    let entity_count = candidate.entities.len();
    let region_count = candidate.regions.len();

    let label = undo_label.unwrap_or_else(|| "Transform Sketch Layer".to_string());
    history.record_before_edit(label, None, doc);
    doc.sketches[sketch_idx] = candidate;
    let (inv_setups, inv_ops) = mark_sketch_dependent_ops_dirty_with_carryover(doc, &sketch_id);

    Ok(CommandOutcome::SketchLayerTransformed {
        sketch_idx,
        sketch_id,
        entity_count,
        region_count,
        bounds_mm: [aabb.min.x, aabb.min.y, aabb.max.x, aabb.max.y],
        invalidated_setup_ids: inv_setups,
        invalidated_op_ids: inv_ops,
    })
}

pub(crate) fn handle_rebuild_sketches(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    sketch_idx: Option<usize>,
    undo_label: Option<String>,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    let target_indices: Vec<usize> = match sketch_idx {
        Some(idx) => {
            validate_sketch_idx(doc, idx)?;
            vec![idx]
        }
        None => (0..doc.sketches.len()).collect(),
    };

    if target_indices.is_empty() {
        return Ok(CommandOutcome::SketchesRebuilt {
            rebuilt_sketch_ids: Vec::new(),
            total_entity_count: 0,
            total_region_count: 0,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    let mut candidate = doc.clone();
    let mut rebuilt_sketch_ids = Vec::with_capacity(target_indices.len());
    let mut total_entity_count = 0usize;
    let mut total_region_count = 0usize;
    let mut inv_setups = Vec::new();
    let mut inv_ops = Vec::new();

    for idx in target_indices {
        let (s_ids, o_ids) = finalize_sketch_in_project(&mut candidate, idx, ctx);
        let sk = &candidate.sketches[idx];
        rebuilt_sketch_ids.push(sk.id.clone());
        total_entity_count += sk.entities.len();
        total_region_count += sk.regions.len();
        for s in s_ids {
            if !inv_setups.iter().any(|x| x == &s) {
                inv_setups.push(s);
            }
        }
        for o in o_ids {
            if !inv_ops.iter().any(|x| x == &o) {
                inv_ops.push(o);
            }
        }
    }

    if candidate != *doc {
        let label = undo_label.unwrap_or_else(|| "Rebuild Sketches".to_string());
        history.record_before_edit(label, None, doc);
        *doc = candidate;
    }

    Ok(CommandOutcome::SketchesRebuilt {
        rebuilt_sketch_ids,
        total_entity_count,
        total_region_count,
        invalidated_setup_ids: inv_setups,
        invalidated_op_ids: inv_ops,
    })
}
