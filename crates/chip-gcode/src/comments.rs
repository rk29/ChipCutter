//! Structured G-code header metadata extractors for ChipCutter and Fusion 360 / HSMWorks comments.

use std::collections::BTreeMap;

pub use chip_cl::header_schema::HeaderCutterKind;
use chip_cl::header_schema::{
    HEADER_KEY_GENERATOR, HEADER_KEY_ROTARY_4TH, HEADER_KEY_SAFE_Z, HEADER_KEY_STOCK,
    HEADER_KEY_WCS_ZERO, HeaderToolSpec, ParsedToolSpecFields, detect_line_unit_suffix,
    infer_cutter_kind_from_description, parse_angle_deg, parse_dimension_mm,
    parse_dimension_with_unit, parse_tool_spec_kv_block, parse_tool_spec_kv_pairs_only,
    strip_prefix_ci, strip_suffix_ci,
};
use chip_math::{DVec3, MM_PER_INCH};
use serde::{Deserialize, Serialize};

/// Optional stock dimensions extracted from ChipCutter or Fusion 360 header comments (canonical `mm`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum HeaderStockHint {
    Box {
        size_mm: DVec3,
        /// Optional Fusion `STOCK/BLOCK` origin offset `(ox, oy, oz)` in canonical `mm`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin_offset_mm: Option<DVec3>,
    },
    Cylinder {
        /// `'X'`, `'Y'`, or `'Z'`.
        axis_label: char,
        diameter_mm: f64,
        length_mm: f64,
    },
}

/// Optional tool geometry hint extracted from ChipCutter or Fusion 360 header comments (canonical `mm`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeaderToolHint {
    pub tool_number: u32,
    pub diameter_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_radius_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tip_diameter_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub included_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taper_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub neck_diameter_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub neck_length_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub teeth_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shank_diameter_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stickout_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flute_length_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cutter_kind: Option<HeaderCutterKind>,
    pub description: String,
    /// `true` when units were omitted in the comment (Fusion 360) and need `G20`->`mm` scaling once program units are known.
    #[serde(skip)]
    pub(crate) uses_program_units: bool,
}

/// Optional 4th-axis rotary header metadata extracted from ChipCutter headers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeaderRotaryHint {
    pub axis_letter: char,
    pub axis_label: char,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clearance_radius_mm: Option<f64>,
}

/// Structured header metadata extracted opportunistically from program comments.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ParsedHeaderMetadata {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generator: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wcs_origin_hint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stock_hint: Option<HeaderStockHint>,
    #[serde(default)]
    pub tool_hints: BTreeMap<u32, HeaderToolHint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotary_hint: Option<HeaderRotaryHint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub safe_clearance_z_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub safe_retract_z_mm: Option<f64>,
    #[serde(skip)]
    pub(crate) stock_hint_uses_program_units: bool,
}

impl ParsedHeaderMetadata {
    /// Parses a single stripped comment line and updates any recognized header metadata fields.
    pub(crate) fn ingest_comment(&mut self, comment: &str) {
        let c = comment.trim();
        if c.is_empty() {
            return;
        }

        if self.generator.is_none() && c.starts_with(HEADER_KEY_GENERATOR) {
            self.generator = Some(c.to_string());
            return;
        }

        if let Some(rest) = strip_prefix_ci(c, HEADER_KEY_WCS_ZERO) {
            let val = rest.trim();
            if !val.is_empty() && self.wcs_origin_hint.is_none() {
                self.wcs_origin_hint = Some(val.to_string());
            }
            return;
        }

        if let Some(rest) = strip_prefix_ci(c, HEADER_KEY_STOCK) {
            if let Some(hint) = parse_chipcutter_stock(rest.trim()) {
                self.stock_hint = Some(hint);
                self.stock_hint_uses_program_units = false;
            }
            return;
        }

        if let Some(rest) = strip_prefix_ci(c, HEADER_KEY_ROTARY_4TH) {
            if let Some(rot) = parse_chipcutter_rotary(rest.trim()) {
                self.rotary_hint = Some(rot);
            }
            return;
        }

        if let Some(rest) = strip_prefix_ci(c, HEADER_KEY_SAFE_Z) {
            if let Some((clr, ret)) = parse_chipcutter_safe_z(rest.trim()) {
                self.safe_clearance_z_mm = Some(clr);
                self.safe_retract_z_mm = Some(ret);
            }
            return;
        }

        // Fusion 360 / HSMWorks `(STOCK/BLOCK,dx,dy,dz,ox,oy,oz)`
        if let Some(rest) = strip_prefix_ci(c, "STOCK/BLOCK") {
            if let Some(hint) = parse_fusion_stock_block(rest) {
                self.stock_hint = Some(hint);
                self.stock_hint_uses_program_units = true;
            }
            return;
        }

        // ChipCutter structured tool geometry continuation line:
        // `T28 Spec: TaperedBall Tip=1mm Taper=5deg LOC=15mm Shank=3.175mm`
        if let Some(spec) = HeaderToolSpec::parse_tool_spec_line(c) {
            merge_chipcutter_tool_spec(&mut self.tool_hints, spec);
            return;
        }

        // ChipCutter tool table line: `T1: 6mm 6mm Flat Endmill [Stickout: 25mm]`
        if let Some(hint) = parse_chipcutter_tool_line(c) {
            self.tool_hints.entry(hint.tool_number).or_insert(hint);
            return;
        }

        // Fusion 360 / HSMWorks tool comment: `T1 D=6. CR=0. - ZMIN=-10. - flat end mill`
        if let Some(hint) = parse_fusion_tool_line(c) {
            self.tool_hints.entry(hint.tool_number).or_insert(hint);
        }
    }

    /// Converts unit-less Fusion 360 header hints from inches to millimeters when `is_inch` is `true`.
    pub(crate) fn finalize_program_units(&mut self, is_inch: bool) {
        if !is_inch {
            return;
        }
        if self.stock_hint_uses_program_units {
            if let Some(HeaderStockHint::Box {
                size_mm,
                origin_offset_mm,
            }) = &mut self.stock_hint
            {
                *size_mm *= MM_PER_INCH;
                if let Some(off) = origin_offset_mm {
                    *off *= MM_PER_INCH;
                }
            }
            self.stock_hint_uses_program_units = false;
        }
        for hint in self.tool_hints.values_mut() {
            if hint.uses_program_units {
                hint.diameter_mm *= MM_PER_INCH;
                for val in [
                    &mut hint.corner_radius_mm,
                    &mut hint.tip_diameter_mm,
                    &mut hint.neck_diameter_mm,
                    &mut hint.neck_length_mm,
                    &mut hint.pitch_mm,
                    &mut hint.shank_diameter_mm,
                    &mut hint.flute_length_mm,
                    &mut hint.stickout_mm,
                ]
                .into_iter()
                .flatten()
                {
                    *val *= MM_PER_INCH;
                }
                hint.uses_program_units = false;
            }
        }
    }
}

fn parse_chipcutter_stock(rest: &str) -> Option<HeaderStockHint> {
    let line_unit = detect_line_unit_suffix(rest);
    if let Some(after_cyl) = strip_prefix_ci(rest, "Cyl(").or_else(|| strip_prefix_ci(rest, "Cyl["))
    {
        let axis_label = after_cyl.chars().next()?.to_ascii_uppercase();
        if !matches!(axis_label, 'X' | 'Y' | 'Z') {
            return None;
        }
        let mut d_val: Option<f64> = None;
        let mut l_val: Option<f64> = None;
        for tok in rest.split_whitespace() {
            if let Some(v) = strip_prefix_ci(tok, "D=")
                && let Some(num_mm) = parse_dimension_mm(v, line_unit)
            {
                d_val = Some(num_mm);
            } else if let Some(v) = strip_prefix_ci(tok, "L=")
                && let Some(num_mm) = parse_dimension_mm(v, line_unit)
            {
                l_val = Some(num_mm);
            }
        }
        let diameter_mm = d_val?;
        let length_mm = l_val?;
        if diameter_mm > 1e-3 && length_mm > 1e-3 {
            return Some(HeaderStockHint::Cylinder {
                axis_label,
                diameter_mm,
                length_mm,
            });
        }
        return None;
    }

    let mut x_val: Option<f64> = None;
    let mut y_val: Option<f64> = None;
    let mut z_val: Option<f64> = None;
    for tok in rest.split_whitespace() {
        if let Some(v) = strip_prefix_ci(tok, "X=")
            && let Some(num_mm) = parse_dimension_mm(v, line_unit)
        {
            x_val = Some(num_mm);
        } else if let Some(v) = strip_prefix_ci(tok, "Y=")
            && let Some(num_mm) = parse_dimension_mm(v, line_unit)
        {
            y_val = Some(num_mm);
        } else if let Some(v) = strip_prefix_ci(tok, "Z=")
            && let Some(num_mm) = parse_dimension_mm(v, line_unit)
        {
            z_val = Some(num_mm);
        }
    }
    let sx = x_val?;
    let sy = y_val?;
    let sz = z_val?;
    if sx > 1e-3 && sy > 1e-3 && sz > 1e-3 {
        Some(HeaderStockHint::Box {
            size_mm: DVec3::new(sx, sy, sz),
            origin_offset_mm: None,
        })
    } else {
        None
    }
}

fn parse_chipcutter_rotary(rest: &str) -> Option<HeaderRotaryHint> {
    // Format: `A-Axis (X) | ... | Clearance R=25mm`
    let axis_letter = rest.chars().next()?.to_ascii_uppercase();
    if !matches!(axis_letter, 'A' | 'B' | 'C') {
        return None;
    }
    let axis_label = rest
        .find(['(', '['])
        .and_then(|idx| rest[idx + 1..].chars().next())
        .map(|c| c.to_ascii_uppercase())
        .filter(|c| matches!(c, 'X' | 'Y' | 'Z'))
        .unwrap_or(match axis_letter {
            'A' => 'X',
            'B' => 'Y',
            _ => 'Z',
        });

    let line_unit = detect_line_unit_suffix(rest);
    let mut clearance_radius_mm = None;
    for tok in rest.split_whitespace() {
        if let Some(v) = strip_prefix_ci(tok, "R=")
            && let Some(num_mm) = parse_dimension_mm(v, line_unit)
            && num_mm > 0.0
        {
            clearance_radius_mm = Some(num_mm);
        }
    }
    Some(HeaderRotaryHint {
        axis_letter,
        axis_label,
        clearance_radius_mm,
    })
}

fn parse_chipcutter_safe_z(rest: &str) -> Option<(f64, f64)> {
    let line_unit = detect_line_unit_suffix(rest);
    let mut clr = None;
    let mut ret = None;
    for tok in rest.split_whitespace() {
        if let Some(v) = strip_prefix_ci(tok, "Clearance=")
            && let Some(num_mm) = parse_dimension_mm(v, line_unit)
        {
            clr = Some(num_mm);
        } else if let Some(v) = strip_prefix_ci(tok, "Retract=")
            && let Some(num_mm) = parse_dimension_mm(v, line_unit)
        {
            ret = Some(num_mm);
        }
    }
    Some((clr?, ret?))
}

fn parse_fusion_stock_block(rest: &str) -> Option<HeaderStockHint> {
    // `(STOCK/BLOCK,100,60,20,50,30,20)`
    let parts: Vec<f64> = rest
        .trim_start_matches([',', ' ', ':'])
        .split(',')
        .filter_map(|p| p.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .collect();
    if parts.len() < 3 {
        return None;
    }
    let dx = parts[0];
    let dy = parts[1];
    let dz = parts[2];
    if dx <= 1e-4 || dy <= 1e-4 || dz <= 1e-4 {
        return None;
    }
    let origin_offset_mm = if parts.len() >= 6 {
        Some(DVec3::new(parts[3], parts[4], parts[5]))
    } else {
        None
    };
    Some(HeaderStockHint::Box {
        size_mm: DVec3::new(dx, dy, dz),
        origin_offset_mm,
    })
}

fn merge_parsed_fields(dst: &mut ParsedToolSpecFields, src: ParsedToolSpecFields, overwrite: bool) {
    macro_rules! merge_opt {
        ($field:ident) => {
            if let Some(v) = src.$field
                && (overwrite || dst.$field.is_none())
            {
                dst.$field = Some(v);
            }
        };
    }
    merge_opt!(cutter_kind);
    merge_opt!(diameter_mm);
    merge_opt!(corner_radius_mm);
    merge_opt!(tip_diameter_mm);
    merge_opt!(included_angle_deg);
    merge_opt!(taper_angle_deg);
    merge_opt!(point_angle_deg);
    merge_opt!(side_angle_deg);
    merge_opt!(flute_length_mm);
    merge_opt!(neck_diameter_mm);
    merge_opt!(neck_length_mm);
    merge_opt!(pitch_mm);
    merge_opt!(teeth_count);
    merge_opt!(thread_angle_deg);
    merge_opt!(shank_diameter_mm);
    merge_opt!(stickout_mm);
    dst.uses_program_units |= src.uses_program_units;
}

fn merge_chipcutter_tool_spec(hints: &mut BTreeMap<u32, HeaderToolHint>, spec: HeaderToolSpec) {
    if let Some(existing) = hints.get_mut(&spec.tool_number) {
        existing.cutter_kind = Some(spec.cutter_kind);
        if let Some(d) = spec.diameter_mm
            && d > 1e-4
        {
            existing.diameter_mm = d;
        }
        if let Some(cr) = spec.corner_radius_mm {
            existing.corner_radius_mm = Some(cr);
        }
        if let Some(tip) = spec.tip_diameter_mm {
            existing.tip_diameter_mm = Some(tip);
        }
        if let Some(ang) = spec.included_angle_deg {
            existing.included_angle_deg = Some(ang);
        }
        if let Some(taper) = spec.taper_angle_deg {
            existing.taper_angle_deg = Some(taper);
        }
        if let Some(pt) = spec.point_angle_deg {
            existing.point_angle_deg = Some(pt);
        }
        if let Some(side) = spec.side_angle_deg {
            existing.side_angle_deg = Some(side);
        }
        if let Some(nd) = spec.neck_diameter_mm {
            existing.neck_diameter_mm = Some(nd);
        }
        if let Some(nl) = spec.neck_length_mm {
            existing.neck_length_mm = Some(nl);
        }
        if let Some(p) = spec.pitch_mm {
            existing.pitch_mm = Some(p);
        }
        if let Some(t) = spec.teeth_count {
            existing.teeth_count = Some(t);
        }
        if let Some(ta) = spec.thread_angle_deg {
            existing.thread_angle_deg = Some(ta);
        }
        if let Some(fl) = spec.flute_length_mm {
            existing.flute_length_mm = Some(fl);
        }
        if let Some(shk) = spec.shank_diameter_mm {
            existing.shank_diameter_mm = Some(shk);
        }
        if let Some(so) = spec.stickout_mm {
            existing.stickout_mm = Some(so);
        }
    } else if let Some(dia) = spec
        .diameter_mm
        .or(spec.tip_diameter_mm)
        .or(spec.shank_diameter_mm)
        && dia > 1e-4
    {
        hints.insert(
            spec.tool_number,
            HeaderToolHint {
                tool_number: spec.tool_number,
                diameter_mm: dia,
                corner_radius_mm: spec.corner_radius_mm,
                tip_diameter_mm: spec.tip_diameter_mm,
                included_angle_deg: spec.included_angle_deg,
                taper_angle_deg: spec.taper_angle_deg,
                point_angle_deg: spec.point_angle_deg,
                side_angle_deg: spec.side_angle_deg,
                neck_diameter_mm: spec.neck_diameter_mm,
                neck_length_mm: spec.neck_length_mm,
                pitch_mm: spec.pitch_mm,
                teeth_count: spec.teeth_count,
                thread_angle_deg: spec.thread_angle_deg,
                shank_diameter_mm: spec.shank_diameter_mm,
                stickout_mm: spec.stickout_mm,
                flute_length_mm: spec.flute_length_mm,
                cutter_kind: Some(spec.cutter_kind),
                description: format!("T{}", spec.tool_number),
                uses_program_units: false,
            },
        );
    }
}

fn extract_descriptor_angle_deg(desc: &str) -> Option<f64> {
    for raw_tok in desc.split_whitespace() {
        let tok = raw_tok.trim_matches(['(', ')', '[', ']', ',', ';']);
        let num_str = strip_suffix_ci(tok, "deg").or_else(|| tok.strip_suffix('°'));
        if let Some(ns) = num_str
            && let Ok(ang) = ns.parse::<f64>()
            && ang.is_finite()
            && ang > 0.0
            && ang < 180.0
        {
            return Some(ang);
        }
    }
    None
}

fn extract_descriptor_tip_diameter_mm(desc: &str) -> Option<f64> {
    let toks: Vec<&str> = desc.split_whitespace().collect();
    for pair in toks.windows(2) {
        let next_clean = pair[1].trim_matches(['(', ')', '[', ']', ',', ';']);
        if next_clean.eq_ignore_ascii_case("tip") {
            let prev_clean = pair[0].trim_matches(['(', ')', '[', ']', ',', ';']);
            if let Some((num, Some(_))) = parse_dimension_with_unit(prev_clean, None)
                && num >= 0.0
            {
                return Some(num);
            }
        }
    }
    None
}

fn parse_chipcutter_tool_line(c: &str) -> Option<HeaderToolHint> {
    // Format: `T1: 6mm 6mm Flat Endmill [Stickout: 25mm]`
    // Also supports enriched bracket tags:
    // `T5: 6mm V-Bit [Angle: 20deg Tip: 0.1mm LOC: 8.75mm Shank: 3.175mm Stickout: 16mm]`
    // `T28: 1mm Tapered Ball [Taper: 5deg Tip: 1mm LOC: 15mm Shank: 3.175mm Stickout: 20mm]`
    let rest = strip_prefix_ci(c, "T")?;
    let colon_pos = rest.find(':')?;
    let tnum_str = rest[..colon_pos].trim();
    if tnum_str.is_empty() || !tnum_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let tool_number = tnum_str.parse::<u32>().ok()?;
    let body = rest[colon_pos + 1..].trim();
    let mut parts = body.split_whitespace();
    let dia_tok = parts.next()?;
    let (diameter_mm, explicit_unit) = parse_dimension_with_unit(dia_tok, None)?;
    if diameter_mm <= 1e-4 || explicit_unit.is_none() {
        return None;
    }

    let mut patch = ParsedToolSpecFields::default();
    let mut desc_clean = String::with_capacity(body.len());
    let mut cursor = 0usize;
    while let Some(rel_open) = body[cursor..].find('[') {
        let open = cursor + rel_open;
        let close = body[open + 1..]
            .find(']')
            .map_or(body.len(), |rel| open + 1 + rel);
        let inside = &body[open + 1..close];
        if let Some(probe) = parse_tool_spec_kv_block(inside, None) {
            desc_clean.push_str(&body[cursor..open]);
            merge_parsed_fields(&mut patch, probe, true);
        } else {
            let end_incl = (close + 1).min(body.len());
            desc_clean.push_str(&body[cursor..end_incl]);
        }
        cursor = (close + 1).min(body.len());
    }
    if cursor < body.len() {
        desc_clean.push_str(&body[cursor..]);
    }
    let desc_part = desc_clean.trim().to_string();

    // Also parse any inline `KEY=VALUE` tokens outside brackets (e.g. `ANGLE=20deg TIP=0.1mm`).
    if let Some(inline_probe) = parse_tool_spec_kv_pairs_only(&desc_part, None) {
        merge_parsed_fields(&mut patch, inline_probe, false);
    }

    let mut cutter_kind = patch
        .cutter_kind
        .or_else(|| infer_cutter_kind_from_description(&desc_part));
    if cutter_kind == Some(HeaderCutterKind::BallEndmill)
        && patch.taper_angle_deg.is_some_and(|t| t > 0.0)
    {
        cutter_kind = Some(HeaderCutterKind::TaperedBallEndmill);
    }

    // Fallback descriptor extraction for legacy tool names without explicit bracket tags.
    if let Some(desc_ang) = extract_descriptor_angle_deg(&desc_part) {
        match cutter_kind {
            Some(HeaderCutterKind::TaperedBallEndmill)
                if patch.taper_angle_deg.is_none() && desc_ang < 45.0 =>
            {
                patch.taper_angle_deg = Some(desc_ang);
            }
            Some(HeaderCutterKind::ChamferMill)
                if patch.included_angle_deg.is_none() && patch.taper_angle_deg.is_none() =>
            {
                patch.included_angle_deg = Some(desc_ang);
            }
            Some(HeaderCutterKind::TwistDrill)
                if patch.point_angle_deg.is_none()
                    && patch.taper_angle_deg.is_none()
                    && patch.included_angle_deg.is_none()
                    && (60.0..=170.0).contains(&desc_ang) =>
            {
                patch.point_angle_deg = Some(desc_ang);
            }
            Some(HeaderCutterKind::DovetailCutter)
                if patch.side_angle_deg.is_none() && (15.0..85.0).contains(&desc_ang) =>
            {
                patch.side_angle_deg = Some(desc_ang);
            }
            Some(HeaderCutterKind::ThreadMill)
                if patch.thread_angle_deg.is_none() && (29.0..=90.0).contains(&desc_ang) =>
            {
                patch.thread_angle_deg = Some(desc_ang);
            }
            _ => {}
        }
    }

    if patch.tip_diameter_mm.is_none()
        && let Some(desc_tip) = extract_descriptor_tip_diameter_mm(&desc_part)
    {
        match cutter_kind {
            Some(HeaderCutterKind::ChamferMill) if desc_tip < diameter_mm => {
                patch.tip_diameter_mm = Some(desc_tip);
            }
            Some(HeaderCutterKind::TaperedBallEndmill) if desc_tip > 0.0 => {
                patch.tip_diameter_mm = Some(desc_tip);
            }
            _ => {}
        }
    }
    if cutter_kind == Some(HeaderCutterKind::TaperedBallEndmill) && patch.tip_diameter_mm.is_none()
    {
        patch.tip_diameter_mm = Some(diameter_mm);
    }

    Some(HeaderToolHint {
        tool_number,
        diameter_mm,
        corner_radius_mm: patch.corner_radius_mm,
        tip_diameter_mm: patch.tip_diameter_mm,
        included_angle_deg: patch.included_angle_deg,
        taper_angle_deg: patch.taper_angle_deg,
        point_angle_deg: patch.point_angle_deg,
        side_angle_deg: patch.side_angle_deg,
        neck_diameter_mm: patch.neck_diameter_mm,
        neck_length_mm: patch.neck_length_mm,
        pitch_mm: patch.pitch_mm,
        teeth_count: patch.teeth_count,
        thread_angle_deg: patch.thread_angle_deg,
        shank_diameter_mm: patch.shank_diameter_mm,
        stickout_mm: patch.stickout_mm,
        flute_length_mm: patch.flute_length_mm,
        cutter_kind,
        description: desc_part,
        uses_program_units: false,
    })
}

fn parse_fusion_tool_line(c: &str) -> Option<HeaderToolHint> {
    // Format: `T1 D=6. CR=0. - ZMIN=-10. - flat end mill`
    // Tapered ball: `T2 D=1. CR=0.5 TAPER=5deg - ZMIN=-5. - tapered mill`
    // Engraving/Chamfer: `T3 D=3.175 CR=0. TAPER=10deg - ZMIN=-1. - chamfer mill`
    let rest = strip_prefix_ci(c, "T")?;
    let mut toks = rest.split_whitespace();
    let tnum_tok = toks.next()?;
    if tnum_tok.is_empty() || !tnum_tok.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let tool_number = tnum_tok.parse::<u32>().ok()?;

    let mut diameter_mm = None;
    let mut corner_radius_mm = None;
    let mut tip_diameter_mm = None;
    let mut included_angle_deg = None;
    let mut taper_angle_deg = None;
    let mut flute_length_mm = None;
    let mut shank_diameter_mm = None;
    let mut explicit_unit = false;

    for tok in toks {
        if let Some(v) = strip_prefix_ci(tok, "D=")
            && let Some((num, unit)) = parse_dimension_with_unit(v, None)
        {
            diameter_mm = Some(num);
            if unit.is_some() {
                explicit_unit = true;
            }
        } else if let Some(v) = strip_prefix_ci(tok, "CR=")
            && let Some((num, _)) = parse_dimension_with_unit(v, None)
        {
            corner_radius_mm = Some(num);
        } else if let Some(v) = strip_prefix_ci(tok, "TIP=")
            && let Some((num, unit)) = parse_dimension_with_unit(v, None)
            && num >= 0.0
        {
            tip_diameter_mm = Some(num);
            if unit.is_some() {
                explicit_unit = true;
            }
        } else if let Some(v) = strip_prefix_ci(tok, "LOC=")
            && let Some((num, unit)) = parse_dimension_with_unit(v, None)
            && num > 0.0
        {
            flute_length_mm = Some(num);
            if unit.is_some() {
                explicit_unit = true;
            }
        } else if let Some(v) = strip_prefix_ci(tok, "SHANK=")
            && let Some((num, unit)) = parse_dimension_with_unit(v, None)
            && num > 0.0
        {
            shank_diameter_mm = Some(num);
            if unit.is_some() {
                explicit_unit = true;
            }
        } else if let Some(v) = strip_prefix_ci(tok, "ANGLE=")
            && let Some(ang) = parse_angle_deg(v)
        {
            included_angle_deg = Some(ang);
        } else if let Some(v) = strip_prefix_ci(tok, "TAPER=")
            && let Some(ang) = parse_angle_deg(v)
        {
            taper_angle_deg = Some(ang);
        }
    }

    let diameter_mm = diameter_mm?;
    if diameter_mm <= 1e-4 {
        return None;
    }

    let lower = c.to_ascii_lowercase();
    let mut cutter_kind = infer_cutter_kind_from_description(c);
    if taper_angle_deg.is_some_and(|t| t > 0.0) {
        match cutter_kind {
            Some(HeaderCutterKind::BallEndmill) => {
                cutter_kind = Some(HeaderCutterKind::TaperedBallEndmill);
            }
            Some(HeaderCutterKind::TaperedBallEndmill) => {
                // Fusion `"tapered mill"` with explicit `CR=0.` and no `"ball"` keyword is a flat-tip conical cutter.
                if corner_radius_mm.is_some_and(|cr| cr <= 1e-4) && !lower.contains("ball") {
                    cutter_kind = Some(HeaderCutterKind::ChamferMill);
                }
            }
            None if corner_radius_mm.is_some_and(|cr| cr > 1e-4) => {
                cutter_kind = Some(HeaderCutterKind::TaperedBallEndmill);
            }
            _ => {}
        }
    }
    if cutter_kind == Some(HeaderCutterKind::TaperedBallEndmill) && tip_diameter_mm.is_none() {
        tip_diameter_mm = Some(diameter_mm);
    }

    Some(HeaderToolHint {
        tool_number,
        diameter_mm,
        corner_radius_mm,
        tip_diameter_mm,
        included_angle_deg,
        taper_angle_deg,
        point_angle_deg: None,
        side_angle_deg: None,
        neck_diameter_mm: None,
        neck_length_mm: None,
        pitch_mm: None,
        teeth_count: None,
        thread_angle_deg: None,
        shank_diameter_mm,
        stickout_mm: None,
        flute_length_mm,
        cutter_kind,
        description: c.to_string(),
        uses_program_units: !explicit_unit,
    })
}
