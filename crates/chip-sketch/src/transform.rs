//! 2D whole-drawing group bounding box & affine transform engine (`chip-sketch`).

use chip_math::{Aabb2, ArcPolyline2D, ArcSegment2D, DVec2, ParamLength};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    model::{SketchEntity, SketchLayer},
    primitives::{PointPatternSpec, RectAnchorMode, transform_arc_polyline_2d},
    typography::CustomFontMap,
};

/// Errors returned when validating or applying a [`SketchTransform2D`] to a [`SketchLayer`].
#[derive(Debug, Clone, PartialEq, Error)]
pub enum SketchError {
    #[error("sketch layer has no entities to transform")]
    EmptyLayer,
    #[error("sketch layer has no measurable 2D bounding box")]
    EmptyBounds,
    #[error("scale factor ({sx}, {sy}) must be finite and strictly positive (> 0)")]
    InvalidScale { sx: f64, sy: f64 },
    #[error("fit dimension {dimension} ({value_mm}) must be finite and strictly positive (> 0)")]
    InvalidFitDimension {
        dimension: &'static str,
        value_mm: f64,
    },
    #[error("fit_width_mm and fit_height_mm cannot both be specified simultaneously")]
    ConflictingFitDimensions,
    #[error("cannot fit {dimension} when current group extent is {extent_mm:.6} mm")]
    ZeroExtentForFit {
        dimension: &'static str,
        extent_mm: f64,
    },
    #[error("{field} must be finite (got {value})")]
    NonFiniteInput { field: &'static str, value: f64 },
    #[error("non-uniform scale ({sx}, {sy}) is not supported for {entity_kind}")]
    UnsupportedNonUniformScale {
        entity_kind: &'static str,
        sx: f64,
        sy: f64,
    },
}

/// Pivot anchor for [`SketchTransform2D`].
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SketchTransformAnchor {
    /// Center of [`SketchLayer::bounding_box_2d()`].
    #[default]
    GroupCenter,
    /// World sketch origin `(0.0, 0.0)`.
    Origin,
    /// Explicit `(x_mm, y_mm)` pivot in sketch coordinates.
    Custom(f64, f64),
}

/// Whole-drawing 2D group transform specification (`f64` millimeters, CCW degrees).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SketchTransform2D {
    pub scale_xy: (f64, f64),
    pub fit_width_mm: Option<f64>,
    pub fit_height_mm: Option<f64>,
    pub rotation_deg: f64,
    pub translate_mm: (f64, f64),
    pub center_at_origin: bool,
    pub anchor: SketchTransformAnchor,
}

impl Default for SketchTransform2D {
    fn default() -> Self {
        Self {
            scale_xy: (1.0, 1.0),
            fit_width_mm: None,
            fit_height_mm: None,
            rotation_deg: 0.0,
            translate_mm: (0.0, 0.0),
            center_at_origin: false,
            anchor: SketchTransformAnchor::GroupCenter,
        }
    }
}

impl SketchTransform2D {
    /// Creates a uniform scale transform around [`SketchTransformAnchor::GroupCenter`].
    pub fn uniform_scale(scale: f64) -> Self {
        Self {
            scale_xy: (scale, scale),
            ..Self::default()
        }
    }

    /// Creates a uniform scale-to-fit-width transform around [`SketchTransformAnchor::GroupCenter`].
    pub fn fit_width(width_mm: f64) -> Self {
        Self {
            fit_width_mm: Some(width_mm),
            ..Self::default()
        }
    }

    /// Creates a uniform scale-to-fit-height transform around [`SketchTransformAnchor::GroupCenter`].
    pub fn fit_height(height_mm: f64) -> Self {
        Self {
            fit_height_mm: Some(height_mm),
            ..Self::default()
        }
    }

    #[must_use]
    pub fn with_scale_xy(mut self, sx: f64, sy: f64) -> Self {
        self.scale_xy = (sx, sy);
        self
    }

    #[must_use]
    pub fn with_rotation_deg(mut self, rotation_deg: f64) -> Self {
        self.rotation_deg = rotation_deg;
        self
    }

    #[must_use]
    pub fn with_translate_mm(mut self, dx_mm: f64, dy_mm: f64) -> Self {
        self.translate_mm = (dx_mm, dy_mm);
        self
    }

    #[must_use]
    pub fn with_center_at_origin(mut self, center_at_origin: bool) -> Self {
        self.center_at_origin = center_at_origin;
        self
    }

    #[must_use]
    pub fn with_anchor(mut self, anchor: SketchTransformAnchor) -> Self {
        self.anchor = anchor;
        self
    }
}

/// Computes the tight 2D bounding box (`mm`) across entities in `layer`, using `custom_fonts`
/// when evaluating custom TrueType/OpenType text entities.
pub(crate) fn compute_layer_bounding_box_2d_with_fonts(
    layer: &SketchLayer,
    custom_fonts: Option<&CustomFontMap>,
) -> Option<Aabb2> {
    let mut aabb = Aabb2::EMPTY;
    for ent in &layer.entities {
        if ent.is_construction {
            continue;
        }
        for poly in ent.entity.to_arc_polylines(custom_fonts) {
            let b = poly.exact_aabb();
            if b.is_valid() {
                aabb = aabb.union(&b);
            }
        }
    }
    if !aabb.is_valid() {
        for ent in &layer.entities {
            for poly in ent.entity.to_arc_polylines(custom_fonts) {
                let b = poly.exact_aabb();
                if b.is_valid() {
                    aabb = aabb.union(&b);
                }
            }
        }
    }
    aabb.is_valid().then_some(aabb)
}

/// Validates `transform` against `layer` and returns `(sx, sy, pivot)`.
fn resolve_scale_and_pivot(
    layer: &SketchLayer,
    transform: &SketchTransform2D,
    custom_fonts: Option<&CustomFontMap>,
) -> Result<(f64, f64, DVec2), SketchError> {
    if layer.entities.is_empty() {
        return Err(SketchError::EmptyLayer);
    }

    let (sx_in, sy_in) = transform.scale_xy;
    if !sx_in.is_finite() || !sy_in.is_finite() || sx_in <= 0.0 || sy_in <= 0.0 {
        return Err(SketchError::InvalidScale {
            sx: sx_in,
            sy: sy_in,
        });
    }
    if !transform.rotation_deg.is_finite() {
        return Err(SketchError::NonFiniteInput {
            field: "rotation_deg",
            value: transform.rotation_deg,
        });
    }
    if !transform.translate_mm.0.is_finite() {
        return Err(SketchError::NonFiniteInput {
            field: "translate_mm.x",
            value: transform.translate_mm.0,
        });
    }
    if !transform.translate_mm.1.is_finite() {
        return Err(SketchError::NonFiniteInput {
            field: "translate_mm.y",
            value: transform.translate_mm.1,
        });
    }
    if let SketchTransformAnchor::Custom(ax, ay) = transform.anchor {
        if !ax.is_finite() {
            return Err(SketchError::NonFiniteInput {
                field: "anchor.x",
                value: ax,
            });
        }
        if !ay.is_finite() {
            return Err(SketchError::NonFiniteInput {
                field: "anchor.y",
                value: ay,
            });
        }
    }

    if transform.fit_width_mm.is_some() && transform.fit_height_mm.is_some() {
        return Err(SketchError::ConflictingFitDimensions);
    }
    if let Some(w) = transform.fit_width_mm
        && (!w.is_finite() || w <= 0.0)
    {
        return Err(SketchError::InvalidFitDimension {
            dimension: "fit_width_mm",
            value_mm: w,
        });
    }
    if let Some(h) = transform.fit_height_mm
        && (!h.is_finite() || h <= 0.0)
    {
        return Err(SketchError::InvalidFitDimension {
            dimension: "fit_height_mm",
            value_mm: h,
        });
    }

    let bbox = compute_layer_bounding_box_2d_with_fonts(layer, custom_fonts)
        .ok_or(SketchError::EmptyBounds)?;

    let (sx, sy) = if let Some(target_w) = transform.fit_width_mm {
        let cur_w = bbox.size().x;
        if !cur_w.is_finite() || cur_w <= 1e-9 {
            return Err(SketchError::ZeroExtentForFit {
                dimension: "fit_width_mm",
                extent_mm: cur_w,
            });
        }
        let s = target_w / cur_w;
        (s, s)
    } else if let Some(target_h) = transform.fit_height_mm {
        let cur_h = bbox.size().y;
        if !cur_h.is_finite() || cur_h <= 1e-9 {
            return Err(SketchError::ZeroExtentForFit {
                dimension: "fit_height_mm",
                extent_mm: cur_h,
            });
        }
        let s = target_h / cur_h;
        (s, s)
    } else {
        (sx_in, sy_in)
    };

    let pivot = match transform.anchor {
        SketchTransformAnchor::GroupCenter => bbox.center(),
        SketchTransformAnchor::Origin => DVec2::ZERO,
        SketchTransformAnchor::Custom(x, y) => DVec2::new(x, y),
    };

    Ok((sx, sy, pivot))
}

#[derive(Debug, Clone, Copy)]
struct Affine2D {
    pivot: DVec2,
    sx: f64,
    sy: f64,
    sin_a: f64,
    cos_a: f64,
    rotation_deg: f64,
    translate: DVec2,
}

impl Affine2D {
    fn new(pivot: DVec2, sx: f64, sy: f64, rotation_deg: f64, translate: DVec2) -> Self {
        let (sin_a, cos_a) = rotation_deg.to_radians().sin_cos();
        Self {
            pivot,
            sx,
            sy,
            sin_a,
            cos_a,
            rotation_deg,
            translate,
        }
    }

    fn is_uniform(&self) -> bool {
        (self.sx - self.sy).abs() <= 1e-9
    }

    fn uniform_scale(&self) -> f64 {
        0.5 * (self.sx + self.sy)
    }

    fn transform_point(&self, p: DVec2) -> DVec2 {
        let d = DVec2::new(
            (p.x - self.pivot.x) * self.sx,
            (p.y - self.pivot.y) * self.sy,
        );
        self.pivot
            + DVec2::new(
                d.x * self.cos_a - d.y * self.sin_a,
                d.x * self.sin_a + d.y * self.cos_a,
            )
            + self.translate
    }
}

fn transform_polyline_segments(poly: &ArcPolyline2D, xform: &Affine2D) -> ArcPolyline2D {
    if xform.is_uniform() {
        let s = xform.uniform_scale();
        let segments = poly
            .segments
            .iter()
            .map(|seg| match *seg {
                ArcSegment2D::Line { start, end } => ArcSegment2D::Line {
                    start: xform.transform_point(start),
                    end: xform.transform_point(end),
                },
                ArcSegment2D::Arc {
                    start,
                    end,
                    center,
                    radius,
                    ccw,
                } => ArcSegment2D::Arc {
                    start: xform.transform_point(start),
                    end: xform.transform_point(end),
                    center: xform.transform_point(center),
                    radius: radius * s,
                    ccw,
                },
            })
            .collect();
        return ArcPolyline2D {
            segments,
            closed: poly.closed,
        };
    }

    // Non-uniform scale: flatten circular arcs into line chords so elliptical deformation stays exact.
    let mut segments = Vec::with_capacity(poly.segments.len());
    for seg in &poly.segments {
        match *seg {
            ArcSegment2D::Line { start, end } => {
                segments.push(ArcSegment2D::Line {
                    start: xform.transform_point(start),
                    end: xform.transform_point(end),
                });
            }
            ArcSegment2D::Arc {
                start,
                end,
                center,
                radius,
                ccw,
            } => {
                let a0 = (start.y - center.y).atan2(start.x - center.x);
                let a1 = (end.y - center.y).atan2(end.x - center.x);
                let mut sweep = if ccw { a1 - a0 } else { a0 - a1 };
                if sweep <= 1e-9 {
                    sweep += std::f64::consts::TAU;
                }
                let steps = ((sweep / (5.0_f64.to_radians())).ceil() as usize).clamp(4, 144);
                let mut prev = xform.transform_point(start);
                for i in 1..=steps {
                    let t = (i as f64) / (steps as f64);
                    let ang = if ccw { a0 + sweep * t } else { a0 - sweep * t };
                    let raw = if i == steps {
                        end
                    } else {
                        center + DVec2::new(ang.cos(), ang.sin()) * radius
                    };
                    let next = xform.transform_point(raw);
                    if prev.distance(next) > 1e-7 {
                        segments.push(ArcSegment2D::Line {
                            start: prev,
                            end: next,
                        });
                        prev = next;
                    }
                }
            }
        }
    }
    ArcPolyline2D {
        segments,
        closed: poly.closed,
    }
}

fn bake_entity_to_polyline(entity: &SketchEntity, xform: &Affine2D) -> Option<SketchEntity> {
    let polys = entity.to_arc_polylines(None);
    let first = polys.into_iter().next()?;
    let transformed = transform_polyline_segments(&first, xform);
    Some(SketchEntity::new_polyline(transformed))
}

fn transform_entity(entity: &mut SketchEntity, xform: &Affine2D) {
    let uniform = xform.is_uniform();
    let s = xform.uniform_scale();
    match entity {
        SketchEntity::Polyline {
            polyline,
            translate_x,
            translate_y,
            scale,
            rotation_deg,
        } => {
            let t = DVec2::new(translate_x.value_mm, translate_y.value_mm);
            let baked = if t.length_squared() <= 1e-12
                && (*scale - 1.0).abs() <= 1e-9
                && rotation_deg.abs() <= 1e-9
            {
                polyline.clone()
            } else {
                transform_arc_polyline_2d(polyline, t, *scale, *rotation_deg)
            };
            *polyline = transform_polyline_segments(&baked, xform);
            *translate_x = ParamLength::from_mm(0.0);
            *translate_y = ParamLength::from_mm(0.0);
            *scale = 1.0;
            *rotation_deg = 0.0;
        }
        SketchEntity::Circle {
            center_x,
            center_y,
            center_xy,
            diameter,
        } => {
            let c = center_xy.unwrap_or_else(|| DVec2::new(center_x.value_mm, center_y.value_mm));
            if uniform {
                let nc = xform.transform_point(c);
                *center_x = ParamLength::from_mm(nc.x);
                *center_y = ParamLength::from_mm(nc.y);
                *center_xy = None;
                *diameter = ParamLength::from_mm(diameter.value_mm * s);
            } else if let Some(baked) = bake_entity_to_polyline(entity, xform) {
                *entity = baked;
            }
        }
        SketchEntity::Rectangle {
            anchor,
            x,
            y,
            width,
            height,
            corner_radius,
            rotation_deg,
        } => {
            if uniform {
                let hw = 0.5 * width.value_mm;
                let hh = 0.5 * height.value_mm;
                let center_world = match anchor {
                    RectAnchorMode::Center => DVec2::new(x.value_mm, y.value_mm),
                    RectAnchorMode::FrontLeft => {
                        let (sr, cr) = rotation_deg.to_radians().sin_cos();
                        DVec2::new(x.value_mm, y.value_mm)
                            + DVec2::new(cr * hw - sr * hh, sr * hw + cr * hh)
                    }
                };
                let nc = xform.transform_point(center_world);
                *anchor = RectAnchorMode::Center;
                *x = ParamLength::from_mm(nc.x);
                *y = ParamLength::from_mm(nc.y);
                *width = ParamLength::from_mm(width.value_mm * s);
                *height = ParamLength::from_mm(height.value_mm * s);
                *corner_radius = ParamLength::from_mm(corner_radius.value_mm * s);
                *rotation_deg += xform.rotation_deg;
            } else if let Some(baked) = bake_entity_to_polyline(entity, xform) {
                *entity = baked;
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
            if uniform {
                let nc = xform.transform_point(DVec2::new(x.value_mm, y.value_mm));
                *x = ParamLength::from_mm(nc.x);
                *y = ParamLength::from_mm(nc.y);
                *length = ParamLength::from_mm(length.value_mm * s);
                *width = ParamLength::from_mm(width.value_mm * s);
                *angle_deg += xform.rotation_deg;
            } else if let Some(baked) = bake_entity_to_polyline(entity, xform) {
                *entity = baked;
            }
        }
        SketchEntity::RegularPolygon {
            center_x,
            center_y,
            diameter,
            corner_radius,
            rotation_deg,
            ..
        } => {
            if uniform {
                let nc = xform.transform_point(DVec2::new(center_x.value_mm, center_y.value_mm));
                *center_x = ParamLength::from_mm(nc.x);
                *center_y = ParamLength::from_mm(nc.y);
                *diameter = ParamLength::from_mm(diameter.value_mm * s);
                *corner_radius = ParamLength::from_mm(corner_radius.value_mm * s);
                *rotation_deg += xform.rotation_deg;
            } else if let Some(baked) = bake_entity_to_polyline(entity, xform) {
                *entity = baked;
            }
        }
        SketchEntity::PointPattern(pat) => match pat {
            PointPatternSpec::Single {
                x,
                y,
                hole_diameter,
            } => {
                let np = xform.transform_point(DVec2::new(x.value_mm, y.value_mm));
                *x = ParamLength::from_mm(np.x);
                *y = ParamLength::from_mm(np.y);
                *hole_diameter = ParamLength::from_mm(hole_diameter.value_mm * s);
            }
            PointPatternSpec::LinearGrid {
                origin_x,
                origin_y,
                spacing_x,
                spacing_y,
                angle_deg,
                hole_diameter,
                ..
            } => {
                let no = xform.transform_point(DVec2::new(origin_x.value_mm, origin_y.value_mm));
                *origin_x = ParamLength::from_mm(no.x);
                *origin_y = ParamLength::from_mm(no.y);
                if uniform {
                    *spacing_x = ParamLength::from_mm(spacing_x.value_mm * s);
                    *spacing_y = ParamLength::from_mm(spacing_y.value_mm * s);
                } else if is_quarter_turn_swapped(*angle_deg) {
                    *spacing_x = ParamLength::from_mm(spacing_x.value_mm * xform.sy);
                    *spacing_y = ParamLength::from_mm(spacing_y.value_mm * xform.sx);
                } else {
                    *spacing_x = ParamLength::from_mm(spacing_x.value_mm * xform.sx);
                    *spacing_y = ParamLength::from_mm(spacing_y.value_mm * xform.sy);
                }
                *angle_deg += xform.rotation_deg;
                *hole_diameter = ParamLength::from_mm(hole_diameter.value_mm * s);
            }
            PointPatternSpec::BoltCircle {
                center_x,
                center_y,
                bolt_circle_diameter,
                hole_diameter,
                start_angle_deg,
                ..
            } => {
                let nc = xform.transform_point(DVec2::new(center_x.value_mm, center_y.value_mm));
                *center_x = ParamLength::from_mm(nc.x);
                *center_y = ParamLength::from_mm(nc.y);
                *bolt_circle_diameter = ParamLength::from_mm(bolt_circle_diameter.value_mm * s);
                *hole_diameter = ParamLength::from_mm(hole_diameter.value_mm * s);
                *start_angle_deg += xform.rotation_deg;
            }
        },
        SketchEntity::Text(txt) => {
            let no = xform.transform_point(DVec2::new(txt.x.value_mm, txt.y.value_mm));
            txt.x = ParamLength::from_mm(no.x);
            txt.y = ParamLength::from_mm(no.y);
            txt.cap_height = ParamLength::from_mm(txt.cap_height.value_mm * s);
            txt.letter_spacing = ParamLength::from_mm(txt.letter_spacing.value_mm * s);
            txt.rotation_deg += xform.rotation_deg;
        }
    }
}

fn is_axis_aligned_angle_deg(angle_deg: f64) -> bool {
    let rem = angle_deg.rem_euclid(90.0);
    rem <= 1e-6 || (90.0 - rem).abs() <= 1e-6
}

fn is_quarter_turn_swapped(angle_deg: f64) -> bool {
    let rem = angle_deg.rem_euclid(180.0);
    (rem - 90.0).abs() <= 1e-6
}

fn validate_non_uniform_entities(layer: &SketchLayer, sx: f64, sy: f64) -> Result<(), SketchError> {
    if (sx - sy).abs() <= 1e-9 {
        return Ok(());
    }
    for entry in &layer.entities {
        match &entry.entity {
            SketchEntity::PointPattern(PointPatternSpec::LinearGrid { angle_deg, .. })
                if !is_axis_aligned_angle_deg(*angle_deg) =>
            {
                return Err(SketchError::UnsupportedNonUniformScale {
                    entity_kind: "rotated LinearGrid point pattern",
                    sx,
                    sy,
                });
            }
            SketchEntity::PointPattern(PointPatternSpec::BoltCircle { .. }) => {
                return Err(SketchError::UnsupportedNonUniformScale {
                    entity_kind: "BoltCircle point pattern",
                    sx,
                    sy,
                });
            }
            _ => {}
        }
    }
    Ok(())
}

/// Applies `transform` to all entities on `layer` as a single cohesive 2D group,
/// optionally centers the post-scale/rotate group at `(0, 0)`, translates by `translate_mm`,
/// and rebuilds `layer.regions`.
pub(crate) fn apply_group_transform_2d(
    layer: &mut SketchLayer,
    transform: &SketchTransform2D,
    custom_fonts: Option<&CustomFontMap>,
) -> Result<Aabb2, SketchError> {
    let (sx, sy, pivot) = resolve_scale_and_pivot(layer, transform, custom_fonts)?;
    validate_non_uniform_entities(layer, sx, sy)?;

    // Pass 1: scale + rotate around `pivot`
    let scale_rotate = Affine2D::new(pivot, sx, sy, transform.rotation_deg, DVec2::ZERO);
    for entry in &mut layer.entities {
        transform_entity(&mut entry.entity, &scale_rotate);
    }

    // Pass 2: optional center_at_origin + explicit translation
    let mut total_translate = DVec2::new(transform.translate_mm.0, transform.translate_mm.1);
    if transform.center_at_origin
        && let Some(post_sr_bbox) = compute_layer_bounding_box_2d_with_fonts(layer, custom_fonts)
    {
        total_translate -= post_sr_bbox.center();
    }
    if total_translate.length_squared() > 1e-18 {
        let translate_only = Affine2D::new(DVec2::ZERO, 1.0, 1.0, 0.0, total_translate);
        for entry in &mut layer.entities {
            transform_entity(&mut entry.entity, &translate_only);
        }
    }

    layer.rebuild_regions(custom_fonts);
    compute_layer_bounding_box_2d_with_fonts(layer, custom_fonts).ok_or(SketchError::EmptyBounds)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_fixtures::{sample_badge_logo_svg, sample_router_panel_dxf};
    use chip_math::{EvalContext, approx_eq};

    use super::*;
    use crate::{
        dxf_import::{DxfImportOptions, import_dxf_bytes},
        model::{SketchEntityEntry, create_default_sketch_entity},
        primitives::{PolygonSizingMode, SlotLengthMode},
        svg_import::{SvgImportOptions, import_svg_bytes},
        typography::{HersheyFontKind, SketchFontSource, SketchTextSpec},
    };

    #[test]
    fn mixed_dxf_circle_and_polyline_scales_fit_centers_and_rebuilds_regions() {
        let dxf_bytes = sample_router_panel_dxf();
        let mut sk = import_dxf_bytes(&dxf_bytes, &DxfImportOptions::default())
            .unwrap()
            .sketch;

        let orig_bbox = sk.bounding_box_2d().unwrap();
        let orig_w = orig_bbox.size().x;
        let orig_h = orig_bbox.size().y;
        let orig_regions = sk.regions.len();
        assert!(orig_regions > 0);
        assert_eq!(sk.circle_count(), 4);

        // Fit width to 200 mm and center at origin
        let target_w = 200.0;
        let expected_scale = target_w / orig_w;
        let new_bbox = sk
            .transform_entities(
                &SketchTransform2D::fit_width(target_w).with_center_at_origin(true),
                None,
            )
            .unwrap();

        assert!(approx_eq(new_bbox.size().x, target_w, 1e-4));
        assert!(approx_eq(new_bbox.size().y, orig_h * expected_scale, 1e-4));
        assert!(approx_eq(new_bbox.center().x, 0.0, 1e-6));
        assert!(approx_eq(new_bbox.center().y, 0.0, 1e-6));
        assert_eq!(sk.regions.len(), orig_regions);
        assert_eq!(sk.circle_count(), 4);

        // Fit height back to 100 mm around Origin
        let target_h = 100.0;
        let b2 = sk
            .transform_entities(
                &SketchTransform2D::fit_height(target_h).with_anchor(SketchTransformAnchor::Origin),
                None,
            )
            .unwrap();
        assert!(approx_eq(b2.size().y, target_h, 1e-4));
        assert!(approx_eq(b2.center().x, 0.0, 1e-6));
        assert!(approx_eq(b2.center().y, 0.0, 1e-6));
    }

    #[test]
    fn svg_import_group_rotate_90_swaps_width_and_height() {
        let svg = sample_badge_logo_svg();
        let mut sk = import_svg_bytes(svg.as_bytes(), &SvgImportOptions::default())
            .unwrap()
            .sketch;
        let b0 = sk.bounding_box_2d().unwrap();
        let w0 = b0.size().x;
        let h0 = b0.size().y;

        let b1 = sk
            .transform_entities(
                &SketchTransform2D::uniform_scale(0.5)
                    .with_rotation_deg(90.0)
                    .with_center_at_origin(true),
                None,
            )
            .unwrap();
        assert!(approx_eq(b1.size().x, h0 * 0.5, 0.1));
        assert!(approx_eq(b1.size().y, w0 * 0.5, 0.1));
        assert!(approx_eq(b1.center().x, 0.0, 1e-5));
        assert!(approx_eq(b1.center().y, 0.0, 1e-5));
    }

    #[test]
    fn all_seven_entity_variants_transform_and_clear_stale_expressions() {
        let mut ctx = EvalContext::default();
        ctx.set_var("w", 40.0);

        let mut layer = SketchLayer::new("sk_all", "All Seven", "setup_1");
        // 1. Rectangle (FrontLeft + parametric expression)
        layer.entities.push(SketchEntityEntry {
            id: "rect".to_string(),
            name: "Rect".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Rectangle {
                anchor: RectAnchorMode::FrontLeft,
                x: ParamLength::from_mm(0.0),
                y: ParamLength::from_mm(0.0),
                width: ParamLength::parse("w", &ctx).unwrap(),
                height: ParamLength::from_mm(20.0),
                corner_radius: ParamLength::from_mm(2.0),
                rotation_deg: 0.0,
            },
        });
        // 2. Circle
        layer
            .entities
            .push(create_default_sketch_entity(1, 1, None));
        // 3. Slot
        layer.entities.push(SketchEntityEntry {
            id: "slot".to_string(),
            name: "Slot".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Slot {
                mode: SlotLengthMode::OverallLength,
                x: ParamLength::from_mm(60.0),
                y: ParamLength::from_mm(10.0),
                length: ParamLength::from_mm(30.0),
                width: ParamLength::from_mm(8.0),
                angle_deg: 0.0,
            },
        });
        // 4. RegularPolygon
        layer.entities.push(SketchEntityEntry {
            id: "poly".to_string(),
            name: "Hex".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::RegularPolygon {
                center_x: ParamLength::from_mm(-30.0),
                center_y: ParamLength::from_mm(15.0),
                sides: 6,
                sizing: PolygonSizingMode::AcrossFlats,
                diameter: ParamLength::from_mm(16.0),
                corner_radius: ParamLength::from_mm(1.0),
                rotation_deg: 0.0,
            },
        });
        // 5. Polyline (with non-zero local translate & scale)
        layer.entities.push(SketchEntityEntry {
            id: "pline".to_string(),
            name: "Pline".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Polyline {
                polyline: ArcPolyline2D::circle(DVec2::new(10.0, 10.0), 5.0),
                translate_x: ParamLength::from_mm(5.0),
                translate_y: ParamLength::from_mm(5.0),
                scale: 2.0,
                rotation_deg: 0.0,
            },
        });
        // 6. PointPattern (BoltCircle + LinearGrid + Single)
        layer
            .entities
            .push(create_default_sketch_entity(4, 4, None));
        layer.entities.push(SketchEntityEntry {
            id: "grid".to_string(),
            name: "Grid".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::PointPattern(PointPatternSpec::LinearGrid {
                origin_x: ParamLength::from_mm(-10.0),
                origin_y: ParamLength::from_mm(-20.0),
                count_x: 2,
                count_y: 2,
                spacing_x: ParamLength::from_mm(10.0),
                spacing_y: ParamLength::from_mm(10.0),
                angle_deg: 0.0,
                hole_diameter: ParamLength::from_mm(4.0),
            }),
        });
        // 7. Text (Outline + Hershey)
        layer.entities.push(SketchEntityEntry {
            id: "txt".to_string(),
            name: "Text".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Text(SketchTextSpec {
                content: "AB".to_string(),
                font: SketchFontSource::Hershey {
                    font: HersheyFontKind::SimplexSans,
                },
                cap_height: ParamLength::from_mm(10.0),
                ..SketchTextSpec::default()
            }),
        });

        let b0 = layer.bounding_box_2d().unwrap();
        let b1 = layer
            .transform_entities(
                &SketchTransform2D::uniform_scale(2.0)
                    .with_translate_mm(15.0, -5.0)
                    .with_rotation_deg(45.0)
                    .with_anchor(SketchTransformAnchor::Origin),
                None,
            )
            .unwrap();
        assert!(b1.is_valid());
        assert!(b1.size().x > b0.size().x);

        // Changing `w` and reevaluating must NOT overwrite baked rectangle width!
        ctx.set_var("w", 999.0);
        layer.reevaluate(&ctx);
        match &layer.entities[0].entity {
            SketchEntity::Rectangle { width, .. } => {
                assert!(approx_eq(width.value_mm, 80.0, 1e-6));
                assert!(width.expr.is_none());
            }
            other => panic!("expected Rectangle, got {other:?}"),
        }
    }

    #[test]
    fn non_uniform_scale_converts_circle_to_polyline_without_panicking() {
        let mut layer = SketchLayer::new("sk_nu", "NonUniform", "setup_1");
        layer
            .entities
            .push(create_default_sketch_entity(1, 1, None));
        let b = layer
            .transform_entities(&SketchTransform2D::default().with_scale_xy(2.0, 0.5), None)
            .unwrap();
        assert!(approx_eq(b.size().x, 24.0, 0.1));
        assert!(approx_eq(b.size().y, 6.0, 0.1));
        assert!(matches!(
            layer.entities[0].entity,
            SketchEntity::Polyline { .. }
        ));
    }

    #[test]
    fn invalid_transforms_return_structured_sketch_errors() {
        let mut empty = SketchLayer::new("empty", "Empty", "setup_1");
        assert_eq!(
            empty.transform_entities(&SketchTransform2D::uniform_scale(2.0), None),
            Err(SketchError::EmptyLayer)
        );
        assert!(empty.bounding_box_2d().is_none());

        let mut layer = SketchLayer::new("sk", "Valid", "setup_1");
        layer
            .entities
            .push(create_default_sketch_entity(1, 0, None));

        assert!(matches!(
            layer.transform_entities(&SketchTransform2D::uniform_scale(0.0), None),
            Err(SketchError::InvalidScale { .. })
        ));
        assert!(matches!(
            layer.transform_entities(&SketchTransform2D::uniform_scale(-2.0), None),
            Err(SketchError::InvalidScale { .. })
        ));
        assert!(matches!(
            layer.transform_entities(&SketchTransform2D::uniform_scale(f64::NAN), None),
            Err(SketchError::InvalidScale { .. })
        ));
        assert!(matches!(
            layer.transform_entities(
                &SketchTransform2D::uniform_scale(1.0).with_rotation_deg(f64::INFINITY),
                None
            ),
            Err(SketchError::NonFiniteInput {
                field: "rotation_deg",
                ..
            })
        ));
        assert_eq!(
            layer.transform_entities(
                &SketchTransform2D {
                    fit_width_mm: Some(50.0),
                    fit_height_mm: Some(50.0),
                    ..SketchTransform2D::default()
                },
                None
            ),
            Err(SketchError::ConflictingFitDimensions)
        );
        assert!(matches!(
            layer.transform_entities(&SketchTransform2D::fit_width(-10.0), None),
            Err(SketchError::InvalidFitDimension {
                dimension: "fit_width_mm",
                ..
            })
        ));
    }

    fn make_wide_advance_ttf() -> Vec<u8> {
        let mut bytes = crate::typography::BUILTIN_DEJAVU_SANS_BOLD_TTF.to_vec();
        let num_tables = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
        let mut hhea_off = None;
        let mut hmtx_off = None;
        for i in 0..num_tables {
            let rec = 12 + i * 16;
            let tag = &bytes[rec..rec + 4];
            let off = u32::from_be_bytes([
                bytes[rec + 8],
                bytes[rec + 9],
                bytes[rec + 10],
                bytes[rec + 11],
            ]) as usize;
            if tag == b"hhea" {
                hhea_off = Some(off);
            } else if tag == b"hmtx" {
                hmtx_off = Some(off);
            }
        }
        let hhea = hhea_off.expect("hhea table present");
        let hmtx = hmtx_off.expect("hmtx table present");
        let num_hmetrics = u16::from_be_bytes([bytes[hhea + 34], bytes[hhea + 35]]) as usize;
        for i in 0..num_hmetrics {
            let adv_off = hmtx + i * 4;
            let adv = u16::from_be_bytes([bytes[adv_off], bytes[adv_off + 1]]);
            let widened = adv.saturating_mul(2);
            bytes[adv_off..adv_off + 2].copy_from_slice(&widened.to_be_bytes());
        }
        bytes
    }

    #[test]
    fn bounding_box_2d_with_fonts_and_transform_entities_honor_custom_fonts() {
        let mut fonts = CustomFontMap::new();
        fonts.insert(
            "custom_wide.ttf".to_string(),
            std::sync::Arc::new(make_wide_advance_ttf()),
        );

        let mut layer = SketchLayer::new("sk_font", "Custom Font Text", "setup_1");
        layer.entities.push(SketchEntityEntry {
            id: "txt_1".to_string(),
            name: "Logo Text".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Text(SketchTextSpec {
                content: "CAM".to_string(),
                font: SketchFontSource::CustomFile {
                    path: "custom_wide.ttf".to_string(),
                    sha256: "deadbeef".to_string(),
                    face_index: 0,
                },
                cap_height: ParamLength::from_mm(10.0),
                x: ParamLength::from_mm(25.0),
                y: ParamLength::from_mm(15.0),
                ..SketchTextSpec::default()
            }),
        });

        let builtin_bbox = layer.bounding_box_2d().expect("builtin fallback bbox");
        let custom_bbox = layer
            .bounding_box_2d_with_fonts(Some(&fonts))
            .expect("custom font bbox");
        assert!(
            custom_bbox.size().x > builtin_bbox.size().x * 1.5,
            "expected custom wide-advance font bbox > 1.5x builtin: custom={:?}, builtin={:?}",
            custom_bbox.size(),
            builtin_bbox.size()
        );

        let target_w = 100.0;
        let post_bbox = layer
            .transform_entities(
                &SketchTransform2D::fit_width(target_w).with_center_at_origin(true),
                Some(&fonts),
            )
            .expect("transform_entities with custom fonts must succeed");
        assert!(
            approx_eq(post_bbox.size().x, target_w, 0.25),
            "expected post-fit width ~{target_w}, got {}",
            post_bbox.size().x
        );
        assert!(
            post_bbox.center().length() < 0.1,
            "expected centered at origin, got {:?}",
            post_bbox.center()
        );
        let remeasured = layer
            .bounding_box_2d_with_fonts(Some(&fonts))
            .expect("remeasured custom font bbox");
        assert!(approx_eq(remeasured.size().x, target_w, 0.25));
    }

    #[test]
    fn non_uniform_scale_handles_quarter_turn_grid_and_rejects_rotated_grid_and_bolt_circle() {
        // 1. 90-degree LinearGrid under (sx=2.0, sy=3.0): spacing_x runs along +Y (gets sy=3.0),
        //    spacing_y runs along -X (gets sx=2.0).
        let mut grid90 = SketchLayer::new("sk_g90", "Grid 90", "setup_1");
        grid90.entities.push(SketchEntityEntry {
            id: "g90".to_string(),
            name: "Grid 90".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::PointPattern(PointPatternSpec::LinearGrid {
                origin_x: ParamLength::from_mm(0.0),
                origin_y: ParamLength::from_mm(0.0),
                count_x: 2,
                count_y: 2,
                spacing_x: ParamLength::from_mm(10.0),
                spacing_y: ParamLength::from_mm(5.0),
                angle_deg: 90.0,
                hole_diameter: ParamLength::from_mm(4.0),
            }),
        });
        grid90
            .transform_entities(
                &SketchTransform2D::default()
                    .with_scale_xy(2.0, 3.0)
                    .with_anchor(SketchTransformAnchor::Origin),
                None,
            )
            .expect("90-deg LinearGrid non-uniform scale must succeed");
        match &grid90.entities[0].entity {
            SketchEntity::PointPattern(PointPatternSpec::LinearGrid {
                spacing_x,
                spacing_y,
                ..
            }) => {
                assert!(approx_eq(spacing_x.value_mm, 30.0, 1e-6));
                assert!(approx_eq(spacing_y.value_mm, 10.0, 1e-6));
            }
            other => panic!("expected LinearGrid, got {other:?}"),
        }

        // 2. Arbitrary rotated (30 deg) LinearGrid must return UnsupportedNonUniformScale atomically.
        let mut grid30 = SketchLayer::new("sk_g30", "Grid 30", "setup_1");
        grid30.entities.push(SketchEntityEntry {
            id: "g30".to_string(),
            name: "Grid 30".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::PointPattern(PointPatternSpec::LinearGrid {
                origin_x: ParamLength::from_mm(10.0),
                origin_y: ParamLength::from_mm(20.0),
                count_x: 2,
                count_y: 2,
                spacing_x: ParamLength::from_mm(10.0),
                spacing_y: ParamLength::from_mm(10.0),
                angle_deg: 30.0,
                hole_diameter: ParamLength::from_mm(4.0),
            }),
        });
        let snapshot_g30 = grid30.clone();
        let err_g30 = grid30
            .transform_entities(&SketchTransform2D::default().with_scale_xy(2.0, 0.5), None)
            .expect_err("rotated LinearGrid must reject non-uniform scale");
        assert!(matches!(
            err_g30,
            SketchError::UnsupportedNonUniformScale { .. }
        ));
        assert_eq!(
            grid30, snapshot_g30,
            "rejected transform must not mutate layer"
        );

        // 3. BoltCircle must return UnsupportedNonUniformScale atomically.
        let mut bolt = SketchLayer::new("sk_bc", "Bolt Circle", "setup_1");
        bolt.entities.push(SketchEntityEntry {
            id: "bc_1".to_string(),
            name: "Bolt Circle".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::PointPattern(PointPatternSpec::BoltCircle {
                center_x: ParamLength::from_mm(0.0),
                center_y: ParamLength::from_mm(0.0),
                bolt_circle_diameter: ParamLength::from_mm(40.0),
                count: 6,
                start_angle_deg: 0.0,
                hole_diameter: ParamLength::from_mm(5.0),
            }),
        });
        let snapshot_bc = bolt.clone();
        let err_bc = bolt
            .transform_entities(&SketchTransform2D::default().with_scale_xy(2.0, 0.5), None)
            .expect_err("BoltCircle must reject non-uniform scale");
        assert!(matches!(
            err_bc,
            SketchError::UnsupportedNonUniformScale { .. }
        ));
        assert_eq!(
            bolt, snapshot_bc,
            "rejected transform must not mutate layer"
        );
    }
}
