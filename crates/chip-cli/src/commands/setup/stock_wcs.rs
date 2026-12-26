//! Setup stock geometry and WCS orientation/origin authoring (`set-stock`, `set-wcs`).

use chip_cad::{EdgeId, FaceId};
use chip_cam::{
    BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, FixtureKind, PinWcsZDatum, StockAxis,
    StockConfig, StockTransform, WcsAxisRef, WcsFeaturePointRef, WcsOrientationMode, WcsOriginMode,
    WorkOffsetSlot,
};
use chip_math::{EvalContext, ParamLength};
use chip_project::{CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession};
use serde::Serialize;

use super::{
    args::{SetupSetStockArgs, SetupSetWcsArgs},
    inspect::{SetupInspectJson, build_setup_inspect_json},
    parse_vec3_csv,
};
use crate::{
    commands::{
        author_util::{
            find_setup_index, parse_param_length_deferred, parse_param_vec3, print_json,
            save_project_to_dest,
        },
        load_setup_cad_doc,
        workholding_plate::{find_fixture_plate_index, parse_pin_z_datum},
    },
    io::CliExitCode,
};

fn parse_stock_axis(raw: &str) -> Result<StockAxis, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "x" => Ok(StockAxis::X),
        "y" => Ok(StockAxis::Y),
        "z" => Ok(StockAxis::Z),
        other => Err(format!("invalid --axis '{other}'; expected x, y, or z")),
    }
}

#[inline(never)]
pub fn run_setup_set_stock(
    args: SetupSetStockArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_setup_index(&proj, args.setup.as_deref())?;
    let ctx = EvalContext::new(proj.display_units);
    let mut stock = proj.setups[idx].stock.clone();

    if let Some(ref mode_raw) = args.mode {
        match mode_raw
            .trim()
            .to_ascii_lowercase()
            .replace('_', "-")
            .as_str()
        {
            "relative-box" => {
                if !matches!(stock, StockConfig::RelativeBox { .. }) {
                    stock = StockConfig::default();
                }
            }
            "fixed-box" => {
                if !matches!(stock, StockConfig::FixedBox { .. }) {
                    stock = StockConfig::FixedBox {
                        width_x: ParamLength::from_mm(100.0),
                        depth_y: ParamLength::from_mm(100.0),
                        height_z: ParamLength::from_mm(20.0),
                        xy_align: FixedBoxXyAlign::CenterXy,
                        z_align: FixedBoxZAlign::default(),
                    };
                }
            }
            "relative-cylinder" => {
                if !matches!(stock, StockConfig::RelativeCylinder { .. }) {
                    stock = StockConfig::RelativeCylinder {
                        axis: StockAxis::Z,
                        radial_offset: ParamLength::from_mm(2.0),
                        top_offset: ParamLength::from_mm(1.0),
                        bottom_offset: ParamLength::from_mm(0.0),
                    };
                }
            }
            "fixed-cylinder" => {
                if !matches!(stock, StockConfig::FixedCylinder { .. }) {
                    stock = StockConfig::FixedCylinder {
                        axis: StockAxis::Z,
                        diameter: ParamLength::from_mm(50.0),
                        length: ParamLength::from_mm(100.0),
                        axial_top_offset: ParamLength::from_mm(1.0),
                    };
                }
            }
            other => {
                return Err(format!(
                    "invalid --mode '{other}'; expected relative-box, fixed-box, relative-cylinder, or fixed-cylinder"
                )
                .into());
            }
        }
    }

    match &mut stock {
        StockConfig::RelativeBox {
            side_pos_x,
            side_neg_x,
            side_pos_y,
            side_neg_y,
            symmetric_xy,
            top_offset_z,
            bottom_offset_z,
            sheet_thickness_z,
            round_increment_mm,
        } => {
            if let Some(ref sx) = args.side_x {
                let v = parse_param_length_deferred(sx, &ctx)?;
                *side_pos_x = v.clone();
                if args.side_neg_x.is_none() && *symmetric_xy {
                    *side_neg_x = v;
                }
            }
            if let Some(ref snx) = args.side_neg_x {
                *side_neg_x = parse_param_length_deferred(snx, &ctx)?;
                *symmetric_xy = false;
            }
            if let Some(ref sy) = args.side_y {
                let v = parse_param_length_deferred(sy, &ctx)?;
                *side_pos_y = v.clone();
                if args.side_neg_y.is_none() && *symmetric_xy {
                    *side_neg_y = v;
                }
            }
            if let Some(ref sny) = args.side_neg_y {
                *side_neg_y = parse_param_length_deferred(sny, &ctx)?;
                *symmetric_xy = false;
            }
            if let Some(ref top) = args.top_offset {
                *top_offset_z = parse_param_length_deferred(top, &ctx)?;
            }
            if let Some(ref bot) = args.bottom_offset {
                *bottom_offset_z = parse_param_length_deferred(bot, &ctx)?;
            }
            if let Some(ref st) = args.sheet_thickness {
                *sheet_thickness_z = parse_param_length_deferred(st, &ctx)?;
            }
            if let Some(inc) = args.round_increment {
                if !inc.is_finite() || inc < 0.0 {
                    return Err("invalid --round-increment: must be finite and >= 0".into());
                }
                *round_increment_mm = if inc > 1e-6 { Some(inc) } else { None };
            }
        }
        StockConfig::FixedBox {
            width_x,
            depth_y,
            height_z,
            xy_align,
            z_align,
        } => {
            if let Some(ref v) = args.x {
                *width_x = parse_param_length_deferred(v, &ctx)?;
            }
            if let Some(ref v) = args.y {
                *depth_y = parse_param_length_deferred(v, &ctx)?;
            }
            if let Some(ref v) = args.z {
                *height_z = parse_param_length_deferred(v, &ctx)?;
            }
            if let Some(ref align) = args.xy_align {
                match align.trim().to_ascii_lowercase().replace('_', "-").as_str() {
                    "center" | "center-xy" => *xy_align = FixedBoxXyAlign::CenterXy,
                    "front-left" | "offset-from-front-left" => {
                        let dx = match &args.xy_dx {
                            Some(s) => parse_param_length_deferred(s, &ctx)?,
                            None => ParamLength::from_mm(0.0),
                        };
                        let dy = match &args.xy_dy {
                            Some(s) => parse_param_length_deferred(s, &ctx)?,
                            None => ParamLength::from_mm(0.0),
                        };
                        *xy_align = FixedBoxXyAlign::OffsetFromFrontLeft { dx, dy };
                    }
                    other => {
                        return Err(format!(
                            "invalid --xy-align '{other}'; expected center or front-left"
                        )
                        .into());
                    }
                }
            } else if args.xy_dx.is_some() || args.xy_dy.is_some() {
                let (cur_dx, cur_dy) = match xy_align {
                    FixedBoxXyAlign::OffsetFromFrontLeft { dx, dy } => (dx.clone(), dy.clone()),
                    FixedBoxXyAlign::CenterXy => {
                        (ParamLength::from_mm(0.0), ParamLength::from_mm(0.0))
                    }
                    FixedBoxXyAlign::PerAxis { x, y } => {
                        let dx = match x {
                            chip_cam::FixedBoxAxisAlign::OffsetFromMin { offset } => offset.clone(),
                            _ => ParamLength::from_mm(0.0),
                        };
                        let dy = match y {
                            chip_cam::FixedBoxAxisAlign::OffsetFromMin { offset } => offset.clone(),
                            _ => ParamLength::from_mm(0.0),
                        };
                        (dx, dy)
                    }
                };
                *xy_align = FixedBoxXyAlign::OffsetFromFrontLeft {
                    dx: match &args.xy_dx {
                        Some(s) => parse_param_length_deferred(s, &ctx)?,
                        None => cur_dx,
                    },
                    dy: match &args.xy_dy {
                        Some(s) => parse_param_length_deferred(s, &ctx)?,
                        None => cur_dy,
                    },
                };
            }
            if let Some(ref za) = args.z_align {
                let allow = match &args.z_allowance {
                    Some(s) => parse_param_length_deferred(s, &ctx)?,
                    None => ParamLength::from_mm(1.0),
                };
                match za.trim().to_ascii_lowercase().replace('_', "-").as_str() {
                    "top" | "offset-from-top" => {
                        *z_align = FixedBoxZAlign::OffsetFromTop {
                            top_allowance: allow,
                        };
                    }
                    "bottom" | "offset-from-bottom" => {
                        *z_align = FixedBoxZAlign::OffsetFromBottom {
                            bottom_allowance: allow,
                        };
                    }
                    "center" | "center-z" => *z_align = FixedBoxZAlign::CenterZ,
                    other => {
                        return Err(format!(
                            "invalid --z-align '{other}'; expected top, bottom, or center"
                        )
                        .into());
                    }
                }
            } else if let Some(ref allow_s) = args.z_allowance {
                let allow = parse_param_length_deferred(allow_s, &ctx)?;
                match z_align {
                    FixedBoxZAlign::OffsetFromTop { top_allowance } => *top_allowance = allow,
                    FixedBoxZAlign::OffsetFromBottom { bottom_allowance } => {
                        *bottom_allowance = allow
                    }
                    FixedBoxZAlign::CenterZ => {
                        *z_align = FixedBoxZAlign::OffsetFromTop {
                            top_allowance: allow,
                        };
                    }
                }
            }
        }
        StockConfig::RelativeCylinder {
            axis,
            radial_offset,
            top_offset,
            bottom_offset,
        } => {
            if let Some(ref a) = args.axis {
                *axis = parse_stock_axis(a)?;
            }
            if let Some(ref r) = args.radial_offset {
                *radial_offset = parse_param_length_deferred(r, &ctx)?;
            }
            if let Some(ref t) = args.top_offset {
                *top_offset = parse_param_length_deferred(t, &ctx)?;
            }
            if let Some(ref b) = args.bottom_offset {
                *bottom_offset = parse_param_length_deferred(b, &ctx)?;
            }
        }
        StockConfig::FixedCylinder {
            axis,
            diameter,
            length,
            axial_top_offset,
        } => {
            if let Some(ref a) = args.axis {
                *axis = parse_stock_axis(a)?;
            }
            if let Some(ref d) = args.diameter {
                *diameter = parse_param_length_deferred(d, &ctx)?;
            }
            if let Some(ref l) = args.length {
                *length = parse_param_length_deferred(l, &ctx)?;
            }
            if let Some(ref ato) = args.axial_top_offset {
                *axial_top_offset = parse_param_length_deferred(ato, &ctx)?;
            }
        }
    }

    let carryover_update: Option<Option<String>> = if let Some(ref carry) = args.carryover_from {
        let trimmed = carry.trim();
        if trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case("none")
            || trimmed.eq_ignore_ascii_case("clear")
        {
            Some(None)
        } else {
            let src_idx = find_setup_index(&proj, Some(trimmed))?;
            Some(Some(proj.setups[src_idx].id.clone()))
        }
    } else {
        None
    };

    if args.rot_axis.is_some() != args.rot_angle.is_some() {
        return Err("--rot-axis and --rot-angle must be specified together".into());
    }

    let mut stock_xf = if args.reset_transform {
        StockTransform::IDENTITY
    } else {
        proj.setups[idx].stock_transform
    };
    if let (Some(axis_raw), Some(angle_deg)) = (&args.rot_axis, args.rot_angle) {
        let axis = parse_vec3_csv(axis_raw, "--rot-axis")?;
        stock_xf = stock_xf.rotated_axis_angle_deg(axis, angle_deg)?;
    }
    if let Some(rx) = args.rot_x {
        stock_xf.rotate_deg[0] = rx;
    }
    if let Some(ry) = args.rot_y {
        stock_xf.rotate_deg[1] = ry;
    }
    if let Some(rz) = args.rot_z {
        stock_xf.rotate_deg[2] = rz;
    }
    if let Some(tx) = args.move_x {
        stock_xf.translate_mm[0] = tx;
    }
    if let Some(ty) = args.move_y {
        stock_xf.translate_mm[1] = ty;
    }
    if let Some(tz) = args.move_z {
        stock_xf.translate_mm[2] = tz;
    }
    stock_xf.validate()?;

    let mut session = ProjectSession::new(proj);
    let mut invalidated_setup_ids = Vec::new();
    let mut invalidated_op_ids = Vec::new();
    if let CommandOutcome::SetupStockConfigured {
        invalidated_setup_ids: sids,
        invalidated_op_ids: oids,
        ..
    } = session.execute(ProjectCommand::ConfigureSetupStock {
        setup_idx: idx,
        stock: Some(stock),
        stock_transform: Some(stock_xf),
    })? {
        invalidated_setup_ids.extend(sids);
        invalidated_op_ids.extend(oids);
    }
    if let Some(carryover_from_setup_id) = carryover_update
        && let CommandOutcome::SetupCarryoverUpdated {
            invalidated_setup_ids: sids,
            invalidated_op_ids: oids,
            ..
        } = session.execute(ProjectCommand::SetSetupCarryover {
            setup_idx: idx,
            carryover_from_setup_id,
        })?
    {
        for id in sids {
            if !invalidated_setup_ids.contains(&id) {
                invalidated_setup_ids.push(id);
            }
        }
        for id in oids {
            if !invalidated_op_ids.contains(&id) {
                invalidated_op_ids.push(id);
            }
        }
    }
    let proj = session.into_document();
    let cad_doc = load_setup_cad_doc(&proj, idx, args.project.parent())?;
    let resolved =
        proj.setups[idx].resolve_with_sketches(&cad_doc, &proj.sketches, proj.display_units)?;
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let info = build_setup_inspect_json(&proj, idx, &resolved);

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            output_path: String,
            invalidated_setup_ids: Vec<String>,
            invalidated_op_ids: Vec<String>,
            setup: SetupInspectJson,
        }
        print_json(&Resp {
            output_path: dest.display().to_string(),
            invalidated_setup_ids,
            invalidated_op_ids,
            setup: info,
        })?;
    } else {
        crate::cli_println!(
            "Updated stock for setup '{}' ({}: {:.2}x{:.2}x{:.2} mm) -> {}",
            info.id,
            info.stock_kind,
            info.stock_aabb_wcs.size[0],
            info.stock_aabb_wcs.size[1],
            info.stock_aabb_wcs.size[2],
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

fn resolve_plate_pin_id(fixture: &chip_cam::FixtureBody, filter: &str) -> Result<String, String> {
    let raw = filter.trim();
    if raw.is_empty() {
        return Err("--pin must not be empty".to_string());
    }
    let FixtureKind::FixturePlate { pins, .. } = &fixture.kind else {
        return Err(format!("fixture '{}' is not a FixturePlate", fixture.id));
    };
    if let Some(pin) = pins
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(raw) || p.name.eq_ignore_ascii_case(raw))
    {
        return Ok(pin.id.clone());
    }
    if let Ok(idx) = raw.parse::<usize>()
        && let Some(pin) = pins.get(idx)
    {
        return Ok(pin.id.clone());
    }
    Err(format!(
        "dowel pin '{raw}' not found on fixture plate '{}'",
        fixture.id
    ))
}

fn parse_feature_point_ref(
    raw: &str,
    cad_doc: &chip_cad::CadDocument,
) -> Result<WcsFeaturePointRef, String> {
    let (kind, id_str) = raw.split_once(':').ok_or_else(|| {
        format!("invalid --feature '{raw}'; expected '<kind>:<id>' (e.g. edge-start:0, edge-mid:1, circle-center:2, hole-top:4)")
    })?;
    let idx: u32 = id_str
        .trim()
        .parse()
        .map_err(|_| format!("invalid entity ID '{id_str}' in --feature"))?;
    match kind.trim().to_ascii_lowercase().replace('_', "-").as_str() {
        "edge-start" => Ok(WcsFeaturePointRef::EdgeStart(
            cad_doc
                .bind_edge(EdgeId(idx))
                .ok_or_else(|| format!("edge #{idx} not found in CAD model"))?,
        )),
        "edge-mid" | "edge-midpoint" => Ok(WcsFeaturePointRef::EdgeMidpoint(
            cad_doc
                .bind_edge(EdgeId(idx))
                .ok_or_else(|| format!("edge #{idx} not found in CAD model"))?,
        )),
        "edge-end" => Ok(WcsFeaturePointRef::EdgeEnd(
            cad_doc
                .bind_edge(EdgeId(idx))
                .ok_or_else(|| format!("edge #{idx} not found in CAD model"))?,
        )),
        "circle-center" => Ok(WcsFeaturePointRef::CircleCenter(
            cad_doc
                .bind_edge(EdgeId(idx))
                .ok_or_else(|| format!("edge #{idx} not found in CAD model"))?,
        )),
        "hole-top" => Ok(WcsFeaturePointRef::HoleAxisCenter {
            hole_face: cad_doc
                .bind_face(FaceId(idx))
                .ok_or_else(|| format!("face #{idx} not found in CAD model"))?,
            top_rim: true,
        }),
        "hole-bottom" => Ok(WcsFeaturePointRef::HoleAxisCenter {
            hole_face: cad_doc
                .bind_face(FaceId(idx))
                .ok_or_else(|| format!("face #{idx} not found in CAD model"))?,
            top_rim: false,
        }),
        other => Err(format!(
            "invalid --feature kind '{other}'; expected edge-start, edge-mid, edge-end, circle-center, hole-top, or hole-bottom"
        )),
    }
}

#[inline(never)]
pub fn run_setup_set_wcs(args: SetupSetWcsArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_setup_index(&proj, args.setup.as_deref())?;
    let cad_doc = load_setup_cad_doc(&proj, idx, args.project.parent())?;
    let ctx = EvalContext::new(proj.display_units);

    let wcs_slot = args
        .slot
        .as_deref()
        .map(WorkOffsetSlot::parse)
        .transpose()?;
    let mut wcs = proj.setups[idx].wcs.clone();

    // 1. Origin mode
    if let Some(ref origin_raw) = args.origin {
        let anchor = match &args.anchor {
            Some(a) => BoxAnchor27::parse(a)?,
            None => match wcs.origin {
                WcsOriginMode::StockBoxPoint { anchor }
                | WcsOriginMode::ModelBoxPoint { anchor } => anchor,
                WcsOriginMode::SelectedCadFeature { .. }
                | WcsOriginMode::FixtureDatumPin { .. } => BoxAnchor27::TOP_FRONT_LEFT,
            },
        };
        match origin_raw
            .trim()
            .to_ascii_lowercase()
            .replace('_', "-")
            .as_str()
        {
            "stock-box-point" | "stock" => {
                wcs.origin = WcsOriginMode::StockBoxPoint { anchor };
            }
            "model-box-point" | "model" => {
                wcs.origin = WcsOriginMode::ModelBoxPoint { anchor };
            }
            "selected-feature" | "selected-cad-feature" | "feature" => {
                let feat_raw = args
                    .feature
                    .as_deref()
                    .ok_or("--origin selected-feature requires --feature <kind:id>")?;
                let feature = parse_feature_point_ref(feat_raw, &cad_doc)?;
                wcs.origin = WcsOriginMode::SelectedCadFeature { feature };
            }
            "fixture-pin" | "fixture-datum-pin" | "pin" => {
                let fix_raw = args
                    .fixture
                    .as_deref()
                    .ok_or("--origin fixture-pin requires --fixture <id>")?;
                let pin_raw = args
                    .pin
                    .as_deref()
                    .ok_or("--origin fixture-pin requires --pin <id>")?;
                let f_idx = find_fixture_plate_index(&proj.setups[idx], fix_raw)?;
                let fixture_id = proj.setups[idx].fixtures[f_idx].id.clone();
                let pin_id = resolve_plate_pin_id(&proj.setups[idx].fixtures[f_idx], pin_raw)?;
                let z_datum = match &args.z_datum {
                    Some(raw) => parse_pin_z_datum(raw)?,
                    None => PinWcsZDatum::StockTop,
                };
                wcs.origin = WcsOriginMode::FixtureDatumPin {
                    fixture_id,
                    pin_id,
                    z_datum,
                };
            }
            other => {
                return Err(format!(
                    "invalid --origin '{other}'; expected stock-box-point, model-box-point, selected-feature, or fixture-pin"
                )
                .into());
            }
        }
    } else if let Some(ref anchor_raw) = args.anchor {
        let anchor = BoxAnchor27::parse(anchor_raw)?;
        match &mut wcs.origin {
            WcsOriginMode::StockBoxPoint { anchor: a }
            | WcsOriginMode::ModelBoxPoint { anchor: a } => *a = anchor,
            WcsOriginMode::SelectedCadFeature { .. } | WcsOriginMode::FixtureDatumPin { .. } => {
                wcs.origin = WcsOriginMode::StockBoxPoint { anchor };
            }
        }
    } else if let Some(ref feat_raw) = args.feature {
        let feature = parse_feature_point_ref(feat_raw, &cad_doc)?;
        wcs.origin = WcsOriginMode::SelectedCadFeature { feature };
    } else if args.fixture.is_some() || args.pin.is_some() || args.z_datum.is_some() {
        if let Some(ref zd_raw) = args.z_datum
            && args.fixture.is_none()
            && args.pin.is_none()
            && let WcsOriginMode::FixtureDatumPin { z_datum, .. } = &mut wcs.origin
        {
            *z_datum = parse_pin_z_datum(zd_raw)?;
        } else {
            let fix_raw = args
                .fixture
                .as_deref()
                .ok_or("specifying --pin or --z-datum without an existing fixture-pin origin requires --fixture <id>")?;
            let pin_raw = args
                .pin
                .as_deref()
                .ok_or("specifying --fixture requires --pin <id>")?;
            let f_idx = find_fixture_plate_index(&proj.setups[idx], fix_raw)?;
            let fixture_id = proj.setups[idx].fixtures[f_idx].id.clone();
            let pin_id = resolve_plate_pin_id(&proj.setups[idx].fixtures[f_idx], pin_raw)?;
            let z_datum = match &args.z_datum {
                Some(raw) => parse_pin_z_datum(raw)?,
                None => PinWcsZDatum::StockTop,
            };
            wcs.origin = WcsOriginMode::FixtureDatumPin {
                fixture_id,
                pin_id,
                z_datum,
            };
        }
    }

    // 2. Orientation mode
    if let Some(ref align_raw) = args.align {
        match align_raw
            .trim()
            .to_ascii_lowercase()
            .replace('_', "-")
            .as_str()
        {
            "model" | "model-orientation" => {
                wcs.orientation = WcsOrientationMode::ModelOrientation {
                    flip_z: args.flip_z.unwrap_or(false),
                    flip_x: args.flip_x.unwrap_or(false),
                    clock_90: args.clock_90.unwrap_or(0) % 4,
                    extra_z_rot_deg: args.clock_deg.unwrap_or(0.0),
                };
            }
            "selected-face-edge" | "select-xy-plane" => {
                let fid = args
                    .z_face
                    .ok_or("--align selected-face-edge requires --z-face <face_id>")?;
                let face_ref = cad_doc
                    .bind_face(FaceId(fid))
                    .ok_or_else(|| format!("face #{fid} not found in CAD model"))?;
                let x_edge_ref = match args.x_edge {
                    Some(eid) => Some(
                        cad_doc
                            .bind_edge(EdgeId(eid))
                            .ok_or_else(|| format!("edge #{eid} not found in CAD model"))?,
                    ),
                    None => None,
                };
                wcs.orientation = WcsOrientationMode::SelectXYPlane {
                    face_ref,
                    flip_z: args.flip_z.unwrap_or(false),
                    x_edge_ref,
                    clock_90: args.clock_90.unwrap_or(0) % 4,
                    extra_z_rot_deg: args.clock_deg.unwrap_or(0.0),
                };
            }
            "select-z-x" => {
                let z_ref = if let Some(fid) = args.z_face {
                    WcsAxisRef::FaceAxis(
                        cad_doc
                            .bind_face(FaceId(fid))
                            .ok_or_else(|| format!("face #{fid} not found in CAD model"))?,
                    )
                } else if let Some(eid) = args.z_edge {
                    WcsAxisRef::EdgeDirection(
                        cad_doc
                            .bind_edge(EdgeId(eid))
                            .ok_or_else(|| format!("edge #{eid} not found in CAD model"))?,
                    )
                } else {
                    return Err("--align select-z-x requires --z-face or --z-edge".into());
                };
                let x_ref = if let Some(fid) = args.x_face {
                    Some(WcsAxisRef::FaceAxis(
                        cad_doc
                            .bind_face(FaceId(fid))
                            .ok_or_else(|| format!("face #{fid} not found in CAD model"))?,
                    ))
                } else if let Some(eid) = args.x_edge {
                    Some(WcsAxisRef::EdgeDirection(
                        cad_doc
                            .bind_edge(EdgeId(eid))
                            .ok_or_else(|| format!("edge #{eid} not found in CAD model"))?,
                    ))
                } else {
                    None
                };
                wcs.orientation = WcsOrientationMode::SelectZAndX {
                    z_ref,
                    flip_z: args.flip_z.unwrap_or(false),
                    x_ref,
                    flip_x: args.flip_x.unwrap_or(false),
                    clock_90: args.clock_90.unwrap_or(0) % 4,
                    extra_z_rot_deg: args.clock_deg.unwrap_or(0.0),
                };
            }
            other => {
                return Err(format!(
                    "invalid --align '{other}'; expected model, selected-face-edge, select-z-x, or select-xy-plane"
                )
                .into());
            }
        }
    } else {
        // Apply incremental orientation tweaks on existing mode
        match &mut wcs.orientation {
            WcsOrientationMode::ModelOrientation {
                flip_z,
                flip_x,
                clock_90,
                extra_z_rot_deg,
            } => {
                if let Some(v) = args.flip_z {
                    *flip_z = v;
                }
                if let Some(v) = args.flip_x {
                    *flip_x = v;
                }
                if let Some(v) = args.clock_90 {
                    *clock_90 = v % 4;
                }
                if let Some(v) = args.clock_deg {
                    *extra_z_rot_deg = v;
                }
            }
            WcsOrientationMode::SelectZAndX {
                flip_z,
                flip_x,
                clock_90,
                extra_z_rot_deg,
                ..
            } => {
                if let Some(v) = args.flip_z {
                    *flip_z = v;
                }
                if let Some(v) = args.flip_x {
                    *flip_x = v;
                }
                if let Some(v) = args.clock_90 {
                    *clock_90 = v % 4;
                }
                if let Some(v) = args.clock_deg {
                    *extra_z_rot_deg = v;
                }
            }
            WcsOrientationMode::SelectXYPlane {
                flip_z,
                clock_90,
                extra_z_rot_deg,
                ..
            } => {
                if let Some(v) = args.flip_z {
                    *flip_z = v;
                }
                if let Some(v) = args.clock_90 {
                    *clock_90 = v % 4;
                }
                if let Some(v) = args.clock_deg {
                    *extra_z_rot_deg = v;
                }
            }
        }
    }

    if let Some(ref off_raw) = args.offset {
        wcs.additional_offset_wcs = parse_param_vec3(off_raw, &ctx)?;
    }

    let mut session = ProjectSession::new(proj);
    let (invalidated_setup_ids, invalidated_op_ids) =
        match session.execute(ProjectCommand::ConfigureSetupWcs {
            setup_idx: idx,
            wcs_slot,
            wcs: Some(Box::new(wcs)),
            heights: None,
            emit_probe_datum_macro: args.emit_probe_macro,
        })? {
            CommandOutcome::SetupWcsConfigured {
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } => (invalidated_setup_ids, invalidated_op_ids),
            _ => (Vec::new(), Vec::new()),
        };
    let proj = session.into_document();
    let resolved =
        proj.setups[idx].resolve_with_sketches(&cad_doc, &proj.sketches, proj.display_units)?;
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let info = build_setup_inspect_json(&proj, idx, &resolved);

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            output_path: String,
            invalidated_setup_ids: Vec<String>,
            invalidated_op_ids: Vec<String>,
            setup: SetupInspectJson,
        }
        print_json(&Resp {
            output_path: dest.display().to_string(),
            invalidated_setup_ids,
            invalidated_op_ids,
            setup: info,
        })?;
    } else {
        crate::cli_println!(
            "Updated WCS for setup '{}' ({}, {}) -> {}",
            info.id,
            info.wcs_slot,
            info.wcs_description,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}
