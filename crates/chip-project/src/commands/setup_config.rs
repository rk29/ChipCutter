//! D1 Setup Configuration command handlers (`ConfigureSetupStock`, `ConfigureSetupWcs`,
//! `ConfigureSetupRotary`, `SetSetupPostProfile`, `SetSetupTargetBodies`, `SetSetupCarryover`).

use std::collections::BTreeSet;

use chip_cad::BodyId;
use chip_cam::{
    FixedBoxAxisAlign, FixedBoxXyAlign, FixedBoxZAlign, FixtureKind, RotaryConfig, SetupHeights,
    StockConfig, StockTransform, WcsConfig, WcsOrientationMode, WcsOriginMode, WorkOffsetSlot,
};

use crate::{
    commands::{
        CommandError, CommandOutcome, validate_finite, validate_setup_idx, validate_trimmed_id,
        validate_trimmed_name,
    },
    document::ProjectDocument,
    history::UndoHistory,
};

fn validate_non_negative_stock_len(val: f64, field: &'static str) -> Result<(), CommandError> {
    validate_finite(val, field)?;
    if val < 0.0 {
        return Err(CommandError::InvalidStockConfig {
            reason: format!("{field} must be >= 0.0 mm (got {val})"),
        });
    }
    Ok(())
}

fn validate_positive_stock_len(val: f64, field: &'static str) -> Result<(), CommandError> {
    validate_finite(val, field)?;
    if val <= 0.0 {
        return Err(CommandError::InvalidStockConfig {
            reason: format!("{field} must be > 0.0 mm (got {val})"),
        });
    }
    Ok(())
}

fn validate_fixed_axis_align(
    align: &FixedBoxAxisAlign,
    field: &'static str,
) -> Result<(), CommandError> {
    match align {
        FixedBoxAxisAlign::Center => Ok(()),
        FixedBoxAxisAlign::OffsetFromMin { offset }
        | FixedBoxAxisAlign::OffsetFromMax { offset } => validate_finite(offset.value_mm, field),
    }
}

fn validate_stock_config(stock: &StockConfig) -> Result<(), CommandError> {
    match stock {
        StockConfig::RelativeBox {
            side_pos_x,
            side_neg_x,
            side_pos_y,
            side_neg_y,
            top_offset_z,
            bottom_offset_z,
            sheet_thickness_z,
            round_increment_mm,
            ..
        } => {
            validate_non_negative_stock_len(side_pos_x.value_mm, "stock.side_pos_x")?;
            validate_non_negative_stock_len(side_neg_x.value_mm, "stock.side_neg_x")?;
            validate_non_negative_stock_len(side_pos_y.value_mm, "stock.side_pos_y")?;
            validate_non_negative_stock_len(side_neg_y.value_mm, "stock.side_neg_y")?;
            validate_non_negative_stock_len(top_offset_z.value_mm, "stock.top_offset_z")?;
            validate_non_negative_stock_len(bottom_offset_z.value_mm, "stock.bottom_offset_z")?;
            validate_positive_stock_len(sheet_thickness_z.value_mm, "stock.sheet_thickness_z")?;
            if let Some(inc) = *round_increment_mm {
                validate_positive_stock_len(inc, "stock.round_increment_mm")?;
            }
        }
        StockConfig::FixedBox {
            width_x,
            depth_y,
            height_z,
            xy_align,
            z_align,
        } => {
            validate_positive_stock_len(width_x.value_mm, "stock.width_x")?;
            validate_positive_stock_len(depth_y.value_mm, "stock.depth_y")?;
            validate_positive_stock_len(height_z.value_mm, "stock.height_z")?;
            match xy_align {
                FixedBoxXyAlign::CenterXy => {}
                FixedBoxXyAlign::OffsetFromFrontLeft { dx, dy } => {
                    validate_finite(dx.value_mm, "stock.xy_align.dx")?;
                    validate_finite(dy.value_mm, "stock.xy_align.dy")?;
                }
                FixedBoxXyAlign::PerAxis { x, y } => {
                    validate_fixed_axis_align(x, "stock.xy_align.x")?;
                    validate_fixed_axis_align(y, "stock.xy_align.y")?;
                }
            }
            match z_align {
                FixedBoxZAlign::CenterZ => {}
                FixedBoxZAlign::OffsetFromTop { top_allowance } => {
                    validate_finite(top_allowance.value_mm, "stock.z_align.top_allowance")?;
                }
                FixedBoxZAlign::OffsetFromBottom { bottom_allowance } => {
                    validate_finite(bottom_allowance.value_mm, "stock.z_align.bottom_allowance")?;
                }
            }
        }
        StockConfig::RelativeCylinder {
            radial_offset,
            top_offset,
            bottom_offset,
            ..
        } => {
            validate_non_negative_stock_len(radial_offset.value_mm, "stock.radial_offset")?;
            validate_non_negative_stock_len(top_offset.value_mm, "stock.top_offset")?;
            validate_non_negative_stock_len(bottom_offset.value_mm, "stock.bottom_offset")?;
        }
        StockConfig::FixedCylinder {
            diameter,
            length,
            axial_top_offset,
            ..
        } => {
            validate_positive_stock_len(diameter.value_mm, "stock.diameter")?;
            validate_positive_stock_len(length.value_mm, "stock.length")?;
            validate_finite(axial_top_offset.value_mm, "stock.axial_top_offset")?;
        }
    }
    Ok(())
}

fn validate_stock_transform(tr: &StockTransform) -> Result<(), CommandError> {
    for (field, v) in [
        ("stock_transform.rotate_deg[0]", tr.rotate_deg[0]),
        ("stock_transform.rotate_deg[1]", tr.rotate_deg[1]),
        ("stock_transform.rotate_deg[2]", tr.rotate_deg[2]),
        ("stock_transform.translate_mm[0]", tr.translate_mm[0]),
        ("stock_transform.translate_mm[1]", tr.translate_mm[1]),
        ("stock_transform.translate_mm[2]", tr.translate_mm[2]),
    ] {
        validate_finite(v, field)?;
    }
    tr.validate().map_err(|e| CommandError::InvalidStockConfig {
        reason: e.to_string(),
    })
}

pub(crate) fn handle_configure_setup_stock(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    stock: Option<StockConfig>,
    stock_transform: Option<StockTransform>,
) -> Result<CommandOutcome, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    if stock.is_none() && stock_transform.is_none() {
        return Err(CommandError::EmptyUpdate {
            command: "ConfigureSetupStock",
        });
    }
    if let Some(ref st) = stock {
        validate_stock_config(st)?;
    }
    if let Some(ref tr) = stock_transform {
        validate_stock_transform(tr)?;
    }

    let setup_id = doc.setups[setup_idx].id.clone();
    let stock_changed = stock
        .as_ref()
        .is_some_and(|st| *st != doc.setups[setup_idx].stock);
    let transform_changed = stock_transform
        .as_ref()
        .is_some_and(|tr| *tr != doc.setups[setup_idx].stock_transform);
    if !stock_changed && !transform_changed {
        return Ok(CommandOutcome::SetupStockConfigured {
            setup_idx,
            setup_id,
            changed: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    history.record_before_edit("Configure Setup Stock", None, doc);
    if let Some(st) = stock {
        doc.setups[setup_idx].stock = st;
    }
    if let Some(tr) = stock_transform {
        doc.setups[setup_idx].stock_transform = tr;
    }
    let (invalidated_setup_ids, invalidated_op_ids) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);
    Ok(CommandOutcome::SetupStockConfigured {
        setup_idx,
        setup_id,
        changed: true,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn handle_configure_setup_wcs(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    wcs_slot: Option<WorkOffsetSlot>,
    wcs: Option<WcsConfig>,
    heights: Option<SetupHeights>,
    emit_probe_datum_macro: Option<bool>,
) -> Result<CommandOutcome, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    if wcs_slot.is_none() && wcs.is_none() && heights.is_none() && emit_probe_datum_macro.is_none()
    {
        return Err(CommandError::EmptyUpdate {
            command: "ConfigureSetupWcs",
        });
    }

    let setup = &doc.setups[setup_idx];
    let setup_id = setup.id.clone();

    if let Some(ref w) = wcs {
        validate_finite(
            w.additional_offset_wcs[0].value_mm,
            "wcs.additional_offset_wcs[0]",
        )?;
        validate_finite(
            w.additional_offset_wcs[1].value_mm,
            "wcs.additional_offset_wcs[1]",
        )?;
        validate_finite(
            w.additional_offset_wcs[2].value_mm,
            "wcs.additional_offset_wcs[2]",
        )?;
        let extra_z = match &w.orientation {
            WcsOrientationMode::ModelOrientation {
                extra_z_rot_deg, ..
            }
            | WcsOrientationMode::SelectZAndX {
                extra_z_rot_deg, ..
            }
            | WcsOrientationMode::SelectXYPlane {
                extra_z_rot_deg, ..
            } => *extra_z_rot_deg,
        };
        validate_finite(extra_z, "wcs.orientation.extra_z_rot_deg")?;

        if let WcsOriginMode::FixtureDatumPin {
            fixture_id, pin_id, ..
        } = &w.origin
        {
            let pin_found = setup.fixtures.iter().any(|f| {
                f.id == *fixture_id
                    && matches!(
                        &f.kind,
                        FixtureKind::FixturePlate { pins, .. }
                            if pins.iter().any(|p| p.id == *pin_id)
                    )
            });
            if !pin_found {
                return Err(CommandError::FixturePinNotFound {
                    setup_id,
                    fixture_id: fixture_id.clone(),
                    pin_id: pin_id.clone(),
                });
            }
        }
    }

    if let Some(ref h) = heights {
        validate_finite(h.clearance.offset.value_mm, "heights.clearance.offset")?;
        validate_finite(h.retract.offset.value_mm, "heights.retract.offset")?;
        validate_finite(
            h.default_feed_offset.value_mm,
            "heights.default_feed_offset",
        )?;
    }

    let slot_changed = wcs_slot.is_some_and(|s| s != setup.wcs_slot);
    let wcs_changed = wcs.as_ref().is_some_and(|w| *w != setup.wcs);
    let heights_changed = heights.as_ref().is_some_and(|h| *h != setup.heights);
    let emit_changed = emit_probe_datum_macro.is_some_and(|e| e != setup.emit_probe_datum_macro);
    if !slot_changed && !wcs_changed && !heights_changed && !emit_changed {
        return Ok(CommandOutcome::SetupWcsConfigured {
            setup_idx,
            setup_id,
            wcs_slot: setup.wcs_slot,
            changed: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    history.record_before_edit("Configure Setup WCS", None, doc);
    if let Some(slot) = wcs_slot {
        doc.setups[setup_idx].wcs_slot = slot;
    }
    if let Some(w) = wcs {
        doc.setups[setup_idx].wcs = w;
    }
    if let Some(h) = heights {
        doc.setups[setup_idx].heights = h;
    }
    if let Some(emit) = emit_probe_datum_macro {
        doc.setups[setup_idx].emit_probe_datum_macro = emit;
    }

    let final_slot = doc.setups[setup_idx].wcs_slot;
    let geometry_or_datum_changed = slot_changed || wcs_changed || heights_changed;
    let (invalidated_setup_ids, invalidated_op_ids) = if geometry_or_datum_changed {
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx)
    } else {
        (Vec::new(), Vec::new())
    };
    Ok(CommandOutcome::SetupWcsConfigured {
        setup_idx,
        setup_id,
        wcs_slot: final_slot,
        changed: true,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

fn validate_rotary_config(rotary: &RotaryConfig) -> Result<(), CommandError> {
    validate_finite(
        rotary.center_offset_wcs[0].value_mm,
        "rotary.center_offset_wcs[0]",
    )?;
    validate_finite(
        rotary.center_offset_wcs[1].value_mm,
        "rotary.center_offset_wcs[1]",
    )?;
    validate_finite(rotary.chuck_diameter.value_mm, "rotary.chuck_diameter")?;
    if rotary.chuck_diameter.value_mm <= 0.0 {
        return Err(CommandError::InvalidRotaryConfig {
            reason: format!(
                "rotary.chuck_diameter must be > 0.0 mm (got {})",
                rotary.chuck_diameter.value_mm
            ),
        });
    }
    validate_finite(rotary.chuck_length.value_mm, "rotary.chuck_length")?;
    if rotary.chuck_length.value_mm <= 0.0 {
        return Err(CommandError::InvalidRotaryConfig {
            reason: format!(
                "rotary.chuck_length must be > 0.0 mm (got {})",
                rotary.chuck_length.value_mm
            ),
        });
    }
    validate_finite(
        rotary.clearance_radial_offset.value_mm,
        "rotary.clearance_radial_offset",
    )?;
    if rotary.clearance_radial_offset.value_mm <= 0.0 {
        return Err(CommandError::InvalidRotaryConfig {
            reason: format!(
                "rotary.clearance_radial_offset must be > 0.0 mm (got {})",
                rotary.clearance_radial_offset.value_mm
            ),
        });
    }
    if let Some(ch) = rotary.axis_letter_override
        && !matches!(ch.to_ascii_uppercase(), 'A'..='C')
    {
        return Err(CommandError::InvalidRotaryConfig {
            reason: format!("rotary.axis_letter_override must be 'A', 'B', or 'C' (got '{ch}')"),
        });
    }
    Ok(())
}

pub(crate) fn handle_configure_setup_rotary(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    rotary: RotaryConfig,
) -> Result<CommandOutcome, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    validate_rotary_config(&rotary)?;

    let setup_id = doc.setups[setup_idx].id.clone();
    let mode = rotary.mode;
    if doc.setups[setup_idx].rotary == rotary {
        return Ok(CommandOutcome::SetupRotaryConfigured {
            setup_idx,
            setup_id,
            mode,
            changed: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    history.record_before_edit("Configure Setup Rotary", None, doc);
    doc.setups[setup_idx].rotary = rotary;
    doc.setups[setup_idx].sync_rotary_fixtures_from_rotary();
    let (invalidated_setup_ids, invalidated_op_ids) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);
    Ok(CommandOutcome::SetupRotaryConfigured {
        setup_idx,
        setup_id,
        mode,
        changed: true,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_set_setup_post_profile(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    post_profile: String,
    post_profile_file: Option<String>,
) -> Result<CommandOutcome, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    let setup_id = doc.setups[setup_idx].id.clone();

    let new_ref = match post_profile_file {
        Some(file_path) => {
            if !post_profile.trim().is_empty() {
                return Err(CommandError::ProfileRef(
                    chip_tools::ProfileRefError::AmbiguousPostReference {
                        context: format!("setup '{setup_id}'"),
                        preset_id: post_profile,
                        file_path,
                    },
                ));
            }
            chip_tools::PostProfileRef::file(&file_path)?
        }
        None => {
            let trimmed = validate_trimmed_name(&post_profile, "post profile")?;
            chip_tools::PostProfileRef::preset_id(&trimmed)?
        }
    };

    let old_post_profile = doc.setups[setup_idx]
        .post_profile_file
        .clone()
        .unwrap_or_else(|| doc.setups[setup_idx].post_profile.clone());
    let new_post_label = new_ref.as_str().to_string();
    let unchanged = match &new_ref {
        chip_tools::PostProfileRef::PresetId(id) => {
            doc.setups[setup_idx].post_profile_file.is_none()
                && doc.setups[setup_idx].post_profile == *id
        }
        chip_tools::PostProfileRef::File(path) => {
            doc.setups[setup_idx].post_profile.is_empty()
                && doc.setups[setup_idx].post_profile_file.as_deref() == Some(path.as_str())
        }
    };
    if unchanged {
        return Ok(CommandOutcome::SetupPostProfileUpdated {
            setup_idx,
            setup_id,
            old_post_profile,
            new_post_profile: new_post_label,
            changed: false,
        });
    }
    history.record_before_edit("Change Post Profile", None, doc);
    doc.setups[setup_idx].set_post_profile_ref(new_ref)?;
    Ok(CommandOutcome::SetupPostProfileUpdated {
        setup_idx,
        setup_id,
        old_post_profile,
        new_post_profile: new_post_label,
        changed: true,
    })
}

pub(crate) fn handle_set_setup_target_bodies(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    mut target_bodies: Vec<BodyId>,
) -> Result<CommandOutcome, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    target_bodies.sort_by_key(|b| b.0);
    target_bodies.dedup();
    let setup_id = doc.setups[setup_idx].id.clone();
    if doc.setups[setup_idx].target_bodies == target_bodies {
        return Ok(CommandOutcome::SetupTargetBodiesUpdated {
            setup_idx,
            setup_id,
            target_bodies,
            changed: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }
    history.record_before_edit("Set Setup Target Bodies", None, doc);
    doc.setups[setup_idx].target_bodies = target_bodies.clone();
    let (invalidated_setup_ids, invalidated_op_ids) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);
    Ok(CommandOutcome::SetupTargetBodiesUpdated {
        setup_idx,
        setup_id,
        target_bodies,
        changed: true,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_set_setup_carryover(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    carryover_from_setup_id: Option<String>,
) -> Result<CommandOutcome, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    let setup_id = doc.setups[setup_idx].id.clone();

    let normalized = match carryover_from_setup_id {
        None => None,
        Some(raw) => {
            let src_id = validate_trimmed_id(&raw, "setup")?;
            if src_id == setup_id {
                return Err(CommandError::CarryoverCycle {
                    setup_id,
                    source_setup_id: src_id,
                });
            }
            if !doc.setups.iter().any(|s| s.id == src_id) {
                return Err(CommandError::UnknownSetupId { setup_id: src_id });
            }
            // Walk upstream chain from `src_id` to detect transitive cycles.
            let mut visited = BTreeSet::new();
            let mut cursor = Some(src_id.as_str());
            while let Some(cur) = cursor {
                if cur == setup_id {
                    return Err(CommandError::CarryoverCycle {
                        setup_id,
                        source_setup_id: src_id,
                    });
                }
                if !visited.insert(cur) {
                    break;
                }
                cursor = doc
                    .setups
                    .iter()
                    .find(|s| s.id == cur)
                    .and_then(|s| s.carryover_from_setup_id.as_deref());
            }
            Some(src_id)
        }
    };

    if doc.setups[setup_idx].carryover_from_setup_id == normalized {
        return Ok(CommandOutcome::SetupCarryoverUpdated {
            setup_idx,
            setup_id,
            carryover_from_setup_id: normalized,
            changed: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    history.record_before_edit("Set Setup Stock Carryover", None, doc);
    doc.setups[setup_idx].carryover_from_setup_id = normalized.clone();
    let (invalidated_setup_ids, invalidated_op_ids) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);
    Ok(CommandOutcome::SetupCarryoverUpdated {
        setup_idx,
        setup_id,
        carryover_from_setup_id: normalized,
        changed: true,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

#[cfg(test)]
#[path = "setup_config_tests.rs"]
mod tests;
