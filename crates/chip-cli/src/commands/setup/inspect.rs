//! Setup resolution inspection JSON projection and `setup inspect` command.

use chip_cam::{
    ProbedPinDatumSummary, ResolvedRotaryConfig, ResolvedSetup, ResolvedStockGeometry,
    RotaryAxisKind, RotaryDirection, RotaryDriveMode, RotaryUnwindMode, SetupModelTransform,
    StockAxis, StockTransform,
};
use chip_project::{
    ProjectDocument, ProjectQuery, ProjectSession, QueryContext, QueryOutcome,
    SetupInspectionReport,
};
use serde::Serialize;

use super::args::{SetupInspectArgs, SetupListPartsArgs};
use crate::{
    commands::{
        author_util::{find_setup_index, print_json},
        load_project_or_chipz, load_project_part_cads, load_setup_cad_doc,
        workholding_plate::{FixturePlateDetailsJson, build_fixture_plate_details_json},
    },
    io::CliExitCode,
};

#[derive(Debug, Serialize)]
pub(super) struct AabbJson {
    min: [f64; 3],
    max: [f64; 3],
    pub(super) size: [f64; 3],
}

impl From<chip_math::Aabb3> for AabbJson {
    fn from(a: chip_math::Aabb3) -> Self {
        let s = a.size();
        Self {
            min: [a.min.x, a.min.y, a.min.z],
            max: [a.max.x, a.max.y, a.max.z],
            size: [s.x, s.y, s.z],
        }
    }
}

#[derive(Debug, Serialize)]
struct FrameJson {
    origin_world_mm: [f64; 3],
    x_axis: [f64; 3],
    y_axis: [f64; 3],
    z_axis: [f64; 3],
}

#[derive(Debug, Serialize)]
struct RotaryEnvelopeJson {
    mode: RotaryDriveMode,
    axis: RotaryAxisKind,
    direction: RotaryDirection,
    axis_letter: char,
    center_wcs: [f64; 3],
    stock_u_min_mm: f64,
    stock_u_max_mm: f64,
    stock_outer_radius_mm: f64,
    clearance_radius_mm: f64,
    chuck_end_positive: bool,
    chuck_u_min_mm: f64,
    chuck_u_max_mm: f64,
    chuck_radius_mm: f64,
    unwind_mode: RotaryUnwindMode,
}

impl From<ResolvedRotaryConfig> for RotaryEnvelopeJson {
    fn from(r: ResolvedRotaryConfig) -> Self {
        Self {
            mode: r.mode,
            axis: r.axis,
            direction: r.direction,
            axis_letter: r.axis_letter,
            center_wcs: [r.center_wcs.x, r.center_wcs.y, r.center_wcs.z],
            stock_u_min_mm: r.stock_u_min,
            stock_u_max_mm: r.stock_u_max,
            stock_outer_radius_mm: r.stock_outer_radius_mm,
            clearance_radius_mm: r.clearance_radius_mm,
            chuck_end_positive: r.chuck_end_positive,
            chuck_u_min_mm: r.chuck_u_min,
            chuck_u_max_mm: r.chuck_u_max,
            chuck_radius_mm: r.chuck_radius_mm,
            unwind_mode: r.unwind_mode,
        }
    }
}

#[derive(Debug, Serialize)]
struct StockCylinderJson {
    axis: StockAxis,
    center_wcs: [f64; 3],
    axis_dir_wcs: [f64; 3],
    radius_mm: f64,
    min_axial_mm: f64,
    max_axial_mm: f64,
}

#[derive(Debug, Serialize)]
pub(super) struct StockOrientedFrameJson {
    origin_wcs_mm: [f64; 3],
    x_axis: [f64; 3],
    y_axis: [f64; 3],
    z_axis: [f64; 3],
    local_size_mm: [f64; 3],
    pub(super) is_axis_aligned: bool,
}

#[derive(Debug, Serialize)]
pub(super) struct StockTransformJson {
    rotate_deg: [f64; 3],
    translate_mm: [f64; 3],
    pub(super) is_identity: bool,
    pub(super) has_xy_tilt: bool,
}

impl From<StockTransform> for StockTransformJson {
    fn from(t: StockTransform) -> Self {
        Self {
            rotate_deg: t.rotate_deg,
            translate_mm: t.translate_mm,
            is_identity: t.is_identity(),
            has_xy_tilt: t.has_xy_tilt(),
        }
    }
}

#[derive(Debug, Serialize)]
struct SetupPlateSummaryJson {
    fixture_id: String,
    fixture_name: String,
    enabled: bool,
    #[serde(flatten)]
    details: FixturePlateDetailsJson,
}

#[derive(Debug, Serialize)]
struct SetupModelTransformJson {
    rotate_deg: [f64; 3],
    translate_mm: [f64; 3],
}

impl From<SetupModelTransform> for SetupModelTransformJson {
    fn from(t: SetupModelTransform) -> Self {
        Self {
            rotate_deg: t.rotate_deg,
            translate_mm: t.translate_mm,
        }
    }
}

#[derive(Debug, Serialize)]
pub(super) struct SetupInspectJson {
    index: usize,
    pub(super) id: String,
    name: String,
    pub(super) wcs_slot: String,
    post_profile: String,
    target_bodies: Vec<u32>,
    model_transform: SetupModelTransformJson,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    part_placements: Vec<chip_cam::SetupPartPlacement>,
    pub(super) wcs_description: String,
    wcs_frame: FrameJson,
    pub(super) stock_kind: String,
    pub(super) stock_transform: StockTransformJson,
    pub(super) stock_aabb_wcs: AabbJson,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) stock_frame_wcs: Option<StockOrientedFrameJson>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stock_cylinder: Option<StockCylinderJson>,
    model_aabb_wcs: AabbJson,
    clearance_z_wcs: f64,
    retract_z_wcs: f64,
    fixture_count: usize,
    operation_count: usize,
    emit_probe_datum_macro: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    carryover_from_setup_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rotary_envelope: Option<RotaryEnvelopeJson>,
    #[serde(skip_serializing_if = "Option::is_none")]
    probed_pin_datum: Option<ProbedPinDatumSummary>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    fixture_plates: Vec<SetupPlateSummaryJson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    inspection: Option<SetupInspectionReport>,
}

pub(super) fn build_setup_inspect_json(
    proj: &ProjectDocument,
    idx: usize,
    resolved: &ResolvedSetup,
) -> SetupInspectJson {
    let s = &proj.setups[idx];
    let f = resolved.frame;
    let eval_ctx = resolved.eval_context(proj.display_units);
    let fixture_plates: Vec<SetupPlateSummaryJson> = s
        .fixtures
        .iter()
        .filter_map(|fix| {
            let details = build_fixture_plate_details_json(fix, &eval_ctx)?;
            Some(SetupPlateSummaryJson {
                fixture_id: fix.id.clone(),
                fixture_name: fix.name.clone(),
                enabled: fix.enabled,
                details,
            })
        })
        .collect();
    let stock_frame_wcs = match resolved.stock {
        ResolvedStockGeometry::Box {
            local_half_extents_mm,
            frame_wcs,
            ..
        } => Some(StockOrientedFrameJson {
            origin_wcs_mm: [
                frame_wcs.origin_mm.x,
                frame_wcs.origin_mm.y,
                frame_wcs.origin_mm.z,
            ],
            x_axis: [frame_wcs.x_axis.x, frame_wcs.x_axis.y, frame_wcs.x_axis.z],
            y_axis: [frame_wcs.y_axis.x, frame_wcs.y_axis.y, frame_wcs.y_axis.z],
            z_axis: [frame_wcs.z_axis.x, frame_wcs.z_axis.y, frame_wcs.z_axis.z],
            local_size_mm: [
                2.0 * local_half_extents_mm.x,
                2.0 * local_half_extents_mm.y,
                2.0 * local_half_extents_mm.z,
            ],
            is_axis_aligned: resolved.stock.is_axis_aligned(),
        }),
        ResolvedStockGeometry::Cylinder { .. } => None,
    };
    let stock_cylinder = match resolved.stock {
        ResolvedStockGeometry::Cylinder {
            axis,
            center_wcs,
            axis_dir_wcs,
            radius_mm,
            min_axial_mm,
            max_axial_mm,
            ..
        } => Some(StockCylinderJson {
            axis,
            center_wcs: [center_wcs.x, center_wcs.y, center_wcs.z],
            axis_dir_wcs: [axis_dir_wcs.x, axis_dir_wcs.y, axis_dir_wcs.z],
            radius_mm,
            min_axial_mm,
            max_axial_mm,
        }),
        ResolvedStockGeometry::Box { .. } => None,
    };
    SetupInspectJson {
        index: idx,
        id: s.id.clone(),
        name: s.name.clone(),
        wcs_slot: s.wcs_slot.short_code().to_string(),
        post_profile: s.post_profile.clone(),
        target_bodies: s.target_bodies.iter().map(|b| b.0).collect(),
        model_transform: s.model_transform.into(),
        part_placements: s.part_placements.clone(),
        wcs_description: s.wcs.describe_origin_with_fixtures(&s.fixtures),
        wcs_frame: FrameJson {
            origin_world_mm: [f.origin_mm.x, f.origin_mm.y, f.origin_mm.z],
            x_axis: [f.x_axis.x, f.x_axis.y, f.x_axis.z],
            y_axis: [f.y_axis.x, f.y_axis.y, f.y_axis.z],
            z_axis: [f.z_axis.x, f.z_axis.y, f.z_axis.z],
        },
        stock_kind: s.stock.kind_label().to_string(),
        stock_transform: s.stock_transform.into(),
        stock_aabb_wcs: resolved.stock.aabb_wcs().into(),
        stock_frame_wcs,
        stock_cylinder,
        model_aabb_wcs: resolved.model_aabb_wcs.into(),
        clearance_z_wcs: resolved.clearance_z_wcs,
        retract_z_wcs: resolved.retract_z_wcs,
        fixture_count: s.fixtures.len(),
        operation_count: s.operations.len(),
        emit_probe_datum_macro: s.emit_probe_datum_macro,
        carryover_from_setup_id: s.carryover_from_setup_id.clone(),
        rotary_envelope: resolved.rotary.map(Into::into),
        probed_pin_datum: resolved.probed_pin_datum.clone(),
        fixture_plates,
        inspection: None,
    }
}

#[inline(never)]
pub fn run_setup_inspect(
    args: SetupInspectArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&args.project)?;
    let idx = match args.setup.as_deref() {
        Some(sf) => match find_setup_index(&loaded.proj, Some(sf)) {
            Ok(i) => i,
            Err(err) => {
                if let Ok(raw_idx) = sf.trim().parse::<usize>() {
                    raw_idx
                } else {
                    return Err(err.into());
                }
            }
        },
        None => 0,
    };
    let part_cads = load_project_part_cads(&loaded.proj, loaded.dir.as_deref()).unwrap_or_default();
    let session = ProjectSession::new(loaded.proj);
    let mut qctx = QueryContext::empty();
    if !part_cads.is_empty() {
        qctx = qctx.with_cad_docs(&part_cads);
    }
    if let Some(dir) = loaded.dir.as_deref() {
        qctx = qctx.with_project_dir(dir);
    }
    let inspection = match session.query(ProjectQuery::InspectSetup { setup_idx: idx }, &qctx) {
        Ok(QueryOutcome::SetupInspection(rep)) => rep,
        Ok(_) => return Err("unexpected query outcome for InspectSetup".into()),
        Err(err) => {
            if args.json {
                #[derive(Serialize)]
                struct ErrJson<'a> {
                    error_code: &'a str,
                    error: String,
                }
                print_json(&ErrJson {
                    error_code: err.error_code(),
                    error: err.to_string(),
                })?;
            }
            crate::cli_eprintln!("error [{}]: {err}", err.error_code());
            return Ok(CliExitCode::FAILURE);
        }
    };

    let proj = session.doc();
    let cad_doc = load_setup_cad_doc(proj, idx, loaded.dir.as_deref())?;
    let resolved =
        proj.setups[idx].resolve_with_sketches(&cad_doc, &proj.sketches, proj.display_units)?;
    let mut info = build_setup_inspect_json(proj, idx, &resolved);
    info.clearance_z_wcs = inspection.clearance_z_wcs;
    info.retract_z_wcs = inspection.retract_z_wcs;
    info.probed_pin_datum = inspection.probed_pin_datum.clone();
    info.inspection = Some(inspection);

    if args.json {
        print_json(&info)?;
    } else {
        crate::cli_println!(
            "=== Setup #{}: {} [{}] ({}) ===",
            info.index,
            info.name,
            info.id,
            info.wcs_slot
        );
        crate::cli_println!("Post:         {}", info.post_profile);
        if !proj.setups[idx].model_transform.is_identity() {
            crate::cli_println!(
                "Model Pose:   rot=({:.2}°, {:.2}°, {:.2}°)  move=({:.3}, {:.3}, {:.3}) mm",
                info.model_transform.rotate_deg[0],
                info.model_transform.rotate_deg[1],
                info.model_transform.rotate_deg[2],
                info.model_transform.translate_mm[0],
                info.model_transform.translate_mm[1],
                info.model_transform.translate_mm[2],
            );
        }
        crate::cli_println!("WCS Zero:     {}", info.wcs_description);
        crate::cli_println!(
            "WCS Origin:   ({:.3}, {:.3}, {:.3}) mm",
            info.wcs_frame.origin_world_mm[0],
            info.wcs_frame.origin_world_mm[1],
            info.wcs_frame.origin_world_mm[2]
        );
        crate::cli_println!(
            "Stock ({}): X:[{:.2}..{:.2}] Y:[{:.2}..{:.2}] Z:[{:.2}..{:.2}] mm ({:.2}x{:.2}x{:.2})",
            info.stock_kind,
            info.stock_aabb_wcs.min[0],
            info.stock_aabb_wcs.max[0],
            info.stock_aabb_wcs.min[1],
            info.stock_aabb_wcs.max[1],
            info.stock_aabb_wcs.min[2],
            info.stock_aabb_wcs.max[2],
            info.stock_aabb_wcs.size[0],
            info.stock_aabb_wcs.size[1],
            info.stock_aabb_wcs.size[2],
        );
        if !proj.setups[idx].stock_transform.is_identity() {
            crate::cli_println!(
                "Stock Xform:  rot=({:.2}°, {:.2}°, {:.2}°)  move=({:.3}, {:.3}, {:.3}) mm{}",
                info.stock_transform.rotate_deg[0],
                info.stock_transform.rotate_deg[1],
                info.stock_transform.rotate_deg[2],
                info.stock_transform.translate_mm[0],
                info.stock_transform.translate_mm[1],
                info.stock_transform.translate_mm[2],
                if info.stock_transform.has_xy_tilt {
                    " [XY-tilted -> Tri-Dexel]"
                } else {
                    ""
                },
            );
        }
        crate::cli_println!(
            "Part AABB:    X:[{:.2}..{:.2}] Y:[{:.2}..{:.2}] Z:[{:.2}..{:.2}] mm",
            info.model_aabb_wcs.min[0],
            info.model_aabb_wcs.max[0],
            info.model_aabb_wcs.min[1],
            info.model_aabb_wcs.max[1],
            info.model_aabb_wcs.min[2],
            info.model_aabb_wcs.max[2],
        );
        crate::cli_println!(
            "Z Planes:     Clearance={:.2} mm | Retract={:.2} mm | Fixtures={} | Ops={}",
            info.clearance_z_wcs,
            info.retract_z_wcs,
            info.fixture_count,
            info.operation_count
        );
        if let Some(rot) = &info.rotary_envelope {
            crate::cli_println!(
                "Rotary:       {:?} ({}-axis) | R_stock={:.2} mm | R_clear={:.2} mm | U:[{:.2}..{:.2}] mm | Chuck U:[{:.2}..{:.2}] mm",
                rot.mode,
                rot.axis_letter,
                rot.stock_outer_radius_mm,
                rot.clearance_radius_mm,
                rot.stock_u_min_mm,
                rot.stock_u_max_mm,
                rot.chuck_u_min_mm,
                rot.chuck_u_max_mm
            );
        }
        if let Some(pin) = &info.probed_pin_datum {
            crate::cli_println!(
                "Datum Pin:    '{}' ({}) @ grid ({}, {}) Ø{:.2} mm | Z={} | WCS anchored={} | Probe macro={}",
                pin.pin_name,
                pin.fixture_name,
                pin.grid_coord.col,
                pin.grid_coord.row,
                pin.pin_diameter_mm,
                pin.z_datum.label(),
                pin.wcs_anchored_to_pin,
                info.emit_probe_datum_macro
            );
            crate::cli_println!(
                "  Offsets:    WCS from Pin=({:+.3}, {:+.3}) mm | Part Ctr from Pin=({:+.3}, {:+.3}) mm",
                pin.wcs_origin_from_pin_xy_mm[0],
                pin.wcs_origin_from_pin_xy_mm[1],
                pin.part_center_from_pin_xy_mm[0],
                pin.part_center_from_pin_xy_mm[1]
            );
        }
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_setup_list_parts(
    args: SetupListPartsArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    #[derive(Debug, Serialize)]
    struct SetupPartEntryJson {
        part_key: String,
        model_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        body_index: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        instance_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pattern_id: Option<String>,
        display_name: String,
        included: bool,
        mirror_x: bool,
        mirror_y: bool,
        transform: SetupModelTransformJson,
        #[serde(skip_serializing_if = "Option::is_none")]
        aabb_mm: Option<AabbJson>,
    }

    #[derive(Debug, Serialize)]
    struct SetupListPartsJson {
        setup_index: usize,
        setup_id: String,
        setup_name: String,
        explicit_placements: bool,
        included_count: usize,
        total_count: usize,
        parts: Vec<SetupPartEntryJson>,
    }

    let loaded = load_project_or_chipz(&args.project)?;
    let proj = &loaded.proj;
    let idx = find_setup_index(proj, args.setup.as_deref())?;
    let part_cads = load_project_part_cads(proj, loaded.dir.as_deref())?;
    let effective = proj.effective_setup_part_placements(idx, &part_cads);

    let mut entries = Vec::with_capacity(effective.len());
    for pl in &effective {
        let part_key = pl.part_key().selector_string();
        let doc_opt = part_cads.get(&pl.model_id);
        let display_name = pl
            .body_name_hint
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                pl.body_index
                    .and_then(|bi| doc_opt.and_then(|d| d.body_display_name(chip_cad::BodyId(bi))))
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            })
            .unwrap_or_else(|| part_key.clone());
        let aabb_mm = doc_opt.and_then(|doc| {
            let bodies: Vec<chip_cad::BodyId> =
                pl.body_index.map(chip_cad::BodyId).into_iter().collect();
            let aabb = pl.posed_aabb_for_doc(doc, &bodies);
            aabb.is_valid().then(|| aabb.into())
        });
        entries.push(SetupPartEntryJson {
            part_key,
            model_id: pl.model_id.clone(),
            body_index: pl.body_index,
            instance_id: pl.instance_id.clone(),
            pattern_id: pl.pattern_id.clone(),
            display_name,
            included: pl.included,
            mirror_x: pl.mirror_x,
            mirror_y: pl.mirror_y,
            transform: pl.transform.into(),
            aabb_mm,
        });
    }

    let included_count = entries.iter().filter(|e| e.included).count();
    let payload = SetupListPartsJson {
        setup_index: idx,
        setup_id: proj.setups[idx].id.clone(),
        setup_name: proj.setups[idx].name.clone(),
        explicit_placements: !proj.setups[idx].part_placements.is_empty(),
        included_count,
        total_count: entries.len(),
        parts: entries,
    };

    if args.json {
        print_json(&payload)?;
    } else {
        crate::cli_println!(
            "=== Setup #{} Parts: '{}' [{}] ({}/{} included) ===",
            payload.setup_index,
            payload.setup_name,
            payload.setup_id,
            payload.included_count,
            payload.total_count
        );
        for p in &payload.parts {
            let state = if p.included { "INCLUDED" } else { "EXCLUDED" };
            let bounds_txt = match &p.aabb_mm {
                Some(b) => format!(
                    "X:[{:.2}..{:.2}] Y:[{:.2}..{:.2}] Z:[{:.2}..{:.2}] mm",
                    b.min[0], b.max[0], b.min[1], b.max[1], b.min[2], b.max[2]
                ),
                None => "empty".to_string(),
            };
            crate::cli_println!(
                "  [{state}] {} ('{}') | rot=({:.1}°, {:.1}°, {:.1}°) move=({:.2}, {:.2}, {:.2}) mm | {}",
                p.part_key,
                p.display_name,
                p.transform.rotate_deg[0],
                p.transform.rotate_deg[1],
                p.transform.rotate_deg[2],
                p.transform.translate_mm[0],
                p.transform.translate_mm[1],
                p.transform.translate_mm[2],
                bounds_txt
            );
        }
    }
    Ok(CliExitCode::SUCCESS)
}
