mod core_tools;
mod extended_tools;

use chip_math::DisplayUnit;

use crate::machine::{
    MachineDefinition, MachineKinematicsSpec, MachineRotaryDefaults, MachineSpindleSpec,
    MachineToolChangeKind, MachineTravelEnvelope,
};
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId,
};

use super::{CARVERA_AIR_MACHINE_ID, CARVERA_MACHINE_ID, CARVERA_Z1_MACHINE_ID};

pub(super) const SHANK_EIGHTH_MM: f64 = 3.175;
const ESSENTIAL_EXTENDED_VENDOR: &str = "Makera (Essential Milling Bit Set - Extended)";

#[derive(Debug, Clone, Copy)]
pub(super) enum MakeraTier {
    Carvera,
    CarveraAir,
    CarveraZ1,
}

impl MakeraTier {
    const fn id_prefix(self) -> &'static str {
        match self {
            Self::Carvera => "carvera_atc",
            Self::CarveraAir => "carvera",
            Self::CarveraZ1 => "carvera_z1",
        }
    }

    const fn product_prefix(self) -> &'static str {
        match self {
            Self::Carvera => "MAKERA-ATC",
            Self::CarveraAir => "MAKERA",
            Self::CarveraZ1 => "MAKERA-Z1",
        }
    }

    const fn pick<T: Copy>(self, carvera: T, air: T, z1: T) -> T {
        match self {
            Self::Carvera => carvera,
            Self::CarveraAir => air,
            Self::CarveraZ1 => z1,
        }
    }

    fn tool_id(self, suffix: &str) -> ToolId {
        ToolId(format!("{}_{suffix}", self.id_prefix()))
    }

    fn product_id(self, suffix: &str) -> String {
        format!("{}-{suffix}", self.product_prefix())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn preset(
        self,
        id_suffix: &str,
        name: &str,
        mat: (&str, &str),
        diameter_mm: f64,
        flutes: u32,
        surface_speed_m_min: (f64, f64, f64),
        chipload_mm_tooth: (f64, f64, f64),
        default_stepdown_mm: (f64, f64, f64),
        default_stepover_mm: (f64, f64, f64),
        coolant_override: Option<CoolantMode>,
    ) -> CuttingPreset {
        let id = format!("{}_{id_suffix}", self.id_prefix());
        CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: &id,
            name,
            material: mat.1,
            diameter_mm,
            flutes,
            surface_speed_m_min: self.pick(
                surface_speed_m_min.0,
                surface_speed_m_min.1,
                surface_speed_m_min.2,
            ),
            chipload_mm_tooth: self.pick(
                chipload_mm_tooth.0,
                chipload_mm_tooth.1,
                chipload_mm_tooth.2,
            ),
            default_stepdown_mm: self.pick(
                default_stepdown_mm.0,
                default_stepdown_mm.1,
                default_stepdown_mm.2,
            ),
            default_stepover_mm: self.pick(
                default_stepover_mm.0,
                default_stepover_mm.1,
                default_stepover_mm.2,
            ),
            coolant_override,
        })
        .with_material_id(mat.0)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn tool(
        self,
        tool_number: u32,
        id_suffix: &str,
        name: &str,
        product_suffix: &str,
        default_coolant: CoolantMode,
        stickout_length_mm: f64,
        geometry: CutterGeometry,
        presets: Vec<CuttingPreset>,
    ) -> Tool {
        Tool {
            id: self.tool_id(id_suffix),
            tool_number,
            length_offset_number: tool_number,
            diameter_offset_number: tool_number,
            name: name.to_string(),
            vendor: Some(ESSENTIAL_EXTENDED_VENDOR.to_string()),
            product_id: Some(self.product_id(product_suffix)),
            native_unit: DisplayUnit::Millimeter,
            spindle_direction: SpindleDirection::Cw,
            default_coolant,
            stickout_length_mm,
            geometry,
            presets,
        }
    }
}

/// Builds the complete 28-cutter **Makera Essential Milling Bit Set — Extended** tool
/// library (all 1/8" / 3.175 mm shank) tuned for the target Makera machine tier.
///
/// Tool numbers `T1`–`T8` preserve existing IDs and assignments for backward compatibility;
/// `T9`–`T26` cover the Extended pack (extra-long O-flute, 30°×0.3 mm engraving, metal &
/// general ball noses, TiN twist drills, TiN corn bits, and M3/M4/M5 thread mills);
/// `T27`–`T28` add the 20°×0.1 mm V-engraving bit and 5° R0.5 mm tapered ball-nose cutter.
fn makera_essential_extended_tools(tier: MakeraTier) -> Vec<Tool> {
    let mut tools = core_tools::core_tools(tier);
    tools.extend(extended_tools::extended_tools(tier));
    tools
}

/// Read-only built-in profile for the **Makera Carvera** (6-tool ATC desktop smart CNC
/// with optional 4th-axis rotary module) paired with the Makera 1/8" (3.175 mm) Essential
/// Milling Bit Set (Extended, 52-piece pack / 28 unique cutters).
pub fn builtin_carvera_machine() -> MachineDefinition {
    let mut def = MachineDefinition {
        schema_version: MachineDefinition::CURRENT_SCHEMA_VERSION,
        id: CARVERA_MACHINE_ID.to_string(),
        name: "Makera Carvera".to_string(),
        manufacturer: Some("Makera".to_string()),
        description: Some(
            "Desktop smart CNC with 6-tool automatic tool changer (ATC), fixed toolsetter, auto-probe/leveling, optional 4th-axis rotary module, and Makera 1/8\" Essential Milling Bit Set (Extended)."
                .to_string(),
        ),
        is_builtin: true,
        travel_mm: MachineTravelEnvelope {
            x_mm: 360.0,
            y_mm: 240.0,
            z_mm: 140.0,
        },
        spindle: MachineSpindleSpec {
            min_rpm: 1_000.0,
            max_rpm: 15_000.0,
            power_watts: Some(200.0),
            rated_power_rpm: None,
            spindle_efficiency: None,
            collet_type: "ATC 1/8\" (3.175mm) Collet (opt. 3/4/6/6.35mm)".to_string(),
            supported_shank_diameters_mm: vec![3.0, 3.175, 4.0, 6.0, 6.35],
        },
        kinematics: MachineKinematicsSpec {
            max_rapid_xy_mm_min: 4_500.0,
            max_rapid_z_mm_min: 2_000.0,
            max_cut_feed_xy_mm_min: 2_200.0,
            max_cut_feed_z_mm_min: 800.0,
            accel_mm_s2: 500.0,
            junction_deviation_mm: 0.05,
            tool_change_time_sec: 8.0,
            max_rotary_rate_deg_min: 3_600.0,
        },
        tool_change: MachineToolChangeKind::AutomaticAtc,
        has_toolsetter: true,
        default_post_profile: "carvera".to_string(),
        default_post_profile_file: None,
        program_header_override: None,
        program_footer_override: None,
        rotary: Some(MachineRotaryDefaults {
            axis: "A".to_string(),
            max_stock_diameter_mm: 92.0,
            max_stock_length_mm: 240.0,
            chuck_diameter_mm: 50.0,
            chuck_length_mm: 20.0,
            default_post_profile_4axis: Some("carvera_4axis".to_string()),
            default_post_profile_4axis_file: None,
        }),
        tools: makera_essential_extended_tools(MakeraTier::Carvera),
    };
    def.sort_tools_deterministically();
    def
}

/// Read-only built-in profile for the **Makera Carvera Air** (including optional harmonic-drive
/// 4th-axis rotary module) paired with the Makera 1/8" (3.175 mm) Essential Milling Bit Set
/// (Extended, 52-piece pack / 28 unique cutters).
pub fn builtin_carvera_air_machine() -> MachineDefinition {
    let mut def = MachineDefinition {
        schema_version: MachineDefinition::CURRENT_SCHEMA_VERSION,
        id: CARVERA_AIR_MACHINE_ID.to_string(),
        name: "Makera Carvera Air".to_string(),
        manufacturer: Some("Makera".to_string()),
        description: Some(
            "Desktop smart CNC with lever quick-change 1/8\" spindle, auto-probe/leveling, optional harmonic-drive 4th-axis rotary module, and Makera 1/8\" Essential Milling Bit Set (Extended)."
                .to_string(),
        ),
        is_builtin: true,
        travel_mm: MachineTravelEnvelope {
            x_mm: 300.0,
            y_mm: 200.0,
            z_mm: 130.0,
        },
        spindle: MachineSpindleSpec {
            min_rpm: 1_000.0,
            max_rpm: 13_000.0,
            power_watts: Some(200.0),
            rated_power_rpm: None,
            spindle_efficiency: None,
            collet_type: "Quick-Change 1/8\" (3.175mm) Collet".to_string(),
            supported_shank_diameters_mm: vec![3.175],
        },
        kinematics: MachineKinematicsSpec {
            max_rapid_xy_mm_min: 4_000.0,
            max_rapid_z_mm_min: 2_000.0,
            max_cut_feed_xy_mm_min: 2_000.0,
            max_cut_feed_z_mm_min: 800.0,
            accel_mm_s2: 500.0,
            junction_deviation_mm: 0.05,
            tool_change_time_sec: 12.0,
            max_rotary_rate_deg_min: 3_600.0,
        },
        tool_change: MachineToolChangeKind::QuickChange,
        has_toolsetter: true,
        default_post_profile: "carvera".to_string(),
        default_post_profile_file: None,
        program_header_override: None,
        program_footer_override: None,
        rotary: Some(MachineRotaryDefaults {
            axis: "A".to_string(),
            max_stock_diameter_mm: 92.0,
            max_stock_length_mm: 200.0,
            chuck_diameter_mm: 50.0,
            chuck_length_mm: 20.0,
            default_post_profile_4axis: Some("carvera_4axis".to_string()),
            default_post_profile_4axis_file: None,
        }),
        tools: makera_essential_extended_tools(MakeraTier::CarveraAir),
    };
    def.sort_tools_deterministically();
    def
}

/// Read-only built-in profile for the **Makera Z1** compact desktop smart CNC
/// with 150 W lever quick-change spindle, optional 4th-axis rotary module, and the Makera 1/8"
/// (3.175 mm) Essential Milling Bit Set (Extended, 52-piece pack / 28 unique cutters) with
/// conservative 150 W presets.
pub fn builtin_carvera_z1_machine() -> MachineDefinition {
    let mut def = MachineDefinition {
        schema_version: MachineDefinition::CURRENT_SCHEMA_VERSION,
        id: CARVERA_Z1_MACHINE_ID.to_string(),
        name: "Makera Z1".to_string(),
        manufacturer: Some("Makera".to_string()),
        description: Some(
            "Compact desktop smart CNC with 150 W lever quick-change 1/8\" spindle, auto tool-height probe, optional 4th-axis rotary module, and Makera 1/8\" Essential Milling Bit Set (Extended) with conservative 150 W presets."
                .to_string(),
        ),
        is_builtin: true,
        travel_mm: MachineTravelEnvelope {
            x_mm: 200.0,
            y_mm: 200.0,
            z_mm: 100.0,
        },
        spindle: MachineSpindleSpec {
            min_rpm: 1_000.0,
            max_rpm: 13_000.0,
            power_watts: Some(150.0),
            rated_power_rpm: None,
            spindle_efficiency: None,
            collet_type: "Quick-Change 1/8\" (3.175mm) Collet (opt. 3/4/6/6.35mm)".to_string(),
            supported_shank_diameters_mm: vec![3.0, 3.175, 4.0, 6.0, 6.35],
        },
        kinematics: MachineKinematicsSpec {
            max_rapid_xy_mm_min: 4_000.0,
            max_rapid_z_mm_min: 1_800.0,
            max_cut_feed_xy_mm_min: 1_800.0,
            max_cut_feed_z_mm_min: 600.0,
            accel_mm_s2: 450.0,
            junction_deviation_mm: 0.05,
            tool_change_time_sec: 12.0,
            max_rotary_rate_deg_min: 3_600.0,
        },
        tool_change: MachineToolChangeKind::QuickChange,
        has_toolsetter: true,
        default_post_profile: "carvera".to_string(),
        default_post_profile_file: None,
        program_header_override: None,
        program_footer_override: None,
        rotary: Some(MachineRotaryDefaults {
            axis: "A".to_string(),
            max_stock_diameter_mm: 80.0,
            max_stock_length_mm: 150.0,
            chuck_diameter_mm: 50.0,
            chuck_length_mm: 20.0,
            default_post_profile_4axis: Some("carvera_4axis".to_string()),
            default_post_profile_4axis_file: None,
        }),
        tools: makera_essential_extended_tools(MakeraTier::CarveraZ1),
    };
    def.sort_tools_deterministically();
    def
}
