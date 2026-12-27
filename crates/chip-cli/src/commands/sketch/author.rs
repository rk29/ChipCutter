//! Sketch layer creation, parametric primitive/text authoring, editing, rebuild, and 2D group transform.

use std::path::{Path, PathBuf};

use chip_cad::{FaceId, SurfaceKind};
use chip_cam::cad_binding_to_sketch_face;
use chip_math::{ArcPolyline2D, ArcSegment2D, DVec2, EvalContext};
use chip_project::{
    CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession, SketchEntityInsert,
};
use chip_sketch::{
    FaceSketchOriginMode, HersheyFontKind, PointPatternSpec, PolygonSizingMode, RectAnchorMode,
    SketchAnchor, SketchEntity, SketchEntityEntry, SketchFontSource, SketchLayer, SketchPlaneRef,
    SketchTextSpec, SlotLengthMode, TextHAlign, TextVAlign,
};
use serde::Serialize;

use super::{
    CliSketchContext, EntityMutationJson,
    args::{
        SketchAddBoltCircleArgs, SketchAddCircleArgs, SketchAddPolygonArgs, SketchAddPolylineArgs,
        SketchAddRectArgs, SketchAddSlotArgs, SketchAddTextArgs, SketchCreateArgs,
    },
    sketch_eval_context,
};
use crate::{
    commands::{
        author_util::{
            find_setup_index, find_sketch_index, load_json_arg, parse_param_length_deferred,
            print_json, save_project_to_dest,
        },
        load_setup_cad_doc,
    },
    io::CliExitCode,
};

struct NewEntitySpec {
    project: PathBuf,
    sketch: String,
    id: Option<String>,
    name: Option<String>,
    sub_layer: Option<String>,
    construction: bool,
    output: Option<PathBuf>,
    json: bool,
    name_prefix: &'static str,
}

fn push_new_entity<F>(
    spec: NewEntitySpec,
    build_entity: F,
    text_summary: impl FnOnce(&str, &str, usize, &Path) -> String,
) -> Result<CliExitCode, Box<dyn std::error::Error>>
where
    F: FnOnce(&EvalContext) -> Result<SketchEntity, Box<dyn std::error::Error>>,
{
    let doc = ProjectDocument::load_from_path(&spec.project)?;
    let sk_idx = find_sketch_index(&doc, &spec.sketch)?;
    let eval_ctx = sketch_eval_context(&doc, sk_idx, spec.project.parent());
    let explicit_id = match spec.id {
        Some(id) => {
            if id.trim().is_empty() {
                return Err("--id must not be empty".into());
            }
            id
        }
        None => String::new(),
    };
    let entity_name = spec.name.unwrap_or_else(|| spec.name_prefix.to_string());
    let entity = build_entity(&eval_ctx)?;

    let mut sctx = CliSketchContext::load(&doc, spec.project.parent());
    if let SketchEntity::Text(ref txt) = entity
        && let SketchFontSource::CustomFile {
            ref path,
            ref sha256,
            ..
        } = txt.font
    {
        sctx.preload_custom_font(path, sha256);
    }
    let qctx = sctx.as_query_context();

    let mut session = ProjectSession::new(doc);
    let (sketch_id, entity_id, region_count, invalidated_setup_ids, invalidated_op_ids) =
        match session.execute_with_context(
            ProjectCommand::AddSketchEntity {
                sketch_idx: sk_idx,
                entity: SketchEntityInsert::Entry {
                    entry: Box::new(SketchEntityEntry {
                        id: explicit_id,
                        name: entity_name.clone(),
                        sub_layer: spec.sub_layer,
                        is_construction: spec.construction,
                        entity,
                    }),
                },
                undo_label: None,
            },
            &qctx,
        )? {
            CommandOutcome::SketchEntityAdded {
                sketch_id,
                entity_id,
                region_count,
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } => (
                sketch_id,
                entity_id,
                region_count,
                invalidated_setup_ids,
                invalidated_op_ids,
            ),
            _ => return Err("unexpected command outcome for AddSketchEntity".into()),
        };

    let entity_count = session.doc().sketches[sk_idx].entities.len();
    let dest = save_project_to_dest(session.doc(), &spec.project, spec.output)?;

    if spec.json {
        print_json(&EntityMutationJson {
            sketch_id,
            entity_id,
            entity_name,
            entity_count,
            region_count,
            output_path: dest.display().to_string(),
            invalidated_setup_ids,
            invalidated_op_ids,
        })?;
    } else {
        crate::cli_println!(
            "{}",
            text_summary(&entity_id, &sketch_id, region_count, &dest)
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_sketch_create(
    args: SketchCreateArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let doc = ProjectDocument::load_from_path(&args.project)?;
    let setup_idx = find_setup_index(&doc, Some(&args.setup))?;
    let setup_id = doc.setups[setup_idx].id.clone();
    let ctx = EvalContext::new(doc.display_units);
    let z_offset = parse_param_length_deferred(&args.z_offset, &ctx)?;
    let cut_depth = parse_param_length_deferred(&args.cut_depth, &ctx)?;

    let explicit_id = match args.id {
        Some(explicit) => {
            if explicit.trim().is_empty() {
                return Err("--id must not be empty".into());
            }
            explicit
        }
        None => String::new(),
    };

    let anchor = match args
        .anchor
        .trim()
        .to_ascii_lowercase()
        .replace('_', "-")
        .as_str()
    {
        "setup-xy" | "xy" => {
            let plane_ref = match args
                .plane_ref
                .trim()
                .to_ascii_lowercase()
                .replace('_', "-")
                .as_str()
            {
                "stock-top" => SketchPlaneRef::StockTop,
                "model-top" => SketchPlaneRef::ModelTop,
                "stock-bottom" => SketchPlaneRef::StockBottom,
                "wcs-origin" | "wcs" | "z0" => SketchPlaneRef::WcsOrigin,
                other => {
                    return Err(format!(
                        "invalid --plane-ref '{other}'; expected stock-top, model-top, stock-bottom, or wcs-origin"
                    )
                    .into());
                }
            };
            SketchAnchor::SetupXy {
                setup_id: setup_id.clone(),
                plane_ref,
                z_offset,
            }
        }
        "planar-face" | "face" => {
            let fid = args
                .face
                .ok_or("--anchor planar-face requires --face <face_id>")?;
            let cad_doc = load_setup_cad_doc(&doc, 0, args.project.parent())?;
            let face = cad_doc
                .face(FaceId(fid))
                .ok_or_else(|| format!("face #{fid} not found in CAD model"))?;
            if !matches!(face.surface, SurfaceKind::Plane { .. }) {
                return Err(format!("face #{fid} is not a planar face").into());
            }
            let binding = cad_doc
                .bind_face(FaceId(fid))
                .ok_or_else(|| format!("failed to bind planar face #{fid}"))?;
            let origin_mode = match args
                .origin_mode
                .trim()
                .to_ascii_lowercase()
                .replace('_', "-")
                .as_str()
            {
                "face-centroid" | "centroid" => FaceSketchOriginMode::FaceCentroid,
                "setup-wcs-projected" | "wcs" => FaceSketchOriginMode::SetupWcsProjected,
                other => {
                    return Err(format!(
                        "invalid --origin-mode '{other}'; expected face-centroid or setup-wcs-projected"
                    )
                    .into());
                }
            };
            SketchAnchor::PlanarFace {
                setup_id: setup_id.clone(),
                face_binding: cad_binding_to_sketch_face(&binding),
                origin_mode,
                x_axis_clock_deg: args.clock_deg,
                z_offset,
            }
        }
        other => {
            return Err(
                format!("invalid --anchor '{other}'; expected setup-xy or planar-face").into(),
            );
        }
    };

    let sctx = CliSketchContext::load(&doc, args.project.parent());
    let qctx = sctx.as_query_context();
    let mut sk = SketchLayer::new(explicit_id, args.name.clone(), setup_id.clone());
    sk.anchor = anchor;
    sk.cut_depth_default = cut_depth;

    let mut session = ProjectSession::new(doc);
    let (sk_id, saved_name) = match session.execute_with_context(
        ProjectCommand::AddSketch {
            sketch: Box::new(sk),
            initial_transform: None,
            undo_label: None,
        },
        &qctx,
    )? {
        CommandOutcome::SketchAdded {
            sketch_id, name, ..
        } => (sketch_id, name),
        _ => return Err("unexpected command outcome for AddSketch".into()),
    };
    let dest = save_project_to_dest(session.doc(), &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            id: String,
            name: String,
            setup_id: String,
            anchor: String,
            output_path: String,
        }
        print_json(&Resp {
            id: sk_id,
            name: saved_name,
            setup_id,
            anchor: args.anchor,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Created sketch '{}' ({}) anchored to setup '{}' -> {}",
            sk_id,
            saved_name,
            setup_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_sketch_add_rect(
    args: SketchAddRectArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let anchor = match args
        .anchor
        .trim()
        .to_ascii_lowercase()
        .replace('_', "-")
        .as_str()
    {
        "center" => RectAnchorMode::Center,
        "front-left" | "corner" => RectAnchorMode::FrontLeft,
        other => {
            return Err(
                format!("invalid --anchor '{other}'; expected center or front-left").into(),
            );
        }
    };
    let spec = NewEntitySpec {
        project: args.project,
        sketch: args.sketch,
        id: args.id,
        name: args.name,
        sub_layer: args.sub_layer,
        construction: args.construction,
        output: args.output,
        json: args.json,
        name_prefix: "Rectangle",
    };
    push_new_entity(
        spec,
        |ctx| {
            Ok(SketchEntity::Rectangle {
                anchor,
                x: parse_param_length_deferred(&args.x, ctx)?,
                y: parse_param_length_deferred(&args.y, ctx)?,
                width: parse_param_length_deferred(&args.width, ctx)?,
                height: parse_param_length_deferred(&args.height, ctx)?,
                corner_radius: parse_param_length_deferred(&args.corner_radius, ctx)?,
                rotation_deg: args.rotation,
            })
        },
        |eid, sid, regs, dest| {
            format!(
                "Added rectangle '{eid}' to sketch '{sid}' ({regs} region(s)) -> {}",
                dest.display()
            )
        },
    )
}

#[inline(never)]
pub fn run_sketch_add_circle(
    args: SketchAddCircleArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let spec = NewEntitySpec {
        project: args.project,
        sketch: args.sketch,
        id: args.id,
        name: args.name,
        sub_layer: args.sub_layer,
        construction: args.construction,
        output: args.output,
        json: args.json,
        name_prefix: "Circle",
    };
    push_new_entity(
        spec,
        |ctx| {
            Ok(SketchEntity::new_circle(
                parse_param_length_deferred(&args.x, ctx)?,
                parse_param_length_deferred(&args.y, ctx)?,
                parse_param_length_deferred(&args.diameter, ctx)?,
            ))
        },
        |eid, sid, regs, dest| {
            format!(
                "Added circle '{eid}' to sketch '{sid}' ({regs} region(s)) -> {}",
                dest.display()
            )
        },
    )
}

#[inline(never)]
pub fn run_sketch_add_slot(
    args: SketchAddSlotArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mode = match args
        .mode
        .trim()
        .to_ascii_lowercase()
        .replace('_', "-")
        .as_str()
    {
        "center-to-center" | "c2c" => SlotLengthMode::CenterToCenter,
        "overall-length" | "overall" => SlotLengthMode::OverallLength,
        other => {
            return Err(format!(
                "invalid --mode '{other}'; expected center-to-center or overall-length"
            )
            .into());
        }
    };
    let spec = NewEntitySpec {
        project: args.project,
        sketch: args.sketch,
        id: args.id,
        name: args.name,
        sub_layer: args.sub_layer,
        construction: args.construction,
        output: args.output,
        json: args.json,
        name_prefix: "Slot",
    };
    push_new_entity(
        spec,
        |ctx| {
            Ok(SketchEntity::Slot {
                mode,
                x: parse_param_length_deferred(&args.x, ctx)?,
                y: parse_param_length_deferred(&args.y, ctx)?,
                length: parse_param_length_deferred(&args.length, ctx)?,
                width: parse_param_length_deferred(&args.width, ctx)?,
                angle_deg: args.angle,
            })
        },
        |eid, sid, regs, dest| {
            format!(
                "Added slot '{eid}' to sketch '{sid}' ({regs} region(s)) -> {}",
                dest.display()
            )
        },
    )
}

#[inline(never)]
pub fn run_sketch_add_polygon(
    args: SketchAddPolygonArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    if args.sides < 3 {
        return Err("invalid --sides: must be >= 3".into());
    }
    let sizing = match args
        .sizing
        .trim()
        .to_ascii_lowercase()
        .replace('_', "-")
        .as_str()
    {
        "across-flats" | "flats" => PolygonSizingMode::AcrossFlats,
        "circumscribed" | "circumscribed-diameter" => PolygonSizingMode::CircumscribedDiameter,
        "inscribed" | "inscribed-diameter" => PolygonSizingMode::InscribedDiameter,
        other => {
            return Err(format!(
                "invalid --sizing '{other}'; expected across-flats, circumscribed, or inscribed"
            )
            .into());
        }
    };
    let sides = args.sides;
    let spec = NewEntitySpec {
        project: args.project,
        sketch: args.sketch,
        id: args.id,
        name: args.name,
        sub_layer: args.sub_layer,
        construction: args.construction,
        output: args.output,
        json: args.json,
        name_prefix: "Polygon",
    };
    push_new_entity(
        spec,
        |ctx| {
            Ok(SketchEntity::RegularPolygon {
                center_x: parse_param_length_deferred(&args.x, ctx)?,
                center_y: parse_param_length_deferred(&args.y, ctx)?,
                sides,
                sizing,
                diameter: parse_param_length_deferred(&args.diameter, ctx)?,
                corner_radius: parse_param_length_deferred(&args.corner_radius, ctx)?,
                rotation_deg: args.rotation,
            })
        },
        |eid, sid, regs, dest| {
            format!(
                "Added {sides}-sided polygon '{eid}' to sketch '{sid}' ({regs} region(s)) -> {}",
                dest.display()
            )
        },
    )
}

fn parse_points_polyline(raw: &str, closed: bool) -> Result<ArcPolyline2D, String> {
    let mut pts: Vec<DVec2> = Vec::new();
    for pair in raw.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let (xs, ys) = pair
            .split_once(',')
            .ok_or_else(|| format!("invalid point '{pair}' (expected 'x,y')"))?;
        let x: f64 = xs
            .trim()
            .parse()
            .map_err(|_| format!("invalid X '{xs}' in '{pair}'"))?;
        let y: f64 = ys
            .trim()
            .parse()
            .map_err(|_| format!("invalid Y '{ys}' in '{pair}'"))?;
        if !x.is_finite() || !y.is_finite() {
            return Err(format!("non-finite coordinate in '{pair}'"));
        }
        pts.push(DVec2::new(x, y));
    }
    if pts.len() < 2 {
        return Err("polyline requires at least 2 points".to_string());
    }
    let mut segments = Vec::with_capacity(pts.len());
    for w in pts.windows(2) {
        if w[0].distance(w[1]) > 1e-9 {
            segments.push(ArcSegment2D::Line {
                start: w[0],
                end: w[1],
            });
        }
    }
    if closed {
        let first = pts[0];
        let last = pts[pts.len() - 1];
        if last.distance(first) > 1e-9 {
            segments.push(ArcSegment2D::Line {
                start: last,
                end: first,
            });
        }
    }
    if segments.is_empty() {
        return Err("polyline has zero non-degenerate segments".to_string());
    }
    Ok(ArcPolyline2D { segments, closed })
}

#[inline(never)]
pub fn run_sketch_add_polyline(
    args: SketchAddPolylineArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let polyline = if let Some(ref pj) = args.polyline_json {
        let val = load_json_arg(pj)?;
        serde_json::from_value::<ArcPolyline2D>(val)?
    } else if let Some(ref pts) = args.points {
        parse_points_polyline(pts, args.closed)?
    } else {
        return Err(
            "provide either --points <x1,y1;x2,y2;...> or --polyline-json <json|@file>".into(),
        );
    };
    let spec = NewEntitySpec {
        project: args.project,
        sketch: args.sketch,
        id: args.id,
        name: args.name,
        sub_layer: args.sub_layer,
        construction: args.construction,
        output: args.output,
        json: args.json,
        name_prefix: "Polyline",
    };
    push_new_entity(
        spec,
        |ctx| {
            Ok(SketchEntity::Polyline {
                polyline,
                translate_x: parse_param_length_deferred(&args.translate_x, ctx)?,
                translate_y: parse_param_length_deferred(&args.translate_y, ctx)?,
                scale: args.scale,
                rotation_deg: args.rotation,
            })
        },
        |eid, sid, regs, dest| {
            format!(
                "Added polyline '{eid}' to sketch '{sid}' ({regs} region(s)) -> {}",
                dest.display()
            )
        },
    )
}

#[inline(never)]
pub fn run_sketch_add_bolt_circle(
    args: SketchAddBoltCircleArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    if args.count == 0 {
        return Err("invalid --count: must be >= 1".into());
    }
    let count = args.count;
    let spec = NewEntitySpec {
        project: args.project,
        sketch: args.sketch,
        id: args.id,
        name: args.name,
        sub_layer: args.sub_layer,
        construction: args.construction,
        output: args.output,
        json: args.json,
        name_prefix: "Bolt Circle",
    };
    push_new_entity(
        spec,
        |ctx| {
            Ok(SketchEntity::PointPattern(PointPatternSpec::BoltCircle {
                center_x: parse_param_length_deferred(&args.x, ctx)?,
                center_y: parse_param_length_deferred(&args.y, ctx)?,
                bolt_circle_diameter: parse_param_length_deferred(&args.bcd, ctx)?,
                hole_diameter: parse_param_length_deferred(&args.hole_diameter, ctx)?,
                count,
                start_angle_deg: args.start_angle,
            }))
        },
        |eid, sid, _, dest| {
            format!(
                "Added {count}-hole bolt circle '{eid}' to sketch '{sid}' -> {}",
                dest.display()
            )
        },
    )
}

fn parse_font_source(raw: &str) -> Result<SketchFontSource, String> {
    let trimmed = raw.trim();
    if let Some(path) = trimmed.strip_prefix('@') {
        let bytes =
            std::fs::read(path).map_err(|e| format!("failed to read custom font '{path}': {e}"))?;
        chip_sketch::validate_ttf_font_bytes(&bytes, 0)
            .map_err(|e| format!("corrupt or unsupported custom font '{path}': {e}"))?;
        let sha256 = chip_project::compute_sha256_hex(&bytes);
        return Ok(SketchFontSource::CustomFile {
            path: path.to_string(),
            sha256,
            face_index: 0,
        });
    }
    match trimmed.to_ascii_lowercase().replace('_', "-").as_str() {
        "outline" | "sans" | "builtin" | "ttf" | "dejavu" => Ok(SketchFontSource::BuiltinSansBold),
        "hershey" | "hershey-simplex" | "simplex" => Ok(SketchFontSource::Hershey {
            font: HersheyFontKind::SimplexSans,
        }),
        "hershey-duplex" | "duplex" => Ok(SketchFontSource::Hershey {
            font: HersheyFontKind::DuplexRoman,
        }),
        "hershey-mono" | "mono" => Ok(SketchFontSource::Hershey {
            font: HersheyFontKind::Mono,
        }),
        "hershey-script" | "script" => Ok(SketchFontSource::Hershey {
            font: HersheyFontKind::Script,
        }),
        other => Err(format!(
            "invalid --font '{other}'; expected outline, hershey, hershey-simplex, hershey-duplex, hershey-mono, hershey-script, or @<font.ttf>"
        )),
    }
}

#[inline(never)]
pub fn run_sketch_add_text(
    args: SketchAddTextArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let font = parse_font_source(&args.font)?;
    let h_align = match args.h_align.trim().to_ascii_lowercase().as_str() {
        "left" => TextHAlign::Left,
        "center" | "centre" => TextHAlign::Center,
        "right" => TextHAlign::Right,
        other => {
            return Err(
                format!("invalid --h-align '{other}'; expected left, center, or right").into(),
            );
        }
    };
    let v_align = match args.v_align.trim().to_ascii_lowercase().as_str() {
        "baseline" | "bottom" => TextVAlign::Baseline,
        "middle" | "center" => TextVAlign::Middle,
        "top" => TextVAlign::Top,
        other => {
            return Err(
                format!("invalid --v-align '{other}'; expected baseline, middle, or top").into(),
            );
        }
    };
    let spec = NewEntitySpec {
        project: args.project,
        sketch: args.sketch,
        id: args.id,
        name: args.name,
        sub_layer: args.sub_layer,
        construction: args.construction,
        output: args.output,
        json: args.json,
        name_prefix: "Text",
    };
    push_new_entity(
        spec,
        |ctx| {
            Ok(SketchEntity::Text(SketchTextSpec {
                content: args.text,
                font,
                cap_height: parse_param_length_deferred(&args.height, ctx)?,
                x: parse_param_length_deferred(&args.x, ctx)?,
                y: parse_param_length_deferred(&args.y, ctx)?,
                h_align,
                v_align,
                letter_spacing: parse_param_length_deferred(&args.spacing, ctx)?,
                line_spacing_factor: args.line_spacing,
                rotation_deg: args.rotation,
                mirror_x: args.mirror_x,
                ..SketchTextSpec::default()
            }))
        },
        |eid, sid, regs, dest| {
            format!(
                "Added text '{eid}' to sketch '{sid}' ({regs} region(s)) -> {}",
                dest.display()
            )
        },
    )
}
