use std::{
    io::Read as _,
    path::{Component, Path},
};

use chip_math::{DisplayUnit, METERS_PER_FOOT, MM_PER_INCH};
use serde::Deserialize;
use thiserror::Error;

use crate::{
    feeds_speeds::{
        CuttingPreset, chipload_from_feed, feed_from_chipload, rpm_from_surface_speed,
        surface_speed_from_rpm,
    },
    materials::infer_material_id_for_preset,
    model::{CoolantMode, CutterGeometry, SpindleDirection, Tool, ToolId},
    storage::ToolLibrary,
};

/// Maximum allowed Fusion 360 `.json` / `.tools` uncompressed payload (`32 MiB`).
pub const MAX_FUSION_JSON_BYTES: u64 = 32 * 1024 * 1024;
/// Maximum allowed ZIP entries inside a Fusion 360 `.tools` archive.
pub const MAX_FUSION_ARCHIVE_ENTRIES: usize = 256;

/// Errors reading or decoding a Fusion 360 `.json` or `.tools` (ZIP) tool library.
#[derive(Debug, Error)]
pub enum FusionImportError {
    #[error("I/O error reading Fusion 360 library '{path}': {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to read `.tools` ZIP archive: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("Fusion 360 library exceeds maximum allowed size ({limit_bytes} bytes)")]
    ArchiveTooLarge { limit_bytes: u64 },
    #[error("unsafe entry '{entry_path}' rejected in `.tools` archive")]
    UnsafeArchiveEntry { entry_path: String },
    #[error("`.tools` archive did not contain a JSON tool library entry")]
    MissingJsonInArchive,
    #[error("invalid Fusion 360 JSON syntax: {0}")]
    Json(#[from] serde_json::Error),
}

/// Summary and converted library returned by [`import_fusion_library_bytes`].
#[derive(Debug, Clone)]
pub struct FusionImportReport {
    pub library: ToolLibrary,
    pub imported_tool_count: usize,
    pub imported_preset_count: usize,
    /// Non-fatal warnings for unsupported exotic cutter types or malformed entries.
    pub warnings: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum FusionRoot {
    Wrapped {
        #[serde(default)]
        data: Vec<FusionToolRaw>,
    },
    BareArray(Vec<FusionToolRaw>),
}

#[derive(Debug, Deserialize)]
struct FusionToolRaw {
    #[serde(rename = "type", default)]
    tool_type: String,
    #[serde(default)]
    unit: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    vendor: String,
    #[serde(rename = "product-id", default)]
    product_id: String,
    #[serde(default)]
    guid: String,
    #[serde(rename = "geometry")]
    geom: Option<FusionGeomRaw>,
    #[serde(rename = "post-process")]
    post: Option<FusionPostRaw>,
    #[serde(rename = "start-values")]
    start_values: Option<FusionStartValuesRaw>,
}

#[derive(Debug, Default, Deserialize)]
struct FusionGeomRaw {
    /// Cutting diameter
    #[serde(rename = "DC", default)]
    dc: Option<f64>,
    /// Flute length
    #[serde(rename = "LCF", default)]
    lcf: Option<f64>,
    /// Overall length
    #[serde(rename = "OAL", default)]
    oal: Option<f64>,
    /// Body / stickout length below holder (`LB`)
    #[serde(rename = "LB", default)]
    lb: Option<f64>,
    /// Explicit shoulder length fallback when `LB` is omitted (`shoulder-length`)
    #[serde(rename = "shoulder-length", default)]
    shoulder_length: Option<f64>,
    /// Shaft / shank diameter
    #[serde(rename = "SFDM", default)]
    sfdm: Option<f64>,
    /// Number of flutes
    #[serde(rename = "NOF", default)]
    nof: Option<f64>,
    /// Corner radius
    #[serde(rename = "RE", default)]
    re: Option<f64>,
    /// Taper half-angle (degrees) in Fusion 360 chamfer/taper mills (`TA`)
    #[serde(rename = "TA", default)]
    ta: Option<f64>,
    /// Point / included angle (degrees) in Fusion 360 drills/spot drills (`SIG`)
    #[serde(rename = "SIG", default)]
    sig: Option<f64>,
    /// Tip diameter (`TPD` / `tip-diameter`)
    #[serde(rename = "TPD", alias = "tip-diameter", default)]
    tpd: Option<f64>,
    /// Outside diameter on face mills (`OD` / `DCON`)
    #[serde(rename = "OD", default)]
    od: Option<f64>,
    /// Thread pitch (`TP`) on thread mills
    #[serde(rename = "TP", default)]
    tp: Option<f64>,
    /// Thread profile included angle in degrees (`thread-profile-angle`)
    #[serde(rename = "thread-profile-angle", default)]
    thread_profile_angle: Option<f64>,
    /// Relieved neck diameter (`ND` / `NDC`) on thread mills
    #[serde(rename = "ND", alias = "NDC", default)]
    nd: Option<f64>,
    /// Relieved neck / shoulder reach length (`LN` / `LBS`) on thread mills
    #[serde(rename = "LN", alias = "LBS", default)]
    ln: Option<f64>,
    /// Number of cutting teeth (`NOT` / `number-of-teeth`) on thread mills
    #[serde(rename = "NOT", alias = "number-of-teeth", default)]
    not: Option<f64>,
}

#[derive(Debug, Default, Deserialize)]
struct FusionPostRaw {
    #[serde(default)]
    number: Option<u32>,
    #[serde(rename = "length-offset", default)]
    length_offset: Option<u32>,
    #[serde(rename = "diameter-offset", default)]
    diameter_offset: Option<u32>,
    #[serde(default)]
    clockwise: Option<bool>,
    #[serde(default)]
    coolant: Option<String>,
    #[serde(default)]
    comment: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct FusionStartValuesRaw {
    #[serde(default)]
    presets: Vec<FusionPresetRaw>,
}

#[derive(Debug, Default, Deserialize)]
struct FusionPresetRaw {
    #[serde(default)]
    guid: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    /// Spindle RPM
    #[serde(default)]
    n: Option<f64>,
    /// Surface speed (`m/min` in metric tools, `ft/min` SFM in inch tools)
    #[serde(default)]
    v_c: Option<f64>,
    /// Cutting feedrate (`mm/min` or `in/min`)
    #[serde(default)]
    v_f: Option<f64>,
    /// Feed per tooth (`mm` or `in`)
    #[serde(default)]
    f_z: Option<f64>,
    #[serde(rename = "v_f_leadIn", default)]
    v_f_lead_in: Option<f64>,
    #[serde(rename = "v_f_ramp", default)]
    v_f_ramp: Option<f64>,
    #[serde(rename = "v_f_plunge", default)]
    v_f_plunge: Option<f64>,
    #[serde(default)]
    stepdown: Option<f64>,
    #[serde(default)]
    stepover: Option<f64>,
    #[serde(rename = "optimal-load", alias = "v_ae", default)]
    optimal_load: Option<f64>,
    #[serde(rename = "tool-coolant", default)]
    tool_coolant: Option<String>,
}

/// Imports a Fusion 360 `.json` or `.tools` (zipped JSON) file from disk.
pub fn import_fusion_library_path(
    path: &Path,
    library_name: Option<&str>,
) -> Result<FusionImportReport, FusionImportError> {
    let bytes = std::fs::read(path).map_err(|source| FusionImportError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let fallback_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Imported Fusion 360 Library");
    import_fusion_library_bytes(&bytes, library_name.unwrap_or(fallback_name))
}

/// Imports a Fusion 360 `.json` or `.tools` (ZIP) payload from memory.
pub fn import_fusion_library_bytes(
    bytes: &[u8],
    library_name: &str,
) -> Result<FusionImportReport, FusionImportError> {
    // Detect PK\x03\x04 ZIP header used by Fusion 360 `.tools` files
    let json_bytes: Vec<u8> = if bytes.starts_with(b"PK\x03\x04") {
        let cursor = std::io::Cursor::new(bytes);
        let mut archive = zip::ZipArchive::new(cursor)?;
        if archive.len() > MAX_FUSION_ARCHIVE_ENTRIES {
            return Err(FusionImportError::ArchiveTooLarge {
                limit_bytes: MAX_FUSION_JSON_BYTES,
            });
        }
        let mut extracted = None;
        for i in 0..archive.len() {
            let mut file = archive.by_index(i)?;
            let entry_name = file.name()?.into_owned();
            if file.is_symlink() || file.enclosed_name().is_none() {
                return Err(FusionImportError::UnsafeArchiveEntry {
                    entry_path: entry_name,
                });
            }
            validate_safe_relative_entry_path(&entry_name)?;
            if extracted.is_none() && !file.is_dir() && entry_name.ends_with(".json") {
                if file.size() > MAX_FUSION_JSON_BYTES {
                    return Err(FusionImportError::ArchiveTooLarge {
                        limit_bytes: MAX_FUSION_JSON_BYTES,
                    });
                }
                let mut buf = Vec::with_capacity((file.size() as usize).min(4 * 1024 * 1024));
                file.by_ref()
                    .take(MAX_FUSION_JSON_BYTES + 1)
                    .read_to_end(&mut buf)
                    .map_err(|source| FusionImportError::Io {
                        path: entry_name,
                        source,
                    })?;
                if buf.len() as u64 > MAX_FUSION_JSON_BYTES {
                    return Err(FusionImportError::ArchiveTooLarge {
                        limit_bytes: MAX_FUSION_JSON_BYTES,
                    });
                }
                extracted = Some(buf);
            }
        }
        extracted.ok_or(FusionImportError::MissingJsonInArchive)?
    } else {
        if bytes.len() as u64 > MAX_FUSION_JSON_BYTES {
            return Err(FusionImportError::ArchiveTooLarge {
                limit_bytes: MAX_FUSION_JSON_BYTES,
            });
        }
        bytes.to_vec()
    };

    let root: FusionRoot = serde_json::from_slice(&json_bytes)?;
    let raw_tools = match root {
        FusionRoot::Wrapped { data } => data,
        FusionRoot::BareArray(items) => items,
    };

    let mut tools = Vec::new();
    let mut warnings = Vec::new();
    let mut imported_preset_count = 0usize;

    for (idx, raw) in raw_tools.into_iter().enumerate() {
        let norm_type = raw.tool_type.trim().to_ascii_lowercase();
        let is_inches = raw.unit.trim().eq_ignore_ascii_case("inches")
            || raw.unit.trim().eq_ignore_ascii_case("inch")
            || raw.unit.trim().eq_ignore_ascii_case("in");
        let native_unit = if is_inches {
            DisplayUnit::Inch
        } else {
            DisplayUnit::Millimeter
        };
        let len_scale = if is_inches { MM_PER_INCH } else { 1.0 };
        let vc_scale = if is_inches { METERS_PER_FOOT } else { 1.0 };

        let g = raw.geom.unwrap_or_default();
        let post = raw.post.unwrap_or_default();

        let dc_mm = g.dc.unwrap_or(0.0) * len_scale;
        if !dc_mm.is_finite() || dc_mm <= 0.0 {
            warnings.push(format!(
                "Skipped Fusion tool #{idx} ('{}'): missing or non-positive cutting diameter DC.",
                raw.description
            ));
            continue;
        }

        let flutes = (g.nof.unwrap_or(2.0).round() as i64).max(1) as u32;
        let sfdm_mm = (g.sfdm.map(|v| v * len_scale).unwrap_or(dc_mm)).max(0.5);
        let fallback_ref_d = dc_mm.max(sfdm_mm);
        let lcf_mm = (g
            .lcf
            .filter(|&v| v.is_finite() && v > 0.0)
            .map(|v| v * len_scale)
            .unwrap_or(dc_mm * 3.0))
        .max(0.5);
        let oal_mm = (g
            .oal
            .filter(|&v| v.is_finite() && v > 0.0)
            .map(|v| v * len_scale)
            .unwrap_or(fallback_ref_d * 8.0))
        .max(lcf_mm);
        let raw_lb_mm =
            g.lb.or(g.shoulder_length)
                .filter(|&v| v.is_finite() && v > 0.0)
                .map(|v| v * len_scale);
        let mut stickout_mm = raw_lb_mm.unwrap_or(lcf_mm * 1.25).max(lcf_mm).min(oal_mm);
        let sig_pos = g.sig.filter(|&v| v.is_finite() && v > 0.0);
        let ta_pos = g.ta.filter(|&v| v.is_finite() && v > 0.0);

        let geometry = match norm_type.as_str() {
            "flat end mill" => CutterGeometry::FlatEndmill {
                diameter_mm: dc_mm,
                flute_length_mm: lcf_mm,
                overall_length_mm: oal_mm,
                shank_diameter_mm: sfdm_mm,
                flutes,
            },
            "bull nose end mill" => {
                let re_mm = (g.re.unwrap_or(0.0) * len_scale).clamp(0.01, 0.49 * dc_mm);
                CutterGeometry::BullNoseEndmill {
                    diameter_mm: dc_mm,
                    corner_radius_mm: re_mm,
                    flute_length_mm: lcf_mm,
                    overall_length_mm: oal_mm,
                    shank_diameter_mm: sfdm_mm,
                    flutes,
                }
            }
            "ball end mill" => {
                if let Some(ta_deg) = ta_pos {
                    let taper_deg = ta_deg.clamp(0.1, 44.5);
                    let (_, z_tan) =
                        CutterGeometry::tapered_ball_tangent_point_mm(dc_mm, taper_deg);
                    let flute_len = lcf_mm.max(z_tan + 0.1);
                    let adj_oal = oal_mm.max(flute_len);
                    let shank_dia = if g.sfdm.is_some_and(|v| v.is_finite() && v > 0.0) {
                        sfdm_mm.max(dc_mm)
                    } else {
                        (dc_mm + 2.0 * flute_len * taper_deg.to_radians().tan()).max(dc_mm)
                    };
                    stickout_mm = stickout_mm.max(flute_len).min(adj_oal);
                    CutterGeometry::TaperedBallEndmill {
                        tip_diameter_mm: dc_mm,
                        taper_angle_deg: taper_deg,
                        flute_length_mm: flute_len,
                        overall_length_mm: adj_oal,
                        shank_diameter_mm: shank_dia,
                        flutes,
                    }
                } else {
                    CutterGeometry::BallEndmill {
                        diameter_mm: dc_mm,
                        flute_length_mm: lcf_mm,
                        overall_length_mm: oal_mm,
                        shank_diameter_mm: sfdm_mm,
                        flutes,
                    }
                }
            }
            "tapered ball end mill" => {
                let taper_deg = ta_pos
                    .or_else(|| sig_pos.map(|s| 0.5 * s))
                    .unwrap_or(5.0)
                    .clamp(0.1, 44.5);
                let (_, z_tan) = CutterGeometry::tapered_ball_tangent_point_mm(dc_mm, taper_deg);
                let flute_len = lcf_mm.max(z_tan + 0.1);
                let adj_oal = oal_mm.max(flute_len);
                let shank_dia = if g.sfdm.is_some_and(|v| v.is_finite() && v > 0.0) {
                    sfdm_mm.max(dc_mm)
                } else {
                    (dc_mm + 2.0 * flute_len * taper_deg.to_radians().tan()).max(dc_mm)
                };
                stickout_mm = stickout_mm.max(flute_len).min(adj_oal);
                CutterGeometry::TaperedBallEndmill {
                    tip_diameter_mm: dc_mm,
                    taper_angle_deg: taper_deg,
                    flute_length_mm: flute_len,
                    overall_length_mm: adj_oal,
                    shank_diameter_mm: shank_dia,
                    flutes,
                }
            }
            "tapered mill" => {
                let taper_deg = ta_pos
                    .or_else(|| sig_pos.map(|s| 0.5 * s))
                    .unwrap_or(5.0)
                    .clamp(0.1, 44.5);
                let re_mm =
                    g.re.filter(|&v| v.is_finite() && v >= 0.0)
                        .map(|v| v * len_scale)
                        .unwrap_or(0.0);
                let shank_dia = if g.sfdm.is_some_and(|v| v.is_finite() && v > 0.0) {
                    sfdm_mm.max(dc_mm)
                } else {
                    (dc_mm + 2.0 * lcf_mm * taper_deg.to_radians().tan()).max(dc_mm)
                };
                if re_mm >= 0.45 * dc_mm {
                    let (_, z_tan) =
                        CutterGeometry::tapered_ball_tangent_point_mm(dc_mm, taper_deg);
                    let flute_len = lcf_mm.max(z_tan + 0.1);
                    let adj_oal = oal_mm.max(flute_len);
                    stickout_mm = stickout_mm.max(flute_len).min(adj_oal);
                    CutterGeometry::TaperedBallEndmill {
                        tip_diameter_mm: dc_mm,
                        taper_angle_deg: taper_deg,
                        flute_length_mm: flute_len,
                        overall_length_mm: adj_oal,
                        shank_diameter_mm: shank_dia,
                        flutes,
                    }
                } else {
                    let included_deg = (2.0 * taper_deg).clamp(2.0, 178.0);
                    let cone_upper = dc_mm + 2.0 * lcf_mm * taper_deg.to_radians().tan();
                    let upper_dia = cone_upper.min(shank_dia.max(dc_mm + 0.1)).max(dc_mm + 0.1);
                    CutterGeometry::ChamferMill {
                        diameter_mm: upper_dia,
                        tip_diameter_mm: dc_mm,
                        included_angle_deg: included_deg,
                        flute_length_mm: lcf_mm,
                        overall_length_mm: oal_mm,
                        shank_diameter_mm: shank_dia.max(upper_dia),
                        flutes,
                    }
                }
            }
            "chamfer mill" | "spot drill" | "engraving" => {
                // Fusion `SIG` is full included angle; `TA` is taper half-angle.
                // Filter `SIG` for positive finite values so `SIG = 0` never suppresses `TA`.
                let included_deg = sig_pos
                    .or_else(|| ta_pos.map(|half| 2.0 * half))
                    .unwrap_or(90.0)
                    .clamp(2.0, 178.0);
                let raw_tpd_mm = g
                    .tpd
                    .filter(|&v| v.is_finite() && v >= 0.0)
                    .map(|v| v * len_scale);
                let (upper_dia_mm, tip_mm, eff_lcf_mm, eff_oal_mm) = if norm_type == "engraving"
                    && sfdm_mm > dc_mm + 1e-4
                    && raw_tpd_mm.is_none_or(|t| (t - dc_mm).abs() <= 1e-4 || t <= 1e-9)
                {
                    let tip = raw_tpd_mm.filter(|&t| t > 1e-9).unwrap_or(dc_mm);
                    let half_rad = (0.5 * included_deg).to_radians();
                    let tan_half = half_rad.tan().max(1e-4);
                    let eff_lcf = g
                        .lcf
                        .filter(|&v| v.is_finite() && v > 0.0)
                        .map(|v| (v * len_scale).max(0.5))
                        .unwrap_or_else(|| ((sfdm_mm - tip) / (2.0 * tan_half)).clamp(1.0, oal_mm));
                    let eff_oal = oal_mm.max(eff_lcf);
                    let cone_upper = tip + 2.0 * eff_lcf * tan_half;
                    let upper = cone_upper.min(sfdm_mm).max(tip + 0.05);
                    (upper, tip, eff_lcf, eff_oal)
                } else {
                    let tip = raw_tpd_mm.unwrap_or(0.0).clamp(0.0, 0.95 * dc_mm);
                    (dc_mm, tip, lcf_mm, oal_mm)
                };
                stickout_mm = stickout_mm.max(eff_lcf_mm).min(eff_oal_mm);
                CutterGeometry::ChamferMill {
                    diameter_mm: upper_dia_mm,
                    tip_diameter_mm: tip_mm,
                    included_angle_deg: included_deg,
                    flute_length_mm: eff_lcf_mm,
                    overall_length_mm: eff_oal_mm,
                    shank_diameter_mm: sfdm_mm,
                    flutes,
                }
            }
            "drill" => {
                let point_deg = sig_pos.unwrap_or(118.0).clamp(30.0, 175.0);
                CutterGeometry::TwistDrill {
                    diameter_mm: dc_mm,
                    point_angle_deg: point_deg,
                    flute_length_mm: lcf_mm,
                    overall_length_mm: oal_mm,
                    shank_diameter_mm: sfdm_mm,
                    flutes,
                }
            }
            "face mill" => {
                let outside_mm = g.od.map(|v| v * len_scale).unwrap_or(dc_mm).max(dc_mm);
                let re_mm = (g.re.unwrap_or(0.0) * len_scale).max(0.0);
                CutterGeometry::FaceMill {
                    cutting_diameter_mm: dc_mm,
                    outside_diameter_mm: outside_mm,
                    corner_radius_mm: re_mm,
                    flute_length_mm: lcf_mm,
                    overall_length_mm: oal_mm,
                    shank_diameter_mm: sfdm_mm,
                    flutes,
                }
            }
            "thread mill" => {
                let pitch_mm =
                    g.tp.filter(|&v| v.is_finite() && v > 0.0)
                        .map(|v| v * len_scale)
                        .unwrap_or_else(|| (dc_mm * 0.25).clamp(0.4, 2.0));
                let raw_lcf_opt = g
                    .lcf
                    .filter(|&v| v.is_finite() && v > 0.0)
                    .map(|v| v * len_scale);
                let teeth_count = if let Some(n) = g.not.filter(|&v| v.is_finite() && v >= 1.0) {
                    (n.round() as i64).max(1) as u32
                } else if let Some(raw_lcf) = raw_lcf_opt {
                    let ratio = raw_lcf / pitch_mm;
                    if ratio >= 1.5 {
                        (ratio.round() as i64).max(1) as u32
                    } else {
                        1
                    }
                } else {
                    1
                };
                let flute_len = raw_lcf_opt
                    .unwrap_or_else(|| pitch_mm * f64::from(teeth_count))
                    .max(0.2);
                let neck_dia =
                    g.nd.filter(|&v| v.is_finite() && v > 0.0)
                        .map(|v| v * len_scale)
                        .unwrap_or(0.65 * dc_mm)
                        .clamp(0.1 * dc_mm, 0.95 * dc_mm);
                let default_neck_len =
                    g.lb.filter(|&v| v.is_finite() && v > 0.0)
                        .map(|v| v * len_scale)
                        .unwrap_or_else(|| (dc_mm * 3.0).max(flute_len));
                let neck_len =
                    g.ln.filter(|&v| v.is_finite() && v > 0.0)
                        .map(|v| v * len_scale)
                        .unwrap_or(default_neck_len)
                        .max(flute_len);
                let adj_oal = oal_mm.max(neck_len + 5.0);
                stickout_mm =
                    g.lb.filter(|&v| v.is_finite() && v > 0.0)
                        .map(|v| v * len_scale)
                        .unwrap_or(neck_len * 1.25)
                        .max(flute_len)
                        .min(adj_oal);
                let thread_angle_deg = g
                    .thread_profile_angle
                    .filter(|&v| v.is_finite() && v > 0.0)
                    .or(sig_pos)
                    .or_else(|| ta_pos.map(|half| 2.0 * half))
                    .unwrap_or(60.0)
                    .clamp(29.0, 90.0);
                CutterGeometry::ThreadMill {
                    diameter_mm: dc_mm,
                    neck_diameter_mm: neck_dia,
                    neck_length_mm: neck_len,
                    pitch_mm,
                    teeth_count,
                    thread_angle_deg,
                    flute_length_mm: flute_len,
                    overall_length_mm: adj_oal,
                    shank_diameter_mm: sfdm_mm,
                    flutes,
                }
            }
            "lollipop mill" => {
                let neck_dia =
                    g.nd.filter(|&v| v.is_finite() && v > 0.0)
                        .map(|v| v * len_scale)
                        .unwrap_or(0.55 * dc_mm)
                        .clamp(0.1 * dc_mm, 0.92 * dc_mm);
                let sphere_h = CutterGeometry::lollipop_sphere_height_mm(dc_mm, neck_dia);
                let flute_len = g
                    .lcf
                    .filter(|&v| v.is_finite() && v > 0.0)
                    .map(|v| (v * len_scale).clamp(0.5 * dc_mm, dc_mm))
                    .unwrap_or(sphere_h);
                let default_neck_len =
                    g.lb.filter(|&v| v.is_finite() && v > 0.0)
                        .map(|v| v * len_scale)
                        .unwrap_or_else(|| (dc_mm * 3.0).max(flute_len + 4.0));
                let neck_len =
                    g.ln.filter(|&v| v.is_finite() && v > 0.0)
                        .map(|v| v * len_scale)
                        .unwrap_or(default_neck_len)
                        .max(flute_len);
                let adj_oal = oal_mm.max(neck_len + 5.0);
                stickout_mm =
                    g.lb.filter(|&v| v.is_finite() && v > 0.0)
                        .map(|v| v * len_scale)
                        .unwrap_or(neck_len * 1.25)
                        .max(flute_len)
                        .min(adj_oal);
                CutterGeometry::LollipopEndmill {
                    diameter_mm: dc_mm,
                    neck_diameter_mm: neck_dia,
                    neck_length_mm: neck_len,
                    flute_length_mm: flute_len,
                    overall_length_mm: adj_oal,
                    shank_diameter_mm: sfdm_mm,
                    flutes,
                }
            }
            "slot mill" | "t-slot mill" => {
                let cut_thick = g
                    .lcf
                    .filter(|&v| v.is_finite() && v > 0.0)
                    .map(|v| v * len_scale)
                    .unwrap_or_else(|| (0.25 * dc_mm).max(1.0));
                let max_rc = (0.5 * cut_thick).min(0.49 * dc_mm).max(0.0);
                let corner_r =
                    g.re.filter(|&v| v.is_finite() && v >= 0.0)
                        .map(|v| (v * len_scale).clamp(0.0, max_rc))
                        .unwrap_or(0.0);
                let neck_dia =
                    g.nd.filter(|&v| v.is_finite() && v > 0.0)
                        .map(|v| v * len_scale)
                        .unwrap_or(0.45 * dc_mm)
                        .clamp(0.1 * dc_mm, 0.92 * dc_mm);
                let default_neck_len =
                    g.lb.filter(|&v| v.is_finite() && v > 0.0)
                        .map(|v| v * len_scale)
                        .unwrap_or_else(|| (dc_mm * 1.5).max(cut_thick + 6.0));
                let neck_len =
                    g.ln.filter(|&v| v.is_finite() && v > 0.0)
                        .map(|v| v * len_scale)
                        .unwrap_or(default_neck_len)
                        .max(cut_thick);
                let adj_oal = oal_mm.max(neck_len + 5.0);
                stickout_mm =
                    g.lb.filter(|&v| v.is_finite() && v > 0.0)
                        .map(|v| v * len_scale)
                        .unwrap_or(neck_len * 1.25)
                        .max(cut_thick)
                        .min(adj_oal);
                CutterGeometry::SlotMill {
                    diameter_mm: dc_mm,
                    cutting_thickness_mm: cut_thick,
                    corner_radius_mm: corner_r,
                    neck_diameter_mm: neck_dia,
                    neck_length_mm: neck_len,
                    overall_length_mm: adj_oal,
                    shank_diameter_mm: sfdm_mm,
                    flutes,
                }
            }
            "dovetail mill" => {
                let side_angle_deg =
                    g.ta.or(g.sig)
                        .filter(|&v| v.is_finite() && v > 0.0)
                        .unwrap_or(60.0)
                        .clamp(16.0, 84.0);
                let tan_a = side_angle_deg.to_radians().tan();
                let max_valid_h = (0.45 * dc_mm * tan_a).max(0.5);
                let cut_h = g
                    .lcf
                    .filter(|&v| v.is_finite() && v > 0.0)
                    .map(|v| (v * len_scale).clamp(0.2, max_valid_h))
                    .unwrap_or_else(|| (0.35 * dc_mm).min(max_valid_h).max(0.5));
                let max_rc = (0.5 * cut_h).min(0.49 * dc_mm).max(0.0);
                let corner_r =
                    g.re.filter(|&v| v.is_finite() && v >= 0.0)
                        .map(|v| (v * len_scale).clamp(0.0, max_rc))
                        .unwrap_or(0.0);
                let top_d = CutterGeometry::dovetail_top_diameter_mm(
                    dc_mm,
                    side_angle_deg,
                    cut_h,
                    corner_r,
                )
                .max(0.2);
                let neck_dia =
                    g.nd.filter(|&v| v.is_finite() && v > 0.0)
                        .map(|v| v * len_scale)
                        .unwrap_or(0.85 * top_d)
                        .clamp(0.1 * dc_mm.min(top_d), top_d.min(0.95 * dc_mm));
                let default_neck_len =
                    g.lb.filter(|&v| v.is_finite() && v > 0.0)
                        .map(|v| v * len_scale)
                        .unwrap_or_else(|| (dc_mm * 1.5).max(cut_h + 6.0));
                let neck_len =
                    g.ln.filter(|&v| v.is_finite() && v > 0.0)
                        .map(|v| v * len_scale)
                        .unwrap_or(default_neck_len)
                        .max(cut_h);
                let adj_oal = oal_mm.max(neck_len + 5.0);
                stickout_mm =
                    g.lb.filter(|&v| v.is_finite() && v > 0.0)
                        .map(|v| v * len_scale)
                        .unwrap_or(neck_len * 1.25)
                        .max(cut_h)
                        .min(adj_oal);
                CutterGeometry::DovetailCutter {
                    diameter_mm: dc_mm,
                    side_angle_deg,
                    cutting_height_mm: cut_h,
                    corner_radius_mm: corner_r,
                    neck_diameter_mm: neck_dia,
                    neck_length_mm: neck_len,
                    overall_length_mm: adj_oal,
                    shank_diameter_mm: sfdm_mm,
                    flutes,
                }
            }
            unsupported => {
                warnings.push(format!(
                    "Skipped unsupported Fusion 360 tool type '{unsupported}' ('{}').",
                    raw.description
                ));
                continue;
            }
        };

        let tool_num = post.number.unwrap_or((idx as u32) + 1).max(1);
        let len_off = post.length_offset.unwrap_or(tool_num);
        let dia_off = post.diameter_offset.unwrap_or(tool_num);
        let spindle_dir = if post.clockwise.unwrap_or(true) {
            SpindleDirection::Cw
        } else {
            SpindleDirection::Ccw
        };
        let default_coolant = parse_fusion_coolant(post.coolant.as_deref()).unwrap_or_default();

        let name = if !raw.description.trim().is_empty() {
            raw.description.trim().to_string()
        } else if let Some(c) = post.comment.as_deref().filter(|s| !s.trim().is_empty()) {
            c.trim().to_string()
        } else {
            format!(
                "{} {}",
                native_unit.format_length(dc_mm),
                geometry.kind_label()
            )
        };

        let raw_id = if !raw.guid.trim().is_empty() {
            sanitize_slug(&raw.guid)
        } else {
            format!("fusion_t{tool_num}_{idx}")
        };

        let mut presets = Vec::new();
        if let Some(sv) = raw.start_values {
            for (p_idx, p) in sv.presets.into_iter().enumerate() {
                let rpm =
                    p.n.filter(|&v| v > 0.0)
                        .or_else(|| {
                            p.v_c
                                .and_then(|vc| rpm_from_surface_speed(vc * vc_scale, dc_mm))
                        })
                        .unwrap_or(8_000.0);

                let vc_m_min = p
                    .v_c
                    .filter(|&v| v > 0.0)
                    .map(|v| v * vc_scale)
                    .or_else(|| surface_speed_from_rpm(rpm, dc_mm))
                    .unwrap_or(150.0);

                let vf_mm_min = p
                    .v_f
                    .filter(|&v| v > 0.0)
                    .map(|v| v * len_scale)
                    .or_else(|| {
                        p.f_z
                            .filter(|&v| v > 0.0)
                            .map(|fz| feed_from_chipload(rpm, flutes, fz * len_scale))
                    })
                    .unwrap_or(600.0);

                let fz_mm = p
                    .f_z
                    .filter(|&v| v > 0.0)
                    .map(|v| v * len_scale)
                    .or_else(|| chipload_from_feed(rpm, flutes, vf_mm_min))
                    .unwrap_or(0.03);

                let preset_name = if !p.name.trim().is_empty() {
                    p.name.trim().to_string()
                } else {
                    format!("Preset {}", p_idx + 1)
                };
                let preset_id = if !p.guid.trim().is_empty() {
                    sanitize_slug(&p.guid)
                } else {
                    format!("preset_{}", p_idx + 1)
                };

                let mut preset = CuttingPreset {
                    id: preset_id,
                    name: preset_name.clone(),
                    material: if p.description.trim().is_empty() {
                        preset_name
                    } else {
                        p.description.trim().to_string()
                    },
                    material_id: None,
                    spindle_rpm: rpm,
                    surface_speed_m_min: vc_m_min,
                    cutting_feed_mm_min: vf_mm_min,
                    chipload_mm_tooth: fz_mm,
                    lead_feed_mm_min: p
                        .v_f_lead_in
                        .filter(|&v| v > 0.0)
                        .map(|v| v * len_scale)
                        .unwrap_or(0.8 * vf_mm_min),
                    ramp_feed_mm_min: p
                        .v_f_ramp
                        .filter(|&v| v > 0.0)
                        .map(|v| v * len_scale)
                        .unwrap_or(0.5 * vf_mm_min),
                    plunge_feed_mm_min: p
                        .v_f_plunge
                        .filter(|&v| v > 0.0)
                        .map(|v| v * len_scale)
                        .unwrap_or((vf_mm_min / 3.0).max(10.0)),
                    default_stepdown_mm: p
                        .stepdown
                        .filter(|&v| v > 0.0)
                        .map(|v| v * len_scale)
                        .unwrap_or(0.5 * dc_mm),
                    default_stepover_mm: p
                        .stepover
                        .filter(|&v| v > 0.0)
                        .map(|v| v * len_scale)
                        .unwrap_or(0.4 * dc_mm),
                    optimal_load_mm: p
                        .optimal_load
                        .filter(|&v| v.is_finite() && v > 0.0)
                        .map(|v| v * len_scale),
                    coolant_override: parse_fusion_coolant(p.tool_coolant.as_deref()),
                };
                preset.material_id = infer_material_id_for_preset(&preset);
                presets.push(preset);
            }
        }

        imported_preset_count += presets.len();

        let candidate = Tool {
            id: ToolId(raw_id),
            tool_number: tool_num,
            length_offset_number: len_off,
            diameter_offset_number: dia_off,
            name,
            vendor: non_empty_opt(&raw.vendor),
            product_id: non_empty_opt(&raw.product_id),
            native_unit,
            spindle_direction: spindle_dir,
            default_coolant,
            stickout_length_mm: stickout_mm,
            geometry,
            presets,
        };

        match candidate.validate() {
            Ok(()) => tools.push(candidate),
            Err(err) => warnings.push(format!("Skipped invalid imported tool: {err}")),
        }
    }

    let imported_tool_count = tools.len();
    let mut library = ToolLibrary {
        schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
        name: library_name.to_string(),
        tools,
    };
    library.sort_deterministically();

    Ok(FusionImportReport {
        library,
        imported_tool_count,
        imported_preset_count,
        warnings,
    })
}

fn validate_safe_relative_entry_path(raw: &str) -> Result<(), FusionImportError> {
    let bytes = raw.as_bytes();
    let has_drive_prefix = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    if raw.contains('\0')
        || raw.contains('\\')
        || raw.starts_with('/')
        || raw.trim().is_empty()
        || has_drive_prefix
    {
        return Err(FusionImportError::UnsafeArchiveEntry {
            entry_path: raw.to_string(),
        });
    }
    let mut has_normal_component = false;
    for comp in Path::new(raw).components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s.is_empty() || s == "." || s == ".." {
                    return Err(FusionImportError::UnsafeArchiveEntry {
                        entry_path: raw.to_string(),
                    });
                }
                has_normal_component = true;
            }
            Component::CurDir
            | Component::ParentDir
            | Component::RootDir
            | Component::Prefix(_) => {
                return Err(FusionImportError::UnsafeArchiveEntry {
                    entry_path: raw.to_string(),
                });
            }
        }
    }
    if !has_normal_component {
        return Err(FusionImportError::UnsafeArchiveEntry {
            entry_path: raw.to_string(),
        });
    }
    Ok(())
}

fn non_empty_opt(s: &str) -> Option<String> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn sanitize_slug(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "tool".to_string()
    } else {
        trimmed.to_string()
    }
}

fn parse_fusion_coolant(s: Option<&str>) -> Option<CoolantMode> {
    let lower = s?.trim().to_ascii_lowercase();
    match lower.as_str() {
        "disabled" | "off" => Some(CoolantMode::Disabled),
        "flood" | "flood and mist" | "through tool" => Some(CoolantMode::Flood),
        "mist" => Some(CoolantMode::Mist),
        "air" | "air through tool" => Some(CoolantMode::AirBlast),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL_FUSION_JSON: &[u8] = br#"{"data":[{"type":"flat end mill","unit":"millimeters","description":"6mm Flat","geometry":{"DC":6.0,"NOF":2}}]}"#;

    fn crc32_ieee(bytes: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in bytes {
            crc ^= u32::from(b);
            for _ in 0..8 {
                if (crc & 1) != 0 {
                    crc = (crc >> 1) ^ 0xEDB8_8320;
                } else {
                    crc >>= 1;
                }
            }
        }
        !crc
    }

    fn build_raw_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central_dir = Vec::new();

        for &(name, data) in entries {
            let local_offset = out.len() as u32;
            let name_bytes = name.as_bytes();
            let crc = crc32_ieee(data);
            let size = data.len() as u32;

            // Local file header
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(data);

            // Central directory file header
            central_dir.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central_dir.extend_from_slice(&20u16.to_le_bytes());
            central_dir.extend_from_slice(&20u16.to_le_bytes());
            central_dir.extend_from_slice(&0u16.to_le_bytes());
            central_dir.extend_from_slice(&0u16.to_le_bytes());
            central_dir.extend_from_slice(&0u16.to_le_bytes());
            central_dir.extend_from_slice(&0u16.to_le_bytes());
            central_dir.extend_from_slice(&crc.to_le_bytes());
            central_dir.extend_from_slice(&size.to_le_bytes());
            central_dir.extend_from_slice(&size.to_le_bytes());
            central_dir.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            central_dir.extend_from_slice(&0u16.to_le_bytes());
            central_dir.extend_from_slice(&0u16.to_le_bytes());
            central_dir.extend_from_slice(&0u16.to_le_bytes());
            central_dir.extend_from_slice(&0u16.to_le_bytes());
            central_dir.extend_from_slice(&0u32.to_le_bytes());
            central_dir.extend_from_slice(&local_offset.to_le_bytes());
            central_dir.extend_from_slice(name_bytes);
        }

        let cd_offset = out.len() as u32;
        let cd_size = central_dir.len() as u32;
        let count = entries.len() as u16;
        out.extend_from_slice(&central_dir);

        // End of central directory record
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn rejects_parent_traversal_entries_in_tools_archive() {
        for bad_entry in ["../escape/tools.json", "nested/../../tools.json"] {
            let zip_bytes = build_raw_stored_zip(&[(bad_entry, MINIMAL_FUSION_JSON)]);
            let res = import_fusion_library_bytes(&zip_bytes, "Traversal");
            assert!(
                matches!(
                    res,
                    Err(FusionImportError::UnsafeArchiveEntry { ref entry_path }) if entry_path == bad_entry
                ),
                "expected UnsafeArchiveEntry for '{bad_entry}', got {res:?}"
            );
        }
    }

    #[test]
    fn rejects_absolute_unix_path_entries_in_tools_archive() {
        for bad_entry in ["/etc/passwd", "/etc/tools.json"] {
            let zip_bytes = build_raw_stored_zip(&[(bad_entry, MINIMAL_FUSION_JSON)]);
            let res = import_fusion_library_bytes(&zip_bytes, "Absolute");
            assert!(
                matches!(
                    res,
                    Err(FusionImportError::UnsafeArchiveEntry { ref entry_path }) if entry_path == bad_entry
                ),
                "expected UnsafeArchiveEntry for '{bad_entry}', got {res:?}"
            );
        }
    }

    #[test]
    fn rejects_windows_drive_prefix_entries_in_tools_archive() {
        for bad_entry in [r"C:\tools.json", "C:/tools.json", "c:tools.json"] {
            let zip_bytes = build_raw_stored_zip(&[(bad_entry, MINIMAL_FUSION_JSON)]);
            let res = import_fusion_library_bytes(&zip_bytes, "DrivePrefix");
            assert!(
                matches!(
                    res,
                    Err(FusionImportError::UnsafeArchiveEntry { ref entry_path }) if entry_path == bad_entry
                ),
                "expected UnsafeArchiveEntry for '{bad_entry}', got {res:?}"
            );
        }
    }

    #[test]
    fn rejects_backslash_traversal_and_nul_entries_in_tools_archive() {
        for bad_entry in [
            r"..\tools.json",
            r"dir\..\tools.json",
            r"\tools.json",
            "tools.json\0.txt",
        ] {
            let zip_bytes = build_raw_stored_zip(&[(bad_entry, MINIMAL_FUSION_JSON)]);
            let res = import_fusion_library_bytes(&zip_bytes, "BackslashOrNul");
            assert!(
                matches!(
                    res,
                    Err(FusionImportError::UnsafeArchiveEntry { ref entry_path }) if entry_path == bad_entry
                ),
                "expected UnsafeArchiveEntry for '{bad_entry:?}', got {res:?}"
            );
        }
    }

    #[test]
    fn validates_all_entries_even_after_valid_json_entry() {
        let zip_bytes = build_raw_stored_zip(&[
            ("tools.json", MINIMAL_FUSION_JSON),
            ("../escape.txt", b"malicious"),
        ]);
        let res = import_fusion_library_bytes(&zip_bytes, "TrailingTraversal");
        assert!(
            matches!(
                res,
                Err(FusionImportError::UnsafeArchiveEntry { ref entry_path }) if entry_path == "../escape.txt"
            ),
            "expected UnsafeArchiveEntry for trailing traversal entry, got {res:?}"
        );
    }

    #[test]
    fn accepts_safe_nested_directory_and_json_entries() {
        let zip_bytes = build_raw_stored_zip(&[
            ("library/", b""),
            ("library/tools.json", MINIMAL_FUSION_JSON),
        ]);
        let res = import_fusion_library_bytes(&zip_bytes, "SafeNested");
        assert!(
            matches!(res, Ok(ref report) if report.imported_tool_count == 1),
            "safe nested archive should import cleanly, got {res:?}"
        );
    }

    #[test]
    fn populates_inferred_material_id_on_unambiguous_fusion_presets() {
        let json = br#"{
          "data": [{
            "type": "flat end mill",
            "unit": "millimeters",
            "description": "6mm Flat",
            "geometry": {"DC": 6.0, "NOF": 2},
            "start-values": {
              "presets": [
                {"guid": "p_6061", "name": "6061 Rough", "n": 12000, "v_f": 1200},
                {"guid": "p_tb", "name": "Renshape Tooling Board", "n": 16000, "v_f": 2400},
                {"guid": "p_wax", "name": "Machinable Wax", "n": 18000, "v_f": 3000},
                {"guid": "p_generic", "name": "Aluminum General", "n": 12000, "v_f": 1000},
                {"guid": "p_custom", "name": "Inconel 718", "n": 4000, "v_f": 200}
              ]
            }
          }]
        }"#;
        let report = match import_fusion_library_bytes(json, "Fusion Material IDs") {
            Ok(r) => r,
            Err(err) => panic!("fusion import failed: {err}"),
        };
        let presets = &report.library.tools[0].presets;
        assert_eq!(presets.len(), 5);
        assert_eq!(
            presets[0].material_id.as_deref(),
            Some(crate::materials::ALUMINUM_6061_T6_ID)
        );
        assert_eq!(
            presets[1].material_id.as_deref(),
            Some(crate::materials::EPOXY_TOOLING_BOARD_ID)
        );
        assert_eq!(
            presets[2].material_id.as_deref(),
            Some(crate::materials::MACHINABLE_WAX_ID)
        );
        assert_eq!(presets[3].material_id, None);
        assert_eq!(presets[4].material_id, None);
    }

    #[test]
    fn imports_fusion_engraving_sig_zero_tip_diameter_and_tapered_mills() {
        let json = br#"{
          "data": [
            {
              "type": "engraving",
              "unit": "millimeters",
              "description": "Carvera 20deg 0.1mm V-Bit",
              "geometry": {"DC": 0.1, "SFDM": 3.175, "TA": 10.0, "SIG": 0.0, "LCF": 10.0, "OAL": 38.0, "NOF": 1}
            },
            {
              "type": "tapered mill",
              "unit": "millimeters",
              "description": "Carvera 5deg R0.5 Tapered Ball",
              "geometry": {"DC": 1.0, "RE": 0.5, "TA": 5.0, "SFDM": 3.175, "LCF": 15.0, "OAL": 38.0, "NOF": 2}
            },
            {
              "type": "ball end mill",
              "unit": "millimeters",
              "description": "Ball With Taper TA=5",
              "geometry": {"DC": 0.8, "TA": 5.0, "SFDM": 3.175, "LCF": 12.0, "OAL": 38.0, "NOF": 2}
            },
            {
              "type": "chamfer mill",
              "unit": "inches",
              "description": "Imperial Chamfer Alias",
              "geometry": {"DC": 0.25, "tip-diameter": 0.01, "SIG": 0.0, "TA": 30.0, "LCF": 0.5, "OAL": 2.0, "SFDM": 0.25, "NOF": 2}
            },
            {
              "type": "tapered mill",
              "unit": "millimeters",
              "description": "Flat-Tip Tapered Mill",
              "geometry": {"DC": 1.0, "RE": 0.0, "TA": 7.5, "SFDM": 6.0, "LCF": 14.0, "OAL": 50.0, "NOF": 3}
            }
          ]
        }"#;
        let report = match import_fusion_library_bytes(json, "Fusion Tapered Suite") {
            Ok(r) => r,
            Err(err) => panic!("fusion import failed: {err}"),
        };
        assert_eq!(
            report.imported_tool_count, 5,
            "warnings: {:?}",
            report.warnings
        );
        assert!(
            report.warnings.is_empty(),
            "unexpected warnings: {:?}",
            report.warnings
        );

        let by_name = |needle: &str| {
            report
                .library
                .tools
                .iter()
                .find(|t| t.name.contains(needle))
                .unwrap_or_else(|| panic!("missing tool '{needle}'"))
        };

        // 1. Makera Carvera 20° engraving bit (`SIG = 0` must not suppress `TA = 10`, `DC = 0.1` -> tip, upper -> 3.175)
        match by_name("Carvera 20deg").geometry {
            CutterGeometry::ChamferMill {
                diameter_mm,
                tip_diameter_mm,
                included_angle_deg,
                flute_length_mm,
                shank_diameter_mm,
                flutes,
                ..
            } => {
                assert!((tip_diameter_mm - 0.1).abs() < 1e-9);
                assert!((included_angle_deg - 20.0).abs() < 1e-9);
                assert!((diameter_mm - 3.175).abs() < 1e-6);
                assert!((flute_length_mm - 10.0).abs() < 1e-9);
                assert!((shank_diameter_mm - 3.175).abs() < 1e-9);
                assert_eq!(flutes, 1);
            }
            ref other => panic!("expected ChamferMill for engraving V-bit, got {other:?}"),
        }

        // 2. Carvera 5° tapered ball nose from `"tapered mill"` with `RE = 0.5 * DC`
        match by_name("Carvera 5deg").geometry {
            CutterGeometry::TaperedBallEndmill {
                tip_diameter_mm,
                taper_angle_deg,
                flute_length_mm,
                shank_diameter_mm,
                flutes,
                ..
            } => {
                assert!((tip_diameter_mm - 1.0).abs() < 1e-9);
                assert!((taper_angle_deg - 5.0).abs() < 1e-9);
                assert!((flute_length_mm - 15.0).abs() < 1e-9);
                assert!((shank_diameter_mm - 3.175).abs() < 1e-9);
                assert_eq!(flutes, 2);
            }
            ref other => panic!("expected TaperedBallEndmill for tapered mill, got {other:?}"),
        }

        // 3. `"ball end mill"` with positive `TA = 5.0` -> `TaperedBallEndmill`
        match by_name("Ball With Taper").geometry {
            CutterGeometry::TaperedBallEndmill {
                tip_diameter_mm,
                taper_angle_deg,
                ..
            } => {
                assert!((tip_diameter_mm - 0.8).abs() < 1e-9);
                assert!((taper_angle_deg - 5.0).abs() < 1e-9);
            }
            ref other => panic!("expected TaperedBallEndmill for ball+TA, got {other:?}"),
        }

        // 4. Imperial `"chamfer mill"` with `"tip-diameter"` alias and `"SIG": 0` + `"TA": 30` -> 60°
        match by_name("Imperial Chamfer").geometry {
            CutterGeometry::ChamferMill {
                diameter_mm,
                tip_diameter_mm,
                included_angle_deg,
                ..
            } => {
                assert!((diameter_mm - 0.25 * MM_PER_INCH).abs() < 1e-6);
                assert!((tip_diameter_mm - 0.01 * MM_PER_INCH).abs() < 1e-6);
                assert!((included_angle_deg - 60.0).abs() < 1e-9);
            }
            ref other => panic!("expected ChamferMill for imperial chamfer, got {other:?}"),
        }

        // 5. Flat-tip `"tapered mill"` (`RE = 0`) -> `ChamferMill` with 15° included angle and 1.0 mm tip
        match by_name("Flat-Tip Tapered").geometry {
            CutterGeometry::ChamferMill {
                diameter_mm,
                tip_diameter_mm,
                included_angle_deg,
                ..
            } => {
                assert!((tip_diameter_mm - 1.0).abs() < 1e-9);
                assert!((included_angle_deg - 15.0).abs() < 1e-9);
                assert!(diameter_mm > 4.0 && diameter_mm <= 6.0);
            }
            ref other => panic!("expected ChamferMill for flat-tip tapered mill, got {other:?}"),
        }
    }
}
