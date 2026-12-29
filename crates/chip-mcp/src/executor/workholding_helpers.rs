//! Shared workholding fixture parsers and telemetry formatters for `chip-mcp`.

use chip_cam::{
    Block123Layout, Block123Orientation, Block123Standard, FixtureBody, FixtureKind,
    FixturePlateClamp, FixturePlatePreset, FixtureZRef, InceptionJawMode, ParallelsPreset,
    ParallelsSpec, PinWcsZDatum, ResolvedStockGeometry, RotaryChuckKind, RotaryFixturePreset,
    RotaryJawOrientation, Setup, VBlockAxis, VBlockSeatMode, VBlockStockProfile, ViseClampAxis,
    VisePreset,
};
use chip_math::{DVec2, ParamLength};
use chip_project::{ProjectDocument, SoftJawBoltPattern};
use serde_json::{Value, json};

use super::{arg_bool, arg_f64, arg_str, arg_u32, arg_usize, arg_vec3, req_str};

pub(crate) fn require_positive_mm(field: &str, val: f64) -> Result<f64, String> {
    if !val.is_finite() || val <= 0.0 {
        return Err(format!(
            "invalid {field} '{val}'; expected a finite number > 0"
        ));
    }
    Ok(val)
}

pub(crate) fn require_non_negative_mm(field: &str, val: f64) -> Result<f64, String> {
    if !val.is_finite() || val < 0.0 {
        return Err(format!(
            "invalid {field} '{val}'; expected a finite number >= 0"
        ));
    }
    Ok(val)
}

pub(crate) fn require_finite(field: &str, val: f64) -> Result<f64, String> {
    if !val.is_finite() {
        return Err(format!("invalid {field} '{val}'; expected a finite number"));
    }
    Ok(val)
}

pub(crate) fn parse_pin_z_datum(raw: &str) -> Result<PinWcsZDatum, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "stock_top" | "stocktop" | "top_of_part" | "part_top" => Ok(PinWcsZDatum::StockTop),
        "plate_top" | "platetop" | "top_of_plate" => Ok(PinWcsZDatum::PlateTop),
        "pin_top" | "pintop" | "top_of_pin" => Ok(PinWcsZDatum::PinTop),
        "stock_bottom" | "stockbottom" | "bottom_of_part" | "part_bottom" => {
            Ok(PinWcsZDatum::StockBottom)
        }
        other => Err(format!(
            "invalid z_datum '{other}'; expected 'stock_top', 'plate_top', 'pin_top', 'stock_bottom', 'top_of_plate', 'top_of_part', 'bottom_of_part', or 'top_of_pin'"
        )),
    }
}

pub(crate) fn fixture_z_ref_str(z_ref: FixtureZRef) -> &'static str {
    match z_ref {
        FixtureZRef::StockTop => "stock_top",
        FixtureZRef::StockBottom => "stock_bottom",
        FixtureZRef::WcsOrigin => "wcs_origin",
    }
}

pub(crate) fn parse_fixture_z_ref(raw: &str) -> Result<FixtureZRef, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "stock_top" | "top" => Ok(FixtureZRef::StockTop),
        "stock_bottom" | "bottom" => Ok(FixtureZRef::StockBottom),
        "wcs_origin" | "wcs_z0" | "wcs" | "origin" => Ok(FixtureZRef::WcsOrigin),
        other => Err(format!(
            "invalid z_ref '{other}'; expected 'stock_bottom', 'stock_top', or 'wcs_origin'"
        )),
    }
}

pub(crate) fn vblock_seat_mode_str(mode: VBlockSeatMode) -> &'static str {
    match mode {
        VBlockSeatMode::AutoSeatStock => "auto_seat_stock",
        VBlockSeatMode::ExplicitZ => "explicit_z",
    }
}

pub(crate) fn parse_vblock_seat_mode(raw: &str) -> Result<VBlockSeatMode, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "auto" | "auto_seat_stock" | "auto_seat" => Ok(VBlockSeatMode::AutoSeatStock),
        "explicit_z" | "explicit" => Ok(VBlockSeatMode::ExplicitZ),
        other => Err(format!(
            "invalid seat_mode '{other}'; expected 'auto_seat_stock' or 'explicit_z'"
        )),
    }
}

pub(crate) fn parse_vise_preset(raw: &str) -> Result<VisePreset, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "generic" | "standard" | "custom" | "kurt" | "4in" => Ok(VisePreset::Generic),
        "inception_low_profile" | "inception" | "low_profile" => {
            Ok(VisePreset::InceptionLowProfile)
        }
        other => Err(format!(
            "invalid vise_preset '{other}'; expected 'generic' or 'inception_low_profile'"
        )),
    }
}

pub(crate) fn parse_inception_jaw_mode(raw: &str) -> Result<InceptionJawMode, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "serrated" | "flush" | "standard" => Ok(InceptionJawMode::Serrated),
        "step_smooth_3mm" | "step_3mm" | "reversible_step_3mm" | "step" => {
            Ok(InceptionJawMode::StepSmooth3mm)
        }
        other => Err(format!(
            "invalid jaw_mode '{other}'; expected 'serrated' or 'step_smooth_3mm'"
        )),
    }
}

pub(crate) fn parse_clamp_axis(raw: &str) -> Result<ViseClampAxis, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "x" | "x_axis" => Ok(ViseClampAxis::X),
        "y" | "y_axis" => Ok(ViseClampAxis::Y),
        other => Err(format!("invalid clamp_axis '{other}'; expected 'y' or 'x'")),
    }
}

pub(crate) fn parse_vblock_axis(raw: &str) -> Result<VBlockAxis, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "x" | "x_axis" => Ok(VBlockAxis::X),
        "y" | "y_axis" => Ok(VBlockAxis::Y),
        other => Err(format!(
            "invalid vblock axis '{other}'; expected 'x' or 'y'"
        )),
    }
}

pub(crate) fn parse_vblock_stock_profile(raw: &str) -> Result<VBlockStockProfile, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "round_bar" | "round" | "cylinder" => Ok(VBlockStockProfile::RoundBar),
        "square_on_diamond" | "square_diamond" | "square" | "diamond" => {
            Ok(VBlockStockProfile::SquareOnDiamond)
        }
        other => Err(format!(
            "invalid stock_profile '{other}'; expected 'round_bar' or 'square_on_diamond'"
        )),
    }
}

pub(crate) fn parse_parallels_preset(raw: &str) -> Result<ParallelsPreset, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "thin_eighth_inch" | "thin_eighth" | "eighth" | "1/8" => {
            Ok(ParallelsPreset::ThinEighthInch)
        }
        "thin_3mm" | "3mm" => Ok(ParallelsPreset::Thin3mm),
        "heavy_quarter_inch" | "heavy_quarter" | "quarter" | "1/4" => {
            Ok(ParallelsPreset::HeavyQuarterInch)
        }
        "heavy_6mm" | "metric_6mm" | "6mm" => Ok(ParallelsPreset::Heavy6mm),
        "custom" => Ok(ParallelsPreset::Custom),
        other => Err(format!(
            "invalid parallels preset '{other}'; expected thin_eighth_inch, thin_3mm, heavy_quarter_inch, heavy_6mm, or custom"
        )),
    }
}

pub(crate) fn parse_block123_standard(raw: &str) -> Result<Block123Standard, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "imperial_123" | "imperial" | "1_2_3" | "123" | "inch" => Ok(Block123Standard::Imperial123),
        "metric_255075" | "metric" | "25_50_75" | "255075" | "mm" => {
            Ok(Block123Standard::Metric255075)
        }
        other => Err(format!(
            "invalid standard '{other}'; expected 'imperial_123' or 'metric_255075'"
        )),
    }
}

pub(crate) fn parse_block123_orientation(raw: &str) -> Result<Block123Orientation, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "flat_1_up" | "1_up" | "flat" | "1" => Ok(Block123Orientation::Flat1Up),
        "on_edge_2_up" | "2_up" | "on_edge" | "edge2_up" | "2" => {
            Ok(Block123Orientation::OnEdge2Up)
        }
        "standing_3_up" | "3_up" | "standing" | "upright3_up" | "3" => {
            Ok(Block123Orientation::Standing3Up)
        }
        other => Err(format!(
            "invalid orientation '{other}'; expected 'flat_1_up', 'on_edge_2_up', or 'standing_3_up'"
        )),
    }
}

pub(crate) fn parse_block123_layout(raw: &str) -> Result<Block123Layout, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "riser_pair" | "pair" => Ok(Block123Layout::RiserPair),
        "single" | "riser" => Ok(Block123Layout::Single),
        "end_stop" | "stop" => Ok(Block123Layout::EndStop),
        other => Err(format!(
            "invalid layout '{other}'; expected 'riser_pair', 'single', or 'end_stop'"
        )),
    }
}

pub(crate) fn parse_plate_preset(raw: &str) -> Result<FixturePlatePreset, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "smw_metric" | "smw_20mm" | "smw_metric_20mm" | "20mm" | "metric_20mm" => {
            Ok(FixturePlatePreset::SmwMetric20mm)
        }
        "smw_carvera_air" | "smw_carvera_air_20mm" | "carvera_air" | "carvera_air_20mm" => {
            Ok(FixturePlatePreset::SmwCarveraAir20mm)
        }
        "smw_imperial" | "smw_half_inch" | "smw_imperial_half_inch" | "half_inch" => {
            Ok(FixturePlatePreset::SmwImperialHalfInch)
        }
        "smw_imperial_1in" | "smw_1in" | "smw_one_inch" | "smw_imperial_one_inch" | "1in" => {
            Ok(FixturePlatePreset::SmwImperialOneInch)
        }
        "smw_micro" | "smw_10mm" | "smw_micro_10mm" | "10mm" => {
            Ok(FixturePlatePreset::SmwMicro10mm)
        }
        "custom" => Ok(FixturePlatePreset::Custom),
        other => Err(format!(
            "invalid plate_preset '{other}'; expected smw_metric, smw_carvera_air, smw_imperial, smw_imperial_1in, smw_micro, or custom"
        )),
    }
}

pub(crate) fn parse_rotary_preset(raw: &str) -> Result<RotaryFixturePreset, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "carvera_air" | "carvera_air_4th_axis" => Ok(RotaryFixturePreset::CarveraAir4thAxis),
        "makera_z1" | "makera_z1_4th_axis" => Ok(RotaryFixturePreset::MakeraZ14thAxis),
        "generic" | "custom" => Ok(RotaryFixturePreset::Custom),
        other => Err(format!(
            "invalid rotary_preset '{other}'; expected 'carvera_air', 'makera_z1', or 'custom'"
        )),
    }
}

pub(crate) fn parse_chuck_kind(raw: &str) -> Result<RotaryChuckKind, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "3_jaw" | "three_jaw" | "3jaw" => Ok(RotaryChuckKind::ThreeJaw),
        "4_jaw" | "four_jaw" | "4jaw" => Ok(RotaryChuckKind::FourJaw),
        other => Err(format!(
            "invalid chuck_kind '{other}'; expected 'three_jaw' or 'four_jaw'"
        )),
    }
}

pub(crate) fn parse_jaw_orientation(raw: &str) -> Result<RotaryJawOrientation, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "forward" => Ok(RotaryJawOrientation::Forward),
        "reverse" => Ok(RotaryJawOrientation::Reverse),
        other => Err(format!(
            "invalid jaw_orientation '{other}'; expected 'forward' or 'reverse'"
        )),
    }
}

pub(crate) fn parse_bolt_pattern(raw: &str) -> Result<SoftJawBoltPattern, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "none" | "blank" => Ok(SoftJawBoltPattern::None),
        "kurt6" | "kurt_6" | "kurt" => Ok(SoftJawBoltPattern::Kurt6Inch),
        "milo4" | "milo_4" | "milo" => Ok(SoftJawBoltPattern::Milo4Inch),
        "carvera" | "carvera_mod" => Ok(SoftJawBoltPattern::CarveraModVise),
        "inception_low_profile" | "inception" => Ok(SoftJawBoltPattern::InceptionLowProfile),
        other => Err(format!(
            "invalid bolt_pattern '{other}'; expected none, kurt6, milo4, carvera, or inception_low_profile"
        )),
    }
}

pub(crate) fn find_fixture_plate_index(
    project: &ProjectDocument,
    setup_idx: usize,
    args: &Value,
) -> Result<usize, String> {
    if let Some(fid) = arg_str(args, "fixture_id").or_else(|| arg_str(args, "fixture")) {
        project.setups[setup_idx]
            .fixtures
            .iter()
            .position(|f| {
                matches!(f.kind, FixtureKind::FixturePlate { .. })
                    && (f.id.eq_ignore_ascii_case(fid) || f.name.eq_ignore_ascii_case(fid))
            })
            .ok_or_else(|| format!("fixture plate '{fid}' not found in setup"))
    } else {
        project.setups[setup_idx]
            .fixtures
            .iter()
            .position(|f| matches!(f.kind, FixtureKind::FixturePlate { .. }))
            .ok_or_else(|| {
                "no modular fixture plate found in setup; add kind='plate' first".to_string()
            })
    }
}

pub(crate) fn parse_plate_grid_arg(args: &Value) -> Result<(i32, i32, bool), String> {
    if let Some(arr) = args.get("grid").and_then(Value::as_array) {
        if arr.len() != 2 {
            return Err("'grid' must be a 2-element integer array [col, row]".to_string());
        }
        let col = arr[0]
            .as_i64()
            .and_then(|v| i32::try_from(v).ok())
            .ok_or_else(|| "'grid[0]' must be an integer".to_string())?;
        let row = arr[1]
            .as_i64()
            .and_then(|v| i32::try_from(v).ok())
            .ok_or_else(|| "'grid[1]' must be an integer".to_string())?;
        return Ok((col, row, true));
    }
    if let (Some(c), Some(r)) = (
        args.get("col")
            .and_then(Value::as_i64)
            .and_then(|v| i32::try_from(v).ok()),
        args.get("row")
            .and_then(Value::as_i64)
            .and_then(|v| i32::try_from(v).ok()),
    ) {
        return Ok((c, r, true));
    }
    let gx = arg_f64(args, "x_mm").unwrap_or(0.0) as i32;
    let gy = arg_f64(args, "y_mm").unwrap_or(0.0) as i32;
    Ok((gx, gy, false))
}

pub(crate) fn fixture_telemetry_json(
    f: &FixtureBody,
    stock: Option<&ResolvedStockGeometry>,
) -> Option<Value> {
    match &f.kind {
        FixtureKind::ViseJaws {
            preset,
            jaw_mode,
            include_vise_body,
            max_jaw_opening,
            clamp_axis,
            ..
        } => {
            let stock_span = stock.map(|s| {
                let b = s.aabb_wcs();
                match clamp_axis {
                    ViseClampAxis::Y => (b.max.y - b.min.y).max(0.0),
                    ViseClampAxis::X => (b.max.x - b.min.x).max(0.0),
                }
            });
            let within_capacity = if max_jaw_opening.value_mm > 1e-4 {
                stock_span.map(|span| span <= max_jaw_opening.value_mm + 1e-4)
            } else {
                None
            };
            let preset_str = match preset {
                VisePreset::Generic => "generic",
                VisePreset::InceptionLowProfile => "inception_low_profile",
            };
            let jaw_mode_str = match jaw_mode {
                InceptionJawMode::Serrated => "serrated",
                InceptionJawMode::StepSmooth3mm => "step_smooth_3mm",
            };
            Some(json!({
                "vise_preset": preset_str,
                "jaw_mode": jaw_mode_str,
                "include_vise_body": include_vise_body,
                "max_jaw_opening_mm": max_jaw_opening.value_mm,
                "stock_clamp_span_mm": stock_span,
                "within_jaw_capacity": within_capacity,
            }))
        }
        FixtureKind::VBlock(spec) => {
            let seating = stock.map(|s| spec.resolve_seating(s));
            Some(json!({
                "axis": spec.axis,
                "v_angle_deg": spec.v_angle_deg,
                "pair_count": spec.pair_count,
                "pair_spacing_mm": spec.pair_spacing.value_mm,
                "stock_profile": spec.stock_profile,
                "seat_mode": vblock_seat_mode_str(spec.seat_mode),
                "center_offset_xy_mm": [
                    spec.center_offset_xy[0].value_mm,
                    spec.center_offset_xy[1].value_mm,
                ],
                "z_ref": fixture_z_ref_str(spec.z_ref),
                "z_offset_mm": spec.z_offset.value_mm,
                "include_bridge_clamp": spec.include_bridge_clamp,
                "v_vertex_z_wcs_mm": seating.map(|s| s.v_vertex_z_wcs_mm),
                "block_top_z_wcs_mm": seating.map(|s| s.block_top_z_wcs_mm),
                "contacts_v_walls": seating.map(|s| s.contacts_v_walls),
            }))
        }
        FixtureKind::ParallelsPair(spec) => {
            let elev = stock.map(|s| spec.resolved_elevation_summary(s));
            let preset_str = match spec.preset {
                ParallelsPreset::ThinEighthInch => "thin_eighth_inch",
                ParallelsPreset::Thin3mm => "thin_3mm",
                ParallelsPreset::HeavyQuarterInch => "heavy_quarter_inch",
                ParallelsPreset::Heavy6mm => "heavy_6mm",
                ParallelsPreset::Custom => "custom",
            };
            Some(json!({
                "preset": preset_str,
                "clamp_axis": spec.clamp_axis,
                "parallel_width_mm": spec.parallel_width.value_mm,
                "parallel_height_mm": spec.parallel_height.value_mm,
                "parallel_length_mm": spec.parallel_length.value_mm,
                "auto_space_to_stock": spec.auto_space_to_stock,
                "z_ref": fixture_z_ref_str(spec.z_top_ref),
                "z_offset_mm": spec.z_offset.value_mm,
                "stock_bottom_z_wcs_mm": elev.map(|e| e.stock_bottom_z_wcs_mm),
                "bed_z_wcs_mm": elev.map(|e| e.bed_z_wcs_mm),
                "clear_channel_width_mm": elev.map(|e| e.clear_channel_width_mm),
                "through_cut_clearance_mm": elev.map(|e| e.through_cut_clearance_mm),
            }))
        }
        FixtureKind::SetupBlock123(spec) => {
            let standard_str = match spec.standard {
                Block123Standard::Imperial123 => "imperial_123",
                Block123Standard::Metric255075 => "metric_255075",
            };
            let orientation_str = match spec.orientation {
                Block123Orientation::Flat1Up => "flat_1_up",
                Block123Orientation::OnEdge2Up => "on_edge_2_up",
                Block123Orientation::Standing3Up => "standing_3_up",
            };
            let layout_str = match spec.layout {
                Block123Layout::RiserPair => "riser_pair",
                Block123Layout::Single => "single",
                Block123Layout::EndStop => "end_stop",
            };
            Some(json!({
                "standard": standard_str,
                "orientation": orientation_str,
                "layout": layout_str,
                "block_dimensions_mm": spec.block_dimensions_mm(),
                "height_mm": spec.height_mm(),
                "anchor_xy_mm": [
                    spec.anchor_xy[0].value_mm,
                    spec.anchor_xy[1].value_mm,
                ],
                "pair_spacing_mm": spec.pair_spacing.value_mm,
                "z_ref": fixture_z_ref_str(spec.z_ref),
                "z_offset_mm": spec.z_offset.value_mm,
                "yaw_deg": spec.yaw_deg,
            }))
        }
        _ => None,
    }
}

pub(crate) fn opt_f64_strict(args: &Value, key: &str) -> Result<Option<f64>, String> {
    let Some(val) = args.get(key) else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    let num = val
        .as_f64()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("'{key}' must be a finite number"))?;
    Ok(Some(num))
}

pub(crate) fn explicit_string_arg(args: &Value, key: &str) -> Result<Option<String>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("'{key}' must be a string")),
    }
}

pub(crate) fn resolve_fixture_index_for_command(
    setup: &Setup,
    args: &Value,
    key: &str,
) -> Result<usize, String> {
    if let Some(idx) = arg_usize(args, "fixture_index") {
        return Ok(idx);
    }
    if let Some(val) = args.get(key) {
        if let Some(idx) = val.as_u64().and_then(|v| usize::try_from(v).ok()) {
            return Ok(idx);
        }
        if let Some(sel) = val.as_str().map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(pos) = setup
                .fixtures
                .iter()
                .position(|f| f.id.eq_ignore_ascii_case(sel) || f.name.eq_ignore_ascii_case(sel))
            {
                return Ok(pos);
            }
            if let Ok(idx) = sel.parse::<usize>() {
                return Ok(idx);
            }
            return Err(format!("fixture '{sel}' not found in setup"));
        }
    }
    Err(format!(
        "missing required fixture selector '{key}' or 'fixture_index'"
    ))
}

pub(crate) fn resolve_fixture_index_for_update(
    setup: &Setup,
    args: &Value,
) -> Result<usize, String> {
    if arg_usize(args, "fixture_index").is_some()
        || args.get("fixture").is_some_and(|v| !v.is_null())
    {
        return resolve_fixture_index_for_command(setup, args, "fixture");
    }
    if args.get("fixture_id").is_some_and(|v| !v.is_null()) {
        return resolve_fixture_index_for_command(setup, args, "fixture_id");
    }
    if args.get("id").is_some_and(|v| !v.is_null()) {
        return resolve_fixture_index_for_command(setup, args, "id");
    }
    Err(
        "missing required fixture selector ('fixture', 'fixture_id', or 'fixture_index')"
            .to_string(),
    )
}

pub(crate) fn apply_plate_clamp_overrides(
    clamp: &mut FixturePlateClamp,
    args: &Value,
) -> Result<(), String> {
    if let Some(strap) = arg_vec3(args, "strap_mm")? {
        clamp.strap_length = ParamLength::from_mm(require_positive_mm("strap_mm[0]", strap[0])?);
        clamp.strap_width = ParamLength::from_mm(require_positive_mm("strap_mm[1]", strap[1])?);
        clamp.strap_height = ParamLength::from_mm(require_positive_mm("strap_mm[2]", strap[2])?);
    }
    if let Some(l) = opt_f64_strict(args, "strap_length_mm")? {
        clamp.strap_length = ParamLength::from_mm(require_positive_mm("strap_length_mm", l)?);
    }
    if let Some(w) = opt_f64_strict(args, "strap_width_mm")? {
        clamp.strap_width = ParamLength::from_mm(require_positive_mm("strap_width_mm", w)?);
    }
    if let Some(h) = opt_f64_strict(args, "strap_height_mm")? {
        clamp.strap_height = ParamLength::from_mm(require_positive_mm("strap_height_mm", h)?);
    }
    if let Some(nose) = opt_f64_strict(args, "nose_overhang_mm")? {
        clamp.nose_overhang =
            ParamLength::from_mm(require_non_negative_mm("nose_overhang_mm", nose)?);
    }
    if let Some(zr) = arg_str(args, "z_ref") {
        clamp.z_reference = parse_fixture_z_ref(zr)?;
    }
    if let Some(zo) = opt_f64_strict(args, "z_offset_mm")? {
        clamp.z_offset = ParamLength::from_mm(require_finite("z_offset_mm", zo)?);
    }
    Ok(())
}

pub(crate) fn build_fixture_body_for_add(
    doc: &ProjectDocument,
    setup_idx: usize,
    kind: &str,
    args: &Value,
    margin_override: Option<f64>,
) -> Result<FixtureBody, String> {
    let setup = &doc.setups[setup_idx];
    let explicit_id = explicit_string_arg(args, "id")?;
    let explicit_name = explicit_string_arg(args, "name")?;

    let mut body = match kind {
        "vise" => {
            let preset = parse_vise_preset(arg_str(args, "vise_preset").unwrap_or("generic"))?;
            let jaw_mode =
                parse_inception_jaw_mode(arg_str(args, "jaw_mode").unwrap_or("serrated"))?;
            let clamp_axis_override =
                match arg_str(args, "clamp_axis").or_else(|| arg_str(args, "axis")) {
                    Some(ax) => Some(parse_clamp_axis(ax)?),
                    None => None,
                };
            let n = setup
                .fixtures
                .iter()
                .filter(|f| matches!(f.kind, FixtureKind::ViseJaws { .. }))
                .count()
                + 1;
            let default_name = if n == 1 {
                preset.short_name().to_string()
            } else {
                format!("{} {n}", preset.short_name())
            };
            let mut b =
                FixtureBody::default_vise_preset(String::new(), default_name, preset, jaw_mode);
            if let FixtureKind::ViseJaws {
                clamp_axis,
                include_vise_body,
                ..
            } = &mut b.kind
            {
                if let Some(ax) = clamp_axis_override {
                    *clamp_axis = ax;
                }
                if let Some(inc) = arg_bool(args, "include_vise_body") {
                    *include_vise_body = inc;
                }
            }
            b
        }
        "vblock" => {
            let n = setup
                .fixtures
                .iter()
                .filter(|f| matches!(f.kind, FixtureKind::VBlock(_)))
                .count()
                + 1;
            let default_name = if n == 1 {
                "Precision V-Block".to_string()
            } else {
                format!("Precision V-Block {n}")
            };
            let mut b = FixtureBody::default_vblock(String::new(), default_name);
            apply_fixture_kind_overrides(&mut b.kind, doc, args)?;
            b
        }
        "parallels" => {
            let preset_raw = arg_str(args, "preset")
                .or_else(|| arg_str(args, "parallels_preset"))
                .unwrap_or("thin_3mm");
            let preset = parse_parallels_preset(preset_raw)?;
            let n = setup
                .fixtures
                .iter()
                .filter(|f| matches!(f.kind, FixtureKind::ParallelsPair(_)))
                .count()
                + 1;
            let default_name = if n == 1 {
                preset.short_name().to_string()
            } else {
                format!("{} {n}", preset.short_name())
            };
            let mut b = FixtureBody::default_parallels_pair(String::new(), default_name, preset);
            apply_fixture_kind_overrides(&mut b.kind, doc, args)?;
            b
        }
        "block_123" => {
            let mut b = FixtureBody::default_setup_block_123(String::new(), "1-2-3 Setup Block");
            apply_fixture_kind_overrides(&mut b.kind, doc, args)?;
            let n = setup
                .fixtures
                .iter()
                .filter(|f| matches!(f.kind, FixtureKind::SetupBlock123(_)))
                .count()
                + 1;
            let is_pair = matches!(
                &b.kind,
                FixtureKind::SetupBlock123(spec) if spec.layout == Block123Layout::RiserPair
            );
            let base_name = if is_pair {
                "1-2-3 Setup Blocks"
            } else {
                "1-2-3 Setup Block"
            };
            b.name = if n == 1 {
                base_name.to_string()
            } else {
                format!("{base_name} {n}")
            };
            b
        }
        "clamp" => {
            let n = setup
                .fixtures
                .iter()
                .filter(|f| matches!(f.kind, FixtureKind::ToeClamp { .. }))
                .count()
                + 1;
            let default_yaw = ((n - 1) % 4) as f64 * 90.0;
            let yaw = opt_f64_strict(args, "yaw_deg")?.unwrap_or(default_yaw);
            let mut b = FixtureBody::default_toe_clamp(
                String::new(),
                format!("Toe Clamp {n}"),
                DVec2::new(40.0, 0.0),
                yaw,
            );
            if let FixtureKind::ToeClamp { anchor_xy, .. } = &mut b.kind {
                if let Some(x) = opt_f64_strict(args, "x_mm")? {
                    anchor_xy[0] = ParamLength::from_mm(x);
                }
                if let Some(y) = opt_f64_strict(args, "y_mm")? {
                    anchor_xy[1] = ParamLength::from_mm(y);
                }
            }
            b
        }
        "spoilboard" => {
            let t_override = match opt_f64_strict(args, "thickness_mm")? {
                Some(t) => Some(require_positive_mm("thickness_mm", t)?),
                None => None,
            };
            let ov_override = match opt_f64_strict(args, "allowed_overcut_mm")? {
                Some(ov) => Some(require_non_negative_mm("allowed_overcut_mm", ov)?),
                None => None,
            };
            let mut b = FixtureBody::default_spoilboard(String::new(), "MDF Spoilboard");
            if let FixtureKind::Spoilboard { thickness, .. } = &mut b.kind
                && let Some(t) = t_override
            {
                *thickness = ParamLength::from_mm(t);
            }
            if let Some(ov) = ov_override {
                b.allowed_overcut = ParamLength::from_mm(ov);
            }
            b
        }
        "plate" => {
            let preset = parse_plate_preset(arg_str(args, "plate_preset").unwrap_or("smw_metric"))?;
            let n = setup
                .fixtures
                .iter()
                .filter(|f| matches!(f.kind, FixtureKind::FixturePlate { .. }))
                .count()
                + 1;
            let default_name = if n == 1 {
                preset.short_name().to_string()
            } else {
                format!("{} {n}", preset.short_name())
            };
            FixtureBody::default_fixture_plate(String::new(), default_name, preset)
        }
        "rotary" => {
            let preset =
                parse_rotary_preset(arg_str(args, "rotary_preset").unwrap_or("carvera_air"))?;
            let n = setup
                .fixtures
                .iter()
                .filter(|f| matches!(f.kind, FixtureKind::RotaryModule(_)))
                .count()
                + 1;
            let default_name = if n == 1 {
                preset.short_name().to_string()
            } else {
                format!("{} {n}", preset.short_name())
            };
            let mut b = FixtureBody::default_rotary_module(String::new(), default_name, preset);
            if let FixtureKind::RotaryModule(ref mut spec) = b.kind {
                if setup.rotary.is_enabled() {
                    spec.axis = setup.rotary.axis;
                    spec.chuck_end_positive = setup.rotary.chuck_end_positive;
                    spec.center_offset_wcs = setup.rotary.center_offset_wcs.clone();
                }
                if let Some(chuck_raw) =
                    arg_str(args, "chuck_kind").or_else(|| arg_str(args, "chuck"))
                {
                    spec.chuck_kind = parse_chuck_kind(chuck_raw)?;
                }
                if let Some(jaw_raw) =
                    arg_str(args, "jaw_orientation").or_else(|| arg_str(args, "jaws"))
                {
                    spec.jaw_orientation = parse_jaw_orientation(jaw_raw)?;
                }
                if let Some(tail) =
                    arg_bool(args, "include_tailstock").or_else(|| arg_bool(args, "tailstock"))
                {
                    spec.include_tailstock = tail;
                }
                if let Some(cd) = opt_f64_strict(args, "chuck_diameter_mm")? {
                    spec.chuck_diameter =
                        ParamLength::from_mm(require_positive_mm("chuck_diameter_mm", cd)?);
                }
                if let Some(cl) = opt_f64_strict(args, "chuck_length_mm")? {
                    spec.chuck_length =
                        ParamLength::from_mm(require_positive_mm("chuck_length_mm", cl)?);
                }
            }
            b
        }
        "model" => {
            let model_id = req_str(args, "model_id")?;
            let model_entry = doc
                .models
                .iter()
                .find(|m| m.id.eq_ignore_ascii_case(model_id))
                .ok_or_else(|| format!("model '{model_id}' not found in project"))?;
            let mut b = FixtureBody::default_imported_model(
                String::new(),
                model_entry.id.clone(),
                model_entry.id.clone(),
            );
            apply_fixture_kind_overrides(&mut b.kind, doc, args)?;
            b
        }
        other => {
            return Err(format!(
                "unsupported workholding kind '{other}'; expected vise, vblock, parallels, block_123, clamp, spoilboard, plate, pin, plate_clamp, rotary, or model"
            ));
        }
    };

    if let Some(id) = explicit_id {
        body.id = id;
    }
    if let Some(name) = explicit_name {
        body.name = name;
    }
    if let Some(valid_margin) = margin_override {
        body.clearance_margin = ParamLength::from_mm(valid_margin);
    }
    Ok(body)
}

/// Applies common (`new_id`, `name`, `enabled`, `margin_mm`, `allowed_overcut_mm`) and
/// kind-specific editable parameters onto an existing [`FixtureBody`] for `workholding_add(action="update")`.
pub(crate) fn apply_fixture_body_updates(
    fixture: &mut FixtureBody,
    doc: &ProjectDocument,
    args: &Value,
) -> Result<(), String> {
    if let Some(new_id) = explicit_string_arg(args, "new_id")? {
        fixture.id = new_id;
    }
    if let Some(name) = explicit_string_arg(args, "name")? {
        fixture.name = name;
    }
    if let Some(enabled) = arg_bool(args, "enabled") {
        fixture.enabled = enabled;
    }
    if let Some(margin) = opt_f64_strict(args, "margin_mm")? {
        fixture.clearance_margin =
            ParamLength::from_mm(require_non_negative_mm("margin_mm", margin)?);
    }
    if let Some(ov) = opt_f64_strict(args, "allowed_overcut_mm")? {
        fixture.allowed_overcut =
            ParamLength::from_mm(require_non_negative_mm("allowed_overcut_mm", ov)?);
    }
    apply_fixture_kind_overrides(&mut fixture.kind, doc, args)
}

fn apply_fixture_kind_overrides(
    kind: &mut FixtureKind,
    doc: &ProjectDocument,
    args: &Value,
) -> Result<(), String> {
    match kind {
        FixtureKind::ViseJaws {
            clamp_axis,
            jaw_width,
            jaw_thickness,
            jaw_height,
            grip_depth,
            step_shelf_depth,
            step_shelf_height,
            include_parallels,
            parallel_thickness,
            center_offset_along_jaw,
            preset,
            jaw_mode,
            include_vise_body,
            body_length,
            body_height,
            max_jaw_opening,
            ..
        } => {
            let preset_changed = if let Some(p_raw) = arg_str(args, "vise_preset") {
                let p = parse_vise_preset(p_raw)?;
                *preset = p;
                let d = p.default_dims();
                *jaw_width = ParamLength::from_mm(d.jaw_width_mm);
                *jaw_thickness = ParamLength::from_mm(d.jaw_thickness_mm);
                *jaw_height = ParamLength::from_mm(d.jaw_height_mm);
                *grip_depth = ParamLength::from_mm(d.grip_depth_mm);
                *include_parallels = d.include_parallels;
                *include_vise_body = d.include_vise_body;
                *body_length = ParamLength::from_mm(d.body_length_mm);
                *body_height = ParamLength::from_mm(d.body_height_mm);
                *max_jaw_opening = ParamLength::from_mm(d.max_jaw_opening_mm);
                true
            } else {
                false
            };
            if let Some(jm_raw) = arg_str(args, "jaw_mode") {
                let jm = parse_inception_jaw_mode(jm_raw)?;
                *jaw_mode = jm;
                if *preset == VisePreset::InceptionLowProfile {
                    let (step_d, step_h, grip_d) = jm.default_step_and_grip_mm();
                    *step_shelf_depth = ParamLength::from_mm(step_d);
                    *step_shelf_height = ParamLength::from_mm(step_h);
                    *grip_depth = ParamLength::from_mm(grip_d);
                }
            } else if preset_changed && *preset == VisePreset::InceptionLowProfile {
                let (step_d, step_h, grip_d) = jaw_mode.default_step_and_grip_mm();
                *step_shelf_depth = ParamLength::from_mm(step_d);
                *step_shelf_height = ParamLength::from_mm(step_h);
                *grip_depth = ParamLength::from_mm(grip_d);
            }
            if let Some(ax) = arg_str(args, "clamp_axis").or_else(|| arg_str(args, "axis")) {
                *clamp_axis = parse_clamp_axis(ax)?;
            }
            if let Some(inc) = arg_bool(args, "include_vise_body") {
                *include_vise_body = inc;
            }
            if let Some(inc) = arg_bool(args, "include_parallels") {
                *include_parallels = inc;
            }
            if let Some(v) = opt_f64_strict(args, "jaw_width_mm")? {
                *jaw_width = ParamLength::from_mm(require_positive_mm("jaw_width_mm", v)?);
            }
            if let Some(v) = opt_f64_strict(args, "jaw_thickness_mm")? {
                *jaw_thickness = ParamLength::from_mm(require_positive_mm("jaw_thickness_mm", v)?);
            }
            if let Some(v) = opt_f64_strict(args, "jaw_height_mm")? {
                *jaw_height = ParamLength::from_mm(require_positive_mm("jaw_height_mm", v)?);
            }
            if let Some(v) = opt_f64_strict(args, "grip_depth_mm")? {
                *grip_depth = ParamLength::from_mm(require_positive_mm("grip_depth_mm", v)?);
            }
            if let Some(v) = opt_f64_strict(args, "parallel_thickness_mm")? {
                *parallel_thickness =
                    ParamLength::from_mm(require_positive_mm("parallel_thickness_mm", v)?);
            }
            if let Some(v) = opt_f64_strict(args, "center_offset_along_jaw_mm")? {
                *center_offset_along_jaw =
                    ParamLength::from_mm(require_finite("center_offset_along_jaw_mm", v)?);
            }
            if let Some(v) = opt_f64_strict(args, "max_jaw_opening_mm")? {
                *max_jaw_opening =
                    ParamLength::from_mm(require_non_negative_mm("max_jaw_opening_mm", v)?);
            }
        }
        FixtureKind::VBlock(spec) => {
            if let Some(ax) = arg_str(args, "axis") {
                spec.axis = parse_vblock_axis(ax)?;
            }
            if let Some(angle) = opt_f64_strict(args, "v_angle_deg")? {
                if !angle.is_finite() || !(30.0..=150.0).contains(&angle) {
                    return Err(format!(
                        "invalid v_angle_deg '{angle}'; expected a finite angle in [30.0, 150.0] degrees"
                    ));
                }
                spec.v_angle_deg = angle;
            }
            if let Some(w) =
                opt_f64_strict(args, "block_width_mm")?.or(opt_f64_strict(args, "width_mm")?)
            {
                spec.block_width = ParamLength::from_mm(require_positive_mm("block_width_mm", w)?);
            }
            if let Some(l) =
                opt_f64_strict(args, "block_length_mm")?.or(opt_f64_strict(args, "length_mm")?)
            {
                spec.block_length =
                    ParamLength::from_mm(require_positive_mm("block_length_mm", l)?);
            }
            if let Some(h) =
                opt_f64_strict(args, "block_height_mm")?.or(opt_f64_strict(args, "height_mm")?)
            {
                spec.block_height =
                    ParamLength::from_mm(require_positive_mm("block_height_mm", h)?);
            }
            if let Some(gd) = opt_f64_strict(args, "groove_depth_mm")? {
                spec.groove_depth =
                    ParamLength::from_mm(require_positive_mm("groove_depth_mm", gd)?);
            }
            if let Some(pc) = arg_u32(args, "pair_count") {
                if pc == 0 || pc > 2 {
                    return Err(format!("invalid pair_count '{pc}'; expected 1 or 2"));
                }
                spec.pair_count = pc;
            }
            if let Some(ps) = opt_f64_strict(args, "pair_spacing_mm")? {
                spec.pair_spacing =
                    ParamLength::from_mm(require_positive_mm("pair_spacing_mm", ps)?);
            }
            if let Some(sp) = arg_str(args, "stock_profile") {
                spec.stock_profile = parse_vblock_stock_profile(sp)?;
            }
            if let Some(sm) = arg_str(args, "seat_mode") {
                spec.seat_mode = parse_vblock_seat_mode(sm)?;
            }
            if let Some(x) = opt_f64_strict(args, "x_mm")?.or(opt_f64_strict(args, "offset_x_mm")?)
            {
                spec.center_offset_xy[0] = ParamLength::from_mm(require_finite("x_mm", x)?);
            }
            if let Some(y) = opt_f64_strict(args, "y_mm")?.or(opt_f64_strict(args, "offset_y_mm")?)
            {
                spec.center_offset_xy[1] = ParamLength::from_mm(require_finite("y_mm", y)?);
            }
            if let Some(zr) = arg_str(args, "z_ref") {
                spec.z_ref = parse_fixture_z_ref(zr)?;
            }
            if let Some(zo) = opt_f64_strict(args, "z_offset_mm")? {
                spec.z_offset = ParamLength::from_mm(require_finite("z_offset_mm", zo)?);
            }
            if let Some(bc) =
                arg_bool(args, "include_bridge_clamp").or_else(|| arg_bool(args, "bridge_clamp"))
            {
                spec.include_bridge_clamp = bc;
            }
        }
        FixtureKind::ParallelsPair(spec) => {
            if let Some(preset_raw) =
                arg_str(args, "preset").or_else(|| arg_str(args, "parallels_preset"))
            {
                let preset = parse_parallels_preset(preset_raw)?;
                if preset != spec.preset {
                    **spec = ParallelsSpec::from_preset(preset);
                }
            }
            if let Some(ax) = arg_str(args, "clamp_axis").or_else(|| arg_str(args, "axis")) {
                spec.clamp_axis = parse_clamp_axis(ax)?;
            }
            if let Some(t) =
                opt_f64_strict(args, "thickness_mm")?.or(opt_f64_strict(args, "parallel_width_mm")?)
            {
                spec.parallel_width = ParamLength::from_mm(require_positive_mm("thickness_mm", t)?);
            }
            if let Some(h) =
                opt_f64_strict(args, "height_mm")?.or(opt_f64_strict(args, "parallel_height_mm")?)
            {
                spec.parallel_height = ParamLength::from_mm(require_positive_mm("height_mm", h)?);
            }
            if let Some(l) =
                opt_f64_strict(args, "length_mm")?.or(opt_f64_strict(args, "parallel_length_mm")?)
            {
                spec.parallel_length = ParamLength::from_mm(require_positive_mm("length_mm", l)?);
            }
            if let Some(sm) = arg_str(args, "spacing_mode") {
                spec.auto_space_to_stock = match sm.to_ascii_lowercase().as_str() {
                    "auto" | "auto_space" => true,
                    "explicit" => false,
                    other => {
                        return Err(format!(
                            "invalid spacing_mode '{other}'; expected 'auto' or 'explicit'"
                        ));
                    }
                };
            }
            if let Some(span) =
                opt_f64_strict(args, "explicit_span_mm")?.or(opt_f64_strict(args, "span_mm")?)
            {
                spec.explicit_spacing =
                    ParamLength::from_mm(require_positive_mm("explicit_span_mm", span)?);
                if arg_str(args, "spacing_mode").is_none() {
                    spec.auto_space_to_stock = false;
                }
            }
            if let Some(zr) = arg_str(args, "z_ref") {
                spec.z_top_ref = parse_fixture_z_ref(zr)?;
            }
            if let Some(zo) = opt_f64_strict(args, "z_offset_mm")? {
                spec.z_offset = ParamLength::from_mm(require_finite("z_offset_mm", zo)?);
            }
        }
        FixtureKind::SetupBlock123(spec) => {
            if let Some(std_raw) = arg_str(args, "standard") {
                spec.standard = parse_block123_standard(std_raw)?;
            }
            if let Some(ori_raw) = arg_str(args, "orientation") {
                spec.orientation = parse_block123_orientation(ori_raw)?;
            }
            if let Some(lay_raw) = arg_str(args, "layout") {
                spec.layout = parse_block123_layout(lay_raw)?;
            }
            if let Some(x) = opt_f64_strict(args, "x_mm")? {
                spec.anchor_xy[0] = ParamLength::from_mm(require_finite("x_mm", x)?);
            }
            if let Some(y) = opt_f64_strict(args, "y_mm")? {
                spec.anchor_xy[1] = ParamLength::from_mm(require_finite("y_mm", y)?);
            }
            if let Some(yaw) = opt_f64_strict(args, "yaw_deg")? {
                spec.yaw_deg = require_finite("yaw_deg", yaw)?;
            }
            if let Some(ps) = opt_f64_strict(args, "pair_spacing_mm")? {
                spec.pair_spacing =
                    ParamLength::from_mm(require_positive_mm("pair_spacing_mm", ps)?);
            }
            if let Some(zr) = arg_str(args, "z_ref") {
                spec.z_ref = parse_fixture_z_ref(zr)?;
            }
            if let Some(zo) = opt_f64_strict(args, "z_offset_mm")? {
                spec.z_offset = ParamLength::from_mm(require_finite("z_offset_mm", zo)?);
            }
        }
        FixtureKind::ToeClamp {
            anchor_xy,
            z_reference,
            z_offset,
            yaw_deg,
            strap_length,
            strap_width,
            strap_height,
            nose_overhang,
            ..
        } => {
            if let Some(x) = opt_f64_strict(args, "x_mm")? {
                anchor_xy[0] = ParamLength::from_mm(require_finite("x_mm", x)?);
            }
            if let Some(y) = opt_f64_strict(args, "y_mm")? {
                anchor_xy[1] = ParamLength::from_mm(require_finite("y_mm", y)?);
            }
            if let Some(zr) = arg_str(args, "z_ref") {
                *z_reference = parse_fixture_z_ref(zr)?;
            }
            if let Some(zo) = opt_f64_strict(args, "z_offset_mm")? {
                *z_offset = ParamLength::from_mm(require_finite("z_offset_mm", zo)?);
            }
            if let Some(yaw) = opt_f64_strict(args, "yaw_deg")? {
                *yaw_deg = require_finite("yaw_deg", yaw)?;
            }
            if let Some(strap) = arg_vec3(args, "strap_mm")? {
                *strap_length = ParamLength::from_mm(require_positive_mm("strap_mm[0]", strap[0])?);
                *strap_width = ParamLength::from_mm(require_positive_mm("strap_mm[1]", strap[1])?);
                *strap_height = ParamLength::from_mm(require_positive_mm("strap_mm[2]", strap[2])?);
            }
            if let Some(l) = opt_f64_strict(args, "strap_length_mm")? {
                *strap_length = ParamLength::from_mm(require_positive_mm("strap_length_mm", l)?);
            }
            if let Some(w) = opt_f64_strict(args, "strap_width_mm")? {
                *strap_width = ParamLength::from_mm(require_positive_mm("strap_width_mm", w)?);
            }
            if let Some(h) = opt_f64_strict(args, "strap_height_mm")? {
                *strap_height = ParamLength::from_mm(require_positive_mm("strap_height_mm", h)?);
            }
            if let Some(nose) = opt_f64_strict(args, "nose_overhang_mm")? {
                *nose_overhang =
                    ParamLength::from_mm(require_non_negative_mm("nose_overhang_mm", nose)?);
            }
        }
        FixtureKind::Spoilboard {
            z_top_ref,
            z_offset,
            thickness,
            margin_xy,
        } => {
            if let Some(zr) = arg_str(args, "z_ref") {
                *z_top_ref = parse_fixture_z_ref(zr)?;
            }
            if let Some(zo) = opt_f64_strict(args, "z_offset_mm")? {
                *z_offset = ParamLength::from_mm(require_finite("z_offset_mm", zo)?);
            }
            if let Some(t) = opt_f64_strict(args, "thickness_mm")? {
                *thickness = ParamLength::from_mm(require_positive_mm("thickness_mm", t)?);
            }
            if let Some(m) = opt_f64_strict(args, "margin_xy_mm")? {
                *margin_xy = ParamLength::from_mm(require_non_negative_mm("margin_xy_mm", m)?);
            }
        }
        FixtureKind::BoxKeepOut {
            center_wcs,
            size_wcs,
            yaw_deg,
        } => {
            if let Some(c) = arg_vec3(args, "center_wcs_mm")? {
                center_wcs[0] = ParamLength::from_mm(c[0]);
                center_wcs[1] = ParamLength::from_mm(c[1]);
                center_wcs[2] = ParamLength::from_mm(c[2]);
            }
            if let Some(x) = opt_f64_strict(args, "x_mm")? {
                center_wcs[0] = ParamLength::from_mm(require_finite("x_mm", x)?);
            }
            if let Some(y) = opt_f64_strict(args, "y_mm")? {
                center_wcs[1] = ParamLength::from_mm(require_finite("y_mm", y)?);
            }
            if let Some(z) = opt_f64_strict(args, "z_offset_mm")? {
                center_wcs[2] = ParamLength::from_mm(require_finite("z_offset_mm", z)?);
            }
            if let Some(sz) = arg_vec3(args, "size_wcs_mm")? {
                size_wcs[0] = ParamLength::from_mm(require_positive_mm("size_wcs_mm[0]", sz[0])?);
                size_wcs[1] = ParamLength::from_mm(require_positive_mm("size_wcs_mm[1]", sz[1])?);
                size_wcs[2] = ParamLength::from_mm(require_positive_mm("size_wcs_mm[2]", sz[2])?);
            }
            if let Some(yaw) = opt_f64_strict(args, "yaw_deg")? {
                *yaw_deg = require_finite("yaw_deg", yaw)?;
            }
        }
        FixtureKind::CylinderKeepOut {
            center_xy_wcs,
            z_bottom,
            z_top,
            diameter,
        } => {
            if let Some(x) = opt_f64_strict(args, "x_mm")? {
                center_xy_wcs[0] = ParamLength::from_mm(require_finite("x_mm", x)?);
            }
            if let Some(y) = opt_f64_strict(args, "y_mm")? {
                center_xy_wcs[1] = ParamLength::from_mm(require_finite("y_mm", y)?);
            }
            if let Some(zb) = opt_f64_strict(args, "z_bottom_mm")? {
                *z_bottom = ParamLength::from_mm(require_finite("z_bottom_mm", zb)?);
            }
            if let Some(zt) = opt_f64_strict(args, "z_top_mm")? {
                *z_top = ParamLength::from_mm(require_finite("z_top_mm", zt)?);
            }
            if let Some(d) = opt_f64_strict(args, "diameter_mm")? {
                *diameter = ParamLength::from_mm(require_positive_mm("diameter_mm", d)?);
            }
        }
        FixtureKind::ImportedModel {
            model_id,
            offset_wcs,
            rotate_deg,
        } => {
            if let Some(mid) = arg_str(args, "model_id") {
                let model_entry = doc
                    .models
                    .iter()
                    .find(|m| m.id.eq_ignore_ascii_case(mid))
                    .ok_or_else(|| format!("model '{mid}' not found in project"))?;
                *model_id = model_entry.id.clone();
            }
            if let Some(off) = arg_vec3(args, "offset_wcs_mm")? {
                offset_wcs[0] = ParamLength::from_mm(off[0]);
                offset_wcs[1] = ParamLength::from_mm(off[1]);
                offset_wcs[2] = ParamLength::from_mm(off[2]);
            }
            if let Some(x) = opt_f64_strict(args, "x_mm")? {
                offset_wcs[0] = ParamLength::from_mm(require_finite("x_mm", x)?);
            }
            if let Some(y) = opt_f64_strict(args, "y_mm")? {
                offset_wcs[1] = ParamLength::from_mm(require_finite("y_mm", y)?);
            }
            if let Some(z) = opt_f64_strict(args, "z_offset_mm")? {
                offset_wcs[2] = ParamLength::from_mm(require_finite("z_offset_mm", z)?);
            }
            if let Some(rot) = arg_vec3(args, "rotate_deg")? {
                *rotate_deg = rot;
            }
            if let Some(yaw) = opt_f64_strict(args, "yaw_deg")? {
                rotate_deg[2] = require_finite("yaw_deg", yaw)?;
            }
        }
        FixtureKind::FixturePlate {
            z_top_ref,
            z_offset,
            origin_xy_wcs,
            plate_width_x,
            plate_depth_y,
            plate_thickness,
            ..
        } => {
            if let Some(zr) = arg_str(args, "z_ref") {
                *z_top_ref = parse_fixture_z_ref(zr)?;
            }
            if let Some(zo) = opt_f64_strict(args, "z_offset_mm")? {
                *z_offset = ParamLength::from_mm(require_finite("z_offset_mm", zo)?);
            }
            if let Some(x) = opt_f64_strict(args, "x_mm")? {
                origin_xy_wcs[0] = ParamLength::from_mm(require_finite("x_mm", x)?);
            }
            if let Some(y) = opt_f64_strict(args, "y_mm")? {
                origin_xy_wcs[1] = ParamLength::from_mm(require_finite("y_mm", y)?);
            }
            if let Some(w) =
                opt_f64_strict(args, "plate_width_x_mm")?.or(opt_f64_strict(args, "width_mm")?)
            {
                *plate_width_x = ParamLength::from_mm(require_positive_mm("plate_width_x_mm", w)?);
            }
            if let Some(d) =
                opt_f64_strict(args, "plate_depth_y_mm")?.or(opt_f64_strict(args, "depth_mm")?)
            {
                *plate_depth_y = ParamLength::from_mm(require_positive_mm("plate_depth_y_mm", d)?);
            }
            if let Some(t) = opt_f64_strict(args, "plate_thickness_mm")?
                .or(opt_f64_strict(args, "thickness_mm")?)
            {
                *plate_thickness = ParamLength::from_mm(require_positive_mm("thickness_mm", t)?);
            }
        }
        FixtureKind::RotaryModule(spec) => {
            if let Some(chuck_raw) = arg_str(args, "chuck_kind").or_else(|| arg_str(args, "chuck"))
            {
                spec.chuck_kind = parse_chuck_kind(chuck_raw)?;
            }
            if let Some(jaw_raw) =
                arg_str(args, "jaw_orientation").or_else(|| arg_str(args, "jaws"))
            {
                spec.jaw_orientation = parse_jaw_orientation(jaw_raw)?;
            }
            if let Some(tail) =
                arg_bool(args, "include_tailstock").or_else(|| arg_bool(args, "tailstock"))
            {
                spec.include_tailstock = tail;
            }
            if let Some(cd) = opt_f64_strict(args, "chuck_diameter_mm")? {
                spec.chuck_diameter =
                    ParamLength::from_mm(require_positive_mm("chuck_diameter_mm", cd)?);
            }
            if let Some(cl) = opt_f64_strict(args, "chuck_length_mm")? {
                spec.chuck_length =
                    ParamLength::from_mm(require_positive_mm("chuck_length_mm", cl)?);
            }
        }
    }
    Ok(())
}
