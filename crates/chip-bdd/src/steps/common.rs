//! Shared builders, geometry encoders, archive helpers, and driver/toolpath utilities
//! reused across ChipCutter BDD step modules.

use std::sync::Arc;

use chip_cad::CadDocument;
use chip_cam::{
    GeneratedToolpath, GeometrySelectionItem, MotionRole, Operation, SegmentMotion3D, Setup,
    ToolpathSegment3D,
};
use chip_math::{Aabb2, ArcPolyline2D, ArcSegment2D, DVec2, DVec3, DisplayUnit, ParamLength};
use chip_project::{ModelEntry, ProjectDocument, ToolpathCache, compute_sha256_hex};
use chip_sim::{SimEngineKind, SimResolution, SimVerificationConfig};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId, default_starter_tool_library,
};
use monstertruck_io::step::save::{CompleteStepDisplay, StepHeaderDescriptor, StepModels};
use monstertruck_modeling::Solid;

use crate::{
    driver::{
        DriverGenerateOutcome, DriverGenerateRequest, DriverSimResult, DriverSimSetupRequest,
    },
    registry::StepError,
    world::BddWorld,
};

// ── 1. Tool Builders & Starter Library Lookups ───────────────────────────────────────────────────

#[derive(Debug, Clone, Copy)]
enum ToolBuilderKind {
    FlatEndmill,
    BallEndmill,
    TwistDrill {
        point_angle_deg: f64,
    },
    ChamferMill {
        included_angle_deg: f64,
        tip_diameter_mm: f64,
    },
}

/// Ergonomic builder for constructing test [`Tool`] instances with exact geometry overrides.
#[derive(Debug, Clone)]
pub struct ToolBuilder {
    id: String,
    tool_number: u32,
    diameter_mm: f64,
    kind: ToolBuilderKind,
    name: Option<String>,
    flutes: Option<u32>,
    flute_length_mm: Option<f64>,
    overall_length_mm: Option<f64>,
    stickout_length_mm: Option<f64>,
    shank_diameter_mm: Option<f64>,
    default_coolant: Option<CoolantMode>,
}

impl ToolBuilder {
    fn new(id: &str, tool_number: u32, diameter_mm: f64, kind: ToolBuilderKind) -> Self {
        Self {
            id: id.to_string(),
            tool_number,
            diameter_mm,
            kind,
            name: None,
            flutes: None,
            flute_length_mm: None,
            overall_length_mm: None,
            stickout_length_mm: None,
            shank_diameter_mm: None,
            default_coolant: None,
        }
    }

    /// Overrides the display name of the tool.
    #[must_use]
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Overrides the flute count.
    #[must_use]
    pub fn flutes(mut self, flutes: u32) -> Self {
        self.flutes = Some(flutes);
        self
    }

    /// Overrides the cutting flute length in millimeters.
    #[must_use]
    pub fn flute_length(mut self, flute_length_mm: f64) -> Self {
        self.flute_length_mm = Some(flute_length_mm);
        self
    }

    /// Overrides the overall tool length (OAL) in millimeters.
    #[must_use]
    pub fn overall_length(mut self, overall_length_mm: f64) -> Self {
        self.overall_length_mm = Some(overall_length_mm);
        self
    }

    /// Overrides the stickout length from the collet/holder face in millimeters.
    #[must_use]
    pub fn stickout(mut self, stickout_length_mm: f64) -> Self {
        self.stickout_length_mm = Some(stickout_length_mm);
        self
    }

    /// Overrides the shank diameter in millimeters (defaults to cutting diameter).
    #[must_use]
    pub fn shank_diameter(mut self, shank_diameter_mm: f64) -> Self {
        self.shank_diameter_mm = Some(shank_diameter_mm);
        self
    }

    /// Overrides the flat tip diameter for [`CutterGeometry::ChamferMill`] cutters.
    #[must_use]
    pub fn tip_diameter(mut self, tip_diameter_mm: f64) -> Self {
        if let ToolBuilderKind::ChamferMill {
            tip_diameter_mm: ref mut tip,
            ..
        } = self.kind
        {
            *tip = tip_diameter_mm;
        }
        self
    }

    /// Overrides the drill point angle in degrees for [`CutterGeometry::TwistDrill`] cutters.
    #[must_use]
    pub fn point_angle(mut self, point_angle_deg: f64) -> Self {
        if let ToolBuilderKind::TwistDrill {
            point_angle_deg: ref mut angle,
        } = self.kind
        {
            *angle = point_angle_deg;
        }
        self
    }

    /// Overrides the default [`CoolantMode`].
    #[must_use]
    pub fn coolant(mut self, coolant: CoolantMode) -> Self {
        self.default_coolant = Some(coolant);
        self
    }

    /// Finalizes and returns the configured [`Tool`].
    #[must_use]
    pub fn build(self) -> Tool {
        let d = self.diameter_mm;
        let shank_diameter_mm = self.shank_diameter_mm.unwrap_or(d);
        let default_coolant = self.default_coolant.unwrap_or(CoolantMode::AirBlast);

        let (name, stickout_length_mm, geometry, default_preset) = match self.kind {
            ToolBuilderKind::FlatEndmill => {
                let flutes = self.flutes.unwrap_or(3);
                let flute_length_mm = self.flute_length_mm.unwrap_or(24.0);
                let stickout = self
                    .stickout_length_mm
                    .unwrap_or_else(|| (flute_length_mm + 8.0).max(24.0));
                let overall_length_mm = self
                    .overall_length_mm
                    .unwrap_or_else(|| (stickout + 25.0).max(flute_length_mm + 32.0).max(55.0));
                let name = self
                    .name
                    .unwrap_or_else(|| format!("{d:.2}mm Flat Endmill"));
                let geom = CutterGeometry::FlatEndmill {
                    diameter_mm: d,
                    flute_length_mm,
                    overall_length_mm,
                    shank_diameter_mm,
                    flutes,
                };
                let preset = (d > 0.0 && flutes > 0).then(|| {
                    CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
                        id: "al_flat",
                        name: "Aluminum 6061",
                        material: "Aluminum 6061",
                        diameter_mm: d,
                        flutes,
                        surface_speed_m_min: 180.0,
                        chipload_mm_tooth: 0.025,
                        default_stepdown_mm: 3.0,
                        default_stepover_mm: (d * 0.4).max(0.5),
                        coolant_override: Some(default_coolant),
                    })
                });
                (name, stickout, geom, preset)
            }
            ToolBuilderKind::BallEndmill => {
                let flutes = self.flutes.unwrap_or(2);
                let flute_length_mm = self.flute_length_mm.unwrap_or(22.0);
                let stickout = self
                    .stickout_length_mm
                    .unwrap_or_else(|| (flute_length_mm + 8.0).max(24.0));
                let overall_length_mm = self
                    .overall_length_mm
                    .unwrap_or_else(|| (stickout + 25.0).max(flute_length_mm + 32.0).max(55.0));
                let name = self
                    .name
                    .unwrap_or_else(|| format!("{d:.2}mm Ball-Nose Endmill"));
                let geom = CutterGeometry::BallEndmill {
                    diameter_mm: d,
                    flute_length_mm,
                    overall_length_mm,
                    shank_diameter_mm,
                    flutes,
                };
                let preset = (d > 0.0 && flutes > 0).then(|| {
                    CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
                        id: "al_ball",
                        name: "Aluminum 6061 Finishing",
                        material: "Aluminum 6061",
                        diameter_mm: d,
                        flutes,
                        surface_speed_m_min: 200.0,
                        chipload_mm_tooth: 0.03,
                        default_stepdown_mm: (0.35 * d).max(0.5),
                        default_stepover_mm: (0.25 * d).max(0.25),
                        coolant_override: Some(default_coolant),
                    })
                });
                (name, stickout, geom, preset)
            }
            ToolBuilderKind::TwistDrill { point_angle_deg } => {
                let flutes = self.flutes.unwrap_or(2);
                let flute_length_mm = self.flute_length_mm.unwrap_or(30.0);
                let stickout = self.stickout_length_mm.unwrap_or(flute_length_mm + 8.0);
                let overall_length_mm = self
                    .overall_length_mm
                    .unwrap_or_else(|| (stickout + 25.0).max(flute_length_mm + 26.0).max(58.0));
                let name = self
                    .name
                    .unwrap_or_else(|| format!("{d:.2}mm {point_angle_deg:.0}° Twist Drill"));
                let geom = CutterGeometry::TwistDrill {
                    diameter_mm: d,
                    point_angle_deg,
                    flute_length_mm,
                    overall_length_mm,
                    shank_diameter_mm,
                    flutes,
                };
                let preset = (d > 0.0 && flutes > 0).then(|| {
                    CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
                        id: "al_drill",
                        name: "Aluminum 6061 Drill",
                        material: "Aluminum 6061",
                        diameter_mm: d,
                        flutes,
                        surface_speed_m_min: 90.0,
                        chipload_mm_tooth: 0.04,
                        default_stepdown_mm: (d * 0.8).max(1.0),
                        default_stepover_mm: d,
                        coolant_override: Some(default_coolant),
                    })
                });
                (name, stickout, geom, preset)
            }
            ToolBuilderKind::ChamferMill {
                included_angle_deg,
                tip_diameter_mm,
            } => {
                let flutes = self.flutes.unwrap_or(2);
                let flute_length_mm = self
                    .flute_length_mm
                    .unwrap_or_else(|| (0.5 * d + 2.0).max(16.0));
                let stickout = self
                    .stickout_length_mm
                    .unwrap_or_else(|| (flute_length_mm + 12.0).max(30.0));
                let overall_length_mm = self
                    .overall_length_mm
                    .unwrap_or_else(|| (stickout + 20.0).max(55.0));
                let name = self
                    .name
                    .unwrap_or_else(|| format!("{d:.1}mm {included_angle_deg:.0}° Chamfer/V-Bit"));
                let geom = CutterGeometry::ChamferMill {
                    diameter_mm: d,
                    tip_diameter_mm,
                    included_angle_deg,
                    flute_length_mm,
                    overall_length_mm,
                    shank_diameter_mm,
                    flutes,
                };
                let preset = (d > 0.0 && flutes > 0).then(|| {
                    CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
                        id: "al_chamfer",
                        name: "Chamfer / V-Carve",
                        material: "Aluminum 6061",
                        diameter_mm: d,
                        flutes,
                        surface_speed_m_min: 200.0,
                        chipload_mm_tooth: 0.025,
                        default_stepdown_mm: 2.0,
                        default_stepover_mm: 0.5,
                        coolant_override: Some(default_coolant),
                    })
                });
                (name, stickout, geom, preset)
            }
        };

        let presets = default_preset.into_iter().collect();

        Tool {
            id: ToolId(self.id),
            tool_number: self.tool_number,
            length_offset_number: self.tool_number,
            diameter_offset_number: self.tool_number,
            name,
            vendor: None,
            product_id: None,
            native_unit: DisplayUnit::Millimeter,
            spindle_direction: SpindleDirection::Cw,
            default_coolant,
            stickout_length_mm,
            geometry,
            presets,
        }
    }
}

/// Starts a [`ToolBuilder`] for a [`CutterGeometry::FlatEndmill`].
#[must_use]
pub fn flat_endmill(id: &str, tool_number: u32, diameter_mm: f64) -> ToolBuilder {
    ToolBuilder::new(id, tool_number, diameter_mm, ToolBuilderKind::FlatEndmill)
}

/// Starts a [`ToolBuilder`] for a [`CutterGeometry::BallEndmill`].
#[must_use]
pub fn ball_endmill(id: &str, tool_number: u32, diameter_mm: f64) -> ToolBuilder {
    ToolBuilder::new(id, tool_number, diameter_mm, ToolBuilderKind::BallEndmill)
}

/// Starts a [`ToolBuilder`] for a [`CutterGeometry::TwistDrill`] (default `118°` point angle).
#[must_use]
pub fn twist_drill(id: &str, tool_number: u32, diameter_mm: f64) -> ToolBuilder {
    ToolBuilder::new(
        id,
        tool_number,
        diameter_mm,
        ToolBuilderKind::TwistDrill {
            point_angle_deg: 118.0,
        },
    )
}

/// Starts a [`ToolBuilder`] for a [`CutterGeometry::ChamferMill`] / V-bit (default `0.2 mm` tip).
#[must_use]
pub fn chamfer_mill(
    id: &str,
    tool_number: u32,
    diameter_mm: f64,
    included_angle_deg: f64,
) -> ToolBuilder {
    ToolBuilder::new(
        id,
        tool_number,
        diameter_mm,
        ToolBuilderKind::ChamferMill {
            included_angle_deg,
            tip_diameter_mm: 0.2,
        },
    )
}

/// Looks up a starter-library flat endmill whose cutting diameter falls in
/// `[min_diameter_mm, max_diameter_mm]`.
pub fn find_starter_flat_endmill(
    min_diameter_mm: f64,
    max_diameter_mm: f64,
) -> Result<Tool, StepError> {
    default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| {
            matches!(
                t.geometry,
                CutterGeometry::FlatEndmill { diameter_mm: d, .. }
                    if d >= min_diameter_mm && d <= max_diameter_mm
            )
        })
        .ok_or_else(|| {
            StepError::Execution(format!(
                "starter library missing flat endmill in [{min_diameter_mm}, {max_diameter_mm}] mm"
            ))
        })
}

/// Looks up a starter-library ball endmill within `±0.5 mm` of `diameter_mm`.
pub fn find_starter_ball_endmill(diameter_mm: f64) -> Result<Tool, StepError> {
    default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| {
            matches!(
                t.geometry,
                CutterGeometry::BallEndmill { diameter_mm: d, .. }
                    if (d - diameter_mm).abs() < 0.5
            )
        })
        .ok_or_else(|| {
            StepError::Execution(format!(
                "starter library missing ball endmill Ø{diameter_mm}"
            ))
        })
}

// ── 2. Binary STL, Box Mesh Encoders & STEP Solid Serializer ─────────────────────────────────────

/// Encodes triangles given in double-precision [`DVec3`] coordinates into binary STL bytes.
#[must_use]
pub fn encode_binary_stl(tris: &[[DVec3; 3]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(84 + tris.len() * 50);
    out.extend_from_slice(&[0u8; 80]);
    out.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for &[a, b, c] in tris {
        let n = (b - a).cross(c - a).normalize_or_zero();
        for v in [n, a, b, c] {
            out.extend_from_slice(&(v.x as f32).to_le_bytes());
            out.extend_from_slice(&(v.y as f32).to_le_bytes());
            out.extend_from_slice(&(v.z as f32).to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out
}

/// Encodes triangles given in single-precision `[f32; 3]` coordinates into binary STL bytes.
#[must_use]
pub fn encode_binary_stl_f32(tris: &[[[f32; 3]; 3]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(84 + tris.len() * 50);
    out.extend_from_slice(&[0u8; 80]);
    out.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for &[a, b, c] in tris {
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let nx = ab[1] * ac[2] - ab[2] * ac[1];
        let ny = ab[2] * ac[0] - ab[0] * ac[2];
        let nz = ab[0] * ac[1] - ab[1] * ac[0];
        let len = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-12);
        for v in [nx / len, ny / len, nz / len] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for pt in [a, b, c] {
            for v in pt {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out
}

/// Appends 12 outward-wound triangles for the axis-aligned box `[x0..x1] × [y0..y1] × [z0..z1]`.
pub fn push_box_tris(
    tris: &mut Vec<[DVec3; 3]>,
    x0: f64,
    y0: f64,
    z0: f64,
    x1: f64,
    y1: f64,
    z1: f64,
) {
    let v = [
        DVec3::new(x0, y0, z0),
        DVec3::new(x1, y0, z0),
        DVec3::new(x1, y1, z0),
        DVec3::new(x0, y1, z0),
        DVec3::new(x0, y0, z1),
        DVec3::new(x1, y0, z1),
        DVec3::new(x1, y1, z1),
        DVec3::new(x0, y1, z1),
    ];
    let quads = [
        [0, 3, 2, 1], // -Z
        [4, 5, 6, 7], // +Z
        [0, 1, 5, 4], // -Y
        [2, 3, 7, 6], // +Y
        [0, 4, 7, 3], // -X
        [1, 2, 6, 5], // +X
    ];
    tris.reserve(12);
    for [a, b, c, d] in quads {
        tris.push([v[a], v[b], v[c]]);
        tris.push([v[a], v[c], v[d]]);
    }
}

/// Builds watertight binary STL bytes for the axis-aligned box `[x0..x1] × [y0..y1] × [z0..z1]`.
#[must_use]
pub fn box_stl_bytes(x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> Vec<u8> {
    let mut tris = Vec::with_capacity(12);
    push_box_tris(&mut tris, x0, y0, z0, x1, y1, z1);
    encode_binary_stl(&tris)
}

/// Serializes a `monstertruck_modeling::Solid` to STEP AP203/AP214 ASCII text.
pub fn serialize_solid_step(solid: Solid, filename: &str) -> Result<String, StepError> {
    let compressed = solid.compress();
    let models = StepModels::from_iter([&compressed]);
    let header = StepHeaderDescriptor {
        file_name: filename.to_string(),
        ..Default::default()
    };
    Ok(CompleteStepDisplay::new(models, header).to_string())
}

/// Serializes a `monstertruck_modeling::Solid` to STEP UTF-8 bytes.
pub fn serialize_solid_step_bytes(solid: Solid, filename: &str) -> Result<Vec<u8>, StepError> {
    serialize_solid_step(solid, filename).map(String::into_bytes)
}

// ── 3. 2D Polylines & Rectangular Sketches ───────────────────────────────────────────────────────

/// Builds a closed polygonal [`ArcPolyline2D`] connecting `verts` in order and closing back to `verts[0]`.
#[must_use]
pub fn closed_polygon_polyline(verts: &[DVec2]) -> ArcPolyline2D {
    let n = verts.len();
    if n < 2 {
        return ArcPolyline2D {
            segments: Vec::new(),
            closed: true,
        };
    }
    let mut segs = Vec::with_capacity(n);
    for i in 0..n {
        segs.push(ArcSegment2D::Line {
            start: verts[i],
            end: verts[(i + 1) % n],
        });
    }
    ArcPolyline2D {
        segments: segs,
        closed: true,
    }
}

/// Builds an open [`ArcPolyline2D`] connecting consecutive vertices in `verts`.
#[must_use]
pub fn open_polyline(verts: &[DVec2]) -> ArcPolyline2D {
    let mut segs = Vec::with_capacity(verts.len().saturating_sub(1));
    for pair in verts.windows(2) {
        segs.push(ArcSegment2D::Line {
            start: pair[0],
            end: pair[1],
        });
    }
    ArcPolyline2D {
        segments: segs,
        closed: false,
    }
}

/// Builds a closed counter-clockwise rectangular [`ArcPolyline2D`] for `[x0..x1] × [y0..y1]`.
#[must_use]
pub fn rect_ccw_polyline(x0: f64, y0: f64, x1: f64, y1: f64) -> ArcPolyline2D {
    closed_polygon_polyline(&[
        DVec2::new(x0, y0),
        DVec2::new(x1, y0),
        DVec2::new(x1, y1),
        DVec2::new(x0, y1),
    ])
}

/// Builds a closed counter-clockwise rectangular [`ArcPolyline2D`] centered at `(cx, cy)`
/// with dimensions `width × height`.
#[must_use]
pub fn rect_ccw_centered(cx: f64, cy: f64, width: f64, height: f64) -> ArcPolyline2D {
    let hx = 0.5 * width;
    let hy = 0.5 * height;
    rect_ccw_polyline(cx - hx, cy - hy, cx + hx, cy + hy)
}

/// Builds a [`SketchLayer`] containing a single front-left anchored rectangle entity (`id = "rect_1"`)
/// spanning `[x_min .. x_min + width] × [y_min .. y_min + height]` with regions rebuilt.
#[must_use]
pub fn make_rect_sketch(
    id: &str,
    name: &str,
    setup_id: &str,
    x_min: f64,
    y_min: f64,
    width: f64,
    height: f64,
) -> SketchLayer {
    let mut sk = SketchLayer::new(id, name, setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "rect_1".to_string(),
        name: name.to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::FrontLeft,
            x: ParamLength::from_mm(x_min),
            y: ParamLength::from_mm(y_min),
            width: ParamLength::from_mm(width),
            height: ParamLength::from_mm(height),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    sk
}

/// Builds a [`SketchLayer`] containing a single center-anchored rectangle entity (`id = "rect_1"`)
/// centered at `(cx, cy)` with dimensions `width × height` and regions rebuilt.
#[must_use]
pub fn make_centered_rect_sketch(
    id: &str,
    name: &str,
    setup_id: &str,
    cx: f64,
    cy: f64,
    width: f64,
    height: f64,
) -> SketchLayer {
    let mut sk = SketchLayer::new(id, name, setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "rect_1".to_string(),
        name: name.to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(cx),
            y: ParamLength::from_mm(cy),
            width: ParamLength::from_mm(width),
            height: ParamLength::from_mm(height),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    sk
}

// ── 4. Stored ZIP & IEEE CRC-32 ──────────────────────────────────────────────────────────────────

/// Computes standard IEEE 802.3 CRC-32 (polynomial `0xEDB8_8320`, reflected).
#[must_use]
pub fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Builds a minimal valid uncompressed (Store, method 0) ZIP archive in memory from
/// `(entry_name, bytes)` pairs with zero extra crate dependencies.
#[must_use]
pub fn build_stored_zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central_dir = Vec::new();

    for &(name, data) in entries {
        let local_offset = out.len() as u32;
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len() as u16;
        let crc = crc32_ieee(data);
        let size = data.len() as u32;

        // Local file header (30 bytes + filename + data)
        out.extend_from_slice(&0x0403_4B50_u32.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0_u16.to_le_bytes()); // flags
        out.extend_from_slice(&0_u16.to_le_bytes()); // method = STORED
        out.extend_from_slice(&0_u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0_u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        // Central directory header (46 bytes + filename)
        central_dir.extend_from_slice(&0x0201_4B50_u32.to_le_bytes());
        central_dir.extend_from_slice(&20_u16.to_le_bytes()); // version made by
        central_dir.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // flags
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // method = STORED
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // mod time
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // mod date
        central_dir.extend_from_slice(&crc.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&name_len.to_le_bytes());
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // extra len
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // comment len
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // disk start
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // internal attrs
        central_dir.extend_from_slice(&0_u32.to_le_bytes()); // external attrs
        central_dir.extend_from_slice(&local_offset.to_le_bytes());
        central_dir.extend_from_slice(name_bytes);
    }

    let cd_offset = out.len() as u32;
    let cd_size = central_dir.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central_dir);

    // End of central directory record (22 bytes)
    out.extend_from_slice(&0x0605_4B50_u32.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0_u16.to_le_bytes()); // start disk
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // comment len
    out
}

// ── 5. World, Driver & Toolpath Inspection Helpers ───────────────────────────────────────────────

/// Retrieves the cached [`GeneratedToolpath`] for `(setup_idx, op_idx)` on `world`.
pub fn cached_toolpath(
    world: &BddWorld,
    setup_idx: usize,
    op_idx: usize,
    label: &str,
) -> Result<Arc<GeneratedToolpath>, StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    world
        .toolpath_cache
        .get_for_operation(project, setup_idx, op_idx, world.cad_revision)
        .map(|(_, tp)| tp)
        .ok_or_else(|| StepError::MissingState(format!("cached toolpath '{label}'")))
}

/// Retrieves the cached [`GeneratedToolpath`] for `op_idx` on `world.active_setup_idx`.
pub fn active_op_toolpath(
    world: &BddWorld,
    op_idx: usize,
) -> Result<Arc<GeneratedToolpath>, StepError> {
    cached_toolpath(
        world,
        world.active_setup_idx,
        op_idx,
        &format!("op {op_idx}"),
    )
}

/// Runs [`crate::driver::BddDriver::generate_project`] against `world`'s active project,
/// CAD document, primary model bytes, and toolpath cache, marking the driver exercised.
pub fn generate_project_for_world(
    world: &mut BddWorld,
    setup_filter: Option<&str>,
    op_filter: Option<&str>,
) -> Result<DriverGenerateOutcome, StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_ref = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let outcome = world.driver.generate_project(DriverGenerateRequest {
        project,
        cad_doc,
        cad_revision: world.cad_revision,
        cache: &mut world.toolpath_cache,
        model_bytes: model_ref,
        setup_filter,
        op_filter,
    })?;
    world.mark_driver_exercised();
    Ok(outcome)
}

/// Runs [`crate::driver::BddDriver::generate_project`] against a caller-owned project/cache
/// using `world.driver`, marking the driver exercised.
pub fn generate_for_project(
    world: &mut BddWorld,
    project: &mut ProjectDocument,
    cad_doc: &CadDocument,
    cad_revision: u64,
    cache: &mut ToolpathCache,
    model_bytes: Option<(&str, &[u8])>,
) -> Result<DriverGenerateOutcome, StepError> {
    let outcome = world.driver.generate_project(DriverGenerateRequest {
        project,
        cad_doc,
        cad_revision,
        cache,
        model_bytes,
        setup_filter: None,
        op_filter: None,
    })?;
    world.mark_driver_exercised();
    Ok(outcome)
}

/// Runs [`crate::driver::BddDriver::simulate_setup`] against `world`'s active project, CAD doc,
/// primary model bytes, and toolpath cache, allowing the caller to customize optional request
/// flags (`initial_stock_from_part`, `probe_rays`, `rotary_u_zones`, etc.).
pub fn simulate_setup_for_world_with<F>(
    world: &mut BddWorld,
    setup_idx: usize,
    resolution: SimResolution,
    engine: SimEngineKind,
    verify_config: SimVerificationConfig,
    configure: F,
) -> Result<DriverSimResult, StepError>
where
    F: FnOnce(&mut DriverSimSetupRequest<'_>),
{
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_ref = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let mut req = DriverSimSetupRequest::new(
        project,
        setup_idx,
        cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
        resolution,
        engine,
        verify_config,
    );
    configure(&mut req);
    let sim = world.driver.simulate_setup(req)?;
    world.mark_driver_exercised();
    Ok(sim)
}

/// Runs [`crate::driver::BddDriver::simulate_setup`] against `world` with default optional flags.
pub fn simulate_setup_for_world(
    world: &mut BddWorld,
    setup_idx: usize,
    resolution: SimResolution,
    engine: SimEngineKind,
    verify_config: SimVerificationConfig,
) -> Result<DriverSimResult, StepError> {
    simulate_setup_for_world_with(world, setup_idx, resolution, engine, verify_config, |_| {})
}

/// Builds a [`ProjectDocument`] bound to `model_file`/`bytes` with a single `setup`, and
/// registers the model bytes on `world.primary_model_bytes`.
#[must_use]
pub fn project_with_model(
    world: &mut BddWorld,
    name: &str,
    model_file: &str,
    bytes: &[u8],
    setup: Setup,
) -> ProjectDocument {
    let mut project = ProjectDocument::new(name);
    let sha = compute_sha256_hex(bytes);
    project
        .models
        .push(ModelEntry::new("model_1", model_file, &sha));
    world.set_primary_model_bytes(model_file, bytes.to_vec());
    project.setups = vec![setup];
    project
}

/// Builds a standalone single-setup [`ProjectDocument`] with optional model entry, sketches,
/// embedded tools, and operations.
#[must_use]
pub fn make_single_setup_project(
    name: &str,
    model_file: Option<(&str, &[u8])>,
    setup: Setup,
    sketches: Vec<SketchLayer>,
    tools: Vec<Tool>,
    ops: Vec<Operation>,
) -> ProjectDocument {
    let mut project = ProjectDocument::new(name);
    if let Some((fname, bytes)) = model_file {
        let sha = compute_sha256_hex(bytes);
        project.models.push(ModelEntry::new("model_1", fname, &sha));
    }
    for t in &tools {
        project.ensure_tool_embedded(t);
    }
    let mut s = setup;
    s.operations = ops;
    project.setups = vec![s];
    project.sketches = sketches;
    project
}

/// Returns the [`MotionRole`] of a toolpath segment, or `None` for rapid moves.
#[must_use]
pub fn seg_role(seg: &ToolpathSegment3D) -> Option<MotionRole> {
    match seg.motion {
        SegmentMotion3D::Rapid => None,
        SegmentMotion3D::Linear { role, .. } | SegmentMotion3D::Arc { role, .. } => Some(role),
    }
}

/// Returns `true` when `seg` is a cutting or finish-cutting move (`Cut | FinishCut`).
#[must_use]
pub fn is_cut_or_finish_motion(seg: &ToolpathSegment3D) -> bool {
    matches!(seg_role(seg), Some(MotionRole::Cut | MotionRole::FinishCut))
}

/// Computes the 2D XY bounding box and minimum Z across all cutting/finishing segments
/// (`Cut | FinishCut`) of `tp`, sampling start, midpoint, and end of each segment.
#[must_use]
pub fn cutting_xy_aabb(tp: &GeneratedToolpath) -> Option<(Aabb2, f64)> {
    let mut aabb = Aabb2::EMPTY;
    let mut min_z = f64::INFINITY;
    let mut any = false;
    for seg in &tp.segments_wcs {
        if !is_cut_or_finish_motion(seg) {
            continue;
        }
        any = true;
        for pt in [seg.start_wcs, seg.sample_point(0.5), seg.end_wcs] {
            aabb.extend_point(DVec2::new(pt.x, pt.y));
            min_z = min_z.min(pt.z);
        }
    }
    any.then_some((aabb, min_z))
}

/// Computes total cutting path length (`Cut | FinishCut`) in millimeters of `tp`.
#[must_use]
pub fn cutting_path_length_mm(tp: &GeneratedToolpath) -> f64 {
    tp.segments_wcs
        .iter()
        .filter(|seg| is_cut_or_finish_motion(seg))
        .map(|seg| seg.length_mm())
        .sum()
}

/// Returns the maximum absolute X or Y coordinate reached by any non-rapid segment in `tp`.
#[must_use]
pub fn max_non_rapid_xy(tp: &GeneratedToolpath) -> f64 {
    tp.segments_wcs
        .iter()
        .filter(|s| !matches!(s.motion, SegmentMotion3D::Rapid))
        .map(|s| {
            s.start_wcs
                .x
                .abs()
                .max(s.start_wcs.y.abs())
                .max(s.end_wcs.x.abs())
                .max(s.end_wcs.y.abs())
        })
        .fold(0.0_f64, f64::max)
}

/// Shorthand for a `GeometrySelectionItem::SketchLayerAll` referencing `sketch_id`.
#[must_use]
pub fn sketch_layer_all(sketch_id: &str) -> GeometrySelectionItem {
    GeometrySelectionItem::SketchLayerAll {
        sketch_id: sketch_id.to_string(),
        sub_layer: None,
        reverse: false,
        side_flip: false,
    }
}

/// Runs [`crate::driver::BddDriver::simulate_setup`] on a caller-owned single-setup project
/// at `cad_revision = 1` with standard resolution and default verification config, marking
/// the driver exercised.
pub fn simulate_project_setup(
    world: &mut BddWorld,
    project: &ProjectDocument,
    cad_doc: &CadDocument,
    cache: &ToolpathCache,
    model_bytes: Option<(&str, &[u8])>,
    engine: SimEngineKind,
) -> Result<DriverSimResult, StepError> {
    let sim = world.driver.simulate_setup(DriverSimSetupRequest::new(
        project,
        0,
        cad_doc,
        1,
        cache,
        model_bytes,
        SimResolution::Standard,
        engine,
        SimVerificationConfig::default(),
    ))?;
    world.mark_driver_exercised();
    Ok(sim)
}

// ── Unit Tests ───────────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use chip_cad::{MeshImportOptions, load_mesh_cad_document};

    use super::*;

    #[test]
    fn crc32_ieee_matches_standard_test_vectors() {
        assert_eq!(crc32_ieee(b""), 0x0000_0000);
        assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn build_stored_zip_bytes_emits_valid_headers_and_payloads() {
        let payload_a = b"hello chipcutter";
        let payload_b = b"{\"ok\":true}";
        let zip = build_stored_zip_bytes(&[("a.txt", payload_a), ("sub/b.json", payload_b)]);

        // Local file header signature at byte 0
        assert_eq!(&zip[0..4], &0x0403_4B50_u32.to_le_bytes());
        // CRC32 of entry A stored at offset 14..18
        assert_eq!(&zip[14..18], &crc32_ieee(payload_a).to_le_bytes());
        // EOCD record is the last 22 bytes (zero-length archive comment)
        let eocd = &zip[zip.len() - 22..];
        assert_eq!(&eocd[0..4], &0x0605_4B50_u32.to_le_bytes());
        assert_eq!(u16::from_le_bytes([eocd[8], eocd[9]]), 2);
        assert_eq!(u16::from_le_bytes([eocd[10], eocd[11]]), 2);

        let cd_offset = u32::from_le_bytes([eocd[16], eocd[17], eocd[18], eocd[19]]) as usize;
        assert_eq!(
            &zip[cd_offset..cd_offset + 4],
            &0x0201_4B50_u32.to_le_bytes()
        );
    }

    #[test]
    fn box_stl_bytes_produces_watertight_12_triangle_box_matching_aabb() {
        let stl = box_stl_bytes(-10.0, -5.0, 0.0, 30.0, 15.0, 12.0);
        assert_eq!(stl.len(), 84 + 12 * 50);
        let tri_count = u32::from_le_bytes([stl[80], stl[81], stl[82], stl[83]]);
        assert_eq!(tri_count, 12);

        let doc = load_mesh_cad_document("unit_box.stl", &stl, &MeshImportOptions::default());
        assert!(doc.is_ok(), "box_stl_bytes must parse as a valid mesh STL");
        if let Ok(doc) = doc {
            assert!((doc.aabb_mm.min.x - (-10.0)).abs() < 1e-4);
            assert!((doc.aabb_mm.min.y - (-5.0)).abs() < 1e-4);
            assert!((doc.aabb_mm.min.z - 0.0).abs() < 1e-4);
            assert!((doc.aabb_mm.max.x - 30.0).abs() < 1e-4);
            assert!((doc.aabb_mm.max.y - 15.0).abs() < 1e-4);
            assert!((doc.aabb_mm.max.z - 12.0).abs() < 1e-4);
        }
    }

    #[test]
    fn rect_ccw_polyline_and_centered_variant_have_ccw_winding_and_exact_corners() {
        let poly = rect_ccw_polyline(-4.0, 2.0, 6.0, 10.0);
        assert!(poly.closed);
        assert_eq!(poly.segments.len(), 4);

        let mut signed_area2 = 0.0;
        let expected_starts = [
            DVec2::new(-4.0, 2.0),
            DVec2::new(6.0, 2.0),
            DVec2::new(6.0, 10.0),
            DVec2::new(-4.0, 10.0),
        ];
        for (i, seg) in poly.segments.iter().enumerate() {
            match *seg {
                ArcSegment2D::Line { start, end } => {
                    assert!((start - expected_starts[i]).length() < 1e-12);
                    assert!((end - expected_starts[(i + 1) % 4]).length() < 1e-12);
                    signed_area2 += start.x * end.y - end.x * start.y;
                }
                ArcSegment2D::Arc { .. } => panic!("expected straight line segment"),
            }
        }
        // CCW area of 10 x 8 rectangle = 80 => 2 * area = +160
        assert!((signed_area2 - 160.0).abs() < 1e-9);

        let centered = rect_ccw_centered(1.0, 6.0, 10.0, 8.0);
        assert_eq!(centered.segments.len(), 4);
        assert!(centered.closed);
        for (i, seg) in centered.segments.iter().enumerate() {
            match *seg {
                ArcSegment2D::Line { start, end } => {
                    assert!((start - expected_starts[i]).length() < 1e-12);
                    assert!((end - expected_starts[(i + 1) % 4]).length() < 1e-12);
                }
                ArcSegment2D::Arc { .. } => panic!("expected straight line segment"),
            }
        }
    }

    #[test]
    fn tool_builders_and_starter_lookups_produce_valid_cutters() {
        let tools = [
            flat_endmill("t1", 1, 6.0)
                .flute_length(18.0)
                .shank_diameter(8.0)
                .stickout(26.0)
                .build(),
            ball_endmill("t2", 2, 6.0).flute_length(20.0).build(),
            twist_drill("t3", 3, 5.0)
                .point_angle(135.0)
                .coolant(CoolantMode::Flood)
                .build(),
            chamfer_mill("t4", 4, 10.0, 90.0)
                .tip_diameter(0.1)
                .flutes(4)
                .build(),
        ];
        for tool in &tools {
            assert!(
                tool.validate().is_ok(),
                "tool '{}' failed validation: {:?}",
                tool.id.0,
                tool.validate()
            );
        }
        assert!(find_starter_flat_endmill(5.5, 6.5).is_ok());
        assert!(find_starter_ball_endmill(6.0).is_ok());
    }
}
