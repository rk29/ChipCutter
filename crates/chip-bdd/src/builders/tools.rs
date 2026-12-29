//! Shared cutter builders and project/starter tool library lookups reused across
//! `driver/` and `steps/`.

use chip_math::DisplayUnit;
use chip_project::ProjectDocument;
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId, default_starter_tool_library,
};

use crate::registry::StepError;

// ── 1. Fluent ToolBuilder ────────────────────────────────────────────────────────────────────────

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
    vendor: Option<String>,
    flutes: Option<u32>,
    flute_length_mm: Option<f64>,
    overall_length_mm: Option<f64>,
    stickout_length_mm: Option<f64>,
    shank_diameter_mm: Option<f64>,
    default_coolant: Option<CoolantMode>,
    include_default_preset: bool,
    extra_presets: Vec<CuttingPreset>,
}

impl ToolBuilder {
    fn new(id: &str, tool_number: u32, diameter_mm: f64, kind: ToolBuilderKind) -> Self {
        Self {
            id: id.to_string(),
            tool_number,
            diameter_mm,
            kind,
            name: None,
            vendor: None,
            flutes: None,
            flute_length_mm: None,
            overall_length_mm: None,
            stickout_length_mm: None,
            shank_diameter_mm: None,
            default_coolant: None,
            include_default_preset: true,
            extra_presets: Vec::new(),
        }
    }

    /// Overrides the display name of the tool.
    #[must_use]
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Sets the optional vendor metadata on the tool.
    #[must_use]
    pub fn vendor(mut self, vendor: impl Into<String>) -> Self {
        self.vendor = Some(vendor.into());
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

    /// Omits the auto-synthesized default cutting preset so the tool starts with no presets.
    #[must_use]
    pub fn without_presets(mut self) -> Self {
        self.include_default_preset = false;
        self
    }

    /// Replaces presets with the provided [`CuttingPreset`] (suppressing the auto default).
    #[must_use]
    pub fn with_preset(mut self, preset: CuttingPreset) -> Self {
        self.include_default_preset = false;
        self.extra_presets.push(preset);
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
                let preset = (self.include_default_preset && d > 0.0 && flutes > 0).then(|| {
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
                let preset = (self.include_default_preset && d > 0.0 && flutes > 0).then(|| {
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
                let preset = (self.include_default_preset && d > 0.0 && flutes > 0).then(|| {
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
                let preset = (self.include_default_preset && d > 0.0 && flutes > 0).then(|| {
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

        let mut presets: Vec<CuttingPreset> = default_preset.into_iter().collect();
        presets.extend(self.extra_presets);

        Tool {
            id: ToolId(self.id),
            tool_number: self.tool_number,
            length_offset_number: self.tool_number,
            diameter_offset_number: self.tool_number,
            name,
            vendor: self.vendor,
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

// ── 2. Specialty & Preset-Specific Cutter Constructors ───────────────────────────────────────────

/// Builds a [`CutterGeometry::FaceMill`] multi-insert cutter with an Aluminum 6061 preset.
#[must_use]
pub fn face_mill(id: &str, tool_number: u32, cutting_diameter_mm: f64, flutes: u32) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("{cutting_diameter_mm:.0}mm Face Mill"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: 32.0,
        geometry: CutterGeometry::FaceMill {
            cutting_diameter_mm,
            outside_diameter_mm: cutting_diameter_mm + 2.0,
            corner_radius_mm: 0.4,
            flute_length_mm: 6.0,
            overall_length_mm: 55.0,
            shank_diameter_mm: 12.0,
            flutes,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "bdd_al_face",
            name: "Aluminum 6061 Face Mill",
            material: "Aluminum 6061",
            diameter_mm: cutting_diameter_mm,
            flutes,
            surface_speed_m_min: 220.0,
            chipload_mm_tooth: 0.04,
            default_stepdown_mm: 1.5,
            default_stepover_mm: cutting_diameter_mm * 0.65,
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

/// Builds a [`CutterGeometry::SlotMill`] (T-slot) cutter with an Aluminum 6061 preset.
#[must_use]
pub fn slot_mill(
    id: &str,
    tool_number: u32,
    diameter_mm: f64,
    cutting_thickness_mm: f64,
    neck_diameter_mm: f64,
    neck_length_mm: f64,
) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("{diameter_mm:.2}mm T-Slot Cutter"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: (neck_length_mm + cutting_thickness_mm + 6.0).max(28.0),
        geometry: CutterGeometry::SlotMill {
            diameter_mm,
            cutting_thickness_mm,
            corner_radius_mm: 0.2,
            neck_diameter_mm,
            neck_length_mm,
            shank_diameter_mm: neck_diameter_mm.max(6.0),
            overall_length_mm: 60.0,
            flutes: 4,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "bdd_al_slot",
            name: "Aluminum 6061 T-Slot",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 4,
            surface_speed_m_min: 150.0,
            chipload_mm_tooth: 0.025,
            default_stepdown_mm: cutting_thickness_mm * 0.8,
            default_stepover_mm: 1.0,
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

/// Builds a [`CutterGeometry::DovetailCutter`] with an Aluminum 6061 preset.
#[must_use]
pub fn dovetail_cutter(
    id: &str,
    tool_number: u32,
    diameter_mm: f64,
    side_angle_deg: f64,
    cutting_height_mm: f64,
    neck_diameter_mm: f64,
    neck_length_mm: f64,
) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("{diameter_mm:.2}mm {side_angle_deg:.0}deg Dovetail Cutter"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: (neck_length_mm + cutting_height_mm + 6.0).max(28.0),
        geometry: CutterGeometry::DovetailCutter {
            diameter_mm,
            side_angle_deg,
            cutting_height_mm,
            corner_radius_mm: 0.2,
            neck_diameter_mm,
            neck_length_mm,
            shank_diameter_mm: neck_diameter_mm.max(6.0),
            overall_length_mm: 60.0,
            flutes: 4,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "bdd_al_dove",
            name: "Aluminum 6061 Dovetail",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 4,
            surface_speed_m_min: 140.0,
            chipload_mm_tooth: 0.025,
            default_stepdown_mm: cutting_height_mm,
            default_stepover_mm: 0.8,
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

/// Builds a relieved-neck [`CutterGeometry::LollipopEndmill`] for deep-pocket reach or undercut
/// testing.
#[must_use]
pub fn lollipop_endmill(
    id: &str,
    tool_number: u32,
    diameter_mm: f64,
    neck_diameter_mm: f64,
    flute_length_mm: f64,
    neck_length_mm: f64,
    stickout_length_mm: f64,
) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: "Relieved Neck Cutter".to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Disabled,
        stickout_length_mm,
        geometry: CutterGeometry::LollipopEndmill {
            diameter_mm,
            neck_diameter_mm,
            neck_length_mm,
            flute_length_mm,
            overall_length_mm: stickout_length_mm + 20.0,
            shank_diameter_mm: diameter_mm,
            flutes: 3,
        },
        presets: Vec::new(),
    }
}

/// Builds a [`CutterGeometry::ThreadMill`] with an Aluminum 6061 cutting preset.
#[must_use]
pub fn thread_mill(
    id: &str,
    tool_number: u32,
    diameter_mm: f64,
    pitch_mm: f64,
    teeth_count: u32,
) -> Tool {
    let flute_len = (pitch_mm * f64::from(teeth_count.max(1))).max(0.8);
    let neck_len = (flute_len + 14.0).max(20.0);
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("Ø{diameter_mm:.2}mm P{pitch_mm:.2} Thread Mill"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm: neck_len + 8.0,
        geometry: CutterGeometry::ThreadMill {
            diameter_mm,
            neck_diameter_mm: diameter_mm * 0.65,
            neck_length_mm: neck_len,
            pitch_mm,
            teeth_count,
            thread_angle_deg: 60.0,
            flute_length_mm: flute_len,
            overall_length_mm: neck_len + 25.0,
            shank_diameter_mm: diameter_mm.max(6.0),
            flutes: 3,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al_thread",
            name: "Aluminum Thread Mill",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 3,
            surface_speed_m_min: 140.0,
            chipload_mm_tooth: 0.02,
            default_stepdown_mm: pitch_mm,
            default_stepover_mm: 0.5,
            coolant_override: Some(CoolantMode::Flood),
        })],
    }
}

/// Builds a custom 3-flute flat endmill with exact flute & stickout lengths and an Aluminum 6061
/// preset (`id = "al6061_custom"`).
#[must_use]
pub fn custom_flat_endmill_with_preset(
    id: &str,
    tool_number: u32,
    diameter_mm: f64,
    flute_length_mm: f64,
    stickout_length_mm: f64,
) -> Tool {
    let overall_len = (stickout_length_mm + 24.0).max(flute_length_mm + 20.0);
    flat_endmill(id, tool_number, diameter_mm)
        .name(format!("Custom Flat Ø{diameter_mm:.1}mm"))
        .flutes(3)
        .flute_length(flute_length_mm)
        .stickout(stickout_length_mm)
        .overall_length(overall_len)
        .coolant(CoolantMode::Mist)
        .with_preset(CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al6061_custom",
            name: "Aluminum 6061",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 3,
            surface_speed_m_min: 180.0,
            chipload_mm_tooth: 0.03,
            default_stepdown_mm: 0.5 * diameter_mm,
            default_stepover_mm: 0.4 * diameter_mm,
            coolant_override: None,
        }))
        .build()
}

/// Builds a presetless flat endmill with explicit flute count and stickout (derived flute length
/// `(stickout - 4).max(8)` and overall length `stickout + 24`), used for derived-preset and
/// global tool catalog scenarios.
#[must_use]
pub fn presetless_flat_endmill(
    id: &str,
    tool_number: u32,
    name: &str,
    diameter_mm: f64,
    flutes: u32,
    stickout_length_mm: f64,
) -> Tool {
    flat_endmill(id, tool_number, diameter_mm)
        .name(name)
        .flutes(flutes)
        .flute_length((stickout_length_mm - 4.0).max(8.0))
        .stickout(stickout_length_mm)
        .overall_length(stickout_length_mm + 24.0)
        .without_presets()
        .build()
}

// ── 3. Project & Starter Library Lookups ─────────────────────────────────────────────────────────

/// Finds a preferred flat endmill ID (`4.0..=6.5 mm`, falling back to `<= 6.5 mm`, then any
/// [`CutterGeometry::FlatEndmill`]) in `project.tools`.
pub fn find_flat_endmill_id(project: &ProjectDocument) -> Result<ToolId, StepError> {
    project
        .tools
        .iter()
        .find(|t| {
            matches!(
                t.geometry,
                CutterGeometry::FlatEndmill { diameter_mm, .. }
                    if (4.0..=6.5).contains(&diameter_mm)
            )
        })
        .or_else(|| {
            project.tools.iter().find(|t| {
                matches!(
                    t.geometry,
                    CutterGeometry::FlatEndmill { diameter_mm, .. } if diameter_mm <= 6.5
                )
            })
        })
        .or_else(|| {
            project
                .tools
                .iter()
                .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        })
        .map(|t| t.id.clone())
        .ok_or_else(|| StepError::Execution("no flat endmill in project tools".to_string()))
}

/// Finds the smallest-diameter [`CutterGeometry::FlatEndmill`] in `project.tools` along with its
/// first cutting preset ID (falling back to [`find_flat_endmill_id`]).
pub fn find_smallest_flat_endmill_with_preset(
    project: &ProjectDocument,
) -> Result<(ToolId, Option<String>), StepError> {
    if let Some(t) = project
        .tools
        .iter()
        .filter(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .min_by(|a, b| {
            a.geometry
                .cutting_diameter_mm()
                .total_cmp(&b.geometry.cutting_diameter_mm())
        })
    {
        return Ok((t.id.clone(), t.presets.first().map(|p| p.id.clone())));
    }
    let id = find_flat_endmill_id(project)?;
    let preset = project
        .tool(&id)
        .and_then(|t| t.presets.first().map(|p| p.id.clone()));
    Ok((id, preset))
}

/// Finds the first [`CutterGeometry::BallEndmill`] ID in `project.tools`.
pub fn find_ball_endmill_id(project: &ProjectDocument) -> Result<ToolId, StepError> {
    project
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::BallEndmill { .. }))
        .map(|t| t.id.clone())
        .ok_or_else(|| StepError::Execution("no ball endmill in project tools".to_string()))
}

/// Builds a 3.175 mm 3-flute flat endmill configured with rotary clearance stickout (`30 mm`).
#[must_use]
pub fn rotary_flat_3175(id: &str, tool_number: u32) -> Tool {
    flat_endmill(id, tool_number, 3.175)
        .name("3.175mm Flat Endmill")
        .flutes(3)
        .flute_length(24.0)
        .stickout(30.0)
        .overall_length(50.0)
        .build()
}

/// Builds a 3.175 mm 2-flute ball endmill configured with rotary clearance stickout (`30 mm`).
#[must_use]
pub fn rotary_ball_3175(id: &str, tool_number: u32) -> Tool {
    ball_endmill(id, tool_number, 3.175)
        .name("3.175mm Ball Endmill")
        .flutes(2)
        .flute_length(24.0)
        .stickout(30.0)
        .overall_length(50.0)
        .build()
}

/// Constructs a [`Tool`] from an arbitrary [`CutterGeometry`] with standard metric CW flood defaults.
#[must_use]
pub fn custom_tool(
    id: &str,
    tool_number: u32,
    name: impl Into<String>,
    stickout_length_mm: f64,
    geometry: CutterGeometry,
) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: name.into(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm,
        geometry,
        presets: Vec::new(),
    }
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

/// Returns the first starter-library twist drill tool.
pub fn first_builtin_drill() -> Result<Tool, StepError> {
    default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| matches!(t.geometry, CutterGeometry::TwistDrill { .. }))
        .ok_or_else(|| StepError::Execution("starter library missing drill tool".to_string()))
}

/// Returns the tool ID of the first starter-library twist drill tool.
pub fn first_builtin_drill_id() -> Result<String, StepError> {
    first_builtin_drill().map(|t| t.id.0)
}

#[cfg(test)]
mod tests {
    use super::*;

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
            slot_mill("t5", 5, 12.0, 4.0, 5.0, 18.0),
            dovetail_cutter("t6", 6, 12.0, 60.0, 6.0, 5.0, 18.0),
            lollipop_endmill("t7", 7, 6.0, 4.0, 5.0, 18.0, 25.0),
            custom_flat_endmill_with_preset("t8", 8, 6.0, 12.0, 24.0),
            presetless_flat_endmill("t9", 9, "Presetless", 6.0, 3, 20.0),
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

        let mut proj = ProjectDocument::new("Lookup Test");
        proj.tools = default_starter_tool_library().tools;
        assert!(find_flat_endmill_id(&proj).is_ok());
        assert!(find_ball_endmill_id(&proj).is_ok());
    }
}
